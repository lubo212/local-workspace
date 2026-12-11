#!/usr/bin/env bash
# 将 goosefs 工作台部署到 VPS。密码勿写入仓库；通过环境变量注入。
# 用法:
#   DEPLOY_HOST=1.2.3.4 DEPLOY_USER=root DEPLOY_PASS='***' ./scripts/deploy-vps.sh
# 默认保留 /var/lib/goosefs/workbench.sqlite；仅当 DEPLOY_RESET_DB=1 时清库。
# Web 在部署机构建，API 在部署机交叉编译成 Linux 二进制再上传。VPS 不安装 Node，也不安装 Rust。
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
HOST="${DEPLOY_HOST:?请设置 DEPLOY_HOST}"
USER_NAME="${DEPLOY_USER:-root}"
PORT="${DEPLOY_SSH_PORT:-22}"
APP_DIR="${DEPLOY_APP_DIR:-/opt/goosefs}"
SERVICE_NAME="${DEPLOY_SERVICE_NAME:-goosefs}"
APP_PORT="${DEPLOY_APP_PORT:-8787}"
ENABLE_CADDY="${DEPLOY_ENABLE_CADDY:-1}"
RESET_DB="${DEPLOY_RESET_DB:-0}"
DATA_DIR="${DEPLOY_DATA_DIR:-/var/lib/goosefs}"
DB_FILE="${DATA_DIR}/workbench.sqlite"
BIN_NAME="goosefs-api"

SSH_BASE=(ssh -o StrictHostKeyChecking=accept-new -p "$PORT")
SCP_BASE=(scp -o StrictHostKeyChecking=accept-new -P "$PORT")

if [[ -n "${DEPLOY_PASS:-}" ]]; then
  if ! command -v sshpass >/dev/null 2>&1; then
    echo "需要 sshpass 才能用 DEPLOY_PASS。请安装 sshpass，或改用 SSH key。" >&2
    exit 1
  fi
  export SSHPASS="$DEPLOY_PASS"
  SSH_BASE=(sshpass -e "${SSH_BASE[@]}")
  SCP_BASE=(sshpass -e "${SCP_BASE[@]}")
fi

remote() {
  "${SSH_BASE[@]}" "${USER_NAME}@${HOST}" "$@"
}

echo "==> 连接 ${USER_NAME}@${HOST}:${PORT}"
if ! remote "echo ok"; then
  if [[ "$USER_NAME" == "root" ]]; then
    echo "root 失败，尝试 ubuntu…"
    USER_NAME=ubuntu
    remote "echo ok"
  else
    exit 1
  fi
fi

echo "==> 停止旧服务（默认保留 ${DB_FILE}）"
remote "bash -s" <<EOF
set -euo pipefail
for s in goosefs workbench plane personal-workbench node-app; do
  systemctl stop "\$s" 2>/dev/null || true
done
pkill -f '${APP_DIR}/${BIN_NAME}' 2>/dev/null || true
pkill -f '${APP_DIR}/apps/api' 2>/dev/null || true
pkill -f '/opt/goosefs/apps/api' 2>/dev/null || true
rm -rf /opt/workbench 2>/dev/null || true
if [[ '${RESET_DB}' == '1' ]]; then
  echo "DEPLOY_RESET_DB=1 → 清空数据库"
  rm -rf '${DATA_DIR}' /var/lib/workbench 2>/dev/null || true
  rm -f /tmp/workbench.sqlite /tmp/workbench.sqlite-* 2>/dev/null || true
  find /root /home -maxdepth 3 -name 'workbench.sqlite' -delete 2>/dev/null || true
else
  echo "保留数据目录 ${DATA_DIR}（含 workbench.sqlite / -wal / -shm）"
  mkdir -p '${DATA_DIR}'
  chmod 700 '${DATA_DIR}'
fi
mkdir -p '${APP_DIR}/apps/web'
echo stopped
EOF

ARCH="$(remote "uname -m")"
case "$ARCH" in
  x86_64) TARGET="x86_64-unknown-linux-gnu" ;;
  aarch64|arm64) TARGET="aarch64-unknown-linux-gnu" ;;
  *)
    echo "不支持的 VPS 架构: $ARCH" >&2
    exit 1
    ;;
esac

echo "==> 本机构建 Web"
if ! command -v pnpm >/dev/null 2>&1; then
  echo "部署机缺少 pnpm，无法构建 Web。VPS 上不再安装 Node。" >&2
  exit 1
fi
(cd "$ROOT_DIR" && pnpm --filter @goosefs/web build)

echo "==> 本机交叉编译 API（${TARGET}）"
if ! command -v cargo >/dev/null 2>&1; then
  echo "部署机缺少 cargo。请在本机安装 Rust，不要在 VPS 上安装。" >&2
  exit 1
fi
if command -v cargo-zigbuild >/dev/null 2>&1; then
  (cd "$ROOT_DIR" && cargo zigbuild --release --target "$TARGET" --manifest-path crates/api/Cargo.toml)
elif command -v cross >/dev/null 2>&1; then
  (cd "$ROOT_DIR" && cross build --release --target "$TARGET" --manifest-path crates/api/Cargo.toml)
else
  echo "部署机缺少 cargo-zigbuild 或 cross，无法交叉编译 Linux 二进制。" >&2
  echo "请在本机安装其一，并执行: rustup target add ${TARGET}" >&2
  echo "不要在 VPS 上安装 Rust。" >&2
  exit 1
fi

BIN_PATH="${ROOT_DIR}/crates/api/target/${TARGET}/release/${BIN_NAME}"
if [[ ! -x "$BIN_PATH" ]]; then
  echo "未找到二进制: $BIN_PATH" >&2
  exit 1
fi

echo "==> 上传二进制和页面"
remote "rm -rf '${APP_DIR}/apps/web/dist'"
"${SCP_BASE[@]}" "$BIN_PATH" "${USER_NAME}@${HOST}:${APP_DIR}/${BIN_NAME}"
"${SCP_BASE[@]}" -r "${ROOT_DIR}/apps/web/dist" "${USER_NAME}@${HOST}:${APP_DIR}/apps/web/dist"
remote "chmod 755 '${APP_DIR}/${BIN_NAME}'"

echo "==> 写入 systemd"
remote "bash -s" <<EOF
set -euo pipefail
mkdir -p '${DATA_DIR}'
chmod 700 '${DATA_DIR}'
if [[ '${RESET_DB}' == '1' ]]; then
  rm -f '${DB_FILE}' '${DB_FILE}-wal' '${DB_FILE}-shm' '${DB_FILE}'-*
  echo "已按 DEPLOY_RESET_DB=1 删除 ${DB_FILE}"
else
  if [[ -f '${DB_FILE}' ]]; then
    echo "复用已有库 ${DB_FILE} (\$(du -h '${DB_FILE}' | awk '{print \$1}'))"
  else
    echo "尚无库文件，首次启动将建表并写入演示数据"
  fi
fi

cat >/etc/systemd/system/${SERVICE_NAME}.service <<UNIT
[Unit]
Description=GooseFS personal workbench
After=network.target

[Service]
Type=simple
WorkingDirectory=${APP_DIR}
Environment=PORT=${APP_PORT}
Environment=DATABASE_PATH=${DB_FILE}
Environment=WEB_DIST=${APP_DIR}/apps/web/dist
ExecStart=${APP_DIR}/${BIN_NAME}
Restart=on-failure
RestartSec=3
User=root

[Install]
WantedBy=multi-user.target
UNIT

systemctl daemon-reload
systemctl enable ${SERVICE_NAME}
systemctl restart ${SERVICE_NAME}
sleep 2
systemctl --no-pager --full status ${SERVICE_NAME} | head -30
curl -sf "http://127.0.0.1:${APP_PORT}/api/v1/health"
echo
EOF

if [[ "$ENABLE_CADDY" == "1" ]]; then
  echo "==> 配置 Caddy :80 → ${APP_PORT}（云厂商安全组常放行 80）"
  remote "bash -s" <<EOF
set -euo pipefail
if ! command -v caddy >/dev/null 2>&1; then
  echo "未安装 caddy，跳过反向代理；请放行 ${APP_PORT} 或自行安装 Caddy/nginx"
  exit 0
fi
mkdir -p /etc/caddy
cat >/etc/caddy/Caddyfile <<'CADDY'
:80 {
  reverse_proxy 127.0.0.1:${APP_PORT}
}
CADDY
systemctl enable caddy 2>/dev/null || true
systemctl restart caddy 2>/dev/null || caddy reload --config /etc/caddy/Caddyfile 2>/dev/null || true
sleep 1
curl -sf http://127.0.0.1/api/v1/health || true
echo
EOF
fi

echo "==> 部署完成"
if [[ "$RESET_DB" == "1" ]]; then
  echo "数据库: 已重置（DEPLOY_RESET_DB=1）→ ${DB_FILE}"
else
  echo "数据库: 已保留 → ${DB_FILE}（清库请设 DEPLOY_RESET_DB=1）"
fi
echo "进程: ${APP_DIR}/${BIN_NAME}"
echo "建议公网: http://${HOST}/  （Caddy:80）"
echo "直连进程: http://${HOST}:${APP_PORT}/  （需安全组放行）"
echo "健康检查: http://${HOST}/api/v1/health"
echo "OpenAPI:  http://${HOST}/api/docs"
