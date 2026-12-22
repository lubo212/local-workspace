import { useMemo, useRef, useState, type ClipboardEvent, type FormEvent, type KeyboardEvent } from "react";
import { BezelButton } from "@shadeui/ui";
import { ArrowUp, Paperclip } from "lucide-react";
import { UI_COPY, type AgentMountRef } from "@goosefs/types";
import TextareaAutosize from "react-textarea-autosize";
import VoiceMicButton from "../../voice/VoiceMicButton";
import VoiceRecording from "../../voice/VoiceRecording";
import { useVoiceDictation } from "../../voice/useVoiceDictation";
import { PendingChatFiles } from "../qa/ChatFiles";
import {
  CHAT_ATTACHMENT_ACCEPT,
  MAX_CHAT_FILES,
  clipboardImageFiles,
  mergePendingFiles,
} from "../qa/chatAttachments";
import {
  mentionCandidates,
  mentionQuery,
  slashQuery,
  type MentionCandidate,
  type SquadRoomView,
} from "./squadRoomModel";

type Props = {
  room: SquadRoomView;
  draft: string;
  files: File[];
  skills: AgentMountRef[] | null;
  skill: AgentMountRef | null;
  error: string | null;
  busy: boolean;
  unavailable: boolean;
  onDraftChange: (value: string) => void;
  onFilesChange: (files: File[]) => void;
  onSkillChange: (skill: AgentMountRef | null) => void;
  onSend: () => Promise<void>;
};

export default function SquadComposer({
  room,
  draft,
  files,
  skills,
  skill,
  error,
  busy,
  unavailable,
  onDraftChange,
  onFilesChange,
  onSkillChange,
  onSend,
}: Props) {
  const blocked = unavailable;
  const sendingLocked = busy || unavailable;
  const mention = mentionQuery(draft);
  const slash = slashQuery(draft);
  const [mentionDismissed, setMentionDismissed] = useState(false);
  const [skillDismissed, setSkillDismissed] = useState(false);
  const [active, setActive] = useState(0);
  const [attachError, setAttachError] = useState<string | null>(null);

  const inputRef = useRef<HTMLTextAreaElement>(null);
  const fileRef = useRef<HTMLInputElement>(null);
  const voice = useVoiceDictation({
    surface: "squad",
    draft,
    onDraftChange,
    disabled: unavailable,
    inputRef,
  });
  const mentionOpen = mention !== null && !mentionDismissed && !blocked && !voice.active;
  const skillOpen = slash !== null && mention === null && !skillDismissed && !blocked && !voice.active;

  const mentionMatches = useMemo(() => {
    if (!mentionOpen) return [];
    const query = mention ?? "";
    return mentionCandidates(room.roster).filter((item) => {
      if (!query) return true;
      return item.name.includes(query) || (item.kind === "pm" && "PM".includes(query.toUpperCase()));
    });
  }, [mentionOpen, mention, room.roster]);

  const skillMatches = useMemo(() => {
    if (!skillOpen || !skills) return [];
    return skills.filter((item) => !slash || item.name.includes(slash));
  }, [skillOpen, skills, slash]);

  const menuLength = mentionOpen ? mentionMatches.length : skillOpen ? skillMatches.length : 0;
  const activeIndex = menuLength ? active % menuLength : 0;
  const running = room.phase !== "idle";
  const canSend = !sendingLocked && (Boolean(draft.trim()) || files.length > 0);

  const chooseMention = (item: MentionCandidate) => {
    const query = mention ?? "";
    const token = `@${query}`;
    const index = draft.lastIndexOf(token);
    const next = index >= 0 ? `${draft.slice(0, index)}@${item.insertName} ` : `${draft}@${item.insertName} `;
    onDraftChange(next);
    setMentionDismissed(false);
    setActive(0);
  };

  const chooseSkill = (next: AgentMountRef) => {
    const token = slash === null ? "" : `/${slash}`;
    const rest = token && draft.startsWith(token) ? draft.slice(token.length).replace(/^\s+/, "") : draft;
    onDraftChange(rest);
    onSkillChange(next);
    setSkillDismissed(false);
    setActive(0);
  };

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (mentionOpen) {
      const chosen = mentionMatches[activeIndex];
      if (chosen) {
        chooseMention(chosen);
        return;
      }
    }
    if (skillOpen) {
      const chosen = skillMatches[activeIndex];
      if (chosen) {
        chooseSkill(chosen);
        return;
      }
    }
    if (canSend) void sendDraft();
  };

  const sendDraft = async () => {
    const draftAtSend = draft;
    try {
      await onSend();
      await voice.afterSuccessfulSend(draftAtSend, draftAtSend.trim());
    } catch {
      /* 页面已经写出失败原因 */
    }
  };

  const addIncoming = (incoming: File[]) => {
    if (sendingLocked || unavailable || voice.active) return;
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
    if (sendingLocked || unavailable || voice.active) return;
    const images = clipboardImageFiles(event.clipboardData);
    if (images.length === 0) return;
    const text = event.clipboardData.getData("text/plain");
    if (!text) event.preventDefault();
    addIncoming(images);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (voice.active && event.key === "Escape") {
      event.preventDefault();
      voice.cancel();
      return;
    }
    const menuOpen = mentionOpen || skillOpen;
    if (menuOpen && event.key === "Escape") {
      event.preventDefault();
      if (mentionOpen) setMentionDismissed(true);
      else setSkillDismissed(true);
      return;
    }
    if (menuOpen && event.key === "ArrowDown") {
      event.preventDefault();
      if (menuLength) setActive((index) => (index + 1) % menuLength);
      return;
    }
    if (menuOpen && event.key === "ArrowUp") {
      event.preventDefault();
      if (menuLength) setActive((index) => (index - 1 + menuLength) % menuLength);
      return;
    }
    if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing && event.nativeEvent.keyCode !== 229) {
      event.preventDefault();
      event.currentTarget.form?.requestSubmit();
    }
  };

  return (
    <div className="squad-composer-wrap">
      {error ? (
        <p className="squad-composer-error" role="alert">
          {error}
        </p>
      ) : null}
      {attachError ? (
        <p className="qa-attach-error" role="alert">
          {attachError}
        </p>
      ) : null}
      {voice.error ? (
        <p className="qa-voice-error" role="alert">
          {voice.error}
        </p>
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
      {mentionOpen ? (
        <div id="squad-mention-menu" className="squad-suggest-menu" role="listbox" aria-label="选择要点名的人">
          {mentionMatches.length === 0 ? (
            <p className="squad-suggest-empty">没有匹配的 PM 或成员</p>
          ) : (
            mentionMatches.map((item, index) => (
              <button
                key={`${item.kind}-${item.id || item.name}`}
                type="button"
                role="option"
                aria-selected={index === activeIndex}
                className={index === activeIndex ? "squad-suggest-option is-active" : "squad-suggest-option"}
                onMouseEnter={() => setActive(index)}
                onClick={() => chooseMention(item)}
              >
                <span>@{item.name}</span>
                <span className="squad-suggest-role">{item.roleLabel}</span>
              </button>
            ))
          )}
        </div>
      ) : null}
      {skillOpen ? (
        <div id="squad-skill-menu" className="squad-suggest-menu" role="listbox" aria-label="选择 Skill">
          {skills === null ? (
            <p className="squad-suggest-empty">加载 Skill…</p>
          ) : skills.length === 0 ? (
            <p className="squad-suggest-empty">这个智能体还没有挂载 Skill</p>
          ) : skillMatches.length === 0 ? (
            <p className="squad-suggest-empty">没有匹配的 Skill</p>
          ) : (
            skillMatches.map((item, index) => (
              <button
                key={item.id}
                type="button"
                role="option"
                aria-selected={index === activeIndex}
                className={index === activeIndex ? "squad-suggest-option is-active" : "squad-suggest-option"}
                onMouseEnter={() => setActive(index)}
                onClick={() => chooseSkill(item)}
              >
                {item.name}
              </button>
            ))
          )}
        </div>
      ) : null}
      {voice.active ? (
        <VoiceRecording
          analyser={voice.analyser}
          recognizing={voice.recognizing}
          onCancel={voice.cancel}
          onConfirm={() => void voice.confirm()}
        />
      ) : (
      <form className="squad-composer" onSubmit={submit}>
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
          disabled={sendingLocked || files.length >= MAX_CHAT_FILES}
          onClick={() => fileRef.current?.click()}
        >
          <Paperclip size={16} />
        </button>
        <VoiceMicButton disabled={unavailable} onClick={() => void voice.start()} />
        <TextareaAutosize
          ref={inputRef}
          className="squad-composer-input"
          value={draft}
          readOnly={busy}
          disabled={unavailable}
          placeholder="输入消息，可用 @ 点名，/ 选择技能"
          aria-label="输入消息"
          aria-describedby={running ? "squad-send-status" : undefined}
          aria-expanded={mentionOpen || skillOpen}
          aria-controls={mentionOpen ? "squad-mention-menu" : skillOpen ? "squad-skill-menu" : undefined}
          minRows={1}
          maxRows={6}
          maxLength={8000}
          enterKeyHint="send"
          onPaste={onPaste}
          onChange={(event) => {
            const next = event.target.value;
            if (mentionQuery(next) !== mention) setMentionDismissed(false);
            if (slashQuery(next) !== slash) setSkillDismissed(false);
            setActive(0);
            onDraftChange(next);
          }}
          onKeyDown={onKeyDown}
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
      {running || room.queuedCount > 0 ? (
        <p id="squad-send-status" className="squad-send-status" role="status">
          {room.queuedCount > 0 ? `前面还有 ${room.queuedCount} 条未执行，${UI_COPY.qaBusy}` : UI_COPY.qaBusy}
        </p>
      ) : null}
    </div>
  );
}
