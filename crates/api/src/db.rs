use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};

use crate::auth::{self, hash_password};
use crate::error::Fail;
use crate::time::{now_iso, today_in_shanghai};

const MIGRATION_SQL: &str = include_str!("../../../packages/db/drizzle/0000_lovely_kat_farrell.sql");
/// 与 `packages/db/drizzle/meta/_journal.json` 里 0000 的 `when` 一致。
const MIGRATION_CREATED_AT: i64 = 1795848078529;

pub struct Db {
    pub conn: Connection,
    pub workspace_id: String,
    pub(crate) path: PathBuf,
    pub attachment_root: PathBuf,
    pub task_attachment_root: PathBuf,
}

pub fn repo_root() -> PathBuf {
    let start = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let mut dir = start.clone();
    for _ in 0..8 {
        if dir.join("pnpm-workspace.yaml").is_file() {
            return dir;
        }
        if !dir.pop() {
            break;
        }
    }
    start
}

pub fn resolve_database_path(raw: &str) -> PathBuf {
    let path = Path::new(raw);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        repo_root().join(path)
    }
}

pub fn open(raw_path: &str) -> Result<Db, Fail> {
    let path = resolve_database_path(raw_path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| Fail::internal(err.to_string()))?;
    }
    let conn = Connection::open(&path).map_err(|err| Fail::internal(err.to_string()))?;
    conn.pragma_update(None, "busy_timeout", 5000)
        .map_err(|err| Fail::internal(err.to_string()))?;
    conn.pragma_update(None, "journal_mode", "WAL")
        .map_err(|err| Fail::internal(err.to_string()))?;
    conn.pragma_update(None, "foreign_keys", "OFF")
        .map_err(|err| Fail::internal(err.to_string()))?;
    ensure_schema(&conn)?;
    ensure_agent_schema(&conn)?;
    ensure_theme_schema(&conn)?;
    ensure_progress_schema(&conn)?;
    ensure_task_attachment_schema(&conn)?;
    ensure_squad_schema(&conn)?;
    ensure_routing_fields(&conn)?;
    crate::catalog::ensure_schema(&conn)?;
    crate::catalog_assets::ensure_schema(&conn)?;
    crate::agents::ensure_mount_schema(&conn)?;
    conn.pragma_update(None, "foreign_keys", "ON")
        .map_err(|err| Fail::internal(err.to_string()))?;
    let workspace_id = seed_if_empty(&conn)?;
    crate::drafts::ensure_schema(&conn)?;
    crate::voice::ensure_schema(&conn)?;
    ensure_chat_queue_schema(&conn)?;
    crate::drafts::ensure_agent(&conn)?;
    crate::squad::ensure_pm_agent(&conn)?;
    crate::agents::lock_required_agents(&conn)?;
    crate::store::backfill_themes(&conn)?;
    clear_work_item_agents(&conn)?;
    auth::upgrade_stub_passwords(&conn)?;
    auth::ensure_api_credentials(&conn)?;
    auth::purge_expired_sessions(&conn)?;
    let attachment_root = crate::chat::attachment_dir(&path);
    crate::chat::migrate_legacy_attachments(&conn, &path, &attachment_root)?;
    let task_attachment_root = crate::chat::task_attachment_dir_from_chat_root(&attachment_root);
    Ok(Db {
        conn,
        workspace_id,
        path,
        attachment_root,
        task_attachment_root,
    })
}

fn table_exists(conn: &Connection, name: &str) -> Result<bool, Fail> {
    let found: Option<String> = conn
        .query_row(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name = ?1",
            params![name],
            |row| row.get(0),
        )
        .optional()
        .map_err(|err| Fail::internal(err.to_string()))?;
    Ok(found.is_some())
}

fn ensure_schema(conn: &Connection) -> Result<(), Fail> {
    if table_exists(conn, "users")? {
        return Ok(());
    }
    for statement in MIGRATION_SQL.split("--> statement-breakpoint") {
        let statement = statement.trim();
        if statement.is_empty() {
            continue;
        }
        conn.execute_batch(statement)
            .map_err(|err| Fail::internal(format!("迁移失败: {err}")))?;
    }
    let hash = hex::encode(Sha256::digest(MIGRATION_SQL.as_bytes()));
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS \"__drizzle_migrations\" (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            hash TEXT NOT NULL,
            created_at NUMERIC
        )",
    )
    .map_err(|err| Fail::internal(err.to_string()))?;
    conn.execute(
        "INSERT INTO \"__drizzle_migrations\" (hash, created_at) VALUES (?1, ?2)",
        params![hash, MIGRATION_CREATED_AT],
    )
    .map_err(|err| Fail::internal(err.to_string()))?;
    Ok(())
}

fn column_exists(conn: &Connection, table: &str, column: &str) -> Result<bool, Fail> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(|err| Fail::internal(err.to_string()))?;
    let names = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|err| Fail::internal(err.to_string()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| Fail::internal(err.to_string()))?;
    Ok(names.iter().any(|name| name == column))
}

fn ensure_routing_fields(conn: &Connection) -> Result<(), Fail> {
    let tx = rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)
        .map_err(|err| Fail::internal(err.to_string()))?;
    for (table, column) in [
        ("projects", "description"),
        ("projects", "work_path"),
        ("themes", "description"),
        ("themes", "scenarios"),
        ("labels", "description"),
        ("agents", "description"),
    ] {
        if !column_exists(&tx, table, column)? {
            tx.execute(&format!("ALTER TABLE {table} ADD COLUMN {column} TEXT NOT NULL DEFAULT ''"), [])
                .map_err(|err| Fail::internal(err.to_string()))?;
        }
    }
    let mut version: i64 = tx.pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|err| Fail::internal(err.to_string()))?;
    if version < 1 {
        backfill_agent_descriptions(&tx)?;
        tx.pragma_update(None, "user_version", 1)
            .map_err(|err| Fail::internal(err.to_string()))?;
        version = 1;
    }
    if version < 2 {
        if column_exists(&tx, "agents", "name")? {
            tx.execute(
                "UPDATE agents SET description = ?1 WHERE name = ?2 AND description = ?3",
                params![
                    crate::chat::AGENT_DESCRIPTION,
                    crate::chat::AGENT_NAME,
                    crate::chat::PREVIOUS_AGENT_DESCRIPTION
                ],
            )
            .map_err(|err| Fail::internal(err.to_string()))?;
        }
        tx.pragma_update(None, "user_version", 2)
            .map_err(|err| Fail::internal(err.to_string()))?;
        version = 2;
    }
    if version < 3 {
        if column_exists(&tx, "agents", "name")? {
            tx.execute(
                "UPDATE agents SET description = ?1 WHERE name = ?2 AND description = ?3",
                params![
                    crate::chat::AGENT_DESCRIPTION,
                    crate::chat::AGENT_NAME,
                    crate::chat::AGENT_DESCRIPTION_BEFORE_DRAFTS
                ],
            )
            .map_err(|err| Fail::internal(err.to_string()))?;
        }
        tx.pragma_update(None, "user_version", 3)
            .map_err(|err| Fail::internal(err.to_string()))?;
        version = 3;
    }
    if version < 4 {
        if column_exists(&tx, "agents", "name")? {
            tx.execute(
                "UPDATE agents SET description = ?1 WHERE name = ?2 AND description = ?3",
                params![
                    crate::chat::AGENT_DESCRIPTION,
                    crate::chat::AGENT_NAME,
                    crate::chat::AGENT_DESCRIPTION_AUTO_DRAFT
                ],
            )
            .map_err(|err| Fail::internal(err.to_string()))?;
        }
        tx.pragma_update(None, "user_version", 4)
            .map_err(|err| Fail::internal(err.to_string()))?;
    }
    tx.commit().map_err(|err| Fail::internal(err.to_string()))
}

fn backfill_agent_descriptions(conn: &Connection) -> Result<(), Fail> {
    let rows = {
        let mut stmt = conn.prepare("SELECT id, description, instructions FROM agents")
            .map_err(|err| Fail::internal(err.to_string()))?;
        let rows = stmt.query_map([], |row| Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))).map_err(|err| Fail::internal(err.to_string()))?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|err| Fail::internal(err.to_string()))?
    };
    for (id, description, instructions) in rows {
        if description.trim().is_empty() && !instructions.trim().is_empty() {
            conn.execute(
                "UPDATE agents SET description = ?1 WHERE id = ?2",
                params![instructions.trim(), id],
            ).map_err(|err| Fail::internal(err.to_string()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_agent_descriptions_are_migrated_once() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE projects (id TEXT);
             CREATE TABLE themes (id TEXT);
             CREATE TABLE labels (id TEXT);
             CREATE TABLE agents (id TEXT, description TEXT NOT NULL, instructions TEXT NOT NULL);
             INSERT INTO agents VALUES ('legacy', '　', '  旧说明  '), ('configured', '已有职责', '旧说明');",
        ).unwrap();
        let description = |id: &str| conn.query_row(
            "SELECT description FROM agents WHERE id = ?1",
            params![id],
            |row| row.get::<_, String>(0),
        ).unwrap();

        ensure_routing_fields(&conn).unwrap();
        assert_eq!(description("legacy"), "旧说明");
        assert_eq!(description("configured"), "已有职责");

        conn.execute("UPDATE agents SET description = '' WHERE id = 'legacy'", []).unwrap();
        ensure_routing_fields(&conn).unwrap();
        assert_eq!(description("legacy"), "");
    }

    #[test]
    fn chat_agent_keeps_a_custom_description() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE projects (id TEXT);
             CREATE TABLE themes (id TEXT);
             CREATE TABLE labels (id TEXT);
             CREATE TABLE agents (
                id TEXT, name TEXT NOT NULL, description TEXT NOT NULL, instructions TEXT NOT NULL
             );
             INSERT INTO agents VALUES
                ('chat', '聊天框', '回答用户的问题，沿用这场对话。', ''),
                ('custom', '聊天框', '我自己写的职责', ''),
                ('worker', '执行', '回答用户的问题，沿用这场对话。', '');",
        )
        .unwrap();
        ensure_routing_fields(&conn).unwrap();
        let description = |id: &str| {
            conn.query_row(
                "SELECT description FROM agents WHERE id = ?1",
                params![id],
                |row| row.get::<_, String>(0),
            )
            .unwrap()
        };
        assert_eq!(description("chat"), crate::chat::AGENT_DESCRIPTION);
        assert_eq!(description("custom"), "我自己写的职责");
        assert_eq!(description("worker"), "回答用户的问题，沿用这场对话。");
        ensure_routing_fields(&conn).unwrap();
        assert_eq!(description("chat"), crate::chat::AGENT_DESCRIPTION);
    }

    #[test]
    fn chat_agent_stops_creating_drafts_for_every_request() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE projects (id TEXT, description TEXT NOT NULL DEFAULT '', work_path TEXT NOT NULL DEFAULT '');
             CREATE TABLE themes (id TEXT, description TEXT NOT NULL DEFAULT '', scenarios TEXT NOT NULL DEFAULT '');
             CREATE TABLE labels (id TEXT, description TEXT NOT NULL DEFAULT '');
             CREATE TABLE agents (
                id TEXT, name TEXT NOT NULL, description TEXT NOT NULL, instructions TEXT NOT NULL
             );",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO agents VALUES ('chat', '聊天框', ?1, ''), ('custom', '聊天框', '我自己写的职责', '')",
            params![crate::chat::AGENT_DESCRIPTION_AUTO_DRAFT],
        )
        .unwrap();
        conn.pragma_update(None, "user_version", 3).unwrap();
        ensure_routing_fields(&conn).unwrap();
        let description = |id: &str| {
            conn.query_row(
                "SELECT description FROM agents WHERE id = ?1",
                params![id],
                |row| row.get::<_, String>(0),
            )
            .unwrap()
        };
        assert_eq!(description("chat"), crate::chat::AGENT_DESCRIPTION);
        assert_eq!(description("custom"), "我自己写的职责");
        assert_eq!(conn.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0)).unwrap(), 4);
    }
}

/// 已有 `users` 的库不会重跑 drizzle。智能体相关表每次启动补齐，只建表和加列。
fn ensure_agent_schema(conn: &Connection) -> Result<(), Fail> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS daemon_tokens (
            id TEXT PRIMARY KEY,
            user_id TEXT NOT NULL,
            token_hash TEXT NOT NULL UNIQUE,
            created_at TEXT NOT NULL,
            revoked_at TEXT
        );
        CREATE INDEX IF NOT EXISTS daemon_tokens_user_id_idx ON daemon_tokens(user_id);
        CREATE TABLE IF NOT EXISTS runtimes (
            id TEXT PRIMARY KEY,
            workspace_id TEXT NOT NULL,
            daemon_id TEXT NOT NULL,
            device_name TEXT NOT NULL,
            provider TEXT NOT NULL,
            name TEXT NOT NULL,
            version TEXT NOT NULL,
            status TEXT NOT NULL,
            last_seen_at TEXT NOT NULL,
            UNIQUE (workspace_id, daemon_id, provider)
        );
        CREATE INDEX IF NOT EXISTS runtimes_workspace_daemon_idx ON runtimes(workspace_id, daemon_id);
        CREATE TABLE IF NOT EXISTS agents (
            id TEXT PRIMARY KEY,
            workspace_id TEXT NOT NULL,
            name TEXT NOT NULL,
            instructions TEXT NOT NULL DEFAULT '',
            runtime_id TEXT NOT NULL,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            archived INTEGER NOT NULL DEFAULT 0,
            acp_session_id TEXT,
            acp_connection_count INTEGER NOT NULL DEFAULT 0,
            pm_schedulable INTEGER NOT NULL DEFAULT 1
        );
        CREATE INDEX IF NOT EXISTS agents_workspace_archived_idx ON agents(workspace_id, archived);
        CREATE TABLE IF NOT EXISTS task_runs (
            id TEXT PRIMARY KEY,
            task_id TEXT NOT NULL,
            agent_id TEXT NOT NULL,
            runtime_id TEXT NOT NULL,
            daemon_token_id TEXT NOT NULL,
            status TEXT NOT NULL,
            error TEXT,
            started_at TEXT NOT NULL,
            finished_at TEXT
        );
        CREATE INDEX IF NOT EXISTS task_runs_task_status_idx ON task_runs(task_id, status);
        CREATE TABLE IF NOT EXISTS chat_sessions (
            id TEXT PRIMARY KEY,
            agent_id TEXT,
            cli_session_id TEXT,
            follow_up TEXT,
            phase TEXT NOT NULL DEFAULT 'idle',
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS chat_messages (
            id TEXT PRIMARY KEY,
            session_id TEXT NOT NULL,
            role TEXT NOT NULL,
            content TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS chat_messages_session_idx ON chat_messages(session_id, created_at);
        CREATE TABLE IF NOT EXISTS chat_runs (
            id TEXT PRIMARY KEY,
            session_id TEXT NOT NULL,
            agent_id TEXT NOT NULL,
            runtime_id TEXT NOT NULL,
            daemon_token_id TEXT NOT NULL,
            status TEXT NOT NULL,
            error TEXT,
            started_at TEXT NOT NULL,
            finished_at TEXT
        );
        CREATE INDEX IF NOT EXISTS chat_runs_session_status_idx ON chat_runs(session_id, status);
        CREATE TABLE IF NOT EXISTS chat_events (
            id TEXT PRIMARY KEY,
            session_id TEXT NOT NULL,
            run_id TEXT NOT NULL,
            seq INTEGER NOT NULL,
            kind TEXT NOT NULL,
            tool TEXT,
            content TEXT NOT NULL DEFAULT '',
            input_json TEXT,
            created_at TEXT NOT NULL,
            UNIQUE (run_id, seq)
        );
        CREATE INDEX IF NOT EXISTS chat_events_run_idx ON chat_events(run_id, seq);
        CREATE TABLE IF NOT EXISTS chat_attachments (
            id TEXT PRIMARY KEY,
            message_id TEXT NOT NULL,
            name TEXT NOT NULL,
            mime TEXT NOT NULL,
            size INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS chat_attachments_message_idx ON chat_attachments(message_id);",
    )
    .map_err(|err| Fail::internal(format!("智能体迁移失败: {err}")))?;
    if table_exists(conn, "chat_messages")? && !column_exists(conn, "chat_messages", "run_id")? {
        conn.execute("ALTER TABLE chat_messages ADD COLUMN run_id TEXT", [])
            .map_err(|err| Fail::internal(format!("智能体迁移失败: {err}")))?;
    }
    if table_exists(conn, "chat_messages")? && !column_exists(conn, "chat_messages", "skill_name")? {
        conn.execute("ALTER TABLE chat_messages ADD COLUMN skill_name TEXT", [])
            .map_err(|err| Fail::internal(format!("智能体迁移失败: {err}")))?;
    }
    if table_exists(conn, "chat_sessions")? && !column_exists(conn, "chat_sessions", "focus_skill_id")? {
        conn.execute("ALTER TABLE chat_sessions ADD COLUMN focus_skill_id TEXT", [])
            .map_err(|err| Fail::internal(format!("智能体迁移失败: {err}")))?;
    }
    if table_exists(conn, "agents")? && !column_exists(conn, "agents", "acp_session_id")? {
        conn.execute("ALTER TABLE agents ADD COLUMN acp_session_id TEXT", [])
            .map_err(|err| Fail::internal(format!("智能体迁移失败: {err}")))?;
    }
    if table_exists(conn, "agents")? && !column_exists(conn, "agents", "acp_connection_count")? {
        conn.execute(
            "ALTER TABLE agents ADD COLUMN acp_connection_count INTEGER NOT NULL DEFAULT 0",
            [],
        )
        .map_err(|err| Fail::internal(format!("智能体迁移失败: {err}")))?;
    }
    if table_exists(conn, "agents")? && !column_exists(conn, "agents", "pm_schedulable")? {
        conn.execute(
            "ALTER TABLE agents ADD COLUMN pm_schedulable INTEGER NOT NULL DEFAULT 1",
            [],
        )
        .map_err(|err| Fail::internal(format!("智能体迁移失败: {err}")))?;
    }
    if table_exists(conn, "tasks")? && !column_exists(conn, "tasks", "agent_id")? {
        conn.execute("ALTER TABLE tasks ADD COLUMN agent_id TEXT", [])
            .map_err(|err| Fail::internal(format!("智能体迁移失败: {err}")))?;
    }
    if table_exists(conn, "tasks")? && !column_exists(conn, "tasks", "cli_session_id")? {
        conn.execute("ALTER TABLE tasks ADD COLUMN cli_session_id TEXT", [])
            .map_err(|err| Fail::internal(format!("智能体迁移失败: {err}")))?;
    }
    if table_exists(conn, "users")? && !column_exists(conn, "users", "api_credential")? {
        conn.execute("ALTER TABLE users ADD COLUMN api_credential TEXT", [])
            .map_err(|err| Fail::internal(format!("智能体迁移失败: {err}")))?;
    }
    if table_exists(conn, "users")? {
        conn.execute_batch(
            "CREATE UNIQUE INDEX IF NOT EXISTS users_api_credential_uidx
             ON users(api_credential) WHERE api_credential IS NOT NULL;",
        )
        .map_err(|err| Fail::internal(format!("智能体迁移失败: {err}")))?;
    }
    if table_exists(conn, "tasks")? && !column_exists(conn, "tasks", "agent_follow_up")? {
        conn.execute("ALTER TABLE tasks ADD COLUMN agent_follow_up TEXT", [])
            .map_err(|err| Fail::internal(format!("智能体迁移失败: {err}")))?;
    }
    if table_exists(conn, "projects")? && !column_exists(conn, "projects", "agent_id")? {
        conn.execute("ALTER TABLE projects ADD COLUMN agent_id TEXT", [])
            .map_err(|err| Fail::internal(format!("智能体迁移失败: {err}")))?;
    }
    if table_exists(conn, "projects")? && !column_exists(conn, "projects", "chat_phase")? {
        conn.execute(
            "ALTER TABLE projects ADD COLUMN chat_phase TEXT NOT NULL DEFAULT 'idle'",
            [],
        )
        .map_err(|err| Fail::internal(format!("智能体迁移失败: {err}")))?;
    }
    if table_exists(conn, "projects")? && !column_exists(conn, "projects", "chat_follow_up")? {
        conn.execute("ALTER TABLE projects ADD COLUMN chat_follow_up TEXT", [])
            .map_err(|err| Fail::internal(format!("智能体迁移失败: {err}")))?;
    }
    if table_exists(conn, "projects")? && !column_exists(conn, "projects", "chat_acp_session_id")? {
        conn.execute("ALTER TABLE projects ADD COLUMN chat_acp_session_id TEXT", [])
            .map_err(|err| Fail::internal(format!("智能体迁移失败: {err}")))?;
    }
    Ok(())
}

/// 已有库不会重跑 drizzle。主题表和 tasks.theme_id 每次启动补齐。
fn ensure_theme_schema(conn: &Connection) -> Result<(), Fail> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS themes (
            id TEXT PRIMARY KEY,
            project_id TEXT NOT NULL,
            name TEXT NOT NULL,
            is_default INTEGER NOT NULL DEFAULT 0,
            sort_order INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            deleted_at TEXT
        );
        CREATE INDEX IF NOT EXISTS themes_project_sort_idx ON themes(project_id, sort_order);
        CREATE UNIQUE INDEX IF NOT EXISTS themes_project_active_name_uidx
            ON themes(project_id, name) WHERE deleted_at IS NULL;
        CREATE UNIQUE INDEX IF NOT EXISTS themes_project_default_uidx
            ON themes(project_id) WHERE is_default = 1 AND deleted_at IS NULL;",
    )
    .map_err(|err| Fail::internal(format!("主题迁移失败: {err}")))?;
    if table_exists(conn, "tasks")? && !column_exists(conn, "tasks", "theme_id")? {
        conn.execute("ALTER TABLE tasks ADD COLUMN theme_id TEXT", [])
            .map_err(|err| Fail::internal(format!("主题迁移失败: {err}")))?;
    }
    if table_exists(conn, "tasks")? && !column_exists(conn, "tasks", "squad_id")? {
        conn.execute("ALTER TABLE tasks ADD COLUMN squad_id TEXT", [])
            .map_err(|err| Fail::internal(format!("主题迁移失败: {err}")))?;
    }
    if table_exists(conn, "tasks")? {
        conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS tasks_project_theme_idx ON tasks(project_id, theme_id);",
        )
        .map_err(|err| Fail::internal(format!("主题迁移失败: {err}")))?;
    }
    Ok(())
}

/// 已有库不会重跑 drizzle。工作进展表每次启动补齐。
fn ensure_progress_schema(conn: &Connection) -> Result<(), Fail> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS task_progress_entries (
            id TEXT PRIMARY KEY,
            task_id TEXT NOT NULL,
            entry_day TEXT NOT NULL,
            body_md TEXT NOT NULL,
            sort_order INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            deleted_at TEXT
        );
        CREATE INDEX IF NOT EXISTS task_progress_entries_task_day_sort_idx
            ON task_progress_entries(task_id, entry_day, sort_order);",
    )
    .map_err(|err| Fail::internal(format!("工作进展迁移失败: {err}")))?;
    Ok(())
}

/// 已有库不会重跑 drizzle。工作项附件表每次启动补齐。
fn ensure_task_attachment_schema(conn: &Connection) -> Result<(), Fail> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS task_attachments (
            id TEXT PRIMARY KEY,
            task_id TEXT NOT NULL,
            name TEXT NOT NULL,
            mime TEXT NOT NULL,
            size INTEGER NOT NULL,
            created_at TEXT NOT NULL,
            deleted_at TEXT
        );
        CREATE INDEX IF NOT EXISTS task_attachments_task_created_idx
            ON task_attachments(task_id, created_at);",
    )
    .map_err(|err| Fail::internal(format!("工作项附件迁移失败: {err}")))?;
    Ok(())
}

/// 已有库不会重跑 drizzle。小队表每次启动补齐，规则不写在这里。
fn ensure_squad_schema(conn: &Connection) -> Result<(), Fail> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS squads (
            id TEXT PRIMARY KEY,
            workspace_id TEXT NOT NULL,
            name TEXT NOT NULL,
            description TEXT NOT NULL DEFAULT '',
            pm_agent_id TEXT NOT NULL,
            archived INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS squads_workspace_idx ON squads(workspace_id, updated_at);
        CREATE TABLE IF NOT EXISTS squad_members (
            squad_id TEXT NOT NULL,
            agent_id TEXT NOT NULL,
            role TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL,
            PRIMARY KEY (squad_id, agent_id)
        );
        CREATE TABLE IF NOT EXISTS squad_runs (
            id TEXT PRIMARY KEY,
            squad_id TEXT NOT NULL,
            status TEXT NOT NULL,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS squad_runs_squad_idx ON squad_runs(squad_id, status);
        CREATE TABLE IF NOT EXISTS squad_tasks (
            id TEXT PRIMARY KEY,
            run_id TEXT NOT NULL,
            title TEXT NOT NULL,
            description TEXT NOT NULL DEFAULT '',
            status TEXT NOT NULL,
            assignee_agent_id TEXT,
            session_id TEXT,
            arrangement TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS squad_tasks_run_idx ON squad_tasks(run_id, status);
        CREATE TABLE IF NOT EXISTS squad_messages (
            id TEXT PRIMARY KEY,
            run_id TEXT NOT NULL,
            task_id TEXT,
            author_agent_id TEXT,
            body TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS squad_messages_run_idx ON squad_messages(run_id, created_at);
        CREATE TABLE IF NOT EXISTS squad_turns (
            id TEXT PRIMARY KEY,
            run_id TEXT NOT NULL,
            task_id TEXT,
            agent_id TEXT NOT NULL,
            runtime_id TEXT NOT NULL,
            daemon_token_id TEXT NOT NULL,
            role TEXT NOT NULL,
            status TEXT NOT NULL,
            error TEXT,
            started_at TEXT NOT NULL,
            finished_at TEXT
        );
        CREATE INDEX IF NOT EXISTS squad_turns_agent_idx ON squad_turns(agent_id, status);
        CREATE TABLE IF NOT EXISTS squad_sessions (
            squad_id TEXT NOT NULL,
            agent_id TEXT NOT NULL,
            session_id TEXT NOT NULL,
            created_at TEXT NOT NULL,
            PRIMARY KEY (squad_id, agent_id)
        );
        CREATE TABLE IF NOT EXISTS squad_share_files (
            id TEXT PRIMARY KEY,
            squad_id TEXT NOT NULL,
            run_id TEXT,
            path TEXT NOT NULL,
            body TEXT NOT NULL,
            author_agent_id TEXT,
            created_at TEXT NOT NULL,
            UNIQUE (squad_id, path)
        );
        CREATE INDEX IF NOT EXISTS squad_share_squad_idx ON squad_share_files(squad_id, created_at);",
    )
    .map_err(|err| Fail::internal(format!("小队迁移失败: {err}")))?;
    if table_exists(conn, "squad_tasks")? && !column_exists(conn, "squad_tasks", "background")? {
        conn.execute(
            "ALTER TABLE squad_tasks ADD COLUMN background TEXT NOT NULL DEFAULT ''",
            [],
        )
        .map_err(|err| Fail::internal(format!("小队迁移失败: {err}")))?;
    }
    if table_exists(conn, "squad_tasks")? && !column_exists(conn, "squad_tasks", "board_task_id")? {
        conn.execute("ALTER TABLE squad_tasks ADD COLUMN board_task_id TEXT", [])
            .map_err(|err| Fail::internal(format!("小队迁移失败: {err}")))?;
    }
    if table_exists(conn, "squads")? && !column_exists(conn, "squads", "chat_phase")? {
        conn.execute(
            "ALTER TABLE squads ADD COLUMN chat_phase TEXT NOT NULL DEFAULT 'idle'",
            [],
        )
        .map_err(|err| Fail::internal(format!("小队迁移失败: {err}")))?;
    }
    if table_exists(conn, "squads")? && !column_exists(conn, "squads", "chat_follow_up")? {
        conn.execute("ALTER TABLE squads ADD COLUMN chat_follow_up TEXT", [])
            .map_err(|err| Fail::internal(format!("小队迁移失败: {err}")))?;
    }
    if table_exists(conn, "squads")? && !column_exists(conn, "squads", "pm_needed")? {
        conn.execute(
            "ALTER TABLE squads ADD COLUMN pm_needed INTEGER NOT NULL DEFAULT 0",
            [],
        )
        .map_err(|err| Fail::internal(format!("小队迁移失败: {err}")))?;
    }
    if table_exists(conn, "squads")? && !column_exists(conn, "squads", "daemon_id")? {
        conn.execute(
            "ALTER TABLE squads ADD COLUMN daemon_id TEXT NOT NULL DEFAULT ''",
            [],
        )
        .map_err(|err| Fail::internal(format!("小队迁移失败: {err}")))?;
    }
    if table_exists(conn, "squads")? && !column_exists(conn, "squads", "main_project_id")? {
        conn.execute("ALTER TABLE squads ADD COLUMN main_project_id TEXT", [])
            .map_err(|err| Fail::internal(format!("小队迁移失败: {err}")))?;
    }
    if table_exists(conn, "squads")? && !column_exists(conn, "squads", "paused")? {
        conn.execute(
            "ALTER TABLE squads ADD COLUMN paused INTEGER NOT NULL DEFAULT 0",
            [],
        )
        .map_err(|err| Fail::internal(format!("小队迁移失败: {err}")))?;
    }
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS squad_project_grants (
            squad_id TEXT NOT NULL,
            project_id TEXT NOT NULL,
            can_commit INTEGER NOT NULL DEFAULT 0,
            updated_at TEXT NOT NULL,
            PRIMARY KEY (squad_id, project_id)
        );
        CREATE TABLE IF NOT EXISTS squad_project_imports (
            squad_id TEXT NOT NULL,
            project_id TEXT NOT NULL,
            baseline_commit TEXT NOT NULL DEFAULT '',
            target_branch TEXT NOT NULL DEFAULT '',
            writable INTEGER NOT NULL DEFAULT 0,
            status TEXT NOT NULL,
            error TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            PRIMARY KEY (squad_id, project_id)
        );
        CREATE TABLE IF NOT EXISTS squad_merge_requests (
            id TEXT PRIMARY KEY,
            squad_id TEXT NOT NULL,
            project_id TEXT NOT NULL,
            target_branch TEXT NOT NULL,
            baseline_commit TEXT NOT NULL,
            source_commit TEXT NOT NULL,
            status TEXT NOT NULL,
            diff_text TEXT NOT NULL DEFAULT '',
            preview_commit TEXT NOT NULL DEFAULT '',
            error TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            confirmed_at TEXT
        );
        CREATE INDEX IF NOT EXISTS squad_merge_squad_idx ON squad_merge_requests(squad_id, status);
        CREATE TABLE IF NOT EXISTS squad_host_jobs (
            id TEXT PRIMARY KEY,
            workspace_id TEXT NOT NULL,
            squad_id TEXT NOT NULL,
            daemon_id TEXT NOT NULL,
            kind TEXT NOT NULL,
            status TEXT NOT NULL,
            payload TEXT NOT NULL,
            result TEXT NOT NULL DEFAULT '',
            error TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS squad_host_jobs_claim_idx
            ON squad_host_jobs(daemon_id, status, created_at);",
    )
    .map_err(|err| Fail::internal(format!("小队迁移失败: {err}")))?;
    conn.execute(
        "UPDATE squads
         SET daemon_id = (
           SELECT rt.daemon_id
           FROM agents a
           JOIN runtimes rt ON rt.id = a.runtime_id
           WHERE a.id = squads.pm_agent_id
         )
         WHERE trim(daemon_id) = ''
           AND EXISTS (
             SELECT 1 FROM agents a
             JOIN runtimes rt ON rt.id = a.runtime_id
             WHERE a.id = squads.pm_agent_id AND trim(rt.daemon_id) != ''
           )",
        [],
    )
    .map_err(|err| Fail::internal(format!("小队迁移失败: {err}")))?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS squad_room_messages (
            id TEXT PRIMARY KEY,
            squad_id TEXT NOT NULL,
            run_id TEXT,
            task_id TEXT,
            author_kind TEXT NOT NULL,
            author_agent_id TEXT,
            content TEXT NOT NULL,
            mentions_json TEXT NOT NULL DEFAULT '[]',
            event_kind TEXT,
            process_run_id TEXT,
            created_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS squad_room_messages_squad_idx
            ON squad_room_messages(squad_id, created_at);
        CREATE TABLE IF NOT EXISTS squad_asks (
            id TEXT PRIMARY KEY,
            squad_id TEXT NOT NULL,
            agent_id TEXT NOT NULL,
            message_id TEXT NOT NULL,
            prompt TEXT NOT NULL,
            skill_id TEXT,
            status TEXT NOT NULL,
            daemon_token_id TEXT,
            created_at TEXT NOT NULL,
            finished_at TEXT
        );
        CREATE INDEX IF NOT EXISTS squad_asks_agent_idx ON squad_asks(agent_id, status);
        CREATE INDEX IF NOT EXISTS squad_asks_squad_idx ON squad_asks(squad_id, created_at);
        CREATE TABLE IF NOT EXISTS squad_events (
            id TEXT PRIMARY KEY,
            squad_id TEXT NOT NULL,
            run_id TEXT NOT NULL,
            agent_id TEXT NOT NULL,
            seq INTEGER NOT NULL,
            kind TEXT NOT NULL,
            tool TEXT,
            content TEXT NOT NULL,
            input_json TEXT,
            created_at TEXT NOT NULL,
            UNIQUE (run_id, seq)
        );
        CREATE INDEX IF NOT EXISTS squad_events_run_idx ON squad_events(run_id, seq);
        CREATE INDEX IF NOT EXISTS squad_events_squad_idx ON squad_events(squad_id, created_at);",
    )
    .map_err(|err| Fail::internal(format!("小队迁移失败: {err}")))?;
    if table_exists(conn, "squad_asks")? && !column_exists(conn, "squad_asks", "daemon_token_id")? {
        conn.execute("ALTER TABLE squad_asks ADD COLUMN daemon_token_id TEXT", [])
            .map_err(|err| Fail::internal(format!("小队迁移失败: {err}")))?;
    }
    if table_exists(conn, "squad_room_messages")? && !column_exists(conn, "squad_room_messages", "process_run_id")? {
        conn.execute("ALTER TABLE squad_room_messages ADD COLUMN process_run_id TEXT", [])
            .map_err(|err| Fail::internal(format!("小队迁移失败: {err}")))?;
    }
    migrate_squad_room_messages(conn)?;
    Ok(())
}

fn migrate_squad_room_messages(conn: &Connection) -> Result<(), Fail> {
    if !table_exists(conn, "squads")? || !table_exists(conn, "squad_room_messages")? {
        return Ok(());
    }
    if !table_exists(conn, "chat_messages")? {
        return Ok(());
    }
    let mut squads = conn
        .prepare("SELECT id, pm_agent_id FROM squads")
        .map_err(|err| Fail::internal(format!("小队迁移失败: {err}")))?;
    let rows = squads
        .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
        .map_err(|err| Fail::internal(format!("小队迁移失败: {err}")))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| Fail::internal(format!("小队迁移失败: {err}")))?;
    for (squad_id, pm_agent_id) in rows {
        let existing: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM squad_room_messages WHERE squad_id = ?1",
                params![squad_id],
                |row| row.get(0),
            )
            .map_err(|err| Fail::internal(format!("小队迁移失败: {err}")))?;
        if existing > 0 {
            continue;
        }
        let pm_name: String = conn
            .query_row(
                "SELECT name FROM agents WHERE id = ?1",
                params![pm_agent_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|err| Fail::internal(format!("小队迁移失败: {err}")))?
            .unwrap_or_else(|| "PM".to_string());
        let session = format!("squad-{squad_id}");
        let mut messages = conn
            .prepare(
                "SELECT id, role, content, created_at FROM chat_messages
                 WHERE session_id = ?1 ORDER BY created_at, id",
            )
            .map_err(|err| Fail::internal(format!("小队迁移失败: {err}")))?;
        let old = messages
            .query_map(params![session], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })
            .map_err(|err| Fail::internal(format!("小队迁移失败: {err}")))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|err| Fail::internal(format!("小队迁移失败: {err}")))?;
        let pm_mention = format!(
            r#"[{{"kind":"pm","id":{},"name":{}}}]"#,
            serde_json::to_string(&pm_agent_id).unwrap_or_else(|_| "\"\"".to_string()),
            serde_json::to_string(&pm_name).unwrap_or_else(|_| "\"PM\"".to_string())
        );
        for (id, role, content, created_at) in old {
            let (author_kind, author_agent_id, mentions) = if role == "assistant" {
                ("agent", Some(pm_agent_id.as_str()), "[]")
            } else {
                ("human", None, pm_mention.as_str())
            };
            conn.execute(
                "INSERT INTO squad_room_messages (
                    id, squad_id, run_id, task_id, author_kind, author_agent_id, content, mentions_json, event_kind, created_at
                 ) VALUES (?1, ?2, NULL, NULL, ?3, ?4, ?5, ?6, NULL, ?7)",
                params![id, squad_id, author_kind, author_agent_id, content, mentions, created_at],
            )
            .map_err(|err| Fail::internal(format!("小队迁移失败: {err}")))?;
        }
    }
    Ok(())
}

fn seed_if_empty(conn: &Connection) -> Result<String, Fail> {
    let user_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM users", [], |row| row.get(0))
        .map_err(|err| Fail::internal(err.to_string()))?;
    if user_count > 0 {
        let workspace_id: Option<String> = conn
            .query_row(
                "SELECT id FROM workspaces ORDER BY rowid LIMIT 1",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(|err| Fail::internal(err.to_string()))?;
        return workspace_id.ok_or_else(|| Fail::internal("存在用户但缺少工作区"));
    }

    let created_at = now_iso();
    let user_id = auth::new_id();
    let workspace_id = auth::new_id();
    let password_hash = hash_password(&auth::bootstrap_password(), None)?;
    conn.execute(
        "INSERT INTO users (id, account, password_hash, created_at) VALUES (?1, 'demo', ?2, ?3)",
        params![user_id, password_hash, created_at],
    )
    .map_err(|err| Fail::internal(err.to_string()))?;
    conn.execute(
        "INSERT INTO workspaces (id, user_id, name, created_at) VALUES (?1, ?2, '默认工作区', ?3)",
        params![workspace_id, user_id, created_at],
    )
    .map_err(|err| Fail::internal(err.to_string()))?;

    let columns = [
        ("backlog", "积压", 0),
        ("todo", "待办", 1),
        ("in_progress", "进行中", 2),
        ("done", "完毕", 3),
        ("cancelled", "取消", 4),
    ];
    let mut column_ids = std::collections::HashMap::new();
    for (key, name, sort_order) in columns {
        let id = auth::new_id();
        conn.execute(
            "INSERT INTO board_columns (id, workspace_id, key, name, sort_order) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, workspace_id, key, name, sort_order],
        )
        .map_err(|err| Fail::internal(err.to_string()))?;
        column_ids.insert(key, id);
    }

    let label_frontend = auth::new_id();
    let label_api = auth::new_id();
    let label_design = auth::new_id();
    for (id, name, color, sort_order) in [
        (label_frontend.as_str(), "前端", "#006399", 0),
        (label_api.as_str(), "API", "#30a46c", 1),
        (label_design.as_str(), "设计", "#f76b15", 2),
    ] {
        conn.execute(
            "INSERT INTO labels (id, workspace_id, name, color, sort_order, created_at, updated_at, deleted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, NULL)",
            params![id, workspace_id, name, color, sort_order, created_at],
        )
        .map_err(|err| Fail::internal(err.to_string()))?;
    }

    let project_alpha = auth::new_id();
    let project_beta = auth::new_id();
    for (id, name, slug, sort_order) in [
        (project_alpha.as_str(), "Alpha", "alpha", 0),
        (project_beta.as_str(), "Beta", "beta", 1),
    ] {
        conn.execute(
            "INSERT INTO projects (id, workspace_id, name, slug, sort_order, archived, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, ?6)",
            params![id, workspace_id, name, slug, sort_order, created_at],
        )
        .map_err(|err| Fail::internal(err.to_string()))?;
    }

    let yesterday = chrono::Utc::now() - chrono::Duration::days(1);
    let yesterday_iso = format!(
        "{}.{:03}Z",
        yesterday.format("%Y-%m-%dT%H:%M:%S"),
        yesterday.timestamp_subsec_millis()
    );
    let soon = chrono::Utc::now() + chrono::Duration::days(2);
    let soon_iso = format!(
        "{}.{:03}Z",
        soon.format("%Y-%m-%dT%H:%M:%S"),
        soon.timestamp_subsec_millis()
    );
    let start_day = created_at.get(..10).unwrap_or("").to_string();

    let t1 = auth::new_id();
    let t1_child = auth::new_id();
    let t2 = auth::new_id();
    let t3 = auth::new_id();
    let t4 = auth::new_id();
    let t5 = auth::new_id();
    let todo = column_ids["todo"].as_str();
    let backlog = column_ids["backlog"].as_str();
    let in_progress = column_ids["in_progress"].as_str();
    let done = column_ids["done"].as_str();
    let alpha_theme = crate::store::ensure_default_theme(conn, &project_alpha)?;
    let beta_theme = crate::store::ensure_default_theme(conn, &project_beta)?;

    insert_task(conn, &t1, &project_alpha, None, &alpha_theme, todo, "梳理看板交互", "拖拽与状态菜单共用 move 语义。", "high", None, Some(&yesterday_iso), 0, 0, None, &created_at)?;
    insert_task(conn, &t1_child, &project_alpha, Some(&t1), &alpha_theme, todo, "列内滚动与横滑", "", "medium", None, None, 1, 0, None, &created_at)?;
    insert_task(conn, &t2, &project_alpha, None, &alpha_theme, backlog, "补齐 OpenAPI 契约", "", "low", None, None, 0, 0, None, &created_at)?;
    insert_task(conn, &t3, &project_alpha, None, &alpha_theme, in_progress, "实现详情抽屉骨架", "状态 / 优先级 / 日期先可编辑；活动与评论后置完整。", "urgent", Some(&start_day), Some(&soon_iso), 0, 0, None, &created_at)?;
    insert_task(conn, &t4, &project_alpha, None, &alpha_theme, done, "Phase 1 应用壳", "", "none", None, None, 0, 0, Some(&created_at), &created_at)?;
    insert_task(conn, &t5, &project_beta, None, &beta_theme, todo, "Beta 起步任务", "", "none", None, None, 0, 0, None, &created_at)?;

    for (task_id, label_id) in [
        (t1.as_str(), label_frontend.as_str()),
        (t1.as_str(), label_design.as_str()),
        (t3.as_str(), label_frontend.as_str()),
        (t2.as_str(), label_api.as_str()),
    ] {
        conn.execute(
            "INSERT INTO task_labels (task_id, label_id, created_at) VALUES (?1, ?2, ?3)",
            params![task_id, label_id, created_at],
        )
        .map_err(|err| Fail::internal(err.to_string()))?;
    }

    conn.execute(
        "INSERT INTO journal_entries (id, workspace_id, entry_day, body_md, sort_order, created_at, updated_at, deleted_at)
         VALUES (?1, ?2, ?3, ?4, 0, ?5, ?5, NULL)",
        params![
            auth::new_id(),
            workspace_id,
            today_in_shanghai(),
            "日记种子：今天想到要把 overdue 左边线做明显一点。",
            created_at
        ],
    )
    .map_err(|err| Fail::internal(err.to_string()))?;

    println!("演示数据已写入");
    Ok(workspace_id)
}

fn insert_task(
    conn: &Connection,
    id: &str,
    project_id: &str,
    parent_id: Option<&str>,
    theme_id: &str,
    column_id: &str,
    title: &str,
    description: &str,
    priority: &str,
    start_at: Option<&str>,
    due_at: Option<&str>,
    depth: i64,
    sort_order: i64,
    completed_at: Option<&str>,
    created_at: &str,
) -> Result<(), Fail> {
    conn.execute(
        "INSERT INTO tasks (
            id, project_id, parent_id, theme_id, column_id, title, description_md, priority,
            start_at, due_at, task_type, depth, sort_order, completed_at, created_at, updated_at, deleted_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'human', ?11, ?12, ?13, ?14, ?14, NULL)",
        params![
            id,
            project_id,
            parent_id,
            theme_id,
            column_id,
            title,
            description,
            priority,
            start_at,
            due_at,
            depth,
            sort_order,
            completed_at,
            created_at
        ],
    )
    .map_err(|err| Fail::internal(err.to_string()))?;
    Ok(())
}

fn ensure_chat_queue_schema(conn: &Connection) -> Result<(), Fail> {
    let columns = [
        ("chat_sessions", "pending_turns"),
        ("chat_sessions", "follow_up_message_id"),
        ("work_item_drafts", "pending_turns"),
        ("work_item_drafts", "follow_up_message_id"),
        ("projects", "chat_pending_turns"),
        ("projects", "chat_follow_up_message_id"),
        ("squads", "chat_pending_turns"),
        ("squads", "chat_follow_up_message_id"),
    ];
    for (table, column) in columns {
        if table_exists(conn, table)? && !column_exists(conn, table, column)? {
            conn.execute(&format!("ALTER TABLE {table} ADD COLUMN {column} TEXT"), [])
                .map_err(|err| Fail::internal(format!("聊天排队迁移失败: {err}")))?;
        }
    }
    Ok(())
}

fn clear_work_item_agents(conn: &Connection) -> Result<(), Fail> {
    if table_exists(conn, "tasks")? && column_exists(conn, "tasks", "agent_id")? {
        conn.execute("UPDATE tasks SET agent_id = NULL WHERE agent_id IS NOT NULL", [])
            .map_err(|err| Fail::internal(format!("工作项解绑失败: {err}")))?;
    }
    if table_exists(conn, "work_item_drafts")? && column_exists(conn, "work_item_drafts", "agent_id")? {
        conn.execute(
            "UPDATE work_item_drafts SET agent_id = NULL WHERE agent_id IS NOT NULL",
            [],
        )
        .map_err(|err| Fail::internal(format!("草稿解绑失败: {err}")))?;
    }
    if table_exists(conn, "work_item_draft_items")? && column_exists(conn, "work_item_draft_items", "agent_id")? {
        conn.execute(
            "UPDATE work_item_draft_items SET agent_id = NULL WHERE agent_id IS NOT NULL",
            [],
        )
        .map_err(|err| Fail::internal(format!("草稿子项解绑失败: {err}")))?;
    }
    Ok(())
}
