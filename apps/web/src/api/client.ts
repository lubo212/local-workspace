import type {
  AuthSessionDto,
  AuthUserDto,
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
  ProjectChatView,
  TaskActivityDto,
  TaskCommentDto,
  TaskDto,
  TaskPriority,
  ThemeDto,
  WorkspaceDto,
  LabelDto,
  AgentDto,
  AgentMounts,
  SaveMountsBody,
  SquadLayerMounts,
  SquadDto,
  SquadChatView,
  SquadRunDto,
  ExecuteTaskResult,
  ChatView,
  DraftCard,
  DraftDetail,
  CatalogEntry,
  CatalogEntryBody,
  SkillFile,
  McpConfig,
  RuntimeDto,
  DaemonTokenIssued,
  DaemonTokenRow,
  VoiceStatus,
  VoiceSurface,
} from "@goosefs/types";

export type JournalEntry = {
  id: string;
  entryDay: string;
  bodyMd: string;
  sortOrder: number;
  createdAt: string;
  updatedAt: string;
};

export type TaskProgressEntry = {
  id: string;
  taskId: string;
  entryDay: string;
  bodyMd: string;
  sortOrder: number;
  createdAt: string;
  updatedAt: string;
};

export type TaskAttachment = {
  id: string;
  taskId: string;
  name: string;
  mime: string;
  size: number;
  createdAt: string;
  publicUrl: string;
};

const TOKEN_KEY = "goosefs_auth_token";

export function getToken(): string | null {
  try {
    return localStorage.getItem(TOKEN_KEY);
  } catch {
    return null;
  }
}

export function setToken(token: string): void {
  localStorage.setItem(TOKEN_KEY, token);
}

export function clearToken(): void {
  localStorage.removeItem(TOKEN_KEY);
}

export class ApiError extends Error {
  status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

async function requestResponse(path: string, init?: RequestInit): Promise<Response> {
  const headers: Record<string, string> = {
    ...(init?.headers as Record<string, string> | undefined),
  };
  if (!(init?.body instanceof FormData) && !headers["Content-Type"] && !headers["content-type"]) {
    headers["Content-Type"] = "application/json";
  }
  const token = getToken();
  if (token) {
    headers.Authorization = `Bearer ${token}`;
  }

  const res = await fetch(path, {
    ...init,
    headers,
  });
  if (!res.ok) {
    let message = `请求失败 (${res.status})`;
    try {
      const body = (await res.json()) as { error?: { message?: string } };
      if (body.error?.message) message = body.error.message;
    } catch {
      /* ignore */
    }
    if (res.status === 401 && !path.includes("/auth/login")) {
      clearToken();
    }
    throw new ApiError(res.status, message);
  }
  return res;
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await requestResponse(path, init);
  if (res.status === 204) {
    return undefined as T;
  }
  return (await res.json()) as T;
}

async function streamSse<T>(
  path: string,
  signal: AbortSignal,
  onSnapshot: (view: T) => void,
  failMessage: string,
): Promise<void> {
  const response = await requestResponse(path, {
    headers: { Accept: "text/event-stream" },
    cache: "no-store",
    signal,
  });
  if (!response.body || !response.headers.get("content-type")?.startsWith("text/event-stream")) {
    throw new Error(failMessage);
  }
  const reader = response.body.pipeThrough(new TextDecoderStream()).getReader();
  let buffer = "";
  let data: string[] = [];
  try {
    for (;;) {
      const { value, done } = await reader.read();
      if (done || signal.aborted) break;
      buffer += value;
      let end = buffer.indexOf("\n");
      while (end !== -1) {
        const line = buffer.slice(0, end).replace(/\r$/, "");
        buffer = buffer.slice(end + 1);
        if (line.startsWith("data:")) {
          data.push(line.slice(5).replace(/^ /, ""));
        } else if (line === "" && data.length) {
          onSnapshot(JSON.parse(data.join("\n")) as T);
          data = [];
        }
        end = buffer.indexOf("\n");
      }
    }
  } finally {
    reader.releaseLock();
  }
}

async function streamChat(signal: AbortSignal, onSnapshot: (chat: ChatView) => void): Promise<void> {
  await streamSse("/api/v1/chat/stream", signal, onSnapshot, "无法连接聊天更新");
}

async function streamSquadChat(
  squadId: string,
  signal: AbortSignal,
  onSnapshot: (chat: SquadChatView) => void,
): Promise<void> {
  await streamSse(
    `/api/v1/squads/${squadId}/chat/stream`,
    signal,
    onSnapshot,
    "无法连接小队房间更新",
  );
}

function catalogApi(path: string) {
  return {
    list: (signal: AbortSignal) =>
      request<{ entries: CatalogEntry[] }>(path, { signal }).then(({ entries }) => entries),
    get: (id: string, signal: AbortSignal) =>
      request<CatalogEntry>(`${path}/${encodeURIComponent(id)}`, { signal }),
    create: (body: CatalogEntryBody) =>
      request<CatalogEntry>(path, { method: "POST", body: JSON.stringify(body) }),
    update: (id: string, body: CatalogEntryBody) =>
      request<CatalogEntry>(`${path}/${encodeURIComponent(id)}`, {
        method: "PUT",
        body: JSON.stringify(body),
      }),
    remove: (id: string) =>
      request<void>(`${path}/${encodeURIComponent(id)}`, { method: "DELETE" }),
  };
}

export const api = {
  skills: catalogApi("/api/v1/skills"),
  mcp: catalogApi("/api/v1/mcp-servers"),
  importSkill: (entry: CatalogEntryBody, files: SkillFile[]) =>
    request<CatalogEntry>("/api/v1/skills/import", {
      method: "POST",
      body: JSON.stringify({ entry, files }),
    }),
  importMcp: (entry: CatalogEntryBody, configuration: McpConfig) =>
    request<CatalogEntry>("/api/v1/mcp-servers/import", {
      method: "POST",
      body: JSON.stringify({ entry, configuration }),
    }),
  skillFiles: (id: string, signal: AbortSignal) =>
    request<{ files: SkillFile[] }>(`/api/v1/skills/${encodeURIComponent(id)}/files`, { signal }),
  saveSkillFiles: (id: string, files: SkillFile[]) =>
    request<void>(`/api/v1/skills/${encodeURIComponent(id)}/files`, {
      method: "PUT",
      body: JSON.stringify({ files }),
    }),
  mcpConfiguration: (id: string, signal: AbortSignal) =>
    request<McpConfig | null>(`/api/v1/mcp-servers/${encodeURIComponent(id)}/configuration`, { signal }),
  saveMcpConfiguration: (id: string, config: McpConfig) =>
    request<McpConfig>(`/api/v1/mcp-servers/${encodeURIComponent(id)}/configuration`, {
      method: "PUT",
      body: JSON.stringify(config),
    }),
  login: (account: string, password: string) =>
    request<AuthSessionDto>("/api/v1/auth/login", {
      method: "POST",
      body: JSON.stringify({ account, password }),
    }),
  logout: () =>
    request<void>("/api/v1/auth/logout", { method: "POST" }),
  me: () => request<AuthUserDto>("/api/v1/auth/me"),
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
  patchProject: (
    projectId: string,
    body: Partial<Pick<ProjectDto, "description" | "workPath">> & { agentId?: string | null },
  ) =>
    request<ProjectDto>(`/api/v1/projects/${projectId}`, {
      method: "PATCH",
      body: JSON.stringify(body),
    }),
  projectChat: (projectId: string) =>
    request<ProjectChatView>(`/api/v1/projects/${projectId}/chat`),
  sendProjectChat: (projectId: string, content: string, skillId?: string, files: File[] = []) => {
    if (files.length === 0) {
      return request<ProjectChatView>(`/api/v1/projects/${projectId}/chat/messages`, {
        method: "POST",
        body: JSON.stringify(skillId ? { content, skillId } : { content }),
      });
    }
    const form = new FormData();
    form.append("content", content);
    if (skillId) form.append("skillId", skillId);
    for (const file of files) form.append("file", file, file.name);
    return request<ProjectChatView>(`/api/v1/projects/${projectId}/chat/messages`, {
      method: "POST",
      body: form,
    });
  },
  deleteProject: (projectId: string) =>
    request<void>(`/api/v1/projects/${projectId}`, { method: "DELETE" }),
  board: (projectId: string) =>
    request<BoardResponse>(`/api/v1/projects/${projectId}/board`),
  createTheme: (projectId: string, body: Pick<ThemeDto, "name" | "description" | "scenarios">) =>
    request<ThemeDto>(`/api/v1/projects/${projectId}/themes`, {
      method: "POST",
      body: JSON.stringify(body),
    }),
  patchTheme: (themeId: string, body: Partial<Pick<ThemeDto, "name" | "description" | "scenarios">>) =>
    request<ThemeDto>(`/api/v1/themes/${themeId}`, {
      method: "PATCH",
      body: JSON.stringify(body),
    }),
  deleteTheme: (themeId: string, mode: "move" | "purge") =>
    request<void>(`/api/v1/themes/${themeId}?mode=${mode}`, {
      method: "DELETE",
    }),
  calendar: (projectId: string, from: string, to: string) =>
    request<{ tasks: TaskDto[] }>(
      `/api/v1/projects/${projectId}/calendar?from=${encodeURIComponent(from)}&to=${encodeURIComponent(to)}`,
    ).then((r) => r.tasks),
  tasks: (query?: {
    overdue?: boolean;
    projectId?: string;
    labelId?: string;
    priority?: TaskPriority;
  }) => {
    const params = new URLSearchParams();
    if (query?.overdue) params.set("overdue", "true");
    if (query?.projectId) params.set("project_id", query.projectId);
    if (query?.labelId) params.set("label_id", query.labelId);
    if (query?.priority) params.set("priority", query.priority);
    const qs = params.toString();
    return request<{ tasks: TaskDto[] }>(
      `/api/v1/tasks${qs ? `?${qs}` : ""}`,
    ).then((r) => r.tasks);
  },
  getTask: (taskId: string) =>
    request<TaskDto>(`/api/v1/tasks/${taskId}`),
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
  executeTask: (taskId: string) =>
    request<ExecuteTaskResult>(`/api/v1/tasks/${taskId}/execute`, {
      method: "POST",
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
  taskProgress: (taskId: string) =>
    request<{ entries: TaskProgressEntry[] }>(
      `/api/v1/tasks/${taskId}/progress`,
    ).then((r) => r.entries),
  createTaskProgress: (
    taskId: string,
    body: { bodyMd: string; entryDay?: string },
  ) =>
    request<TaskProgressEntry>(`/api/v1/tasks/${taskId}/progress`, {
      method: "POST",
      body: JSON.stringify(body),
    }),
  deleteTaskProgress: (taskId: string, entryId: string) =>
    request<void>(`/api/v1/tasks/${taskId}/progress/${entryId}`, {
      method: "DELETE",
    }),
  taskAttachments: (taskId: string) =>
    request<{ attachments: TaskAttachment[] }>(
      `/api/v1/tasks/${taskId}/attachments`,
    ).then((r) => r.attachments ?? []),
  uploadTaskAttachments: (taskId: string, files: File[]) => {
    const form = new FormData();
    for (const file of files) form.append("file", file, file.name);
    return request<{ attachments?: TaskAttachment[] } | undefined>(
      `/api/v1/tasks/${taskId}/attachments`,
      { method: "POST", body: form },
    ).then((r) => r?.attachments ?? []);
  },
  deleteTaskAttachment: (taskId: string, attachmentId: string) =>
    request<void>(
      `/api/v1/tasks/${taskId}/attachments/${attachmentId}`,
      { method: "DELETE" },
    ),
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
  streamChat,
  streamSquadChat,
  ensureChatAgent: (runtimeId: string) =>
    request<ChatView>("/api/v1/chat/agent", {
      method: "POST",
      body: JSON.stringify({ runtimeId }),
    }),
  sendChat: (body: string, files: File[] = [], skillId?: string) => {
    if (files.length === 0) {
      return request<ChatView>("/api/v1/chat/messages", {
        method: "POST",
        body: JSON.stringify(skillId ? { body, skillId } : { body }),
      });
    }
    const form = new FormData();
    form.append("body", body);
    if (skillId) form.append("skillId", skillId);
    for (const file of files) form.append("file", file, file.name);
    return request<ChatView>("/api/v1/chat/messages", {
      method: "POST",
      body: form,
    });
  },
  chatAttachment: (id: string) =>
    requestResponse(`/api/v1/chat/attachments/${id}`).then((res) => res.blob()),
  runtimes: () =>
    request<{ runtimes: RuntimeDto[] }>("/api/v1/runtimes").then(
      (r) => r.runtimes,
    ),
  agents: () =>
    request<{ agents: AgentDto[] }>("/api/v1/agents").then((r) => r.agents),
  createAgent: (body: {
    name: string;
    description?: string;
    runtimeId: string;
    pmSchedulable?: boolean;
  }) =>
    request<AgentDto>("/api/v1/agents", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  patchAgent: (
    agentId: string,
    body: {
      name?: string;
      description?: string;
      runtimeId?: string;
      archived?: boolean;
      pmSchedulable?: boolean;
    },
  ) =>
    request<AgentDto>(`/api/v1/agents/${agentId}`, {
      method: "PATCH",
      body: JSON.stringify(body),
    }),
  agentMounts: (agentId: string) =>
    request<AgentMounts>(`/api/v1/agents/${agentId}/mounts`),
  saveAgentMounts: (
    agentId: string,
    body: SaveMountsBody,
  ) =>
    request<AgentMounts>(`/api/v1/agents/${agentId}/mounts`, {
      method: "PUT",
      body: JSON.stringify(body),
    }),
  squadLayerMounts: () =>
    request<SquadLayerMounts>("/api/v1/squad-layer/mounts"),
  saveSquadLayerMounts: (body: SaveMountsBody) =>
    request<SquadLayerMounts>("/api/v1/squad-layer/mounts", {
      method: "PUT",
      body: JSON.stringify(body),
    }),
  squads: () => request<{ squads: SquadDto[] }>("/api/v1/squads").then((r) => r.squads),
  squad: (id: string) => request<SquadDto>(`/api/v1/squads/${id}`),
  createSquad: (body: {
    name: string;
    description?: string;
    pmAgentId: string;
    members?: { agentId: string; role?: string }[];
  }) =>
    request<SquadDto>("/api/v1/squads", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  patchSquad: (
    id: string,
    body: {
      name?: string;
      description?: string;
      pmAgentId?: string;
      archived?: boolean;
      daemonId?: string;
    },
  ) =>
    request<SquadDto>(`/api/v1/squads/${id}`, {
      method: "PATCH",
      body: JSON.stringify(body),
    }),
  addSquadMember: (id: string, body: { agentId: string; role?: string }) =>
    request<SquadDto>(`/api/v1/squads/${id}/members`, {
      method: "POST",
      body: JSON.stringify(body),
    }),
  removeSquadMember: (id: string, agentId: string) =>
    request<SquadDto>(`/api/v1/squads/${id}/members/${agentId}`, { method: "DELETE" }),
  squadChat: (id: string) => request<SquadChatView>(`/api/v1/squads/${id}/chat`),
  sendSquadChat: (id: string, content: string, skillId?: string, files: File[] = []) => {
    if (files.length === 0) {
      return request<SquadChatView>(`/api/v1/squads/${id}/chat/messages`, {
        method: "POST",
        body: JSON.stringify(skillId ? { content, skillId } : { content }),
      });
    }
    const form = new FormData();
    form.append("content", content);
    if (skillId) form.append("skillId", skillId);
    for (const file of files) form.append("file", file, file.name);
    return request<SquadChatView>(`/api/v1/squads/${id}/chat/messages`, {
      method: "POST",
      body: form,
    });
  },
  launchSquad: (id: string, tasks: { title: string; description?: string }[]) =>
    request<SquadRunDto>(`/api/v1/squads/${id}/runs`, {
      method: "POST",
      body: JSON.stringify({ tasks }),
    }),
  squadRun: (id: string) => request<SquadRunDto>(`/api/v1/squad-runs/${id}`),
  addSquadTask: (id: string, body: { title: string; description?: string }) =>
    request<SquadRunDto>(`/api/v1/squad-runs/${id}/tasks`, {
      method: "POST",
      body: JSON.stringify(body),
    }),
  stopSquadRun: (id: string) =>
    request<SquadRunDto>(`/api/v1/squad-runs/${id}/stop`, { method: "POST" }),
  pauseSquad: (id: string) =>
    request<SquadDto>(`/api/v1/squads/${id}/pause`, { method: "POST" }),
  resumeSquad: (id: string) =>
    request<SquadDto>(`/api/v1/squads/${id}/resume`, { method: "POST" }),
  issueDaemonToken: () =>
    request<DaemonTokenIssued>("/api/v1/auth/daemon-token", { method: "POST" }),
  daemonTokens: () =>
    request<{ tokens: DaemonTokenRow[] }>("/api/v1/auth/daemon-tokens").then(
      (r) => r.tokens,
    ),
  revokeDaemonToken: (tokenId: string) =>
    request<void>(`/api/v1/auth/daemon-tokens/${tokenId}`, { method: "DELETE" }),
  drafts: (signal?: AbortSignal) =>
    request<{ drafts: DraftCard[] }>("/api/v1/drafts", { signal }).then((result) => result.drafts),
  draft: (draftId: string) =>
    request<DraftDetail>(`/api/v1/drafts/${encodeURIComponent(draftId)}`),
  patchDraft: (draftId: string, body: Record<string, unknown>) =>
    request<DraftDetail>(`/api/v1/drafts/${encodeURIComponent(draftId)}`, {
      method: "PATCH",
      body: JSON.stringify(body),
    }),
  createDraftItem: (draftId: string, title: string) =>
    request<DraftDetail>(`/api/v1/drafts/${encodeURIComponent(draftId)}/items`, {
      method: "POST",
      body: JSON.stringify({ title }),
    }),
  patchDraftItem: (draftId: string, itemId: string, body: Record<string, unknown>) =>
    request<DraftDetail>(
      `/api/v1/drafts/${encodeURIComponent(draftId)}/items/${encodeURIComponent(itemId)}`,
      { method: "PATCH", body: JSON.stringify(body) },
    ),
  deleteDraftItem: (draftId: string, itemId: string) =>
    request<DraftDetail>(
      `/api/v1/drafts/${encodeURIComponent(draftId)}/items/${encodeURIComponent(itemId)}`,
      { method: "DELETE" },
    ),
  setDraftItemLabels: (draftId: string, itemId: string, labelIds: string[]) =>
    request<DraftDetail>(
      `/api/v1/drafts/${encodeURIComponent(draftId)}/items/${encodeURIComponent(itemId)}/labels`,
      { method: "PUT", body: JSON.stringify({ labelIds }) },
    ),
  sendDraft: (draftId: string, body: string, files: File[] = []) => {
    if (files.length === 0) {
      return request<DraftDetail>(`/api/v1/drafts/${encodeURIComponent(draftId)}/messages`, {
        method: "POST",
        body: JSON.stringify({ body }),
      });
    }
    const form = new FormData();
    form.append("body", body);
    for (const file of files) form.append("file", file, file.name);
    return request<DraftDetail>(`/api/v1/drafts/${encodeURIComponent(draftId)}/messages`, {
      method: "POST",
      body: form,
    });
  },
  promoteDraft: (draftId: string) =>
    request<TaskDto>(`/api/v1/drafts/${encodeURIComponent(draftId)}/promote`, { method: "POST" }),
  deleteDraft: (draftId: string) =>
    request<void>(`/api/v1/drafts/${encodeURIComponent(draftId)}`, { method: "DELETE" }),
  voiceStatus: () => request<VoiceStatus>("/api/v1/voice/status"),
  recognizeVoice: async (pcm: ArrayBuffer) => {
    const res = await requestResponse("/api/v1/voice/recognize", {
      method: "POST",
      headers: { "Content-Type": "application/octet-stream" },
      body: pcm,
    });
    return (await res.json()) as { text: string };
  },
  recordVoiceCorrections: (body: { asrText: string; finalText: string; surface: VoiceSurface }) =>
    request<{ added: string[] }>("/api/v1/voice/corrections", {
      method: "POST",
      body: JSON.stringify(body),
    }),
};
