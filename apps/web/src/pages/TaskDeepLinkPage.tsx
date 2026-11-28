import { useEffect, useState } from "react";
import { Navigate, useParams } from "react-router-dom";
import { api } from "../api/client";

/** `/tasks/:taskId` → 跳到项目看板并打开详情抽屉 */
export function TaskDeepLinkPage() {
  const { taskId = "" } = useParams();
  const [target, setTarget] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    if (!taskId) {
      setError("缺少任务 id");
      return;
    }
    void api
      .getTask(taskId)
      .then((task) => {
        if (!cancelled) {
          setTarget(
            `/projects/${task.projectId}/board?task=${encodeURIComponent(task.id)}`,
          );
        }
      })
      .catch((err: unknown) => {
        if (!cancelled) {
          setError(err instanceof Error ? err.message : "任务不存在");
        }
      });
    return () => {
      cancelled = true;
    };
  }, [taskId]);

  if (target) return <Navigate to={target} replace />;

  return (
    <div className="page-body">
      {error ? (
        <>
          <p className="page-error">{error}</p>
          <Navigate to="/projects" replace />
        </>
      ) : (
        <p className="page-lead">打开工作项…</p>
      )}
    </div>
  );
}
