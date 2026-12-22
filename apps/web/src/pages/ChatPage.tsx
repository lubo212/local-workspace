import { useEffect, useRef, useState, type FormEvent } from "react";
import { Alert, BezelButton } from "@shadeui/ui";
import { UI_COPY, type AgentMountRef, type ChatView, type RuntimeDto } from "@goosefs/types";
import { ApiError, api } from "../api/client";
import QaThread from "../components/qa/QaThread";
import { chatFilesError } from "../components/qa/chatAttachments";

export default function ChatPage() {
  const [chat, setChat] = useState<ChatView | null>(null);
  const [runtimes, setRuntimes] = useState<RuntimeDto[] | null>(null);
  const [runtimeId, setRuntimeId] = useState("");
  const [draft, setDraft] = useState("");
  const [files, setFiles] = useState<File[]>([]);
  const [skills, setSkills] = useState<AgentMountRef[] | null>(null);
  const [skill, setSkill] = useState<AgentMountRef | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [connectionError, setConnectionError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const requestInFlight = useRef(false);
  const stream = useRef<AbortController | null>(null);
  const needsAgent = chat?.agent === null;

  useEffect(() => {
    if (busy) return;
    const controller = new AbortController();
    stream.current = controller;
    let timer: number | undefined;
    const connect = async () => {
      try {
        await api.streamChat(controller.signal, (next) => {
          if (controller.signal.aborted) return;
          setChat(next);
          setConnectionError(null);
        });
      } catch (err) {
        if (controller.signal.aborted) return;
        if (err instanceof ApiError && err.status === 401) {
          setConnectionError("登录已失效，请刷新页面重新登录");
          return;
        }
      }
      if (controller.signal.aborted) return;
      setConnectionError("聊天更新已断开，正在重连…");
      timer = window.setTimeout(() => void connect(), 1500);
    };
    void connect();
    return () => {
      controller.abort();
      window.clearTimeout(timer);
    };
  }, [busy]);

  useEffect(() => {
    if (!needsAgent) return;
    let cancelled = false;
    let timer: number | undefined;
    const load = async () => {
      try {
        const rows = await api.runtimes();
        if (cancelled) return;
        const online = rows.filter((runtime) => runtime.status === "online");
        setRuntimes(online);
        setRuntimeId((current) =>
          online.some((runtime) => runtime.id === current) ? current : (online[0]?.id ?? ""),
        );
      } catch (err) {
        if (!cancelled) setError(err instanceof Error ? err.message : "运行时加载失败");
      } finally {
        if (!cancelled) timer = window.setTimeout(() => void load(), 15000);
      }
    };
    void load();
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [needsAgent]);

  const agentId = chat?.agent?.id;
  useEffect(() => {
    if (!agentId) {
      setSkills([]);
      setSkill(null);
      return;
    }
    let cancelled = false;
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

  const submit = async (request: () => Promise<ChatView>, success?: () => void) => {
    if (requestInFlight.current || connectionError) {
      const message = connectionError || "提交失败";
      setError(message);
      throw new Error(message);
    }
    requestInFlight.current = true;
    // Discard any older snapshots still buffered in the current connection.
    stream.current?.abort();
    setBusy(true);
    setError(null);
    try {
      setChat(await request());
      success?.();
    } catch (err) {
      setError(err instanceof Error ? err.message : "提交失败");
      throw err;
    } finally {
      requestInFlight.current = false;
      setBusy(false);
    }
  };
  const onCreate = (event: FormEvent) => {
    event.preventDefault();
    if (needsAgent && runtimeId) void submit(() => api.ensureChatAgent(runtimeId)).catch(() => undefined);
  };
  const onSend = async (text: string) => {
    if (chat?.agent?.runtimeStatus !== "online") {
      throw new Error(UI_COPY.qaOffline);
    }
    if (!text && files.length === 0) {
      throw new Error("发送失败");
    }
    const fileError = chatFilesError(files);
    if (fileError) {
      setError(fileError);
      throw new Error(fileError);
    }
    const sending = files;
    const chosen = skill?.id;
    await submit(() => api.sendChat(text, sending, chosen), () => {
      setDraft("");
      setFiles([]);
      setSkill(null);
    });
  };

  const offline = chat?.agent?.runtimeStatus === "offline";

  return (
    <main className="chat-page" aria-label={UI_COPY.qaTitle}>
      <div className="chat-notice">
        {connectionError ? <Alert status="warning" variant="outline" size="sm" title={connectionError} showClose={false} /> : null}
        {error ? <Alert status="error" variant="outline" size="sm" title={error} showClose={false} /> : null}
        {offline ? <Alert status="warning" variant="outline" size="sm" title={UI_COPY.qaOffline} showClose={false} /> : null}
      </div>
      {!chat && !connectionError ? <p className="chat-loading" role="status">加载聊天…</p> : null}
      {needsAgent ? (
        <form className="qa-setup" onSubmit={onCreate}>
          <p>{UI_COPY.qaNeedAgent}</p>
          {runtimes === null ? <p role="status">加载运行时…</p> : runtimes.length === 0 ? (
            <Alert status="warning" variant="outline" size="sm" title={UI_COPY.qaNoRuntime} showClose={false} />
          ) : (
            <>
              <select aria-label="运行时" value={runtimeId} onChange={(event) => setRuntimeId(event.target.value)} required>
                {runtimes.map((runtime) => (
                  <option key={runtime.id} value={runtime.id}>{runtime.deviceName} · {runtime.name}</option>
                ))}
              </select>
              <BezelButton type="submit" label={UI_COPY.qaCreate} disabled={busy || !runtimeId || !!connectionError} />
            </>
          )}
        </form>
      ) : null}
      {chat && (chat.agent || chat.messages.length > 0) ? (
        <QaThread
          chat={chat}
          draft={draft}
          files={files}
          skills={skills}
          skill={skill}
          onDraftChange={setDraft}
          onFilesChange={setFiles}
          onSkillChange={setSkill}
          onSend={onSend}
          busy={busy}
          unavailable={!chat.agent || offline || !!connectionError}
          voiceSurface="chat"
        />
      ) : null}
    </main>
  );
}
