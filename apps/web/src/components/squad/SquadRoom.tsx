import { Fragment, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Link } from "react-router-dom";
import { UI_COPY, type AgentMountRef, type SquadRoomMessage } from "@goosefs/types";
import { Archive, Pause, Play, Settings, Users } from "lucide-react";
import ReactMarkdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import ProcessFold from "../qa/ProcessFold";
import { MessageFiles } from "../qa/ChatFiles";
import SquadComposer from "./SquadComposer";
import SquadRoster from "./SquadRoster";
import {
  authorRoleLabel,
  formatRoomTime,
  isSystemMessage,
  mentionNames,
  sameAuthor,
  splitMentions,
  type SquadRoomView,
} from "./squadRoomModel";

type Props = {
  room: SquadRoomView;
  draft: string;
  files: File[];
  skills: AgentMountRef[] | null;
  skill: AgentMountRef | null;
  composerError: string | null;
  pageError: string | null;
  machineError: string | null;
  busy: boolean;
  running: boolean;
  settingsOpen: boolean;
  settingsPanel: ReactNode;
  onDraftChange: (value: string) => void;
  onFilesChange: (files: File[]) => void;
  onSkillChange: (skill: AgentMountRef | null) => void;
  onSend: () => Promise<void>;
  onPause: () => void;
  onResume: () => void;
  onToggleSettings: () => void;
  onArchive: () => void;
};

function highlightText(text: string, names: string[], keyPrefix: string): ReactNode {
  const parts = splitMentions(text, names);
  return parts.map((part, index) =>
    part.type === "mention" ? (
      <span key={`${keyPrefix}-m-${index}`} className="squad-mention">
        {part.value}
      </span>
    ) : (
      <Fragment key={`${keyPrefix}-t-${index}`}>{part.value}</Fragment>
    ),
  );
}

function highlightChildren(children: ReactNode, names: string[], keyPrefix: string): ReactNode {
  if (typeof children === "string") return highlightText(children, names, keyPrefix);
  if (Array.isArray(children)) {
    return children.map((child, index) =>
      typeof child === "string" ? highlightText(child, names, `${keyPrefix}-${index}`) : child,
    );
  }
  return children;
}

function markdownComponents(names: string[]): Components {
  const wrap = (Tag: "p" | "li" | "td" | "th" | "h1" | "h2" | "h3" | "h4") => {
    function Wrapped({ children }: { children?: ReactNode }) {
      return <Tag>{highlightChildren(children, names, Tag)}</Tag>;
    }
    return Wrapped;
  };
  return {
    p: wrap("p"),
    li: wrap("li"),
    td: wrap("td"),
    th: wrap("th"),
    h1: wrap("h1"),
    h2: wrap("h2"),
    h3: wrap("h3"),
    h4: wrap("h4"),
  };
}

function MessageBody({ message, names }: { message: SquadRoomMessage; names: string[] }) {
  const extra = [...names, ...(message.mentions ?? []).map((item) => item.name)];
  const components = useMemo(() => markdownComponents(extra), [extra.join("|")]);
  const timeline = message.timeline ?? [];
  const running = Boolean(message.running);
  const waiting = running && !message.content.trim() && timeline.length === 0;
  return (
    <>
      {timeline.length ? <ProcessFold events={timeline} running={running} /> : null}
      <MessageFiles items={message.attachments} />
      {waiting ? (
        <p className="qa-thinking" role="status">正在思考</p>
      ) : message.content.trim() ? (
        <div className="squad-message-body">
          <ReactMarkdown remarkPlugins={[remarkGfm]} skipHtml components={components}>
            {message.content}
          </ReactMarkdown>
        </div>
      ) : running ? (
        <p className="qa-thinking" role="status">{UI_COPY.qaAwaitingOutput}</p>
      ) : null}
    </>
  );
}

export default function SquadRoom({
  room,
  draft,
  files,
  skills,
  skill,
  composerError,
  pageError,
  machineError,
  busy,
  running,
  settingsOpen,
  settingsPanel,
  onDraftChange,
  onFilesChange,
  onSkillChange,
  onSend,
  onPause,
  onResume,
  onToggleSettings,
  onArchive,
}: Props) {
  const [rosterOpen, setRosterOpen] = useState(false);
  const logRef = useRef<HTMLDivElement>(null);
  const stickRef = useRef(true);
  const countWrapRef = useRef<HTMLDivElement>(null);
  const popoverRef = useRef<HTMLDivElement>(null);
  const names = useMemo(() => mentionNames(room.roster), [room.roster]);
  const peopleCount = 1 + room.roster.members.length;
  const title = room.squadName;

  useEffect(() => {
    const node = logRef.current;
    if (!node || !stickRef.current) return;
    node.scrollTop = node.scrollHeight;
  }, [room.messages, room.phase]);

  useEffect(() => {
    if (!rosterOpen) return;
    const onPointerDown = (event: PointerEvent) => {
      const wrap = countWrapRef.current;
      if (wrap && event.target instanceof Node && wrap.contains(event.target)) return;
      setRosterOpen(false);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") setRosterOpen(false);
    };
    document.addEventListener("pointerdown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [rosterOpen]);

  useLayoutEffect(() => {
    if (!rosterOpen) return;
    const clamp = () => {
      const popover = popoverRef.current;
      if (!popover) return;
      popover.style.left = "0px";
      popover.style.right = "auto";
      const rect = popover.getBoundingClientRect();
      const pad = 8;
      let shift = 0;
      if (rect.right > window.innerWidth - pad) shift = window.innerWidth - pad - rect.right;
      if (rect.left + shift < pad) shift = pad - rect.left;
      if (shift !== 0) popover.style.left = `${shift}px`;
    };
    clamp();
    window.addEventListener("resize", clamp);
    return () => window.removeEventListener("resize", clamp);
  }, [rosterOpen, room.roster]);

  return (
    <>
      <header className="squad-room-bar">
        <Link className="breadcrumb-link squad-room-back" to="/squads">
          返回小队
        </Link>
        <h1 title={title}>{title}</h1>
        <div className="squad-room-count-wrap" ref={countWrapRef}>
          <button
            type="button"
            className="squad-room-count"
            onClick={() => setRosterOpen((open) => !open)}
            aria-expanded={rosterOpen}
            aria-haspopup="dialog"
            aria-controls={rosterOpen ? "squad-roster-popover" : undefined}
          >
            <Users size={14} aria-hidden />
            {peopleCount} 人
          </button>
          {rosterOpen ? (
            <div
              id="squad-roster-popover"
              ref={popoverRef}
              className="squad-roster-popover"
              role="dialog"
              aria-label="名册"
            >
              <SquadRoster roster={room.roster} compact />
            </div>
          ) : null}
        </div>
        {room.phase !== "idle" ? <span className="draft-card-flag">回复中</span> : null}
        {room.paused ? <span className="draft-card-flag">{UI_COPY.squadPaused}</span> : null}
        {room.paused ? (
          <button type="button" className="btn-ghost" disabled={busy} onClick={onResume}>
            <Play size={14} aria-hidden />
            {UI_COPY.resume}
          </button>
        ) : running ? (
          <button type="button" className="btn-ghost" disabled={busy} onClick={onPause}>
            <Pause size={14} aria-hidden />
            {UI_COPY.pause}
          </button>
        ) : null}
        <button type="button" className="btn-ghost" disabled={busy} onClick={onToggleSettings} aria-pressed={settingsOpen}>
          <Settings size={14} aria-hidden />
          小队设置
        </button>
        <button type="button" className="btn-ghost" disabled={busy} onClick={onArchive}>
          <Archive size={14} aria-hidden />
          归档
        </button>
      </header>
      {pageError ? (
        <p className="page-error squad-page-error" role="alert">
          {pageError}
        </p>
      ) : null}
      {room.paused ? (
        <p className="draft-lock-note" role="status">
          {UI_COPY.squadPausedHint}
        </p>
      ) : null}
      {room.lockMessage ? <p className="draft-lock-note">{room.lockMessage}</p> : null}
      {machineError ? (
        <p className="page-error squad-page-error" role="alert">
          {machineError}
        </p>
      ) : null}
      {settingsPanel}
      <div className="squad-room-body">
        <section className="squad-room-main" aria-label="房间消息">
          <div
            className="squad-room-log"
            ref={logRef}
            onScroll={(event) => {
              const node = event.currentTarget;
              stickRef.current = node.scrollHeight - node.scrollTop - node.clientHeight < 48;
            }}
          >
            {room.messages.length === 0 ? (
              <p className="squad-room-empty">还没有消息。直接发送会交给 PM，也可以 @ 房间里的成员。</p>
            ) : (
              <ol className="squad-message-list">
                {room.messages.map((message, index) => {
                  const prev = index > 0 ? room.messages[index - 1] : null;
                  if (isSystemMessage(message)) {
                    return (
                      <li key={message.id} className="squad-system-event">
                        {message.content}
                      </li>
                    );
                  }
                  const compact = Boolean(prev && !isSystemMessage(prev) && sameAuthor(prev, message));
                  const peer = message.authorRole === "member";
                  const className = [
                    "squad-room-message",
                    compact ? "is-compact" : "",
                    peer ? "is-peer" : "",
                  ]
                    .filter(Boolean)
                    .join(" ");
                  return (
                    <li key={message.id} className={className}>
                      {compact ? null : (
                        <div className="squad-message-head">
                          <span className="squad-message-author">{message.authorName}</span>
                          <span className="squad-message-role">{authorRoleLabel(message.authorRole)}</span>
                          <time dateTime={message.createdAt}>{formatRoomTime(message.createdAt)}</time>
                        </div>
                      )}
                      <div className="squad-message-bubble">
                        <MessageBody message={message} names={names} />
                      </div>
                    </li>
                  );
                })}
              </ol>
            )}
          </div>
          <SquadComposer
            room={room}
            draft={draft}
            files={files}
            skills={skills}
            skill={skill}
            error={composerError}
            busy={busy}
            unavailable={room.inputLocked}
            onDraftChange={onDraftChange}
            onFilesChange={onFilesChange}
            onSkillChange={onSkillChange}
            onSend={onSend}
          />
        </section>
      </div>
    </>
  );
}
