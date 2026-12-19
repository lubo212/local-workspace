import { useEffect, useState } from "react";
import { Link, useNavigate, useParams } from "react-router-dom";
import type { AgentMountRef, SquadChatView } from "@goosefs/types";
import { api } from "../api/client";
import QaThread from "../components/qa/QaThread";

export function SquadPage() {
  const { squadId = "" } = useParams();
  const navigate = useNavigate();
  const [detail, setDetail] = useState<SquadChatView | null>(null);
  const [text, setText] = useState("");
  const [skills, setSkills] = useState<AgentMountRef[] | null>(null);
  const [skill, setSkill] = useState<AgentMountRef | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const agentId = detail?.chat.agent?.id ?? "";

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

  const title = detail ? `${detail.squadName} · ${detail.agentName}` : "小队";

  return (
    <main className="chat-page" aria-label={title}>
      <header className="draft-chat-bar">
        <Link className="breadcrumb-link draft-chat-back" to="/squads">返回小队</Link>
        <h1 title={title}>{title}</h1>
        {detail && detail.phase !== "idle" ? <span className="draft-card-flag">回复中</span> : null}
        {detail ? (
          <button type="button" className="btn-ghost" disabled={busy} onClick={() => void archive()}>
            归档
          </button>
        ) : null}
      </header>
      {error ? <p className="page-error" role="alert">{error}</p> : null}
      {detail?.lockMessage ? <p className="draft-lock-note">{detail.lockMessage}</p> : null}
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
          unavailable={busy || detail.inputLocked}
        />
      ) : (
        <p className="chat-loading" role="status">加载聊天…</p>
      )}
    </main>
  );
}
