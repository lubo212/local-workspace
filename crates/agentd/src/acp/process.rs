use std::io::BufReader;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;

use super::link::Opened;

/// codebuddy 的 ACP 模式。不使用 -p，也不跳过授权。
pub fn codebuddy_args() -> &'static [&'static str] {
    &["--acp", "--permission-mode", "acceptEdits"]
}

/// grok 的 ACP 模式是子命令，不是 `grok --acp`。
pub fn grok_args() -> &'static [&'static str] {
    &["agent", "stdio"]
}

pub fn launch_grok(cwd: &Path) -> Result<Opened, String> {
    let path = crate::probe::which("grok").ok_or("本机找不到 grok")?;
    let mut child = Command::new(path)
        .current_dir(cwd)
        .args(grok_args())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("启动 grok 失败: {err}"))?;
    let stdout = child.stdout.take().ok_or("grok 没有标准输出")?;
    let stdin = child.stdin.take().ok_or("grok 没有标准输入")?;
    if let Some(stderr) = child.stderr.take() {
        thread::spawn(move || {
            let mut stderr = stderr;
            let mut sink = std::io::sink();
            let _ = std::io::copy(&mut stderr, &mut sink);
        });
    }
    let child = Arc::new(Mutex::new(Some(child)));
    let stop_child = Arc::clone(&child);
    let stop: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        if let Ok(mut slot) = stop_child.lock() {
            if let Some(mut process) = slot.take() {
                let _ = process.kill();
                let _ = process.wait();
            }
        }
    });
    Ok(Opened {
        reader: BufReader::new(Box::new(stdout)),
        writer: Box::new(stdin),
        stop,
    })
}

pub fn launch_codebuddy(cwd: &Path) -> Result<Opened, String> {
    let path = crate::probe::which("codebuddy").ok_or("本机找不到 codebuddy")?;
    let mut child = Command::new(path)
        .current_dir(cwd)
        .args(codebuddy_args())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("启动 codebuddy 失败: {err}"))?;
    let stdout = child.stdout.take().ok_or("codebuddy 没有标准输出")?;
    let stdin = child.stdin.take().ok_or("codebuddy 没有标准输入")?;
    if let Some(stderr) = child.stderr.take() {
        thread::spawn(move || {
            let mut stderr = stderr;
            let mut sink = std::io::sink();
            let _ = std::io::copy(&mut stderr, &mut sink);
        });
    }
    let child = Arc::new(Mutex::new(Some(child)));
    let stop_child = Arc::clone(&child);
    let stop: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        if let Ok(mut slot) = stop_child.lock() {
            if let Some(mut process) = slot.take() {
                let _ = process.kill();
                let _ = process.wait();
            }
        }
    });
    Ok(Opened {
        reader: BufReader::new(Box::new(stdout)),
        writer: Box::new(stdin),
        stop,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acp_launch_does_not_print_or_skip_permissions() {
        let args = codebuddy_args();
        assert!(args.contains(&"--acp"));
        assert!(args.contains(&"acceptEdits"));
        assert!(!args.iter().any(|arg| {
            matches!(
                *arg,
                "-p" | "--print" | "-y" | "--dangerously-skip-permissions" | "--output-format"
            )
        }));
    }

    #[test]
    fn grok_acp_is_agent_stdio() {
        assert_eq!(grok_args(), &["agent", "stdio"][..]);
    }
}
