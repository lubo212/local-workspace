import { Check, Pencil, Plus, Trash2, X } from "lucide-react";
import { useEffect, useState, type FormEvent } from "react";
import { useLocation } from "react-router-dom";
import type { DaemonTokenRow, LabelDto } from "@goosefs/types";
import { UI_COPY } from "@goosefs/types";
import { api } from "../api/client";
import { WorkItemDescriptionField } from "../components/WorkItemDescriptionField";
import { DEFAULT_WORKSPACE } from "../data/workspace";
import { MainHeader } from "../layout/MainHeader";

const PRESET_COLORS = [
  "#ef4444",
  "#f97316",
  "#eab308",
  "#22c55e",
  "#06b6d4",
  "#3b82f6",
  "#8b5cf6",
  "#ec4899",
  "#6b7280",
  "#006399",
];

type EditState = {
  id: string;
  name: string;
  color: string;
  description: string;
};

export function SettingsPage() {
  const location = useLocation();
  const [labels, setLabels] = useState<LabelDto[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [newName, setNewName] = useState("");
  const [newDescription, setNewDescription] = useState("");
  const [newColor, setNewColor] = useState(PRESET_COLORS[9]!);
  const [editing, setEditing] = useState<EditState | null>(null);

  const reload = async () => {
    setError(null);
    try {
      setLabels(await api.labels());
    } catch (err) {
      setError(err instanceof Error ? err.message : "加载标签失败");
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void reload();
  }, []);

  useEffect(() => {
    if (
      location.pathname.endsWith("/labels") ||
      location.hash === "#labels"
    ) {
      document.getElementById("labels")?.scrollIntoView({ behavior: "smooth" });
    }
  }, [location.pathname, location.hash, loading]);

  const onCreate = async (e: FormEvent) => {
    e.preventDefault();
    if (!newName.trim() || busy) return;
    setBusy(true);
    setError(null);
    try {
      await api.createLabel({ name: newName.trim(), color: newColor, description: newDescription });
      setNewDescription("");
      setNewName("");
      await reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "创建标签失败");
    } finally {
      setBusy(false);
    }
  };

  const onSaveEdit = async () => {
    if (!editing || busy) return;
    const name = editing.name.trim();
    if (!name) return;
    setBusy(true);
    setError(null);
    try {
      await api.patchLabel(editing.id, { name, color: editing.color, description: editing.description });
      setEditing(null);
      await reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "更新标签失败");
    } finally {
      setBusy(false);
    }
  };

  const onDelete = async (label: LabelDto) => {
    if (
      !window.confirm(
        `确定删除标签「${label.name}」？将从所有已关联工作项上解除该标签。`,
      )
    ) {
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await api.deleteLabel(label.id);
      if (editing?.id === label.id) setEditing(null);
      await reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "删除标签失败");
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <MainHeader items={[{ label: UI_COPY.settings }]} />
      <div className="page-body">
        <section className="settings-block">
          <h2 className="settings-title">工作区</h2>
          <p className="settings-row">
            <span className="settings-label">当前</span>
            <span className="settings-value">{DEFAULT_WORKSPACE.name}</span>
          </p>
          <p className="settings-note">
            v1 固定单一默认工作区；不做工作区切换器或多租户。
          </p>
        </section>

        <DaemonTokenSection />

        <section className="settings-block" id="labels">
          <h2 className="settings-title">{UI_COPY.labels}</h2>
          <p className="settings-note">
            工作区标签。改名/改色后，所有已关联工作项立刻显示新名称与颜色；删除会先解除全部关联。
          </p>

          <form className="label-create" onSubmit={(e) => void onCreate(e)}>
            <input
              value={newName}
              onChange={(event) => {
                const input = event.currentTarget;
                input.setCustomValidity(input.value.trim() ? "" : "请填写标签名称");
                setNewName(input.value);
              }}
              placeholder="新标签名称"
              aria-label="新标签名称"
              required
              disabled={busy}
              maxLength={80}
            />
            <div className="label-color-presets" role="listbox" aria-label="颜色">
              {PRESET_COLORS.map((color) => (
                <button
                  key={color}
                  type="button"
                  className={`label-swatch${newColor === color ? " is-active" : ""}`}
                  style={{ background: color }}
                  aria-label={color}
                  aria-selected={newColor === color}
                  onClick={() => setNewColor(color)}
                />
              ))}
            </div>
            <WorkItemDescriptionField
              kind="label"
              value={newDescription}
              onChange={setNewDescription}
              required
              disabled={busy}
            />
            <button type="submit" className="btn-primary" disabled={busy}>
              <Plus size={14} aria-hidden />
              添加
            </button>
          </form>

          {loading ? <p className="page-lead">加载标签…</p> : null}
          {error ? <p className="page-error">{error}</p> : null}

          <ul className="label-manage-list">
            {labels.map((label) => {
              const isEditing = editing?.id === label.id;
              return (
                <li key={label.id} className="label-manage-row">
                  {isEditing && editing ? (
                    <>
                      <span
                        className="task-label-dot label-manage-dot"
                        style={{ background: editing.color }}
                      />
                      <input
                        aria-label="标签名称"
                        className="label-edit-name"
                        value={editing.name}
                        disabled={busy}
                        maxLength={80}
                        onChange={(e) =>
                          setEditing({ ...editing, name: e.target.value })
                        }
                        onKeyDown={(e) => {
                          if (e.key === "Enter") {
                            e.preventDefault();
                            void onSaveEdit();
                          }
                          if (e.key === "Escape") setEditing(null);
                        }}
                        autoFocus
                      />
                      <div className="label-color-presets is-compact">
                        {PRESET_COLORS.map((color) => (
                          <button
                            key={color}
                            type="button"
                            className={`label-swatch${editing.color === color ? " is-active" : ""}`}
                            style={{ background: color }}
                            aria-label={color}
                            onClick={() =>
                              setEditing({ ...editing, color })
                            }
                          />
                        ))}
                      </div>
                      <button
                        type="button"
                        className="btn-primary label-row-btn"
                        disabled={busy || !editing.name.trim()}
                        aria-label="保存"
                        onClick={() => void onSaveEdit()}
                      >
                        <Check size={14} />
                      </button>
                      <button
                        type="button"
                        className="btn-ghost label-row-btn"
                        aria-label="取消"
                        onClick={() => setEditing(null)}
                      >
                        <X size={14} />
                      </button>
                      <WorkItemDescriptionField
                        kind="label"
                        value={editing.description}
                        onChange={(description) => setEditing({ ...editing, description })}
                        disabled={busy}
                      />
                    </>
                  ) : (
                    <>
                      <span
                        className="task-label-dot label-manage-dot"
                        style={{ background: label.color }}
                      />
                      <span className="label-manage-name">{label.name}</span>
                      <button
                        type="button"
                        className="btn-ghost label-row-btn"
                        aria-label={`编辑 ${label.name}`}
                        disabled={busy}
                        onClick={() =>
                          setEditing({
                            id: label.id,
                            name: label.name,
                            color: label.color,
                            description: label.description,
                          })
                        }
                      >
                        <Pencil size={14} />
                      </button>
                      <button
                        type="button"
                        className="btn-ghost label-row-btn is-danger"
                        aria-label={`删除 ${label.name}`}
                        disabled={busy}
                        onClick={() => void onDelete(label)}
                      >
                        <Trash2 size={14} />
                      </button>
                      {label.description ? (
                        <p className="work-item-context-summary is-full-width">{label.description}</p>
                      ) : null}
                    </>
                  )}
                </li>
              );
            })}
            {!loading && labels.length === 0 ? (
              <li className="page-lead">还没有标签，先添加一个。</li>
            ) : null}
          </ul>
        </section>

        <section className="settings-block">
          <h2 className="settings-title">外观</h2>
          <p className="settings-row">
            <span className="settings-label">主题</span>
            <span className="settings-value">Plane 默认 light · #006399</span>
          </p>
        </section>
      </div>
    </>
  );
}

function DaemonTokenSection() {
  const [tokens, setTokens] = useState<DaemonTokenRow[]>([]);
  const [issued, setIssued] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const origin = window.location.origin;

  const reload = async () => {
    setTokens(await api.daemonTokens());
  };

  useEffect(() => {
    reload().catch((err: unknown) => {
      setError(err instanceof Error ? err.message : "加载令牌失败");
    });
  }, []);

  const onIssue = async () => {
    setBusy(true);
    setError(null);
    try {
      const row = await api.issueDaemonToken();
      setIssued(row.token);
      await reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "签发失败");
    } finally {
      setBusy(false);
    }
  };

  const onRevoke = async (tokenId: string) => {
    setBusy(true);
    setError(null);
    try {
      await api.revokeDaemonToken(tokenId);
      await reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "作废失败");
    } finally {
      setBusy(false);
    }
  };

  const command = issued
    ? `goosefs-agent login --server ${origin} --token ${issued}`
    : "";

  return (
    <section className="settings-block">
      <h2 className="settings-title">{UI_COPY.localMachine}</h2>
      <p className="settings-note">
        生成本机令牌后只显示一次。把它交给本机进程，用来登记运行时和领取任务。
      </p>
      <button
        type="button"
        className="btn-primary"
        disabled={busy}
        onClick={() => void onIssue()}
      >
        {UI_COPY.issueDaemonToken}
      </button>
      {issued ? (
        <div className="token-once">
          <p>明文只这一次。复制下面的命令：</p>
          <code className="command-line">{command}</code>
          <button
            type="button"
            className="btn-ghost"
            onClick={() => void navigator.clipboard.writeText(command)}
          >
            复制命令
          </button>
        </div>
      ) : null}
      {error ? <p className="page-error">{error}</p> : null}
      <ul className="token-list">
        {tokens.map((token) => (
          <li key={token.id} className="token-row">
            <span>签发于 {new Date(token.createdAt).toLocaleString("zh-CN")}</span>
            <button
              type="button"
              className="btn-ghost"
              disabled={busy}
              onClick={() => void onRevoke(token.id)}
            >
              作废
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}
