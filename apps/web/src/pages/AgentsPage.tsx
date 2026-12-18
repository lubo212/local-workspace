import { useEffect, useState } from "react";
import { Bot, ChevronDown, Trash2, X } from "lucide-react";
import {
  Alert,
  BezelButton,
  DefaultInput,
  LinkButton,
  StatusBadge,
  TextArea,
} from "@shadeui/ui";
import { UI_COPY, type AgentDto, type RuntimeDto } from "@goosefs/types";
import { api } from "../api/client";
import { MainHeader } from "../layout/MainHeader";

const QA_AGENT_NAME = "聊天框";

type Draft = {
  mode: "create" | "edit";
  agentId: string | null;
  savedName: string;
  name: string;
  description: string;
  runtimeId: string;
  acpSessionId: string | null;
  acpConnectionCount: number;
};

function acpLine(count: number | undefined, sessionId: string | null | undefined): string {
  const live = count ?? 0;
  if (live <= 0) return "ACP 未连接";
  const session = sessionId?.trim();
  if (!session) return `ACP ${live} 路`;
  const short = session.length > 14 ? `${session.slice(0, 8)}…${session.slice(-4)}` : session;
  return `ACP ${live} 路 · ${short}`;
}

function formatSeen(value: string): string {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  return date.toLocaleString("zh-CN", {
    month: "numeric",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

function preferredRuntimeId(runtimes: RuntimeDto[]): string {
  return (
    runtimes.find((runtime) => runtime.status === "online")?.id ??
    runtimes[0]?.id ??
    ""
  );
}

export function AgentsPage() {
  const [runtimes, setRuntimes] = useState<RuntimeDto[]>([]);
  const [agents, setAgents] = useState<AgentDto[]>([]);
  const [loading, setLoading] = useState(true);
  const [pageError, setPageError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [drawerError, setDrawerError] = useState<string | null>(null);
  const [archivedOpen, setArchivedOpen] = useState(false);
  const origin = window.location.origin;

  const reload = async () => {
    const [nextRuntimes, nextAgents] = await Promise.all([
      api.runtimes(),
      api.agents(),
    ]);
    setRuntimes(nextRuntimes);
    setAgents(nextAgents);
  };

  useEffect(() => {
    let cancelled = false;
    reload()
      .catch((err: unknown) => {
        if (!cancelled) {
          setPageError(err instanceof Error ? err.message : "加载失败");
        }
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const openCreate = () => {
    setDrawerError(null);
    setDraft({
      mode: "create",
      agentId: null,
      savedName: "",
      name: "",
      description: "",
      runtimeId: preferredRuntimeId(runtimes),
      acpSessionId: null,
      acpConnectionCount: 0,
    });
  };

  const openEdit = (agent: AgentDto) => {
    setDrawerError(null);
    setDraft({
      mode: "edit",
      agentId: agent.id,
      savedName: agent.name,
      name: agent.name,
      description: agent.description,
      runtimeId: agent.runtimeId,
      acpSessionId: agent.acpSessionId,
      acpConnectionCount: agent.acpConnectionCount,
    });
  };

  const onSubmit = async () => {
    if (!draft) return;
    const name = draft.name.trim();
    if (!name) {
      setDrawerError("请填写名字");
      return;
    }
    if (!draft.runtimeId || !runtimes.some((runtime) => runtime.id === draft.runtimeId)) {
      setDrawerError("请选择运行时");
      return;
    }
    setBusy(true);
    setDrawerError(null);
    try {
      if (draft.mode === "create") {
        await api.createAgent({
          name,
          description: draft.description.trim(),
          runtimeId: draft.runtimeId,
        });
      } else if (draft.agentId) {
        await api.patchAgent(draft.agentId, {
          name,
          description: draft.description.trim(),
          runtimeId: draft.runtimeId,
        });
      }
      setDraft(null);
      await reload();
    } catch (err) {
      setDrawerError(err instanceof Error ? err.message : "保存失败");
    } finally {
      setBusy(false);
    }
  };

  const onDelete = async () => {
    if (!draft?.agentId || draft.savedName === QA_AGENT_NAME) return;
    const named = `删除「${draft.savedName}」后不会再出现在「交给」里，也不会再认领新任务。已经做过的工作和评论还在。正在跑的这一次让它跑完。可以恢复。`;
    if (!window.confirm(named)) return;
    setBusy(true);
    setDrawerError(null);
    try {
      await api.patchAgent(draft.agentId, { archived: true });
      setDraft(null);
      await reload();
    } catch (err) {
      setDrawerError(err instanceof Error ? err.message : "删除失败");
    } finally {
      setBusy(false);
    }
  };

  const onRestore = async (agent: AgentDto) => {
    setBusy(true);
    setPageError(null);
    try {
      await api.patchAgent(agent.id, { archived: false });
      await reload();
    } catch (err) {
      setPageError(err instanceof Error ? err.message : "恢复失败");
    } finally {
      setBusy(false);
    }
  };

  const active = agents.filter((agent) => !agent.archived);
  const archived = agents.filter((agent) => agent.archived);
  const runtimeById = new Map(runtimes.map((runtime) => [runtime.id, runtime]));

  return (
    <>
      <MainHeader
        items={[{ label: UI_COPY.agents }]}
        trailing={
          !loading && runtimes.length > 0 ? (
            <BezelButton
              type="button"
              color="slate"
              size="sm"
              label="新建"
              disabled={busy}
              onClick={openCreate}
            />
          ) : null
        }
      />
      <div className="page-body agents-page">
        <div className="agents-scroll">
          <div className="agents-column">
            {loading ? <p className="page-lead">加载中…</p> : null}
            {pageError ? (
              <Alert
                status="error"
                variant="outline"
                size="sm"
                title={pageError}
                showClose={false}
              />
            ) : null}
            {!loading && !pageError && runtimes.length === 0 ? (
              <div className="agent-setup">
                <p>还没有本机运行时。运行时和智能体所有账号共用。在这台机器上依次执行：</p>
                <code className="command-line">
                  goosefs-agent login --server {origin}
                </code>
                <code className="command-line">goosefs-agent start</code>
              </div>
            ) : null}
            {!loading && runtimes.length > 0 ? (
              <>
                <div className="agent-runtime-strip" aria-label={UI_COPY.runtimes}>
                  {runtimes.map((runtime) => (
                    <span
                      key={runtime.id}
                      className="agent-runtime-chip"
                      role="status"
                      aria-label={
                        runtime.status === "online"
                          ? `${runtime.deviceName} ${runtime.name} 在线`
                          : `${runtime.deviceName} ${runtime.name} 离线`
                      }
                    >
                      <span
                        className={`agent-status-dot${runtime.status === "online" ? " is-online" : ""}`}
                        aria-hidden
                      />
                      <span className="agent-runtime-chip-name">{runtime.deviceName}</span>
                      <span className="agent-runtime-chip-cli">{runtime.name}</span>
                      {runtime.status === "offline" ? (
                        <span className="agent-runtime-chip-meta">
                          {runtime.version} · 最后心跳 {formatSeen(runtime.lastSeenAt)}
                        </span>
                      ) : null}
                    </span>
                  ))}
                </div>
                {active.length === 0 ? (
                  <p className="page-lead">还没有智能体</p>
                ) : (
                  <ul className="agent-cards">
                    {active.map((agent) => (
                      <li key={agent.id}>
                        <AgentCard
                          agent={agent}
                          runtime={runtimeById.get(agent.runtimeId)}
                          onOpen={() => openEdit(agent)}
                        />
                      </li>
                    ))}
                  </ul>
                )}
                {archived.length > 0 ? (
                  <section className="agent-archived">
                    <button
                      type="button"
                      className="agent-archived-toggle"
                      aria-expanded={archivedOpen}
                      onClick={() => setArchivedOpen((open) => !open)}
                    >
                      <ChevronDown
                        size={16}
                        aria-hidden
                        className={archivedOpen ? undefined : "is-collapsed"}
                      />
                      已删除 {archived.length}
                    </button>
                    {archivedOpen ? (
                      <ul className="agent-cards">
                        {archived.map((agent) => (
                          <li key={agent.id}>
                            <AgentCard
                              agent={agent}
                              runtime={runtimeById.get(agent.runtimeId)}
                              archived
                              busy={busy}
                              onRestore={() => void onRestore(agent)}
                            />
                          </li>
                        ))}
                      </ul>
                    ) : null}
                  </section>
                ) : null}
              </>
            ) : null}
          </div>
        </div>
        {draft ? (
          <AgentDrawer
            draft={draft}
            runtimes={runtimes}
            busy={busy}
            error={drawerError}
            onChange={(patch) => {
              setDraft((current) => (current ? { ...current, ...patch } : current));
              if (drawerError) setDrawerError(null);
            }}
            onClose={() => {
              if (busy) return;
              setDraft(null);
              setDrawerError(null);
            }}
            onSubmit={() => void onSubmit()}
            onDelete={() => void onDelete()}
          />
        ) : null}
      </div>
    </>
  );
}

function AgentCard({
  agent,
  runtime,
  archived = false,
  busy = false,
  onOpen,
  onRestore,
}: {
  agent: AgentDto;
  runtime: RuntimeDto | undefined;
  archived?: boolean;
  busy?: boolean;
  onOpen?: () => void;
  onRestore?: () => void;
}) {
  const online = runtime?.status === "online";
  const body = (
    <>
      <span className="agent-card-icon" aria-hidden>
        <Bot size={16} />
      </span>
      <span className="agent-card-main">
        <span className="agent-card-title-row">
          <span className="agent-card-name">{agent.name}</span>
          {agent.name === QA_AGENT_NAME ? (
            <StatusBadge size="sm" color="zinc" label="答疑" />
          ) : null}
        </span>
        {agent.description.trim() ? (
          <span className="agent-card-instructions">{agent.description}</span>
        ) : null}
        <span className="agent-card-acp">{acpLine(agent.acpConnectionCount, agent.acpSessionId)}</span>
      </span>
    </>
  );

  if (archived) {
    return (
      <div className="agent-card is-archived">
        {body}
        <LinkButton
          type="button"
          color="slate"
          size="sm"
          disabled={busy}
          onClick={onRestore}
        >
          恢复
        </LinkButton>
      </div>
    );
  }

  return (
    <button type="button" className="agent-card" onClick={onOpen}>
      {body}
      <span className="agent-card-side">
        <span
          className={`agent-status-dot${online ? " is-online" : ""}`}
          aria-hidden
        />
        {runtime ? (
          <>
            <span className="agent-card-device">{runtime.deviceName}</span>
            <span className="agent-card-cli">· {runtime.name}</span>
          </>
        ) : (
          <span>运行时已不在</span>
        )}
      </span>
    </button>
  );
}

function AgentDrawer({
  draft,
  runtimes,
  busy,
  error,
  onChange,
  onClose,
  onSubmit,
  onDelete,
}: {
  draft: Draft;
  runtimes: RuntimeDto[];
  busy: boolean;
  error: string | null;
  onChange: (patch: Partial<Pick<Draft, "name" | "description" | "runtimeId">>) => void;
  onClose: () => void;
  onSubmit: () => void;
  onDelete: () => void;
}) {
  const isCreate = draft.mode === "create";
  const locked = !isCreate && draft.savedName === QA_AGENT_NAME;
  const heading = isCreate
    ? "新建智能体"
    : draft.name.trim() || draft.savedName || "智能体";

  return (
    <aside className="task-drawer" aria-label={heading}>
      <header className="task-drawer-header">
        <h2 className="task-drawer-heading">{heading}</h2>
        <div className="task-drawer-header-actions">
          {!isCreate && !locked ? (
            <LinkButton
              type="button"
              color="danger"
              size="sm"
              iconOnly
              showLeftIcon
              leftIcon={<Trash2 size={16} />}
              aria-label="删除"
              title="删除"
              disabled={busy}
              onClick={onDelete}
            />
          ) : null}
          <LinkButton
            type="button"
            color="slate"
            size="sm"
            iconOnly
            showLeftIcon
            leftIcon={<X size={16} />}
            aria-label="关闭"
            disabled={busy}
            onClick={onClose}
          />
        </div>
      </header>
      <div className="task-drawer-body">
        <DefaultInput
          headerLabel="名字"
          showHeaderLabel
          size="md"
          value={draft.name}
          maxLength={80}
          placeholder="名字"
          error={Boolean(error && !draft.name.trim())}
          aria-invalid={Boolean(error && !draft.name.trim())}
          disabled={busy}
          onChange={(event) => onChange({ name: event.target.value })}
        />
        {locked ? (
          <p className="agent-locked-note">答疑使用这个智能体，不能删除。</p>
        ) : null}
        {!isCreate ? (
          <p className="agent-acp-note">
            {(draft.acpConnectionCount ?? 0) > 0
              ? `ACP ${draft.acpConnectionCount} 路`
              : "ACP 未连接"}
            {draft.acpSessionId ? `，会话 ${draft.acpSessionId}` : ""}
          </p>
        ) : null}
        <TextArea
          headerLabel="职责与能力"
          showHeaderLabel
          value={draft.description}
          placeholder="例如：排查 RPC 堆积和长尾，分析日志与指标，给出诊断结论"
          rows={3}
          maxLength={8000}
          disabled={busy}
          onChange={(event) => onChange({ description: event.target.value })}
        />
        <p className="work-item-context-hint">AI 分派任务时会参考这段描述，智能体执行任务时也会收到它。</p>
        <div className="agent-runtime-field">
          <span className="agent-field-label" id="agent-runtime-label">
            运行时
          </span>
          <div
            className="agent-runtime-choices"
            role="radiogroup"
            aria-labelledby="agent-runtime-label"
          >
            {runtimes.map((runtime) => {
              const selected = runtime.id === draft.runtimeId;
              return (
                <label
                  key={runtime.id}
                  className={`agent-runtime-choice${selected ? " is-selected" : ""}`}
                >
                  <input
                    type="radio"
                    name="agent-runtime"
                    value={runtime.id}
                    checked={selected}
                    disabled={busy}
                    onChange={() => onChange({ runtimeId: runtime.id })}
                  />
                  <span
                    className={`agent-status-dot${runtime.status === "online" ? " is-online" : ""}`}
                    aria-hidden
                  />
                  <span className="agent-runtime-choice-name">{runtime.deviceName}</span>
                  <span className="agent-runtime-choice-cli">{runtime.name}</span>
                  <span className="agent-runtime-choice-status">
                    {runtime.status === "online" ? "在线" : "离线"}
                  </span>
                </label>
              );
            })}
          </div>
        </div>
      </div>
      <footer className="task-drawer-footer">
        {error ? (
          <Alert status="error" variant="outline" size="sm" title={error} showClose={false} />
        ) : null}
        <BezelButton
          type="button"
          color="slate"
          label={busy ? "提交中…" : UI_COPY.confirm}
          isLoading={busy}
          disabled={busy}
          onClick={onSubmit}
        />
      </footer>
    </aside>
  );
}
