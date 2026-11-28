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
- 禁止 `@makeplane/propel`；Tauri / `/sync` 仍属后续 Phase 8

## 目录

```
apps/web          # React + Vite
apps/api          # Hono REST（生产可托管 web dist）
packages/db       # Drizzle + SQLite
packages/types    # 共享类型 / 文案
packages/ui       # 设计令牌
scripts/deploy-vps.sh
```

## 本地开发

```bash
pnpm install
pnpm build
DATABASE_PATH=./tmp/workbench.sqlite pnpm db:migrate   # 可选；API 启动也会 migrate+seed

# 终端 1
pnpm --filter @goosefs/api dev
# → http://localhost:8787/api/v1/health

# 终端 2
pnpm --filter @goosefs/web dev
# → http://localhost:5173 （/api 代理到 8787）
```

## 生产一键（本机进程）

```bash
pnpm build
DATABASE_PATH=/var/lib/goosefs/workbench.sqlite \
WEB_DIST="$PWD/apps/web/dist" \
PORT=8787 \
node apps/api/dist/index.js
```

VPS 部署见仓库 `scripts/deploy-vps.sh` 与 Project store `docs/deploy.md`（不含密码）。

```bash
DEPLOY_HOST=… DEPLOY_USER=root DEPLOY_PASS='…' ./scripts/deploy-vps.sh
# 默认保留 /var/lib/goosefs/workbench.sqlite；清库才加：DEPLOY_RESET_DB=1
```

## 约定

- UI 文案中文；账号字段 `account`
- 不提交 `.sqlite` / `refs/plane` / 部署密码
