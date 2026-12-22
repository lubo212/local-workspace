#!/usr/bin/env bash
# 开发机本机一键部署。在这台机器上执行，不走 SSH。
# 程序: /root/working/workerspace
# 数据库: /root/working/sqlite/workbench.sqlite
#
# 不会删除任何 sqlite。没有清库路径。
# DEPLOY_RESET_DB=1 直接退出，不改动任何文件。
# 库还在程序目录、且目标目录没有主库时，同盘改名迁过去（含 -wal、-shm、备份）。
# 两边都已有主库时中止，不覆盖、不删除。
# 先编译成功，再停服务。失败时把库移回去并拉起原来的服务。
set -euo pipefail

SOURCE="${BASH_SOURCE[0]}"
ROOT_DIR="$(cd "$(dirname "$SOURCE")/.." && pwd)"
APP_DIR="${DEPLOY_APP_DIR:-/root/working/workerspace}"
DATA_DIR="${DEPLOY_DATA_DIR:-/root/working/sqlite}"
DB_NAME="workbench.sqlite"
DB_FILE="${DATA_DIR}/${DB_NAME}"
LEGACY_DB="${APP_DIR}/${DB_NAME}"
BIN_NAME="goosefs-api"
SERVICE_NAME="${DEPLOY_SERVICE_NAME:-workbench-dev}"
APP_PORT="${DEPLOY_APP_PORT:-8787}"
UNIT_PATH="/etc/systemd/system/${SERVICE_NAME}.service"
APP_REAL="$(realpath -m "$APP_DIR")"
DATA_REAL="$(realpath -m "$DATA_DIR")"

STAGE=""
MOVED=0
STOPPED=0
STARTED=0
SWAPPED=0
UNIT_WRITTEN=0
HAD_BIN=0
HAD_DIST=0
HAD_UNIT=0

list_sqlite_files() {
  local dir="$1" f
  shopt -s nullglob
  for f in "$dir/$DB_NAME" "$dir/${DB_NAME}-"* "$dir/${DB_NAME}."*; do
    if [[ -f "$f" ]]; then
      printf '%s\n' "$f"
    fi
  done
}

remove_dist_only() {
  local target real
  target="$1"
  real="$(realpath -m "$target")"
  if [[ "$real" != "$APP_REAL/apps/web/dist" ]]; then
    echo "拒绝删除非页面目录: $real" >&2
    return 1
  fi
  rm -rf -- "$real"
}

assert_can_migrate() {
  local src dest base src_dev dst_dev
  local files=()
  if [[ -f "$LEGACY_DB" && -f "$DB_FILE" ]]; then
    echo "两边都已有主库，中止。不覆盖、不删除。" >&2
    echo "  程序目录: $LEGACY_DB" >&2
    echo "  数据目录: $DB_FILE" >&2
    exit 1
  fi
  if [[ ! -f "$LEGACY_DB" ]]; then
    return 0
  fi
  src_dev="$(stat -c '%d' "$LEGACY_DB")"
  dst_dev="$(stat -c '%d' "$DATA_DIR")"
  if [[ "$src_dev" != "$dst_dev" ]]; then
    echo "程序目录和数据目录不在同一块磁盘，拒绝复制。请先把库放到同一块盘再部署。" >&2
    exit 1
  fi
  mapfile -t files < <(list_sqlite_files "$APP_DIR")
  if [[ ${#files[@]} -eq 0 ]]; then
    echo "找不到可迁移的库文件: $LEGACY_DB" >&2
    exit 1
  fi
  for src in "${files[@]}"; do
    base="$(basename "$src")"
    dest="${DATA_DIR}/${base}"
    if [[ -e "$dest" ]]; then
      echo "目标已存在 ${dest}，中止。不覆盖、不删除。" >&2
      exit 1
    fi
  done
}

migrate_db() {
  local files=() src dest base
  assert_can_migrate
  if [[ ! -f "$LEGACY_DB" ]]; then
    if [[ -f "$DB_FILE" ]]; then
      echo "沿用已有库 $DB_FILE"
    else
      echo "尚无库文件，首次启动将创建 $DB_FILE"
    fi
    return 0
  fi
  mapfile -t files < <(list_sqlite_files "$APP_DIR")
  echo "同盘迁移数据库到 $DATA_DIR"
  for src in "${files[@]}"; do
    base="$(basename "$src")"
    dest="${DATA_DIR}/${base}"
    echo "  ${base}"
    mv -- "$src" "$dest"
  done
  MOVED=1
  if [[ -f "$LEGACY_DB" ]]; then
    echo "迁移后程序目录仍有主库，中止。" >&2
    exit 1
  fi
  if [[ ! -f "$DB_FILE" ]]; then
    echo "迁移后找不到 $DB_FILE" >&2
    exit 1
  fi
}

restore_db() {
  local files=() src base dest
  [[ "$MOVED" == "1" ]] || return 0
  mapfile -t files < <(list_sqlite_files "$DATA_DIR")
  for src in "${files[@]}"; do
    base="$(basename "$src")"
    dest="${APP_DIR}/${base}"
    if [[ -e "$dest" ]]; then
      echo "无法移回 ${base}：程序目录已有同名文件。两边都保留，未删除。" >&2
      continue
    fi
    mv -- "$src" "$dest" || echo "移回失败: $src" >&2
  done
}

cleanup() {
  local status=$?
  trap - EXIT
  set +e
  if [[ "$status" -ne 0 ]]; then
    echo "==> 部署失败，恢复现场" >&2
    if [[ "$STARTED" == "1" ]]; then
      systemctl stop "$SERVICE_NAME" >/dev/null 2>&1
    fi
    if [[ "$UNIT_WRITTEN" == "1" ]]; then
      if [[ "$HAD_UNIT" == "1" ]]; then
        cp -a "$STAGE/unit.prev" "$UNIT_PATH"
      else
        rm -f -- "$UNIT_PATH"
      fi
      systemctl daemon-reload >/dev/null 2>&1
    fi
    if [[ "$SWAPPED" == "1" ]]; then
      if [[ "$HAD_BIN" == "1" ]]; then
        cp -a "$STAGE/bin.prev" "$APP_DIR/$BIN_NAME"
      fi
      if [[ "$HAD_DIST" == "1" ]]; then
        remove_dist_only "$APP_DIR/apps/web/dist" || true
        mv -- "$STAGE/dist.prev" "$APP_DIR/apps/web/dist"
      fi
    fi
    restore_db
    if [[ "$STOPPED" == "1" ]]; then
      systemctl daemon-reload >/dev/null 2>&1
      systemctl start "$SERVICE_NAME"
    fi
  fi
  if [[ -n "$STAGE" && "$STAGE" == /tmp/goosefs-deploy.* && -d "$STAGE" ]]; then
    rm -rf -- "$STAGE"
  fi
  exit "$status"
}

validate_paths() {
  if [[ "$APP_DIR" == *" "* || "$DATA_DIR" == *" "* ]]; then
    echo "程序目录和数据目录不能包含空格。" >&2
    exit 1
  fi
  if [[ "$APP_REAL" == "$DATA_REAL" || "$DATA_REAL" == "$APP_REAL"/* || "$APP_REAL" == "$DATA_REAL"/* ]]; then
    echo "程序目录和数据目录必须分开，且不能互相包含。" >&2
    echo "  程序: $APP_REAL" >&2
    echo "  数据: $DATA_REAL" >&2
    exit 1
  fi
  if [[ -e "$APP_DIR" && ! -d "$APP_DIR" ]]; then
    echo "程序路径不是目录: $APP_DIR" >&2
    exit 1
  fi
  if [[ -e "$DATA_DIR" && ! -d "$DATA_DIR" ]]; then
    echo "数据路径不是目录: $DATA_DIR" >&2
    exit 1
  fi
}

require_tools() {
  local cmd
  for cmd in pnpm cargo curl systemctl install fuser; do
    if ! command -v "$cmd" >/dev/null 2>&1; then
      echo "缺少命令: ${cmd}。未停止服务，也未改动数据库。" >&2
      exit 1
    fi
  done
}

db_busy() {
  local files=() src
  mapfile -t files < <(list_sqlite_files "$APP_DIR")
  for src in "${files[@]}"; do
    if fuser -- "$src" >/dev/null 2>&1; then
      echo "停服务后数据库仍被占用，未迁移: $src" >&2
      return 0
    fi
  done
  return 1
}

main() {
  local bin_path attempt
  if [[ "${DEPLOY_RESET_DB:-0}" == "1" ]]; then
    echo "本机部署拒绝清库。DEPLOY_RESET_DB=1 已退出，未改动任何文件。" >&2
    exit 1
  fi

  validate_paths
  trap cleanup EXIT

  if [[ -f "${HOME}/.cargo/env" ]]; then
    # shellcheck disable=SC1091
    source "${HOME}/.cargo/env"
  fi
  require_tools

  echo "==> 构建 Web（含工作区依赖）"
  (cd "$ROOT_DIR" && pnpm --filter "@goosefs/web..." build)

  echo "==> 编译 API"
  (cd "$ROOT_DIR" && cargo build --release --manifest-path crates/api/Cargo.toml)

  bin_path="${ROOT_DIR}/target/release/${BIN_NAME}"
  if [[ ! -x "$bin_path" ]]; then
    echo "未找到二进制: $bin_path" >&2
    exit 1
  fi
  if [[ ! -d "${ROOT_DIR}/apps/web/dist" ]]; then
    echo "未找到前端产物: ${ROOT_DIR}/apps/web/dist" >&2
    exit 1
  fi

  STAGE="$(mktemp -d /tmp/goosefs-deploy.XXXXXX)"
  echo "==> 暂存构建产物"
  cp -a "$bin_path" "$STAGE/$BIN_NAME"
  cp -a "${ROOT_DIR}/apps/web/dist" "$STAGE/dist"

  mkdir -p "$DATA_DIR"
  chmod 700 "$DATA_DIR"
  assert_can_migrate

  if systemctl is-active --quiet "$SERVICE_NAME"; then
    echo "==> 停止 ${SERVICE_NAME}"
    STOPPED=1
    systemctl stop "$SERVICE_NAME"
  else
    echo "==> ${SERVICE_NAME} 未在运行"
  fi

  if db_busy; then
    exit 1
  fi
  assert_can_migrate
  migrate_db

  echo "==> 替换二进制和页面"
  mkdir -p "$APP_DIR/apps/web"
  if [[ -f "$APP_DIR/$BIN_NAME" ]]; then
    cp -a "$APP_DIR/$BIN_NAME" "$STAGE/bin.prev"
    HAD_BIN=1
  fi
  if [[ -d "$APP_DIR/apps/web/dist" ]]; then
    mv -- "$APP_DIR/apps/web/dist" "$STAGE/dist.prev"
    HAD_DIST=1
  fi
  SWAPPED=1
  install -m 755 "$STAGE/$BIN_NAME" "$APP_DIR/$BIN_NAME"
  cp -a "$STAGE/dist" "$APP_DIR/apps/web/dist"

  echo "==> 写入 systemd（数据库 ${DB_FILE}）"
  if [[ -f "$UNIT_PATH" ]]; then
    cp -a "$UNIT_PATH" "$STAGE/unit.prev"
    HAD_UNIT=1
  fi
  cat >"$UNIT_PATH" <<UNIT
[Unit]
Description=GooseFS personal workbench (dev machine)
After=network.target

[Service]
Type=simple
WorkingDirectory=${APP_DIR}
Environment=PORT=${APP_PORT}
Environment=DATABASE_PATH=${DB_FILE}
Environment=WEB_DIST=${APP_DIR}/apps/web/dist
EnvironmentFile=-/root/working/sqlite/goosefs.env
ExecStart=${APP_DIR}/${BIN_NAME}
Restart=on-failure
RestartSec=3
User=root

[Install]
WantedBy=multi-user.target
UNIT
  UNIT_WRITTEN=1
  systemctl daemon-reload
  systemctl enable "$SERVICE_NAME"
  STARTED=1
  systemctl restart "$SERVICE_NAME"

  echo "==> 健康检查"
  for attempt in 1 2 3 4 5 6 7 8 9 10; do
    if curl -sf "http://127.0.0.1:${APP_PORT}/api/v1/health" >/dev/null; then
      break
    fi
    if [[ "$attempt" -eq 10 ]]; then
      echo "健康检查失败: http://127.0.0.1:${APP_PORT}/api/v1/health" >&2
      exit 1
    fi
    sleep 0.5
  done

  echo "==> 部署完成"
  echo "进程: ${APP_DIR}/${BIN_NAME}"
  echo "页面: ${APP_DIR}/apps/web/dist"
  if [[ -f "$DB_FILE" ]]; then
    echo "数据库: ${DB_FILE} ($(du -h "$DB_FILE" | awk '{print $1}'))"
  else
    echo "数据库: 首次访问时创建 ${DB_FILE}"
  fi
  if [[ -f "$LEGACY_DB" && -f "$DB_FILE" ]]; then
    echo "程序目录和数据目录都有主库。服务使用 ${DB_FILE}。未删除任何文件。" >&2
  fi
  echo "健康检查: http://127.0.0.1:${APP_PORT}/api/v1/health"
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  main "$@"
fi
