import {
  DndContext,
  DragOverlay,
  PointerSensor,
  useSensor,
  useSensors,
  type DragEndEvent,
  type DragStartEvent,
} from "@dnd-kit/core";
import { useMemo, useState } from "react";
import type {
  BoardColumnDto,
  BoardResponse,
  LabelDto,
  TaskDto,
  TaskPriority,
} from "@goosefs/types";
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
  };
}

export function BoardCanvas({ board, onBoardChange }: Props) {
  const [activeId, setActiveId] = useState<string | null>(null);
  const [panel, setPanel] = useState<PanelState>(null);

  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 6 } }),
  );

  const labelsById = useMemo(() => {
    const map = new Map<string, LabelDto>();
    for (const label of board.labels) map.set(label.id, label);
    return map;
  }, [board.labels]);

  const rootTasks = useMemo(
    () => board.tasks.filter((t) => t.parentId === null),
    [board.tasks],
  );

  const tasksByColumn = useMemo(() => {
    const map = new Map<string, TaskDto[]>();
    for (const col of board.columns) map.set(col.id, []);
    for (const task of rootTasks) {
      const list = map.get(task.columnId);
      if (list) list.push(task);
    }
    for (const list of map.values()) {
      list.sort((a, b) => a.sortOrder - b.sortOrder);
    }
    return map;
  }, [board.columns, rootTasks]);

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
    });
    upsertTask(created);
    // Refresh board so sort/labels stay consistent with server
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
    setPanel(null);
  };

  const activeTask = activeId
    ? board.tasks.find((t) => t.id === activeId)
    : null;

  return (
    <div className="board-layout">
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
              onCreateWorkItem={(columnId) =>
                setPanel({
                  mode: "create",
                  draft: emptyDraft(columnId),
                  session: ++createSessionSeq,
                })
              }
              onOpenTask={(taskId) => setPanel({ mode: "edit", taskId })}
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
          onClose={() => setPanel(null)}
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
          onConfirmSave={async () => setPanel(null)}
          onPatch={onPatch}
          onDelete={panel.mode === "edit" ? onDeleteTask : undefined}
        />
      ) : null}
    </div>
  );
}
