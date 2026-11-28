import { Navigate, useParams } from "react-router-dom";
import { BOARD_COLUMN_SEED, UI_COPY } from "@goosefs/types";
import { PlaceholderCanvas } from "../components/PlaceholderCanvas";
import { ViewSwitch } from "../components/ViewSwitch";
import { getProjectById } from "../data/workspace";
import { MainHeader } from "../layout/MainHeader";

export function ProjectBoardPage() {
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
          { label: UI_COPY.board },
        ]}
        trailing={<ViewSwitch projectId={project.id} />}
      />
      <div className="page-body is-fill">
        <PlaceholderCanvas
          title={`${project.name} · ${UI_COPY.board}`}
          body="五列看板画布将在 Phase 2 实现（积压 / 待办 / 进行中 / 完毕 / 取消）。"
          hint="顶栏为面包屑；视图切换在右侧。列内「+ 新工作项」与拖拽改状态尚未接入。"
        />
        <div className="column-strip" aria-label="默认看板列预览">
          {BOARD_COLUMN_SEED.map((col) => (
            <div key={col.key} className="column-strip-item">
              <span className="column-strip-name">{col.name}</span>
              <span className="column-strip-key">{col.key}</span>
            </div>
          ))}
        </div>
      </div>
    </>
  );
}
