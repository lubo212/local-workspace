import { Pencil, Plus, Trash2 } from "lucide-react";
import { useState, type FormEvent } from "react";
import { Link } from "react-router-dom";
import { UI_COPY, type ProjectDto } from "@goosefs/types";
import { api } from "../api/client";
import { WorkItemDescriptionField } from "../components/WorkItemDescriptionField";
import { useProjects } from "../hooks/useProjects";
import { MainHeader } from "../layout/MainHeader";

export function ProjectsPage() {
  const { projects, loading, error, reload } = useProjects();
  const [creation, setCreation] = useState<{
    name: string;
    description: string;
    workPath: string;
  } | null>(null);
  const [busy, setBusy] = useState(false);
  const [formError, setFormError] = useState<string | null>(null);
  const [editing, setEditing] = useState<ProjectDto | null>(null);

  const onCreate = async (e: FormEvent) => {
    e.preventDefault();
    if (!creation || busy) return;
    setBusy(true);
    setFormError(null);
    try {
      await api.createProject(creation);
      setCreation(null);
      await reload();
    } catch (err) {
      setFormError(err instanceof Error ? err.message : "创建项目失败");
    } finally {
      setBusy(false);
    }
  };

  const onSave = async (event: FormEvent) => {
    event.preventDefault();
    if (!editing || busy) return;
    setBusy(true);
    setFormError(null);
    try {
      await api.patchProject(editing.id, {
        description: editing.description,
        workPath: editing.workPath,
      });
      setEditing(null);
      await reload();
    } catch (err) {
      setFormError(err instanceof Error ? err.message : "保存项目信息失败");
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
    setFormError(null);
    try {
      await api.deleteProject(projectId);
      if (editing?.id === projectId) setEditing(null);
      await reload();
    } catch (err) {
      setFormError(err instanceof Error ? err.message : "删除项目失败");
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <MainHeader items={[{ label: UI_COPY.projects }]} />
      <div className="page-body">
        {creation ? (
          <form className="project-info-editor project-create-editor" onSubmit={(event) => void onCreate(event)}>
            <label className="work-item-context-field">
              项目名称
              <input
                value={creation.name}
                onChange={(event) => {
                  const input = event.currentTarget;
                  input.setCustomValidity(input.value.trim() ? "" : "请填写项目名称");
                  setCreation({ ...creation, name: input.value });
                }}
                required
                autoFocus
                maxLength={120}
                disabled={busy}
              />
            </label>
            <WorkItemDescriptionField
              kind="project"
              value={creation.description}
              onChange={(description) => setCreation({ ...creation, description })}
              required
              disabled={busy}
            />
            <label className="work-item-context-field">
              工作路径（选填）
              <input
                maxLength={1024}
                placeholder="执行智能体所在机器上的项目目录"
                value={creation.workPath}
                disabled={busy}
                onChange={(event) => setCreation({ ...creation, workPath: event.target.value })}
              />
            </label>
            <div className="theme-editor-actions">
              <button type="submit" className="btn-primary" disabled={busy}>创建项目</button>
              <button type="button" className="btn-ghost" disabled={busy} onClick={() => {
                setCreation(null);
                setFormError(null);
              }}>取消</button>
            </div>
          </form>
        ) : (
          <button type="button" className="btn-primary project-create-trigger" disabled={busy} onClick={() => {
            setFormError(null);
            setEditing(null);
            setCreation({ name: "", description: "", workPath: "" });
          }}>
            <Plus size={14} aria-hidden />
            新建项目
          </button>
        )}
        {loading ? <p className="page-lead">加载中…</p> : null}
        {error ? <p className="page-error">{error}</p> : null}
        {formError ? <p className="page-error" role="alert">{formError}</p> : null}
        <ul className="project-cards">
          {projects.map((project) => (
            <li key={project.id}>
              <div className="project-card-row">
                <Link className="project-card-link" to={`/projects/${project.id}/board`}>
                  <span className="project-card-name">{project.name}</span>
                  <span className="project-card-meta">打开看板 →</span>
                </Link>
                <button
                  type="button"
                  className="btn-ghost label-row-btn"
                  aria-label={`编辑项目 ${project.name}`}
                  title="编辑项目信息"
                  disabled={busy}
                  onClick={() => {
                    setFormError(null);
                    setCreation(null);
                    setEditing(project);
                  }}
                >
                  <Pencil size={15} />
                </button>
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
              </div>
              {editing?.id === project.id ? (
                <form className="project-info-editor" onSubmit={(event) => void onSave(event)}>
                  <WorkItemDescriptionField
                    kind="project"
                    value={editing.description}
                    onChange={(description) => setEditing({ ...editing, description })}
                    disabled={busy}
                    autoFocus
                  />
                  <label className="work-item-context-field">
                    工作路径
                    <input
                      maxLength={1024}
                      placeholder="执行智能体所在机器上的项目目录"
                      value={editing.workPath}
                      disabled={busy}
                      onChange={(event) => setEditing({ ...editing, workPath: event.target.value })}
                    />
                  </label>
                  <div className="theme-editor-actions">
                    <button type="submit" className="btn-primary" disabled={busy}>保存</button>
                    <button type="button" className="btn-ghost" disabled={busy} onClick={() => {
                      setEditing(null);
                      setFormError(null);
                    }}>取消</button>
                  </div>
                </form>
              ) : (
                <>
                  {project.description ? <p className="work-item-context-summary">{project.description}</p> : null}
                  {project.workPath ? <p className="work-item-context-summary"><code>{project.workPath}</code></p> : null}
                </>
              )}
            </li>
          ))}
        </ul>
      </div>
    </>
  );
}
