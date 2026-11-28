import { useEffect, useMemo, useState } from "react";
import { Link, Navigate, useParams } from "react-router-dom";
import type { ProjectDto, TaskDto } from "@goosefs/types";
import { UI_COPY } from "@goosefs/types";
import { api } from "../api/client";
import { ViewSwitch } from "../components/ViewSwitch";
import { MainHeader } from "../layout/MainHeader";

function monthBounds(year: number, monthIndex: number) {
  const from = new Date(Date.UTC(year, monthIndex, 1)).toISOString();
  const to = new Date(Date.UTC(year, monthIndex + 1, 0, 23, 59, 59)).toISOString();
  return { from, to };
}

function buildCells(year: number, monthIndex: number) {
  const first = new Date(year, monthIndex, 1);
  const startPad = (first.getDay() + 6) % 7; // Monday-first
  const daysInMonth = new Date(year, monthIndex + 1, 0).getDate();
  const cells: Array<{ date: Date | null; key: string }> = [];
  for (let i = 0; i < startPad; i++) {
    cells.push({ date: null, key: `pad-${i}` });
  }
  for (let d = 1; d <= daysInMonth; d++) {
    cells.push({
      date: new Date(year, monthIndex, d),
      key: `d-${d}`,
    });
  }
  while (cells.length % 7 !== 0) {
    cells.push({ date: null, key: `tail-${cells.length}` });
  }
  return cells;
}

export function ProjectCalendarPage() {
  const { projectId = "" } = useParams();
  const now = new Date();
  const [cursor, setCursor] = useState({
    year: now.getFullYear(),
    month: now.getMonth(),
  });
  const [project, setProject] = useState<ProjectDto | null>(null);
  const [tasks, setTasks] = useState<TaskDto[]>([]);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    const { from, to } = monthBounds(cursor.year, cursor.month);
    void Promise.all([
      api.board(projectId),
      api.calendar(projectId, from, to),
    ])
      .then(([board, calTasks]) => {
        if (cancelled) return;
        setProject(board.project);
        setTasks(calTasks);
      })
      .catch((err: unknown) => {
        if (!cancelled) {
          setError(err instanceof Error ? err.message : "加载日历失败");
        }
      });
    return () => {
      cancelled = true;
    };
  }, [projectId, cursor.year, cursor.month]);

  const byDay = useMemo(() => {
    const map = new Map<string, TaskDto[]>();
    for (const task of tasks) {
      if (!task.dueAt) continue;
      const key = task.dueAt.slice(0, 10);
      const list = map.get(key) ?? [];
      list.push(task);
      map.set(key, list);
    }
    return map;
  }, [tasks]);

  if (error?.includes("不存在")) {
    return <Navigate to="/projects" replace />;
  }

  const cells = buildCells(cursor.year, cursor.month);
  const title = `${cursor.year}-${String(cursor.month + 1).padStart(2, "0")}`;

  return (
    <>
      <MainHeader
        items={[
          { label: UI_COPY.projects, to: "/projects" },
          {
            label: project?.name ?? "…",
            to: project ? `/projects/${project.id}/board` : undefined,
          },
          { label: UI_COPY.calendar },
        ]}
        trailing={
          project ? <ViewSwitch projectId={project.id} /> : undefined
        }
      />
      <div className="page-body">
        <div className="calendar-nav">
          <button
            type="button"
            onClick={() =>
              setCursor((c) => {
                const d = new Date(c.year, c.month - 1, 1);
                return { year: d.getFullYear(), month: d.getMonth() };
              })
            }
          >
            ◀
          </button>
          <strong>{title}</strong>
          <button
            type="button"
            onClick={() =>
              setCursor((c) => {
                const d = new Date(c.year, c.month + 1, 1);
                return { year: d.getFullYear(), month: d.getMonth() };
              })
            }
          >
            ▶
          </button>
        </div>
        {error ? <p className="page-error">{error}</p> : null}
        <div className="calendar-grid">
          {["一", "二", "三", "四", "五", "六", "日"].map((d) => (
            <div key={d} className="calendar-dow">
              {d}
            </div>
          ))}
          {cells.map((cell) => {
            if (!cell.date) {
              return <div key={cell.key} className="calendar-cell is-muted" />;
            }
            const key = `${cell.date.getFullYear()}-${String(cell.date.getMonth() + 1).padStart(2, "0")}-${String(cell.date.getDate()).padStart(2, "0")}`;
            const dayTasks = byDay.get(key) ?? [];
            return (
              <div key={cell.key} className="calendar-cell">
                <div className="calendar-day-num">{cell.date.getDate()}</div>
                {dayTasks.slice(0, 3).map((task) => {
                  const overdue =
                    !task.completedAt &&
                    new Date(task.dueAt!).getTime() < Date.now();
                  return (
                    <Link
                      key={task.id}
                      className={`calendar-task${overdue ? " is-overdue" : ""}`}
                      to={`/projects/${projectId}/board`}
                      title={task.title}
                    >
                      {task.title}
                    </Link>
                  );
                })}
                {dayTasks.length > 3 ? (
                  <span className="task-meta-chip">+{dayTasks.length - 3}</span>
                ) : null}
              </div>
            );
          })}
        </div>
      </div>
    </>
  );
}
