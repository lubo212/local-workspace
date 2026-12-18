use std::io::{self, BufRead, Write};

use serde_json::{json, Value};

const TOOL_NAME: &str = "call";
const CONTEXT_TOOL: &str = "work_item_context";

pub fn run() -> Result<(), String> {
    let base = std::env::var("GOOSEFS_API_BASE").map_err(|_| "缺少 GOOSEFS_API_BASE".to_string())?;
    let token = std::env::var("GOOSEFS_API_CREDENTIAL")
        .map_err(|_| "缺少 GOOSEFS_API_CREDENTIAL".to_string())?;
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    for line in stdin.lock().lines() {
        let line = line.map_err(|err| err.to_string())?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(response) = handle_message(&base, &token, &line) {
            writeln!(stdout, "{response}").map_err(|err| err.to_string())?;
            let _ = stdout.flush();
        }
    }
    Ok(())
}

pub fn handle_message(base: &str, token: &str, line: &str) -> Option<String> {
    let value: Value = serde_json::from_str(line).ok()?;
    let Some(id) = value.get("id").cloned() else {
        return None;
    };
    let method = value.get("method").and_then(Value::as_str).unwrap_or("");
    let result = match method {
        "initialize" => json!({
            "protocolVersion": "2024-11-05",
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "goosefs", "version": "0.1.0" }
        }),
        "tools/list" => json!({ "tools": [context_tool(), call_tool()] }),
        "tools/call" => tool_call(base, token, value.get("params").unwrap_or(&Value::Null)),
        _ => {
            return Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": "未知方法" }
            }).to_string());
        }
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string())
}

fn call_tool() -> Value {
    json!({
        "name": TOOL_NAME,
        "description": "调用工作台 /api/v1 接口。path 必须以 /api/v1/ 开头。不要打印令牌。",
        "inputSchema": {
            "type": "object",
            "properties": {
                "method": { "type": "string", "description": "GET、POST、PUT、PATCH 或 DELETE" },
                "path": { "type": "string", "description": "以 /api/v1/ 开头的路径" },
                "body": { "description": "可选 JSON 正文" }
            },
            "required": ["method", "path"]
        }
    })
}

fn context_tool() -> Value {
    json!({
        "name": CONTEXT_TOOL,
        "description": "查询工作项归类依据，每次录入、纠正或分派前读取。不传 projectId 时列出项目及描述；传项目 ID 时读取该项目主题、适用场景、标签和可指派智能体。用返回的 ID 写入。",
        "inputSchema": {
            "type": "object",
            "properties": {
                "projectId": { "type": "string", "description": "从项目查询结果取得的项目 ID" }
            },
            "additionalProperties": false
        }
    })
}

fn context_path(args: &Value) -> Result<String, String> {
    match args.get("projectId") {
        None => Ok("/api/v1/work-item-context".into()),
        Some(value) => {
            let id = value.as_str().filter(|id| {
                !id.is_empty()
                    && id.len() <= 128
                    && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
            }).ok_or("项目 ID 无效")?;
            Ok(format!("/api/v1/projects/{id}/work-item-context"))
        }
    }
}

fn tool_call(base: &str, token: &str, params: &Value) -> Value {
    let name = params.get("name").and_then(Value::as_str).unwrap_or("");
    let args = params.get("arguments").unwrap_or(&Value::Null);
    if name == CONTEXT_TOOL {
        return match context_path(args).and_then(|path| execute(base, token, "GET", &path, None)) {
            Ok((status, text)) => tool_text(&format!("{status}\n{text}"), !(200..300).contains(&status)),
            Err(err) => tool_text(&err, true),
        };
    }
    if name != TOOL_NAME {
        return tool_text("未知工具", true);
    }
    let method = args.get("method").and_then(Value::as_str).unwrap_or("");
    let path = args.get("path").and_then(Value::as_str).unwrap_or("");
    let body = args.get("body").filter(|value| !value.is_null()).cloned();
    match prepare_call(method, path) {
        Ok((method, path)) => match execute(base, token, &method, &path, body.as_ref()) {
            Ok((status, text)) => {
                let text: String = text.chars().take(16_000).collect();
                tool_text(&format!("{status}\n{text}"), !(200..300).contains(&status))
            },
            Err(err) => tool_text(&err, true),
        },
        Err(err) => tool_text(&err, true),
    }
}

pub fn prepare_call(method: &str, path: &str) -> Result<(String, String), String> {
    let method = method.trim().to_ascii_uppercase();
    if !matches!(method.as_str(), "GET" | "POST" | "PUT" | "PATCH" | "DELETE") {
        return Err("方法无效".into());
    }
    let path = path.trim();
    if !path.starts_with("/api/v1/")
        || path.contains("..")
        || path.contains('\\')
        || path.contains("://")
        || path.chars().any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err("只能调用 /api/v1/ 下的接口".into());
    }
    Ok((method, path.to_string()))
}

fn execute(base: &str, token: &str, method: &str, path: &str, body: Option<&Value>) -> Result<(u16, String), String> {
    let base = base.trim().trim_end_matches('/');
    let url = format!("{base}{path}");
    let request = ureq::request(method, &url)
        .set("Authorization", &format!("Bearer {token}"))
        .set("Accept", "application/json");
    let outcome = if let Some(body) = body {
        request.send_json(body)
    } else {
        request.call()
    };
    match outcome {
        Ok(response) => read_response(response.status(), response),
        Err(ureq::Error::Status(status, response)) => read_response(status, response),
        Err(_) => Err("工作台请求失败".into()),
    }
}

fn read_response(status: u16, response: ureq::Response) -> Result<(u16, String), String> {
    let text = response.into_string().map_err(|_| "读取工作台响应失败".to_string())?;
    Ok((status, text))
}

fn tool_text(text: &str, is_error: bool) -> Value {
    json!({
        "content": [{ "type": "text", "text": text }],
        "isError": is_error
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn call_rejects_paths_outside_the_api() {
        assert!(prepare_call("GET", "/api/v1/tasks").is_ok());
        assert!(prepare_call("post", "/api/v1/projects/p/tasks").is_ok());
        assert!(prepare_call("GET", "/api/v1/tasks?limit=1").is_ok());
        assert!(prepare_call("TRACE", "/api/v1/tasks").is_err());
        assert!(prepare_call("GET", "/etc/passwd").is_err());
        assert!(prepare_call("GET", "http://127.0.0.1/api/v1/tasks").is_err());
        assert!(prepare_call("GET", "/api/v1/../daemon/register").is_err());
        assert!(prepare_call("GET", "/api/v1").is_err());
    }

    #[test]
    fn work_item_context_only_reads_valid_project_paths() {
        assert_eq!(context_path(&json!({})).unwrap(), "/api/v1/work-item-context");
        assert_eq!(
            context_path(&json!({"projectId": "project-1"})).unwrap(),
            "/api/v1/projects/project-1/work-item-context"
        );
        assert!(context_path(&json!({"projectId": "../tasks"})).is_err());
        assert!(context_path(&json!({"projectId": "project-1?x=1"})).is_err());
    }

    #[test]
    fn lists_workbench_tools_without_exposing_credentials() {
        let listed = handle_message("http://127.0.0.1:8787", "gfs_secret", r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
            .unwrap();
        assert!(listed.contains("\"call\""));
        assert!(listed.contains("\"work_item_context\""));
        assert!(!listed.contains("gfs_secret"));
        let rejected = handle_message(
            "http://127.0.0.1:8787",
            "gfs_secret",
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"call","arguments":{"method":"GET","path":"https://example"}}}"#,
        )
        .unwrap();
        assert!(rejected.contains("只能调用"));
        assert!(!rejected.contains("gfs_secret"));
    }
}
