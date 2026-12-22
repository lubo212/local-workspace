use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::Value;

use crate::agents::{self, ClaimedTask, DaemonAuth};
use crate::auth;
use crate::chat::{self, ChatView, IncomingFile};
use crate::error::Fail;
use crate::store::{self, CreateTask};
use crate::time::now_iso;

pub const DRAFT_AGENT_NAME: &str = "工作项草稿";
pub const DRAFT_AGENT_DESCRIPTION: &str = "只定义工作项草稿，不执行正式工作。可以改这张卡和它的子项。不创建正式工作项，不把任务交给执行，不改项目或主题的定义。缺标签就问，不新建标签。";

const COLUMNS: &[&str] = &["backlog", "todo", "in_progress", "done", "cancelled"];
const PRIORITIES: &[&str] = &["none", "urgent", "high", "medium", "low"];

fn sql_err(err: rusqlite::Error) -> Fail {
    Fail::internal(err.to_string())
}

pub fn ensure_schema(conn: &Connection) -> Result<(), Fail> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS work_item_drafts (
            id TEXT PRIMARY KEY,
            workspace_id TEXT NOT NULL,
            project_id TEXT NOT NULL,
            theme_id TEXT,
            title TEXT NOT NULL,
            description_md TEXT NOT NULL DEFAULT '',
            column_key TEXT NOT NULL DEFAULT 'backlog',
            priority TEXT NOT NULL DEFAULT 'none',
            start_at TEXT,
            due_at TEXT,
            agent_id TEXT,
            phase TEXT NOT NULL DEFAULT 'idle',
            follow_up TEXT,
            acp_session_id TEXT,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS work_item_drafts_workspace_updated_idx
            ON work_item_drafts(workspace_id, updated_at);
        CREATE TABLE IF NOT EXISTS work_item_draft_items (
            id TEXT PRIMARY KEY,
            draft_id TEXT NOT NULL,
            title TEXT NOT NULL,
            description_md TEXT NOT NULL DEFAULT '',
            column_key TEXT NOT NULL DEFAULT 'backlog',
            priority TEXT NOT NULL DEFAULT 'none',
            start_at TEXT,
            due_at TEXT,
            agent_id TEXT,
            sort_order INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS work_item_draft_items_draft_idx
            ON work_item_draft_items(draft_id, sort_order);
        CREATE TABLE IF NOT EXISTS work_item_draft_item_labels (
            draft_item_id TEXT NOT NULL,
            label_id TEXT NOT NULL,
            PRIMARY KEY (draft_item_id, label_id)
        );",
    )
    .map_err(sql_err)
}

pub fn ensure_agent(conn: &Connection) -> Result<(), Fail> {
    ensure_schema(conn)?;
    let workspace_id = agents::shared_workspace(conn)?;
    let exists: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM agents WHERE workspace_id = ?1 AND name = ?2)",
            params![workspace_id, DRAFT_AGENT_NAME],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    if exists {
        return Ok(());
    }
    let now = now_iso();
    conn.execute(
        "INSERT INTO agents (
            id, workspace_id, name, runtime_id, created_at, updated_at, archived, description
         ) VALUES (?1, ?2, ?3, '', ?4, ?4, 0, ?5)",
        params![auth::new_id(), workspace_id, DRAFT_AGENT_NAME, now, DRAFT_AGENT_DESCRIPTION],
    )
    .map_err(sql_err)?;
    Ok(())
}

pub fn remember_running(
    conn: &Connection,
    workspace_id: &str,
    agent_id: &str,
    session_id: Option<&str>,
    connection_count: i64,
) -> Result<bool, Fail> {
    let name: Option<String> = conn
        .query_row(
            "SELECT name FROM agents WHERE id = ?1 AND workspace_id = ?2",
            params![agent_id, workspace_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    if name.as_deref() != Some(DRAFT_AGENT_NAME) {
        return Ok(false);
    }
    let running: bool = conn
        .query_row(
            "SELECT EXISTS(
                SELECT 1 FROM work_item_drafts
                WHERE workspace_id = ?1 AND phase = 'running'
             )",
            params![workspace_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    if !running {
        return Ok(false);
    }
    if let Some(session_id) = session_id.map(str::trim).filter(|value| !value.is_empty()) {
        conn.execute(
            "UPDATE work_item_drafts SET acp_session_id = ?1
             WHERE workspace_id = ?2 AND phase = 'running'",
            params![session_id, workspace_id],
        )
        .map_err(sql_err)?;
    }
    conn.execute(
        "UPDATE agents SET acp_connection_count = ?1, updated_at = ?2
         WHERE id = ?3 AND workspace_id = ?4",
        params![connection_count, now_iso(), agent_id, workspace_id],
    )
    .map_err(sql_err)?;
    Ok(true)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftCard {
    pub id: String,
    pub project_id: String,
    pub project_name: String,
    pub theme_id: Option<String>,
    pub theme_name: Option<String>,
    pub title: String,
    pub description_md: String,
    pub column_key: String,
    pub priority: String,
    pub start_at: Option<String>,
    pub due_at: Option<String>,
    pub agent_id: Option<String>,
    pub phase: String,
    pub item_count: i64,
    pub updated_at: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftItemDto {
    pub id: String,
    pub title: String,
    pub description_md: String,
    pub column_key: String,
    pub priority: String,
    pub start_at: Option<String>,
    pub due_at: Option<String>,
    pub agent_id: Option<String>,
    pub label_ids: Vec<String>,
    pub sort_order: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NamedRef {
    pub id: String,
    pub name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnRef {
    pub key: String,
    pub name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LabelRef {
    pub id: String,
    pub name: String,
    pub color: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftDetail {
    pub draft: DraftCard,
    pub items: Vec<DraftItemDto>,
    pub chat: ChatView,
    pub themes: Vec<NamedRef>,
    pub columns: Vec<ColumnRef>,
    pub labels: Vec<LabelRef>,
    pub agents: Vec<NamedRef>,
    pub runtime_ready: bool,
    pub runtime_message: Option<String>,
    pub input_locked: bool,
}

struct DraftRow {
    id: String,
    project_id: String,
    theme_id: Option<String>,
    title: String,
    description_md: String,
    column_key: String,
    priority: String,
    start_at: Option<String>,
    due_at: Option<String>,
    agent_id: Option<String>,
    phase: String,
}

fn load_row(conn: &Connection, workspace_id: &str, id: &str) -> Result<DraftRow, Fail> {
    conn.query_row(
        "SELECT id, project_id, theme_id, title, description_md, column_key, priority,
                start_at, due_at, agent_id, phase
         FROM work_item_drafts WHERE id = ?1 AND workspace_id = ?2",
        params![id, workspace_id],
        |row| {
            Ok(DraftRow {
                id: row.get(0)?,
                project_id: row.get(1)?,
                theme_id: row.get(2)?,
                title: row.get(3)?,
                description_md: row.get(4)?,
                column_key: row.get(5)?,
                priority: row.get(6)?,
                start_at: row.get(7)?,
                due_at: row.get(8)?,
                agent_id: row.get(9)?,
                phase: row.get(10)?,
            })
        },
    )
    .optional()
    .map_err(sql_err)?
    .ok_or_else(|| Fail::not_found("草稿不存在"))
}

pub fn list(conn: &Connection, workspace_id: &str) -> Result<Vec<DraftCard>, Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT d.id, d.project_id, p.name, d.theme_id, th.name, d.title, d.description_md,
                    d.column_key, d.priority, d.start_at, d.due_at, d.agent_id, d.phase,
                    (SELECT COUNT(*) FROM work_item_draft_items i WHERE i.draft_id = d.id),
                    d.updated_at
             FROM work_item_drafts d
             JOIN projects p ON p.id = d.project_id
             LEFT JOIN themes th ON th.id = d.theme_id
             WHERE d.workspace_id = ?1
             ORDER BY d.updated_at DESC",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![workspace_id], |row| {
            Ok(DraftCard {
                id: row.get(0)?,
                project_id: row.get(1)?,
                project_name: row.get(2)?,
                theme_id: row.get(3)?,
                theme_name: row.get(4)?,
                title: row.get(5)?,
                description_md: row.get(6)?,
                column_key: row.get(7)?,
                priority: row.get(8)?,
                start_at: row.get(9)?,
                due_at: row.get(10)?,
                agent_id: row.get(11)?,
                phase: row.get(12)?,
                item_count: row.get(13)?,
                updated_at: row.get(14)?,
            })
        })
        .map_err(sql_err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(sql_err)
}

pub fn detail(conn: &Connection, workspace_id: &str, id: &str) -> Result<DraftDetail, Fail> {
    let row = load_row(conn, workspace_id, id)?;
    assemble(conn, workspace_id, &row)
}

pub fn create(conn: &Connection, workspace_id: &str, body: &Value) -> Result<DraftDetail, Fail> {
    let project_id = required_text(body, "projectId")?;
    let title = required_text(body, "title")?;
    if !live_project(conn, workspace_id, &project_id)? {
        return Err(Fail::not_found("项目不存在"));
    }
    let description = optional_text(body, "descriptionMd")?.flatten().unwrap_or_default();
    if description.chars().count() > 20000 {
        return Err(Fail::bad("需求描述过长"));
    }
    let now = now_iso();
    let id = auth::new_id();
    conn.execute(
        "INSERT INTO work_item_drafts (
            id, workspace_id, project_id, theme_id, title, description_md, column_key, priority,
            start_at, due_at, agent_id, phase, follow_up, acp_session_id, created_at, updated_at
         ) VALUES (?1, ?2, ?3, NULL, ?4, ?5, 'backlog', 'none', NULL, NULL, NULL, 'idle', NULL, NULL, ?6, ?6)",
        params![id, workspace_id, project_id, title, description, now],
    )
    .map_err(sql_err)?;
    detail(conn, workspace_id, &id)
}

pub fn patch(conn: &Connection, workspace_id: &str, id: &str, body: &Value) -> Result<DraftDetail, Fail> {
    let mut row = load_row(conn, workspace_id, id)?;
    if let Some(title) = optional_text(body, "title")? {
        let title = title.ok_or_else(|| Fail::bad("请填写标题"))?;
        check_title(&title)?;
        row.title = title;
    }
    if let Some(description) = optional_text(body, "descriptionMd")? {
        let description = description.unwrap_or_default();
        if description.chars().count() > 20000 {
            return Err(Fail::bad("需求描述过长"));
        }
        row.description_md = description;
    }
    if let Some(theme_id) = optional_text(body, "themeId")? {
        if let Some(theme_id) = theme_id {
            if !theme_in_project(conn, &row.project_id, &theme_id)? {
                return Err(Fail::bad("主题不存在"));
            }
            row.theme_id = Some(theme_id);
        } else {
            row.theme_id = None;
        }
    }
    if let Some(column_key) = optional_text(body, "columnKey")? {
        let column_key = column_key.ok_or_else(|| Fail::bad("状态无效"))?;
        if !COLUMNS.contains(&column_key.as_str()) {
            return Err(Fail::bad("状态无效"));
        }
        row.column_key = column_key;
    }
    if let Some(priority) = optional_text(body, "priority")? {
        let priority = priority.ok_or_else(|| Fail::bad("优先级无效"))?;
        if !PRIORITIES.contains(&priority.as_str()) {
            return Err(Fail::bad("优先级无效"));
        }
        row.priority = priority;
    }
    if body.get("startAt").is_some() {
        row.start_at = optional_text(body, "startAt")?.flatten();
    }
    if body.get("dueAt").is_some() {
        row.due_at = optional_text(body, "dueAt")?.flatten();
    }
    assert_dates(row.start_at.as_deref(), row.due_at.as_deref())?;
    if body.get("agentId").is_some() {
        row.agent_id = None;
    }
    let now = now_iso();
    conn.execute(
        "UPDATE work_item_drafts
         SET title = ?1, description_md = ?2, theme_id = ?3, column_key = ?4, priority = ?5,
             start_at = ?6, due_at = ?7, agent_id = ?8, updated_at = ?9
         WHERE id = ?10 AND workspace_id = ?11",
        params![
            row.title,
            row.description_md,
            row.theme_id,
            row.column_key,
            row.priority,
            row.start_at,
            row.due_at,
            row.agent_id,
            now,
            id,
            workspace_id
        ],
    )
    .map_err(sql_err)?;
    detail(conn, workspace_id, id)
}

pub fn create_item(conn: &Connection, workspace_id: &str, draft_id: &str, body: &Value) -> Result<DraftDetail, Fail> {
    let row = load_row(conn, workspace_id, draft_id)?;
    let title = required_text(body, "title")?;
    let description = optional_text(body, "descriptionMd")?.flatten().unwrap_or_default();
    let sort: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM work_item_draft_items WHERE draft_id = ?1",
            params![draft_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    conn.execute(
        "INSERT INTO work_item_draft_items (
            id, draft_id, title, description_md, column_key, priority, start_at, due_at, agent_id, sort_order
         ) VALUES (?1, ?2, ?3, ?4, 'backlog', 'none', NULL, NULL, NULL, ?5)",
        params![auth::new_id(), draft_id, title, description, sort],
    )
    .map_err(sql_err)?;
    touch(conn, draft_id)?;
    detail(conn, workspace_id, &row.id)
}

pub fn patch_item(
    conn: &Connection,
    workspace_id: &str,
    draft_id: &str,
    item_id: &str,
    body: &Value,
) -> Result<DraftDetail, Fail> {
    let _draft = load_row(conn, workspace_id, draft_id)?;
    let mut item = load_item(conn, draft_id, item_id)?;
    if let Some(title) = optional_text(body, "title")? {
        item.title = title.ok_or_else(|| Fail::bad("请填写标题"))?;
        check_title(&item.title)?;
    }
    if let Some(description) = optional_text(body, "descriptionMd")? {
        item.description_md = description.unwrap_or_default();
    }
    if let Some(column_key) = optional_text(body, "columnKey")? {
        let column_key = column_key.ok_or_else(|| Fail::bad("状态无效"))?;
        if !COLUMNS.contains(&column_key.as_str()) {
            return Err(Fail::bad("状态无效"));
        }
        item.column_key = column_key;
    }
    if let Some(priority) = optional_text(body, "priority")? {
        let priority = priority.ok_or_else(|| Fail::bad("优先级无效"))?;
        if !PRIORITIES.contains(&priority.as_str()) {
            return Err(Fail::bad("优先级无效"));
        }
        item.priority = priority;
    }
    if body.get("startAt").is_some() {
        item.start_at = optional_text(body, "startAt")?.flatten();
    }
    if body.get("dueAt").is_some() {
        item.due_at = optional_text(body, "dueAt")?.flatten();
    }
    assert_dates(item.start_at.as_deref(), item.due_at.as_deref())?;
    if body.get("agentId").is_some() {
        item.agent_id = None;
    }
    conn.execute(
        "UPDATE work_item_draft_items
         SET title = ?1, description_md = ?2, column_key = ?3, priority = ?4,
             start_at = ?5, due_at = ?6, agent_id = ?7
         WHERE id = ?8 AND draft_id = ?9",
        params![
            item.title,
            item.description_md,
            item.column_key,
            item.priority,
            item.start_at,
            item.due_at,
            item.agent_id,
            item_id,
            draft_id
        ],
    )
    .map_err(sql_err)?;
    touch(conn, draft_id)?;
    detail(conn, workspace_id, draft_id)
}

pub fn delete_item(conn: &Connection, workspace_id: &str, draft_id: &str, item_id: &str) -> Result<DraftDetail, Fail> {
    load_row(conn, workspace_id, draft_id)?;
    let changed = conn
        .execute(
            "DELETE FROM work_item_draft_items WHERE id = ?1 AND draft_id = ?2",
            params![item_id, draft_id],
        )
        .map_err(sql_err)?;
    if changed == 0 {
        return Err(Fail::not_found("子项不存在"));
    }
    conn.execute(
        "DELETE FROM work_item_draft_item_labels WHERE draft_item_id = ?1",
        params![item_id],
    )
    .map_err(sql_err)?;
    touch(conn, draft_id)?;
    detail(conn, workspace_id, draft_id)
}

pub fn set_labels(
    conn: &Connection,
    workspace_id: &str,
    draft_id: &str,
    item_id: &str,
    body: &Value,
) -> Result<DraftDetail, Fail> {
    load_row(conn, workspace_id, draft_id)?;
    load_item(conn, draft_id, item_id)?;
    let Some(ids) = label_list(body)? else {
        return Err(Fail::bad("参数错误"));
    };
    for label_id in &ids {
        if !label_in_workspace(conn, workspace_id, label_id)? {
            return Err(Fail::bad("标签不存在"));
        }
    }
    let tx = conn.unchecked_transaction().map_err(sql_err)?;
    tx.execute(
        "DELETE FROM work_item_draft_item_labels WHERE draft_item_id = ?1",
        params![item_id],
    )
    .map_err(sql_err)?;
    for label_id in &ids {
        tx.execute(
            "INSERT INTO work_item_draft_item_labels (draft_item_id, label_id) VALUES (?1, ?2)",
            params![item_id, label_id],
        )
        .map_err(sql_err)?;
    }
    tx.commit().map_err(sql_err)?;
    touch(conn, draft_id)?;
    detail(conn, workspace_id, draft_id)
}

pub fn send(conn: &Connection, workspace_id: &str, draft_id: &str, text: &str) -> Result<DraftDetail, Fail> {
    send_with(conn, Path::new("."), workspace_id, draft_id, text, &[])
}

pub fn send_with(
    conn: &Connection,
    dir: &Path,
    workspace_id: &str,
    draft_id: &str,
    text: &str,
    files: &[IncomingFile],
) -> Result<DraftDetail, Fail> {
    let text = text.trim();
    if (text.is_empty() && files.is_empty()) || text.chars().count() > 8000 {
        return Err(Fail::bad("内容无效"));
    }
    let row = load_row(conn, workspace_id, draft_id)?;
    let (agent_id, ready, message) = runtime_state(conn, workspace_id)?;
    if !ready {
        return Err(Fail::bad(message.unwrap_or_else(|| "工作项草稿还不能发送".to_string())));
    }
    let (stored, mut pending_files) = chat::store_incoming_files(dir, draft_id, files)?;
    let now = now_iso();
    let message_id = auth::new_id();
    conn.execute(
        "INSERT INTO chat_messages (id, session_id, role, content, created_at)
         VALUES (?1, ?2, 'user', ?3, ?4)",
        params![message_id, draft_id, text, now],
    )
    .map_err(sql_err)?;
    chat::insert_attachment_rows(conn, &message_id, &stored)?;
    if row.phase == "idle" {
        conn.execute(
            "UPDATE work_item_drafts
             SET follow_up = ?1, follow_up_message_id = ?2, phase = 'waiting', updated_at = ?3
             WHERE id = ?4",
            params![text, message_id, now, draft_id],
        )
        .map_err(sql_err)?;
    } else {
        let pending: Option<String> = conn
            .query_row(
                "SELECT pending_turns FROM work_item_drafts WHERE id = ?1",
                params![draft_id],
                |row| row.get(0),
            )
            .map_err(sql_err)?;
        let queued = crate::chat_queue::push(
            pending.as_deref(),
            crate::chat_queue::PendingTurn {
                text: text.to_string(),
                skill_id: None,
                message_id: Some(message_id),
            },
        );
        conn.execute(
            "UPDATE work_item_drafts SET pending_turns = ?1, updated_at = ?2 WHERE id = ?3",
            params![queued, now, draft_id],
        )
        .map_err(sql_err)?;
    }
    pending_files.keep = true;
    let _ = agent_id;
    detail(conn, workspace_id, draft_id)
}

pub fn discard(conn: &Connection, workspace_id: &str, draft_id: &str) -> Result<(), Fail> {
    let row = load_row(conn, workspace_id, draft_id)?;
    if row.phase != "idle" {
        return Err(Fail::bad("正在回复，先等这一轮结束再删除"));
    }
    delete_draft(conn, draft_id)
}

pub fn promote(conn: &Connection, workspace_id: &str, draft_id: &str) -> Result<store::TaskDto, Fail> {
    let row = load_row(conn, workspace_id, draft_id)?;
    if row.phase != "idle" {
        return Err(Fail::bad("正在回复"));
    }
    let theme_id = row.theme_id.clone().filter(|value| !value.is_empty()).ok_or_else(|| Fail::bad("先选定主题"))?;
    if !theme_in_project(conn, &row.project_id, &theme_id)? {
        return Err(Fail::bad("主题不存在"));
    }
    assert_dates(row.start_at.as_deref(), row.due_at.as_deref())?;
    let parent_column = column_id(conn, workspace_id, &row.column_key)?;
    let items = items_of(conn, draft_id)?;
    let tx = conn.unchecked_transaction().map_err(sql_err)?;
    let parent = store::create_task(
        &tx,
        &row.project_id,
        &parent_column,
        CreateTask {
            title: &row.title,
            column_id: Some(&parent_column),
            parent_id: None,
            priority: Some(&row.priority),
            label_ids: &[],
            start_at: row.start_at.as_deref(),
            due_at: row.due_at.as_deref(),
            description_md: Some(&row.description_md),
            agent_id: None,
            squad_id: None,
            theme_id: Some(&theme_id),
        },
    )?;
    for item in &items {
        let child_column = column_id(&tx, workspace_id, &item.column_key)?;
        store::create_task(
            &tx,
            &row.project_id,
            &child_column,
            CreateTask {
                title: &item.title,
                column_id: Some(&child_column),
                parent_id: Some(&parent.id),
                priority: Some(&item.priority),
                label_ids: &item.label_ids,
                start_at: item.start_at.as_deref(),
                due_at: item.due_at.as_deref(),
                description_md: Some(&item.description_md),
                agent_id: None,
                squad_id: None,
                theme_id: None,
            },
        )?;
    }
    delete_draft(&tx, draft_id)?;
    tx.commit().map_err(sql_err)?;
    Ok(parent)
}

pub fn try_claim(conn: &Connection, auth: &DaemonAuth, daemon_id: &str) -> Result<Option<ClaimedTask>, Fail> {
    let running: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM work_item_drafts WHERE workspace_id = ?1 AND phase = 'running')",
            params![auth.workspace_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    if running {
        return Ok(None);
    }
    let row: Option<(
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
        String,
        String,
        String,
        String,
    )> = conn
        .query_row(
            "SELECT d.id, d.follow_up, d.follow_up_message_id, d.acp_session_id, d.title, a.id, a.description, r.provider, r.id
             FROM work_item_drafts d
             JOIN agents a ON a.workspace_id = d.workspace_id AND a.name = ?1 AND a.archived = 0
             JOIN runtimes r ON r.id = a.runtime_id
             WHERE d.workspace_id = ?2 AND d.phase = 'waiting' AND r.daemon_id = ?3
             ORDER BY d.updated_at ASC
             LIMIT 1",
            params![DRAFT_AGENT_NAME, auth.workspace_id, daemon_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                    row.get(8)?,
                ))
            },
        )
        .optional()
        .map_err(sql_err)?;
    let Some((
        draft_id,
        follow_up,
        follow_up_message_id,
        acp_session_id,
        title,
        agent_id,
        agent_description,
        provider,
        runtime_id,
    )) = row
    else {
        return Ok(None);
    };
    if agents::agent_is_busy(conn, &agent_id)? {
        return Ok(None);
    }
    let user_text = follow_up.unwrap_or_default();
    let user_text = user_text.trim();
    let attachments = chat::attachments_for_turn(conn, &draft_id, follow_up_message_id.as_deref())?;
    if user_text.is_empty() && attachments.is_empty() {
        conn.execute(
            "UPDATE work_item_drafts SET phase = 'idle', follow_up = NULL, follow_up_message_id = NULL, updated_at = ?1 WHERE id = ?2",
            params![now_iso(), draft_id],
        )
        .map_err(sql_err)?;
        return Ok(None);
    }
    let prompt = format!(
        "草稿 id：{draft_id}\n标题：{title}\n只改这张卡和它的子项。不创建正式工作项，不把任务交给执行，不改项目或主题的定义。缺标签就问，不新建标签。\n\n{user_text}"
    );
    let session_id = acp_session_id.unwrap_or_default().trim().to_string();
    let resume = !session_id.is_empty();
    let mounted = agents::mounts(conn, &auth.workspace_id, &agent_id)?;
    let now = now_iso();
    let run_id = auth::new_id();
    conn.execute(
        "INSERT INTO chat_runs (
            id, session_id, agent_id, runtime_id, daemon_token_id, status, error, started_at, finished_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, 'running', NULL, ?6, NULL)",
        params![run_id, draft_id, agent_id, runtime_id, auth.token_id, now],
    )
    .map_err(sql_err)?;
    conn.execute(
        "UPDATE work_item_drafts SET follow_up = NULL, follow_up_message_id = NULL, phase = 'running', updated_at = ?1 WHERE id = ?2",
        params![now, draft_id],
    )
    .map_err(sql_err)?;
    Ok(Some(ClaimedTask {
        kind: "draft".to_string(),
        run_id,
        task_id: draft_id,
        title,
        description_md: String::new(),
        agent_id,
        agent_description,
        provider,
        runtime_id,
        session_id,
        resume,
        prompt,
        api_credential: Some(auth::account_credential(conn, &auth.user_id)?),
        attachments: chat::claimed_attachments(attachments),
        skills: mounted.skills,
        mcp_servers: mounted.mcp_servers,
        work_path: String::new(),
        squad_id: String::new(),
        share_files: Vec::new(),
        squad_role: String::new(),
    }))
}

pub fn finish_if_draft(
    conn: &Connection,
    auth: &DaemonAuth,
    task_id: &str,
    run_id: &str,
    ok: bool,
    summary: &str,
) -> Result<bool, Fail> {
    let exists: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM work_item_drafts WHERE id = ?1 AND workspace_id = ?2)",
            params![task_id, auth.workspace_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    if !exists {
        return Ok(false);
    }
    let tx = conn.unchecked_transaction().map_err(sql_err)?;
    let row: Option<(String, String, Option<String>)> = tx
        .query_row(
            "SELECT status, daemon_token_id, finished_at FROM chat_runs WHERE id = ?1 AND session_id = ?2",
            params![run_id, task_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(sql_err)?;
    let Some((status, token_id, finished_at)) = row else {
        return Err(Fail::not_found("运行记录不存在"));
    };
    if token_id != auth.token_id {
        return Err(Fail::forbidden("只有领走它的本机进程能结束这次运行"));
    }
    if status != "running" || finished_at.is_some() {
        return Err(Fail::bad("这次运行已经结束"));
    }
    let text = if summary.trim().is_empty() {
        "这次没有文字回复".to_string()
    } else {
        summary.trim().to_string()
    };
    let now = now_iso();
    tx.execute(
        "INSERT INTO chat_messages (id, session_id, role, content, created_at, run_id)
         VALUES (?1, ?2, 'assistant', ?3, ?4, ?5)",
        params![auth::new_id(), task_id, text, now, run_id],
    )
    .map_err(sql_err)?;
    if ok {
        tx.execute(
            "UPDATE chat_runs SET status = 'succeeded', error = NULL, finished_at = ?1 WHERE id = ?2",
            params![now, run_id],
        )
    } else {
        tx.execute(
            "UPDATE chat_runs SET status = 'failed', error = ?1, finished_at = ?2 WHERE id = ?3",
            params![text, now, run_id],
        )
    }
    .map_err(sql_err)?;
    let pending: Option<String> = tx
        .query_row(
            "SELECT pending_turns FROM work_item_drafts WHERE id = ?1",
            params![task_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    let (next, rest) = crate::chat_queue::pop(pending.as_deref());
    if let Some(turn) = next {
        tx.execute(
            "UPDATE work_item_drafts
             SET phase = 'waiting', follow_up = ?1, follow_up_message_id = ?2, pending_turns = ?3, updated_at = ?4
             WHERE id = ?5",
            params![turn.text, turn.message_id, rest, now, task_id],
        )
        .map_err(sql_err)?;
    } else {
        tx.execute(
            "UPDATE work_item_drafts
             SET phase = 'idle', follow_up = NULL, follow_up_message_id = NULL, pending_turns = NULL, updated_at = ?1
             WHERE id = ?2",
            params![now, task_id],
        )
        .map_err(sql_err)?;
    }
    tx.commit().map_err(sql_err)?;
    Ok(true)
}

fn assemble(conn: &Connection, workspace_id: &str, row: &DraftRow) -> Result<DraftDetail, Fail> {
    let project_name: String = conn
        .query_row(
            "SELECT name FROM projects WHERE id = ?1",
            params![row.project_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    let theme_name: Option<String> = match row.theme_id.as_deref() {
        Some(theme_id) => conn
            .query_row("SELECT name FROM themes WHERE id = ?1", params![theme_id], |row| row.get(0))
            .optional()
            .map_err(sql_err)?,
        None => None,
    };
    let updated_at: String = conn
        .query_row(
            "SELECT updated_at FROM work_item_drafts WHERE id = ?1",
            params![row.id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    let items = items_of(conn, &row.id)?;
    let (agent_id, runtime_ready, runtime_message) = runtime_state(conn, workspace_id)?;
    let status = if runtime_ready { "online" } else { "offline" };
    let chat = conversation(conn, &row.id, &row.phase, agent_id, status)?;
    let themes = store::list_themes(conn, &row.project_id)?
        .into_iter()
        .map(|theme| NamedRef { id: theme.id, name: theme.name })
        .collect();
    let columns = store::list_columns(conn, workspace_id)?
        .into_iter()
        .map(|column| ColumnRef { key: column.key, name: column.name })
        .collect();
    let labels = store::list_labels(conn, workspace_id)?
        .into_iter()
        .map(|label| LabelRef { id: label.id, name: label.name, color: label.color })
        .collect();
    let agents = agents::list_agents(conn, workspace_id)?
        .into_iter()
        .filter(|agent| !agent.archived && agent.name != chat::AGENT_NAME && agent.name != DRAFT_AGENT_NAME)
        .map(|agent| NamedRef { id: agent.id, name: agent.name })
        .collect();
    Ok(DraftDetail {
        draft: DraftCard {
            id: row.id.clone(),
            project_id: row.project_id.clone(),
            project_name,
            theme_id: row.theme_id.clone(),
            theme_name,
            title: row.title.clone(),
            description_md: row.description_md.clone(),
            column_key: row.column_key.clone(),
            priority: row.priority.clone(),
            start_at: row.start_at.clone(),
            due_at: row.due_at.clone(),
            agent_id: row.agent_id.clone(),
            phase: row.phase.clone(),
            item_count: items.len() as i64,
            updated_at,
        },
        items,
        chat,
        themes,
        columns,
        labels,
        agents,
        runtime_ready,
        runtime_message,
        input_locked: false,
    })
}

fn items_of(conn: &Connection, draft_id: &str) -> Result<Vec<DraftItemDto>, Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT id, title, description_md, column_key, priority, start_at, due_at, agent_id, sort_order
             FROM work_item_draft_items WHERE draft_id = ?1 ORDER BY sort_order ASC, rowid ASC",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![draft_id], |row| {
            Ok(DraftItemDto {
                id: row.get(0)?,
                title: row.get(1)?,
                description_md: row.get(2)?,
                column_key: row.get(3)?,
                priority: row.get(4)?,
                start_at: row.get(5)?,
                due_at: row.get(6)?,
                agent_id: row.get(7)?,
                label_ids: Vec::new(),
                sort_order: row.get(8)?,
            })
        })
        .map_err(sql_err)?;
    let mut items = rows.collect::<Result<Vec<_>, _>>().map_err(sql_err)?;
    for item in &mut items {
        let mut labels = conn
            .prepare("SELECT label_id FROM work_item_draft_item_labels WHERE draft_item_id = ?1 ORDER BY label_id")
            .map_err(sql_err)?;
        let ids = labels
            .query_map(params![item.id], |row| row.get(0))
            .map_err(sql_err)?;
        item.label_ids = ids.collect::<Result<Vec<_>, _>>().map_err(sql_err)?;
    }
    Ok(items)
}

struct ItemRow {
    title: String,
    description_md: String,
    column_key: String,
    priority: String,
    start_at: Option<String>,
    due_at: Option<String>,
    agent_id: Option<String>,
}

fn load_item(conn: &Connection, draft_id: &str, item_id: &str) -> Result<ItemRow, Fail> {
    conn.query_row(
        "SELECT title, description_md, column_key, priority, start_at, due_at, agent_id
         FROM work_item_draft_items WHERE id = ?1 AND draft_id = ?2",
        params![item_id, draft_id],
        |row| {
            Ok(ItemRow {
                title: row.get(0)?,
                description_md: row.get(1)?,
                column_key: row.get(2)?,
                priority: row.get(3)?,
                start_at: row.get(4)?,
                due_at: row.get(5)?,
                agent_id: row.get(6)?,
            })
        },
    )
    .optional()
    .map_err(sql_err)?
    .ok_or_else(|| Fail::not_found("子项不存在"))
}

fn conversation(
    conn: &Connection,
    draft_id: &str,
    phase: &str,
    agent_id: Option<String>,
    runtime_status: &str,
) -> Result<ChatView, Fail> {
    let run = if phase == "running" {
        conn.query_row(
            "SELECT id, started_at FROM chat_runs
             WHERE session_id = ?1 AND status = 'running'
             ORDER BY started_at DESC LIMIT 1",
            params![draft_id],
            |row| Ok(chat::ChatRunDto { id: row.get(0)?, started_at: row.get(1)? }),
        )
        .optional()
        .map_err(sql_err)?
    } else {
        None
    };
    let events = chat::load_events(conn, draft_id, run.as_ref().map(|run| run.id.as_str()))?;
    let mut stmt = conn
        .prepare(
            "SELECT m.id, m.role, m.content, m.created_at, m.run_id
             FROM chat_messages m
             LEFT JOIN chat_runs r ON r.id = m.run_id
             WHERE m.session_id = ?1
             ORDER BY COALESCE(r.started_at, m.created_at), m.rowid",
        )
        .map_err(sql_err)?;
    let mapped = stmt
        .query_map(params![draft_id], |row| {
            let run_id: Option<String> = row.get(4)?;
            let timeline = run_id
                .as_ref()
                .and_then(|id| events.get(id))
                .map(|items| chat::process_events(items))
                .unwrap_or_default();
            Ok(chat::ChatMessageDto {
                id: row.get(0)?,
                role: row.get(1)?,
                content: row.get(2)?,
                created_at: row.get(3)?,
                attachments: Vec::new(),
                run_id,
                skill_name: None,
                timeline,
            })
        })
        .map_err(sql_err)?;
    let mut messages = mapped.collect::<Result<Vec<_>, _>>().map_err(sql_err)?;
    chat::fill_message_attachments(conn, draft_id, &mut messages)?;
    let timeline = run.as_ref().and_then(|run| events.get(&run.id)).cloned();
    let pending: Option<String> = conn
        .query_row(
            "SELECT pending_turns FROM work_item_drafts WHERE id = ?1",
            params![draft_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?
        .flatten();
    Ok(ChatView {
        id: draft_id.to_string(),
        phase: phase.to_string(),
        agent: agent_id.map(|id| chat::ChatAgentDto {
            id,
            name: DRAFT_AGENT_NAME.to_string(),
            runtime_id: String::new(),
            runtime_status: runtime_status.to_string(),
        }),
        messages,
        run,
        timeline,
        queued_count: crate::chat_queue::queued_count(pending.as_deref()),
    })
}

fn runtime_state(conn: &Connection, workspace_id: &str) -> Result<(Option<String>, bool, Option<String>), Fail> {
    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT id, runtime_id FROM agents
             WHERE workspace_id = ?1 AND name = ?2 AND archived = 0
             ORDER BY created_at ASC LIMIT 1",
            params![workspace_id, DRAFT_AGENT_NAME],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(sql_err)?;
    let Some((id, runtime_id)) = row else {
        return Ok((None, false, Some("工作项草稿还没有准备好".to_string())));
    };
    if runtime_id.trim().is_empty() {
        return Ok((Some(id), false, Some("工作项草稿还没有运行时".to_string())));
    }
    let online = agents::list_runtimes(conn, workspace_id)?
        .into_iter()
        .any(|runtime| runtime.id == runtime_id && runtime.status == "online");
    if online {
        Ok((Some(id), true, None))
    } else {
        Ok((Some(id), false, Some("运行时不在线".to_string())))
    }
}

fn delete_draft(conn: &Connection, draft_id: &str) -> Result<(), Fail> {
    conn.execute(
        "DELETE FROM chat_attachments WHERE message_id IN (
            SELECT id FROM chat_messages WHERE session_id = ?1
         )",
        params![draft_id],
    )
    .map_err(sql_err)?;
    conn.execute("DELETE FROM chat_events WHERE session_id = ?1", params![draft_id]).map_err(sql_err)?;
    conn.execute("DELETE FROM chat_messages WHERE session_id = ?1", params![draft_id]).map_err(sql_err)?;
    conn.execute("DELETE FROM chat_runs WHERE session_id = ?1", params![draft_id]).map_err(sql_err)?;
    conn.execute(
        "DELETE FROM work_item_draft_item_labels WHERE draft_item_id IN (
            SELECT id FROM work_item_draft_items WHERE draft_id = ?1
         )",
        params![draft_id],
    )
    .map_err(sql_err)?;
    conn.execute("DELETE FROM work_item_draft_items WHERE draft_id = ?1", params![draft_id]).map_err(sql_err)?;
    conn.execute("DELETE FROM work_item_drafts WHERE id = ?1", params![draft_id]).map_err(sql_err)?;
    Ok(())
}

fn touch(conn: &Connection, draft_id: &str) -> Result<(), Fail> {
    conn.execute(
        "UPDATE work_item_drafts SET updated_at = ?1 WHERE id = ?2",
        params![now_iso(), draft_id],
    )
    .map_err(sql_err)?;
    Ok(())
}

fn column_id(conn: &Connection, workspace_id: &str, key: &str) -> Result<String, Fail> {
    conn.query_row(
        "SELECT id FROM board_columns WHERE workspace_id = ?1 AND key = ?2",
        params![workspace_id, key],
        |row| row.get(0),
    )
    .optional()
    .map_err(sql_err)?
    .ok_or_else(|| Fail::bad("看板列不存在"))
}

fn live_project(conn: &Connection, workspace_id: &str, project_id: &str) -> Result<bool, Fail> {
    let archived: Option<i64> = conn
        .query_row(
            "SELECT archived FROM projects WHERE id = ?1 AND workspace_id = ?2",
            params![project_id, workspace_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    Ok(archived == Some(0))
}

fn theme_in_project(conn: &Connection, project_id: &str, theme_id: &str) -> Result<bool, Fail> {
    let found: Option<String> = conn
        .query_row(
            "SELECT id FROM themes WHERE id = ?1 AND project_id = ?2 AND deleted_at IS NULL",
            params![theme_id, project_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    Ok(found.is_some())
}

fn label_in_workspace(conn: &Connection, workspace_id: &str, label_id: &str) -> Result<bool, Fail> {
    let found: Option<String> = conn
        .query_row(
            "SELECT id FROM labels WHERE id = ?1 AND workspace_id = ?2 AND deleted_at IS NULL",
            params![label_id, workspace_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    Ok(found.is_some())
}

fn assert_dates(start_at: Option<&str>, due_at: Option<&str>) -> Result<(), Fail> {
    let (Some(start_at), Some(due_at)) = (start_at, due_at) else {
        return Ok(());
    };
    let start_day: String = start_at.chars().take(10).collect();
    let due_day: String = due_at.chars().take(10).collect();
    if !start_day.is_empty() && !due_day.is_empty() && due_day < start_day {
        return Err(Fail::bad("到期日不能早于开始日期"));
    }
    Ok(())
}

fn check_title(title: &str) -> Result<(), Fail> {
    if title.is_empty() {
        return Err(Fail::bad("请填写标题"));
    }
    if title.chars().count() > 500 {
        return Err(Fail::bad("标题过长"));
    }
    Ok(())
}

fn required_text(body: &Value, key: &str) -> Result<String, Fail> {
    let text = optional_text(body, key)?.flatten().ok_or_else(|| Fail::bad("参数错误"))?;
    if key == "title" || key == "projectId" {
        check_title(&text).or_else(|_| {
            if key == "projectId" && !text.is_empty() && text.chars().count() <= 80 {
                Ok(())
            } else if key == "title" {
                check_title(&text)
            } else {
                Err(Fail::bad("参数错误"))
            }
        })?;
    }
    if key == "title" {
        check_title(&text)?;
    }
    Ok(text)
}

fn optional_text(body: &Value, key: &str) -> Result<Option<Option<String>>, Fail> {
    let Some(value) = body.get(key) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(Some(None));
    }
    let Some(text) = value.as_str() else {
        return Err(Fail::bad("参数错误"));
    };
    let text = text.trim();
    if text.is_empty() {
        Ok(Some(None))
    } else {
        Ok(Some(Some(text.to_string())))
    }
}

fn label_list(body: &Value) -> Result<Option<Vec<String>>, Fail> {
    let Some(value) = body.get("labelIds") else {
        return Ok(None);
    };
    let Some(items) = value.as_array() else {
        return Err(Fail::bad("参数错误"));
    };
    let mut ids = Vec::new();
    for item in items {
        let Some(id) = item.as_str().map(str::trim).filter(|id| !id.is_empty()) else {
            return Err(Fail::bad("参数错误"));
        };
        ids.push(id.to_string());
    }
    Ok(Some(ids))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    fn temp_db() -> db::Db {
        let path = std::env::temp_dir().join(format!("goosefs-draft-{}.sqlite", auth::new_id()));
        let _ = std::fs::remove_file(&path);
        db::open(path.to_str().unwrap()).expect("open")
    }

    #[test]
    fn draft_stays_out_of_the_board_until_promoted() {
        let db = temp_db();
        let conn = &db.conn;
        let workspace = &db.workspace_id;
        let forced = agents::list_agents(conn, workspace)
            .unwrap()
            .into_iter()
            .find(|agent| agent.name == DRAFT_AGENT_NAME)
            .expect("forced agent");
        assert!(forced.runtime_id.is_empty());
        match agents::patch_agent(conn, workspace, &forced.id, Some("别的名字"), None, None, None, None) {
            Err(err) => assert!(err.message.contains("不能改")),
            Ok(_) => panic!("名字应被拒绝"),
        }
        match agents::patch_agent(conn, workspace, &forced.id, None, None, Some(true), None, None) {
            Err(err) => assert!(err.message.contains("不能删除")),
            Ok(_) => panic!("删除应被拒绝"),
        }
        match agents::create_agent(conn, workspace, DRAFT_AGENT_NAME, "missing", "") {
            Err(err) => assert!(err.message.contains("留给工作台")),
            Ok(_) => panic!("重名应被拒绝"),
        }
        let project_id: String = conn
            .query_row("SELECT id FROM projects WHERE name = 'Alpha'", [], |row| row.get(0))
            .unwrap();
        let theme_id: String = conn
            .query_row(
                "SELECT id FROM themes WHERE project_id = ?1 AND deleted_at IS NULL LIMIT 1",
                params![project_id],
                |row| row.get(0),
            )
            .unwrap();
        let label_id: String = conn
            .query_row("SELECT id FROM labels WHERE deleted_at IS NULL LIMIT 1", [], |row| row.get(0))
            .unwrap();
        assert!(agents::validate_agent_for_project(conn, &project_id, &forced.id).is_err());

        let created = create(
            conn,
            workspace,
            &serde_json::json!({ "projectId": project_id, "title": "登录改版", "descriptionMd": "先把入口说清楚" }),
        )
        .unwrap();
        let extra = create(
            conn,
            workspace,
            &serde_json::json!({ "projectId": project_id, "title": "丢掉" }),
        )
        .unwrap();
        discard(conn, workspace, &extra.draft.id).unwrap();
        assert!(list(conn, workspace).unwrap().iter().all(|card| card.id != extra.draft.id));
        match promote(conn, workspace, &created.draft.id) {
            Err(err) => assert_eq!(err.message, "先选定主题"),
            Ok(_) => panic!("没有主题不应迁入"),
        }
        let updated = patch(
            conn,
            workspace,
            &created.draft.id,
            &serde_json::json!({ "themeId": theme_id, "columnKey": "todo", "priority": "high" }),
        )
        .unwrap();
        let with_item = create_item(
            conn,
            workspace,
            &updated.draft.id,
            &serde_json::json!({ "title": "改登录页" }),
        )
        .unwrap();
        let item_id = with_item.items[0].id.clone();
        set_labels(
            conn,
            workspace,
            &updated.draft.id,
            &item_id,
            &serde_json::json!({ "labelIds": [label_id] }),
        )
        .unwrap();
        conn.execute(
            "INSERT INTO chat_messages (id, session_id, role, content, created_at) VALUES ('m1', ?1, 'user', '继续', ?2)",
            params![updated.draft.id, now_iso()],
        )
        .unwrap();
        let task = promote(conn, workspace, &updated.draft.id).unwrap();
        assert_eq!(task.title, "登录改版");
        assert_eq!(task.theme_id, theme_id);
        assert_eq!(task.priority, "high");
        assert!(list(conn, workspace).unwrap().is_empty());
        let child_labels: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_labels tl
                 JOIN tasks t ON t.id = tl.task_id
                 WHERE t.parent_id = ?1",
                params![task.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(child_labels, 1);
        let messages: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM chat_messages WHERE session_id = ?1",
                params![updated.draft.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(messages, 0);
        match send(conn, workspace, &updated.draft.id, "还在吗") {
            Err(err) => assert_eq!(err.status, 404),
            Ok(_) => panic!("草稿应已删除"),
        }
    }

    #[test]
    fn draft_queues_the_next_message_until_the_current_reply_finishes() {
        let mut db = temp_db();
        let workspace = db.workspace_id.clone();
        let uid: String = db
            .conn
            .query_row("SELECT id FROM users WHERE account = 'demo'", [], |row| row.get(0))
            .unwrap();
        let (_token, token_id) = auth::issue_daemon_token(&db.conn, &uid).unwrap();
        let auth = agents::DaemonAuth {
            token_id,
            user_id: uid,
            workspace_id: workspace.clone(),
        };
        let runtimes = agents::register(
            &db.conn,
            &auth,
            "machine-1",
            "本机",
            &[agents::RuntimeInput {
                provider: "codebuddy",
                name: "codebuddy",
                version: "1",
            }],
        )
        .unwrap();
        let forced = agents::list_agents(&db.conn, &workspace)
            .unwrap()
            .into_iter()
            .find(|agent| agent.name == DRAFT_AGENT_NAME)
            .unwrap();
        agents::patch_agent(
            &db.conn,
            &workspace,
            &forced.id,
            None,
            Some(&runtimes[0].id),
            None,
            None,
            None,
        )
        .unwrap();
        let project_id: String = db
            .conn
            .query_row("SELECT id FROM projects WHERE name = 'Alpha'", [], |row| row.get(0))
            .unwrap();
        let created = create(
            &db.conn,
            &workspace,
            &serde_json::json!({ "projectId": project_id, "title": "排队草稿" }),
        )
        .unwrap();
        send(&db.conn, &workspace, &created.draft.id, "第一句").unwrap();
        let queued = send(&db.conn, &workspace, &created.draft.id, "第二句").unwrap();
        assert_eq!(queued.chat.queued_count, 1);
        assert!(!queued.input_locked);
        let first = agents::claim(&mut db.conn, &auth, "machine-1").unwrap().unwrap();
        assert_eq!(first.kind, "draft");
        assert!(first.prompt.contains("第一句"));
        assert!(agents::claim(&mut db.conn, &auth, "machine-1").unwrap().is_none());
        agents::finish(&db.conn, &auth, &first.task_id, &first.run_id, true, "先回第一句").unwrap();
        let second = agents::claim(&mut db.conn, &auth, "machine-1").unwrap().unwrap();
        assert!(second.prompt.contains("第二句"));
        agents::finish(&db.conn, &auth, &second.task_id, &second.run_id, true, "再回第二句").unwrap();
        let done = detail(&db.conn, &workspace, &created.draft.id).unwrap();
        assert_eq!(done.draft.phase, "idle");
        assert_eq!(done.chat.queued_count, 0);
    }
}
