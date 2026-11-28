# 个人工作台（goosefs）

轻量单人工作台。UI/信息架构参考 Plane（侧栏 + 主区），去掉协作与权限；远端真相源为 SQLite。

## 当前状态

- **Phase 0**：monorepo / SQLite / API 空壳 — 已合入
- **Phase 1**：应用壳（侧栏 + 主区 + 中文占位路由）— 本分支

## 目录

```
apps/web          # 前端（Plane-light 壳）
apps/api          # REST API
packages/db       # Drizzle schema + migrations
packages/types    # 共享类型与 UI 文案
packages/ui       # 设计令牌（Plane light #006399）
packages/config   # tsconfig 预设
```

## 开发

要求：Node ≥ 20、pnpm 9。

```bash
pnpm install
pnpm typecheck
pnpm build

# 生成临时 SQLite 并跑迁移
DATABASE_PATH=./tmp/workbench.sqlite pnpm db:migrate

# API
pnpm --filter @goosefs/api dev
# → http://localhost:8787/api/v1/health
# → http://localhost:8787/api/docs

# Web 壳（Phase 1）
pnpm --filter @goosefs/web dev
# → http://localhost:5173
```

### Phase 1 可演示路径

| 路由 | 说明 |
|------|------|
| `/` | 品牌概览 + 默认工作区入口 |
| `/projects` | 项目列表占位 |
| `/projects/:id/board` | 面包屑 + 看板/日历切换 + 五列预览条 |
| `/projects/:id/calendar` | 日历视图占位 |
| `/journal` | 随手记当天池占位 |
| `/settings` | 默认工作区 / 外观说明 |

侧栏可折叠（动效 ~220ms）。无 `@makeplane/propel`。

## 看板默认五列

创建工作区时种子插入（`seedBoardColumns`）：

| key | 中文 |
|-----|------|
| backlog | 积压 |
| todo | 待办（新建默认） |
| in_progress | 进行中 |
| done | 完毕 |
| cancelled | 取消 |

## 约定

- 产品 UI 文案一律中文
- 鉴权账号字段为 `account`（非 email）
- 不提交生产 `.sqlite`、不提交 `refs/plane`
- 不依赖 `@makeplane/propel`
- 主题：Plane 默认 light，强调色 `#006399`

## 文档

设计基线在 Project store（非本仓）：`workbench-v1-scope.md`、`workbench-tech-design.md`、`workbench-db-schema.md`。
