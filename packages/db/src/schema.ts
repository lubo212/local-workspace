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
  apiCredential: text("api_credential").unique(),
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

export const themes = sqliteTable(
  "themes",
  {
    id: text("id").primaryKey(),
    projectId: text("project_id")
      .notNull()
      .references(() => projects.id),
    name: text("name").notNull(),
    isDefault: integer("is_default").notNull().default(0),
    sortOrder: integer("sort_order").notNull().default(0),
    createdAt: text("created_at").notNull(),
    updatedAt: text("updated_at").notNull(),
    deletedAt: text("deleted_at"),
  },
  (t) => [
    index("themes_project_sort_idx").on(t.projectId, t.sortOrder),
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
    themeId: text("theme_id"),
    columnId: text("column_id")
      .notNull()
      .references(() => boardColumns.id),
    title: text("title").notNull(),
    descriptionMd: text("description_md").notNull().default(""),
    priority: text("priority").notNull().default("none"),
    startAt: text("start_at"),
    dueAt: text("due_at"),
    taskType: text("task_type").notNull().default("human"),
    agentId: text("agent_id"),
    cliSessionId: text("cli_session_id"),
    agentFollowUp: text("agent_follow_up"),
    depth: integer("depth").notNull().default(0),
    sortOrder: integer("sort_order").notNull().default(0),
    completedAt: text("completed_at"),
    createdAt: text("created_at").notNull(),
    updatedAt: text("updated_at").notNull(),
    deletedAt: text("deleted_at"),
  },
  (t) => [
    check("tasks_depth_check", sql`${t.depth} BETWEEN 0 AND 1`),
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
    index("tasks_project_theme_idx").on(t.projectId, t.themeId),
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

export const taskProgressEntries = sqliteTable(
  "task_progress_entries",
  {
    id: text("id").primaryKey(),
    taskId: text("task_id")
      .notNull()
      .references(() => tasks.id),
    entryDay: text("entry_day").notNull(),
    bodyMd: text("body_md").notNull(),
    sortOrder: integer("sort_order").notNull().default(0),
    createdAt: text("created_at").notNull(),
    updatedAt: text("updated_at").notNull(),
    deletedAt: text("deleted_at"),
  },
  (t) => [
    index("task_progress_entries_task_day_sort_idx").on(
      t.taskId,
      t.entryDay,
      t.sortOrder,
    ),
  ],
);

export const taskAttachments = sqliteTable(
  "task_attachments",
  {
    id: text("id").primaryKey(),
    taskId: text("task_id")
      .notNull()
      .references(() => tasks.id),
    name: text("name").notNull(),
    mime: text("mime").notNull(),
    size: integer("size").notNull(),
    createdAt: text("created_at").notNull(),
    deletedAt: text("deleted_at"),
  },
  (t) => [
    index("task_attachments_task_created_idx").on(t.taskId, t.createdAt),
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

export const daemonTokens = sqliteTable(
  "daemon_tokens",
  {
    id: text("id").primaryKey(),
    userId: text("user_id")
      .notNull()
      .references(() => users.id),
    tokenHash: text("token_hash").notNull().unique(),
    createdAt: text("created_at").notNull(),
    revokedAt: text("revoked_at"),
  },
  (t) => [index("daemon_tokens_user_id_idx").on(t.userId)],
);

export const runtimes = sqliteTable(
  "runtimes",
  {
    id: text("id").primaryKey(),
    workspaceId: text("workspace_id")
      .notNull()
      .references(() => workspaces.id),
    daemonId: text("daemon_id").notNull(),
    deviceName: text("device_name").notNull(),
    provider: text("provider").notNull(),
    name: text("name").notNull(),
    version: text("version").notNull(),
    status: text("status").notNull(),
    lastSeenAt: text("last_seen_at").notNull(),
  },
  (t) => [
    uniqueIndex("runtimes_workspace_daemon_provider_uidx").on(
      t.workspaceId,
      t.daemonId,
      t.provider,
    ),
    index("runtimes_workspace_daemon_idx").on(t.workspaceId, t.daemonId),
  ],
);

export const agents = sqliteTable(
  "agents",
  {
    id: text("id").primaryKey(),
    workspaceId: text("workspace_id")
      .notNull()
      .references(() => workspaces.id),
    name: text("name").notNull(),
    instructions: text("instructions").notNull().default(""),
    runtimeId: text("runtime_id")
      .notNull()
      .references(() => runtimes.id),
    createdAt: text("created_at").notNull(),
    updatedAt: text("updated_at").notNull(),
    archived: integer("archived").notNull().default(0),
    acpSessionId: text("acp_session_id"),
    acpConnectionCount: integer("acp_connection_count").notNull().default(0),
    pmSchedulable: integer("pm_schedulable").notNull().default(1),
  },
  (t) => [index("agents_workspace_archived_idx").on(t.workspaceId, t.archived)],
);

export const taskRuns = sqliteTable(
  "task_runs",
  {
    id: text("id").primaryKey(),
    taskId: text("task_id")
      .notNull()
      .references(() => tasks.id),
    agentId: text("agent_id")
      .notNull()
      .references(() => agents.id),
    runtimeId: text("runtime_id")
      .notNull()
      .references(() => runtimes.id),
    daemonTokenId: text("daemon_token_id")
      .notNull()
      .references(() => daemonTokens.id),
    status: text("status").notNull(),
    error: text("error"),
    startedAt: text("started_at").notNull(),
    finishedAt: text("finished_at"),
  },
  (t) => [index("task_runs_task_status_idx").on(t.taskId, t.status)],
);

export const chatSessions = sqliteTable("chat_sessions", {
  id: text("id").primaryKey(),
  agentId: text("agent_id").references(() => agents.id),
  cliSessionId: text("cli_session_id"),
  followUp: text("follow_up"),
  phase: text("phase").notNull().default("idle"),
  createdAt: text("created_at").notNull(),
  updatedAt: text("updated_at").notNull(),
});

export const chatMessages = sqliteTable(
  "chat_messages",
  {
    id: text("id").primaryKey(),
    sessionId: text("session_id")
      .notNull()
      .references(() => chatSessions.id),
    role: text("role").notNull(),
    content: text("content").notNull(),
    createdAt: text("created_at").notNull(),
    runId: text("run_id"),
  },
  (t) => [index("chat_messages_session_idx").on(t.sessionId, t.createdAt)],
);

export const chatRuns = sqliteTable(
  "chat_runs",
  {
    id: text("id").primaryKey(),
    sessionId: text("session_id")
      .notNull()
      .references(() => chatSessions.id),
    agentId: text("agent_id")
      .notNull()
      .references(() => agents.id),
    runtimeId: text("runtime_id")
      .notNull()
      .references(() => runtimes.id),
    daemonTokenId: text("daemon_token_id")
      .notNull()
      .references(() => daemonTokens.id),
    status: text("status").notNull(),
    error: text("error"),
    startedAt: text("started_at").notNull(),
    finishedAt: text("finished_at"),
  },
  (t) => [index("chat_runs_session_status_idx").on(t.sessionId, t.status)],
);

export const chatEvents = sqliteTable(
  "chat_events",
  {
    id: text("id").primaryKey(),
    sessionId: text("session_id")
      .notNull()
      .references(() => chatSessions.id),
    runId: text("run_id")
      .notNull()
      .references(() => chatRuns.id),
    seq: integer("seq").notNull(),
    kind: text("kind").notNull(),
    tool: text("tool"),
    content: text("content").notNull().default(""),
    inputJson: text("input_json"),
    createdAt: text("created_at").notNull(),
  },
  (t) => [
    uniqueIndex("chat_events_run_seq_uidx").on(t.runId, t.seq),
    index("chat_events_run_idx").on(t.runId, t.seq),
  ],
);

