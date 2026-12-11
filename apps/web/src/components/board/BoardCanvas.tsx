import {
  DndContext,
  DragOverlay,
  PointerSensor,
  useSensor,
  useSensors,
  type DragEndEvent,
  type DragStartEvent,
} from "@dnd-kit/core";
import { useEffect, useMemo, useState } from "react";
import { useSearchParams } from "react-router-dom";
import type {
  BoardColumnDto,
  BoardResponse,
  LabelDto,
  TaskDto,
  TaskPriority,
} from "@goosefs/types";
import { isDueDateOverdue, UI_COPY } from "@goosefs/types";
import { api } from "../../api/client";
import { BoardColumnView } from "./BoardColumn";
import {
  TaskDetailDrawer,
  type TaskDraft,
} from "./TaskDetailDrawer";

type Props = {
  board: BoardResponse;
  onBoardChange: (board: BoardResponse) => void;
};

type PanelState =
  | { mode: "edit"; taskId: string }
  | { mode: "create"; draft: TaskDraft; session: number }
  | null;

let createSessionSeq = 0;

function emptyDraft(columnId: string): TaskDraft {
  return {
    title: "",
    descriptionMd: "",
    priority: "none",
    startAt: null,
    dueAt: null,
    columnId,
    labelIds: [],
    agentId: null,
  };
}

function columnKey(
  columns: BoardColumnDto[],
  columnId: string,
): string | undefined {
  return columns.find((c) => c.id === columnId)?.key;
}

function isOverdueTask(task: TaskDto, columns: BoardColumnDto[]): boolean {
  if (!task.dueAt || task.completedAt) return false;
  if (columnKey(columns, task.columnId) === "cancelled") return false;
  return isDueDateOverdue(task.dueAt);
}

export function BoardCanvas({ board, onBoardChange }: Props) {
  const [activeId, setActiveId] = useState<string | null>(null);
  const [panel, setPanel] = useState<PanelState>(null);
  const [selectedLabelIds, setSelectedLabelIds] = useState<string[]>([]);
  const [onlyOverdue, setOnlyOverdue] = useState(false);
  const [searchParams, setSearchParams] = useSearchParams();

  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 6 } }),
  );

  const labelsById = useMemo(() => {
    const map = new Map<string, LabelDto>();
    for (const label of board.labels) map.set(label.id, label);
    return map;
  }, [board.labels]);

  // 深链 / 查询参数：?task= & ?label= & ?overdue=1
  useEffect(() => {
    const taskId = searchParams.get("task");
    const label = searchParams.get("label");
    const overdue = searchParams.get("overdue");
    setSelectedLabelIds(
      label
        ? label.split(",").filter((id) => Boolean(id) && labelsById.has(id))
        : [],
    );
    setOnlyOverdue(overdue === "1" || overdue === "true");
    if (taskId && board.tasks.some((t) => t.id === taskId)) {
      setPanel((prev) =>
        prev?.mode === "edit" && prev.taskId === taskId
          ? prev
          : { mode: "edit", taskId },
      );
    } else if (!taskId) {
      setPanel((prev) => (prev?.mode === "edit" ? null : prev));
    }
  }, [board.tasks, labelsById, searchParams]);

  const syncQuery = (next: {
    taskId?: string | null;
    labelIds?: string[];
    overdue?: boolean;
  }) => {
    const params = new URLSearchParams(searchParams);
    const taskId = next.taskId !== undefined ? next.taskId : panel?.mode === "edit" ? panel.taskId : null;
    const labels = next.labelIds ?? selectedLabelIds;
    const overdue = next.overdue ?? onlyOverdue;

    if (taskId) params.set("task", taskId);
    else params.delete("task");

    if (labels.length) params.set("label", labels.join(","));
    else params.delete("label");

    if (overdue) params.set("overdue", "1");
    else params.delete("overdue");

    setSearchParams(params, { replace: true });
  };

  const openTask = (taskId: string) => {
    setPanel({ mode: "edit", taskId });
    syncQuery({ taskId });
  };

  const closePanel = () => {
    setPanel(null);
    syncQuery({ taskId: null });
  };

  const toggleLabel = (labelId: string) => {
    setSelectedLabelIds((prev) => {
      const next = prev.includes(labelId)
        ? prev.filter((id) => id !== labelId)
        : [...prev, labelId];
      syncQuery({ labelIds: next });
      return next;
    });
  };

  const toggleOverdue = () => {
    setOnlyOverdue((prev) => {
      const next = !prev;
      syncQuery({ overdue: next });
      return next;
    });
  };

  const clearFilters = () => {
    setSelectedLabelIds([]);
    setOnlyOverdue(false);
    syncQuery({ labelIds: [], overdue: false });
  };

  const rootTasks = useMemo(
    () => board.tasks.filter((t) => t.parentId === null),
    [board.tasks],
  );

  const filteredRoots = useMemo(() => {
    return rootTasks.filter((task) => {
      if (selectedLabelIds.length > 0) {
        const hit = selectedLabelIds.some((id) => task.labelIds.includes(id));
        if (!hit) return false;
      }
      if (onlyOverdue && !isOverdueTask(task, board.columns)) {
        return false;
      }
      return true;
    });
  }, [rootTasks, selectedLabelIds, onlyOverdue, board.columns]);

  const tasksByColumn = useMemo(() => {
    const map = new Map<string, TaskDto[]>();
    for (const col of board.columns) map.set(col.id, []);
    for (const task of filteredRoots) {
      const list = map.get(task.columnId);
      if (list) list.push(task);
    }
    for (const list of map.values()) {
      list.sort((a, b) => a.sortOrder - b.sortOrder);
    }
    return map;
  }, [board.columns, filteredRoots]);

  const selectedTask =
    panel?.mode === "edit"
      ? (board.tasks.find((t) => t.id === panel.taskId) ?? null)
      : null;

  const upsertTask = (task: TaskDto) => {
    const others = board.tasks.filter((t) => t.id !== task.id);
    onBoardChange({ ...board, tasks: [...others, task] });
  };

  const removeTask = (taskId: string) => {
    onBoardChange({
      ...board,
      tasks: board.tasks.filter((t) => t.id !== taskId),
    });
  };

  const handleDragStart = (event: DragStartEvent) => {
    setActiveId(String(event.active.id));
  };

  const handleDragEnd = async (event: DragEndEvent) => {
    setActiveId(null);
    const taskId = String(event.active.id);
    const overId = event.over ? String(event.over.id) : null;
    if (!overId) return;

    const overColumn =
      board.columns.find((c) => c.id === overId) ??
      board.columns.find(
        (c) => board.tasks.find((t) => t.id === overId)?.columnId === c.id,
      );
    if (!overColumn) return;

    const current = board.tasks.find((t) => t.id === taskId);
    if (!current || current.columnId === overColumn.id) return;

    upsertTask({ ...current, columnId: overColumn.id });
    try {
      const updated = await api.moveTask(taskId, { columnId: overColumn.id });
      upsertTask(updated);
    } catch (err) {
      console.error(err);
      const refreshed = await api.board(board.project.id);
      onBoardChange(refreshed);
    }
  };

  const onChangeStatus = async (taskId: string, columnId: string) => {
    const current = board.tasks.find((t) => t.id === taskId);
    if (!current || current.columnId === columnId) return;
    upsertTask({ ...current, columnId });
    try {
      upsertTask(await api.moveTask(taskId, { columnId }));
    } catch (err) {
      console.error(err);
      onBoardChange(await api.board(board.project.id));
    }
  };

  const onPatch = async (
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
    },
  ) => {
    try {
      upsertTask(await api.patchTask(taskId, patch));
    } catch (err) {
      console.error(err);
      onBoardChange(await api.board(board.project.id));
    }
  };

  const onConfirmCreate = async (draft: TaskDraft) => {
    const trimmed = draft.title.trim();
    if (!trimmed) {
      throw new Error("请填写工作项标题");
    }
    const created = await api.createTask(board.project.id, {
      title: trimmed,
      columnId: draft.columnId,
      descriptionMd: draft.descriptionMd,
      priority: draft.priority,
      startAt: draft.startAt,
      dueAt: draft.dueAt,
      labelIds: draft.labelIds,
      agentId: draft.agentId,
    });
    upsertTask(created);
    try {
      onBoardChange(await api.board(board.project.id));
    } catch {
      /* local upsert already applied */
    }
    setPanel(null);
  };

  const onDeleteTask = async () => {
    if (panel?.mode !== "edit") return;
    const taskId = panel.taskId;
    await api.deleteTask(taskId);
    removeTask(taskId);
    closePanel();
  };

  const activeTask = activeId
    ? board.tasks.find((t) => t.id === activeId)
    : null;

  const hasFilters = selectedLabelIds.length > 0 || onlyOverdue;

  return (
    <div className="board-layout">
      <div className="board-filters" role="group" aria-label="看板筛选">
        <span className="board-filters-label">{UI_COPY.filterLabels}</span>
        <div className="board-filter-chips">
          {board.labels.map((label) => {
            const selected = selectedLabelIds.includes(label.id);
            return (
              <button
                key={label.id}
                type="button"
                className={`board-filter-chip${selected ? " is-selected" : ""}`}
                style={{ ["--chip-color" as string]: label.color }}
                aria-pressed={selected}
                onClick={() => toggleLabel(label.id)}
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
          {board.labels.length === 0 ? (
            <span className="board-filters-empty">暂无标签</span>
          ) : null}
        </div>
        <button
          type="button"
          className={`board-filter-overdue${onlyOverdue ? " is-active" : ""}`}
          aria-pressed={onlyOverdue}
          onClick={toggleOverdue}
        >
          {UI_COPY.filterOverdue}
        </button>
        {hasFilters ? (
          <button
            type="button"
            className="board-filter-clear"
            onClick={clearFilters}
          >
            {UI_COPY.clearFilters}
          </button>
        ) : null}
      </div>

      <div className="board-stage">
        <DndContext
          sensors={sensors}
          onDragStart={handleDragStart}
          onDragEnd={(e) => void handleDragEnd(e)}
        >
          <div className="board-canvas">
            {board.columns.map((column: BoardColumnDto) => (
              <BoardColumnView
                key={column.id}
                column={column}
                tasks={tasksByColumn.get(column.id) ?? []}
                columns={board.columns}
                labelsById={labelsById}
                onCreateWorkItem={(columnId) => {
                  setPanel({
                    mode: "create",
                    draft: emptyDraft(columnId),
                    session: ++createSessionSeq,
                  });
                  syncQuery({ taskId: null });
                }}
                onOpenTask={openTask}
                onChangeStatus={(taskId, columnId) =>
                  void onChangeStatus(taskId, columnId)
                }
              />
            ))}
          </div>
          <DragOverlay>
            {activeTask ? (
              <div className="task-card task-card-overlay">{activeTask.title}</div>
            ) : null}
          </DragOverlay>
        </DndContext>

        {panel ? (
          <TaskDetailDrawer
            key={
              panel.mode === "create"
                ? `create-${panel.session}`
                : `edit-${panel.taskId}`
            }
            mode={panel.mode}
            task={selectedTask}
            draft={panel.mode === "create" ? panel.draft : null}
            columns={board.columns}
            labels={board.labels}
            onClose={closePanel}
            onDraftChange={(patch) =>
              setPanel((prev) =>
                prev?.mode === "create"
                  ? {
                      mode: "create",
                      session: prev.session,
                      draft: { ...prev.draft, ...patch },
                    }
                  : prev,
              )
            }
            onConfirmCreate={onConfirmCreate}
            onConfirmSave={async () => closePanel()}
            onPatch={onPatch}
            onDelete={panel.mode === "edit" ? onDeleteTask : undefined}
          />
        ) : null}
      </div>
    </div>
  );
}
