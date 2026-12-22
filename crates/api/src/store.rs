use std::collections::{HashMap, HashSet};

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};

use crate::auth::{self, AuthUser};
use crate::error::Fail;
use crate::time::{is_due_date_overdue, now_iso, today_in_shanghai};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDto {
    pub id: String,
    pub name: String,
    pub slug: String,
    pub description: String,
    pub work_path: String,
    pub sort_order: i64,
    pub archived: bool,
    pub agent_id: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnDto {
    pub id: String,
    pub key: String,
    pub name: String,
    pub sort_order: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LabelDto {
    pub id: String,
    pub name: String,
    pub color: String,
    pub description: String,
    pub sort_order: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskDto {
    pub id: String,
    pub project_id: String,
    pub parent_id: Option<String>,
    pub theme_id: String,
    pub column_id: String,
    pub title: String,
    pub description_md: String,
    pub priority: String,
    pub start_at: Option<String>,
    pub due_at: Option<String>,
    pub task_type: String,
    pub depth: i64,
    pub sort_order: i64,
    pub completed_at: Option<String>,
    pub updated_at: String,
    pub label_ids: Vec<String>,
    pub child_count: i64,
    pub agent_id: Option<String>,
    pub agent_name: Option<String>,
    pub squad_id: Option<String>,
    pub squad_name: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityDto {
    pub id: String,
    pub task_id: String,
    pub actor_user_id: Option<String>,
    pub action: String,
    pub field: Option<String>,
    pub old_value: Option<String>,
    pub new_value: Option<String>,
    pub created_at: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReactionDto {
    pub emoji: String,
    pub count: i64,
    pub reacted_by_me: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommentDto {
    pub id: String,
    pub task_id: String,
    pub author_user_id: String,
    pub author_account: String,
    pub parent_id: Option<String>,
    pub body_md: String,
    pub created_at: String,
    pub updated_at: String,
    pub edited_at: Option<String>,
    pub can_edit: bool,
    pub reactions: Vec<ReactionDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalDto {
    pub id: String,
    pub entry_day: String,
    pub body_md: String,
    pub sort_order: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskProgressDto {
    pub id: String,
    pub task_id: String,
    pub entry_day: String,
    pub body_md: String,
    pub sort_order: i64,
    pub created_at: String,
    pub updated_at: String,
}

struct TaskRow {
    id: String,
    project_id: String,
    parent_id: Option<String>,
    theme_id: String,
    column_id: String,
    title: String,
    description_md: String,
    priority: String,
    start_at: Option<String>,
    due_at: Option<String>,
    task_type: String,
    depth: i64,
    sort_order: i64,
    completed_at: Option<String>,
    #[allow(dead_code)]
    created_at: String,
    updated_at: String,
    agent_id: Option<String>,
    squad_id: Option<String>,
}

fn sql_err(err: rusqlite::Error) -> Fail {
    Fail::internal(err.to_string())
}

fn map_task(
    row: &TaskRow,
    label_ids: Vec<String>,
    child_count: i64,
    agent_names: &std::collections::HashMap<String, String>,
    squad_names: &std::collections::HashMap<String, String>,
) -> TaskDto {
    let agent_name = row
        .agent_id
        .as_ref()
        .and_then(|id| agent_names.get(id).cloned());
    let squad_name = row
        .squad_id
        .as_ref()
        .and_then(|id| squad_names.get(id).cloned());
    TaskDto {
        id: row.id.clone(),
        project_id: row.project_id.clone(),
        parent_id: row.parent_id.clone(),
        theme_id: row.theme_id.clone(),
        column_id: row.column_id.clone(),
        title: row.title.clone(),
        description_md: row.description_md.clone(),
        priority: row.priority.clone(),
        start_at: row.start_at.clone(),
        due_at: row.due_at.clone(),
        task_type: row.task_type.clone(),
        depth: row.depth,
        sort_order: row.sort_order,
        completed_at: row.completed_at.clone(),
        updated_at: row.updated_at.clone(),
        label_ids,
        child_count,
        agent_id: row.agent_id.clone(),
        agent_name,
        squad_id: row.squad_id.clone(),
        squad_name,
    }
}

fn squad_names(conn: &Connection) -> Result<std::collections::HashMap<String, String>, Fail> {
    let mut stmt = conn
        .prepare("SELECT id, name FROM squads")
        .map_err(sql_err)?;
    let rows = stmt
        .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    Ok(rows.into_iter().collect())
}

fn read_task(row: &rusqlite::Row<'_>) -> rusqlite::Result<TaskRow> {
    Ok(TaskRow {
        id: row.get(0)?,
        project_id: row.get(1)?,
        parent_id: row.get(2)?,
        column_id: row.get(3)?,
        title: row.get(4)?,
        description_md: row.get(5)?,
        priority: row.get(6)?,
        start_at: row.get(7)?,
        due_at: row.get(8)?,
        task_type: row.get(9)?,
        depth: row.get(10)?,
        sort_order: row.get(11)?,
        completed_at: row.get(12)?,
        created_at: row.get(13)?,
        updated_at: row.get(14)?,
        agent_id: row.get(15)?,
        theme_id: row.get::<_, Option<String>>(16)?.unwrap_or_default(),
        squad_id: row.get(17)?,
    })
}

const TASK_COLS: &str = "id, project_id, parent_id, column_id, title, description_md, priority, start_at, due_at, task_type, depth, sort_order, completed_at, created_at, updated_at, agent_id, theme_id, squad_id";

fn get_task_row(conn: &Connection, task_id: &str) -> Result<Option<TaskRow>, Fail> {
    conn.query_row(
        &format!("SELECT {TASK_COLS} FROM tasks WHERE id = ?1 AND deleted_at IS NULL"),
        params![task_id],
        read_task,
    )
    .optional()
    .map_err(sql_err)
}

fn label_map(conn: &Connection, task_ids: &[String]) -> Result<HashMap<String, Vec<String>>, Fail> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    if task_ids.is_empty() {
        return Ok(map);
    }
    let wanted: std::collections::HashSet<&str> = task_ids.iter().map(String::as_str).collect();
    let mut stmt = conn
        .prepare("SELECT task_id, label_id FROM task_labels ORDER BY rowid")
        .map_err(sql_err)?;
    let rows = stmt
        .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
        .map_err(sql_err)?;
    for row in rows {
        let (task_id, label_id) = row.map_err(sql_err)?;
        if wanted.contains(task_id.as_str()) {
            map.entry(task_id).or_default().push(label_id);
        }
    }
    Ok(map)
}

fn to_task_dto(conn: &Connection, task_id: &str) -> Result<Option<TaskDto>, Fail> {
    let Some(row) = get_task_row(conn, task_id)? else {
        return Ok(None);
    };
    let labels = label_map(conn, &[task_id.to_string()])?;
    let child_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM tasks WHERE parent_id = ?1 AND deleted_at IS NULL",
            params![task_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    let names = crate::agents::agent_names(conn)?;
    let squads = squad_names(conn)?;
    Ok(Some(map_task(
        &row,
        labels.get(task_id).cloned().unwrap_or_default(),
        child_count,
        &names,
        &squads,
    )))
}

pub fn workspace(conn: &Connection, workspace_id: &str) -> Result<Value, Fail> {
    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT id, name FROM workspaces WHERE id = ?1",
            params![workspace_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(sql_err)?;
    let Some((id, name)) = row else {
        return Err(Fail::internal("工作区不存在"));
    };
    Ok(json!({ "id": id, "name": name }))
}

fn read_project(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProjectDto> {
    Ok(ProjectDto {
        id: row.get(0)?,
        name: row.get(1)?,
        slug: row.get(2)?,
        sort_order: row.get(3)?,
        archived: row.get::<_, i64>(4)? == 1,
        description: row.get(5)?,
        work_path: row.get(6)?,
        agent_id: row.get(7)?,
    })
}

pub fn list_projects(conn: &Connection, workspace_id: &str) -> Result<Vec<ProjectDto>, Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT id, name, slug, sort_order, archived, description, work_path, agent_id FROM projects
             WHERE workspace_id = ?1 AND archived = 0
             ORDER BY sort_order ASC, name ASC",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![workspace_id], read_project)
        .map_err(sql_err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(sql_err)
}

pub fn get_project(conn: &Connection, workspace_id: &str, project_id: &str) -> Result<Option<ProjectDto>, Fail> {
    conn.query_row(
        "SELECT id, name, slug, sort_order, archived, description, work_path, agent_id FROM projects WHERE id = ?1 AND workspace_id = ?2",
        params![project_id, workspace_id],
        read_project,
    )
    .optional()
    .map_err(sql_err)
}

pub fn create_project(
    conn: &Connection,
    workspace_id: &str,
    name: &str,
    slug: Option<&str>,
    description: &str,
    work_path: &str,
) -> Result<ProjectDto, Fail> {
    let description = required_description(description, "项目描述")?;
    let work_path = validate_work_path(work_path)?;
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 120 {
        return Err(Fail::bad("参数错误"));
    }
    let slug_owned = match slug.map(str::trim).filter(|s| !s.is_empty()) {
        Some(slug) => {
            if slug.chars().count() > 80 {
                return Err(Fail::bad("参数错误"));
            }
            slug.to_string()
        }
        None => slugify(name),
    };
    let created_at = now_iso();
    let id = auth::new_id();
    let sort_order = list_projects(conn, workspace_id)?.len() as i64;
    let inserted = conn.execute(
        "INSERT INTO projects (id, workspace_id, name, slug, sort_order, archived, created_at, updated_at, description, work_path)
         VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, ?6, ?7, ?8)",
        params![id, workspace_id, name, slug_owned, sort_order, created_at, description, work_path],
    );
    if inserted.is_err() {
        return Err(Fail::conflict("项目 slug 已存在"));
    }
    ensure_default_theme(conn, &id)?;
    get_project(conn, workspace_id, &id)?.ok_or_else(|| Fail::internal("创建后读取失败"))
}

pub(crate) fn routing_text<'a>(value: &'a str, field: &str) -> Result<&'a str, Fail> {
    let value = value.trim();
    if value.chars().count() > 2000 {
        return Err(Fail::bad(format!("{field}不能超过 2000 字")));
    }
    Ok(value)
}

fn required_description<'a>(value: &'a str, field: &str) -> Result<&'a str, Fail> {
    let value = routing_text(value, field)?;
    if value.is_empty() {
        return Err(Fail::bad(format!("请填写{field}")));
    }
    Ok(value)
}

fn validate_work_path(value: &str) -> Result<&str, Fail> {
    let value = value.trim();
    if value.chars().count() > 1024 || value.chars().any(char::is_control) {
        return Err(Fail::bad("工作路径不能超过 1024 字，且不能包含控制字符"));
    }
    Ok(value)
}

pub fn patch_project(
    conn: &Connection,
    workspace_id: &str,
    project_id: &str,
    description: Option<&str>,
    work_path: Option<&str>,
) -> Result<ProjectDto, Fail> {
    let current = get_project(conn, workspace_id, project_id)?
        .filter(|project| !project.archived)
        .ok_or_else(|| Fail::not_found("项目不存在"))?;
    let description = routing_text(description.unwrap_or(&current.description), "项目描述")?;
    let work_path = validate_work_path(work_path.unwrap_or(&current.work_path))?;
    conn.execute(
        "UPDATE projects SET description = ?1, work_path = ?2, updated_at = ?3 WHERE id = ?4",
        params![description, work_path, now_iso(), project_id],
    ).map_err(sql_err)?;
    get_project(conn, workspace_id, project_id)?.ok_or_else(|| Fail::internal("更新后读取失败"))
}

pub fn archive_project(conn: &Connection, workspace_id: &str, project_id: &str) -> Result<bool, Fail> {
    let exists: Option<String> = conn
        .query_row(
            "SELECT id FROM projects WHERE id = ?1 AND workspace_id = ?2 AND archived = 0",
            params![project_id, workspace_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    if exists.is_none() {
        return Ok(false);
    }
    conn.execute(
        "UPDATE projects SET archived = 1, updated_at = ?1 WHERE id = ?2",
        params![now_iso(), project_id],
    )
    .map_err(sql_err)?;
    Ok(true)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeDto {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub description: String,
    pub scenarios: String,
    pub sort_order: i64,
}

pub fn list_themes(conn: &Connection, project_id: &str) -> Result<Vec<ThemeDto>, Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT id, name, is_default, sort_order, description, scenarios FROM themes
             WHERE project_id = ?1 AND deleted_at IS NULL
             ORDER BY is_default DESC, sort_order ASC, created_at ASC",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![project_id], |row| {
            Ok(ThemeDto {
                id: row.get(0)?,
                name: row.get(1)?,
                is_default: row.get::<_, i64>(2)? == 1,
                sort_order: row.get(3)?,
                description: row.get(4)?,
                scenarios: row.get(5)?,
            })
        })
        .map_err(sql_err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(sql_err)
}

pub fn ensure_default_theme(conn: &Connection, project_id: &str) -> Result<String, Fail> {
    let existing: Option<String> = conn
        .query_row(
            "SELECT id FROM themes WHERE project_id = ?1 AND is_default = 1 AND deleted_at IS NULL",
            params![project_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    if let Some(id) = existing {
        return Ok(id);
    }
    let created_at = now_iso();
    let id = auth::new_id();
    conn.execute(
        "INSERT INTO themes (id, project_id, name, is_default, sort_order, created_at, updated_at, deleted_at)
         VALUES (?1, ?2, '默认', 1, 0, ?3, ?3, NULL)",
        params![id, project_id, created_at],
    )
    .map_err(sql_err)?;
    Ok(id)
}

pub fn backfill_themes(conn: &Connection) -> Result<(), Fail> {
    let mut stmt = conn.prepare("SELECT id FROM projects").map_err(sql_err)?;
    let ids = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    for project_id in ids {
        let theme_id = ensure_default_theme(conn, &project_id)?;
        conn.execute(
            "UPDATE tasks SET theme_id = ?1
             WHERE project_id = ?2 AND deleted_at IS NULL AND (theme_id IS NULL OR theme_id = '')",
            params![theme_id, project_id],
        )
        .map_err(sql_err)?;
    }
    Ok(())
}

fn theme_name_ok(name: &str) -> Result<&str, Fail> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Fail::bad("请填写主题名称"));
    }
    if name.chars().count() > 40 {
        return Err(Fail::bad("主题名称过长"));
    }
    if name == "默认" {
        return Err(Fail::bad("不能使用「默认」作为主题名称"));
    }
    Ok(name)
}

fn theme_name_taken(conn: &Connection, project_id: &str, name: &str, except_id: Option<&str>) -> Result<bool, Fail> {
    let found: Option<String> = conn
        .query_row(
            "SELECT id FROM themes WHERE project_id = ?1 AND name = ?2 AND deleted_at IS NULL",
            params![project_id, name],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    Ok(found.is_some_and(|id| except_id != Some(id.as_str())))
}

struct ThemeRow {
    id: String,
    project_id: String,
    name: String,
    is_default: bool,
    sort_order: i64,
    description: String,
    scenarios: String,
}

fn get_theme_row(conn: &Connection, theme_id: &str) -> Result<Option<ThemeRow>, Fail> {
    conn.query_row(
        "SELECT id, project_id, name, is_default, sort_order, description, scenarios FROM themes
         WHERE id = ?1 AND deleted_at IS NULL",
        params![theme_id],
        |row| {
            Ok(ThemeRow {
                id: row.get(0)?,
                project_id: row.get(1)?,
                name: row.get(2)?,
                is_default: row.get::<_, i64>(3)? == 1,
                sort_order: row.get(4)?,
                description: row.get(5)?,
                scenarios: row.get(6)?,
            })
        },
    )
    .optional()
    .map_err(sql_err)
}

fn theme_display(conn: &Connection, theme_id: &str) -> String {
    conn.query_row(
        "SELECT name FROM themes WHERE id = ?1",
        params![theme_id],
        |row| row.get(0),
    )
    .unwrap_or_else(|_| theme_id.to_string())
}

fn resolve_theme(conn: &Connection, project_id: &str, theme_id: Option<&str>) -> Result<String, Fail> {
    let Some(theme_id) = theme_id.map(str::trim).filter(|id| !id.is_empty()) else {
        return ensure_default_theme(conn, project_id);
    };
    let theme = get_theme_row(conn, theme_id)?.ok_or_else(|| Fail::bad("主题不存在"))?;
    if theme.project_id != project_id {
        return Err(Fail::bad("主题不存在"));
    }
    Ok(theme.id)
}

pub fn create_theme(
    conn: &Connection,
    workspace_id: &str,
    project_id: &str,
    name: &str,
    description: &str,
    scenarios: &str,
) -> Result<ThemeDto, Fail> {
    let description = required_description(description, "主题描述")?;
    let scenarios = routing_text(scenarios, "适用场景")?;
    if !get_project(conn, workspace_id, project_id)?.is_some_and(|project| !project.archived) {
        return Err(Fail::not_found("项目不存在"));
    }
    let name = theme_name_ok(name)?;
    if theme_name_taken(conn, project_id, name, None)? {
        return Err(Fail::bad("主题名称已存在"));
    }
    ensure_default_theme(conn, project_id)?;
    let sort_order: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(sort_order), 0) + 1 FROM themes
             WHERE project_id = ?1 AND deleted_at IS NULL AND is_default = 0",
            params![project_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    let created_at = now_iso();
    let id = auth::new_id();
    conn.execute(
        "INSERT INTO themes (id, project_id, name, is_default, sort_order, created_at, updated_at, description, scenarios)
         VALUES (?1, ?2, ?3, 0, ?4, ?5, ?5, ?6, ?7)",
        params![id, project_id, name, sort_order, created_at, description, scenarios],
    )
    .map_err(sql_err)?;
    Ok(ThemeDto {
        id,
        name: name.to_string(),
        is_default: false,
        sort_order,
        description: description.to_string(),
        scenarios: scenarios.to_string(),
    })
}

pub fn patch_theme(
    conn: &Connection,
    workspace_id: &str,
    theme_id: &str,
    name: Option<&str>,
    description: Option<&str>,
    scenarios: Option<&str>,
) -> Result<ThemeDto, Fail> {
    let theme = get_theme_row(conn, theme_id)?.ok_or_else(|| Fail::not_found("主题不存在"))?;
    if !get_project(conn, workspace_id, &theme.project_id)?.is_some_and(|project| !project.archived) {
        return Err(Fail::not_found("主题不存在"));
    }
    if theme.is_default && name.is_some() {
        return Err(Fail::bad("不能修改默认主题名称"));
    }
    let name = name.map(theme_name_ok).transpose()?.unwrap_or(&theme.name);
    let description = routing_text(description.unwrap_or(&theme.description), "主题描述")?;
    let scenarios = routing_text(scenarios.unwrap_or(&theme.scenarios), "适用场景")?;
    if theme_name_taken(conn, &theme.project_id, name, Some(&theme.id))? {
        return Err(Fail::bad("主题名称已存在"));
    }
    conn.execute(
        "UPDATE themes SET name = ?1, description = ?2, scenarios = ?3, updated_at = ?4 WHERE id = ?5",
        params![name, description, scenarios, now_iso(), theme.id],
    )
    .map_err(sql_err)?;
    Ok(ThemeDto {
        id: theme.id,
        name: name.to_string(),
        is_default: theme.is_default,
        sort_order: theme.sort_order,
        description: description.to_string(),
        scenarios: scenarios.to_string(),
    })
}

pub fn delete_theme(conn: &Connection, workspace_id: &str, theme_id: &str, mode: &str) -> Result<(), Fail> {
    if mode != "move" && mode != "purge" {
        return Err(Fail::bad("参数错误"));
    }
    let theme = get_theme_row(conn, theme_id)?.ok_or_else(|| Fail::not_found("主题不存在"))?;
    if get_project(conn, workspace_id, &theme.project_id)?.is_none() {
        return Err(Fail::not_found("主题不存在"));
    }
    if theme.is_default {
        return Err(Fail::bad("不能删除默认主题"));
    }
    let mut stmt = conn
        .prepare("SELECT id FROM tasks WHERE theme_id = ?1 AND deleted_at IS NULL")
        .map_err(sql_err)?;
    let task_ids = stmt
        .query_map(params![theme.id], |row| row.get::<_, String>(0))
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    if mode == "move" {
        let default_id = ensure_default_theme(conn, &theme.project_id)?;
        for task_id in &task_ids {
            conn.execute(
                "UPDATE tasks SET theme_id = ?1, updated_at = ?2 WHERE id = ?3",
                params![default_id, now_iso(), task_id],
            )
            .map_err(sql_err)?;
            record_activity(
                conn,
                task_id,
                "moved",
                Some("theme"),
                Some(&theme.name),
                Some("默认"),
                None,
            )?;
        }
    } else {
        for task_id in &task_ids {
            soft_delete_task(conn, task_id)?;
        }
    }
    conn.execute(
        "UPDATE themes SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
        params![now_iso(), theme.id],
    )
    .map_err(sql_err)?;
    Ok(())
}

fn slugify(name: &str) -> String {
    let lower = name.trim().to_lowercase();
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in lower.chars() {
        let keep = ch.is_ascii_alphanumeric() || ('\u{4e00}'..='\u{9fff}').contains(&ch);
        if keep {
            out.push(ch);
            prev_dash = false;
        } else if !prev_dash {
            out.push('-');
            prev_dash = true;
        }
    }
    let base = out.trim_matches('-').chars().take(60).collect::<String>();
    let base = base.trim_matches('-').to_string();
    if base.is_empty() {
        format!("p-{}", radix_36(chrono::Utc::now().timestamp_millis() as u64))
    } else {
        base
    }
}

fn radix_36(mut n: u64) -> String {
    if n == 0 {
        return "0".into();
    }
    let digits = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut buf = Vec::new();
    while n > 0 {
        buf.push(digits[(n % 36) as usize] as char);
        n /= 36;
    }
    buf.iter().rev().collect()
}

pub fn list_columns(conn: &Connection, workspace_id: &str) -> Result<Vec<ColumnDto>, Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT id, key, name, sort_order FROM board_columns
             WHERE workspace_id = ?1 ORDER BY sort_order ASC",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![workspace_id], |row| {
            Ok(ColumnDto {
                id: row.get(0)?,
                key: row.get(1)?,
                name: row.get(2)?,
                sort_order: row.get(3)?,
            })
        })
        .map_err(sql_err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(sql_err)
}

pub fn list_labels(conn: &Connection, workspace_id: &str) -> Result<Vec<LabelDto>, Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT id, name, color, sort_order, description FROM labels
             WHERE workspace_id = ?1 AND deleted_at IS NULL
             ORDER BY sort_order ASC, name ASC",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![workspace_id], |row| {
            Ok(LabelDto {
                id: row.get(0)?,
                name: row.get(1)?,
                color: row.get(2)?,
                sort_order: row.get(3)?,
                description: row.get(4)?,
            })
        })
        .map_err(sql_err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(sql_err)
}

pub fn get_board(conn: &Connection, workspace_id: &str, project_id: &str) -> Result<Option<Value>, Fail> {
    let Some(project) = get_project(conn, workspace_id, project_id)? else {
        return Ok(None);
    };
    let columns = list_columns(conn, workspace_id)?;
    let labels = list_labels(conn, workspace_id)?;
    let tasks = load_project_tasks(conn, project_id)?;
    let themes = list_themes(conn, project_id)?;
    Ok(Some(json!({
        "project": project,
        "columns": columns,
        "tasks": tasks,
        "labels": labels,
        "themes": themes,
    })))
}

fn load_project_tasks(conn: &Connection, project_id: &str) -> Result<Vec<TaskDto>, Fail> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {TASK_COLS} FROM tasks
             WHERE project_id = ?1 AND deleted_at IS NULL
             ORDER BY sort_order ASC, created_at ASC"
        ))
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![project_id], read_task)
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    tasks_to_dtos(conn, &rows)
}

fn tasks_to_dtos(conn: &Connection, rows: &[TaskRow]) -> Result<Vec<TaskDto>, Fail> {
    let ids: Vec<String> = rows.iter().map(|row| row.id.clone()).collect();
    let labels = label_map(conn, &ids)?;
    let names = crate::agents::agent_names(conn)?;
    let squads = squad_names(conn)?;
    let mut child_count: HashMap<String, i64> = HashMap::new();
    for row in rows {
        if let Some(parent) = &row.parent_id {
            *child_count.entry(parent.clone()).or_default() += 1;
        }
    }
    Ok(rows
        .iter()
        .map(|row| {
            map_task(
                row,
                labels.get(&row.id).cloned().unwrap_or_default(),
                child_count.get(&row.id).copied().unwrap_or(0),
                &names,
                &squads,
            )
        })
        .collect())
}

pub struct TaskListQuery<'a> {
    pub overdue: bool,
    pub project_id: Option<&'a str>,
    pub label_id: Option<&'a str>,
    pub priority: Option<&'a str>,
    pub title: Option<&'a str>,
}

pub fn list_tasks(conn: &Connection, workspace_id: &str, query: TaskListQuery<'_>) -> Result<Vec<TaskDto>, Fail> {
    let projects = list_all_project_ids(conn, workspace_id)?;
    let project_ids: Vec<String> = if let Some(project_id) = query.project_id {
        projects.into_iter().filter(|id| id == project_id).collect()
    } else {
        projects
    };
    if project_ids.is_empty() {
        return Ok(vec![]);
    }
    let cancelled = cancelled_column_ids(conn, workspace_id)?;
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {TASK_COLS} FROM tasks WHERE deleted_at IS NULL ORDER BY sort_order ASC, created_at ASC"
        ))
        .map_err(sql_err)?;
    let mut rows = stmt
        .query_map([], read_task)
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    let allowed: std::collections::HashSet<String> = project_ids.into_iter().collect();
    rows.retain(|row| allowed.contains(&row.project_id));
    if let Some(priority) = query.priority {
        rows.retain(|row| row.priority == priority);
    }
    if let Some(title) = query.title.map(str::trim).filter(|title| !title.is_empty()) {
        let title = title.to_lowercase();
        rows.retain(|row| row.title.to_lowercase().contains(&title));
    }
    if query.overdue {
        let today = today_in_shanghai();
        rows.retain(|row| {
            is_due_date_overdue(row.due_at.as_deref(), &today)
                && row.completed_at.is_none()
                && !cancelled.contains(&row.column_id)
        });
    }
    if let Some(label_id) = query.label_id {
        let with_label = tasks_with_label(conn, label_id)?;
        rows.retain(|row| with_label.contains(&row.id));
    }
    tasks_to_dtos(conn, &rows)
}

fn list_all_project_ids(conn: &Connection, workspace_id: &str) -> Result<Vec<String>, Fail> {
    let mut stmt = conn
        .prepare("SELECT id FROM projects WHERE workspace_id = ?1")
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![workspace_id], |row| row.get(0))
        .map_err(sql_err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(sql_err)
}

fn cancelled_column_ids(conn: &Connection, workspace_id: &str) -> Result<std::collections::HashSet<String>, Fail> {
    let mut stmt = conn
        .prepare("SELECT id FROM board_columns WHERE workspace_id = ?1 AND key = 'cancelled'")
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![workspace_id], |row| row.get(0))
        .map_err(sql_err)?;
    rows.collect::<Result<_, _>>().map_err(sql_err)
}

fn tasks_with_label(conn: &Connection, label_id: &str) -> Result<std::collections::HashSet<String>, Fail> {
    let mut stmt = conn
        .prepare("SELECT task_id FROM task_labels WHERE label_id = ?1")
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![label_id], |row| row.get(0))
        .map_err(sql_err)?;
    rows.collect::<Result<_, _>>().map_err(sql_err)
}

pub fn get_task(conn: &Connection, task_id: &str) -> Result<Option<TaskDto>, Fail> {
    to_task_dto(conn, task_id)
}

#[derive(Debug)]
pub struct CreateTask<'a> {
    pub title: &'a str,
    pub column_id: Option<&'a str>,
    pub parent_id: Option<&'a str>,
    pub priority: Option<&'a str>,
    pub label_ids: &'a [String],
    pub start_at: Option<&'a str>,
    pub due_at: Option<&'a str>,
    pub description_md: Option<&'a str>,
    pub agent_id: Option<&'a str>,
    pub squad_id: Option<&'a str>,
    pub theme_id: Option<&'a str>,
}

pub fn create_task(
    conn: &Connection,
    project_id: &str,
    default_todo_column_id: &str,
    body: CreateTask<'_>,
) -> Result<TaskDto, Fail> {
    let title = body.title.trim();
    if title.is_empty() {
        return Err(Fail::bad("请填写工作项标题"));
    }
    if title.chars().count() > 500 {
        return Err(Fail::bad("参数错误"));
    }
    let mut depth = 0i64;
    let theme_id = if let Some(parent_id) = body.parent_id {
        let parent = get_task_row(conn, parent_id)?.ok_or_else(|| Fail::bad("父任务不存在"))?;
        if parent.project_id != project_id {
            return Err(Fail::bad("父任务不存在"));
        }
        if parent.depth >= 1 {
            return Err(Fail::bad("只支持一层子任务"));
        }
        depth = parent.depth + 1;
        parent.theme_id
    } else {
        resolve_theme(conn, project_id, body.theme_id)?
    };
    let column_id = body.column_id.unwrap_or(default_todo_column_id);
    let column_key = column_key(conn, column_id)?.ok_or_else(|| Fail::bad("看板列不存在"))?;
    assert_due_not_before_start(body.start_at, body.due_at)?;
    if let Some(priority) = body.priority {
        if !valid_priority(priority) {
            return Err(Fail::bad("参数错误"));
        }
    }
    let created_at = now_iso();
    let task_id = auth::new_id();
    let sort_order = next_sort(conn, project_id, column_id)?;
    let completed_at = if column_key == "done" { Some(created_at.as_str()) } else { None };
    let priority = body.priority.unwrap_or("none");
    let description = body.description_md.unwrap_or("");
    conn.execute(
        "INSERT INTO tasks (
            id, project_id, parent_id, column_id, title, description_md, priority,
            start_at, due_at, task_type, depth, sort_order, completed_at, created_at, updated_at, deleted_at, theme_id
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'human', ?10, ?11, ?12, ?13, ?13, NULL, ?14)",
        params![
            task_id,
            project_id,
            body.parent_id,
            column_id,
            title,
            description,
            priority,
            body.start_at,
            body.due_at,
            depth,
            sort_order,
            completed_at,
            created_at,
            theme_id
        ],
    )
    .map_err(sql_err)?;
    if !body.label_ids.is_empty() {
        replace_labels(conn, &task_id, body.label_ids)?;
    }
    record_activity(conn, &task_id, "created", None, None, Some(title), None)?;
    let _ = (body.agent_id, body.squad_id);
    to_task_dto(conn, &task_id)?.ok_or_else(|| Fail::internal("创建后读取失败"))
}

fn assert_due_not_before_start(start_at: Option<&str>, due_at: Option<&str>) -> Result<(), Fail> {
    let (Some(start_at), Some(due_at)) = (start_at, due_at) else {
        return Ok(());
    };
    if start_at.is_empty() || due_at.is_empty() {
        return Ok(());
    }
    let start_day = start_at.chars().take(10).collect::<String>();
    let due_day = due_at.chars().take(10).collect::<String>();
    if due_day < start_day {
        return Err(Fail::bad("到期日不能早于开始日期"));
    }
    Ok(())
}

fn valid_priority(value: &str) -> bool {
    matches!(value, "none" | "urgent" | "high" | "medium" | "low")
}

fn column_key(conn: &Connection, column_id: &str) -> Result<Option<String>, Fail> {
    conn.query_row(
        "SELECT key FROM board_columns WHERE id = ?1",
        params![column_id],
        |row| row.get(0),
    )
    .optional()
    .map_err(sql_err)
}

fn next_sort(conn: &Connection, project_id: &str, column_id: &str) -> Result<i64, Fail> {
    let max: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(sort_order), -1) FROM tasks
             WHERE project_id = ?1 AND column_id = ?2 AND deleted_at IS NULL AND parent_id IS NULL",
            params![project_id, column_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    Ok(max + 1)
}

fn replace_labels(conn: &Connection, task_id: &str, label_ids: &[String]) -> Result<(), Fail> {
    let mut unique = HashSet::new();
    for label_id in label_ids {
        let exists: bool = conn.query_row(
            "SELECT EXISTS (
                SELECT 1 FROM labels l
                JOIN projects p ON p.workspace_id = l.workspace_id
                JOIN tasks t ON t.project_id = p.id
                WHERE l.id = ?1 AND t.id = ?2 AND l.deleted_at IS NULL
            )",
            params![label_id, task_id],
            |row| row.get(0),
        ).map_err(sql_err)?;
        if !exists || !unique.insert(label_id) {
            return Err(Fail::bad("标签不存在或重复"));
        }
    }
    conn.execute("DELETE FROM task_labels WHERE task_id = ?1", params![task_id])
        .map_err(sql_err)?;
    let created_at = now_iso();
    for label_id in label_ids {
        conn.execute(
            "INSERT INTO task_labels (task_id, label_id, created_at) VALUES (?1, ?2, ?3)",
            params![task_id, label_id, created_at],
        )
        .map_err(sql_err)?;
    }
    Ok(())
}

pub(crate) fn record_activity(
    conn: &Connection,
    task_id: &str,
    action: &str,
    field: Option<&str>,
    old_value: Option<&str>,
    new_value: Option<&str>,
    actor_user_id: Option<&str>,
) -> Result<(), Fail> {
    conn.execute(
        "INSERT INTO task_activities (id, task_id, actor_user_id, action, field, old_value, new_value, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            auth::new_id(),
            task_id,
            actor_user_id,
            action,
            field,
            old_value,
            new_value,
            now_iso()
        ],
    )
    .map_err(sql_err)?;
    Ok(())
}

pub struct MoveTask<'a> {
    pub column_id: Option<&'a str>,
    pub parent_id: Option<Option<&'a str>>,
    pub sort_order: Option<i64>,
    pub theme_id: Option<&'a str>,
}

pub fn move_task(conn: &Connection, task_id: &str, body: MoveTask<'_>) -> Result<TaskDto, Fail> {
    let row = get_task_row(conn, task_id)?.ok_or_else(|| Fail::not_found("任务不存在"))?;
    let next_column_id = body.column_id.unwrap_or(row.column_id.as_str()).to_string();
    let mut next_theme_id = resolve_theme(conn, &row.project_id, body.theme_id.or(Some(row.theme_id.as_str())))?;
    let prev_key = column_key(conn, &row.column_id)?;
    let next_key = column_key(conn, &next_column_id)?.ok_or_else(|| Fail::bad("看板列不存在"))?;
    let (next_parent, next_depth) = if let Some(parent) = body.parent_id {
        match parent {
            None => (None, 0),
            Some(parent_id) => {
                let parent = get_task_row(conn, parent_id)?.ok_or_else(|| Fail::bad("父任务不存在"))?;
                if parent.project_id != row.project_id || parent.id == row.id {
                    return Err(Fail::bad("父任务不存在"));
                }
                if parent.depth >= 1 || task_has_children(conn, &row.id)? {
                    return Err(Fail::bad("只支持一层子任务"));
                }
                let depth = parent.depth + 1;
                (Some(parent.id), depth)
            }
        }
    } else {
        (row.parent_id.clone(), row.depth)
    };
    if let Some(parent_id) = next_parent.as_deref() {
        let parent = get_task_row(conn, parent_id)?.ok_or_else(|| Fail::bad("父任务不存在"))?;
        next_theme_id = parent.theme_id;
    }
    let sort_order = body.sort_order.unwrap_or_else(|| {
        if next_column_id != row.column_id {
            next_sort(conn, &row.project_id, &next_column_id).unwrap_or(row.sort_order)
        } else {
            row.sort_order
        }
    });
    let completed_at = apply_completed_at(Some(next_key.as_str()), prev_key.as_deref(), row.completed_at.clone());
    conn.execute(
        "UPDATE tasks SET column_id = ?1, parent_id = ?2, depth = ?3, sort_order = ?4, completed_at = ?5, theme_id = ?6, updated_at = ?7
         WHERE id = ?8",
        params![
            next_column_id,
            next_parent,
            next_depth,
            sort_order,
            completed_at,
            next_theme_id,
            now_iso(),
            task_id
        ],
    )
    .map_err(sql_err)?;
    if next_theme_id != row.theme_id {
        let from_name = theme_display(conn, &row.theme_id);
        let to_name = theme_display(conn, &next_theme_id);
        record_activity(
            conn,
            task_id,
            "moved",
            Some("theme"),
            Some(&from_name),
            Some(&to_name),
            None,
        )?;
        retheme_descendants(conn, task_id, &next_theme_id)?;
    }
    if next_column_id != row.column_id {
        record_activity(
            conn,
            task_id,
            "moved",
            Some("status"),
            prev_key.as_deref(),
            Some(&next_key),
            None,
        )?;
    }
    if completed_at != row.completed_at {
        record_activity(
            conn,
            task_id,
            "updated",
            Some("completed_at"),
            row.completed_at.as_deref(),
            completed_at.as_deref(),
            None,
        )?;
    }
    to_task_dto(conn, task_id)?.ok_or_else(|| Fail::internal("移动后读取失败"))
}

fn apply_completed_at(
    column_key: Option<&str>,
    prev_column_key: Option<&str>,
    prev_completed_at: Option<String>,
) -> Option<String> {
    if column_key == Some("done") {
        if prev_column_key == Some("done") {
            return prev_completed_at;
        }
        return Some(now_iso());
    }
    if prev_column_key == Some("done") && column_key.is_some() && column_key != Some("done") {
        return None;
    }
    prev_completed_at
}

pub struct PatchTask<'a> {
    pub title: Option<&'a str>,
    pub description_md: Option<&'a str>,
    pub priority: Option<&'a str>,
    pub start_at: Option<Option<&'a str>>,
    pub due_at: Option<Option<&'a str>>,
    pub column_id: Option<&'a str>,
    pub label_ids: Option<&'a [String]>,
    pub parent_id: Option<Option<&'a str>>,
    pub agent_id: Option<Option<&'a str>>,
    pub squad_id: Option<Option<&'a str>>,
}

pub fn patch_task(conn: &Connection, task_id: &str, body: PatchTask<'_>) -> Result<TaskDto, Fail> {
    let row = get_task_row(conn, task_id)?.ok_or_else(|| Fail::not_found("任务不存在"))?;
    if let Some(column_id) = body.column_id {
        if column_id != row.column_id {
            move_task(
                conn,
                task_id,
                MoveTask {
                    column_id: Some(column_id),
                    theme_id: None,
                    parent_id: None,
                    sort_order: None,
                },
            )?;
        }
    }
    let fresh = get_task_row(conn, task_id)?.ok_or_else(|| Fail::not_found("任务不存在"))?;
    let next_start = match body.start_at {
        Some(value) => value,
        None => fresh.start_at.as_deref(),
    };
    let next_due = match body.due_at {
        Some(value) => value,
        None => fresh.due_at.as_deref(),
    };
    assert_due_not_before_start(next_start, next_due)?;

    let mut title = fresh.title.clone();
    let mut description = fresh.description_md.clone();
    let mut priority = fresh.priority.clone();
    let mut start_at = fresh.start_at.clone();
    let mut due_at = fresh.due_at.clone();

    if let Some(next) = body.title {
        let next = next.trim();
        if next.is_empty() {
            return Err(Fail::bad("请填写工作项标题"));
        }
        if next != fresh.title {
            record_activity(conn, task_id, "updated", Some("title"), Some(&fresh.title), Some(next), None)?;
            title = next.to_string();
        }
    }
    if let Some(next) = body.description_md {
        if next != fresh.description_md {
            record_activity(
                conn,
                task_id,
                "updated",
                Some("description_md"),
                Some(&fresh.description_md),
                Some(next),
                None,
            )?;
            description = next.to_string();
        }
    }
    if let Some(next) = body.priority {
        if !valid_priority(next) {
            return Err(Fail::bad("参数错误"));
        }
        if next != fresh.priority {
            record_activity(conn, task_id, "updated", Some("priority"), Some(&fresh.priority), Some(next), None)?;
            priority = next.to_string();
        }
    }
    if let Some(next) = body.start_at {
        if next != fresh.start_at.as_deref() {
            record_activity(
                conn,
                task_id,
                "updated",
                Some("start_at"),
                fresh.start_at.as_deref(),
                next,
                None,
            )?;
            start_at = next.map(str::to_string);
        }
    }
    if let Some(next) = body.due_at {
        if next != fresh.due_at.as_deref() {
            record_activity(
                conn,
                task_id,
                "updated",
                Some("due_at"),
                fresh.due_at.as_deref(),
                next,
                None,
            )?;
            due_at = next.map(str::to_string);
        }
    }
    if body.parent_id.is_some() {
        move_task(
            conn,
            task_id,
            MoveTask {
                column_id: None,
                parent_id: body.parent_id,
                sort_order: None,
                theme_id: None,
            },
        )?;
    }
    conn.execute(
        "UPDATE tasks SET title = ?1, description_md = ?2, priority = ?3, start_at = ?4, due_at = ?5, updated_at = ?6
         WHERE id = ?7",
        params![title, description, priority, start_at, due_at, now_iso(), task_id],
    )
    .map_err(sql_err)?;
    let _ = (body.agent_id, body.squad_id);
    if let Some(label_ids) = body.label_ids {
        let prev = label_map(conn, &[task_id.to_string()])?
            .remove(task_id)
            .unwrap_or_default();
        let mut prev_sorted = prev.clone();
        prev_sorted.sort();
        let mut next_sorted = label_ids.to_vec();
        next_sorted.sort();
        if prev_sorted != next_sorted {
            replace_labels(conn, task_id, label_ids)?;
            record_activity(
                conn,
                task_id,
                "updated",
                Some("labels"),
                Some(&prev_sorted.join(",")),
                Some(&next_sorted.join(",")),
                None,
            )?;
        }
    }
    to_task_dto(conn, task_id)?.ok_or_else(|| Fail::internal("更新后读取失败"))
}

pub fn soft_delete_task(conn: &Connection, task_id: &str) -> Result<bool, Fail> {
    if get_task_row(conn, task_id)?.is_none() {
        return Ok(false);
    }
    let mut ids = descendant_ids(conn, task_id)?;
    ids.push(task_id.to_string());
    let deleted_at = now_iso();
    for id in &ids {
        conn.execute(
            "UPDATE tasks SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2 AND deleted_at IS NULL",
            params![deleted_at, id],
        )
        .map_err(sql_err)?;
        record_activity(conn, id, "deleted", None, None, None, None)?;
    }
    crate::task_attachments::soft_delete_for_tasks(conn, &ids, &deleted_at)?;
    Ok(true)
}

fn task_has_children(conn: &Connection, task_id: &str) -> Result<bool, Fail> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM tasks WHERE parent_id = ?1 AND deleted_at IS NULL",
            params![task_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    Ok(count > 0)
}

fn child_ids(conn: &Connection, parent_id: &str) -> Result<Vec<String>, Fail> {
    let mut stmt = conn
        .prepare("SELECT id FROM tasks WHERE parent_id = ?1 AND deleted_at IS NULL")
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![parent_id], |row| row.get::<_, String>(0))
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    Ok(rows)
}

fn descendant_ids(conn: &Connection, root_id: &str) -> Result<Vec<String>, Fail> {
    let mut out = Vec::new();
    let mut pending = vec![root_id.to_string()];
    let mut seen = HashSet::from([root_id.to_string()]);
    while let Some(id) = pending.pop() {
        for child in child_ids(conn, &id)? {
            if !seen.insert(child.clone()) {
                continue;
            }
            out.push(child.clone());
            pending.push(child);
        }
    }
    Ok(out)
}

fn retheme_descendants(conn: &Connection, root_id: &str, theme_id: &str) -> Result<(), Fail> {
    for id in descendant_ids(conn, root_id)? {
        let Some(row) = get_task_row(conn, &id)? else {
            continue;
        };
        if row.theme_id == theme_id {
            continue;
        }
        let from_name = theme_display(conn, &row.theme_id);
        let to_name = theme_display(conn, theme_id);
        conn.execute(
            "UPDATE tasks SET theme_id = ?1, updated_at = ?2 WHERE id = ?3",
            params![theme_id, now_iso(), id],
        )
        .map_err(sql_err)?;
        record_activity(
            conn,
            &id,
            "moved",
            Some("theme"),
            Some(&from_name),
            Some(&to_name),
            None,
        )?;
    }
    Ok(())
}

pub fn list_activities(conn: &Connection, task_id: &str, order_desc: bool) -> Result<Vec<ActivityDto>, Fail> {
    let sql = if order_desc {
        "SELECT id, task_id, actor_user_id, action, field, old_value, new_value, created_at
         FROM task_activities WHERE task_id = ?1 ORDER BY created_at DESC"
    } else {
        "SELECT id, task_id, actor_user_id, action, field, old_value, new_value, created_at
         FROM task_activities WHERE task_id = ?1 ORDER BY created_at ASC"
    };
    let mut stmt = conn.prepare(sql).map_err(sql_err)?;
    let rows = stmt
        .query_map(params![task_id], |row| {
            let action: String = row.get(3)?;
            let action = match action.as_str() {
                "created" | "updated" | "moved" | "deleted" | "commented" | "comment_edited"
                | "comment_deleted" | "agent_started" => action,
                _ => "updated".into(),
            };
            Ok(ActivityDto {
                id: row.get(0)?,
                task_id: row.get(1)?,
                actor_user_id: row.get(2)?,
                action,
                field: row.get(4)?,
                old_value: row.get(5)?,
                new_value: row.get(6)?,
                created_at: row.get(7)?,
            })
        })
        .map_err(sql_err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(sql_err)
}

pub fn list_calendar(conn: &Connection, project_id: &str, from: &str, to: &str) -> Result<Vec<TaskDto>, Fail> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {TASK_COLS} FROM tasks
             WHERE project_id = ?1 AND deleted_at IS NULL AND due_at IS NOT NULL
               AND due_at >= ?2 AND due_at <= ?3
             ORDER BY due_at ASC"
        ))
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![project_id, from, to], read_task)
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    let ids: Vec<String> = rows.iter().map(|row| row.id.clone()).collect();
    let labels = label_map(conn, &ids)?;
    let names = crate::agents::agent_names(conn)?;
    let squads = squad_names(conn)?;
    Ok(rows
        .iter()
        .map(|row| {
            map_task(
                row,
                labels.get(&row.id).cloned().unwrap_or_default(),
                0,
                &names,
                &squads,
            )
        })
        .collect())
}

pub fn create_label(conn: &Connection, workspace_id: &str, name: &str, color: &str, description: &str) -> Result<LabelDto, Fail> {
    let description = required_description(description, "标签描述")?;
    let name = name.trim();
    if name.is_empty() {
        return Err(Fail::bad("标签名称不能为空"));
    }
    if name.chars().count() > 80 {
        return Err(Fail::bad("参数错误"));
    }
    let color = {
        let trimmed = color.trim();
        if trimmed.is_empty() { "#6b7280" } else { trimmed }
    };
    if color.chars().count() > 32 {
        return Err(Fail::bad("参数错误"));
    }
    let clash: Option<String> = conn
        .query_row(
            "SELECT id FROM labels WHERE workspace_id = ?1 AND name = ?2 AND deleted_at IS NULL",
            params![workspace_id, name],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    if clash.is_some() {
        return Err(Fail::bad("标签名称已存在"));
    }
    let created_at = now_iso();
    let id = auth::new_id();
    let sort_order = list_labels(conn, workspace_id)?.len() as i64;
    conn.execute(
        "INSERT INTO labels (id, workspace_id, name, color, sort_order, created_at, updated_at, description)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?7)",
        params![id, workspace_id, name, color, sort_order, created_at, description],
    )
    .map_err(sql_err)?;
    get_label(conn, workspace_id, &id)?.ok_or_else(|| Fail::internal("创建后读取失败"))
}

fn get_label(conn: &Connection, workspace_id: &str, label_id: &str) -> Result<Option<LabelDto>, Fail> {
    conn.query_row(
        "SELECT id, name, color, sort_order, description FROM labels
         WHERE id = ?1 AND workspace_id = ?2 AND deleted_at IS NULL",
        params![label_id, workspace_id],
        |row| {
            Ok(LabelDto {
                id: row.get(0)?,
                name: row.get(1)?,
                color: row.get(2)?,
                sort_order: row.get(3)?,
                description: row.get(4)?,
            })
        },
    )
    .optional()
    .map_err(sql_err)
}

pub fn patch_label(
    conn: &Connection,
    workspace_id: &str,
    label_id: &str,
    name: Option<&str>,
    color: Option<&str>,
    description: Option<&str>,
) -> Result<LabelDto, Fail> {
    let current = get_label(conn, workspace_id, label_id)?.ok_or_else(|| Fail::not_found("标签不存在"))?;
    let description = routing_text(description.unwrap_or(&current.description), "标签描述")?;
    let mut next_name = current.name.clone();
    let mut next_color = current.color.clone();
    if let Some(name) = name {
        let name = name.trim();
        if name.is_empty() {
            return Err(Fail::bad("标签名称不能为空"));
        }
        if name != current.name {
            let clash: Option<String> = conn
                .query_row(
                    "SELECT id FROM labels WHERE workspace_id = ?1 AND name = ?2 AND deleted_at IS NULL",
                    params![workspace_id, name],
                    |row| row.get(0),
                )
                .optional()
                .map_err(sql_err)?;
            if let Some(clash_id) = clash {
                if clash_id != label_id {
                    return Err(Fail::bad("标签名称已存在"));
                }
            }
            next_name = name.to_string();
        }
    }
    if let Some(color) = color {
        let color = color.trim();
        if color.is_empty() {
            return Err(Fail::bad("标签颜色不能为空"));
        }
        next_color = color.to_string();
    }
    conn.execute(
        "UPDATE labels SET name = ?1, color = ?2, description = ?3, updated_at = ?4 WHERE id = ?5",
        params![next_name, next_color, description, now_iso(), label_id],
    )
    .map_err(sql_err)?;
    get_label(conn, workspace_id, label_id)?.ok_or_else(|| Fail::internal("更新后读取失败"))
}

pub fn delete_label(conn: &Connection, workspace_id: &str, label_id: &str) -> Result<bool, Fail> {
    let Some(current) = get_label(conn, workspace_id, label_id)? else {
        return Ok(false);
    };
    conn.execute("DELETE FROM task_labels WHERE label_id = ?1", params![label_id])
        .map_err(sql_err)?;
    let deleted_at = now_iso();
    let renamed = format!("{}__deleted__{}", current.name, &label_id[..label_id.len().min(8)]);
    conn.execute(
        "UPDATE labels SET deleted_at = ?1, updated_at = ?1, name = ?2 WHERE id = ?3",
        params![deleted_at, renamed, label_id],
    )
    .map_err(sql_err)?;
    Ok(true)
}

struct CommentRow {
    id: String,
    task_id: String,
    author_user_id: String,
    parent_id: Option<String>,
    body_md: String,
    created_at: String,
    updated_at: String,
    edited_at: Option<String>,
}

fn require_task(conn: &Connection, task_id: &str) -> Result<(), Fail> {
    if get_task_row(conn, task_id)?.is_none() {
        return Err(Fail::not_found("任务不存在"));
    }
    Ok(())
}

fn reactions_for(
    conn: &Connection,
    comment_ids: &[String],
    current_user_id: &str,
) -> Result<HashMap<String, Vec<ReactionDto>>, Fail> {
    let mut result: HashMap<String, Vec<ReactionDto>> = HashMap::new();
    if comment_ids.is_empty() {
        return Ok(result);
    }
    let wanted: std::collections::HashSet<&str> = comment_ids.iter().map(String::as_str).collect();
    let mut stmt = conn
        .prepare("SELECT comment_id, user_id, emoji FROM task_comment_reactions ORDER BY rowid")
        .map_err(sql_err)?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(sql_err)?;
    for row in rows {
        let (comment_id, user_id, emoji) = row.map_err(sql_err)?;
        if !wanted.contains(comment_id.as_str()) {
            continue;
        }
        let list = result.entry(comment_id).or_default();
        if let Some(existing) = list.iter_mut().find(|item| item.emoji == emoji) {
            existing.count += 1;
            if user_id == current_user_id {
                existing.reacted_by_me = true;
            }
        } else {
            list.push(ReactionDto {
                emoji,
                count: 1,
                reacted_by_me: user_id == current_user_id,
            });
        }
    }
    Ok(result)
}

fn account_of(conn: &Connection, user_id: &str) -> Result<String, Fail> {
    let account: Option<String> = conn
        .query_row(
            "SELECT account FROM users WHERE id = ?1",
            params![user_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    Ok(account.unwrap_or_else(|| "用户".into()))
}

fn map_comment(row: &CommentRow, account: String, current_user_id: &str, reactions: Vec<ReactionDto>) -> CommentDto {
    CommentDto {
        id: row.id.clone(),
        task_id: row.task_id.clone(),
        author_user_id: row.author_user_id.clone(),
        author_account: account,
        parent_id: row.parent_id.clone(),
        body_md: row.body_md.clone(),
        created_at: row.created_at.clone(),
        updated_at: row.updated_at.clone(),
        edited_at: row.edited_at.clone(),
        can_edit: row.author_user_id == current_user_id,
        reactions,
    }
}

fn read_comment(row: &rusqlite::Row<'_>) -> rusqlite::Result<CommentRow> {
    Ok(CommentRow {
        id: row.get(0)?,
        task_id: row.get(1)?,
        author_user_id: row.get(2)?,
        parent_id: row.get(3)?,
        body_md: row.get(4)?,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
        edited_at: row.get(7)?,
    })
}

const COMMENT_COLS: &str = "id, task_id, author_user_id, parent_id, body_md, created_at, updated_at, edited_at";

pub fn list_comments(conn: &Connection, task_id: &str, current_user_id: &str) -> Result<Vec<CommentDto>, Fail> {
    require_task(conn, task_id)?;
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {COMMENT_COLS} FROM task_comments
             WHERE task_id = ?1 AND deleted_at IS NULL ORDER BY created_at ASC"
        ))
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![task_id], read_comment)
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    let ids: Vec<String> = rows.iter().map(|row| row.id.clone()).collect();
    let reactions = reactions_for(conn, &ids, current_user_id)?;
    let mut out = Vec::new();
    for row in &rows {
        let account = account_of(conn, &row.author_user_id)?;
        out.push(map_comment(
            row,
            account,
            current_user_id,
            reactions.get(&row.id).cloned().unwrap_or_default(),
        ));
    }
    Ok(out)
}

pub fn create_comment(
    conn: &Connection,
    task_id: &str,
    author: &AuthUser,
    body_md: &str,
    parent_id: Option<&str>,
) -> Result<CommentDto, Fail> {
    require_task(conn, task_id)?;
    if let Some(parent_id) = parent_id {
        let parent: Option<(String, Option<String>)> = conn
            .query_row(
                "SELECT id, parent_id FROM task_comments
                 WHERE id = ?1 AND task_id = ?2 AND deleted_at IS NULL",
                params![parent_id, task_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(sql_err)?;
        let Some((_, parent_parent)) = parent else {
            return Err(Fail::bad("父评论不存在"));
        };
        if parent_parent.is_some() {
            return Err(Fail::bad("仅支持一层回复"));
        }
    }
    let created_at = now_iso();
    let id = auth::new_id();
    conn.execute(
        "INSERT INTO task_comments (
            id, task_id, author_user_id, parent_id, body_md, created_at, updated_at, edited_at, deleted_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, NULL, NULL)",
        params![id, task_id, author.id, parent_id, body_md, created_at],
    )
    .map_err(sql_err)?;
    record_activity(conn, task_id, "commented", None, None, Some(&id), Some(&author.id))?;
    let row = conn
        .query_row(
            &format!("SELECT {COMMENT_COLS} FROM task_comments WHERE id = ?1"),
            params![id],
            read_comment,
        )
        .map_err(sql_err)?;
    Ok(map_comment(&row, author.account.clone(), &author.id, vec![]))
}

pub fn patch_comment(
    conn: &Connection,
    task_id: &str,
    comment_id: &str,
    user: &AuthUser,
    body_md: &str,
) -> Result<CommentDto, Fail> {
    require_task(conn, task_id)?;
    let row = load_live_comment(conn, task_id, comment_id)?;
    let Some(row) = row else {
        return Err(Fail::not_found("评论不存在"));
    };
    if row.author_user_id != user.id {
        return Err(Fail::forbidden("仅作者可编辑"));
    }
    let updated_at = now_iso();
    conn.execute(
        "UPDATE task_comments SET body_md = ?1, updated_at = ?2, edited_at = ?2 WHERE id = ?3",
        params![body_md, updated_at, comment_id],
    )
    .map_err(sql_err)?;
    record_activity(
        conn,
        task_id,
        "comment_edited",
        None,
        None,
        Some(comment_id),
        Some(&user.id),
    )?;
    let fresh = conn
        .query_row(
            &format!("SELECT {COMMENT_COLS} FROM task_comments WHERE id = ?1"),
            params![comment_id],
            read_comment,
        )
        .map_err(sql_err)?;
    let account = account_of(conn, &fresh.author_user_id)?;
    let reactions = reactions_for(conn, &[comment_id.to_string()], &user.id)?;
    Ok(map_comment(
        &fresh,
        account,
        &user.id,
        reactions.get(comment_id).cloned().unwrap_or_default(),
    ))
}

fn load_live_comment(conn: &Connection, task_id: &str, comment_id: &str) -> Result<Option<CommentRow>, Fail> {
    conn.query_row(
        &format!(
            "SELECT {COMMENT_COLS} FROM task_comments
             WHERE id = ?1 AND task_id = ?2 AND deleted_at IS NULL"
        ),
        params![comment_id, task_id],
        read_comment,
    )
    .optional()
    .map_err(sql_err)
}

pub fn delete_comment(conn: &Connection, task_id: &str, comment_id: &str, user: &AuthUser) -> Result<bool, Fail> {
    require_task(conn, task_id)?;
    let Some(row) = load_live_comment(conn, task_id, comment_id)? else {
        return Ok(false);
    };
    if row.author_user_id != user.id {
        return Err(Fail::forbidden("仅作者可删除"));
    }
    let deleted_at = now_iso();
    conn.execute(
        "UPDATE task_comments SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
        params![deleted_at, comment_id],
    )
    .map_err(sql_err)?;
    record_activity(
        conn,
        task_id,
        "comment_deleted",
        None,
        None,
        Some(comment_id),
        Some(&user.id),
    )?;
    Ok(true)
}

pub fn add_reaction(
    conn: &Connection,
    task_id: &str,
    comment_id: &str,
    user: &AuthUser,
    emoji: &str,
) -> Result<CommentDto, Fail> {
    require_task(conn, task_id)?;
    let Some(comment) = load_live_comment(conn, task_id, comment_id)? else {
        return Err(Fail::not_found("评论不存在"));
    };
    let existing: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM task_comment_reactions WHERE comment_id = ?1 AND user_id = ?2 AND emoji = ?3",
            params![comment_id, user.id, emoji],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    if existing.is_none() {
        conn.execute(
            "INSERT INTO task_comment_reactions (comment_id, user_id, emoji, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![comment_id, user.id, emoji, now_iso()],
        )
        .map_err(sql_err)?;
    }
    comment_dto(conn, &comment, &user.id)
}

pub fn remove_reaction(
    conn: &Connection,
    task_id: &str,
    comment_id: &str,
    user: &AuthUser,
    emoji: &str,
) -> Result<CommentDto, Fail> {
    require_task(conn, task_id)?;
    let Some(comment) = load_live_comment(conn, task_id, comment_id)? else {
        return Err(Fail::not_found("评论不存在"));
    };
    conn.execute(
        "DELETE FROM task_comment_reactions WHERE comment_id = ?1 AND user_id = ?2 AND emoji = ?3",
        params![comment_id, user.id, emoji],
    )
    .map_err(sql_err)?;
    comment_dto(conn, &comment, &user.id)
}

fn comment_dto(conn: &Connection, comment: &CommentRow, user_id: &str) -> Result<CommentDto, Fail> {
    let account = account_of(conn, &comment.author_user_id)?;
    let reactions = reactions_for(conn, &[comment.id.clone()], user_id)?;
    Ok(map_comment(
        comment,
        account,
        user_id,
        reactions.get(&comment.id).cloned().unwrap_or_default(),
    ))
}

pub fn journal_by_day(conn: &Connection, workspace_id: &str, day: &str) -> Result<Vec<JournalDto>, Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT id, entry_day, body_md, sort_order, created_at, updated_at FROM journal_entries
             WHERE workspace_id = ?1 AND entry_day = ?2 AND deleted_at IS NULL
             ORDER BY sort_order ASC, created_at DESC",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![workspace_id, day], read_journal)
        .map_err(sql_err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(sql_err)
}

fn read_journal(row: &rusqlite::Row<'_>) -> rusqlite::Result<JournalDto> {
    Ok(JournalDto {
        id: row.get(0)?,
        entry_day: row.get(1)?,
        body_md: row.get(2)?,
        sort_order: row.get(3)?,
        created_at: row.get(4)?,
        updated_at: row.get(5)?,
    })
}

pub fn journal_days(conn: &Connection, workspace_id: &str, limit: usize) -> Result<Vec<String>, Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT entry_day FROM journal_entries
             WHERE workspace_id = ?1 AND deleted_at IS NULL
             ORDER BY entry_day DESC",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![workspace_id], |row| row.get::<_, String>(0))
        .map_err(sql_err)?;
    let mut seen = std::collections::HashSet::new();
    let mut days = Vec::new();
    for row in rows {
        let day = row.map_err(sql_err)?;
        if seen.insert(day.clone()) {
            days.push(day);
            if days.len() >= limit {
                break;
            }
        }
    }
    Ok(days)
}

pub fn journal_recent(conn: &Connection, workspace_id: &str) -> Result<(Vec<String>, Vec<JournalDto>), Fail> {
    let days = journal_days(conn, workspace_id, 30)?;
    let mut entries = Vec::new();
    for day in &days {
        entries.extend(journal_by_day(conn, workspace_id, day)?);
    }
    Ok((days, entries))
}

pub fn create_journal(conn: &Connection, workspace_id: &str, body_md: &str, entry_day: &str) -> Result<JournalDto, Fail> {
    let created_at = now_iso();
    let id = auth::new_id();
    let sort_order = journal_by_day(conn, workspace_id, entry_day)?.len() as i64;
    conn.execute(
        "INSERT INTO journal_entries (id, workspace_id, entry_day, body_md, sort_order, created_at, updated_at, deleted_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, NULL)",
        params![id, workspace_id, entry_day, body_md, sort_order, created_at],
    )
    .map_err(sql_err)?;
    Ok(JournalDto {
        id,
        entry_day: entry_day.to_string(),
        body_md: body_md.to_string(),
        sort_order,
        created_at: created_at.clone(),
        updated_at: created_at,
    })
}

fn clip_progress(body: &str) -> String {
    body.chars().take(40).collect()
}

fn read_progress(row: &rusqlite::Row<'_>) -> rusqlite::Result<TaskProgressDto> {
    Ok(TaskProgressDto {
        id: row.get(0)?,
        task_id: row.get(1)?,
        entry_day: row.get(2)?,
        body_md: row.get(3)?,
        sort_order: row.get(4)?,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
    })
}

pub fn list_progress(conn: &Connection, task_id: &str) -> Result<Vec<TaskProgressDto>, Fail> {
    require_task(conn, task_id)?;
    let mut stmt = conn
        .prepare(
            "SELECT id, task_id, entry_day, body_md, sort_order, created_at, updated_at
             FROM task_progress_entries
             WHERE task_id = ?1 AND deleted_at IS NULL
             ORDER BY entry_day ASC, sort_order ASC, created_at ASC",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![task_id], read_progress)
        .map_err(sql_err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(sql_err)
}

pub fn create_progress(
    conn: &Connection,
    task_id: &str,
    body_md: &str,
    entry_day: &str,
    actor_user_id: Option<&str>,
) -> Result<TaskProgressDto, Fail> {
    require_task(conn, task_id)?;
    let created_at = now_iso();
    let id = auth::new_id();
    let sort_order: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_progress_entries
             WHERE task_id = ?1 AND entry_day = ?2 AND deleted_at IS NULL",
            params![task_id, entry_day],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    conn.execute(
        "INSERT INTO task_progress_entries (id, task_id, entry_day, body_md, sort_order, created_at, updated_at, deleted_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, NULL)",
        params![id, task_id, entry_day, body_md, sort_order, created_at],
    )
    .map_err(sql_err)?;
    let clipped = clip_progress(body_md);
    record_activity(
        conn,
        task_id,
        "updated",
        Some("progress"),
        None,
        Some(&clipped),
        actor_user_id,
    )?;
    Ok(TaskProgressDto {
        id,
        task_id: task_id.to_string(),
        entry_day: entry_day.to_string(),
        body_md: body_md.to_string(),
        sort_order,
        created_at: created_at.clone(),
        updated_at: created_at,
    })
}

pub fn delete_progress(
    conn: &Connection,
    task_id: &str,
    entry_id: &str,
    actor_user_id: Option<&str>,
) -> Result<bool, Fail> {
    require_task(conn, task_id)?;
    let body: Option<String> = conn
        .query_row(
            "SELECT body_md FROM task_progress_entries
             WHERE id = ?1 AND task_id = ?2 AND deleted_at IS NULL",
            params![entry_id, task_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    let Some(body) = body else {
        return Ok(false);
    };
    let deleted_at = now_iso();
    conn.execute(
        "UPDATE task_progress_entries SET deleted_at = ?1, updated_at = ?2 WHERE id = ?3",
        params![deleted_at, now_iso(), entry_id],
    )
    .map_err(sql_err)?;
    let clipped = clip_progress(&body);
    record_activity(
        conn,
        task_id,
        "updated",
        Some("progress"),
        Some(&clipped),
        Some("已删除"),
        actor_user_id,
    )?;
    Ok(true)
}

pub fn delete_journal(conn: &Connection, workspace_id: &str, entry_id: &str) -> Result<bool, Fail> {
    let exists: Option<String> = conn
        .query_row(
            "SELECT id FROM journal_entries WHERE id = ?1 AND workspace_id = ?2 AND deleted_at IS NULL",
            params![entry_id, workspace_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    if exists.is_none() {
        return Ok(false);
    }
    let deleted_at = now_iso();
    conn.execute(
        "UPDATE journal_entries SET deleted_at = ?1, updated_at = ?2 WHERE id = ?3",
        params![deleted_at, now_iso(), entry_id],
    )
    .map_err(sql_err)?;
    Ok(true)
}
