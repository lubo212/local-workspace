import { ChevronDown, ChevronRight } from "lucide-react";
import { useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { calendarDayInShanghai } from "@goosefs/types";
import { Alert, BezelButton } from "@shadeui/ui";
import { api, type TaskProgressEntry } from "../../api/client";

function todayShanghai(): string {
  return calendarDayInShanghai(new Date());
}

function formatTime(iso: string): string {
  return new Intl.DateTimeFormat("zh-CN", {
    timeZone: "Asia/Shanghai",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hour12: false,
  }).format(new Date(iso));
}

type DayArticle = {
  day: string;
  entries: TaskProgressEntry[];
};

type Props = {
  taskId: string;
  onChanged?: () => void;
};

export function TaskProgressSection({ taskId, onChanged }: Props) {
  const [entries, setEntries] = useState<TaskProgressEntry[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [loading, setLoading] = useState(true);
  const [loaded, setLoaded] = useState(false);
  const [body, setBody] = useState("");
  const [expanded, setExpanded] = useState<Record<string, boolean>>({});
  const textareaRef = useRef<HTMLTextAreaElement>(null);

  const reload = async () => {
    const data = await api.taskProgress(taskId);
    setEntries(data);
  };

  useEffect(() => {
    let cancelled = false;
    setEntries([]);
    setError(null);
    setBody("");
    setExpanded({});
    setBusy(false);
    setLoading(true);
    setLoaded(false);
    void api
      .taskProgress(taskId)
      .then((data) => {
        if (!cancelled) {
          setEntries(data);
          setLoaded(true);
        }
      })
      .catch((err) => {
        if (!cancelled) {
          setError(err instanceof Error ? err.message : "加载工作进展失败");
        }
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [taskId]);

  const articles = useMemo(() => {
    const map = new Map<string, TaskProgressEntry[]>();
    for (const entry of entries) {
      const list = map.get(entry.entryDay) ?? [];
      list.push(entry);
      map.set(entry.entryDay, list);
    }
    const days = [...map.keys()].sort((a, b) => b.localeCompare(a));
    return days.map(
      (day): DayArticle => ({
        day,
        entries: (map.get(day) ?? []).slice().sort((a, b) =>
          a.createdAt.localeCompare(b.createdAt) || a.sortOrder - b.sortOrder,
        ),
      }),
    );
  }, [entries]);

  const focusComposer = () => {
    requestAnimationFrame(() => {
      textareaRef.current?.focus();
    });
  };

  const onSubmit = async (e: FormEvent) => {
    e.preventDefault();
    if (busy) return;
    if (!body.trim()) {
      setError("请填写工作进展");
      focusComposer();
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await api.createTaskProgress(taskId, {
        bodyMd: body.trim(),
        entryDay: todayShanghai(),
      });
      setBody("");
      await reload();
      setExpanded((prev) => ({ ...prev, [todayShanghai()]: true }));
      onChanged?.();
    } catch (err) {
      setError(err instanceof Error ? err.message : "记下失败");
      focusComposer();
    } finally {
      setBusy(false);
    }
  };

  const onDelete = async (entryId: string) => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      await api.deleteTaskProgress(taskId, entryId);
      await reload();
      onChanged?.();
    } catch (err) {
      setError(err instanceof Error ? err.message : "删除失败");
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="task-progress-section" aria-label="工作进展">
      <h3 className="task-progress-heading">工作进展</h3>

      {error ? (
        <Alert
          status="error"
          variant="outline"
          size="sm"
          title={error}
          showClose={false}
        />
      ) : null}

      <div className="task-progress-feed">
        {loading ? (
          <p className="task-progress-empty">加载中…</p>
        ) : null}
        {!loading && loaded && articles.length === 0 && error !== "请填写工作进展" ? (
          <p className="task-progress-empty">
            还没有工作进展，在下方写下第一句吧。
          </p>
        ) : null}
        {articles.map((article) => {
          const open = !!expanded[article.day];
          return (
            <article
              key={article.day}
              className={`journal-day-article${open ? " is-open" : ""}`}
            >
              <button
                type="button"
                className="journal-day-toggle"
                aria-expanded={open}
                onClick={() =>
                  setExpanded((prev) => ({
                    ...prev,
                    [article.day]: !prev[article.day],
                  }))
                }
              >
                {open ? (
                  <ChevronDown size={16} aria-hidden />
                ) : (
                  <ChevronRight size={16} aria-hidden />
                )}
                <span className="journal-day-heading">{article.day}</span>
                <span className="journal-day-count">
                  {article.entries.length} 条
                </span>
              </button>
              {open ? (
                <div className="journal-day-body">
                  {article.entries.map((entry) => (
                    <div key={entry.id} className="journal-entry-block">
                      <div className="journal-entry-time">
                        {formatTime(entry.createdAt)}
                        <button
                          type="button"
                          className="btn-ghost journal-entry-delete"
                          disabled={busy}
                          onClick={() => void onDelete(entry.id)}
                        >
                          删除
                        </button>
                      </div>
                      <p className="journal-entry-text">{entry.bodyMd}</p>
                    </div>
                  ))}
                </div>
              ) : null}
            </article>
          );
        })}
      </div>

      <form
        className="journal-composer task-progress-composer"
        onSubmit={(e) => void onSubmit(e)}
      >
        <textarea
          ref={textareaRef}
          value={body}
          onChange={(e) => {
            setBody(e.target.value);
            if (error === "请填写工作进展") setError(null);
          }}
          placeholder="记下今天做到哪…"
          disabled={busy}
          rows={3}
          aria-label="工作进展"
          aria-invalid={error === "请填写工作进展"}
        />
        <BezelButton
          type="submit"
          color="slate"
          size="sm"
          label={busy ? "提交中…" : "记下"}
          disabled={busy}
        />
      </form>
    </section>
  );
}
