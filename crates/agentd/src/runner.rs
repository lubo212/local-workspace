use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::api::ClaimedTask;

const RUN_TIMEOUT: Duration = Duration::from_secs(30 * 60);

pub fn execute_in(
    task: &ClaimedTask,
    cli: Option<&Path>,
    dir: &Path,
    staged: &crate::mounts::Staged,
) -> (bool, String) {
    if !crate::mounts::supported(&task.provider) {
        return (false, "这个运行时还不能执行".into());
    }
    let Some(cli) = cli else {
        return (false, format!("本机找不到 {}", task.provider));
    };
    let prompt = if task.prompt.trim().is_empty() {
        format!("{}\n\n{}", task.title.trim(), task.description_md.trim())
    } else {
        task.prompt.clone()
    };
    if let Err(err) = fs::write(dir.join("prompt.md"), &prompt) {
        return (false, format!("写提示词失败: {err}"));
    }
    let args = match crate::mounts::launch_args(
        &task.provider,
        task.resume,
        &task.session_id,
        &prompt,
        &task.agent_description,
        dir,
        staged,
    ) {
        Ok(args) => args,
        Err(err) => return (false, err),
    };
    let mut command = Command::new(cli);
    command.current_dir(dir);
    for arg in &args {
        command.arg(arg);
    }
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) => return (false, format!("启动 {} 失败: {err}", task.provider)),
    };
    let started = Instant::now();
    loop {
        if started.elapsed() > RUN_TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            return (false, "执行超时".into());
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                let stdout = read_pipe(child.stdout.take());
                let stderr = read_pipe(child.stderr.take());
                if status.success() {
                    let summary = if stdout.trim().is_empty() {
                        "已完成".into()
                    } else {
                        stdout
                    };
                    return (true, summary);
                }
                let message = if stderr.trim().is_empty() {
                    format!("退出码 {}", status.code().unwrap_or(-1))
                } else {
                    stderr
                };
                return (false, message);
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(200)),
            Err(err) => return (false, err.to_string()),
        }
    }
}

pub(crate) fn work_dir_name(kind: &str, task_id: &str) -> String {
    if kind == "chat" {
        format!("chat-{task_id}")
    } else if kind == "draft" {
        format!("draft-{task_id}")
    } else {
        task_id.to_string()
    }
}

pub(crate) fn squad_session_dir(squad_id: &str, agent_id: &str) -> String {
    format!("squad-{squad_id}-{agent_id}")
}

pub(crate) fn squad_share_dir(squad_id: &str) -> String {
    format!("squad-share-{squad_id}")
}

pub(crate) fn sync_share(dir: &Path, files: &[crate::api::ShareFile]) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|err| format!("创建共享区失败: {err}"))?;
    for file in files {
        let path = safe_share_path(dir, &file.path)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|err| format!("创建共享区失败: {err}"))?;
        }
        let current = fs::read_to_string(&path).unwrap_or_default();
        if current != file.body {
            write_readonly(&path, &file.body)?;
        } else {
            set_readonly(&path)?;
        }
    }
    Ok(())
}

pub(crate) fn collect_new_share(
    dir: &Path,
    known: &[crate::api::ShareFile],
) -> Result<Vec<crate::api::ShareFile>, String> {
    let mut known_paths = std::collections::HashSet::new();
    for file in known {
        known_paths.insert(file.path.replace('\\', "/"));
    }
    let mut out = Vec::new();
    collect_share_walk(dir, dir, &known_paths, &mut out)?;
    out.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(out)
}

fn collect_share_walk(
    root: &Path,
    dir: &Path,
    known: &std::collections::HashSet<String>,
    out: &mut Vec<crate::api::ShareFile>,
) -> Result<(), String> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return Ok(()),
    };
    for entry in entries {
        let entry = entry.map_err(|err| format!("读取共享区失败: {err}"))?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            collect_share_walk(root, &path, known, out)?;
            continue;
        }
        let relative = path
            .strip_prefix(root)
            .map_err(|err| format!("共享文件路径无效: {err}"))?
            .to_string_lossy()
            .replace('\\', "/");
        if known.contains(&relative) || relative == "说明.md" || relative == "记录" || relative.starts_with("记录/") {
            continue;
        }
        let body = fs::read_to_string(&path).map_err(|err| format!("读取共享文件失败: {err}"))?;
        out.push(crate::api::ShareFile { path: relative, body });
    }
    Ok(())
}

fn safe_share_path(root: &Path, relative: &str) -> Result<std::path::PathBuf, String> {
    let relative = relative.trim().replace('\\', "/");
    if relative.is_empty() || relative.starts_with('/') || relative.contains("..") {
        return Err("共享文件路径无效".into());
    }
    Ok(root.join(relative))
}

fn write_readonly(path: &Path, body: &str) -> Result<(), String> {
    if path.exists() {
        set_writable(path)?;
    }
    fs::write(path, body).map_err(|err| format!("写入共享文件失败: {err}"))?;
    set_readonly(path)
}

fn set_readonly(path: &Path) -> Result<(), String> {
    let mut permissions = fs::metadata(path)
        .map_err(|err| format!("读取共享文件失败: {err}"))?
        .permissions();
    permissions.set_readonly(true);
    fs::set_permissions(path, permissions).map_err(|err| format!("锁定共享文件失败: {err}"))
}

fn set_writable(path: &Path) -> Result<(), String> {
    let mut permissions = fs::metadata(path)
        .map_err(|err| format!("读取共享文件失败: {err}"))?
        .permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    fs::set_permissions(path, permissions).map_err(|err| format!("解锁共享文件失败: {err}"))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::mounts::{self, Staged};

    fn staged() -> Staged {
        mounts::stage(Path::new("/tmp"), Path::new("/tmp/unused"), "codebuddy", "run-1", &[], &[]).unwrap()
    }

    #[test]
    fn first_run_pins_session_and_later_run_resumes_it() {
        let staged = staged();
        let dir = Path::new("/tmp");
        let first = mounts::launch_args("codebuddy", false, "abc", "去做", "", dir, &staged).unwrap();
        assert!(first.windows(2).any(|pair| pair == ["--session-id", "abc"]));
        let again = mounts::launch_args("codebuddy", true, "abc", "去做", "", dir, &staged).unwrap();
        assert!(again.windows(2).any(|pair| pair == ["--resume", "abc"]));
        assert!(again.iter().any(|arg| arg == "--resume-create-missing"));
        let blank = mounts::launch_args("codebuddy", true, "  ", "去做", "", dir, &staged).unwrap();
        assert!(!blank.iter().any(|arg| arg == "--resume" || arg == "--session-id"));
    }

    #[test]
    fn chat_keeps_one_directory() {
        assert_eq!(super::work_dir_name("chat", "qa-chat-session"), "chat-qa-chat-session");
        assert_eq!(super::work_dir_name("board", "task-1"), "task-1");
        assert_eq!(super::work_dir_name("", "task-1"), "task-1");
        assert_eq!(super::squad_session_dir("s1", "a1"), "squad-s1-a1");
        assert_eq!(super::squad_share_dir("s1"), "squad-share-s1");
    }

    #[test]
    fn share_dir_restores_old_files_and_collects_only_new_ones() {
        let dir = std::env::temp_dir().join(format!("goosefs-share-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let known = vec![crate::api::ShareFile {
            path: "说明.md".into(),
            body: "原文".into(),
        }];
        super::sync_share(&dir, &known).unwrap();
        std::fs::write(dir.join("说明.md"), "被改了").ok();
        super::sync_share(&dir, &known).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("说明.md")).unwrap(), "原文");
        std::fs::write(dir.join("笔记.md"), "新内容").unwrap();
        let added = super::collect_new_share(&dir, &known).unwrap();
        assert_eq!(added.len(), 1);
        assert_eq!(added[0].path, "笔记.md");
        assert_eq!(added[0].body, "新内容");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

fn read_pipe(pipe: Option<impl Read>) -> String {
    let mut text = String::new();
    if let Some(mut pipe) = pipe {
        let _ = pipe.read_to_string(&mut text);
    }
    text
}
