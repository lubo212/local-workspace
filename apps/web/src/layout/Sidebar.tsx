import { BookOpen, Bot, FileText, FolderKanban, LayoutDashboard, Library, LogOut, MessageCircle, Plug, Settings, Tags, Users } from "lucide-react";
import { useLocation, useNavigate } from "react-router-dom";
import { Navigation } from "@shadeui/ui";
import { UI_COPY } from "@goosefs/types";
import { useAuth } from "../hooks/useAuth";
import { useProjects } from "../hooks/useProjects";

const iconProps = { size: 20, strokeWidth: 1.75 } as const;

function activeNavId(pathname: string, projectIds: string[]): string {
  if (pathname === "/") return "overview";
  if (pathname === "/projects") return "projects";
  const projectId = projectIds.find((id) => pathname.startsWith(`/projects/${id}`));
  if (projectId) return `project-${projectId}`;
  if (pathname.startsWith("/journal")) return "journal";
  if (pathname.startsWith("/agents")) return "agents";
  if (pathname.startsWith("/squads")) return "squads";
  if (pathname === "/chat/drafts" || pathname.startsWith("/chat/drafts/")) return "drafts";
  if (pathname === "/chat" || pathname.startsWith("/chat/")) return "chat";
  if (pathname === "/skills" || pathname.startsWith("/skills/")) return "skills";
  if (pathname === "/mcp" || pathname.startsWith("/mcp/")) return "mcp";
  return "";
}

export function Sidebar() {
  const { projects } = useProjects();
  const { user, logout } = useAuth();
  const navigate = useNavigate();
  const { pathname } = useLocation();
  const go = (to: string) => () => navigate(to);

  return (
    <Navigation
      brandName={UI_COPY.brandWordmark}
      brandSubtitle={UI_COPY.defaultWorkspace}
      showBrandSwitcher
      brandMenu={null}
      onBrandClick={go("/")}
      itemVariant="accent"
      showWidget={false}
      activeId={activeNavId(
        pathname,
        projects.map((project) => project.id),
      )}
      sections={[
        {
          id: "home",
          items: [
            {
              id: "overview",
              label: UI_COPY.overview,
              icon: <LayoutDashboard {...iconProps} />,
              onClick: go("/"),
            },
          ],
        },
        {
          id: "projects",
          label: UI_COPY.projects,
          items: [
            {
              id: "projects",
              label: UI_COPY.projects,
              icon: <FolderKanban {...iconProps} />,
              onClick: go("/projects"),
            },
            ...projects.map((project) => ({
              id: `project-${project.id}`,
              label: project.name,
              onClick: go(`/projects/${project.id}/board`),
            })),
          ],
        },
        {
          id: "workspace",
          items: [
            {
              id: "journal",
              label: UI_COPY.journal,
              icon: <BookOpen {...iconProps} />,
              onClick: go("/journal"),
            },
            {
              id: "agents",
              label: UI_COPY.agents,
              icon: <Bot {...iconProps} />,
              onClick: go("/agents"),
            },
            {
              id: "squads",
              label: UI_COPY.squads,
              icon: <Users {...iconProps} />,
              onClick: go("/squads"),
            },
            {
              id: "chat",
              label: UI_COPY.qaTitle,
              icon: <MessageCircle {...iconProps} />,
              onClick: go("/chat"),
            },
            {
              id: "drafts",
              label: UI_COPY.workItemDrafts,
              icon: <FileText {...iconProps} />,
              onClick: go("/chat/drafts"),
            },
            {
              id: "skills",
              label: UI_COPY.skills,
              icon: <Library {...iconProps} />,
              onClick: go("/skills"),
            },
            {
              id: "mcp",
              label: UI_COPY.mcp,
              icon: <Plug {...iconProps} />,
              onClick: go("/mcp"),
            },
          ],
        },
      ]}
      userName={user?.account ?? UI_COPY.account}
      showUserEmail={false}
      userMenu={[
        {
          id: "settings",
          label: UI_COPY.settings,
          icon: <Settings size={16} strokeWidth={1.75} />,
          onClick: go("/settings"),
        },
        {
          id: "labels",
          label: UI_COPY.labels,
          icon: <Tags size={16} strokeWidth={1.75} />,
          onClick: go("/settings/labels"),
        },
        {
          id: "logout",
          label: UI_COPY.logout,
          icon: <LogOut size={16} strokeWidth={1.75} />,
          destructive: true,
          separatorBefore: true,
          onClick: () => void logout(),
        },
      ]}
    />
  );
}
