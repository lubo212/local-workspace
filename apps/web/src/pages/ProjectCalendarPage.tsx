import { Navigate, useParams } from "react-router-dom";
import { UI_COPY } from "@goosefs/types";
import { PlaceholderCanvas } from "../components/PlaceholderCanvas";
import { ViewSwitch } from "../components/ViewSwitch";
import { getProjectById } from "../data/workspace";
import { MainHeader } from "../layout/MainHeader";

export function ProjectCalendarPage() {
  const { projectId = "" } = useParams();
  const project = getProjectById(projectId);

  if (!project) {
    return <Navigate to="/projects" replace />;
  }

  return (
    <>
      <MainHeader
        items={[
          { label: UI_COPY.projects, to: "/projects" },
          { label: project.name, to: `/projects/${project.id}/board` },
          { label: UI_COPY.calendar },
        ]}
        trailing={<ViewSwitch projectId={project.id} />}
      />
      <div className="page-body is-fill">
        <PlaceholderCanvas
          title={`${project.name} · ${UI_COPY.calendar}`}
          body="日历视图占位；按到期日呈现任务将在 Phase 6 实现。"
          hint="可先切回「看板」查看壳层导航。"
        />
      </div>
    </>
  );
}
