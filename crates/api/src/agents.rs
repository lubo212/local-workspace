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
    pub pm_schedulable: bool,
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
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub squad_role: String,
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
        pm_schedulable: row.get::<_, i64>(11)? != 0,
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
                    (SELECT COUNT(*) FROM agent_mcp_servers WHERE agent_id = agents.id),
                    pm_schedulable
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
    let pm_schedulable = !is_required_agent(&name);
    conn.execute(
        "INSERT INTO agents (id, workspace_id, name, runtime_id, created_at, updated_at, archived, description, pm_schedulable)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5, 0, ?6, ?7)",
        params![id, workspace_id, name, runtime_id, now, description, if pm_schedulable { 1 } else { 0 }],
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
        pm_schedulable,
        created_at: now.clone(),
        updated_at: now,
    })
}

fn is_required_agent(name: &str) -> bool {
    name == crate::drafts::DRAFT_AGENT_NAME || name == crate::chat::AGENT_NAME
}

/// 工作项草稿和聊天框不能删除，也不能被 PM 调度。启动时把存量行锁回去。
pub fn lock_required_agents(conn: &Connection) -> Result<(), Fail> {
    let workspace_id = shared_workspace(conn)?;
    conn.execute(
        "UPDATE agents
         SET archived = 0, pm_schedulable = 0, updated_at = ?1
         WHERE workspace_id = ?2 AND name IN (?3, ?4)
           AND (archived != 0 OR pm_schedulable != 0)",
        params![
            now_iso(),
            workspace_id,
            crate::drafts::DRAFT_AGENT_NAME,
            crate::chat::AGENT_NAME
        ],
    )
    .map_err(sql_err)?;
    Ok(())
}

pub fn patch_agent(
    conn: &Connection,
    workspace_id: &str,
    agent_id: &str,
    name: Option<&str>,
    runtime_id: Option<&str>,
    archived: Option<bool>,
    description: Option<&str>,
    pm_schedulable: Option<bool>,
) -> Result<AgentDto, Fail> {
    let current = list_agents(conn, workspace_id)?
        .into_iter()
        .find(|agent| agent.id == agent_id)
        .ok_or_else(|| Fail::not_found("智能体不存在"))?;
    if let Some(next) = name.as_deref().map(str::trim) {
        if next != current.name
            && (next == crate::squad::PM_AGENT_NAME
                || next == crate::drafts::DRAFT_AGENT_NAME
                || next == crate::chat::AGENT_NAME)
        {
            return Err(Fail::bad("这个名字留给工作台"));
        }
    }
    let current_name = current.name.clone();
    let locked_name = current_name == crate::drafts::DRAFT_AGENT_NAME;
    let chat_locked = current_name == crate::chat::AGENT_NAME;
    let required = is_required_agent(&current_name);
    let pm_locked = current_name == crate::squad::PM_AGENT_NAME;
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
    if required {
        if let Some(flag) = pm_schedulable {
            if flag != current.pm_schedulable {
                return Err(Fail::bad(format!("{current_name}不能改允许 PM 调度")));
            }
        }
    }
    let pm_schedulable = if required {
        false
    } else {
        pm_schedulable.unwrap_or(current.pm_schedulable)
    };
    if locked_name {
        if name != crate::drafts::DRAFT_AGENT_NAME {
            return Err(Fail::bad("工作项草稿的名字不能改"));
        }
        if archived {
            return Err(Fail::bad("工作项草稿不能删除"));
        }
    }
    if chat_locked {
        if name != crate::chat::AGENT_NAME {
            return Err(Fail::bad("聊天框的名字不能改"));
        }
        if archived {
            return Err(Fail::bad("聊天框不能删除"));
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
        "UPDATE agents SET name = ?1, runtime_id = ?2, archived = ?3, updated_at = ?4, description = ?5, pm_schedulable = ?6
         WHERE id = ?7 AND workspace_id = ?8",
        params![
            name,
            runtime_id,
            if archived { 1 } else { 0 },
            now,
            description,
            if pm_schedulable { 1 } else { 0 },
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
        pm_schedulable,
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
        );
        CREATE TABLE IF NOT EXISTS workspace_squad_skills (
            workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
            skill_id TEXT NOT NULL REFERENCES skills(id) ON DELETE CASCADE,
            PRIMARY KEY (workspace_id, skill_id)
        );
        CREATE TABLE IF NOT EXISTS workspace_squad_mcp_servers (
            workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
            server_id TEXT NOT NULL REFERENCES mcp_servers(id) ON DELETE CASCADE,
            PRIMARY KEY (workspace_id, server_id)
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
    let (skill_ids, mcp_ids) = validate_mount_targets(conn, workspace_id, skill_ids, mcp_ids)?;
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

pub fn squad_layer_mounts(conn: &Connection, workspace_id: &str) -> Result<AgentMounts, Fail> {
    load_squad_layer_mounts(conn, workspace_id)
}

pub fn replace_squad_layer_mounts(
    conn: &Connection,
    workspace_id: &str,
    skill_ids: &[String],
    mcp_ids: &[String],
) -> Result<AgentMounts, Fail> {
    let (skill_ids, mcp_ids) = validate_mount_targets(conn, workspace_id, skill_ids, mcp_ids)?;
    let tx = conn.unchecked_transaction().map_err(sql_err)?;
    tx.execute(
        "DELETE FROM workspace_squad_skills WHERE workspace_id = ?1",
        params![workspace_id],
    )
    .map_err(sql_err)?;
    tx.execute(
        "DELETE FROM workspace_squad_mcp_servers WHERE workspace_id = ?1",
        params![workspace_id],
    )
    .map_err(sql_err)?;
    for id in &skill_ids {
        tx.execute(
            "INSERT INTO workspace_squad_skills (workspace_id, skill_id) VALUES (?1, ?2)",
            params![workspace_id, id],
        )
        .map_err(sql_err)?;
    }
    for id in &mcp_ids {
        tx.execute(
            "INSERT INTO workspace_squad_mcp_servers (workspace_id, server_id) VALUES (?1, ?2)",
            params![workspace_id, id],
        )
        .map_err(sql_err)?;
    }
    let saved = load_squad_layer_mounts(&tx, workspace_id)?;
    tx.commit().map_err(sql_err)?;
    Ok(saved)
}

pub fn merged_squad_mounts(
    conn: &Connection,
    workspace_id: &str,
    agent_id: &str,
) -> Result<AgentMounts, Fail> {
    let personal = mounts(conn, workspace_id, agent_id)?;
    let shared = squad_layer_mounts(conn, workspace_id)?;
    Ok(AgentMounts {
        skills: merge_mounts(personal.skills, shared.skills),
        mcp_servers: merge_mounts(personal.mcp_servers, shared.mcp_servers),
    })
}

fn merge_mounts(personal: Vec<ClaimedMount>, shared: Vec<ClaimedMount>) -> Vec<ClaimedMount> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for item in personal.into_iter().chain(shared) {
        if seen.insert(item.id.clone()) {
            out.push(item);
        }
    }
    out.sort_by(|left, right| {
        left.name
            .to_lowercase()
            .cmp(&right.name.to_lowercase())
            .then(left.id.cmp(&right.id))
    });
    out
}

fn validate_mount_targets(
    conn: &Connection,
    workspace_id: &str,
    skill_ids: &[String],
    mcp_ids: &[String],
) -> Result<(Vec<String>, Vec<String>), Fail> {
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
    Ok((skill_ids, mcp_ids))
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

fn load_squad_layer_mounts(conn: &Connection, workspace_id: &str) -> Result<AgentMounts, Fail> {
    Ok(AgentMounts {
        skills: mount_rows(
            conn,
            "SELECT s.id, s.name FROM workspace_squad_skills m
             JOIN skills s ON s.id = m.skill_id
             WHERE m.workspace_id = ?1
             ORDER BY s.name COLLATE NOCASE, s.id",
            workspace_id,
        )?,
        mcp_servers: mount_rows(
            conn,
            "SELECT s.id, s.name FROM workspace_squad_mcp_servers m
             JOIN mcp_servers s ON s.id = m.server_id
             WHERE m.workspace_id = ?1
             ORDER BY s.name COLLATE NOCASE, s.id",
            workspace_id,
        )?,
    })
}

fn mount_rows(conn: &Connection, sql: &str, key: &str) -> Result<Vec<ClaimedMount>, Fail> {
    let mut stmt = conn.prepare(sql).map_err(sql_err)?;
    let rows = stmt
        .query_map(params![key], |row| {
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
    let claim = running_claim(conn, auth, run_id)?;
    if !skill_allowed(conn, auth, &claim, skill_id)? {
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
    let claim = running_claim(conn, auth, run_id)?;
    if !mcp_allowed(conn, auth, &claim, server_id)? {
        return Err(Fail::not_found("这场认领里没有这个 MCP"));
    }
    crate::catalog_assets::stored_mcp_config(conn, server_id)
}

struct RunningClaim {
    agent_id: String,
    squad: bool,
}

fn running_claim(conn: &Connection, auth: &DaemonAuth, run_id: &str) -> Result<RunningClaim, Fail> {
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
        return Ok(RunningClaim {
            agent_id,
            squad: false,
        });
    }
    let from_chat: Option<String> = conn
        .query_row(
            "SELECT agent_id FROM chat_runs
             WHERE id = ?1 AND daemon_token_id = ?2 AND status = 'running' AND finished_at IS NULL",
            params![run_id, auth.token_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    if let Some(agent_id) = from_chat {
        return Ok(RunningClaim {
            agent_id,
            squad: false,
        });
    }
    let from_squad: Option<String> = conn
        .query_row(
            "SELECT turn.agent_id
             FROM squad_turns turn
             JOIN squad_runs r ON r.id = turn.run_id
             JOIN squads s ON s.id = r.squad_id
             WHERE turn.id = ?1 AND turn.daemon_token_id = ?2 AND s.workspace_id = ?3
               AND turn.status = 'running' AND turn.finished_at IS NULL",
            params![run_id, auth.token_id, auth.workspace_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    if let Some(agent_id) = from_squad {
        return Ok(RunningClaim {
            agent_id,
            squad: true,
        });
    }
    let from_ask: Option<String> = conn
        .query_row(
            "SELECT ask.agent_id
             FROM squad_asks ask
             JOIN squads s ON s.id = ask.squad_id
             WHERE ask.id = ?1 AND ask.daemon_token_id = ?2 AND s.workspace_id = ?3
               AND ask.status = 'running' AND ask.finished_at IS NULL",
            params![run_id, auth.token_id, auth.workspace_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    from_ask
        .map(|agent_id| RunningClaim {
            agent_id,
            squad: true,
        })
        .ok_or_else(|| Fail::not_found("这场认领不存在"))
}

fn skill_allowed(
    conn: &Connection,
    auth: &DaemonAuth,
    claim: &RunningClaim,
    skill_id: &str,
) -> Result<bool, Fail> {
    let personal: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_skills WHERE agent_id = ?1 AND skill_id = ?2)",
            params![claim.agent_id, skill_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    if personal {
        return Ok(true);
    }
    if !claim.squad {
        return Ok(false);
    }
    conn.query_row(
        "SELECT EXISTS(
            SELECT 1 FROM workspace_squad_skills
            WHERE workspace_id = ?1 AND skill_id = ?2
         )",
        params![auth.workspace_id, skill_id],
        |row| row.get(0),
    )
    .map_err(sql_err)
}

fn mcp_allowed(
    conn: &Connection,
    auth: &DaemonAuth,
    claim: &RunningClaim,
    server_id: &str,
) -> Result<bool, Fail> {
    let personal: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_mcp_servers WHERE agent_id = ?1 AND server_id = ?2)",
            params![claim.agent_id, server_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    if personal {
        return Ok(true);
    }
    if !claim.squad {
        return Ok(false);
    }
    conn.query_row(
        "SELECT EXISTS(
            SELECT 1 FROM workspace_squad_mcp_servers
            WHERE workspace_id = ?1 AND server_id = ?2
         )",
        params![auth.workspace_id, server_id],
        |row| row.get(0),
    )
    .map_err(sql_err)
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
    if crate::squad::remember_running(
        conn,
        workspace_id,
        agent_id,
        session_id.as_deref(),
        connection_count,
    )? {
        return Ok(());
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
    if crate::drafts::remember_running(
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
    Ok(())
}

pub fn agent_is_busy(conn: &Connection, agent_id: &str) -> Result<bool, Fail> {
    let connections: i64 = conn
        .query_row(
            "SELECT acp_connection_count FROM agents WHERE id = ?1",
            params![agent_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?
        .unwrap_or(0);
    if connections > 0 {
        return Ok(true);
    }
    let running: bool = conn
        .query_row(
            "SELECT EXISTS(
                SELECT 1 FROM chat_runs
                WHERE agent_id = ?1 AND status = 'running' AND finished_at IS NULL
                UNION ALL
                SELECT 1 FROM squad_turns
                WHERE agent_id = ?1 AND status = 'running' AND finished_at IS NULL
                UNION ALL
                SELECT 1 FROM squad_asks
                WHERE agent_id = ?1 AND status = 'running' AND finished_at IS NULL
                UNION ALL
                SELECT 1 FROM task_runs
                WHERE agent_id = ?1 AND status = 'running' AND finished_at IS NULL
             )",
            params![agent_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    Ok(running)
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

const INTERRUPTED: &str = "本机进程重启，这次运行中断";

/// 守护进程刚起来时，上一进程领走却没结束的运行已经停了。收回这些运行，路数归零，排队的下一句继续等着执行。
pub fn recover_interrupted(conn: &Connection, auth: &DaemonAuth, daemon_id: &str) -> Result<i64, Fail> {
    let daemon_id = trim_required(daemon_id, "机器标识", 80)?;
    let mut interrupted = 0;
    for (run_id, session_id) in running_chat_runs(conn, &auth.token_id)? {
        if session_id == crate::chat::SESSION_ID {
            crate::chat::finish_if_chat(conn, auth, crate::chat::SESSION_ID, &run_id, false, INTERRUPTED)?;
        } else if let Some(project_id) = session_id.strip_prefix("project-").filter(|id| !id.is_empty()) {
            if !crate::project_chat::finish_if_project(conn, auth, project_id, &run_id, false, INTERRUPTED)? {
                close_orphan_chat_run(conn, &run_id)?;
            }
        } else if !crate::drafts::finish_if_draft(conn, auth, &session_id, &run_id, false, INTERRUPTED)? {
            close_orphan_chat_run(conn, &run_id)?;
        }
        interrupted += 1;
    }
    for (turn_id, squad_run_id, task_id, role) in running_squad_turns(conn, auth)? {
        let finish_task = if role == "pm" {
            format!("pm-{squad_run_id}")
        } else {
            task_id.unwrap_or_default()
        };
        crate::squad::finish_if_squad(conn, auth, &finish_task, &turn_id, false, INTERRUPTED, &[])?;
        interrupted += 1;
    }
    for (ask_id, _) in running_squad_asks(conn, auth)? {
        let finish_task = format!("ask-{ask_id}");
        crate::squad::finish_if_squad(conn, auth, &finish_task, &ask_id, false, INTERRUPTED, &[])?;
        interrupted += 1;
    }
    for (run_id, task_id) in running_task_runs(conn, &auth.token_id)? {
        finish(conn, auth, &task_id, &run_id, false, INTERRUPTED)?;
        interrupted += 1;
    }
    let now = now_iso();
    conn.execute(
        "UPDATE agents SET acp_connection_count = 0, updated_at = ?1
         WHERE workspace_id = ?2 AND acp_connection_count != 0
           AND runtime_id IN (
             SELECT id FROM runtimes WHERE workspace_id = ?2 AND daemon_id = ?3
           )",
        params![now, auth.workspace_id, daemon_id],
    )
    .map_err(sql_err)?;
    reopen_orphan_chats(conn, auth, &daemon_id, &now)?;
    Ok(interrupted)
}

fn running_chat_runs(conn: &Connection, token_id: &str) -> Result<Vec<(String, String)>, Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT id, session_id FROM chat_runs
             WHERE daemon_token_id = ?1 AND status = 'running' AND finished_at IS NULL",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![token_id], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    Ok(rows)
}

fn running_squad_turns(
    conn: &Connection,
    auth: &DaemonAuth,
) -> Result<Vec<(String, String, Option<String>, String)>, Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT turn.id, turn.run_id, turn.task_id, turn.role
             FROM squad_turns turn
             JOIN squad_runs r ON r.id = turn.run_id
             JOIN squads s ON s.id = r.squad_id
             WHERE turn.daemon_token_id = ?1 AND s.workspace_id = ?2
               AND turn.status = 'running' AND turn.finished_at IS NULL",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![auth.token_id, auth.workspace_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    Ok(rows)
}

fn running_squad_asks(conn: &Connection, auth: &DaemonAuth) -> Result<Vec<(String, String)>, Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT ask.id, ask.agent_id
             FROM squad_asks ask
             JOIN squads s ON s.id = ask.squad_id
             WHERE ask.daemon_token_id = ?1 AND s.workspace_id = ?2
               AND ask.status = 'running' AND ask.finished_at IS NULL",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![auth.token_id, auth.workspace_id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    Ok(rows)
}

fn running_task_runs(conn: &Connection, token_id: &str) -> Result<Vec<(String, String)>, Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT id, task_id FROM task_runs
             WHERE daemon_token_id = ?1 AND status = 'running' AND finished_at IS NULL",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![token_id], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    Ok(rows)
}

fn close_orphan_chat_run(conn: &Connection, run_id: &str) -> Result<(), Fail> {
    conn.execute(
        "UPDATE chat_runs SET status = 'failed', error = ?1, finished_at = ?2
         WHERE id = ?3 AND status = 'running' AND finished_at IS NULL",
        params![INTERRUPTED, now_iso(), run_id],
    )
    .map_err(sql_err)?;
    Ok(())
}

fn reopen_orphan_chats(
    conn: &Connection,
    auth: &DaemonAuth,
    daemon_id: &str,
    now: &str,
) -> Result<(), Fail> {
    let chat_running: bool = conn
        .query_row(
            "SELECT EXISTS(
                SELECT 1 FROM chat_runs
                WHERE session_id = ?1 AND status = 'running' AND finished_at IS NULL
             )",
            params![crate::chat::SESSION_ID],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    if !chat_running {
        let phase: Option<String> = conn
            .query_row(
                "SELECT phase FROM chat_sessions WHERE id = ?1",
                params![crate::chat::SESSION_ID],
                |row| row.get(0),
            )
            .optional()
            .map_err(sql_err)?;
        if phase.as_deref() == Some("running") {
            let pending: Option<String> = conn
                .query_row(
                    "SELECT pending_turns FROM chat_sessions WHERE id = ?1",
                    params![crate::chat::SESSION_ID],
                    |row| row.get(0),
                )
                .map_err(sql_err)?;
            let (next, rest) = crate::chat_queue::pop(pending.as_deref());
            if let Some(turn) = next {
                conn.execute(
                    "UPDATE chat_sessions
                     SET phase = 'waiting', follow_up = ?1, focus_skill_id = ?2, follow_up_message_id = ?3,
                         pending_turns = ?4, updated_at = ?5
                     WHERE id = ?6",
                    params![
                        turn.text,
                        turn.skill_id,
                        turn.message_id,
                        rest,
                        now,
                        crate::chat::SESSION_ID
                    ],
                )
                .map_err(sql_err)?;
            } else {
                conn.execute(
                    "UPDATE chat_sessions
                     SET phase = 'idle', follow_up = NULL, focus_skill_id = NULL, follow_up_message_id = NULL,
                         pending_turns = NULL, updated_at = ?1
                     WHERE id = ?2",
                    params![now, crate::chat::SESSION_ID],
                )
                .map_err(sql_err)?;
            }
        }
    }

    let mut projects = conn
        .prepare(
            "SELECT p.id, p.chat_pending_turns
             FROM projects p
             JOIN agents a ON a.id = p.agent_id
             JOIN runtimes r ON r.id = a.runtime_id
             WHERE p.workspace_id = ?1 AND p.chat_phase = 'running' AND p.archived = 0
               AND r.daemon_id = ?2
               AND NOT EXISTS (
                 SELECT 1 FROM chat_runs cr
                 WHERE cr.session_id = 'project-' || p.id AND cr.status = 'running' AND cr.finished_at IS NULL
               )",
        )
        .map_err(sql_err)?;
    let project_rows = projects
        .query_map(params![auth.workspace_id, daemon_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
        })
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    drop(projects);
    for (project_id, pending) in project_rows {
        let (next, rest) = crate::chat_queue::pop(pending.as_deref());
        if let Some(turn) = next {
            conn.execute(
                "UPDATE projects
                 SET chat_phase = 'waiting', chat_follow_up = ?1, chat_follow_up_message_id = ?2, chat_pending_turns = ?3, updated_at = ?4
                 WHERE id = ?5",
                params![turn.text, turn.message_id, rest, now, project_id],
            )
            .map_err(sql_err)?;
        } else {
            conn.execute(
                "UPDATE projects
                 SET chat_phase = 'idle', chat_follow_up = NULL, chat_follow_up_message_id = NULL, chat_pending_turns = NULL, updated_at = ?1
                 WHERE id = ?2",
                params![now, project_id],
            )
            .map_err(sql_err)?;
        }
    }

    let mut drafts = conn
        .prepare(
            "SELECT d.id, d.pending_turns
             FROM work_item_drafts d
             WHERE d.workspace_id = ?1 AND d.phase = 'running'
               AND NOT EXISTS (
                 SELECT 1 FROM chat_runs cr
                 WHERE cr.session_id = d.id AND cr.status = 'running' AND cr.finished_at IS NULL
               )",
        )
        .map_err(sql_err)?;
    let draft_rows = drafts
        .query_map(params![auth.workspace_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
        })
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    drop(drafts);
    for (draft_id, pending) in draft_rows {
        let (next, rest) = crate::chat_queue::pop(pending.as_deref());
        if let Some(turn) = next {
            conn.execute(
                "UPDATE work_item_drafts
                 SET phase = 'waiting', follow_up = ?1, follow_up_message_id = ?2, pending_turns = ?3, updated_at = ?4
                 WHERE id = ?5",
                params![turn.text, turn.message_id, rest, now, draft_id],
            )
            .map_err(sql_err)?;
        } else {
            conn.execute(
                "UPDATE work_item_drafts
                 SET phase = 'idle', follow_up = NULL, follow_up_message_id = NULL, pending_turns = NULL, updated_at = ?1
                 WHERE id = ?2",
                params![now, draft_id],
            )
            .map_err(sql_err)?;
        }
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

#[allow(dead_code)]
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
    tx.commit().map_err(sql_err)?;
    Ok(None)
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
            assert!(task.agent_id.is_none());
            ids.push(task.id);
        }
        assert!(claim(conn, &auth_a, "machine-1").unwrap().is_none());
        let _ = (ids, auth_b);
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
        assert!(task.agent_id.is_none());
        note_agent_follow_up(conn, &task.id, "把标题改短").unwrap();
        assert!(claim(conn, &auth, "machine-1").unwrap().is_none());
        let column: String = conn
            .query_row(
                "SELECT c.key FROM tasks t JOIN board_columns c ON c.id = t.column_id WHERE t.id = ?1",
                params![task.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(column, "todo");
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
        assert!(task.agent_id.is_none());
        assert!(claim(conn, &auth, "machine-1").unwrap().is_none());
        let column_key: String = conn
            .query_row(
                "SELECT c.key FROM tasks t JOIN board_columns c ON c.id = t.column_id WHERE t.id = ?1",
                params![task.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(column_key, "todo");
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

        patch_agent(conn, &db.workspace_id, &agent.id, None, None, Some(true), None, None).unwrap();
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
        assert!(claim(conn, &auth, "machine-1").unwrap().is_none());
        let mounted = mounts(conn, &db.workspace_id, &agent.id).unwrap();
        assert_eq!(mounted.skills[0].id, skill.id);
        assert_eq!(mounted.mcp_servers[0].name, "工作台");

        crate::catalog::delete(conn, crate::catalog::Catalog::Skills, &db.workspace_id, &skill.id).unwrap();
        let left = mounts(conn, &db.workspace_id, &agent.id).unwrap();
        assert!(left.skills.is_empty());
        assert_eq!(left.mcp_servers.len(), 1);
    }

    #[test]
    fn pm_schedulable_defaults_on_and_can_be_turned_off() {
        let db = temp_db();
        let conn = &db.conn;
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
        assert!(agent.pm_schedulable);
        let updated = patch_agent(
            conn,
            &db.workspace_id,
            &agent.id,
            None,
            None,
            None,
            None,
            Some(false),
        )
        .unwrap();
        assert!(!updated.pm_schedulable);
        let listed = list_agents(conn, &db.workspace_id)
            .unwrap()
            .into_iter()
            .find(|row| row.id == agent.id)
            .unwrap();
        assert!(!listed.pm_schedulable);
    }

    fn ready_skill(conn: &Connection, workspace_id: &str, name: &str, body: &str) -> String {
        let entry_body: crate::catalog::EntryBody =
            serde_json::from_str(&format!(r#"{{"name":"{name}"}}"#)).unwrap();
        let skill = crate::catalog::create(conn, crate::catalog::Catalog::Skills, workspace_id, &entry_body).unwrap();
        conn.execute(
            "INSERT INTO skill_files (skill_id, path, content) VALUES (?1, 'SKILL.md', ?2)",
            params![skill.id, body],
        )
        .unwrap();
        skill.id
    }

    fn ready_mcp(conn: &Connection, workspace_id: &str, name: &str) -> String {
        let entry_body: crate::catalog::EntryBody =
            serde_json::from_str(&format!(r#"{{"name":"{name}"}}"#)).unwrap();
        let server =
            crate::catalog::create(conn, crate::catalog::Catalog::McpServers, workspace_id, &entry_body).unwrap();
        conn.execute(
            "INSERT INTO mcp_server_configurations (server_id, transport, body) VALUES (?1, 'stdio', ?2)",
            params![
                server.id,
                r#"{"type":"stdio","command":"/bin/goosefs-agent","args":["api-mcp"]}"#
            ],
        )
        .unwrap();
        server.id
    }

    #[test]
    fn required_agents_cannot_be_archived_or_change_pm_schedulable() {
        let db = temp_db();
        let conn = &db.conn;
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
        let draft = list_agents(conn, &db.workspace_id)
            .unwrap()
            .into_iter()
            .find(|agent| agent.name == crate::drafts::DRAFT_AGENT_NAME)
            .unwrap();
        assert!(!draft.pm_schedulable);
        match patch_agent(conn, &db.workspace_id, &draft.id, None, None, Some(true), None, None) {
            Err(err) => assert_eq!(err.message, "工作项草稿不能删除"),
            Ok(_) => panic!("工作项草稿删除应被拒绝"),
        }
        match patch_agent(conn, &db.workspace_id, &draft.id, None, None, None, None, Some(true)) {
            Err(err) => assert_eq!(err.message, "工作项草稿不能改允许 PM 调度"),
            Ok(_) => panic!("工作项草稿不能改允许 PM 调度"),
        }

        let chat = create_agent(conn, &db.workspace_id, crate::chat::AGENT_NAME, &runtime_id, "调度").unwrap();
        assert!(!chat.pm_schedulable);
        match patch_agent(conn, &db.workspace_id, &chat.id, None, None, Some(true), None, None) {
            Err(err) => assert_eq!(err.message, "聊天框不能删除"),
            Ok(_) => panic!("聊天框删除应被拒绝"),
        }
        match patch_agent(conn, &db.workspace_id, &chat.id, None, None, None, None, Some(true)) {
            Err(err) => assert_eq!(err.message, "聊天框不能改允许 PM 调度"),
            Ok(_) => panic!("聊天框不能改允许 PM 调度"),
        }
        match patch_agent(
            conn,
            &db.workspace_id,
            &chat.id,
            Some("聊天框改名"),
            None,
            None,
            None,
            None,
        ) {
            Err(err) => assert_eq!(err.message, "聊天框的名字不能改"),
            Ok(_) => panic!("聊天框不能改名"),
        }
        let kept = patch_agent(conn, &db.workspace_id, &chat.id, None, None, None, Some("继续调度"), None).unwrap();
        assert!(!kept.archived);
        assert!(!kept.pm_schedulable);
        assert_eq!(kept.description, "继续调度");
    }

    #[test]
    fn squad_layer_mounts_save_and_load() {
        let db = temp_db();
        let conn = &db.conn;
        let skill_id = ready_skill(conn, &db.workspace_id, "小队技能", "SECRET-SQUAD-SKILL");
        let server_id = ready_mcp(conn, &db.workspace_id, "小队 MCP");
        let bare_skill: crate::catalog::EntryBody = serde_json::from_str(r#"{"name":"空技能"}"#).unwrap();
        let bare = crate::catalog::create(conn, crate::catalog::Catalog::Skills, &db.workspace_id, &bare_skill).unwrap();
        let err = replace_squad_layer_mounts(conn, &db.workspace_id, &[bare.id], &[]).unwrap_err();
        assert!(err.message.contains("SKILL.md"));
        let saved = replace_squad_layer_mounts(
            conn,
            &db.workspace_id,
            &[skill_id.clone()],
            &[server_id.clone()],
        )
        .unwrap();
        assert_eq!(saved.skills[0].id, skill_id);
        assert_eq!(saved.skills[0].name, "小队技能");
        assert_eq!(saved.mcp_servers[0].id, server_id);
        let loaded = squad_layer_mounts(conn, &db.workspace_id).unwrap();
        assert_eq!(loaded.skills[0].name, "小队技能");
        assert_eq!(loaded.mcp_servers[0].name, "小队 MCP");
        crate::catalog::delete(conn, crate::catalog::Catalog::Skills, &db.workspace_id, &skill_id).unwrap();
        let left = squad_layer_mounts(conn, &db.workspace_id).unwrap();
        assert!(left.skills.is_empty());
        assert_eq!(left.mcp_servers.len(), 1);
    }
}
