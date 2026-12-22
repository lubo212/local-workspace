import { Paperclip, Trash2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Alert, BezelButton } from "@shadeui/ui";
import { api, type TaskAttachment } from "../../api/client";

const ATTACHMENT_ACCEPT =
  ".png,.jpg,.jpeg,.gif,.webp,.pdf,.txt,.md,.csv,.json,.zip,.rs,.py,.js,.ts,.tsx,.jsx,.go,.java,.c,.h,.cpp,.cc,.hpp,.css,.html,.xml,.yml,.yaml,.toml,.sql,.sh,.vue,.svelte,.kt,.swift,.rb,.php,.cs";
const ALLOWED_EXTENSIONS = new Set(
  ATTACHMENT_ACCEPT.split(",").map((item) => item.slice(1)),
);
const MAX_FILES = 5;
const MAX_BYTES = 8 * 1024 * 1024;

type Props = {
  taskId: string;
  onChanged?: () => void;
};

function fileExtension(name: string): string {
  const dot = name.lastIndexOf(".");
  if (dot < 0 || dot === name.length - 1) return "";
  return name.slice(dot + 1).toLowerCase();
}

function isImageAttachment(item: TaskAttachment): boolean {
  if (item.mime.startsWith("image/")) return true;
  const ext = fileExtension(item.name);
  return ext === "png" || ext === "jpg" || ext === "jpeg" || ext === "gif" || ext === "webp";
}

function publicHref(item: TaskAttachment): string {
  return item.publicUrl || `/files/task-attachments/${item.id}`;
}

function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function validateFiles(files: File[]): string | null {
  if (files.length === 0) return "请选择要上传的文件";
  if (files.length > MAX_FILES) return `一次最多上传 ${MAX_FILES} 个文件`;
  for (const file of files) {
    if (file.size > MAX_BYTES) return `「${file.name}」超过 8 MiB`;
    const ext = fileExtension(file.name);
    if (!ext || !ALLOWED_EXTENSIONS.has(ext)) {
      return `不支持的文件类型：${file.name}`;
    }
  }
  return null;
}

export function TaskAttachmentsSection({ taskId, onChanged }: Props) {
  const [attachments, setAttachments] = useState<TaskAttachment[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [loading, setLoading] = useState(true);
  const [loaded, setLoaded] = useState(false);
  const fileRef = useRef<HTMLInputElement>(null);

  const reload = async () => {
    const data = await api.taskAttachments(taskId);
    setAttachments(data);
  };

  useEffect(() => {
    let cancelled = false;
    setAttachments([]);
    setError(null);
    setBusy(false);
    setLoading(true);
    setLoaded(false);
    void api
      .taskAttachments(taskId)
      .then((data) => {
        if (!cancelled) {
          setAttachments(data);
          setLoaded(true);
        }
      })
      .catch((err) => {
        if (!cancelled) {
          setError(err instanceof Error ? err.message : "加载附件失败");
        }
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [taskId]);

  const onPick = () => {
    if (busy) return;
    fileRef.current?.click();
  };

  const onFiles = async (list: FileList | null) => {
    const files = list ? Array.from(list) : [];
    if (fileRef.current) fileRef.current.value = "";
    if (busy || files.length === 0) return;
    const invalid = validateFiles(files);
    if (invalid) {
      setError(invalid);
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await api.uploadTaskAttachments(taskId, files);
      await reload();
      onChanged?.();
    } catch (err) {
      setError(err instanceof Error ? err.message : "上传失败");
    } finally {
      setBusy(false);
    }
  };

  const onDelete = async (attachmentId: string) => {
    if (busy) return;
    const previous = attachments;
    setBusy(true);
    setError(null);
    setAttachments((current) => current.filter((item) => item.id !== attachmentId));
    try {
      await api.deleteTaskAttachment(taskId, attachmentId);
      onChanged?.();
    } catch (err) {
      setAttachments(previous);
      setError(err instanceof Error ? err.message : "删除失败");
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="task-attachments-section" aria-label="附件">
      <div className="task-attachments-header">
        <h3 className="task-attachments-heading">附件</h3>
        <BezelButton
          type="button"
          color="slate"
          size="sm"
          label={busy ? "上传中…" : "添加附件"}
          disabled={busy}
          onClick={onPick}
        />
      </div>

      <input
        ref={fileRef}
        type="file"
        hidden
        multiple
        accept={ATTACHMENT_ACCEPT}
        onChange={(event) => void onFiles(event.target.files)}
      />

      {error ? (
        <Alert
          status="error"
          variant="outline"
          size="sm"
          title={error}
          showClose={false}
        />
      ) : null}

      {loading ? <p className="task-attachments-empty">加载中…</p> : null}

      {!loading && loaded && attachments.length === 0 ? (
        <button
          type="button"
          className="task-attachments-empty-action"
          disabled={busy}
          onClick={onPick}
        >
          <Paperclip size={16} aria-hidden />
          还没有附件，添加第一个文件
        </button>
      ) : null}

      {attachments.length > 0 ? (
        <ul className="task-attachments-list">
          {attachments.map((item) => {
            const href = publicHref(item);
            const image = isImageAttachment(item);
            return (
              <li key={item.id} className="task-attachments-item">
                <a
                  className={
                    image
                      ? "task-attachments-link is-image"
                      : "task-attachments-link"
                  }
                  href={href}
                  target="_blank"
                  rel="noreferrer"
                >
                  {image ? (
                    <img
                      className="task-attachments-thumb"
                      src={href}
                      alt={item.name}
                    />
                  ) : null}
                  <span className="task-attachments-meta">
                    <span className="task-attachments-name">{item.name}</span>
                    <span className="task-attachments-size">
                      {formatSize(item.size)}
                    </span>
                  </span>
                </a>
                <button
                  type="button"
                  className="btn-ghost task-attachments-delete"
                  disabled={busy}
                  aria-label={`删除${item.name}`}
                  onClick={() => void onDelete(item.id)}
                >
                  <Trash2 size={14} aria-hidden />
                  删除
                </button>
              </li>
            );
          })}
        </ul>
      ) : null}
    </section>
  );
}
