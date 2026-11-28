import { labels, taskLabels, type WorkbenchDb } from "@goosefs/db";
import type { LabelDto } from "@goosefs/types";
import { and, asc, eq, isNull } from "drizzle-orm";
import { newId, nowIso } from "../lib/util.js";
import { mapLabel } from "./board.js";

export function listWorkspaceLabels(
  db: WorkbenchDb,
  workspaceId: string,
): LabelDto[] {
  return db
    .select()
    .from(labels)
    .where(and(eq(labels.workspaceId, workspaceId), isNull(labels.deletedAt)))
    .orderBy(asc(labels.sortOrder), asc(labels.name))
    .all()
    .map(mapLabel);
}

export function getLabel(
  db: WorkbenchDb,
  workspaceId: string,
  labelId: string,
): LabelDto | null {
  const row = db
    .select()
    .from(labels)
    .where(
      and(
        eq(labels.id, labelId),
        eq(labels.workspaceId, workspaceId),
        isNull(labels.deletedAt),
      ),
    )
    .get();
  return row ? mapLabel(row) : null;
}

export function createLabel(
  db: WorkbenchDb,
  workspaceId: string,
  body: { name: string; color: string },
): LabelDto {
  const name = body.name.trim();
  if (!name) {
    throw Object.assign(new Error("标签名称不能为空"), { status: 400 });
  }
  const color = body.color.trim() || "#6b7280";
  const existing = db
    .select()
    .from(labels)
    .where(
      and(
        eq(labels.workspaceId, workspaceId),
        eq(labels.name, name),
        isNull(labels.deletedAt),
      ),
    )
    .get();
  if (existing) {
    throw Object.assign(new Error("标签名称已存在"), { status: 400 });
  }

  const createdAt = nowIso();
  const id = newId();
  const sortOrder = listWorkspaceLabels(db, workspaceId).length;
  db.insert(labels)
    .values({
      id,
      workspaceId,
      name,
      color,
      sortOrder,
      createdAt,
      updatedAt: createdAt,
    })
    .run();

  const dto = getLabel(db, workspaceId, id);
  if (!dto) throw new Error("创建后读取失败");
  return dto;
}

export function patchLabel(
  db: WorkbenchDb,
  workspaceId: string,
  labelId: string,
  body: { name?: string; color?: string },
): LabelDto {
  const row = db
    .select()
    .from(labels)
    .where(
      and(
        eq(labels.id, labelId),
        eq(labels.workspaceId, workspaceId),
        isNull(labels.deletedAt),
      ),
    )
    .get();
  if (!row) {
    throw Object.assign(new Error("标签不存在"), { status: 404 });
  }

  const updates: Partial<typeof labels.$inferInsert> = {
    updatedAt: nowIso(),
  };

  if (body.name !== undefined) {
    const name = body.name.trim();
    if (!name) {
      throw Object.assign(new Error("标签名称不能为空"), { status: 400 });
    }
    if (name !== row.name) {
      const clash = db
        .select()
        .from(labels)
        .where(
          and(
            eq(labels.workspaceId, workspaceId),
            eq(labels.name, name),
            isNull(labels.deletedAt),
          ),
        )
        .get();
      if (clash && clash.id !== labelId) {
        throw Object.assign(new Error("标签名称已存在"), { status: 400 });
      }
      updates.name = name;
    }
  }

  if (body.color !== undefined) {
    const color = body.color.trim();
    if (!color) {
      throw Object.assign(new Error("标签颜色不能为空"), { status: 400 });
    }
    updates.color = color;
  }

  db.update(labels).set(updates).where(eq(labels.id, labelId)).run();
  // Tasks store label ids via junction — rename/recolor is reflected immediately.
  const dto = getLabel(db, workspaceId, labelId);
  if (!dto) throw new Error("更新后读取失败");
  return dto;
}

/**
 * Soft-delete label and clear all task_labels junctions so work items
 * no longer reference the removed label.
 */
export function deleteLabel(
  db: WorkbenchDb,
  workspaceId: string,
  labelId: string,
): boolean {
  const row = db
    .select()
    .from(labels)
    .where(
      and(
        eq(labels.id, labelId),
        eq(labels.workspaceId, workspaceId),
        isNull(labels.deletedAt),
      ),
    )
    .get();
  if (!row) return false;

  db.delete(taskLabels).where(eq(taskLabels.labelId, labelId)).run();

  const deletedAt = nowIso();
  // Free unique (workspace, name) for future reuse after soft-delete.
  db.update(labels)
    .set({
      deletedAt,
      updatedAt: deletedAt,
      name: `${row.name}__deleted__${labelId.slice(0, 8)}`,
    })
    .where(eq(labels.id, labelId))
    .run();
  return true;
}

