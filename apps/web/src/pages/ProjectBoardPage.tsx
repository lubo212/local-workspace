import { useEffect, useState } from "react";
import { Navigate, useParams } from "react-router-dom";
import type { BoardResponse } from "@goosefs/types";
import { UI_COPY } from "@goosefs/types";
import { api } from "../api/client";
import { BoardCanvas } from "../components/board/BoardCanvas";
import { ViewSwitch } from "../components/ViewSwitch";
import { MainHeader } from "../layout/MainHeader";

export function ProjectBoardPage() {
  const { projectId = "" } = useParams();
  const [board, setBoard] = useState<BoardResponse | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);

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
            to: board ? `/projects/${board.project.id}/board` : undefined,
          },
          { label: UI_COPY.board },
        ]}
        trailing={
          board ? <ViewSwitch projectId={board.project.id} /> : undefined
        }
      />
      <div className="page-body is-fill is-board">
        {loading ? <p className="page-lead">加载看板…</p> : null}
        {error && !board ? <p className="page-error">{error}</p> : null}
        {board ? <BoardCanvas board={board} onBoardChange={setBoard} /> : null}
      </div>
    </>
  );
}
