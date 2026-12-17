use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::{auth, error::Fail, time::now_iso};

#[derive(Clone, Copy)]
pub enum Catalog {
    Skills,
    McpServers,
}

impl Catalog {
    fn table(self) -> &'static str {
        match self {
            Self::Skills => "skills",
            Self::McpServers => "mcp_servers",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntryBody {
    name: String,
    #[serde(default)]
    description: String,
}

impl EntryBody {
    fn validated(&self) -> Result<(&str, &str), Fail> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(Fail::bad("请填写名称"));
        }
        if name.chars().count() > 80 {
            return Err(Fail::bad("名称最多 80 个字符"));
        }
        let description = self.description.trim();
        if description.chars().count() > 2000 {
            return Err(Fail::bad("描述最多 2000 个字符"));
        }
        Ok((name, description))
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub(crate) id: String,
    name: String,
    description: String,
    created_at: String,
    updated_at: String,
}

fn sql_error(err: rusqlite::Error) -> Fail {
    if let rusqlite::Error::SqliteFailure(code, _) = &err {
        if code.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE {
            return Fail::conflict("名称已存在");
        }
    }
    Fail::internal(err.to_string())
}

pub fn ensure_schema(conn: &Connection) -> Result<(), Fail> {
    for catalog in [Catalog::Skills, Catalog::McpServers] {
        let table = catalog.table();
        conn.execute_batch(&format!(
            "CREATE TABLE IF NOT EXISTS {table} (
                id TEXT PRIMARY KEY NOT NULL,
                workspace_id TEXT NOT NULL REFERENCES workspaces(id),
                name TEXT NOT NULL,
                description TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                UNIQUE (workspace_id, name)
             )"
        ))
        .map_err(sql_error)?;
    }
    Ok(())
}

fn read_entry(row: &Row<'_>) -> rusqlite::Result<Entry> {
    Ok(Entry {
        id: row.get("id")?,
        name: row.get("name")?,
        description: row.get("description")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

pub fn list(conn: &Connection, catalog: Catalog, workspace_id: &str) -> Result<Vec<Entry>, Fail> {
    let table = catalog.table();
    let mut statement = conn
        .prepare(&format!(
            "SELECT id, name, description, created_at, updated_at
             FROM {table} WHERE workspace_id = ?1 ORDER BY name COLLATE NOCASE, id"
        ))
        .map_err(sql_error)?;
    let entries = statement.query_map([workspace_id], read_entry).map_err(sql_error)?;
    entries.collect::<Result<Vec<_>, _>>().map_err(sql_error)
}

pub fn get(conn: &Connection, catalog: Catalog, workspace_id: &str, id: &str) -> Result<Entry, Fail> {
    let table = catalog.table();
    conn.query_row(
        &format!(
            "SELECT id, name, description, created_at, updated_at
             FROM {table} WHERE workspace_id = ?1 AND id = ?2"
        ),
        params![workspace_id, id],
        read_entry,
    )
    .optional()
    .map_err(sql_error)?
    .ok_or_else(|| Fail::not_found("条目不存在"))
}

pub fn create(
    conn: &Connection,
    catalog: Catalog,
    workspace_id: &str,
    body: &EntryBody,
) -> Result<Entry, Fail> {
    let (name, description) = body.validated()?;
    let table = catalog.table();
    conn.query_row(
        &format!(
            "INSERT INTO {table} (id, workspace_id, name, description, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)
             RETURNING id, name, description, created_at, updated_at"
        ),
        params![auth::new_id(), workspace_id, name, description, now_iso()],
        read_entry,
    )
    .map_err(sql_error)
}

pub fn update(
    conn: &Connection,
    catalog: Catalog,
    workspace_id: &str,
    id: &str,
    body: &EntryBody,
) -> Result<Entry, Fail> {
    let (name, description) = body.validated()?;
    let table = catalog.table();
    conn.query_row(
        &format!(
            "UPDATE {table} SET name = ?1, description = ?2, updated_at = ?3
             WHERE workspace_id = ?4 AND id = ?5
             RETURNING id, name, description, created_at, updated_at"
        ),
        params![name, description, now_iso(), workspace_id, id],
        read_entry,
    )
    .optional()
    .map_err(sql_error)?
    .ok_or_else(|| Fail::not_found("条目不存在"))
}

pub fn touch(conn: &Connection, catalog: Catalog, workspace_id: &str, id: &str) -> Result<(), Fail> {
    let table = catalog.table();
    conn.execute(
        &format!("UPDATE {table} SET updated_at = ?1 WHERE workspace_id = ?2 AND id = ?3"),
        params![now_iso(), workspace_id, id],
    ).map_err(sql_error)?;
    Ok(())
}

pub fn delete(conn: &Connection, catalog: Catalog, workspace_id: &str, id: &str) -> Result<(), Fail> {
    let table = catalog.table();
    let removed = conn
        .execute(
            &format!("DELETE FROM {table} WHERE workspace_id = ?1 AND id = ?2"),
            params![workspace_id, id],
        )
        .map_err(sql_error)?;
    if removed == 0 {
        return Err(Fail::not_found("条目不存在"));
    }
    Ok(())
}
