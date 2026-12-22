import {
  ACTIVITY_FIELD_LABELS,
  BOARD_COLUMN_LABELS,
  TASK_PRIORITY_LABELS,
  type BoardColumnKey,
  type TaskActivityDto,
  type TaskPriority,
} from "@goosefs/types";

function formatFieldValue(field: string | null, value: string | null): string {
  if (value === null || value === "") return "空";
  if (field === "priority") {
    return TASK_PRIORITY_LABELS[value as TaskPriority] ?? value;
  }
  if (field === "status") {
    return BOARD_COLUMN_LABELS[value as BoardColumnKey] ?? value;
  }
  if (field === "completed_at") {
    try {
      return new Date(value).toLocaleString("zh-CN");
    } catch {
      return value;
    }
  }
  if (field === "start_at" || field === "due_at") {
    return value.slice(0, 10);
  }
  if (field === "description_md" || field === "progress") {
    const trimmed = value.trim();
    if (!trimmed) return "空";
    return trimmed.length > 40 ? `${trimmed.slice(0, 40)}…` : trimmed;
  }
  if (field === "labels") {
    const n = value.split(",").filter(Boolean).length;
    return `${n} 个`;
  }
  return value;
}

export function formatActivityText(activity: TaskActivityDto): string {
  switch (activity.action) {
    case "created":
      return `创建了工作项「${activity.newValue ?? ""}」`;
    case "deleted":
      return "删除了工作项";
    case "moved":
    case "updated": {
      const fieldLabel =
        (activity.field && ACTIVITY_FIELD_LABELS[activity.field]) ||
        (activity.field === "progress"
          ? "工作进展"
          : activity.field === "attachment"
            ? "附件"
            : activity.field) ||
        "字段";
      const from = formatFieldValue(activity.field, activity.oldValue);
      const to = formatFieldValue(activity.field, activity.newValue);
      return `将${fieldLabel}从「${from}」改为「${to}」`;
    }
    case "commented":
      return "发表了评论";
    case "comment_edited":
      return "编辑了评论";
    case "comment_deleted":
      return "删除了评论";
    case "agent_started":
      return activity.newValue?.trim() || "智能体开始处理";
    default:
      return "更新了工作项";
  }
}

export function formatActivityTime(iso: string): string {
  try {
    return new Date(iso).toLocaleString("zh-CN", {
      month: "numeric",
      day: "numeric",
      hour: "2-digit",
      minute: "2-digit",
    });
  } catch {
    return iso;
  }
}
