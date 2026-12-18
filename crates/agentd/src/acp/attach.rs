use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

const MAX_PER_CONNECTION: usize = 32;

/// 只属于这一路 ACP 连接。不写入智能体。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionAttach {
    pub mcp_servers: Vec<McpServer>,
    pub skills: Vec<SkillSource>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvPair {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpServer {
    Stdio {
        name: String,
        command: String,
        args: Vec<String>,
        env: Vec<EnvPair>,
    },
    Http {
        name: String,
        url: String,
        headers: Vec<EnvPair>,
    },
    Acp { name: String, server_id: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillSource {
    pub name: String,
    pub path: PathBuf,
}

impl McpServer {
    pub fn name(&self) -> &str {
        match self {
            Self::Stdio { name, .. } | Self::Http { name, .. } | Self::Acp { name, .. } => name,
        }
    }

    fn to_json(&self) -> Value {
        match self {
            Self::Stdio {
                name,
                command,
                args,
                env,
            } => json!({
                "type": "stdio",
                "name": name,
                "command": command,
                "args": args,
                "env": pairs_json(env),
            }),
            Self::Http { name, url, headers } => json!({
                "type": "http",
                "name": name,
                "url": url,
                "headers": pairs_json(headers),
            }),
            Self::Acp { name, server_id } => json!({
                "type": "acp",
                "name": name,
                "serverId": server_id,
            }),
        }
    }
}

fn pairs_json(pairs: &[EnvPair]) -> Vec<Value> {
    pairs
        .iter()
        .map(|pair| json!({ "name": pair.name, "value": pair.value }))
        .collect()
}

/// `session/new` 或 `session/load` 的参数。skill 和 MCP 都只来自这一路。
pub fn session_params(cwd: &str, session_id: Option<&str>, attach: &SessionAttach) -> (&'static str, Value) {
    let mut params = Map::new();
    params.insert("cwd".into(), Value::String(cwd.to_string()));
    params.insert(
        "mcpServers".into(),
        Value::Array(attach.mcp_servers.iter().map(McpServer::to_json).collect()),
    );
    if let Some(session_id) = session_id.map(str::trim).filter(|value| !value.is_empty()) {
        params.insert("sessionId".into(), Value::String(session_id.to_string()));
    }
    if !attach.skills.is_empty() {
        params.insert(
            "_meta".into(),
            json!({
                "goosefs": {
                    "skills": attach.skills.iter().map(|skill| json!({
                        "name": skill.name,
                        "path": skill.path.display().to_string(),
                    })).collect::<Vec<_>>()
                }
            }),
        );
    }
    let method = if params.contains_key("sessionId") {
        "session/load"
    } else {
        "session/new"
    };
    (method, Value::Object(params))
}

pub fn push_mcp_file(attach: &mut SessionAttach, path: &Path) -> Result<(), String> {
    let text = fs::read_to_string(path).map_err(|err| format!("读 MCP 配置失败: {err}"))?;
    let value: Value = serde_json::from_str(&text).map_err(|_| "MCP 配置不是 JSON".to_string())?;
    let servers = mcp_from_json(&value)?;
    for server in servers {
        push_mcp(attach, server)?;
    }
    Ok(())
}

pub(super) fn push_chat_mcp_file(attach: &mut SessionAttach, path: &Path) -> Result<(), String> {
    let mut mounted = SessionAttach::default();
    push_mcp_file(&mut mounted, path)?;
    if let Some(McpServer::Stdio { name, .. }) = attach.mcp_servers.first_mut() {
        if mounted.mcp_servers.iter().any(|server| server.name() == name) {
            let mut alias = "goosefs-workbench".to_string();
            let mut suffix = 2;
            while mounted.mcp_servers.iter().any(|server| server.name() == alias) {
                alias = format!("goosefs-workbench-{suffix}");
                suffix += 1;
            }
            *name = alias;
        }
    }
    for server in mounted.mcp_servers {
        push_mcp(attach, server)?;
    }
    Ok(())
}

pub fn push_skill(attach: &mut SessionAttach, path: &Path) -> Result<(), String> {
    let path = absolute(path);
    let meta = fs::metadata(&path).map_err(|_| format!("skill 不存在: {}", path.display()))?;
    let root = if meta.is_file() {
        if path.file_name().and_then(|name| name.to_str()) != Some("SKILL.md") {
            return Err("skill 文件要叫 SKILL.md".into());
        }
        path.parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .ok_or("skill 目录无效")?
            .to_path_buf()
    } else if meta.is_dir() {
        if !path.join("SKILL.md").is_file() {
            return Err(format!("skill 目录里没有 SKILL.md: {}", path.display()));
        }
        path
    } else {
        return Err("skill 要是目录或 SKILL.md".into());
    };
    let name = root
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("")
        .trim()
        .to_string();
    check_name("skill", &name)?;
    if attach.skills.iter().any(|skill| skill.name == name) {
        return Err(format!("这一路已经有同名 skill {name}"));
    }
    if attach.skills.len() >= MAX_PER_CONNECTION {
        return Err(format!("这一路最多 {MAX_PER_CONNECTION} 个 skill"));
    }
    attach.skills.push(SkillSource { name, path: root });
    Ok(())
}

fn push_mcp(attach: &mut SessionAttach, server: McpServer) -> Result<(), String> {
    check_name("MCP", server.name())?;
    if attach.mcp_servers.iter().any(|item| item.name() == server.name()) {
        return Err(format!("这一路已经有同名 MCP {}", server.name()));
    }
    if attach.mcp_servers.len() >= MAX_PER_CONNECTION {
        return Err(format!("这一路最多 {MAX_PER_CONNECTION} 个 MCP"));
    }
    attach.mcp_servers.push(server);
    Ok(())
}

fn mcp_from_json(value: &Value) -> Result<Vec<McpServer>, String> {
    if let Some(servers) = value.get("mcpServers").and_then(Value::as_object) {
        let mut names: Vec<&String> = servers.keys().collect();
        names.sort();
        return names
            .into_iter()
            .map(|name| mcp_from_entry(name, &servers[name]))
            .collect();
    }
    let Some(items) = value.as_array() else {
        return Err("MCP 配置要是 {\"mcpServers\":{...}} 或数组".into());
    };
    items.iter().map(mcp_from_acp).collect()
}

fn mcp_from_entry(name: &str, entry: &Value) -> Result<McpServer, String> {
    let name = name.trim();
    check_name("MCP", name)?;
    let kind = entry.get("type").and_then(Value::as_str).unwrap_or("").trim();
    let command = text_field(entry, "command");
    let url = text_field(entry, "url");
    let server_id = text_field(entry, "serverId");
    if kind == "acp" || (!server_id.is_empty() && command.is_empty() && url.is_empty()) {
        if server_id.is_empty() {
            return Err(format!("MCP {name} 缺少 serverId"));
        }
        return Ok(McpServer::Acp {
            name: name.to_string(),
            server_id,
        });
    }
    if kind == "http" || kind == "sse" || (!url.is_empty() && command.is_empty()) {
        if url.is_empty() {
            return Err(format!("MCP {name} 缺少 url"));
        }
        return Ok(McpServer::Http {
            name: name.to_string(),
            url,
            headers: pairs_field(entry, "headers")?,
        });
    }
    if command.is_empty() {
        return Err(format!("MCP {name} 需要 command 或 url"));
    }
    Ok(McpServer::Stdio {
        name: name.to_string(),
        command,
        args: string_list(entry, "args")?,
        env: pairs_field(entry, "env")?,
    })
}

fn mcp_from_acp(entry: &Value) -> Result<McpServer, String> {
    let name = text_field(entry, "name");
    if name.is_empty() {
        return Err("MCP 需要名字".into());
    }
    mcp_from_entry(&name, entry)
}

fn text_field(entry: &Value, key: &str) -> String {
    entry.get(key).and_then(Value::as_str).unwrap_or("").trim().to_string()
}

fn string_list(entry: &Value, key: &str) -> Result<Vec<String>, String> {
    let Some(value) = entry.get(key) else {
        return Ok(Vec::new());
    };
    let Some(items) = value.as_array() else {
        return Err(format!("MCP 的 {key} 要是字符串数组"));
    };
    items
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_string)
                .ok_or_else(|| format!("MCP 的 {key} 要是字符串数组"))
        })
        .collect()
}

fn pairs_field(entry: &Value, key: &str) -> Result<Vec<EnvPair>, String> {
    let Some(value) = entry.get(key) else {
        return Ok(Vec::new());
    };
    if let Some(object) = value.as_object() {
        let mut names: Vec<&String> = object.keys().collect();
        names.sort();
        return names
            .into_iter()
            .map(|name| {
                let value = object[name]
                    .as_str()
                    .ok_or_else(|| format!("MCP 的 {key} 值要是字符串"))?;
                Ok(EnvPair {
                    name: name.clone(),
                    value: value.to_string(),
                })
            })
            .collect();
    }
    let Some(items) = value.as_array() else {
        return Err(format!("MCP 的 {key} 要是对象或数组"));
    };
    items
        .iter()
        .map(|item| {
            let name = text_field(item, "name");
            if name.is_empty() {
                return Err(format!("MCP 的 {key} 需要名字"));
            }
            Ok(EnvPair {
                name,
                value: text_field(item, "value"),
            })
        })
        .collect()
}

fn check_name(kind: &str, name: &str) -> Result<(), String> {
    if name.is_empty()
        || name.len() > 80
        || name.contains('/')
        || name.contains('\\')
        || name.chars().any(char::is_control)
    {
        return Err(format!("{kind} 名字无效"));
    }
    Ok(())
}

fn absolute(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")).join(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_attach_keeps_the_session_params_plain() {
        let (method, params) = session_params("/tmp/work", None, &SessionAttach::default());
        assert_eq!(method, "session/new");
        assert_eq!(params["mcpServers"], json!([]));
        assert!(params.get("_meta").is_none());
        assert!(params.get("sessionId").is_none());
    }

    #[test]
    fn each_connection_carries_its_own_mcp_and_skills() {
        let first = SessionAttach {
            mcp_servers: vec![McpServer::Stdio {
                name: "fetch".into(),
                command: "uvx".into(),
                args: vec!["mcp-server-fetch".into()],
                env: vec![EnvPair {
                    name: "API_KEY".into(),
                    value: "secret".into(),
                }],
            }],
            skills: vec![SkillSource {
                name: "review".into(),
                path: PathBuf::from("/skills/review"),
            }],
        };
        let second = SessionAttach {
            mcp_servers: vec![McpServer::Http {
                name: "remote".into(),
                url: "https://example.com/mcp".into(),
                headers: vec![],
            }],
            skills: vec![],
        };
        let (method, params) = session_params("/work", Some("sess-keep"), &first);
        assert_eq!(method, "session/load");
        assert_eq!(params["sessionId"], "sess-keep");
        assert_eq!(params["mcpServers"][0]["type"], "stdio");
        assert_eq!(params["mcpServers"][0]["env"][0]["value"], "secret");
        assert_eq!(params["_meta"]["goosefs"]["skills"][0]["name"], "review");

        let (_, other) = session_params("/work", None, &second);
        assert_eq!(other["mcpServers"][0]["type"], "http");
        assert!(other.get("_meta").is_none());
        assert_ne!(params["mcpServers"], other["mcpServers"]);
    }

    #[test]
    fn claude_mcp_file_and_skill_directory_attach_to_one_connection() {
        let root = std::env::temp_dir().join(format!("gfs-attach-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let skill = root.join("review");
        fs::create_dir_all(&skill).unwrap();
        fs::write(skill.join("SKILL.md"), "# review").unwrap();
        let mcp = root.join("mcp.json");
        fs::write(
            &mcp,
            r#"{"mcpServers":{"fetch":{"command":"uvx","args":["mcp-server-fetch"],"env":{"API_KEY":"secret"}}}}"#,
        )
        .unwrap();
        let mut attach = SessionAttach::default();
        push_mcp_file(&mut attach, &mcp).unwrap();
        push_skill(&mut attach, &skill).unwrap();
        assert_eq!(attach.mcp_servers.len(), 1);
        assert_eq!(attach.skills[0].name, "review");
        assert!(attach.skills[0].path.join("SKILL.md").is_file());
        let err = push_skill(&mut attach, &skill).unwrap_err();
        assert!(err.contains("同名 skill"));
        let _ = fs::remove_dir_all(&root);
    }
}
