//! 项目上的一场 ACP 对话。会话编号记在项目上，连接数仍记在智能体上。

use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::agents::{self, ClaimedTask, DaemonAuth};
use crate::auth;
use crate::chat::{self, ChatAgentDto, ChatEventDto, ChatMessageDto, ChatRunDto, ChatView, IncomingFile};
use crate::error::Fail;
use crate::store;
use crate::time::now_iso;

const RESERVED: &[&str] = &[
    chat::AGENT_NAME,
    crate::drafts::DRAFT_AGENT_NAME,
    crate::squad::PM_AGENT_NAME,
];

pub fn session_id(project_id: &str) -> String {
    format!("project-{project_id}")
}

pub(crate) fn is_session(conn: &Connection, session_id: &str) -> Result<bool, Fail> {
    let Some(project_id) = session_id.strip_prefix("project-").filter(|id| !id.is_empty()) else {
        return Ok(false);
    };
    let found: Option<String> = conn
        .query_row(
            "SELECT id FROM projects WHERE id = ?1",
            params![project_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    Ok(found.is_some())
}

/// 这一路是项目聊天时，只改智能体的连接数，会话编号写回项目。
pub(crate) fn remember_running(
    conn: &Connection,
    workspace_id: &str,
    agent_id: &str,
    session_id: Option<&str>,
    connection_count: i64,
) -> Result<bool, Fail> {
    let project_id: Option<String> = conn
        .query_row(
            "SELECT id FROM projects
             WHERE workspace_id = ?1 AND agent_id = ?2 AND chat_phase = 'running' AND archived = 0
             LIMIT 1",
            params![workspace_id, agent_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    let Some(project_id) = project_id else {
        return Ok(false);
    };
    if let Some(session_id) = session_id.map(str::trim).filter(|value| !value.is_empty()) {
        conn.execute(
            "UPDATE projects SET chat_acp_session_id = ?1, updated_at = ?2 WHERE id = ?3",
            params![session_id, now_iso(), project_id],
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

pub fn set_agent(
    conn: &Connection,
    workspace_id: &str,
    project_id: &str,
    agent_id: Option<&str>,
) -> Result<(), Fail> {
    let tx = conn.unchecked_transaction().map_err(sql_err)?;
    let project = store::get_project(&tx, workspace_id, project_id)?
        .filter(|project| !project.archived)
        .ok_or_else(|| Fail::not_found("项目不存在"))?;
    let phase: String = tx
        .query_row(
            "SELECT chat_phase FROM projects WHERE id = ?1",
            params![project_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    if phase != "idle" {
        return Err(Fail::bad("请等这一轮结束再更换智能体"));
    }
    if project.agent_id.as_deref() == agent_id {
        return Ok(());
    }
    if let Some(agent_id) = agent_id {
        let row: Option<(String, i64)> = tx
            .query_row(
                "SELECT name, archived FROM agents WHERE id = ?1 AND workspace_id = ?2",
                params![agent_id, workspace_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(sql_err)?;
        let Some((name, archived)) = row else {
            return Err(Fail::not_found("智能体不存在"));
        };
        if archived != 0 {
            return Err(Fail::bad("这个智能体已删除"));
        }
        if RESERVED.contains(&name.as_str()) {
            return Err(Fail::bad("聊天框、工作项草稿和 PM 不能挂到项目上"));
        }
    }
    tx.execute(
        "UPDATE projects
         SET agent_id = ?1, chat_acp_session_id = NULL, updated_at = ?2
         WHERE id = ?3",
        params![agent_id, now_iso(), project_id],
    )
    .map_err(sql_err)?;
    tx.commit().map_err(sql_err)?;
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectChatView {
    pub project_id: String,
    pub project_name: String,
    pub agent_name: Option<String>,
    pub phase: String,
    pub input_locked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lock_message: Option<String>,
    pub chat: ChatView,
}

pub fn view(conn: &Connection, workspace_id: &str, project_id: &str) -> Result<ProjectChatView, Fail> {
    let bound = load(conn, workspace_id, project_id)?;
    present(conn, workspace_id, &bound)
}

pub fn send(
    conn: &Connection,
    workspace_id: &str,
    project_id: &str,
    content: &str,
    skill_id: Option<&str>,
) -> Result<ProjectChatView, Fail> {
    send_with(conn, Path::new("."), workspace_id, project_id, content, skill_id, &[])
}

pub fn send_with(
    conn: &Connection,
    dir: &Path,
    workspace_id: &str,
    project_id: &str,
    content: &str,
    skill_id: Option<&str>,
    files: &[IncomingFile],
) -> Result<ProjectChatView, Fail> {
    let content = content.trim();
    if content.is_empty() && files.is_empty() {
        return Err(Fail::bad("请填写内容"));
    }
    if content.chars().count() > 8000 {
        return Err(Fail::bad("内容不能超过 8000 字"));
    }
    let tx = conn.unchecked_transaction().map_err(sql_err)?;
    let bound = load(&tx, workspace_id, project_id)?;
    if let Some(reason) = block_reason(&tx, workspace_id, &bound)? {
        return Err(Fail::bad(reason));
    }
    let skill_id = skill_id.map(str::trim).filter(|id| !id.is_empty());
    let (follow_up, skill_name) = match skill_id {
        Some(skill_id) => {
            let agent_id = bound.agent_id.as_deref().ok_or_else(|| Fail::bad("先选择智能体"))?;
            let mounted = agents::mounts(&tx, workspace_id, agent_id)?;
            let found = mounted
                .skills
                .into_iter()
                .find(|skill| skill.id == skill_id)
                .ok_or_else(|| Fail::bad("这个 Skill 没有挂在这个智能体上"))?;
            let prompt = crate::chat::focus_prompt(&tx, agent_id, Some(&found.id), content)?;
            (prompt, Some(found.name))
        }
        None => (content.to_string(), None),
    };
    let now = now_iso();
    let session = session_id(project_id);
    let (stored, mut pending_files) = chat::store_incoming_files(dir, &session, files)?;
    let message_id = auth::new_id();
    tx.execute(
        "INSERT INTO chat_messages (id, session_id, role, content, created_at, skill_name)
         VALUES (?1, ?2, 'user', ?3, ?4, ?5)",
        params![message_id, session, content, now, skill_name],
    )
    .map_err(sql_err)?;
    chat::insert_attachment_rows(&tx, &message_id, &stored)?;
    if bound.phase == "idle" {
        tx.execute(
            "UPDATE projects SET chat_phase = 'waiting', chat_follow_up = ?1, chat_follow_up_message_id = ?2, updated_at = ?3 WHERE id = ?4",
            params![follow_up, message_id, now, project_id],
        )
        .map_err(sql_err)?;
    } else {
        let pending: Option<String> = tx
            .query_row(
                "SELECT chat_pending_turns FROM projects WHERE id = ?1",
                params![project_id],
                |row| row.get(0),
            )
            .map_err(sql_err)?;
        let queued = crate::chat_queue::push(
            pending.as_deref(),
            crate::chat_queue::PendingTurn {
                text: follow_up,
                skill_id: skill_id.map(str::to_string),
                message_id: Some(message_id),
            },
        );
        tx.execute(
            "UPDATE projects SET chat_pending_turns = ?1, updated_at = ?2 WHERE id = ?3",
            params![queued, now, project_id],
        )
        .map_err(sql_err)?;
    }
    let bound = load(&tx, workspace_id, project_id)?;
    let shown = present(&tx, workspace_id, &bound)?;
    tx.commit().map_err(sql_err)?;
    pending_files.keep = true;
    Ok(shown)
}

pub fn try_claim(conn: &Connection, auth: &DaemonAuth, daemon_id: &str) -> Result<Option<ClaimedTask>, Fail> {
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
        String,
    )> = conn
        .query_row(
            "SELECT p.id, p.chat_follow_up, p.chat_follow_up_message_id, p.chat_acp_session_id, p.name, p.work_path,
                    a.id, a.description, r.provider, r.id
             FROM projects p
             JOIN agents a ON a.id = p.agent_id
             JOIN runtimes r ON r.id = a.runtime_id
             WHERE p.workspace_id = ?1
               AND p.archived = 0
               AND p.chat_phase = 'waiting'
               AND TRIM(p.work_path) != ''
               AND a.archived = 0
               AND a.name != ?2
               AND a.name != ?3
               AND a.name != 'PM'
               AND a.acp_connection_count = 0
               AND NOT EXISTS (
                 SELECT 1 FROM chat_runs cr
                 WHERE cr.agent_id = a.id AND cr.status = 'running' AND cr.finished_at IS NULL
               )
               AND NOT EXISTS (
                 SELECT 1 FROM squad_turns turn
                 WHERE turn.agent_id = a.id AND turn.status = 'running' AND turn.finished_at IS NULL
               )
               AND r.daemon_id = ?4
               AND r.status = 'online'
               AND r.provider IN ('codebuddy', 'grok')
             ORDER BY p.updated_at ASC
             LIMIT 1",
            params![
                auth.workspace_id,
                chat::AGENT_NAME,
                crate::drafts::DRAFT_AGENT_NAME,
                daemon_id
            ],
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
                    row.get(9)?,
                ))
            },
        )
        .optional()
        .map_err(sql_err)?;
    let Some((
        project_id,
        follow_up,
        follow_up_message_id,
        acp_session_id,
        name,
        work_path,
        agent_id,
        agent_description,
        provider,
        runtime_id,
    )) = row
    else {
        return Ok(None);
    };
    let user_text = follow_up.unwrap_or_default();
    let user_text = user_text.trim();
    let session = session_id(&project_id);
    let attachments = chat::attachments_for_turn(conn, &session, follow_up_message_id.as_deref())?;
    if user_text.is_empty() && attachments.is_empty() {
        conn.execute(
            "UPDATE projects SET chat_phase = 'idle', chat_follow_up = NULL, chat_follow_up_message_id = NULL, updated_at = ?1 WHERE id = ?2",
            params![now_iso(), project_id],
        )
        .map_err(sql_err)?;
        return Ok(None);
    }
    let acp_session = acp_session_id.unwrap_or_default().trim().to_string();
    let resume = !acp_session.is_empty();
    let mounted = agents::mounts(conn, &auth.workspace_id, &agent_id)?;
    let now = now_iso();
    let run_id = auth::new_id();
    conn.execute(
        "INSERT INTO chat_runs (
            id, session_id, agent_id, runtime_id, daemon_token_id, status, error, started_at, finished_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, 'running', NULL, ?6, NULL)",
        params![run_id, session, agent_id, runtime_id, auth.token_id, now],
    )
    .map_err(sql_err)?;
    conn.execute(
        "UPDATE projects SET chat_follow_up = NULL, chat_follow_up_message_id = NULL, chat_phase = 'running', updated_at = ?1 WHERE id = ?2",
        params![now, project_id],
    )
    .map_err(sql_err)?;
    Ok(Some(ClaimedTask {
        kind: "project".to_string(),
        run_id,
        task_id: project_id,
        title: name,
        description_md: String::new(),
        agent_id,
        agent_description,
        provider,
        runtime_id,
        session_id: acp_session,
        resume,
        prompt: user_text.to_string(),
        api_credential: None,
        attachments: chat::claimed_attachments(attachments),
        skills: mounted.skills,
        mcp_servers: mounted.mcp_servers,
        work_path,
        squad_id: String::new(),
        share_files: Vec::new(),
        squad_role: String::new(),
    }))
}

pub fn finish_if_project(
    conn: &Connection,
    auth: &DaemonAuth,
    task_id: &str,
    run_id: &str,
    ok: bool,
    summary: &str,
) -> Result<bool, Fail> {
    let session = session_id(task_id);
    let row: Option<(String, String, Option<String>)> = conn
        .query_row(
            "SELECT status, daemon_token_id, finished_at FROM chat_runs WHERE id = ?1 AND session_id = ?2",
            params![run_id, session],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(sql_err)?;
    let Some((status, token_id, finished_at)) = row else {
        return Ok(false);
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
    let tx = conn.unchecked_transaction().map_err(sql_err)?;
    tx.execute(
        "INSERT INTO chat_messages (id, session_id, role, content, created_at, run_id)
         VALUES (?1, ?2, 'assistant', ?3, ?4, ?5)",
        params![auth::new_id(), session, text, now, run_id],
    )
    .map_err(sql_err)?;
    if ok {
        tx.execute(
            "UPDATE chat_runs SET status = 'succeeded', error = NULL, finished_at = ?1 WHERE id = ?2",
            params![now, run_id],
        )
        .map_err(sql_err)?;
    } else {
        tx.execute(
            "UPDATE chat_runs SET status = 'failed', error = ?1, finished_at = ?2 WHERE id = ?3",
            params![text, now, run_id],
        )
        .map_err(sql_err)?;
    }
    let pending: Option<String> = tx
        .query_row(
            "SELECT chat_pending_turns FROM projects WHERE id = ?1",
            params![task_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    let (next, rest) = crate::chat_queue::pop(pending.as_deref());
    if let Some(turn) = next {
        tx.execute(
            "UPDATE projects
             SET chat_phase = 'waiting', chat_follow_up = ?1, chat_follow_up_message_id = ?2, chat_pending_turns = ?3, updated_at = ?4
             WHERE id = ?5",
            params![turn.text, turn.message_id, rest, now, task_id],
        )
        .map_err(sql_err)?;
    } else {
        tx.execute(
            "UPDATE projects
             SET chat_phase = 'idle', chat_follow_up = NULL, chat_follow_up_message_id = NULL, chat_pending_turns = NULL, updated_at = ?1
             WHERE id = ?2",
            params![now, task_id],
        )
        .map_err(sql_err)?;
    }
    tx.commit().map_err(sql_err)?;
    Ok(true)
}

struct Bound {
    project_id: String,
    project_name: String,
    work_path: String,
    agent_id: Option<String>,
    agent_name: Option<String>,
    agent_archived: bool,
    runtime_id: String,
    phase: String,
}

fn load(conn: &Connection, workspace_id: &str, project_id: &str) -> Result<Bound, Fail> {
    let row = conn
        .query_row(
            "SELECT p.name, p.work_path, p.agent_id, p.chat_phase,
                    a.name, a.archived, a.runtime_id
             FROM projects p
             LEFT JOIN agents a ON a.id = p.agent_id
             WHERE p.id = ?1 AND p.workspace_id = ?2 AND p.archived = 0",
            params![project_id, workspace_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, Option<i64>>(5)?,
                    row.get::<_, Option<String>>(6)?,
                ))
            },
        )
        .optional()
        .map_err(sql_err)?;
    let Some((name, work_path, agent_id, phase, agent_name, archived, runtime_id)) = row else {
        return Err(Fail::not_found("项目不存在"));
    };
    let phase = match phase.as_str() {
        "waiting" | "running" => phase,
        _ => "idle".to_string(),
    };
    Ok(Bound {
        project_id: project_id.to_string(),
        project_name: name,
        work_path,
        agent_id,
        agent_name,
        agent_archived: archived.unwrap_or(0) != 0,
        runtime_id: runtime_id.unwrap_or_default(),
        phase,
    })
}

fn block_reason(conn: &Connection, workspace_id: &str, bound: &Bound) -> Result<Option<String>, Fail> {
    if bound.agent_id.as_deref().unwrap_or("").is_empty() {
        return Ok(Some("先选择智能体".to_string()));
    };
    if bound.work_path.trim().is_empty() {
        return Ok(Some("先填写工作路径".to_string()));
    }
    if bound.agent_archived || bound.agent_name.is_none() {
        return Ok(Some("这个智能体已删除".to_string()));
    }
    if bound.agent_name.as_deref().is_some_and(|name| RESERVED.contains(&name)) {
        return Ok(Some("聊天框、工作项草稿和 PM 不能挂到项目上".to_string()));
    }
    let runtime = agents::list_runtimes(conn, workspace_id)?
        .into_iter()
        .find(|runtime| runtime.id == bound.runtime_id);
    let Some(runtime) = runtime else {
        return Ok(Some("这个运行时还不能聊".to_string()));
    };
    if !matches!(runtime.provider.as_str(), "codebuddy" | "grok") {
        return Ok(Some("这个运行时还不能聊".to_string()));
    }
    if runtime.status != "online" {
        return Ok(Some("运行时不在线".to_string()));
    }
    Ok(None)
}

fn present(conn: &Connection, workspace_id: &str, bound: &Bound) -> Result<ProjectChatView, Fail> {
    let reason = block_reason(conn, workspace_id, bound)?;
    let session = session_id(&bound.project_id);
    let run = if bound.phase == "running" {
        running_run(conn, &session)?
    } else {
        None
    };
    let events = chat::load_events(conn, &session, run.as_ref().map(|run| run.id.as_str()))?;
    let messages = load_messages(conn, &session, &events)?;
    let timeline = run.as_ref().and_then(|run| events.get(&run.id)).cloned();
    let runtime = agents::list_runtimes(conn, workspace_id)?
        .into_iter()
        .find(|runtime| runtime.id == bound.runtime_id);
    let agent = match (&bound.agent_id, &bound.agent_name) {
        (Some(id), Some(name)) => Some(ChatAgentDto {
            id: id.clone(),
            name: name.clone(),
            runtime_id: bound.runtime_id.clone(),
            runtime_status: if runtime.as_ref().is_some_and(|runtime| runtime.status == "online") {
                "online".to_string()
            } else {
                "offline".to_string()
            },
        }),
        _ => None,
    };
    Ok(ProjectChatView {
        project_id: bound.project_id.clone(),
        project_name: bound.project_name.clone(),
        agent_name: bound.agent_name.clone(),
        phase: bound.phase.clone(),
        input_locked: reason.is_some(),
        lock_message: reason,
        chat: ChatView {
            id: session,
            phase: bound.phase.clone(),
            agent,
            messages,
            run,
            timeline,
            queued_count: {
                let pending: Option<String> = conn
                    .query_row(
                        "SELECT chat_pending_turns FROM projects WHERE id = ?1",
                        params![bound.project_id],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(sql_err)?
                    .flatten();
                crate::chat_queue::queued_count(pending.as_deref())
            },
        },
    })
}

fn running_run(conn: &Connection, session_id: &str) -> Result<Option<ChatRunDto>, Fail> {
    conn.query_row(
        "SELECT id, started_at FROM chat_runs
         WHERE session_id = ?1 AND status = 'running'
         ORDER BY started_at DESC LIMIT 1",
        params![session_id],
        |row| {
            Ok(ChatRunDto {
                id: row.get(0)?,
                started_at: row.get(1)?,
            })
        },
    )
    .optional()
    .map_err(sql_err)
}

fn load_messages(
    conn: &Connection,
    session_id: &str,
    events: &std::collections::HashMap<String, Vec<ChatEventDto>>,
) -> Result<Vec<ChatMessageDto>, Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT m.id, m.role, m.content, m.created_at, m.run_id, m.skill_name
             FROM chat_messages m LEFT JOIN chat_runs r ON r.id = m.run_id
             WHERE m.session_id = ?1
             ORDER BY COALESCE(r.started_at, m.created_at), m.rowid",
        )
        .map_err(sql_err)?;
    let mapped = stmt
        .query_map(params![session_id], |row| {
            let run_id: Option<String> = row.get(4)?;
            let timeline = run_id
                .as_ref()
                .and_then(|id| events.get(id))
                .map(|items| chat::process_events(items))
                .unwrap_or_default();
            Ok(ChatMessageDto {
                id: row.get(0)?,
                role: row.get(1)?,
                content: row.get(2)?,
                created_at: row.get(3)?,
                attachments: Vec::new(),
                run_id,
                skill_name: row.get(5)?,
                timeline,
            })
        })
        .map_err(sql_err)?;
    let mut messages = mapped.collect::<Result<Vec<_>, _>>().map_err(sql_err)?;
    chat::fill_message_attachments(conn, session_id, &mut messages)?;
    Ok(messages)
}

fn sql_err(err: rusqlite::Error) -> Fail {
    Fail::internal(err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::RuntimeInput;
    use crate::chat::ChatEventInput;
    use crate::db;

    fn temp_db() -> db::Db {
        let path = std::env::temp_dir().join(format!("goosefs-project-chat-{}.sqlite", auth::new_id()));
        let _ = std::fs::remove_file(&path);
        db::open(path.to_str().unwrap()).expect("open")
    }

    #[test]
    fn project_chat_keeps_the_session_on_the_project() {
        let mut db = temp_db();
        let workspace = db.workspace_id.clone();
        let uid: String = db.conn.query_row("SELECT id FROM users LIMIT 1", [], |row| row.get(0)).unwrap();
        let (_token, token_id) = auth::issue_daemon_token(&db.conn, &uid).unwrap();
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
            &[
                RuntimeInput { provider: "codebuddy", name: "CodeBuddy", version: "1" },
                RuntimeInput { provider: "grok", name: "Grok", version: "1" },
                RuntimeInput { provider: "tcodex", name: "tcodex", version: "1" },
            ],
        )
        .unwrap();
        let runtime = |provider: &str| {
            runtimes.iter().find(|runtime| runtime.provider == provider).unwrap().id.clone()
        };
        let coder = agents::create_agent(&db.conn, &workspace, "编码", &runtime("codebuddy"), "只改这个仓库。").unwrap();
        let grok = agents::create_agent(&db.conn, &workspace, "格罗克", &runtime("grok"), "看这个目录。").unwrap();
        let tcodex = agents::create_agent(&db.conn, &workspace, "代号", &runtime("tcodex"), "还不能聊。").unwrap();
        let chat_box = agents::create_agent(&db.conn, &workspace, "聊天框", &runtime("codebuddy"), "调度。").unwrap();
        let draft = agents::list_agents(&db.conn, &workspace)
            .unwrap()
            .into_iter()
            .find(|agent| agent.name == "工作项草稿")
            .unwrap();
        let alpha: String = db
            .conn
            .query_row("SELECT id FROM projects WHERE name = 'Alpha'", [], |row| row.get(0))
            .unwrap();
        assert!(set_agent(&db.conn, &workspace, &alpha, Some(&chat_box.id)).unwrap_err().message.contains("不能挂"));
        assert!(set_agent(&db.conn, &workspace, &alpha, Some(&draft.id)).unwrap_err().message.contains("不能挂"));
        set_agent(&db.conn, &workspace, &alpha, Some(&tcodex.id)).unwrap();
        store::patch_project(&db.conn, &workspace, &alpha, None, Some("/tmp")).unwrap();
        match send(&db.conn, &workspace, &alpha, "你好", None) {
            Err(err) => assert_eq!(err.message, "这个运行时还不能聊"),
            Ok(_) => panic!("tcodex 不应发送"),
        }
        set_agent(&db.conn, &workspace, &alpha, Some(&coder.id)).unwrap();
        db.conn.execute("UPDATE projects SET work_path = '' WHERE id = ?1", params![alpha]).unwrap();
        match send(&db.conn, &workspace, &alpha, "你好", None) {
            Err(err) => assert_eq!(err.message, "先填写工作路径"),
            Ok(_) => panic!("没有工作路径不应发送"),
        }
        store::patch_project(&db.conn, &workspace, &alpha, None, Some("/tmp")).unwrap();
        let sent = send(&db.conn, &workspace, &alpha, "看一下入口", None).unwrap();
        assert_eq!(sent.phase, "waiting");
        assert_eq!(sent.chat.messages[0].content, "看一下入口");
        let stored: String = db
            .conn
            .query_row(
                "SELECT session_id FROM chat_messages WHERE content = '看一下入口'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored, session_id(&alpha));

        let beta: String = db
            .conn
            .query_row("SELECT id FROM projects WHERE name = 'Beta'", [], |row| row.get(0))
            .unwrap();
        store::patch_project(&db.conn, &workspace, &beta, None, Some("/tmp")).unwrap();
        set_agent(&db.conn, &workspace, &beta, Some(&coder.id)).unwrap();
        let queued = send(&db.conn, &workspace, &beta, "也要聊", None).unwrap();
        assert_eq!(queued.phase, "waiting");

        db.conn
            .execute(
                "UPDATE agents SET acp_connection_count = 1, acp_session_id = 'agent-own' WHERE id = ?1",
                params![coder.id],
            )
            .unwrap();
        assert!(try_claim(&db.conn, &auth, "machine-1").unwrap().is_none());
        db.conn
            .execute("UPDATE agents SET acp_connection_count = 0 WHERE id = ?1", params![coder.id])
            .unwrap();
        let claimed = agents::claim(&mut db.conn, &auth, "machine-1").unwrap().expect("领到项目聊天");
        assert_eq!(claimed.kind, "project");
        assert_eq!(claimed.task_id, alpha);
        assert_eq!(claimed.work_path, "/tmp");
        assert_eq!(claimed.provider, "codebuddy");
        assert!(!claimed.resume);
        assert_eq!(claimed.prompt, "看一下入口");

        agents::record_acp(&db.conn, &workspace, &coder.id, Some("proj-sess"), 1).unwrap();
        let (agent_session, connections): (Option<String>, i64) = db
            .conn
            .query_row(
                "SELECT acp_session_id, acp_connection_count FROM agents WHERE id = ?1",
                params![coder.id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(agent_session.as_deref(), Some("agent-own"));
        assert_eq!(connections, 1);
        let project_session: String = db
            .conn
            .query_row(
                "SELECT chat_acp_session_id FROM projects WHERE id = ?1",
                params![alpha],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(project_session, "proj-sess");
        chat::append_events(
            &db.conn,
            &auth,
            &claimed.run_id,
            &[ChatEventInput {
                seq: 1,
                kind: "thinking".into(),
                tool: None,
                content: "先看入口".into(),
                input_json: None,
            }],
        )
        .unwrap();
        agents::record_acp(&db.conn, &workspace, &coder.id, Some("proj-sess"), 0).unwrap();
        agents::finish(&db.conn, &auth, &alpha, &claimed.run_id, true, "入口在登录页").unwrap();
        let (phase, kept): (String, String) = db
            .conn
            .query_row(
                "SELECT chat_phase, chat_acp_session_id FROM projects WHERE id = ?1",
                params![alpha],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(phase, "idle");
        assert_eq!(kept, "proj-sess");
        let (agent_session, connections): (Option<String>, i64) = db
            .conn
            .query_row(
                "SELECT acp_session_id, acp_connection_count FROM agents WHERE id = ?1",
                params![coder.id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(agent_session.as_deref(), Some("agent-own"));
        assert_eq!(connections, 0);
        let reply: String = db
            .conn
            .query_row(
                "SELECT content FROM chat_messages WHERE session_id = ?1 AND role = 'assistant'",
                params![session_id(&alpha)],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(reply, "入口在登录页");

        let beta_turn = agents::claim(&mut db.conn, &auth, "machine-1").unwrap().expect("领到排队的另一场");
        assert_eq!(beta_turn.task_id, beta);
        assert_eq!(beta_turn.prompt, "也要聊");
        agents::finish(&db.conn, &auth, &beta, &beta_turn.run_id, true, "另一场也回了").unwrap();

        send(&db.conn, &workspace, &alpha, "再看一眼", None).unwrap();
        let again = agents::claim(&mut db.conn, &auth, "machine-1").unwrap().expect("接回会话");
        assert!(again.resume);
        assert_eq!(again.session_id, "proj-sess");
        agents::finish(&db.conn, &auth, &alpha, &again.run_id, true, "还在").unwrap();

        let gamma = store::create_project(&db.conn, &workspace, "Gamma", None, "第三个项目", "/srv/gamma").unwrap();
        set_agent(&db.conn, &workspace, &gamma.id, Some(&grok.id)).unwrap();
        send(&db.conn, &workspace, &gamma.id, "用 grok", None).unwrap();
        let grok_turn = agents::claim(&mut db.conn, &auth, "machine-1").unwrap().expect("grok");
        assert_eq!(grok_turn.provider, "grok");
        assert_eq!(grok_turn.kind, "project");
        assert_eq!(grok_turn.work_path, "/srv/gamma");
        agents::finish(&db.conn, &auth, &gamma.id, &grok_turn.run_id, false, "工作路径不存在").unwrap();

        let body: crate::catalog::EntryBody = serde_json::from_str(r#"{"name":"提交说明"}"#).unwrap();
        let skill = crate::catalog::create(&db.conn, crate::catalog::Catalog::Skills, &workspace, &body).unwrap();
        db.conn
            .execute(
                "INSERT INTO skill_files (skill_id, path, content) VALUES (?1, 'SKILL.md', ?2)",
                params![skill.id, "---\nname: commit_name\n---\n\n# 提名\n"],
            )
            .unwrap();
        agents::replace_mounts(&db.conn, &workspace, &coder.id, &[skill.id.clone()], &[]).unwrap();
        match send(&db.conn, &workspace, &alpha, "用别的", Some("missing-skill")) {
            Err(err) => assert_eq!(err.message, "这个 Skill 没有挂在这个智能体上"),
            Ok(_) => panic!("未挂载的技能不应发送"),
        }
        let named = send(&db.conn, &workspace, &alpha, "帮我写提交说明", Some(&skill.id)).unwrap();
        let message = named.chat.messages.last().unwrap();
        assert_eq!(message.content, "帮我写提交说明");
        assert_eq!(message.skill_name.as_deref(), Some("提交说明"));
        let claimed = agents::claim(&mut db.conn, &auth, "machine-1").unwrap().expect("带技能");
        assert!(claimed.prompt.starts_with("这一句请使用技能「commit_name」，并按其说明执行。"));
        assert!(claimed.prompt.contains("帮我写提交说明"));
        assert!(claimed.skills.iter().any(|item| item.id == skill.id));
        agents::finish(&db.conn, &auth, &alpha, &claimed.run_id, true, "写好了").unwrap();
    }

    #[test]
    fn daemon_restart_recovers_a_stuck_project_chat() {
        let mut db = temp_db();
        let workspace = db.workspace_id.clone();
        let uid: String = db.conn.query_row("SELECT id FROM users LIMIT 1", [], |row| row.get(0)).unwrap();
        let (_token, token_id) = auth::issue_daemon_token(&db.conn, &uid).unwrap();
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
            &[RuntimeInput { provider: "codebuddy", name: "CodeBuddy", version: "1" }],
        )
        .unwrap();
        let coder = agents::create_agent(
            &db.conn,
            &workspace,
            "编码",
            &runtimes[0].id,
            "只改这个仓库。",
        )
        .unwrap();
        let alpha: String = db
            .conn
            .query_row("SELECT id FROM projects WHERE name = 'Alpha'", [], |row| row.get(0))
            .unwrap();
        store::patch_project(&db.conn, &workspace, &alpha, None, Some("/tmp")).unwrap();
        set_agent(&db.conn, &workspace, &alpha, Some(&coder.id)).unwrap();
        send(&db.conn, &workspace, &alpha, "帮我重新部署", None).unwrap();
        let claimed = agents::claim(&mut db.conn, &auth, "machine-1").unwrap().expect("领到项目聊天");
        agents::record_acp(&db.conn, &workspace, &coder.id, Some("proj-sess"), 1).unwrap();
        send(&db.conn, &workspace, &alpha, "帮我看看当前是否有未提交的代码", None).unwrap();
        let stuck: String = db
            .conn
            .query_row("SELECT chat_phase FROM projects WHERE id = ?1", params![alpha], |row| row.get(0))
            .unwrap();
        assert_eq!(stuck, "running");
        assert!(agents::claim(&mut db.conn, &auth, "machine-1").unwrap().is_none());

        let interrupted = agents::recover_interrupted(&db.conn, &auth, "machine-1").unwrap();
        assert_eq!(interrupted, 1);
        let (phase, follow, pending, connections): (String, Option<String>, Option<String>, i64) = db
            .conn
            .query_row(
                "SELECT p.chat_phase, p.chat_follow_up, p.chat_pending_turns, a.acp_connection_count
                 FROM projects p JOIN agents a ON a.id = p.agent_id WHERE p.id = ?1",
                params![alpha],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert_eq!(phase, "waiting");
        assert_eq!(follow.as_deref(), Some("帮我看看当前是否有未提交的代码"));
        assert!(pending.is_none());
        assert_eq!(connections, 0);
        let status: String = db
            .conn
            .query_row("SELECT status FROM chat_runs WHERE id = ?1", params![claimed.run_id], |row| row.get(0))
            .unwrap();
        assert_eq!(status, "failed");
        let reply: String = db
            .conn
            .query_row(
                "SELECT content FROM chat_messages WHERE session_id = ?1 AND role = 'assistant' ORDER BY created_at DESC LIMIT 1",
                params![session_id(&alpha)],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(reply, "本机进程重启，这次运行中断");
        let next = agents::claim(&mut db.conn, &auth, "machine-1").unwrap().expect("收回后领到排队的一句");
        assert_eq!(next.prompt, "帮我看看当前是否有未提交的代码");
        agents::finish(&db.conn, &auth, &alpha, &next.run_id, true, "工作区是干净的").unwrap();
    }
}
