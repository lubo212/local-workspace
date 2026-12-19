# Agent 记忆索引

本仓库是 GooseFS **个人工作台**（单人、轻量、中文 UI）。其他模型或普通 Chat 先读本文件，再按需打开 `docs/agent-memory/`。产品能力与本地命令见 `README.md`。

这些文件是可复用偏好和上线规则，整理自 2026-11-28 的工作台记忆。不要把过程稿、密钥或 VPS 密码写进本仓库。

## 关键偏好（摘要）

- **单人**：忽略团队协作、角色和权限。现阶段一个默认工作区，多工作区以后再说。
- **文案**：产品界面一律中文。身份字段是 `account` 字符串，不是邮箱。
- **Plane 参考**：布局和信息架构学 [makeplane/plane](https://github.com/makeplane/plane)（侧栏 + 主区、项目/任务），但比 Plane 轻很多。图标用 Lucide 或自绘 SVG，不依赖 `@makeplane/propel`。视觉用 ShadeUI（`@shadeui/ui`），不用 Plane 的 `#006399`。
- **看板**：五列「积压 / 待办 / 进行中 / 完毕 / 取消」。v1 只要看板和日历，先不做列表视图。
- **日记**：「我的日记」与任务描述分开。存储可以一天多行；界面按日收成一篇可折叠文章，底部作曲区，默认折叠。
- **数据**：体验本地优先，真相在远程 API（前后端分离，方便桌面和手机同步）。数据库是轻量 VPS 上的 SQLite，不是 PostgreSQL。
- **后台只写 Rust**：API、鉴权、迁移、校验、逾期和任务规则只改 `crates/api`。拉起本机命令行的进程是 `crates/agentd`（二进制 `goosefs-agent`），不进 API 进程，也不直接打开 SQLite。`apps/api` 已不再作为运行时；不要往 TypeScript API 加功能。前端仍是 TypeScript，`apps/web` 和 `packages/types` 照常改。
- **本机智能体**：运行时、智能体、守护进程分开。第一版只执行本机 `codebuddy`。概念和命令见 [docs/agent-memory/preferences.md](docs/agent-memory/preferences.md)。不要把令牌或密码写进仓库。
- **部署保库**：VPS 重新部署默认保留 `/var/lib/goosefs/workbench.sqlite`，只有显式 `DEPLOY_RESET_DB=1` 才清库。开发机脚本 `scripts/deploy-local.sh` 不删除 sqlite，见到 `DEPLOY_RESET_DB=1` 直接退出。
- **开发机**：`bollu-any7.devcloud.woa.com:36000`，用户 `root`，密钥免密已验证。本机工作台程序在 `/root/working/workerspace`，库在 `/root/working/sqlite`。公网数据机仍是 VPS `124.222.242.120`。
- **沙盒根路径**：以后新开的聊天、草稿、小队、ACP 和同类工作空间、沙盒，都放在 `/agentdrive/Anydev/bollu/workspace` 下面。项目工作路径、SQLite 和部署目录保持原处。
- **交付**：用户说做完就连续做完，不必逐步确认；大改在用户没说做完时先讨论。宣称完成前必须走过上线硬卡。引入新概念时先解释概念，再给选项。文档留在本仓库，不推 Notion。

## 文件

| 路径 | 何时读 |
|------|--------|
| [docs/agent-memory/preferences.md](docs/agent-memory/preferences.md) | 做功能、文案、数据、部署，或本机智能体时 |
| [docs/agent-memory/dev-machine.md](docs/agent-memory/dev-machine.md) | 登录开发机，或区分开发机和数据机时 |
| [docs/agent-memory/ship-gates-plane-like.md](docs/agent-memory/ship-gates-plane-like.md) | 看板、抽屉、标签、日期、表单，或部署到真实数据之前 |
| [docs/agent-memory/ship-checklist-crud-ui.md](docs/agent-memory/ship-checklist-crud-ui.md) | 合 main，或部署到用户会填真实数据的环境之前 |
| [docs/agent-memory/ui-repo-parse.md](docs/agent-memory/ui-repo-parse.md) | 深读 Plane 或其他参考仓 UI 时 |

## Plane 结构快照（摘要）

只读浅克隆，不提交进本仓库（`.gitignore` 的 `refs/`）。2026-11-28 索引时：`refs/plane`，HEAD `723bb17`，约 102M。主 UI 是 `apps/web`（React Router + Vite，pnpm + Turborepo）。工作区壳是 sidebar + main。看板在 `/:workspaceSlug/projects/:projectId/issues`，经 `ProjectLayoutRoot` 到看板，再用 `IssuePeekOverview` 看详情。

深读只打开对照表点名的文件：看板入口、列尾创建与确认、整卡点击、日期、优先级、标签、删除与列表刷新。不要把大段源码贴进对话。

## 2026-11-28 复盘（摘要）

首轮上线只证明「能跑」。用户实测后补上的是真实点击和数据安全：整块日期控件可点、列尾「+ 新工作项」进右侧抽屉且底部「确定」才创建、整卡打开详情、删除后列表刷新、新建项目立刻出现在侧栏、标签有管理页且按 id 绑存量、空标题和非法日期必须可见地拦住、优先级是图标加中文、「随手记」改成「我的日记」并按日聚合、部署默认留库。

这些已经收进上线硬卡和清单。只改一次代码、不回写 `docs/agent-memory/` 里的原则，不算复盘完成。
