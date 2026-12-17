use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::api::{ChatEventReport, ClaimedTask};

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

pub fn execute_chat(
    task: &ClaimedTask,
    cli: Option<&Path>,
    work_root: &Path,
    mut report: impl FnMut(&[ChatEventReport]),
) -> (bool, String) {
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
        .arg("stream-json")
        .arg("--permission-mode")
        .arg("acceptEdits");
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
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (tx, rx) = mpsc::channel::<String>();
    thread::spawn(move || {
        if let Some(out) = stdout {
            for line in BufReader::new(out).lines() {
                match line {
                    Ok(line) => {
                        if tx.send(line).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        }
    });
    let stderr_handle = thread::spawn(move || read_pipe(stderr));
    let started = Instant::now();
    let mut seq = 0_i64;
    let mut pending: Vec<ChatEventReport> = Vec::new();
    let mut last_flush = Instant::now();
    let mut result_text: Option<String> = None;
    let mut result_error = false;
    let mut status = None;
    let mut last_tool: Option<String> = None;
    loop {
        if started.elapsed() > RUN_TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            let _ = stderr_handle.join();
            return (false, "执行超时".into());
        }
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(line) => {
                let update = parse_stream_line(&line);
                if update.is_error {
                    result_error = true;
                }
                if let Some(text) = update.result {
                    result_text = Some(text);
                }
                for event in update.events {
                    seq += 1;
                    let mut tool = event.tool;
                    if event.kind == "tool_use" {
                        last_tool.clone_from(&tool);
                    } else if event.kind == "tool_result" && tool.is_none() {
                        tool.clone_from(&last_tool);
                    }
                    pending.push(ChatEventReport {
                        seq,
                        kind: event.kind,
                        tool,
                        content: event.content,
                        input_json: event.input_json,
                    });
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                flush_pending(&mut pending, &mut last_flush, &mut report, true);
                if status.is_none() {
                    status = child.wait().ok();
                }
                break;
            }
        }
        flush_pending(&mut pending, &mut last_flush, &mut report, false);
        if status.is_none() {
            match child.try_wait() {
                Ok(Some(next)) => status = Some(next),
                Ok(None) => {}
                Err(err) => {
                    let _ = stderr_handle.join();
                    return (false, err.to_string());
                }
            }
        }
    }
    let stderr = stderr_handle.join().unwrap_or_default();
    let code_ok = status.as_ref().is_some_and(|item| item.success()) && !result_error;
    if code_ok {
        let summary = result_text
            .map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty())
            .unwrap_or_default();
        return (true, summary);
    }
    let message = result_text
        .filter(|text| !text.trim().is_empty())
        .or_else(|| {
            let trimmed = stderr.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        })
        .unwrap_or_else(|| format!("退出码 {}", status.and_then(|item| item.code()).unwrap_or(-1)));
    (false, message)
}

fn flush_pending(
    pending: &mut Vec<ChatEventReport>,
    last_flush: &mut Instant,
    report: &mut impl FnMut(&[ChatEventReport]),
    force: bool,
) {
    if pending.is_empty() {
        return;
    }
    if !force && pending.len() < 4 && last_flush.elapsed() < Duration::from_millis(100) {
        return;
    }
    report(pending);
    pending.clear();
    *last_flush = Instant::now();
}

struct ParsedLine {
    events: Vec<ParsedEvent>,
    result: Option<String>,
    is_error: bool,
}

struct ParsedEvent {
    kind: String,
    tool: Option<String>,
    content: String,
    input_json: Option<String>,
}

fn parse_stream_line(line: &str) -> ParsedLine {
    let mut parsed = ParsedLine {
        events: Vec::new(),
        result: None,
        is_error: false,
    };
    let Ok(value) = serde_json::from_str::<Value>(line.trim()) else {
        return parsed;
    };
    match value.get("type").and_then(Value::as_str) {
        Some("assistant") => {
            if let Some(blocks) = value.pointer("/message/content").and_then(Value::as_array) {
                for block in blocks {
                    if let Some(event) = event_from_block(block) {
                        parsed.events.push(event);
                    }
                }
            }
        }
        Some("user") => {
            if let Some(blocks) = value.pointer("/message/content").and_then(Value::as_array) {
                for block in blocks {
                    if block.get("type").and_then(Value::as_str) == Some("tool_result") {
                        parsed.events.push(ParsedEvent {
                            kind: "tool_result".into(),
                            tool: None,
                            content: clip(&json_text(block.get("content")), 500),
                            input_json: None,
                        });
                    }
                }
            }
        }
        Some("result") => {
            let text = value
                .get("result")
                .and_then(Value::as_str)
                .or_else(|| value.get("error").and_then(Value::as_str))
                .unwrap_or("")
                .trim()
                .to_string();
            parsed.result = Some(text);
            let subtype = value.get("subtype").and_then(Value::as_str).unwrap_or("");
            parsed.is_error = value.get("is_error").and_then(Value::as_bool).unwrap_or(false)
                || subtype.contains("error");
        }
        _ => {}
    }
    parsed
}

fn event_from_block(block: &Value) -> Option<ParsedEvent> {
    match block.get("type").and_then(Value::as_str)? {
        "thinking" => {
            let content = json_text(block.get("thinking").or_else(|| block.get("text")));
            if content.trim().is_empty() {
                return None;
            }
            Some(ParsedEvent {
                kind: "thinking".into(),
                tool: None,
                content: clip(&content, 8000),
                input_json: None,
            })
        }
        "text" => {
            let content = json_text(block.get("text"));
            if content.trim().is_empty() {
                return None;
            }
            Some(ParsedEvent {
                kind: "text".into(),
                tool: None,
                content: clip(&content, 8000),
                input_json: None,
            })
        }
        "tool_use" => {
            let tool = block.get("name").and_then(Value::as_str).unwrap_or("工具");
            let input = block.get("input");
            Some(ParsedEvent {
                kind: "tool_use".into(),
                tool: Some(clip(tool, 80)),
                content: clip(&tool_summary(input), 160),
                input_json: input
                    .map(|value| clip(&value.to_string(), 4000))
                    .filter(|value| value != "null" && !value.is_empty()),
            })
        }
        _ => None,
    }
}

fn tool_summary(input: Option<&Value>) -> String {
    let Some(input) = input else {
        return String::new();
    };
    for key in ["command", "cmd", "prompt", "path", "file_path", "query", "pattern"] {
        if let Some(text) = input.get(key).and_then(Value::as_str) {
            let line = text.lines().find(|line| !line.trim().is_empty()).unwrap_or("");
            if !line.is_empty() {
                return line.to_string();
            }
        }
    }
    if let Some(object) = input.as_object() {
        for value in object.values() {
            if let Some(text) = value.as_str() {
                if !text.trim().is_empty() {
                    return text.lines().next().unwrap_or("").to_string();
                }
            }
        }
    }
    String::new()
}

fn json_text(value: Option<&Value>) -> String {
    let Some(value) = value else {
        return String::new();
    };
    if let Some(text) = value.as_str() {
        return text.to_string();
    }
    if let Some(items) = value.as_array() {
        let mut parts = Vec::new();
        for item in items {
            if let Some(text) = item.as_str() {
                parts.push(text.to_string());
            } else if let Some(text) = item.get("text").and_then(Value::as_str) {
                parts.push(text.to_string());
            }
        }
        return parts.join("\n");
    }
    value.to_string()
}

fn clip(value: &str, max: usize) -> String {
    value.chars().take(max).collect()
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

    #[test]
    fn stream_line_keeps_thinking_tools_and_the_final_answer() {
        let assistant = r#"{"type":"assistant","message":{"content":[
            {"type":"thinking","thinking":"先看目录"},
            {"type":"text","text":"我去看一下"},
            {"type":"tool_use","name":"Bash","input":{"command":"pwd"}}
        ]}}"#;
        let parsed = super::parse_stream_line(assistant);
        assert_eq!(parsed.events.len(), 3);
        assert_eq!(parsed.events[0].kind, "thinking");
        assert_eq!(parsed.events[2].tool.as_deref(), Some("Bash"));
        assert_eq!(parsed.events[2].content, "pwd");
        let tool_result = r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"/root"}]}}"#;
        let parsed = super::parse_stream_line(tool_result);
        assert_eq!(parsed.events[0].kind, "tool_result");
        assert_eq!(parsed.events[0].content, "/root");
        let result = r#"{"type":"result","subtype":"success","result":"在家目录"}"#;
        let parsed = super::parse_stream_line(result);
        assert_eq!(parsed.result.as_deref(), Some("在家目录"));
        assert!(!parsed.is_error);
        assert!(super::parse_stream_line("not json").events.is_empty());
    }
}

fn read_pipe(pipe: Option<impl Read>) -> String {
    let mut text = String::new();
    if let Some(mut pipe) = pipe {
        let _ = pipe.read_to_string(&mut text);
    }
    text
}
