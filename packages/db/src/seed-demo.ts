import { randomBytes, scryptSync } from "node:crypto";
import { UI_COPY } from "@goosefs/types";
import { count } from "drizzle-orm";
import type { WorkbenchDb } from "./client.js";
import {
  boardColumns,
  journalEntries,
  labels,
  projects,
  taskLabels,
  tasks,
  users,
  workspaces,
} from "./schema.js";
import { seedBoardColumns } from "./seed-board-columns.js";

function nowIso(): string {
  return new Date().toISOString();
}

function id(): string {
  return crypto.randomUUID();
}

/** 演示账号默认密码 demo（可用 AUTH_BOOTSTRAP_PASSWORD 覆盖写入哈希） */
function demoPasswordHash(): string {
  const password = process.env.AUTH_BOOTSTRAP_PASSWORD ?? "demo";
  const salt = randomBytes(16);
  const hash = scryptSync(password, salt, 64);
  return `scrypt$${salt.toString("base64")}$${hash.toString("base64")}`;
}

/** 空库时写入演示用户 / 默认工作区 / 项目 / 标签 / 样例任务 */
export function seedDemoIfEmpty(db: WorkbenchDb): {
  workspaceId: string;
  seeded: boolean;
} {
  const userCountRow = db.select({ value: count() }).from(users).all()[0];
  const userCount = userCountRow?.value ?? 0;
  if (userCount > 0) {
    const ws = db.select().from(workspaces).limit(1).all()[0];
    if (!ws) {
      throw new Error("存在用户但缺少工作区");
    }
    return { workspaceId: ws.id, seeded: false };
  }

  const createdAt = nowIso();
  const userId = id();
  const workspaceId = id();

  db.insert(users)
    .values({
      id: userId,
      account: "demo",
      passwordHash: demoPasswordHash(),
      createdAt,
    })
    .run();

  db.insert(workspaces)
    .values({
      id: workspaceId,
      userId,
      name: UI_COPY.defaultWorkspace,
      createdAt,
    })
    .run();

  seedBoardColumns(db, workspaceId, id);

  const cols = db
    .select()
    .from(boardColumns)
    .all()
    .filter((c) => c.workspaceId === workspaceId);
  const colByKey = Object.fromEntries(cols.map((c) => [c.key, c.id]));

  const labelFrontend = id();
  const labelApi = id();
  const labelDesign = id();
  db.insert(labels)
    .values([
      {
        id: labelFrontend,
        workspaceId,
        name: "前端",
        color: "#006399",
        sortOrder: 0,
        createdAt,
        updatedAt: createdAt,
      },
      {
        id: labelApi,
        workspaceId,
        name: "API",
        color: "#30a46c",
        sortOrder: 1,
        createdAt,
        updatedAt: createdAt,
      },
      {
        id: labelDesign,
        workspaceId,
        name: "设计",
        color: "#f76b15",
        sortOrder: 2,
        createdAt,
        updatedAt: createdAt,
      },
    ])
    .run();

  const projectAlpha = id();
  const projectBeta = id();
  db.insert(projects)
    .values([
      {
        id: projectAlpha,
        workspaceId,
        name: "Alpha",
        slug: "alpha",
        sortOrder: 0,
        archived: 0,
        createdAt,
        updatedAt: createdAt,
      },
      {
        id: projectBeta,
        workspaceId,
        name: "Beta",
        slug: "beta",
        sortOrder: 1,
        archived: 0,
        createdAt,
        updatedAt: createdAt,
      },
    ])
    .run();

  const todo = colByKey.todo!;
  const backlog = colByKey.backlog!;
  const inProgress = colByKey.in_progress!;
  const done = colByKey.done!;

  const t1 = id();
  const t2 = id();
  const t3 = id();
  const t4 = id();
  const t5 = id();
  const t1child = id();

  db.insert(tasks)
    .values([
      {
        id: t1,
        projectId: projectAlpha,
        parentId: null,
        columnId: todo,
        title: "梳理看板交互",
        descriptionMd: "拖拽与状态菜单共用 move 语义。",
        priority: "high",
        startAt: null,
        dueAt: new Date(Date.now() - 86400000).toISOString(),
        taskType: "human",
        depth: 0,
        sortOrder: 0,
        completedAt: null,
        createdAt,
        updatedAt: createdAt,
      },
      {
        id: t1child,
        projectId: projectAlpha,
        parentId: t1,
        columnId: todo,
        title: "列内滚动与横滑",
        descriptionMd: "",
        priority: "medium",
        depth: 1,
        sortOrder: 0,
        taskType: "human",
        startAt: null,
        dueAt: null,
        completedAt: null,
        createdAt,
        updatedAt: createdAt,
      },
      {
        id: t2,
        projectId: projectAlpha,
        parentId: null,
        columnId: backlog,
        title: "补齐 OpenAPI 契约",
        descriptionMd: "",
        priority: "low",
        depth: 0,
        sortOrder: 0,
        taskType: "human",
        startAt: null,
        dueAt: null,
        completedAt: null,
        createdAt,
        updatedAt: createdAt,
      },
      {
        id: t3,
        projectId: projectAlpha,
        parentId: null,
        columnId: inProgress,
        title: "实现详情抽屉骨架",
        descriptionMd: "状态 / 优先级 / 日期先可编辑；活动与评论后置完整。",
        priority: "urgent",
        depth: 0,
        sortOrder: 0,
        taskType: "human",
        startAt: createdAt.slice(0, 10),
        dueAt: new Date(Date.now() + 2 * 86400000).toISOString(),
        completedAt: null,
        createdAt,
        updatedAt: createdAt,
      },
      {
        id: t4,
        projectId: projectAlpha,
        parentId: null,
        columnId: done,
        title: "Phase 1 应用壳",
        descriptionMd: "",
        priority: "none",
        depth: 0,
        sortOrder: 0,
        taskType: "human",
        startAt: null,
        dueAt: null,
        completedAt: createdAt,
        createdAt,
        updatedAt: createdAt,
      },
      {
        id: t5,
        projectId: projectBeta,
        parentId: null,
        columnId: todo,
        title: "Beta 起步任务",
        descriptionMd: "",
        priority: "none",
        depth: 0,
        sortOrder: 0,
        taskType: "human",
        startAt: null,
        dueAt: null,
        completedAt: null,
        createdAt,
        updatedAt: createdAt,
      },
    ])
    .run();

  db.insert(taskLabels)
    .values([
      { taskId: t1, labelId: labelFrontend, createdAt },
      { taskId: t1, labelId: labelDesign, createdAt },
      { taskId: t3, labelId: labelFrontend, createdAt },
      { taskId: t2, labelId: labelApi, createdAt },
    ])
    .run();

  const today = new Intl.DateTimeFormat("en-CA", {
    timeZone: "Asia/Shanghai",
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
  }).format(new Date());

  db.insert(journalEntries)
    .values([
      {
        id: id(),
        workspaceId,
        entryDay: today,
        bodyMd: "日记种子：今天想到要把 overdue 左边线做明显一点。",
        sortOrder: 0,
        createdAt,
        updatedAt: createdAt,
      },
    ])
    .run();

  return { workspaceId, seeded: true };
}
