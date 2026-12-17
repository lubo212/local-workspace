import { useEffect, useRef, useState, type ChangeEvent, type FormEvent } from "react";
import { Alert, BezelButton, LinkButton, TextArea } from "@shadeui/ui";
import { FolderOpen, Upload } from "lucide-react";
import type { McpConfig, SkillFile } from "@goosefs/types";
import { api } from "../api/client";

const MIB = 1024 * 1024;
const MAX_SKILL_BYTES = 8 * MIB;
const MAX_SKILL_FILES = 128;
const encoder = new TextEncoder();

function decodeText(data: ArrayBuffer | Uint8Array, name: string) {
  try {
    const content = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(data);
    if (content.includes("\0")) throw new Error();
    return content;
  } catch {
    throw new Error(`文件「${name}」须为 UTF-8 文本`);
  }
}

async function readText(file: File, maxBytes: number) {
  if (file.size > maxBytes) throw new Error(`文件「${file.name}」超过大小限制`);
  return decodeText(await file.arrayBuffer(), file.name);
}

function validateSkillPath(path: string) {
  if (
    encoder.encode(path).length > 512 ||
    path.split("/").some((part) => !part || part === "." || part === ".." || part.trim() !== part) ||
    /[\\:\u0000-\u001f\u007f-\u009f]/u.test(path)
  ) {
    throw new Error("文件名应为 Skill 目录下的相对路径");
  }
}

async function readSkillArchive(file: File): Promise<SkillFile[]> {
  if (file.size > 10 * MIB) throw new Error("压缩包最多 10 MiB");
  const { Unzip, UnzipInflate } = await import("fflate");
  const data = new Uint8Array(await file.arrayBuffer());
  if (data.length < 22 || data[0] !== 0x50 || data[1] !== 0x4b || data[2] !== 3 || data[3] !== 4) {
    throw new Error("请选择包含 SKILL.md 的有效 ZIP 或 .skill 压缩包");
  }
  const bytes = new DataView(data.buffer);
  let hasEndRecord = false;
  for (let offset = data.length - 22; offset >= Math.max(0, data.length - 65557); offset--) {
    if (bytes.getUint32(offset, true) === 0x06054b50 &&
        offset + 22 + bytes.getUint16(offset + 20, true) === data.length) {
      hasEndRecord = true;
      break;
    }
  }
  if (!hasEndRecord) throw new Error("压缩包不完整");

  const files: SkillFile[] = [];
  const paths = new Set<string>();
  let totalSize = 0;
  let entries = 0;
  let activeFiles = 0;
  const archive = new Unzip((entry) => {
    const directory = entry.name.endsWith("/");
    const path = directory ? entry.name.slice(0, -1) : entry.name;
    validateSkillPath(path);
    if (++entries > MAX_SKILL_FILES * 4) throw new Error("压缩包内的文件和目录过多");
    if (directory || path.startsWith("__MACOSX/") || path.split("/").at(-1) === ".DS_Store") return;
    if (paths.has(path)) throw new Error("压缩包包含重复文件路径");
    paths.add(path);
    if (paths.size > MAX_SKILL_FILES) throw new Error("最多导入 128 个文件");

    const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
    const content: string[] = [];
    let size = 0;
    activeFiles++;
    entry.ondata = (err, chunk, final) => {
      if (err) throw err;
      size += chunk.length;
      totalSize += chunk.length;
      if (size > MIB || totalSize > MAX_SKILL_BYTES) {
        throw new Error("单文件最多 1 MiB，合计最多 8 MiB");
      }
      let text: string;
      try {
        text = decoder.decode(chunk, { stream: !final });
        if (text.includes("\0")) throw new Error();
      } catch {
        throw new Error(`文件「${path}」须为 UTF-8 文本`);
      }
      content.push(text);
      if (final) {
        if (entry.originalSize !== undefined && entry.originalSize !== size) {
          throw new Error("压缩包中的文件大小不匹配");
        }
        files.push({ path, content: content.join("") });
        activeFiles--;
      }
    };
    entry.start();
  });
  archive.register(UnzipInflate);

  try {
    // Bound each inflate call even if ZIP headers advertise undersized files.
    const chunkSize = 4096;
    for (let start = 0; start < data.length; start += chunkSize) {
      const end = Math.min(start + chunkSize, data.length);
      archive.push(data.subarray(start, end), end === data.length);
    }
    if (activeFiles) throw new Error("压缩包中的文件不完整");
  } catch (err) {
    throw new Error(err instanceof Error ? `无法导入压缩包：${err.message}` : "无法导入压缩包");
  }

  if (paths.has("SKILL.md")) return files;
  const topDirectory = files[0]?.path.split("/")[0];
  if (topDirectory && paths.has(`${topDirectory}/SKILL.md`) &&
      files.every(({ path }) => path.startsWith(`${topDirectory}/`))) {
    return files.map(({ path, content }) => ({ path: path.slice(topDirectory.length + 1), content }));
  }
  throw new Error("压缩包须包含一个 Skill，且其根目录须有 SKILL.md");
}

export async function readSkillSelection(files: File[], directory: boolean): Promise<SkillFile[]> {
  if (!directory && files.some((file) => /\.(zip|skill)$/i.test(file.name))) {
    if (files.length !== 1) throw new Error("每次请选择一个压缩包");
    return readSkillArchive(files[0]!);
  }
  if (files.length > MAX_SKILL_FILES || files.reduce((sum, file) => sum + file.size, 0) > MAX_SKILL_BYTES) {
    throw new Error("一次最多导入 128 个文件，合计最多 8 MiB");
  }
  const paths = new Set<string>();
  return Promise.all(files.map(async (file) => {
    const path = directory ? file.webkitRelativePath.split("/").slice(1).join("/") : file.name;
    validateSkillPath(path);
    if (paths.has(path)) throw new Error("导入的文件路径重复");
    paths.add(path);
    return { path, content: await readText(file, MIB) };
  }));
}

export function FilePicker({ label, accept, multiple, directory, disabled, onSelect }: {
  label: string;
  accept?: string;
  multiple?: boolean;
  directory?: boolean;
  disabled?: boolean;
  onSelect: (files: File[]) => void;
}) {
  const input = useRef<HTMLInputElement>(null);
  const pick = (event: ChangeEvent<HTMLInputElement>) => {
    const files = Array.from(event.target.files ?? []);
    event.target.value = "";
    if (files.length) onSelect(files);
  };
  return (
    <>
      <BezelButton type="button" label={label} size="sm" color="slate" disabled={disabled}
        leftIcon={directory ? <FolderOpen size={16} /> : <Upload size={16} />}
        onClick={() => input.current?.click()} />
      <input type="file" hidden accept={accept} multiple={multiple} disabled={disabled}
        ref={(element) => {
          input.current = element;
          if (directory) element?.setAttribute("webkitdirectory", "");
        }}
        onChange={pick} />
    </>
  );
}

function AssetStatus({ error, saved }: { error: string; saved?: boolean }) {
  return error
    ? <Alert status="error" variant="outline" size="sm" title={error} showClose={false} />
    : saved ? <p className="catalog-copy-status" role="status">已保存</p> : null;
}

export function SkillFilesPanel({ id }: { id: string }) {
  const [files, setFiles] = useState<SkillFile[] | null>(null);
  const [draft, setDraft] = useState<SkillFile[] | null>(null);
  const [selected, setSelected] = useState("SKILL.md");
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(true);
  const [loadingAttempt, setLoadingAttempt] = useState(0);
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState(false);
  const current = (draft ?? files)?.find((file) => file.path === selected);

  useEffect(() => {
    const controller = new AbortController();
    api.skillFiles(id, controller.signal)
      .then(({ files: next }) => {
        if (!controller.signal.aborted) setFiles(next);
      })
      .catch((err: unknown) => {
        if (!controller.signal.aborted) setError(err instanceof Error ? err.message : "读取文件失败");
      })
      .finally(() => {
        if (!controller.signal.aborted) setLoading(false);
      });
    return () => controller.abort();
  }, [id, loadingAttempt]);

  const importFiles = async (selection: File[], directory: boolean) => {
    if (!files || busy) return;
    setError("");
    setSaved(false);
    setBusy(true);
    try {
      const imported = await readSkillSelection(selection, directory);
      const next = new Map((draft ?? files).map((file) => [file.path, file]));
      if (!next.has("SKILL.md")) next.set("SKILL.md", { path: "SKILL.md", content: "" });
      for (const file of imported) next.set(file.path, file);
      setDraft([...next.values()]);
      setSelected(imported.find((file) => file.path === "SKILL.md")?.path ?? imported[0]!.path);
    } catch (err) {
      setError(err instanceof Error ? err.message : "导入文件失败");
    } finally {
      setBusy(false);
    }
  };

  const save = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!draft || busy) return;
    const primary = draft.find((file) => file.path === "SKILL.md");
    if (!primary?.content.trim()) {
      setSelected("SKILL.md");
      setError("请填写 SKILL.md 的内容");
      return;
    }
    const sizes = draft.map((file) => encoder.encode(file.content).length);
    if (draft.length > MAX_SKILL_FILES || sizes.some((size) => size > MIB) ||
        sizes.reduce((a, b) => a + b, 0) > MAX_SKILL_BYTES) {
      setError("最多保存 128 个文件，单文件 1 MiB，合计 8 MiB");
      return;
    }
    setError("");
    setBusy(true);
    try {
      await api.saveSkillFiles(id, draft);
      setFiles(draft);
      setDraft(null);
      setSaved(true);
    } catch (err) {
      setError(err instanceof Error ? err.message : "保存文件失败");
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="catalog-panel" aria-label="Skill 文件">
      <header className="catalog-detail-header">
        <h2>Skill 文件</h2>
        {files && !draft ? (
          <LinkButton type="button" label="编辑文件" size="sm" onClick={() => {
            setError("");
            setSaved(false);
            setSelected("SKILL.md");
            setDraft(files.length ? files : [{ path: "SKILL.md", content: "" }]);
          }} />
        ) : null}
      </header>
      {loading ? <p className="catalog-description" role="status">正在读取文件…</p> : null}
      {!loading && !files ? <LinkButton type="button" label="重试" onClick={() => {
        setError("");
        setLoading(true);
        setLoadingAttempt((value) => value + 1);
      }} /> : null}
      {files && !files.length && !draft ? <p className="catalog-description">暂无文件</p> : null}
      {files ? (
        <div className="catalog-upload">
          <FilePicker label="上传文件" multiple disabled={busy} onSelect={(selection) => void importFiles(selection, false)} />
          <FilePicker label="导入文件夹" directory multiple disabled={busy} onSelect={(selection) => void importFiles(selection, true)} />
        </div>
      ) : null}
      {draft ? (
        <form className="catalog-form" onSubmit={(event) => void save(event)}>
          <p className="catalog-description">同路径文件会替换当前草稿中的内容。保存后生效。</p>
          <FileSelect files={draft} selected={selected} onSelect={setSelected} />
          {current ? (
            <>
              <label className="catalog-file-source">
                <span>{current.path}</span>
                <textarea
                  aria-label="文件内容"
                  rows={10}
                  value={current.content}
                  readOnly={busy}
                  onChange={(event) => {
                    const content = event.target.value;
                    setDraft(draft.map((file) => file.path === selected ? { ...file, content } : file));
                    setError("");
                  }}
                />
              </label>
              {current.path !== "SKILL.md" ? (
                <LinkButton type="button" color="danger" size="sm" label="移除此文件" disabled={busy} onClick={() => {
                  setDraft(draft.filter((file) => file.path !== selected));
                  setSelected("SKILL.md");
                }} />
              ) : null}
            </>
          ) : null}
          <div className="catalog-actions">
            <LinkButton type="button" label="取消" disabled={busy} onClick={() => {
              setDraft(null);
              setSelected("SKILL.md");
              setError("");
            }} />
            <BezelButton type="submit" color="slate" label="保存文件" isLoading={busy} disabled={busy} />
          </div>
        </form>
      ) : null}
      {!draft && files?.length ? (
        <>
          <FileSelect files={files} selected={selected} onSelect={setSelected} />
          {current ? <pre className="catalog-file-preview">{current.content}</pre> : null}
        </>
      ) : null}
      <AssetStatus error={error} saved={saved} />
    </section>
  );
}

function FileSelect({ files, selected, onSelect }: {
  files: SkillFile[];
  selected: string;
  onSelect: (path: string) => void;
}) {
  return (
    <label className="catalog-file-select">
      <span>文件</span>
      <select value={selected} onChange={(event) => onSelect(event.target.value)}>
        {files.map(({ path }) => <option key={path} value={path}>{path}</option>)}
      </select>
    </label>
  );
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export function parseConfig(text: string): McpConfig {
  if (encoder.encode(text).length > 64 * 1024) throw new Error("MCP 配置最多 64 KiB");
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch {
    throw new Error("MCP 配置须为有效 JSON");
  }
  if (isRecord(value) && "mcpServers" in value) {
    if (!isRecord(value.mcpServers) || Object.keys(value.mcpServers).length !== 1) {
      throw new Error("一个条目只能导入一个 MCP 服务器");
    }
    value = Object.values(value.mcpServers)[0];
  }
  if (!isRecord(value)) throw new Error("MCP 配置须为 JSON 对象");
  const requestedType = value.type ?? (typeof value.command === "string" ? "stdio" : "http");
  const type = requestedType === "streamable-http" ? "http" : requestedType;
  if (type !== "stdio" && type !== "http") throw new Error("连接类型须为 stdio 或 http");
  // The API validates the selected transport and all of its fields.
  return { ...value, type } as McpConfig;
}

export async function readMcpSelection(file: File) {
  const text = (await readText(file, 64 * 1024)).replace(/^\uFEFF/, "");
  const configuration = parseConfig(text);
  return { text, configuration };
}

function configJson(config: McpConfig | null): string {
  return config ? JSON.stringify(config, null, 2) : "";
}

export function McpConfigurationPanel({ id }: { id: string }) {
  const [config, setConfig] = useState<McpConfig | null>();
  const [draft, setDraft] = useState<string | null>(null);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(true);
  const [loadingAttempt, setLoadingAttempt] = useState(0);
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState(false);

  useEffect(() => {
    const controller = new AbortController();
    api.mcpConfiguration(id, controller.signal)
      .then((next) => {
        if (!controller.signal.aborted) setConfig(next);
      })
      .catch((err: unknown) => {
        if (!controller.signal.aborted) setError(err instanceof Error ? err.message : "读取配置失败");
      })
      .finally(() => {
        if (!controller.signal.aborted) setLoading(false);
      });
    return () => controller.abort();
  }, [id, loadingAttempt]);

  const importConfig = async (selection: File[]) => {
    if (busy) return;
    setError("");
    setSaved(false);
    setBusy(true);
    try {
      const { text } = await readMcpSelection(selection[0]!);
      setDraft(text);
    } catch (err) {
      setError(err instanceof Error ? err.message : "导入配置失败");
    } finally {
      setBusy(false);
    }
  };

  const save = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (draft === null || busy) return;
    setError("");
    setBusy(true);
    try {
      setConfig(await api.saveMcpConfiguration(id, parseConfig(draft)));
      setDraft(null);
      setSaved(true);
    } catch (err) {
      setError(err instanceof Error ? err.message : "保存配置失败");
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="catalog-panel" aria-label="MCP 连接配置">
      <header className="catalog-detail-header">
        <h2>MCP 连接配置</h2>
        {config !== undefined && draft === null ? (
          <LinkButton type="button" size="sm" label={config ? "替换配置" : "添加配置"} onClick={() => {
            setSaved(false);
            setError("");
            setDraft(configJson(config));
          }} />
        ) : null}
      </header>
      {loading ? <p className="catalog-description" role="status">正在读取配置…</p> : null}
      {!loading && config === undefined ? <LinkButton type="button" label="重试" onClick={() => {
        setError("");
        setLoading(true);
        setLoadingAttempt((value) => value + 1);
      }} /> : null}
      {config === null && draft === null ? <p className="catalog-description">尚未配置</p> : null}
      {config && draft === null ? (
        <TextArea
          headerLabel="连接配置 JSON"
          showHeaderLabel
          aria-label="连接配置 JSON"
          rows={12}
          value={configJson(config)}
          readOnly
          spellCheck={false}
        />
      ) : null}
      {config !== undefined ? (
        <div className="catalog-upload">
          <FilePicker label="导入 JSON 配置" accept=".json,application/json" disabled={busy}
            onSelect={(selection) => void importConfig(selection)} />
        </div>
      ) : null}
      {draft !== null ? (
        <form className="catalog-form" onSubmit={(event) => void save(event)}>
          <TextArea
            headerLabel="连接配置 JSON"
            showHeaderLabel
            aria-label="连接配置 JSON"
            placeholder={'{"type":"http","url":"https://example.com/mcp"}'}
            rows={8}
            value={draft}
            readOnly={busy}
            spellCheck={false}
            autoComplete="off"
            onChange={(event) => {
              setDraft(event.target.value);
              setError("");
            }}
          />
          <p className="catalog-description">保存完整的 JSON。</p>
          <div className="catalog-actions">
            <LinkButton type="button" label="取消" disabled={busy} onClick={() => {
              setDraft(null);
              setError("");
            }} />
            <BezelButton type="submit" color="slate" label="保存配置" isLoading={busy} disabled={busy} />
          </div>
        </form>
      ) : null}
      <AssetStatus error={error} saved={saved} />
    </section>
  );
}
