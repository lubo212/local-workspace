use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::auth;
use crate::chat::{self, IncomingFile};
use crate::error::Fail;
use crate::store;
use crate::time::now_iso;

/// MCP `call` 会把文本响应截到 16000 字。正文超过这个长度时只回前缀。
const MCP_KEEP_CHARS: usize = 16_000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskAttachmentDto {
    pub id: String,
    pub task_id: String,
    pub name: String,
    pub mime: String,
    pub size: i64,
    pub created_at: String,
    pub public_url: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskAttachmentDetailDto {
    pub id: String,
    pub task_id: String,
    pub name: String,
    pub mime: String,
    pub size: i64,
    pub created_at: String,
    pub public_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

struct AttachmentRow {
    id: String,
    task_id: String,
    name: String,
    mime: String,
    size: i64,
    created_at: String,
}

fn sql_err(err: rusqlite::Error) -> Fail {
    Fail::internal(err.to_string())
}

pub fn public_url(id: &str) -> String {
    format!("/files/task-attachments/{id}")
}

fn safe_key(raw: &str) -> Result<&str, Fail> {
    chat::attachment_session_key(raw).map_err(|_| Fail::not_found("附件不存在"))
}

fn file_path(root: &Path, task_id: &str, attachment_id: &str) -> Result<PathBuf, Fail> {
    Ok(root.join(safe_key(task_id)?).join(safe_key(attachment_id)?))
}

fn require_live_task(conn: &Connection, task_id: &str) -> Result<(), Fail> {
    match store::get_task(conn, task_id)? {
        Some(_) => Ok(()),
        None => Err(Fail::not_found("任务不存在")),
    }
}

fn row_from_query(row: &rusqlite::Row<'_>) -> rusqlite::Result<AttachmentRow> {
    Ok(AttachmentRow {
        id: row.get(0)?,
        task_id: row.get(1)?,
        name: row.get(2)?,
        mime: row.get(3)?,
        size: row.get(4)?,
        created_at: row.get(5)?,
    })
}

fn to_dto(row: &AttachmentRow) -> TaskAttachmentDto {
    TaskAttachmentDto {
        id: row.id.clone(),
        task_id: row.task_id.clone(),
        name: row.name.clone(),
        mime: row.mime.clone(),
        size: row.size,
        created_at: row.created_at.clone(),
        public_url: public_url(&row.id),
    }
}

fn live_row(conn: &Connection, task_id: &str, attachment_id: &str) -> Result<AttachmentRow, Fail> {
    if uuid::Uuid::parse_str(attachment_id).is_err() {
        return Err(Fail::not_found("附件不存在"));
    }
    require_live_task(conn, task_id)?;
    conn.query_row(
        "SELECT id, task_id, name, mime, size, created_at
         FROM task_attachments
         WHERE id = ?1 AND task_id = ?2 AND deleted_at IS NULL",
        params![attachment_id, task_id],
        row_from_query,
    )
    .optional()
    .map_err(sql_err)?
    .ok_or_else(|| Fail::not_found("附件不存在"))
}

fn is_image(mime: &str) -> bool {
    mime.starts_with("image/")
}

fn is_text_like(mime: &str) -> bool {
    mime.starts_with("text/") || mime == "application/json"
}

fn clip_text_for_mcp(detail: &mut TaskAttachmentDetailDto) {
    let Some(text) = detail.text.clone() else {
        return;
    };
    let encoded = serde_json::to_string(detail).unwrap_or_default();
    if encoded.chars().count() <= MCP_KEEP_CHARS {
        return;
    }
    let mut low = 0usize;
    let mut high = text.chars().count();
    while low < high {
        let mid = (low + high + 1) / 2;
        detail.text = Some(text.chars().take(mid).collect());
        detail.truncated = Some(true);
        let size = serde_json::to_string(detail).unwrap_or_default().chars().count();
        if size <= MCP_KEEP_CHARS {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    detail.text = Some(text.chars().take(low).collect());
    detail.truncated = Some(true);
}

pub fn list(conn: &Connection, task_id: &str) -> Result<Vec<TaskAttachmentDto>, Fail> {
    require_live_task(conn, task_id)?;
    let mut stmt = conn
        .prepare(
            "SELECT id, task_id, name, mime, size, created_at
             FROM task_attachments
             WHERE task_id = ?1 AND deleted_at IS NULL
             ORDER BY created_at ASC, rowid ASC",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![task_id], row_from_query)
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    Ok(rows.iter().map(to_dto).collect())
}

pub fn upload(
    conn: &Connection,
    root: &Path,
    task_id: &str,
    files: &[IncomingFile],
    actor_user_id: Option<&str>,
) -> Result<Vec<TaskAttachmentDto>, Fail> {
    require_live_task(conn, task_id)?;
    if files.is_empty() {
        return Err(Fail::bad("请选择附件"));
    }
    let prepared = chat::prepare_files(files)?;
    let task_dir = root.join(safe_key(task_id).map_err(|_| Fail::bad("任务无效"))?);
    fs::create_dir_all(&task_dir).map_err(|err| Fail::internal(format!("附件目录失败: {err}")))?;
    let now = now_iso();
    let mut stored_paths: Vec<PathBuf> = Vec::new();
    let mut created = Vec::new();
    let tx = conn.unchecked_transaction().map_err(sql_err)?;
    for file in &prepared {
        let id = auth::new_id();
        let path = task_dir.join(&id);
        if let Err(err) = fs::write(&path, file.bytes) {
            for item in &stored_paths {
                let _ = fs::remove_file(item);
            }
            return Err(Fail::internal(format!("写入附件失败: {err}")));
        }
        stored_paths.push(path);
        if let Err(err) = tx.execute(
            "INSERT INTO task_attachments (id, task_id, name, mime, size, created_at, deleted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)",
            params![id, task_id, file.name, file.mime, file.bytes.len() as i64, now],
        ) {
            for item in &stored_paths {
                let _ = fs::remove_file(item);
            }
            return Err(sql_err(err));
        }
        if let Err(err) = store::record_activity(
            &tx,
            task_id,
            "updated",
            Some("attachment"),
            None,
            Some(&file.name),
            actor_user_id,
        ) {
            for item in &stored_paths {
                let _ = fs::remove_file(item);
            }
            return Err(err);
        }
        created.push(TaskAttachmentDto {
            id: id.clone(),
            task_id: task_id.to_string(),
            name: file.name.clone(),
            mime: file.mime.clone(),
            size: file.bytes.len() as i64,
            created_at: now.clone(),
            public_url: public_url(&id),
        });
    }
    tx.commit().map_err(sql_err)?;
    Ok(created)
}

pub fn detail(
    conn: &Connection,
    root: &Path,
    task_id: &str,
    attachment_id: &str,
) -> Result<TaskAttachmentDetailDto, Fail> {
    let row = live_row(conn, task_id, attachment_id)?;
    let mut detail = TaskAttachmentDetailDto {
        id: row.id.clone(),
        task_id: row.task_id.clone(),
        name: row.name.clone(),
        mime: row.mime.clone(),
        size: row.size,
        created_at: row.created_at.clone(),
        public_url: public_url(&row.id),
        text: None,
        truncated: None,
    };
    if is_text_like(&row.mime) {
        let bytes = fs::read(file_path(root, &row.task_id, &row.id)?)
            .map_err(|_| Fail::not_found("附件不存在"))?;
        if let Ok(text) = String::from_utf8(bytes) {
            detail.text = Some(text);
            clip_text_for_mcp(&mut detail);
        }
    }
    Ok(detail)
}

pub fn delete(
    conn: &Connection,
    task_id: &str,
    attachment_id: &str,
    actor_user_id: Option<&str>,
) -> Result<bool, Fail> {
    let row = match live_row(conn, task_id, attachment_id) {
        Ok(row) => row,
        Err(err) if err.status == 404 && err.message == "任务不存在" => return Err(err),
        Err(_) => return Ok(false),
    };
    let deleted_at = now_iso();
    conn.execute(
        "UPDATE task_attachments SET deleted_at = ?1 WHERE id = ?2 AND deleted_at IS NULL",
        params![deleted_at, row.id],
    )
    .map_err(sql_err)?;
    store::record_activity(
        conn,
        task_id,
        "updated",
        Some("attachment"),
        Some(&row.name),
        Some("已删除"),
        actor_user_id,
    )?;
    Ok(true)
}

pub fn read_public(conn: &Connection, root: &Path, attachment_id: &str) -> Result<(String, String, Vec<u8>), Fail> {
    if uuid::Uuid::parse_str(attachment_id).is_err() {
        return Err(Fail::not_found("附件不存在"));
    }
    let row: Option<(String, String, String, Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT a.task_id, a.name, a.mime, a.deleted_at, t.deleted_at
             FROM task_attachments a
             JOIN tasks t ON t.id = a.task_id
             WHERE a.id = ?1",
            params![attachment_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        )
        .optional()
        .map_err(sql_err)?;
    let Some((task_id, name, mime, deleted_at, task_deleted)) = row else {
        return Err(Fail::not_found("附件不存在"));
    };
    if deleted_at.is_some() || task_deleted.is_some() {
        return Err(Fail::not_found("附件不存在"));
    }
    let bytes = fs::read(file_path(root, &task_id, attachment_id)?).map_err(|_| Fail::not_found("附件不存在"))?;
    Ok((mime, name, bytes))
}

pub fn soft_delete_for_tasks(conn: &Connection, task_ids: &[String], deleted_at: &str) -> Result<(), Fail> {
    for task_id in task_ids {
        conn.execute(
            "UPDATE task_attachments SET deleted_at = ?1
             WHERE task_id = ?2 AND deleted_at IS NULL",
            params![deleted_at, task_id],
        )
        .map_err(sql_err)?;
    }
    Ok(())
}

fn ascii_filename(name: &str) -> String {
    let safe: String = name
        .chars()
        .map(|ch| {
            if ch.is_ascii() && ch != '"' && ch != '\\' && !ch.is_control() {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if safe.trim().is_empty() {
        "file".to_string()
    } else {
        safe
    }
}

fn encode_filename_star(name: &str) -> String {
    let mut out = String::new();
    for byte in name.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(*byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

pub fn content_disposition(mime: &str, name: &str) -> String {
    let kind = if is_image(mime) { "inline" } else { "attachment" };
    format!(
        "{kind}; filename=\"{}\"; filename*=UTF-8''{}",
        ascii_filename(name),
        encode_filename_star(name)
    )
}
