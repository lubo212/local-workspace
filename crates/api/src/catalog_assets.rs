use std::collections::{BTreeMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use ring::{aead, rand};
use ring::rand::SecureRandom;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::{auth, catalog::{self, Catalog, Entry, EntryBody}, db::Db, error::Fail};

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
         );
         CREATE TABLE IF NOT EXISTS mcp_server_configurations (
            server_id TEXT PRIMARY KEY NOT NULL REFERENCES mcp_servers(id) ON DELETE CASCADE,
            transport TEXT NOT NULL CHECK (transport IN ('stdio', 'http')),
            sealed BLOB NOT NULL
         );",
    )
    .map_err(sql_error)
}

fn sql_error(error: rusqlite::Error) -> Fail {
    Fail::internal(error.to_string())
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SkillFile {
    path: String,
    content: String,
}

#[derive(Deserialize, Serialize)]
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

pub fn skill_files(db: &Db, id: &str) -> Result<SkillFiles, Fail> {
    catalog::get(&db.conn, Catalog::Skills, &db.workspace_id, id)?;
    let mut statement = db.conn.prepare(
        "SELECT path, content FROM skill_files WHERE skill_id = ?1
         ORDER BY path <> 'SKILL.md', path",
    ).map_err(sql_error)?;
    let files = statement.query_map([id], |row| {
        Ok(SkillFile { path: row.get(0)?, content: row.get(1)? })
    }).map_err(sql_error)?;
    Ok(SkillFiles { files: files.collect::<Result<_, _>>().map_err(sql_error)? })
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

#[derive(Serialize)]
pub struct McpConfigSummary {
    transport: Option<String>,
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

pub fn mcp_summary(db: &Db, id: &str) -> Result<McpConfigSummary, Fail> {
    catalog::get(&db.conn, Catalog::McpServers, &db.workspace_id, id)?;
    let transport = db.conn.query_row(
        "SELECT transport FROM mcp_server_configurations WHERE server_id = ?1",
        [id],
        |row| row.get(0),
    ).optional().map_err(sql_error)?;
    Ok(McpConfigSummary { transport })
}

pub fn replace_mcp_config(db: &Db, id: &str, body: &McpConfig) -> Result<McpConfigSummary, Fail> {
    let bytes = body.validated_bytes()?;
    let tx = db.conn.unchecked_transaction().map_err(sql_error)?;
    catalog::get(&tx, Catalog::McpServers, &db.workspace_id, id)?;
    let transport = body.transport();
    save_mcp_config(db, &tx, id, transport, bytes)?;
    catalog::touch(&tx, Catalog::McpServers, &db.workspace_id, id)?;
    tx.commit().map_err(sql_error)?;
    Ok(McpConfigSummary { transport: Some(transport.to_string()) })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpImport {
    entry: EntryBody,
    configuration: McpConfig,
}

pub fn import_mcp(db: &Db, body: McpImport) -> Result<Entry, Fail> {
    let bytes = body.configuration.validated_bytes()?;
    let tx = db.conn.unchecked_transaction().map_err(sql_error)?;
    let entry = catalog::create(&tx, Catalog::McpServers, &db.workspace_id, &body.entry)?;
    save_mcp_config(db, &tx, &entry.id, body.configuration.transport(), bytes)?;
    tx.commit().map_err(sql_error)?;
    Ok(entry)
}

fn save_mcp_config(
    db: &Db,
    conn: &Connection,
    id: &str,
    transport: &str,
    bytes: Vec<u8>,
) -> Result<(), Fail> {
    let has_config: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM mcp_server_configurations)", [], |row| row.get(0)
    ).map_err(sql_error)?;
    let key = encryption_key(&db.path, !has_config)?;
    let sealed = seal(&key, &db.workspace_id, id, bytes)?;
    conn.execute(
        "INSERT INTO mcp_server_configurations (server_id, transport, sealed) VALUES (?1, ?2, ?3)
         ON CONFLICT (server_id) DO UPDATE SET transport = excluded.transport, sealed = excluded.sealed",
        params![id, transport, sealed],
    ).map_err(sql_error)?;
    Ok(())
}

fn encryption_error() -> Fail {
    Fail::internal("无法保存加密的 MCP 配置，请检查服务器密钥文件")
}

fn key_path(database: &Path) -> PathBuf {
    let mut path = database.as_os_str().to_os_string();
    path.push(".mcp-key");
    PathBuf::from(path)
}

fn encryption_key(database: &Path, allow_create: bool) -> Result<aead::LessSafeKey, Fail> {
    let path = key_path(database);
    if allow_create && matches!(fs::metadata(&path), Err(err) if err.kind() == ErrorKind::NotFound) {
        create_key(&path).map_err(|_| encryption_error())?;
    }
    let bytes = fs::read(&path).map_err(|_| encryption_error())?;
    aead::UnboundKey::new(&aead::AES_256_GCM, &bytes)
        .map(aead::LessSafeKey::new)
        .map_err(|_| encryption_error())
}

fn create_key(path: &Path) -> std::io::Result<()> {
    let mut key = [0; 32];
    rand::SystemRandom::new().fill(&mut key).map_err(|_| std::io::Error::other("randomness unavailable"))?;
    let pending = path.with_extension(format!("mcp-key-{}", auth::new_id()));
    let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&pending)?;
    let installed = (|| {
        file.write_all(&key)?;
        file.sync_all()?;
        match fs::hard_link(&pending, path) {
            Err(err) if err.kind() == ErrorKind::AlreadyExists => Ok(()),
            Err(err) => Err(err),
            Ok(()) => fs::File::open(path.parent().expect("key directory"))?.sync_all(),
        }
    })();
    let _ = fs::remove_file(pending);
    installed
}

fn seal(key: &aead::LessSafeKey, workspace_id: &str, id: &str, mut bytes: Vec<u8>) -> Result<Vec<u8>, Fail> {
    let mut nonce = [0; aead::NONCE_LEN];
    rand::SystemRandom::new().fill(&mut nonce).map_err(|_| encryption_error())?;
    let aad = format!("goosefs-mcp-v1:{workspace_id}:{id}");
    key.seal_in_place_append_tag(
        aead::Nonce::assume_unique_for_key(nonce), aead::Aad::from(aad.as_bytes()), &mut bytes,
    ).map_err(|_| encryption_error())?;
    let mut sealed = Vec::with_capacity(nonce.len() + bytes.len());
    sealed.extend_from_slice(&nonce);
    sealed.extend(bytes);
    Ok(sealed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn mcp_config_is_sealed_on_disk_and_bound_to_entry() {
        let dir = std::env::temp_dir().join(format!("goosefs-mcp-test-{}", auth::new_id()));
        fs::create_dir(&dir).unwrap();
        let database = dir.join("test.sqlite");
        let key = encryption_key(&database, true).unwrap();
        let original = br#"{"type":"http","url":"https://test.invalid/mcp","headers":{"Authorization":"Bearer fixture-only"}}"#;
        let sealed = seal(&key, "workspace", "entry", original.to_vec()).unwrap();
        assert!(!sealed.windows(b"fixture-only".len()).any(|window| window == b"fixture-only"));
        let path = key_path(&database);
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        let key = encryption_key(&database, false).unwrap();
        let (nonce, ciphertext) = sealed.split_at(aead::NONCE_LEN);
        let mut wrong_entry = ciphertext.to_vec();
        assert!(key.open_in_place(
            aead::Nonce::try_assume_unique_for_key(nonce).unwrap(),
            aead::Aad::from(b"goosefs-mcp-v1:workspace:other"),
            &mut wrong_entry,
        ).is_err());
        let mut reopened = ciphertext.to_vec();
        assert_eq!(key.open_in_place(
            aead::Nonce::try_assume_unique_for_key(nonce).unwrap(),
            aead::Aad::from(b"goosefs-mcp-v1:workspace:entry"),
            &mut reopened,
        ).unwrap(), original);
        fs::remove_file(path).unwrap();
        assert!(encryption_key(&database, false).is_err());
        fs::remove_dir(dir).unwrap();
    }
}
