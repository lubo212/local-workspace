import { useEffect, useState } from "react";
import { Alert } from "@shadeui/ui";
import { FileText } from "lucide-react";
import { Link } from "react-router-dom";
import { UI_COPY, type DraftCard } from "@goosefs/types";
import { api } from "../api/client";
import { MainHeader } from "../layout/MainHeader";

export function DraftsPage() {
  const [drafts, setDrafts] = useState<DraftCard[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    const { signal } = controller;
    let timer: number | undefined;
    const load = async () => {
      try {
        const rows = await api.drafts(signal);
        if (!signal.aborted) {
          setDrafts(rows);
          setError(null);
        }
      } catch (err) {
        if (!signal.aborted) setError(err instanceof Error ? err.message : "草稿加载失败");
      } finally {
        if (!signal.aborted) timer = window.setTimeout(() => void load(), 2000);
      }
    };
    void load();
    return () => {
      controller.abort();
      window.clearTimeout(timer);
    };
  }, []);

  return (
    <>
      <MainHeader
        items={[{ label: UI_COPY.workItemDrafts }]}
        trailing={drafts && <span className="drafts-count">{drafts.length} 张</span>}
      />
      <main className="page-body" aria-label={UI_COPY.workItemDrafts}>
        {error && <Alert status="error" variant="outline" size="sm" title={error} showClose={false} />}
        {!error && !drafts && <p className="page-lead" role="status">加载草稿…</p>}
        {!error && drafts?.length === 0 && <p className="page-lead">还没有草稿</p>}
        {drafts && drafts.length > 0 && (
          <ul className="drafts-grid" role="list">
            {drafts.map((draft) => (
              <li key={draft.id}>
                <Link className="draft-tile" to={`/chat/drafts/${encodeURIComponent(draft.id)}`}>
                  <span className="draft-tile-top">
                    <span className="draft-tile-icon"><FileText size={18} aria-hidden="true" /></span>
                    {draft.phase !== "idle" && <span className="draft-card-flag">定义中</span>}
                  </span>
                  <h2 className="draft-tile-title" title={draft.title}>{draft.title}</h2>
                  <span className="draft-tile-meta">
                    <span className="draft-tile-truncate" title={draft.projectName}>{draft.projectName}</span>
                    <span className="draft-tile-meta-row">
                      <span className="draft-tile-truncate" title={draft.themeName ?? undefined}>
                        {draft.themeName ?? "未定主题"}
                      </span>
                      <span>{draft.itemCount} 个子项</span>
                    </span>
                  </span>
                </Link>
              </li>
            ))}
          </ul>
        )}
      </main>
    </>
  );
}
