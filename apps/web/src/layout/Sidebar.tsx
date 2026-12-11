import {
  BookOpen,
  Bot,
  ChevronLeft,
  ChevronRight,
  FolderKanban,
  LogOut,
  Settings,
} from "lucide-react";
import { NavLink } from "react-router-dom";
import { UI_COPY } from "@goosefs/types";
import { useAuth } from "../hooks/useAuth";
import { useProjects } from "../hooks/useProjects";

type Props = {
  collapsed: boolean;
  onToggleCollapsed: () => void;
};

export function Sidebar({ collapsed, onToggleCollapsed }: Props) {
  const { projects } = useProjects();
  const { user, logout } = useAuth();

  return (
    <aside
      className={`sidebar${collapsed ? " is-collapsed" : ""}`}
      aria-label="主导航"
    >
      <div className="sidebar-top">
        <NavLink to="/" className="brand" end title={UI_COPY.productName}>
          <span className="brand-mark" aria-hidden>
            G
          </span>
          {!collapsed ? (
            <span className="brand-text">
              <span className="brand-wordmark">{UI_COPY.brandWordmark}</span>
              <span className="brand-sub">{UI_COPY.productName}</span>
            </span>
          ) : null}
        </NavLink>

        <button
          type="button"
          className="sidebar-toggle"
          onClick={onToggleCollapsed}
          aria-label={collapsed ? "展开侧栏" : "折叠侧栏"}
          aria-expanded={!collapsed}
        >
          {collapsed ? (
            <ChevronRight size={16} aria-hidden />
          ) : (
            <ChevronLeft size={16} aria-hidden />
          )}
        </button>
      </div>

      {!collapsed ? (
        <div className="workspace-chip" title="v1 仅默认工作区，无切换">
          <span className="workspace-dot" aria-hidden />
          <span className="workspace-name">{UI_COPY.defaultWorkspace}</span>
        </div>
      ) : null}

      <nav className="sidebar-nav">
        <div className="nav-section">
          {!collapsed ? (
            <div className="nav-section-label">{UI_COPY.projects}</div>
          ) : null}
          <NavLink
            to="/projects"
            end
            className={({ isActive }) =>
              `nav-item${isActive ? " is-active" : ""}`
            }
            title={UI_COPY.projects}
          >
            <FolderKanban size={16} aria-hidden />
            {!collapsed ? <span>{UI_COPY.projects}</span> : null}
          </NavLink>
          <ul className="project-list">
            {projects.map((project) => (
              <li key={project.id}>
                <NavLink
                  to={`/projects/${project.id}/board`}
                  className={({ isActive }) =>
                    `project-link${isActive ? " is-active" : ""}`
                  }
                  title={project.name}
                >
                  <span className="project-bullet" aria-hidden />
                  {!collapsed ? <span>{project.name}</span> : null}
                </NavLink>
              </li>
            ))}
          </ul>
        </div>

        <div className="nav-section">
          <NavLink
            to="/journal"
            className={({ isActive }) =>
              `nav-item${isActive ? " is-active" : ""}`
            }
            title={UI_COPY.journal}
          >
            <BookOpen size={16} aria-hidden />
            {!collapsed ? <span>{UI_COPY.journal}</span> : null}
          </NavLink>
          {!collapsed ? (
            <NavLink to="/journal" className="journal-today" end>
              {UI_COPY.today}
            </NavLink>
          ) : null}
        </div>

        <div className="nav-section">
          <NavLink
            to="/agents"
            className={({ isActive }) =>
              `nav-item${isActive ? " is-active" : ""}`
            }
            title={UI_COPY.agents}
          >
            <Bot size={16} aria-hidden />
            {!collapsed ? <span>{UI_COPY.agents}</span> : null}
          </NavLink>
        </div>
      </nav>

      <div className="sidebar-footer">
        <NavLink
          to="/settings"
          className={({ isActive }) =>
            `nav-item${isActive ? " is-active" : ""}`
          }
          title={UI_COPY.settings}
        >
          <Settings size={16} aria-hidden />
          {!collapsed ? <span>{UI_COPY.settings}</span> : null}
        </NavLink>
        {!collapsed ? (
          <NavLink
            to="/settings/labels"
            className={({ isActive }) =>
              `nav-item nav-item-sub${isActive ? " is-active" : ""}`
            }
            title={UI_COPY.labels}
          >
            <span>{UI_COPY.labels}</span>
          </NavLink>
        ) : null}
        {user ? (
          <button
            type="button"
            className="nav-item sidebar-logout"
            title={UI_COPY.logout}
            onClick={() => void logout()}
          >
            <LogOut size={16} aria-hidden />
            {!collapsed ? (
              <span>
                {UI_COPY.logout}
                <span className="sidebar-account">（{user.account}）</span>
              </span>
            ) : null}
          </button>
        ) : null}
      </div>
    </aside>
  );
}
