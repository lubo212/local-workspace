import { useEffect, useMemo, useRef, useState } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { type AgentMountRef, type RuntimeDto, type SquadChatView, type SquadDto } from "@goosefs/types";
import { ApiError, api } from "../api/client";
import SquadRoom from "../components/squad/SquadRoom";
import {
  normalizeSquadChat,
  skillAgentIdForDraft,
  validateSquadDraft,
} from "../components/squad/squadRoomModel";
import { useAuth } from "../hooks/useAuth";
import { chatFilesError } from "../components/qa/chatAttachments";

export function SquadPage() {
  const { squadId = "" } = useParams();
  const navigate = useNavigate();
  const { user } = useAuth();
  const [detail, setDetail] = useState<SquadChatView | null>(null);
  const [squad, setSquad] = useState<SquadDto | null>(null);
  const [runtimes, setRuntimes] = useState<RuntimeDto[]>([]);
  const [text, setText] = useState("");
  const [files, setFiles] = useState<File[]>([]);
  const [skills, setSkills] = useState<AgentMountRef[] | null>(null);
  const [skill, setSkill] = useState<AgentMountRef | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [connectionError, setConnectionError] = useState<string | null>(null);
  const [composerError, setComposerError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [daemonId, setDaemonId] = useState("");
  const stream = useRef<AbortController | null>(null);

  const room = useMemo(
    () => (detail ? normalizeSquadChat(detail, squad, user?.account || "我") : null),
    [detail, squad, user?.account],
  );
  const skillAgentId = room ? skillAgentIdForDraft(text, room) : "";

  const loadSide = async (id: string) => {
    const [nextSquad, nextRuntimes] = await Promise.all([api.squad(id), api.runtimes()]);
    setSquad(nextSquad);
    setRuntimes(nextRuntimes);
    setDaemonId(nextSquad.daemonId);
  };

  useEffect(() => {
    setText("");
    setFiles([]);
    setSkill(null);
    setComposerError(null);
  }, [squadId]);

  useEffect(() => {
    if (!squadId) return;
    let stop = false;
    void loadSide(squadId).catch((err) => {
      if (!stop) setError(err instanceof Error ? err.message : "聊天加载失败");
    });
    return () => {
      stop = true;
    };
  }, [squadId]);

  useEffect(() => {
    if (!squadId || busy) return;
    const controller = new AbortController();
    stream.current = controller;
    let timer: number | undefined;
    const connect = async () => {
      try {
        await api.streamSquadChat(squadId, controller.signal, (next) => {
          if (controller.signal.aborted) return;
          setDetail(next);
          setConnectionError(null);
          setError((current) => (current === "聊天加载失败" ? null : current));
        });
      } catch (err) {
        if (controller.signal.aborted) return;
        if (err instanceof ApiError && err.status === 401) {
          setConnectionError("登录已失效，请刷新页面重新登录");
          return;
        }
      }
      if (controller.signal.aborted) return;
      setConnectionError("房间更新已断开，正在重连…");
      timer = window.setTimeout(() => void connect(), 1500);
    };
    void connect();
    return () => {
      controller.abort();
      window.clearTimeout(timer);
    };
  }, [squadId, busy]);

  useEffect(() => {
    if (!skillAgentId) {
      setSkills([]);
      setSkill(null);
      return;
    }
    let cancelled = false;
    setSkills(null);
    api.agentMounts(skillAgentId).then((mounts) => {
      if (cancelled) return;
      setSkills(mounts.skills);
      setSkill((current) => current && mounts.skills.some((item) => item.id === current.id) ? current : null);
    }).catch(() => {
      if (!cancelled) setSkills([]);
    });
    return () => {
      cancelled = true;
    };
  }, [skillAgentId]);

  const send = async () => {
    if (!squadId || !room) {
      const message = "发送失败";
      setComposerError(message);
      throw new Error(message);
    }
    const invalid = validateSquadDraft(text, room.roster, files.length > 0);
    if (invalid) {
      setComposerError(invalid);
      throw new Error(invalid);
    }
    const fileError = chatFilesError(files);
    if (fileError) {
      setComposerError(fileError);
      throw new Error(fileError);
    }
    const body = text.trim();
    const sending = files;
    const chosen = skill?.id;
    setBusy(true);
    setComposerError(null);
    setError(null);
    try {
      setDetail(await api.sendSquadChat(squadId, body, chosen, sending));
      setText("");
      setFiles([]);
      setSkill(null);
    } catch (err) {
      setComposerError(err instanceof Error ? err.message : "发送失败");
      throw err;
    } finally {
      setBusy(false);
    }
  };

  const archive = async () => {
    if (!detail) return;
    if (!window.confirm(`归档「${detail.squadName}」？归档后不能再对话。`)) return;
    setBusy(true);
    try {
      await api.patchSquad(detail.squadId, { archived: true });
      navigate("/squads");
    } catch (err) {
      setError(err instanceof Error ? err.message : "归档失败");
    } finally {
      setBusy(false);
    }
  };

  const running = Boolean(squad?.openRun || (detail && detail.phase !== "idle"));

  const pauseOrResume = async (next: "pause" | "resume") => {
    if (!squadId) return;
    setBusy(true);
    setError(null);
    try {
      if (next === "pause") await api.pauseSquad(squadId);
      else await api.resumeSquad(squadId);
      await loadSide(squadId);
      setDetail(await api.squadChat(squadId));
    } catch (err) {
      setError(
        err instanceof Error
          ? err.message
          : next === "pause"
            ? "暂停失败"
            : "继续失败",
      );
    } finally {
      setBusy(false);
    }
  };

  const saveSettings = async () => {
    if (!squadId) return;
    setBusy(true);
    setError(null);
    try {
      await api.patchSquad(squadId, {
        daemonId: daemonId || undefined,
      });
      await loadSide(squadId);
      setSettingsOpen(false);
    } catch (err) {
      setError(err instanceof Error ? err.message : "保存失败");
    } finally {
      setBusy(false);
    }
  };

  const title = room?.squadName || "小队";
  const machines = Array.from(
    new Map(runtimes.map((runtime) => [runtime.daemonId, runtime])).values(),
  );

  const settingsPanel = settingsOpen && squad ? (
    <form
      className="project-info-editor squad-settings"
      onSubmit={(event) => {
        event.preventDefault();
        void saveSettings();
      }}
    >
      <label className="work-item-context-field">
        执行机
        <select value={daemonId} disabled={busy} onChange={(event) => setDaemonId(event.target.value)}>
          <option value="">未绑定</option>
          {machines.map((runtime) => (
            <option key={runtime.daemonId} value={runtime.daemonId}>
              {runtime.deviceName}（{runtime.status === "online" ? "在线" : "离线"}）
            </option>
          ))}
        </select>
      </label>
      <p className="page-lead">第一版不迁移执行机。改执行机不会搬走已经落在原机上的本队目录。</p>
      <div className="theme-editor-actions">
        <button type="submit" className="btn-primary" disabled={busy}>确定</button>
        <button type="button" className="btn-ghost" disabled={busy} onClick={() => setSettingsOpen(false)}>取消</button>
      </div>
    </form>
  ) : null;

  return (
    <main className="chat-page squad-page" aria-label={title}>
      {connectionError ? <p className="page-error" role="alert">{connectionError}</p> : null}
      {room ? (
        <SquadRoom
          room={room}
          draft={text}
          files={files}
          skills={skills}
          skill={skill}
          composerError={composerError}
          pageError={error}
          machineError={squad?.machineError || null}
          busy={busy}
          running={running}
          settingsOpen={settingsOpen}
          settingsPanel={settingsPanel}
          onDraftChange={(value) => {
            setText(value);
            if (composerError) setComposerError(null);
          }}
          onFilesChange={setFiles}
          onSkillChange={setSkill}
          onSend={send}
          onPause={() => void pauseOrResume("pause")}
          onResume={() => void pauseOrResume("resume")}
          onToggleSettings={() => setSettingsOpen((open) => !open)}
          onArchive={() => void archive()}
        />
      ) : (
        <>
          {error ? <p className="page-error" role="alert">{error}</p> : null}
          <p className="chat-loading" role="status">加载聊天…</p>
        </>
      )}
    </main>
  );
}
