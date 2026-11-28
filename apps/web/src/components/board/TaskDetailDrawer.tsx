import { Trash2, X } from "lucide-react";
import { useEffect, useState } from "react";
import {
  TASK_PRIORITY_LABELS,
  UI_COPY,
  type BoardColumnDto,
  type BoardColumnKey,
  type LabelDto,
  type TaskDto,
  type TaskPriority,
} from "@goosefs/types";
import { PriorityIcon } from "../icons/PriorityIcon";
import { StateIcon } from "../icons/StateIcon";
import { DateField } from "./DateField";

export type TaskDraft = {
  title: string;
  descriptionMd: string;
  priority: TaskPriority;
  startAt: string | null;
  dueAt: string | null;
  columnId: string;
  labelIds: string[];
};

type Props = {
  mode: "edit" | "create";
  task: TaskDto | null;
  draft: TaskDraft | null;
  columns: BoardColumnDto[];
  labels: LabelDto[];
  onClose: () => void;
  onDraftChange: (draft: TaskDraft) => void;
  onConfirmCreate: (draft: TaskDraft) => Promise<void>;
  onConfirmSave: () => Promise<void>;
  onPatch: (
    taskId: string,
    patch: {
      title?: string;
      descriptionMd?: string;
      priority?: TaskPriority;
      startAt?: string | null;
      dueAt?: string | null;
      columnId?: string;
      labelIds?: string[];
    },
  ) => Promise<void>;
  onDelete?: () => Promise<void>;
};

export function TaskDetailDrawer({
  mode,
  task,
  draft,
  columns,
  labels,
  onClose,
  onDraftChange,
  onConfirmCreate,
  onConfirmSave,
  onPatch,
  onDelete,
}: Props) {
  const [title, setTitle] = useState("");
  const [descriptionMd, setDescriptionMd] = useState("");
  const [tab, setTab] = useState<"all" | "activity" | "comments">("all");
  const [busy, setBusy] = useState(false);

  const isCreate = mode === "create";
  const source = isCreate ? draft : null;

  useEffect(() => {
    if (isCreate && draft) {
      setTitle(draft.title);
      setDescriptionMd(draft.descriptionMd);
      setTab("all");
      return;
    }
    if (task) {
      setTitle(task.title);
      setDescriptionMd(task.descriptionMd);
      setTab("all");
    }
  }, [isCreate, draft, task]);

  if (isCreate && !draft) return null;
  if (!isCreate && !task) return null;

  const columnId = isCreate ? draft!.columnId : task!.columnId;
  const priority = isCreate ? draft!.priority : task!.priority;
  const startAt = isCreate ? draft!.startAt : task!.startAt;
  const dueAt = isCreate ? draft!.dueAt : task!.dueAt;
  const labelIds = isCreate ? draft!.labelIds : task!.labelIds;
  const column = columns.find((c) => c.id === columnId);

  const updateDraft = (patch: Partial<TaskDraft>) => {
    if (!draft) return;
    onDraftChange({ ...draft, ...patch });
  };

  const handleConfirm = async () => {
    if (busy) return;
    const trimmed = title.trim();
    if (!trimmed) return;
    setBusy(true);
    try {
      if (isCreate && draft) {
        await onConfirmCreate({
          ...draft,
          title: trimmed,
          descriptionMd,
        });
      } else if (task) {
        const patch: Parameters<typeof onPatch>[1] = {};
        if (trimmed !== task.title) patch.title = trimmed;
        if (descriptionMd !== task.descriptionMd) {
          patch.descriptionMd = descriptionMd;
        }
        if (Object.keys(patch).length) {
          await onPatch(task.id, patch);
        }
        await onConfirmSave();
      }
    } finally {
      setBusy(false);
    }
  };

  const handleDelete = async () => {
    if (!onDelete || busy) return;
    if (!window.confirm("确定删除此工作项？此操作不可撤销。")) return;
    setBusy(true);
    try {
      await onDelete();
    } finally {
      setBusy(false);
    }
  };

  return (
    <aside
      className="task-drawer"
      aria-label={isCreate ? "新建工作项" : "工作项详情"}
    >
      <header className="task-drawer-header">
        <h2 className="task-drawer-heading">
          {isCreate ? "新建工作项" : "工作项"}
        </h2>
        <div className="task-drawer-header-actions">
          {!isCreate && onDelete ? (
            <button
              type="button"
              className="task-drawer-delete"
              aria-label={UI_COPY.deleteTask}
              title={UI_COPY.deleteTask}
              disabled={busy}
              onClick={() => void handleDelete()}
            >
              <Trash2 size={15} />
            </button>
          ) : null}
          <button
            type="button"
            className="task-drawer-close"
            aria-label="关闭"
            onClick={onClose}
          >
            <X size={16} />
          </button>
        </div>
      </header>

      <div className="task-drawer-body">
        <input
          className="task-drawer-title"
          value={title}
          placeholder="工作项标题"
          onChange={(e) => {
            setTitle(e.target.value);
            if (isCreate) updateDraft({ title: e.target.value });
          }}
          onBlur={() => {
            if (isCreate || !task) return;
            if (title.trim() && title.trim() !== task.title) {
              void onPatch(task.id, { title: title.trim() });
            }
          }}
        />
        <textarea
          className="task-drawer-desc"
          placeholder="添加描述…"
          value={descriptionMd}
          onChange={(e) => {
            setDescriptionMd(e.target.value);
            if (isCreate) updateDraft({ descriptionMd: e.target.value });
          }}
          onBlur={() => {
            if (isCreate || !task) return;
            if (descriptionMd !== task.descriptionMd) {
              void onPatch(task.id, { descriptionMd });
            }
          }}
          rows={4}
        />

        <div className="task-drawer-props">
          <label className="prop-row">
            <span>{UI_COPY.status}</span>
            <select
              value={columnId}
              onChange={(e) => {
                const next = e.target.value;
                if (isCreate) {
                  updateDraft({ columnId: next });
                } else if (task) {
                  void onPatch(task.id, { columnId: next });
                }
              }}
            >
              {columns.map((col) => (
                <option key={col.id} value={col.id}>
                  {col.name}
                </option>
              ))}
            </select>
            {column ? (
              <StateIcon
                columnKey={column.key as BoardColumnKey}
                size={14}
              />
            ) : null}
          </label>

          <label className="prop-row">
            <span>{UI_COPY.priority}</span>
            <select
              value={priority}
              onChange={(e) => {
                const next = e.target.value as TaskPriority;
                if (isCreate) {
                  updateDraft({ priority: next });
                } else if (task) {
                  void onPatch(task.id, { priority: next });
                }
              }}
            >
              {(Object.keys(TASK_PRIORITY_LABELS) as TaskPriority[]).map(
                (key) => (
                  <option key={key} value={key}>
                    {TASK_PRIORITY_LABELS[key]}
                  </option>
                ),
              )}
            </select>
            <PriorityIcon priority={priority} size={14} />
          </label>

          <div className="prop-row">
            <span>{UI_COPY.startDate}</span>
            <DateField
              aria-label={UI_COPY.startDate}
              value={startAt?.slice(0, 10) ?? ""}
              onChange={(next) => {
                if (isCreate) {
                  updateDraft({ startAt: next });
                } else if (task) {
                  void onPatch(task.id, { startAt: next });
                }
              }}
            />
          </div>

          <div className="prop-row">
            <span>{UI_COPY.dueDate}</span>
            <DateField
              aria-label={UI_COPY.dueDate}
              value={dueAt?.slice(0, 10) ?? ""}
              onChange={(next) => {
                if (isCreate) {
                  updateDraft({ dueAt: next });
                } else if (task) {
                  void onPatch(task.id, { dueAt: next });
                }
              }}
            />
          </div>

          <div className="prop-row prop-row-labels">
            <span>{UI_COPY.labels}</span>
            <div className="label-toggle-list">
              {labels.map((label) => {
                const checked = labelIds.includes(label.id);
                return (
                  <label key={label.id} className="label-toggle">
                    <input
                      type="checkbox"
                      checked={checked}
                      onChange={() => {
                        const next = checked
                          ? labelIds.filter((id) => id !== label.id)
                          : [...labelIds, label.id];
                        if (isCreate) {
                          updateDraft({ labelIds: next });
                        } else if (task) {
                          void onPatch(task.id, { labelIds: next });
                        }
                      }}
                    />
                    <span
                      className="task-label-dot"
                      style={{ background: label.color }}
                    />
                    {label.name}
                  </label>
                );
              })}
            </div>
          </div>

          {!isCreate && task?.completedAt ? (
            <p className="prop-completed">
              完毕时间 {new Date(task.completedAt).toLocaleString("zh-CN")}
            </p>
          ) : null}
        </div>

        {!isCreate ? (
          <>
            <div className="task-drawer-tabs" role="tablist">
              {(
                [
                  ["all", UI_COPY.all],
                  ["activity", UI_COPY.activity],
                  ["comments", UI_COPY.comments],
                ] as const
              ).map(([key, label]) => (
                <button
                  key={key}
                  type="button"
                  role="tab"
                  className={`drawer-tab${tab === key ? " is-active" : ""}`}
                  aria-selected={tab === key}
                  onClick={() => setTab(key)}
                >
                  {label}
                </button>
              ))}
            </div>
            <div className="task-drawer-tab-panel">
              {tab === "activity" || tab === "all" ? (
                <p className="drawer-placeholder">
                  活动流水骨架：字段变更将在 Phase 3 完整展示（服务端已写入
                  activities）。
                </p>
              ) : null}
              {tab === "comments" || tab === "all" ? (
                <p className="drawer-placeholder">
                  评论骨架：富文本 / 回复 / 反应将在 Phase 3 实现。
                </p>
              ) : null}
            </div>
          </>
        ) : null}
      </div>

      <footer className="task-drawer-footer">
        <button
          type="button"
          className="btn-primary"
          disabled={busy || !title.trim()}
          onClick={() => void handleConfirm()}
        >
          {UI_COPY.confirm}
        </button>
      </footer>
    </aside>
  );
}
