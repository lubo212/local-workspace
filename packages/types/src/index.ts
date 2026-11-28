import { z } from "zod";

export * from "./enums.js";
export * from "./dto.js";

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
} as const;
