import { useEffect, useState, type FormEvent } from "react";
import { UI_COPY, type AgentDto, type RuntimeDto } from "@goosefs/types";
import { api } from "../api/client";
import { MainHeader } from "../layout/MainHeader";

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

export function AgentsPage() {
  const [runtimes, setRuntimes] = useState<RuntimeDto[]>([]);
  const [agents, setAgents] = useState<AgentDto[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [name, setName] = useState("");
  const [instructions, setInstructions] = useState("");
  const [runtimeId, setRuntimeId] = useState("");
  const [editing, setEditing] = useState<AgentDto | null>(null);
  const origin = window.location.origin;

  const reload = async () => {
    const [nextRuntimes, nextAgents] = await Promise.all([
      api.runtimes(),
      api.agents(),
    ]);
    setRuntimes(nextRuntimes);
    setAgents(nextAgents);
    setRuntimeId((current) => {
      if (nextRuntimes.some((runtime) => runtime.id === current)) return current;
      return nextRuntimes[0]?.id ?? "";
    });
  };

  useEffect(() => {
    let cancelled = false;
    reload()
      .catch((err: unknown) => {
        if (!cancelled) {
          setError(err instanceof Error ? err.message : "加载失败");
        }
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const onCreate = async (event: FormEvent) => {
    event.preventDefault();
    if (!name.trim() || !runtimeId) return;
    setBusy(true);
    setError(null);
    try {
      await api.createAgent({
        name: name.trim(),
        instructions: instructions.trim(),
        runtimeId,
      });
      setName("");
      setInstructions("");
      await reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "创建失败");
    } finally {
      setBusy(false);
    }
  };

  const onSave = async () => {
    if (!editing) return;
    setBusy(true);
    setError(null);
    try {
      await api.patchAgent(editing.id, {
        name: editing.name.trim(),
        instructions: editing.instructions,
        runtimeId: editing.runtimeId,
      });
      setEditing(null);
      await reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "保存失败");
    } finally {
      setBusy(false);
    }
  };

  const onArchive = async (agent: AgentDto, archived: boolean) => {
    setBusy(true);
    setError(null);
    try {
      await api.patchAgent(agent.id, { archived });
      if (editing?.id === agent.id) setEditing(null);
      await reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "更新失败");
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <MainHeader items={[{ label: UI_COPY.agents }]} />
      <div className="page-body agents-page">
        <section className="settings-block">
          <h2 className="settings-title">{UI_COPY.runtimes}</h2>
          {loading ? <p className="page-lead">加载中…</p> : null}
          {!loading && runtimes.length === 0 ? (
            <div className="page-lead">
              <p>还没有本机运行时。运行时和智能体所有账号共用。在这台机器上依次执行：</p>
              <code className="command-line">
                goosefs-agent login --server {origin}
              </code>
              <code className="command-line">goosefs-agent start</code>
            </div>
          ) : null}
          <ul className="runtime-list">
            {runtimes.map((runtime) => (
              <li key={runtime.id} className="runtime-row">
                <div className="runtime-row-main">
                  <strong>{runtime.deviceName}</strong>
                  <span>{runtime.name}</span>
                  <span className="runtime-version">{runtime.version}</span>
                </div>
                <div className="runtime-row-meta">
                  <span
                    className={`runtime-status${runtime.status === "online" ? " is-online" : " is-offline"}`}
                  >
                    {runtime.status === "online" ? "在线" : "离线"}
                  </span>
                  <span>最后心跳 {formatSeen(runtime.lastSeenAt)}</span>
                </div>
              </li>
            ))}
          </ul>
        </section>

        <section className="settings-block">
          <h2 className="settings-title">{UI_COPY.agents}</h2>
          {runtimes.length > 0 ? (
            <form className="agent-form" onSubmit={(event) => void onCreate(event)}>
              <input
                value={name}
                onChange={(event) => setName(event.target.value)}
                placeholder="名字"
                maxLength={80}
                disabled={busy}
              />
              <textarea
                value={instructions}
                onChange={(event) => setInstructions(event.target.value)}
                placeholder="行为说明，认领任务时会交给命令行"
                rows={3}
                disabled={busy}
              />
              <label className="agent-runtime-pick">
                <span>运行时</span>
                <select
                  value={runtimeId}
                  onChange={(event) => setRuntimeId(event.target.value)}
                  disabled={busy}
                >
                  {runtimes.map((runtime) => (
                    <option key={runtime.id} value={runtime.id}>
                      {runtime.deviceName} · {runtime.name}
                      {runtime.status === "online" ? "" : "（离线）"}
                    </option>
                  ))}
                </select>
              </label>
              <button
                type="submit"
                className="btn-primary"
                disabled={busy || !name.trim() || !runtimeId}
              >
                新建
              </button>
            </form>
          ) : null}
          {error ? <p className="page-error">{error}</p> : null}
          <ul className="agent-list">
            {agents.map((agent) => {
              const runtime = runtimes.find((item) => item.id === agent.runtimeId);
              const isEditing = editing?.id === agent.id;
              return (
                <li key={agent.id} className="agent-row">
                  {isEditing && editing ? (
                    <div className="agent-form">
                      <input
                        value={editing.name}
                        onChange={(event) =>
                          setEditing({ ...editing, name: event.target.value })
                        }
                        maxLength={80}
                      />
                      <textarea
                        value={editing.instructions}
                        onChange={(event) =>
                          setEditing({
                            ...editing,
                            instructions: event.target.value,
                          })
                        }
                        rows={3}
                      />
                      <select
                        value={editing.runtimeId}
                        onChange={(event) =>
                          setEditing({ ...editing, runtimeId: event.target.value })
                        }
                      >
                        {runtimes.map((item) => (
                          <option key={item.id} value={item.id}>
                            {item.deviceName} · {item.name}
                          </option>
                        ))}
                      </select>
                      <div className="agent-row-actions">
                        <button
                          type="button"
                          className="btn-primary"
                          disabled={busy || !editing.name.trim()}
                          onClick={() => void onSave()}
                        >
                          保存
                        </button>
                        <button
                          type="button"
                          className="btn-ghost"
                          onClick={() => setEditing(null)}
                        >
                          取消
                        </button>
                      </div>
                    </div>
                  ) : (
                    <>
                      <div className="runtime-row-main">
                        <strong>{agent.name}</strong>
                        {agent.archived ? <span>已归档</span> : null}
                        <span>{runtime ? `${runtime.deviceName} · ${runtime.name}` : "运行时已不在"}</span>
                      </div>
                      {agent.instructions ? (
                        <p className="agent-instructions">{agent.instructions}</p>
                      ) : null}
                      <div className="agent-row-actions">
                        {!agent.archived ? (
                          <button
                            type="button"
                            className="btn-ghost"
                            disabled={busy}
                            onClick={() => setEditing(agent)}
                          >
                            编辑
                          </button>
                        ) : null}
                        <button
                          type="button"
                          className="btn-ghost"
                          disabled={busy}
                          onClick={() => void onArchive(agent, !agent.archived)}
                        >
                          {agent.archived ? "恢复" : "归档"}
                        </button>
                      </div>
                    </>
                  )}
                </li>
              );
            })}
          </ul>
        </section>
      </div>
    </>
  );
}
