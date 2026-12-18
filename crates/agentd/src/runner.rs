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
    }
}

fn read_pipe(pipe: Option<impl Read>) -> String {
    let mut text = String::new();
    if let Some(mut pipe) = pipe {
        let _ = pipe.read_to_string(&mut text);
    }
    text
}
