import { NavLink, Route, Routes } from "react-router-dom";
import { BOARD_COLUMN_SEED, UI_COPY } from "@goosefs/types";

function Placeholder({ title, body }: { title: string; body: string }) {
  return (
    <main className="main">
      <h1>{title}</h1>
      <p>{body}</p>
      <span className="phase-badge">Phase 0 · 工程骨架</span>
    </main>
  );
}

function HomePage() {
  return (
    <main className="main">
      <h1>{UI_COPY.productName}</h1>
      <p>
        轻量单人工作台骨架已就绪。后续阶段将补齐侧栏壳、五列看板、任务详情与随手记。
      </p>
      <div className="columns-preview" aria-label="默认看板列">
        {BOARD_COLUMN_SEED.map((col) => (
          <span key={col.key} className="column-chip">
            {col.name}
          </span>
        ))}
      </div>
      <span className="phase-badge">Phase 0 · 工程骨架</span>
    </main>
  );
}

export function App() {
  return (
    <div className="app-shell">
      <aside className="sidebar">
        <div className="brand">{UI_COPY.productName}</div>
        <nav className="nav">
          <NavLink to="/" end>
            概览
          </NavLink>
          <NavLink to="/projects">{UI_COPY.projects}</NavLink>
          <NavLink to="/journal">{UI_COPY.journal}</NavLink>
          <NavLink to="/settings">{UI_COPY.settings}</NavLink>
        </nav>
      </aside>
      <Routes>
        <Route path="/" element={<HomePage />} />
        <Route
          path="/projects"
          element={
            <Placeholder
              title={UI_COPY.projects}
              body="项目列表与看板将在 Phase 1–2 实现。"
            />
          }
        />
        <Route
          path="/journal"
          element={
            <Placeholder
              title={UI_COPY.journal}
              body="当天池与按日归档将在 Phase 7 实现。"
            />
          }
        />
        <Route
          path="/settings"
          element={
            <Placeholder
              title={UI_COPY.settings}
              body="账号与标签设置将在后续阶段实现。"
            />
          }
        />
      </Routes>
    </div>
  );
}
