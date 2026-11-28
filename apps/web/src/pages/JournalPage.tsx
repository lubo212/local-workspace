import { ChevronDown, ChevronRight } from "lucide-react";
import { useEffect, useMemo, useState, type FormEvent } from "react";
import { UI_COPY } from "@goosefs/types";
import { api, type JournalEntry } from "../api/client";
import { MainHeader } from "../layout/MainHeader";

function todayShanghai(): string {
  return new Intl.DateTimeFormat("en-CA", {
    timeZone: "Asia/Shanghai",
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
  }).format(new Date());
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
  entries: JournalEntry[];
};

export function JournalPage() {
  const [entries, setEntries] = useState<JournalEntry[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [body, setBody] = useState("");
  const [expanded, setExpanded] = useState<Record<string, boolean>>({});

  const reload = async () => {
    setError(null);
    try {
      const data = await api.journal();
      setEntries(data.entries);
    } catch (err) {
      setError(err instanceof Error ? err.message : "加载日记失败");
    }
  };

  useEffect(() => {
    void reload();
  }, []);

  const articles = useMemo(() => {
    const map = new Map<string, JournalEntry[]>();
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
          a.createdAt.localeCompare(b.createdAt),
        ),
      }),
    );
  }, [entries]);

  const onSubmit = async (e: FormEvent) => {
    e.preventDefault();
    if (!body.trim() || busy) return;
    setBusy(true);
    try {
      await api.createJournal({ bodyMd: body.trim(), entryDay: todayShanghai() });
      setBody("");
      await reload();
      setExpanded((prev) => ({ ...prev, [todayShanghai()]: true }));
    } catch (err) {
      setError(err instanceof Error ? err.message : "记下失败");
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <MainHeader items={[{ label: UI_COPY.journal }]} />
      <div className="page-body journal-page">
        {error ? <p className="page-error">{error}</p> : null}

        <div className="journal-feed">
          {articles.length === 0 ? (
            <p className="page-lead">还没有日记，在下方写下第一句吧。</p>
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
                            onClick={() =>
                              void api
                                .deleteJournal(entry.id)
                                .then(() => reload())
                            }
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
          className="journal-composer journal-composer-bottom"
          onSubmit={(e) => void onSubmit(e)}
        >
          <textarea
            value={body}
            onChange={(e) => setBody(e.target.value)}
            placeholder="写一句…"
            disabled={busy}
            rows={4}
          />
          <button type="submit" className="btn-primary" disabled={busy}>
            记下
          </button>
        </form>
      </div>
    </>
  );
}
