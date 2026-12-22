import { useMemo, useRef, useState, type ClipboardEvent, type FormEvent } from "react";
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
import { ArrowDown, ArrowUp, Paperclip } from "lucide-react";
import { UI_COPY, type AgentMountRef, type ChatAttachmentDto, type ChatEventDto, type ChatView, type VoiceSurface } from "@goosefs/types";

import TextareaAutosize from "react-textarea-autosize";
import remarkGfm from "remark-gfm";
import ProcessFold from "./ProcessFold";
import { MessageFiles, PendingChatFiles } from "./ChatFiles";
import {
  CHAT_ATTACHMENT_ACCEPT,
  MAX_CHAT_FILES,
  clipboardImageFiles,
  mergePendingFiles,
} from "./chatAttachments";
import VoiceMicButton from "../../voice/VoiceMicButton";
import VoiceRecording from "../../voice/VoiceRecording";
import { useVoiceDictation } from "../../voice/useVoiceDictation";

const markdownPlugins = [remarkGfm];
const convertMessage = (message: ThreadMessageLike) => message;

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
        <MessageFiles items={attachments} />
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
  voiceSurface: VoiceSurface;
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
  voiceSurface,
}: QaThreadProps) {
  const messages = useMemo(() => chatMessages(chat), [chat]);
  const running = chat.phase !== "idle";
  const sendDraftRef = useRef<(next: string) => Promise<void>>(async () => undefined);
  const runtime = useExternalStoreRuntime<ThreadMessageLike>({
    messages,
    convertMessage,
    isRunning: running && messages.at(-1)?.role === "assistant",
    onNew: async (message) => {
      const next = message.content.find((part) => part.type === "text")?.text;
      if (next) {
        try {
          await sendDraftRef.current(next);
        } catch {
          /* 页面已经写出失败原因 */
        }
      }
    },
  });
  const blocked = busy || unavailable;
  const text = draft.trim();
  const empty = messages.length === 0;
  const fileRef = useRef<HTMLInputElement>(null);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const canSend = !blocked && (Boolean(text) || files.length > 0);
  const query = slashQuery(draft);
  const [menuDismissed, setMenuDismissed] = useState(false);
  const [active, setActive] = useState(0);
  const [attachError, setAttachError] = useState<string | null>(null);
  const voice = useVoiceDictation({
    surface: voiceSurface,
    draft,
    onDraftChange,
    disabled: unavailable,
    inputRef,
  });
  const menuOpen = query !== null && !menuDismissed && !blocked && !voice.active;
  const sendDraft = async (next: string) => {
    const draftAtSend = draft;
    await onSend(next);
    await voice.afterSuccessfulSend(draftAtSend, next);
  };
  sendDraftRef.current = sendDraft;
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
    if (canSend) void sendDraft(text).catch(() => undefined);
  };

  const addIncoming = (incoming: File[]) => {
    if (blocked || unavailable || voice.active) return;
    const result = mergePendingFiles(files, incoming);
    setAttachError(result.error);
    if (result.files.length !== files.length || result.files.some((file, index) => file !== files[index])) {
      onFilesChange(result.files);
    }
  };

  const addFiles = (list: FileList | null) => {
    addIncoming(Array.from(list ?? []));
    if (fileRef.current) fileRef.current.value = "";
  };

  const onPaste = (event: ClipboardEvent<HTMLTextAreaElement>) => {
    if (blocked || unavailable || voice.active) return;
    const images = clipboardImageFiles(event.clipboardData);
    if (images.length === 0) return;
    const text = event.clipboardData.getData("text/plain");
    if (!text) event.preventDefault();
    addIncoming(images);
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
                <PendingChatFiles
                  files={files}
                  onRemove={(index) => {
                    setAttachError(null);
                    onFilesChange(files.filter((_, item) => item !== index));
                  }}
                />
                {attachError ? <p className="qa-attach-error" role="alert">{attachError}</p> : null}
                {voice.error ? <p className="qa-voice-error" role="alert">{voice.error}</p> : null}
              {voice.active ? (
                <VoiceRecording
                  analyser={voice.analyser}
                  recognizing={voice.recognizing}
                  onCancel={voice.cancel}
                  onConfirm={() => void voice.confirm()}
                />
              ) : (
              <form className="qa-composer" onSubmit={submit}>
                <input
                  ref={fileRef}
                  type="file"
                  hidden
                  multiple
                  accept={CHAT_ATTACHMENT_ACCEPT}
                  onChange={(event) => addFiles(event.target.files)}
                />
                <button
                  type="button"
                  className="qa-attach"
                  aria-label="添加附件"
                  disabled={blocked || files.length >= MAX_CHAT_FILES}
                  onClick={() => fileRef.current?.click()}
                >
                  <Paperclip size={16} />
                </button>
                <VoiceMicButton disabled={unavailable} onClick={() => void voice.start()} />
                <TextareaAutosize
                  ref={inputRef}
                  className="qa-input"
                  value={draft}
                  readOnly={busy}
                  disabled={unavailable}
                  placeholder={UI_COPY.qaPlaceholder}
                  aria-label={UI_COPY.qaPlaceholder}
                  aria-describedby={running ? "qa-send-status" : undefined}
                  aria-expanded={menuOpen}
                  aria-controls={menuOpen ? "qa-skill-menu" : undefined}
                  minRows={1}
                  maxRows={6}
                  maxLength={8000}
                  enterKeyHint="send"
                  onPaste={onPaste}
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
              )}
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
