import type { ReactNode } from "react";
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
      </div>
    </ProjectsProvider>
  );
}
