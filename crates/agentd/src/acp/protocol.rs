use serde_json::{json, Value};

/// 一行 ACP 消息。请求带序号，通知没有序号。
#[derive(Debug)]
pub enum Incoming {
    Response { id: Value, result: Value },
    Failure { id: Value, message: String },
    Request { id: Value, method: String, params: Value },
    Note { method: String, params: Value },
}

pub fn request(id: i64, method: &str, params: Value) -> String {
    frame(&json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": params,
    }))
}

pub fn response(id: &Value, result: Value) -> String {
    frame(&json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    }))
}

pub fn failure(id: &Value, message: &str) -> String {
    frame(&json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": -32601, "message": message },
    }))
}

pub fn note(method: &str, params: Value) -> String {
    frame(&json!({
        "jsonrpc": "2.0",
        "method": method,
        "params": params,
    }))
}

fn frame(value: &Value) -> String {
    let mut text = value.to_string();
    text.push('\n');
    text
}

pub fn parse(line: &str) -> Result<Incoming, String> {
    let value: Value = serde_json::from_str(line).map_err(|_| "ACP 返回的不是 JSON".to_string())?;
    let id = value.get("id").filter(|item| !item.is_null()).cloned();
    let method = value.get("method").and_then(Value::as_str).map(str::to_string);
    let params = value.get("params").cloned().unwrap_or(Value::Null);
    if let Some(error) = value.get("error") {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("ACP 调用失败");
        let id = id.ok_or_else(|| "ACP 错误没有序号".to_string())?;
        return Ok(Incoming::Failure {
            id,
            message: message.to_string(),
        });
    }
    if let Some(result) = value.get("result").cloned() {
        let id = id.ok_or_else(|| "ACP 结果没有序号".to_string())?;
        return Ok(Incoming::Response { id, result });
    }
    let method = method.ok_or_else(|| "ACP 消息没有方法".to_string())?;
    if let Some(id) = id {
        Ok(Incoming::Request { id, method, params })
    } else {
        Ok(Incoming::Note { method, params })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_response_and_note_round_trip() {
        let raw = request(3, "session/prompt", json!({"sessionId": "s"}));
        match parse(raw.trim()).unwrap() {
            Incoming::Request { id, method, .. } => {
                assert_eq!(id, json!(3));
                assert_eq!(method, "session/prompt");
            }
            other => panic!("unexpected {other:?}"),
        }
        match parse(response(&json!(3), json!({"stopReason": "end_turn"})).trim()).unwrap() {
            Incoming::Response { result, .. } => assert_eq!(result["stopReason"], "end_turn"),
            other => panic!("unexpected {other:?}"),
        }
        match parse(note("session/cancel", json!({"sessionId": "s"})).trim()).unwrap() {
            Incoming::Note { method, .. } => assert_eq!(method, "session/cancel"),
            other => panic!("unexpected {other:?}"),
        }
    }
}
