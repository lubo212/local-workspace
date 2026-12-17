import { useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { Alert, BezelButton, DefaultInput, LinkButton, TextArea } from "@shadeui/ui";
import { ChevronDown, Copy, Library, Plug, Plus, Search } from "lucide-react";
import { Link, useNavigate, useParams, useSearchParams } from "react-router-dom";
import { UI_COPY, type CatalogEntry, type CatalogEntryBody, type McpConfig, type SkillFile } from "@goosefs/types";
import { api } from "../api/client";
import { MainHeader } from "../layout/MainHeader";
import { FilePicker, McpConfigurationPanel, SkillFilesPanel, readMcpSelection, readSkillSelection } from "./CatalogAssets";

type CatalogKind = "skills" | "mcp";
type CatalogImport =
  | { kind: "skills"; name: string; files: SkillFile[] }
  | { kind: "mcp"; name: string; configuration: McpConfig };
const catalogPaths = { skills: "/skills", mcp: "/mcp" } as const;

export function CatalogPage({ kind }: { kind: CatalogKind }) {
  const catalog = api[kind];
  const title = UI_COPY[kind];
  const label = kind === "skills" ? "Skill" : "MCP";
  const [entries, setEntries] = useState<CatalogEntry[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadAttempt, setLoadAttempt] = useState(0);
  const [loadError, setLoadError] = useState<string>();
  const [creating, setCreating] = useState(false);
  const [importing, setImporting] = useState(false);
  const [importDraft, setImportDraft] = useState<CatalogImport>();
  const [importError, setImportError] = useState<string>();
  const [params, setParams] = useSearchParams();
  const query = params.get("q") ?? "";
  const keyword = query.trim().toLocaleLowerCase();
  const matches = entries.filter((entry) =>
    entry.name.toLocaleLowerCase().includes(keyword) ||
    entry.description.toLocaleLowerCase().includes(keyword),
  );
  const path = catalogPaths[kind];
  const search = params.toString();
  const detailUrl = (entry: CatalogEntry, editing = false) => {
    const detailParams = new URLSearchParams(search);
    if (editing) detailParams.set("edit", "1");
    const detailSearch = detailParams.toString();
    return `${path}/${entry.id}${detailSearch ? `?${detailSearch}` : ""}`;
  };

  useEffect(() => {
    const controller = new AbortController();
    catalog.list(controller.signal)
      .then((rows) => {
        if (!controller.signal.aborted) setEntries(rows.sort(compareCatalogNames));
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

  const create = async (body: CatalogEntryBody) => {
    const created = importDraft?.kind === "skills"
      ? await api.importSkill(body, importDraft.files)
      : importDraft?.kind === "mcp"
        ? await api.importMcp(body, importDraft.configuration)
        : await catalog.create(body);
    setEntries((current) => [...current, created].sort(compareCatalogNames));
    setParams({}, { replace: true });
    setCreating(false);
    setImportDraft(undefined);
  };

  const importFiles = async (selection: File[], directory = false) => {
    if (importing || creating || importDraft) return;
    setImportError(undefined);
    setImporting(true);
    const file = selection[0]!;
    const filename = file.name.replace(/\.(zip|skill|json)$/i, "");
    try {
      if (kind === "skills") {
        const files = await readSkillSelection(selection, directory);
        if (!files.some(({ path, content }) => path === "SKILL.md" && content.trim())) {
          throw new Error("请上传包含有效 SKILL.md 的文件或目录");
        }
        const name = directory
          ? file.webkitRelativePath.split("/")[0]!
          : /\.(zip|skill)$/i.test(file.name) ? filename : "";
        setImportDraft({ kind, name, files });
      } else {
        const { configuration } = await readMcpSelection(file);
        setImportDraft({ kind, name: filename, configuration });
      }
    } catch (error) {
      setImportError(error instanceof Error ? error.message : "导入失败");
    } finally {
      setImporting(false);
    }
  };

  const formOpen = creating || Boolean(importDraft);
  const actionsDisabled = loading || Boolean(loadError) || formOpen || importing;
  return (
    <>
      <MainHeader items={[{ label: title }]} />
      <main className="page-body" aria-label={title}>
        <div className="catalog-content">
          <div className="catalog-upload">
            <FilePicker label={kind === "skills" ? "上传 Skill" : "导入 MCP 配置"}
              accept={kind === "mcp" ? ".json,application/json" : undefined}
              multiple={kind === "skills"} disabled={actionsDisabled}
              onSelect={(selection) => void importFiles(selection)} />
            {kind === "skills" ? (
              <FilePicker label="导入文件夹" directory multiple disabled={actionsDisabled}
                onSelect={(selection) => void importFiles(selection, true)} />
            ) : null}
            <BezelButton type="button" color="slate" size="sm" leftIcon={<Plus size={16} />}
              label={`新建 ${label}`} disabled={actionsDisabled} onClick={() => {
                setImportError(undefined);
                setCreating(true);
              }} />
          </div>
          {kind === "skills" && !formOpen ? (
            <p className="catalog-description">可选择 SKILL.md 和配套文本文件，或上传 .zip / .skill 压缩包。</p>
          ) : null}
          {importing ? <p className="catalog-description" role="status">正在读取文件…</p> : null}
          {importError ? <Alert status="error" variant="outline" size="sm" title={importError} showClose={false} /> : null}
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
          {entries.length > 0 ? (
            <label className="catalog-search">
              <Search size={16} aria-hidden />
              <input
                type="search"
                aria-label={`搜索 ${label}`}
                placeholder={`搜索 ${label}`}
                value={query}
                onChange={(event) => {
                  const value = event.target.value;
                  setParams(value ? { q: value } : {}, { replace: true });
                }}
              />
            </label>
          ) : null}
          {formOpen ? (
            <EntryForm initialName={importDraft?.name} onSave={create} onCancel={() => {
              setCreating(false);
              setImportDraft(undefined);
            }}>
              {importDraft?.kind === "skills" ? (
                <details className="catalog-description">
                  <summary>已读取 {importDraft.files.length} 个文件</summary>
                  <ul>{importDraft.files.map(({ path }) => <li key={path}>{path}</li>)}</ul>
                </details>
              ) : null}
              {importDraft?.kind === "mcp" ? (
                <p className="catalog-description">
                  已读取 {importDraft.configuration.type === "stdio" ? "STDIO" : "HTTP"} 配置
                </p>
              ) : null}
            </EntryForm>
          ) : null}
          {!loading && !loadError && !formOpen && entries.length === 0 ? (
            <p className="page-lead">还没有 {label}</p>
          ) : null}
          {entries.length > 0 && matches.length === 0 ? (
            <p className="page-lead">没有匹配的 {label}</p>
          ) : null}
          {matches.length > 0 ? (
            <ul className="catalog-list">
              {matches.map((entry) => (
                <EntryRow
                  key={entry.id}
                  entry={entry}
                  kind={kind}
                  detailUrl={detailUrl(entry)}
                  editUrl={detailUrl(entry, true)}
                />
              ))}
            </ul>
          ) : null}
        </div>
      </main>
    </>
  );
}

function compareCatalogNames(a: CatalogEntry, b: CatalogEntry) {
  return a.name.localeCompare(b.name, "zh-CN") || a.id.localeCompare(b.id);
}

function EntryRow({ entry, kind, detailUrl, editUrl }: {
  entry: CatalogEntry;
  kind: CatalogKind;
  detailUrl: string;
  editUrl: string;
}) {
  const [open, setOpen] = useState(false);
  const Icon = kind === "skills" ? Library : Plug;
  return (
    <li className="catalog-row">
      <button
        type="button"
        className="catalog-toggle"
        aria-expanded={open}
        aria-controls={`catalog-entry-${entry.id}`}
        onClick={() => setOpen(!open)}
      >
        <Icon size={16} aria-hidden />
        <span>{entry.name}</span>
        <ChevronDown size={16} aria-hidden />
      </button>
      <div id={`catalog-entry-${entry.id}`} hidden={!open}>
        {open ? (
          <div className="catalog-details">
            <p className="catalog-description">{entry.description || "暂无描述"}</p>
            <CatalogId entry={entry} />
            <div className="catalog-actions">
              <Link to={editUrl}>编辑</Link>
              <Link to={detailUrl}>查看详情</Link>
            </div>
          </div>
        ) : null}
      </div>
    </li>
  );
}

function CatalogId({ entry }: { entry: CatalogEntry }) {
  const [copyStatus, setCopyStatus] = useState("");
  const idInput = useRef<HTMLInputElement>(null);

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
    <>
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
    </>
  );
}

export function CatalogDetailPage({ kind }: { kind: CatalogKind }) {
  const { id = "" } = useParams();
  return <CatalogDetail key={id} kind={kind} id={id} />;
}

function CatalogDetail({ kind, id }: { kind: CatalogKind; id: string }) {
  const catalog = api[kind];
  const title = UI_COPY[kind];
  const label = kind === "skills" ? "Skill" : "MCP";
  const [params, setParams] = useSearchParams();
  const navigate = useNavigate();
  const [entry, setEntry] = useState<CatalogEntry>();
  const [loadError, setLoadError] = useState<string>();
  const [actionError, setActionError] = useState<string>();
  const [deleting, setDeleting] = useState(false);
  const [saved, setSaved] = useState(false);
  const editing = params.get("edit") === "1";
  const query = params.get("q");
  const listUrl = catalogPaths[kind] + (query ? `?${new URLSearchParams({ q: query })}` : "");

  useEffect(() => {
    const controller = new AbortController();
    catalog.get(id, controller.signal)
      .then((next) => {
        if (!controller.signal.aborted) setEntry(next);
      })
      .catch((error: unknown) => {
        if (!controller.signal.aborted) {
          setLoadError(error instanceof Error ? error.message : "加载失败");
        }
      });
    return () => controller.abort();
  }, [catalog, id]);

  const setEditing = (edit: boolean) => {
    const next = new URLSearchParams(params);
    if (edit) next.set("edit", "1");
    else next.delete("edit");
    setParams(next, { replace: true });
    setActionError(undefined);
    setSaved(false);
  };

  const save = async (body: CatalogEntryBody) => {
    const updated = await catalog.update(id, body);
    setEntry(updated);
    setEditing(false);
    setSaved(true);
  };

  const remove = async () => {
    if (!entry || deleting) return;
    const resource = kind === "skills" ? "关联文件" : "连接配置";
    if (!window.confirm(`确定删除「${entry.name}」？${resource}也会删除。`)) return;
    setDeleting(true);
    setActionError(undefined);
    try {
      await catalog.remove(id);
      navigate(listUrl, { replace: true });
    } catch (error) {
      setActionError(error instanceof Error ? error.message : "删除失败");
    } finally {
      setDeleting(false);
    }
  };

  return (
    <>
      <MainHeader items={[{ label: title, to: listUrl }, { label: entry?.name ?? `${label} 详情` }]} />
      <main className="page-body" aria-label={`${label} 详情`}>
        <div className="catalog-content">
          {loadError ? (
            <>
              <Alert status="error" variant="outline" size="sm" title={loadError} showClose={false} />
              <Link to={listUrl}>返回列表</Link>
            </>
          ) : null}
          {!loadError && !entry ? <p className="page-lead" role="status">加载中…</p> : null}
          {entry ? (
            <section className="catalog-panel">
              <header className="catalog-detail-header">
                <h1>{entry.name}</h1>
                {!editing ? (
                  <div className="catalog-actions">
                    <LinkButton type="button" size="sm" label={UI_COPY.edit} disabled={deleting} onClick={() => setEditing(true)} />
                    <LinkButton type="button" size="sm" color="danger" label={UI_COPY.delete} disabled={deleting} onClick={() => void remove()} />
                  </div>
                ) : null}
              </header>
              {editing ? (
                <EntryForm entry={entry} onSave={save} onCancel={() => setEditing(false)} />
              ) : (
                <>
                  <p className="catalog-description">{entry.description || "暂无描述"}</p>
                  <CatalogId entry={entry} />
                </>
              )}
              {actionError ? <Alert status="error" variant="outline" size="sm" title={actionError} showClose={false} /> : null}
              {saved ? <p className="catalog-copy-status" role="status">已保存</p> : null}
            </section>
          ) : null}
          {entry && (kind === "skills" ? <SkillFilesPanel id={id} /> : <McpConfigurationPanel id={id} />)}
        </div>
      </main>
    </>
  );
}

function EntryForm({ entry, initialName, children, onSave, onCancel }: {
  entry?: CatalogEntry;
  initialName?: string;
  children?: ReactNode;
  onSave: (body: CatalogEntryBody) => Promise<void>;
  onCancel: () => void;
}) {
  const [name, setName] = useState(entry?.name ?? initialName ?? "");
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
      {children}
      {error ? <Alert status="error" variant="outline" size="sm" title={error} showClose={false} /> : null}
      <div className="catalog-actions">
        <LinkButton type="button" label="取消" disabled={busy} onClick={onCancel} />
        <BezelButton type="submit" color="slate" label="保存" disabled={busy} isLoading={busy} />
      </div>
    </form>
  );
}
