import { Trash2, X } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";
import { Alert, BezelButton, DefaultInput, LinkButton, Tabs, TextArea } from "@shadeui/ui";
import {
  TASK_PRIORITY_LABELS,
  UI_COPY,
  type BoardColumnDto,
  type BoardColumnKey,
  type AgentDto,
  type SquadDto,
  type LabelDto,
  type TaskDto,
  type TaskPriority,
} from "@goosefs/types";
import { api } from "../../api/client";
import { PriorityIcon } from "../icons/PriorityIcon";
import { StateIcon } from "../icons/StateIcon";
import { DateField } from "./DateField";
import { ancestorChain, descendantCount, SubtaskSection } from "./SubtaskSection";
import { TaskActivityComments } from "./TaskActivityComments";

export type TaskDraft = {
  title: string;
  descriptionMd: string;
  priority: TaskPriority;
  startAt: string | null;
  dueAt: string | null;
  columnId: string;
  labelIds: string[];
  agentId: string | null;
  squadId: string | null;
};

type Props = {
  mode: "edit" | "create";
  task: TaskDto | null;
  draft: TaskDraft | null;
  columns: BoardColumnDto[];
  labels: LabelDto[];
  tasks: TaskDto[];
  onOpenTask: (taskId: string) => void;
  onCreateSubtask: (title: string) => Promise<void>;
  onClose: () => void;
  onDraftChange: (patch: Partial<TaskDraft>) => void;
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
      agentId?: string | null;
      squadId?: string | null;
    },
  ) => Promise<void>;
  onDelete?: () => Promise<void>;
};

const DATE_RANGE_ERROR = "到期日不能早于开始日期";

function dayKey(value: string | null | undefined): string | null {
  if (!value) return null;
  const day = value.slice(0, 10);
  return day || null;
}

/** Both set and due calendar day is before start → invalid. */
function isDueBeforeStart(
  startAt: string | null | undefined,
  dueAt: string | null | undefined,
): boolean {
  const start = dayKey(startAt);
  const due = dayKey(dueAt);
  if (!start || !due) return false;
  return due < start;
}

export function TaskDetailDrawer({
  mode,
  task,
  draft,
  columns,
  labels,
  tasks,
  onOpenTask,
  onCreateSubtask,
  onClose,
  onDraftChange,
  onConfirmCreate,
  onConfirmSave,
  onPatch,
  onDelete,
}: Props) {
  const [title, setTitle] = useState("");
  const [descriptionMd, setDescriptionMd] = useState("");
  const [startAt, setStartAt] = useState<string | null>(null);
  const [dueAt, setDueAt] = useState<string | null>(null);
  const [tab, setTab] = useState<"all" | "activity" | "comments">("all");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [dateInvalid, setDateInvalid] = useState(false);
  const [collabRefresh, setCollabRefresh] = useState(0);
  const [agents, setAgents] = useState<AgentDto[]>([]);
  const [squads, setSquads] = useState<SquadDto[]>([]);
  const hydratedKeyRef = useRef<string | null>(null);
  const titleInputId = useId();
  const startDateId = useId();
  const dueDateId = useId();

  const isCreate = mode === "create";

  useEffect(() => {
    let cancelled = false;
    api
      .agents()
      .then((rows) => {
        if (!cancelled) setAgents(rows);
      })
      .catch(() => {
        if (!cancelled) setAgents([]);
      });
    api
      .squads()
      .then((rows) => {
        if (!cancelled) setSquads(rows.filter((squad) => !squad.archived));
      })
      .catch(() => {
        if (!cancelled) setSquads([]);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  // Hydrate local fields once per drawer mount / edit target.
  useEffect(() => {
    if (isCreate && draft) {
      if (hydratedKeyRef.current !== "create") {
        hydratedKeyRef.current = "create";
        setTitle(draft.title);
        setDescriptionMd(draft.descriptionMd);
        setStartAt(draft.startAt);
        setDueAt(draft.dueAt);
        setTab("all");
        setError(null);
        setDateInvalid(false);
        setBusy(false);
      }
      return;
    }
    if (!isCreate && task) {
      const key = `edit:${task.id}`;
      if (hydratedKeyRef.current !== key) {
        hydratedKeyRef.current = key;
        setTitle(task.title);
        setDescriptionMd(task.descriptionMd);
        setStartAt(task.startAt);
        setDueAt(task.dueAt);
        setTab("all");
        setError(null);
        setDateInvalid(false);
        setBusy(false);
      }
    }
  }, [isCreate, draft, task]);

  if (isCreate && !draft) return null;
  if (!isCreate && !task) return null;

  const columnId = isCreate ? draft!.columnId : task!.columnId;
  const priority = isCreate ? draft!.priority : task!.priority;
  const labelIds = isCreate ? draft!.labelIds : task!.labelIds;
  const agentId = isCreate ? (draft!.agentId ?? "") : (task!.agentId ?? "");
  const squadId = isCreate ? (draft!.squadId ?? "") : (task!.squadId ?? "");
  const assignValue = squadId ? `squad:${squadId}` : agentId;
  const assignOptions = agents.filter(
    (agent) => agent.name !== "工作项草稿" && agent.name !== "PM" && (!agent.archived || agent.id === agentId),
  );
  const column = columns.find((c) => c.id === columnId);
  const canSubmit = title.trim().length > 0;

  const patchAndRefresh = async (
    taskId: string,
    patch: Parameters<typeof onPatch>[1],
  ) => {
    await onPatch(taskId, patch);
    setCollabRefresh((n) => n + 1);
  };

  const showDateRangeError = (focus: "start" | "due" = "due") => {
    setError(DATE_RANGE_ERROR);
    setDateInvalid(true);
    const id = focus === "start" ? startDateId : dueDateId;
    requestAnimationFrame(() => {
      document.getElementById(id)?.focus();
    });
  };

  const clearDateError = () => {
    if (dateInvalid || error === DATE_RANGE_ERROR) {
      setDateInvalid(false);
      if (error === DATE_RANGE_ERROR) setError(null);
    }
  };

  const handleStartChange = async (next: string | null) => {
    setStartAt(next);
    clearDateError();
    if (isCreate) {
      onDraftChange({ startAt: next });
      if (isDueBeforeStart(next, dueAt)) {
        showDateRangeError("start");
      }
      return;
    }
    if (!task) return;
    if (isDueBeforeStart(next, dueAt)) {
      showDateRangeError("start");
      return;
    }
    try {
      await patchAndRefresh(task.id, { startAt: next });
    } catch (err) {
      const message =
        err instanceof Error ? err.message : "更新失败，请重试";
      setError(message);
      if (message.includes(DATE_RANGE_ERROR)) {
        setDateInvalid(true);
        requestAnimationFrame(() => {
          document.getElementById(startDateId)?.focus();
        });
      }
    }
  };

  const handleDueChange = async (next: string | null) => {
    setDueAt(next);
    clearDateError();
    if (isCreate) {
      onDraftChange({ dueAt: next });
      if (isDueBeforeStart(startAt, next)) {
        showDateRangeError("due");
      }
      return;
    }
    if (!task) return;
    if (isDueBeforeStart(startAt, next)) {
      showDateRangeError("due");
      return;
    }
    try {
      await patchAndRefresh(task.id, { dueAt: next });
    } catch (err) {
      const message =
        err instanceof Error ? err.message : "更新失败，请重试";
      setError(message);
      if (message.includes(DATE_RANGE_ERROR)) {
        setDateInvalid(true);
        requestAnimationFrame(() => {
          document.getElementById(dueDateId)?.focus();
        });
      }
    }
  };

  const handleConfirm = async () => {
    if (busy) return;
    const trimmed = title.trim();
    if (!trimmed) {
      setError("请填写工作项标题");
      setDateInvalid(false);
      document.getElementById(titleInputId)?.focus();
      return;
    }
    if (isDueBeforeStart(startAt, dueAt)) {
      showDateRangeError("due");
      return;
    }
    setBusy(true);
    setError(null);
    setDateInvalid(false);
    try {
      if (isCreate && draft) {
        await onConfirmCreate({
          ...draft,
          title: trimmed,
          descriptionMd,
          startAt,
          dueAt,
        });
      } else if (task) {
        const patch: Parameters<typeof onPatch>[1] = {};
        if (trimmed !== task.title) patch.title = trimmed;
        if (descriptionMd !== task.descriptionMd) {
          patch.descriptionMd = descriptionMd;
        }
        // Persist dates that were blocked earlier by invalid range
        if ((startAt ?? null) !== (task.startAt ?? null)) {
          patch.startAt = startAt;
        }
        if ((dueAt ?? null) !== (task.dueAt ?? null)) {
          patch.dueAt = dueAt;
        }
        if (Object.keys(patch).length) {
          await patchAndRefresh(task.id, patch);
        }
        await onConfirmSave();
      }
    } catch (err) {
      const message =
        err instanceof Error ? err.message : "操作失败，请重试";
      setError(message);
      if (message.includes(DATE_RANGE_ERROR)) {
        setDateInvalid(true);
        requestAnimationFrame(() => {
          document.getElementById(dueDateId)?.focus();
        });
      }
    } finally {
      setBusy(false);
    }
  };

  const handleDelete = async () => {
    if (!onDelete || busy) return;
    const extra = task ? descendantCount(tasks, task.id) : 0;
    const message =
      extra > 0
        ? `将同时删除 ${extra} 个子任务。确定删除此工作项？此操作不可撤销。`
        : "确定删除此工作项？此操作不可撤销。";
    if (!window.confirm(message)) return;
    setBusy(true);
    setError(null);
    try {
      await onDelete();
    } catch (err) {
      setError(err instanceof Error ? err.message : "删除失败，请重试");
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
            <LinkButton
              type="button"
              color="danger"
              size="sm"
              iconOnly
              showLeftIcon
              leftIcon={<Trash2 size={16} />}
              aria-label={UI_COPY.deleteTask}
              title={UI_COPY.deleteTask}
              disabled={busy}
              onClick={() => void handleDelete()}
            />
          ) : null}
          <LinkButton
            type="button"
            color="slate"
            size="sm"
            iconOnly
            showLeftIcon
            leftIcon={<X size={16} />}
            aria-label="关闭"
            onClick={onClose}
          />
        </div>
      </header>

      <div className="task-drawer-body">
        {!isCreate && task && ancestorChain(tasks, task).length > 0 ? (
          <nav className="task-drawer-crumb" aria-label="上层工作项">
            {ancestorChain(tasks, task).map((item, index) => (
              <span key={item.id} className="task-drawer-crumb-item">
                {index > 0 ? <span className="breadcrumb-sep">/</span> : null}
                <button type="button" onClick={() => onOpenTask(item.id)}>
                  {item.title}
                </button>
              </span>
            ))}
            <span className="breadcrumb-sep">/</span>
            <span className="task-drawer-crumb-current">{task.title}</span>
          </nav>
        ) : null}
        <DefaultInput
          id={titleInputId}
          size="md"
          headerLabel="标题"
          showHeaderLabel
          value={title}
          placeholder="工作项标题"
          error={Boolean(error && !title.trim())}
          aria-invalid={!!error && !title.trim()}
          onChange={(e) => {
            setTitle(e.target.value);
            if (error && error !== DATE_RANGE_ERROR) setError(null);
          }}
          onBlur={() => {
            if (isCreate || !task) return;
            if (title.trim() && title.trim() !== task.title) {
              void patchAndRefresh(task.id, { title: title.trim() });
            }
          }}
        />
        <TextArea
          headerLabel="描述"
          showHeaderLabel
          placeholder="添加描述…"
          value={descriptionMd}
          onChange={(e) => setDescriptionMd(e.target.value)}
          onBlur={() => {
            if (isCreate || !task) return;
            if (descriptionMd !== task.descriptionMd) {
              void patchAndRefresh(task.id, { descriptionMd });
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
                  onDraftChange({ columnId: next });
                } else if (task) {
                  void patchAndRefresh(task.id, { columnId: next });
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
                  onDraftChange({ priority: next });
                } else if (task) {
                  void patchAndRefresh(task.id, { priority: next });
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
            <span className="priority-inline" title={UI_COPY.priority}>
              <PriorityIcon priority={priority} size={14} />
              <span>{TASK_PRIORITY_LABELS[priority]}</span>
            </span>
          </label>

          <label className="prop-row">
            <span>{UI_COPY.assignTo}</span>
            <select
              value={assignValue}
              onChange={(e) => {
                const raw = e.target.value;
                const nextSquad = raw.startsWith("squad:") ? raw.slice("squad:".length) : null;
                const nextAgent = nextSquad ? null : raw || null;
                if (isCreate) {
                  onDraftChange({ agentId: nextAgent, squadId: nextSquad });
                } else if (task) {
                  void patchAndRefresh(task.id, { agentId: nextAgent, squadId: nextSquad });
                }
              }}
            >
              <option value="">{UI_COPY.assignSelf}</option>
              {assignOptions.map((agent) => (
                <option key={agent.id} value={agent.id}>
                  {agent.name}
                  {agent.archived ? "（已归档）" : ""}
                </option>
              ))}
              {squads.map((squad) => (
                <option key={squad.id} value={`squad:${squad.id}`}>
                  小队 · {squad.name}
                </option>
              ))}
            </select>
          </label>

          <div className="prop-row">
            <span>{UI_COPY.startDate}</span>
            <DateField
              id={startDateId}
              aria-label={UI_COPY.startDate}
              value={startAt?.slice(0, 10) ?? ""}
              invalid={dateInvalid}
              onChange={(next) => void handleStartChange(next)}
            />
          </div>

          <div className="prop-row">
            <span>{UI_COPY.dueDate}</span>
            <DateField
              id={dueDateId}
              aria-label={UI_COPY.dueDate}
              value={dueAt?.slice(0, 10) ?? ""}
              invalid={dateInvalid}
              onChange={(next) => void handleDueChange(next)}
            />
          </div>

          <div className="prop-row prop-row-labels">
            <span>{UI_COPY.labels}</span>
            <div className="label-toggle-list" role="group" aria-label={UI_COPY.labels}>
              {labels.length === 0 ? (
                <span className="label-toggle-empty">暂无标签，可在设置中添加</span>
              ) : null}
              {labels.map((label) => {
                const checked = labelIds.includes(label.id);
                return (
                  <button
                    key={label.id}
                    type="button"
                    className={`label-chip${checked ? " is-selected" : ""}`}
                    aria-pressed={checked}
                    title={label.name}
                    onClick={() => {
                      const next = checked
                        ? labelIds.filter((id) => id !== label.id)
                        : [...labelIds, label.id];
                      if (isCreate) {
                        onDraftChange({ labelIds: next });
                        return;
                      }
                      if (task) {
                        void patchAndRefresh(task.id, { labelIds: next }).catch(
                          (err) => {
                            setError(
                              err instanceof Error
                                ? err.message
                                : "更新标签失败",
                            );
                          },
                        );
                      }
                    }}
                  >
                    <span
                      className="task-label-dot"
                      style={{ background: label.color }}
                      aria-hidden
                    />
                    {label.name}
                  </button>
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

        {!isCreate && task ? (
          <SubtaskSection
            parent={task}
            tasks={tasks}
            columns={columns}
            onOpen={onOpenTask}
            onChangeStatus={(taskId, columnId) => {
              void patchAndRefresh(taskId, { columnId });
            }}
            onCreate={onCreateSubtask}
          />
        ) : null}

        {!isCreate ? (
          <>
            <Tabs
              variant="line"
              value={tab}
              onValueChange={(value) =>
                setTab(value as "all" | "activity" | "comments")
              }
              items={[
                { value: "all", label: UI_COPY.all },
                { value: "activity", label: UI_COPY.activity },
                { value: "comments", label: UI_COPY.comments },
              ]}
            />
            <div className="task-drawer-tab-panel">
              <TaskActivityComments
                taskId={task!.id}
                tab={tab}
                refreshToken={collabRefresh}
                assignedAgent={Boolean(agentId)}
              />
            </div>
          </>
        ) : null}
      </div>

      <footer className="task-drawer-footer">
        {error ? (
          <Alert
            status="error"
            variant="outline"
            size="sm"
            title={error}
            showClose={false}
          />
        ) : null}
        <BezelButton
          type="button"
          color="slate"
          label={busy ? "提交中…" : UI_COPY.confirm}
          isLoading={busy}
          disabled={busy || !canSubmit || dateInvalid}
          onClick={() => void handleConfirm()}
        />
      </footer>
    </aside>
  );
}
