import { createRoute, OpenAPIHono, z } from "@hono/zod-openapi";
import { Scalar } from "@scalar/hono-api-reference";
import { projects, workspaces } from "@goosefs/db";
import {
  BoardColumnKeySchema,
  CreateCommentBodySchema,
  CreateLabelBodySchema,
  CreateProjectBodySchema,
  CreateTaskBodySchema,
  LoginBodySchema,
  MoveTaskBodySchema,
  PatchCommentBodySchema,
  PatchLabelBodySchema,
  PatchTaskBodySchema,
  TaskActivityActionSchema,
  TaskPrioritySchema,
  UI_COPY,
} from "@goosefs/types";
import { eq } from "drizzle-orm";
import { getDb } from "./db.js";
import { apiError, newId, nowIso, slugify } from "./lib/util.js";
import { listActivities } from "./services/activity.js";
import {
  type AuthUser,
  bearerFromHeader,
  login,
  logout,
  refreshSession,
  resolveSession,
} from "./services/auth.js";
import {
  archiveProject,
  getBoard,
  getProject,
  listLabels,
  listProjects,
  listWorkspaceColumns,
} from "./services/board.js";
import { listCalendarTasks } from "./services/calendar.js";
import {
  addReaction,
  createComment,
  listComments,
  patchComment,
  removeReaction,
  softDeleteComment,
} from "./services/comments.js";
import {
  createJournalEntry,
  listJournalByDay,
  listJournalDays,
  listJournalRecent,
  softDeleteJournalEntry,
  todayInShanghai,
} from "./services/journal.js";
import { createLabel, deleteLabel, patchLabel } from "./services/labels.js";
import {
  createTask,
  getTask,
  listTasks,
  moveTask,
  patchTask,
  softDeleteTask,
} from "./services/tasks.js";

type AppVariables = {
  authUser: AuthUser;
};

const ErrorSchema = z
  .object({
    error: z.object({
      code: z.string(),
      message: z.string(),
      details: z.unknown().optional(),
    }),
  })
  .openapi("ApiError");

const LabelSchema = z
  .object({
    id: z.string(),
    name: z.string(),
    color: z.string(),
    sortOrder: z.number().int(),
  })
  .openapi("Label");

const ProjectSchema = z
  .object({
    id: z.string(),
    name: z.string(),
    slug: z.string(),
    sortOrder: z.number().int(),
    archived: z.boolean(),
  })
  .openapi("Project");

const ColumnSchema = z
  .object({
    id: z.string(),
    key: BoardColumnKeySchema,
    name: z.string(),
    sortOrder: z.number().int(),
  })
  .openapi("BoardColumn");

const TaskSchema = z
  .object({
    id: z.string(),
    projectId: z.string(),
    parentId: z.string().nullable(),
    columnId: z.string(),
    title: z.string(),
    descriptionMd: z.string(),
    priority: TaskPrioritySchema,
    startAt: z.string().nullable(),
    dueAt: z.string().nullable(),
    taskType: z.string(),
    depth: z.number().int(),
    sortOrder: z.number().int(),
    completedAt: z.string().nullable(),
    updatedAt: z.string(),
    labelIds: z.array(z.string()),
    childCount: z.number().int().optional(),
  })
  .openapi("Task");

function badRequest(message: string) {
  return apiError("bad_request", message);
}

function notFound(message: string) {
  return apiError("not_found", message);
}

function forbidden(message: string) {
  return apiError("forbidden", message);
}

function serviceErrorStatus(err: unknown): number {
  if (err && typeof err === "object" && "status" in err) {
    return (err as { status: number }).status;
  }
  return 400;
}

function serviceErrorMessage(err: unknown, fallback: string): string {
  return err instanceof Error ? err.message : fallback;
}

const ActivitySchema = z
  .object({
    id: z.string(),
    taskId: z.string(),
    actorUserId: z.string().nullable(),
    action: TaskActivityActionSchema,
    field: z.string().nullable(),
    oldValue: z.string().nullable(),
    newValue: z.string().nullable(),
    createdAt: z.string(),
  })
  .openapi("TaskActivity");

const CommentReactionSchema = z
  .object({
    emoji: z.string(),
    count: z.number().int(),
    reactedByMe: z.boolean(),
  })
  .openapi("CommentReaction");

const CommentSchema = z
  .object({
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
    reactions: z.array(CommentReactionSchema),
  })
  .openapi("TaskComment");

const PUBLIC_API_PATHS = new Set([
  "/api/v1/health",
  "/api/v1/auth/login",
  "/api/v1/openapi.json",
]);

export function createApp() {
  const app = new OpenAPIHono<{ Variables: AppVariables }>();

  app.use("/api/v1/*", async (c, next) => {
    const path = new URL(c.req.url).pathname;
    if (PUBLIC_API_PATHS.has(path)) {
      return next();
    }
    const { db } = getDb();
    const token = bearerFromHeader(c.req.header("authorization"));
    const user = resolveSession(db, token);
    if (!user) {
      return c.json(apiError("unauthorized", "请先登录"), 401);
    }
    c.set("authUser", user);
    return next();
  });

  app.openapi(
    createRoute({
      method: "get",
      path: "/api/v1/health",
      tags: ["系统"],
      summary: "健康检查",
      responses: {
        200: {
          description: "服务正常",
          content: {
            "application/json": {
              schema: z.object({
                status: z.string(),
                message: z.string(),
                product: z.string(),
              }),
            },
          },
        },
      },
    }),
    (c) =>
      c.json(
        {
          status: "ok",
          message: "服务正常",
          product: UI_COPY.productName,
        },
        200,
      ),
  );

  const AuthUserSchema = z
    .object({
      id: z.string(),
      account: z.string(),
    })
    .openapi("AuthUser");

  const AuthSessionSchema = z
    .object({
      token: z.string(),
      expiresAt: z.string(),
      user: AuthUserSchema,
    })
    .openapi("AuthSession");

  app.openapi(
    createRoute({
      method: "post",
      path: "/api/v1/auth/login",
      tags: ["鉴权"],
      summary: "账号密码登录",
      request: {
        body: {
          content: {
            "application/json": { schema: LoginBodySchema },
          },
        },
      },
      responses: {
        200: {
          description: "登录成功",
          content: { "application/json": { schema: AuthSessionSchema } },
        },
        401: {
          description: "账号或密码错误",
          content: { "application/json": { schema: ErrorSchema } },
        },
      },
    }),
    (c) => {
      const body = c.req.valid("json");
      const { db } = getDb();
      const session = login(db, body.account, body.password);
      if (!session) {
        return c.json(apiError("unauthorized", "账号或密码错误"), 401);
      }
      return c.json(session, 200);
    },
  );

  app.openapi(
    createRoute({
      method: "post",
      path: "/api/v1/auth/logout",
      tags: ["鉴权"],
      summary: "退出登录",
      responses: {
        204: { description: "已退出" },
      },
    }),
    (c) => {
      const { db } = getDb();
      logout(db, bearerFromHeader(c.req.header("authorization")));
      return c.body(null, 204);
    },
  );

  app.openapi(
    createRoute({
      method: "post",
      path: "/api/v1/auth/refresh",
      tags: ["鉴权"],
      summary: "刷新会话",
      responses: {
        200: {
          description: "新会话",
          content: { "application/json": { schema: AuthSessionSchema } },
        },
        401: {
          description: "会话无效",
          content: { "application/json": { schema: ErrorSchema } },
        },
      },
    }),
    (c) => {
      const { db } = getDb();
      const session = refreshSession(
        db,
        bearerFromHeader(c.req.header("authorization")),
      );
      if (!session) {
        return c.json(apiError("unauthorized", "会话无效或已过期"), 401);
      }
      return c.json(session, 200);
    },
  );

  app.openapi(
    createRoute({
      method: "get",
      path: "/api/v1/auth/me",
      tags: ["鉴权"],
      summary: "当前用户",
      responses: {
        200: {
          description: "当前用户",
          content: { "application/json": { schema: AuthUserSchema } },
        },
        401: {
          description: "未登录",
          content: { "application/json": { schema: ErrorSchema } },
        },
      },
    }),
    (c) => c.json(c.get("authUser"), 200),
  );

  app.openapi(
    createRoute({
      method: "get",
      path: "/api/v1/workspace",
      tags: ["工作区"],
      summary: "获取默认工作区",
      responses: {
        200: {
          description: "默认工作区",
          content: {
            "application/json": {
              schema: z.object({
                id: z.string(),
                name: z.string(),
              }),
            },
          },
        },
      },
    }),
    (c) => {
      const { db, workspaceId } = getDb();
      const row = db
        .select()
        .from(workspaces)
        .where(eq(workspaces.id, workspaceId))
        .get();
      if (!row) {
        throw new Error("工作区不存在");
      }
      return c.json({ id: row.id, name: row.name }, 200);
    },
  );

  app.openapi(
    createRoute({
      method: "get",
      path: "/api/v1/projects",
      tags: ["项目"],
      summary: "项目列表",
      responses: {
        200: {
          description: "项目列表",
          content: {
            "application/json": {
              schema: z.object({ projects: z.array(ProjectSchema) }),
            },
          },
        },
      },
    }),
    (c) => {
      const { db, workspaceId } = getDb();
      return c.json({ projects: listProjects(db, workspaceId) }, 200);
    },
  );

  app.openapi(
    createRoute({
      method: "post",
      path: "/api/v1/projects",
      tags: ["项目"],
      summary: "创建项目",
      request: {
        body: {
          content: {
            "application/json": {
              schema: CreateProjectBodySchema,
            },
          },
        },
      },
      responses: {
        201: {
          description: "已创建",
          content: {
            "application/json": { schema: ProjectSchema },
          },
        },
        400: {
          description: "参数错误",
          content: { "application/json": { schema: ErrorSchema } },
        },
      },
    }),
    (c) => {
      const body = c.req.valid("json");
      const { db, workspaceId } = getDb();
      const createdAt = nowIso();
      const slug = body.slug?.trim() || slugify(body.name);
      const id = newId();
      try {
        db.insert(projects)
          .values({
            id,
            workspaceId,
            name: body.name.trim(),
            slug,
            sortOrder: listProjects(db, workspaceId).length,
            archived: 0,
            createdAt,
            updatedAt: createdAt,
          })
          .run();
      } catch {
        return c.json(apiError("conflict", "项目 slug 已存在"), 400);
      }
      const project = getProject(db, workspaceId, id);
      return c.json(project!, 201);
    },
  );

  app.openapi(
    createRoute({
      method: "delete",
      path: "/api/v1/projects/{projectId}",
      tags: ["项目"],
      summary: "删除项目",
      request: {
        params: z.object({ projectId: z.string() }),
      },
      responses: {
        204: { description: "已删除" },
        404: {
          description: "不存在",
          content: { "application/json": { schema: ErrorSchema } },
        },
      },
    }),
    (c) => {
      const { projectId } = c.req.valid("param");
      const { db, workspaceId } = getDb();
      if (!archiveProject(db, workspaceId, projectId)) {
        return c.json(apiError("not_found", "项目不存在"), 404);
      }
      return c.body(null, 204);
    },
  );

  app.openapi(
    createRoute({
      method: "get",
      path: "/api/v1/projects/{projectId}/board",
      tags: ["看板"],
      summary: "项目看板聚合",
      request: {
        params: z.object({ projectId: z.string() }),
      },
      responses: {
        200: {
          description: "看板数据",
          content: {
            "application/json": {
              schema: z.object({
                project: ProjectSchema,
                columns: z.array(ColumnSchema),
                tasks: z.array(TaskSchema),
                labels: z.array(LabelSchema),
              }),
            },
          },
        },
        404: {
          description: "项目不存在",
          content: { "application/json": { schema: ErrorSchema } },
        },
      },
    }),
    (c) => {
      const { projectId } = c.req.valid("param");
      const { db, workspaceId } = getDb();
      const board = getBoard(db, workspaceId, projectId);
      if (!board) {
        return c.json(apiError("not_found", "项目不存在"), 404);
      }
      return c.json(board, 200);
    },
  );

  app.openapi(
    createRoute({
      method: "post",
      path: "/api/v1/projects/{projectId}/tasks",
      tags: ["任务"],
      summary: "创建任务",
      request: {
        params: z.object({ projectId: z.string() }),
        body: {
          content: {
            "application/json": { schema: CreateTaskBodySchema },
          },
        },
      },
      responses: {
        201: {
          description: "已创建",
          content: { "application/json": { schema: TaskSchema } },
        },
        400: {
          description: "参数错误",
          content: { "application/json": { schema: ErrorSchema } },
        },
        404: {
          description: "项目不存在",
          content: { "application/json": { schema: ErrorSchema } },
        },
      },
    }),
    (c) => {
      const { projectId } = c.req.valid("param");
      const body = c.req.valid("json");
      const { db, workspaceId } = getDb();
      if (!getProject(db, workspaceId, projectId)) {
        return c.json(apiError("not_found", "项目不存在"), 404);
      }
      const cols = listWorkspaceColumns(db, workspaceId);
      const todo = cols.find((col) => col.key === "todo");
      if (!todo) {
        return c.json(apiError("internal", "缺少待办列"), 400);
      }
      try {
        const task = createTask(db, projectId, todo.id, body);
        return c.json(task, 201);
      } catch (err) {
        const status =
          err && typeof err === "object" && "status" in err
            ? (err as { status: number }).status
            : 400;
        const message =
          err instanceof Error ? err.message : "创建任务失败";
        if (status === 404) {
          return c.json(notFound(message), 404);
        }
        return c.json(badRequest(message), 400);
      }
    },
  );

  app.openapi(
    createRoute({
      method: "get",
      path: "/api/v1/tasks",
      tags: ["任务"],
      summary: "任务列表（支持逾期/项目/标签/优先级筛选）",
      request: {
        query: z.object({
          overdue: z
            .enum(["true", "false", "1", "0"])
            .optional()
            .openapi({
              description:
                "仅逾期：Asia/Shanghai 日历日 due < 今天，且未完成、排除取消列（到期日当天不算逾期）",
            }),
          project_id: z.string().optional(),
          label_id: z.string().optional(),
          priority: TaskPrioritySchema.optional(),
        }),
      },
      responses: {
        200: {
          description: "任务列表",
          content: {
            "application/json": {
              schema: z.object({ tasks: z.array(TaskSchema) }),
            },
          },
        },
      },
    }),
    (c) => {
      const q = c.req.valid("query");
      const { db, workspaceId } = getDb();
      const overdue =
        q.overdue === "true" || q.overdue === "1" ? true : undefined;
      const tasks = listTasks(db, workspaceId, {
        overdue,
        projectId: q.project_id,
        labelId: q.label_id,
        priority: q.priority,
      });
      return c.json({ tasks }, 200);
    },
  );

  app.openapi(
    createRoute({
      method: "get",
      path: "/api/v1/tasks/{taskId}",
      tags: ["任务"],
      summary: "任务详情",
      request: { params: z.object({ taskId: z.string() }) },
      responses: {
        200: {
          description: "任务",
          content: { "application/json": { schema: TaskSchema } },
        },
        404: {
          description: "不存在",
          content: { "application/json": { schema: ErrorSchema } },
        },
      },
    }),
    (c) => {
      const { taskId } = c.req.valid("param");
      const { db } = getDb();
      const task = getTask(db, taskId);
      if (!task) return c.json(apiError("not_found", "任务不存在"), 404);
      return c.json(task, 200);
    },
  );

  app.openapi(
    createRoute({
      method: "patch",
      path: "/api/v1/tasks/{taskId}",
      tags: ["任务"],
      summary: "更新任务字段",
      request: {
        params: z.object({ taskId: z.string() }),
        body: {
          content: {
            "application/json": { schema: PatchTaskBodySchema },
          },
        },
      },
      responses: {
        200: {
          description: "已更新",
          content: { "application/json": { schema: TaskSchema } },
        },
        400: {
          description: "参数错误",
          content: { "application/json": { schema: ErrorSchema } },
        },
        404: {
          description: "不存在",
          content: { "application/json": { schema: ErrorSchema } },
        },
      },
    }),
    (c) => {
      const { taskId } = c.req.valid("param");
      const body = c.req.valid("json");
      const { db } = getDb();
      try {
        return c.json(patchTask(db, taskId, body), 200);
      } catch (err) {
        const status =
          err && typeof err === "object" && "status" in err
            ? (err as { status: number }).status
            : 400;
        const message =
          err instanceof Error ? err.message : "更新任务失败";
        if (status === 404) {
          return c.json(notFound(message), 404);
        }
        return c.json(badRequest(message), 400);
      }
    },
  );

  app.openapi(
    createRoute({
      method: "delete",
      path: "/api/v1/tasks/{taskId}",
      tags: ["任务"],
      summary: "删除任务",
      request: { params: z.object({ taskId: z.string() }) },
      responses: {
        204: { description: "已删除" },
        404: {
          description: "不存在",
          content: { "application/json": { schema: ErrorSchema } },
        },
      },
    }),
    (c) => {
      const { taskId } = c.req.valid("param");
      const { db } = getDb();
      if (!softDeleteTask(db, taskId)) {
        return c.json(apiError("not_found", "任务不存在"), 404);
      }
      return c.body(null, 204);
    },
  );

  app.openapi(
    createRoute({
      method: "post",
      path: "/api/v1/tasks/{taskId}/move",
      tags: ["任务"],
      summary: "移动任务（拖拽 / 状态菜单）",
      request: {
        params: z.object({ taskId: z.string() }),
        body: {
          content: {
            "application/json": { schema: MoveTaskBodySchema },
          },
        },
      },
      responses: {
        200: {
          description: "已移动",
          content: { "application/json": { schema: TaskSchema } },
        },
        400: {
          description: "参数错误",
          content: { "application/json": { schema: ErrorSchema } },
        },
        404: {
          description: "不存在",
          content: { "application/json": { schema: ErrorSchema } },
        },
      },
    }),
    (c) => {
      const { taskId } = c.req.valid("param");
      const body = c.req.valid("json");
      const { db } = getDb();
      try {
        return c.json(moveTask(db, taskId, body), 200);
      } catch (err) {
        const status =
          err && typeof err === "object" && "status" in err
            ? (err as { status: number }).status
            : 400;
        const message =
          err instanceof Error ? err.message : "移动任务失败";
        if (status === 404) {
          return c.json(notFound(message), 404);
        }
        return c.json(badRequest(message), 400);
      }
    },
  );

  app.openapi(
    createRoute({
      method: "get",
      path: "/api/v1/tasks/{taskId}/activities",
      tags: ["活动"],
      summary: "任务活动时间线",
      request: {
        params: z.object({ taskId: z.string() }),
        query: z.object({
          order: z.enum(["asc", "desc"]).optional(),
        }),
      },
      responses: {
        200: {
          description: "活动列表",
          content: {
            "application/json": {
              schema: z.object({ activities: z.array(ActivitySchema) }),
            },
          },
        },
        404: {
          description: "任务不存在",
          content: { "application/json": { schema: ErrorSchema } },
        },
      },
    }),
    (c) => {
      const { taskId } = c.req.valid("param");
      const { order } = c.req.valid("query");
      const { db } = getDb();
      if (!getTask(db, taskId)) {
        return c.json(apiError("not_found", "任务不存在"), 404);
      }
      return c.json(
        { activities: listActivities(db, taskId, order ?? "desc") },
        200,
      );
    },
  );

  app.openapi(
    createRoute({
      method: "get",
      path: "/api/v1/tasks/{taskId}/comments",
      tags: ["评论"],
      summary: "任务评论列表",
      request: { params: z.object({ taskId: z.string() }) },
      responses: {
        200: {
          description: "评论列表",
          content: {
            "application/json": {
              schema: z.object({ comments: z.array(CommentSchema) }),
            },
          },
        },
        404: {
          description: "任务不存在",
          content: { "application/json": { schema: ErrorSchema } },
        },
      },
    }),
    (c) => {
      const { taskId } = c.req.valid("param");
      const { db } = getDb();
      const userId = c.get("authUser").id;
      try {
        return c.json(
          { comments: listComments(db, taskId, userId) },
          200,
        );
      } catch (err) {
        const message = serviceErrorMessage(err, "读取评论失败");
        return c.json(notFound(message), 404);
      }
    },
  );

  app.openapi(
    createRoute({
      method: "post",
      path: "/api/v1/tasks/{taskId}/comments",
      tags: ["评论"],
      summary: "发表评论（可一层回复）",
      request: {
        params: z.object({ taskId: z.string() }),
        body: {
          content: {
            "application/json": { schema: CreateCommentBodySchema },
          },
        },
      },
      responses: {
        201: {
          description: "已创建",
          content: { "application/json": { schema: CommentSchema } },
        },
        400: {
          description: "参数错误",
          content: { "application/json": { schema: ErrorSchema } },
        },
        404: {
          description: "任务不存在",
          content: { "application/json": { schema: ErrorSchema } },
        },
      },
    }),
    (c) => {
      const { taskId } = c.req.valid("param");
      const body = c.req.valid("json");
      const { db } = getDb();
      const userId = c.get("authUser").id;
      try {
        return c.json(createComment(db, taskId, userId, body), 201);
      } catch (err) {
        const status = serviceErrorStatus(err);
        const message = serviceErrorMessage(err, "发表评论失败");
        if (status === 404) return c.json(notFound(message), 404);
        return c.json(badRequest(message), 400);
      }
    },
  );

  app.openapi(
    createRoute({
      method: "patch",
      path: "/api/v1/tasks/{taskId}/comments/{commentId}",
      tags: ["评论"],
      summary: "编辑评论（仅作者）",
      request: {
        params: z.object({
          taskId: z.string(),
          commentId: z.string(),
        }),
        body: {
          content: {
            "application/json": { schema: PatchCommentBodySchema },
          },
        },
      },
      responses: {
        200: {
          description: "已更新",
          content: { "application/json": { schema: CommentSchema } },
        },
        400: {
          description: "参数错误",
          content: { "application/json": { schema: ErrorSchema } },
        },
        403: {
          description: "非作者",
          content: { "application/json": { schema: ErrorSchema } },
        },
        404: {
          description: "不存在",
          content: { "application/json": { schema: ErrorSchema } },
        },
      },
    }),
    (c) => {
      const { taskId, commentId } = c.req.valid("param");
      const body = c.req.valid("json");
      const { db } = getDb();
      const userId = c.get("authUser").id;
      try {
        return c.json(
          patchComment(db, taskId, commentId, userId, body),
          200,
        );
      } catch (err) {
        const status = serviceErrorStatus(err);
        const message = serviceErrorMessage(err, "编辑评论失败");
        if (status === 404) return c.json(notFound(message), 404);
        if (status === 403) return c.json(forbidden(message), 403);
        return c.json(badRequest(message), 400);
      }
    },
  );

  app.openapi(
    createRoute({
      method: "delete",
      path: "/api/v1/tasks/{taskId}/comments/{commentId}",
      tags: ["评论"],
      summary: "删除评论（仅作者，软删）",
      request: {
        params: z.object({
          taskId: z.string(),
          commentId: z.string(),
        }),
      },
      responses: {
        204: { description: "已删除" },
        400: {
          description: "参数错误",
          content: { "application/json": { schema: ErrorSchema } },
        },
        403: {
          description: "非作者",
          content: { "application/json": { schema: ErrorSchema } },
        },
        404: {
          description: "不存在",
          content: { "application/json": { schema: ErrorSchema } },
        },
      },
    }),
    (c) => {
      const { taskId, commentId } = c.req.valid("param");
      const { db } = getDb();
      const userId = c.get("authUser").id;
      try {
        if (!softDeleteComment(db, taskId, commentId, userId)) {
          return c.json(apiError("not_found", "评论不存在"), 404);
        }
        return c.body(null, 204);
      } catch (err) {
        const status = serviceErrorStatus(err);
        const message = serviceErrorMessage(err, "删除评论失败");
        if (status === 403) return c.json(forbidden(message), 403);
        if (status === 404) return c.json(notFound(message), 404);
        return c.json(badRequest(message), 400);
      }
    },
  );

  app.openapi(
    createRoute({
      method: "put",
      path: "/api/v1/tasks/{taskId}/comments/{commentId}/reactions/{emoji}",
      tags: ["评论"],
      summary: "添加表情反应",
      request: {
        params: z.object({
          taskId: z.string(),
          commentId: z.string(),
          emoji: z.string().min(1),
        }),
      },
      responses: {
        200: {
          description: "已添加",
          content: { "application/json": { schema: CommentSchema } },
        },
        400: {
          description: "参数错误",
          content: { "application/json": { schema: ErrorSchema } },
        },
        404: {
          description: "不存在",
          content: { "application/json": { schema: ErrorSchema } },
        },
      },
    }),
    (c) => {
      const { taskId, commentId, emoji } = c.req.valid("param");
      const { db } = getDb();
      const userId = c.get("authUser").id;
      try {
        return c.json(
          addReaction(db, taskId, commentId, userId, decodeURIComponent(emoji)),
          200,
        );
      } catch (err) {
        const status = serviceErrorStatus(err);
        const message = serviceErrorMessage(err, "添加反应失败");
        if (status === 404) return c.json(notFound(message), 404);
        return c.json(badRequest(message), 400);
      }
    },
  );

  app.openapi(
    createRoute({
      method: "delete",
      path: "/api/v1/tasks/{taskId}/comments/{commentId}/reactions/{emoji}",
      tags: ["评论"],
      summary: "取消表情反应",
      request: {
        params: z.object({
          taskId: z.string(),
          commentId: z.string(),
          emoji: z.string().min(1),
        }),
      },
      responses: {
        200: {
          description: "已取消",
          content: { "application/json": { schema: CommentSchema } },
        },
        400: {
          description: "参数错误",
          content: { "application/json": { schema: ErrorSchema } },
        },
        404: {
          description: "不存在",
          content: { "application/json": { schema: ErrorSchema } },
        },
      },
    }),
    (c) => {
      const { taskId, commentId, emoji } = c.req.valid("param");
      const { db } = getDb();
      const userId = c.get("authUser").id;
      try {
        return c.json(
          removeReaction(
            db,
            taskId,
            commentId,
            userId,
            decodeURIComponent(emoji),
          ),
          200,
        );
      } catch (err) {
        const status = serviceErrorStatus(err);
        const message = serviceErrorMessage(err, "取消反应失败");
        if (status === 404) return c.json(notFound(message), 404);
        return c.json(badRequest(message), 400);
      }
    },
  );

  app.openapi(
    createRoute({
      method: "get",
      path: "/api/v1/labels",
      tags: ["标签"],
      summary: "工作区标签",
      responses: {
        200: {
          description: "标签列表",
          content: {
            "application/json": {
              schema: z.object({ labels: z.array(LabelSchema) }),
            },
          },
        },
      },
    }),
    (c) => {
      const { db, workspaceId } = getDb();
      return c.json({ labels: listLabels(db, workspaceId) }, 200);
    },
  );

  app.openapi(
    createRoute({
      method: "post",
      path: "/api/v1/labels",
      tags: ["标签"],
      summary: "新建标签",
      request: {
        body: {
          content: {
            "application/json": { schema: CreateLabelBodySchema },
          },
        },
      },
      responses: {
        201: {
          description: "已创建",
          content: { "application/json": { schema: LabelSchema } },
        },
        400: {
          description: "参数错误",
          content: { "application/json": { schema: ErrorSchema } },
        },
      },
    }),
    (c) => {
      const body = c.req.valid("json");
      const { db, workspaceId } = getDb();
      try {
        const label = createLabel(db, workspaceId, {
          name: body.name,
          color: body.color ?? "#6b7280",
        });
        return c.json(label, 201);
      } catch (err) {
        const message =
          err instanceof Error ? err.message : "创建标签失败";
        return c.json(badRequest(message), 400);
      }
    },
  );

  app.openapi(
    createRoute({
      method: "patch",
      path: "/api/v1/labels/{labelId}",
      tags: ["标签"],
      summary: "更新标签（改名/改色，关联工作项按 id 即时反映）",
      request: {
        params: z.object({ labelId: z.string() }),
        body: {
          content: {
            "application/json": { schema: PatchLabelBodySchema },
          },
        },
      },
      responses: {
        200: {
          description: "已更新",
          content: { "application/json": { schema: LabelSchema } },
        },
        400: {
          description: "参数错误",
          content: { "application/json": { schema: ErrorSchema } },
        },
        404: {
          description: "不存在",
          content: { "application/json": { schema: ErrorSchema } },
        },
      },
    }),
    (c) => {
      const { labelId } = c.req.valid("param");
      const body = c.req.valid("json");
      const { db, workspaceId } = getDb();
      try {
        return c.json(patchLabel(db, workspaceId, labelId, body), 200);
      } catch (err) {
        const status =
          err && typeof err === "object" && "status" in err
            ? (err as { status: number }).status
            : 400;
        const message =
          err instanceof Error ? err.message : "更新标签失败";
        if (status === 404) {
          return c.json(notFound(message), 404);
        }
        return c.json(badRequest(message), 400);
      }
    },
  );

  app.openapi(
    createRoute({
      method: "delete",
      path: "/api/v1/labels/{labelId}",
      tags: ["标签"],
      summary: "删除标签（解除所有工作项关联后软删）",
      request: {
        params: z.object({ labelId: z.string() }),
      },
      responses: {
        204: { description: "已删除" },
        404: {
          description: "不存在",
          content: { "application/json": { schema: ErrorSchema } },
        },
      },
    }),
    (c) => {
      const { labelId } = c.req.valid("param");
      const { db, workspaceId } = getDb();
      if (!deleteLabel(db, workspaceId, labelId)) {
        return c.json(apiError("not_found", "标签不存在"), 404);
      }
      return c.body(null, 204);
    },
  );

  app.openapi(
    createRoute({
      method: "get",
      path: "/api/v1/projects/{projectId}/calendar",
      tags: ["日历"],
      summary: "按到期日拉取任务",
      request: {
        params: z.object({ projectId: z.string() }),
        query: z.object({
          from: z.string(),
          to: z.string(),
        }),
      },
      responses: {
        200: {
          description: "日历任务",
          content: {
            "application/json": {
              schema: z.object({ tasks: z.array(TaskSchema) }),
            },
          },
        },
        404: {
          description: "项目不存在",
          content: { "application/json": { schema: ErrorSchema } },
        },
      },
    }),
    (c) => {
      const { projectId } = c.req.valid("param");
      const { from, to } = c.req.valid("query");
      const { db, workspaceId } = getDb();
      if (!getProject(db, workspaceId, projectId)) {
        return c.json(apiError("not_found", "项目不存在"), 404);
      }
      return c.json(
        { tasks: listCalendarTasks(db, projectId, from, to) },
        200,
      );
    },
  );

  const JournalEntrySchema = z
    .object({
      id: z.string(),
      entryDay: z.string(),
      bodyMd: z.string(),
      sortOrder: z.number().int(),
      createdAt: z.string(),
      updatedAt: z.string(),
    })
    .openapi("JournalEntry");

  app.openapi(
    createRoute({
      method: "get",
      path: "/api/v1/journal",
      tags: ["我的日记"],
      summary: "日记条目（指定日或近期聚合）",
      request: {
        query: z.object({
          day: z.string().optional(),
        }),
      },
      responses: {
        200: {
          description: "日记条目",
          content: {
            "application/json": {
              schema: z.object({
                day: z.string().nullable(),
                entries: z.array(JournalEntrySchema),
                days: z.array(z.string()),
              }),
            },
          },
        },
      },
    }),
    (c) => {
      const { db, workspaceId } = getDb();
      const day = c.req.valid("query").day;
      if (day) {
        return c.json(
          {
            day,
            entries: listJournalByDay(db, workspaceId, day),
            days: listJournalDays(db, workspaceId),
          },
          200,
        );
      }
      const recent = listJournalRecent(db, workspaceId);
      return c.json(
        {
          day: null,
          entries: recent.entries,
          days: recent.days,
        },
        200,
      );
    },
  );

  app.openapi(
    createRoute({
      method: "post",
      path: "/api/v1/journal",
      tags: ["我的日记"],
      summary: "新建日记条目",
      request: {
        body: {
          content: {
            "application/json": {
              schema: z.object({
                bodyMd: z.string().min(1),
                entryDay: z.string().optional(),
              }),
            },
          },
        },
      },
      responses: {
        201: {
          description: "已创建",
          content: {
            "application/json": { schema: JournalEntrySchema },
          },
        },
      },
    }),
    (c) => {
      const body = c.req.valid("json");
      const { db, workspaceId } = getDb();
      const entry = createJournalEntry(
        db,
        workspaceId,
        body.bodyMd.trim(),
        body.entryDay || todayInShanghai(),
      );
      return c.json(entry, 201);
    },
  );

  app.openapi(
    createRoute({
      method: "delete",
      path: "/api/v1/journal/entries/{entryId}",
      tags: ["我的日记"],
      summary: "软删日记条目",
      request: {
        params: z.object({ entryId: z.string() }),
      },
      responses: {
        204: { description: "已删除" },
        404: {
          description: "不存在",
          content: { "application/json": { schema: ErrorSchema } },
        },
      },
    }),
    (c) => {
      const { entryId } = c.req.valid("param");
      const { db, workspaceId } = getDb();
      if (!softDeleteJournalEntry(db, workspaceId, entryId)) {
        return c.json(apiError("not_found", "条目不存在"), 404);
      }
      return c.body(null, 204);
    },
  );

  app.doc("/api/v1/openapi.json", {
    openapi: "3.1.0",
    info: {
      title: "个人工作台 API",
      version: "0.4.0",
      description:
        "个人工作台 REST（鉴权 / 项目 / 看板 / 任务筛选 / 活动 / 评论 / 标签 / 日记）。不含 /sync（Phase 8）。",
    },
  });

  app.get(
    "/api/docs",
    Scalar({
      theme: "default",
      url: "/api/v1/openapi.json",
      pageTitle: "个人工作台 API",
    }),
  );

  return app;
}

export type App = ReturnType<typeof createApp>;
