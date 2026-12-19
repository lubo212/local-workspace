import { useEffect, useState } from "react";
import { Link, useNavigate, useParams } from "react-router-dom";
import type { AgentMountRef, RuntimeDto, SquadChatView, SquadDto } from "@goosefs/types";
import { api } from "../api/client";
import QaThread from "../components/qa/QaThread";

export function SquadPage() {
  const { squadId = "" } = useParams();
  const navigate = useNavigate();
  const [detail, setDetail] = useState<SquadChatView | null>(null);
  const [squad, setSquad] = useState<SquadDto | null>(null);
  const [runtimes, setRuntimes] = useState<RuntimeDto[]>([]);
  const [text, setText] = useState("");
  const [skills, setSkills] = useState<AgentMountRef[] | null>(null);
  const [skill, setSkill] = useState<AgentMountRef | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [daemonId, setDaemonId] = useState("");
  const agentId = detail?.chat.agent?.id ?? "";

  const loadSide = async (id: string) => {
    const [nextSquad, nextRuntimes] = await Promise.all([api.squad(id), api.runtimes()]);
    setSquad(nextSquad);
    setRuntimes(nextRuntimes);
    setDaemonId(nextSquad.daemonId);
  };

  useEffect(() => {
    if (!squadId) return;
    let stop = false;
    const load = async () => {
      try {
        const next = await api.squadChat(squadId);
        if (!stop) {
          setDetail(next);
          setError(null);
        }
        await loadSide(squadId);
      } catch (err) {
        if (!stop) setError(err instanceof Error ? err.message : "聊天加载失败");
      }
    };
    void load();
    const timer = window.setInterval(() => void load(), 1200);
    return () => {
      stop = true;
      window.clearInterval(timer);
    };
  }, [squadId]);

  useEffect(() => {
    if (!agentId) {
      setSkills([]);
      setSkill(null);
      return;
    }
    let cancelled = false;
    setSkills(null);
    api.agentMounts(agentId).then((mounts) => {
      if (cancelled) return;
      setSkills(mounts.skills);
      setSkill((current) => current && mounts.skills.some((item) => item.id === current.id) ? current : null);
    }).catch(() => {
      if (!cancelled) setSkills([]);
    });
    return () => {
      cancelled = true;
    };
  }, [agentId]);

  const send = async (body: string) => {
    if (!squadId) return;
    setBusy(true);
    setError(null);
    try {
      setDetail(await api.sendSquadChat(squadId, body));
      setText("");
      setSkill(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : "发送失败");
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

  const title = detail ? `${detail.squadName} · ${detail.agentName}` : "小队";
  const machines = Array.from(
    new Map(runtimes.map((runtime) => [runtime.daemonId, runtime])).values(),
  );

  return (
    <main className="chat-page squad-page" aria-label={title}>
      <header className="draft-chat-bar">
        <Link className="breadcrumb-link draft-chat-back" to="/squads">返回小队</Link>
        <h1 title={title}>{title}</h1>
        {detail && detail.phase !== "idle" ? <span className="draft-card-flag">回复中</span> : null}
        {detail ? (
          <>
            <button type="button" className="btn-ghost" disabled={busy} onClick={() => setSettingsOpen((open) => !open)}>
              小队设置
            </button>
            <button type="button" className="btn-ghost" disabled={busy} onClick={() => void archive()}>
              归档
            </button>
          </>
        ) : null}
      </header>
      {error ? <p className="page-error" role="alert">{error}</p> : null}
      {detail?.lockMessage ? <p className="draft-lock-note">{detail.lockMessage}</p> : null}
      {squad?.machineError ? <p className="page-error" role="alert">{squad.machineError}</p> : null}
      {settingsOpen && squad ? (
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
      ) : null}
      {detail ? (
        <QaThread
          chat={detail.chat}
          draft={text}
          files={[]}
          skills={skills}
          skill={skill}
          onDraftChange={setText}
          onFilesChange={() => undefined}
          onSkillChange={setSkill}
          onSend={send}
          busy={busy}
          unavailable={detail.inputLocked}
        />
      ) : (
        <p className="chat-loading" role="status">加载聊天…</p>
      )}
    </main>
  );
}
