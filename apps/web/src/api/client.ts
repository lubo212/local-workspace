import type {
  BoardResponse,
  CreateCommentBody,
  CreateLabelBody,
  CreateProjectBody,
  CreateTaskBody,
  MoveTaskBody,
  PatchCommentBody,
  PatchLabelBody,
  PatchTaskBody,
  ProjectDto,
  TaskActivityDto,
  TaskCommentDto,
  TaskDto,
  WorkspaceDto,
  LabelDto,
} from "@goosefs/types";

export type JournalEntry = {
  id: string;
  entryDay: string;
  bodyMd: string;
  sortOrder: number;
  createdAt: string;
  updatedAt: string;
};

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(path, {
    ...init,
    headers: {
      "Content-Type": "application/json",
      ...(init?.headers ?? {}),
    },
  });
  if (!res.ok) {
    let message = `请求失败 (${res.status})`;
    try {
      const body = (await res.json()) as { error?: { message?: string } };
      if (body.error?.message) message = body.error.message;
    } catch {
      /* ignore */
    }
    throw new Error(message);
  }
  if (res.status === 204) {
    return undefined as T;
  }
  return (await res.json()) as T;
}

export const api = {
  workspace: () => request<WorkspaceDto>("/api/v1/workspace"),
  projects: () =>
    request<{ projects: ProjectDto[] }>("/api/v1/projects").then(
      (r) => r.projects,
    ),
  createProject: (body: CreateProjectBody) =>
    request<ProjectDto>("/api/v1/projects", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  deleteProject: (projectId: string) =>
    request<void>(`/api/v1/projects/${projectId}`, { method: "DELETE" }),
  board: (projectId: string) =>
    request<BoardResponse>(`/api/v1/projects/${projectId}/board`),
  calendar: (projectId: string, from: string, to: string) =>
    request<{ tasks: TaskDto[] }>(
      `/api/v1/projects/${projectId}/calendar?from=${encodeURIComponent(from)}&to=${encodeURIComponent(to)}`,
    ).then((r) => r.tasks),
  createTask: (projectId: string, body: CreateTaskBody) =>
    request<TaskDto>(`/api/v1/projects/${projectId}/tasks`, {
      method: "POST",
      body: JSON.stringify(body),
    }),
  patchTask: (taskId: string, body: PatchTaskBody) =>
    request<TaskDto>(`/api/v1/tasks/${taskId}`, {
      method: "PATCH",
      body: JSON.stringify(body),
    }),
  deleteTask: (taskId: string) =>
    request<void>(`/api/v1/tasks/${taskId}`, { method: "DELETE" }),
  moveTask: (taskId: string, body: MoveTaskBody) =>
    request<TaskDto>(`/api/v1/tasks/${taskId}/move`, {
      method: "POST",
      body: JSON.stringify(body),
    }),
  labels: () =>
    request<{ labels: LabelDto[] }>("/api/v1/labels").then((r) => r.labels),
  createLabel: (body: CreateLabelBody) =>
    request<LabelDto>("/api/v1/labels", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  patchLabel: (labelId: string, body: PatchLabelBody) =>
    request<LabelDto>(`/api/v1/labels/${labelId}`, {
      method: "PATCH",
      body: JSON.stringify(body),
    }),
  deleteLabel: (labelId: string) =>
    request<void>(`/api/v1/labels/${labelId}`, { method: "DELETE" }),
  journal: (day?: string) =>
    request<{
      day: string | null;
      entries: JournalEntry[];
      days: string[];
    }>(
      `/api/v1/journal${day ? `?day=${encodeURIComponent(day)}` : ""}`,
    ),
  createJournal: (body: { bodyMd: string; entryDay?: string }) =>
    request<JournalEntry>("/api/v1/journal", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  deleteJournal: (entryId: string) =>
    request<void>(`/api/v1/journal/entries/${entryId}`, { method: "DELETE" }),
  activities: (taskId: string, order: "asc" | "desc" = "desc") =>
    request<{ activities: TaskActivityDto[] }>(
      `/api/v1/tasks/${taskId}/activities?order=${order}`,
    ).then((r) => r.activities),
  comments: (taskId: string) =>
    request<{ comments: TaskCommentDto[] }>(
      `/api/v1/tasks/${taskId}/comments`,
    ).then((r) => r.comments),
  createComment: (taskId: string, body: CreateCommentBody) =>
    request<TaskCommentDto>(`/api/v1/tasks/${taskId}/comments`, {
      method: "POST",
      body: JSON.stringify(body),
    }),
  patchComment: (taskId: string, commentId: string, body: PatchCommentBody) =>
    request<TaskCommentDto>(
      `/api/v1/tasks/${taskId}/comments/${commentId}`,
      {
        method: "PATCH",
        body: JSON.stringify(body),
      },
    ),
  deleteComment: (taskId: string, commentId: string) =>
    request<void>(`/api/v1/tasks/${taskId}/comments/${commentId}`, {
      method: "DELETE",
    }),
  addReaction: (taskId: string, commentId: string, emoji: string) =>
    request<TaskCommentDto>(
      `/api/v1/tasks/${taskId}/comments/${commentId}/reactions/${encodeURIComponent(emoji)}`,
      { method: "PUT" },
    ),
  removeReaction: (taskId: string, commentId: string, emoji: string) =>
    request<TaskCommentDto>(
      `/api/v1/tasks/${taskId}/comments/${commentId}/reactions/${encodeURIComponent(emoji)}`,
      { method: "DELETE" },
    ),
};
