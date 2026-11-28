import { Link } from "react-router-dom";
import { UI_COPY } from "@goosefs/types";
import { ACCENT_PRIMARY } from "@goosefs/ui";
import {
  DEFAULT_PROJECT_ID,
  DEFAULT_WORKSPACE,
  DEMO_PROJECTS,
} from "../data/workspace";
import { MainHeader } from "../layout/MainHeader";

export function OverviewPage() {
  return (
    <>
          <MainHeader items={[{ label: UI_COPY.overview }]} />
      <div className="page-body">
        <section className="overview-hero">
          <p className="overview-kicker">{DEFAULT_WORKSPACE.name}</p>
          <h1 className="overview-brand">{UI_COPY.brandWordmark}</h1>
          <p className="overview-tagline">
            {UI_COPY.productName} · Plane-light 壳层（Phase 1）
          </p>
          <p className="overview-copy">
            侧栏导航、面包屑与看板/日历切换已就绪。项目与任务数据将在后续阶段接通。
          </p>
          <div className="overview-actions">
            <Link
              className="btn-primary"
              to={`/projects/${DEFAULT_PROJECT_ID}/board`}
            >
              打开 {DEMO_PROJECTS[0]!.name} 看板
            </Link>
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
