import { z } from "zod";
import {
  BoardColumnKeySchema,
  TaskActivityActionSchema,
  TaskPrioritySchema,
  TaskTypeSchema,
} from "./enums.js";

export const LabelDtoSchema = z.object({
  id: z.string(),
  name: z.string(),
  color: z.string(),
  description: z.string(),
  sortOrder: z.number().int(),
});
export type LabelDto = z.infer<typeof LabelDtoSchema>;

export const CreateLabelBodySchema = z.object({
  name: z.string().min(1).max(80),
  color: z.string().min(1).max(32).optional(),
  description: z.string().trim().min(1).max(2000),
});
export type CreateLabelBody = z.infer<typeof CreateLabelBodySchema>;

export const PatchLabelBodySchema = z.object({
  name: z.string().min(1).max(80).optional(),
  color: z.string().min(1).max(32).optional(),
  description: z.string().max(2000).optional(),
});
export type PatchLabelBody = z.infer<typeof PatchLabelBodySchema>;

export const CatalogEntrySchema = z.object({
  id: z.string().uuid(),
  name: z.string(),
  description: z.string(),
  createdAt: z.string(),
  updatedAt: z.string(),
});
export type CatalogEntry = z.infer<typeof CatalogEntrySchema>;

export type CatalogEntryBody = {
  name: string;
  description?: string;
};

export type SkillFile = { path: string; content: string };
export type McpTransport = "stdio" | "http";
export type McpConfig =
  | { type: "stdio"; command: string; args?: string[]; env?: Record<string, string> }
  | { type: "http"; url: string; headers?: Record<string, string> };

export const ProjectDtoSchema = z.object({
  id: z.string(),
  name: z.string(),
  slug: z.string(),
  description: z.string(),
  workPath: z.string(),
  sortOrder: z.number().int(),
  archived: z.boolean(),
  agentId: z.string().nullable(),
});
export type ProjectDto = z.infer<typeof ProjectDtoSchema>;

export const BoardColumnDtoSchema = z.object({
  id: z.string(),
  key: BoardColumnKeySchema,
  name: z.string(),
  sortOrder: z.number().int(),
});
export type BoardColumnDto = z.infer<typeof BoardColumnDtoSchema>;

export const TaskDtoSchema = z.object({
  id: z.string(),
  projectId: z.string(),
  parentId: z.string().nullable(),
  themeId: z.string(),
  columnId: z.string(),
  title: z.string(),
  descriptionMd: z.string(),
  priority: TaskPrioritySchema,
  startAt: z.string().nullable(),
  dueAt: z.string().nullable(),
  taskType: TaskTypeSchema,
  depth: z.number().int().min(0).max(1),
  sortOrder: z.number().int(),
  completedAt: z.string().nullable(),
  updatedAt: z.string(),
  labelIds: z.array(z.string()),
  childCount: z.number().int().optional(),
  agentId: z.string().nullable(),
  agentName: z.string().nullable(),
  squadId: z.string().nullable().optional(),
  squadName: z.string().nullable().optional(),
});
export type TaskDto = z.infer<typeof TaskDtoSchema>;

export const WorkspaceDtoSchema = z.object({
  id: z.string(),
  name: z.string(),
});
export type WorkspaceDto = z.infer<typeof WorkspaceDtoSchema>;

export const ThemeDtoSchema = z.object({
  id: z.string(),
  name: z.string(),
  isDefault: z.boolean(),
  description: z.string(),
  scenarios: z.string(),
  sortOrder: z.number().int(),
});
export type ThemeDto = z.infer<typeof ThemeDtoSchema>;

export const BoardResponseSchema = z.object({
  project: ProjectDtoSchema,
  columns: z.array(BoardColumnDtoSchema),
  tasks: z.array(TaskDtoSchema),
  labels: z.array(LabelDtoSchema),
  themes: z.array(ThemeDtoSchema),
});
export type BoardResponse = z.infer<typeof BoardResponseSchema>;

export const CreateProjectBodySchema = z.object({
  name: z.string().min(1).max(120),
  slug: z.string().min(1).max(80).optional(),
  description: z.string().trim().min(1).max(2000),
  workPath: z.string().max(1024).optional(),
});
export type CreateProjectBody = z.infer<typeof CreateProjectBodySchema>;

export const CreateTaskBodySchema = z.object({
  title: z.string().min(1).max(500),
  columnId: z.string().optional(),
  parentId: z.string().nullable().optional(),
  priority: TaskPrioritySchema.optional(),
  labelIds: z.array(z.string()).optional(),
  startAt: z.string().nullable().optional(),
  dueAt: z.string().nullable().optional(),
  descriptionMd: z.string().optional(),
  agentId: z.string().nullable().optional(),
  squadId: z.string().nullable().optional(),
  themeId: z.string().optional(),
});
export type CreateTaskBody = z.infer<typeof CreateTaskBodySchema>;

export const PatchTaskBodySchema = z.object({
  title: z.string().min(1).max(500).optional(),
  descriptionMd: z.string().optional(),
  priority: TaskPrioritySchema.optional(),
  startAt: z.string().nullable().optional(),
  dueAt: z.string().nullable().optional(),
  columnId: z.string().optional(),
  labelIds: z.array(z.string()).optional(),
  parentId: z.string().nullable().optional(),
  agentId: z.string().nullable().optional(),
  squadId: z.string().nullable().optional(),
});
export type PatchTaskBody = z.infer<typeof PatchTaskBodySchema>;

export const MoveTaskBodySchema = z.object({
  columnId: z.string().optional(),
  parentId: z.string().nullable().optional(),
  sortOrder: z.number().int().optional(),
  themeId: z.string().optional(),
});
export type MoveTaskBody = z.infer<typeof MoveTaskBodySchema>;

export const TaskActivityDtoSchema = z.object({
  id: z.string(),
  taskId: z.string(),
  actorUserId: z.string().nullable(),
  action: TaskActivityActionSchema,
  field: z.string().nullable(),
  oldValue: z.string().nullable(),
  newValue: z.string().nullable(),
  createdAt: z.string(),
});
export type TaskActivityDto = z.infer<typeof TaskActivityDtoSchema>;

export const CommentReactionDtoSchema = z.object({
  emoji: z.string(),
  count: z.number().int(),
  reactedByMe: z.boolean(),
});
export type CommentReactionDto = z.infer<typeof CommentReactionDtoSchema>;

export const TaskCommentDtoSchema = z.object({
  id: z.string(),
  taskId: z.string(),
  authorUserId: z.string(),
  authorAccount: z.string(),
  parentId: z.string().nullable(),
  bodyMd: z.string(),
  createdAt: z.string(),
  updatedAt: z.string(),
  editedAt: z.string().nullable(),
  canEdit: z.boolean(),
  reactions: z.array(CommentReactionDtoSchema),
});
export type TaskCommentDto = z.infer<typeof TaskCommentDtoSchema>;

/** 空评论可发（Markdown textarea v1） */
export const CreateCommentBodySchema = z.object({
  bodyMd: z.string(),
  parentId: z.string().nullable().optional(),
});
export type CreateCommentBody = z.infer<typeof CreateCommentBodySchema>;

export const PatchCommentBodySchema = z.object({
  bodyMd: z.string(),
});
export type PatchCommentBody = z.infer<typeof PatchCommentBodySchema>;

export const TaskProgressDtoSchema = z.object({
  id: z.string(),
  taskId: z.string(),
  entryDay: z.string(),
  bodyMd: z.string(),
  sortOrder: z.number().int(),
  createdAt: z.string(),
  updatedAt: z.string(),
});
export type TaskProgressDto = z.infer<typeof TaskProgressDtoSchema>;

export const CreateTaskProgressBodySchema = z.object({
  bodyMd: z.string().trim().min(1).max(8000),
  entryDay: z.string().optional(),
});
export type CreateTaskProgressBody = z.infer<typeof CreateTaskProgressBodySchema>;

export const TaskAttachmentDtoSchema = z.object({
  id: z.string(),
  taskId: z.string(),
  name: z.string(),
  mime: z.string(),
  size: z.number().int(),
  createdAt: z.string(),
  publicUrl: z.string(),
});
export type TaskAttachmentDto = z.infer<typeof TaskAttachmentDtoSchema>;

export const TaskAttachmentDetailDtoSchema = TaskAttachmentDtoSchema.extend({
  text: z.string().optional(),
  truncated: z.boolean().optional(),
});
export type TaskAttachmentDetailDto = z.infer<typeof TaskAttachmentDetailDtoSchema>;

export const LoginBodySchema = z.object({
  account: z.string().min(1).max(80),
  password: z.string().min(1).max(200),
});
export type LoginBody = z.infer<typeof LoginBodySchema>;

export const AuthUserDtoSchema = z.object({
  id: z.string(),
  account: z.string(),
});
export type AuthUserDto = z.infer<typeof AuthUserDtoSchema>;

export const AuthSessionDtoSchema = z.object({
  token: z.string(),
  expiresAt: z.string(),
  user: AuthUserDtoSchema,
});
export type AuthSessionDto = z.infer<typeof AuthSessionDtoSchema>;

export const RuntimeDtoSchema = z.object({
  id: z.string(),
  daemonId: z.string(),
  deviceName: z.string(),
  provider: z.string(),
  name: z.string(),
  version: z.string(),
  status: z.enum(["online", "offline"]),
  lastSeenAt: z.string(),
});
export type RuntimeDto = z.infer<typeof RuntimeDtoSchema>;

export const AgentDtoSchema = z.object({
  id: z.string(),
  name: z.string(),
  description: z.string(),
  runtimeId: z.string(),
  archived: z.boolean(),
  acpSessionId: z.string().nullable(),
  acpConnectionCount: z.number().int().nonnegative(),
  skillCount: z.number().int().nonnegative(),
  mcpCount: z.number().int().nonnegative(),
  pmSchedulable: z.boolean(),
  createdAt: z.string(),
  updatedAt: z.string(),
});

export const AgentMountRefSchema = z.object({
  id: z.string(),
  name: z.string(),
});
export type AgentMountRef = z.infer<typeof AgentMountRefSchema>;

export const AgentMountsSchema = z.object({
  skills: z.array(AgentMountRefSchema),
  mcpServers: z.array(AgentMountRefSchema),
});
export type AgentMounts = z.infer<typeof AgentMountsSchema>;
export type AgentDto = z.infer<typeof AgentDtoSchema>;

/** 小队层共享挂载，形状与智能体挂载相同。 */
export const SquadLayerMountsSchema = AgentMountsSchema;
export type SquadLayerMounts = AgentMounts;
export const SaveMountsBodySchema = z.object({
  skillIds: z.array(z.string()),
  mcpServerIds: z.array(z.string()),
});
export type SaveMountsBody = z.infer<typeof SaveMountsBodySchema>;

export const SquadMemberDtoSchema = z.object({
  agentId: z.string(),
  name: z.string(),
  role: z.string(),
});
export type SquadMemberDto = z.infer<typeof SquadMemberDtoSchema>;

export const SquadRunBriefSchema = z.object({
  id: z.string(),
  status: z.string(),
});
export type SquadRunBrief = z.infer<typeof SquadRunBriefSchema>;

export const SquadShareFileSchema = z.object({
  path: z.string(),
  body: z.string(),
});
export type SquadShareFile = z.infer<typeof SquadShareFileSchema>;

export const SquadDtoSchema = z.object({
  id: z.string(),
  name: z.string(),
  description: z.string(),
  pmAgentId: z.string(),
  pmName: z.string(),
  archived: z.boolean(),
  members: z.array(SquadMemberDtoSchema),
  openRun: SquadRunBriefSchema.nullable(),
  shareFiles: z.array(SquadShareFileSchema),
  daemonId: z.string(),
  daemonName: z.string(),
  machineStatus: z.string(),
  machineError: z.string(),
  mainProjectId: z.string().nullable(),
  mainProjectName: z.string().nullable(),
  paused: z.boolean(),
  createdAt: z.string(),
  updatedAt: z.string(),
});
export type SquadDto = z.infer<typeof SquadDtoSchema>;

export const SquadTaskDtoSchema = z.object({
  id: z.string(),
  title: z.string(),
  description: z.string(),
  status: z.string(),
  assigneeAgentId: z.string().nullable(),
  assigneeName: z.string().nullable(),
  arrangement: z.string(),
  background: z.string(),
  createdAt: z.string(),
  updatedAt: z.string(),
});
export type SquadTaskDto = z.infer<typeof SquadTaskDtoSchema>;

export const SquadMessageDtoSchema = z.object({
  id: z.string(),
  taskId: z.string().nullable(),
  authorAgentId: z.string().nullable(),
  authorName: z.string().nullable(),
  body: z.string(),
  createdAt: z.string(),
});
export type SquadMessageDto = z.infer<typeof SquadMessageDtoSchema>;

export const SquadRunDtoSchema = z.object({
  id: z.string(),
  squadId: z.string(),
  status: z.string(),
  tasks: z.array(SquadTaskDtoSchema),
  messages: z.array(SquadMessageDtoSchema),
  createdAt: z.string(),
  updatedAt: z.string(),
});
export type SquadRunDto = z.infer<typeof SquadRunDtoSchema>;

export const ChatEventDtoSchema = z.object({
  seq: z.number(),
  kind: z.enum(["thinking", "text", "tool_use", "tool_result", "error"]),
  tool: z.string().nullable().optional(),
  content: z.string(),
});
export type ChatEventDto = z.infer<typeof ChatEventDtoSchema>;

export const ChatAttachmentDtoSchema = z.object({
  id: z.string(),
  name: z.string(),
  mime: z.string(),
  size: z.number(),
});
export type ChatAttachmentDto = z.infer<typeof ChatAttachmentDtoSchema>;

export const ChatMessageDtoSchema = z.object({
  id: z.string(),
  role: z.enum(["user", "assistant"]),
  content: z.string(),
  createdAt: z.string(),
  skillName: z.string().optional(),
  attachments: z.array(ChatAttachmentDtoSchema).optional(),
  runId: z.string().optional(),
  timeline: z.array(ChatEventDtoSchema).optional(),
});
export type ChatMessageDto = z.infer<typeof ChatMessageDtoSchema>;

export const ChatAgentDtoSchema = z.object({
  id: z.string(),
  name: z.string(),
  runtimeId: z.string(),
  runtimeStatus: z.enum(["online", "offline"]),
});
export type ChatAgentDto = z.infer<typeof ChatAgentDtoSchema>;

export const ChatViewSchema = z.object({
  id: z.string(),
  phase: z.enum(["idle", "waiting", "running"]),
  agent: ChatAgentDtoSchema.nullable(),
  messages: z.array(ChatMessageDtoSchema),
  run: z.object({ id: z.string(), startedAt: z.string() }).optional(),
  timeline: z.array(ChatEventDtoSchema).optional(),
  queuedCount: z.number().int().nonnegative().optional(),
});
export type ChatView = z.infer<typeof ChatViewSchema>;

export const ProjectChatViewSchema = z.object({
  projectId: z.string(),
  projectName: z.string(),
  agentName: z.string().nullable(),
  phase: z.enum(["idle", "waiting", "running"]),
  inputLocked: z.boolean(),
  lockMessage: z.string().nullable().optional(),
  chat: ChatViewSchema,
});
export type ProjectChatView = z.infer<typeof ProjectChatViewSchema>;

export const SquadRoomMentionSchema = z.object({
  kind: z.enum(["pm", "agent", "human"]),
  id: z.string(),
  name: z.string(),
});
export type SquadRoomMention = z.infer<typeof SquadRoomMentionSchema>;

export const SquadRoomMessageSchema = z.object({
  id: z.string(),
  authorKind: z.enum(["human", "agent", "system"]),
  authorName: z.string(),
  authorRole: z.enum(["human", "pm", "member", "system"]),
  content: z.string(),
  mentions: z.array(SquadRoomMentionSchema).optional(),
  eventKind: z.string().nullable().optional(),
  createdAt: z.string(),
  runId: z.string().optional(),
  running: z.boolean().optional(),
  timeline: z.array(ChatEventDtoSchema).optional(),
  attachments: z.array(ChatAttachmentDtoSchema).optional(),
});
export type SquadRoomMessage = z.infer<typeof SquadRoomMessageSchema>;

export const SquadRosterStatusSchema = z.enum(["idle", "running", "review"]);
export type SquadRosterStatus = z.infer<typeof SquadRosterStatusSchema>;

export const SquadRosterPersonSchema = z.object({
  agentId: z.string(),
  name: z.string(),
  role: z.string(),
  status: SquadRosterStatusSchema,
});
export type SquadRosterPerson = z.infer<typeof SquadRosterPersonSchema>;

export const SquadRosterSchema = z.object({
  pm: SquadRosterPersonSchema,
  members: z.array(SquadRosterPersonSchema),
});
export type SquadRoster = z.infer<typeof SquadRosterSchema>;

/** 小队房间。旧接口仍可能带回 agentName + chat，前端会兼容两种形状。 */
export const SquadChatViewSchema = z.object({
  squadId: z.string(),
  squadName: z.string(),
  agentName: z.string().optional(),
  phase: z.enum(["idle", "waiting", "running"]),
  inputLocked: z.boolean(),
  lockMessage: z.string().nullable().optional(),
  paused: z.boolean(),
  messages: z.array(SquadRoomMessageSchema).optional(),
  roster: SquadRosterSchema.optional(),
  queuedCount: z.number().int().nonnegative().optional(),
  chat: ChatViewSchema.optional(),
});
export type SquadChatView = z.infer<typeof SquadChatViewSchema>;

export const ExecuteTaskResultSchema = z.object({
  squadId: z.string(),
  created: z.boolean(),
});
export type ExecuteTaskResult = z.infer<typeof ExecuteTaskResultSchema>;

export const TaskRunDtoSchema = z.object({
  id: z.string(),
  taskId: z.string(),
  agentId: z.string(),
  runtimeId: z.string(),
  status: z.enum(["running", "succeeded", "failed"]),
  error: z.string().nullable(),
  startedAt: z.string(),
  finishedAt: z.string().nullable(),
});
export type TaskRunDto = z.infer<typeof TaskRunDtoSchema>;

export const DaemonTokenIssuedSchema = z.object({
  token: z.string(),
  id: z.string(),
  createdAt: z.string(),
});
export type DaemonTokenIssued = z.infer<typeof DaemonTokenIssuedSchema>;

export const DaemonTokenRowSchema = z.object({
  id: z.string(),
  createdAt: z.string(),
});
export type DaemonTokenRow = z.infer<typeof DaemonTokenRowSchema>;

export type DraftCard = {
  id: string;
  projectId: string;
  projectName: string;
  themeId: string | null;
  themeName: string | null;
  title: string;
  descriptionMd: string;
  columnKey: string;
  priority: string;
  startAt: string | null;
  dueAt: string | null;
  agentId: string | null;
  phase: "idle" | "waiting" | "running";
  itemCount: number;
  updatedAt: string;
};

export type DraftItem = {
  id: string;
  title: string;
  descriptionMd: string;
  columnKey: string;
  priority: string;
  startAt: string | null;
  dueAt: string | null;
  agentId: string | null;
  labelIds: string[];
  sortOrder: number;
};

export type DraftDetail = {
  draft: DraftCard;
  items: DraftItem[];
  chat: ChatView;
  themes: { id: string; name: string }[];
  columns: { key: string; name: string }[];
  labels: { id: string; name: string; color: string }[];
  agents: { id: string; name: string }[];
  runtimeReady: boolean;
  runtimeMessage?: string | null;
  inputLocked: boolean;
};
