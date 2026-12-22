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

/** human 是人创建的任务；被智能体成功做完后写成 agent。 */
export const TaskTypeSchema = z.enum(["human", "agent"]);
export type TaskType = z.infer<typeof TaskTypeSchema>;

export const TASK_TYPE_LABELS: Record<TaskType, string> = {
  human: "人工",
  agent: "机器",
};

export const TaskActivityActionSchema = z.enum([
  "created",
  "updated",
  "moved",
  "deleted",
  "commented",
  "comment_edited",
  "comment_deleted",
  "agent_started",
]);
export type TaskActivityAction = z.infer<typeof TaskActivityActionSchema>;

/** 活动流水字段展示名 */
export const ACTIVITY_FIELD_LABELS: Record<string, string> = {
  title: "标题",
  description_md: "描述",
  priority: "优先级",
  start_at: "开始日期",
  due_at: "到期日",
  status: "状态",
  completed_at: "完毕时间",
  labels: "标签",
  parent_id: "父任务",
  agent: "交给",
  theme: "主题",
  squad: "小队",
  progress: "工作进展",
  attachment: "附件",
};
