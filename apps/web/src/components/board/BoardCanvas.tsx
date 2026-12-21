import {
  DndContext,
  DragOverlay,
  PointerSensor,
  pointerWithin,
  useSensor,
  useSensors,
  type DragEndEvent,
  type DragStartEvent,
} from "@dnd-kit/core";
import { useEffect, useMemo, useState } from "react";
import { useNavigate, useSearchParams } from "react-router-dom";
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
import { ThemeSectionHead } from "./ThemeBar";
import {
  TaskDetailDrawer,
  type TaskDraft,
} from "./TaskDetailDrawer";

type Props = {
  board: BoardResponse;
  onBoardChange: (board: BoardResponse) => void;
  /** 默认主题：按主题分段展开全部看板。 */
  aggregate: boolean;
  focusThemeId: string | null;
};

type PanelState =
  | { mode: "edit"; taskId: string }
  | { mode: "create"; draft: TaskDraft; session: number; themeId: string }
  | null;

function dropTarget(
  overId: string,
  tasks: TaskDto[],
  columns: BoardColumnDto[],
): { themeId: string; columnId: string } | null {
  if (overId.startsWith("drop:")) {
    const rest = overId.slice("drop:".length);
    const sep = rest.indexOf(":");
    if (sep <= 0) return null;
    const themeId = rest.slice(0, sep);
    const columnId = rest.slice(sep + 1);
    if (!columns.some((column) => column.id === columnId)) return null;
    return { themeId, columnId };
  }
  const task = tasks.find((item) => item.id === overId);
  if (!task?.themeId) return null;
  return { themeId: task.themeId, columnId: task.columnId };
}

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

export function BoardCanvas({ board, onBoardChange, aggregate, focusThemeId }: Props) {
  const [activeId, setActiveId] = useState<string | null>(null);
  const [panel, setPanel] = useState<PanelState>(null);
  const [selectedLabelIds, setSelectedLabelIds] = useState<string[]>([]);
  const [onlyOverdue, setOnlyOverdue] = useState(false);
  const [collapsedThemeIds, setCollapsedThemeIds] = useState<string[]>([]);
  const [searchParams, setSearchParams] = useSearchParams();
  const navigate = useNavigate();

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

  const tasksByTheme = useMemo(() => {
    const byTheme = new Map<string, Map<string, TaskDto[]>>();
    for (const theme of board.themes) {
      const columns = new Map<string, TaskDto[]>();
      for (const column of board.columns) columns.set(column.id, []);
      byTheme.set(theme.id, columns);
    }
    for (const task of filteredRoots) {
      const columns = byTheme.get(task.themeId);
      const list = columns?.get(task.columnId);
      if (list) list.push(task);
    }
    for (const columns of byTheme.values()) {
      for (const list of columns.values()) {
        list.sort((a, b) => a.sortOrder - b.sortOrder);
      }
    }
    return byTheme;
  }, [board.columns, board.themes, filteredRoots]);

  const shownThemes = aggregate
    ? board.themes
    : board.themes.filter((theme) => theme.id === focusThemeId);

  const openCreate = (themeId: string, columnId: string) => {
    setPanel({
      mode: "create",
      draft: emptyDraft(columnId),
      session: ++createSessionSeq,
      themeId,
    });
    syncQuery({ taskId: null });
  };

  const childProgress = useMemo(() => {
    const map = new Map<string, { done: number; total: number }>();
    for (const task of board.tasks) {
      if (!task.parentId) continue;
      const slot = map.get(task.parentId) ?? { done: 0, total: 0 };
      slot.total += 1;
      if (task.completedAt) slot.done += 1;
      map.set(task.parentId, slot);
    }
    return map;
  }, [board.tasks]);

  const renderColumns = (themeId: string) =>
    board.columns.map((column: BoardColumnDto) => (
      <BoardColumnView
        key={`${themeId}:${column.id}`}
        column={column}
        dropId={`drop:${themeId}:${column.id}`}
        tasks={tasksByTheme.get(themeId)?.get(column.id) ?? []}
        columns={board.columns}
        labelsById={labelsById}
        childProgress={childProgress}
        onCreateWorkItem={(columnId) => openCreate(themeId, columnId)}
        onOpenTask={openTask}
        onChangeStatus={(taskId, columnId) => void onChangeStatus(taskId, columnId)}
      />
    ));

  const selectedTask =
    panel?.mode === "edit"
      ? (board.tasks.find((t) => t.id === panel.taskId) ?? null)
      : null;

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

    const target = dropTarget(overId, board.tasks, board.columns);
    const current = board.tasks.find((t) => t.id === taskId);
    if (!target || !current) return;
    if (current.columnId === target.columnId && current.themeId === target.themeId) {
      return;
    }

    const columnChanged = current.columnId !== target.columnId;
    const themeChanged = current.themeId !== target.themeId;
    upsertTask({ ...current, columnId: target.columnId, themeId: target.themeId });
    try {
      const updated = await api.moveTask(taskId, {
        ...(columnChanged ? { columnId: target.columnId } : {}),
        ...(themeChanged ? { themeId: target.themeId } : {}),
      });
      upsertTask(updated);
      if (themeChanged) onBoardChange(await api.board(board.project.id));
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
    const themeId = panel?.mode === "create" ? panel.themeId : focusThemeId;
    if (!themeId) {
      throw new Error("请先选择主题");
    }
    const created = await api.createTask(board.project.id, {
      title: trimmed,
      columnId: draft.columnId,
      descriptionMd: draft.descriptionMd,
      priority: draft.priority,
      startAt: draft.startAt,
      dueAt: draft.dueAt,
      labelIds: draft.labelIds,
      themeId,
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
    await api.deleteTask(panel.taskId);
    closePanel();
    onBoardChange(await api.board(board.project.id));
  };

  const onCreateSubtask = async (title: string) => {
    if (panel?.mode !== "edit") {
      throw new Error("请先保存工作项");
    }
    const parent = board.tasks.find((task) => task.id === panel.taskId);
    if (!parent || parent.depth >= 1) {
      throw new Error("只支持一层子任务");
    }
    const todo = board.columns.find((column) => column.key === "todo");
    if (!todo) {
      throw new Error("缺少待办列");
    }
    await api.createTask(board.project.id, {
      title,
      parentId: parent.id,
      columnId: todo.id,
      priority: "none",
      themeId: parent.themeId,
    });
    onBoardChange(await api.board(board.project.id));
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
          collisionDetection={pointerWithin}
          onDragStart={handleDragStart}
          onDragEnd={(e) => void handleDragEnd(e)}
        >
          {aggregate ? (
            <div className="theme-stack">
              {shownThemes.map((theme) => {
                const collapsed = collapsedThemeIds.includes(theme.id);
                return (
                  <section key={theme.id} className="theme-section">
                    <ThemeSectionHead
                      name={theme.name}
                      collapsed={collapsed}
                      onToggle={() =>
                        setCollapsedThemeIds((prev) =>
                          prev.includes(theme.id)
                            ? prev.filter((id) => id !== theme.id)
                            : [...prev, theme.id],
                        )
                      }
                    />
                    {collapsed ? null : (
                      <div className="board-canvas is-section">{renderColumns(theme.id)}</div>
                    )}
                  </section>
                );
              })}
            </div>
          ) : (
            <div className="board-canvas">{renderColumns(focusThemeId ?? "")}</div>
          )}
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
            tasks={board.tasks}
            onOpenTask={openTask}
            onCreateSubtask={onCreateSubtask}
            onClose={closePanel}
            onDraftChange={(patch) =>
              setPanel((prev) =>
                prev?.mode === "create"
                  ? {
                      mode: "create",
                      session: prev.session,
                      themeId: prev.themeId,
                      draft: { ...prev.draft, ...patch },
                    }
                  : prev,
              )
            }
            onConfirmCreate={onConfirmCreate}
            onConfirmSave={async () => closePanel()}
            onExecute={
              panel.mode === "edit"
                ? async () => {
                    const result = await api.executeTask(panel.taskId);
                    if (!result.squadId) {
                      throw new Error("执行失败，请重试");
                    }
                    navigate(`/squads/${result.squadId}`);
                  }
                : undefined
            }
            onPatch={onPatch}
            onDelete={panel.mode === "edit" ? onDeleteTask : undefined}
          />
        ) : null}
      </div>
    </div>
  );
}
