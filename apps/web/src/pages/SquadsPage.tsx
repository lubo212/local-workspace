import { useEffect, useRef, useState, type FormEvent } from "react";
import { useNavigate } from "react-router-dom";
import { UI_COPY, type AgentDto, type SquadDto } from "@goosefs/types";
import { api } from "../api/client";
import { MainHeader } from "../layout/MainHeader";

const RESERVED = new Set(["聊天框", "工作项草稿"]);

export function SquadsPage() {
  const navigate = useNavigate();
  const nameRef = useRef<HTMLInputElement>(null);
  const [squads, setSquads] = useState<SquadDto[]>([]);
  const [agents, setAgents] = useState<AgentDto[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [creating, setCreating] = useState(false);
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [pmAgentId, setPmAgentId] = useState("");

  const reload = async () => {
    const [nextSquads, nextAgents] = await Promise.all([api.squads(), api.agents()]);
    setSquads(nextSquads);
    setAgents(nextAgents);
  };

  useEffect(() => {
    let cancelled = false;
    const load = () =>
      reload()
        .catch((err: unknown) => {
          if (!cancelled) setError(err instanceof Error ? err.message : "加载失败");
        })
        .finally(() => {
          if (!cancelled) setLoading(false);
        });
    void load();
    const onVisible = () => {
      if (document.visibilityState === "visible") void load();
    };
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      cancelled = true;
      document.removeEventListener("visibilitychange", onVisible);
    };
  }, []);

  const eligible = agents.filter((agent) => !agent.archived && !RESERVED.has(agent.name));
  const active = squads.filter((squad) => !squad.archived);
  const archived = squads.filter((squad) => squad.archived);

  const openCreate = () => {
    setError(null);
    setName("");
    setDescription("");
    setPmAgentId(eligible.find((agent) => agent.name === "PM")?.id ?? eligible[0]?.id ?? "");
    setCreating(true);
  };

  const onCreate = async (event: FormEvent) => {
    event.preventDefault();
    const trimmed = name.trim();
    if (!trimmed) {
      setError("请填写小队名称");
      nameRef.current?.focus();
      return;
    }
    if (!pmAgentId) {
      setError("请选择 PM");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const created = await api.createSquad({
        name: trimmed,
        description: description.trim(),
        pmAgentId,
      });
      setCreating(false);
      await reload();
      navigate(`/squads/${created.id}`);
    } catch (err) {
      setError(err instanceof Error ? err.message : "创建失败");
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <MainHeader items={[{ label: UI_COPY.squads }]} />
      <div className="page-body">
        {creating ? (
          <form className="project-info-editor project-create-editor" onSubmit={(event) => void onCreate(event)}>
            <label className="work-item-context-field">
              小队名称
              <input
                ref={(node) => {
                  nameRef.current = node;
                  if (node && !node.value.trim()) node.setCustomValidity("请填写小队名称");
                }}
                value={name}
                autoFocus
                required
                maxLength={80}
                disabled={busy}
                onInvalid={() => setError("请填写小队名称")}
                onChange={(event) => {
                  const input = event.currentTarget;
                  input.setCustomValidity(input.value.trim() ? "" : "请填写小队名称");
                  setName(input.value);
                }}
              />
            </label>
            <label className="work-item-context-field">
              说明
              <textarea
                value={description}
                maxLength={4000}
                disabled={busy}
                rows={3}
                onChange={(event) => setDescription(event.target.value)}
              />
            </label>
            <label className="work-item-context-field">
              PM
              <select
                value={pmAgentId}
                required
                disabled={busy || eligible.length === 0}
                onChange={(event) => setPmAgentId(event.target.value)}
              >
                {eligible.length === 0 ? <option value="">还没有可选的智能体</option> : null}
                {eligible.map((agent) => (
                  <option key={agent.id} value={agent.id}>
                    {agent.name}
                  </option>
                ))}
              </select>
            </label>
            <p className="page-lead">成员由 PM 在对话里自己拉。这里只指定 PM。</p>
            <div className="theme-editor-actions">
              <button type="submit" className="btn-primary" disabled={busy || eligible.length === 0}>
                确定
              </button>
              <button
                type="button"
                className="btn-ghost"
                disabled={busy}
                onClick={() => {
                  setCreating(false);
                  setError(null);
                }}
              >
                取消
              </button>
            </div>
          </form>
        ) : (
          <button type="button" className="btn-primary project-create-trigger" disabled={busy} onClick={openCreate}>
            新建小队
          </button>
        )}
        {loading ? <p className="page-lead">加载中…</p> : null}
        {error ? (
          <p className="page-error" role="alert">
            {error}
          </p>
        ) : null}
        {!loading && active.length === 0 && !creating ? (
          <p className="page-lead">还没有小队。可以新建一个，指定 PM。成员由 PM 自己拉。</p>
        ) : null}
        <ul className="project-cards">
          {active.map((squad) => (
            <li key={squad.id}>
              <button type="button" className="project-card-link" onClick={() => navigate(`/squads/${squad.id}`)}>
                <span className="project-card-name">{squad.name}</span>
                <span className="project-card-meta">
                  PM {squad.pmName}
                  {squad.daemonName ? ` · ${squad.daemonName}` : ""}
                  {squad.machineStatus === "offline" ? " · 执行机不可用" : ""}
                  {squad.openRun ? " · 有一次未结束的运行" : ""}
                  {squad.paused ? " · 已暂停" : ""}
                </span>
              </button>
            </li>
          ))}
        </ul>
        {archived.length > 0 ? (
          <details className="squad-block">
            <summary>已归档（{archived.length}）</summary>
            <ul className="project-cards">
              {archived.map((squad) => (
                <li key={squad.id}>
                  <button type="button" className="project-card-link" onClick={() => navigate(`/squads/${squad.id}`)}>
                    <span className="project-card-name">{squad.name}</span>
                    <span className="project-card-meta">PM {squad.pmName}</span>
                  </button>
                </li>
              ))}
            </ul>
          </details>
        ) : null}
      </div>
    </>
  );
}
