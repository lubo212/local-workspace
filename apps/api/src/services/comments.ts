import {
  taskCommentReactions,
  taskComments,
  users,
  type WorkbenchDb,
} from "@goosefs/db";
import type {
  CreateCommentBody,
  PatchCommentBody,
  TaskCommentDto,
} from "@goosefs/types";
import { and, asc, eq, inArray, isNull } from "drizzle-orm";
import { appendActivity } from "./activity.js";
import { getTaskRow } from "./board.js";
import { newId, nowIso } from "../lib/util.js";

function requireTask(db: WorkbenchDb, taskId: string): void {
  if (!getTaskRow(db, taskId)) {
    throw Object.assign(new Error("任务不存在"), { status: 404 });
  }
}

function accountById(
  db: WorkbenchDb,
  userIds: string[],
): Map<string, string> {
  const map = new Map<string, string>();
  if (userIds.length === 0) return map;
  const rows = db
    .select({ id: users.id, account: users.account })
    .from(users)
    .where(inArray(users.id, userIds))
    .all();
  for (const row of rows) map.set(row.id, row.account);
  return map;
}

function reactionsForComments(
  db: WorkbenchDb,
  commentIds: string[],
  currentUserId: string,
): Map<string, TaskCommentDto["reactions"]> {
  const result = new Map<string, TaskCommentDto["reactions"]>();
  if (commentIds.length === 0) return result;

  const rows = db
    .select()
    .from(taskCommentReactions)
    .where(inArray(taskCommentReactions.commentId, commentIds))
    .all();

  const grouped = new Map<
    string,
    Map<string, { count: number; reactedByMe: boolean }>
  >();

  for (const row of rows) {
    let byEmoji = grouped.get(row.commentId);
    if (!byEmoji) {
      byEmoji = new Map();
      grouped.set(row.commentId, byEmoji);
    }
    const prev = byEmoji.get(row.emoji) ?? { count: 0, reactedByMe: false };
    prev.count += 1;
    if (row.userId === currentUserId) prev.reactedByMe = true;
    byEmoji.set(row.emoji, prev);
  }

  for (const [commentId, byEmoji] of grouped) {
    result.set(
      commentId,
      [...byEmoji.entries()].map(([emoji, info]) => ({
        emoji,
        count: info.count,
        reactedByMe: info.reactedByMe,
      })),
    );
  }
  return result;
}

function mapComment(
  row: typeof taskComments.$inferSelect,
  authorAccount: string,
  currentUserId: string,
  reactions: TaskCommentDto["reactions"],
): TaskCommentDto {
  return {
    id: row.id,
    taskId: row.taskId,
    authorUserId: row.authorUserId,
    authorAccount,
    parentId: row.parentId,
    bodyMd: row.bodyMd,
    createdAt: row.createdAt,
    updatedAt: row.updatedAt,
    editedAt: row.editedAt,
    canEdit: row.authorUserId === currentUserId,
    reactions,
  };
}

export function listComments(
  db: WorkbenchDb,
  taskId: string,
  currentUserId: string,
): TaskCommentDto[] {
  requireTask(db, taskId);
  const rows = db
    .select()
    .from(taskComments)
    .where(
      and(eq(taskComments.taskId, taskId), isNull(taskComments.deletedAt)),
    )
    .orderBy(asc(taskComments.createdAt))
    .all();

  const authorIds = [...new Set(rows.map((r) => String(r.authorUserId)))];
  const accounts = accountById(db, authorIds);
  const reactionMap = reactionsForComments(
    db,
    rows.map((r) => String(r.id)),
    currentUserId,
  );

  return rows.map((row) =>
    mapComment(
      row,
      accounts.get(row.authorUserId) ?? "用户",
      currentUserId,
      reactionMap.get(row.id) ?? [],
    ),
  );
}

export function createComment(
  db: WorkbenchDb,
  taskId: string,
  authorUserId: string,
  body: CreateCommentBody,
): TaskCommentDto {
  requireTask(db, taskId);

  const parentId = body.parentId ?? null;
  if (parentId) {
    const parent = db
      .select()
      .from(taskComments)
      .where(
        and(
          eq(taskComments.id, parentId),
          eq(taskComments.taskId, taskId),
          isNull(taskComments.deletedAt),
        ),
      )
      .get();
    if (!parent) {
      throw Object.assign(new Error("父评论不存在"), { status: 400 });
    }
    if (parent.parentId !== null) {
      throw Object.assign(new Error("仅支持一层回复"), { status: 400 });
    }
  }

  const createdAt = nowIso();
  const id = newId();
  db.insert(taskComments)
    .values({
      id,
      taskId,
      authorUserId,
      parentId,
      bodyMd: body.bodyMd,
      createdAt,
      updatedAt: createdAt,
      editedAt: null,
      deletedAt: null,
    })
    .run();

  appendActivity(
    db,
    taskId,
    "commented",
    null,
    null,
    id,
    authorUserId,
  );

  const accounts = accountById(db, [authorUserId]);
  const row = db
    .select()
    .from(taskComments)
    .where(eq(taskComments.id, id))
    .get()!;
  return mapComment(
    row,
    accounts.get(authorUserId) ?? "用户",
    authorUserId,
    [],
  );
}

export function patchComment(
  db: WorkbenchDb,
  taskId: string,
  commentId: string,
  currentUserId: string,
  body: PatchCommentBody,
): TaskCommentDto {
  requireTask(db, taskId);
  const row = db
    .select()
    .from(taskComments)
    .where(
      and(
        eq(taskComments.id, commentId),
        eq(taskComments.taskId, taskId),
        isNull(taskComments.deletedAt),
      ),
    )
    .get();
  if (!row) {
    throw Object.assign(new Error("评论不存在"), { status: 404 });
  }
  if (row.authorUserId !== currentUserId) {
    throw Object.assign(new Error("仅作者可编辑"), { status: 403 });
  }

  const updatedAt = nowIso();
  db.update(taskComments)
    .set({
      bodyMd: body.bodyMd,
      updatedAt,
      editedAt: updatedAt,
    })
    .where(eq(taskComments.id, commentId))
    .run();

  appendActivity(
    db,
    taskId,
    "comment_edited",
    null,
    null,
    commentId,
    currentUserId,
  );

  const fresh = db
    .select()
    .from(taskComments)
    .where(eq(taskComments.id, commentId))
    .get()!;
  const accounts = accountById(db, [fresh.authorUserId]);
  const reactionMap = reactionsForComments(db, [commentId], currentUserId);
  return mapComment(
    fresh,
    accounts.get(fresh.authorUserId) ?? "用户",
    currentUserId,
    reactionMap.get(commentId) ?? [],
  );
}

export function softDeleteComment(
  db: WorkbenchDb,
  taskId: string,
  commentId: string,
  currentUserId: string,
): boolean {
  requireTask(db, taskId);
  const row = db
    .select()
    .from(taskComments)
    .where(
      and(
        eq(taskComments.id, commentId),
        eq(taskComments.taskId, taskId),
        isNull(taskComments.deletedAt),
      ),
    )
    .get();
  if (!row) return false;
  if (row.authorUserId !== currentUserId) {
    throw Object.assign(new Error("仅作者可删除"), { status: 403 });
  }

  const deletedAt = nowIso();
  db.update(taskComments)
    .set({ deletedAt, updatedAt: deletedAt })
    .where(eq(taskComments.id, commentId))
    .run();

  appendActivity(
    db,
    taskId,
    "comment_deleted",
    null,
    null,
    commentId,
    currentUserId,
  );
  return true;
}

/** PUT = 添加反应（已存在则幂等）；再点取消走 DELETE */
export function addReaction(
  db: WorkbenchDb,
  taskId: string,
  commentId: string,
  userId: string,
  emoji: string,
): TaskCommentDto {
  requireTask(db, taskId);
  const comment = db
    .select()
    .from(taskComments)
    .where(
      and(
        eq(taskComments.id, commentId),
        eq(taskComments.taskId, taskId),
        isNull(taskComments.deletedAt),
      ),
    )
    .get();
  if (!comment) {
    throw Object.assign(new Error("评论不存在"), { status: 404 });
  }

  const existing = db
    .select()
    .from(taskCommentReactions)
    .where(
      and(
        eq(taskCommentReactions.commentId, commentId),
        eq(taskCommentReactions.userId, userId),
        eq(taskCommentReactions.emoji, emoji),
      ),
    )
    .get();

  if (!existing) {
    db.insert(taskCommentReactions)
      .values({
        commentId,
        userId,
        emoji,
        createdAt: nowIso(),
      })
      .run();
  }

  const accounts = accountById(db, [comment.authorUserId]);
  const reactionMap = reactionsForComments(db, [commentId], userId);
  return mapComment(
    comment,
    accounts.get(comment.authorUserId) ?? "用户",
    userId,
    reactionMap.get(commentId) ?? [],
  );
}

export function removeReaction(
  db: WorkbenchDb,
  taskId: string,
  commentId: string,
  userId: string,
  emoji: string,
): TaskCommentDto {
  requireTask(db, taskId);
  const comment = db
    .select()
    .from(taskComments)
    .where(
      and(
        eq(taskComments.id, commentId),
        eq(taskComments.taskId, taskId),
        isNull(taskComments.deletedAt),
      ),
    )
    .get();
  if (!comment) {
    throw Object.assign(new Error("评论不存在"), { status: 404 });
  }

  db.delete(taskCommentReactions)
    .where(
      and(
        eq(taskCommentReactions.commentId, commentId),
        eq(taskCommentReactions.userId, userId),
        eq(taskCommentReactions.emoji, emoji),
      ),
    )
    .run();

  const accounts = accountById(db, [comment.authorUserId]);
  const reactionMap = reactionsForComments(db, [commentId], userId);
  return mapComment(
    comment,
    accounts.get(comment.authorUserId) ?? "用户",
    userId,
    reactionMap.get(commentId) ?? [],
  );
}
