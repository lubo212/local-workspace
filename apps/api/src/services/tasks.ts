import {
  boardColumns,
  projects,
  taskLabels,
  tasks,
  type WorkbenchDb,
} from "@goosefs/db";
import {
  isDueDateOverdue,
  type CreateTaskBody,
  type MoveTaskBody,
  type PatchTaskBody,
  type TaskDto,
  type TaskPriority,
} from "@goosefs/types";
import { and, asc, eq, isNull } from "drizzle-orm";
import { appendActivity } from "./activity.js";
import {
  getTaskRow,
  loadTaskLabelMap,
  mapTask,
  nextSortInColumn,
} from "./board.js";
import { newId, nowIso } from "../lib/util.js";

export type ListTasksQuery = {
  overdue?: boolean;
  projectId?: string;
  labelId?: string;
  priority?: TaskPriority;
};

/** 逾期：有到期日、未完成、未删除，且不在「取消」列 */
export function listTasks(
  db: WorkbenchDb,
  workspaceId: string,
  query: ListTasksQuery = {},
): TaskDto[] {
  const projectRows = db
    .select()
    .from(projects)
    .where(eq(projects.workspaceId, workspaceId))
    .all();
  const projectIds = new Set(
    query.projectId
      ? projectRows.filter((p) => p.id === query.projectId).map((p) => p.id)
      : projectRows.map((p) => p.id),
  );
  if (projectIds.size === 0) return [];

  const cancelledColumnIds = new Set(
    db
      .select()
      .from(boardColumns)
      .where(
        and(
          eq(boardColumns.workspaceId, workspaceId),
          eq(boardColumns.key, "cancelled"),
        ),
      )
      .all()
      .map((c) => c.id),
  );

  let taskRows = db
    .select()
    .from(tasks)
    .where(isNull(tasks.deletedAt))
    .orderBy(asc(tasks.sortOrder), asc(tasks.createdAt))
    .all()
    .filter((row) => projectIds.has(row.projectId));

  if (query.priority) {
    taskRows = taskRows.filter((row) => row.priority === query.priority);
  }

  if (query.overdue) {
    // 上海日历日：due 日 == 今天不算逾期；仅 due 日 < 今天
    taskRows = taskRows.filter(
      (row) =>
        isDueDateOverdue(row.dueAt) &&
        row.completedAt == null &&
        !cancelledColumnIds.has(row.columnId),
    );
  }

  if (query.labelId) {
    const withLabel = new Set(
      db
        .select()
        .from(taskLabels)
        .where(eq(taskLabels.labelId, query.labelId))
        .all()
        .map((r) => r.taskId),
    );
    taskRows = taskRows.filter((row) => withLabel.has(row.id));
  }

  const labelMap = loadTaskLabelMap(
    db,
    taskRows.map((t) => t.id),
  );
  const childCountByParent = new Map<string, number>();
  for (const row of taskRows) {
    if (row.parentId) {
      childCountByParent.set(
        row.parentId,
        (childCountByParent.get(row.parentId) ?? 0) + 1,
      );
    }
  }

  return taskRows.map((row) =>
    mapTask(
      row,
      labelMap.get(row.id) ?? [],
      childCountByParent.get(row.id) ?? 0,
    ),
  );
}

function replaceLabels(
  db: WorkbenchDb,
  taskId: string,
  labelIds: string[],
): void {
  db.delete(taskLabels).where(eq(taskLabels.taskId, taskId)).run();
  const createdAt = nowIso();
  if (labelIds.length === 0) return;
  db.insert(taskLabels)
    .values(labelIds.map((labelId) => ({ taskId, labelId, createdAt })))
    .run();
}

function toTaskDto(db: WorkbenchDb, taskId: string): TaskDto | null {
  const row = getTaskRow(db, taskId);
  if (!row) return null;
  const labelMap = loadTaskLabelMap(db, [taskId]);
  const children = db
    .select()
    .from(tasks)
    .where(and(eq(tasks.parentId, taskId), isNull(tasks.deletedAt)))
    .all();
  return mapTask(row, labelMap.get(taskId) ?? [], children.length);
}

function applyCompletedAt(
  columnKey: string | undefined,
  prevColumnKey: string | undefined,
  prevCompletedAt: string | null,
): string | null {
  if (columnKey === "done") {
    if (prevColumnKey === "done") return prevCompletedAt;
    return nowIso();
  }
  if (prevColumnKey === "done" && columnKey && columnKey !== "done") {
    return null;
  }
  return prevCompletedAt;
}

function columnKeyById(db: WorkbenchDb, columnId: string): string | undefined {
  return db.select().from(boardColumns).where(eq(boardColumns.id, columnId)).get()
    ?.key;
}

/** Compare calendar days (YYYY-MM-DD prefix); due must be >= start when both set. */
function assertDueNotBeforeStart(
  startAt: string | null | undefined,
  dueAt: string | null | undefined,
): void {
  if (!startAt || !dueAt) return;
  const startDay = startAt.slice(0, 10);
  const dueDay = dueAt.slice(0, 10);
  if (dueDay < startDay) {
    throw Object.assign(new Error("到期日不能早于开始日期"), { status: 400 });
  }
}

export function createTask(
  db: WorkbenchDb,
  projectId: string,
  defaultTodoColumnId: string,
  body: CreateTaskBody,
): TaskDto {
  const parentId = body.parentId ?? null;
  let depth = 0;
  if (parentId) {
    const parent = getTaskRow(db, parentId);
    if (!parent || parent.projectId !== projectId) {
      throw Object.assign(new Error("父任务不存在"), { status: 400 });
    }
    if (parent.depth >= 4) {
      throw Object.assign(new Error("子任务深度不能超过 5 层"), { status: 400 });
    }
    depth = parent.depth + 1;
  }

  const columnId = body.columnId ?? defaultTodoColumnId;
  const col = db
    .select()
    .from(boardColumns)
    .where(eq(boardColumns.id, columnId))
    .get();
  if (!col) {
    throw Object.assign(new Error("看板列不存在"), { status: 400 });
  }

  assertDueNotBeforeStart(body.startAt, body.dueAt);

  const createdAt = nowIso();
  const taskId = newId();
  const sortOrder = nextSortInColumn(db, projectId, columnId);
  const completedAt =
    col.key === "done" ? createdAt : null;

  db.insert(tasks)
    .values({
      id: taskId,
      projectId,
      parentId,
      columnId,
      title: body.title.trim(),
      descriptionMd: body.descriptionMd ?? "",
      priority: body.priority ?? "none",
      startAt: body.startAt ?? null,
      dueAt: body.dueAt ?? null,
      taskType: "human",
      depth,
      sortOrder,
      completedAt,
      createdAt,
      updatedAt: createdAt,
    })
    .run();

  if (body.labelIds?.length) {
    replaceLabels(db, taskId, body.labelIds);
  }

  appendActivity(db, taskId, "created", null, null, body.title.trim());

  const dto = toTaskDto(db, taskId);
  if (!dto) throw new Error("创建后读取失败");
  return dto;
}

export function moveTask(
  db: WorkbenchDb,
  taskId: string,
  body: MoveTaskBody,
): TaskDto {
  const row = getTaskRow(db, taskId);
  if (!row) {
    throw Object.assign(new Error("任务不存在"), { status: 404 });
  }

  const nextColumnId = body.columnId ?? row.columnId;
  const prevKey = columnKeyById(db, row.columnId);
  const nextKey = columnKeyById(db, nextColumnId);
  if (!nextKey) {
    throw Object.assign(new Error("看板列不存在"), { status: 400 });
  }

  let nextParentId = body.parentId === undefined ? row.parentId : body.parentId;
  let nextDepth = row.depth;

  if (body.parentId !== undefined) {
    if (body.parentId === null) {
      nextParentId = null;
      nextDepth = 0;
    } else {
      const parent = getTaskRow(db, body.parentId);
      if (!parent || parent.projectId !== row.projectId) {
        throw Object.assign(new Error("父任务不存在"), { status: 400 });
      }
      if (parent.depth >= 4) {
        throw Object.assign(new Error("子任务深度不能超过 5 层"), {
          status: 400,
        });
      }
      nextParentId = parent.id;
      nextDepth = parent.depth + 1;
    }
  }

  const sortOrder =
    body.sortOrder ??
    (nextColumnId !== row.columnId
      ? nextSortInColumn(db, row.projectId, nextColumnId)
      : row.sortOrder);

  const completedAt = applyCompletedAt(nextKey, prevKey, row.completedAt);
  const updatedAt = nowIso();

  db.update(tasks)
    .set({
      columnId: nextColumnId,
      parentId: nextParentId,
      depth: nextDepth,
      sortOrder,
      completedAt,
      updatedAt,
    })
    .where(eq(tasks.id, taskId))
    .run();

  if (nextColumnId !== row.columnId) {
    appendActivity(
      db,
      taskId,
      "moved",
      "status",
      prevKey ?? null,
      nextKey,
    );
  }
  if (completedAt !== row.completedAt) {
    appendActivity(
      db,
      taskId,
      "updated",
      "completed_at",
      row.completedAt,
      completedAt,
    );
  }

  const dto = toTaskDto(db, taskId);
  if (!dto) throw new Error("移动后读取失败");
  return dto;
}

export function patchTask(
  db: WorkbenchDb,
  taskId: string,
  body: PatchTaskBody,
): TaskDto {
  const row = getTaskRow(db, taskId);
  if (!row) {
    throw Object.assign(new Error("任务不存在"), { status: 404 });
  }

  if (body.columnId && body.columnId !== row.columnId) {
    moveTask(db, taskId, { columnId: body.columnId });
  }

  const fresh = getTaskRow(db, taskId)!;
  const nextStart =
    body.startAt !== undefined ? body.startAt : fresh.startAt;
  const nextDue = body.dueAt !== undefined ? body.dueAt : fresh.dueAt;
  assertDueNotBeforeStart(nextStart, nextDue);

  const updates: Partial<typeof tasks.$inferInsert> = {
    updatedAt: nowIso(),
  };

  const logField = (field: string, oldValue: string | null, newValue: string | null) => {
    if (oldValue !== newValue) {
      appendActivity(db, taskId, "updated", field, oldValue, newValue);
    }
  };

  if (body.title !== undefined && body.title.trim() !== fresh.title) {
    logField("title", fresh.title, body.title.trim());
    updates.title = body.title.trim();
  }
  if (
    body.descriptionMd !== undefined &&
    body.descriptionMd !== fresh.descriptionMd
  ) {
    logField("description_md", fresh.descriptionMd, body.descriptionMd);
    updates.descriptionMd = body.descriptionMd;
  }
  if (body.priority !== undefined && body.priority !== fresh.priority) {
    logField("priority", fresh.priority, body.priority);
    updates.priority = body.priority;
  }
  if (body.startAt !== undefined && body.startAt !== fresh.startAt) {
    logField("start_at", fresh.startAt, body.startAt);
    updates.startAt = body.startAt;
  }
  if (body.dueAt !== undefined && body.dueAt !== fresh.dueAt) {
    logField("due_at", fresh.dueAt, body.dueAt);
    updates.dueAt = body.dueAt;
  }
  if (body.parentId !== undefined) {
    moveTask(db, taskId, { parentId: body.parentId });
  }

  db.update(tasks).set(updates).where(eq(tasks.id, taskId)).run();

  if (body.labelIds) {
    const prev = loadTaskLabelMap(db, [taskId]).get(taskId) ?? [];
    const next = [...body.labelIds].sort();
    const prevSorted = [...prev].sort();
    if (prevSorted.join(",") !== next.join(",")) {
      replaceLabels(db, taskId, body.labelIds);
      appendActivity(
        db,
        taskId,
        "updated",
        "labels",
        prevSorted.join(","),
        next.join(","),
      );
    }
  }

  const dto = toTaskDto(db, taskId);
  if (!dto) throw new Error("更新后读取失败");
  return dto;
}

export function getTask(db: WorkbenchDb, taskId: string): TaskDto | null {
  return toTaskDto(db, taskId);
}

export function softDeleteTask(db: WorkbenchDb, taskId: string): boolean {
  const row = getTaskRow(db, taskId);
  if (!row) return false;
  const deletedAt = nowIso();
  db.update(tasks)
    .set({ deletedAt, updatedAt: deletedAt })
    .where(eq(tasks.id, taskId))
    .run();
  appendActivity(db, taskId, "deleted", null, null, null);
  return true;
}
