use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use ring::aead;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::{catalog::{self, Catalog, Entry, EntryBody}, db::Db, error::Fail};

const MAX_FILE_BYTES: usize = 1024 * 1024;
const MAX_BUNDLE_BYTES: usize = 8 * MAX_FILE_BYTES;
const MAX_CONFIG_BYTES: usize = 64 * 1024;
const MAX_FILES: usize = 128;

pub fn ensure_schema(conn: &Connection) -> Result<(), Fail> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS skill_files (
            skill_id TEXT NOT NULL REFERENCES skills(id) ON DELETE CASCADE,
            path TEXT NOT NULL,
            content TEXT NOT NULL,
            PRIMARY KEY (skill_id, path)
         );",
    )
    .map_err(sql_error)?;
    ensure_mcp_configurations(conn)
}

fn sql_error(error: rusqlite::Error) -> Fail {
    Fail::internal(error.to_string())
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SkillFile {
    path: String,
    content: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SkillFiles {
    files: Vec<SkillFile>,
}

impl SkillFiles {
    fn validate(&self) -> Result<(), Fail> {
        if self.files.len() > MAX_FILES {
            return Err(Fail::bad("每个 Skill 最多保存 128 个文件"));
        }
        if !self.files.iter().any(|file| file.path == "SKILL.md") {
            return Err(Fail::bad("请在根目录添加 SKILL.md"));
        }
        let mut paths = HashSet::new();
        let mut total = 0;
        for file in &self.files {
            if file.path.len() > 512
                || file.path.split('/').any(|part|
                    matches!(part, "" | "." | "..") || part.trim() != part
                )
                || file.path.chars().any(|ch| ch.is_control() || matches!(ch, '\\' | ':'))
            {
                return Err(Fail::bad("文件名应为 Skill 目录下的相对路径"));
            }
            if !paths.insert(file.path.as_str()) {
                return Err(Fail::bad("文件路径重复"));
            }
            if file.content.contains('\0') {
                return Err(Fail::bad("Skill 文件须为 UTF-8 文本"));
            }
            if file.content.len() > MAX_FILE_BYTES {
                return Err(Fail::bad("单个文件最多 1 MiB"));
            }
            if file.path == "SKILL.md" && file.content.trim().is_empty() {
                return Err(Fail::bad("请填写 SKILL.md 的内容"));
            }
            total += file.content.len();
        }
        if total > MAX_BUNDLE_BYTES {
            return Err(Fail::bad("Skill 文件合计最多 8 MiB"));
        }
        for path in &paths {
            if path.match_indices('/').any(|(index, _)| paths.contains(&path[..index])) {
                return Err(Fail::bad("文件路径与目录冲突"));
            }
        }
        Ok(())
    }
}

pub fn stored_skill_files(conn: &Connection, id: &str) -> Result<SkillFiles, Fail> {
    let mut statement = conn.prepare(
        "SELECT path, content FROM skill_files WHERE skill_id = ?1
         ORDER BY path <> 'SKILL.md', path",
    ).map_err(sql_error)?;
    let files = statement.query_map([id], |row| {
        Ok(SkillFile { path: row.get(0)?, content: row.get(1)? })
    }).map_err(sql_error)?;
    Ok(SkillFiles { files: files.collect::<Result<_, _>>().map_err(sql_error)? })
}

pub fn stored_mcp_config(conn: &Connection, id: &str) -> Result<McpConfig, Fail> {
    let body: Option<String> = conn.query_row(
        "SELECT body FROM mcp_server_configurations WHERE server_id = ?1",
        [id],
        |row| row.get(0),
    ).optional().map_err(sql_error)?;
    let Some(body) = body else {
        return Err(Fail::not_found("MCP 还没有配置"));
    };
    serde_json::from_str(&body).map_err(|_| Fail::internal("MCP 配置无法读取"))
}

pub fn skill_files(db: &Db, id: &str) -> Result<SkillFiles, Fail> {
    catalog::get(&db.conn, Catalog::Skills, &db.workspace_id, id)?;
    stored_skill_files(&db.conn, id)
}

pub fn replace_skill_files(db: &Db, id: &str, body: &SkillFiles) -> Result<(), Fail> {
    body.validate()?;
    let tx = db.conn.unchecked_transaction().map_err(sql_error)?;
    catalog::get(&tx, Catalog::Skills, &db.workspace_id, id)?;
    tx.execute("DELETE FROM skill_files WHERE skill_id = ?1", [id])
        .map_err(sql_error)?;
    insert_skill_files(&tx, id, body)?;
    catalog::touch(&tx, Catalog::Skills, &db.workspace_id, id)?;
    tx.commit().map_err(sql_error)
}

fn insert_skill_files(conn: &Connection, id: &str, body: &SkillFiles) -> Result<(), Fail> {
    for file in &body.files {
        conn.execute(
            "INSERT INTO skill_files (skill_id, path, content) VALUES (?1, ?2, ?3)",
            params![id, file.path, file.content],
        ).map_err(sql_error)?;
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkillImport {
    entry: EntryBody,
    files: Vec<SkillFile>,
}

pub fn import_skill(db: &Db, body: SkillImport) -> Result<Entry, Fail> {
    let files = SkillFiles { files: body.files };
    files.validate()?;
    let tx = db.conn.unchecked_transaction().map_err(sql_error)?;
    let entry = catalog::create(&tx, Catalog::Skills, &db.workspace_id, &body.entry)?;
    insert_skill_files(&tx, &entry.id, &files)?;
    tx.commit().map_err(sql_error)?;
    Ok(entry)
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub enum McpConfig {
    Stdio {
        command: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        env: BTreeMap<String, String>,
    },
    Http {
        url: String,
        #[serde(default)]
        headers: BTreeMap<String, String>,
    },
}

impl McpConfig {
    fn transport(&self) -> &str {
        match self {
            Self::Stdio { .. } => "stdio",
            Self::Http { .. } => "http",
        }
    }

    fn validate(&self) -> Result<(), Fail> {
        match self {
            Self::Stdio { command, args, env } => {
                if command.trim().is_empty() || command.chars().any(char::is_control) {
                    return Err(Fail::bad("STDIO 需要有效的启动命令"));
                }
                if args.iter().any(|value| value.contains('\0')) {
                    return Err(Fail::bad("启动参数不能包含空字符"));
                }
                for (name, value) in env {
                    if name.is_empty() || name.contains('=') || name.contains('\0') || value.contains('\0') {
                        return Err(Fail::bad("环境变量无效"));
                    }
                }
            }
            Self::Http { url: address, headers } => {
                let url = url::Url::parse(address).map_err(|_| Fail::bad("请输入有效的 HTTP 或 HTTPS 地址"))?;
                if !matches!(url.scheme(), "http" | "https") || url.host().is_none()
                    || address.chars().any(char::is_control)
                {
                    return Err(Fail::bad("请输入有效的 HTTP 或 HTTPS 地址"));
                }
                for (name, value) in headers {
                    if axum::http::header::HeaderName::from_bytes(name.as_bytes()).is_err()
                        || axum::http::header::HeaderValue::from_str(value).is_err()
                    {
                        return Err(Fail::bad("请求头无效"));
                    }
                }
            }
        }
        Ok(())
    }

    fn validated_bytes(&self) -> Result<Vec<u8>, Fail> {
        self.validate()?;
        let bytes = serde_json::to_vec(self).map_err(|_| Fail::bad("MCP 配置无效"))?;
        if bytes.len() > MAX_CONFIG_BYTES {
            return Err(Fail::bad("MCP 配置最多 64 KiB"));
        }
        Ok(bytes)
    }
}

pub fn mcp_config(db: &Db, id: &str) -> Result<Option<McpConfig>, Fail> {
    catalog::get(&db.conn, Catalog::McpServers, &db.workspace_id, id)?;
    let body: Option<String> = db.conn.query_row(
        "SELECT body FROM mcp_server_configurations WHERE server_id = ?1",
        [id],
        |row| row.get(0),
    ).optional().map_err(sql_error)?;
    body.map(|text| serde_json::from_str(&text).map_err(|_| Fail::internal("MCP 配置无法读取")))
        .transpose()
}

pub fn replace_mcp_config(db: &Db, id: &str, body: &McpConfig) -> Result<McpConfig, Fail> {
    let stored = stored_config(body)?;
    let tx = db.conn.unchecked_transaction().map_err(sql_error)?;
    catalog::get(&tx, Catalog::McpServers, &db.workspace_id, id)?;
    save_mcp_config(&tx, id, &stored)?;
    catalog::touch(&tx, Catalog::McpServers, &db.workspace_id, id)?;
    tx.commit().map_err(sql_error)?;
    Ok(stored.config)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpImport {
    entry: EntryBody,
    configuration: McpConfig,
}

pub fn import_mcp(db: &Db, body: McpImport) -> Result<Entry, Fail> {
    let stored = stored_config(&body.configuration)?;
    let tx = db.conn.unchecked_transaction().map_err(sql_error)?;
    let entry = catalog::create(&tx, Catalog::McpServers, &db.workspace_id, &body.entry)?;
    save_mcp_config(&tx, &entry.id, &stored)?;
    tx.commit().map_err(sql_error)?;
    Ok(entry)
}

struct StoredConfig {
    config: McpConfig,
    body: String,
    transport: String,
}

fn stored_config(config: &McpConfig) -> Result<StoredConfig, Fail> {
    let bytes = config.validated_bytes()?;
    let body = String::from_utf8(bytes).map_err(|_| Fail::bad("MCP 配置无效"))?;
    let parsed: McpConfig = serde_json::from_str(&body).map_err(|_| Fail::bad("MCP 配置无效"))?;
    Ok(StoredConfig {
        transport: parsed.transport().to_string(),
        config: parsed,
        body,
    })
}

fn save_mcp_config(conn: &Connection, id: &str, stored: &StoredConfig) -> Result<(), Fail> {
    conn.execute(
        "INSERT INTO mcp_server_configurations (server_id, transport, body) VALUES (?1, ?2, ?3)
         ON CONFLICT (server_id) DO UPDATE SET transport = excluded.transport, body = excluded.body",
        params![id, stored.transport, stored.body],
    ).map_err(sql_error)?;
    Ok(())
}

fn ensure_mcp_configurations(conn: &Connection) -> Result<(), Fail> {
    let exists: bool = conn.query_row(
        "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = 'mcp_server_configurations'",
        [],
        |row| row.get(0),
    ).map_err(sql_error)?;
    if !exists {
        return create_mcp_configurations(conn);
    }
    if !column_exists(conn, "sealed")? {
        return Ok(());
    }
    if !column_exists(conn, "body")? {
        conn.execute("ALTER TABLE mcp_server_configurations ADD COLUMN body TEXT", [])
            .map_err(sql_error)?;
    }
    reveal_sealed_configs(conn)?;
    conn.execute_batch(
        "CREATE TABLE mcp_server_configurations_plain (
            server_id TEXT PRIMARY KEY NOT NULL REFERENCES mcp_servers(id) ON DELETE CASCADE,
            transport TEXT NOT NULL CHECK (transport IN ('stdio', 'http')),
            body TEXT NOT NULL
         );
         INSERT INTO mcp_server_configurations_plain (server_id, transport, body)
         SELECT server_id, transport, body FROM mcp_server_configurations
         WHERE body IS NOT NULL;
         DROP TABLE mcp_server_configurations;
         ALTER TABLE mcp_server_configurations_plain RENAME TO mcp_server_configurations;",
    ).map_err(sql_error)
}

fn create_mcp_configurations(conn: &Connection) -> Result<(), Fail> {
    conn.execute_batch(
        "CREATE TABLE mcp_server_configurations (
            server_id TEXT PRIMARY KEY NOT NULL REFERENCES mcp_servers(id) ON DELETE CASCADE,
            transport TEXT NOT NULL CHECK (transport IN ('stdio', 'http')),
            body TEXT NOT NULL
         );",
    ).map_err(sql_error)
}

fn column_exists(conn: &Connection, column: &str) -> Result<bool, Fail> {
    conn.query_row(
        "SELECT COUNT(*) > 0 FROM pragma_table_info('mcp_server_configurations') WHERE name = ?1",
        [column],
        |row| row.get(0),
    ).map_err(sql_error)
}

fn reveal_sealed_configs(conn: &Connection) -> Result<(), Fail> {
    let database: Option<String> = conn.query_row(
        "SELECT file FROM pragma_database_list WHERE name = 'main'",
        [],
        |row| row.get(0),
    ).optional().map_err(sql_error)?;
    let Some(database) = database.filter(|path| !path.is_empty()) else {
        return Ok(());
    };
    let key = match encryption_key(Path::new(&database)) {
        Ok(key) => key,
        Err(_) => return Ok(()),
    };
    let mut statement = conn.prepare(
        "SELECT c.server_id, c.sealed, s.workspace_id
         FROM mcp_server_configurations c
         JOIN mcp_servers s ON s.id = c.server_id
         WHERE c.body IS NULL",
    ).map_err(sql_error)?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?, row.get::<_, String>(2)?))
    }).map_err(sql_error)?;
    let pending = rows.collect::<Result<Vec<_>, _>>().map_err(sql_error)?;
    drop(statement);
    for (id, sealed, workspace_id) in pending {
        let Ok(plain) = open_sealed(&key, &workspace_id, &id, &sealed) else {
            continue;
        };
        let Ok(text) = String::from_utf8(plain) else {
            continue;
        };
        if serde_json::from_str::<McpConfig>(&text).is_err() {
            continue;
        }
        conn.execute(
            "UPDATE mcp_server_configurations SET body = ?1 WHERE server_id = ?2",
            params![text, id],
        ).map_err(sql_error)?;
    }
    Ok(())
}

fn encryption_error() -> Fail {
    Fail::internal("无法读取原先加密的 MCP 配置")
}

fn key_path(database: &Path) -> PathBuf {
    let mut path = database.as_os_str().to_os_string();
    path.push(".mcp-key");
    PathBuf::from(path)
}

fn encryption_key(database: &Path) -> Result<aead::LessSafeKey, Fail> {
    let bytes = fs::read(key_path(database)).map_err(|_| encryption_error())?;
    aead::UnboundKey::new(&aead::AES_256_GCM, &bytes)
        .map(aead::LessSafeKey::new)
        .map_err(|_| encryption_error())
}

fn open_sealed(key: &aead::LessSafeKey, workspace_id: &str, id: &str, sealed: &[u8]) -> Result<Vec<u8>, Fail> {
    if sealed.len() <= aead::NONCE_LEN {
        return Err(encryption_error());
    }
    let (nonce, ciphertext) = sealed.split_at(aead::NONCE_LEN);
    let mut opened = ciphertext.to_vec();
    let aad = format!("goosefs-mcp-v1:{workspace_id}:{id}");
    let plain = key.open_in_place(
        aead::Nonce::try_assume_unique_for_key(nonce).map_err(|_| encryption_error())?,
        aead::Aad::from(aad.as_bytes()),
        &mut opened,
    ).map_err(|_| encryption_error())?;
    Ok(plain.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_config_is_stored_and_returned_as_json() {
        let path = std::env::temp_dir().join(format!("goosefs-mcp-{}.sqlite", crate::auth::new_id()));
        let _ = fs::remove_file(&path);
        let db = crate::db::open(path.to_str().unwrap()).unwrap();
        let imported: McpImport = serde_json::from_str(
            r#"{"entry":{"name":"goosefs","description":"聊天"},"configuration":{"type":"stdio","command":"goosefs-agent","args":["api-mcp"],"env":{"GOOSEFS_API_CREDENTIAL":"fixture-credential"}}}"#,
        ).unwrap();
        let entry = import_mcp(&db, imported).unwrap();
        let loaded = mcp_config(&db, &entry.id).unwrap().unwrap();
        let json = serde_json::to_string(&loaded).unwrap();
        assert!(json.contains("goosefs-agent"));
        assert!(json.contains("api-mcp"));
        assert!(json.contains("fixture-credential"));
        let stored: String = db.conn.query_row(
            "SELECT body FROM mcp_server_configurations WHERE server_id = ?1",
            [&entry.id],
            |row| row.get(0),
        ).unwrap();
        assert!(stored.contains("fixture-credential"));
        assert!(stored.contains("goosefs-agent"));
        let _ = fs::remove_file(&path);
    }
}
