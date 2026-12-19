use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::Serialize;

use crate::auth::{self, AuthUser};
use crate::error::Fail;
use crate::store;
use crate::time::now_iso;

const ONLINE_WINDOW_SECS: i64 = 90;

#[derive(Clone)]
pub struct DaemonAuth {
    pub token_id: String,
    pub user_id: String,
    pub workspace_id: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeDto {
    pub id: String,
    pub daemon_id: String,
    pub device_name: String,
    pub provider: String,
    pub name: String,
    pub version: String,
    pub status: String,
    pub last_seen_at: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentDto {
    pub id: String,
    pub name: String,
    pub description: String,
    pub runtime_id: String,
    pub archived: bool,
    pub acp_session_id: Option<String>,
    pub acp_connection_count: i64,
    pub skill_count: i64,
    pub mcp_count: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpState {
    pub session_id: Option<String>,
    pub connection_count: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimedTask {
    pub run_id: String,
    pub task_id: String,
    pub title: String,
    pub description_md: String,
    pub agent_id: String,
    #[serde(rename = "instructions")]
    pub agent_description: String,
    pub provider: String,
    pub runtime_id: String,
    pub session_id: String,
    pub resume: bool,
    pub prompt: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_credential: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<ClaimedAttachment>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<ClaimedMount>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mcp_servers: Vec<ClaimedMount>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub work_path: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub squad_id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub share_files: Vec<crate::squad::ShareFile>,
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ClaimedMount {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentMounts {
    pub skills: Vec<ClaimedMount>,
    pub mcp_servers: Vec<ClaimedMount>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ClaimedAttachment {
    pub id: String,
    pub name: String,
    pub mime: String,
}

pub struct RuntimeInput<'a> {
    pub provider: &'a str,
    pub name: &'a str,
    pub version: &'a str,
}

fn sql_err(err: rusqlite::Error) -> Fail {
    Fail::internal(err.to_string())
}

/// 看板使用的那一个工作区。运行时和智能体都挂在这里，不随登录账号分开。
pub fn shared_workspace(conn: &Connection) -> Result<String, Fail> {
    conn.query_row(
        "SELECT id FROM workspaces ORDER BY rowid LIMIT 1",
        [],
        |row| row.get(0),
    )
    .optional()
    .map_err(sql_err)?
    .ok_or_else(|| Fail::not_found("工作区不存在"))
}

fn column_in_task_workspace(conn: &Connection, task_id: &str, key: &str) -> Result<String, Fail> {
    conn.query_row(
        "SELECT dest.id
         FROM tasks t
         JOIN board_columns current ON current.id = t.column_id
         JOIN board_columns dest
           ON dest.workspace_id = current.workspace_id AND dest.key = ?2
         WHERE t.id = ?1",
        params![task_id, key],
        |row| row.get(0),
    )
    .map_err(sql_err)
}

fn seen_recently(last_seen_at: &str) -> bool {
    let Ok(seen) = DateTime::parse_from_rfc3339(last_seen_at) else {
        return false;
    };
    let age = Utc::now().signed_duration_since(seen);
    (0..=ONLINE_WINDOW_SECS).contains(&age.num_seconds())
}

fn display_status(stored: &str, last_seen_at: &str) -> String {
    if stored == "online" && seen_recently(last_seen_at) {
        "online".into()
    } else {
        "offline".into()
    }
}

fn trim_required(value: &str, label: &str, max: usize) -> Result<String, Fail> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.chars().count() > max {
        return Err(Fail::bad(format!("{label}无效")));
    }
    Ok(trimmed.to_string())
}

pub fn list_runtimes(conn: &Connection, workspace_id: &str) -> Result<Vec<RuntimeDto>, Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT id, daemon_id, device_name, provider, name, version, status, last_seen_at
             FROM runtimes WHERE workspace_id = ?1
             ORDER BY device_name, provider",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![workspace_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
            ))
        })
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    Ok(rows
        .into_iter()
        .map(|(id, daemon_id, device_name, provider, name, version, status, last_seen_at)| {
            let status = display_status(&status, &last_seen_at);
            RuntimeDto {
                id,
                daemon_id,
                device_name,
                provider,
                name,
                version,
                status,
                last_seen_at,
            }
        })
        .collect())
}

fn map_agent(row: &rusqlite::Row<'_>) -> rusqlite::Result<AgentDto> {
    let session: Option<String> = row.get(5)?;
    Ok(AgentDto {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        runtime_id: row.get(3)?,
        archived: row.get::<_, i64>(4)? != 0,
        acp_session_id: blank_to_none(session),
        acp_connection_count: row.get(6)?,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
        skill_count: row.get(9)?,
        mcp_count: row.get(10)?,
    })
}

fn blank_to_none(value: Option<String>) -> Option<String> {
    value.and_then(|text| {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    })
}

pub fn list_agents(conn: &Connection, workspace_id: &str) -> Result<Vec<AgentDto>, Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT id, name, description, runtime_id, archived, acp_session_id, acp_connection_count, created_at, updated_at,
                    (SELECT COUNT(*) FROM agent_skills WHERE agent_id = agents.id),
                    (SELECT COUNT(*) FROM agent_mcp_servers WHERE agent_id = agents.id)
             FROM agents WHERE workspace_id = ?1
             ORDER BY archived ASC, created_at ASC",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![workspace_id], map_agent)
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    Ok(rows)
}

fn runtime_in_workspace(conn: &Connection, workspace_id: &str, runtime_id: &str) -> Result<bool, Fail> {
    let found: Option<String> = conn
        .query_row(
            "SELECT id FROM runtimes WHERE id = ?1 AND workspace_id = ?2",
            params![runtime_id, workspace_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    Ok(found.is_some())
}

fn agent_description(value: &str) -> Result<&str, Fail> {
    let value = value.trim();
    if value.chars().count() > 8000 {
        return Err(Fail::bad("职责与能力不能超过 8000 字"));
    }
    Ok(value)
}

pub fn create_agent(
    conn: &Connection,
    workspace_id: &str,
    name: &str,
    runtime_id: &str,
    description: &str,
) -> Result<AgentDto, Fail> {
    let description = agent_description(description)?;
    let name = trim_required(name, "名字", 80)?;
    if name == crate::drafts::DRAFT_AGENT_NAME || name == crate::squad::PM_AGENT_NAME {
        return Err(Fail::bad("这个名字留给工作台"));
    }
    if !runtime_in_workspace(conn, workspace_id, runtime_id)? {
        return Err(Fail::bad("运行时不存在"));
    }
    let id = auth::new_id();
    let now = now_iso();
    conn.execute(
        "INSERT INTO agents (id, workspace_id, name, runtime_id, created_at, updated_at, archived, description)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5, 0, ?6)",
        params![id, workspace_id, name, runtime_id, now, description],
    )
    .map_err(sql_err)?;
    Ok(AgentDto {
        id,
        name,
        description: description.to_string(),
        runtime_id: runtime_id.to_string(),
        archived: false,
        acp_session_id: None,
        acp_connection_count: 0,
        skill_count: 0,
        mcp_count: 0,
        created_at: now.clone(),
        updated_at: now,
    })
}

pub fn patch_agent(
    conn: &Connection,
    workspace_id: &str,
    agent_id: &str,
    name: Option<&str>,
    runtime_id: Option<&str>,
    archived: Option<bool>,
    description: Option<&str>,
) -> Result<AgentDto, Fail> {
    let current = list_agents(conn, workspace_id)?
        .into_iter()
        .find(|agent| agent.id == agent_id)
        .ok_or_else(|| Fail::not_found("智能体不存在"))?;
    if name.as_deref().map(str::trim) == Some(crate::squad::PM_AGENT_NAME)
        && current.name != crate::squad::PM_AGENT_NAME
    {
        return Err(Fail::bad("这个名字留给工作台"));
    }
    let locked_name = current.name == crate::drafts::DRAFT_AGENT_NAME;
    let pm_locked = current.name == crate::squad::PM_AGENT_NAME;
    let name = if let Some(name) = name {
        trim_required(name, "名字", 80)?
    } else {
        current.name
    };
    let runtime_id = if let Some(runtime_id) = runtime_id {
        if !runtime_in_workspace(conn, workspace_id, runtime_id)? {
            return Err(Fail::bad("运行时不存在"));
        }
        runtime_id.to_string()
    } else {
        current.runtime_id
    };
    let description = agent_description(description.unwrap_or(&current.description))?;
    let archived = archived.unwrap_or(current.archived);
    if locked_name {
        if name != crate::drafts::DRAFT_AGENT_NAME {
            return Err(Fail::bad("工作项草稿的名字不能改"));
        }
        if archived {
            return Err(Fail::bad("工作项草稿不能删除"));
        }
    }
    if pm_locked {
        if name != crate::squad::PM_AGENT_NAME {
            return Err(Fail::bad("PM 的名字不能改"));
        }
        if archived {
            return Err(Fail::bad("PM 不能删除"));
        }
    }
    let now = now_iso();
    conn.execute(
        "UPDATE agents SET name = ?1, runtime_id = ?2, archived = ?3, updated_at = ?4, description = ?5
         WHERE id = ?6 AND workspace_id = ?7",
        params![
            name,
            runtime_id,
            if archived { 1 } else { 0 },
            now,
            description,
            agent_id,
            workspace_id,
        ],
    )
    .map_err(sql_err)?;
    Ok(AgentDto {
        id: agent_id.to_string(),
        name,
        description: description.to_string(),
        runtime_id,
        archived,
        acp_session_id: current.acp_session_id,
        acp_connection_count: current.acp_connection_count,
        skill_count: current.skill_count,
        mcp_count: current.mcp_count,
        created_at: current.created_at,
        updated_at: now,
    })
}

const MAX_MOUNTS: usize = 32;

pub fn ensure_mount_schema(conn: &Connection) -> Result<(), Fail> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS agent_skills (
            agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
            skill_id TEXT NOT NULL REFERENCES skills(id) ON DELETE CASCADE,
            PRIMARY KEY (agent_id, skill_id)
        );
        CREATE TABLE IF NOT EXISTS agent_mcp_servers (
            agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
            server_id TEXT NOT NULL REFERENCES mcp_servers(id) ON DELETE CASCADE,
            PRIMARY KEY (agent_id, server_id)
        );",
    )
    .map_err(|err| Fail::internal(format!("挂载迁移失败: {err}")))
}

pub fn mounts(conn: &Connection, workspace_id: &str, agent_id: &str) -> Result<AgentMounts, Fail> {
    require_agent(conn, workspace_id, agent_id)?;
    load_mounts(conn, agent_id)
}

pub fn replace_mounts(
    conn: &Connection,
    workspace_id: &str,
    agent_id: &str,
    skill_ids: &[String],
    mcp_ids: &[String],
) -> Result<AgentMounts, Fail> {
    require_agent(conn, workspace_id, agent_id)?;
    let skill_ids = unique_ids(skill_ids, "Skill")?;
    let mcp_ids = unique_ids(mcp_ids, "MCP")?;
    for id in &skill_ids {
        let name = catalog_name(conn, "skills", workspace_id, id)?;
        let ready: bool = conn
            .query_row(
                "SELECT EXISTS(
                    SELECT 1 FROM skill_files
                    WHERE skill_id = ?1 AND path = 'SKILL.md' AND trim(content) <> ''
                 )",
                params![id],
                |row| row.get(0),
            )
            .map_err(sql_err)?;
        if !ready {
            return Err(Fail::bad(format!("「{name}」还没有 SKILL.md")));
        }
    }
    for id in &mcp_ids {
        let name = catalog_name(conn, "mcp_servers", workspace_id, id)?;
        let body: Option<String> = conn
            .query_row(
                "SELECT body FROM mcp_server_configurations WHERE server_id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()
            .map_err(sql_err)?;
        match body {
            Some(text) if serde_json::from_str::<crate::catalog_assets::McpConfig>(&text).is_ok() => {}
            _ => return Err(Fail::bad(format!("「{name}」还没有配置"))),
        }
    }
    let tx = conn.unchecked_transaction().map_err(sql_err)?;
    tx.execute("DELETE FROM agent_skills WHERE agent_id = ?1", params![agent_id])
        .map_err(sql_err)?;
    tx.execute("DELETE FROM agent_mcp_servers WHERE agent_id = ?1", params![agent_id])
        .map_err(sql_err)?;
    for id in &skill_ids {
        tx.execute(
            "INSERT INTO agent_skills (agent_id, skill_id) VALUES (?1, ?2)",
            params![agent_id, id],
        )
        .map_err(sql_err)?;
    }
    for id in &mcp_ids {
        tx.execute(
            "INSERT INTO agent_mcp_servers (agent_id, server_id) VALUES (?1, ?2)",
            params![agent_id, id],
        )
        .map_err(sql_err)?;
    }
    let saved = load_mounts(&tx, agent_id)?;
    tx.commit().map_err(sql_err)?;
    Ok(saved)
}

fn require_agent(conn: &Connection, workspace_id: &str, agent_id: &str) -> Result<(), Fail> {
    let found: Option<String> = conn
        .query_row(
            "SELECT id FROM agents WHERE id = ?1 AND workspace_id = ?2",
            params![agent_id, workspace_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    found.map(|_| ()).ok_or_else(|| Fail::not_found("智能体不存在"))
}

fn unique_ids(ids: &[String], label: &str) -> Result<Vec<String>, Fail> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for id in ids {
        let id = id.trim();
        if id.is_empty()
            || id.len() > 80
            || !id.chars().all(|ch| ch.is_ascii_hexdigit() || ch == '-')
        {
            return Err(Fail::bad(format!("{label}编号无效")));
        }
        if !seen.insert(id.to_string()) {
            return Err(Fail::bad(format!("{label}编号重复")));
        }
        out.push(id.to_string());
    }
    if out.len() > MAX_MOUNTS {
        return Err(Fail::bad(format!("每类最多挂载 {MAX_MOUNTS} 个")));
    }
    Ok(out)
}

fn catalog_name(conn: &Connection, table: &str, workspace_id: &str, id: &str) -> Result<String, Fail> {
    conn.query_row(
        &format!("SELECT name FROM {table} WHERE id = ?1 AND workspace_id = ?2"),
        params![id, workspace_id],
        |row| row.get(0),
    )
    .optional()
    .map_err(sql_err)?
    .ok_or_else(|| Fail::bad("编号无效"))
}

fn load_mounts(conn: &Connection, agent_id: &str) -> Result<AgentMounts, Fail> {
    Ok(AgentMounts {
        skills: mount_rows(
            conn,
            "SELECT s.id, s.name FROM agent_skills m
             JOIN skills s ON s.id = m.skill_id
             WHERE m.agent_id = ?1
             ORDER BY s.name COLLATE NOCASE, s.id",
            agent_id,
        )?,
        mcp_servers: mount_rows(
            conn,
            "SELECT s.id, s.name FROM agent_mcp_servers m
             JOIN mcp_servers s ON s.id = m.server_id
             WHERE m.agent_id = ?1
             ORDER BY s.name COLLATE NOCASE, s.id",
            agent_id,
        )?,
    })
}

fn mount_rows(conn: &Connection, sql: &str, agent_id: &str) -> Result<Vec<ClaimedMount>, Fail> {
    let mut stmt = conn.prepare(sql).map_err(sql_err)?;
    let rows = stmt
        .query_map(params![agent_id], |row| {
            Ok(ClaimedMount {
                id: row.get(0)?,
                name: row.get(1)?,
            })
        })
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    Ok(rows)
}

pub fn claimed_skill_files(
    conn: &Connection,
    auth: &DaemonAuth,
    run_id: &str,
    skill_id: &str,
) -> Result<crate::catalog_assets::SkillFiles, Fail> {
    let agent_id = running_agent(conn, auth, run_id)?;
    let mounted: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_skills WHERE agent_id = ?1 AND skill_id = ?2)",
            params![agent_id, skill_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    if !mounted {
        return Err(Fail::not_found("这场认领里没有这个 Skill"));
    }
    crate::catalog_assets::stored_skill_files(conn, skill_id)
}

pub fn claimed_mcp_config(
    conn: &Connection,
    auth: &DaemonAuth,
    run_id: &str,
    server_id: &str,
) -> Result<crate::catalog_assets::McpConfig, Fail> {
    let agent_id = running_agent(conn, auth, run_id)?;
    let mounted: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_mcp_servers WHERE agent_id = ?1 AND server_id = ?2)",
            params![agent_id, server_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    if !mounted {
        return Err(Fail::not_found("这场认领里没有这个 MCP"));
    }
    crate::catalog_assets::stored_mcp_config(conn, server_id)
}

fn running_agent(conn: &Connection, auth: &DaemonAuth, run_id: &str) -> Result<String, Fail> {
    let from_board: Option<String> = conn
        .query_row(
            "SELECT agent_id FROM task_runs
             WHERE id = ?1 AND daemon_token_id = ?2 AND status = 'running' AND finished_at IS NULL",
            params![run_id, auth.token_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    if let Some(agent_id) = from_board {
        return Ok(agent_id);
    }
    conn.query_row(
        "SELECT agent_id FROM chat_runs
         WHERE id = ?1 AND daemon_token_id = ?2 AND status = 'running' AND finished_at IS NULL",
        params![run_id, auth.token_id],
        |row| row.get(0),
    )
    .optional()
    .map_err(sql_err)?
    .ok_or_else(|| Fail::not_found("这场认领不存在"))
}

fn valid_acp_session_id(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_alphanumeric()
        && value.len() <= 200
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || ch == ':')
}

/// 守护进程写下这一路 ACP 的会话编号和当前连接数。关闭时连接数归零，编号留着。
pub fn record_acp(
    conn: &Connection,
    workspace_id: &str,
    agent_id: &str,
    session_id: Option<&str>,
    connection_count: i64,
) -> Result<(), Fail> {
    if connection_count != 0 && connection_count != 1 {
        return Err(Fail::bad("一个智能体同时只能有一路 ACP 连接"));
    }
    let session_id = blank_to_none(session_id.map(str::to_string));
    if let Some(value) = session_id.as_deref() {
        if !valid_acp_session_id(value) {
            return Err(Fail::bad("会话编号无效"));
        }
    }
    if connection_count == 1 && session_id.is_none() {
        return Err(Fail::bad("接入后要记下会话编号"));
    }
    let current = list_agents(conn, workspace_id)?
        .into_iter()
        .find(|agent| agent.id == agent_id)
        .ok_or_else(|| Fail::not_found("智能体不存在"))?;
    if current.archived {
        return Err(Fail::bad("智能体已删除"));
    }
    if crate::project_chat::remember_running(
        conn,
        workspace_id,
        agent_id,
        session_id.as_deref(),
        connection_count,
    )? {
        return Ok(());
    }
    conn.execute(
        "UPDATE agents
         SET acp_session_id = ?1, acp_connection_count = ?2, updated_at = ?3
         WHERE id = ?4 AND workspace_id = ?5",
        params![session_id, connection_count, now_iso(), agent_id, workspace_id],
    )
    .map_err(sql_err)?;
    crate::drafts::remember_acp_session(conn, workspace_id, agent_id, session_id.as_deref())?;
    Ok(())
}

pub fn acp_state(conn: &Connection, workspace_id: &str, agent_id: &str) -> Result<AcpState, Fail> {
    let current = list_agents(conn, workspace_id)?
        .into_iter()
        .find(|agent| agent.id == agent_id)
        .ok_or_else(|| Fail::not_found("智能体不存在"))?;
    Ok(AcpState {
        session_id: current.acp_session_id,
        connection_count: current.acp_connection_count,
    })
}

pub fn register(
    conn: &Connection,
    auth: &DaemonAuth,
    daemon_id: &str,
    device_name: &str,
    runtimes: &[RuntimeInput<'_>],
) -> Result<Vec<RuntimeDto>, Fail> {
    let daemon_id = trim_required(daemon_id, "机器标识", 80)?;
    let device_name = trim_required(device_name, "设备名", 120)?;
    if runtimes.is_empty() {
        return Err(Fail::bad("至少登记一个运行时"));
    }
    let now = now_iso();
    let mut providers = Vec::new();
    for runtime in runtimes {
        let provider = trim_required(runtime.provider, "供应商", 40)?;
        let name = trim_required(runtime.name, "运行时名称", 80)?;
        let version = runtime.version.trim();
        if version.is_empty() || version.chars().count() > 80 {
            return Err(Fail::bad("版本无效"));
        }
        conn.execute(
            "INSERT INTO runtimes (
                id, workspace_id, daemon_id, device_name, provider, name, version, status, last_seen_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'online', ?8)
             ON CONFLICT(workspace_id, daemon_id, provider) DO UPDATE SET
                device_name = excluded.device_name,
                name = excluded.name,
                version = excluded.version,
                status = 'online',
                last_seen_at = excluded.last_seen_at",
            params![
                auth::new_id(),
                auth.workspace_id,
                daemon_id,
                device_name,
                provider,
                name,
                version,
                now
            ],
        )
        .map_err(sql_err)?;
        providers.push(provider);
    }
    let placeholders = providers.iter().map(|_| "?").collect::<Vec<_>>().join(", ");
    let sql = format!(
        "UPDATE runtimes SET status = 'offline'
         WHERE workspace_id = ?1 AND daemon_id = ?2 AND provider NOT IN ({placeholders})"
    );
    let mut values: Vec<&dyn rusqlite::ToSql> = vec![&auth.workspace_id, &daemon_id];
    for provider in &providers {
        values.push(provider);
    }
    conn.execute(&sql, values.as_slice()).map_err(sql_err)?;
    let listed = list_runtimes(conn, &auth.workspace_id)?;
    Ok(listed
        .into_iter()
        .filter(|runtime| runtime.daemon_id == daemon_id)
        .collect())
}

pub fn heartbeat(conn: &Connection, auth: &DaemonAuth, daemon_id: &str) -> Result<(), Fail> {
    let daemon_id = trim_required(daemon_id, "机器标识", 80)?;
    let changed = conn
        .execute(
            "UPDATE runtimes SET last_seen_at = ?1 WHERE workspace_id = ?2 AND daemon_id = ?3",
            params![now_iso(), auth.workspace_id, daemon_id],
        )
        .map_err(sql_err)?;
    if changed == 0 {
        return Err(Fail::bad("请先注册运行时"));
    }
    Ok(())
}

fn project_workspace(conn: &Connection, project_id: &str) -> Result<Option<String>, Fail> {
    conn.query_row(
        "SELECT workspace_id FROM projects WHERE id = ?1",
        params![project_id],
        |row| row.get(0),
    )
    .optional()
    .map_err(sql_err)
}

fn agent_row(conn: &Connection, agent_id: &str) -> Result<Option<(String, String, i64, String)>, Fail> {
    conn.query_row(
        "SELECT id, name, archived, workspace_id FROM agents WHERE id = ?1",
        params![agent_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )
    .optional()
    .map_err(sql_err)
}

pub fn validate_agent_for_project(conn: &Connection, project_id: &str, agent_id: &str) -> Result<(), Fail> {
    if project_workspace(conn, project_id)?.is_none() {
        return Err(Fail::bad("项目不存在"));
    }
    let Some((_, name, archived, _)) = agent_row(conn, agent_id)? else {
        return Err(Fail::bad("智能体不存在或已归档"));
    };
    if archived != 0 {
        return Err(Fail::bad("智能体不存在或已归档"));
    }
    if name == crate::drafts::DRAFT_AGENT_NAME || name == crate::squad::PM_AGENT_NAME {
        return Err(Fail::bad("这个智能体不能被指派"));
    }
    Ok(())
}

pub fn set_task_agent(conn: &Connection, task_id: &str, agent_id: Option<&str>) -> Result<(), Fail> {
    let current: Option<(String, Option<String>)> = conn
        .query_row(
            "SELECT p.workspace_id, t.agent_id
             FROM tasks t JOIN projects p ON p.id = t.project_id
             WHERE t.id = ?1 AND t.deleted_at IS NULL",
            params![task_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(sql_err)?;
    let Some((_workspace_id, current_agent)) = current else {
        return Err(Fail::not_found("任务不存在"));
    };
    let next = agent_id.map(str::trim).filter(|value| !value.is_empty());
    if next == current_agent.as_deref() {
        return Ok(());
    }
    let next_name = if let Some(agent_id) = next {
        let Some((id, name, archived, _)) = agent_row(conn, agent_id)? else {
            return Err(Fail::bad("智能体不存在或已归档"));
        };
        if archived != 0 {
            return Err(Fail::bad("智能体不存在或已归档"));
        }
        let _ = id;
        Some(name)
    } else {
        None
    };
    let old_name = if let Some(agent_id) = &current_agent {
        agent_row(conn, agent_id)?.map(|(_, name, _, _)| name)
    } else {
        None
    };
    conn.execute(
        "UPDATE tasks SET agent_id = ?1, updated_at = ?2 WHERE id = ?3",
        params![next, now_iso(), task_id],
    )
    .map_err(sql_err)?;
    store::record_activity(
        conn,
        task_id,
        "updated",
        Some("agent"),
        old_name.as_deref(),
        next_name.as_deref(),
        None,
    )?;
    Ok(())
}

pub fn agent_names(conn: &Connection) -> Result<std::collections::HashMap<String, String>, Fail> {
    let mut stmt = conn
        .prepare("SELECT id, name FROM agents")
        .map_err(sql_err)?;
    let rows = stmt
        .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    Ok(rows.into_iter().collect())
}

struct ClaimCandidate {
    task_id: String,
    title: String,
    description_md: String,
    agent_id: String,
    agent_description: String,
    provider: String,
    runtime_id: String,
    column_id: String,
    todo_key: String,
    workspace_id: String,
    work_path: String,
}

pub fn claim(conn: &mut Connection, auth: &DaemonAuth, daemon_id: &str) -> Result<Option<ClaimedTask>, Fail> {
    let daemon_id = trim_required(daemon_id, "机器标识", 80)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_err)?;
    if let Some(claimed) = crate::chat::try_claim(&tx, auth, &daemon_id)? {
        tx.commit().map_err(sql_err)?;
        return Ok(Some(claimed));
    }
    if let Some(claimed) = crate::drafts::try_claim(&tx, auth, &daemon_id)? {
        tx.commit().map_err(sql_err)?;
        return Ok(Some(claimed));
    }
    if let Some(claimed) = crate::project_chat::try_claim(&tx, auth, &daemon_id)? {
        tx.commit().map_err(sql_err)?;
        return Ok(Some(claimed));
    }
    if let Some(claimed) = crate::squad::try_claim(&tx, auth, &daemon_id)? {
        tx.commit().map_err(sql_err)?;
        return Ok(Some(claimed));
    }
    let candidate: Option<ClaimCandidate> = tx
        .query_row(
            "SELECT t.id, t.title, t.description_md, a.id, a.description, r.provider, r.id, t.column_id, c.key, c.workspace_id, p.work_path
             FROM tasks t
             JOIN projects p ON p.id = t.project_id
             JOIN board_columns c ON c.id = t.column_id
             JOIN agents a ON a.id = t.agent_id
             JOIN runtimes r ON r.id = a.runtime_id
             WHERE t.deleted_at IS NULL
               AND t.agent_id IS NOT NULL
               AND a.archived = 0
               AND a.name != '工作项草稿'
               AND a.name != 'PM'
               AND r.daemon_id = ?1
               AND (
                 c.key = 'todo'
                 OR (
                   c.key = 'in_progress'
                   AND EXISTS (
                     SELECT 1 FROM task_runs done
                     WHERE done.task_id = t.id AND done.finished_at IS NOT NULL
                   )
                 )
               )
               AND NOT EXISTS (
                 SELECT 1 FROM task_runs tr
                 WHERE tr.task_id = t.id AND tr.status = 'running' AND tr.finished_at IS NULL
               )
             ORDER BY t.sort_order ASC, t.created_at ASC
             LIMIT 1",
            params![daemon_id],
            |row| {
                Ok(ClaimCandidate {
                    task_id: row.get(0)?,
                    title: row.get(1)?,
                    description_md: row.get(2)?,
                    agent_id: row.get(3)?,
                    agent_description: row.get(4)?,
                    provider: row.get(5)?,
                    runtime_id: row.get(6)?,
                    column_id: row.get(7)?,
                    todo_key: row.get(8)?,
                    workspace_id: row.get(9)?,
                    work_path: row.get(10)?,
                })
            },
        )
        .optional()
        .map_err(sql_err)?;
    let Some(candidate) = candidate else {
        tx.commit().map_err(sql_err)?;
        return Ok(None);
    };
    let in_progress: String = tx
        .query_row(
            "SELECT id FROM board_columns WHERE workspace_id = ?1 AND key = 'in_progress'",
            params![candidate.workspace_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    let now = now_iso();
    let run_id = auth::new_id();
    if candidate.column_id != in_progress {
        tx.execute(
            "UPDATE tasks SET column_id = ?1, updated_at = ?2 WHERE id = ?3",
            params![in_progress, now, candidate.task_id],
        )
        .map_err(sql_err)?;
        store::record_activity(
            &tx,
            &candidate.task_id,
            "moved",
            Some("status"),
            Some(&candidate.todo_key),
            Some("in_progress"),
            None,
        )?;
    } else {
        tx.execute(
            "UPDATE tasks SET updated_at = ?1 WHERE id = ?2",
            params![now, candidate.task_id],
        )
        .map_err(sql_err)?;
    }
    tx.execute(
        "INSERT INTO task_runs (
            id, task_id, agent_id, runtime_id, daemon_token_id, status, error, started_at, finished_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, 'running', NULL, ?6, NULL)",
        params![
            run_id,
            candidate.task_id,
            candidate.agent_id,
            candidate.runtime_id,
            auth.token_id,
            now
        ],
    )
    .map_err(sql_err)?;
    let stored_session: Option<String> = tx
        .query_row(
            "SELECT cli_session_id FROM tasks WHERE id = ?1",
            params![candidate.task_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    let session_id = match stored_session.map(|value| value.trim().to_string()).filter(|value| !value.is_empty()) {
        Some(id) => id,
        None => {
            let id = auth::new_id();
            tx.execute(
                "UPDATE tasks SET cli_session_id = ?1 WHERE id = ?2",
                params![id, candidate.task_id],
            )
            .map_err(sql_err)?;
            id
        }
    };
    let resume: bool = tx
        .query_row(
            "SELECT EXISTS(
                SELECT 1 FROM task_runs
                WHERE task_id = ?1 AND finished_at IS NOT NULL
             )",
            params![candidate.task_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    store::record_activity(
        &tx,
        &candidate.task_id,
        "agent_started",
        None,
        None,
        Some(if resume {
            "继续同一场会话"
        } else {
            "智能体开始处理"
        }),
        None,
    )?;
    let follow_up: Option<String> = tx
        .query_row(
            "SELECT agent_follow_up FROM tasks WHERE id = ?1",
            params![candidate.task_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    let follow_up = follow_up.map(|value| value.trim().to_string()).filter(|value| !value.is_empty());
    let mut prompt = task_prompt(&candidate.title, &candidate.description_md, resume, follow_up.as_deref());
    if !candidate.work_path.is_empty() {
        prompt.push_str("\n\n项目工作路径（供参考）：");
        prompt.push_str(&candidate.work_path);
    }
    let mounted = load_mounts(&tx, &candidate.agent_id)?;
    if follow_up.is_some() {
        tx.execute(
            "UPDATE tasks SET agent_follow_up = NULL WHERE id = ?1",
            params![candidate.task_id],
        )
        .map_err(sql_err)?;
    }
    let _ = candidate.column_id;
    let claimed = ClaimedTask {
        run_id,
        task_id: candidate.task_id,
        title: candidate.title,
        description_md: candidate.description_md,
        agent_id: candidate.agent_id,
        agent_description: candidate.agent_description,
        provider: candidate.provider,
        runtime_id: candidate.runtime_id,
        session_id,
        resume,
        prompt,
        kind: "board".to_string(),
        api_credential: None,
        attachments: Vec::new(),
        skills: mounted.skills,
        mcp_servers: mounted.mcp_servers,
        work_path: String::new(),
        squad_id: String::new(),
        share_files: Vec::new(),
    };
    tx.commit().map_err(sql_err)?;
    Ok(Some(claimed))
}

fn owner(conn: &Connection, user_id: &str) -> Result<AuthUser, Fail> {
    let account: String = conn
        .query_row(
            "SELECT account FROM users WHERE id = ?1",
            params![user_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    Ok(AuthUser {
        id: user_id.to_string(),
        account,
    })
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn finish(
    conn: &Connection,
    auth: &DaemonAuth,
    task_id: &str,
    run_id: &str,
    ok: bool,
    summary: &str,
) -> Result<(), Fail> {
    finish_with_share(conn, auth, task_id, run_id, ok, summary, &[])
}

pub fn finish_with_share(
    conn: &Connection,
    auth: &DaemonAuth,
    task_id: &str,
    run_id: &str,
    ok: bool,
    summary: &str,
    share_files: &[crate::squad::ShareFile],
) -> Result<(), Fail> {
    if crate::squad::finish_if_squad(conn, auth, task_id, run_id, ok, summary, share_files)? {
        return Ok(());
    }
    if crate::chat::finish_if_chat(conn, auth, task_id, run_id, ok, summary)? {
        return Ok(());
    }
    if crate::drafts::finish_if_draft(conn, auth, task_id, run_id, ok, summary)? {
        return Ok(());
    }
    if crate::project_chat::finish_if_project(conn, auth, task_id, run_id, ok, summary)? {
        return Ok(());
    }
    let row: Option<(String, String, Option<String>)> = conn
        .query_row(
            "SELECT status, daemon_token_id, finished_at FROM task_runs WHERE id = ?1 AND task_id = ?2",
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
    let author = owner(conn, &auth.user_id)?;
    let now = now_iso();
    let follow_up: Option<String> = conn
        .query_row(
            "SELECT agent_follow_up FROM tasks WHERE id = ?1",
            params![task_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?
        .flatten();
    let continue_session = follow_up.as_deref().map(str::trim).is_some_and(|value| !value.is_empty());
    if ok && continue_session {
        let todo_id = column_in_task_workspace(conn, task_id, "todo")?;
        let prev_key: Option<String> = conn
            .query_row(
                "SELECT c.key FROM tasks t JOIN board_columns c ON c.id = t.column_id WHERE t.id = ?1",
                params![task_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(sql_err)?;
        conn.execute(
            "UPDATE tasks SET column_id = ?1, completed_at = NULL, task_type = 'agent', updated_at = ?2 WHERE id = ?3",
            params![todo_id, now, task_id],
        )
        .map_err(sql_err)?;
        conn.execute(
            "UPDATE task_runs SET status = 'succeeded', error = NULL, finished_at = ?1 WHERE id = ?2",
            params![now, run_id],
        )
        .map_err(sql_err)?;
        let text = if summary.trim().is_empty() {
            "已完成".to_string()
        } else {
            summary.to_string()
        };
        store::create_comment(conn, task_id, &author, &text, None)?;
        if prev_key.as_deref() != Some("todo") {
            store::record_activity(
                conn,
                task_id,
                "moved",
                Some("status"),
                prev_key.as_deref(),
                Some("todo"),
                None,
            )?;
        }
    } else if ok {
        let done_id = column_in_task_workspace(conn, task_id, "done")?;
        let prev_key: Option<String> = conn
            .query_row(
                "SELECT c.key FROM tasks t JOIN board_columns c ON c.id = t.column_id WHERE t.id = ?1",
                params![task_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(sql_err)?;
        conn.execute(
            "UPDATE tasks SET column_id = ?1, completed_at = ?2, task_type = 'agent', updated_at = ?2 WHERE id = ?3",
            params![done_id, now, task_id],
        )
        .map_err(sql_err)?;
        conn.execute(
            "UPDATE task_runs SET status = 'succeeded', error = NULL, finished_at = ?1 WHERE id = ?2",
            params![now, run_id],
        )
        .map_err(sql_err)?;
        let text = if summary.trim().is_empty() {
            "已完成".to_string()
        } else {
            summary.to_string()
        };
        store::create_comment(conn, task_id, &author, &text, None)?;
        if prev_key.as_deref() != Some("done") {
            store::record_activity(
                conn,
                task_id,
                "moved",
                Some("status"),
                prev_key.as_deref(),
                Some("done"),
                None,
            )?;
        }
    } else {
        let text = if summary.trim().is_empty() {
            "执行失败".to_string()
        } else {
            summary.to_string()
        };
        conn.execute(
            "UPDATE task_runs SET status = 'failed', error = ?1, finished_at = ?2 WHERE id = ?3",
            params![text, now, run_id],
        )
        .map_err(sql_err)?;
        store::create_comment(conn, task_id, &author, &text, None)?;
    }
    Ok(())
}

/// 人在已指派的任务下写评论时调用。智能体自己的完成评论不走这里。
pub fn note_agent_follow_up(conn: &Connection, task_id: &str, body: &str) -> Result<(), Fail> {
    let body = body.trim();
    if body.is_empty() {
        return Ok(());
    }
    let row: Option<(Option<String>, String, String, Option<String>)> = conn
        .query_row(
            "SELECT t.agent_id, c.key, p.workspace_id, t.agent_follow_up
             FROM tasks t
             JOIN board_columns c ON c.id = t.column_id
             JOIN projects p ON p.id = t.project_id
             WHERE t.id = ?1 AND t.deleted_at IS NULL",
            params![task_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()
        .map_err(sql_err)?;
    let Some((agent_id, column_key, workspace_id, existing)) = row else {
        return Ok(());
    };
    if agent_id.as_deref().map(str::trim).unwrap_or("").is_empty() {
        return Ok(());
    }
    let next = match existing.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        Some(prev) => format!("{prev}\n\n{body}"),
        None => body.to_string(),
    };
    let running: bool = conn
        .query_row(
            "SELECT EXISTS(
                SELECT 1 FROM task_runs
                WHERE task_id = ?1 AND status = 'running' AND finished_at IS NULL
             )",
            params![task_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    let now = now_iso();
    if running || column_key == "todo" || column_key == "in_progress" {
        conn.execute(
            "UPDATE tasks SET agent_follow_up = ?1, updated_at = ?2 WHERE id = ?3",
            params![next, now, task_id],
        )
        .map_err(sql_err)?;
        return Ok(());
    }
    let todo_id: String = conn
        .query_row(
            "SELECT id FROM board_columns WHERE workspace_id = ?1 AND key = 'todo'",
            params![workspace_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    conn.execute(
        "UPDATE tasks SET agent_follow_up = ?1, column_id = ?2, completed_at = NULL, updated_at = ?3 WHERE id = ?4",
        params![next, todo_id, now, task_id],
    )
    .map_err(sql_err)?;
    store::record_activity(
        conn,
        task_id,
        "moved",
        Some("status"),
        Some(&column_key),
        Some("todo"),
        None,
    )?;
    Ok(())
}

fn task_prompt(title: &str, description: &str, resume: bool, follow_up: Option<&str>) -> String {
    if !resume {
        let mut text = format!("{}\n\n{}", title.trim(), description.trim());
        if let Some(extra) = follow_up {
            text.push_str("\n\n");
            text.push_str(extra);
        }
        return text;
    }
    if let Some(extra) = follow_up {
        return extra.to_string();
    }
    "上次执行没有完成，请从当前进度继续。".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use crate::store::{self, CreateTask};

    fn temp_db() -> db::Db {
        let path = std::env::temp_dir().join(format!("goosefs-agents-{}.sqlite", auth::new_id()));
        let _ = std::fs::remove_file(&path);
        db::open(path.to_str().unwrap()).expect("open")
    }

    fn user_id(conn: &Connection) -> String {
        conn.query_row("SELECT id FROM users WHERE account = 'demo'", [], |row| row.get(0))
            .unwrap()
    }

    fn project_and_todo(conn: &Connection, workspace_id: &str) -> (String, String) {
        let project_id: String = conn
            .query_row(
                "SELECT id FROM projects WHERE workspace_id = ?1 AND slug = 'alpha'",
                params![workspace_id],
                |row| row.get(0),
            )
            .unwrap();
        let todo: String = conn
            .query_row(
                "SELECT id FROM board_columns WHERE workspace_id = ?1 AND key = 'todo'",
                params![workspace_id],
                |row| row.get(0),
            )
            .unwrap();
        (project_id, todo)
    }

    #[test]
    fn register_is_idempotent_claim_is_single_and_finish_checks_token() {
        let mut db = temp_db();
        let conn = &mut db.conn;
        let uid = user_id(conn);
        let (token_a, id_a) = auth::issue_daemon_token(conn, &uid).unwrap();
        let (_token_b, id_b) = auth::issue_daemon_token(conn, &uid).unwrap();
        assert!(token_a.starts_with("gfs_"));
        let auth_a = DaemonAuth {
            token_id: id_a,
            user_id: uid.clone(),
            workspace_id: db.workspace_id.clone(),
        };
        let auth_b = DaemonAuth {
            token_id: id_b,
            user_id: uid,
            workspace_id: db.workspace_id.clone(),
        };
        let first = register(
            conn,
            &auth_a,
            "machine-1",
            "本机",
            &[
                RuntimeInput {
                    provider: "codebuddy",
                    name: "codebuddy",
                    version: "1",
                },
                RuntimeInput {
                    provider: "claude",
                    name: "claude",
                    version: "1",
                },
            ],
        )
        .unwrap();
        assert_eq!(first.len(), 2);
        let second = register(
            conn,
            &auth_a,
            "machine-1",
            "本机",
            &[RuntimeInput {
                provider: "codebuddy",
                name: "codebuddy",
                version: "2",
            }],
        )
        .unwrap();
        assert_eq!(second.len(), 2);
        let codebuddy = second.iter().find(|row| row.provider == "codebuddy").unwrap();
        assert_eq!(codebuddy.version, "2");
        assert_eq!(codebuddy.status, "online");
        let claude = second.iter().find(|row| row.provider == "claude").unwrap();
        assert_eq!(claude.status, "offline");
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM runtimes WHERE daemon_id = 'machine-1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 2);

        let agent = create_agent(conn, &db.workspace_id, "搭档", &codebuddy.id, "排查 RPC 堆积").unwrap();
        let (project_id, todo) = project_and_todo(conn, &db.workspace_id);
        let mut ids = Vec::new();
        for title in ["待办甲", "待办乙"] {
            let task = store::create_task(
                conn,
                &project_id,
                &todo,
                CreateTask {
                    title,
                    column_id: Some(&todo),
                    parent_id: None,
                    priority: None,
                    label_ids: &[],
                    start_at: None,
                    due_at: None,
                    description_md: Some("描述"),
                    agent_id: Some(&agent.id),
                    squad_id: None,
                    theme_id: None,
                },
            )
            .unwrap();
            ids.push(task.id);
        }
        let first_claim = claim(conn, &auth_a, "machine-1").unwrap().unwrap();
        let second_claim = claim(conn, &auth_a, "machine-1").unwrap().unwrap();
        assert_eq!(first_claim.agent_description, "排查 RPC 堆积");
        assert_eq!(serde_json::to_value(&first_claim).unwrap()["instructions"], "排查 RPC 堆积");
        assert_ne!(first_claim.task_id, second_claim.task_id);
        assert!(claim(conn, &auth_a, "machine-1").unwrap().is_none());
        let err = finish(conn, &auth_b, &first_claim.task_id, &first_claim.run_id, true, "不行").unwrap_err();
        assert_eq!(err.status, 403);
        finish(conn, &auth_a, &first_claim.task_id, &first_claim.run_id, false, "失败了").unwrap();
        assert!(!first_claim.resume);
        assert!(!first_claim.session_id.is_empty());
        assert_ne!(first_claim.session_id, second_claim.session_id);
        let again = claim(conn, &auth_a, "machine-1").unwrap().unwrap();
        assert_eq!(again.task_id, first_claim.task_id);
        assert!(again.resume);
        assert_eq!(again.session_id, first_claim.session_id);
        assert_eq!(again.prompt, "上次执行没有完成，请从当前进度继续。");
        finish(conn, &auth_a, &again.task_id, &again.run_id, true, "做好了").unwrap();
        let column: String = conn
            .query_row(
                "SELECT c.key FROM tasks t JOIN board_columns c ON c.id = t.column_id WHERE t.id = ?1",
                params![again.task_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(column, "done");
        let task_type: String = conn
            .query_row("SELECT task_type FROM tasks WHERE id = ?1", params![again.task_id], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(task_type, "agent");
        let _ = ids;
    }

    #[test]
    fn follow_up_comment_reuses_the_same_session() {
        let mut db = temp_db();
        let conn = &mut db.conn;
        let uid = user_id(conn);
        let (token, token_id) = auth::issue_daemon_token(conn, &uid).unwrap();
        assert!(token.starts_with("gfs_"));
        let auth = DaemonAuth {
            token_id,
            user_id: uid,
            workspace_id: db.workspace_id.clone(),
        };
        let runtimes = register(
            conn,
            &auth,
            "machine-1",
            "本机",
            &[RuntimeInput {
                provider: "codebuddy",
                name: "codebuddy",
                version: "1",
            }],
        )
        .unwrap();
        let agent = create_agent(conn, &db.workspace_id, "搭档", &runtimes[0].id, "").unwrap();
        let (project_id, todo) = project_and_todo(conn, &db.workspace_id);
        let task = store::create_task(
            conn,
            &project_id,
            &todo,
            CreateTask {
                title: "继续做",
                column_id: Some(&todo),
                parent_id: None,
                priority: None,
                label_ids: &[],
                start_at: None,
                due_at: None,
                description_md: Some("先写草稿"),
                agent_id: Some(&agent.id),
                squad_id: None,
                theme_id: None,
            },
        )
        .unwrap();
        let first = claim(conn, &auth, "machine-1").unwrap().unwrap();
        assert!(!first.resume);
        assert!(first.prompt.contains("先写草稿"));
        note_agent_follow_up(conn, &task.id, "把标题改短").unwrap();
        finish(conn, &auth, &first.task_id, &first.run_id, true, "草稿好了").unwrap();
        let column: String = conn
            .query_row(
                "SELECT c.key FROM tasks t JOIN board_columns c ON c.id = t.column_id WHERE t.id = ?1",
                params![task.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(column, "todo");
        let next = claim(conn, &auth, "machine-1").unwrap().unwrap();
        assert_eq!(next.task_id, first.task_id);
        assert!(next.resume);
        assert_eq!(next.session_id, first.session_id);
        assert_eq!(next.prompt, "把标题改短");
        finish(conn, &auth, &next.task_id, &next.run_id, true, "改好了").unwrap();
        let column: String = conn
            .query_row(
                "SELECT c.key FROM tasks t JOIN board_columns c ON c.id = t.column_id WHERE t.id = ?1",
                params![task.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(column, "done");
        note_agent_follow_up(conn, &task.id, "再补一句").unwrap();
        let later = claim(conn, &auth, "machine-1").unwrap().unwrap();
        assert_eq!(later.session_id, first.session_id);
        assert!(later.resume);
        assert_eq!(later.prompt, "再补一句");
        let completed_at: Option<String> = conn
            .query_row("SELECT completed_at FROM tasks WHERE id = ?1", params![task.id], |row| {
                row.get(0)
            })
            .unwrap();
        assert!(completed_at.is_none());
    }

    #[test]
    fn another_workspace_can_use_the_same_agent() {
        let mut db = temp_db();
        let conn = &mut db.conn;
        let uid = user_id(conn);
        let (_token, token_id) = auth::issue_daemon_token(conn, &uid).unwrap();
        let auth = DaemonAuth {
            token_id,
            user_id: uid,
            workspace_id: db.workspace_id.clone(),
        };
        let runtimes = register(
            conn,
            &auth,
            "machine-1",
            "本机",
            &[RuntimeInput {
                provider: "codebuddy",
                name: "codebuddy",
                version: "1",
            }],
        )
        .unwrap();
        let agent = create_agent(conn, &db.workspace_id, "搭档", &runtimes[0].id, "").unwrap();
        let other_user = auth::new_id();
        let other_workspace = auth::new_id();
        let now = now_iso();
        let password_hash = auth::hash_password("unused", None).unwrap();
        conn.execute(
            "INSERT INTO users (id, account, password_hash, created_at) VALUES (?1, 'other', ?2, ?3)",
            params![other_user, password_hash, now],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO workspaces (id, user_id, name, created_at) VALUES (?1, ?2, '另一工作区', ?3)",
            params![other_workspace, other_user, now],
        )
        .unwrap();
        let mut todo = String::new();
        for (key, name, sort_order) in [
            ("backlog", "积压", 0),
            ("todo", "待办", 1),
            ("in_progress", "进行中", 2),
            ("done", "完毕", 3),
            ("cancelled", "取消", 4),
        ] {
            let id = auth::new_id();
            if key == "todo" {
                todo = id.clone();
            }
            conn.execute(
                "INSERT INTO board_columns (id, workspace_id, key, name, sort_order) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, other_workspace, key, name, sort_order],
            )
            .unwrap();
        }
        let project_id = auth::new_id();
        conn.execute(
            "INSERT INTO projects (id, workspace_id, name, slug, sort_order, archived, created_at, updated_at)
             VALUES (?1, ?2, '别的项目', 'other', 0, 0, ?3, ?3)",
            params![project_id, other_workspace, now],
        )
        .unwrap();
        let task = store::create_task(
            conn,
            &project_id,
            &todo,
            CreateTask {
                title: "别人的任务",
                column_id: Some(&todo),
                parent_id: None,
                priority: None,
                label_ids: &[],
                start_at: None,
                due_at: None,
                description_md: None,
                agent_id: Some(&agent.id),
                squad_id: None,
                theme_id: None,
            },
        )
        .unwrap();
        assert_eq!(task.agent_id.as_deref(), Some(agent.id.as_str()));
        let claimed = claim(conn, &auth, "machine-1").unwrap().unwrap();
        assert_eq!(claimed.task_id, task.id);
        let column_workspace: String = conn
            .query_row(
                "SELECT c.workspace_id FROM tasks t JOIN board_columns c ON c.id = t.column_id WHERE t.id = ?1",
                params![task.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(column_workspace, other_workspace);
        let column_key: String = conn
            .query_row(
                "SELECT c.key FROM tasks t JOIN board_columns c ON c.id = t.column_id WHERE t.id = ?1",
                params![task.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(column_key, "in_progress");
    }

    #[test]
    fn acp_record_keeps_the_session_after_the_connection_closes() {
        let mut db = temp_db();
        let conn = &mut db.conn;
        let uid = user_id(conn);
        let (_token, token_id) = auth::issue_daemon_token(conn, &uid).unwrap();
        let auth = DaemonAuth {
            token_id,
            user_id: uid,
            workspace_id: db.workspace_id.clone(),
        };
        register(
            conn,
            &auth,
            "machine-1",
            "本机",
            &[RuntimeInput {
                provider: "codebuddy",
                name: "codebuddy",
                version: "1",
            }],
        )
        .unwrap();
        let runtime_id: String = conn
            .query_row(
                "SELECT id FROM runtimes WHERE provider = 'codebuddy'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let agent = create_agent(conn, &db.workspace_id, "搭档", &runtime_id, "").unwrap();
        assert_eq!(agent.acp_connection_count, 0);
        assert!(agent.acp_session_id.is_none());

        let err = record_acp(conn, &db.workspace_id, &agent.id, None, 1).unwrap_err();
        assert_eq!(err.message, "接入后要记下会话编号");
        let err = record_acp(conn, &db.workspace_id, &agent.id, Some("sess-1"), 2).unwrap_err();
        assert_eq!(err.message, "一个智能体同时只能有一路 ACP 连接");

        record_acp(conn, &db.workspace_id, &agent.id, Some("sess-1"), 1).unwrap();
        let state = acp_state(conn, &db.workspace_id, &agent.id).unwrap();
        assert_eq!(state.session_id.as_deref(), Some("sess-1"));
        assert_eq!(state.connection_count, 1);

        record_acp(conn, &db.workspace_id, &agent.id, Some("sess-1"), 0).unwrap();
        let state = acp_state(conn, &db.workspace_id, &agent.id).unwrap();
        assert_eq!(state.session_id.as_deref(), Some("sess-1"));
        assert_eq!(state.connection_count, 0);

        patch_agent(conn, &db.workspace_id, &agent.id, None, None, Some(true), None).unwrap();
        let err = record_acp(conn, &db.workspace_id, &agent.id, Some("sess-1"), 1).unwrap_err();
        assert_eq!(err.message, "智能体已删除");
    }

    #[test]
    fn mounts_reject_incomplete_entries_and_claim_lists_ids_only() {
        let mut db = temp_db();
        let conn = &mut db.conn;
        let uid = user_id(conn);
        let (_token, token_id) = auth::issue_daemon_token(conn, &uid).unwrap();
        let auth = DaemonAuth {
            token_id,
            user_id: uid,
            workspace_id: db.workspace_id.clone(),
        };
        let runtimes = register(
            conn,
            &auth,
            "machine-1",
            "本机",
            &[RuntimeInput {
                provider: "codebuddy",
                name: "codebuddy",
                version: "1",
            }],
        )
        .unwrap();
        let agent = create_agent(conn, &db.workspace_id, "搭档", &runtimes[0].id, "").unwrap();
        let bare_skill: crate::catalog::EntryBody =
            serde_json::from_str(r#"{"name":"空技能"}"#).unwrap();
        let bare = crate::catalog::create(conn, crate::catalog::Catalog::Skills, &db.workspace_id, &bare_skill)
            .unwrap();
        let err = replace_mounts(conn, &db.workspace_id, &agent.id, &[bare.id.clone()], &[]).unwrap_err();
        assert!(err.message.contains("SKILL.md"));
        let bare_mcp: crate::catalog::EntryBody = serde_json::from_str(r#"{"name":"空 MCP"}"#).unwrap();
        let bare_server =
            crate::catalog::create(conn, crate::catalog::Catalog::McpServers, &db.workspace_id, &bare_mcp)
                .unwrap();
        let err = replace_mounts(conn, &db.workspace_id, &agent.id, &[], &[bare_server.id.clone()]).unwrap_err();
        assert!(err.message.contains("还没有配置"));
        let err = replace_mounts(
            conn,
            &db.workspace_id,
            &agent.id,
            &["aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".into()],
            &[],
        )
        .unwrap_err();
        assert_eq!(err.message, "编号无效");
        let too_many: Vec<String> = (0..33).map(|index| format!("{index:032x}")).collect();
        let err = replace_mounts(conn, &db.workspace_id, &agent.id, &too_many, &[]).unwrap_err();
        assert!(err.message.contains("32"));

        let skill_body: crate::catalog::EntryBody = serde_json::from_str(r#"{"name":"记事"}"#).unwrap();
        let skill = crate::catalog::create(conn, crate::catalog::Catalog::Skills, &db.workspace_id, &skill_body)
            .unwrap();
        conn.execute(
            "INSERT INTO skill_files (skill_id, path, content) VALUES (?1, 'SKILL.md', 'SECRET-SKILL-BODY')",
            params![skill.id],
        )
        .unwrap();
        let server_body: crate::catalog::EntryBody = serde_json::from_str(r#"{"name":"工作台"}"#).unwrap();
        let server =
            crate::catalog::create(conn, crate::catalog::Catalog::McpServers, &db.workspace_id, &server_body)
                .unwrap();
        conn.execute(
            "INSERT INTO mcp_server_configurations (server_id, transport, body) VALUES (?1, 'stdio', ?2)",
            params![
                server.id,
                r#"{"type":"stdio","command":"/bin/goosefs-agent","args":["api-mcp"]}"#
            ],
        )
        .unwrap();
        let saved = replace_mounts(
            conn,
            &db.workspace_id,
            &agent.id,
            &[skill.id.clone()],
            &[server.id.clone()],
        )
        .unwrap();
        assert_eq!(saved.skills[0].name, "记事");
        assert_eq!(saved.mcp_servers[0].name, "工作台");
        let listed = list_agents(conn, &db.workspace_id).unwrap();
        let listed = listed.iter().find(|item| item.id == agent.id).unwrap();
        assert_eq!(listed.skill_count, 1);
        assert_eq!(listed.mcp_count, 1);

        let (project_id, todo) = project_and_todo(conn, &db.workspace_id);
        store::create_task(
            conn,
            &project_id,
            &todo,
            CreateTask {
                title: "带上能力",
                column_id: Some(&todo),
                parent_id: None,
                priority: None,
                label_ids: &[],
                start_at: None,
                due_at: None,
                description_md: Some("描述"),
                agent_id: Some(&agent.id),
                squad_id: None,
                theme_id: None,
            },
        )
        .unwrap();
        let claimed = claim(conn, &auth, "machine-1").unwrap().unwrap();
        assert_eq!(claimed.skills[0].id, skill.id);
        assert_eq!(claimed.mcp_servers[0].name, "工作台");
        let body = serde_json::to_string(&claimed).unwrap();
        assert!(!body.contains("SECRET-SKILL-BODY"));
        assert!(!body.contains("/bin/goosefs-agent"));
        let files = claimed_skill_files(conn, &auth, &claimed.run_id, &skill.id).unwrap();
        let dumped = serde_json::to_string(&files).unwrap();
        assert!(dumped.contains("SECRET-SKILL-BODY"));
        let config = claimed_mcp_config(conn, &auth, &claimed.run_id, &server.id).unwrap();
        assert!(serde_json::to_string(&config).unwrap().contains("/bin/goosefs-agent"));
        let missing = claimed_skill_files(conn, &auth, &claimed.run_id, &bare.id).unwrap_err();
        assert_eq!(missing.status, 404);

        crate::catalog::delete(conn, crate::catalog::Catalog::Skills, &db.workspace_id, &skill.id).unwrap();
        let left = mounts(conn, &db.workspace_id, &agent.id).unwrap();
        assert!(left.skills.is_empty());
        assert_eq!(left.mcp_servers.len(), 1);
    }
}
