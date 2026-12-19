use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

fn default_max_acp() -> usize {
    8
}

/// 开发机上新开的工作空间和沙盒都放在这个根路径下。项目工作路径、SQLite 和部署目录不在这里。
pub const AGENT_DRIVE_ROOT: &str = "/agentdrive/Anydev/bollu/workspace";

pub fn default_work_root() -> PathBuf {
    PathBuf::from(AGENT_DRIVE_ROOT).join(".goosefs-agent").join("work")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub server: String,
    pub token: String,
    #[serde(rename = "daemonId")]
    pub daemon_id: String,
    #[serde(default = "default_max_acp", rename = "maxAcp")]
    pub max_acp: usize,
    #[serde(default, rename = "workRoot")]
    pub work_root: Option<String>,
}

impl Config {
    pub fn acp_limit(&self) -> usize {
        self.max_acp.max(1)
    }
}

pub fn home_dir() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").ok_or("找不到 HOME")?;
    Ok(PathBuf::from(home).join(".goosefs-agent"))
}

pub fn config_path() -> Result<PathBuf, String> {
    Ok(home_dir()?.join("config.json"))
}

pub fn pid_path() -> Result<PathBuf, String> {
    Ok(home_dir()?.join("daemon.pid"))
}

pub fn log_path() -> Result<PathBuf, String> {
    Ok(home_dir()?.join("daemon.log"))
}

pub fn status_path() -> Result<PathBuf, String> {
    Ok(home_dir()?.join("status.json"))
}

pub fn work_root() -> Result<PathBuf, String> {
    if let Ok(config) = load() {
        if let Some(root) = config
            .work_root
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            return Ok(PathBuf::from(root));
        }
    }
    Ok(default_work_root())
}

pub fn ensure_work_root() -> Result<PathBuf, String> {
    let dir = work_root()?;
    fs::create_dir_all(&dir).map_err(|err| format!("创建 {} 失败: {err}", dir.display()))?;
    Ok(dir)
}

pub fn ensure_dir() -> Result<PathBuf, String> {
    let dir = home_dir()?;
    fs::create_dir_all(&dir).map_err(|err| format!("创建 {} 失败: {err}", dir.display()))?;
    Ok(dir)
}

pub fn load() -> Result<Config, String> {
    let path = config_path()?;
    let text = fs::read_to_string(&path)
        .map_err(|_| format!("还没有登录。先执行 goosefs-agent login --server <地址>"))?;
    serde_json::from_str(&text).map_err(|err| format!("配置无法读取: {err}"))
}

pub fn save(config: &Config) -> Result<(), String> {
    ensure_dir()?;
    let path = config_path()?;
    let text = serde_json::to_string_pretty(config).map_err(|err| err.to_string())?;
    write_private(&path, text.as_bytes())
}

fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .map_err(|err| format!("写入 {} 失败: {err}", path.display()))?;
    file.write_all(bytes).map_err(|err| err.to_string())?;
    Ok(())
}

pub fn daemon_id_or_new(existing: Option<String>) -> Result<String, String> {
    if let Some(id) = existing {
        let id = id.trim().to_string();
        if !id.is_empty() {
            return Ok(id);
        }
    }
    let mut bytes = [0u8; 16];
    let mut file = std::fs::File::open("/dev/urandom").map_err(|err| format!("生成机器标识失败: {err}"))?;
    file.read_exact(&mut bytes).map_err(|err| format!("生成机器标识失败: {err}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub fn trim_server(raw: &str) -> Result<String, String> {
    let server = raw.trim().trim_end_matches('/').to_string();
    if !server.starts_with("http://") && !server.starts_with("https://") {
        return Err("服务器地址要以 http:// 或 https:// 开头".into());
    }
    Ok(server)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_workspaces_default_under_the_agent_drive() {
        let root = default_work_root();
        assert!(root.starts_with(AGENT_DRIVE_ROOT));
        assert_eq!(
            root,
            PathBuf::from("/agentdrive/Anydev/bollu/workspace/.goosefs-agent/work")
        );
    }
}

pub fn device_name() -> String {
    fs::read_to_string("/proc/sys/kernel/hostname")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "本机".into())
}
