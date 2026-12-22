import type {
  ChatAttachmentDto,
  ChatEventDto,
  ChatMessageDto,
  SquadChatView,
  SquadDto,
  SquadRoomMention,
  SquadRoomMessage,
  SquadRoster,
  SquadRosterPerson,
  SquadRosterStatus,
} from "@goosefs/types";

export type SquadRoomView = {
  squadId: string;
  squadName: string;
  phase: "idle" | "waiting" | "running";
  inputLocked: boolean;
  lockMessage: string | null;
  paused: boolean;
  queuedCount: number;
  pmAgentId: string;
  messages: SquadRoomMessage[];
  roster: SquadRoster;
  legacyChat: boolean;
};

export type MentionCandidate = {
  kind: "pm" | "agent";
  id: string;
  name: string;
  insertName: string;
  roleLabel: string;
};

const STATUS_LABEL: Record<SquadRosterStatus, string> = {
  idle: "空闲",
  running: "执行中",
  review: "待验收",
};

const ROLE_LABEL: Record<SquadRoomMessage["authorRole"], string> = {
  human: "人",
  pm: "PM",
  member: "成员",
  system: "系统",
};

export function rosterStatusLabel(status: SquadRosterStatus): string {
  return STATUS_LABEL[status] ?? "空闲";
}

export function authorRoleLabel(role: SquadRoomMessage["authorRole"]): string {
  return ROLE_LABEL[role] ?? "成员";
}

function asStatus(value: unknown): SquadRosterStatus {
  return value === "running" || value === "review" ? value : "idle";
}

function asPerson(raw: unknown, fallbackRole: string): SquadRosterPerson | null {
  if (!raw || typeof raw !== "object") return null;
  const row = raw as Record<string, unknown>;
  const agentId = typeof row.agentId === "string" ? row.agentId : "";
  const name = typeof row.name === "string" ? row.name : "";
  if (!agentId && !name) return null;
  return {
    agentId,
    name: name || "未命名",
    role: typeof row.role === "string" && row.role.trim() ? row.role : fallbackRole,
    status: asStatus(row.status),
  };
}

function rosterFromSquad(squad: SquadDto | null, view: SquadChatView): SquadRoster {
  const pmName = squad?.pmName || view.agentName || view.chat?.agent?.name || "PM";
  const pmId = squad?.pmAgentId || view.chat?.agent?.id || "";
  return {
    pm: { agentId: pmId, name: pmName, role: "PM", status: "idle" },
    members: (squad?.members ?? []).map((member) => ({
      agentId: member.agentId,
      name: member.name,
      role: member.role || "成员",
      status: "idle" as const,
    })),
  };
}

function normalizeRoster(view: SquadChatView, squad: SquadDto | null): SquadRoster {
  const raw = view.roster;
  if (raw && typeof raw === "object") {
    const pm = asPerson(raw.pm, "PM");
    const members = Array.isArray(raw.members)
      ? raw.members.map((item) => asPerson(item, "成员")).filter((item): item is SquadRosterPerson => Boolean(item))
      : [];
    if (pm) return { pm, members };
  }
  return rosterFromSquad(squad, view);
}

function asMention(raw: unknown): SquadRoomMention | null {
  if (!raw || typeof raw !== "object") return null;
  const row = raw as Record<string, unknown>;
  const name = typeof row.name === "string" ? row.name : "";
  if (!name) return null;
  const kind = row.kind === "pm" || row.kind === "human" || row.kind === "agent" ? row.kind : "agent";
  return {
    kind,
    id: typeof row.id === "string" ? row.id : "",
    name,
  };
}

function asAttachments(raw: unknown): ChatAttachmentDto[] {
  if (!Array.isArray(raw)) return [];
  return raw.flatMap((item) => {
    if (!item || typeof item !== "object") return [];
    const row = item as Record<string, unknown>;
    if (typeof row.id !== "string" || typeof row.name !== "string") return [];
    return [{
      id: row.id,
      name: row.name,
      mime: typeof row.mime === "string" ? row.mime : "",
      size: typeof row.size === "number" ? row.size : 0,
    }];
  });
}

function asRoomMessage(raw: unknown): SquadRoomMessage | null {
  if (!raw || typeof raw !== "object") return null;
  const row = raw as Record<string, unknown>;
  const id = typeof row.id === "string" ? row.id : "";
  const content = typeof row.content === "string" ? row.content : "";
  if (!id) return null;
  const authorKind = row.authorKind === "agent" || row.authorKind === "system" ? row.authorKind : "human";
  const authorRole =
    row.authorRole === "pm" || row.authorRole === "member" || row.authorRole === "system" || row.authorRole === "human"
      ? row.authorRole
      : authorKind === "system"
        ? "system"
        : authorKind === "agent"
          ? "member"
          : "human";
  return {
    id,
    authorKind,
    authorName: typeof row.authorName === "string" && row.authorName.trim() ? row.authorName : authorRoleLabel(authorRole),
    authorRole,
    content,
    mentions: Array.isArray(row.mentions) ? row.mentions.map(asMention).filter((item): item is SquadRoomMention => Boolean(item)) : [],
    eventKind: typeof row.eventKind === "string" ? row.eventKind : null,
    createdAt: typeof row.createdAt === "string" ? row.createdAt : "",
    runId: typeof row.runId === "string" ? row.runId : undefined,
    running: Boolean(row.running),
    timeline: Array.isArray(row.timeline)
      ? row.timeline.filter((item): item is ChatEventDto => {
          if (!item || typeof item !== "object") return false;
          const event = item as Record<string, unknown>;
          return typeof event.seq === "number" && typeof event.kind === "string" && typeof event.content === "string";
        })
      : [],
    attachments: asAttachments(row.attachments),
  };
}

function fromLegacyChat(messages: ChatMessageDto[], pmName: string, humanName: string): SquadRoomMessage[] {
  return messages.map((message) => {
    const human = message.role === "user";
    return {
      id: message.id,
      authorKind: human ? "human" : "agent",
      authorName: human ? humanName : pmName,
      authorRole: human ? "human" : "pm",
      content: message.content,
      mentions: [],
      eventKind: null,
      createdAt: message.createdAt,
      timeline: message.timeline ?? [],
      attachments: message.attachments ?? [],
    };
  });
}

export function normalizeSquadChat(
  view: SquadChatView,
  squad: SquadDto | null,
  humanName: string,
): SquadRoomView {
  const roster = normalizeRoster(view, squad);
  const roomMessages = Array.isArray(view.messages)
    ? view.messages.map(asRoomMessage).filter((item): item is SquadRoomMessage => Boolean(item))
    : null;
  const legacy = roomMessages === null;
  const messages = roomMessages ?? fromLegacyChat(view.chat?.messages ?? [], roster.pm.name, humanName);
  return {
    squadId: view.squadId,
    squadName: view.squadName,
    phase: view.phase,
    inputLocked: view.inputLocked,
    lockMessage: view.lockMessage ?? null,
    paused: Boolean(view.paused || squad?.paused),
    queuedCount: view.queuedCount ?? view.chat?.queuedCount ?? 0,
    pmAgentId: roster.pm.agentId || squad?.pmAgentId || view.chat?.agent?.id || "",
    messages,
    roster,
    legacyChat: legacy,
  };
}

export function mentionCandidates(roster: SquadRoster): MentionCandidate[] {
  const pm: MentionCandidate = {
    kind: "pm",
    id: roster.pm.agentId,
    name: roster.pm.name,
    insertName: roster.pm.name,
    roleLabel: "PM",
  };
  const members = roster.members.map((member) => ({
    kind: "agent" as const,
    id: member.agentId,
    name: member.name,
    insertName: member.name,
    roleLabel: member.role || "成员",
  }));
  return [pm, ...members];
}

export function mentionQuery(draft: string): string | null {
  const match = draft.match(/(^|[\s\n])@([^\s@]*)$/);
  return match ? (match[2] ?? "") : null;
}

export function slashQuery(draft: string): string | null {
  if (!draft.startsWith("/")) return null;
  const rest = draft.slice(1);
  const space = rest.search(/\s/);
  return space < 0 ? rest : rest.slice(0, space);
}

function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

export function mentionNames(roster: SquadRoster): string[] {
  const names = new Set<string>(["PM", roster.pm.name, ...roster.members.map((member) => member.name)]);
  return [...names].filter(Boolean).sort((a, b) => b.length - a.length);
}

export function parseMentions(text: string, roster: SquadRoster): { names: string[]; unknown: string[] } {
  const known = mentionNames(roster);
  const found: string[] = [];
  const unknown: string[] = [];
  const pattern = /@([^\s@]+)/g;
  let match: RegExpExecArray | null;
  while ((match = pattern.exec(text))) {
    const token = match[1];
    if (!token) continue;
    const hit = known.find((name) => token === name || (token.startsWith(name) && /^[\s,，.。!！?？:：;；]/.test(token.slice(name.length))));
    if (hit) {
      if (!found.includes(hit)) found.push(hit);
    } else if (!unknown.includes(token)) {
      unknown.push(token);
    }
  }
  return { names: found, unknown };
}

export function mentionedMemberIds(text: string, roster: SquadRoster): string[] {
  const { names } = parseMentions(text, roster);
  return roster.members.filter((member) => names.includes(member.name)).map((member) => member.agentId);
}

export function mentionsPm(text: string, roster: SquadRoster): boolean {
  const { names } = parseMentions(text, roster);
  return names.includes("PM") || names.includes(roster.pm.name);
}

export function skillAgentIdForDraft(text: string, room: SquadRoomView): string {
  const members = mentionedMemberIds(text, room.roster);
  if (members.length === 1 && members[0] && !mentionsPm(text, room.roster)) return members[0];
  return room.pmAgentId;
}

export function validateSquadDraft(text: string, roster: SquadRoster, hasFiles = false): string | null {
  const trimmed = text.trim();
  if (!trimmed && !hasFiles) return "请填写内容";
  if (trimmed.length > 8000) return "内容不能超过 8000 字";
  if (!trimmed) return null;
  const { unknown } = parseMentions(trimmed, roster);
  if (unknown.length === 1) return `找不到「${unknown[0] ?? ""}」。只有 PM 能拉人。`;
  if (unknown.length > 1) return `找不到「${unknown.join("」「")}」。只有 PM 能拉人。`;
  return null;
}

export type MentionPart = { type: "text" | "mention"; value: string };

export function splitMentions(content: string, extraNames: string[] = []): MentionPart[] {
  const names = [...new Set(extraNames.filter(Boolean))].sort((a, b) => b.length - a.length);
  if (!content) return [{ type: "text", value: "" }];
  if (names.length === 0) return [{ type: "text", value: content }];
  const pattern = new RegExp(`@(${names.map(escapeRegExp).join("|")})`, "g");
  const parts: MentionPart[] = [];
  let last = 0;
  let match: RegExpExecArray | null;
  while ((match = pattern.exec(content))) {
    if (match.index > last) parts.push({ type: "text", value: content.slice(last, match.index) });
    parts.push({ type: "mention", value: match[0] });
    last = match.index + match[0].length;
  }
  if (last < content.length) parts.push({ type: "text", value: content.slice(last) });
  return parts.length ? parts : [{ type: "text", value: content }];
}

export function formatRoomTime(value: string): string {
  if (!value) return "";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return "";
  return date.toLocaleString("zh-CN", {
    month: "numeric",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function sameAuthor(a: SquadRoomMessage, b: SquadRoomMessage): boolean {
  return a.authorKind === b.authorKind && a.authorName === b.authorName && a.authorRole === b.authorRole;
}

export function isSystemMessage(message: SquadRoomMessage): boolean {
  return message.authorKind === "system" || message.authorRole === "system" || Boolean(message.eventKind);
}
