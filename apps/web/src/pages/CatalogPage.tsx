import { useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { Alert, BezelButton, DefaultInput, LinkButton, TextArea } from "@shadeui/ui";
import { ChevronDown, Copy, Plus } from "lucide-react";
import { UI_COPY, type CatalogEntry, type CatalogEntryBody } from "@goosefs/types";
import { api } from "../api/client";
import { MainHeader } from "../layout/MainHeader";

type CatalogKind = "skills" | "mcp";
type Draft = { entry?: CatalogEntry };

export function CatalogPage({ kind }: { kind: CatalogKind }) {
  const catalog = api[kind];
  const title = UI_COPY[kind];
  const label = kind === "skills" ? "Skill" : "MCP";
  const [entries, setEntries] = useState<CatalogEntry[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadAttempt, setLoadAttempt] = useState(0);
  const [loadError, setLoadError] = useState<string>();
  const [deleteError, setDeleteError] = useState<string>();
  const [draft, setDraft] = useState<Draft | null>(null);
  const [deleting, setDeleting] = useState(false);

  useEffect(() => {
    const controller = new AbortController();
    catalog.list(controller.signal)
      .then((rows) => {
        if (!controller.signal.aborted) setEntries(rows);
      })
      .catch((error: unknown) => {
        if (!controller.signal.aborted) {
          setLoadError(error instanceof Error ? error.message : "加载失败");
        }
      })
      .finally(() => {
        if (!controller.signal.aborted) setLoading(false);
      });
    return () => controller.abort();
  }, [catalog, loadAttempt]);

  const save = async (body: CatalogEntryBody) => {
    const id = draft?.entry?.id;
    if (id) {
      const updated = await catalog.update(id, body);
      setEntries((current) => current.map((entry) => entry.id === id ? updated : entry));
    } else {
      const created = await catalog.create(body);
      setEntries((current) => [...current, created]);
    }
    setDraft(null);
  };

  const remove = async (entry: CatalogEntry) => {
    if (draft || deleting || !window.confirm(`确定删除「${entry.name}」？`)) return;
    setDeleting(true);
    setDeleteError(undefined);
    try {
      await catalog.remove(entry.id);
      setEntries((current) => current.filter((row) => row.id !== entry.id));
    } catch (error) {
      setDeleteError(error instanceof Error ? error.message : "删除失败");
    } finally {
      setDeleting(false);
    }
  };

  const disabled = deleting || draft !== null;
  return (
    <>
      <MainHeader items={[{ label: title }]} trailing={
        <BezelButton
          type="button"
          color="slate"
          size="sm"
          leftIcon={<Plus size={16} />}
          label={`新建 ${label}`}
          disabled={loading || Boolean(loadError) || disabled}
          onClick={() => setDraft({})}
        />
      } />
      <main className="page-body" aria-label={title}>
        <div className="catalog-content">
          {loading ? <p className="page-lead" role="status">加载中…</p> : null}
          {loadError ? (
            <>
              <Alert status="error" variant="outline" size="sm" title={loadError} showClose={false} />
              <LinkButton type="button" label="重试" onClick={() => {
                setLoadError(undefined);
                setLoading(true);
                setLoadAttempt((value) => value + 1);
              }} />
            </>
          ) : null}
          {deleteError ? <Alert status="error" variant="outline" size="sm" title={deleteError} showClose={false} /> : null}
          {draft && !draft.entry ? <EntryForm onSave={save} onCancel={() => setDraft(null)} /> : null}
          {!loading && !loadError && !draft && entries.length === 0 ? (
            <p className="page-lead">还没有 {label}</p>
          ) : null}
          {entries.length > 0 ? (
            <ul className="catalog-list">
              {entries.map((entry) => (
                <EntryRow
                  key={entry.id}
                  entry={entry}
                  disabled={disabled}
                  onEdit={() => setDraft({ entry })}
                  onDelete={() => void remove(entry)}
                >
                  {draft?.entry?.id === entry.id ? (
                    <EntryForm entry={entry} onSave={save} onCancel={() => setDraft(null)} />
                  ) : null}
                </EntryRow>
              ))}
            </ul>
          ) : null}
        </div>
      </main>
    </>
  );
}

function EntryRow({ entry, disabled, onEdit, onDelete, children }: {
  entry: CatalogEntry;
  disabled: boolean;
  onEdit: () => void;
  onDelete: () => void;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const [copyStatus, setCopyStatus] = useState("");
  const idInput = useRef<HTMLInputElement>(null);
  const expanded = open || Boolean(children);

  const copyId = async () => {
    const input = idInput.current;
    if (!input) return;
    try {
      if (navigator.clipboard) {
        await navigator.clipboard.writeText(entry.id);
      } else {
        input.focus();
        input.select();
        if (!document.execCommand("copy")) throw new Error();
      }
      setCopyStatus("已复制");
    } catch {
      input.focus();
      input.select();
      setCopyStatus("已选中 ID，请手动复制");
    }
  };

  return (
    <li className="catalog-row">
      <button
        type="button"
        className="catalog-toggle"
        aria-expanded={expanded}
        aria-controls={`catalog-entry-${entry.id}`}
        disabled={Boolean(children)}
        onClick={() => {
          setOpen(!open);
          setCopyStatus("");
        }}
      >
        <span>{entry.name}</span>
        <ChevronDown size={16} aria-hidden />
      </button>
      <div id={`catalog-entry-${entry.id}`} hidden={!expanded}>
        {expanded ? (
          <div className="catalog-details">
            {children ?? (
              <>
                <p className="catalog-description">{entry.description || "暂无描述"}</p>
                <div className="catalog-id">
                  <label htmlFor={`catalog-id-${entry.id}`}>ID</label>
                  <input id={`catalog-id-${entry.id}`} ref={idInput} value={entry.id} readOnly />
                  <LinkButton
                    type="button"
                    size="sm"
                    iconOnly
                    showLeftIcon
                    leftIcon={<Copy size={14} />}
                    aria-label="复制 ID"
                    title="复制 ID"
                    onClick={() => void copyId()}
                  />
                </div>
                {copyStatus ? <span className="catalog-copy-status" role="status">{copyStatus}</span> : null}
                <div className="catalog-actions">
                  <LinkButton type="button" size="sm" label={UI_COPY.edit} disabled={disabled} onClick={onEdit} />
                  <LinkButton type="button" color="danger" size="sm" label={UI_COPY.delete} disabled={disabled} onClick={onDelete} />
                </div>
              </>
            )}
          </div>
        ) : null}
      </div>
    </li>
  );
}

function EntryForm({ entry, onSave, onCancel }: {
  entry?: CatalogEntry;
  onSave: (body: CatalogEntryBody) => Promise<void>;
  onCancel: () => void;
}) {
  const [name, setName] = useState(entry?.name ?? "");
  const [description, setDescription] = useState(entry?.description ?? "");
  const [error, setError] = useState<string>();
  const [invalidField, setInvalidField] = useState<"name" | "description">();
  const [busy, setBusy] = useState(false);

  const clearError = () => {
    setError(undefined);
    setInvalidField(undefined);
  };

  const submit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (busy) return;
    const form = event.currentTarget;
    const body = { name: name.trim(), description: description.trim() };
    const reject = (field: "name" | "description", message: string) => {
      setError(message);
      setInvalidField(field);
      const control = form.elements.namedItem(field);
      if (control instanceof HTMLElement) control.focus();
    };
    if (!body.name) {
      reject("name", "请填写名称");
      return;
    }
    if (Array.from(body.name).length > 80) {
      reject("name", "名称最多 80 个字符");
      return;
    }
    if (Array.from(body.description).length > 2000) {
      reject("description", "描述最多 2000 个字符");
      return;
    }
    clearError();
    setBusy(true);
    try {
      await onSave(body);
    } catch (err) {
      setError(err instanceof Error ? err.message : "保存失败");
    } finally {
      setBusy(false);
    }
  };

  return (
    <form className="catalog-form" onSubmit={(event) => void submit(event)}>
      <DefaultInput
        name="name"
        headerLabel="名称"
        showHeaderLabel
        aria-label="名称"
        aria-required
        aria-invalid={invalidField === "name"}
        error={invalidField === "name"}
        autoFocus
        readOnly={busy}
        value={name}
        onChange={(event) => {
          setName(event.target.value);
          clearError();
        }}
      />
      <TextArea
        name="description"
        headerLabel="描述（可选）"
        showHeaderLabel
        aria-label="描述（可选）"
        aria-invalid={invalidField === "description"}
        readOnly={busy}
        rows={3}
        value={description}
        onChange={(event) => {
          setDescription(event.target.value);
          clearError();
        }}
      />
      {error ? <Alert status="error" variant="outline" size="sm" title={error} showClose={false} /> : null}
      <div className="catalog-actions">
        <LinkButton type="button" label="取消" disabled={busy} onClick={onCancel} />
        <BezelButton type="submit" color="slate" label="保存" disabled={busy} isLoading={busy} />
      </div>
    </form>
  );
}
