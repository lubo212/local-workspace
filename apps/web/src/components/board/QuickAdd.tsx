import { Plus } from "lucide-react";
import { useState } from "react";
import { UI_COPY } from "@goosefs/types";

type Props = {
  onSubmit: (title: string) => Promise<void> | void;
};

export function QuickAdd({ onSubmit }: Props) {
  const [open, setOpen] = useState(false);
  const [title, setTitle] = useState("");
  const [busy, setBusy] = useState(false);

  const submit = async () => {
    const trimmed = title.trim();
    if (!trimmed || busy) return;
    setBusy(true);
    try {
      await onSubmit(trimmed);
      setTitle("");
      setOpen(false);
    } finally {
      setBusy(false);
    }
  };

  if (!open) {
    return (
      <button
        type="button"
        className="quick-add-trigger"
        onClick={() => setOpen(true)}
      >
        <Plus size={14} aria-hidden />
        {UI_COPY.newWorkItem}
      </button>
    );
  }

  return (
    <div className="quick-add-form">
      <input
        autoFocus
        className="quick-add-input"
        placeholder="工作项标题"
        value={title}
        disabled={busy}
        onChange={(e) => setTitle(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            void submit();
          }
          if (e.key === "Escape") {
            setOpen(false);
            setTitle("");
          }
        }}
        onBlur={() => {
          if (!title.trim()) {
            setOpen(false);
            return;
          }
          void submit();
        }}
      />
    </div>
  );
}
