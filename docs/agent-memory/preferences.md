# 个人工作台偏好

整理日期：2026-11-28。与 `AGENTS.md` 重复的只保留这里的可执行细节。宣称 Plane-like / CRUD 工作做完之前，先过 [ship-gates-plane-like.md](ship-gates-plane-like.md) 和 [ship-checklist-crud-ui.md](ship-checklist-crud-ui.md)。深读参考 UI 走 [ui-repo-parse.md](ui-repo-parse.md)：先结构索引，再按短必读清单精读，不要把整仓贴进对话。用户返工必须回写这些文件，不能只留在聊天里。

## 产品范围

- 只有一个人用。忽略团队协作、角色和权限系统。
- 现阶段一个默认工作区；多工作区以后再做。
- 产品界面文案和标签全部用中文。
- 登录身份是 `account` 字符串，不是邮箱。
- 文档放在本仓库（以及 Project 记忆）。用户已拒绝 Notion，不要再推 Notion MCP。
- 引入新概念（例如 agent 路由）时，先解释概念，再给方案选项。

## 交付方式

- 用户说做完：按阶段做完，不必逐步确认，并推到 GitHub 做完整测试。
- 用户没说做完：大改先讨论再实现。
- 2026-11-28 已拍板 Plane-like 的看板、详情和主题，按阶段实现。
- 循环任务可以以后做；v1 可以只显示逾期，不做重复规则。
- 本机智能体已经接上。`task_type` 仍只表示人（`human`）或机器（`agent`），指派用可空的 `tasks.agent_id`。人创建的任务保持 `human`；智能体成功做完后写成 `agent`。

## 参考 Plane 的界面

学 [makeplane/plane](https://github.com/makeplane/plane) 的布局和信息架构（侧栏 + 主区、项目与任务），整体比 Plane 轻很多。

- 图标对齐 Plane 的状态、优先级等语义，用 Lucide 或自绘 SVG。不要依赖 `@makeplane/propel`。
- 视觉用 ShadeUI（`@shadeui/ui`，浅色，中性灰主按钮）。布局仍是侧栏加主区。不要退回 Plane 的 `#006399`，也不要用早期青绿 / 墨绿。
- 任务视图 v1：只有看板和日历，先不做列表。
- 看板列（工作区默认，五态）：积压、待办、进行中、完毕、取消。不是旧的待办 / 进行中 / 完成三列。
- 改状态：看板拖拽，以及点击状态控件（Plane 式）。
- 看板顶栏是面包屑路径，不要在顶部放「+ 任务」按钮。
- 「+ 新工作项」是每一列末尾的一行，样子像卡片但不可拖。点击后打开右侧创建面板，底部「确定」才创建。不要用列内输入框。
- 列内任务多时竖向滚动。列有最小宽度，放不下时看板横向滚动。
- 任务详情（Plane 式）：状态、优先级、开始日期、到期日期；下面是活动流水和评论。
- 优先级同时显示图标和中文，禁止只有图标。
- 工作区标签：单人、无权限系统。必须有管理界面（增删改）。改名、改色通过标签 id 作用到已有任务。删除标签时解开所有工作项上的关联。

## 日期、完成与流水

- 创建和更新时，到期日必须 ≥ 开始日期，否则拦住并提示，焦点标红。同一天可以。只填一侧可以。
- 逾期：到期日的日历日（Asia/Shanghai）严格早于今天。到期日是今天不算逾期。
- 进入「完毕」必须写下 `completed_at`。离开「完毕」时清掉。已经是完毕且时间已在，不要刷新这个时间。
- 活动流水：状态、优先级、日期、标题、描述、标签等每次字段更新都追加记录，只追加不改历史。
- 工作项详情下的评论：对齐 Plane（富文本、一层回复、反应、作者可编删）。列表从旧到新。

## 我的日记

- 产品名是「我的日记」，不是内部叫法。它和任务描述不是一回事。
- 存储可以一天多行。界面收成一天一篇可展开的文章（时间戳 + 正文）。
- 底部作曲区，宽度和高度大约是早期卡片输入的 2 倍。默认折叠。

## 本机智能体

三个概念：

- **运行时**：这台机器上一个已经装好的命令行。登记后出现在「智能体」页，带在线或离线。超过 90 秒没有心跳就显示离线，不删这一行。
- **智能体**：一个名字加一段行为说明，绑到一个运行时。看板把它当成可以「交给」的人。说明会在认领时送给命令行；没有说明也可以。
- **本机守护进程**：`goosefs-agent`。它不打开数据库，也不代表某一个账号。运行时和智能体所有账号都能看见，也能把各自工作区里的任务交给它们。进程只通过 API 登记、心跳、认领，并在 `~/.goosefs-agent/work/<任务 id>` 里执行命令行。

第一版只真正执行 `codebuddy`。其它探测到的命令行可以登记为在线，但领到任务会立刻失败，评论写「这个运行时还不能执行」。失败留在「进行中」，上一次运行结束后可以再领。成功则进入「完毕」，写 `completed_at`，并把 `task_type` 改成 `agent`。

侧栏「智能体」下方是同级的「聊天」页，复用 assistant-ui 的会话布局、消息视口和 Markdown。会话主键固定，消息留在这场对话里。执行它的智能体名字是「聊天框」；没有这个名字时，在聊天页选一个在线运行时创建。等待接收和正在回复时可以编辑草稿，前端和 API 都拒绝发送，结束后才能提交下一条。思考、工具和正文随 ACP 片段更新。运行中的思考与工具默认展开，结束后默认收起，手动选择优先。

同一条任务共用一场 `codebuddy` 会话。第一次领取写入 `tasks.cli_session_id`，执行时用 `--session-id`。失败后再次领取，或人在评论里补充之后，用 `--resume` 接回这场会话。智能体自己写下的完成评论不会再次触发。运行过程中或完成后如果还有人的评论，成功也不停在「完毕」，而是回到「待办」，下一轮继续同一场会话。

命令（不要把令牌或密码写进仓库）：

```
goosefs-agent login --server http://127.0.0.1:8787
goosefs-agent start
goosefs-agent status
goosefs-agent stop
```

`login` 只提交服务器地址，换一枚机器令牌，写进 `~/.goosefs-agent/config.json`。不需要账号。设置页也可以签发令牌，明文只显示一次，复制 `goosefs-agent login --server <地址> --token <令牌>`。`daemon_id` 第一次生成后固定，重复登记仍是同一台机器。`start` 默认后台；`--foreground` 打在当前终端。探测名单是 `codebuddy`、`claude`、`cursor-agent`、`grok`、`tcodex`。执行 `codebuddy` 时用它自己的登录，不用 `--dangerously-skip-permissions`。追加行为说明用 `--append-system-prompt`（当前安装的 codebuddy 没有 `--append-system-prompt-file`）。

聊天页走 ACP。守护进程领到答疑后拉起 `codebuddy --acp`（不带 `-p`），有 `agents.acp_session_id` 就装回那场，打完这一句再关掉，编号留着。每个账号在 `users.api_credential` 上有一把固定的 UUID 凭证。MCP `goosefs` 注册时把这把凭证放进环境变量 `GOOSEFS_API_CREDENTIAL`，工具 `call` 用它请求 `/api/v1/`。登录令牌和这把凭证都能通过需要登录的接口。登录令牌不进对话，聊天界面也不返回凭证明文。会话恢复时重放的历史更新不进入本轮回复。聊天页没有授权输入，需要授权时这一路自动允许一次。看板认领仍走 `-p`。`goosefs-agent acp --agent <智能体 id>` 仍可单独拉起同一条协议，一个智能体同时一路，整个进程默认最多 8 路。会话编号记在 `agents.acp_session_id`，活着的路数记在 `agents.acp_connection_count`。关闭后编号留着，路数归零；下次接入用 `session/load`。这一路可以单独带 `--mcp <json 文件>` 和 `--skill <目录>`，只在这次 `session/new` 或 `session/load` 里传递，不写进智能体。MCP 进 `mcpServers`，skill 进 `_meta.goosefs.skills`。需要授权时在这次命令里输入 `allow` 或 `reject`，不传 `-y`。进程已经没了但数字还是 1 时，用 `goosefs-agent acp close --agent <id>` 把路数记回 0。

## Skill 和 MCP 管理

「聊天」下方有同级的「Skill 管理」和「MCP 管理」。列表顶部可直接上传 Skill、导入文件夹或导入 MCP 配置，确认后同时保存条目及内容。列表可按名称或描述搜索，每行默认只显示名称，展开后查看描述、复制 ID，或进入详情。详情页按稳定 ID 打开，可编辑和删除。条目保存在默认工作区的 SQLite 中，改名时保留 ID。

Skill 详情可上传文件、导入文件夹或导入 ZIP 格式的 `.zip` / `.skill` 包。Skill 内容保存在 SQLite，包含根目录的 `SKILL.md` 和配套 UTF-8 文本文件，保留相对路径。最多 128 个文件，单文件 1 MiB，合计 8 MiB。导入内容先进入草稿，用户确认保存后生效。MCP 详情可导入或粘贴一个 STDIO 或 Streamable HTTP 连接的 JSON。配置加密写入 SQLite，管理 API 只返回传输类型，替换配置时提交完整的新配置，改名单独保存。备份或迁移 SQLite 时，需同时保管同目录下的 `workbench.sqlite.mcp-key`（写入首份配置时生成）。

后续装载由智能体或工作项显式选择。文件在本期保存于工作台，未来可在运行机按 ID 落盘，例如 `~/.goosefs-agent/skills/<skill-id>/SKILL.md` 和 `~/.goosefs-agent/mcp/<mcp-id>/config.json`。

## 数据、客户端与部署

- 体验是本地优先，但信息在远程 API（前后端分离），以便桌面和手机同步。以后再从本机环境调本地服务。
- 开发机是 `bollu-any7.devcloud.woa.com:36000`（`root`，密钥免密）。数据机仍是 VPS `124.222.242.120`。登录和机器规格见 [dev-machine.md](dev-machine.md)。
- 数据库：轻量 VPS 上的 SQLite，不用 PostgreSQL。
- 重新部署默认保留 `/var/lib/goosefs/workbench.sqlite`。只有 `DEPLOY_RESET_DB=1` 才清库。
- 开发机本机用 `scripts/deploy-local.sh`：程序 `/root/working/workerspace`，库 `/root/working/sqlite/workbench.sqlite`。这个脚本不删除 sqlite；`DEPLOY_RESET_DB=1` 直接退出。
- 客户端：优先桌面快捷入口 / 窗口；手机随后做同步。
