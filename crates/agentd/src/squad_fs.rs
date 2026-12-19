use std::fs;
use std::path::{Path, PathBuf};

pub const CODE_ROOT: &str = "/agentdrive/Anydev/bollu/code";
pub const SHARE_ROOT: &str = "/agentdrive/Anydev/bollu/share";

pub fn squad_root(work_root: &Path, squad_id: &str) -> PathBuf {
    work_root.join("squads").join(squad_id)
}

pub fn agent_dir(work_root: &Path, squad_id: &str, agent_id: &str) -> PathBuf {
    squad_root(work_root, squad_id).join("agents").join(agent_id)
}

pub fn prepare_squad_dirs(work_root: &Path, squad_id: &str, agent_id: &str) -> Result<PathBuf, String> {
    let root = squad_root(work_root, squad_id);
    fs::create_dir_all(root.join("agents")).map_err(|err| format!("创建本队目录失败: {err}"))?;
    fs::create_dir_all(SHARE_ROOT).map_err(|err| format!("创建共享目录失败: {err}"))?;
    let cwd = agent_dir(work_root, squad_id, agent_id);
    fs::create_dir_all(&cwd).map_err(|err| format!("创建工作目录失败: {err}"))?;
    migrate_legacy(work_root, squad_id, agent_id)?;
    Ok(cwd)
}

fn migrate_legacy(work_root: &Path, squad_id: &str, agent_id: &str) -> Result<(), String> {
    let old_agent = work_root.join(format!("squad-{squad_id}-{agent_id}"));
    let new_agent = agent_dir(work_root, squad_id, agent_id);
    if old_agent.is_dir() && dir_is_empty(&new_agent)? {
        copy_dir(&old_agent, &new_agent)?;
    }
    Ok(())
}

pub fn boundary_prompt(work_root: &Path, squad_id: &str, agent_id: &str) -> Result<String, String> {
    let root = canonical_or(&squad_root(work_root, squad_id))?;
    let cwd = canonical_or(&agent_dir(work_root, squad_id, agent_id))?;
    let mut text = String::new();
    text.push_str(&format!("代码区：{CODE_ROOT}\n"));
    text.push_str("这里只允许执行 git 命令，不要直接读写源文件。\n");
    text.push_str(&format!("共享区：{SHARE_ROOT}\n"));
    text.push_str("这里可以公共读写。\n");
    text.push_str(&format!("本队区：{}\n", root.display()));
    text.push_str("这里本队私有读写。\n");
    text.push_str(&format!("你的工作目录：{}\n", cwd.display()));
    text.push_str("其它路径不允许读写。\n");
    text.push_str("本轮指定的 Skill 和 MCP 可以使用。");
    Ok(text)
}

fn canonical_or(path: &Path) -> Result<PathBuf, String> {
    if path.exists() {
        path.canonicalize()
            .map_err(|err| format!("解析路径失败: {err}"))
    } else {
        Ok(path.to_path_buf())
    }
}

fn dir_is_empty(path: &Path) -> Result<bool, String> {
    if !path.exists() {
        return Ok(true);
    }
    let mut entries = fs::read_dir(path).map_err(|err| format!("读取目录失败: {err}"))?;
    Ok(entries.next().is_none())
}

fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    fs::create_dir_all(to).map_err(|err| format!("迁移目录失败: {err}"))?;
    for entry in fs::read_dir(from).map_err(|err| format!("迁移目录失败: {err}"))? {
        let entry = entry.map_err(|err| format!("迁移目录失败: {err}"))?;
        let dest = to.join(entry.file_name());
        let src = entry.path();
        if src.is_dir() {
            copy_dir(&src, &dest)?;
        } else {
            fs::copy(&src, &dest).map_err(|err| format!("迁移文件失败: {err}"))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrate_legacy_dirs_and_boundary_prompt() {
        let root = std::env::temp_dir().join(format!("goosefs-squad-fs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("squad-s1-a1")).unwrap();
        fs::write(root.join("squad-s1-a1").join("note.txt"), "session\n").unwrap();
        let cwd = prepare_squad_dirs(&root, "s1", "a1").unwrap();
        assert_eq!(cwd, agent_dir(&root, "s1", "a1"));
        assert_eq!(fs::read_to_string(cwd.join("note.txt")).unwrap(), "session\n");
        let prompt = boundary_prompt(&root, "s1", "a1").unwrap();
        assert!(prompt.starts_with("代码区：/agentdrive/Anydev/bollu/code"));
        assert!(prompt.contains("只允许执行 git 命令"));
        assert!(prompt.contains("共享区：/agentdrive/Anydev/bollu/share"));
        assert!(prompt.contains("公共读写"));
        assert!(prompt.contains("本队区："));
        assert!(prompt.contains("私有读写"));
        assert!(prompt.contains("其它路径不允许读写"));
        assert!(!prompt.contains("已导入项目"));
        assert!(!prompt.contains("项目管理接口"));
        let _ = fs::remove_dir_all(&root);
    }
}
