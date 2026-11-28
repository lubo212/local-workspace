import { boardColumns, tasks, type WorkbenchDb } from "@goosefs/db";
import type { TaskDto } from "@goosefs/types";
import { and, asc, eq, gte, isNotNull, isNull, lte } from "drizzle-orm";
import { loadTaskLabelMap, mapTask } from "./board.js";

export function listCalendarTasks(
  db: WorkbenchDb,
  projectId: string,
  fromIso: string,
  toIso: string,
): TaskDto[] {
  const rows = db
    .select()
    .from(tasks)
    .where(
      and(
        eq(tasks.projectId, projectId),
        isNull(tasks.deletedAt),
        isNotNull(tasks.dueAt),
        gte(tasks.dueAt, fromIso),
        lte(tasks.dueAt, toIso),
      ),
    )
    .orderBy(asc(tasks.dueAt))
    .all();

  const cancelledIds = new Set(
    db
      .select()
      .from(boardColumns)
      .all()
      .filter((c) => c.key === "cancelled")
      .map((c) => c.id),
  );

  const labelMap = loadTaskLabelMap(
    db,
    rows.map((r) => r.id),
  );

  return rows
    .filter((r) => !cancelledIds.has(r.columnId) || true)
    .map((r) => mapTask(r, labelMap.get(r.id) ?? [], 0));
}
