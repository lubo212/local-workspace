import { Trash2 } from "lucide-react";
import { useState, type FormEvent } from "react";
import { Link } from "react-router-dom";
import { UI_COPY } from "@goosefs/types";
import { api } from "../api/client";
import { useProjects } from "../hooks/useProjects";
import { MainHeader } from "../layout/MainHeader";

export function ProjectsPage() {
  const { projects, loading, error, reload } = useProjects();
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);

  const onCreate = async (e: FormEvent) => {
    e.preventDefault();
    if (!name.trim() || busy) return;
    setBusy(true);
    try {
      await api.createProject({ name: name.trim() });
      setName("");
      await reload();
    } finally {
      setBusy(false);
    }
  };

  const onDelete = async (projectId: string, projectName: string) => {
    if (
      !window.confirm(
        `确定删除项目「${projectName}」？删除后侧栏将不再显示该项目。`,
      )
    ) {
      return;
    }
    setBusy(true);
    try {
      await api.deleteProject(projectId);
      await reload();
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <MainHeader items={[{ label: UI_COPY.projects }]} />
      <div className="page-body">
        <form className="project-create" onSubmit={(e) => void onCreate(e)}>
          <input
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="新项目名称"
            disabled={busy}
          />
          <button type="submit" className="btn-primary" disabled={busy}>
            创建项目
          </button>
        </form>
        {loading ? <p className="page-lead">加载中…</p> : null}
        {error ? <p className="page-error">{error}</p> : null}
        <ul className="project-cards">
          {projects.map((project) => (
            <li key={project.id} className="project-card-row">
              <Link
                className="project-card-link"
                to={`/projects/${project.id}/board`}
              >
                <span className="project-card-name">{project.name}</span>
                <span className="project-card-meta">打开看板 →</span>
              </Link>
              <button
                type="button"
                className="project-card-delete"
                aria-label={`${UI_COPY.deleteProject} ${project.name}`}
                title={UI_COPY.deleteProject}
                disabled={busy}
                onClick={() => void onDelete(project.id, project.name)}
              >
                <Trash2 size={15} />
              </button>
            </li>
          ))}
        </ul>
      </div>
    </>
  );
}
