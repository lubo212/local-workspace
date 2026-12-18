# 业界样本

这些地址用来找步骤形状。不把仓库克隆进本仓库，不把索引库挂到智能体上，也不把它们的工具或第二套记忆写进新技能。

引用某一个样本前，打开它的 `SKILL.md` 或 README，核对它实际做什么。下表是检索入口，不是质量排名。

## 技能

| 样本 | 打开它的时机 | 可以借的 | 留在外面的 |
| --- | --- | --- | --- |
| [anthropics/skills](https://github.com/anthropics/skills) 的 skill-creator、doc-coauthoring | 要分层写技能，或要反复追问 | 元数据、正文、按需参考；先倾倒上下文再编号提问 | Claude 专用的评测查看器和自动触发措辞 |
| [obra/superpowers](https://github.com/obra/superpowers) | 技能是一条研发流程 | 澄清、计划、测试、审查的顺序 | 整套英文工程技能 |
| [mattpocock/skills](https://github.com/mattpocock/skills) | 技能服务日常改代码 | 贴近一次真实改动的步骤 | 与工作台归类无关的 TypeScript 习惯 |
| [forrestchang/andrej-karpathy-skills](https://github.com/forrestchang/andrej-karpathy-skills) | 技能会改已有文件 | 先读现状、少改、只动该动的部分 | 把它当成常驻挂载 |
| [addyosmani/agent-skills](https://github.com/addyosmani/agent-skills) | 技能要设质量门 | 完成前的检查项 | 与本仓库无关的发布流程 |
| [microsoft/skills](https://github.com/microsoft/skills) | 技能变长 | 按需加载，避免把全部说明塞进每一句 | 整包领域知识 |
| [coreyhaines31/marketingskills](https://github.com/coreyhaines31/marketingskills) | 多条技能要共享同一份背景 | 背景放在一处，技能去读它 | 营销技能本身。本仓库的共享背景是工作台字段 |
| [ComposioHQ/awesome-claude-skills](https://github.com/ComposioHQ/awesome-claude-skills)、[VoltAgent/awesome-agent-skills](https://github.com/VoltAgent/awesome-agent-skills) | 只知道关键词，还没有样本 | 用关键词找下一条具体技能 | 索引本身，以及未读过正文就推荐 |

[nextlevelbuilder/ui-ux-pro-max-skill](https://github.com/nextlevelbuilder/ui-ux-pro-max-skill) 只在技能确实要约束界面生成时再打开。

## MCP

工作台聊天已经有 `goosefs`：`work_item_context` 读项目、主题、标签和智能体，`call` 调 `/api/v1/`。新 MCP 只在这两样表达不了、或裸调用容易误写时才建议。

| 样本 | 只在这种需求下提起 | 默认不建议的原因 |
| --- | --- | --- |
| [modelcontextprotocol/servers](https://github.com/modelcontextprotocol/servers) | 要理解 MCP 的基本形态 | 其中的 Memory 会变成第二套记忆 |
| [upstash/context7](https://github.com/upstash/context7) | 编码时要查库的当前文档 | 项目管理用不到 |
| [ChromeDevTools/chrome-devtools-mcp](https://github.com/ChromeDevTools/chrome-devtools-mcp)、[microsoft/playwright-mcp](https://github.com/microsoft/playwright-mcp) | 技能要操作或测试网页 | 先确认现有浏览器核对不够用 |
| [github/github-mcp-server](https://github.com/github/github-mcp-server) | 技能要搜索代码、Issue 或 PR | 先确认 `call` 或本机 git 不够用 |
| [oraios/serena](https://github.com/oraios/serena) | 技能要在大仓库里做语义改动 | 执行智能体已有自己的运行方式 |
| [punkpeye/awesome-mcp-servers](https://github.com/punkpeye/awesome-mcp-servers) | 只有关键词 | 目录不安装 |
| [DeusData/codebase-memory-mcp](https://github.com/DeusData/codebase-memory-mcp)、[googleapis/genai-toolbox](https://github.com/googleapis/genai-toolbox)、[czlonkowski/n8n-mcp](https://github.com/czlonkowski/n8n-mcp) | 用户明确点名 | 直连数据库、代码图谱或 n8n 会绕过工作台接口 |

## 元技能只取方法

| 来源 | 取用的方法 | 不在本机执行的部分 |
| --- | --- | --- |
| anthropics/skills 的 skill-creator | 先定结果和触发，再写短正文，用真实原话做测试 | 它的评测查看器和打包脚本 |
| [rolling-codes/better-skill-creator](https://github.com/rolling-codes/better-skill-creator) | 描述写第三人称；同时准备应该触发和不该触发的原话；没有对照就不说「变好了」 | `bsc.py`、自动打分和 Claude Code 插件 |
| [exiao/meta-skills 的 skill-improver](https://github.com/exiao/meta-skills/tree/main/skill-improver) | 先定是否题和黄金用例，先跑基线，一次改一处，黄金用例退步就丢弃，不覆盖原稿 | 该仓库的仪表盘、Pareto 合并和跨模型循环。`exiao/skill-improver` 这个地址不存在 |

打开样本时记录三行即可：名字、可借用的步骤、不能搬的依赖。不要把样本正文抄进新技能。
