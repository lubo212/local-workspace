import { useCallback, useEffect, useMemo, useState } from "react";
import { Link, Navigate, useParams } from "react-router-dom";
import type { BoardResponse, TaskDto } from "@goosefs/types";
import { isDueDateOverdue, UI_COPY } from "@goosefs/types";
import { api } from "../api/client";
import { ThemeBar, useThemeSelection } from "../components/board/ThemeBar";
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
  const [board, setBoard] = useState<BoardResponse | null>(null);
  const [tasks, setTasks] = useState<TaskDto[]>([]);
  const [error, setError] = useState<string | null>(null);
  const theme = useThemeSelection(board?.themes ?? []);

  const load = useCallback(async () => {
    const { from, to } = monthBounds(cursor.year, cursor.month);
    const [nextBoard, calTasks] = await Promise.all([
      api.board(projectId),
      api.calendar(projectId, from, to),
    ]);
    return { nextBoard, calTasks };
  }, [projectId, cursor.year, cursor.month]);

  useEffect(() => {
    let cancelled = false;
    void load()
      .then(({ nextBoard, calTasks }) => {
        if (cancelled) return;
        setBoard(nextBoard);
        setTasks(calTasks);
        setError(null);
      })
      .catch((err: unknown) => {
        if (!cancelled) {
          setError(err instanceof Error ? err.message : "加载日历失败");
        }
      });
    return () => {
      cancelled = true;
    };
  }, [load]);

  const reload = useCallback(async () => {
    const { nextBoard, calTasks } = await load();
    setBoard(nextBoard);
    setTasks(calTasks);
    setError(null);
  }, [load]);

  const themesById = useMemo(() => {
    const map = new Map(board?.themes.map((item) => [item.id, item]) ?? []);
    return map;
  }, [board?.themes]);

  const visibleTasks = useMemo(() => {
    if (!theme.focusThemeId) return tasks;
    return tasks.filter((task) => task.themeId === theme.focusThemeId);
  }, [tasks, theme.focusThemeId]);

  const byDay = useMemo(() => {
    const map = new Map<string, TaskDto[]>();
    for (const task of visibleTasks) {
      if (!task.dueAt) continue;
      const key = task.dueAt.slice(0, 10);
      const list = map.get(key) ?? [];
      list.push(task);
      map.set(key, list);
    }
    return map;
  }, [visibleTasks]);

  if (error?.includes("不存在")) {
    return <Navigate to="/projects" replace />;
  }

  const cells = buildCells(cursor.year, cursor.month);
  const title = `${cursor.year}-${String(cursor.month + 1).padStart(2, "0")}`;
  const themeSearch = theme.focusThemeId
    ? `?theme=${encodeURIComponent(theme.focusThemeId)}`
    : "";

  return (
    <>
      <MainHeader
        items={[
          { label: UI_COPY.projects, to: "/projects" },
          {
            label: board?.project.name ?? "…",
            to: board
              ? `/projects/${board.project.id}/board${themeSearch}`
              : undefined,
          },
          { label: theme.label },
          { label: UI_COPY.calendar },
        ]}
        trailing={
          board ? <ViewSwitch projectId={board.project.id} /> : undefined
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
                    !task.completedAt && isDueDateOverdue(task.dueAt);
                  const parentTitle = task.parentId
                    ? board?.tasks.find((item) => item.id === task.parentId)?.title
                    : undefined;
                  return (
                    <Link
                      key={task.id}
                      className={`calendar-task${overdue ? " is-overdue" : ""}`}
                      to={`/projects/${projectId}/board${themeSearch}`}
                      title={task.title}
                    >
                      <span className="calendar-task-title">{task.title}</span>
                      {parentTitle ? (
                        <span className="calendar-task-parent">{parentTitle}</span>
                      ) : null}
                      {theme.aggregate &&
                      themesById.get(task.themeId)?.isDefault === false ? (
                        <span className="calendar-task-theme">
                          {themesById.get(task.themeId)?.name}
                        </span>
                      ) : null}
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
