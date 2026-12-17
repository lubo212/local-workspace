use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::agents::{self, ClaimedTask, DaemonAuth};
use crate::auth;
use crate::error::Fail;
use crate::time::now_iso;

pub const SESSION_ID: &str = "qa-chat-session";
const AGENT_NAME: &str = "聊天框";
const AGENT_INSTRUCTIONS: &str = "回答用户的问题，沿用这场对话。";
const EMPTY_REPLY: &str = "这次没有文字回复";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatAgentDto {
    pub id: String,
    pub name: String,
    pub runtime_id: String,
    pub runtime_status: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatEventDto {
    pub seq: i64,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    pub content: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessageDto {
    pub id: String,
    pub role: String,
    pub content: String,
    pub created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub timeline: Vec<ChatEventDto>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatView {
    pub id: String,
    pub phase: String,
    pub agent: Option<ChatAgentDto>,
    pub messages: Vec<ChatMessageDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<ChatRunDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeline: Option<Vec<ChatEventDto>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatRunDto {
    pub id: String,
    pub started_at: String,
}

fn sql_err(err: rusqlite::Error) -> Fail {
    Fail::internal(err.to_string())
}

fn ensure_session(conn: &Connection) -> Result<(), Fail> {
    let now = now_iso();
    conn.execute(
        "INSERT OR IGNORE INTO chat_sessions (
            id, agent_id, cli_session_id, follow_up, phase, created_at, updated_at
         ) VALUES (?1, NULL, NULL, NULL, 'idle', ?2, ?2)",
        params![SESSION_ID, now],
    )
    .map_err(sql_err)?;
    Ok(())
}

struct NamedAgent {
    id: String,
    runtime_id: String,
    runtime_status: String,
}

fn named_agent(conn: &Connection) -> Result<Option<NamedAgent>, Fail> {
    let workspace_id = agents::shared_workspace(conn)?;
    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT id, runtime_id FROM agents
             WHERE name = ?1 AND archived = 0
             ORDER BY created_at ASC
             LIMIT 1",
            params![AGENT_NAME],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(sql_err)?;
    let Some((id, runtime_id)) = row else {
        return Ok(None);
    };
    let status = agents::list_runtimes(conn, &workspace_id)?
        .into_iter()
        .find(|runtime| runtime.id == runtime_id)
        .map(|runtime| runtime.status)
        .unwrap_or_else(|| "offline".to_string());
    Ok(Some(NamedAgent {
        id,
        runtime_id,
        runtime_status: status,
    }))
}

fn bind_named_agent(conn: &Connection) -> Result<Option<NamedAgent>, Fail> {
    ensure_session(conn)?;
    let agent = named_agent(conn)?;
    let Some(agent) = agent else {
        return Ok(None);
    };
    let previous_runtime: Option<String> = conn
        .query_row(
            "SELECT a.runtime_id
             FROM chat_sessions s
             JOIN agents a ON a.id = s.agent_id
             WHERE s.id = ?1",
            params![SESSION_ID],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    if previous_runtime.as_deref().is_some_and(|runtime| runtime != agent.runtime_id) {
        conn.execute(
            "UPDATE chat_sessions SET cli_session_id = NULL WHERE id = ?1",
            params![SESSION_ID],
        )
        .map_err(sql_err)?;
    }
    let now = now_iso();
    conn.execute(
        "UPDATE chat_sessions SET agent_id = ?1, updated_at = ?2
         WHERE id = ?3 AND agent_id IS NOT ?1",
        params![agent.id, now, SESSION_ID],
    )
    .map_err(sql_err)?;
    Ok(Some(agent))
}

pub fn view(conn: &Connection) -> Result<ChatView, Fail> {
    let agent = bind_named_agent(conn)?;
    let phase: String = conn
        .query_row(
            "SELECT phase FROM chat_sessions WHERE id = ?1",
            params![SESSION_ID],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    let run = if phase == "running" { running_run(conn)? } else { None };
    let events = load_events(conn, run.as_ref().map(|run| run.id.as_str()))?;
    let mut stmt = conn
        .prepare(
            "SELECT m.id, m.role, m.content, m.created_at, m.run_id
             FROM chat_messages m LEFT JOIN chat_runs r ON r.id = m.run_id
             WHERE m.session_id = ?1
             ORDER BY COALESCE(r.started_at, m.created_at), m.rowid",
        )
        .map_err(sql_err)?;
    let messages = stmt
        .query_map(params![SESSION_ID], |row| {
            let run_id: Option<String> = row.get(4)?;
            let timeline = run_id
                .as_ref()
                .and_then(|id| events.get(id))
                .map(|items| process_events(items))
                .unwrap_or_default();
            Ok(ChatMessageDto {
                id: row.get(0)?,
                role: row.get(1)?,
                content: row.get(2)?,
                created_at: row.get(3)?,
                run_id,
                timeline,
            })
        })
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    let timeline = run.as_ref().and_then(|run| events.get(&run.id)).cloned();
    Ok(ChatView {
        id: SESSION_ID.to_string(),
        phase,
        agent: agent.map(|agent| ChatAgentDto {
            id: agent.id,
            name: AGENT_NAME.to_string(),
            runtime_id: agent.runtime_id,
            runtime_status: agent.runtime_status,
        }),
        messages,
        run,
        timeline,
    })
}

fn process_events(items: &[ChatEventDto]) -> Vec<ChatEventDto> {
    items
        .iter()
        .filter(|event| event.kind != "text")
        .cloned()
        .collect()
}

fn running_run(conn: &Connection) -> Result<Option<ChatRunDto>, Fail> {
    conn.query_row(
        "SELECT id, started_at FROM chat_runs
         WHERE session_id = ?1 AND status = 'running'
         ORDER BY started_at DESC
         LIMIT 1",
        params![SESSION_ID],
        |row| Ok(ChatRunDto { id: row.get(0)?, started_at: row.get(1)? }),
    )
    .optional()
    .map_err(sql_err)
}

fn load_events(
    conn: &Connection,
    active_run: Option<&str>,
) -> Result<std::collections::HashMap<String, Vec<ChatEventDto>>, Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT run_id, seq, kind,
                    CASE WHEN kind = 'text' AND run_id IS NOT ?2 THEN NULL ELSE tool END,
                    CASE WHEN kind = 'text' AND run_id IS NOT ?2 THEN '' ELSE content END
             FROM chat_events
             WHERE session_id = ?1
             ORDER BY run_id, seq",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![SESSION_ID, active_run], |row| {
            Ok((
                row.get::<_, String>(0)?,
                ChatEventDto {
                    seq: row.get(1)?,
                    kind: row.get(2)?,
                    tool: row.get(3)?,
                    content: row.get(4)?,
                },
            ))
        })
        .map_err(sql_err)?;
    let mut grouped = std::collections::HashMap::new();
    for row in rows {
        let (run_id, event) = row.map_err(sql_err)?;
        let items = grouped.entry(run_id).or_insert_with(Vec::<ChatEventDto>::new);
        if let Some(last) = items.last_mut().filter(|last|
            last.kind == event.kind
                && matches!(event.kind.as_str(), "text" | "thinking")
                && last.content.len() + event.content.len() <= 8000
        ) {
            last.content.push_str(&event.content);
        } else {
            items.push(event);
        }
    }
    Ok(grouped)
}

pub fn ensure_agent(conn: &Connection, runtime_id: &str) -> Result<ChatView, Fail> {
    ensure_session(conn)?;
    if named_agent(conn)?.is_none() {
        let workspace_id = agents::shared_workspace(conn)?;
        agents::create_agent(conn, &workspace_id, AGENT_NAME, AGENT_INSTRUCTIONS, runtime_id)?;
    }
    view(conn)
}

pub fn send(conn: &Connection, body: &str) -> Result<ChatView, Fail> {
    let body = body.trim();
    if body.is_empty() || body.chars().count() > 8000 {
        return Err(Fail::bad("内容无效"));
    }
    let tx = conn.unchecked_transaction().map_err(sql_err)?;
    ensure_session(&tx)?;
    let phase: String = tx.query_row(
        "SELECT phase FROM chat_sessions WHERE id = ?1",
        params![SESSION_ID],
        |row| row.get(0),
    ).map_err(sql_err)?;
    if phase != "idle" {
        return Err(Fail::conflict("请等上一轮回复结束后再发送"));
    }
    let agent = bind_named_agent(&tx)?.ok_or_else(|| Fail::bad("还没有名为「聊天框」的智能体"))?;
    if agent.runtime_status != "online" {
        return Err(Fail::bad("运行时不在线"));
    }
    let now = now_iso();
    tx.execute(
        "INSERT INTO chat_messages (id, session_id, role, content, created_at)
         VALUES (?1, ?2, 'user', ?3, ?4)",
        params![auth::new_id(), SESSION_ID, body, now],
    )
    .map_err(sql_err)?;
    tx.execute(
        "UPDATE chat_sessions
         SET follow_up = ?1, phase = 'waiting', updated_at = ?2
         WHERE id = ?3",
        params![body, now, SESSION_ID],
    )
    .map_err(sql_err)?;
    let next = view(&tx)?;
    tx.commit().map_err(sql_err)?;
    Ok(next)
}

pub fn try_claim(conn: &Connection, auth: &DaemonAuth, daemon_id: &str) -> Result<Option<ClaimedTask>, Fail> {
    ensure_session(conn)?;
    let row: Option<(Option<String>, String, String, String, String)> = conn
        .query_row(
            "SELECT s.follow_up, a.id, a.instructions, r.provider, r.id
             FROM chat_sessions s
             JOIN agents a ON a.id = s.agent_id
             JOIN runtimes r ON r.id = a.runtime_id
             WHERE s.id = ?1
               AND s.phase = 'waiting'
               AND a.name = ?2
               AND a.archived = 0
               AND r.daemon_id = ?3",
            params![SESSION_ID, AGENT_NAME, daemon_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        )
        .optional()
        .map_err(sql_err)?;
    let Some((follow_up, agent_id, instructions, provider, runtime_id)) = row else {
        return Ok(None);
    };
    let prompt = follow_up.unwrap_or_default().trim().to_string();
    if prompt.is_empty() {
        conn.execute(
            "UPDATE chat_sessions SET phase = 'idle', follow_up = NULL, updated_at = ?1 WHERE id = ?2",
            params![now_iso(), SESSION_ID],
        )
        .map_err(sql_err)?;
        return Ok(None);
    }
    let api_credential = Some(auth::account_credential(conn, &auth.user_id)?);
    let stored: Option<String> = conn
        .query_row(
            "SELECT acp_session_id FROM agents WHERE id = ?1",
            params![agent_id],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    let session_id = stored.unwrap_or_default().trim().to_string();
    let resume = !session_id.is_empty();
    let now = now_iso();
    let run_id = auth::new_id();
    conn.execute(
        "INSERT INTO chat_runs (
            id, session_id, agent_id, runtime_id, daemon_token_id, status, error, started_at, finished_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, 'running', NULL, ?6, NULL)",
        params![run_id, SESSION_ID, agent_id, runtime_id, auth.token_id, now],
    )
    .map_err(sql_err)?;
    conn.execute(
        "UPDATE chat_sessions SET follow_up = NULL, phase = 'running', updated_at = ?1 WHERE id = ?2",
        params![now, SESSION_ID],
    )
    .map_err(sql_err)?;
    Ok(Some(ClaimedTask {
        kind: "chat".to_string(),
        run_id,
        task_id: SESSION_ID.to_string(),
        title: "答疑".to_string(),
        description_md: String::new(),
        agent_id,
        instructions,
        provider,
        runtime_id,
        session_id,
        resume,
        prompt,
        api_credential,
    }))
}

pub fn finish_if_chat(
    conn: &Connection,
    auth: &DaemonAuth,
    task_id: &str,
    run_id: &str,
    ok: bool,
    summary: &str,
) -> Result<bool, Fail> {
    if task_id != SESSION_ID {
        return Ok(false);
    }
    let tx = conn.unchecked_transaction().map_err(sql_err)?;
    let conn = &tx;
    let row: Option<(String, String, Option<String>)> = conn
        .query_row(
            "SELECT status, daemon_token_id, finished_at FROM chat_runs WHERE id = ?1 AND session_id = ?2",
            params![run_id, SESSION_ID],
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
        EMPTY_REPLY.to_string()
    } else {
        summary.trim().to_string()
    };
    let now = now_iso();
    conn.execute(
        "INSERT INTO chat_messages (id, session_id, role, content, created_at, run_id)
         VALUES (?1, ?2, 'assistant', ?3, ?4, ?5)",
        params![auth::new_id(), SESSION_ID, text, now, run_id],
    )
    .map_err(sql_err)?;
    if ok {
        conn.execute(
            "UPDATE chat_runs SET status = 'succeeded', error = NULL, finished_at = ?1 WHERE id = ?2",
            params![now, run_id],
        )
        .map_err(sql_err)?;
    } else {
        conn.execute(
            "UPDATE chat_runs SET status = 'failed', error = ?1, finished_at = ?2 WHERE id = ?3",
            params![text, now, run_id],
        )
        .map_err(sql_err)?;
    }
    let follow_up: Option<String> = conn
        .query_row(
            "SELECT follow_up FROM chat_sessions WHERE id = ?1",
            params![SESSION_ID],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    let phase = if follow_up.as_deref().map(str::trim).is_some_and(|value| !value.is_empty()) {
        "waiting"
    } else {
        "idle"
    };
    conn.execute(
        "UPDATE chat_sessions SET phase = ?1, updated_at = ?2 WHERE id = ?3",
        params![phase, now, SESSION_ID],
    )
    .map_err(sql_err)?;
    tx.commit().map_err(sql_err)?;
    Ok(true)
}

pub struct ChatEventInput {
    pub seq: i64,
    pub kind: String,
    pub tool: Option<String>,
    pub content: String,
    pub input_json: Option<String>,
}

pub fn append_events(
    conn: &Connection,
    auth: &DaemonAuth,
    run_id: &str,
    events: &[ChatEventInput],
) -> Result<(), Fail> {
    if events.is_empty() {
        return Ok(());
    }
    if events.len() > 40 {
        return Err(Fail::bad("一次上报太多"));
    }
    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT status, daemon_token_id FROM chat_runs WHERE id = ?1 AND session_id = ?2",
            params![run_id, SESSION_ID],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(sql_err)?;
    let Some((status, token_id)) = row else {
        return Err(Fail::not_found("这次答疑不存在"));
    };
    if token_id != auth.token_id {
        return Err(Fail::forbidden("只有领走它的本机进程能上报过程"));
    }
    if status != "running" {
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
            "INSERT OR IGNORE INTO chat_events (
                id, session_id, run_id, seq, kind, tool, content, input_json, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                format!("{run_id}:{}", event.seq),
                SESSION_ID,
                run_id,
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

fn clip_chars(value: &str, max: usize) -> String {
    value.chars().take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::{register, RuntimeInput};
    use crate::db;
    use crate::store::{self, CreateTask};

    fn temp_db() -> db::Db {
        let path = std::env::temp_dir().join(format!("goosefs-chat-{}.sqlite", auth::new_id()));
        let _ = std::fs::remove_file(&path);
        db::open(path.to_str().unwrap()).expect("open")
    }

    fn user_id(conn: &Connection) -> String {
        conn.query_row("SELECT id FROM users WHERE account = 'demo'", [], |row| row.get(0))
            .unwrap()
    }

    fn ready() -> (db::Db, DaemonAuth, String) {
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
        let runtime_id = runtimes[0].id.clone();
        (db, auth, runtime_id)
    }

    #[test]
    fn qa_session_stays_one_conversation() {
        let (mut db, auth, runtime_id) = ready();
        let conn = &mut db.conn;
        let first = view(conn).unwrap();
        let second = view(conn).unwrap();
        assert_eq!(first.id, SESSION_ID);
        assert_eq!(second.id, first.id);
        assert!(first.agent.is_none());
        let rejected = send(conn, "你好").unwrap_err();
        assert_eq!(rejected.status, 400);

        let created = ensure_agent(conn, &runtime_id).unwrap();
        assert_eq!(created.id, SESSION_ID);
        assert_eq!(created.agent.as_ref().unwrap().name, AGENT_NAME);
        let again = ensure_agent(conn, &runtime_id).unwrap();
        assert_eq!(again.agent.as_ref().unwrap().id, created.agent.as_ref().unwrap().id);

        let tasks_before: i64 = conn.query_row("SELECT COUNT(*) FROM tasks", [], |row| row.get(0)).unwrap();
        let (project_id, todo): (String, String) = (
            conn.query_row(
                "SELECT id FROM projects WHERE workspace_id = ?1 AND slug = 'alpha'",
                params![db.workspace_id],
                |row| row.get(0),
            )
            .unwrap(),
            conn.query_row(
                "SELECT id FROM board_columns WHERE workspace_id = ?1 AND key = 'todo'",
                params![db.workspace_id],
                |row| row.get(0),
            )
            .unwrap(),
        );
        let board = store::create_task(
            conn,
            &project_id,
            &todo,
            CreateTask {
                title: "看板上的待办",
                column_id: Some(&todo),
                parent_id: None,
                priority: None,
                label_ids: &[],
                start_at: None,
                due_at: None,
                description_md: None,
                agent_id: Some(&created.agent.as_ref().unwrap().id),
                theme_id: None,
            },
        )
        .unwrap();

        let sent = send(conn, "第一句").unwrap();
        assert_eq!(send(conn, "等待时发送").unwrap_err().code, "conflict");
        let claimed = agents::claim(conn, &auth, "machine-1").unwrap().unwrap();
        assert_eq!(claimed.kind, "chat");
        assert_eq!(claimed.task_id, SESSION_ID);
        assert_ne!(claimed.task_id, board.id);
        assert!(!claimed.resume);
        assert_eq!(claimed.prompt, "第一句");
        assert!(claimed.session_id.is_empty());
        let credential = claimed.api_credential.clone().unwrap();
        assert_eq!(credential, auth::account_credential(conn, &auth.user_id).unwrap());
        assert!(!claimed.prompt.contains(&credential));
        assert!(!serde_json::to_string(&sent).unwrap().contains(&credential));
        assert!(auth::resolve_access(conn, Some(&credential)).unwrap().is_some());
        let session = auth::login(conn, "demo", &auth::bootstrap_password()).unwrap().unwrap();
        assert_eq!(
            auth::resolve_access(conn, Some(&session.token)).unwrap().unwrap().id,
            auth.user_id
        );
        let agent_id = created.agent.as_ref().unwrap().id.clone();
        agents::record_acp(conn, &db.workspace_id, &agent_id, Some("sess-chat"), 0).unwrap();

        assert_eq!(send(conn, "运行时发送").unwrap_err().code, "conflict");
        assert_eq!(view(conn).unwrap().messages.len(), 1);
        let board_claim = agents::claim(conn, &auth, "machine-1").unwrap().unwrap();
        assert_eq!(board_claim.kind, "board");
        assert_eq!(board_claim.task_id, board.id);

        agents::finish(conn, &auth, &claimed.task_id, &claimed.run_id, true, "回答第一句").unwrap();
        assert!(auth::resolve_access(conn, Some(&credential)).unwrap().is_some());
        send(conn, "第二句").unwrap();
        let next = agents::claim(conn, &auth, "machine-1").unwrap().unwrap();
        assert_eq!(next.kind, "chat");
        assert!(next.resume);
        assert_eq!(next.session_id, "sess-chat");
        assert_eq!(next.prompt, "第二句");
        assert_eq!(next.api_credential.as_deref(), Some(credential.as_str()));
        agents::finish(conn, &auth, &next.task_id, &next.run_id, true, "").unwrap();

        let done = view(conn).unwrap();
        assert_eq!(done.id, SESSION_ID);
        assert_eq!(done.phase, "idle");
        assert_eq!(done.messages.len(), 4);
        assert_eq!(done.messages[3].content, EMPTY_REPLY);
        let tasks_after: i64 = conn.query_row("SELECT COUNT(*) FROM tasks", [], |row| row.get(0)).unwrap();
        assert_eq!(tasks_after, tasks_before + 1);
        let column: String = conn
            .query_row(
                "SELECT c.key FROM tasks t JOIN board_columns c ON c.id = t.column_id WHERE t.id = ?1",
                params![board.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(column, "in_progress");
    }

    #[test]
    fn live_timeline_becomes_the_reply_process() {
        let (mut db, auth, runtime_id) = ready();
        let conn = &mut db.conn;
        ensure_agent(conn, &runtime_id).unwrap();
        send(conn, "在吗").unwrap();
        let claimed = agents::claim(conn, &auth, "machine-1").unwrap().unwrap();
        append_events(
            conn,
            &auth,
            &claimed.run_id,
            &[
                ChatEventInput {
                    seq: 1,
                    kind: "thinking".into(),
                    tool: None,
                    content: "先看问题".into(),
                    input_json: None,
                },
                ChatEventInput {
                    seq: 2,
                    kind: "tool_use".into(),
                    tool: Some("Bash".into()),
                    content: "pwd".into(),
                    input_json: Some(r#"{"command":"pwd"}"#.into()),
                },
                ChatEventInput {
                    seq: 2,
                    kind: "text".into(),
                    tool: None,
                    content: "重复的不该再写一行".into(),
                    input_json: None,
                },
                ChatEventInput {
                    seq: 3,
                    kind: "text".into(),
                    tool: None,
                    content: "过程中的句子\n".into(),
                    input_json: None,
                },
                ChatEventInput {
                    seq: 4,
                    kind: "text".into(),
                    tool: None,
                    content: "    第二行".into(),
                    input_json: None,
                },
            ],
        )
        .unwrap();
        let live = view(conn).unwrap();
        assert_eq!(live.run.unwrap().id, claimed.run_id);
        let timeline = live.timeline.expect("进行中要带过程");
        assert_eq!(timeline.len(), 3);
        assert_eq!(timeline[0].kind, "thinking");
        assert_eq!(timeline[2].content, "过程中的句子\n    第二行");
        agents::finish(conn, &auth, &claimed.task_id, &claimed.run_id, true, "最终回答").unwrap();
        let done = view(conn).unwrap();
        assert!(done.timeline.is_none());
        let reply = done.messages.iter().find(|message| message.role == "assistant").unwrap();
        assert_eq!(reply.content, "最终回答");
        assert_eq!(reply.run_id.as_deref(), Some(claimed.run_id.as_str()));
        assert_eq!(reply.timeline.len(), 2);
        assert!(reply.timeline.iter().all(|event| event.kind != "text"));
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM chat_events WHERE run_id = ?1", params![claimed.run_id], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 4);
    }

    #[test]
    fn offline_runtime_rejects_send() {
        let (db, _auth, runtime_id) = ready();
        let conn = &db.conn;
        ensure_agent(conn, &runtime_id).unwrap();
        conn.execute(
            "UPDATE runtimes SET last_seen_at = '2000-01-01T00:00:00.000Z', status = 'online' WHERE id = ?1",
            params![runtime_id],
        )
        .unwrap();
        let err = send(conn, "还在吗").unwrap_err();
        assert_eq!(err.status, 400);
        assert_eq!(err.message, "运行时不在线");
    }
}
