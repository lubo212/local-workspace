# UI 参考仓解析：先索引，再按需深读

目标可以是深读，但禁止整仓漫游式深读。标准路径：先做结构索引，再按索引精读源码。

本仓的 Plane 快照摘要在 [AGENTS.md](../../AGENTS.md)。产品要学什么见 [preferences.md](preferences.md)。实现前的对照表进 [ship-gates-plane-like.md](ship-gates-plane-like.md)。

## 目标

1. 浅克隆参考仓，只读。
2. **阶段 A**：廉价结构索引（路由、壳、组件树、关键符号），产出短对照表。
3. **阶段 B**：只打开对照表点名的文件，读交互、状态和确认语义。
4. 宿主仓 git 保持干净。不提交参考仓副本。

## 两段式（省 token 的深读）

| 阶段 | 做什么 | 禁止 |
|------|--------|------|
| A. 索引 | 用结构脚本或 ripgrep 做符号表；写出短地图；列出必读文件，建议 15–40 个 | 把大文件贴进对话；没有索引就广读 |
| B. 精读 | 按必读清单读源码。每个文件记下：行为、命中区、确认与校验、可移植点 | 再扫无关 package；重复打开同一文件 |
| C. 对照 | 写成「参考行为 \| 本仓计划」短表，并放进上线硬卡 | 用长散文代替对照表 |

深读预算默认花在 B。A 只买地图。用户要可行方案时，方案必须引用 B 的文件路径和结论，不能停在 A。

## 克隆

```bash
# 放在宿主仓的 refs/ 下。本仓 .gitignore 已忽略 refs/
DEST=refs/<name>

# 浅克隆。SSH 失败再用 HTTPS
git clone --depth 1 git@github.com:<org>/<repo>.git "$DEST" \
  || git clone --depth 1 https://github.com/<org>/<repo>.git "$DEST"
```

- `$DEST` 只读。不在参考仓里改文件、不提交。
- 不要把 vendor 树放进 PR，除非用户明确要求。

2026-11-28 的 Plane 索引：`refs/plane`，浅克隆，HEAD `723bb17`。主应用 `apps/web`（React Router + Vite）。工作区壳是 sidebar + main。看板路由 `/:workspaceSlug/projects/:projectId/issues`。设计系统是已发布的 `@makeplane/propel`，本仓不要依赖它。

## 索引记什么

记结构，不记大段正文。

| 区域 | 怎么找 |
|------|--------|
| Monorepo | `apps/*`、`packages/*`、workspace 文件（`pnpm-workspace.yaml` / turbo / nx） |
| Web 前端 | 优先有 `components/`，且能看出 React Router / Next / Vite 的应用 |
| 路由 / 页面 | `app/**/page.tsx`（及 `layout.tsx`）；也看 `app/routes*.ts` 里的 `route("…")` |
| 布局壳 | `layouts/`、`*sidebar*`、`*header*`、workspace / auth 包裹 |
| 功能区 | 顶层 `components/<feature>/` 和 store 名字 |
| 约定 | 文件路由还是显式配置；设计系统包在哪 |

不要粘贴大文件、整份组件源码、lockfile 或 `node_modules`。

Project Agent Store 里若有 `scripts/parse-ui-repo.py`，可以用它产出 `ui-map.json`、`ui-map.md` 和一份很小的 index。脚本不在本 Git 仓库里，没有它就用目录 listing 和 ripgrep 做同样的索引。解析产物默认留在本地或 Project 记忆，不要提交进本仓。

## 必读清单怎么从索引里长出来

从地图里挑，不凭感觉：

1. 壳：sidebar、header、layout
2. 创建入口和确认（列尾 trigger、抽屉底部按钮）
3. 卡片或行的点击，以及拖拽边界
4. 日期、优先级、标签控件
5. 删除，以及列表刷新路径

Plane 上这五类的起点（都在 `refs/plane/` 下，路径相对 `apps/web`）：

| 关注点 | 从这里开始 |
|--------|------------|
| 看板入口 | issues 列表页 → `issue-layouts/roots/project-layout-root.tsx` → `kanban/roots/project-root.tsx` |
| 创建 | `issue-layouts/quick-add/`（root、kanban button、kanban form）和 `issue-modal/` |
| 整卡点击 | `kanban/block.tsx` → peek overview 的 root / view / properties |
| 日期 | issue properties、`detail-meta-row`、blocks 里的 date select |
| 优先级 | `dropdowns/priority/priority-select.tsx` 与 blocks 里的对应控件 |
| 标签 | issue properties 的 labels、`dropdowns/label/label-select.tsx` |
| 删除 | `delete-issue-modal.tsx`、归档弹窗、看板删除落区、项目 issue 快捷菜单 |

每个必读文件读完写 3–6 行笔记。实现时只吃笔记和对照表，不要重新解析整仓。

## 给用户看的摘要保持短

1. 克隆路径和 SHA
2. apps / packages
3. 主 web app 和技术栈信号
4. 路由和功能图
5. 壳由什么组成
6. 必读文件清单（阶段 B）
7. 指向 ship gates 的对照表

## 核对

- [ ] 克隆存在，且被宿主忽略
- [ ] 阶段 A 有一份短地图（JSON 或 Markdown）
- [ ] 若用户要方案或深读：阶段 B 有有限文件清单和笔记
- [ ] 对照表存在；没有把整文件倒进对话
- [ ] 没有把参考仓提交进宿主 PR
