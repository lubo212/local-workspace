import { useEffect, useRef, useState, type FormEvent, type PointerEvent as ReactPointerEvent } from "react";
import { Alert, BezelButton, TextArea } from "@shadeui/ui";
import { ChevronDown, MessageCircle, X } from "lucide-react";
import { UI_COPY, type ChatEventDto, type ChatView, type RuntimeDto } from "@goosefs/types";
import { api } from "../../api/client";

const FAB = 52;
const GAP = 12;
const WIN_W = 576;
const WIN_H = 512;
const DRAG_PX = 6;
const STORAGE_KEY = "goosefs-qa-fab";

type Pos = { x: number; y: number };

function defaultPos(): Pos {
  return {
    x: Math.max(8, window.innerWidth - FAB - 20),
    y: Math.max(8, window.innerHeight - FAB - 20),
  };
}

function clamp(pos: Pos): Pos {
  return {
    x: Math.min(Math.max(8, pos.x), Math.max(8, window.innerWidth - FAB - 8)),
    y: Math.min(Math.max(8, pos.y), Math.max(8, window.innerHeight - FAB - 8)),
  };
}

function readPos(): Pos {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (raw) {
      const parsed = JSON.parse(raw) as Partial<Pos>;
      if (typeof parsed.x === "number" && typeof parsed.y === "number") {
        return clamp({ x: parsed.x, y: parsed.y });
      }
    }
  } catch {
    /* 坏掉的位置记录直接回到右下角 */
  }
  return defaultPos();
}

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

function ProcessFold({ events }: { events: ChatEventDto[] }) {
  const [open, setOpen] = useState(false);
  const [expanded, setExpanded] = useState<Record<number, boolean>>({});
  const latest = events[events.length - 1];
  if (!latest) return null;
  return (
    <div className="qa-process">
      <button
        type="button"
        className="qa-process-toggle"
        aria-expanded={open}
        onClick={() => setOpen((value) => !value)}
      >
        <ChevronDown size={14} aria-hidden className={open ? undefined : "is-collapsed"} />
        <span>{stepLabel(latest)}</span>
      </button>
      {open ? (
        <div className="qa-process-body">
          {events.map((event) => {
            const more = event.kind === "tool_use" ? false : hasMore(event.content, event.kind === "thinking" ? 160 : 80);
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

function windowOrigin(fab: Pos): Pos {
  const margin = 8;
  const width = Math.min(WIN_W, window.innerWidth - margin * 2);
  const height = Math.min(WIN_H, window.innerHeight - margin * 2);
  let x = fab.x - width - GAP;
  if (x < margin) x = fab.x + FAB + GAP;
  if (x + width > window.innerWidth - margin) {
    x = Math.max(margin, window.innerWidth - width - margin);
  }
  let y = fab.y + FAB - height;
  if (y < margin) y = fab.y + FAB + GAP;
  if (y + height > window.innerHeight - margin) {
    y = Math.max(margin, window.innerHeight - height - margin);
  }
  return { x, y };
}

export function QaFloat() {
  const [pos, setPos] = useState<Pos>(() => readPos());
  const [open, setOpen] = useState(false);
  const [chat, setChat] = useState<ChatView | null>(null);
  const [runtimes, setRuntimes] = useState<RuntimeDto[]>([]);
  const [runtimeId, setRuntimeId] = useState("");
  const [draft, setDraft] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [refreshKey, setRefreshKey] = useState(0);
  const posRef = useRef(pos);
  const dragRef = useRef<{ px: number; py: number; x: number; y: number; moved: boolean } | null>(null);
  const listRef = useRef<HTMLDivElement>(null);
  posRef.current = pos;

  useEffect(() => {
    const onResize = () => {
      const next = clamp(posRef.current);
      posRef.current = next;
      setPos(next);
    };
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    let timer = 0;
    const pull = async () => {
      try {
        const next = await api.chat();
        if (cancelled) return;
        setChat(next);
        setError(null);
        if (next.phase !== "idle") {
          const wait = next.phase === "running" ? 1000 : 3000;
          timer = window.setTimeout(() => void pull(), wait);
        }
      } catch (err) {
        if (!cancelled) setError(err instanceof Error ? err.message : "加载失败");
      }
    };
    void pull();
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [open, refreshKey]);

  useEffect(() => {
    if (!open || chat?.agent) return;
    let cancelled = false;
    api
      .runtimes()
      .then((rows) => {
        if (cancelled) return;
        const online = rows.filter((runtime) => runtime.status === "online");
        setRuntimes(online);
        setRuntimeId((current) =>
          online.some((runtime) => runtime.id === current) ? current : (online[0]?.id ?? ""),
        );
      })
      .catch((err: unknown) => {
        if (!cancelled) setError(err instanceof Error ? err.message : "加载失败");
      });
    return () => {
      cancelled = true;
    };
  }, [open, chat?.agent]);

  const timelineMark = (chat?.timeline ?? []).map((event) => `${event.seq}:${event.content.length}`).join("|");
  useEffect(() => {
    const el = listRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [chat?.messages.length, chat?.phase, open, timelineMark]);

  const onPointerDown = (event: ReactPointerEvent<HTMLButtonElement>) => {
    if (event.button !== 0) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    dragRef.current = {
      px: event.clientX,
      py: event.clientY,
      x: posRef.current.x,
      y: posRef.current.y,
      moved: false,
    };
  };

  const onPointerMove = (event: ReactPointerEvent<HTMLButtonElement>) => {
    const drag = dragRef.current;
    if (!drag) return;
    const dx = event.clientX - drag.px;
    const dy = event.clientY - drag.py;
    if (Math.hypot(dx, dy) > DRAG_PX) drag.moved = true;
    const next = clamp({ x: drag.x + dx, y: drag.y + dy });
    posRef.current = next;
    setPos(next);
  };

  const onPointerUp = () => {
    const drag = dragRef.current;
    dragRef.current = null;
    if (!drag) return;
    if (drag.moved) {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(posRef.current));
      return;
    }
    setOpen((current) => !current);
  };

  const onCreate = async (event: FormEvent) => {
    event.preventDefault();
    if (!runtimeId) return;
    setBusy(true);
    setError(null);
    try {
      const next = await api.ensureChatAgent(runtimeId);
      setChat(next);
      setRefreshKey((value) => value + 1);
    } catch (err) {
      setError(err instanceof Error ? err.message : "创建失败");
    } finally {
      setBusy(false);
    }
  };

  const onSend = async (event: FormEvent) => {
    event.preventDefault();
    const text = draft.trim();
    if (!text) return;
    setBusy(true);
    setError(null);
    try {
      const next = await api.sendChat(text);
      setChat(next);
      setDraft("");
      setRefreshKey((value) => value + 1);
    } catch (err) {
      setError(err instanceof Error ? err.message : "发送失败");
    } finally {
      setBusy(false);
    }
  };

  const origin = windowOrigin(pos);
  const offline = chat?.agent != null && chat.agent.runtimeStatus !== "online";
  const liveEvents = chat?.phase === "running" ? (chat.timeline ?? []) : [];
  const liveProcess = liveEvents.filter((event) => event.kind !== "text");
  const liveText = liveEvents
    .filter((event) => event.kind === "text")
    .map((event) => event.content)
    .join("\n")
    .trim();
  const showWaiting =
    chat != null && chat.phase !== "idle" && (chat.phase !== "running" || (liveProcess.length === 0 && !liveText));

  return (
    <>
      {open ? (
        <section
          className="qa-window"
          style={{ left: origin.x, top: origin.y }}
          aria-label={UI_COPY.qaTitle}
        >
          <header className="qa-window-bar">
            <div>
              <h2>{UI_COPY.qaTitle}</h2>
              <p>{UI_COPY.qaAgent}</p>
            </div>
            <button type="button" className="qa-close" aria-label={UI_COPY.qaClose} onClick={() => setOpen(false)}>
              <X size={16} />
            </button>
          </header>
          {error ? <Alert status="error" variant="outline" size="sm" title={error} showClose={false} /> : null}
          {offline ? (
            <Alert status="warning" variant="outline" size="sm" title={UI_COPY.qaOffline} showClose={false} />
          ) : null}
          {!chat ? (
            <p className="qa-empty">加载中…</p>
          ) : !chat.agent ? (
            <form className="qa-setup" onSubmit={onCreate}>
              <p>{UI_COPY.qaNeedAgent}</p>
              {runtimes.length === 0 ? (
                <Alert status="warning" variant="outline" size="sm" title={UI_COPY.qaNoRuntime} showClose={false} />
              ) : (
                <>
                  <select value={runtimeId} onChange={(event) => setRuntimeId(event.target.value)} required>
                    {runtimes.map((runtime) => (
                      <option key={runtime.id} value={runtime.id}>
                        {runtime.deviceName} · {runtime.name}
                      </option>
                    ))}
                  </select>
                  <BezelButton type="submit" disabled={busy || !runtimeId}>
                    {UI_COPY.qaCreate}
                  </BezelButton>
                </>
              )}
            </form>
          ) : (
            <>
              <div className="qa-log" ref={listRef}>
                {chat.messages.length === 0 ? <p className="qa-empty">{UI_COPY.qaEmpty}</p> : null}
                {chat.messages.map((message) =>
                  message.role === "assistant" ? (
                    <div key={message.id} className="qa-turn">
                      {message.timeline && message.timeline.length > 0 ? <ProcessFold events={message.timeline} /> : null}
                      <div className="qa-bubble is-assistant">{message.content}</div>
                    </div>
                  ) : (
                    <div key={message.id} className="qa-bubble is-user">
                      {message.content}
                    </div>
                  ),
                )}
                {chat.phase === "running" && (liveProcess.length > 0 || liveText) ? (
                  <div className="qa-turn">
                    {liveProcess.length > 0 ? <ProcessFold events={liveProcess} /> : null}
                    {liveText ? <div className="qa-bubble is-assistant">{liveText}</div> : null}
                  </div>
                ) : null}
                {showWaiting ? <p className="qa-thinking">{UI_COPY.qaThinking}</p> : null}
              </div>
              <form className="qa-composer" onSubmit={onSend}>
                <TextArea
                  value={draft}
                  disabled={busy || offline}
                  placeholder={UI_COPY.qaPlaceholder}
                  rows={3}
                  maxLength={8000}
                  onChange={(event) => setDraft(event.target.value)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
                      event.preventDefault();
                      event.currentTarget.form?.requestSubmit();
                    }
                  }}
                />
                <BezelButton type="submit" disabled={busy || offline || !draft.trim()}>
                  {UI_COPY.qaSend}
                </BezelButton>
              </form>
            </>
          )}
        </section>
      ) : null}
      <button
        type="button"
        className="qa-fab"
        style={{ left: pos.x, top: pos.y }}
        aria-label={UI_COPY.qaTitle}
        aria-expanded={open}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
      >
        <MessageCircle size={22} />
      </button>
    </>
  );
}
