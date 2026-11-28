import { useState, type ReactNode } from "react";
import { ProjectsProvider } from "../hooks/useProjects";
import { Sidebar } from "./Sidebar";

type Props = {
  children: ReactNode;
};

export function AppShell({ children }: Props) {
  const [collapsed, setCollapsed] = useState(false);

  return (
    <ProjectsProvider>
      <div
        className={`app-shell${collapsed ? " is-sidebar-collapsed" : ""}`}
      >
        <Sidebar
          collapsed={collapsed}
          onToggleCollapsed={() => setCollapsed((v) => !v)}
        />
        <div className="main-column">{children}</div>
      </div>
    </ProjectsProvider>
  );
}
