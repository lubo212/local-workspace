use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::agents::{self, ClaimedTask, DaemonAuth};
use crate::auth;
use crate::error::Fail;
use crate::time::now_iso;

pub const SESSION_ID: &str = "qa-chat-session";
pub(crate) const AGENT_NAME: &str = "聊天框";
pub(crate) const PREVIOUS_AGENT_DESCRIPTION: &str = "回答用户的问题，沿用这场对话。";
pub(crate) const AGENT_DESCRIPTION_BEFORE_DRAFTS: &str = "你是当前工作区的调度者。管理项目，把需求拆成任务卡片，分派或修改已有卡片。需求不清楚时，用 work_item_context 读取该项目的 workPath，只在这个目录检索。项目列表不带工作路径，聊天的当前目录也不是项目目录。不实现卡片上的工作：不改代码、不跑测试、不提交。";
pub(crate) const AGENT_DESCRIPTION_AUTO_DRAFT: &str = "你是当前工作区的调度者。管理项目，把需求拆成任务卡片，分派或修改已有卡片。需求不清楚时，用 work_item_context 读取该项目的 workPath，只在这个目录检索。项目列表不带工作路径，聊天的当前目录也不是项目目录。不实现卡片上的工作：不改代码、不跑测试、不提交。用户提出一条新需求且项目已经明确时，创建一张工作项草稿，回复卡片标题后结束，不要在这场主聊天里继续拆子项。项目不明确时只问项目，不建卡。";
pub(crate) const AGENT_DESCRIPTION: &str = "你是当前工作区的调度者。管理项目，把需求拆成任务卡片，分派或修改已有卡片。需求不清楚时，用 work_item_context 读取该项目的 workPath，只在这个目录检索。项目列表不带工作路径，聊天的当前目录也不是项目目录。不实现卡片上的工作：不改代码、不跑测试、不提交。简单需求直接录入正式工作项。只有用户点名 bollu-requirement-create 时，才创建一张工作项草稿，回复卡片标题后结束，不要在这场主聊天里继续拆子项。";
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
pub struct ChatAttachmentDto {
    pub id: String,
    pub name: String,
    pub mime: String,
    pub size: i64,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<ChatAttachmentDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skill_name: Option<String>,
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
    #[serde(default)]
    pub queued_count: i64,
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
    let events = load_events(conn, SESSION_ID, run.as_ref().map(|run| run.id.as_str()))?;
    let mut messages = {
        let mut stmt = conn
            .prepare(
                "SELECT m.id, m.role, m.content, m.created_at, m.run_id, m.skill_name
                 FROM chat_messages m LEFT JOIN chat_runs r ON r.id = m.run_id
                 WHERE m.session_id = ?1
                 ORDER BY COALESCE(r.started_at, m.created_at), m.rowid",
            )
            .map_err(sql_err)?;
        let mapped = stmt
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
                    attachments: Vec::new(),
                    run_id,
                    skill_name: row.get(5)?,
                    timeline,
                })
            })
            .map_err(sql_err)?;
        mapped.collect::<Result<Vec<_>, _>>().map_err(sql_err)?
    };
    fill_message_attachments(conn, SESSION_ID, &mut messages)?;
    let timeline = run.as_ref().and_then(|run| events.get(&run.id)).cloned();
    let pending: Option<String> = conn
        .query_row(
            "SELECT pending_turns FROM chat_sessions WHERE id = ?1",
            params![SESSION_ID],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?
        .flatten();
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
        queued_count: crate::chat_queue::queued_count(pending.as_deref()),
    })
}

pub(crate) fn process_events(items: &[ChatEventDto]) -> Vec<ChatEventDto> {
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

pub(crate) fn load_events(
    conn: &Connection,
    session_id: &str,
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
        .query_map(params![session_id, active_run], |row| {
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
        agents::create_agent(conn, &workspace_id, AGENT_NAME, runtime_id, AGENT_DESCRIPTION)?;
    }
    agents::lock_required_agents(conn)?;
    view(conn)
}

pub struct IncomingFile {
    pub name: String,
    pub mime: String,
    pub bytes: Vec<u8>,
}

impl IncomingFile {
    fn mime_is_recorded(&self) -> bool {
        !self.mime.contains('\0')
    }
}

/// 与守护进程小队共享区同一默认根。可用环境变量 `SHARE_ROOT` 覆盖。
pub const DEFAULT_SHARE_ROOT: &str = "/agentdrive/Anydev/bollu/share";
pub const ATTACHMENT_SUBDIR: &str = "chat-attachments";
pub const TASK_ATTACHMENT_SUBDIR: &str = "task-attachments";

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

pub fn legacy_attachment_dir(database: &Path) -> PathBuf {
    database
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(ATTACHMENT_SUBDIR)
}

/// 解析附件根目录。优先 `ATTACHMENT_ROOT`，其次 `SHARE_ROOT/chat-attachments`。
/// 默认 share 根或其父目录在本机存在时，用 `<share>/chat-attachments`。
/// 只有 API 看不见 share 树时，才退回 `DATABASE_PATH` 旁边的旧目录。
pub fn resolve_attachment_root(
    database: &Path,
    attachment_root: Option<&Path>,
    share_root: Option<&Path>,
    default_share: &Path,
) -> PathBuf {
    if let Some(root) = attachment_root {
        return root.to_path_buf();
    }
    if let Some(share) = share_root {
        return share.join(ATTACHMENT_SUBDIR);
    }
    if default_share.is_dir() || default_share.parent().is_some_and(Path::is_dir) {
        return default_share.join(ATTACHMENT_SUBDIR);
    }
    legacy_attachment_dir(database)
}

pub fn attachment_dir(database: &Path) -> PathBuf {
    resolve_attachment_root(
        database,
        env_path("ATTACHMENT_ROOT").as_deref(),
        env_path("SHARE_ROOT").as_deref(),
        Path::new(DEFAULT_SHARE_ROOT),
    )
}

/// 工作项附件根：聊天附件根的兄弟目录 `task-attachments`。
pub fn task_attachment_dir_from_chat_root(chat_root: &Path) -> PathBuf {
    chat_root
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(TASK_ATTACHMENT_SUBDIR)
}

/// 会话目录名。主聊天固定 `qa-chat-session`。
/// 不用 `agents.acp_session_id`：它在首次 ACP 之前是空的，换运行时还会被清空。
pub fn attachment_session_key(session_id: &str) -> Result<&str, Fail> {
    let key = session_id.trim();
    if key.is_empty()
        || key == "."
        || key == ".."
        || key.len() > 120
        || !key
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    {
        return Err(Fail::internal("会话目录无效"));
    }
    Ok(key)
}

pub fn session_attachment_dir(root: &Path, session_id: &str) -> Result<PathBuf, Fail> {
    Ok(root.join(attachment_session_key(session_id)?))
}

pub fn attachment_file_path(root: &Path, session_id: &str, id: &str) -> Result<PathBuf, Fail> {
    Ok(session_attachment_dir(root, session_id)?.join(id))
}

fn attachment_session_for(conn: &Connection, id: &str) -> Result<Option<String>, Fail> {
    let session: Option<String> = conn
        .query_row(
            "SELECT m.session_id
             FROM chat_attachments a
             JOIN chat_messages m ON m.id = a.message_id
             WHERE a.id = ?1",
            params![id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    if session.is_some() {
        return Ok(session);
    }
    conn.query_row(
        "SELECT 'squad-' || m.squad_id
         FROM chat_attachments a
         JOIN squad_room_messages m ON m.id = a.message_id
         WHERE a.id = ?1",
        params![id],
        |row| row.get(0),
    )
    .optional()
    .map_err(sql_err)
}

fn move_file(from: &Path, to: &Path) -> Result<(), Fail> {
    if from == to {
        return Ok(());
    }
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).map_err(|err| Fail::internal(format!("附件目录失败: {err}")))?;
    }
    if to.exists() {
        fs::remove_file(from).map_err(|err| Fail::internal(format!("清理旧附件失败: {err}")))?;
        return Ok(());
    }
    match fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(_) => {
            fs::copy(from, to).map_err(|err| Fail::internal(format!("迁移附件失败: {err}")))?;
            fs::remove_file(from).map_err(|err| Fail::internal(format!("清理旧附件失败: {err}")))?;
            Ok(())
        }
    }
}

fn migrate_flat_files(conn: &Connection, from_dir: &Path, new_root: &Path) -> Result<usize, Fail> {
    if !from_dir.is_dir() {
        return Ok(0);
    }
    let mut moved = 0;
    let entries = fs::read_dir(from_dir).map_err(|err| Fail::internal(format!("读取旧附件失败: {err}")))?;
    for entry in entries {
        let entry = entry.map_err(|err| Fail::internal(format!("读取旧附件失败: {err}")))?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
            continue;
        };
        if uuid::Uuid::parse_str(name).is_err() {
            continue;
        }
        let Some(session_id) = attachment_session_for(conn, name)? else {
            continue;
        };
        let dest = attachment_file_path(new_root, &session_id, name)?;
        if path == dest {
            continue;
        }
        move_file(&path, &dest)?;
        moved += 1;
    }
    Ok(moved)
}

/// 把旧的扁平 `chat-attachments/<uuid>` 迁到 `<root>/<session-id>/<uuid>`。
/// 不打开、不删除 SQLite。旧目录不存在或没有可迁文件时直接返回。
pub fn migrate_legacy_attachments(conn: &Connection, database: &Path, new_root: &Path) -> Result<usize, Fail> {
    let legacy = legacy_attachment_dir(database);
    let mut moved = migrate_flat_files(conn, &legacy, new_root)?;
    moved += migrate_flat_files(conn, new_root, new_root)?;
    Ok(moved)
}

fn read_attachment_bytes(root: &Path, legacy: &Path, session_id: &str, id: &str) -> Result<Vec<u8>, Fail> {
    let nested = attachment_file_path(root, session_id, id)?;
    if let Ok(bytes) = fs::read(&nested) {
        return Ok(bytes);
    }
    if let Ok(bytes) = fs::read(root.join(id)) {
        return Ok(bytes);
    }
    if legacy != root {
        if let Ok(bytes) = fs::read(legacy.join(session_id).join(id)) {
            return Ok(bytes);
        }
        if let Ok(bytes) = fs::read(legacy.join(id)) {
            return Ok(bytes);
        }
    }
    Err(Fail::not_found("附件不存在"))
}

pub fn send(conn: &Connection, body: &str) -> Result<ChatView, Fail> {
    send_with(conn, Path::new("."), body, &[], None)
}

pub fn send_with(
    conn: &Connection,
    dir: &Path,
    body: &str,
    files: &[IncomingFile],
    skill_id: Option<&str>,
) -> Result<ChatView, Fail> {
    let body = body.trim();
    if (body.is_empty() && files.is_empty()) || body.chars().count() > 8000 {
        return Err(Fail::bad("内容无效"));
    }
    let prepared = prepare_files(files)?;
    let tx = conn.unchecked_transaction().map_err(sql_err)?;
    ensure_session(&tx)?;
    let (phase, pending_turns): (String, Option<String>) = tx
        .query_row(
            "SELECT phase, pending_turns FROM chat_sessions WHERE id = ?1",
            params![SESSION_ID],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(sql_err)?;
    let agent = bind_named_agent(&tx)?.ok_or_else(|| Fail::bad("还没有名为「聊天框」的智能体"))?;
    if agent.runtime_status != "online" {
        return Err(Fail::bad("运行时不在线"));
    }
    let focus = resolve_focus(&tx, &agent.id, skill_id)?;
    let stored = write_files(dir, SESSION_ID, &prepared)?;
    let mut pending = PendingFiles {
        paths: stored.iter().map(|file| file.path.clone()).collect(),
        keep: false,
    };
    let now = now_iso();
    let message_id = auth::new_id();
    tx.execute(
        "INSERT INTO chat_messages (id, session_id, role, content, created_at, skill_name)
         VALUES (?1, ?2, 'user', ?3, ?4, ?5)",
        params![message_id, SESSION_ID, body, now, focus.as_ref().map(|(_, name)| name.as_str())],
    )
    .map_err(sql_err)?;
    for file in &stored {
        tx.execute(
            "INSERT INTO chat_attachments (id, message_id, name, mime, size) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![file.id, message_id, file.name, file.mime, file.size],
        )
        .map_err(sql_err)?;
    }
    if phase == "idle" {
        tx.execute(
            "UPDATE chat_sessions
             SET follow_up = ?1, phase = 'waiting', focus_skill_id = ?2, follow_up_message_id = ?3, updated_at = ?4
             WHERE id = ?5",
            params![
                body,
                focus.as_ref().map(|(id, _)| id.as_str()),
                message_id,
                now,
                SESSION_ID
            ],
        )
        .map_err(sql_err)?;
    } else {
        let queued = crate::chat_queue::push(
            pending_turns.as_deref(),
            crate::chat_queue::PendingTurn {
                text: body.to_string(),
                skill_id: focus.as_ref().map(|(id, _)| id.clone()),
                message_id: Some(message_id),
            },
        );
        tx.execute(
            "UPDATE chat_sessions SET pending_turns = ?1, updated_at = ?2 WHERE id = ?3",
            params![queued, now, SESSION_ID],
        )
        .map_err(sql_err)?;
    }
    let next = view(&tx)?;
    tx.commit().map_err(sql_err)?;
    pending.keep = true;
    Ok(next)
}

pub fn read_attachment(conn: &Connection, dir: &Path, id: &str) -> Result<(String, String, Vec<u8>), Fail> {
    read_attachment_with_legacy(conn, dir, dir, id)
}

pub fn read_attachment_with_legacy(
    conn: &Connection,
    dir: &Path,
    legacy: &Path,
    id: &str,
) -> Result<(String, String, Vec<u8>), Fail> {
    if uuid::Uuid::parse_str(id).is_err() {
        return Err(Fail::not_found("附件不存在"));
    }
    let Some((name, mime, session_id)) = attachment_record(conn, id)? else {
        return Err(Fail::not_found("附件不存在"));
    };
    let bytes = read_attachment_bytes(dir, legacy, &session_id, id)?;
    Ok((mime, name, bytes))
}

fn attachment_record(conn: &Connection, id: &str) -> Result<Option<(String, String, String)>, Fail> {
    let row: Option<(String, String, String)> = conn
        .query_row(
            "SELECT a.name, a.mime, m.session_id
             FROM chat_attachments a
             JOIN chat_messages m ON m.id = a.message_id
             WHERE a.id = ?1",
            params![id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(sql_err)?;
    if row.is_some() {
        return Ok(row);
    }
    conn.query_row(
        "SELECT a.name, a.mime, 'squad-' || m.squad_id
         FROM chat_attachments a
         JOIN squad_room_messages m ON m.id = a.message_id
         WHERE a.id = ?1",
        params![id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )
    .optional()
    .map_err(sql_err)
}

fn resolve_focus(conn: &Connection, agent_id: &str, skill_id: Option<&str>) -> Result<Option<(String, String)>, Fail> {
    let Some(skill_id) = skill_id.map(str::trim).filter(|id| !id.is_empty()) else {
        return Ok(None);
    };
    let workspace_id = agents::shared_workspace(conn)?;
    let mounted = agents::mounts(conn, &workspace_id, agent_id)?;
    let found = mounted
        .skills
        .into_iter()
        .find(|skill| skill.id == skill_id)
        .ok_or_else(|| Fail::bad("这个 Skill 没有挂在聊天框上"))?;
    Ok(Some((found.id, found.name)))
}

fn skill_file_name(conn: &Connection, skill_id: &str) -> Result<Option<String>, Fail> {
    let content: Option<String> = conn
        .query_row(
            "SELECT content FROM skill_files WHERE skill_id = ?1 AND path = 'SKILL.md'",
            params![skill_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    Ok(content.as_deref().and_then(frontmatter_name))
}

fn frontmatter_name(content: &str) -> Option<String> {
    let start = if content.starts_with('\u{feff}') { '\u{feff}'.len_utf8() } else { 0 };
    let head = content.get(start..)?;
    if !head.starts_with("---") {
        return None;
    }
    let after_dashes = start + 3;
    let mut cursor = if content[after_dashes..].starts_with("\r\n") {
        after_dashes + 2
    } else if content[after_dashes..].starts_with('\n') {
        after_dashes + 1
    } else {
        return None;
    };
    while cursor < content.len() && cursor - start <= 64 * 1024 {
        let next = content[cursor..]
            .find('\n')
            .map(|index| cursor + index + 1)
            .unwrap_or(content.len());
        let logical = content[cursor..next].trim_end_matches(['\n', '\r']);
        if logical.trim() == "---" {
            return None;
        }
        if let Some(value) = name_value(logical) {
            let name = value.trim();
            if !name.is_empty() {
                return Some(name.to_string());
            }
        }
        if next == cursor {
            break;
        }
        cursor = next;
    }
    None
}

fn name_value(line: &str) -> Option<String> {
    let rest = line.trim_start().strip_prefix("name")?;
    let rest = rest.trim_start().strip_prefix(':')?.trim();
    if rest.is_empty() {
        return None;
    }
    if let Some(inner) = rest.strip_prefix('"') {
        let mut out = String::new();
        let mut chars = inner.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                if let Some(escaped) = chars.next() {
                    out.push(escaped);
                }
                continue;
            }
            if ch == '"' {
                return Some(out);
            }
            out.push(ch);
        }
        return None;
    }
    if let Some(inner) = rest.strip_prefix('\'') {
        return inner.split('\'').next().filter(|value| !value.is_empty()).map(str::to_string);
    }
    Some(rest.split('#').next().unwrap_or(rest).trim().to_string())
}

fn remembered_skill_name(conn: &Connection, skill_id: &str) -> Result<String, Fail> {
    let catalog: Option<String> = conn
        .query_row("SELECT name FROM skills WHERE id = ?1", params![skill_id], |row| row.get(0))
        .optional()
        .map_err(sql_err)?;
    if let Some(name) = catalog.filter(|name| !name.trim().is_empty()) {
        return Ok(name);
    }
    let stored: Option<String> = conn
        .query_row(
            "SELECT skill_name FROM chat_messages
             WHERE session_id = ?1 AND skill_name IS NOT NULL
             ORDER BY created_at DESC LIMIT 1",
            params![SESSION_ID],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    Ok(stored.filter(|name| !name.trim().is_empty()).unwrap_or_else(|| "该技能".to_string()))
}

pub(crate) fn focus_prompt(conn: &Connection, agent_id: &str, skill_id: Option<&str>, user_text: &str) -> Result<String, Fail> {
    let Some(skill_id) = skill_id.map(str::trim).filter(|id| !id.is_empty()) else {
        return Ok(user_text.to_string());
    };
    let workspace_id = agents::shared_workspace(conn)?;
    let mounted = agents::mounts(conn, &workspace_id, agent_id)?;
    let line = if let Some(skill) = mounted.skills.iter().find(|skill| skill.id == skill_id) {
        let name = skill_file_name(conn, &skill.id)?.unwrap_or_else(|| skill.name.clone());
        format!("这一句请使用技能「{name}」，并按其说明执行。")
    } else {
        let name = skill_file_name(conn, skill_id)?.unwrap_or(remembered_skill_name(conn, skill_id)?);
        format!("技能「{name}」已不在聊天框上。")
    };
    let user_text = user_text.trim();
    if user_text.is_empty() {
        Ok(line)
    } else {
        Ok(format!("{line}\n\n{user_text}"))
    }
}

pub fn try_claim(conn: &Connection, auth: &DaemonAuth, daemon_id: &str) -> Result<Option<ClaimedTask>, Fail> {
    ensure_session(conn)?;
    let row: Option<(Option<String>, Option<String>, Option<String>, String, String, String, String)> = conn
        .query_row(
            "SELECT s.follow_up, s.focus_skill_id, s.follow_up_message_id, a.id, a.description, r.provider, r.id
             FROM chat_sessions s
             JOIN agents a ON a.id = s.agent_id
             JOIN runtimes r ON r.id = a.runtime_id
             WHERE s.id = ?1
               AND s.phase = 'waiting'
               AND a.name = ?2
               AND a.archived = 0
               AND r.daemon_id = ?3",
            params![SESSION_ID, AGENT_NAME, daemon_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                ))
            },
        )
        .optional()
        .map_err(sql_err)?;
    let Some((follow_up, focus_skill_id, follow_up_message_id, agent_id, agent_description, provider, runtime_id)) =
        row
    else {
        return Ok(None);
    };
    if agents::agent_is_busy(conn, &agent_id)? {
        return Ok(None);
    }
    let user_text = follow_up.unwrap_or_default().trim().to_string();
    let attachments = match follow_up_message_id.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        Some(message_id) => attachments_for_message(conn, message_id)?,
        None => latest_user_attachments(conn)?,
    };
    if user_text.is_empty() && attachments.is_empty() {
        conn.execute(
            "UPDATE chat_sessions
             SET phase = 'idle', follow_up = NULL, focus_skill_id = NULL, updated_at = ?1
             WHERE id = ?2",
            params![now_iso(), SESSION_ID],
        )
        .map_err(sql_err)?;
        return Ok(None);
    }
    let prompt = focus_prompt(conn, &agent_id, focus_skill_id.as_deref(), &user_text)?;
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
    let mounted = agents::mounts(conn, &auth.workspace_id, &agent_id)?;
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
        "UPDATE chat_sessions
         SET follow_up = NULL, phase = 'running', focus_skill_id = NULL, follow_up_message_id = NULL, updated_at = ?1
         WHERE id = ?2",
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
        agent_description,
        provider,
        runtime_id,
        session_id,
        resume,
        prompt,
        api_credential,
        attachments: attachments
            .into_iter()
            .map(|item| agents::ClaimedAttachment {
                id: item.id,
                name: item.name,
                mime: item.mime,
            })
            .collect(),
        skills: mounted.skills,
        mcp_servers: mounted.mcp_servers,
        work_path: String::new(),
        squad_id: String::new(),
        share_files: Vec::new(),
        squad_role: String::new(),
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
    let pending: Option<String> = conn
        .query_row(
            "SELECT pending_turns FROM chat_sessions WHERE id = ?1",
            params![SESSION_ID],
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
            params![turn.text, turn.skill_id, turn.message_id, rest, now, SESSION_ID],
        )
        .map_err(sql_err)?;
    } else {
        conn.execute(
            "UPDATE chat_sessions
             SET phase = 'idle', follow_up = NULL, focus_skill_id = NULL, follow_up_message_id = NULL,
                 pending_turns = NULL, updated_at = ?1
             WHERE id = ?2",
            params![now, SESSION_ID],
        )
        .map_err(sql_err)?;
    }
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
    let row: Option<(String, String, String)> = conn
        .query_row(
            "SELECT status, daemon_token_id, session_id FROM chat_runs WHERE id = ?1",
            params![run_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(sql_err)?;
    let Some((status, token_id, session_id)) = row else {
        return Err(Fail::not_found("这次答疑不存在"));
    };
    if session_id != SESSION_ID && !crate::project_chat::is_session(conn, &session_id)? {
        let draft: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM work_item_drafts WHERE id = ?1)",
                params![session_id],
                |row| row.get(0),
            )
            .map_err(sql_err)?;
        if !draft {
            return Err(Fail::not_found("这次答疑不存在"));
        }
    }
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
                session_id,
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

pub(crate) const MAX_ATTACHMENTS: usize = 5;
pub(crate) const MAX_ATTACHMENT_BYTES: usize = 8 * 1024 * 1024;
const ALLOWED_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "pdf", "txt", "md", "csv", "json", "zip", "rs", "py", "js", "ts", "tsx",
    "jsx", "go", "java", "c", "h", "cpp", "cc", "hpp", "css", "html", "xml", "yml", "yaml", "toml", "sql", "sh",
    "vue", "svelte", "kt", "swift", "rb", "php", "cs",
];

pub(crate) struct PreparedFile<'a> {
    pub name: String,
    pub mime: String,
    pub bytes: &'a [u8],
}

pub(crate) struct StoredFile {
    pub id: String,
    pub name: String,
    pub mime: String,
    pub size: i64,
    pub path: PathBuf,
}

pub(crate) struct PendingFiles {
    pub paths: Vec<PathBuf>,
    pub keep: bool,
}

impl Drop for PendingFiles {
    fn drop(&mut self) {
        if self.keep {
            return;
        }
        for path in &self.paths {
            let _ = fs::remove_file(path);
        }
    }
}

pub(crate) fn prepare_files(files: &[IncomingFile]) -> Result<Vec<PreparedFile<'_>>, Fail> {
    if files.len() > MAX_ATTACHMENTS {
        return Err(Fail::bad("一轮最多 5 个附件"));
    }
    files.iter().map(prepare_file).collect()
}

fn prepare_file(file: &IncomingFile) -> Result<PreparedFile<'_>, Fail> {
    if file.bytes.is_empty() || file.bytes.len() > MAX_ATTACHMENT_BYTES {
        return Err(Fail::bad("附件大小不合法"));
    }
    if !file.mime_is_recorded() {
        return Err(Fail::bad("不支持的附件类型"));
    }
    let name = file_name(&file.name)?;
    let mime = stored_mime(&name)?;
    Ok(PreparedFile {
        name,
        mime,
        bytes: &file.bytes,
    })
}

fn file_name(raw: &str) -> Result<String, Fail> {
    let base = raw.trim().rsplit(['/', '\\']).next().unwrap_or("").trim();
    if base.is_empty()
        || base == "."
        || base == ".."
        || base.len() > 200
        || base.chars().any(|ch| ch.is_control())
    {
        return Err(Fail::bad("文件名无效"));
    }
    Ok(base.to_string())
}

fn stored_mime(name: &str) -> Result<String, Fail> {
    let ext = name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    if !ALLOWED_EXTENSIONS.contains(&ext.as_str()) {
        return Err(Fail::bad("不支持的附件类型"));
    }
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "pdf" => "application/pdf",
        "txt" | "md" | "csv" | "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "go" | "java" | "c" | "h" | "cpp"
        | "cc" | "hpp" | "css" | "html" | "xml" | "yml" | "yaml" | "toml" | "sql" | "sh" | "vue" | "svelte"
        | "kt" | "swift" | "rb" | "php" | "cs" => "text/plain",
        "json" => "application/json",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    };
    Ok(mime.to_string())
}

pub(crate) fn write_files(dir: &Path, session_id: &str, files: &[PreparedFile<'_>]) -> Result<Vec<StoredFile>, Fail> {
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let session_dir = session_attachment_dir(dir, session_id)?;
    fs::create_dir_all(&session_dir).map_err(|err| Fail::internal(format!("附件目录失败: {err}")))?;
    let mut stored: Vec<StoredFile> = Vec::new();
    for file in files {
        let id = auth::new_id();
        let path = session_dir.join(&id);
        if let Err(err) = fs::write(&path, file.bytes) {
            for item in &stored {
                let _ = fs::remove_file(&item.path);
            }
            return Err(Fail::internal(format!("写入附件失败: {err}")));
        }
        stored.push(StoredFile {
            id,
            name: file.name.clone(),
            mime: file.mime.clone(),
            size: file.bytes.len() as i64,
            path,
        });
    }
    Ok(stored)
}

fn load_attachments_for_session(
    conn: &Connection,
    session_id: &str,
) -> Result<std::collections::HashMap<String, Vec<ChatAttachmentDto>>, Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT a.message_id, a.id, a.name, a.mime, a.size
             FROM chat_attachments a
             JOIN chat_messages m ON m.id = a.message_id
             WHERE m.session_id = ?1
             ORDER BY a.rowid",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![session_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                ChatAttachmentDto {
                    id: row.get(1)?,
                    name: row.get(2)?,
                    mime: row.get(3)?,
                    size: row.get(4)?,
                },
            ))
        })
        .map_err(sql_err)?;
    let mut grouped = std::collections::HashMap::new();
    for row in rows {
        let (message_id, item) = row.map_err(sql_err)?;
        grouped.entry(message_id).or_insert_with(Vec::new).push(item);
    }
    Ok(grouped)
}

pub(crate) fn fill_message_attachments(
    conn: &Connection,
    session_id: &str,
    messages: &mut [ChatMessageDto],
) -> Result<(), Fail> {
    let grouped = load_attachments_for_session(conn, session_id)?;
    for message in messages {
        if let Some(items) = grouped.get(&message.id) {
            message.attachments = items.clone();
        }
    }
    Ok(())
}

pub(crate) fn load_attachments_for_squad(
    conn: &Connection,
    squad_id: &str,
) -> Result<std::collections::HashMap<String, Vec<ChatAttachmentDto>>, Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT a.message_id, a.id, a.name, a.mime, a.size
             FROM chat_attachments a
             JOIN squad_room_messages m ON m.id = a.message_id
             WHERE m.squad_id = ?1
             ORDER BY a.rowid",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![squad_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                ChatAttachmentDto {
                    id: row.get(1)?,
                    name: row.get(2)?,
                    mime: row.get(3)?,
                    size: row.get(4)?,
                },
            ))
        })
        .map_err(sql_err)?;
    let mut grouped = std::collections::HashMap::new();
    for row in rows {
        let (message_id, item) = row.map_err(sql_err)?;
        grouped.entry(message_id).or_insert_with(Vec::new).push(item);
    }
    Ok(grouped)
}

pub(crate) fn attachments_for_message(conn: &Connection, message_id: &str) -> Result<Vec<ChatAttachmentDto>, Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT id, name, mime, size FROM chat_attachments WHERE message_id = ?1 ORDER BY rowid",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![message_id], |row| {
            Ok(ChatAttachmentDto {
                id: row.get(0)?,
                name: row.get(1)?,
                mime: row.get(2)?,
                size: row.get(3)?,
            })
        })
        .map_err(sql_err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(sql_err)
}

fn latest_user_attachments(conn: &Connection) -> Result<Vec<ChatAttachmentDto>, Fail> {
    latest_user_attachments_for_session(conn, SESSION_ID)
}

pub(crate) fn latest_user_attachments_for_session(
    conn: &Connection,
    session_id: &str,
) -> Result<Vec<ChatAttachmentDto>, Fail> {
    let message_id: Option<String> = conn
        .query_row(
            "SELECT id FROM chat_messages
             WHERE session_id = ?1 AND role = 'user'
             ORDER BY created_at DESC, rowid DESC
             LIMIT 1",
            params![session_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    let Some(message_id) = message_id else {
        return Ok(Vec::new());
    };
    attachments_for_message(conn, &message_id)
}

pub(crate) fn attachments_for_turn(
    conn: &Connection,
    session_id: &str,
    message_id: Option<&str>,
) -> Result<Vec<ChatAttachmentDto>, Fail> {
    match message_id.map(str::trim).filter(|value| !value.is_empty()) {
        Some(message_id) => attachments_for_message(conn, message_id),
        None => latest_user_attachments_for_session(conn, session_id),
    }
}

pub(crate) fn claimed_attachments(items: Vec<ChatAttachmentDto>) -> Vec<agents::ClaimedAttachment> {
    items
        .into_iter()
        .map(|item| agents::ClaimedAttachment {
            id: item.id,
            name: item.name,
            mime: item.mime,
        })
        .collect()
}

pub(crate) fn insert_attachment_rows(
    conn: &Connection,
    message_id: &str,
    stored: &[StoredFile],
) -> Result<(), Fail> {
    for file in stored {
        conn.execute(
            "INSERT INTO chat_attachments (id, message_id, name, mime, size) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![file.id, message_id, file.name, file.mime, file.size],
        )
        .map_err(sql_err)?;
    }
    Ok(())
}

pub(crate) fn store_incoming_files(
    dir: &Path,
    session_id: &str,
    files: &[IncomingFile],
) -> Result<(Vec<StoredFile>, PendingFiles), Fail> {
    let prepared = prepare_files(files)?;
    let stored = write_files(dir, session_id, &prepared)?;
    let pending = PendingFiles {
        paths: stored.iter().map(|file| file.path.clone()).collect(),
        keep: false,
    };
    Ok((stored, pending))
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
                squad_id: None,
                theme_id: None,
            },
        )
        .unwrap();

        let sent = send(conn, "第一句").unwrap();
        let queued = send(conn, "等待时发送").unwrap();
        assert_eq!(queued.queued_count, 1);
        let claimed = agents::claim(conn, &auth, "machine-1").unwrap().unwrap();
        assert_eq!(claimed.kind, "chat");
        assert_eq!(claimed.agent_description, AGENT_DESCRIPTION);
        assert!(AGENT_DESCRIPTION.contains("不实现"));
        assert!(AGENT_DESCRIPTION.contains("workPath"));
        assert!(AGENT_DESCRIPTION.contains("简单需求直接录入"));
        assert!(!AGENT_DESCRIPTION.contains("用户提出一条新需求且项目已经明确时，创建一张工作项草稿"));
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

        let running = send(conn, "运行时发送").unwrap();
        assert_eq!(running.queued_count, 2);
        assert_eq!(view(conn).unwrap().messages.len(), 3);
        assert!(agents::claim(conn, &auth, "machine-1").unwrap().is_none());
        let _ = board.id;

        agents::finish(conn, &auth, &claimed.task_id, &claimed.run_id, true, "回答第一句").unwrap();
        assert!(auth::resolve_access(conn, Some(&credential)).unwrap().is_some());
        let next = agents::claim(conn, &auth, "machine-1").unwrap().unwrap();
        assert_eq!(next.kind, "chat");
        assert!(next.resume);
        assert_eq!(next.session_id, "sess-chat");
        assert_eq!(next.prompt, "等待时发送");
        agents::finish(conn, &auth, &next.task_id, &next.run_id, true, "回答等待").unwrap();
        send(conn, "第二句").unwrap();
        let next = agents::claim(conn, &auth, "machine-1").unwrap().unwrap();
        assert_eq!(next.kind, "chat");
        assert!(next.resume);
        assert_eq!(next.session_id, "sess-chat");
        assert_eq!(next.prompt, "运行时发送");
        agents::finish(conn, &auth, &next.task_id, &next.run_id, true, "回答运行中").unwrap();
        let next = agents::claim(conn, &auth, "machine-1").unwrap().unwrap();
        assert_eq!(next.prompt, "第二句");
        assert_eq!(next.api_credential.as_deref(), Some(credential.as_str()));
        agents::finish(conn, &auth, &next.task_id, &next.run_id, true, "").unwrap();

        let done = view(conn).unwrap();
        assert_eq!(done.id, SESSION_ID);
        assert_eq!(done.phase, "idle");
        assert_eq!(done.messages.len(), 8);
        assert_eq!(done.messages[7].content, EMPTY_REPLY);
        let tasks_after: i64 = conn.query_row("SELECT COUNT(*) FROM tasks", [], |row| row.get(0)).unwrap();
        assert_eq!(tasks_after, tasks_before + 1);
        let column: String = conn
            .query_row(
                "SELECT c.key FROM tasks t JOIN board_columns c ON c.id = t.column_id WHERE t.id = ?1",
                params![board.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(column, "todo");
        assert!(agents::claim(conn, &auth, "machine-1").unwrap().is_none());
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

    #[test]
    fn attachment_metadata_is_claimable_without_text_or_bytes() {
        let (mut db, auth, runtime_id) = ready();
        let conn = &mut db.conn;
        ensure_agent(conn, &runtime_id).unwrap();
        let dir = std::env::temp_dir().join(format!("goosefs-attach-{}", auth::new_id()));
        let secret = b"SECRETFILEBYTES";
        let view = send_with(
            conn,
            &dir,
            "",
            &[IncomingFile {
                name: "notes/secret.txt".into(),
                mime: "text/plain".into(),
                bytes: secret.to_vec(),
            }],
            None,
        )
        .unwrap();
        let message = view.messages.last().unwrap();
        assert_eq!(message.content, "");
        assert_eq!(message.attachments.len(), 1);
        assert_eq!(message.attachments[0].name, "secret.txt");
        assert_eq!(message.attachments[0].mime, "text/plain");
        let json = serde_json::to_string(&view).unwrap();
        assert!(!json.contains("SECRETFILEBYTES"));
        let claimed = agents::claim(conn, &auth, "machine-1").unwrap().unwrap();
        assert_eq!(claimed.kind, "chat");
        assert!(claimed.prompt.is_empty());
        assert_eq!(claimed.attachments[0].name, "secret.txt");
        let (mime, name, bytes) = read_attachment(conn, &dir, &claimed.attachments[0].id).unwrap();
        assert_eq!((mime.as_str(), name.as_str(), bytes.as_slice()), ("text/plain", "secret.txt", secret.as_slice()));
        let stored = dir.join(SESSION_ID).join(&claimed.attachments[0].id);
        assert_eq!(std::fs::read(&stored).unwrap(), secret);
        assert!(!dir.join(&claimed.attachments[0].id).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn attachments_are_isolated_by_chat_session() {
        let (db, _auth, runtime_id) = ready();
        let conn = &db.conn;
        ensure_agent(conn, &runtime_id).unwrap();
        let dir = std::env::temp_dir().join(format!("goosefs-attach-{}", auth::new_id()));
        let view = send_with(
            conn,
            &dir,
            "",
            &[IncomingFile {
                name: "mine.txt".into(),
                mime: "text/plain".into(),
                bytes: b"SESSION-A".to_vec(),
            }],
            None,
        )
        .unwrap();
        let id = view.messages.last().unwrap().attachments[0].id.clone();
        let other_session = "draft-other-session";
        let other_dir = dir.join(other_session);
        std::fs::create_dir_all(&other_dir).unwrap();
        std::fs::write(other_dir.join(&id), b"SESSION-B").unwrap();
        std::fs::write(dir.join(&id), b"FLAT-OLD").unwrap();

        let (_, _, bytes) = read_attachment(conn, &dir, &id).unwrap();
        assert_eq!(bytes, b"SESSION-A");
        assert_eq!(std::fs::read(dir.join(SESSION_ID).join(&id)).unwrap(), b"SESSION-A");
        assert_eq!(std::fs::read(other_dir.join(&id)).unwrap(), b"SESSION-B");
        assert_ne!(SESSION_ID, other_session);
        assert!(attachment_session_key("qa-chat-session").is_ok());
        assert!(attachment_session_key("../escape").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn share_root_is_preferred_and_database_dir_is_fallback() {
        let database = Path::new("/var/lib/goosefs/workbench.sqlite");
        let share = Path::new("/agentdrive/Anydev/bollu/share");
        assert_eq!(
            resolve_attachment_root(database, Some(Path::new("/custom/attachments")), None, share),
            PathBuf::from("/custom/attachments")
        );
        assert_eq!(
            resolve_attachment_root(database, None, Some(Path::new("/mnt/share")), share),
            PathBuf::from("/mnt/share/chat-attachments")
        );
        let missing_parent = std::env::temp_dir().join(format!("goosefs-missing-share-{}", auth::new_id()));
        let missing_share = missing_parent.join("share");
        assert_eq!(
            resolve_attachment_root(database, None, None, &missing_share),
            PathBuf::from("/var/lib/goosefs/chat-attachments")
        );
        let present_parent = std::env::temp_dir().join(format!("goosefs-share-parent-{}", auth::new_id()));
        std::fs::create_dir_all(&present_parent).unwrap();
        let present_share = present_parent.join("share");
        assert_eq!(
            resolve_attachment_root(database, None, None, &present_share),
            present_share.join("chat-attachments")
        );
        let _ = std::fs::remove_dir_all(&present_parent);
    }

    #[test]
    fn legacy_flat_files_migrate_into_the_session_folder() {
        let (db, _auth, runtime_id) = ready();
        let conn = &db.conn;
        ensure_agent(conn, &runtime_id).unwrap();
        let db_dir = std::env::temp_dir().join(format!("goosefs-legacy-db-{}", auth::new_id()));
        std::fs::create_dir_all(&db_dir).unwrap();
        let database = db_dir.join("workbench.sqlite");
        std::fs::write(&database, b"sqlite-placeholder").unwrap();
        let write_root = std::env::temp_dir().join(format!("goosefs-attach-{}", auth::new_id()));
        let view = send_with(
            conn,
            &write_root,
            "",
            &[IncomingFile {
                name: "old.txt".into(),
                mime: "text/plain".into(),
                bytes: b"LEGACY-BYTES".to_vec(),
            }],
            None,
        )
        .unwrap();
        let id = view.messages.last().unwrap().attachments[0].id.clone();
        let nested = write_root.join(SESSION_ID).join(&id);
        let legacy = db_dir.join("chat-attachments");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::rename(&nested, legacy.join(&id)).unwrap();
        assert!(legacy.join(&id).is_file());

        let new_root = std::env::temp_dir().join(format!("goosefs-share-attach-{}", auth::new_id()));
        let moved = migrate_legacy_attachments(conn, &database, &new_root).unwrap();
        assert_eq!(moved, 1);
        assert_eq!(std::fs::read(new_root.join(SESSION_ID).join(&id)).unwrap(), b"LEGACY-BYTES");
        assert!(!legacy.join(&id).exists());
        assert_eq!(std::fs::read(&database).unwrap(), b"sqlite-placeholder");
        let (_, _, bytes) = read_attachment_with_legacy(conn, &new_root, &legacy, &id).unwrap();
        assert_eq!(bytes, b"LEGACY-BYTES");

        let empty_moved = migrate_legacy_attachments(conn, &database, &new_root).unwrap();
        assert_eq!(empty_moved, 0);
        let _ = std::fs::remove_dir_all(&db_dir);
        let _ = std::fs::remove_dir_all(&write_root);
        let _ = std::fs::remove_dir_all(&new_root);
    }

    #[test]
    fn empty_and_illegal_attachments_are_rejected() {
        let (db, _auth, runtime_id) = ready();
        let conn = &db.conn;
        ensure_agent(conn, &runtime_id).unwrap();
        let dir = std::env::temp_dir().join(format!("goosefs-attach-{}", auth::new_id()));
        assert_eq!(send(conn, "  ").unwrap_err().message, "内容无效");
        assert_eq!(send_with(conn, &dir, "", &[], None).unwrap_err().message, "内容无效");
        assert_eq!(
            send_with(
                conn,
                &dir,
                "看",
                &[IncomingFile {
                    name: "run.exe".into(),
                    mime: "application/octet-stream".into(),
                    bytes: b"MZ".to_vec(),
                }],
                None,
            )
            .unwrap_err()
            .message,
            "不支持的附件类型"
        );
        assert_eq!(
            send_with(
                conn,
                &dir,
                "看",
                &[IncomingFile {
                    name: "big.txt".into(),
                    mime: "text/plain".into(),
                    bytes: vec![b'a'; MAX_ATTACHMENT_BYTES + 1],
                }],
                None,
            )
            .unwrap_err()
            .message,
            "附件大小不合法"
        );
        let many: Vec<_> = (0..6)
            .map(|index| IncomingFile {
                name: format!("n{index}.txt"),
                mime: "text/plain".into(),
                bytes: b"x".to_vec(),
            })
            .collect();
        assert_eq!(send_with(conn, &dir, "看", &many, None).unwrap_err().message, "一轮最多 5 个附件");
        assert!(view(conn).unwrap().messages.is_empty());
    }

    fn skill_with_file(conn: &Connection, workspace_id: &str, name: &str) -> String {
        let body: crate::catalog::EntryBody =
            serde_json::from_str(&format!(r#"{{"name":"{name}"}}"#)).unwrap();
        let entry = crate::catalog::create(conn, crate::catalog::Catalog::Skills, workspace_id, &body).unwrap();
        conn.execute(
            "INSERT INTO skill_files (skill_id, path, content) VALUES (?1, 'SKILL.md', '正文')",
            params![entry.id],
        )
        .unwrap();
        entry.id
    }

    #[test]
    fn slash_skill_is_named_only_when_it_was_mounted() {
        let (mut db, auth, runtime_id) = ready();
        let conn = &mut db.conn;
        let created = ensure_agent(conn, &runtime_id).unwrap();
        let agent_id = created.agent.unwrap().id;
        let skill_id = skill_with_file(conn, &db.workspace_id, "记事");
        let other_id = skill_with_file(conn, &db.workspace_id, "别的");
        agents::replace_mounts(conn, &db.workspace_id, &agent_id, &[skill_id.clone()], &[]).unwrap();

        let rejected = send_with(conn, Path::new("."), "用别的", &[], Some(&other_id)).unwrap_err();
        assert_eq!(rejected.message, "这个 Skill 没有挂在聊天框上");
        assert!(view(conn).unwrap().messages.is_empty());

        let sent = send_with(conn, Path::new("."), "帮我记一下", &[], Some(&skill_id)).unwrap();
        let message = sent.messages.last().unwrap();
        assert_eq!(message.content, "帮我记一下");
        assert_eq!(message.skill_name.as_deref(), Some("记事"));

        let claimed = agents::claim(conn, &auth, "machine-1").unwrap().unwrap();
        assert!(claimed.prompt.contains("这一句请使用技能「记事」，并按其说明执行。"));
        assert!(claimed.prompt.contains("帮我记一下"));
        assert!(claimed.skills.iter().any(|item| item.id == skill_id));
        let focus: Option<String> = conn
            .query_row(
                "SELECT focus_skill_id FROM chat_sessions WHERE id = ?1",
                params![SESSION_ID],
                |row| row.get(0),
            )
            .unwrap();
        assert!(focus.unwrap_or_default().is_empty());
        agents::finish(conn, &auth, &claimed.task_id, &claimed.run_id, true, "记下了").unwrap();

        send_with(conn, Path::new("."), "第二句", &[], Some(&skill_id)).unwrap();
        agents::replace_mounts(conn, &db.workspace_id, &agent_id, &[], &[]).unwrap();
        let dropped = agents::claim(conn, &auth, "machine-1").unwrap().unwrap();
        assert!(dropped.prompt.contains("技能「记事」已不在聊天框上。"));
        assert!(dropped.prompt.contains("第二句"));
        assert!(dropped.skills.is_empty());
        agents::finish(conn, &auth, &dropped.task_id, &dropped.run_id, true, "好").unwrap();

        send(conn, "第三句").unwrap();
        let plain = agents::claim(conn, &auth, "machine-1").unwrap().unwrap();
        assert_eq!(plain.prompt, "第三句");
    }

    #[test]
    fn slash_prompt_uses_the_skill_file_name() {
        let (mut db, auth, runtime_id) = ready();
        let conn = &mut db.conn;
        let created = ensure_agent(conn, &runtime_id).unwrap();
        let agent_id = created.agent.unwrap().id;
        let skill_id = skill_with_file(conn, &db.workspace_id, "工作台标签描述");
        conn.execute(
            "UPDATE skill_files SET content = ?1 WHERE skill_id = ?2 AND path = 'SKILL.md'",
            params![
                "---\nname: \"workbench-boundaries\"\ndescription: 起草\n---\n\n# 工作台边界\n",
                skill_id
            ],
        )
        .unwrap();
        agents::replace_mounts(conn, &db.workspace_id, &agent_id, &[skill_id.clone()], &[]).unwrap();

        let sent = send_with(conn, Path::new("."), "把边界想清楚", &[], Some(&skill_id)).unwrap();
        assert_eq!(sent.messages.last().unwrap().skill_name.as_deref(), Some("工作台标签描述"));
        let claimed = agents::claim(conn, &auth, "machine-1").unwrap().unwrap();
        assert!(claimed.prompt.starts_with("这一句请使用技能「workbench-boundaries」，并按其说明执行。"));
        assert_eq!(claimed.skills.iter().find(|item| item.id == skill_id).unwrap().name, "工作台标签描述");
        agents::finish(conn, &auth, &claimed.task_id, &claimed.run_id, true, "好").unwrap();

        send_with(conn, Path::new("."), "再看一眼", &[], Some(&skill_id)).unwrap();
        agents::replace_mounts(conn, &db.workspace_id, &agent_id, &[], &[]).unwrap();
        let dropped = agents::claim(conn, &auth, "machine-1").unwrap().unwrap();
        assert!(dropped.prompt.starts_with("技能「workbench-boundaries」已不在聊天框上。"));
    }

    #[test]
    fn frontmatter_name_reads_the_declared_name() {
        assert_eq!(frontmatter_name("正文"), None);
        assert_eq!(
            frontmatter_name("---\nname: workbench-boundaries # 真实名称\n---\n").as_deref(),
            Some("workbench-boundaries")
        );
        assert_eq!(frontmatter_name("---\nnamespace: no\nname: real\n---\n").as_deref(), Some("real"));
    }
}
