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
  sortOrder: z.number().int(),
});
export type LabelDto = z.infer<typeof LabelDtoSchema>;

export const CreateLabelBodySchema = z.object({
  name: z.string().min(1).max(80),
  color: z.string().min(1).max(32).optional(),
});
export type CreateLabelBody = z.infer<typeof CreateLabelBodySchema>;

export const PatchLabelBodySchema = z.object({
  name: z.string().min(1).max(80).optional(),
  color: z.string().min(1).max(32).optional(),
});
export type PatchLabelBody = z.infer<typeof PatchLabelBodySchema>;

export const ProjectDtoSchema = z.object({
  id: z.string(),
  name: z.string(),
  slug: z.string(),
  sortOrder: z.number().int(),
  archived: z.boolean(),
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
  columnId: z.string(),
  title: z.string(),
  descriptionMd: z.string(),
  priority: TaskPrioritySchema,
  startAt: z.string().nullable(),
  dueAt: z.string().nullable(),
  taskType: TaskTypeSchema,
  depth: z.number().int().min(0).max(4),
  sortOrder: z.number().int(),
  completedAt: z.string().nullable(),
  updatedAt: z.string(),
  labelIds: z.array(z.string()),
  childCount: z.number().int().optional(),
  agentId: z.string().nullable(),
  agentName: z.string().nullable(),
});
export type TaskDto = z.infer<typeof TaskDtoSchema>;

export const WorkspaceDtoSchema = z.object({
  id: z.string(),
  name: z.string(),
});
export type WorkspaceDto = z.infer<typeof WorkspaceDtoSchema>;

export const BoardResponseSchema = z.object({
  project: ProjectDtoSchema,
  columns: z.array(BoardColumnDtoSchema),
  tasks: z.array(TaskDtoSchema),
  labels: z.array(LabelDtoSchema),
});
export type BoardResponse = z.infer<typeof BoardResponseSchema>;

export const CreateProjectBodySchema = z.object({
  name: z.string().min(1).max(120),
  slug: z.string().min(1).max(80).optional(),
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
});
export type PatchTaskBody = z.infer<typeof PatchTaskBodySchema>;

export const MoveTaskBodySchema = z.object({
  columnId: z.string().optional(),
  parentId: z.string().nullable().optional(),
  sortOrder: z.number().int().optional(),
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
  instructions: z.string(),
  runtimeId: z.string(),
  archived: z.boolean(),
  createdAt: z.string(),
  updatedAt: z.string(),
});
export type AgentDto = z.infer<typeof AgentDtoSchema>;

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
