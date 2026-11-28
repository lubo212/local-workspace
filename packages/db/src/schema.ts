import { sql } from "drizzle-orm";
import {
  type AnySQLiteColumn,
  check,
  index,
  integer,
  primaryKey,
  sqliteTable,
  text,
  uniqueIndex,
} from "drizzle-orm/sqlite-core";

export const users = sqliteTable("users", {
  id: text("id").primaryKey(),
  account: text("account").notNull().unique(),
  passwordHash: text("password_hash").notNull(),
  createdAt: text("created_at").notNull(),
});

export const sessions = sqliteTable(
  "sessions",
  {
    id: text("id").primaryKey(),
    userId: text("user_id")
      .notNull()
      .references(() => users.id),
    tokenHash: text("token_hash").notNull().unique(),
    expiresAt: text("expires_at").notNull(),
  },
  (t) => [
    index("sessions_user_id_idx").on(t.userId),
    index("sessions_expires_at_idx").on(t.expiresAt),
  ],
);

export const workspaces = sqliteTable("workspaces", {
  id: text("id").primaryKey(),
  userId: text("user_id")
    .notNull()
    .unique()
    .references(() => users.id),
  name: text("name").notNull(),
  createdAt: text("created_at").notNull(),
});

export const projects = sqliteTable(
  "projects",
  {
    id: text("id").primaryKey(),
    workspaceId: text("workspace_id")
      .notNull()
      .references(() => workspaces.id),
    name: text("name").notNull(),
    slug: text("slug").notNull(),
    sortOrder: integer("sort_order").notNull().default(0),
    archived: integer("archived").notNull().default(0),
    createdAt: text("created_at").notNull(),
    updatedAt: text("updated_at").notNull(),
  },
  (t) => [
    uniqueIndex("projects_workspace_slug_uidx").on(t.workspaceId, t.slug),
    index("projects_workspace_archived_sort_idx").on(
      t.workspaceId,
      t.archived,
      t.sortOrder,
    ),
  ],
);

export const boardColumns = sqliteTable(
  "board_columns",
  {
    id: text("id").primaryKey(),
    workspaceId: text("workspace_id")
      .notNull()
      .references(() => workspaces.id),
    key: text("key").notNull(),
    name: text("name").notNull(),
    sortOrder: integer("sort_order").notNull(),
  },
  (t) => [
    uniqueIndex("board_columns_workspace_key_uidx").on(t.workspaceId, t.key),
    index("board_columns_workspace_sort_idx").on(t.workspaceId, t.sortOrder),
  ],
);

export const labels = sqliteTable(
  "labels",
  {
    id: text("id").primaryKey(),
    workspaceId: text("workspace_id")
      .notNull()
      .references(() => workspaces.id),
    name: text("name").notNull(),
    color: text("color").notNull(),
    sortOrder: integer("sort_order").notNull().default(0),
    createdAt: text("created_at").notNull(),
    updatedAt: text("updated_at").notNull(),
    deletedAt: text("deleted_at"),
  },
  (t) => [
    uniqueIndex("labels_workspace_name_uidx").on(t.workspaceId, t.name),
    index("labels_workspace_sort_idx").on(t.workspaceId, t.sortOrder),
  ],
);

export const tasks = sqliteTable(
  "tasks",
  {
    id: text("id").primaryKey(),
    projectId: text("project_id")
      .notNull()
      .references(() => projects.id),
    parentId: text("parent_id").references((): AnySQLiteColumn => tasks.id),
    columnId: text("column_id")
      .notNull()
      .references(() => boardColumns.id),
    title: text("title").notNull(),
    descriptionMd: text("description_md").notNull().default(""),
    priority: text("priority").notNull().default("none"),
    startAt: text("start_at"),
    dueAt: text("due_at"),
    taskType: text("task_type").notNull().default("human"),
    depth: integer("depth").notNull().default(0),
    sortOrder: integer("sort_order").notNull().default(0),
    completedAt: text("completed_at"),
    createdAt: text("created_at").notNull(),
    updatedAt: text("updated_at").notNull(),
    deletedAt: text("deleted_at"),
  },
  (t) => [
    check("tasks_depth_check", sql`${t.depth} BETWEEN 0 AND 4`),
    check(
      "tasks_parent_depth_check",
      sql`${t.parentId} IS NULL OR ${t.depth} > 0`,
    ),
    check(
      "tasks_priority_check",
      sql`${t.priority} IN ('none','urgent','high','medium','low')`,
    ),
    index("tasks_project_column_sort_idx").on(
      t.projectId,
      t.columnId,
      t.sortOrder,
    ),
    index("tasks_project_parent_sort_idx").on(
      t.projectId,
      t.parentId,
      t.sortOrder,
    ),
    index("tasks_project_priority_idx").on(t.projectId, t.priority),
    index("tasks_updated_at_idx").on(t.updatedAt),
    index("tasks_project_due_at_idx").on(t.projectId, t.dueAt),
    index("tasks_project_start_at_idx").on(t.projectId, t.startAt),
  ],
);

export const taskLabels = sqliteTable(
  "task_labels",
  {
    taskId: text("task_id")
      .notNull()
      .references(() => tasks.id),
    labelId: text("label_id")
      .notNull()
      .references(() => labels.id),
    createdAt: text("created_at").notNull(),
  },
  (t) => [
    primaryKey({ columns: [t.taskId, t.labelId] }),
    index("task_labels_label_task_idx").on(t.labelId, t.taskId),
  ],
);

export const taskComments = sqliteTable(
  "task_comments",
  {
    id: text("id").primaryKey(),
    taskId: text("task_id")
      .notNull()
      .references(() => tasks.id),
    authorUserId: text("author_user_id")
      .notNull()
      .references(() => users.id),
    parentId: text("parent_id").references(
      (): AnySQLiteColumn => taskComments.id,
    ),
    bodyMd: text("body_md").notNull(),
    createdAt: text("created_at").notNull(),
    updatedAt: text("updated_at").notNull(),
    editedAt: text("edited_at"),
    deletedAt: text("deleted_at"),
  },
  (t) => [
    index("task_comments_task_created_idx").on(t.taskId, t.createdAt),
    index("task_comments_parent_created_idx").on(t.parentId, t.createdAt),
    index("task_comments_updated_at_idx").on(t.updatedAt),
  ],
);

export const taskCommentReactions = sqliteTable(
  "task_comment_reactions",
  {
    commentId: text("comment_id")
      .notNull()
      .references(() => taskComments.id),
    userId: text("user_id")
      .notNull()
      .references(() => users.id),
    emoji: text("emoji").notNull(),
    createdAt: text("created_at").notNull(),
  },
  (t) => [
    primaryKey({ columns: [t.commentId, t.userId, t.emoji] }),
  ],
);

export const taskActivities = sqliteTable(
  "task_activities",
  {
    id: text("id").primaryKey(),
    taskId: text("task_id")
      .notNull()
      .references(() => tasks.id),
    actorUserId: text("actor_user_id").references(() => users.id),
    action: text("action").notNull(),
    field: text("field"),
    oldValue: text("old_value"),
    newValue: text("new_value"),
    createdAt: text("created_at").notNull(),
  },
  (t) => [
    index("task_activities_task_created_idx").on(t.taskId, t.createdAt),
  ],
);

export const journalEntries = sqliteTable(
  "journal_entries",
  {
    id: text("id").primaryKey(),
    workspaceId: text("workspace_id")
      .notNull()
      .references(() => workspaces.id),
    entryDay: text("entry_day").notNull(),
    bodyMd: text("body_md").notNull(),
    sortOrder: integer("sort_order").notNull().default(0),
    createdAt: text("created_at").notNull(),
    updatedAt: text("updated_at").notNull(),
    deletedAt: text("deleted_at"),
  },
  (t) => [
    index("journal_entries_workspace_day_sort_idx").on(
      t.workspaceId,
      t.entryDay,
      t.sortOrder,
    ),
    index("journal_entries_workspace_day_created_idx").on(
      t.workspaceId,
      t.entryDay,
      t.createdAt,
    ),
    index("journal_entries_updated_at_idx").on(t.updatedAt),
  ],
);

