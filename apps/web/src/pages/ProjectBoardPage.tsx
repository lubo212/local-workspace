import { useCallback, useEffect, useState } from "react";
import { Link, Navigate, useParams } from "react-router-dom";
import type { BoardResponse } from "@goosefs/types";
import { UI_COPY } from "@goosefs/types";
import { api } from "../api/client";
import { BoardCanvas } from "../components/board/BoardCanvas";
import { ThemeBar, useThemeSelection } from "../components/board/ThemeBar";
import { ViewSwitch } from "../components/ViewSwitch";
import { MainHeader } from "../layout/MainHeader";

export function ProjectBoardPage() {
  const { projectId = "" } = useParams();
  const [board, setBoard] = useState<BoardResponse | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const theme = useThemeSelection(board?.themes ?? []);
  const reload = useCallback(async () => {
    setBoard(await api.board(projectId));
  }, [projectId]);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);
    void api
      .board(projectId)
      .then((data) => {
        if (!cancelled) setBoard(data);
      })
      .catch((err: unknown) => {
        if (!cancelled) {
          setBoard(null);
          setError(err instanceof Error ? err.message : "加载看板失败");
        }
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [projectId]);

  if (!loading && error?.includes("不存在")) {
    return <Navigate to="/projects" replace />;
  }

  return (
    <>
      <MainHeader
        items={[
          { label: UI_COPY.projects, to: "/projects" },
          {
            label: board?.project.name ?? "…",
            to: board
              ? `/projects/${board.project.id}/board${
                  theme.focusThemeId
                    ? `?theme=${encodeURIComponent(theme.focusThemeId)}`
                    : ""
                }`
              : undefined,
          },
          { label: theme.label },
          { label: UI_COPY.board },
        ]}
        trailing={
          board ? (
            <>
              {board.project.workPath.trim() ? (
                <Link className="btn-ghost project-chat-entry" to={`/projects/${board.project.id}/chat`}>
                  聊天
                </Link>
              ) : (
                <>
                  <button type="button" className="btn-ghost project-chat-entry" disabled>
                    聊天
                  </button>
                  <span className="project-chat-note">先填写工作路径</span>
                </>
              )}
              <ViewSwitch projectId={board.project.id} />
            </>
          ) : undefined
        }
      />
      {board ? (
        <ThemeBar
          projectId={board.project.id}
          themes={board.themes}
          tasks={board.tasks}
          selectedThemeId={theme.focusThemeId}
          onSelect={theme.select}
          onChanged={reload}
        />
      ) : null}
      <div className="page-body is-fill is-board">
        {loading ? <p className="page-lead">加载看板…</p> : null}
        {error && !board ? <p className="page-error">{error}</p> : null}
        {board ? (
          <BoardCanvas
            board={board}
            onBoardChange={setBoard}
            aggregate={theme.aggregate}
            focusThemeId={theme.focusThemeId}
          />
        ) : null}
      </div>
    </>
  );
}
