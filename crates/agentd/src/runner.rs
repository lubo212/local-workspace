use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::api::ClaimedTask;

const RUN_TIMEOUT: Duration = Duration::from_secs(30 * 60);

pub fn execute(task: &ClaimedTask, cli: Option<&Path>, work_root: &Path) -> (bool, String) {
    if task.provider != "codebuddy" {
        return (false, "这个运行时还不能执行".into());
    }
    let Some(cli) = cli else {
        return (false, "本机找不到 codebuddy".into());
    };
    let dir = work_root.join(work_dir_name(&task.kind, &task.task_id));
    if let Err(err) = fs::create_dir_all(&dir) {
        return (false, format!("准备工作目录失败: {err}"));
    }
    let prompt = if task.prompt.trim().is_empty() {
        format!("{}\n\n{}", task.title.trim(), task.description_md.trim())
    } else {
        task.prompt.clone()
    };
    if let Err(err) = fs::write(dir.join("prompt.md"), &prompt) {
        return (false, format!("写提示词失败: {err}"));
    }
    let instructions_path = write_instructions(&dir, &task.instructions);
    let mut command = Command::new(cli);
    command
        .current_dir(&dir)
        .arg("--output-format")
        .arg("text")
        .arg("--permission-mode")
        .arg("acceptEdits");
    // 本机 codebuddy 的 -p 是布尔开关，提示词是位置参数。
    // 没有 --append-system-prompt-file，追加说明用 --append-system-prompt。
    if instructions_path.is_some() {
        command.arg("--append-system-prompt").arg(task.instructions.trim());
    }
    for arg in session_args(task.resume, &task.session_id) {
        command.arg(arg);
    }
    command.arg("-p").arg(&prompt);
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) => return (false, format!("启动 codebuddy 失败: {err}")),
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

fn work_dir_name(kind: &str, task_id: &str) -> String {
    if kind == "chat" {
        format!("chat-{task_id}")
    } else {
        task_id.to_string()
    }
}

fn session_args(resume: bool, session_id: &str) -> Vec<String> {
    let session_id = session_id.trim();
    if session_id.is_empty() {
        return Vec::new();
    }
    if resume {
        vec![
            "--resume".into(),
            session_id.into(),
            "--resume-create-missing".into(),
        ]
    } else {
        vec!["--session-id".into(), session_id.into()]
    }
}

fn write_instructions(dir: &Path, instructions: &str) -> Option<PathBuf> {
    if instructions.trim().is_empty() {
        return None;
    }
    let path = dir.join("instructions.md");
    fs::write(&path, instructions).ok()?;
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::session_args;

    #[test]
    fn first_run_pins_session_and_later_run_resumes_it() {
        assert_eq!(
            session_args(false, "abc"),
            vec!["--session-id".to_string(), "abc".to_string()]
        );
        assert_eq!(
            session_args(true, "abc"),
            vec![
                "--resume".to_string(),
                "abc".to_string(),
                "--resume-create-missing".to_string()
            ]
        );
        assert!(session_args(true, "  ").is_empty());
    }

    #[test]
    fn chat_keeps_one_directory() {
        assert_eq!(super::work_dir_name("chat", "qa-chat-session"), "chat-qa-chat-session");
        assert_eq!(super::work_dir_name("board", "task-1"), "task-1");
        assert_eq!(super::work_dir_name("", "task-1"), "task-1");
    }
}

fn read_pipe(pipe: Option<impl Read>) -> String {
    let mut text = String::new();
    if let Some(mut pipe) = pipe {
        let _ = pipe.read_to_string(&mut text);
    }
    text
}
