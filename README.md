# 个人工作台（goosefs）

轻量单人工作台。UI/信息架构参考 Plane（侧栏 + 主区），去掉协作与权限；远端真相源为 SQLite。

## Phase 0 状态

工程骨架已就绪：

- TypeScript monorepo（pnpm + Turborepo）
- `apps/web`：React + Vite 占位壳（中文文案；Plane light `#006399`）
- `apps/api`：Hono + OpenAPI 空壳
- `packages/db`：Drizzle + better-sqlite3 全量表结构与可跑迁移
- `packages/types`：共享枚举 / zod / 中文文案
- `packages/ui`：主题 tokens（禁止 `@makeplane/propel`）

## 目录

```
apps/web          # 前端
apps/api          # REST API
packages/db       # Drizzle schema + migrations
packages/types    # 共享类型与 UI 文案
packages/ui       # 设计令牌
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

# Web
pnpm --filter @goosefs/web dev
# → http://localhost:5173
```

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

## 文档

设计基线在 Project store（非本仓）：`workbench-v1-scope.md`、`workbench-tech-design.md`、`workbench-db-schema.md`。
