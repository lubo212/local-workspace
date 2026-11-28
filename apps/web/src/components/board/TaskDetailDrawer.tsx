import { X } from "lucide-react";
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

type Props = {
  task: TaskDto | null;
  columns: BoardColumnDto[];
  labels: LabelDto[];
  onClose: () => void;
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
};

export function TaskDetailDrawer({
  task,
  columns,
  labels,
  onClose,
  onPatch,
}: Props) {
  const [title, setTitle] = useState("");
  const [descriptionMd, setDescriptionMd] = useState("");
  const [tab, setTab] = useState<"all" | "activity" | "comments">("all");

  useEffect(() => {
    if (!task) return;
    setTitle(task.title);
    setDescriptionMd(task.descriptionMd);
    setTab("all");
  }, [task]);

  if (!task) return null;

  const column = columns.find((c) => c.id === task.columnId);

  return (
    <aside className="task-drawer" aria-label="工作项详情">
      <header className="task-drawer-header">
        <h2 className="task-drawer-heading">工作项</h2>
        <button
          type="button"
          className="task-drawer-close"
          aria-label="关闭"
          onClick={onClose}
        >
          <X size={16} />
        </button>
      </header>

      <div className="task-drawer-body">
        <input
          className="task-drawer-title"
          value={title}
          onChange={(e) => setTitle(e.target.value)}
          onBlur={() => {
            if (title.trim() && title.trim() !== task.title) {
              void onPatch(task.id, { title: title.trim() });
            }
          }}
        />
        <textarea
          className="task-drawer-desc"
          placeholder="添加描述…"
          value={descriptionMd}
          onChange={(e) => setDescriptionMd(e.target.value)}
          onBlur={() => {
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
              value={task.columnId}
              onChange={(e) =>
                void onPatch(task.id, { columnId: e.target.value })
              }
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
              value={task.priority}
              onChange={(e) =>
                void onPatch(task.id, {
                  priority: e.target.value as TaskPriority,
                })
              }
            >
              {(Object.keys(TASK_PRIORITY_LABELS) as TaskPriority[]).map(
                (key) => (
                  <option key={key} value={key}>
                    {TASK_PRIORITY_LABELS[key]}
                  </option>
                ),
              )}
            </select>
            <PriorityIcon priority={task.priority} size={14} />
          </label>

          <label className="prop-row">
            <span>{UI_COPY.startDate}</span>
            <input
              type="date"
              value={task.startAt?.slice(0, 10) ?? ""}
              onChange={(e) =>
                void onPatch(task.id, {
                  startAt: e.target.value || null,
                })
              }
            />
          </label>

          <label className="prop-row">
            <span>{UI_COPY.dueDate}</span>
            <input
              type="date"
              value={task.dueAt?.slice(0, 10) ?? ""}
              onChange={(e) =>
                void onPatch(task.id, {
                  dueAt: e.target.value || null,
                })
              }
            />
          </label>

          <div className="prop-row prop-row-labels">
            <span>{UI_COPY.labels}</span>
            <div className="label-toggle-list">
              {labels.map((label) => {
                const checked = task.labelIds.includes(label.id);
                return (
                  <label key={label.id} className="label-toggle">
                    <input
                      type="checkbox"
                      checked={checked}
                      onChange={() => {
                        const next = checked
                          ? task.labelIds.filter((id) => id !== label.id)
                          : [...task.labelIds, label.id];
                        void onPatch(task.id, { labelIds: next });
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

          {task.completedAt ? (
            <p className="prop-completed">
              完毕时间 {new Date(task.completedAt).toLocaleString("zh-CN")}
            </p>
          ) : null}
        </div>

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
      </div>
    </aside>
  );
}
