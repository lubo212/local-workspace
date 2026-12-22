# 个人工作台（goosefs）

轻量单人工作台。UI/信息架构参考 Plane（侧栏 + 主区），去掉协作与权限；远端真相源为 SQLite。

## 能力（Web + API）

- 侧栏壳、默认工作区、Plane light `#006399`
- 项目 CRUD、五列看板（积压/待办/进行中/完毕/取消）
- 拖拽 + 状态菜单改状态；列尾「+ 新工作项」开右侧创建抽屉；整卡打开详情；任务树 depth≤5
- 优先级 / 工作区标签 CRUD（设置页；改名改色即时反映；删除解除关联）；详情抽屉（确定 / 删除；活动流水 + Plane 式评论：一层回复 / 反应 / 作者编删）
- 到期日与逾期高亮；看板标签筛选 / 仅逾期；`GET /api/v1/tasks?overdue=true`
- 深链 `/tasks/:id` 打开看板详情抽屉；账号密码登录（Bearer session）
- 日历月视图；我的日记（按日聚合、默认折叠、底部输入）
- 主聊天、草稿、项目聊天和小队房间可以中文听写，识别结果先进入草稿
- 禁止 `@makeplane/propel`；Tauri / `/sync` 仍属后续 Phase 8

## 目录

```
apps/web          # React + Vite
crates/api        # Rust API（Axum，生产托管 web dist）
packages/db       # Drizzle 表结构文本；运行时由 Rust 打开同一份 SQLite
packages/types    # 共享类型 / 文案
packages/ui       # 设计令牌
scripts/deploy-vps.sh
scripts/deploy-local.sh
```

## 本地开发

```bash
pnpm install
pnpm --filter @goosefs/web build   # 可选；只看页面时用 dev

# 终端 1
cargo run --manifest-path crates/api/Cargo.toml
# → http://localhost:8787/api/v1/health
# DATABASE_PATH 默认 tmp/workbench.sqlite
# 聊天附件默认 SHARE_ROOT/chat-attachments/<会话 id>/<附件 id>
# SHARE_ROOT 默认 /agentdrive/Anydev/bollu/share；ATTACHMENT_ROOT 可直接指定附件根

# 终端 2
pnpm --filter @goosefs/web dev
# → http://localhost:5173 （/api 代理到 8787）
```

## 生产一键（本机进程）

```bash
pnpm --filter @goosefs/web build
cargo build --release --manifest-path crates/api/Cargo.toml
DATABASE_PATH=/var/lib/goosefs/workbench.sqlite \
WEB_DIST="$PWD/apps/web/dist" \
PORT=8787 \
./crates/api/target/release/goosefs-api
```

VPS 是 `124.222.242.120`。部署见 `scripts/deploy-vps.sh` 与 [docs/deploy.md](docs/deploy.md)（不含密码）。

```bash
DEPLOY_HOST=124.222.242.120 DEPLOY_USER=root DEPLOY_PASS='…' ./scripts/deploy-vps.sh
# 默认保留 /var/lib/goosefs/workbench.sqlite；清库才加：DEPLOY_RESET_DB=1
```

## 开发机一键

在开发机上执行。程序在 `/root/working/workerspace`，库在 `/root/working/sqlite/workbench.sqlite`。`scripts/deploy-local.sh` 不删除 sqlite。库还在程序目录、且目标目录没有主库时，同盘改名迁过去。两边都已有主库时中止。`DEPLOY_RESET_DB=1` 直接退出。

```bash
./scripts/deploy-local.sh
```

## 约定

- UI 文案中文；账号字段 `account`
- 不提交 `.sqlite` / `refs/plane` / 部署密码
