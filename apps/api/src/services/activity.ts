import { taskActivities, type WorkbenchDb } from "@goosefs/db";
import type { TaskActivityDto } from "@goosefs/types";
import { TaskActivityActionSchema } from "@goosefs/types";
import { asc, desc, eq } from "drizzle-orm";
import { newId, nowIso } from "../lib/util.js";

export function appendActivity(
  db: WorkbenchDb,
  taskId: string,
  action: string,
  field: string | null,
  oldValue: string | null,
  newValue: string | null,
  actorUserId: string | null = null,
): void {
  db.insert(taskActivities)
    .values({
      id: newId(),
      taskId,
      actorUserId,
      action,
      field,
      oldValue,
      newValue,
      createdAt: nowIso(),
    })
    .run();
}

function mapActivity(
  row: typeof taskActivities.$inferSelect,
): TaskActivityDto {
  const parsed = TaskActivityActionSchema.safeParse(row.action);
  return {
    id: row.id,
    taskId: row.taskId,
    actorUserId: row.actorUserId,
    action: parsed.success ? parsed.data : "updated",
    field: row.field,
    oldValue: row.oldValue,
    newValue: row.newValue,
    createdAt: row.createdAt,
  };
}

export function listActivities(
  db: WorkbenchDb,
  taskId: string,
  order: "asc" | "desc" = "desc",
): TaskActivityDto[] {
  const rows = db
    .select()
    .from(taskActivities)
    .where(eq(taskActivities.taskId, taskId))
    .orderBy(
      order === "asc"
        ? asc(taskActivities.createdAt)
        : desc(taskActivities.createdAt),
    )
    .all();
  return rows.map(mapActivity);
}
