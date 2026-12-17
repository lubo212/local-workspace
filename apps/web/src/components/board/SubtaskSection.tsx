import { ChevronDown, Plus } from "lucide-react";
import { useState } from "react";
import { Alert, BezelButton, DefaultInput, LinkButton } from "@shadeui/ui";
import type { BoardColumnDto, BoardColumnKey, TaskDto } from "@goosefs/types";
import { PriorityIcon } from "../icons/PriorityIcon";
import { StateIcon } from "../icons/StateIcon";
import { StatusMenu } from "./StatusMenu";

type Props = {
  parent: TaskDto;
  tasks: TaskDto[];
  columns: BoardColumnDto[];
  onOpen: (taskId: string) => void;
  onChangeStatus: (taskId: string, columnId: string) => void;
  onCreate: (title: string) => Promise<void>;
};

export function directChildren(tasks: TaskDto[], parentId: string): TaskDto[] {
  return tasks
    .filter((task) => task.parentId === parentId)
    .sort((a, b) => a.sortOrder - b.sortOrder || a.title.localeCompare(b.title, "zh"));
}

export function childProgress(tasks: TaskDto[], parentId: string): { done: number; total: number } {
  const children = tasks.filter((task) => task.parentId === parentId);
  return {
    total: children.length,
    done: children.filter((task) => task.completedAt).length,
  };
}

export function SubtaskSection({
  parent,
  tasks,
  columns,
  onOpen,
  onChangeStatus,
  onCreate,
}: Props) {
  const children = directChildren(tasks, parent.id);
  const progress = childProgress(tasks, parent.id);
  const [collapsed, setCollapsed] = useState(false);
  const [adding, setAdding] = useState(false);
  const [title, setTitle] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [menuTaskId, setMenuTaskId] = useState<string | null>(null);
  const canAdd = parent.depth < 1;

  const submit = async () => {
    const trimmed = title.trim();
    if (!trimmed) {
      setError("请填写工作项标题");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await onCreate(trimmed);
      setTitle("");
      setAdding(false);
    } catch (err) {
      setError(err instanceof Error ? err.message : "创建子任务失败");
    } finally {
      setBusy(false);
    }
  };

  if (!canAdd && children.length === 0) return null;

  return (
    <section className="subtask-section" aria-label="子任务">
      {children.length === 0 ? (
        canAdd && !adding ? (
          <button type="button" className="subtask-add-link" onClick={() => setAdding(true)}>
            <Plus size={14} aria-hidden />
            添加子任务
          </button>
        ) : null
      ) : (
        <div className="subtask-head">
          <button type="button" className="subtask-toggle" onClick={() => setCollapsed((v) => !v)}>
            <ChevronDown size={16} aria-hidden className={collapsed ? "is-collapsed" : undefined} />
            <span>子任务</span>
            <span className="subtask-progress">
              {progress.done}/{progress.total}
            </span>
          </button>
          {canAdd ? (
            <button
              type="button"
              className="subtask-plus"
              aria-label="添加子任务"
              onClick={() => {
                setCollapsed(false);
                setAdding(true);
                setError(null);
              }}
            >
              <Plus size={16} aria-hidden />
            </button>
          ) : null}
        </div>
      )}

      {collapsed ? null : (
        <ul className="subtask-list">
          {children.map((task) => {
            const column = columns.find((item) => item.id === task.columnId);
            const done = Boolean(task.completedAt);
            return (
              <li key={task.id} className={`subtask-row${done ? " is-done" : ""}`}>
                <button
                  type="button"
                  className="task-status-btn"
                  aria-label="更改状态"
                  onClick={() => setMenuTaskId((current) => (current === task.id ? null : task.id))}
                >
                  <StateIcon columnKey={(column?.key ?? "todo") as BoardColumnKey} size={14} />
                </button>
                {menuTaskId === task.id ? (
                  <div className="task-status-popover">
                    <StatusMenu
                      columns={columns}
                      currentColumnId={task.columnId}
                      onSelect={(columnId) => onChangeStatus(task.id, columnId)}
                      onClose={() => setMenuTaskId(null)}
                    />
                  </div>
                ) : null}
                <button type="button" className="subtask-open" onClick={() => onOpen(task.id)}>
                  <PriorityIcon priority={task.priority} size={13} />
                  <span className="subtask-title">{task.title}</span>
                  {task.dueAt ? <span className="subtask-due">{task.dueAt.slice(0, 10)}</span> : null}
                </button>
              </li>
            );
          })}
        </ul>
      )}

      {canAdd && adding && !collapsed ? (
        <form
          className="subtask-editor"
          onSubmit={(event) => {
            event.preventDefault();
            void submit();
          }}
        >
          <DefaultInput
            size="sm"
            headerLabel="子任务标题"
            showHeaderLabel
            value={title}
            placeholder="子任务标题"
            error={Boolean(error)}
            aria-invalid={Boolean(error)}
            disabled={busy}
            onChange={(event) => {
              setTitle(event.target.value);
              if (error) setError(null);
            }}
          />
          {error ? (
            <Alert status="error" variant="outline" size="sm" title={error} showClose={false} />
          ) : null}
          <div className="subtask-editor-actions">
            <BezelButton
              type="submit"
              color="slate"
              size="sm"
              label={busy ? "提交中…" : "确定"}
              disabled={busy}
            />
            <LinkButton
              type="button"
              color="slate"
              size="sm"
              disabled={busy}
              onClick={() => {
                setAdding(false);
                setTitle("");
                setError(null);
              }}
            >
              取消
            </LinkButton>
          </div>
        </form>
      ) : null}
    </section>
  );
}

export function ancestorChain(tasks: TaskDto[], task: TaskDto): TaskDto[] {
  const chain: TaskDto[] = [];
  const seen = new Set<string>([task.id]);
  let parentId = task.parentId;
  while (parentId) {
    if (seen.has(parentId)) break;
    const parent = tasks.find((item) => item.id === parentId);
    if (!parent) break;
    seen.add(parent.id);
    chain.unshift(parent);
    parentId = parent.parentId;
  }
  return chain;
}

export function descendantCount(tasks: TaskDto[], rootId: string): number {
  let count = 0;
  const walk = (id: string) => {
    for (const task of tasks) {
      if (task.parentId !== id) continue;
      count += 1;
      walk(task.id);
    }
  };
  walk(rootId);
  return count;
}
