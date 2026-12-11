import { useNavigate } from "react-router-dom";
import { Header } from "@shadeui/ui";
import { UI_COPY } from "@goosefs/types";
import { useProjects } from "../hooks/useProjects";

export function OverviewPage() {
  const { projects } = useProjects();
  const navigate = useNavigate();
  const first = projects[0];

  return (
    <div className="page-body">
      <Header
        title={UI_COPY.brandWordmark}
        description={`${UI_COPY.defaultWorkspace} · ${UI_COPY.productName}。看板、日历和${UI_COPY.journal}都在这里。`}
        showDescription
        titleSize="lg"
        showDivider
        showPrimaryAction
        primaryLabel={first ? `打开 ${first.name} 看板` : "进入项目"}
        onPrimaryClick={() =>
          navigate(first ? `/projects/${first.id}/board` : "/projects")
        }
        showSecondaryAction
        secondaryLabel={UI_COPY.journal}
        onSecondaryClick={() => navigate("/journal")}
      />
    </div>
  );
}
