import { useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import {
  AssistantRuntimeProvider,
  MessagePrimitive,
  ThreadPrimitive,
  useAuiState,
  useExternalStoreRuntime,
  type ThreadMessageLike,
} from "@assistant-ui/react";
import { MarkdownTextPrimitive } from "@assistant-ui/react-markdown";
import { BezelButton } from "@shadeui/ui";
import { ArrowDown, ArrowUp, ChevronDown, Paperclip } from "lucide-react";
import { UI_COPY, type AgentMountRef, type ChatAttachmentDto, type ChatEventDto, type ChatView } from "@goosefs/types";
import { api } from "../../api/client";
import TextareaAutosize from "react-textarea-autosize";
import remarkGfm from "remark-gfm";

const markdownPlugins = [remarkGfm];
const ATTACHMENT_ACCEPT = ".png,.jpg,.jpeg,.gif,.webp,.pdf,.txt,.md,.csv,.json,.zip,.rs,.py,.js,.ts,.tsx,.jsx,.go,.java,.c,.h,.cpp,.cc,.css,.html,.xml,.yml,.yaml,.toml,.sql,.sh,.vue,.kt,.swift,.rb,.php,.cs";
const convertMessage = (message: ThreadMessageLike) => message;

function firstLine(text: string, max: number): string {
  const line = text
    .split("\n")
    .map((item) => item.trim())
    .find(Boolean) ?? "";
  if (line.length <= max) return line;
  return `${line.slice(0, max)}…`;
}

function hasMore(text: string, max: number): boolean {
  const trimmed = text.trim();
  return trimmed.includes("\n") || trimmed.length > max;
}

function stepLabel(event: ChatEventDto): string {
  if (event.kind === "thinking" || event.kind === "error") {
    return firstLine(event.content, 72) || (event.kind === "error" ? "出错" : "思考");
  }
  const name = event.tool?.trim() || (event.kind === "tool_result" ? "结果" : "工具");
  const summary = firstLine(event.content, 48);
  return summary ? `${name} · ${summary}` : name;
}

function ProcessFold({ events, running }: { events: ChatEventDto[]; running: boolean }) {
  const [openOverride, setOpenOverride] = useState<boolean>();
  const [expanded, setExpanded] = useState<Record<number, boolean>>({});
  const open = openOverride ?? running;
  return (
    <div className="qa-process">
      <button
        type="button"
        className="qa-process-toggle"
        aria-expanded={open}
        onClick={() => setOpenOverride(!open)}
      >
        <ChevronDown size={14} aria-hidden className={open ? undefined : "is-collapsed"} />
        <span>{running ? "思考与工具 · 实时" : "思考与工具"}</span>
      </button>
      {open ? (
        <div className="qa-process-body">
          {events.map((event) => {
            const more = event.kind === "thinking"
              ? !running && hasMore(event.content, 160)
              : event.kind !== "tool_use" && hasMore(event.content, 80);
            const shown = expanded[event.seq] || !more;
            return (
              <div key={event.seq} className="qa-process-item">
                {event.kind === "thinking" ? (
                  <p className="qa-process-thinking">{shown ? event.content.trim() : firstLine(event.content, 160)}</p>
                ) : (
                  <p className={event.kind === "error" ? "qa-process-tool is-error" : "qa-process-tool"}>
                    {shown && event.kind !== "tool_use" ? event.content.trim() || stepLabel(event) : stepLabel(event)}
                  </p>
                )}
                {more ? (
                  <button
                    type="button"
                    className="qa-process-more"
                    onClick={() => setExpanded((current) => ({ ...current, [event.seq]: !current[event.seq] }))}
                  >
                    {expanded[event.seq] ? "收起" : "展开"}
                  </button>
                ) : null}
              </div>
            );
          })}
        </div>
      ) : null}
    </div>
  );
}

function chatMessages(chat: ChatView): ThreadMessageLike[] {
  const messages = chat.messages.map<ThreadMessageLike>((message) => ({
    id: message.runId ? `reply:${message.runId}` : message.id,
    role: message.role,
    content: message.content,
    createdAt: new Date(message.createdAt),
    metadata: { custom: { timeline: message.timeline, attachments: message.attachments ?? [], skillName: message.skillName } },
    ...(message.role === "assistant" && { status: { type: "complete", reason: "stop" } }),
  }));

  if (chat.phase !== "idle") {
    const events = chat.timeline ?? [];
    const text = events.filter((event) => event.kind === "text").map((event) => event.content).join("");
    const run = chat.run;
    // Place a running reply before follow-ups accepted by older versions.
    const nextQuestion = run
      ? chat.messages.findIndex((message) => message.role === "user" && message.createdAt > run.startedAt)
      : -1;
    messages.splice(nextQuestion < 0 ? messages.length : nextQuestion, 0, {
      id: run ? `reply:${run.id}` : `${chat.id}:waiting`,
      role: "assistant",
      content: text ? [{ type: "text", text }] : [],
      status: { type: "running" },
      metadata: { custom: { timeline: events.filter((event) => event.kind !== "text"), phase: chat.phase } },
    });
  }

  return messages;
}

function MessageFile({ item }: { item: ChatAttachmentDto }) {
  const [url, setUrl] = useState("");
  useEffect(() => {
    if (!item.mime.startsWith("image/")) return;
    let alive = true;
    let objectUrl = "";
    api.chatAttachment(item.id).then((blob) => {
      if (!alive) return;
      objectUrl = URL.createObjectURL(blob);
      setUrl(objectUrl);
    }).catch(() => {});
    return () => {
      alive = false;
      if (objectUrl) URL.revokeObjectURL(objectUrl);
    };
  }, [item.id, item.mime]);
  if (url) return <img className="qa-attachment-thumb" src={url} alt={item.name} />;
  return <span className="qa-attachment-name">{item.name}</span>;
}

function QaMessage() {
  const role = useAuiState((state) => state.message.role);
  const timeline = useAuiState((state) => state.message.metadata.custom.timeline) as ChatEventDto[] | undefined;
  const attachments = useAuiState((state) => state.message.metadata.custom.attachments) as ChatAttachmentDto[] | undefined;
  const skillName = useAuiState((state) => state.message.metadata.custom.skillName) as string | undefined;
  const phase = useAuiState((state) => state.message.metadata.custom.phase);
  const running = useAuiState((state) => state.message.status?.type === "running");
  const hasParts = useAuiState((state) => state.message.parts.length > 0);

  if (role === "user") {
    return (
      <MessagePrimitive.Root className="qa-user-message">
        {skillName ? <span className="qa-skill-tag">{skillName}</span> : null}
        {attachments?.length ? (
          <div className="qa-message-files">
            {attachments.map((item) => <MessageFile key={item.id} item={item} />)}
          </div>
        ) : null}
        <MessagePrimitive.Parts />
      </MessagePrimitive.Root>
    );
  }

  return (
    <MessagePrimitive.Root className="qa-turn">
      {timeline?.length ? <ProcessFold events={timeline} running={running} /> : null}
      <MessagePrimitive.Parts>
        {({ part }) => part.type === "text" && part.text ? (
          <MarkdownTextPrimitive className="qa-markdown" remarkPlugins={markdownPlugins} skipHtml />
        ) : null}
      </MessagePrimitive.Parts>
      {running && !hasParts && !timeline?.length ? (
        <p className="qa-thinking" role="status">{phase === "waiting" ? UI_COPY.qaWaiting : UI_COPY.qaAwaitingOutput}</p>
      ) : null}
    </MessagePrimitive.Root>
  );
}

const renderMessage = () => <QaMessage />;

function slashQuery(draft: string): string | null {
  if (!draft.startsWith("/")) return null;
  const rest = draft.slice(1);
  const space = rest.search(/\s/);
  return space < 0 ? rest : rest.slice(0, space);
}

type QaThreadProps = {
  chat: ChatView;
  draft: string;
  files: File[];
  skills: AgentMountRef[] | null;
  skill: AgentMountRef | null;
  onDraftChange: (value: string) => void;
  onFilesChange: (files: File[]) => void;
  onSkillChange: (skill: AgentMountRef | null) => void;
  onSend: (text: string) => Promise<void>;
  busy: boolean;
  unavailable: boolean;
};

export default function QaThread({
  chat,
  draft,
  files,
  skills,
  skill,
  onDraftChange,
  onFilesChange,
  onSkillChange,
  onSend,
  busy,
  unavailable,
}: QaThreadProps) {
  const messages = useMemo(() => chatMessages(chat), [chat]);
  const running = chat.phase !== "idle";
  const runtime = useExternalStoreRuntime<ThreadMessageLike>({
    messages,
    convertMessage,
    isRunning: running && messages.at(-1)?.role === "assistant",
    onNew: async (message) => {
      const text = message.content.find((part) => part.type === "text")?.text;
      if (text) await onSend(text);
    },
  });
  const blocked = busy || unavailable;
  const text = draft.trim();
  const empty = messages.length === 0;
  const fileRef = useRef<HTMLInputElement>(null);
  const canSend = !blocked && (Boolean(text) || files.length > 0);
  const query = slashQuery(draft);
  const [menuDismissed, setMenuDismissed] = useState(false);
  const [active, setActive] = useState(0);
  const menuOpen = query !== null && !menuDismissed && !blocked;
  const matches = useMemo(() => {
    if (!menuOpen || !skills) return [];
    return skills.filter((item) => !query || item.name.includes(query));
  }, [menuOpen, skills, query]);
  const activeIndex = matches.length ? active % matches.length : 0;

  const chooseSkill = (next: AgentMountRef) => {
    const token = query === null ? "" : `/${query}`;
    const rest = token && draft.startsWith(token) ? draft.slice(token.length).replace(/^\s+/, "") : draft;
    onDraftChange(rest);
    onSkillChange(next);
    setMenuDismissed(false);
  };

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (menuOpen) {
      const chosen = matches[activeIndex];
      if (chosen) chooseSkill(chosen);
      return;
    }
    if (canSend) void onSend(text);
  };

  const addFiles = (list: FileList | null) => {
    const next = [...files];
    for (const file of Array.from(list ?? [])) {
      if (next.length >= 5) break;
      next.push(file);
    }
    if (fileRef.current) fileRef.current.value = "";
    onFilesChange(next);
  };

  return (
    <AssistantRuntimeProvider runtime={runtime}>
      <ThreadPrimitive.Root className="qa-thread">
        <ThreadPrimitive.Viewport className="qa-log" scrollToBottomOnRunStart={false}>
          <div className={empty ? "qa-thread-content is-empty" : "qa-thread-content"}>
            {empty ? <h1 className="qa-thread-empty">{UI_COPY.qaEmpty}</h1> : (
              <div className="qa-messages">
                <ThreadPrimitive.Messages>{renderMessage}</ThreadPrimitive.Messages>
              </div>
            )}
            <ThreadPrimitive.ViewportFooter className="qa-thread-footer">
              <ThreadPrimitive.ScrollToBottom className="qa-scroll-latest">
                <ArrowDown size={14} aria-hidden />
                回到最新
              </ThreadPrimitive.ScrollToBottom>
              <div className="qa-composer-box">
                {menuOpen ? (
                  <div id="qa-skill-menu" className="qa-skill-menu" role="listbox" aria-label="选择 Skill">
                    {skills === null ? <p className="qa-skill-empty">加载 Skill…</p> : skills.length === 0 ? (
                      <p className="qa-skill-empty">这个智能体还没有挂载 Skill</p>
                    ) : matches.length === 0 ? (
                      <p className="qa-skill-empty">没有匹配的 Skill</p>
                    ) : matches.map((item, index) => (
                      <button
                        key={item.id}
                        type="button"
                        role="option"
                        aria-selected={index === activeIndex}
                        className={index === activeIndex ? "qa-skill-option is-active" : "qa-skill-option"}
                        onMouseEnter={() => setActive(index)}
                        onClick={() => chooseSkill(item)}
                      >
                        {item.name}
                      </button>
                    ))}
                  </div>
                ) : null}
                {skill ? (
                  <p className="qa-skill-chip">
                    <span>{skill.name}</span>
                    <button type="button" aria-label={`移除${skill.name}`} onClick={() => onSkillChange(null)}>
                      ×
                    </button>
                  </p>
                ) : null}
                {files.length ? (
                  <ul className="qa-pending-files">
                    {files.map((file, index) => (
                      <li key={`${file.name}-${file.size}-${index}`} className="qa-pending-file">
                        <span>{file.name}</span>
                        <button
                          type="button"
                          aria-label={`移除${file.name}`}
                          onClick={() => onFilesChange(files.filter((_, item) => item !== index))}
                        >
                          ×
                        </button>
                      </li>
                    ))}
                  </ul>
                ) : null}
              <form className="qa-composer" onSubmit={submit}>
                <input
                  ref={fileRef}
                  type="file"
                  hidden
                  multiple
                  accept={ATTACHMENT_ACCEPT}
                  onChange={(event) => addFiles(event.target.files)}
                />
                <button
                  type="button"
                  className="qa-attach"
                  aria-label="添加附件"
                  disabled={blocked || files.length >= 5}
                  onClick={() => fileRef.current?.click()}
                >
                  <Paperclip size={16} />
                </button>
                <TextareaAutosize
                  className="qa-input"
                  value={draft}
                  readOnly={busy}
                  placeholder={UI_COPY.qaPlaceholder}
                  aria-label={UI_COPY.qaPlaceholder}
                  aria-describedby={running ? "qa-send-status" : undefined}
                  aria-expanded={menuOpen}
                  aria-controls={menuOpen ? "qa-skill-menu" : undefined}
                  minRows={1}
                  maxRows={6}
                  maxLength={8000}
                  enterKeyHint="send"
                  onChange={(event) => {
                    const next = event.target.value;
                    if (slashQuery(next) !== query) setMenuDismissed(false);
                    setActive(0);
                    onDraftChange(next);
                  }}
                  onKeyDown={(event) => {
                    if (menuOpen && event.key === "Escape") {
                      event.preventDefault();
                      setMenuDismissed(true);
                      return;
                    }
                    if (menuOpen && event.key === "ArrowDown") {
                      event.preventDefault();
                      if (matches.length) setActive((index) => (index + 1) % matches.length);
                      return;
                    }
                    if (menuOpen && event.key === "ArrowUp") {
                      event.preventDefault();
                      if (matches.length) setActive((index) => (index - 1 + matches.length) % matches.length);
                      return;
                    }
                    if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing && event.nativeEvent.keyCode !== 229) {
                      event.preventDefault();
                      event.currentTarget.form?.requestSubmit();
                    }
                  }}
                />
                <BezelButton
                  type="submit"
                  size="sm"
                  iconOnly
                  leftIcon={<ArrowUp size={16} />}
                  aria-label={UI_COPY.qaSend}
                  disabled={!canSend}
                />
              </form>
              </div>
              {running || (chat.queuedCount ?? 0) > 0 ? (
                <p id="qa-send-status" className="qa-send-status" role="status">
                  {(chat.queuedCount ?? 0) > 0
                    ? `前面还有 ${chat.queuedCount} 条未执行，${UI_COPY.qaBusy}`
                    : UI_COPY.qaBusy}
                </p>
              ) : null}
            </ThreadPrimitive.ViewportFooter>
          </div>
        </ThreadPrimitive.Viewport>
      </ThreadPrimitive.Root>
    </AssistantRuntimeProvider>
  );
}
