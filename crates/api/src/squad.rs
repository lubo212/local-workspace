//! 小队：名册、一次拉起、PM 派发和验收。
//!
//! 看板工作项可以通过执行入口开出独立小队。守护进程仍走现有 claim / finish，这里只认 `kind = squad`。

use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::agents::{self, ClaimedTask, DaemonAuth};
use crate::auth::new_id;
use crate::chat::IncomingFile;
use crate::error::Fail;
use crate::time::now_iso;

const RESERVED_MESSAGE: &str = "聊天框和工作项草稿不能加入小队";

pub const PM_AGENT_NAME: &str = "PM";
pub const PM_AGENT_DESCRIPTION: &str =
    "小队的 PM。只调度和验收，不执行任务正文。派出时写明背景和安排。成员交回后验收，通过才算完成。";

/// 工作区里固定有一个 PM。不能改名，也不能删除。运行时先空着，界面显示待指定，之后可以选定。
pub fn ensure_pm_agent(conn: &Connection) -> Result<(), Fail> {
    let workspace_id = agents::shared_workspace(conn)?;
    let existing: Option<String> = conn
        .query_row(
            "SELECT id FROM agents WHERE workspace_id = ?1 AND name = ?2 ORDER BY created_at ASC LIMIT 1",
            params![workspace_id, PM_AGENT_NAME],
            |row| row.get(0),
        )
        .optional()
        .map_err(|err| Fail::internal(err.to_string()))?;
    let now = now_iso();
    if let Some(id) = existing {
        conn.execute(
            "UPDATE agents SET archived = 0, updated_at = ?1 WHERE id = ?2 AND archived != 0",
            params![now, id],
        )
        .map_err(|err| Fail::internal(err.to_string()))?;
        return Ok(());
    }
    conn.execute(
        "INSERT INTO agents (
            id, workspace_id, name, runtime_id, created_at, updated_at, archived, description
         ) VALUES (?1, ?2, ?3, '', ?4, ?4, 0, ?5)",
        params![new_id(), workspace_id, PM_AGENT_NAME, now, PM_AGENT_DESCRIPTION],
    )
    .map_err(|err| Fail::internal(err.to_string()))?;
    Ok(())
}

#[derive(Clone)]
pub struct MemberInput {
    pub agent_id: String,
    pub role: String,
}

#[derive(Clone)]
pub struct TaskInput {
    pub title: String,
    pub description: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ShareFile {
    pub path: String,
    pub body: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SquadMemberDto {
    pub agent_id: String,
    pub name: String,
    pub role: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SquadRunBrief {
    pub id: String,
    pub status: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SquadDto {
    pub id: String,
    pub name: String,
    pub description: String,
    pub pm_agent_id: String,
    pub pm_name: String,
    pub archived: bool,
    pub members: Vec<SquadMemberDto>,
    pub open_run: Option<SquadRunBrief>,
    pub share_files: Vec<ShareFile>,
    pub daemon_id: String,
    pub daemon_name: String,
    pub machine_status: String,
    pub machine_error: String,
    pub main_project_id: Option<String>,
    pub main_project_name: Option<String>,
    pub paused: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecuteTaskResult {
    pub squad_id: String,
    pub created: bool,
}

pub struct SquadPatch {
    pub name: Option<String>,
    pub description: Option<String>,
    pub pm_agent_id: Option<String>,
    pub archived: Option<bool>,
    pub daemon_id: Option<String>,
    pub main_project_id: Option<Option<String>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SquadTaskDto {
    pub id: String,
    pub title: String,
    pub description: String,
    pub status: String,
    pub assignee_agent_id: Option<String>,
    pub assignee_name: Option<String>,
    pub arrangement: String,
    pub background: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SquadMessageDto {
    pub id: String,
    pub task_id: Option<String>,
    pub author_agent_id: Option<String>,
    pub author_name: Option<String>,
    pub body: String,
    pub created_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SquadRunDto {
    pub id: String,
    pub squad_id: String,
    pub status: String,
    pub tasks: Vec<SquadTaskDto>,
    pub messages: Vec<SquadMessageDto>,
    pub created_at: String,
    pub updated_at: String,
}

struct AgentRow {
    id: String,
    name: String,
    description: String,
    archived: bool,
    pm_schedulable: bool,
}

fn sql_err(err: rusqlite::Error) -> Fail {
    Fail::internal(err.to_string())
}

fn required_text(value: &str, empty_message: &str, max: usize, too_long: &str) -> Result<String, Fail> {
    let value = value.trim();
    if value.is_empty() {
        return Err(Fail::bad(empty_message));
    }
    if value.chars().count() > max {
        return Err(Fail::bad(too_long));
    }
    Ok(value.to_string())
}

fn optional_text(value: &str, max: usize, too_long: &str) -> Result<String, Fail> {
    let value = value.trim();
    if value.chars().count() > max {
        return Err(Fail::bad(too_long));
    }
    Ok(value.to_string())
}

fn reserved_name(name: &str) -> bool {
    name == crate::chat::AGENT_NAME || name == crate::drafts::DRAFT_AGENT_NAME
}

fn load_agent(conn: &Connection, workspace_id: &str, agent_id: &str) -> Result<AgentRow, Fail> {
    let row = conn
        .query_row(
            "SELECT id, name, description, archived, pm_schedulable FROM agents WHERE id = ?1 AND workspace_id = ?2",
            params![agent_id, workspace_id],
            |row| {
                Ok(AgentRow {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    description: row.get(2)?,
                    archived: row.get::<_, i64>(3)? != 0,
                    pm_schedulable: row.get::<_, i64>(4)? != 0,
                })
            },
        )
        .optional()
        .map_err(sql_err)?;
    row.ok_or_else(|| Fail::not_found("智能体不存在"))
}

fn usable_agent(conn: &Connection, workspace_id: &str, agent_id: &str) -> Result<AgentRow, Fail> {
    let agent_id = agent_id.trim();
    if agent_id.is_empty() {
        return Err(Fail::bad("请选择 PM"));
    }
    let agent = load_agent(conn, workspace_id, agent_id)?;
    if agent.archived {
        return Err(Fail::bad("已归档的智能体不能加入小队"));
    }
    if reserved_name(&agent.name) {
        return Err(Fail::bad(RESERVED_MESSAGE));
    }
    Ok(agent)
}

fn require_schedulable(agent: &AgentRow) -> Result<(), Fail> {
    if agent.pm_schedulable {
        Ok(())
    } else {
        Err(Fail::bad(format!("「{}」不允许 PM 调度", agent.name)))
    }
}

fn squad_exists(conn: &Connection, workspace_id: &str, squad_id: &str) -> Result<(), Fail> {
    let found: Option<String> = conn
        .query_row(
            "SELECT id FROM squads WHERE id = ?1 AND workspace_id = ?2",
            params![squad_id, workspace_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    found.map(|_| ()).ok_or_else(|| Fail::not_found("小队不存在"))
}

fn open_run(conn: &Connection, squad_id: &str) -> Result<Option<SquadRunBrief>, Fail> {
    conn.query_row(
        "SELECT id, status FROM squad_runs
         WHERE squad_id = ?1 AND status IN ('standby', 'running')
         ORDER BY created_at DESC LIMIT 1",
        params![squad_id],
        |row| {
            Ok(SquadRunBrief {
                id: row.get(0)?,
                status: row.get(1)?,
            })
        },
    )
    .optional()
    .map_err(sql_err)
}

fn members_of(conn: &Connection, squad_id: &str) -> Result<Vec<SquadMemberDto>, Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT m.agent_id, a.name, m.role
             FROM squad_members m
             JOIN agents a ON a.id = m.agent_id
             WHERE m.squad_id = ?1
             ORDER BY m.created_at, a.name",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![squad_id], |row| {
            Ok(SquadMemberDto {
                agent_id: row.get(0)?,
                name: row.get(1)?,
                role: row.get(2)?,
            })
        })
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    Ok(rows)
}

fn squad_dto(conn: &Connection, workspace_id: &str, squad_id: &str) -> Result<SquadDto, Fail> {
    ensure_squad_machine(conn, squad_id)?;
    let row = conn
        .query_row(
            "SELECT s.id, s.name, s.description, s.pm_agent_id, a.name, s.archived, s.created_at, s.updated_at,
                    s.daemon_id, s.main_project_id, s.paused
             FROM squads s
             JOIN agents a ON a.id = s.pm_agent_id
             WHERE s.id = ?1 AND s.workspace_id = ?2",
            params![squad_id, workspace_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, i64>(5)? != 0,
                    row.get::<_, String>(6)?,
                    row.get::<_, String>(7)?,
                    row.get::<_, String>(8)?,
                    row.get::<_, Option<String>>(9)?,
                    row.get::<_, i64>(10)? != 0,
                ))
            },
        )
        .optional()
        .map_err(sql_err)?;
    let Some((
        id,
        name,
        description,
        pm_agent_id,
        pm_name,
        archived,
        created_at,
        updated_at,
        daemon_id,
        main_project_id,
        paused,
    )) = row
    else {
        return Err(Fail::not_found("小队不存在"));
    };
    let (daemon_name, machine_status, machine_error) = machine_view(conn, workspace_id, &daemon_id)?;
    let main_project_name = match main_project_id.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        Some(project_id) => crate::store::get_project(conn, workspace_id, project_id)?
            .map(|project| project.name),
        None => None,
    };
    Ok(SquadDto {
        members: members_of(conn, &id)?,
        open_run: open_run(conn, &id)?,
        share_files: share_files(conn, &id)?,
        id,
        name,
        description,
        pm_agent_id,
        pm_name,
        archived,
        daemon_id,
        daemon_name,
        machine_status,
        machine_error,
        main_project_id: main_project_id.filter(|value| !value.trim().is_empty()),
        main_project_name,
        paused,
        created_at,
        updated_at,
    })
}

fn machine_view(
    conn: &Connection,
    workspace_id: &str,
    daemon_id: &str,
) -> Result<(String, String, String), Fail> {
    let daemon_id = daemon_id.trim();
    if daemon_id.is_empty() {
        return Ok((
            String::new(),
            "unbound".to_string(),
            "还没有绑定执行机".to_string(),
        ));
    }
    let runtime = agents::list_runtimes(conn, workspace_id)?
        .into_iter()
        .find(|runtime| runtime.daemon_id == daemon_id);
    let Some(runtime) = runtime else {
        return Ok((
            daemon_id.to_string(),
            "offline".to_string(),
            "执行机不可用，队内目录和任务留在原机".to_string(),
        ));
    };
    if runtime.status != "online" {
        return Ok((
            runtime.device_name,
            "offline".to_string(),
            "执行机不可用，队内目录和任务留在原机".to_string(),
        ));
    }
    Ok((runtime.device_name, "online".to_string(), String::new()))
}

fn agent_daemon_id(conn: &Connection, agent_id: &str) -> Result<Option<String>, Fail> {
    let runtime_id: String = conn
        .query_row(
            "SELECT runtime_id FROM agents WHERE id = ?1",
            params![agent_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?
        .unwrap_or_default();
    if runtime_id.trim().is_empty() {
        return Ok(None);
    }
    conn.query_row(
        "SELECT daemon_id FROM runtimes WHERE id = ?1",
        params![runtime_id],
        |row| row.get(0),
    )
    .optional()
    .map_err(sql_err)
}

fn squad_daemon_id(conn: &Connection, squad_id: &str) -> Result<String, Fail> {
    conn.query_row(
        "SELECT daemon_id FROM squads WHERE id = ?1",
        params![squad_id],
        |row| row.get(0),
    )
    .map_err(sql_err)
}

fn ensure_squad_machine(conn: &Connection, squad_id: &str) -> Result<(), Fail> {
    let current = squad_daemon_id(conn, squad_id).unwrap_or_default();
    if !current.trim().is_empty() {
        return Ok(());
    }
    let pm_agent_id: String = conn
        .query_row(
            "SELECT pm_agent_id FROM squads WHERE id = ?1",
            params![squad_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    if let Some(daemon_id) = agent_daemon_id(conn, &pm_agent_id)? {
        conn.execute(
            "UPDATE squads SET daemon_id = ?1, updated_at = ?2 WHERE id = ?3 AND trim(daemon_id) = ''",
            params![daemon_id, now_iso(), squad_id],
        )
        .map_err(sql_err)?;
    }
    Ok(())
}

fn require_same_machine(conn: &Connection, squad_id: &str, agent_id: &str, agent_name: &str) -> Result<(), Fail> {
    ensure_squad_machine(conn, squad_id)?;
    let squad_machine = squad_daemon_id(conn, squad_id)?;
    if squad_machine.trim().is_empty() {
        return Err(Fail::bad("先给小队绑定执行机"));
    }
    let Some(agent_machine) = agent_daemon_id(conn, agent_id)? else {
        return Err(Fail::bad(format!("先给「{agent_name}」指定运行时")));
    };
    if agent_machine != squad_machine {
        return Err(Fail::bad(format!("「{agent_name}」不在本队执行机上")));
    }
    Ok(())
}

pub(crate) fn share_files_for_migrate(conn: &Connection, squad_id: &str) -> Result<Vec<ShareFile>, Fail> {
    share_files(conn, squad_id)
}

fn share_files(conn: &Connection, squad_id: &str) -> Result<Vec<ShareFile>, Fail> {
    let mut stmt = conn
        .prepare("SELECT path, body FROM squad_share_files WHERE squad_id = ?1 ORDER BY created_at, path")
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![squad_id], |row| {
            Ok(ShareFile {
                path: row.get(0)?,
                body: row.get(1)?,
            })
        })
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    Ok(rows)
}

fn squad_session(conn: &Connection, squad_id: &str, agent_id: &str) -> Result<(String, bool), Fail> {
    let existing: Option<String> = conn
        .query_row(
            "SELECT session_id FROM squad_sessions WHERE squad_id = ?1 AND agent_id = ?2",
            params![squad_id, agent_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    if let Some(session_id) = existing.filter(|value| !value.trim().is_empty()) {
        return Ok((session_id, true));
    }
    Ok((String::new(), false))
}

pub(crate) fn remember_running(
    conn: &Connection,
    workspace_id: &str,
    agent_id: &str,
    session_id: Option<&str>,
    connection_count: i64,
) -> Result<bool, Fail> {
    let squad_id: Option<String> = conn
        .query_row(
            "SELECT r.squad_id
             FROM squad_turns turn
             JOIN squad_runs r ON r.id = turn.run_id
             JOIN squads s ON s.id = r.squad_id
             WHERE turn.agent_id = ?1
               AND turn.status = 'running'
               AND turn.finished_at IS NULL
               AND s.workspace_id = ?2
             LIMIT 1",
            params![agent_id, workspace_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    let squad_id = if let Some(squad_id) = squad_id {
        squad_id
    } else {
        let ask_squad: Option<String> = conn
            .query_row(
                "SELECT ask.squad_id
                 FROM squad_asks ask
                 JOIN squads s ON s.id = ask.squad_id
                 WHERE ask.agent_id = ?1
                   AND ask.status = 'running'
                   AND ask.finished_at IS NULL
                   AND s.workspace_id = ?2
                 LIMIT 1",
                params![agent_id, workspace_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(sql_err)?;
        let Some(squad_id) = ask_squad else {
            return Ok(false);
        };
        squad_id
    };
    if let Some(session_id) = session_id.map(str::trim).filter(|value| !value.is_empty()) {
        conn.execute(
            "INSERT INTO squad_sessions (squad_id, agent_id, session_id, created_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(squad_id, agent_id) DO UPDATE SET session_id = excluded.session_id",
            params![squad_id, agent_id, session_id, now_iso()],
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

fn append_share(
    conn: &Connection,
    squad_id: &str,
    run_id: Option<&str>,
    label: &str,
    body: &str,
    author_agent_id: Option<&str>,
) -> Result<(), Fail> {
    let path = if label == "说明" {
        "说明.md".to_string()
    } else {
        let seq: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM squad_share_files WHERE squad_id = ?1 AND path LIKE '记录/%'",
                params![squad_id],
                |row| row.get(0),
            )
            .map_err(sql_err)?;
        format!("记录/{:03}-{label}.md", seq + 1)
    };
    conn.execute(
        "INSERT INTO squad_share_files (id, squad_id, run_id, path, body, author_agent_id, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![new_id(), squad_id, run_id, path, body, author_agent_id, now_iso()],
    )
    .map_err(sql_err)?;
    Ok(())
}

fn clean_share_path(path: &str) -> Result<String, Fail> {
    let path = path.trim().replace('\\', "/");
    if path.is_empty() || path.starts_with('/') || path.contains("..") {
        return Err(Fail::bad("共享文件路径无效"));
    }
    if path.split('/').any(|part| part.is_empty() || part == "." || part.starts_with('.')) {
        return Err(Fail::bad("共享文件路径无效"));
    }
    if path == "说明.md" || path == "记录" || path.starts_with("记录/") {
        return Err(Fail::bad("不能改系统记录"));
    }
    if path.chars().count() > 180 {
        return Err(Fail::bad("共享文件路径太长"));
    }
    Ok(path)
}

pub fn save_agent_files(
    conn: &Connection,
    squad_id: &str,
    run_id: &str,
    agent_id: &str,
    files: &[ShareFile],
) -> Result<(), Fail> {
    if files.len() > 32 {
        return Err(Fail::bad("一次新增的共享文件太多"));
    }
    for file in files {
        let path = clean_share_path(&file.path)?;
        if file.body.chars().count() > 200_000 {
            return Err(Fail::bad("共享文件太大"));
        }
        let exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM squad_share_files WHERE squad_id = ?1 AND path = ?2)",
                params![squad_id, path],
                |row| row.get(0),
            )
            .map_err(sql_err)?;
        if exists {
            return Err(Fail::bad("不能改已写入的共享文件"));
        }
        conn.execute(
            "INSERT INTO squad_share_files (id, squad_id, run_id, path, body, author_agent_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![new_id(), squad_id, run_id, path, file.body, agent_id, now_iso()],
        )
        .map_err(sql_err)?;
    }
    Ok(())
}

fn squad_id_of_run(conn: &Connection, run_id: &str) -> Result<String, Fail> {
    conn.query_row("SELECT squad_id FROM squad_runs WHERE id = ?1", params![run_id], |row| row.get(0))
        .map_err(sql_err)
}

fn missing_prereq(summary: &str) -> Option<String> {
    for raw in summary.lines() {
        let line = raw.trim();
        if let Some(rest) = line_value(line, "缺前置") {
            if !rest.is_empty() {
                return Some(rest.to_string());
            }
        }
    }
    None
}

fn normalize_members(
    conn: &Connection,
    workspace_id: &str,
    squad_id: Option<&str>,
    members: &[MemberInput],
) -> Result<Vec<MemberInput>, Fail> {
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for member in members {
        let agent = usable_agent(conn, workspace_id, &member.agent_id)?;
        require_schedulable(&agent)?;
        if let Some(squad_id) = squad_id {
            require_same_machine(conn, squad_id, &agent.id, &agent.name)?;
        }
        if seen.iter().any(|id: &String| id == &agent.id) {
            return Err(Fail::bad("成员重复了"));
        }
        seen.push(agent.id.clone());
        let role = optional_text(&member.role, 80, "角色不能超过 80 字")?;
        out.push(MemberInput {
            agent_id: agent.id,
            role,
        });
    }
    Ok(out)
}

pub fn list_squads(conn: &Connection, workspace_id: &str) -> Result<Vec<SquadDto>, Fail> {
    let mut stmt = conn
        .prepare("SELECT id FROM squads WHERE workspace_id = ?1 ORDER BY updated_at DESC, created_at DESC")
        .map_err(sql_err)?;
    let ids = stmt
        .query_map(params![workspace_id], |row| row.get::<_, String>(0))
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    ids.into_iter().map(|id| squad_dto(conn, workspace_id, &id)).collect()
}

pub fn get_squad(conn: &Connection, workspace_id: &str, squad_id: &str) -> Result<SquadDto, Fail> {
    squad_dto(conn, workspace_id, squad_id)
}

pub fn create_squad(
    conn: &Connection,
    workspace_id: &str,
    name: &str,
    description: &str,
    pm_agent_id: &str,
    members: &[MemberInput],
) -> Result<SquadDto, Fail> {
    let name = required_text(name, "请填写小队名称", 80, "小队名称不能超过 80 字")?;
    let description = optional_text(description, 4000, "说明不能超过 4000 字")?;
    let pm = usable_agent(conn, workspace_id, pm_agent_id)?;
    let daemon_id = agent_daemon_id(conn, &pm.id)?.unwrap_or_default();
    let members = normalize_members(conn, workspace_id, None, members)?;
    if !daemon_id.is_empty() {
        for member in &members {
            let agent = load_agent(conn, workspace_id, &member.agent_id)?;
            let Some(member_machine) = agent_daemon_id(conn, &member.agent_id)? else {
                return Err(Fail::bad(format!("先给「{}」指定运行时", agent.name)));
            };
            if member_machine != daemon_id {
                return Err(Fail::bad(format!("「{}」不在本队执行机上", agent.name)));
            }
        }
    }
    let tx = conn.unchecked_transaction().map_err(sql_err)?;
    let id = new_id();
    let now = now_iso();
    tx.execute(
        "INSERT INTO squads (id, workspace_id, name, description, pm_agent_id, archived, daemon_id, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, ?7, ?7)",
        params![id, workspace_id, name, description, pm.id, daemon_id, now],
    )
    .map_err(sql_err)?;
    for member in &members {
        tx.execute(
            "INSERT INTO squad_members (squad_id, agent_id, role, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![id, member.agent_id, member.role, now],
        )
        .map_err(sql_err)?;
    }
    let note = if description.is_empty() {
        format!("小队：{name}\n说明：（无）")
    } else {
        format!("小队：{name}\n说明：{description}")
    };
    append_share(&tx, &id, None, "说明", &note, None)?;
    tx.commit().map_err(sql_err)?;
    squad_dto(conn, workspace_id, &id)
}

pub fn patch_squad(
    conn: &Connection,
    workspace_id: &str,
    squad_id: &str,
    patch: SquadPatch,
) -> Result<SquadDto, Fail> {
    let current = squad_dto(conn, workspace_id, squad_id)?;
    let name = match patch.name.as_deref() {
        Some(value) => required_text(value, "请填写小队名称", 80, "小队名称不能超过 80 字")?,
        None => current.name.clone(),
    };
    let description = match patch.description.as_deref() {
        Some(value) => optional_text(value, 4000, "说明不能超过 4000 字")?,
        None => current.description.clone(),
    };
    let pm_agent_id = match patch.pm_agent_id.as_deref() {
        Some(value) => usable_agent(conn, workspace_id, value)?.id,
        None => current.pm_agent_id.clone(),
    };
    let archived = patch.archived.unwrap_or(current.archived);
    if archived && !current.archived && current.open_run.is_some() {
        return Err(Fail::bad("还有未结束的运行，请先停掉"));
    }
    let mut daemon_id = match patch.daemon_id.as_deref() {
        Some(value) => {
            let value = value.trim();
            if value.is_empty() {
                return Err(Fail::bad("请选择执行机"));
            }
            if current.open_run.is_some() && value != current.daemon_id {
                return Err(Fail::bad("还有未结束的运行，不能改执行机"));
            }
            value.to_string()
        }
        None => current.daemon_id.clone(),
    };
    if daemon_id.trim().is_empty() {
        if let Some(found) = agent_daemon_id(conn, &pm_agent_id)? {
            daemon_id = found;
        }
    }
    if !daemon_id.trim().is_empty() {
        let pm = load_agent(conn, workspace_id, &pm_agent_id)?;
        if let Some(pm_machine) = agent_daemon_id(conn, &pm_agent_id)? {
            if pm_machine != daemon_id {
                return Err(Fail::bad(format!("「{}」不在本队执行机上", pm.name)));
            }
        }
        for member in &current.members {
            require_same_machine_on(conn, &daemon_id, &member.agent_id, &member.name)?;
        }
    }
    let main_project_id = match patch.main_project_id {
        Some(value) => match value {
            Some(project_id) => {
                let project_id = project_id.trim().to_string();
                if project_id.is_empty() {
                    None
                } else {
                    crate::store::get_project(conn, workspace_id, &project_id)?
                        .ok_or_else(|| Fail::bad("主项目不存在"))?;
                    Some(project_id)
                }
            }
            None => None,
        },
        None => current.main_project_id.clone(),
    };
    conn.execute(
        "UPDATE squads SET name = ?1, description = ?2, pm_agent_id = ?3, archived = ?4,
                daemon_id = ?5, main_project_id = ?6, updated_at = ?7
         WHERE id = ?8 AND workspace_id = ?9",
        params![
            name,
            description,
            pm_agent_id,
            i64::from(archived),
            daemon_id,
            main_project_id,
            now_iso(),
            squad_id,
            workspace_id
        ],
    )
    .map_err(sql_err)?;
    squad_dto(conn, workspace_id, squad_id)
}

fn require_same_machine_on(
    conn: &Connection,
    squad_machine: &str,
    agent_id: &str,
    agent_name: &str,
) -> Result<(), Fail> {
    let Some(agent_machine) = agent_daemon_id(conn, agent_id)? else {
        return Err(Fail::bad(format!("先给「{agent_name}」指定运行时")));
    };
    if agent_machine != squad_machine {
        return Err(Fail::bad(format!("「{agent_name}」不在本队执行机上")));
    }
    Ok(())
}

pub fn add_member(
    conn: &Connection,
    workspace_id: &str,
    squad_id: &str,
    agent_id: &str,
    role: &str,
) -> Result<SquadDto, Fail> {
    squad_exists(conn, workspace_id, squad_id)?;
    let agent = usable_agent(conn, workspace_id, agent_id)?;
    require_schedulable(&agent)?;
    require_same_machine(conn, squad_id, &agent.id, &agent.name)?;
    let role = optional_text(role, 80, "角色不能超过 80 字")?;
    let exists: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM squad_members WHERE squad_id = ?1 AND agent_id = ?2)",
            params![squad_id, agent.id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    if exists {
        return Err(Fail::bad("已经是成员"));
    }
    conn.execute(
        "INSERT INTO squad_members (squad_id, agent_id, role, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![squad_id, agent.id, role, now_iso()],
    )
    .map_err(sql_err)?;
    squad_dto(conn, workspace_id, squad_id)
}

#[allow(dead_code)]
pub fn remove_member(conn: &Connection, workspace_id: &str, squad_id: &str, agent_id: &str) -> Result<SquadDto, Fail> {
    squad_exists(conn, workspace_id, squad_id)?;
    let changed = conn
        .execute(
            "DELETE FROM squad_members WHERE squad_id = ?1 AND agent_id = ?2",
            params![squad_id, agent_id],
        )
        .map_err(sql_err)?;
    if changed == 0 {
        return Err(Fail::not_found("这个成员不在小队里"));
    }
    squad_dto(conn, workspace_id, squad_id)
}

struct RunHead {
    id: String,
    squad_id: String,
    status: String,
}

fn run_head(conn: &Connection, workspace_id: &str, run_id: &str) -> Result<RunHead, Fail> {
    let row = conn
        .query_row(
            "SELECT r.id, r.squad_id, r.status
             FROM squad_runs r
             JOIN squads s ON s.id = r.squad_id
             WHERE r.id = ?1 AND s.workspace_id = ?2",
            params![run_id, workspace_id],
            |row| {
                Ok(RunHead {
                    id: row.get(0)?,
                    squad_id: row.get(1)?,
                    status: row.get(2)?,
                })
            },
        )
        .optional()
        .map_err(sql_err)?;
    row.ok_or_else(|| Fail::not_found("运行不存在"))
}

fn task_title(value: &str) -> Result<String, Fail> {
    required_text(value, "请填写任务标题", 200, "任务标题不能超过 200 字")
}

fn titles_clash(conn: &Connection, run_id: &str, titles: &[String]) -> Result<(), Fail> {
    let mut seen = std::collections::HashSet::new();
    for title in titles {
        if !seen.insert(title.clone()) {
            return Err(Fail::bad("同一次运行里不能有重名任务"));
        }
        let exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM squad_tasks WHERE run_id = ?1 AND title = ?2)",
                params![run_id, title],
                |row| row.get(0),
            )
            .map_err(sql_err)?;
        if exists {
            return Err(Fail::bad("同一次运行里不能有重名任务"));
        }
    }
    Ok(())
}

fn insert_task(conn: &Connection, run_id: &str, title: &str, description: &str, now: &str) -> Result<(), Fail> {
    insert_task_for_board(conn, run_id, title, description, None, now)
}

fn insert_task_for_board(
    conn: &Connection,
    run_id: &str,
    title: &str,
    description: &str,
    board_task_id: Option<&str>,
    now: &str,
) -> Result<(), Fail> {
    conn.execute(
        "INSERT INTO squad_tasks (
            id, run_id, title, description, status, assignee_agent_id, session_id, arrangement, background, board_task_id, created_at, updated_at
         ) VALUES (?1, ?2, ?3, ?4, 'queued', NULL, NULL, '', '', ?5, ?6, ?6)",
        params![new_id(), run_id, title, description, board_task_id, now],
    )
    .map_err(sql_err)?;
    Ok(())
}

fn mark_pm_needed(conn: &Connection, squad_id: &str) -> Result<(), Fail> {
    conn.execute(
        "UPDATE squads SET pm_needed = 1, updated_at = ?1 WHERE id = ?2",
        params![now_iso(), squad_id],
    )
    .map_err(sql_err)?;
    Ok(())
}

pub fn chat_session_id(squad_id: &str) -> String {
    format!("squad-{squad_id}")
}

const HUMAN_AUTHOR_ID: &str = "human";
const HUMAN_AUTHOR_NAME: &str = "我";

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SquadRoomMention {
    pub kind: String,
    pub id: String,
    pub name: String,
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SquadRoomMessageDto {
    pub id: String,
    pub author_kind: String,
    pub author_name: String,
    pub author_role: String,
    pub content: String,
    pub mentions: Vec<SquadRoomMention>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event_kind: Option<String>,
    pub created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub running: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<crate::chat::ChatAttachmentDto>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub timeline: Vec<crate::chat::ChatEventDto>,
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SquadRosterPerson {
    pub agent_id: String,
    pub name: String,
    pub role: String,
    pub status: String,
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SquadRoster {
    pub pm: SquadRosterPerson,
    pub members: Vec<SquadRosterPerson>,
}

fn mentions_json(mentions: &[SquadRoomMention]) -> String {
    serde_json::to_string(mentions).unwrap_or_else(|_| "[]".to_string())
}

fn parse_mentions_json(raw: &str) -> Vec<SquadRoomMention> {
    serde_json::from_str(raw).unwrap_or_default()
}

fn pm_mention(squad: &SquadDto) -> SquadRoomMention {
    SquadRoomMention {
        kind: "pm".to_string(),
        id: squad.pm_agent_id.clone(),
        name: squad.pm_name.clone(),
    }
}

fn human_mention() -> SquadRoomMention {
    SquadRoomMention {
        kind: "human".to_string(),
        id: HUMAN_AUTHOR_ID.to_string(),
        name: HUMAN_AUTHOR_NAME.to_string(),
    }
}

fn agent_mention(member: &SquadMemberDto) -> SquadRoomMention {
    SquadRoomMention {
        kind: "agent".to_string(),
        id: member.agent_id.clone(),
        name: member.name.clone(),
    }
}

fn mention_token_end(text: &str) -> usize {
    text.char_indices()
        .find(|(_, ch)| ch.is_whitespace() || matches!(ch, ',' | '，' | '。' | '!' | '！' | '?' | '？' | ':' | '：' | ';' | '；' | '@'))
        .map(|(idx, _)| idx)
        .unwrap_or(text.len())
}

fn parse_human_mentions(conn: &Connection, workspace_id: &str, squad: &SquadDto, content: &str) -> Result<Vec<SquadRoomMention>, Fail> {
    let members = members_of(conn, &squad.id)?;
    let mut candidates: Vec<(String, SquadRoomMention)> = vec![
        ("PM".to_string(), pm_mention(squad)),
        (squad.pm_name.clone(), pm_mention(squad)),
    ];
    for member in &members {
        candidates.push((member.name.clone(), agent_mention(member)));
    }
    candidates.sort_by(|left, right| right.0.chars().count().cmp(&left.0.chars().count()));
    let mut mentions = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut rest = content;
    while let Some(at) = rest.find('@') {
        let after = &rest[at + 1..];
        if after.is_empty() {
            break;
        }
        let mut matched = None;
        for (name, mention) in &candidates {
            if after.starts_with(name) {
                matched = Some(mention.clone());
                rest = &after[name.len()..];
                break;
            }
        }
        if let Some(mention) = matched {
            let key = format!("{}:{}", mention.kind, mention.id);
            if seen.insert(key) {
                mentions.push(mention);
            }
            continue;
        }
        let token_len = mention_token_end(after);
        let token = after[..token_len].trim();
        if token.is_empty() {
            rest = &after[after.chars().next().map(|ch| ch.len_utf8()).unwrap_or(1)..];
            continue;
        }
        let outsiders = agents_named(conn, workspace_id, token)?;
        if !outsiders.is_empty() {
            return Err(Fail::bad("只有 PM 能拉人"));
        }
        return Err(Fail::bad(format!("找不到「{token}」，只能艾特房间里的 PM 和成员")));
    }
    if mentions.is_empty() {
        mentions.push(pm_mention(squad));
    }
    Ok(mentions)
}

fn sanitize_member_mentions(mentions: Vec<SquadRoomMention>, allowed: &[SquadRoomMention]) -> Vec<SquadRoomMention> {
    mentions
        .into_iter()
        .filter(|mention| allowed.iter().any(|item| item.kind == mention.kind && item.id == mention.id))
        .collect()
}

fn parse_reply_mentions(content: &str, allowed: &[SquadRoomMention]) -> Vec<SquadRoomMention> {
    let mut candidates = allowed.to_vec();
    candidates.sort_by(|left, right| right.name.chars().count().cmp(&left.name.chars().count()));
    let mut mentions = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut rest = content;
    while let Some(at) = rest.find('@') {
        let after = &rest[at + 1..];
        let mut found = false;
        for mention in &candidates {
            let names = if mention.kind == "pm" {
                vec![mention.name.as_str(), "PM"]
            } else if mention.kind == "human" {
                vec![mention.name.as_str(), "人"]
            } else {
                vec![mention.name.as_str()]
            };
            if let Some(name) = names.into_iter().find(|name| after.starts_with(name)) {
                let key = format!("{}:{}", mention.kind, mention.id);
                if seen.insert(key) {
                    mentions.push(mention.clone());
                }
                rest = &after[name.len()..];
                found = true;
                break;
            }
        }
        if !found {
            let skip = after.chars().next().map(|ch| ch.len_utf8()).unwrap_or(1);
            rest = &after[skip.min(after.len())..];
        }
    }
    mentions
}

fn insert_room_message(
    conn: &Connection,
    squad_id: &str,
    run_id: Option<&str>,
    task_id: Option<&str>,
    author_kind: &str,
    author_agent_id: Option<&str>,
    content: &str,
    mentions: &[SquadRoomMention],
    event_kind: Option<&str>,
    now: &str,
) -> Result<String, Fail> {
    insert_room_message_with_process(
        conn,
        squad_id,
        run_id,
        task_id,
        author_kind,
        author_agent_id,
        content,
        mentions,
        event_kind,
        None,
        now,
    )
}

fn insert_room_message_with_process(
    conn: &Connection,
    squad_id: &str,
    run_id: Option<&str>,
    task_id: Option<&str>,
    author_kind: &str,
    author_agent_id: Option<&str>,
    content: &str,
    mentions: &[SquadRoomMention],
    event_kind: Option<&str>,
    process_run_id: Option<&str>,
    now: &str,
) -> Result<String, Fail> {
    let id = new_id();
    conn.execute(
        "INSERT INTO squad_room_messages (
            id, squad_id, run_id, task_id, author_kind, author_agent_id, content, mentions_json, event_kind, process_run_id, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            id,
            squad_id,
            run_id,
            task_id,
            author_kind,
            author_agent_id,
            content,
            mentions_json(mentions),
            event_kind,
            process_run_id,
            now
        ],
    )
    .map_err(sql_err)?;
    Ok(id)
}

fn insert_system_event(
    conn: &Connection,
    squad_id: &str,
    run_id: Option<&str>,
    task_id: Option<&str>,
    event_kind: &str,
    content: &str,
    now: &str,
) -> Result<(), Fail> {
    insert_room_message(
        conn,
        squad_id,
        run_id,
        task_id,
        "system",
        None,
        content,
        &[],
        Some(event_kind),
        now,
    )?;
    Ok(())
}

fn open_run_id(conn: &Connection, squad_id: &str) -> Result<Option<String>, Fail> {
    Ok(open_run(conn, squad_id)?.map(|run| run.id))
}

fn agent_busy_in_squad(conn: &Connection, agent_id: &str) -> Result<bool, Fail> {
    conn.query_row(
        "SELECT EXISTS(
            SELECT 1 FROM squad_turns WHERE agent_id = ?1 AND status = 'running' AND finished_at IS NULL
            UNION ALL
            SELECT 1 FROM squad_asks WHERE agent_id = ?1 AND status = 'running' AND finished_at IS NULL
            UNION ALL
            SELECT 1 FROM chat_runs WHERE agent_id = ?1 AND status = 'running' AND finished_at IS NULL
         )",
        params![agent_id],
        |row| row.get(0),
    )
    .map_err(sql_err)
}

fn roster_status(conn: &Connection, squad_id: &str, agent_id: &str, is_pm: bool) -> Result<String, Fail> {
    if agent_busy_in_squad(conn, agent_id)? {
        return Ok("running".to_string());
    }
    if is_pm {
        return Ok("idle".to_string());
    }
    let review: bool = conn
        .query_row(
            "SELECT EXISTS(
                SELECT 1 FROM squad_tasks t
                JOIN squad_runs r ON r.id = t.run_id
                WHERE r.squad_id = ?1 AND t.assignee_agent_id = ?2 AND t.status = 'review'
                  AND r.status IN ('standby', 'running')
             )",
            params![squad_id, agent_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    if review {
        Ok("review".to_string())
    } else {
        Ok("idle".to_string())
    }
}

fn skill_focus_line(conn: &Connection, workspace_id: &str, agent_id: &str, skill_id: Option<&str>) -> Result<Option<String>, Fail> {
    let Some(skill_id) = skill_id.map(str::trim).filter(|id| !id.is_empty()) else {
        return Ok(None);
    };
    let mounted = agents::merged_squad_mounts(conn, workspace_id, agent_id)?;
    if let Some(skill) = mounted.skills.iter().find(|skill| skill.id == skill_id) {
        Ok(Some(format!("这一句请使用技能「{}」，并按其说明执行。", skill.name)))
    } else {
        Ok(Some("点名的技能已不在这个智能体上。".to_string()))
    }
}

fn enqueue_pm_turn(
    conn: &Connection,
    squad_id: &str,
    content: &str,
    message_id: &str,
    now: &str,
) -> Result<(), Fail> {
    let phase = chat_phase(conn, squad_id)?;
    if phase == "idle" {
        conn.execute(
            "UPDATE squads SET chat_phase = 'waiting', chat_follow_up = ?1, chat_follow_up_message_id = ?2, pm_needed = 1, updated_at = ?3 WHERE id = ?4",
            params![content, message_id, now, squad_id],
        )
        .map_err(sql_err)?;
    } else {
        let pending: Option<String> = conn
            .query_row(
                "SELECT chat_pending_turns FROM squads WHERE id = ?1",
                params![squad_id],
                |row| row.get(0),
            )
            .map_err(sql_err)?;
        let queued = crate::chat_queue::push(
            pending.as_deref(),
            crate::chat_queue::PendingTurn {
                text: content.to_string(),
                skill_id: None,
                message_id: Some(message_id.to_string()),
            },
        );
        conn.execute(
            "UPDATE squads SET chat_pending_turns = ?1, pm_needed = 1, updated_at = ?2 WHERE id = ?3",
            params![queued, now, squad_id],
        )
        .map_err(sql_err)?;
    }
    Ok(())
}

fn enqueue_ask(
    conn: &Connection,
    squad: &SquadDto,
    member: &SquadMemberDto,
    message_id: &str,
    content: &str,
    skill_id: Option<&str>,
    now: &str,
) -> Result<(), Fail> {
    let mut prompt = member_ask_prompt(&squad.name, &squad.description, &member.name, content);
    if let Some(line) = skill_focus_line(conn, &agents::shared_workspace(conn)?, &member.agent_id, skill_id)? {
        prompt = format!("{line}\n\n{prompt}");
    }
    conn.execute(
        "INSERT INTO squad_asks (
            id, squad_id, agent_id, message_id, prompt, skill_id, status, daemon_token_id, created_at, finished_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'queued', NULL, ?7, NULL)",
        params![new_id(), squad.id, member.agent_id, message_id, prompt, skill_id, now],
    )
    .map_err(sql_err)?;
    Ok(())
}

fn member_ask_prompt(squad_name: &str, squad_description: &str, member_name: &str, question: &str) -> String {
    format!(
        "人在小队房间里直接问你。请回答人，最终答复里写 @人。不要找 PM 验收，不要给其他成员派活，也不要艾特其他成员。\n\n小队：{squad_name}\n小队说明：{}\n你的名字：{member_name}\n人刚才说：\n{question}",
        if squad_description.trim().is_empty() { "（无）" } else { squad_description.trim() }
    )
}

fn ensure_open_run(conn: &Connection, workspace_id: &str, squad_id: &str) -> Result<String, Fail> {
    let squad = squad_dto(conn, workspace_id, squad_id)?;
    if squad.archived {
        return Err(Fail::bad("已归档的小队不能拉起"));
    }
    if let Some(open) = open_run(conn, squad_id)? {
        if open.status == "standby" {
            conn.execute(
                "UPDATE squad_runs SET status = 'running', updated_at = ?1 WHERE id = ?2",
                params![now_iso(), open.id],
            )
            .map_err(sql_err)?;
        }
        return Ok(open.id);
    }
    let run_id = new_id();
    let now = now_iso();
    conn.execute(
        "INSERT INTO squad_runs (id, squad_id, status, created_at, updated_at) VALUES (?1, ?2, 'running', ?3, ?3)",
        params![run_id, squad_id, now],
    )
    .map_err(sql_err)?;
    append_share(conn, squad_id, Some(&run_id), "拉起", "拉起：开始和 PM 对话。", None)?;
    Ok(run_id)
}

fn unique_task_title(conn: &Connection, run_id: &str, title: &str) -> Result<String, Fail> {
    let mut candidate = title.to_string();
    let mut n = 2;
    loop {
        let clash: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM squad_tasks WHERE run_id = ?1 AND title = ?2)",
                params![run_id, candidate],
                |row| row.get(0),
            )
            .map_err(sql_err)?;
        if !clash {
            return Ok(candidate);
        }
        candidate = format!("{title}（{n}）");
        n += 1;
        if n > 50 {
            return Err(Fail::bad("同一次运行里不能有重名任务"));
        }
    }
}

fn refresh_run_status(conn: &Connection, run_id: &str) -> Result<(), Fail> {
    let status: String = conn
        .query_row("SELECT status FROM squad_runs WHERE id = ?1", params![run_id], |row| row.get(0))
        .map_err(sql_err)?;
    if status == "stopped" || status == "done" {
        return Ok(());
    }
    let total: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM squad_tasks WHERE run_id = ?1",
            params![run_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    let accepted: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM squad_tasks WHERE run_id = ?1 AND status = 'accepted'",
            params![run_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    let next = if total == 0 {
        "standby"
    } else if accepted == total {
        "done"
    } else {
        "running"
    };
    conn.execute(
        "UPDATE squad_runs SET status = ?1, updated_at = ?2 WHERE id = ?3",
        params![next, now_iso(), run_id],
    )
    .map_err(sql_err)?;
    if next == "done" {
        let squad_id = squad_id_of_run(conn, run_id)?;
        complete_bound_board_items(conn, &squad_id, &now_iso())?;
    }
    Ok(())
}

pub fn get_run(conn: &Connection, workspace_id: &str, run_id: &str) -> Result<SquadRunDto, Fail> {
    let head = run_head(conn, workspace_id, run_id)?;
    let (created_at, updated_at): (String, String) = conn
        .query_row(
            "SELECT created_at, updated_at FROM squad_runs WHERE id = ?1",
            params![head.id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(sql_err)?;
    let mut tasks = conn
        .prepare(
            "SELECT t.id, t.title, t.description, t.status, t.assignee_agent_id, a.name, t.arrangement, t.background, t.created_at, t.updated_at
             FROM squad_tasks t
             LEFT JOIN agents a ON a.id = t.assignee_agent_id
             WHERE t.run_id = ?1
             ORDER BY t.created_at, t.title",
        )
        .map_err(sql_err)?;
    let tasks = tasks
        .query_map(params![head.id], |row| {
            Ok(SquadTaskDto {
                id: row.get(0)?,
                title: row.get(1)?,
                description: row.get(2)?,
                status: row.get(3)?,
                assignee_agent_id: row.get(4)?,
                assignee_name: row.get(5)?,
                arrangement: row.get(6)?,
                background: row.get(7)?,
                created_at: row.get(8)?,
                updated_at: row.get(9)?,
            })
        })
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    let mut messages = conn
        .prepare(
            "SELECT m.id, m.task_id, m.author_agent_id, a.name, m.body, m.created_at
             FROM squad_messages m
             LEFT JOIN agents a ON a.id = m.author_agent_id
             WHERE m.run_id = ?1
             ORDER BY m.created_at, m.id",
        )
        .map_err(sql_err)?;
    let messages = messages
        .query_map(params![head.id], |row| {
            Ok(SquadMessageDto {
                id: row.get(0)?,
                task_id: row.get(1)?,
                author_agent_id: row.get(2)?,
                author_name: row.get(3)?,
                body: row.get(4)?,
                created_at: row.get(5)?,
            })
        })
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    Ok(SquadRunDto {
        id: head.id,
        squad_id: head.squad_id,
        status: head.status,
        tasks,
        messages,
        created_at,
        updated_at,
    })
}

pub fn launch(conn: &Connection, workspace_id: &str, squad_id: &str, tasks: &[TaskInput]) -> Result<SquadRunDto, Fail> {
    let squad = squad_dto(conn, workspace_id, squad_id)?;
    if squad.archived {
        return Err(Fail::bad("已归档的小队不能拉起"));
    }
    if squad.open_run.is_some() {
        return Err(Fail::bad("还有未结束的运行，不能再拉起"));
    }
    let mut prepared = Vec::new();
    for task in tasks {
        let title = task_title(&task.title)?;
        let description = optional_text(&task.description, 8000, "任务描述不能超过 8000 字")?;
        prepared.push((title, description));
    }
    let tx = conn.unchecked_transaction().map_err(sql_err)?;
    let run_id = new_id();
    let now = now_iso();
    let status = if prepared.is_empty() { "standby" } else { "running" };
    tx.execute(
        "INSERT INTO squad_runs (id, squad_id, status, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)",
        params![run_id, squad_id, status, now],
    )
    .map_err(sql_err)?;
    titles_clash(&tx, &run_id, &prepared.iter().map(|(title, _)| title.clone()).collect::<Vec<_>>())?;
    for (title, description) in &prepared {
        insert_task(&tx, &run_id, title, description, &now)?;
    }
    let note = if prepared.is_empty() {
        "拉起：待命，还没有任务。".to_string()
    } else {
        let titles = prepared.iter().map(|(title, _)| title.as_str()).collect::<Vec<_>>().join("、");
        format!("拉起：{titles}")
    };
    append_share(&tx, squad_id, Some(&run_id), "拉起", &note, None)?;
    if !prepared.is_empty() {
        tx.execute(
            "UPDATE squads SET pm_needed = 1, updated_at = ?1 WHERE id = ?2",
            params![now, squad_id],
        )
        .map_err(sql_err)?;
    }
    tx.commit().map_err(sql_err)?;
    get_run(conn, workspace_id, &run_id)
}

pub fn add_task(
    conn: &Connection,
    workspace_id: &str,
    run_id: &str,
    title: &str,
    description: &str,
) -> Result<SquadRunDto, Fail> {
    let head = run_head(conn, workspace_id, run_id)?;
    if head.status != "standby" && head.status != "running" {
        return Err(Fail::bad("这次运行已经结束，不能再加任务"));
    }
    let title = task_title(title)?;
    let description = optional_text(description, 8000, "任务描述不能超过 8000 字")?;
    let tx = conn.unchecked_transaction().map_err(sql_err)?;
    titles_clash(&tx, &head.id, &[title.clone()])?;
    let now = now_iso();
    insert_task(&tx, &head.id, &title, &description, &now)?;
    tx.execute(
        "UPDATE squad_runs SET status = 'running', updated_at = ?1 WHERE id = ?2",
        params![now, head.id],
    )
    .map_err(sql_err)?;
    append_share(
        &tx,
        &head.squad_id,
        Some(&head.id),
        "追加任务",
        &format!("追加任务：{title}\n描述：{description}"),
        None,
    )?;
    tx.execute(
        "UPDATE squads SET pm_needed = 1, updated_at = ?1 WHERE id = ?2",
        params![now, head.squad_id],
    )
    .map_err(sql_err)?;
    tx.commit().map_err(sql_err)?;
    get_run(conn, workspace_id, &head.id)
}

pub fn stop_run(conn: &Connection, workspace_id: &str, run_id: &str) -> Result<SquadRunDto, Fail> {
    let head = run_head(conn, workspace_id, run_id)?;
    if head.status != "standby" && head.status != "running" {
        return Err(Fail::bad("这次运行已经结束"));
    }
    conn.execute(
        "UPDATE squad_runs SET status = 'stopped', updated_at = ?1 WHERE id = ?2",
        params![now_iso(), head.id],
    )
    .map_err(sql_err)?;
    get_run(conn, workspace_id, &head.id)
}

struct TaskSnap {
    id: String,
    title: String,
    status: String,
    assignee_agent_id: Option<String>,
    arrangement: String,
}

fn tasks_of(conn: &Connection, run_id: &str) -> Result<Vec<TaskSnap>, Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT id, title, status, assignee_agent_id, arrangement FROM squad_tasks WHERE run_id = ?1 ORDER BY created_at",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![run_id], |row| {
            Ok(TaskSnap {
                id: row.get(0)?,
                title: row.get(1)?,
                status: row.get(2)?,
                assignee_agent_id: row.get(3)?,
                arrangement: row.get(4)?,
            })
        })
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    Ok(rows)
}

fn skill_names(conn: &Connection, workspace_id: &str, agent_id: &str) -> String {
    match agents::merged_squad_mounts(conn, workspace_id, agent_id) {
        Ok(mounted) if !mounted.skills.is_empty() => mounted
            .skills
            .iter()
            .map(|skill| skill.name.as_str())
            .collect::<Vec<_>>()
            .join("、"),
        _ => "无".to_string(),
    }
}

fn pm_prompt(conn: &Connection, workspace_id: &str, squad_id: &str, run_id: &str) -> Result<String, Fail> {
    let squad = squad_dto(conn, workspace_id, squad_id)?;
    let members = members_of(conn, squad_id)?;
    let tasks = tasks_of(conn, run_id)?;
    let mut text = String::new();
    text.push_str(&format!("你是小队「{}」的 PM。你只调度和验收，不执行任务正文。\n\n", squad.name));
    text.push_str("小队说明：\n");
    text.push_str(if squad.description.is_empty() { "（无）" } else { squad.description.as_str() });
    text.push_str("\n\n成员：\n");
    if members.is_empty() {
        text.push_str("（无）\n");
    }
    for member in &members {
        let agent = load_agent(conn, workspace_id, &member.agent_id)?;
        let role = if member.role.is_empty() {
            String::new()
        } else {
            format!("（{}）", member.role)
        };
        let duty = if agent.description.trim().is_empty() {
            "（未写）".to_string()
        } else {
            agent.description.trim().to_string()
        };
        let schedule = if agent.pm_schedulable {
            ""
        } else {
            " 不可调度"
        };
        text.push_str(&format!(
            "- {}{role} 职责：{duty} 技能：{}{schedule}\n",
            member.name,
            skill_names(conn, workspace_id, &member.agent_id)
        ));
    }
    let mut queued = String::new();
    let mut review = String::new();
    let mut busy = String::new();
    for task in &tasks {
        match task.status.as_str() {
            "queued" | "failed" | "blocked" => {
                queued.push_str(&format!("- {}\n", task.title));
                if !task.arrangement.is_empty() && task.status != "queued" {
                    queued.push_str(&format!("  上次安排：{}\n", task.arrangement));
                }
                let description = tasks_description(conn, &task.id)?;
                if !description.is_empty() {
                    queued.push_str(&format!("  描述：{description}\n"));
                }
                if task.status == "failed" {
                    queued.push_str("  状态：失败，需要改派\n");
                }
                if task.status == "blocked" {
                    queued.push_str("  状态：缺前置，等你补上下文或先派前置任务\n");
                    if let Some(body) = latest_task_message(conn, run_id, &task.id)? {
                        queued.push_str(&format!("  成员说明：{body}\n"));
                    }
                }
            }
            "review" => {
                let who = assignee_name(conn, task.assignee_agent_id.as_deref())?;
                review.push_str(&format!("- {}\n  执行人：{who}\n", task.title));
                if !task.arrangement.is_empty() {
                    review.push_str(&format!("  安排：{}\n", task.arrangement));
                }
                if let Some(body) = latest_task_message(conn, run_id, &task.id)? {
                    review.push_str(&format!("  回复：{body}\n"));
                }
            }
            "assigned" | "doing" => {
                let who = assignee_name(conn, task.assignee_agent_id.as_deref())?;
                busy.push_str(&format!("- {} · {who}\n", task.title));
            }
            _ => {}
        }
    }
    text.push_str("\n待派任务：\n");
    text.push_str(if queued.is_empty() { "（无）\n" } else { &queued });
    text.push_str("\n待验收任务：\n");
    text.push_str(if review.is_empty() { "（无）\n" } else { &review });
    text.push_str("\n执行中（不要再派）：\n");
    text.push_str(if busy.is_empty() { "（无）\n" } else { &busy });
    text.push_str("\n已验收结果：\n");
    let mut accepted = String::new();
    for task in &tasks {
        if task.status == "accepted" {
            accepted.push_str(&format!("- {}\n", task.title));
            if let Some(body) = latest_task_message(conn, run_id, &task.id)? {
                accepted.push_str(&format!("  结果：{body}\n"));
            }
        }
    }
    text.push_str(if accepted.is_empty() { "（无）\n" } else { &accepted });
    text.push_str("\n可以拉进来的智能体：\n");
    let available = available_agents(conn, workspace_id, squad_id, &squad.pm_agent_id)?;
    if available.is_empty() {
        text.push_str("（无）\n");
    } else {
        for (name, duty) in &available {
            text.push_str(&format!("- {name} 职责：{duty}\n"));
        }
    }
    let bound = bound_board_tasks(conn, squad_id)?;
    if bound.is_empty() {
        text.push_str("\n本小队没有绑定看板工作项。不要编造看板工作项 id，也不要写工作进展。\n");
    } else {
        text.push_str("\n绑定的看板工作项：\n");
        for (id, title) in &bound {
            text.push_str(&format!("- {title} {id}\n"));
        }
        text.push_str(
            "开工或继续前，先用 MCP 的 call 读取这些看板工作项：GET /api/v1/tasks/{id}，读取直接子项，并 GET /api/v1/tasks/{id}/progress。再 GET /api/v1/tasks/{id}/attachments，以及各直接子项的附件列表；需要正文时再 GET /api/v1/tasks/{id}/attachments/{attachmentId}。不要打开附件根目录或共享区原文件。有实际进展后，POST /api/v1/tasks/{id}/progress，正文含 bodyMd，写清做了什么、做到哪一步。没有新进展不要写。子任务有自己的工作进展，写到对应那条看板工作项。只是回答人、问答回合、没有实际干活时不要写。\n",
        );
    }
    text.push_str(
        "\n共享区可以公共读写。后一条任务若依赖前一条，等前一条验收通过后再派，并把前一条的结果写进背景。\n\n这是小队房间。人和成员都在同一条时间线里。只有你能拉人和移出。人提出加人时，由你决定是否拉。拉人后房间会出现系统消息。不要转述成员做了什么，房间里会直接显示成员原文和你的通过或退回。\n需要人手时自己拉成员：\n加入：智能体名字\n角色：可选\n移出：智能体名字\n\n人在对话里交代的事，先建成任务：\n新建任务：标题\n描述：可选\n\n派出时在房间里艾特成员，并按这四行写，可以多组：\n派给：成员名字\n任务：任务标题\n背景：项目背景和这条任务需要的上下文\n安排：这一轮要做的事\n回复里同时写 @成员名字。\n\n验收时写：\n验收通过：任务标题\n或\n验收退回：任务标题\n原因：一句话\n\n只是回答人、还没有要调度时，直接说话，不要写上面这些行。不要把实现任务派给自己。不要艾特其他成员去互相派活。名字和标题必须与上面列出的一致。代码区只允许执行 git 命令。共享区可以公共读写。本队区本队私有读写。其它路径不允许读写。",
    );
    if squad.paused {
        text.push_str("\n\n小队已暂停。你可以回答人，也可以验收已经交回的任务。不要新建任务，不要派出，也不要改派。");
    }
    Ok(text)
}

fn available_agents(
    conn: &Connection,
    workspace_id: &str,
    squad_id: &str,
    pm_agent_id: &str,
) -> Result<Vec<(String, String)>, Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT a.name, a.description
             FROM agents a
             WHERE a.workspace_id = ?1
               AND a.archived = 0
               AND a.id != ?2
               AND a.name != ?3
               AND a.name != ?4
               AND a.pm_schedulable = 1
               AND NOT EXISTS (
                 SELECT 1 FROM squad_members m WHERE m.squad_id = ?5 AND m.agent_id = a.id
               )
               AND EXISTS (
                 SELECT 1 FROM runtimes rt
                 JOIN squads s ON s.id = ?5
                 WHERE rt.id = a.runtime_id AND (trim(s.daemon_id) = '' OR rt.daemon_id = s.daemon_id)
               )
             ORDER BY a.name",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(
            params![
                workspace_id,
                pm_agent_id,
                crate::chat::AGENT_NAME,
                crate::drafts::DRAFT_AGENT_NAME,
                squad_id
            ],
            |row| {
                let name: String = row.get(0)?;
                let duty: String = row.get(1)?;
                let duty = if duty.trim().is_empty() {
                    "（未写）".to_string()
                } else {
                    duty.trim().to_string()
                };
                Ok((name, duty))
            },
        )
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    Ok(rows)
}

fn chat_history(conn: &Connection, squad_id: &str) -> Result<String, Fail> {
    let squad = {
        let workspace_id = agents::shared_workspace(conn)?;
        squad_dto(conn, &workspace_id, squad_id)?
    };
    let messages = room_messages(conn, &squad)?;
    if messages.is_empty() {
        return Ok(String::new());
    }
    let mut text = String::from("\n\n最近对话：\n");
    let start = messages.len().saturating_sub(12);
    for message in messages.into_iter().skip(start) {
        text.push_str(&format!("{}：{}\n", message.author_name, message.content));
    }
    Ok(text)
}

fn tasks_description(conn: &Connection, task_id: &str) -> Result<String, Fail> {
    let description: String = conn
        .query_row(
            "SELECT description FROM squad_tasks WHERE id = ?1",
            params![task_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    Ok(description.trim().to_string())
}

fn assignee_name(conn: &Connection, agent_id: Option<&str>) -> Result<String, Fail> {
    let Some(agent_id) = agent_id.filter(|value| !value.is_empty()) else {
        return Ok("（未指定）".to_string());
    };
    let name: Option<String> = conn
        .query_row("SELECT name FROM agents WHERE id = ?1", params![agent_id], |row| row.get(0))
        .optional()
        .map_err(sql_err)?;
    Ok(name.unwrap_or_else(|| "（未指定）".to_string()))
}

fn latest_task_message(conn: &Connection, run_id: &str, task_id: &str) -> Result<Option<String>, Fail> {
    conn.query_row(
        "SELECT body FROM squad_messages WHERE run_id = ?1 AND task_id = ?2 ORDER BY created_at DESC, id DESC LIMIT 1",
        params![run_id, task_id],
        |row| row.get(0),
    )
    .optional()
    .map_err(sql_err)
}

fn bound_board_tasks(conn: &Connection, squad_id: &str) -> Result<Vec<(String, String)>, Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT id, title FROM tasks WHERE squad_id = ?1 AND deleted_at IS NULL ORDER BY created_at ASC, id ASC",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![squad_id], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    Ok(rows)
}

fn squad_task_board_id(conn: &Connection, squad_task_id: &str) -> Result<Option<String>, Fail> {
    let board_task_id: Option<String> = conn
        .query_row(
            "SELECT board_task_id FROM squad_tasks WHERE id = ?1",
            params![squad_task_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?
        .flatten();
    Ok(board_task_id.filter(|value| !value.is_empty()))
}

fn member_prompt(
    squad_name: &str,
    squad_description: &str,
    title: &str,
    description: &str,
    background: &str,
    arrangement: &str,
    board_task_id: Option<&str>,
) -> String {
    let progress = match board_task_id {
        Some(task_id) => format!(
            "对应看板工作项：{task_id}。开工前先用 MCP 的 call 请求 GET /api/v1/tasks/{task_id}，读取直接子项，并 GET /api/v1/tasks/{task_id}/progress。再 GET /api/v1/tasks/{task_id}/attachments，以及各直接子项的附件列表；需要正文时再 GET 单条附件。不要打开附件根目录或共享区原文件。有实际进展后 POST /api/v1/tasks/{task_id}/progress，正文含 bodyMd，写清做了什么、做到哪一步。没有新进展不要写。子任务有自己的工作进展。只是回答人、没有实际干活时不要写。"
        ),
        None => "这条小队任务没有绑定看板工作项。不要编造看板工作项 id，也不要写工作进展。".to_string(),
    };
    format!(
        "你在执行小队任务。先读共享区里的任务链和已有结果。{progress}做完把结果写在回复里，最终答复艾特 PM。不要自行改派，不要艾特其他成员，也不要给其他成员派活。共享区可以公共读写。若前置信息不够，不要猜测，回复里写一行：缺前置：缺什么\n\n小队：{squad_name}\n小队说明：{}\n任务：{title}\n描述：{}\n背景：{}\nPM 的安排：{}",
        if squad_description.trim().is_empty() { "（无）" } else { squad_description.trim() },
        if description.trim().is_empty() { "（无）" } else { description.trim() },
        if background.trim().is_empty() { "（无）" } else { background.trim() },
        if arrangement.trim().is_empty() { "（无）" } else { arrangement.trim() }
    )
}

struct MemberCandidate {
    task_id: String,
    run_id: String,
    squad_id: String,
    squad_name: String,
    squad_description: String,
    title: String,
    description: String,
    arrangement: String,
    background: String,
    agent_id: String,
    agent_description: String,
    provider: String,
    runtime_id: String,
}

struct PmCandidate {
    run_id: String,
    squad_id: String,
    agent_id: String,
    agent_description: String,
    provider: String,
    runtime_id: String,
    squad_name: String,
}

pub fn try_claim(conn: &Connection, auth: &DaemonAuth, daemon_id: &str) -> Result<Option<ClaimedTask>, Fail> {
    prepare_claimable_squads(conn, &auth.workspace_id, daemon_id)?;
    if let Some(member) = claim_member(conn, auth, daemon_id)? {
        return Ok(Some(member));
    }
    if let Some(ask) = claim_ask(conn, auth, daemon_id)? {
        return Ok(Some(ask));
    }
    claim_pm(conn, auth, daemon_id)
}

fn prepare_claimable_squads(conn: &Connection, workspace_id: &str, daemon_id: &str) -> Result<(), Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT id FROM squads
             WHERE workspace_id = ?1 AND archived = 0
               AND (trim(daemon_id) = '' OR daemon_id = ?2)",
        )
        .map_err(sql_err)?;
    let ids = stmt
        .query_map(params![workspace_id, daemon_id], |row| row.get::<_, String>(0))
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    for squad_id in ids {
        ensure_squad_machine(conn, &squad_id)?;
    }
    Ok(())
}


fn claim_member(conn: &Connection, auth: &DaemonAuth, daemon_id: &str) -> Result<Option<ClaimedTask>, Fail> {
    let row = conn
        .query_row(
            "SELECT t.id, t.run_id, s.id, s.name, s.description, t.title, t.description, t.arrangement, t.background,
                    a.id, a.description, rt.provider, rt.id
             FROM squad_tasks t
             JOIN squad_runs r ON r.id = t.run_id
             JOIN squads s ON s.id = r.squad_id
             JOIN agents a ON a.id = t.assignee_agent_id
             JOIN runtimes rt ON rt.id = a.runtime_id
             WHERE s.workspace_id = ?1
               AND r.status = 'running'
               AND s.archived = 0
               AND t.status = 'assigned'
               AND a.archived = 0
               AND a.acp_connection_count = 0
               AND rt.daemon_id = ?2
               AND (trim(s.daemon_id) = '' OR s.daemon_id = ?2)
               AND NOT EXISTS (
                 SELECT 1 FROM squad_turns turn
                 WHERE turn.agent_id = a.id AND turn.status = 'running' AND turn.finished_at IS NULL
               )
               AND NOT EXISTS (
                 SELECT 1 FROM squad_asks ask
                 WHERE ask.agent_id = a.id AND ask.status = 'running' AND ask.finished_at IS NULL
               )
               AND NOT EXISTS (
                 SELECT 1 FROM chat_runs cr
                 WHERE cr.agent_id = a.id AND cr.status = 'running' AND cr.finished_at IS NULL
               )
             ORDER BY t.updated_at ASC, t.created_at ASC
             LIMIT 1",
            params![auth.workspace_id, daemon_id],
            |row| {
                Ok(MemberCandidate {
                    task_id: row.get(0)?,
                    run_id: row.get(1)?,
                    squad_id: row.get(2)?,
                    squad_name: row.get(3)?,
                    squad_description: row.get(4)?,
                    title: row.get(5)?,
                    description: row.get(6)?,
                    arrangement: row.get(7)?,
                    background: row.get(8)?,
                    agent_id: row.get(9)?,
                    agent_description: row.get(10)?,
                    provider: row.get(11)?,
                    runtime_id: row.get(12)?,
                })
            },
        )
        .optional()
        .map_err(sql_err)?;
    let Some(candidate) = row else {
        return Ok(None);
    };
    let (session_id, resume) = squad_session(conn, &candidate.squad_id, &candidate.agent_id)?;
    let now = now_iso();
    let turn_id = new_id();
    conn.execute(
        "UPDATE squad_tasks SET status = 'doing', session_id = ?1, updated_at = ?2 WHERE id = ?3",
        params![session_id, now, candidate.task_id],
    )
    .map_err(sql_err)?;
    conn.execute(
        "INSERT INTO squad_turns (
            id, run_id, task_id, agent_id, runtime_id, daemon_token_id, role, status, error, started_at, finished_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'member', 'running', NULL, ?7, NULL)",
        params![
            turn_id,
            candidate.run_id,
            candidate.task_id,
            candidate.agent_id,
            candidate.runtime_id,
            auth.token_id,
            now
        ],
    )
    .map_err(sql_err)?;
    let mounted = agents::merged_squad_mounts(conn, &auth.workspace_id, &candidate.agent_id)?;
    let board_task_id = squad_task_board_id(conn, &candidate.task_id)?;
    Ok(Some(ClaimedTask {
        run_id: turn_id,
        task_id: candidate.task_id,
        title: candidate.title.clone(),
        description_md: candidate.description.clone(),
        agent_id: candidate.agent_id,
        agent_description: candidate.agent_description,
        provider: candidate.provider,
        runtime_id: candidate.runtime_id,
        session_id,
        resume,
        prompt: member_prompt(
            &candidate.squad_name,
            &candidate.squad_description,
            &candidate.title,
            &candidate.description,
            &candidate.background,
            &candidate.arrangement,
            board_task_id.as_deref(),
        ),
        kind: "squad".to_string(),
        api_credential: Some(crate::auth::account_credential(conn, &auth.user_id)?),
        attachments: Vec::new(),
        skills: mounted.skills,
        mcp_servers: mounted.mcp_servers,
        work_path: String::new(),
        squad_id: candidate.squad_id.clone(),
        share_files: share_files(conn, &candidate.squad_id)?,
        squad_role: "member".to_string(),
    }))
}

struct AskCandidate {
    ask_id: String,
    squad_id: String,
    squad_name: String,
    agent_id: String,
    agent_description: String,
    provider: String,
    runtime_id: String,
    prompt: String,
    message_id: String,
}

fn claim_ask(conn: &Connection, auth: &DaemonAuth, daemon_id: &str) -> Result<Option<ClaimedTask>, Fail> {
    let row = conn
        .query_row(
            "SELECT ask.id, s.id, s.name, a.id, a.description, rt.provider, rt.id, ask.prompt, ask.message_id
             FROM squad_asks ask
             JOIN squads s ON s.id = ask.squad_id
             JOIN agents a ON a.id = ask.agent_id
             JOIN runtimes rt ON rt.id = a.runtime_id
             WHERE s.workspace_id = ?1
               AND s.archived = 0
               AND ask.status = 'queued'
               AND a.archived = 0
               AND a.acp_connection_count = 0
               AND rt.daemon_id = ?2
               AND (trim(s.daemon_id) = '' OR s.daemon_id = ?2)
               AND EXISTS (
                 SELECT 1 FROM squad_members m WHERE m.squad_id = s.id AND m.agent_id = a.id
               )
               AND NOT EXISTS (
                 SELECT 1 FROM squad_turns turn
                 WHERE turn.agent_id = a.id AND turn.status = 'running' AND turn.finished_at IS NULL
               )
               AND NOT EXISTS (
                 SELECT 1 FROM squad_asks running
                 WHERE running.agent_id = a.id AND running.status = 'running' AND running.finished_at IS NULL
               )
               AND NOT EXISTS (
                 SELECT 1 FROM chat_runs cr
                 WHERE cr.agent_id = a.id AND cr.status = 'running' AND cr.finished_at IS NULL
               )
             ORDER BY ask.created_at ASC, ask.id ASC
             LIMIT 1",
            params![auth.workspace_id, daemon_id],
            |row| {
                Ok(AskCandidate {
                    ask_id: row.get(0)?,
                    squad_id: row.get(1)?,
                    squad_name: row.get(2)?,
                    agent_id: row.get(3)?,
                    agent_description: row.get(4)?,
                    provider: row.get(5)?,
                    runtime_id: row.get(6)?,
                    prompt: row.get(7)?,
                    message_id: row.get(8)?,
                })
            },
        )
        .optional()
        .map_err(sql_err)?;
    let Some(candidate) = row else {
        return Ok(None);
    };
    let (session_id, resume) = squad_session(conn, &candidate.squad_id, &candidate.agent_id)?;
    let now = now_iso();
    conn.execute(
        "UPDATE squad_asks SET status = 'running', daemon_token_id = ?1 WHERE id = ?2 AND status = 'queued'",
        params![auth.token_id, candidate.ask_id],
    )
    .map_err(sql_err)?;
    let _ = now;
    let mounted = agents::merged_squad_mounts(conn, &auth.workspace_id, &candidate.agent_id)?;
    let attachments = crate::chat::claimed_attachments(crate::chat::attachments_for_message(
        conn,
        &candidate.message_id,
    )?);
    Ok(Some(ClaimedTask {
        run_id: candidate.ask_id.clone(),
        task_id: format!("ask-{}", candidate.ask_id),
        title: format!("回答 {}", candidate.squad_name),
        description_md: String::new(),
        agent_id: candidate.agent_id,
        agent_description: candidate.agent_description,
        provider: candidate.provider,
        runtime_id: candidate.runtime_id,
        session_id,
        resume,
        prompt: candidate.prompt,
        kind: "squad".to_string(),
        api_credential: Some(crate::auth::account_credential(conn, &auth.user_id)?),
        attachments,
        skills: mounted.skills,
        mcp_servers: mounted.mcp_servers,
        work_path: String::new(),
        squad_id: candidate.squad_id.clone(),
        share_files: share_files(conn, &candidate.squad_id)?,
        squad_role: "ask".to_string(),
    }))
}

fn claim_pm(conn: &Connection, auth: &DaemonAuth, daemon_id: &str) -> Result<Option<ClaimedTask>, Fail> {
    let row = conn
        .query_row(
            "SELECT r.id, s.id, s.name, a.id, a.description, rt.provider, rt.id
             FROM squad_runs r
             JOIN squads s ON s.id = r.squad_id
             JOIN agents a ON a.id = s.pm_agent_id
             JOIN runtimes rt ON rt.id = a.runtime_id
             WHERE s.workspace_id = ?1
               AND r.status IN ('standby', 'running')
               AND s.archived = 0
               AND s.pm_needed = 1
               AND a.archived = 0
               AND a.acp_connection_count = 0
               AND rt.daemon_id = ?2
               AND (trim(s.daemon_id) = '' OR s.daemon_id = ?2)
               AND NOT EXISTS (
                 SELECT 1 FROM squad_turns turn
                 WHERE turn.agent_id = a.id AND turn.status = 'running' AND turn.finished_at IS NULL
               )
               AND NOT EXISTS (
                 SELECT 1 FROM squad_asks ask
                 WHERE ask.agent_id = a.id AND ask.status = 'running' AND ask.finished_at IS NULL
               )
               AND NOT EXISTS (
                 SELECT 1 FROM chat_runs cr
                 WHERE cr.agent_id = a.id AND cr.status = 'running' AND cr.finished_at IS NULL
               )
             ORDER BY r.updated_at ASC, r.created_at ASC
             LIMIT 1",
            params![auth.workspace_id, daemon_id],
            |row| {
                Ok(PmCandidate {
                    run_id: row.get(0)?,
                    squad_id: row.get(1)?,
                    squad_name: row.get(2)?,
                    agent_id: row.get(3)?,
                    agent_description: row.get(4)?,
                    provider: row.get(5)?,
                    runtime_id: row.get(6)?,
                })
            },
        )
        .optional()
        .map_err(sql_err)?;
    let Some(candidate) = row else {
        return Ok(None);
    };
    let mut prompt = pm_prompt(conn, &auth.workspace_id, &candidate.squad_id, &candidate.run_id)?;
    prompt.push_str(&chat_history(conn, &candidate.squad_id)?);
    let follow_row: Option<(Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT chat_follow_up, chat_follow_up_message_id FROM squads WHERE id = ?1",
            params![candidate.squad_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(sql_err)?;
    let (follow, follow_message_id) = follow_row.unwrap_or((None, None));
    if let Some(follow) = follow.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        prompt.push_str("\n人刚才说：\n");
        prompt.push_str(follow);
        prompt.push('\n');
    }
    let attachments = if follow_message_id.as_deref().map(str::trim).is_some_and(|value| !value.is_empty())
        || follow.as_deref().map(str::trim).is_some_and(|value| !value.is_empty())
    {
        crate::chat::claimed_attachments(squad_turn_attachments(
            conn,
            &candidate.squad_id,
            follow_message_id.as_deref(),
        )?)
    } else {
        Vec::new()
    };
    let now = now_iso();
    let turn_id = new_id();
    let (session_id, resume) = squad_session(conn, &candidate.squad_id, &candidate.agent_id)?;
    conn.execute(
        "UPDATE squads SET pm_needed = 0, chat_phase = 'running', chat_follow_up = NULL, chat_follow_up_message_id = NULL, updated_at = ?1 WHERE id = ?2",
        params![now, candidate.squad_id],
    )
    .map_err(sql_err)?;
    conn.execute(
        "UPDATE squad_runs SET status = 'running', updated_at = ?1 WHERE id = ?2 AND status = 'standby'",
        params![now, candidate.run_id],
    )
    .map_err(sql_err)?;
    conn.execute(
        "INSERT INTO squad_turns (
            id, run_id, task_id, agent_id, runtime_id, daemon_token_id, role, status, error, started_at, finished_at
         ) VALUES (?1, ?2, NULL, ?3, ?4, ?5, 'pm', 'running', NULL, ?6, NULL)",
        params![
            turn_id,
            candidate.run_id,
            candidate.agent_id,
            candidate.runtime_id,
            auth.token_id,
            now
        ],
    )
    .map_err(sql_err)?;
    let mounted = agents::merged_squad_mounts(conn, &auth.workspace_id, &candidate.agent_id)?;
    Ok(Some(ClaimedTask {
        run_id: turn_id,
        task_id: format!("pm-{}", candidate.run_id),
        title: format!("调度 {}", candidate.squad_name),
        description_md: String::new(),
        agent_id: candidate.agent_id,
        agent_description: candidate.agent_description,
        provider: candidate.provider,
        runtime_id: candidate.runtime_id,
        session_id,
        resume,
        prompt,
        kind: "squad".to_string(),
        api_credential: Some(crate::auth::account_credential(conn, &auth.user_id)?),
        attachments,
        skills: mounted.skills,
        mcp_servers: mounted.mcp_servers,
        work_path: String::new(),
        squad_id: candidate.squad_id.clone(),
        share_files: share_files(conn, &candidate.squad_id)?,
        squad_role: "pm".to_string(),
    }))
}

struct TurnRow {
    id: String,
    run_id: String,
    task_id: Option<String>,
    agent_id: String,
    token_id: String,
    role: String,
    status: String,
    finished_at: Option<String>,
}

fn load_turn(conn: &Connection, workspace_id: &str, turn_id: &str) -> Result<Option<TurnRow>, Fail> {
    conn.query_row(
        "SELECT turn.id, turn.run_id, turn.task_id, turn.agent_id, turn.daemon_token_id, turn.role, turn.status, turn.finished_at
         FROM squad_turns turn
         JOIN squad_runs r ON r.id = turn.run_id
         JOIN squads s ON s.id = r.squad_id
         WHERE turn.id = ?1 AND s.workspace_id = ?2",
        params![turn_id, workspace_id],
        |row| {
            Ok(TurnRow {
                id: row.get(0)?,
                run_id: row.get(1)?,
                task_id: row.get(2)?,
                agent_id: row.get(3)?,
                token_id: row.get(4)?,
                role: row.get(5)?,
                status: row.get(6)?,
                finished_at: row.get(7)?,
            })
        },
    )
    .optional()
    .map_err(sql_err)
}

pub fn finish_if_squad(
    conn: &Connection,
    auth: &DaemonAuth,
    task_id: &str,
    run_id: &str,
    ok: bool,
    summary: &str,
    share_files: &[ShareFile],
) -> Result<bool, Fail> {
    if load_turn(conn, &auth.workspace_id, run_id)?.is_none() {
        return finish_ask_if_squad(conn, auth, task_id, run_id, ok, summary);
    }
    let Some(turn) = load_turn(conn, &auth.workspace_id, run_id)? else {
        return Ok(false);
    };
    if turn.token_id != auth.token_id {
        return Err(Fail::forbidden("只有领走它的本机进程能结束这次运行"));
    }
    if turn.status != "running" || turn.finished_at.is_some() {
        return Err(Fail::bad("这次运行已经结束"));
    }
    let expected_task = match turn.role.as_str() {
        "pm" => format!("pm-{}", turn.run_id),
        _ => turn.task_id.clone().unwrap_or_default(),
    };
    if task_id != expected_task {
        return Err(Fail::bad("这次运行对不上"));
    }
    let tx = conn.unchecked_transaction().map_err(sql_err)?;
    let now = now_iso();
    let text = summary.trim();
    if turn.role == "pm" {
        finish_pm(&tx, &auth.workspace_id, &turn, ok, text, &now)?;
    } else {
        finish_member(&tx, &turn, ok, text, &now)?;
    }
    let _ = share_files;
    tx.commit().map_err(sql_err)?;
    Ok(true)
}

fn finish_member(conn: &Connection, turn: &TurnRow, ok: bool, summary: &str, now: &str) -> Result<(), Fail> {
    let task_id = turn.task_id.clone().unwrap_or_default();
    let body = if summary.is_empty() {
        if ok { "已完成" } else { "执行失败" }
    } else {
        summary
    };
    insert_message(conn, &turn.run_id, Some(&task_id), Some(&turn.agent_id), body, now)?;
    let squad_id = squad_id_of_run(conn, &turn.run_id)?;
    let workspace_id = agents::shared_workspace(conn)?;
    let squad = squad_dto(conn, &workspace_id, &squad_id)?;
    let allowed = vec![pm_mention(&squad)];
    let mut mentions = sanitize_member_mentions(parse_reply_mentions(body, &allowed), &allowed);
    if !mentions.iter().any(|item| item.kind == "pm") {
        mentions.push(pm_mention(&squad));
    }
    insert_room_message_with_process(
        conn,
        &squad_id,
        Some(&turn.run_id),
        Some(&task_id),
        "agent",
        Some(&turn.agent_id),
        body,
        &mentions,
        None,
        Some(&turn.id),
        now,
    )?;
    let title: String = conn
        .query_row("SELECT title FROM squad_tasks WHERE id = ?1", params![task_id], |row| row.get(0))
        .map_err(sql_err)?;
    if ok {
        if missing_prereq(body).is_some() {
            conn.execute(
                "UPDATE squad_tasks SET status = 'blocked', updated_at = ?1 WHERE id = ?2 AND status = 'doing'",
                params![now, task_id],
            )
            .map_err(sql_err)?;
            close_turn(conn, &turn.id, "succeeded", None, now)?;
            append_share(
                conn,
                &squad_id,
                Some(&turn.run_id),
                "缺前置",
                &format!("任务：{title}\n{body}"),
                Some(&turn.agent_id),
            )?;
            insert_system_event(
                conn,
                &squad_id,
                Some(&turn.run_id),
                Some(&task_id),
                "blocked",
                &format!("「{title}」缺前置"),
                now,
            )?;
        } else {
            conn.execute(
                "UPDATE squad_tasks SET status = 'review', updated_at = ?1 WHERE id = ?2 AND status = 'doing'",
                params![now, task_id],
            )
            .map_err(sql_err)?;
            close_turn(conn, &turn.id, "succeeded", None, now)?;
            append_share(
                conn,
                &squad_id,
                Some(&turn.run_id),
                "交回",
                &format!("任务：{title}\n{body}"),
                Some(&turn.agent_id),
            )?;
            insert_system_event(
                conn,
                &squad_id,
                Some(&turn.run_id),
                Some(&task_id),
                "handoff",
                &format!("「{title}」已交回，等待验收"),
                now,
            )?;
        }
    } else {
        conn.execute(
            "UPDATE squad_tasks SET status = 'failed', updated_at = ?1 WHERE id = ?2 AND status = 'doing'",
            params![now, task_id],
        )
        .map_err(sql_err)?;
        close_turn(conn, &turn.id, "failed", Some(body), now)?;
        append_share(
            conn,
            &squad_id,
            Some(&turn.run_id),
            "失败",
            &format!("任务：{title}\n{body}"),
            Some(&turn.agent_id),
        )?;
        insert_system_event(
            conn,
            &squad_id,
            Some(&turn.run_id),
            Some(&task_id),
            "failed",
            &format!("「{title}」执行失败"),
            now,
        )?;
    }
    mark_pm_needed(conn, &squad_id)?;
    refresh_run_status(conn, &turn.run_id)
}

struct AskRow {
    id: String,
    squad_id: String,
    agent_id: String,
    token_id: Option<String>,
    status: String,
    finished_at: Option<String>,
}

fn load_ask(conn: &Connection, workspace_id: &str, ask_id: &str) -> Result<Option<AskRow>, Fail> {
    conn.query_row(
        "SELECT ask.id, ask.squad_id, ask.agent_id, ask.daemon_token_id, ask.status, ask.finished_at
         FROM squad_asks ask
         JOIN squads s ON s.id = ask.squad_id
         WHERE ask.id = ?1 AND s.workspace_id = ?2",
        params![ask_id, workspace_id],
        |row| {
            Ok(AskRow {
                id: row.get(0)?,
                squad_id: row.get(1)?,
                agent_id: row.get(2)?,
                token_id: row.get(3)?,
                status: row.get(4)?,
                finished_at: row.get(5)?,
            })
        },
    )
    .optional()
    .map_err(sql_err)
}

fn finish_ask_if_squad(
    conn: &Connection,
    auth: &DaemonAuth,
    task_id: &str,
    run_id: &str,
    ok: bool,
    summary: &str,
) -> Result<bool, Fail> {
    let Some(ask) = load_ask(conn, &auth.workspace_id, run_id)? else {
        return Ok(false);
    };
    if ask.token_id.as_deref() != Some(auth.token_id.as_str()) {
        return Err(Fail::forbidden("只有领走它的本机进程能结束这次运行"));
    }
    if ask.status != "running" || ask.finished_at.is_some() {
        return Err(Fail::bad("这次运行已经结束"));
    }
    if task_id != format!("ask-{}", ask.id) {
        return Err(Fail::bad("这次运行对不上"));
    }
    let tx = conn.unchecked_transaction().map_err(sql_err)?;
    let now = now_iso();
    let text = summary.trim();
    let body = if text.is_empty() {
        if ok { "已回答" } else { "回答失败" }
    } else {
        text
    };
    let squad = squad_dto(&tx, &auth.workspace_id, &ask.squad_id)?;
    let allowed = vec![human_mention()];
    let mut mentions = sanitize_member_mentions(parse_reply_mentions(body, &allowed), &allowed);
    if ok && !mentions.iter().any(|item| item.kind == "human") {
        mentions.push(human_mention());
    }
    let run_id = open_run_id(&tx, &ask.squad_id)?;
    insert_room_message_with_process(
        &tx,
        &ask.squad_id,
        run_id.as_deref(),
        None,
        "agent",
        Some(&ask.agent_id),
        body,
        &mentions,
        None,
        Some(&ask.id),
        &now,
    )?;
    tx.execute(
        "UPDATE squad_asks SET status = ?1, finished_at = ?2 WHERE id = ?3",
        params![if ok { "done" } else { "failed" }, now, ask.id],
    )
    .map_err(sql_err)?;
    let _ = squad;
    tx.commit().map_err(sql_err)?;
    Ok(true)
}

fn finish_pm(
    conn: &Connection,
    workspace_id: &str,
    turn: &TurnRow,
    ok: bool,
    summary: &str,
    now: &str,
) -> Result<(), Fail> {
    let squad_id = squad_id_of_run(conn, &turn.run_id)?;
    if !ok {
        let body = if summary.is_empty() { "执行失败" } else { summary };
        insert_message(conn, &turn.run_id, None, Some(&turn.agent_id), body, now)?;
        write_pm_room(conn, workspace_id, &squad_id, Some(&turn.run_id), Some(&turn.id), &turn.agent_id, body, now)?;
        close_turn(conn, &turn.id, "failed", Some(body), now)?;
        append_share(conn, &squad_id, Some(&turn.run_id), "调度失败", body, Some(&turn.agent_id))?;
        set_chat_idle(conn, &squad_id, now)?;
        return Ok(());
    }
    match interpret(conn, workspace_id, &turn.run_id, summary)? {
        Protocol::Rejected(reason) => {
            let body = if summary.is_empty() {
                format!("未能执行：{reason}")
            } else {
                format!("{summary}\n\n未能执行：{reason}")
            };
            insert_message(conn, &turn.run_id, None, Some(&turn.agent_id), &body, now)?;
            write_pm_room(conn, workspace_id, &squad_id, Some(&turn.run_id), Some(&turn.id), &turn.agent_id, &body, now)?;
            close_turn(conn, &turn.id, "failed", Some(&reason), now)?;
            append_share(conn, &squad_id, Some(&turn.run_id), "调度未执行", &body, Some(&turn.agent_id))?;
            mark_pm_needed(conn, &squad_id)?;
            set_chat_idle(conn, &squad_id, now)?;
        }
        Protocol::Ready(plan) => {
            apply_plan(conn, workspace_id, &turn.run_id, &plan, now)?;
            let body = if summary.is_empty() { "已调度" } else { summary };
            insert_message(conn, &turn.run_id, None, Some(&turn.agent_id), body, now)?;
            write_pm_room(conn, workspace_id, &squad_id, Some(&turn.run_id), Some(&turn.id), &turn.agent_id, body, now)?;
            close_turn(conn, &turn.id, "succeeded", None, now)?;
            append_share(conn, &squad_id, Some(&turn.run_id), "调度", body, Some(&turn.agent_id))?;
            set_chat_idle(conn, &squad_id, now)?;
            refresh_run_status(conn, &turn.run_id)?;
        }
    }
    Ok(())
}

fn write_pm_room(
    conn: &Connection,
    workspace_id: &str,
    squad_id: &str,
    run_id: Option<&str>,
    process_run_id: Option<&str>,
    pm_agent_id: &str,
    body: &str,
    now: &str,
) -> Result<(), Fail> {
    let squad = squad_dto(conn, workspace_id, squad_id)?;
    let members = members_of(conn, squad_id)?;
    let mut allowed = vec![human_mention(), pm_mention(&squad)];
    for member in &members {
        allowed.push(agent_mention(member));
    }
    let mut mentions = parse_reply_mentions(body, &allowed);
    for raw in body.lines() {
        if let Some(name) = line_value(raw.trim(), "派给") {
            if let Some(member) = members.iter().find(|item| item.name == name) {
                if !mentions.iter().any(|item| item.id == member.agent_id) {
                    mentions.push(agent_mention(member));
                }
            }
        }
    }
    insert_room_message_with_process(
        conn,
        squad_id,
        run_id,
        None,
        "agent",
        Some(pm_agent_id),
        body,
        &mentions,
        None,
        process_run_id,
        now,
    )?;
    Ok(())
}

fn set_chat_idle(conn: &Connection, squad_id: &str, now: &str) -> Result<(), Fail> {
    let pending: Option<String> = conn
        .query_row(
            "SELECT chat_pending_turns FROM squads WHERE id = ?1",
            params![squad_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    let (next, rest) = crate::chat_queue::pop(pending.as_deref());
    if let Some(turn) = next {
        conn.execute(
            "UPDATE squads
             SET chat_phase = 'waiting', chat_follow_up = ?1, chat_follow_up_message_id = ?2, chat_pending_turns = ?3, pm_needed = 1, updated_at = ?4
             WHERE id = ?5",
            params![turn.text, turn.message_id, rest, now, squad_id],
        )
        .map_err(sql_err)?;
    } else {
        conn.execute(
            "UPDATE squads SET chat_phase = 'idle', chat_follow_up = NULL, chat_follow_up_message_id = NULL, chat_pending_turns = NULL, updated_at = ?1 WHERE id = ?2",
            params![now, squad_id],
        )
        .map_err(sql_err)?;
    }
    Ok(())
}

fn insert_message(
    conn: &Connection,
    run_id: &str,
    task_id: Option<&str>,
    author_agent_id: Option<&str>,
    body: &str,
    now: &str,
) -> Result<(), Fail> {
    conn.execute(
        "INSERT INTO squad_messages (id, run_id, task_id, author_agent_id, body, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![new_id(), run_id, task_id, author_agent_id, body, now],
    )
    .map_err(sql_err)?;
    Ok(())
}

fn close_turn(conn: &Connection, turn_id: &str, status: &str, error: Option<&str>, now: &str) -> Result<(), Fail> {
    conn.execute(
        "UPDATE squad_turns SET status = ?1, error = ?2, finished_at = ?3 WHERE id = ?4",
        params![status, error, now, turn_id],
    )
    .map_err(sql_err)?;
    Ok(())
}

enum Action {
    Join { name: String, role: String },
    Leave { name: String },
    Create { title: String, description: String },
    Dispatch {
        member: String,
        title: String,
        background: String,
        arrangement: String,
    },
    Accept { title: String, pass: bool, reason: String },
}

struct OpenJoin {
    name: String,
    role: String,
}

struct OpenCreate {
    title: String,
    description: String,
}

struct OpenDispatch {
    member: String,
    title: Option<String>,
    background: Option<String>,
    arrangement: Option<String>,
}

struct ResolvedDispatch {
    task_id: String,
    agent_id: String,
    background: String,
    arrangement: String,
}

struct ResolvedAccept {
    task_id: String,
    pass: bool,
}

struct ResolvedJoin {
    agent_id: String,
    role: String,
}

struct ResolvedLeave {
    agent_id: String,
}

struct ResolvedCreate {
    title: String,
    description: String,
}

struct Plan {
    joins: Vec<ResolvedJoin>,
    leaves: Vec<ResolvedLeave>,
    creates: Vec<ResolvedCreate>,
    dispatches: Vec<ResolvedDispatch>,
    accepts: Vec<ResolvedAccept>,
}

enum Protocol {
    Ready(Plan),
    Rejected(String),
}

fn line_value<'a>(line: &'a str, label: &str) -> Option<&'a str> {
    let full = format!("{label}：");
    let half = format!("{label}:");
    line.strip_prefix(&full)
        .or_else(|| line.strip_prefix(&half))
        .map(str::trim)
}

fn parse_actions(summary: &str) -> Result<Vec<Action>, String> {
    let mut actions = Vec::new();
    let mut open: Option<OpenDispatch> = None;
    let mut join: Option<OpenJoin> = None;
    let mut create: Option<OpenCreate> = None;
    let mut reject_needs_reason = false;
    for raw in summary.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(name) = line_value(line, "加入") {
            flush_dispatch(open.take(), &mut actions)?;
            flush_join(join.take(), &mut actions)?;
            flush_create(create.take(), &mut actions);
            if reject_needs_reason {
                return Err("验收退回要写原因".to_string());
            }
            if name.is_empty() {
                return Err("加入缺少智能体名字".to_string());
            }
            join = Some(OpenJoin {
                name: name.to_string(),
                role: String::new(),
            });
            continue;
        }
        if let Some(role) = line_value(line, "角色") {
            let Some(current) = join.as_mut() else {
                return Err("角色要写在加入后面".to_string());
            };
            current.role = role.to_string();
            continue;
        }
        if let Some(name) = line_value(line, "移出") {
            flush_dispatch(open.take(), &mut actions)?;
            flush_join(join.take(), &mut actions)?;
            flush_create(create.take(), &mut actions);
            if name.is_empty() {
                return Err("移出缺少智能体名字".to_string());
            }
            actions.push(Action::Leave {
                name: name.to_string(),
            });
            continue;
        }
        if let Some(title) = line_value(line, "新建任务") {
            flush_dispatch(open.take(), &mut actions)?;
            flush_join(join.take(), &mut actions)?;
            flush_create(create.take(), &mut actions);
            if title.is_empty() {
                return Err("请填写任务标题".to_string());
            }
            create = Some(OpenCreate {
                title: title.to_string(),
                description: String::new(),
            });
            continue;
        }
        if let Some(description) = line_value(line, "描述") {
            let Some(current) = create.as_mut() else {
                return Err("描述要写在新建任务后面".to_string());
            };
            current.description = description.to_string();
            continue;
        }
        if let Some(member) = line_value(line, "派给") {
            flush_join(join.take(), &mut actions)?;
            flush_create(create.take(), &mut actions);
            flush_dispatch(open.take(), &mut actions)?;
            if reject_needs_reason {
                return Err("验收退回要写原因".to_string());
            }
            if member.is_empty() {
                return Err("派出缺少成员".to_string());
            }
            open = Some(OpenDispatch {
                member: member.to_string(),
                title: None,
                background: None,
                arrangement: None,
            });
            continue;
        }
        if let Some(title) = line_value(line, "任务") {
            let Some(current) = open.as_mut() else {
                return Err("任务要写在派给后面".to_string());
            };
            if current.title.is_some() || title.is_empty() {
                return Err("派出缺少任务".to_string());
            }
            current.title = Some(title.to_string());
            continue;
        }
        if let Some(background) = line_value(line, "背景") {
            let Some(current) = open.as_mut() else {
                return Err("背景要写在派给后面".to_string());
            };
            if current.title.is_none() || current.background.is_some() || background.is_empty() {
                return Err("派出缺少背景".to_string());
            }
            current.background = Some(background.to_string());
            continue;
        }
        if let Some(arrangement) = line_value(line, "安排") {
            let Some(current) = open.as_mut() else {
                return Err("安排要写在派给后面".to_string());
            };
            if current.title.is_none() {
                return Err("派出缺少任务".to_string());
            }
            if current.background.is_none() {
                return Err("派出缺少背景".to_string());
            }
            if current.arrangement.is_some() || arrangement.is_empty() {
                return Err("派出缺少安排".to_string());
            }
            current.arrangement = Some(arrangement.to_string());
            continue;
        }
        if let Some(title) = line_value(line, "验收通过") {
            flush_dispatch(open.take(), &mut actions)?;
            flush_join(join.take(), &mut actions)?;
            flush_create(create.take(), &mut actions);
            if reject_needs_reason {
                return Err("验收退回要写原因".to_string());
            }
            if title.is_empty() {
                return Err("验收缺少任务标题".to_string());
            }
            actions.push(Action::Accept {
                title: title.to_string(),
                pass: true,
                reason: String::new(),
            });
            continue;
        }
        if let Some(title) = line_value(line, "验收退回") {
            flush_dispatch(open.take(), &mut actions)?;
            flush_join(join.take(), &mut actions)?;
            flush_create(create.take(), &mut actions);
            if reject_needs_reason {
                return Err("验收退回要写原因".to_string());
            }
            if title.is_empty() {
                return Err("验收缺少任务标题".to_string());
            }
            actions.push(Action::Accept {
                title: title.to_string(),
                pass: false,
                reason: String::new(),
            });
            reject_needs_reason = true;
            continue;
        }
        if let Some(reason) = line_value(line, "原因") {
            if !reject_needs_reason || reason.is_empty() {
                return Err("原因要写在验收退回后面".to_string());
            }
            if let Some(Action::Accept { reason: slot, pass: false, .. }) = actions.last_mut() {
                *slot = reason.to_string();
            }
            reject_needs_reason = false;
            continue;
        }
    }
    flush_dispatch(open.take(), &mut actions)?;
    flush_join(join.take(), &mut actions)?;
    flush_create(create.take(), &mut actions);
    if reject_needs_reason {
        return Err("验收退回要写原因".to_string());
    }
    Ok(actions)
}

fn flush_join(open: Option<OpenJoin>, actions: &mut Vec<Action>) -> Result<(), String> {
    let Some(open) = open else {
        return Ok(());
    };
    if open.name.is_empty() {
        return Err("加入缺少智能体名字".to_string());
    }
    actions.push(Action::Join {
        name: open.name,
        role: open.role,
    });
    Ok(())
}

fn flush_create(open: Option<OpenCreate>, actions: &mut Vec<Action>) {
    let Some(open) = open else {
        return;
    };
    actions.push(Action::Create {
        title: open.title,
        description: open.description,
    });
}

fn flush_dispatch(open: Option<OpenDispatch>, actions: &mut Vec<Action>) -> Result<(), String> {
    let Some(open) = open else {
        return Ok(());
    };
    let Some(title) = open.title.filter(|value| !value.is_empty()) else {
        return Err("派出缺少任务".to_string());
    };
    let Some(background) = open.background.filter(|value| !value.is_empty()) else {
        return Err("派出缺少背景".to_string());
    };
    let Some(arrangement) = open.arrangement.filter(|value| !value.is_empty()) else {
        return Err("派出缺少安排".to_string());
    };
    actions.push(Action::Dispatch {
        member: open.member,
        title,
        background,
        arrangement,
    });
    Ok(())
}

fn agents_named(conn: &Connection, workspace_id: &str, name: &str) -> Result<Vec<AgentRow>, Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT id, name, description, archived, pm_schedulable FROM agents WHERE workspace_id = ?1 AND name = ?2",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![workspace_id, name], |row| {
            Ok(AgentRow {
                id: row.get(0)?,
                name: row.get(1)?,
                description: row.get(2)?,
                archived: row.get::<_, i64>(3)? != 0,
                pm_schedulable: row.get::<_, i64>(4)? != 0,
            })
        })
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    Ok(rows)
}

fn interpret(conn: &Connection, workspace_id: &str, run_id: &str, summary: &str) -> Result<Protocol, Fail> {
    let actions = match parse_actions(summary) {
        Ok(actions) => actions,
        Err(reason) => return Ok(Protocol::Rejected(reason)),
    };
    let squad_id: String = conn
        .query_row("SELECT squad_id FROM squad_runs WHERE id = ?1", params![run_id], |row| row.get(0))
        .map_err(sql_err)?;
    let squad = squad_dto(conn, workspace_id, &squad_id)?;
    let mut members = members_of(conn, &squad_id)?;
    let mut tasks = tasks_of(conn, run_id)?;
    let mut seen = std::collections::HashSet::new();
    let mut joins = Vec::new();
    let mut leaves = Vec::new();
    let mut creates = Vec::new();
    let mut dispatches = Vec::new();
    let mut accepts = Vec::new();
    for action in actions {
        match action {
            Action::Join { name, role } => {
                let found = agents_named(conn, workspace_id, &name)?;
                if found.len() != 1 {
                    return Ok(Protocol::Rejected(format!("找不到唯一的智能体「{name}」")));
                }
                let agent = match usable_agent(conn, workspace_id, &found[0].id) {
                    Ok(agent) => agent,
                    Err(err) => return Ok(Protocol::Rejected(err.message)),
                };
                if let Err(err) = require_schedulable(&agent) {
                    return Ok(Protocol::Rejected(err.message));
                }
                if let Err(err) = require_same_machine(conn, &squad.id, &agent.id, &agent.name) {
                    return Ok(Protocol::Rejected(err.message));
                }
                if members.iter().any(|item| item.agent_id == agent.id) {
                    return Ok(Protocol::Rejected(format!("「{name}」已经是成员")));
                }
                members.push(SquadMemberDto {
                    agent_id: agent.id.clone(),
                    name: agent.name.clone(),
                    role: role.clone(),
                });
                joins.push(ResolvedJoin {
                    agent_id: agent.id,
                    role,
                });
            }
            Action::Leave { name } => {
                let Some(person) = members.iter().find(|item| item.name == name) else {
                    return Ok(Protocol::Rejected(format!("「{name}」不是本小队成员")));
                };
                let agent_id = person.agent_id.clone();
                members.retain(|item| item.agent_id != agent_id);
                leaves.push(ResolvedLeave { agent_id });
            }
            Action::Create { title, description } => {
                if squad.paused {
                    return Ok(Protocol::Rejected("小队已暂停，不能新建任务".to_string()));
                }
                let title = match task_title(&title) {
                    Ok(title) => title,
                    Err(err) => return Ok(Protocol::Rejected(err.message)),
                };
                if tasks.iter().any(|task| task.title == title) || creates.iter().any(|item: &ResolvedCreate| item.title == title) {
                    return Ok(Protocol::Rejected("同一次运行里不能有重名任务".to_string()));
                }
                let description = match optional_text(&description, 8000, "任务描述不能超过 8000 字") {
                    Ok(value) => value,
                    Err(err) => return Ok(Protocol::Rejected(err.message)),
                };
                tasks.push(TaskSnap {
                    id: format!("pending-{title}"),
                    title: title.clone(),
                    status: "queued".to_string(),
                    assignee_agent_id: None,
                    arrangement: String::new(),
                });
                creates.push(ResolvedCreate { title, description });
            }
            Action::Accept { title, pass, .. } => {
                if !seen.insert(title.clone()) {
                    return Ok(Protocol::Rejected("同一条任务不能处理两次".to_string()));
                }
                let Some(task) = tasks.iter_mut().find(|task| task.title == title) else {
                    return Ok(Protocol::Rejected(format!("没有名为「{title}」的待验收任务")));
                };
                if task.status != "review" {
                    return Ok(Protocol::Rejected(format!("没有名为「{title}」的待验收任务")));
                }
                task.status = if pass { "accepted".to_string() } else { "queued".to_string() };
                accepts.push(ResolvedAccept {
                    task_id: task.id.clone(),
                    pass,
                });
            }
            Action::Dispatch {
                member,
                title,
                background,
                arrangement,
            } => {
                if squad.paused {
                    return Ok(Protocol::Rejected("小队已暂停，不能派出或改派".to_string()));
                }
                if !seen.insert(title.clone()) {
                    return Ok(Protocol::Rejected("同一条任务不能处理两次".to_string()));
                }
                if member == squad.pm_name {
                    return Ok(Protocol::Rejected("不能把实现任务派给 PM".to_string()));
                }
                let Some(person) = members.iter().find(|item| item.name == member) else {
                    return Ok(Protocol::Rejected(format!("「{member}」不是本小队成员")));
                };
                if members.iter().filter(|item| item.name == member).count() > 1 {
                    return Ok(Protocol::Rejected(format!("「{member}」在小队里不唯一")));
                }
                let Some(task) = tasks.iter_mut().find(|task| task.title == title) else {
                    return Ok(Protocol::Rejected(format!("没有名为「{title}」的待派任务")));
                };
                if task.status != "queued" && task.status != "failed" && task.status != "blocked" {
                    return Ok(Protocol::Rejected(format!("没有名为「{title}」的待派任务")));
                }
                if person.agent_id == squad.pm_agent_id {
                    return Ok(Protocol::Rejected("不能把实现任务派给 PM".to_string()));
                }
                let assignee = match load_agent(conn, workspace_id, &person.agent_id) {
                    Ok(agent) => agent,
                    Err(err) => return Ok(Protocol::Rejected(err.message)),
                };
                if let Err(err) = require_schedulable(&assignee) {
                    return Ok(Protocol::Rejected(err.message));
                }
                if let Err(err) = require_same_machine(conn, &squad.id, &assignee.id, &assignee.name) {
                    return Ok(Protocol::Rejected(err.message));
                }
                task.status = "assigned".to_string();
                task.assignee_agent_id = Some(person.agent_id.clone());
                task.arrangement = arrangement.clone();
                dispatches.push(ResolvedDispatch {
                    task_id: task.id.clone(),
                    agent_id: person.agent_id.clone(),
                    background,
                    arrangement,
                });
            }
        }
    }
    Ok(Protocol::Ready(Plan {
        joins,
        leaves,
        creates,
        dispatches,
        accepts,
    }))
}

fn apply_plan(conn: &Connection, workspace_id: &str, run_id: &str, plan: &Plan, now: &str) -> Result<(), Fail> {
    let squad_id = squad_id_of_run(conn, run_id)?;
    for join in &plan.joins {
        conn.execute(
            "INSERT INTO squad_members (squad_id, agent_id, role, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![squad_id, join.agent_id, join.role, now],
        )
        .map_err(sql_err)?;
        let name = assignee_name(conn, Some(&join.agent_id))?;
        insert_system_event(
            conn,
            &squad_id,
            Some(run_id),
            None,
            "join",
            &format!("PM 拉入了{name}"),
            now,
        )?;
    }
    for leave in &plan.leaves {
        let name = assignee_name(conn, Some(&leave.agent_id))?;
        conn.execute(
            "DELETE FROM squad_members WHERE squad_id = ?1 AND agent_id = ?2",
            params![squad_id, leave.agent_id],
        )
        .map_err(sql_err)?;
        insert_system_event(
            conn,
            &squad_id,
            Some(run_id),
            None,
            "leave",
            &format!("PM 移出了{name}"),
            now,
        )?;
    }
    for create in &plan.creates {
        insert_task(conn, run_id, &create.title, &create.description, now)?;
    }
    let tasks = tasks_of(conn, run_id)?;
    for accept in &plan.accepts {
        let changed = if accept.pass {
            conn.execute(
                "UPDATE squad_tasks SET status = 'accepted', updated_at = ?1 WHERE id = ?2 AND status = 'review'",
                params![now, accept.task_id],
            )
        } else {
            conn.execute(
                "UPDATE squad_tasks
                 SET status = 'queued', assignee_agent_id = NULL, arrangement = '', background = '', updated_at = ?1
                 WHERE id = ?2 AND status = 'review'",
                params![now, accept.task_id],
            )
        }
        .map_err(sql_err)?;
        if changed != 1 {
            return Err(Fail::bad("任务状态已经变了"));
        }
        if accept.pass {
            complete_board_task(conn, &accept.task_id, now)?;
        }
        let title: String = conn
            .query_row("SELECT title FROM squad_tasks WHERE id = ?1", params![accept.task_id], |row| row.get(0))
            .map_err(sql_err)?;
        insert_system_event(
            conn,
            &squad_id,
            Some(run_id),
            Some(&accept.task_id),
            if accept.pass { "accept" } else { "reject" },
            &if accept.pass {
                format!("验收通过：{title}")
            } else {
                format!("验收退回：{title}")
            },
            now,
        )?;
    }
    for dispatch in &plan.dispatches {
        let task_id = if dispatch.task_id.starts_with("pending-") {
            let title = dispatch.task_id.trim_start_matches("pending-");
            tasks
                .iter()
                .find(|task| task.title == title)
                .map(|task| task.id.clone())
                .ok_or_else(|| Fail::bad("任务状态已经变了"))?
        } else {
            dispatch.task_id.clone()
        };
        let changed = conn
            .execute(
                "UPDATE squad_tasks
                 SET status = 'assigned',
                     assignee_agent_id = ?1,
                     arrangement = ?2,
                     background = ?3,
                     updated_at = ?4
                 WHERE id = ?5 AND status IN ('queued', 'failed', 'blocked')",
                params![
                    dispatch.agent_id,
                    dispatch.arrangement,
                    dispatch.background,
                    now,
                    task_id
                ],
            )
            .map_err(sql_err)?;
        if changed != 1 {
            return Err(Fail::bad("任务状态已经变了"));
        }
        let title: String = conn
            .query_row("SELECT title FROM squad_tasks WHERE id = ?1", params![task_id], |row| row.get(0))
            .map_err(sql_err)?;
        let member = assignee_name(conn, Some(&dispatch.agent_id))?;
        insert_system_event(
            conn,
            &squad_id,
            Some(run_id),
            Some(&task_id),
            "dispatch",
            &format!("PM 把「{title}」派给了{member}"),
            now,
        )?;
    }
    let _ = workspace_id;
    Ok(())
}

pub fn set_task_squad(conn: &Connection, task_id: &str, squad_id: Option<&str>) -> Result<(), Fail> {
    let current: Option<(String, String, String, Option<String>)> = conn
        .query_row(
            "SELECT p.workspace_id, t.title, t.description_md, t.squad_id
             FROM tasks t JOIN projects p ON p.id = t.project_id
             WHERE t.id = ?1 AND t.deleted_at IS NULL",
            params![task_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()
        .map_err(sql_err)?;
    let Some((workspace_id, title, description, current_squad)) = current else {
        return Err(Fail::not_found("任务不存在"));
    };
    let next = squad_id.map(str::trim).filter(|value| !value.is_empty());
    if next == current_squad.as_deref() {
        return Ok(());
    }
    if let Some(old) = current_squad.as_deref() {
        conn.execute(
            "UPDATE squad_tasks SET board_task_id = NULL, updated_at = ?1
             WHERE board_task_id = ?2 AND status = 'queued'",
            params![now_iso(), task_id],
        )
        .map_err(sql_err)?;
        let _ = old;
    }
    if let Some(squad_id) = next {
        let squad = squad_dto(conn, &workspace_id, squad_id)?;
        if squad.archived {
            return Err(Fail::bad("已归档的小队不能接工作项"));
        }
        conn.execute(
            "UPDATE tasks SET squad_id = ?1, agent_id = NULL, updated_at = ?2 WHERE id = ?3",
            params![squad_id, now_iso(), task_id],
        )
        .map_err(sql_err)?;
        let run_id = ensure_open_run(conn, &workspace_id, squad_id)?;
        let title = unique_task_title(conn, &run_id, title.trim())?;
        let description = optional_text(&description, 8000, "任务描述不能超过 8000 字")?;
        insert_task_for_board(conn, &run_id, &title, &description, Some(task_id), &now_iso())?;
        conn.execute(
            "UPDATE squad_runs SET status = 'running', updated_at = ?1 WHERE id = ?2",
            params![now_iso(), run_id],
        )
        .map_err(sql_err)?;
        mark_pm_needed(conn, squad_id)?;
        crate::store::record_activity(
            conn,
            task_id,
            "updated",
            Some("squad"),
            current_squad.as_deref(),
            Some(&squad.name),
            None,
        )?;
    } else {
        conn.execute(
            "UPDATE tasks SET squad_id = NULL, updated_at = ?1 WHERE id = ?2",
            params![now_iso(), task_id],
        )
        .map_err(sql_err)?;
    }
    Ok(())
}

fn workspace_pm_id(conn: &Connection, workspace_id: &str) -> Result<String, Fail> {
    ensure_pm_agent(conn)?;
    conn.query_row(
        "SELECT id FROM agents WHERE workspace_id = ?1 AND name = ?2 AND archived = 0 ORDER BY created_at ASC LIMIT 1",
        params![workspace_id, PM_AGENT_NAME],
        |row| row.get(0),
    )
    .map_err(|_| Fail::bad("找不到名为「PM」的智能体"))
}

fn require_pm_online(conn: &Connection, workspace_id: &str, pm_agent_id: &str) -> Result<String, Fail> {
    let runtime_id: String = conn
        .query_row(
            "SELECT runtime_id FROM agents WHERE id = ?1",
            params![pm_agent_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    if runtime_id.trim().is_empty() {
        return Err(Fail::bad("先给 PM 指定运行时"));
    }
    let runtime = agents::list_runtimes(conn, workspace_id)?
        .into_iter()
        .find(|runtime| runtime.id == runtime_id);
    let Some(runtime) = runtime else {
        return Err(Fail::bad("运行时不在线"));
    };
    if runtime.status != "online" {
        return Err(Fail::bad("运行时不在线"));
    }
    if runtime.daemon_id.trim().is_empty() {
        return Err(Fail::bad("小队执行机不可用"));
    }
    Ok(runtime.daemon_id)
}

fn require_squad_ready(conn: &Connection, workspace_id: &str, squad: &SquadDto) -> Result<(), Fail> {
    if squad.archived {
        return Err(Fail::bad("小队已归档"));
    }
    require_pm_online(conn, workspace_id, &squad.pm_agent_id)?;
    if let Some(reason) = chat_block(conn, workspace_id, squad)? {
        return Err(Fail::bad(reason));
    }
    Ok(())
}

fn column_id_for_key(conn: &Connection, workspace_id: &str, key: &str) -> Result<String, Fail> {
    conn.query_row(
        "SELECT id FROM board_columns WHERE workspace_id = ?1 AND key = ?2",
        params![workspace_id, key],
        |row| row.get(0),
    )
    .map_err(|_| Fail::internal("看板列不存在"))
}

fn board_task_state(
    conn: &Connection,
    workspace_id: &str,
    task_id: &str,
) -> Result<(String, Option<String>, String), Fail> {
    let row: Option<(String, String, Option<String>, String)> = conn
        .query_row(
            "SELECT p.workspace_id, t.title, t.squad_id, c.key
             FROM tasks t
             JOIN projects p ON p.id = t.project_id
             JOIN board_columns c ON c.id = t.column_id
             WHERE t.id = ?1 AND t.deleted_at IS NULL",
            params![task_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()
        .map_err(sql_err)?;
    let Some((found_workspace, title, squad_id, column_key)) = row else {
        return Err(Fail::not_found("工作项不存在"));
    };
    if found_workspace != workspace_id {
        return Err(Fail::not_found("工作项不存在"));
    }
    Ok((title, squad_id.filter(|value| !value.trim().is_empty()), column_key))
}

fn move_board_task_to_doing(conn: &Connection, workspace_id: &str, task_id: &str, column_key: &str) -> Result<(), Fail> {
    if column_key != "backlog" && column_key != "todo" && column_key != "done" {
        return Ok(());
    }
    let doing = column_id_for_key(conn, workspace_id, "in_progress")?;
    crate::store::move_task(
        conn,
        task_id,
        crate::store::MoveTask {
            column_id: Some(&doing),
            parent_id: None,
            sort_order: None,
            theme_id: None,
        },
    )?;
    Ok(())
}

fn squad_name_from_title(title: &str) -> String {
    title.trim().chars().take(80).collect()
}

fn execute_instruction(task_id: &str) -> String {
    format!(
        "请执行看板工作项 {task_id}。开工前先用 MCP 的 call 请求 GET /api/v1/tasks/{task_id}，读取它的直接子项，并 GET /api/v1/tasks/{task_id}/progress。再 GET /api/v1/tasks/{task_id}/attachments，以及各直接子项的附件列表；需要正文时再 GET 单条附件。不要打开附件根目录或共享区原文件。读完再开始拆任务和派活。有实际进展后 POST /api/v1/tasks/{task_id}/progress，正文含 bodyMd，写清做了什么、做到哪一步。没有新进展不要写。子任务有自己的工作进展。只是回答人、没有实际干活时不要写。"
    )
}

fn instruction_needed(conn: &Connection, squad_id: &str, task_id: &str) -> Result<bool, Fail> {
    let found: bool = conn
        .query_row(
            "SELECT EXISTS(
                SELECT 1 FROM squad_room_messages
                WHERE squad_id = ?1 AND content LIKE ?2
             )",
            params![squad_id, format!("%{task_id}%")],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    Ok(!found)
}

fn latest_run_status(conn: &Connection, squad_id: &str) -> Result<Option<String>, Fail> {
    conn.query_row(
        "SELECT status FROM squad_runs WHERE squad_id = ?1 ORDER BY created_at DESC, id DESC LIMIT 1",
        params![squad_id],
        |row| row.get(0),
    )
    .optional()
    .map_err(sql_err)
}

fn bind_board_task(conn: &Connection, task_id: &str, squad_id: &str, squad_name: &str, previous: Option<&str>) -> Result<(), Fail> {
    conn.execute(
        "UPDATE tasks SET squad_id = ?1, agent_id = NULL, updated_at = ?2 WHERE id = ?3",
        params![squad_id, now_iso(), task_id],
    )
    .map_err(sql_err)?;
    if previous != Some(squad_id) {
        crate::store::record_activity(
            conn,
            task_id,
            "updated",
            Some("squad"),
            previous,
            Some(squad_name),
            None,
        )?;
    }
    Ok(())
}

pub fn execute_board_task(conn: &Connection, workspace_id: &str, task_id: &str) -> Result<ExecuteTaskResult, Fail> {
    let (title, bound_squad, column_key) = board_task_state(conn, workspace_id, task_id)?;
    let pm_id = workspace_pm_id(conn, workspace_id)?;
    require_pm_online(conn, workspace_id, &pm_id)?;

    let (squad, created) = if let Some(squad_id) = bound_squad.as_deref() {
        match squad_dto(conn, workspace_id, squad_id) {
            Ok(squad) => {
                require_squad_ready(conn, workspace_id, &squad)?;
                (squad, false)
            }
            Err(err) if err.status == 404 => {
                let name = squad_name_from_title(&title);
                let squad = create_squad(conn, workspace_id, &name, "", &pm_id, &[])?;
                require_squad_ready(conn, workspace_id, &squad)?;
                (squad, true)
            }
            Err(err) => return Err(err),
        }
    } else {
        let name = squad_name_from_title(&title);
        if name.is_empty() {
            return Err(Fail::bad("请填写工作项标题"));
        }
        let squad = create_squad(conn, workspace_id, &name, "", &pm_id, &[])?;
        require_squad_ready(conn, workspace_id, &squad)?;
        (squad, true)
    };

    bind_board_task(conn, task_id, &squad.id, &squad.name, bound_squad.as_deref())?;
    move_board_task_to_doing(conn, workspace_id, task_id, &column_key)?;

    let last_status = latest_run_status(conn, &squad.id)?;
    let launched_new = match last_status.as_deref() {
        None | Some("done") | Some("stopped") => {
            launch(conn, workspace_id, &squad.id, &[])?;
            true
        }
        Some(_) => false,
    };
    if launched_new || created || instruction_needed(conn, &squad.id, task_id)? {
        chat_send(conn, workspace_id, &squad.id, &execute_instruction(task_id))?;
    } else {
        ensure_open_run(conn, workspace_id, &squad.id)?;
        mark_pm_needed(conn, &squad.id)?;
    }
    Ok(ExecuteTaskResult {
        squad_id: squad.id,
        created,
    })
}

pub fn pause_squad(conn: &Connection, workspace_id: &str, squad_id: &str) -> Result<SquadDto, Fail> {
    let squad = squad_dto(conn, workspace_id, squad_id)?;
    if squad.archived {
        return Err(Fail::bad("小队已归档"));
    }
    let now = now_iso();
    conn.execute(
        "UPDATE squads SET paused = 1, updated_at = ?1 WHERE id = ?2 AND workspace_id = ?3",
        params![now, squad_id, workspace_id],
    )
    .map_err(sql_err)?;
    if !squad.paused {
        let run_id = open_run_id(conn, squad_id)?;
        insert_system_event(conn, squad_id, run_id.as_deref(), None, "pause", "小队已暂停", &now)?;
    }
    squad_dto(conn, workspace_id, squad_id)
}

pub fn resume_squad(conn: &Connection, workspace_id: &str, squad_id: &str) -> Result<SquadDto, Fail> {
    let squad = squad_dto(conn, workspace_id, squad_id)?;
    if squad.archived {
        return Err(Fail::bad("小队已归档"));
    }
    let now = now_iso();
    conn.execute(
        "UPDATE squads SET paused = 0, updated_at = ?1 WHERE id = ?2 AND workspace_id = ?3",
        params![now, squad_id, workspace_id],
    )
    .map_err(sql_err)?;
    if squad.paused {
        let run_id = open_run_id(conn, squad_id)?;
        insert_system_event(conn, squad_id, run_id.as_deref(), None, "resume", "小队已继续", &now)?;
    }
    mark_pm_needed(conn, squad_id)?;
    squad_dto(conn, workspace_id, squad_id)
}

fn complete_bound_board_items(conn: &Connection, squad_id: &str, now: &str) -> Result<(), Fail> {
    let workspace_id: String = conn
        .query_row(
            "SELECT workspace_id FROM squads WHERE id = ?1",
            params![squad_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    let done_id = column_id_for_key(conn, &workspace_id, "done")?;
    let mut stmt = conn
        .prepare("SELECT id FROM tasks WHERE squad_id = ?1 AND deleted_at IS NULL")
        .map_err(sql_err)?;
    let ids = stmt
        .query_map(params![squad_id], |row| row.get::<_, String>(0))
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    for task_id in ids {
        let key: String = conn
            .query_row(
                "SELECT c.key FROM tasks t JOIN board_columns c ON c.id = t.column_id WHERE t.id = ?1",
                params![task_id],
                |row| row.get(0),
            )
            .map_err(sql_err)?;
        if key == "done" {
            continue;
        }
        crate::store::move_task(
            conn,
            &task_id,
            crate::store::MoveTask {
                column_id: Some(&done_id),
                parent_id: None,
                sort_order: None,
                theme_id: None,
            },
        )?;
        let _ = now;
    }
    Ok(())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SquadChatView {
    pub squad_id: String,
    pub squad_name: String,
    pub agent_name: String,
    pub phase: String,
    pub input_locked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lock_message: Option<String>,
    pub paused: bool,
    pub chat: crate::chat::ChatView,
    pub messages: Vec<SquadRoomMessageDto>,
    pub roster: SquadRoster,
    pub queued_count: i64,
}

pub fn chat_view(conn: &Connection, workspace_id: &str, squad_id: &str) -> Result<SquadChatView, Fail> {
    let squad = squad_dto(conn, workspace_id, squad_id)?;
    present_chat(conn, workspace_id, &squad)
}

pub fn chat_send(
    conn: &Connection,
    workspace_id: &str,
    squad_id: &str,
    content: &str,
) -> Result<SquadChatView, Fail> {
    chat_send_with(conn, workspace_id, squad_id, content, None)
}

pub fn chat_send_with(
    conn: &Connection,
    workspace_id: &str,
    squad_id: &str,
    content: &str,
    skill_id: Option<&str>,
) -> Result<SquadChatView, Fail> {
    chat_send_files(conn, Path::new("."), workspace_id, squad_id, content, skill_id, &[])
}

pub fn chat_send_files(
    conn: &Connection,
    dir: &Path,
    workspace_id: &str,
    squad_id: &str,
    content: &str,
    skill_id: Option<&str>,
    files: &[IncomingFile],
) -> Result<SquadChatView, Fail> {
    let content = content.trim();
    if content.is_empty() && files.is_empty() {
        return Err(Fail::bad("请填写内容"));
    }
    if content.chars().count() > 8000 {
        return Err(Fail::bad("内容不能超过 8000 字"));
    }
    let squad = squad_dto(conn, workspace_id, squad_id)?;
    if let Some(reason) = chat_block(conn, workspace_id, &squad)? {
        return Err(Fail::bad(reason));
    }
    let mentions = parse_human_mentions(conn, workspace_id, &squad, content)?;
    let now = now_iso();
    let run_id = ensure_open_run(conn, workspace_id, squad_id)?;
    let session = chat_session_id(squad_id);
    let (stored, mut pending_files) = crate::chat::store_incoming_files(dir, &session, files)?;
    let message_id = insert_room_message(
        conn,
        squad_id,
        Some(&run_id),
        None,
        "human",
        None,
        content,
        &mentions,
        None,
        &now,
    )?;
    crate::chat::insert_attachment_rows(conn, &message_id, &stored)?;
    pending_files.keep = true;
    let wake_pm = mentions.iter().any(|item| item.kind == "pm");
    let asked: Vec<_> = mentions.iter().filter(|item| item.kind == "agent").cloned().collect();
    let members = members_of(conn, squad_id)?;
    let skill_for_member = asked.len() == 1 && !wake_pm;
    if wake_pm {
        let mut follow = content.to_string();
        if let Some(line) = skill_focus_line(conn, workspace_id, &squad.pm_agent_id, skill_id)? {
            follow = format!("{line}\n\n{follow}");
        }
        enqueue_pm_turn(conn, squad_id, &follow, &message_id, &now)?;
    }
    for mention in asked {
        let Some(member) = members.iter().find(|item| item.agent_id == mention.id) else {
            return Err(Fail::bad("只有 PM 能拉人"));
        };
        enqueue_ask(
            conn,
            &squad,
            member,
            &message_id,
            content,
            if skill_for_member { skill_id } else { None },
            &now,
        )?;
    }
    let squad = squad_dto(conn, workspace_id, squad_id)?;
    present_chat(conn, workspace_id, &squad)
}

fn squad_turn_attachments(
    conn: &Connection,
    squad_id: &str,
    message_id: Option<&str>,
) -> Result<Vec<crate::chat::ChatAttachmentDto>, Fail> {
    if let Some(message_id) = message_id.map(str::trim).filter(|value| !value.is_empty()) {
        return crate::chat::attachments_for_message(conn, message_id);
    }
    let latest: Option<String> = conn
        .query_row(
            "SELECT id FROM squad_room_messages
             WHERE squad_id = ?1 AND author_kind = 'human'
             ORDER BY created_at DESC, id DESC
             LIMIT 1",
            params![squad_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    match latest {
        Some(id) => crate::chat::attachments_for_message(conn, &id),
        None => Ok(Vec::new()),
    }
}

fn chat_phase(conn: &Connection, squad_id: &str) -> Result<String, Fail> {
    let phase: String = conn
        .query_row(
            "SELECT chat_phase FROM squads WHERE id = ?1",
            params![squad_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    Ok(match phase.as_str() {
        "waiting" | "running" => phase,
        _ => "idle".to_string(),
    })
}

fn chat_block(conn: &Connection, workspace_id: &str, squad: &SquadDto) -> Result<Option<String>, Fail> {
    if squad.archived {
        return Ok(Some("小队已归档".to_string()));
    }
    let runtime_id: String = conn
        .query_row(
            "SELECT runtime_id FROM agents WHERE id = ?1",
            params![squad.pm_agent_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    if runtime_id.trim().is_empty() {
        return Ok(Some("先给 PM 指定运行时".to_string()));
    }
    let runtime = agents::list_runtimes(conn, workspace_id)?
        .into_iter()
        .find(|runtime| runtime.id == runtime_id);
    let Some(runtime) = runtime else {
        return Ok(Some("运行时不在线".to_string()));
    };
    if runtime.status != "online" {
        return Ok(Some("运行时不在线".to_string()));
    }
    if !squad.machine_error.is_empty() {
        return Ok(Some(squad.machine_error.clone()));
    }
    if runtime.daemon_id != squad.daemon_id && !squad.daemon_id.trim().is_empty() {
        return Ok(Some("PM 不在本队执行机上".to_string()));
    }
    Ok(None)
}

fn clip_chars(value: &str, max: usize) -> String {
    value.chars().take(max).collect()
}

fn load_process_events(conn: &Connection, run_id: &str) -> Result<Vec<crate::chat::ChatEventDto>, Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT seq, kind, tool, content FROM squad_events WHERE run_id = ?1 ORDER BY seq",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![run_id], |row| {
            Ok(crate::chat::ChatEventDto {
                seq: row.get(0)?,
                kind: row.get(1)?,
                tool: row.get(2)?,
                content: row.get(3)?,
            })
        })
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    let mut merged = Vec::new();
    for event in rows {
        if let Some(last) = merged.last_mut().filter(|last: &&mut crate::chat::ChatEventDto| {
            last.kind == event.kind
                && matches!(event.kind.as_str(), "text" | "thinking")
                && last.content.len() + event.content.len() <= 8000
        }) {
            last.content.push_str(&event.content);
        } else {
            merged.push(event);
        }
    }
    Ok(merged)
}

fn split_process(events: Vec<crate::chat::ChatEventDto>) -> (String, Vec<crate::chat::ChatEventDto>) {
    let text = events
        .iter()
        .filter(|event| event.kind == "text")
        .map(|event| event.content.as_str())
        .collect::<String>();
    let timeline = events.into_iter().filter(|event| event.kind != "text").collect();
    (text, timeline)
}

fn agent_author(conn: &Connection, squad: &SquadDto, agent_id: &str) -> Result<(String, String), Fail> {
    let name = assignee_name(conn, Some(agent_id))?;
    let role = if agent_id == squad.pm_agent_id { "pm" } else { "member" };
    Ok((name, role.to_string()))
}

struct LiveRun {
    run_id: String,
    agent_id: String,
    started_at: String,
}

fn live_runs(conn: &Connection, squad_id: &str) -> Result<Vec<LiveRun>, Fail> {
    let mut runs = Vec::new();
    let mut turns = conn
        .prepare(
            "SELECT turn.id, turn.agent_id, turn.started_at
             FROM squad_turns turn
             JOIN squad_runs r ON r.id = turn.run_id
             WHERE r.squad_id = ?1 AND turn.status = 'running' AND turn.finished_at IS NULL
             ORDER BY turn.started_at, turn.id",
        )
        .map_err(sql_err)?;
    let turn_rows = turns
        .query_map(params![squad_id], |row| {
            Ok(LiveRun {
                run_id: row.get(0)?,
                agent_id: row.get(1)?,
                started_at: row.get(2)?,
            })
        })
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    runs.extend(turn_rows);
    let mut asks = conn
        .prepare(
            "SELECT id, agent_id, created_at FROM squad_asks
             WHERE squad_id = ?1 AND status = 'running' AND finished_at IS NULL
             ORDER BY created_at, id",
        )
        .map_err(sql_err)?;
    let ask_rows = asks
        .query_map(params![squad_id], |row| {
            Ok(LiveRun {
                run_id: row.get(0)?,
                agent_id: row.get(1)?,
                started_at: row.get(2)?,
            })
        })
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    runs.extend(ask_rows);
    runs.sort_by(|left, right| left.started_at.cmp(&right.started_at).then(left.run_id.cmp(&right.run_id)));
    Ok(runs)
}

fn live_room_messages(conn: &Connection, squad: &SquadDto) -> Result<Vec<SquadRoomMessageDto>, Fail> {
    let mut messages = Vec::new();
    for run in live_runs(conn, &squad.id)? {
        let (author_name, author_role) = agent_author(conn, squad, &run.agent_id)?;
        let (content, timeline) = split_process(load_process_events(conn, &run.run_id)?);
        messages.push(SquadRoomMessageDto {
            id: format!("live:{}", run.run_id),
            author_kind: "agent".to_string(),
            author_name,
            author_role,
            content,
            mentions: Vec::new(),
            event_kind: None,
            created_at: run.started_at,
            run_id: Some(run.run_id),
            running: true,
            attachments: Vec::new(),
            timeline,
        });
    }
    Ok(messages)
}

pub fn append_events(
    conn: &Connection,
    auth: &DaemonAuth,
    run_id: &str,
    events: &[crate::chat::ChatEventInput],
) -> Result<(), Fail> {
    if events.is_empty() {
        return Ok(());
    }
    if events.len() > 40 {
        return Err(Fail::bad("一次上报太多"));
    }
    let turn: Option<(String, String, String, Option<String>)> = conn
        .query_row(
            "SELECT turn.status, turn.daemon_token_id, turn.agent_id, turn.finished_at
             FROM squad_turns turn
             JOIN squad_runs r ON r.id = turn.run_id
             JOIN squads s ON s.id = r.squad_id
             WHERE turn.id = ?1 AND s.workspace_id = ?2",
            params![run_id, auth.workspace_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()
        .map_err(sql_err)?;
    let (squad_id, agent_id, token_id, status, finished_at) = if let Some((status, token_id, agent_id, finished_at)) = turn {
        let squad_id: String = conn
            .query_row(
                "SELECT r.squad_id FROM squad_turns turn JOIN squad_runs r ON r.id = turn.run_id WHERE turn.id = ?1",
                params![run_id],
                |row| row.get(0),
            )
            .map_err(sql_err)?;
        (squad_id, agent_id, token_id, status, finished_at)
    } else {
        let ask: Option<(String, String, Option<String>, String, Option<String>)> = conn
            .query_row(
                "SELECT ask.squad_id, ask.agent_id, ask.daemon_token_id, ask.status, ask.finished_at
                 FROM squad_asks ask
                 JOIN squads s ON s.id = ask.squad_id
                 WHERE ask.id = ?1 AND s.workspace_id = ?2",
                params![run_id, auth.workspace_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
            )
            .optional()
            .map_err(sql_err)?;
        let Some((squad_id, agent_id, token_id, status, finished_at)) = ask else {
            return Err(Fail::not_found("这次答疑不存在"));
        };
        (
            squad_id,
            agent_id,
            token_id.unwrap_or_default(),
            status,
            finished_at,
        )
    };
    if token_id != auth.token_id {
        return Err(Fail::forbidden("只有领走它的本机进程能上报过程"));
    }
    if status != "running" || finished_at.is_some() {
        return Err(Fail::bad("这次运行已经结束"));
    }
    let tx = conn.unchecked_transaction().map_err(sql_err)?;
    let now = now_iso();
    for event in events {
        if event.seq < 0 {
            return Err(Fail::bad("过程序号无效"));
        }
        let kind = event.kind.as_str();
        if !matches!(kind, "thinking" | "text" | "tool_use" | "tool_result" | "error") {
            return Err(Fail::bad("过程类型无效"));
        }
        let tool = event
            .tool
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| clip_chars(value, 80));
        let content = match kind {
            "text" | "thinking" => clip_chars(&event.content, 8000),
            _ => clip_chars(event.content.trim(), 8000),
        };
        let input_json = event
            .input_json
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| clip_chars(value, 4000));
        tx.execute(
            "INSERT OR IGNORE INTO squad_events (
                id, squad_id, run_id, agent_id, seq, kind, tool, content, input_json, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                format!("{run_id}:{}", event.seq),
                squad_id,
                run_id,
                agent_id,
                event.seq,
                kind,
                tool,
                content,
                input_json,
                now
            ],
        )
        .map_err(sql_err)?;
    }
    tx.commit().map_err(sql_err)?;
    Ok(())
}

fn room_messages(conn: &Connection, squad: &SquadDto) -> Result<Vec<SquadRoomMessageDto>, Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT id, author_kind, author_agent_id, content, mentions_json, event_kind, process_run_id, created_at
             FROM squad_room_messages
             WHERE squad_id = ?1 ORDER BY created_at, id",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![squad.id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, String>(7)?,
            ))
        })
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    let mut messages = Vec::new();
    for (id, author_kind, author_agent_id, content, mentions_json, event_kind, process_run_id, created_at) in rows {
        let (author_name, author_role) = match author_kind.as_str() {
            "human" => (HUMAN_AUTHOR_NAME.to_string(), "human".to_string()),
            "system" => ("系统".to_string(), "system".to_string()),
            _ => {
                let agent_id = author_agent_id.clone().unwrap_or_default();
                agent_author(conn, squad, &agent_id)?
            }
        };
        let timeline = if let Some(process_run_id) = process_run_id.as_deref().filter(|value| !value.is_empty()) {
            split_process(load_process_events(conn, process_run_id)?).1
        } else {
            Vec::new()
        };
        messages.push(SquadRoomMessageDto {
            id,
            author_kind,
            author_name,
            author_role,
            content,
            mentions: parse_mentions_json(&mentions_json),
            event_kind: event_kind.filter(|value| !value.is_empty()),
            created_at,
            run_id: process_run_id.filter(|value| !value.is_empty()),
            running: false,
            attachments: Vec::new(),
            timeline,
        });
    }
    messages.extend(live_room_messages(conn, squad)?);
    let grouped = crate::chat::load_attachments_for_squad(conn, &squad.id)?;
    for message in &mut messages {
        if let Some(items) = grouped.get(&message.id) {
            message.attachments = items.clone();
        }
    }
    Ok(messages)
}

fn room_roster(conn: &Connection, squad: &SquadDto) -> Result<SquadRoster, Fail> {
    let members = members_of(conn, &squad.id)?;
    let mut roster_members = Vec::new();
    for member in members {
        roster_members.push(SquadRosterPerson {
            status: roster_status(conn, &squad.id, &member.agent_id, false)?,
            agent_id: member.agent_id,
            name: member.name,
            role: member.role,
        });
    }
    Ok(SquadRoster {
        pm: SquadRosterPerson {
            agent_id: squad.pm_agent_id.clone(),
            name: squad.pm_name.clone(),
            role: "PM".to_string(),
            status: roster_status(conn, &squad.id, &squad.pm_agent_id, true)?,
        },
        members: roster_members,
    })
}

fn room_busy(conn: &Connection, squad_id: &str) -> Result<bool, Fail> {
    conn.query_row(
        "SELECT EXISTS(
            SELECT 1 FROM squad_asks WHERE squad_id = ?1 AND status IN ('queued', 'running')
            UNION ALL
            SELECT 1 FROM squad_turns turn
            JOIN squad_runs r ON r.id = turn.run_id
            WHERE r.squad_id = ?1 AND turn.status = 'running' AND turn.finished_at IS NULL
         )",
        params![squad_id],
        |row| row.get(0),
    )
    .map_err(sql_err)
}

fn present_chat(conn: &Connection, workspace_id: &str, squad: &SquadDto) -> Result<SquadChatView, Fail> {
    let reason = chat_block(conn, workspace_id, squad)?;
    let mut phase = chat_phase(conn, &squad.id)?;
    if phase == "idle" && room_busy(conn, &squad.id)? {
        phase = "running".to_string();
    }
    let room = room_messages(conn, squad)?;
    let roster = room_roster(conn, squad)?;
    let session = chat_session_id(&squad.id);
    let messages = room
        .iter()
        .map(|message| crate::chat::ChatMessageDto {
            id: message.id.clone(),
            role: if message.author_kind == "human" {
                "user".to_string()
            } else {
                "assistant".to_string()
            },
            content: message.content.clone(),
            created_at: message.created_at.clone(),
            skill_name: None,
            attachments: message.attachments.clone(),
            run_id: message.run_id.clone(),
            timeline: message.timeline.clone(),
        })
        .collect();
    let runtime_id: String = conn
        .query_row(
            "SELECT runtime_id FROM agents WHERE id = ?1",
            params![squad.pm_agent_id],
            |row| row.get(0),
        )
        .unwrap_or_default();
    let runtime = agents::list_runtimes(conn, workspace_id)?
        .into_iter()
        .find(|runtime| runtime.id == runtime_id);
    let queued_count = {
        let pending: Option<String> = conn
            .query_row(
                "SELECT chat_pending_turns FROM squads WHERE id = ?1",
                params![squad.id],
                |row| row.get(0),
            )
            .optional()
            .map_err(sql_err)?
            .flatten();
        crate::chat_queue::queued_count(pending.as_deref())
    };
    Ok(SquadChatView {
        squad_id: squad.id.clone(),
        squad_name: squad.name.clone(),
        agent_name: squad.pm_name.clone(),
        phase: phase.clone(),
        input_locked: reason.is_some(),
        lock_message: reason,
        paused: squad.paused,
        messages: room,
        roster,
        queued_count,
        chat: crate::chat::ChatView {
            id: session,
            phase,
            agent: Some(crate::chat::ChatAgentDto {
                id: squad.pm_agent_id.clone(),
                name: squad.pm_name.clone(),
                runtime_id,
                runtime_status: if runtime.as_ref().is_some_and(|runtime| runtime.status == "online") {
                    "online".to_string()
                } else {
                    "offline".to_string()
                },
            }),
            messages,
            run: None,
            timeline: None,
            queued_count,
        },
    })
}

fn complete_board_task(conn: &Connection, squad_task_id: &str, now: &str) -> Result<(), Fail> {
    let board_task_id: Option<String> = conn
        .query_row(
            "SELECT board_task_id FROM squad_tasks WHERE id = ?1",
            params![squad_task_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?
        .flatten();
    let Some(board_task_id) = board_task_id.filter(|value| !value.is_empty()) else {
        return Ok(());
    };
    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT t.project_id, c.key
             FROM tasks t
             JOIN board_columns c ON c.id = t.column_id
             WHERE t.id = ?1 AND t.deleted_at IS NULL",
            params![board_task_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(sql_err)?;
    let Some((_project_id, prev_key)) = row else {
        return Ok(());
    };
    let done_id: String = conn
        .query_row(
            "SELECT c.id FROM tasks t
             JOIN projects p ON p.id = t.project_id
             JOIN board_columns c ON c.workspace_id = p.workspace_id AND c.key = 'done'
             WHERE t.id = ?1",
            params![board_task_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    conn.execute(
        "UPDATE tasks SET column_id = ?1, completed_at = ?2, task_type = 'agent', updated_at = ?2 WHERE id = ?3",
        params![done_id, now, board_task_id],
    )
    .map_err(sql_err)?;
    if prev_key != "done" {
        crate::store::record_activity(
            conn,
            &board_task_id,
            "moved",
            Some("status"),
            Some(&prev_key),
            Some("done"),
            None,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::{self, DaemonAuth, RuntimeInput};
    use crate::auth::{self, new_id};
    use crate::db;
    use crate::store::{self, CreateTask};
    use rusqlite::params;

    fn temp_db() -> db::Db {
        let path = std::env::temp_dir().join(format!("goosefs-squad-{}.sqlite", new_id()));
        let _ = std::fs::remove_file(&path);
        db::open(path.to_str().unwrap()).expect("open")
    }

    struct Bench {
        db: db::Db,
        auth: DaemonAuth,
        pm_id: String,
        member_id: String,
    }

    fn bench() -> Bench {
        let db = temp_db();
        let workspace = db.workspace_id.clone();
        let uid: String = db
            .conn
            .query_row("SELECT id FROM users WHERE account = 'demo'", [], |row| row.get(0))
            .unwrap();
        let (token, token_id) = auth::issue_daemon_token(&db.conn, &uid).unwrap();
        assert!(token.starts_with("gfs_"));
        let auth = DaemonAuth {
            token_id,
            user_id: uid,
            workspace_id: workspace.clone(),
        };
        let runtimes = agents::register(
            &db.conn,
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
        let pm = agents::create_agent(&db.conn, &workspace, "经理", &runtimes[0].id, "只调度").unwrap();
        let member = agents::create_agent(&db.conn, &workspace, "阿宁", &runtimes[0].id, "写代码").unwrap();
        Bench {
            db,
            auth,
            pm_id: pm.id,
            member_id: member.id,
        }
    }

    fn squad_with_member(bench: &Bench) -> SquadDto {
        create_squad(
            &bench.db.conn,
            &bench.db.workspace_id,
            "接口小队",
            "修接口",
            &bench.pm_id,
            &[MemberInput {
                agent_id: bench.member_id.clone(),
                role: "改后端".to_string(),
            }],
        )
        .unwrap()
    }

    #[test]
    fn standby_claims_nothing_until_a_task_wakes_the_pm() {
        let mut bench = bench();
        let squad = squad_with_member(&bench);
        let run = launch(&bench.db.conn, &bench.db.workspace_id, &squad.id, &[]).unwrap();
        assert_eq!(run.status, "standby");
        assert!(run.tasks.is_empty());
        assert!(agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().is_none());
        let run = add_task(&bench.db.conn, &bench.db.workspace_id, &run.id, "修接口", "补超时").unwrap();
        assert_eq!(run.status, "running");
        let claimed = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert_eq!(claimed.kind, "squad");
        assert_eq!(claimed.agent_id, bench.pm_id);
        assert!(claimed.task_id.starts_with("pm-"));
        assert!(claimed.work_path.is_empty());
        assert!(claimed.prompt.contains("只调度和验收"));
        assert!(claimed.prompt.contains("阿宁"));
        assert!(claimed.prompt.contains("修接口"));
        assert!(claimed.prompt.contains("背景："));
        assert_eq!(claimed.squad_id, squad.id);
        assert!(!claimed.resume);
    }

    #[test]
    fn pm_dispatches_member_then_accepts() {
        let mut bench = bench();
        let squad = squad_with_member(&bench);
        let run = launch(
            &bench.db.conn,
            &bench.db.workspace_id,
            &squad.id,
            &[TaskInput {
                title: "修接口".to_string(),
                description: "补超时".to_string(),
            }],
        )
        .unwrap();
        let pm = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        agents::finish(
            &bench.db.conn,
            &bench.auth,
            &pm.task_id,
            &pm.run_id,
            true,
            "派给：阿宁\n任务：修接口\n背景：接口超时，先补测试\n安排：先补测试",
        )
        .unwrap();
        let member = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert_eq!(member.agent_id, bench.member_id);
        assert_eq!(member.kind, "squad");
        assert!(!member.task_id.starts_with("pm-"));
        assert!(member.prompt.contains("先补测试"));
        assert!(member.prompt.contains("接口超时，先补测试"));
        assert!(member.prompt.contains("接口小队"));
        assert!(member.prompt.contains("不要自行改派"));
        assert_eq!(member.squad_id, squad.id);
        assert!(member.share_files.iter().any(|file| file.path == "说明.md"));
        assert!(member.session_id.is_empty());
        assert!(agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().is_none());
        agents::finish(&bench.db.conn, &bench.auth, &member.task_id, &member.run_id, true, "超时已补上").unwrap();
        let again = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert_eq!(again.agent_id, bench.pm_id);
        assert!(again.prompt.contains("待验收"));
        assert!(again.prompt.contains("超时已补上"));
        agents::finish(&bench.db.conn, &bench.auth, &again.task_id, &again.run_id, true, "验收通过：修接口").unwrap();
        let done = get_run(&bench.db.conn, &bench.db.workspace_id, &run.id).unwrap();
        assert_eq!(done.status, "done");
        assert_eq!(done.tasks[0].status, "accepted");
        assert!(agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().is_none());
    }

    #[test]
    fn bad_member_empty_title_and_second_launch_are_rejected() {
        let mut bench = bench();
        let workspace = bench.db.workspace_id.clone();
        let chat = agents::create_agent(&bench.db.conn, &workspace, "聊天框", &runtime_id(&bench), "调度").unwrap();
        let err = create_squad(&bench.db.conn, &workspace, "坏小队", "", &chat.id, &[]).unwrap_err();
        assert_eq!(err.message, RESERVED_MESSAGE);
        let squad = squad_with_member(&bench);
        let err = launch(
            &bench.db.conn,
            &workspace,
            &squad.id,
            &[TaskInput {
                title: "  ".to_string(),
                description: String::new(),
            }],
        )
        .unwrap_err();
        assert_eq!(err.message, "请填写任务标题");
        let err = launch(
            &bench.db.conn,
            &workspace,
            &squad.id,
            &[
                TaskInput {
                    title: "修接口".to_string(),
                    description: String::new(),
                },
                TaskInput {
                    title: "修接口".to_string(),
                    description: String::new(),
                },
            ],
        )
        .unwrap_err();
        assert_eq!(err.message, "同一次运行里不能有重名任务");
        let run = launch(&bench.db.conn, &workspace, &squad.id, &[]).unwrap();
        let err = launch(&bench.db.conn, &workspace, &squad.id, &[]).unwrap_err();
        assert_eq!(err.message, "还有未结束的运行，不能再拉起");
        let run = add_task(&bench.db.conn, &workspace, &run.id, "修接口", "").unwrap();
        let pm = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        agents::finish(
            &bench.db.conn,
            &bench.auth,
            &pm.task_id,
            &pm.run_id,
            true,
            "派给：路人\n任务：修接口\n背景：接口超时\n安排：做一下",
        )
        .unwrap();
        let after = get_run(&bench.db.conn, &workspace, &run.id).unwrap();
        assert_eq!(after.tasks[0].status, "queued");
        assert!(after.messages[0].body.contains("「路人」不是本小队成员"));
        add_member(&bench.db.conn, &workspace, &squad.id, &bench.pm_id, "兼任").unwrap();
        let pm = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert_eq!(pm.agent_id, bench.pm_id);
        agents::finish(
            &bench.db.conn,
            &bench.auth,
            &pm.task_id,
            &pm.run_id,
            true,
            "派给：经理\n任务：修接口\n背景：接口超时\n安排：自己做",
        )
        .unwrap();
        let after = get_run(&bench.db.conn, &workspace, &run.id).unwrap();
        assert_eq!(after.tasks[0].status, "queued");
        assert!(after.messages.last().unwrap().body.contains("不能把实现任务派给 PM"));
        stop_run(&bench.db.conn, &workspace, &run.id).unwrap();
        assert!(agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().is_none());
        patch_squad(
            &bench.db.conn,
            &workspace,
            &squad.id,
            SquadPatch {
                name: None,
                description: None,
                pm_agent_id: None,
                archived: Some(true),
                daemon_id: None,
                main_project_id: None,
            },
        )
        .unwrap();
        let err = launch(&bench.db.conn, &workspace, &squad.id, &[]).unwrap_err();
        assert_eq!(err.message, "已归档的小队不能拉起");
    }

    #[test]
    fn board_work_is_not_claimed_when_the_squad_is_standing_by() {
        let mut bench = bench();
        let squad = squad_with_member(&bench);
        launch(&bench.db.conn, &bench.db.workspace_id, &squad.id, &[]).unwrap();
        let project_id: String = bench
            .db
            .conn
            .query_row(
                "SELECT id FROM projects WHERE workspace_id = ?1 AND slug = 'alpha'",
                params![bench.db.workspace_id],
                |row| row.get(0),
            )
            .unwrap();
        let todo: String = bench
            .db
            .conn
            .query_row(
                "SELECT id FROM board_columns WHERE workspace_id = ?1 AND key = 'todo'",
                params![bench.db.workspace_id],
                |row| row.get(0),
            )
            .unwrap();
        let task = store::create_task(
            &bench.db.conn,
            &project_id,
            &todo,
            CreateTask {
                title: "看板上的事",
                column_id: Some(&todo),
                parent_id: None,
                priority: None,
                label_ids: &[],
                start_at: None,
                due_at: None,
                description_md: Some("描述"),
                agent_id: Some(&bench.member_id),
                squad_id: None,
                theme_id: None,
            },
        )
        .unwrap();
        assert!(task.agent_id.is_none());
        assert!(agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().is_none());
        let column: String = bench
            .db
            .conn
            .query_row(
                "SELECT c.key FROM tasks t JOIN board_columns c ON c.id = t.column_id WHERE t.id = ?1",
                params![task.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(column, "todo");
    }

    #[test]
    fn missing_background_is_rejected_and_blocked_wakes_the_pm() {
        let mut bench = bench();
        let squad = squad_with_member(&bench);
        let run = launch(
            &bench.db.conn,
            &bench.db.workspace_id,
            &squad.id,
            &[TaskInput {
                title: "修接口".to_string(),
                description: "补超时".to_string(),
            }],
        )
        .unwrap();
        let pm = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        agents::record_acp(&bench.db.conn, &bench.db.workspace_id, &bench.pm_id, Some("pm-sess"), 1).unwrap();
        agents::record_acp(&bench.db.conn, &bench.db.workspace_id, &bench.pm_id, Some("pm-sess"), 0).unwrap();
        agents::finish(
            &bench.db.conn,
            &bench.auth,
            &pm.task_id,
            &pm.run_id,
            true,
            "派给：阿宁\n任务：修接口\n安排：先补测试",
        )
        .unwrap();
        let after = get_run(&bench.db.conn, &bench.db.workspace_id, &run.id).unwrap();
        assert_eq!(after.tasks[0].status, "queued");
        assert!(after.messages.last().unwrap().body.contains("派出缺少背景"));
        let pm = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        agents::finish(
            &bench.db.conn,
            &bench.auth,
            &pm.task_id,
            &pm.run_id,
            true,
            "派给：阿宁\n任务：修接口\n背景：接口超时\n安排：先补测试",
        )
        .unwrap();
        let member = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        agents::record_acp(
            &bench.db.conn,
            &bench.db.workspace_id,
            &bench.member_id,
            Some("member-sess"),
            1,
        )
        .unwrap();
        agents::record_acp(
            &bench.db.conn,
            &bench.db.workspace_id,
            &bench.member_id,
            Some("member-sess"),
            0,
        )
        .unwrap();
        agents::finish(
            &bench.db.conn,
            &bench.auth,
            &member.task_id,
            &member.run_id,
            true,
            "缺前置：还没有超时阈值",
        )
        .unwrap();
        let after = get_run(&bench.db.conn, &bench.db.workspace_id, &run.id).unwrap();
        assert_eq!(after.tasks[0].status, "blocked");
        let pm = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert_eq!(pm.agent_id, bench.pm_id);
        assert!(pm.resume);
        assert!(pm.prompt.contains("缺前置"));
        assert!(pm.prompt.contains("还没有超时阈值"));
        agents::finish(
            &bench.db.conn,
            &bench.auth,
            &pm.task_id,
            &pm.run_id,
            true,
            "派给：阿宁\n任务：修接口\n背景：超时阈值是 3 秒\n安排：按 3 秒补超时",
        )
        .unwrap();
        let member = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert!(member.resume);
        assert!(member.prompt.contains("超时阈值是 3 秒"));
        let again = get_run(&bench.db.conn, &bench.db.workspace_id, &run.id).unwrap();
        assert_eq!(again.tasks[0].background, "超时阈值是 3 秒");
    }

    #[test]
    fn sessions_stay_inside_one_squad_and_share_upload_is_ignored() {
        let mut bench = bench();
        let first = squad_with_member(&bench);
        let second = create_squad(
            &bench.db.conn,
            &bench.db.workspace_id,
            "另一小队",
            "别的事",
            &bench.pm_id,
            &[MemberInput {
                agent_id: bench.member_id.clone(),
                role: String::new(),
            }],
        )
        .unwrap();
        let run = launch(
            &bench.db.conn,
            &bench.db.workspace_id,
            &first.id,
            &[TaskInput {
                title: "修接口".to_string(),
                description: String::new(),
            }],
        )
        .unwrap();
        let pm = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert!(pm.session_id.is_empty());
        assert!(!pm.resume);
        agents::record_acp(
            &bench.db.conn,
            &bench.db.workspace_id,
            &bench.pm_id,
            Some("squad-pm-1"),
            1,
        )
        .unwrap();
        agents::record_acp(&bench.db.conn, &bench.db.workspace_id, &bench.pm_id, Some("squad-pm-1"), 0).unwrap();
        let first_session = "squad-pm-1".to_string();
        agents::finish(
            &bench.db.conn,
            &bench.auth,
            &pm.task_id,
            &pm.run_id,
            true,
            "派给：阿宁\n任务：修接口\n背景：接口超时\n安排：先补测试",
        )
        .unwrap();
        let member = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert!(member.session_id.is_empty());
        agents::record_acp(
            &bench.db.conn,
            &bench.db.workspace_id,
            &bench.member_id,
            Some("squad-member-1"),
            1,
        )
        .unwrap();
        agents::record_acp(
            &bench.db.conn,
            &bench.db.workspace_id,
            &bench.member_id,
            Some("squad-member-1"),
            0,
        )
        .unwrap();
        let member_session = "squad-member-1".to_string();
        agents::finish_with_share(
            &bench.db.conn,
            &bench.auth,
            &member.task_id,
            &member.run_id,
            true,
            "超时已补上",
            &[ShareFile {
                path: "笔记.md".to_string(),
                body: "阈值 3 秒".to_string(),
            }],
        )
        .unwrap();
        let squad = get_squad(&bench.db.conn, &bench.db.workspace_id, &first.id).unwrap();
        assert!(!squad.share_files.iter().any(|file| file.path == "笔记.md"));
        assert_eq!(squad.daemon_id, "machine-1");
        let pm = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert_eq!(pm.session_id, first_session);
        assert!(pm.resume);
        agents::finish(&bench.db.conn, &bench.auth, &pm.task_id, &pm.run_id, true, "验收通过：修接口").unwrap();
        stop_run(&bench.db.conn, &bench.db.workspace_id, &run.id).ok();
        let other = launch(
            &bench.db.conn,
            &bench.db.workspace_id,
            &second.id,
            &[TaskInput {
                title: "另一件事".to_string(),
                description: String::new(),
            }],
        )
        .unwrap();
        let other_pm = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert_eq!(other_pm.squad_id, second.id);
        assert!(other_pm.session_id.is_empty());
        assert!(!other_pm.resume);
        let _ = other;
        let _ = member_session;
    }

    #[test]
    fn builtin_pm_is_locked_and_has_no_runtime() {
        let db = temp_db();
        let workspace = &db.workspace_id;
        let pm = agents::list_agents(&db.conn, workspace)
            .unwrap()
            .into_iter()
            .find(|agent| agent.name == PM_AGENT_NAME)
            .expect("builtin pm");
        assert!(pm.runtime_id.is_empty());
        assert_eq!(pm.description, PM_AGENT_DESCRIPTION);
        match agents::patch_agent(&db.conn, workspace, &pm.id, Some("别的名字"), None, None, None, None) {
            Err(err) => assert!(err.message.contains("名字不能改")),
            Ok(_) => panic!("改名应被拒绝"),
        }
        match agents::patch_agent(&db.conn, workspace, &pm.id, None, None, Some(true), None, None) {
            Err(err) => assert!(err.message.contains("不能删除")),
            Ok(_) => panic!("删除应被拒绝"),
        }
        let updated = agents::patch_agent(
            &db.conn,
            workspace,
            &pm.id,
            None,
            None,
            None,
            Some("只调度，并写清验收标准。"),
            None,
        )
        .unwrap();
        assert_eq!(updated.description, "只调度，并写清验收标准。");
        match agents::create_agent(&db.conn, workspace, PM_AGENT_NAME, "missing", "") {
            Err(err) => assert!(err.message.contains("留给工作台")),
            Ok(_) => panic!("重名应被拒绝"),
        }
        let project_id: String = db
            .conn
            .query_row("SELECT id FROM projects WHERE name = 'Alpha'", [], |row| row.get(0))
            .unwrap();
        assert!(agents::validate_agent_for_project(&db.conn, &project_id, &pm.id).is_err());
    }

    #[test]
    fn chat_wakes_the_pm_and_pm_can_recruit_and_create_a_task() {
        let mut bench = bench();
        let squad = create_squad(
            &bench.db.conn,
            &bench.db.workspace_id,
            "聊天小队",
            "口头交代",
            &bench.pm_id,
            &[],
        )
        .unwrap();
        let view = chat_send(&bench.db.conn, &bench.db.workspace_id, &squad.id, "把阿宁拉进来，修一下登录").unwrap();
        assert_eq!(view.phase, "waiting");
        assert_eq!(view.chat.messages.len(), 1);
        let pm = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert_eq!(pm.agent_id, bench.pm_id);
        assert!(pm.prompt.contains("人刚才说"));
        assert!(pm.prompt.contains("阿宁"));
        agents::finish(
            &bench.db.conn,
            &bench.auth,
            &pm.task_id,
            &pm.run_id,
            true,
            "加入：阿宁\n角色：改前端\n新建任务：修登录\n描述：补超时\n派给：阿宁\n任务：修登录\n背景：登录超时\n安排：先补测试",
        )
        .unwrap();
        let after = get_squad(&bench.db.conn, &bench.db.workspace_id, &squad.id).unwrap();
        assert_eq!(after.members.len(), 1);
        assert_eq!(after.members[0].name, "阿宁");
        let run = get_run(&bench.db.conn, &bench.db.workspace_id, &after.open_run.unwrap().id).unwrap();
        assert_eq!(run.tasks[0].title, "修登录");
        assert_eq!(run.tasks[0].status, "assigned");
        let chat = chat_view(&bench.db.conn, &bench.db.workspace_id, &squad.id).unwrap();
        assert_eq!(chat.phase, "idle");
        assert!(chat.chat.messages.iter().any(|message| message.role == "assistant"));
        let member = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert_eq!(member.agent_id, bench.member_id);
    }

    #[test]
    fn board_card_handed_to_squad_wakes_the_pm_and_accept_finishes_the_card() {
        let mut bench = bench();
        let squad = squad_with_member(&bench);
        let project_id: String = bench
            .db
            .conn
            .query_row(
                "SELECT id FROM projects WHERE workspace_id = ?1 AND slug = 'alpha'",
                params![bench.db.workspace_id],
                |row| row.get(0),
            )
            .unwrap();
        let todo: String = bench
            .db
            .conn
            .query_row(
                "SELECT id FROM board_columns WHERE workspace_id = ?1 AND key = 'todo'",
                params![bench.db.workspace_id],
                |row| row.get(0),
            )
            .unwrap();
        let task = store::create_task(
            &bench.db.conn,
            &project_id,
            &todo,
            CreateTask {
                title: "卡片上的事",
                column_id: Some(&todo),
                parent_id: None,
                priority: None,
                label_ids: &[],
                start_at: None,
                due_at: None,
                description_md: Some("交给小队"),
                agent_id: None,
                squad_id: Some(&squad.id),
                theme_id: None,
            },
        )
        .unwrap();
        assert!(task.squad_id.is_none());
        set_task_squad(&bench.db.conn, &task.id, Some(&squad.id)).unwrap();
        let task = store::get_task(&bench.db.conn, &task.id).unwrap().unwrap();
        assert_eq!(task.squad_id.as_deref(), Some(squad.id.as_str()));
        let pm = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert_eq!(pm.agent_id, bench.pm_id);
        assert!(pm.prompt.contains("卡片上的事"));
        agents::finish(
            &bench.db.conn,
            &bench.auth,
            &pm.task_id,
            &pm.run_id,
            true,
            "派给：阿宁\n任务：卡片上的事\n背景：看板上的卡片\n安排：做完",
        )
        .unwrap();
        let member = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        agents::finish(&bench.db.conn, &bench.auth, &member.task_id, &member.run_id, true, "做完了").unwrap();
        let pm = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        agents::finish(&bench.db.conn, &bench.auth, &pm.task_id, &pm.run_id, true, "验收通过：卡片上的事").unwrap();
        let done = store::get_task(&bench.db.conn, &task.id).unwrap().unwrap();
        let key: String = bench
            .db
            .conn
            .query_row(
                "SELECT key FROM board_columns WHERE id = ?1",
                params![done.column_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(key, "done");
    }

    fn runtime_id(bench: &Bench) -> String {
        bench
            .db
            .conn
            .query_row(
                "SELECT runtime_id FROM agents WHERE id = ?1",
                params![bench.pm_id],
                |row| row.get(0),
            )
            .unwrap()
    }

    #[test]
    fn squad_chat_queues_while_the_pm_is_busy() {
        let mut bench = bench();
        let squad = create_squad(
            &bench.db.conn,
            &bench.db.workspace_id,
            "排队小队",
            "口头交代",
            &bench.pm_id,
            &[],
        )
        .unwrap();
        chat_send(&bench.db.conn, &bench.db.workspace_id, &squad.id, "第一句").unwrap();
        let queued = chat_send(&bench.db.conn, &bench.db.workspace_id, &squad.id, "第二句").unwrap();
        assert_eq!(queued.chat.queued_count, 1);
        assert!(!queued.input_locked);
        let first = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert!(first.prompt.contains("第一句"));
        let during = chat_send(&bench.db.conn, &bench.db.workspace_id, &squad.id, "第三句").unwrap();
        assert_eq!(during.chat.queued_count, 2);
        agents::finish(&bench.db.conn, &bench.auth, &first.task_id, &first.run_id, true, "先回第一句").unwrap();
        let second = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert!(second.prompt.contains("第二句"));
        agents::finish(&bench.db.conn, &bench.auth, &second.task_id, &second.run_id, true, "再回第二句").unwrap();
        let third = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert!(third.prompt.contains("第三句"));
    }

    #[test]
    fn busy_member_still_receives_work_and_other_members_run_in_parallel() {
        let mut bench = bench();
        let runtime_id: String = bench
            .db
            .conn
            .query_row(
                "SELECT runtime_id FROM agents WHERE id = ?1",
                params![bench.member_id],
                |row| row.get(0),
            )
            .unwrap();
        let other = agents::create_agent(&bench.db.conn, &bench.db.workspace_id, "阿北", &runtime_id, "写测试")
            .unwrap();
        let squad = create_squad(
            &bench.db.conn,
            &bench.db.workspace_id,
            "并行小队",
            "两个人",
            &bench.pm_id,
            &[
                MemberInput {
                    agent_id: bench.member_id.clone(),
                    role: "改后端".to_string(),
                },
                MemberInput {
                    agent_id: other.id.clone(),
                    role: "写测试".to_string(),
                },
            ],
        )
        .unwrap();
        let run = launch(
            &bench.db.conn,
            &bench.db.workspace_id,
            &squad.id,
            &[
                TaskInput {
                    title: "修接口".to_string(),
                    description: String::new(),
                },
                TaskInput {
                    title: "补测试".to_string(),
                    description: String::new(),
                },
                TaskInput {
                    title: "再改一处".to_string(),
                    description: String::new(),
                },
            ],
        )
        .unwrap();
        let pm = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        agents::finish(
            &bench.db.conn,
            &bench.auth,
            &pm.task_id,
            &pm.run_id,
            true,
            "派给：阿宁\n任务：修接口\n背景：接口超时\n安排：先补超时\n派给：阿北\n任务：补测试\n背景：接口要测\n安排：补用例\n派给：阿宁\n任务：再改一处\n背景：还有一处\n安排：顺手改",
        )
        .unwrap();
        let after = get_run(&bench.db.conn, &bench.db.workspace_id, &run.id).unwrap();
        assert_eq!(
            after.tasks.iter().filter(|task| task.status == "assigned").count(),
            3
        );
        let first = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert_eq!(first.kind, "squad");
        let second = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert_eq!(second.kind, "squad");
        assert_ne!(first.agent_id, second.agent_id);
        assert!(agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().is_none());
        let busy_agent = first.agent_id.clone();
        agents::finish(&bench.db.conn, &bench.auth, &first.task_id, &first.run_id, true, "先做完一件").unwrap();
        let next = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert_eq!(next.agent_id, busy_agent);
        agents::record_acp(
            &bench.db.conn,
            &bench.db.workspace_id,
            &next.agent_id,
            Some("member-sess"),
            1,
        )
        .unwrap();
        let stored: String = bench
            .db
            .conn
            .query_row(
                "SELECT session_id FROM squad_sessions WHERE squad_id = ?1 AND agent_id = ?2",
                params![squad.id, next.agent_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored, "member-sess");
        let agent_session: Option<String> = bench
            .db
            .conn
            .query_row(
                "SELECT acp_session_id FROM agents WHERE id = ?1",
                params![next.agent_id],
                |row| row.get(0),
            )
            .unwrap();
        assert!(agent_session.unwrap_or_default().is_empty());
    }

    #[test]
    fn unschedulable_agent_cannot_be_recruited_or_dispatched() {
        let mut bench = bench();
        agents::patch_agent(
            &bench.db.conn,
            &bench.db.workspace_id,
            &bench.member_id,
            None,
            None,
            None,
            None,
            Some(false),
        )
        .unwrap();
        let squad = create_squad(
            &bench.db.conn,
            &bench.db.workspace_id,
            "调度开关",
            "口头交代",
            &bench.pm_id,
            &[],
        )
        .unwrap();
        let err = add_member(
            &bench.db.conn,
            &bench.db.workspace_id,
            &squad.id,
            &bench.member_id,
            "",
        )
        .unwrap_err();
        assert!(err.message.contains("不允许 PM 调度"));

        chat_send(&bench.db.conn, &bench.db.workspace_id, &squad.id, "把阿宁拉进来").unwrap();
        let pm = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert!(!pm.prompt.contains("- 阿宁"));
        agents::finish(
            &bench.db.conn,
            &bench.auth,
            &pm.task_id,
            &pm.run_id,
            true,
            "加入：阿宁",
        )
        .unwrap();
        let after = get_squad(&bench.db.conn, &bench.db.workspace_id, &squad.id).unwrap();
        assert!(after.members.is_empty());
        let chat = chat_view(&bench.db.conn, &bench.db.workspace_id, &squad.id).unwrap();
        assert!(chat.chat.messages.iter().any(|message| message.content.contains("不允许 PM 调度")));

        agents::patch_agent(
            &bench.db.conn,
            &bench.db.workspace_id,
            &bench.member_id,
            None,
            None,
            None,
            None,
            Some(true),
        )
        .unwrap();
        add_member(
            &bench.db.conn,
            &bench.db.workspace_id,
            &squad.id,
            &bench.member_id,
            "写代码",
        )
        .unwrap();
        agents::patch_agent(
            &bench.db.conn,
            &bench.db.workspace_id,
            &bench.member_id,
            None,
            None,
            None,
            None,
            Some(false),
        )
        .unwrap();
        chat_send(&bench.db.conn, &bench.db.workspace_id, &squad.id, "给阿宁派一件事").unwrap();
        let pm = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert!(pm.prompt.contains("不可调度"));
        agents::finish(
            &bench.db.conn,
            &bench.auth,
            &pm.task_id,
            &pm.run_id,
            true,
            "新建任务：补测试\n派给：阿宁\n任务：补测试\n背景：已有成员\n安排：写测试",
        )
        .unwrap();
        let run = get_run(
            &bench.db.conn,
            &bench.db.workspace_id,
            &get_squad(&bench.db.conn, &bench.db.workspace_id, &squad.id)
                .unwrap()
                .open_run
                .unwrap()
                .id,
        )
        .unwrap();
        assert!(run.tasks.iter().all(|task| task.status != "assigned"));
    }

    #[test]
    fn members_must_share_the_squad_machine() {
        let bench = bench();
        let squad = create_squad(
            &bench.db.conn,
            &bench.db.workspace_id,
            "同机小队",
            "",
            &bench.pm_id,
            &[],
        )
        .unwrap();
        assert_eq!(squad.daemon_id, "machine-1");
        let other = agents::register(
            &bench.db.conn,
            &bench.auth,
            "machine-2",
            "另一台",
            &[RuntimeInput {
                provider: "codebuddy",
                name: "codebuddy",
                version: "1",
            }],
        )
        .unwrap();
        let outsider = agents::create_agent(
            &bench.db.conn,
            &bench.db.workspace_id,
            "外机",
            &other[0].id,
            "写代码",
        )
        .unwrap();
        let err = add_member(
            &bench.db.conn,
            &bench.db.workspace_id,
            &squad.id,
            &outsider.id,
            "",
        )
        .unwrap_err();
        assert!(err.message.contains("不在本队执行机上"));
        let mut claim_bench = bench;
        let claimed = agents::claim(&mut claim_bench.db.conn, &claim_bench.auth, "machine-2").unwrap();
        assert!(claimed.is_none());
    }

    fn ready_skill(conn: &rusqlite::Connection, workspace_id: &str, name: &str, body: &str) -> String {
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

    fn ready_mcp(conn: &rusqlite::Connection, workspace_id: &str, name: &str) -> String {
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
    fn squad_claim_merges_shared_mounts_and_daemon_can_fetch_them() {
        let mut bench = bench();
        let workspace = bench.db.workspace_id.clone();
        let personal_skill = ready_skill(&bench.db.conn, &workspace, "个人技能", "PERSONAL-SKILL");
        let shared_skill = ready_skill(&bench.db.conn, &workspace, "共享技能", "SHARED-SKILL-BODY");
        let personal_mcp = ready_mcp(&bench.db.conn, &workspace, "个人 MCP");
        let shared_mcp = ready_mcp(&bench.db.conn, &workspace, "共享 MCP");
        agents::replace_mounts(
            &bench.db.conn,
            &workspace,
            &bench.member_id,
            &[personal_skill.clone()],
            &[personal_mcp.clone()],
        )
        .unwrap();
        agents::replace_squad_layer_mounts(
            &bench.db.conn,
            &workspace,
            &[shared_skill.clone(), personal_skill.clone()],
            &[shared_mcp.clone()],
        )
        .unwrap();
        let squad = squad_with_member(&bench);
        launch(
            &bench.db.conn,
            &workspace,
            &squad.id,
            &[TaskInput {
                title: "修接口".to_string(),
                description: "补超时".to_string(),
            }],
        )
        .unwrap();
        let pm = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert_eq!(pm.kind, "squad");
        assert!(pm.skills.iter().any(|item| item.id == shared_skill));
        assert!(pm.mcp_servers.iter().any(|item| item.id == shared_mcp));
        assert!(pm.prompt.contains("共享技能"));
        assert!(pm.prompt.contains("个人技能"));
        let files = agents::claimed_skill_files(&bench.db.conn, &bench.auth, &pm.run_id, &shared_skill).unwrap();
        assert!(serde_json::to_string(&files).unwrap().contains("SHARED-SKILL-BODY"));
        let config = agents::claimed_mcp_config(&bench.db.conn, &bench.auth, &pm.run_id, &shared_mcp).unwrap();
        let encoded = serde_json::to_string(&config).unwrap();
        assert!(encoded.contains("goosefs-agent"));
        agents::finish(
            &bench.db.conn,
            &bench.auth,
            &pm.task_id,
            &pm.run_id,
            true,
            "派给：阿宁\n任务：修接口\n背景：接口超时，先补测试\n安排：先补测试",
        )
        .unwrap();
        let member = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert_eq!(member.agent_id, bench.member_id);
        let skill_ids: Vec<_> = member.skills.iter().map(|item| item.id.as_str()).collect();
        assert!(skill_ids.contains(&personal_skill.as_str()));
        assert!(skill_ids.contains(&shared_skill.as_str()));
        assert_eq!(skill_ids.iter().filter(|id| **id == personal_skill).count(), 1);
        assert!(member.mcp_servers.iter().any(|item| item.id == personal_mcp));
        assert!(member.mcp_servers.iter().any(|item| item.id == shared_mcp));
        let files = agents::claimed_skill_files(&bench.db.conn, &bench.auth, &member.run_id, &shared_skill).unwrap();
        assert!(serde_json::to_string(&files).unwrap().contains("SKILL.md"));
        agents::claimed_mcp_config(&bench.db.conn, &bench.auth, &member.run_id, &shared_mcp).unwrap();

        let chat_runtime = runtime_id(&bench);
        let chat = crate::chat::ensure_agent(&bench.db.conn, &chat_runtime).unwrap();
        let chat_id = chat.agent.unwrap().id;
        crate::chat::send(&bench.db.conn, "你好").unwrap();
        agents::finish(&bench.db.conn, &bench.auth, &member.task_id, &member.run_id, true, "做完了").unwrap();
        let chat_claim = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert_eq!(chat_claim.kind, "chat");
        assert_eq!(chat_claim.agent_id, chat_id);
        assert!(!chat_claim.skills.iter().any(|item| item.id == shared_skill));
        let err = agents::claimed_skill_files(&bench.db.conn, &bench.auth, &chat_claim.run_id, &shared_skill).unwrap_err();
        assert_eq!(err.message, "这场认领里没有这个 Skill");
    }

    fn workspace_pm_id(bench: &Bench) -> String {
        bench
            .db
            .conn
            .query_row(
                "SELECT id FROM agents WHERE workspace_id = ?1 AND name = 'PM'",
                params![bench.db.workspace_id],
                |row| row.get(0),
            )
            .unwrap()
    }

    fn bind_workspace_pm(bench: &Bench) -> String {
        let pm_id = workspace_pm_id(bench);
        let runtime = runtime_id(bench);
        agents::patch_agent(
            &bench.db.conn,
            &bench.db.workspace_id,
            &pm_id,
            None,
            Some(&runtime),
            None,
            None,
            None,
        )
        .unwrap();
        pm_id
    }

    fn alpha_project(bench: &Bench) -> (String, String) {
        let project_id: String = bench
            .db
            .conn
            .query_row(
                "SELECT id FROM projects WHERE workspace_id = ?1 AND slug = 'alpha'",
                params![bench.db.workspace_id],
                |row| row.get(0),
            )
            .unwrap();
        let todo: String = bench
            .db
            .conn
            .query_row(
                "SELECT id FROM board_columns WHERE workspace_id = ?1 AND key = 'todo'",
                params![bench.db.workspace_id],
                |row| row.get(0),
            )
            .unwrap();
        (project_id, todo)
    }

    fn column_key_of(bench: &Bench, task_id: &str) -> String {
        let task = store::get_task(&bench.db.conn, task_id).unwrap().unwrap();
        bench
            .db
            .conn
            .query_row(
                "SELECT key FROM board_columns WHERE id = ?1",
                params![task.column_id],
                |row| row.get(0),
            )
            .unwrap()
    }

    fn make_board_task(bench: &Bench, title: &str) -> store::TaskDto {
        let (project_id, todo) = alpha_project(bench);
        store::create_task(
            &bench.db.conn,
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
                description_md: Some("交给独立小队"),
                agent_id: None,
                squad_id: None,
                theme_id: None,
            },
        )
        .unwrap()
    }

    #[test]
    fn first_execute_creates_and_binds_an_independent_squad() {
        let bench = bench();
        bind_workspace_pm(&bench);
        let task = make_board_task(&bench, "独立执行这项");
        let result = execute_board_task(&bench.db.conn, &bench.db.workspace_id, &task.id).unwrap();
        assert!(result.created);
        let squad = get_squad(&bench.db.conn, &bench.db.workspace_id, &result.squad_id).unwrap();
        assert_eq!(squad.name, "独立执行这项");
        assert!(squad.members.is_empty());
        assert_eq!(squad.pm_name, "PM");
        assert!(!squad.daemon_id.is_empty());
        let bound = store::get_task(&bench.db.conn, &task.id).unwrap().unwrap();
        assert_eq!(bound.squad_id.as_deref(), Some(result.squad_id.as_str()));
        assert_eq!(column_key_of(&bench, &task.id), "in_progress");
        let chat = chat_view(&bench.db.conn, &bench.db.workspace_id, &result.squad_id).unwrap();
        assert!(chat.chat.messages.iter().any(|message| {
            message.content.contains(&task.id) && message.content.contains("GET /api/v1/tasks/")
        }));
        let run = get_run(
            &bench.db.conn,
            &bench.db.workspace_id,
            &squad.open_run.unwrap().id,
        )
        .unwrap();
        assert!(run.tasks.is_empty());
        let needed: i64 = bench
            .db
            .conn
            .query_row(
                "SELECT pm_needed FROM squads WHERE id = ?1",
                params![result.squad_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(needed, 1);
    }

    #[test]
    fn second_execute_reuses_the_bound_squad() {
        let bench = bench();
        bind_workspace_pm(&bench);
        let task = make_board_task(&bench, "再执行一次");
        let first = execute_board_task(&bench.db.conn, &bench.db.workspace_id, &task.id).unwrap();
        let second = execute_board_task(&bench.db.conn, &bench.db.workspace_id, &task.id).unwrap();
        assert!(first.created);
        assert!(!second.created);
        assert_eq!(first.squad_id, second.squad_id);
        let count: i64 = bench
            .db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM squads WHERE workspace_id = ?1 AND name = '再执行一次'",
                params![bench.db.workspace_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn execute_rejects_pm_without_runtime_and_does_not_bind() {
        let bench = bench();
        let task = make_board_task(&bench, "没有运行时");
        let err = execute_board_task(&bench.db.conn, &bench.db.workspace_id, &task.id).unwrap_err();
        assert_eq!(err.message, "先给 PM 指定运行时");
        let bound = store::get_task(&bench.db.conn, &task.id).unwrap().unwrap();
        assert!(bound.squad_id.is_none());
        let count: i64 = bench
            .db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM squads WHERE workspace_id = ?1 AND name = '没有运行时'",
                params![bench.db.workspace_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn pause_rejects_dispatch_and_resume_allows_it_again() {
        let mut bench = bench();
        let squad = squad_with_member(&bench);
        let run = launch(
            &bench.db.conn,
            &bench.db.workspace_id,
            &squad.id,
            &[TaskInput {
                title: "修接口".to_string(),
                description: "补超时".to_string(),
            }],
        )
        .unwrap();
        let paused = pause_squad(&bench.db.conn, &bench.db.workspace_id, &squad.id).unwrap();
        assert!(paused.paused);
        let chat = chat_view(&bench.db.conn, &bench.db.workspace_id, &squad.id).unwrap();
        assert!(chat.paused);
        let pm = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert!(pm.prompt.contains("小队已暂停"));
        agents::finish(
            &bench.db.conn,
            &bench.auth,
            &pm.task_id,
            &pm.run_id,
            true,
            "派给：阿宁\n任务：修接口\n背景：看板上的卡片\n安排：做完",
        )
        .unwrap();
        let after_pause = get_run(&bench.db.conn, &bench.db.workspace_id, &run.id).unwrap();
        assert_eq!(after_pause.tasks[0].status, "queued");
        let resumed = resume_squad(&bench.db.conn, &bench.db.workspace_id, &squad.id).unwrap();
        assert!(!resumed.paused);
        let pm = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        agents::finish(
            &bench.db.conn,
            &bench.auth,
            &pm.task_id,
            &pm.run_id,
            true,
            "派给：阿宁\n任务：修接口\n背景：看板上的卡片\n安排：做完",
        )
        .unwrap();
        let after_resume = get_run(&bench.db.conn, &bench.db.workspace_id, &run.id).unwrap();
        assert_eq!(after_resume.tasks[0].status, "assigned");
    }

    #[test]
    fn bound_squad_run_done_marks_the_board_item_done() {
        let mut bench = bench();
        let pm_id = bind_workspace_pm(&bench);
        let task = make_board_task(&bench, "跑完就完毕");
        let executed = execute_board_task(&bench.db.conn, &bench.db.workspace_id, &task.id).unwrap();
        add_member(
            &bench.db.conn,
            &bench.db.workspace_id,
            &executed.squad_id,
            &bench.member_id,
            "改后端",
        )
        .unwrap();
        let pm = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert_eq!(pm.agent_id, pm_id);
        agents::finish(
            &bench.db.conn,
            &bench.auth,
            &pm.task_id,
            &pm.run_id,
            true,
            "新建任务：跑完就完毕\n描述：按工作项做完\n派给：阿宁\n任务：跑完就完毕\n背景：看板工作项\n安排：做完",
        )
        .unwrap();
        let member = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        agents::finish(&bench.db.conn, &bench.auth, &member.task_id, &member.run_id, true, "做完了").unwrap();
        let pm = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        agents::finish(
            &bench.db.conn,
            &bench.auth,
            &pm.task_id,
            &pm.run_id,
            true,
            "验收通过：跑完就完毕",
        )
        .unwrap();
        let done = store::get_task(&bench.db.conn, &task.id).unwrap().unwrap();
        assert_eq!(column_key_of(&bench, &task.id), "done");
        assert!(done.completed_at.is_some());
        let squad = get_squad(&bench.db.conn, &bench.db.workspace_id, &executed.squad_id).unwrap();
        assert!(squad.open_run.is_none());
    }

    #[test]
    fn human_message_without_mention_defaults_to_pm() {
        let mut bench = bench();
        let squad = squad_with_member(&bench);
        let view = chat_send(&bench.db.conn, &bench.db.workspace_id, &squad.id, "先看一下进度").unwrap();
        let human = view.messages.iter().find(|message| message.author_kind == "human").unwrap();
        assert_eq!(human.mentions.len(), 1);
        assert_eq!(human.mentions[0].kind, "pm");
        assert_eq!(human.mentions[0].id, bench.pm_id);
        let claimed = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert_eq!(claimed.agent_id, bench.pm_id);
        assert_eq!(claimed.squad_role, "pm");
        assert!(agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().is_none());
    }

    #[test]
    fn human_mention_member_replies_to_human_without_waking_pm() {
        let mut bench = bench();
        let squad = squad_with_member(&bench);
        chat_send(&bench.db.conn, &bench.db.workspace_id, &squad.id, "@阿宁 这个接口超时怎么看").unwrap();
        let claimed = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert_eq!(claimed.agent_id, bench.member_id);
        assert_eq!(claimed.squad_role, "ask");
        assert!(claimed.prompt.contains("回答人"));
        assert!(claimed.task_id.starts_with("ask-"));
        agents::finish(
            &bench.db.conn,
            &bench.auth,
            &claimed.task_id,
            &claimed.run_id,
            true,
            "先看超时日志",
        )
        .unwrap();
        let view = chat_view(&bench.db.conn, &bench.db.workspace_id, &squad.id).unwrap();
        let reply = view
            .messages
            .iter()
            .find(|message| message.author_role == "member")
            .unwrap();
        assert!(reply.content.contains("先看超时日志"));
        assert!(reply.mentions.iter().any(|mention| mention.kind == "human"));
        assert!(agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().is_none());
        let tasks: i64 = bench
            .db
            .conn
            .query_row("SELECT COUNT(*) FROM squad_tasks", [], |row| row.get(0))
            .unwrap();
        assert_eq!(tasks, 0);
    }

    #[test]
    fn member_task_handoff_mentions_pm_and_enters_review() {
        let mut bench = bench();
        let squad = squad_with_member(&bench);
        let run = launch(
            &bench.db.conn,
            &bench.db.workspace_id,
            &squad.id,
            &[TaskInput {
                title: "修接口".to_string(),
                description: "补超时".to_string(),
            }],
        )
        .unwrap();
        let pm = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        agents::finish(
            &bench.db.conn,
            &bench.auth,
            &pm.task_id,
            &pm.run_id,
            true,
            "派给：阿宁\n任务：修接口\n背景：接口超时\n安排：先补测试",
        )
        .unwrap();
        let member = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert_eq!(member.squad_role, "member");
        agents::finish(&bench.db.conn, &bench.auth, &member.task_id, &member.run_id, true, "超时已补上").unwrap();
        let after = get_run(&bench.db.conn, &bench.db.workspace_id, &run.id).unwrap();
        assert_eq!(after.tasks[0].status, "review");
        let view = chat_view(&bench.db.conn, &bench.db.workspace_id, &squad.id).unwrap();
        let handoff = view
            .messages
            .iter()
            .find(|message| message.author_role == "member" && message.content.contains("超时已补上"))
            .unwrap();
        assert!(handoff.mentions.iter().any(|mention| mention.kind == "pm"));
        assert!(view.messages.iter().any(|message| message.event_kind.as_deref() == Some("handoff")));
        assert_eq!(view.roster.members[0].status, "review");
        let pm = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert_eq!(pm.agent_id, bench.pm_id);
    }

    #[test]
    fn pm_recruit_shows_roster_and_system_join() {
        let mut bench = bench();
        let squad = create_squad(
            &bench.db.conn,
            &bench.db.workspace_id,
            "拉人小队",
            "",
            &bench.pm_id,
            &[],
        )
        .unwrap();
        chat_send(&bench.db.conn, &bench.db.workspace_id, &squad.id, "把阿宁拉进来").unwrap();
        let pm = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        agents::finish(&bench.db.conn, &bench.auth, &pm.task_id, &pm.run_id, true, "加入：阿宁\n角色：改后端").unwrap();
        let view = chat_view(&bench.db.conn, &bench.db.workspace_id, &squad.id).unwrap();
        assert_eq!(view.roster.pm.agent_id, bench.pm_id);
        assert_eq!(view.roster.members.len(), 1);
        assert_eq!(view.roster.members[0].name, "阿宁");
        assert!(view.messages.iter().any(|message| {
            message.event_kind.as_deref() == Some("join") && message.content.contains("阿宁")
        }));
    }

    #[test]
    fn unknown_mention_is_rejected() {
        let bench = bench();
        let squad = squad_with_member(&bench);
        let err = chat_send(&bench.db.conn, &bench.db.workspace_id, &squad.id, "@路人 你好").unwrap_err();
        assert!(err.message.contains("找不到「路人」"));
        let outsider = agents::create_agent(
            &bench.db.conn,
            &bench.db.workspace_id,
            "阿北",
            &runtime_id(&bench),
            "写测试",
        )
        .unwrap();
        let err = chat_send(
            &bench.db.conn,
            &bench.db.workspace_id,
            &squad.id,
            &format!("@{} 进来", outsider.name),
        )
        .unwrap_err();
        assert_eq!(err.message, "只有 PM 能拉人");
    }

    #[test]
    fn member_cannot_wake_another_member_by_mention() {
        let mut bench = bench();
        let other = agents::create_agent(
            &bench.db.conn,
            &bench.db.workspace_id,
            "阿北",
            &runtime_id(&bench),
            "写测试",
        )
        .unwrap();
        let squad = create_squad(
            &bench.db.conn,
            &bench.db.workspace_id,
            "互不叫醒",
            "",
            &bench.pm_id,
            &[
                MemberInput {
                    agent_id: bench.member_id.clone(),
                    role: "改后端".to_string(),
                },
                MemberInput {
                    agent_id: other.id.clone(),
                    role: "写测试".to_string(),
                },
            ],
        )
        .unwrap();
        let run = launch(
            &bench.db.conn,
            &bench.db.workspace_id,
            &squad.id,
            &[TaskInput {
                title: "修接口".to_string(),
                description: String::new(),
            }],
        )
        .unwrap();
        let pm = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        agents::finish(
            &bench.db.conn,
            &bench.auth,
            &pm.task_id,
            &pm.run_id,
            true,
            "派给：阿宁\n任务：修接口\n背景：接口超时\n安排：先补测试",
        )
        .unwrap();
        let member = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert_eq!(member.agent_id, bench.member_id);
        agents::finish(
            &bench.db.conn,
            &bench.auth,
            &member.task_id,
            &member.run_id,
            true,
            "@阿北 帮我看一下\n超时已补上",
        )
        .unwrap();
        let view = chat_view(&bench.db.conn, &bench.db.workspace_id, &squad.id).unwrap();
        let reply = view
            .messages
            .iter()
            .find(|message| message.author_role == "member")
            .unwrap();
        assert!(!reply.mentions.iter().any(|mention| mention.id == other.id));
        let next = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        assert_eq!(next.agent_id, bench.pm_id);
        let asks: i64 = bench
            .db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM squad_asks WHERE agent_id = ?1",
                params![other.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(asks, 0);
        let _ = run;
    }

    #[test]
    fn old_squad_chat_migrates_once_and_main_chat_is_untouched() {
        let bench = bench();
        let squad = create_squad(
            &bench.db.conn,
            &bench.db.workspace_id,
            "旧聊天",
            "",
            &bench.pm_id,
            &[],
        )
        .unwrap();
        bench
            .db
            .conn
            .execute(
                "INSERT INTO chat_messages (id, session_id, role, content, created_at)
                 VALUES ('old-user', ?1, 'user', '旧的一句', '2026-01-01T00:00:00Z')",
                params![chat_session_id(&squad.id)],
            )
            .unwrap();
        bench
            .db
            .conn
            .execute(
                "INSERT INTO chat_messages (id, session_id, role, content, created_at)
                 VALUES ('old-pm', ?1, 'assistant', '旧的回复', '2026-01-01T00:00:01Z')",
                params![chat_session_id(&squad.id)],
            )
            .unwrap();
        bench
            .db
            .conn
            .execute(
                "INSERT INTO chat_messages (id, session_id, role, content, created_at)
                 VALUES ('main-keep', 'qa-chat-session', 'user', '主聊天不动', '2026-01-01T00:00:02Z')",
                [],
            )
            .unwrap();
        let path = bench.db.path.clone();
        let reopened = db::open(path.to_str().unwrap()).unwrap();
        let room: i64 = reopened
            .conn
            .query_row(
                "SELECT COUNT(*) FROM squad_room_messages WHERE squad_id = ?1",
                params![squad.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(room, 2);
        let again = db::open(path.to_str().unwrap()).unwrap();
        let room_again: i64 = again
            .conn
            .query_row(
                "SELECT COUNT(*) FROM squad_room_messages WHERE squad_id = ?1",
                params![squad.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(room_again, 2);
        let main: String = again
            .conn
            .query_row(
                "SELECT content FROM chat_messages WHERE id = 'main-keep'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(main, "主聊天不动");
        let leftover: i64 = again
            .conn
            .query_row(
                "SELECT COUNT(*) FROM chat_messages WHERE session_id = ?1",
                params![chat_session_id(&squad.id)],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(leftover, 2);
        let view = chat_view(&again.conn, &again.workspace_id, &squad.id).unwrap();
        assert!(view.messages.iter().any(|message| message.content == "旧的一句" && message.author_kind == "human"));
        assert!(view.messages.iter().any(|message| message.content == "旧的回复" && message.author_role == "pm"));
    }

    fn event(seq: i64, kind: &str, content: &str, tool: Option<&str>) -> crate::chat::ChatEventInput {
        crate::chat::ChatEventInput {
            seq,
            kind: kind.to_string(),
            tool: tool.map(str::to_string),
            content: content.to_string(),
            input_json: None,
        }
    }

    #[test]
    fn squad_live_reply_keeps_thinking_after_finish() {
        let mut bench = bench();
        let squad = squad_with_member(&bench);
        chat_send(&bench.db.conn, &bench.db.workspace_id, &squad.id, "先看一下进度").unwrap();
        let claimed = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        append_events(
            &bench.db.conn,
            &bench.auth,
            &claimed.run_id,
            &[
                event(1, "thinking", "先看房间", None),
                event(2, "tool_use", "列出任务", Some("List")),
                event(3, "text", "进度", None),
                event(4, "text", "正常", None),
            ],
        )
        .unwrap();
        let live = chat_view(&bench.db.conn, &bench.db.workspace_id, &squad.id).unwrap();
        let running = live.messages.iter().find(|message| message.running).unwrap();
        assert_eq!(running.author_role, "pm");
        assert_eq!(running.content, "进度正常");
        assert_eq!(running.timeline.len(), 2);
        assert_eq!(running.timeline[0].kind, "thinking");
        assert_eq!(running.run_id.as_deref(), Some(claimed.run_id.as_str()));
        agents::finish(
            &bench.db.conn,
            &bench.auth,
            &claimed.task_id,
            &claimed.run_id,
            true,
            "进度正常",
        )
        .unwrap();
        let done = chat_view(&bench.db.conn, &bench.db.workspace_id, &squad.id).unwrap();
        assert!(done.messages.iter().all(|message| !message.running));
        let reply = done
            .messages
            .iter()
            .find(|message| message.author_role == "pm" && message.content.contains("进度正常"))
            .unwrap();
        assert_eq!(reply.timeline.len(), 2);
        assert!(reply.timeline.iter().all(|item| item.kind != "text"));
        let err = append_events(
            &bench.db.conn,
            &bench.auth,
            &claimed.run_id,
            &[event(5, "text", "结束后不该再写", None)],
        )
        .unwrap_err();
        assert_eq!(err.message, "这次运行已经结束");
    }

    #[test]
    fn two_running_members_each_keep_their_live_reply() {
        let mut bench = bench();
        let squad = squad_with_member(&bench);
        let runtime_id: String = bench
            .db
            .conn
            .query_row("SELECT runtime_id FROM agents WHERE id = ?1", params![bench.member_id], |row| row.get(0))
            .unwrap();
        let other = agents::create_agent(&bench.db.conn, &bench.db.workspace_id, "阿北", &runtime_id, "写前端").unwrap();
        add_member(&bench.db.conn, &bench.db.workspace_id, &squad.id, &other.id, "改前端").unwrap();
        chat_send(&bench.db.conn, &bench.db.workspace_id, &squad.id, "@阿宁 看超时").unwrap();
        chat_send(&bench.db.conn, &bench.db.workspace_id, &squad.id, "@阿北 看样式").unwrap();
        let first = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        let second = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        append_events(
            &bench.db.conn,
            &bench.auth,
            &first.run_id,
            &[event(1, "thinking", "先看阿宁这边", None), event(2, "text", "阿宁在查", None)],
        )
        .unwrap();
        append_events(
            &bench.db.conn,
            &bench.auth,
            &second.run_id,
            &[event(1, "thinking", "先看阿北这边", None), event(2, "text", "阿北在改", None)],
        )
        .unwrap();
        let live = chat_view(&bench.db.conn, &bench.db.workspace_id, &squad.id).unwrap();
        let running: Vec<_> = live.messages.iter().filter(|message| message.running).collect();
        assert_eq!(running.len(), 2);
        assert!(running.iter().any(|message| message.content == "阿宁在查" && message.timeline[0].content == "先看阿宁这边"));
        assert!(running.iter().any(|message| message.content == "阿北在改" && message.timeline[0].content == "先看阿北这边"));
    }

    #[test]
    fn squad_events_reject_the_wrong_daemon() {
        let mut bench = bench();
        let squad = squad_with_member(&bench);
        chat_send(&bench.db.conn, &bench.db.workspace_id, &squad.id, "@阿宁 这个接口超时怎么看").unwrap();
        let claimed = agents::claim(&mut bench.db.conn, &bench.auth, "machine-1").unwrap().unwrap();
        let other = DaemonAuth {
            token_id: "other-token".to_string(),
            user_id: bench.auth.user_id.clone(),
            workspace_id: bench.auth.workspace_id.clone(),
        };
        let err = append_events(
            &bench.db.conn,
            &other,
            &claimed.run_id,
            &[event(1, "thinking", "不该写进去", None)],
        )
        .unwrap_err();
        assert_eq!(err.status, 403);
        crate::chat::append_events(
            &bench.db.conn,
            &bench.auth,
            "missing-run",
            &[event(1, "text", "主聊天仍按原路拒绝", None)],
        )
        .unwrap_err();
    }
}
