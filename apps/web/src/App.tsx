import { Navigate, Route, Routes, useParams } from "react-router-dom";
import { AppShell } from "./layout/AppShell";
import { OverviewPage } from "./pages/OverviewPage";
import { ProjectsPage } from "./pages/ProjectsPage";
import { ProjectBoardPage } from "./pages/ProjectBoardPage";
import { ProjectCalendarPage } from "./pages/ProjectCalendarPage";
import { JournalPage } from "./pages/JournalPage";
import { SettingsPage } from "./pages/SettingsPage";

function ProjectIdRedirect() {
  const { projectId } = useParams();
  return <Navigate to={`/projects/${projectId}/board`} replace />;
}

export function App() {
  return (
    <AppShell>
      <Routes>
        <Route path="/" element={<OverviewPage />} />
        <Route path="/projects" element={<ProjectsPage />} />
        <Route path="/projects/:projectId/board" element={<ProjectBoardPage />} />
        <Route
          path="/projects/:projectId/calendar"
          element={<ProjectCalendarPage />}
        />
        <Route path="/projects/:projectId" element={<ProjectIdRedirect />} />
        <Route path="/journal" element={<JournalPage />} />
        <Route path="/journal/:day" element={<JournalPage />} />
        <Route path="/settings" element={<SettingsPage />} />
        <Route path="/settings/labels" element={<SettingsPage />} />
        <Route path="*" element={<Navigate to="/" replace />} />
      </Routes>
    </AppShell>
  );
}
