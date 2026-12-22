import { useEffect, useState } from "react";
import type { ChatAttachmentDto } from "@goosefs/types";
import { api } from "../../api/client";
import { isChatImageFile } from "./chatAttachments";

export function MessageFile({ item }: { item: ChatAttachmentDto }) {
  const [url, setUrl] = useState("");
  useEffect(() => {
    if (!item.mime.startsWith("image/")) return;
    let alive = true;
    let objectUrl = "";
    api.chatAttachment(item.id).then((blob) => {
      if (!alive) return;
      objectUrl = URL.createObjectURL(blob);
      setUrl(objectUrl);
    }).catch(() => {});
    return () => {
      alive = false;
      if (objectUrl) URL.revokeObjectURL(objectUrl);
    };
  }, [item.id, item.mime]);
  if (url) return <img className="qa-attachment-thumb" src={url} alt={item.name} />;
  return <span className="qa-attachment-name">{item.name}</span>;
}

export function MessageFiles({ items }: { items: ChatAttachmentDto[] | undefined }) {
  if (!items?.length) return null;
  return (
    <div className="qa-message-files">
      {items.map((item) => <MessageFile key={item.id} item={item} />)}
    </div>
  );
}

function PendingThumb({ file }: { file: File }) {
  const [url, setUrl] = useState("");
  useEffect(() => {
    if (!isChatImageFile(file)) return;
    const objectUrl = URL.createObjectURL(file);
    setUrl(objectUrl);
    return () => URL.revokeObjectURL(objectUrl);
  }, [file]);
  if (!url) return <span>{file.name}</span>;
  return (
    <>
      <img className="qa-pending-thumb" src={url} alt={file.name} />
      <span>{file.name}</span>
    </>
  );
}

export function PendingChatFiles({
  files,
  onRemove,
}: {
  files: File[];
  onRemove: (index: number) => void;
}) {
  if (!files.length) return null;
  return (
    <ul className="qa-pending-files">
      {files.map((file, index) => (
        <li key={`${file.name}-${file.size}-${file.lastModified}-${index}`} className="qa-pending-file">
          <PendingThumb file={file} />
          <button
            type="button"
            aria-label={`移除${file.name}`}
            onClick={() => onRemove(index)}
          >
            ×
          </button>
        </li>
      ))}
    </ul>
  );
}
