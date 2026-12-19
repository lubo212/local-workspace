# 小队模式：设计与变更方案

状态：已实现。打开小队就是和 PM 的聊天。小队任务这次只来自和 PM 的对话。看板这次只自己处理，挂上小队以后再做。

## 已定规则

- 小队必须有一个 PM 智能体。新建时只填名称、说明和 PM。成员由 PM 自己拉。
- 打开小队就是聊天框。人只和 PM 对话。成员的执行和验收由 PM 转述。
- 人在聊天里说话会叫醒 PM。已挂小队、还在验收中的存量卡片继续走完当前小队任务。
- PM 只调度和验收，不执行任务正文。成员执行。
- 成员做完写回结果，再叫醒 PM。PM 验收后，这条任务才算完成。交给小队的看板卡片在验收通过后进入完毕。
- 同一个智能体同时只跑一条小队任务。不同智能体可以同时跑。PM 按最优解派人，不看对方此刻有没有活着的 ACP。
- 小队的 `codebuddy` 和 `grok` 走 ACP。`cursor-agent`、`tcodex` 仍走命令行一次性执行。
- 「聊天框」和「工作项草稿」不能当 PM，也不能当成员。
- 智能体可以关掉「允许 PM 调度」。关掉后不出现在可拉名单，PM 拉人或派活会被拒绝。已经在小队里的成员不会自动移出。
- 工作区初始化就有智能体「PM」。不能改名，不能删除。运行时先是待指定，之后可以选定。职责和挂载可以改。新建小队时默认选它。
- 智能体分成三层，不另存一层字段。必选层是「工作项草稿」和「聊天框」，不能删除，不能改名，也不能改「允许 PM 调度」。PM 不是必选。自由层是不允许 PM 调度、且不是必选的智能体。小队层先是 PM，再加上每一个允许 PM 调度的智能体。
- 小队层有一份共享 Skill 和 MCP 挂载，挂在工作区的小队层上，不挂在某一支小队，也不挂在某一个成员上。派出 PM 或成员时，带上该智能体的个人挂载与这份共享挂载的并集，按编号去重。PM 看到的成员技能也按这份并集列出。
- 每支小队固定一台执行机。PM 和成员必须在这台机器上。本队目录是 `<workRoot>/squads/<小队 id>/`。
- 第一版只用会话软约束：工作目录落到本队 `agents/<智能体 id>/`，每轮提示词最前面自动写入路径约定。界面不展示这些约定。越界不会被操作系统拦住，回合结束后也不巡检。
- 代码区 `/agentdrive/Anydev/bollu/code` 只允许执行 git 命令。共享区 `/agentdrive/Anydev/bollu/share` 公共读写。本队区 `<workRoot>/squads/<小队 id>/` 本队私有读写。其它路径不允许读写。
- 验收、登记、提交授权和合并由使用者自己的 Skill 处理，工作台不再提供导入副本、提交授权和合并申请。

参考：Multica 的名册、空小队和队长派活；CrewAI 的经理挑选成员。不采用 CrewAI 在同一次运行里同步等待成员。

## 概念

**小队**：名字、说明、一个 PM、若干成员。成员可写角色，例如「改前端」。名册本身不执行。

**运行**：一次拉起。有自己的任务、消息和状态。停掉后名册还在，可以再拉起下一次。

**任务**：属于某一次运行。有标题，描述可空。先归小队，PM 派出后才有执行成员。

**待命**：运行已拉起，但没有待处理任务，也没有正在跑的 PM 或成员。

## 状态

运行：

| 状态 | 含义 |
|---|---|
| `standby` | 待命 |
| `running` | 有任务在调度或执行 |
| `stopped` | 人停掉了这次运行 |
| `done` | 全部任务已验收 |

任务：

| 状态 | 含义 |
|---|---|
| `queued` | 已交给小队，等 PM 挑选成员 |
| `assigned` | PM 已点名，等成员认领 |
| `doing` | 成员正在执行 |
| `review` | 成员已交回，等 PM 验收 |
| `accepted` | PM 已验收 |
| `failed` | 成员执行失败，等 PM 改派或留给人 |
| `blocked` | 成员缺前置，等 PM 补背景或先派前置任务 |

```text
拉起
  ├─ 无任务 → standby
  └─ 有任务 → running，任务 queued，叫醒 PM
        → PM 点名成员，任务 assigned，PM 本轮结束
        → 成员认领，任务 doing
        → 成员交回，任务 review，叫醒 PM
        → 成员缺前置，任务 blocked，叫醒 PM
        → PM 验收，任务 accepted
        → 没有未完成任务 → done

standby 中加入任务 → running，叫醒 PM
```

PM 一轮可以派出多名空闲成员，每条任务只点名一人。成员失败时任务停在 `failed`，PM 被叫醒后可以改派。后一条任务依赖前一条时，等前一条验收通过后再派，并把前一条的结果写进背景。

## 独立模块

小队规则不写进 `agents.rs`、`store.rs`、看板任务。新模块只通过现有认领入口被守护进程领走。

| 位置 | 职责 |
|---|---|
| `crates/api/src/squad.rs` | 名册、运行、任务、派发、验收、认领、结束 |
| `crates/api/src/db.rs` | 只建表，不写小队规则 |
| `crates/api/src/http.rs` | 只挂路由，处理函数转到 `squad` |
| `crates/api/src/lib.rs` | `mod squad` |
| `crates/api/src/agents.rs` | `claim` 在项目聊天之后调用 `squad::try_claim`，不再领取看板工作项；`finish` 先交给 `squad::finish_if_squad` |
| `crates/agentd` | 识别 `kind = squad`。工作目录落到 `<workRoot>/squads/<小队 id>/agents/<智能体 id>/`，每轮在提示词最前面注入同一段路径约定。`codebuddy` 和 `grok` 走 ACP |
| `packages/types` | 小队 DTO 和中文文案 |
| `apps/web` | `/squads` 列表和 `/squads/:id` 详情 |

`agents.rs` 只增加这两处转发。看板认领 SQL、评论跟进、项目聊天都不改。

## 数据

新表，不改 `tasks`：

- `squads`：`id`、`workspace_id`、`name`、`description`、`pm_agent_id`、`archived`、`daemon_id`、时间
- `squad_members`：`squad_id`、`agent_id`、`role`
- `squad_runs`：`id`、`squad_id`、`status`、时间
- `squad_tasks`：`id`、`run_id`、`title`、`description`、`status`、`assignee_agent_id`、`arrangement`、`background`、时间
- `squad_messages`：`id`、`run_id`、`task_id`、`author_agent_id`、`body`、时间
- `squad_turns`：一次 PM 或成员认领，对应现有 `task_runs` 的角色，但挂在小队任务或 PM 调度回合上
- `squad_sessions`：小队里每个智能体一场长驻会话。主键是小队加智能体
- `squad_share_files`：存量共享文件记录。共享区现在是 `/agentdrive/Anydev/bollu/share`，公共读写
- `workspace_squad_skills`、`workspace_squad_mcp_servers`：工作区小队层的共享挂载，主键是工作区加 Skill 或 MCP 编号

PM 的调度回合单独记，不占用某一条成员任务。会话挂在小队和智能体上，跨任务、跨同小队的下一次运行都续上。不同小队里同一个智能体的会话不互通。

## 认领与提示

守护进程仍调用现有 `POST /api/v1/daemon/tasks/claim`。小队模块返回的 `kind` 为 `squad`。

PM 被叫醒的条件：运行是 `running`，且存在 `queued`、`review`、`failed` 或 `blocked` 的任务，并且该 PM 当前没有未结束的小队回合。

成员被叫醒的条件：有一条派给自己的 `assigned` 任务，且自己当前没有未结束的回合。

PM 提示包含：小队说明、名册、每名成员的职责和已挂技能、待派任务、待验收任务、已验收结果。成员技能是个人挂载与小队层共享挂载的并集。并写明只调度和验收，派出必须写背景。小队认领的 `run_id` 是 `squad_turns.id`。守护进程按这场认领取 Skill 文件和 MCP 配置时，个人挂载或小队层共享挂载都可以。

成员提示包含：小队名、小队说明、任务标题、描述、背景、PM 的安排。并写明先读共享区，做完把结果写在回复里，不要自行改派。前置不够时写「缺前置：缺什么」。共享区可以公共读写。

工作目录：`<workRoot>/squads/<小队 id>/agents/<智能体 id>/`。守护进程每轮在 prompt 最前面注入同一段路径约定，ACP 续聊也重发。约定是：代码区 `/agentdrive/Anydev/bollu/code` 只允许执行 git 命令；共享区 `/agentdrive/Anydev/bollu/share` 公共读写；本队区本队私有读写；其它路径不允许读写。这些约定不在界面展示。第一版不上 Docker，也不做回合后巡检。存量小队首次启用时，把旧的 `squad-<小队 id>-<智能体 id>` 迁入本队 `agents/<智能体 id>/`。

## PM 怎么派出和验收

看板执行结束时，守护进程只交回一段文本。小队模块从这段文本读取固定行，不靠自由发挥的 @。

派出：

```text
派给：成员名字
任务：任务标题
背景：项目背景和这条任务需要的上下文
安排：这一轮要做的事
```

同一段回复里可以有多组。名字必须是本小队成员，任务必须是本次运行里 `queued`、`failed` 或 `blocked` 的任务。缺背景或对不上就整轮失败，任务保持原状态，消息里留下原文。

验收：

```text
验收通过：任务标题
验收退回：任务标题
原因：一句话
```

退回后任务回到 `queued`，PM 可以再派。没有未完成任务时，运行变为 `done`。

## 接口

人用：

- `GET/PUT /api/v1/squad-layer/mounts`：小队层共享挂载。正文 `{ skillIds, mcpServerIds }`，返回与智能体挂载相同的 `{ skills: [{id,name}], mcpServers: [{id,name}] }`
- `GET/POST /api/v1/squads`
- `GET/PATCH /api/v1/squads/{id}`
- `GET /api/v1/squads/{id}/chat`
- `POST /api/v1/squads/{id}/chat/messages`
- `POST /api/v1/squads/{id}/members`
- `DELETE /api/v1/squads/{id}/members/{agentId}`
- `POST /api/v1/squads/{id}/runs`：拉起。正文可带 `tasks: [{ title, description }]`，空数组表示待命
- `POST /api/v1/squad-runs/{id}/tasks`：待命或运行中追加任务
- `POST /api/v1/squad-runs/{id}/stop`
- `GET /api/v1/squad-runs/{id}`：任务和消息

守护进程继续用现有 claim / finish。

校验失败要返回中文，界面能看见：

- 没有 PM
- PM 或成员是「聊天框」「工作项草稿」
- PM 同时出现在成员里可以，但派发时不能把实现任务派给 PM
- 空标题
- 同一次运行里重名任务
- 已归档小队不能拉起
- 已有一次未结束的运行时，不能再拉起

## 界面

侧栏「智能体」下方增加「小队」。文案全部中文。

- `/squads`：小队列表。空状态可以新建。
- 新建：名称、说明、PM。底部确定才创建。不选成员。
- `/squads/:id`：和 PM 的聊天框。路径约定只进提示词，界面不展示。可以改执行机。
- 看板这次拿掉整个「交给」。工作项只自己处理。
- 归档前确认。

## 变更顺序

1. 表和 `squad.rs`：建名册、拉起、待命、追加任务。先不认领。
2. 认领和结束：PM 挑选成员，成员交回，PM 验收。补 API 测试。
3. `agentd` 识别 `squad` 工作目录。看板和聊天路径保持原样。
4. 类型、OpenAPI、列表页、详情页。
5. 按上线清单手测：空标题拦住、新建后列表立刻出现、待命不加任务时没有任何运行记录。

## 这一期不做

- 子任务
- 成员之间直接交接
- PM 自己执行任务
- 拉起时指定执行人
- 改聊天框、草稿、看板认领规则

## 测试

`crates/api` 内测试覆盖：

- 无任务拉起后状态是待命，claim 领不到小队回合
- 追加任务后 PM 能被领到
- PM 派出后成员能被领到，PM 在成员交回前不会因为同一条任务再次执行它
- 成员交回后 PM 再次被领到
- 验收通过后任务完成；全部完成后运行结束
- 派给非成员、空标题、重复拉起，都被拒绝
- 派出缺少背景被拒绝
- 成员写缺前置后任务停在 blocked，PM 再次被领到
- 同一小队同一智能体续上同一场会话，换小队则另开
- 跨机成员不能加入小队
- 共享区以 `/agentdrive/Anydev/bollu/share` 为准，不再把回合结果扫回 SQLite
- 看板工作项不再被智能体领取
- 必选智能体不能删除，不能改名，也不能改「允许 PM 调度」
- 「聊天框」不能删除，也不能改名
- 小队层共享挂载可以保存和读取
- 小队认领带上共享挂载，守护进程能为小队回合取回共享 Skill 文件和 MCP 配置
