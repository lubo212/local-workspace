import { Link } from "react-router-dom";
import { UI_COPY } from "@goosefs/types";
import { DEMO_PROJECTS } from "../data/workspace";
import { MainHeader } from "../layout/MainHeader";

export function ProjectsPage() {
  return (
    <>
      <MainHeader items={[{ label: UI_COPY.projects }]} />
      <div className="page-body">
        <p className="page-lead">项目列表占位（Phase 2 接通 CRUD）。</p>
        <ul className="project-cards">
          {DEMO_PROJECTS.map((project) => (
            <li key={project.id}>
              <Link
                className="project-card-link"
                to={`/projects/${project.id}/board`}
              >
                <span className="project-card-name">{project.name}</span>
                <span className="project-card-meta">打开看板 →</span>
              </Link>
            </li>
          ))}
        </ul>
      </div>
    </>
  );
}
