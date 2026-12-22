export const CHAT_ATTACHMENT_ACCEPT =
  ".png,.jpg,.jpeg,.gif,.webp,.pdf,.txt,.md,.csv,.json,.zip,.rs,.py,.js,.ts,.tsx,.jsx,.go,.java,.c,.h,.cpp,.cc,.css,.html,.xml,.yml,.yaml,.toml,.sql,.sh,.vue,.kt,.swift,.rb,.php,.cs";

export const MAX_CHAT_FILES = 5;
export const MAX_CHAT_FILE_BYTES = 8 * 1024 * 1024;

const ALLOWED_EXTENSIONS = new Set(
  CHAT_ATTACHMENT_ACCEPT.split(",").map((item) => item.replace(/^\./, "").toLowerCase()),
);

const MIME_EXT: Record<string, string> = {
  "image/png": "png",
  "image/jpeg": "jpg",
  "image/jpg": "jpg",
  "image/webp": "webp",
  "image/gif": "gif",
};

export function chatFileExtension(name: string): string {
  const base = name.trim().split(/[/\\]/).pop() ?? "";
  const dot = base.lastIndexOf(".");
  return dot >= 0 ? base.slice(dot + 1).toLowerCase() : "";
}

export function isChatImageFile(file: File): boolean {
  if (file.type.startsWith("image/")) return true;
  return ["png", "jpg", "jpeg", "gif", "webp"].includes(chatFileExtension(file.name));
}

export function validateChatFile(file: File): string | null {
  if (file.size === 0 || file.size > MAX_CHAT_FILE_BYTES) return "附件大小不合法";
  if (!ALLOWED_EXTENSIONS.has(chatFileExtension(file.name))) return "不支持的附件类型";
  return null;
}

export function chatFilesError(files: File[]): string | null {
  if (files.length > MAX_CHAT_FILES) return "一轮最多 5 个附件";
  for (const file of files) {
    const error = validateChatFile(file);
    if (error) return error;
  }
  return null;
}

function pad2(value: number): string {
  return String(value).padStart(2, "0");
}

function screenshotStamp(now = new Date()): string {
  return `${pad2(now.getHours())}${pad2(now.getMinutes())}${pad2(now.getSeconds())}`;
}

function screenshotExt(file: File): string {
  const fromMime = MIME_EXT[file.type.toLowerCase()];
  if (fromMime) return fromMime;
  const ext = chatFileExtension(file.name);
  if (ext === "jpeg") return "jpg";
  if (ext === "png" || ext === "jpg" || ext === "webp" || ext === "gif") return ext;
  return "png";
}

function needsScreenshotName(file: File): boolean {
  const name = file.name.trim();
  if (!name) return true;
  if (!chatFileExtension(name)) return true;
  return /^(image|blob|untitled)\.(png|jpe?g|gif|webp)$/i.test(name);
}

export function renameClipboardImage(file: File, index = 0, now = new Date()): File {
  if (!needsScreenshotName(file)) return file;
  const suffix = index > 0 ? `-${index + 1}` : "";
  const name = `截图-${screenshotStamp(now)}${suffix}.${screenshotExt(file)}`;
  return new File([file], name, { type: file.type || `image/${screenshotExt(file)}`, lastModified: file.lastModified });
}

export function clipboardImageFiles(data: DataTransfer | null): File[] {
  if (!data) return [];
  const collected: File[] = [];
  const seen = new Set<string>();
  const push = (file: File | null) => {
    if (!file || !isChatImageFile(file)) return;
    const key = `${file.size}:${file.type}:${file.lastModified}:${file.name}`;
    if (seen.has(key)) return;
    seen.add(key);
    collected.push(file);
  };
  if (data.items) {
    for (const item of Array.from(data.items)) {
      if (item.kind === "file") push(item.getAsFile());
    }
  }
  if (collected.length === 0) {
    for (const file of Array.from(data.files)) push(file);
  }
  const now = new Date();
  return collected.map((file, index) => renameClipboardImage(file, index, now));
}

export function mergePendingFiles(current: File[], incoming: File[]): { files: File[]; error: string | null } {
  const next = [...current];
  let error: string | null = null;
  for (const file of incoming) {
    if (next.length >= MAX_CHAT_FILES) {
      error = "一轮最多 5 个附件";
      break;
    }
    const problem = validateChatFile(file);
    if (problem) {
      error = problem;
      continue;
    }
    next.push(file);
  }
  return { files: next, error };
}
