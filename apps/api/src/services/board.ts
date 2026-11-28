import {
  boardColumns,
  labels,
  projects,
  taskLabels,
  tasks,
  type WorkbenchDb,
} from "@goosefs/db";
import type {
  BoardColumnDto,
  BoardColumnKey,
  LabelDto,
  ProjectDto,
  TaskDto,
} from "@goosefs/types";
import { and, asc, eq, isNull, sql } from "drizzle-orm";
import { nowIso } from "../lib/util.js";

export function mapProject(row: typeof projects.$inferSelect): ProjectDto {
  return {
    id: row.id,
    name: row.name,
    slug: row.slug,
    sortOrder: row.sortOrder,
    archived: row.archived === 1,
  };
}

export function mapColumn(row: typeof boardColumns.$inferSelect): BoardColumnDto {
  return {
    id: row.id,
    key: row.key as BoardColumnKey,
    name: row.name,
    sortOrder: row.sortOrder,
  };
}

export function mapLabel(row: typeof labels.$inferSelect): LabelDto {
  return {
    id: row.id,
    name: row.name,
    color: row.color,
    sortOrder: row.sortOrder,
  };
}

export function listProjects(db: WorkbenchDb, workspaceId: string): ProjectDto[] {
  return db
    .select()
    .from(projects)
    .where(
      and(eq(projects.workspaceId, workspaceId), eq(projects.archived, 0)),
    )
    .orderBy(asc(projects.sortOrder), asc(projects.name))
    .all()
    .map(mapProject);
}

export function getProject(
  db: WorkbenchDb,
  workspaceId: string,
  projectId: string,
): ProjectDto | null {
  const row = db
    .select()
    .from(projects)
    .where(
      and(eq(projects.id, projectId), eq(projects.workspaceId, workspaceId)),
    )
    .get();
  return row ? mapProject(row) : null;
}

/** Soft-delete via archived flag (listProjects already filters archived=0). */
export function archiveProject(
  db: WorkbenchDb,
  workspaceId: string,
  projectId: string,
): boolean {
  const row = db
    .select()
    .from(projects)
    .where(
      and(
        eq(projects.id, projectId),
        eq(projects.workspaceId, workspaceId),
        eq(projects.archived, 0),
      ),
    )
    .get();
  if (!row) return false;
  const updatedAt = nowIso();
  db.update(projects)
    .set({ archived: 1, updatedAt })
    .where(eq(projects.id, projectId))
    .run();
  return true;
}

export function listLabels(db: WorkbenchDb, workspaceId: string): LabelDto[] {
  return db
    .select()
    .from(labels)
    .where(and(eq(labels.workspaceId, workspaceId), isNull(labels.deletedAt)))
    .orderBy(asc(labels.sortOrder), asc(labels.name))
    .all()
    .map(mapLabel);
}

export function listWorkspaceColumns(
  db: WorkbenchDb,
  workspaceId: string,
): BoardColumnDto[] {
  return db
    .select()
    .from(boardColumns)
    .where(eq(boardColumns.workspaceId, workspaceId))
    .orderBy(asc(boardColumns.sortOrder))
    .all()
    .map(mapColumn);
}

export function loadTaskLabelMap(
  db: WorkbenchDb,
  taskIds: string[],
): Map<string, string[]> {
  const map = new Map<string, string[]>();
  if (taskIds.length === 0) return map;

  const rows = db
    .select()
    .from(taskLabels)
    .all()
    .filter((r) => taskIds.includes(r.taskId));

  for (const row of rows) {
    const list = map.get(row.taskId) ?? [];
    list.push(row.labelId);
    map.set(row.taskId, list);
  }
  return map;
}

export function mapTask(
  row: typeof tasks.$inferSelect,
  labelIds: string[],
  childCount = 0,
): TaskDto {
  return {
    id: row.id,
    projectId: row.projectId,
    parentId: row.parentId,
    columnId: row.columnId,
    title: row.title,
    descriptionMd: row.descriptionMd,
    priority: row.priority as TaskDto["priority"],
    startAt: row.startAt,
    dueAt: row.dueAt,
    taskType: row.taskType as TaskDto["taskType"],
    depth: row.depth,
    sortOrder: row.sortOrder,
    completedAt: row.completedAt,
    updatedAt: row.updatedAt,
    labelIds,
    childCount,
  };
}

export function getBoard(db: WorkbenchDb, workspaceId: string, projectId: string) {
  const project = getProject(db, workspaceId, projectId);
  if (!project) return null;

  const columns = listWorkspaceColumns(db, workspaceId);
  const labelsList = listLabels(db, workspaceId);

  const taskRows = db
    .select()
    .from(tasks)
    .where(and(eq(tasks.projectId, projectId), isNull(tasks.deletedAt)))
    .orderBy(asc(tasks.sortOrder), asc(tasks.createdAt))
    .all();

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

  const taskDtos = taskRows.map((row) =>
    mapTask(
      row,
      labelMap.get(row.id) ?? [],
      childCountByParent.get(row.id) ?? 0,
    ),
  );

  return {
    project,
    columns,
    tasks: taskDtos,
    labels: labelsList,
  };
}

export function getTaskRow(db: WorkbenchDb, taskId: string) {
  return db
    .select()
    .from(tasks)
    .where(and(eq(tasks.id, taskId), isNull(tasks.deletedAt)))
    .get();
}

export function nextSortInColumn(
  db: WorkbenchDb,
  projectId: string,
  columnId: string,
): number {
  const row = db
    .select({ max: sql<number>`coalesce(max(${tasks.sortOrder}), -1)` })
    .from(tasks)
    .where(
      and(
        eq(tasks.projectId, projectId),
        eq(tasks.columnId, columnId),
        isNull(tasks.deletedAt),
        isNull(tasks.parentId),
      ),
    )
    .get();
  return (row?.max ?? -1) + 1;
}
