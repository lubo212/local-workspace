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
import { TaskDetailDrawer } from "./TaskDetailDrawer";

type Props = {
  board: BoardResponse;
  onBoardChange: (board: BoardResponse) => void;
};

export function BoardCanvas({ board, onBoardChange }: Props) {
  const [activeId, setActiveId] = useState<string | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);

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
    board.tasks.find((t) => t.id === selectedId) ?? null;

  const upsertTask = (task: TaskDto) => {
    const others = board.tasks.filter((t) => t.id !== task.id);
    onBoardChange({ ...board, tasks: [...others, task] });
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

    // optimistic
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

  const onQuickAdd = async (columnId: string, title: string) => {
    const created = await api.createTask(board.project.id, {
      title,
      columnId,
    });
    upsertTask(created);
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
              onQuickAdd={onQuickAdd}
              onOpenTask={setSelectedId}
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

      {selectedTask ? (
        <TaskDetailDrawer
          task={selectedTask}
          columns={board.columns}
          labels={board.labels}
          onClose={() => setSelectedId(null)}
          onPatch={onPatch}
        />
      ) : null}
    </div>
  );
}
