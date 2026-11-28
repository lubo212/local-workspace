import { useEffect, useState, type FormEvent } from "react";
import { Link, useParams } from "react-router-dom";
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

export function JournalPage() {
  const { day: dayParam } = useParams();
  const day = dayParam || todayShanghai();
  const [entries, setEntries] = useState<JournalEntry[]>([]);
  const [days, setDays] = useState<string[]>([]);
  const [body, setBody] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const reload = async () => {
    setError(null);
    try {
      const data = await api.journal(day);
      setEntries(data.entries);
      setDays(data.days);
    } catch (err) {
      setError(err instanceof Error ? err.message : "加载随手记失败");
    }
  };

  useEffect(() => {
    void reload();
  }, [day]);

  const onSubmit = async (e: FormEvent) => {
    e.preventDefault();
    if (!body.trim() || busy) return;
    setBusy(true);
    try {
      await api.createJournal({ bodyMd: body.trim(), entryDay: day });
      setBody("");
      await reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "记下失败");
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <MainHeader
        items={[
          { label: UI_COPY.journal },
          { label: day === todayShanghai() ? "当天池" : day },
        ]}
      />
      <div className="page-body">
        <div className="journal-archive">
          <Link
            className={`journal-day-chip${day === todayShanghai() ? " is-active" : ""}`}
            to="/journal"
          >
            {UI_COPY.today}
          </Link>
          {days
            .filter((d) => d !== todayShanghai())
            .map((d) => (
              <Link
                key={d}
                className={`journal-day-chip${d === day ? " is-active" : ""}`}
                to={`/journal/${d}`}
              >
                {d.slice(5)}
              </Link>
            ))}
        </div>

        <form
          className="journal-composer"
          onSubmit={(e) => void onSubmit(e)}
        >
          <textarea
            value={body}
            onChange={(e) => setBody(e.target.value)}
            placeholder="写一句…"
            disabled={busy}
          />
          <button type="submit" className="btn-primary" disabled={busy}>
            记下
          </button>
        </form>

        {error ? <p className="page-error">{error}</p> : null}

        <ul className="journal-list">
          {entries.map((entry) => (
            <li key={entry.id} className="journal-card">
              <div className="journal-card-meta">
                {new Date(entry.createdAt).toLocaleTimeString("zh-CN", {
                  hour: "2-digit",
                  minute: "2-digit",
                })}
                <button
                  type="button"
                  className="btn-ghost"
                  style={{ marginLeft: "0.5rem", padding: "0.1rem 0.45rem" }}
                  onClick={() =>
                    void api.deleteJournal(entry.id).then(() => reload())
                  }
                >
                  删除
                </button>
              </div>
              <p className="journal-card-body">{entry.bodyMd}</p>
            </li>
          ))}
          {entries.length === 0 ? (
            <li className="page-lead">这一天还没有卡片。</li>
          ) : null}
        </ul>
      </div>
    </>
  );
}
