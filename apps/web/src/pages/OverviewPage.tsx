import { Link } from "react-router-dom";
import { UI_COPY } from "@goosefs/types";
import { ACCENT_PRIMARY } from "@goosefs/ui";
import { useProjects } from "../hooks/useProjects";
import { MainHeader } from "../layout/MainHeader";

export function OverviewPage() {
  const { projects } = useProjects();
  const first = projects[0];

  return (
    <>
      <MainHeader items={[{ label: UI_COPY.overview }]} />
      <div className="page-body">
        <section className="overview-hero">
          <p className="overview-kicker">{UI_COPY.defaultWorkspace}</p>
          <h1 className="overview-brand">{UI_COPY.brandWordmark}</h1>
          <p className="overview-tagline">
            {UI_COPY.productName} · 看板 / 日历 / {UI_COPY.journal}
          </p>
          <p className="overview-copy">
            远端 API + SQLite 为真相源。可拖拽改状态、列内新建、查看日历与
            {UI_COPY.journal}。
          </p>
          <div className="overview-actions">
            {first ? (
              <Link className="btn-primary" to={`/projects/${first.id}/board`}>
                打开 {first.name} 看板
              </Link>
            ) : (
              <Link className="btn-primary" to="/projects">
                进入项目
              </Link>
            )}
            <Link className="btn-ghost" to="/journal">
              {UI_COPY.journal}
            </Link>
          </div>
          <p className="overview-accent" style={{ color: ACCENT_PRIMARY }}>
            主题强调色 {ACCENT_PRIMARY}
          </p>
        </section>
      </div>
    </>
  );
}
