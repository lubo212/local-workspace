use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::api::{ClaimedTask, Client};

/// 这一轮写进工作目录的挂载。回合副本在丢弃时删掉。
pub struct Staged {
    pub skill_dirs: Vec<PathBuf>,
    pub mcp_config: Option<PathBuf>,
    pub config_args: Vec<String>,
    pub mcp_names: Vec<String>,
    cleanup: Vec<PathBuf>,
}

impl Drop for Staged {
    fn drop(&mut self) {
        for path in &self.cleanup {
            let _ = fs::remove_dir_all(path);
        }
    }
}

pub struct SkillBundle {
    pub name: String,
    pub files: Vec<(String, String)>,
}

pub struct McpBundle {
    pub name: String,
    pub config: Value,
}

pub fn supported(provider: &str) -> bool {
    matches!(provider, "codebuddy" | "grok" | "cursor-agent" | "tcodex")
}

pub fn materialize(client: &Client, task: &ClaimedTask, dir: &Path) -> Result<Staged, String> {
    if task.skills.is_empty() && task.mcp_servers.is_empty() {
        return Ok(empty());
    }
    if !supported(&task.provider) {
        return Err("这个运行时还不能执行".into());
    }
    let mut skills = Vec::new();
    for item in &task.skills {
        let files = client.skill_files(&task.run_id, &item.id)?;
        skills.push(SkillBundle {
            name: item.name.clone(),
            files,
        });
    }
    let mut servers = Vec::new();
    for item in &task.mcp_servers {
        let config = client.mcp_config(&task.run_id, &item.id)?;
        servers.push(McpBundle {
            name: item.name.clone(),
            config,
        });
    }
    stage(dir, &tcodex_skills_root(), &task.provider, &task.run_id, &skills, &servers)
}

pub fn stage(
    dir: &Path,
    tcodex_skills: &Path,
    provider: &str,
    run_id: &str,
    skills: &[SkillBundle],
    servers: &[McpBundle],
) -> Result<Staged, String> {
    if !supported(provider) {
        return Err("这个运行时还不能执行".into());
    }
    let run_id = safe_segment(run_id, "回合编号无效")?;
    let mut staged = empty();
    let skill_root = match provider {
        "codebuddy" => dir.join(".codebuddy").join("skills"),
        "grok" | "cursor-agent" => dir.join(".grok").join("skills"),
        "tcodex" => dir.join(".agents").join("skills"),
        _ => return Err("这个运行时还不能执行".into()),
    };
    for skill in skills {
        let written = write_skill(&skill_root, skill)?;
        staged.skill_dirs.push(written);
        if provider == "tcodex" {
            let copy_root = tcodex_skills.join(format!("goosefs-{run_id}"));
            write_skill(&copy_root, skill)?;
            if !staged.cleanup.iter().any(|path| path == &copy_root) {
                staged.cleanup.push(copy_root);
            }
        }
    }
    if servers.is_empty() {
        return Ok(staged);
    }
    match provider {
        "codebuddy" => {
            let mut map = serde_json::Map::new();
            for server in servers {
                map.insert(server.name.clone(), server.config.clone());
                staged.mcp_names.push(server.name.clone());
            }
            let path = dir.join("goosefs-mcp.json");
            let text = serde_json::to_string_pretty(&json!({ "mcpServers": map }))
                .map_err(|_| "MCP 配置无法写入".to_string())?;
            fs::write(&path, text).map_err(|err| format!("写 MCP 配置失败: {err}"))?;
            staged.mcp_config = Some(path);
        }
        "grok" | "cursor-agent" => {
            let path = dir.join(".grok").join("config.toml");
            fs::create_dir_all(path.parent().unwrap())
                .map_err(|err| format!("准备 MCP 目录失败: {err}"))?;
            fs::write(&path, grok_toml(servers)?).map_err(|err| format!("写 MCP 配置失败: {err}"))?;
            staged.mcp_names = servers.iter().map(|server| server.name.clone()).collect();
        }
        "tcodex" => {
            staged.config_args = tcodex_config_args(servers)?;
            staged.mcp_names = servers.iter().map(|server| server.name.clone()).collect();
        }
        _ => return Err("这个运行时还不能执行".into()),
    }
    Ok(staged)
}

pub fn launch_args(
    provider: &str,
    resume: bool,
    session_id: &str,
    prompt: &str,
    instructions: &str,
    dir: &Path,
    staged: &Staged,
) -> Result<Vec<String>, String> {
    let session_id = session_id.trim();
    match provider {
        "codebuddy" => {
            let mut args = vec![
                "--output-format".into(),
                "text".into(),
                "--permission-mode".into(),
                "acceptEdits".into(),
            ];
            if !instructions.trim().is_empty() {
                args.push("--append-system-prompt".into());
                args.push(instructions.trim().to_string());
            }
            if !session_id.is_empty() {
                if resume {
                    args.extend([
                        "--resume".into(),
                        session_id.to_string(),
                        "--resume-create-missing".into(),
                    ]);
                } else {
                    args.extend(["--session-id".into(), session_id.to_string()]);
                }
            }
            if let Some(path) = &staged.mcp_config {
                args.push("--mcp-config".into());
                args.push(path.display().to_string());
            }
            args.push("-p".into());
            args.push(prompt.to_string());
            Ok(args)
        }
        "grok" | "cursor-agent" => {
            let mut args = vec![
                "--trust".into(),
                "--permission-mode".into(),
                "acceptEdits".into(),
            ];
            if !instructions.trim().is_empty() {
                args.push("--system-prompt".into());
                args.push(instructions.trim().to_string());
            }
            if resume && !session_id.is_empty() {
                args.push("--resume".into());
                args.push(session_id.to_string());
            }
            args.push("-p".into());
            args.push(prompt.to_string());
            Ok(args)
        }
        "tcodex" => {
            let mut args = vec!["exec".into()];
            if resume && !session_id.is_empty() {
                args.push("resume".into());
            }
            args.push("--skip-git-repo-check".into());
            args.push("--sandbox".into());
            args.push("workspace-write".into());
            args.push("-C".into());
            args.push(dir.display().to_string());
            args.extend(staged.config_args.iter().cloned());
            if resume && !session_id.is_empty() {
                args.push(session_id.to_string());
            }
            let prompt = if instructions.trim().is_empty() {
                prompt.to_string()
            } else if prompt.trim().is_empty() {
                instructions.trim().to_string()
            } else {
                format!("{}\n\n{}", instructions.trim(), prompt)
            };
            args.push("--".into());
            args.push(prompt);
            Ok(args)
        }
        _ => Err("这个运行时还不能执行".into()),
    }
}

fn empty() -> Staged {
    Staged {
        skill_dirs: Vec::new(),
        mcp_config: None,
        config_args: Vec::new(),
        mcp_names: Vec::new(),
        cleanup: Vec::new(),
    }
}

fn tcodex_skills_root() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".tcodex").join("skills")
}

fn write_skill(root: &Path, skill: &SkillBundle) -> Result<PathBuf, String> {
    let name = safe_segment(&skill.name, "Skill 名称无效")?;
    if skill.files.iter().all(|(path, _)| path != "SKILL.md") {
        return Err(format!("「{name}」还没有 SKILL.md"));
    }
    let dir = root.join(name);
    fs::create_dir_all(&dir).map_err(|err| format!("准备技能目录失败: {err}"))?;
    for (path, content) in &skill.files {
        let relative = safe_relative(path)?;
        let file = dir.join(relative);
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent).map_err(|err| format!("准备技能目录失败: {err}"))?;
        }
        fs::write(&file, content).map_err(|err| format!("写入技能失败: {err}"))?;
    }
    Ok(dir)
}

fn safe_segment<'a>(value: &'a str, message: &str) -> Result<&'a str, String> {
    let value = value.trim();
    if value.is_empty()
        || value == "."
        || value == ".."
        || value.len() > 80
        || value.chars().any(|ch| ch.is_control() || matches!(ch, '/' | '\\' | '\0'))
    {
        return Err(message.into());
    }
    Ok(value)
}

fn safe_relative(path: &str) -> Result<PathBuf, String> {
    if path.len() > 512 || path.chars().any(|ch| ch.is_control() || matches!(ch, '\\' | ':')) {
        return Err("技能文件路径无效".into());
    }
    let mut out = PathBuf::new();
    for part in path.split('/') {
        if matches!(part, "" | "." | "..") {
            return Err("技能文件路径无效".into());
        }
        out.push(part);
    }
    if out.as_os_str().is_empty() {
        return Err("技能文件路径无效".into());
    }
    Ok(out)
}

fn grok_toml(servers: &[McpBundle]) -> Result<String, String> {
    let mut text = String::new();
    for server in servers {
        let key = toml_string(&server.name);
        let (kind, command, args, env, url, headers) = mcp_parts(&server.config)?;
        text.push_str(&format!("[mcp_servers.{key}]\n"));
        text.push_str(&format!("type = {}\n", toml_string(kind)));
        if kind == "stdio" {
            text.push_str(&format!("command = {}\n", toml_string(command)));
            text.push_str("args = [");
            for (index, arg) in args.iter().enumerate() {
                if index > 0 {
                    text.push_str(", ");
                }
                text.push_str(&toml_string(arg));
            }
            text.push_str("]\n");
            if !env.is_empty() {
                text.push_str(&format!("\n[mcp_servers.{key}.env]\n"));
                for (name, value) in env {
                    text.push_str(&format!("{} = {}\n", toml_key(name), toml_string(value)));
                }
            }
        } else {
            text.push_str(&format!("url = {}\n", toml_string(url)));
            if !headers.is_empty() {
                text.push_str(&format!("\n[mcp_servers.{key}.headers]\n"));
                for (name, value) in headers {
                    text.push_str(&format!("{} = {}\n", toml_key(name), toml_string(value)));
                }
            }
        }
        text.push('\n');
    }
    Ok(text)
}

fn tcodex_config_args(servers: &[McpBundle]) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    for server in servers {
        let key = format!("mcp_servers.{}", toml_string(&server.name));
        let (kind, command, args_list, env, url, headers) = mcp_parts(&server.config)?;
        if kind == "stdio" {
            push_config(&mut args, &format!("{key}.command={}", toml_string(command)));
            let joined = args_list
                .iter()
                .map(|arg| toml_string(arg))
                .collect::<Vec<_>>()
                .join(", ");
            push_config(&mut args, &format!("{key}.args=[{joined}]"));
            for (name, value) in env {
                push_config(
                    &mut args,
                    &format!("{key}.env.{}={}", toml_key(name), toml_string(value)),
                );
            }
        } else {
            push_config(&mut args, &format!("{key}.url={}", toml_string(url)));
            for (name, value) in headers {
                push_config(
                    &mut args,
                    &format!("{key}.http_headers.{}={}", toml_key(name), toml_string(value)),
                );
            }
        }
    }
    Ok(args)
}

fn push_config(args: &mut Vec<String>, value: &str) {
    args.push("-c".into());
    args.push(value.to_string());
}

fn mcp_parts(
    config: &Value,
) -> Result<(&str, &str, Vec<&str>, Vec<(&str, &str)>, &str, Vec<(&str, &str)>), String> {
    let kind = config.get("type").and_then(Value::as_str).unwrap_or("");
    let command = config.get("command").and_then(Value::as_str).unwrap_or("");
    let url = config.get("url").and_then(Value::as_str).unwrap_or("");
    let args = config
        .get("args")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let env = object_pairs(config.get("env"));
    let headers = object_pairs(config.get("headers"));
    if kind == "stdio" && !command.is_empty() {
        return Ok(("stdio", command, args, env, "", Vec::new()));
    }
    if kind == "http" && !url.is_empty() {
        return Ok(("http", "", Vec::new(), Vec::new(), url, headers));
    }
    Err("MCP 配置无效".into())
}

fn object_pairs(value: Option<&Value>) -> Vec<(&str, &str)> {
    value
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .filter_map(|(key, item)| item.as_str().map(|text| (key.as_str(), text)))
                .collect()
        })
        .unwrap_or_default()
}

fn toml_key(name: &str) -> String {
    if !name.is_empty() && name.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-') {
        name.to_string()
    } else {
        toml_string(name)
    }
}

fn toml_string(value: &str) -> String {
    let mut out = String::from("\"");
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other if other.is_control() => out.push_str(&format!("\\u{:04X}", other as u32)),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skill() -> SkillBundle {
        SkillBundle {
            name: "记事".into(),
            files: vec![("SKILL.md".into(), "SECRET-SKILL-BODY".into())],
        }
    }

    fn server() -> McpBundle {
        McpBundle {
            name: "工作台 MCP".into(),
            config: json!({
                "type": "stdio",
                "command": "/bin/goosefs-agent",
                "args": ["api-mcp"],
                "env": { "GOOSEFS_API_BASE": "http://127.0.0.1:8787" }
            }),
        }
    }

    #[test]
    fn codebuddy_writes_skills_and_mcp_config_without_strict_flag() {
        let root = std::env::temp_dir().join(format!("goosefs-mount-cb-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("work");
        fs::create_dir_all(&dir).unwrap();
        let staged = stage(&dir, &root.join("unused"), "codebuddy", "run-1", &[skill()], &[server()]).unwrap();
        let body = fs::read_to_string(dir.join(".codebuddy/skills/记事/SKILL.md")).unwrap();
        assert_eq!(body, "SECRET-SKILL-BODY");
        let mcp = fs::read_to_string(staged.mcp_config.as_ref().unwrap()).unwrap();
        assert!(mcp.contains("/bin/goosefs-agent"));
        assert!(mcp.contains("工作台 MCP"));
        let args = launch_args("codebuddy", false, "sess", "去做", "", &dir, &staged).unwrap();
        assert!(args.windows(2).any(|pair| pair[0] == "--mcp-config"));
        assert!(!args.iter().any(|arg| arg == "--strict-mcp-config"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn grok_uses_project_config_and_trust_without_touching_home() {
        let root = std::env::temp_dir().join(format!("goosefs-mount-grok-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("work");
        let home = root.join("home");
        fs::create_dir_all(&dir).unwrap();
        let staged = stage(&dir, &home.join(".tcodex/skills"), "grok", "run-1", &[skill()], &[server()]).unwrap();
        let skill_body = fs::read_to_string(dir.join(".grok/skills/记事/SKILL.md")).unwrap();
        assert_eq!(skill_body, "SECRET-SKILL-BODY");
        let toml = fs::read_to_string(dir.join(".grok/config.toml")).unwrap();
        assert!(toml.contains("[mcp_servers.\"工作台 MCP\"]"));
        assert!(toml.contains("/bin/goosefs-agent"));
        assert!(!home.exists());
        let args = launch_args("cursor-agent", true, "sess", "去做", "说明", &dir, &staged).unwrap();
        assert!(args.iter().any(|arg| arg == "--trust"));
        assert!(args.windows(2).any(|pair| pair == ["--resume", "sess"]));
        assert!(args.windows(2).any(|pair| pair == ["--system-prompt", "说明"]));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn tcodex_passes_config_overrides_and_removes_the_turn_copy() {
        let root = std::env::temp_dir().join(format!("goosefs-mount-tc-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("work");
        let skills = root.join("skills");
        fs::create_dir_all(&dir).unwrap();
        let copy = skills.join("goosefs-run-1").join("记事").join("SKILL.md");
        let args = {
            let staged = stage(&dir, &skills, "tcodex", "run-1", &[skill()], &[server()]).unwrap();
            assert_eq!(fs::read_to_string(dir.join(".agents/skills/记事/SKILL.md")).unwrap(), "SECRET-SKILL-BODY");
            assert_eq!(fs::read_to_string(&copy).unwrap(), "SECRET-SKILL-BODY");
            assert!(!skills.join("config.toml").exists());
            let args = launch_args("tcodex", true, "sess", "去做", "", &dir, &staged).unwrap();
            assert!(args.iter().any(|arg| arg.contains("mcp_servers.\"工作台 MCP\".command=\"/bin/goosefs-agent\"")));
            assert!(args.windows(2).any(|pair| pair == ["exec", "resume"]));
            args
        };
        assert!(!copy.exists());
        assert!(args.iter().any(|arg| arg == "-c"));
        let _ = fs::remove_dir_all(&root);
    }
}
