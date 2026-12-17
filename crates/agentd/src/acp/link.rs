use std::io::{BufRead, BufReader, Write};
use std::sync::Arc;

use serde_json::{json, Value};

use super::attach::SessionAttach;
use super::protocol::{self, Incoming};

#[derive(Debug)]
pub struct CallError {
    pub message: String,
    pub broken: bool,
}

fn broken(message: impl Into<String>) -> CallError {
    CallError {
        message: message.into(),
        broken: true,
    }
}

fn rejected(message: impl Into<String>) -> CallError {
    CallError {
        message: message.into(),
        broken: false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionAnswer {
    AllowOnce,
    RejectOnce,
}

#[derive(Debug, Clone)]
pub struct PermissionOption {
    pub id: String,
    pub name: String,
    pub kind: String,
}

#[derive(Debug, Clone)]
pub struct PermissionRequest {
    pub tool: String,
    pub title: String,
    pub options: Vec<PermissionOption>,
}

#[derive(Debug, Clone)]
pub enum Update {
    Thought(String),
    Text(String),
    Tool { title: String, status: String },
    ToolResult { status: String, output: String },
}

pub trait Host {
    fn on_update(&mut self, update: Update);
    fn on_permission(&mut self, request: &PermissionRequest) -> PermissionAnswer;
}

pub struct Opened {
    pub reader: BufReader<Box<dyn std::io::Read + Send>>,
    pub writer: Box<dyn Write + Send>,
    pub stop: Arc<dyn Fn() + Send + Sync>,
}

pub struct Link {
    reader: BufReader<Box<dyn std::io::Read + Send>>,
    writer: Box<dyn Write + Send>,
    session_id: String,
    next_id: i64,
}

#[derive(Clone)]
pub struct PromptImage {
    pub mime: String,
    pub data: String,
}

pub fn prompt_content(text: &str, images: &[PromptImage]) -> Value {
    let mut blocks = Vec::new();
    if !text.is_empty() {
        blocks.push(json!({ "type": "text", "text": text }));
    }
    for image in images {
        blocks.push(json!({ "type": "image", "mimeType": image.mime, "data": image.data }));
    }
    Value::Array(blocks)
}

impl Link {
    pub fn handshake(
        opened: Opened,
        cwd: &str,
        existing_session: Option<&str>,
        attach: &SessionAttach,
        host: &mut dyn Host,
    ) -> Result<Self, CallError> {
        let mut link = Self {
            reader: opened.reader,
            writer: opened.writer,
            session_id: String::new(),
            next_id: 1,
        };
        let result = link.exchange(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {
                    "fs": { "readTextFile": false, "writeTextFile": false },
                    "terminal": false
                },
                "clientInfo": { "name": "goosefs-agent", "version": "0.1.0" }
            }),
            host,
        )?;
        if let Some(version) = result.get("protocolVersion").and_then(Value::as_i64) {
            if version > 1 {
                return Err(rejected(format!("ACP 协议版本 {version} 超出 1")));
            }
        }
        let (method, params) = super::attach::session_params(cwd, existing_session, attach);
        let result = link.exchange(method, params, host)?;
        link.session_id = if method == "session/load" && result.get("sessionId").is_none() {
            existing_session.unwrap_or_default().trim().to_string()
        } else {
            session_id_of(&result).map_err(rejected)?
        };
        Ok(link)
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn prompt(&mut self, text: &str, images: &[PromptImage], host: &mut dyn Host) -> Result<String, CallError> {
        let text = text.trim();
        if text.is_empty() && images.is_empty() {
            return Err(rejected("请输入内容"));
        }
        let session_id = self.session_id.clone();
        let result = self.exchange(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": prompt_content(text, images)
            }),
            host,
        )?;
        Ok(result
            .get("stopReason")
            .and_then(Value::as_str)
            .unwrap_or("end_turn")
            .to_string())
    }

    pub fn cancel(&mut self) -> Result<(), CallError> {
        let session_id = self.session_id.clone();
        self.send(&protocol::note(
            "session/cancel",
            json!({ "sessionId": session_id }),
        ))
    }

    fn exchange(&mut self, method: &str, params: Value, host: &mut dyn Host) -> Result<Value, CallError> {
        let id = self.next_id;
        self.next_id += 1;
        let expected = Value::from(id);
        self.send(&protocol::request(id, method, params))?;
        loop {
            match self.read_one()? {
                Incoming::Response { id, result } if id == expected => return Ok(result),
                Incoming::Failure { id, message } if id == expected => return Err(rejected(message)),
                Incoming::Response { .. } | Incoming::Failure { .. } => {}
                Incoming::Request { id, method, params } => self.answer_request(id, &method, &params, host)?,
                Incoming::Note { method, params } => self.note(&method, &params, host),
            }
        }
    }

    fn answer_request(
        &mut self,
        id: Value,
        method: &str,
        params: &Value,
        host: &mut dyn Host,
    ) -> Result<(), CallError> {
        if method != "session/request_permission" {
            return self.send(&protocol::failure(&id, "不处理这个 ACP 请求"));
        }
        let request = match permission_from(params) {
            Ok(request) => request,
            Err(message) => return self.send(&protocol::failure(&id, &message)),
        };
        let answer = host.on_permission(&request);
        self.send(&protocol::response(&id, permission_outcome(answer, &request.options)))
    }

    fn note(&mut self, method: &str, params: &Value, host: &mut dyn Host) {
        if method == "session/update" {
            if let Some(update) = parse_update(params) {
                host.on_update(update);
            }
        }
    }

    fn read_one(&mut self) -> Result<Incoming, CallError> {
        loop {
            let mut line = String::new();
            let read = self
                .reader
                .read_line(&mut line)
                .map_err(|err| broken(format!("读取 ACP 失败: {err}")))?;
            if read == 0 {
                return Err(broken("ACP 连接已断开"));
            }
            if line.len() > 1_000_000 {
                return Err(broken("ACP 返回过长"));
            }
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            return protocol::parse(trimmed).map_err(broken);
        }
    }

    fn send(&mut self, frame: &str) -> Result<(), CallError> {
        self.writer
            .write_all(frame.as_bytes())
            .map_err(|err| broken(format!("写入 ACP 失败: {err}")))?;
        self.writer
            .flush()
            .map_err(|err| broken(format!("写入 ACP 失败: {err}")))?;
        Ok(())
    }
}

fn session_id_of(result: &Value) -> Result<String, String> {
    result
        .get("sessionId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .ok_or_else(|| "ACP 没有返回会话编号".into())
}

fn permission_from(params: &Value) -> Result<PermissionRequest, String> {
    let tool_call = params.get("toolCall").cloned().unwrap_or(Value::Null);
    let title = tool_call
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("工具")
        .to_string();
    let kind = tool_call.get("kind").and_then(Value::as_str).unwrap_or("");
    let tool = if kind.is_empty() { title.clone() } else { kind.to_string() };
    let options = params
        .get("options")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let id = item.get("optionId").and_then(Value::as_str)?;
                    Some(PermissionOption {
                        id: id.to_string(),
                        name: item.get("name").and_then(Value::as_str).unwrap_or(id).to_string(),
                        kind: item.get("kind").and_then(Value::as_str).unwrap_or("").to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(PermissionRequest {
        tool,
        title,
        options,
    })
}

fn permission_outcome(answer: PermissionAnswer, options: &[PermissionOption]) -> Value {
    let kind = match answer {
        PermissionAnswer::AllowOnce => "allow_once",
        PermissionAnswer::RejectOnce => "reject_once",
    };
    if let Some(option) = options.iter().find(|item| item.kind == kind) {
        json!({ "outcome": { "outcome": "selected", "optionId": option.id } })
    } else {
        json!({ "outcome": { "outcome": "cancelled" } })
    }
}

fn parse_update(params: &Value) -> Option<Update> {
    let update = params.get("update")?;
    match update.get("sessionUpdate").and_then(Value::as_str)? {
        "agent_thought_chunk" => {
            let text = text_of(update.get("content").unwrap_or(&Value::Null));
            if text.is_empty() {
                None
            } else {
                Some(Update::Thought(text))
            }
        }
        "agent_message_chunk" => {
            let text = text_of(update.get("content").unwrap_or(&Value::Null));
            if text.is_empty() {
                None
            } else {
                Some(Update::Text(text))
            }
        }
        "tool_call" => Some(Update::Tool {
            title: update
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("工具")
                .to_string(),
            status: update.get("status").and_then(Value::as_str).unwrap_or("").to_string(),
        }),
        "tool_call_update" => Some(Update::ToolResult {
            status: update.get("status").and_then(Value::as_str).unwrap_or("").to_string(),
            output: clip(
                &json_text(update.get("content").or_else(|| update.get("rawOutput"))),
                500,
            ),
        }),
        _ => None,
    }
}

fn text_of(content: &Value) -> String {
    if let Some(text) = content.get("text").and_then(Value::as_str) {
        return clip(text, 8000);
    }
    if let Some(text) = content.as_str() {
        return clip(text, 8000);
    }
    String::new()
}

fn json_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
        None => String::new(),
    }
}

fn clip(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}
