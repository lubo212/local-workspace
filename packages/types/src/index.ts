import { z } from "zod";

export * from "./enums.js";
export * from "./dto.js";
export * from "./time.js";

export const ApiErrorSchema = z.object({
  error: z.object({
    code: z.string(),
    message: z.string(),
    details: z.unknown().optional(),
  }),
});
export type ApiError = z.infer<typeof ApiErrorSchema>;

/** UI 文案约定：产品界面一律中文 */
export const UI_COPY = {
  productName: "个人工作台",
  brandWordmark: "Goose",
  defaultWorkspace: "默认工作区",
  /** 与 Lucide Plus 搭配，勿再带文字 “+” */
  newWorkItem: "新工作项",
  board: "看板",
  calendar: "日历",
  journal: "我的日记",
  projects: "项目",
  settings: "设置",
  agents: "智能体",
  skills: "Skill 管理",
  mcp: "MCP 管理",
  runtimes: "运行时",
  assignTo: "交给",
  assignSelf: "自己",
  localMachine: "本机",
  issueDaemonToken: "生成本机令牌",
  labels: "标签",
  activity: "活动",
  comments: "评论",
  all: "全部",
  status: "状态",
  priority: "优先级",
  startDate: "开始日期",
  dueDate: "到期日",
  edited: "已编辑",
  today: "今天",
  overview: "概览",
  confirm: "确定",
  deleteProject: "删除项目",
  deleteTask: "删除工作项",
  reply: "回复",
  edit: "编辑",
  delete: "删除",
  save: "保存",
  cancel: "取消",
  sendComment: "发表评论",
  commentPlaceholder: "写一条评论…（支持 Markdown）",
  agentCommentPlaceholder: "写一条评论，智能体会在同一场会话里接着做…",
  agentSessionHint: "这条工作项共用一场会话。评论会让智能体接着做，不会另开一场。",
  noActivity: "暂无活动",
  noComments: "暂无评论",
  login: "登录",
  logout: "退出登录",
  account: "账号",
  password: "密码",
  filterLabels: "标签筛选",
  filterOverdue: "仅逾期",
  clearFilters: "清除筛选",
  qaTitle: "聊天",
  qaEmpty: "有什么可以帮你？",
  qaAwaitingOutput: "等待智能体输出…",
  qaWaiting: "等待智能体接收",
  qaBusy: "上一轮回复结束后即可发送",
  qaSend: "发送",
  qaPlaceholder: "输入问题…",
  qaNeedAgent: "还没有名为「聊天框」的智能体。选一个在线运行时创建它，之后都在这一场对话里。",
  qaNoRuntime: "没有在线的运行时。请先在这台机器上执行 goosefs-agent start。",
  qaOffline: "运行时不在线，暂时不能发送。",
  qaCreate: "创建聊天框",
} as const;
