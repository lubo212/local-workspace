import { lazy, Suspense, type ReactNode } from "react";
import { Navigate, Route, Routes, useLocation, useParams } from "react-router-dom";
import { AppShell } from "./layout/AppShell";
import { useAuth } from "./hooks/useAuth";
import { OverviewPage } from "./pages/OverviewPage";
import { ProjectsPage } from "./pages/ProjectsPage";
import { ProjectBoardPage } from "./pages/ProjectBoardPage";
import { ProjectCalendarPage } from "./pages/ProjectCalendarPage";
import { JournalPage } from "./pages/JournalPage";
import { SettingsPage } from "./pages/SettingsPage";
import { AgentsPage } from "./pages/AgentsPage";
import { SquadPage } from "./pages/SquadPage";
import { SquadsPage } from "./pages/SquadsPage";
import { CatalogDetailPage, CatalogPage } from "./pages/CatalogPage";
import { LoginPage } from "./pages/LoginPage";
import { TaskDeepLinkPage } from "./pages/TaskDeepLinkPage";
import { DraftsPage } from "./pages/DraftsPage";

const ChatPage = lazy(() => import("./pages/ChatPage"));
const DraftPage = lazy(() => import("./pages/DraftPage"));
const ProjectChatPage = lazy(() => import("./pages/ProjectChatPage"));

function ProjectIdRedirect() {
  const { projectId } = useParams();
  return <Navigate to={`/projects/${projectId}/board`} replace />;
}

function RequireAuth({ children }: { children: ReactNode }) {
  const { user, loading } = useAuth();
  const location = useLocation();
  if (loading) {
    return (
      <div className="login-page">
        <p className="page-lead">加载中…</p>
      </div>
    );
  }
  if (!user) {
    return (
      <Navigate to="/login" replace state={{ from: location.pathname + location.search }} />
    );
  }
  return <>{children}</>;
}

export function App() {
  return (
    <Routes>
      <Route path="/login" element={<LoginPage />} />
      <Route
        path="*"
        element={
          <RequireAuth>
            <AppShell>
              <Routes>
                <Route path="/" element={<OverviewPage />} />
                <Route path="/projects" element={<ProjectsPage />} />
                <Route
                  path="/projects/:projectId/board"
                  element={<ProjectBoardPage />}
                />
                <Route
                  path="/projects/:projectId/chat"
                  element={
                    <Suspense fallback={<p className="chat-notice" role="status">加载聊天…</p>}>
                      <ProjectChatPage />
                    </Suspense>
                  }
                />
                <Route
                  path="/projects/:projectId/calendar"
                  element={<ProjectCalendarPage />}
                />
                <Route
                  path="/projects/:projectId"
                  element={<ProjectIdRedirect />}
                />
                <Route path="/tasks/:taskId" element={<TaskDeepLinkPage />} />
                <Route path="/agents" element={<AgentsPage />} />
                <Route path="/squads" element={<SquadsPage />} />
                <Route path="/squads/:squadId" element={<SquadPage />} />
                <Route path="/chat" element={
                  <Suspense fallback={<p className="chat-notice" role="status">加载聊天…</p>}>
                    <ChatPage />
                  </Suspense>
                } />
                <Route path="/chat/drafts" element={<DraftsPage />} />
                <Route path="/chat/drafts/:draftId" element={
                  <Suspense fallback={<p className="chat-notice" role="status">加载草稿…</p>}>
                    <DraftPage />
                  </Suspense>
                } />
                <Route path="/skills" element={<CatalogPage key="skills" kind="skills" />} />
                <Route path="/skills/:id" element={<CatalogDetailPage key="skill" kind="skills" />} />
                <Route path="/mcp" element={<CatalogPage key="mcp" kind="mcp" />} />
                <Route path="/mcp/:id" element={<CatalogDetailPage key="mcp-server" kind="mcp" />} />
                <Route path="/journal" element={<JournalPage />} />
                <Route path="/journal/:day" element={<JournalPage />} />
                <Route path="/settings" element={<SettingsPage />} />
                <Route path="/settings/labels" element={<SettingsPage />} />
                <Route path="*" element={<Navigate to="/" replace />} />
              </Routes>
            </AppShell>
          </RequireAuth>
        }
      />
    </Routes>
  );
}
