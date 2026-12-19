import { useDraggable } from "@dnd-kit/core";
import { CSS } from "@dnd-kit/utilities";
import { useState } from "react";
import {
  isDueDateOverdue,
  TASK_PRIORITY_LABELS,
  type BoardColumnDto,
  type BoardColumnKey,
  type LabelDto,
  type TaskDto,
} from "@goosefs/types";
import { PriorityIcon } from "../icons/PriorityIcon";
import { StateIcon } from "../icons/StateIcon";
import { StatusMenu } from "./StatusMenu";

type Props = {
  task: TaskDto;
  columnKey: BoardColumnKey;
  columns: BoardColumnDto[];
  labelsById: Map<string, LabelDto>;
  childProgress?: { done: number; total: number };
  onOpen: (taskId: string) => void;
  onChangeStatus: (taskId: string, columnId: string) => void;
};

export function TaskCard({
  task,
  columnKey,
  columns,
  labelsById,
  childProgress,
  onOpen,
  onChangeStatus,
}: Props) {
  const [menuOpen, setMenuOpen] = useState(false);
  const { attributes, listeners, setNodeRef, transform, isDragging } =
    useDraggable({ id: task.id, data: { task } });

  const style = {
    transform: CSS.Translate.toString(transform),
    opacity: isDragging ? 0.55 : 1,
  };

  const taskLabels = task.labelIds
    .map((id) => labelsById.get(id))
    .filter(Boolean) as LabelDto[];

  const isOverdue =
    !task.completedAt &&
    columnKey !== "cancelled" &&
    isDueDateOverdue(task.dueAt);

  return (
    <article
      ref={setNodeRef}
      style={style}
      className={`task-card${isDragging ? " is-dragging" : ""}${isOverdue ? " is-overdue" : ""}`}
      {...listeners}
      {...attributes}
      role="button"
      tabIndex={0}
      onClick={() => {
        if (isDragging || menuOpen) return;
        onOpen(task.id);
      }}
      onKeyDown={(e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          onOpen(task.id);
        }
      }}
    >
      <div className="task-card-top">
        <button
          type="button"
          className="task-status-btn"
          aria-label="更改状态"
          onPointerDown={(e) => e.stopPropagation()}
          onClick={(e) => {
            e.stopPropagation();
            setMenuOpen((v) => !v);
          }}
        >
          <StateIcon columnKey={columnKey} size={14} />
        </button>
        {menuOpen ? (
          <div
            className="task-status-popover"
            onPointerDown={(e) => e.stopPropagation()}
            onClick={(e) => e.stopPropagation()}
          >
            <StatusMenu
              columns={columns}
              currentColumnId={task.columnId}
              onSelect={(columnId) => onChangeStatus(task.id, columnId)}
              onClose={() => setMenuOpen(false)}
            />
          </div>
        ) : null}
        <span className="task-card-title">{task.title}</span>
      </div>
      <div className="task-card-meta">
        <span
          className={`task-meta-chip priority-inline${task.priority === "none" ? " is-none" : ""}`}
          title="优先级"
        >
          <PriorityIcon priority={task.priority} size={13} />
          <span>{TASK_PRIORITY_LABELS[task.priority]}</span>
        </span>
        {taskLabels.map((label) => (
          <span key={label.id} className="task-label-chip" title={label.name}>
            <span
              className="task-label-dot"
              style={{ background: label.color }}
            />
            {label.name}
          </span>
        ))}
        {task.squadName || task.agentName ? (
          <span className="task-meta-chip" title="交给">
            {task.squadName ? `小队 · ${task.squadName}` : task.agentName}
          </span>
        ) : null}
        {childProgress && childProgress.total > 0 ? (
          <span className="task-child-count" title="子任务已完毕 / 总数">
            {childProgress.done}/{childProgress.total}
          </span>
        ) : null}
        {isOverdue ? (
          <span className="task-overdue-badge">逾期</span>
        ) : task.dueAt ? (
          <span className="task-meta-chip">
            截止 {task.dueAt.slice(0, 10)}
          </span>
        ) : null}
      </div>
    </article>
  );
}
