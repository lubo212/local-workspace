import { useEffect, useState, type ReactNode } from "react";
import { Link, useNavigate, useParams } from "react-router-dom";
import { Alert, BezelButton } from "@shadeui/ui";
import {
  BOARD_COLUMN_LABELS,
  TASK_PRIORITY_LABELS,
  UI_COPY,
  type BoardColumnKey,
  type DraftDetail,
  type DraftItem,
  type TaskPriority,
} from "@goosefs/types";
import { api } from "../api/client";
import QaThread from "../components/qa/QaThread";

const columns = Object.keys(BOARD_COLUMN_LABELS) as BoardColumnKey[];
const priorities = Object.keys(TASK_PRIORITY_LABELS) as TaskPriority[];

function day(value: string | null): string {
  return value ? value.slice(0, 10) : "";
}

export default function DraftPage() {
  const { draftId = "" } = useParams();
  const navigate = useNavigate();
  const [detail, setDetail] = useState<DraftDetail | null>(null);
  const [itemId, setItemId] = useState<string | null>(null);
  const [text, setText] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [hideRuntime, setHideRuntime] = useState(false);

  useEffect(() => {
    setHideRuntime(false);
    setItemId(null);
  }, [draftId]);

  useEffect(() => {
    if (!draftId) return;
    let stop = false;
    const load = async () => {
      try {
        const next = await api.draft(draftId);
        if (!stop) {
          setDetail(next);
          setError(null);
        }
      } catch (err) {
        if (!stop) setError(err instanceof Error ? err.message : "草稿加载失败");
      }
    };
    void load();
    const timer = window.setInterval(() => void load(), 1200);
    return () => {
      stop = true;
      window.clearInterval(timer);
    };
  }, [draftId]);

  const saveError = (err: unknown) => {
    setError(err instanceof Error ? err.message : "保存失败");
  };

  const send = async (body: string) => {
    if (!detail) return;
    setBusy(true);
    setError(null);
    try {
      setDetail(await api.sendDraft(detail.draft.id, body));
      setText("");
    } catch (err) {
      setError(err instanceof Error ? err.message : "发送失败");
    } finally {
      setBusy(false);
    }
  };

  const promote = async () => {
    if (!detail) return;
    setBusy(true);
    setError(null);
    try {
      await api.promoteDraft(detail.draft.id);
      navigate("/chat/drafts", { replace: true });
    } catch (err) {
      setError(err instanceof Error ? err.message : "迁入失败");
      setBusy(false);
    }
  };

  const remove = async () => {
    if (!detail) return;
    if (!window.confirm(`删除草稿「${detail.draft.title}」？定义对话会一起去掉，不会写入看板。`)) return;
    setBusy(true);
    setError(null);
    try {
      await api.deleteDraft(detail.draft.id);
      navigate("/chat/drafts", { replace: true });
    } catch (err) {
      setError(err instanceof Error ? err.message : "删除失败");
      setBusy(false);
    }
  };

  const selected = detail?.items.find((item) => item.id === itemId) ?? null;
  const defining = detail ? detail.draft.phase !== "idle" : false;
  const canPromote = Boolean(detail && detail.draft.phase === "idle" && detail.draft.themeId);

  return (
    <main className="chat-page draft-page" aria-label={detail?.draft.title ?? UI_COPY.workItemDrafts}>
      <section className="draft-main">
        <header className="draft-chat-bar">
          <Link className="breadcrumb-link draft-chat-back" to="/chat/drafts">返回草稿列表</Link>
          <h1 title={detail?.draft.title}>{detail?.draft.title ?? UI_COPY.workItemDrafts}</h1>
          {defining ? <span className="draft-card-flag">定义中</span> : null}
        </header>
        {error ? <div className="chat-notice"><Alert status="error" variant="outline" size="sm" title={error} showClose={false} /></div> : null}
        {detail?.runtimeMessage && !hideRuntime ? (
          <div className="draft-dialog" role="alertdialog" aria-label="无法发送">
            <p>{detail.runtimeMessage}</p>
            <button type="button" onClick={() => setHideRuntime(true)}>知道了</button>
          </div>
        ) : null}
        {detail?.inputLocked && detail.draft.phase === "idle" ? (
          <p className="draft-lock-note">等这一路定义结束再发送</p>
        ) : null}
        {detail ? (
          <QaThread
            chat={detail.chat}
            draft={text}
            files={[]}
            skills={null}
            skill={null}
            onDraftChange={setText}
            onFilesChange={() => undefined}
            onSkillChange={() => undefined}
            onSend={send}
            busy={busy}
            unavailable={!detail.runtimeReady || detail.inputLocked}
          />
        ) : (
          <p className="chat-loading" role="status">加载草稿…</p>
        )}
      </section>
      <aside className="draft-side" aria-label="工作项信息">
        {detail && selected ? (
          <ItemEditor
            key={`${selected.id}:${selected.title}:${selected.descriptionMd}:${selected.columnKey}:${selected.priority}:${selected.startAt}:${selected.dueAt}:${selected.agentId}:${selected.labelIds.join(",")}`}
            detail={detail}
            item={selected}
            disabled={defining || busy}
            onBack={() => setItemId(null)}
            onChange={setDetail}
            onError={saveError}
          />
        ) : null}
        {detail && !selected ? (
          <ParentEditor
            detail={detail}
            disabled={defining || busy}
            onOpen={setItemId}
            onChange={setDetail}
            onError={saveError}
          />
        ) : null}
        <div className="draft-promote">
          <BezelButton type="button" label="确认迁入" disabled={!canPromote || busy} onClick={() => void promote()} />
          <button type="button" className="draft-delete" disabled={!detail || defining || busy} onClick={() => void remove()}>
            删除草稿
          </button>
          {detail && !detail.draft.themeId ? <p>先选定主题</p> : null}
        </div>
      </aside>
    </main>
  );
}

function ParentEditor({
  detail,
  disabled,
  onOpen,
  onChange,
  onError,
}: {
  detail: DraftDetail;
  disabled: boolean;
  onOpen: (id: string) => void;
  onChange: (detail: DraftDetail) => void;
  onError: (err: unknown) => void;
}) {
  const draft = detail.draft;
  const [title, setTitle] = useState(draft.title);
  const [description, setDescription] = useState(draft.descriptionMd);
  const [startAt, setStartAt] = useState(day(draft.startAt));
  const [dueAt, setDueAt] = useState(day(draft.dueAt));

  useEffect(() => {
    const side = document.querySelector(".draft-side");
    if (side?.contains(document.activeElement)) return;
    setTitle(draft.title);
    setDescription(draft.descriptionMd);
    setStartAt(day(draft.startAt));
    setDueAt(day(draft.dueAt));
  }, [draft.updatedAt, draft.title, draft.descriptionMd, draft.startAt, draft.dueAt]);

  const save = async (body: Record<string, unknown>) => {
    try {
      onChange(await api.patchDraft(draft.id, body));
    } catch (err) {
      onError(err);
    }
  };

  return (
    <div className="draft-fields">
      <Field label="标题">
        <input value={title} disabled={disabled} maxLength={500} onChange={(event) => setTitle(event.target.value)} onBlur={() => {
          if (title.trim() && title.trim() !== draft.title) void save({ title: title.trim() });
        }} />
      </Field>
      <Field label="需求描述">
        <textarea value={description} disabled={disabled} rows={5} onChange={(event) => setDescription(event.target.value)} onBlur={() => {
          if (description !== draft.descriptionMd) void save({ descriptionMd: description });
        }} />
      </Field>
      <Field label="项目">
        <input value={draft.projectName} readOnly />
      </Field>
      <Field label="主题">
        <select value={draft.themeId ?? ""} disabled={disabled} onChange={(event) => void save({ themeId: event.target.value })}>
          <option value="">未定主题</option>
          {detail.themes.map((theme) => <option key={theme.id} value={theme.id}>{theme.name}</option>)}
        </select>
      </Field>
      <Choice label="状态" value={draft.columnKey} options={columns.map((key) => [key, BOARD_COLUMN_LABELS[key]])} disabled={disabled} onChange={(columnKey) => void save({ columnKey })} />
      <Choice label="优先级" value={draft.priority} options={priorities.map((key) => [key, TASK_PRIORITY_LABELS[key]])} disabled={disabled} onChange={(priority) => void save({ priority })} />
      <Field label="开始">
        <input type="date" value={startAt} disabled={disabled} onChange={(event) => {
          setStartAt(event.target.value);
          void save({ startAt: event.target.value });
        }} />
      </Field>
      <Field label="结束">
        <input type="date" value={dueAt} disabled={disabled} onChange={(event) => {
          setDueAt(event.target.value);
          void save({ dueAt: event.target.value });
        }} />
      </Field>
      <Field label="计划指派">
        <select value={draft.agentId ?? ""} disabled={disabled} onChange={(event) => void save({ agentId: event.target.value })}>
          <option value="">未指派</option>
          {detail.agents.map((agent) => <option key={agent.id} value={agent.id}>{agent.name}</option>)}
        </select>
      </Field>
      <div className="draft-items">
        <div className="draft-field-label">子项</div>
        {detail.items.length === 0 ? <p className="draft-strip-empty">还没有子项</p> : null}
        {detail.items.map((item) => (
          <button key={item.id} type="button" className="draft-item" onClick={() => onOpen(item.id)}>{item.title}</button>
        ))}
        <button type="button" className="draft-item-add" disabled={disabled} onClick={() => {
          void api.createDraftItem(draft.id, "新子项").then(onChange).catch(onError);
        }}>添加子项</button>
      </div>
    </div>
  );
}

function ItemEditor({
  detail,
  item,
  disabled,
  onBack,
  onChange,
  onError,
}: {
  detail: DraftDetail;
  item: DraftItem;
  disabled: boolean;
  onBack: () => void;
  onChange: (detail: DraftDetail) => void;
  onError: (err: unknown) => void;
}) {
  const [title, setTitle] = useState(item.title);
  const [description, setDescription] = useState(item.descriptionMd);
  const [startAt, setStartAt] = useState(day(item.startAt));
  const [dueAt, setDueAt] = useState(day(item.dueAt));
  const save = async (body: Record<string, unknown>) => {
    try {
      onChange(await api.patchDraftItem(detail.draft.id, item.id, body));
    } catch (err) {
      onError(err);
    }
  };
  return (
    <div className="draft-fields">
      <button type="button" className="draft-back" onClick={onBack}>回到父项</button>
      <Field label="标题">
        <input value={title} disabled={disabled} maxLength={500} onChange={(event) => setTitle(event.target.value)} onBlur={() => {
          if (title.trim() && title.trim() !== item.title) void save({ title: title.trim() });
        }} />
      </Field>
      <Field label="描述">
        <textarea value={description} disabled={disabled} rows={5} onChange={(event) => setDescription(event.target.value)} onBlur={() => {
          if (description !== item.descriptionMd) void save({ descriptionMd: description });
        }} />
      </Field>
      <Field label="标签">
        <div className="draft-labels">
          {detail.labels.map((label) => {
            const checked = item.labelIds.includes(label.id);
            return (
              <label key={label.id}>
                <input type="checkbox" checked={checked} disabled={disabled} onChange={() => {
                  const labelIds = checked ? item.labelIds.filter((id) => id !== label.id) : [...item.labelIds, label.id];
                  void api.setDraftItemLabels(detail.draft.id, item.id, labelIds).then(onChange).catch(onError);
                }} />
                {label.name}
              </label>
            );
          })}
        </div>
      </Field>
      <Choice label="状态" value={item.columnKey} options={columns.map((key) => [key, BOARD_COLUMN_LABELS[key]])} disabled={disabled} onChange={(columnKey) => void save({ columnKey })} />
      <Choice label="优先级" value={item.priority} options={priorities.map((key) => [key, TASK_PRIORITY_LABELS[key]])} disabled={disabled} onChange={(priority) => void save({ priority })} />
      <Field label="开始">
        <input type="date" value={startAt} disabled={disabled} onChange={(event) => {
          setStartAt(event.target.value);
          void save({ startAt: event.target.value });
        }} />
      </Field>
      <Field label="结束">
        <input type="date" value={dueAt} disabled={disabled} onChange={(event) => {
          setDueAt(event.target.value);
          void save({ dueAt: event.target.value });
        }} />
      </Field>
      <Field label="计划指派">
        <select value={item.agentId ?? ""} disabled={disabled} onChange={(event) => void save({ agentId: event.target.value })}>
          <option value="">未指派</option>
          {detail.agents.map((agent) => <option key={agent.id} value={agent.id}>{agent.name}</option>)}
        </select>
      </Field>
      <button type="button" className="draft-item-add" disabled={disabled} onClick={() => {
        if (!window.confirm(`删除子项「${item.title}」？`)) return;
        void api.deleteDraftItem(detail.draft.id, item.id).then((next) => {
          onChange(next);
          onBack();
        }).catch(onError);
      }}>删除子项</button>
    </div>
  );
}

function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <label className="draft-field">
      <span className="draft-field-label">{label}</span>
      {children}
    </label>
  );
}

function Choice({
  label,
  value,
  options,
  disabled,
  onChange,
}: {
  label: string;
  value: string;
  options: Array<[string, string]>;
  disabled: boolean;
  onChange: (value: string) => void;
}) {
  return (
    <Field label={label}>
      <select value={options.some(([key]) => key === value) ? value : options[0]?.[0] ?? ""} disabled={disabled} onChange={(event) => onChange(event.target.value)}>
        {options.map(([key, name]) => <option key={key} value={key}>{name}</option>)}
      </select>
    </Field>
  );
}
