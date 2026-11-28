#!/usr/bin/env bash
# 将 goosefs 工作台部署到 VPS。密码勿写入仓库；通过环境变量注入。
# 用法:
#   DEPLOY_HOST=1.2.3.4 DEPLOY_USER=root DEPLOY_PASS='***' ./scripts/deploy-vps.sh
# 或已配置 SSH key:
#   DEPLOY_HOST=1.2.3.4 DEPLOY_USER=root ./scripts/deploy-vps.sh
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
HOST="${DEPLOY_HOST:?请设置 DEPLOY_HOST}"
USER_NAME="${DEPLOY_USER:-root}"
PORT="${DEPLOY_SSH_PORT:-22}"
APP_DIR="${DEPLOY_APP_DIR:-/opt/goosefs}"
SERVICE_NAME="${DEPLOY_SERVICE_NAME:-goosefs}"
APP_PORT="${DEPLOY_APP_PORT:-8787}"
GIT_URL="${DEPLOY_GIT_URL:-https://github.com/lubo212/local-workspace.git}"
GIT_REF="${DEPLOY_GIT_REF:-main}"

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

echo "==> 停止并清理旧服务 / 旧库"
remote "bash -s" <<EOF
set -euo pipefail
# 常见旧进程/服务
for s in goosefs workbench plane personal-workbench node-app; do
  systemctl stop "\$s" 2>/dev/null || true
  systemctl disable "\$s" 2>/dev/null || true
  rm -f "/etc/systemd/system/\$s.service"
done
systemctl daemon-reload || true
pkill -f 'apps/api' 2>/dev/null || true
pkill -f 'vite' 2>/dev/null || true
# 旧数据目录
rm -rf /opt/goosefs /opt/workbench /var/lib/goosefs /var/lib/workbench 2>/dev/null || true
rm -f /tmp/workbench.sqlite /tmp/workbench.sqlite-* 2>/dev/null || true
find /root /home -maxdepth 3 -name 'workbench.sqlite' -delete 2>/dev/null || true
echo cleaned
EOF

echo "==> 安装运行时（Node 20 + pnpm）"
remote "bash -s" <<EOF
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive
if ! command -v curl >/dev/null 2>&1; then
  apt-get update -y && apt-get install -y curl ca-certificates git build-essential python3
fi
if ! command -v node >/dev/null 2>&1 || ! node -v | grep -qE 'v2[0-9]'; then
  curl -fsSL https://deb.nodesource.com/setup_20.x | bash -
  apt-get install -y nodejs git build-essential python3
fi
corepack enable
corepack prepare pnpm@9.15.0 --activate
node -v
pnpm -v
EOF

echo "==> 拉取代码并构建"
remote "bash -s" <<EOF
set -euo pipefail
mkdir -p '$APP_DIR'
if [[ -d '$APP_DIR/.git' ]]; then
  cd '$APP_DIR'
  git fetch origin
  git checkout '$GIT_REF'
  git reset --hard "origin/$GIT_REF"
else
  rm -rf '$APP_DIR'
  git clone --branch '$GIT_REF' --depth 1 '$GIT_URL' '$APP_DIR'
  cd '$APP_DIR'
fi
cd '$APP_DIR'
pnpm install --frozen-lockfile
pnpm build
mkdir -p /var/lib/goosefs
chmod 700 /var/lib/goosefs
# 新库：删除旧 sqlite 后由服务启动迁移+种子
rm -f /var/lib/goosefs/workbench.sqlite /var/lib/goosefs/workbench.sqlite-*
EOF

echo "==> 写入 systemd 单元"
remote "bash -s" <<EOF
set -euo pipefail
cat >/etc/systemd/system/${SERVICE_NAME}.service <<'UNIT'
[Unit]
Description=GooseFS personal workbench
After=network.target

[Service]
Type=simple
WorkingDirectory=${APP_DIR}
Environment=NODE_ENV=production
Environment=PORT=${APP_PORT}
Environment=DATABASE_PATH=/var/lib/goosefs/workbench.sqlite
Environment=WEB_DIST=${APP_DIR}/apps/web/dist
ExecStart=/usr/bin/env node ${APP_DIR}/apps/api/dist/index.js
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

echo "==> 部署完成"
echo "公网: http://${HOST}:${APP_PORT}/"
echo "健康检查: http://${HOST}:${APP_PORT}/api/v1/health"
echo "OpenAPI: http://${HOST}:${APP_PORT}/api/docs"
