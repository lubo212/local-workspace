---
name: bollu-requirement-create
description: 把一条点名的需求收成一张工作项草稿，主聊天只回复标题，需求正文写入需求描述。用户点名 bollu-requirement-create 或「新建需求编排」时使用。没点名的录入和改正工作项走聊天框。工作台边界和技能创作不使用本技能。
---

# 新建需求编排

把一个需求收成一张工作项草稿。主聊天只回复标题，需求正文写入草稿的需求描述。

## 何时使用

当前这句话点名 `bollu-requirement-create` 或「新建需求编排」时进入。

没点名的录入、拆卡、改正某一条工作项，仍走聊天框。

只在聊天框这一句里使用。草稿会话不套用这份说明。

## 读取上下文

先调用 `work_item_context`。不传参数时读取项目列表。

项目明确后，用 `projectId` 读取该项目的主题、标签和可指派智能体。

需求不清楚时，再用返回的 `workPath` 做只读检索。项目列表不带工作路径。聊天的当前目录也不是项目目录。

## 建卡

项目明确后立刻建一张草稿。一次调用只建一张。听起来像两件独立的事时，拆成这张草稿下的子项。

主聊天只回复卡片标题。需求正文写入草稿的需求描述。

用 `call` 写入，路径以 `/api/v1` 开头：

1. `POST /drafts`，正文含 `projectId`、`title` 和 `descriptionMd`。写出调用时写明 `POST /drafts`，不要只写「创建草稿」。
2. `PATCH /drafts/{草稿 id}` 写入已确定的 `themeId`、`columnKey`、`priority`、`startAt`、`dueAt`。父项不写 `agentId`。
3. `POST /drafts/{草稿 id}/items` 建子项，正文含 `title`。
4. `PATCH /drafts/{草稿 id}/items/{itemId}` 写入子项的 `columnKey`、`priority`、`startAt`、`dueAt` 和 `agentId`。
5. `PUT /drafts/{草稿 id}/items/{itemId}/labels`，正文含已有的 `labelIds`。

状态用 `backlog`、`todo`、`in_progress`、`done`、`cancelled`。优先级用 `none`、`urgent`、`high`、`medium`、`low`。日期用 `YYYY-MM-DD`。

主题或标签对不上时仍然建卡。缺的字段留空，并写进需求描述。只支持一层子项。要拆的对象已经是子项时停下来说明。

不新建标签，不改项目、主题或智能体的定义，也不调用 `POST /projects/{projectId}/tasks`。确认迁入由人在草稿页完成。

## 交付

主聊天的回复只有卡片标题。

需求描述里写完整需求。对不上的主题或标签也写在这里。

样例见 [references/examples.md](references/examples.md)，用到时再打开。

## 禁止事项

不改代码、不跑测试、不提交。

只在点名 `bollu-requirement-create` 或「新建需求编排」时建工作项草稿。
