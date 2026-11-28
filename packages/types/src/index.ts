import { z } from "zod";

/** Plane-aligned; UI 文案：无 / 紧急 / 高 / 中 / 低 */
export const TaskPrioritySchema = z.enum([
  "none",
  "urgent",
  "high",
  "medium",
  "low",
]);
export type TaskPriority = z.infer<typeof TaskPrioritySchema>;

export const TASK_PRIORITY_LABELS: Record<TaskPriority, string> = {
  none: "无",
  urgent: "紧急",
  high: "高",
  medium: "中",
  low: "低",
};

/** 看板列稳定 key；展示名见 BOARD_COLUMN_SEED */
export const BoardColumnKeySchema = z.enum([
  "backlog",
  "todo",
  "in_progress",
  "done",
  "cancelled",
]);
export type BoardColumnKey = z.infer<typeof BoardColumnKeySchema>;

export const BOARD_COLUMN_SEED: ReadonlyArray<{
  key: BoardColumnKey;
  name: string;
  sortOrder: number;
}> = [
  { key: "backlog", name: "积压", sortOrder: 0 },
  { key: "todo", name: "待办", sortOrder: 1 },
  { key: "in_progress", name: "进行中", sortOrder: 2 },
  { key: "done", name: "完毕", sortOrder: 3 },
  { key: "cancelled", name: "取消", sortOrder: 4 },
] as const;

export const BOARD_COLUMN_LABELS: Record<BoardColumnKey, string> = {
  backlog: "积压",
  todo: "待办",
  in_progress: "进行中",
  done: "完毕",
  cancelled: "取消",
};

/** 预留 Agent 调度；v1 不消费 */
export const TaskTypeSchema = z.enum(["human", "agent"]);
export type TaskType = z.infer<typeof TaskTypeSchema>;

export const TASK_TYPE_LABELS: Record<TaskType, string> = {
  human: "人工",
  agent: "Agent",
};

export const TaskActivityActionSchema = z.enum([
  "created",
  "updated",
  "moved",
  "commented",
  "comment_edited",
  "comment_deleted",
]);
export type TaskActivityAction = z.infer<typeof TaskActivityActionSchema>;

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
  newWorkItem: "+ 新工作项",
  board: "看板",
  calendar: "日历",
  journal: "随手记",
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
} as const;
