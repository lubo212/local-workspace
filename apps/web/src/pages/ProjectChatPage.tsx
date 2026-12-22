import { useEffect, useState } from "react";
import { Link, useParams } from "react-router-dom";
import type { AgentMountRef, ProjectChatView } from "@goosefs/types";
import { api } from "../api/client";
import QaThread from "../components/qa/QaThread";
import { chatFilesError } from "../components/qa/chatAttachments";

export default function ProjectChatPage() {
  const { projectId = "" } = useParams();
  const [detail, setDetail] = useState<ProjectChatView | null>(null);
  const [text, setText] = useState("");
  const [files, setFiles] = useState<File[]>([]);
  const [skills, setSkills] = useState<AgentMountRef[] | null>(null);
  const [skill, setSkill] = useState<AgentMountRef | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const agentId = detail?.chat.agent?.id ?? "";

  useEffect(() => {
    setText("");
    setFiles([]);
    setSkill(null);
  }, [projectId]);

  useEffect(() => {
    if (!projectId) return;
    let stop = false;
    const load = async () => {
      try {
        const next = await api.projectChat(projectId);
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
  }, [projectId]);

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
    if (!projectId) {
      const message = "发送失败";
      setError(message);
      throw new Error(message);
    }
    if (!body.trim() && files.length === 0) {
      const message = "发送失败";
      setError(message);
      throw new Error(message);
    }
    const fileError = chatFilesError(files);
    if (fileError) {
      setError(fileError);
      throw new Error(fileError);
    }
    const sending = files;
    const chosen = skill?.id;
    setBusy(true);
    setError(null);
    try {
      setDetail(await api.sendProjectChat(projectId, body, chosen, sending));
      setText("");
      setFiles([]);
      setSkill(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : "发送失败");
      throw err;
    } finally {
      setBusy(false);
    }
  };

  const title = detail
    ? `${detail.projectName} · ${detail.agentName ?? "未选择智能体"}`
    : "项目聊天";

  return (
    <main className="chat-page" aria-label={title}>
      <header className="draft-chat-bar">
        <Link className="breadcrumb-link draft-chat-back" to={`/projects/${projectId}/board`}>返回看板</Link>
        <h1 title={title}>{title}</h1>
        {detail && detail.phase !== "idle" ? <span className="draft-card-flag">回复中</span> : null}
      </header>
      {error ? <p className="page-error" role="alert">{error}</p> : null}
      {detail?.lockMessage ? <p className="draft-lock-note">{detail.lockMessage}</p> : null}
      {detail ? (
        <QaThread
          chat={detail.chat}
          draft={text}
          files={files}
          skills={skills}
          skill={skill}
          onDraftChange={setText}
          onFilesChange={setFiles}
          onSkillChange={setSkill}
          onSend={send}
          busy={busy}
          unavailable={detail.inputLocked}
          voiceSurface="project"
        />
      ) : (
        <p className="chat-loading" role="status">加载聊天…</p>
      )}
    </main>
  );
}
