import type { ReactNode } from "react";
import { QaFloat } from "../components/qa/QaFloat";
import { ProjectsProvider } from "../hooks/useProjects";
import { Sidebar } from "./Sidebar";

type Props = {
  children: ReactNode;
};

export function AppShell({ children }: Props) {
  return (
    <ProjectsProvider>
      <div className="app-shell">
        <Sidebar />
        <div className="main-column">{children}</div>
        <QaFloat />
      </div>
    </ProjectsProvider>
  );
}
