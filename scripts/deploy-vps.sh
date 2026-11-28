#!/usr/bin/env bash
# 将 goosefs 工作台部署到 VPS。密码勿写入仓库；通过环境变量注入。
# 用法:
#   DEPLOY_HOST=1.2.3.4 DEPLOY_USER=root DEPLOY_PASS='***' ./scripts/deploy-vps.sh
# OpenCloudOS / RHEL / Debian 均可；若机器无法访问 GitHub，自动改为本机 tar 上传。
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
ENABLE_CADDY="${DEPLOY_ENABLE_CADDY:-1}"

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
for s in goosefs workbench plane personal-workbench node-app; do
  systemctl stop "\$s" 2>/dev/null || true
  systemctl disable "\$s" 2>/dev/null || true
  rm -f "/etc/systemd/system/\$s.service"
done
systemctl daemon-reload || true
pkill -f '/opt/goosefs/apps/api' 2>/dev/null || true
rm -rf /opt/goosefs /opt/workbench /var/lib/goosefs /var/lib/workbench 2>/dev/null || true
rm -f /tmp/workbench.sqlite /tmp/workbench.sqlite-* 2>/dev/null || true
find /root /home -maxdepth 3 -name 'workbench.sqlite' -delete 2>/dev/null || true
echo cleaned
EOF

echo "==> 安装运行时（Node 20 + pnpm）"
remote "bash -s" <<'EOF'
set -euo pipefail
export PATH="/usr/local/bin:/usr/local/lib/nodejs/current/bin:${PATH:-/usr/bin}"

install_node_tarball() {
  local ver="v20.19.0"
  local arch
  arch="$(uname -m)"
  case "$arch" in
    x86_64) arch=x64 ;;
    aarch64|arm64) arch=arm64 ;;
    *) echo "不支持的架构: $arch" >&2; exit 1 ;;
  esac
  curl -fsSL "https://nodejs.org/dist/${ver}/node-${ver}-linux-${arch}.tar.xz" -o /tmp/node.tar.xz
  rm -rf /usr/local/lib/nodejs
  mkdir -p /usr/local/lib/nodejs
  tar -xJf /tmp/node.tar.xz -C /usr/local/lib/nodejs
  ln -sfn "/usr/local/lib/nodejs/node-${ver}-linux-${arch}" /usr/local/lib/nodejs/current
  ln -sfn /usr/local/lib/nodejs/current/bin/node /usr/local/bin/node
  ln -sfn /usr/local/lib/nodejs/current/bin/npm /usr/local/bin/npm
  ln -sfn /usr/local/lib/nodejs/current/bin/npx /usr/local/bin/npx
  ln -sfn /usr/local/lib/nodejs/current/bin/corepack /usr/local/bin/corepack
}

if command -v dnf >/dev/null 2>&1; then
  dnf install -y curl ca-certificates git gcc-c++ make python3 tar xz || true
elif command -v yum >/dev/null 2>&1; then
  yum install -y curl ca-certificates git gcc-c++ make python3 tar xz || true
elif command -v apt-get >/dev/null 2>&1; then
  export DEBIAN_FRONTEND=noninteractive
  apt-get update -y
  apt-get install -y curl ca-certificates git build-essential python3 tar xz-utils
fi

if ! command -v node >/dev/null 2>&1 || ! node -v | grep -qE 'v2[0-9]'; then
  install_node_tarball
fi
export PATH="/usr/local/bin:/usr/local/lib/nodejs/current/bin:$PATH"
rm -f /usr/local/bin/pnpm /usr/local/bin/yarn
corepack enable
corepack prepare pnpm@9.15.0 --activate
node -v
pnpm -v
EOF

echo "==> 同步代码（优先 git；失败则本机 tar 上传）"
if remote "bash -s" <<EOF
set -euo pipefail
export PATH="/usr/local/bin:/usr/local/lib/nodejs/current/bin:\$PATH"
mkdir -p '$APP_DIR'
cd '$APP_DIR'
if git ls-remote --heads '$GIT_URL' '$GIT_REF' >/dev/null 2>&1; then
  if [[ -d .git ]]; then
    git fetch origin
    git checkout '$GIT_REF'
    git reset --hard "origin/$GIT_REF"
  else
    rm -rf '$APP_DIR'
    git clone --branch '$GIT_REF' --depth 1 '$GIT_URL' '$APP_DIR'
  fi
  echo GIT_OK
else
  echo GIT_FAIL
  exit 42
fi
EOF
then
  echo "已用 git 拉取 $GIT_REF"
else
  echo "GitHub 不可达，改为 tar 上传本地 $ROOT_DIR"
  TMP_TGZ="$(mktemp /tmp/goosefs-deploy.XXXXXX.tgz)"
  tar -C "$ROOT_DIR" \
    --exclude node_modules --exclude .git --exclude tmp --exclude .turbo \
    --exclude '*.sqlite' --exclude '*.sqlite-*' \
    -czf "$TMP_TGZ" .
  remote "rm -rf '$APP_DIR' && mkdir -p '$APP_DIR'"
  "${SCP_BASE[@]}" "$TMP_TGZ" "${USER_NAME}@${HOST}:/tmp/goosefs-deploy.tgz"
  remote "tar -xzf /tmp/goosefs-deploy.tgz -C '$APP_DIR'"
  rm -f "$TMP_TGZ"
fi

echo "==> 构建并写入 systemd"
remote "bash -s" <<EOF
set -euo pipefail
export PATH="/usr/local/bin:/usr/local/lib/nodejs/current/bin:\$PATH"
cd '$APP_DIR'
pnpm install --frozen-lockfile
pnpm build
mkdir -p /var/lib/goosefs
chmod 700 /var/lib/goosefs
rm -f /var/lib/goosefs/workbench.sqlite /var/lib/goosefs/workbench.sqlite-*

cat >/etc/systemd/system/${SERVICE_NAME}.service <<UNIT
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
Environment=PATH=/usr/local/bin:/usr/local/lib/nodejs/current/bin:/usr/bin
ExecStart=/usr/local/bin/node ${APP_DIR}/apps/api/dist/index.js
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
echo "建议公网: http://${HOST}/  （Caddy:80）"
echo "直连进程: http://${HOST}:${APP_PORT}/  （需安全组放行）"
echo "健康检查: http://${HOST}/api/v1/health"
echo "OpenAPI:  http://${HOST}/api/docs"
