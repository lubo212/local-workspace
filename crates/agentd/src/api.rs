use std::io::Read;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct ClaimedTask {
    pub run_id: String,
    pub task_id: String,
    pub title: String,
    pub description_md: String,
    pub agent_id: String,
    #[serde(rename = "instructions")]
    pub agent_description: String,
    pub provider: String,
    pub runtime_id: String,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub resume: bool,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub api_credential: Option<String>,
    #[serde(default)]
    pub attachments: Vec<ClaimedAttachment>,
    #[serde(default)]
    pub skills: Vec<ClaimedMount>,
    #[serde(default)]
    pub mcp_servers: Vec<ClaimedMount>,
    #[serde(default)]
    pub work_path: String,
    #[serde(default)]
    pub squad_id: String,
    #[serde(default)]
    pub share_files: Vec<ShareFile>,
    #[serde(default)]
    pub squad_role: String,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ShareFile {
    pub path: String,
    pub body: String,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ClaimedMount {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ClaimedAttachment {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub mime: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpState {
    pub session_id: Option<String>,
    pub connection_count: u64,
}

#[derive(Debug, Clone)]
pub struct ChatEventReport {
    pub seq: i64,
    pub kind: String,
    pub tool: Option<String>,
    pub content: String,
    pub input_json: Option<String>,
}

pub struct Client {
    agent: ureq::Agent,
    pub(crate) server: String,
    pub(crate) token: String,
}

impl Client {
    pub fn new(server: String, token: String) -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(30))
            .build();
        Self { agent, server, token }
    }

    pub fn login(server: &str, account: &str, password: &str) -> Result<String, String> {
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(30))
            .build();
        let response = agent
            .post(&format!("{server}/api/v1/auth/login"))
            .send_json(json!({ "account": account, "password": password }))
            .map_err(explain)?;
        let body: Value = response.into_json().map_err(|err| err.to_string())?;
        body.get("token")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| "登录没有返回令牌".into())
    }

    pub fn machine_login(server: &str) -> Result<String, String> {
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(30))
            .build();
        let response = agent
            .post(&format!("{server}/api/v1/daemon/login"))
            .send_json(json!({}))
            .map_err(explain)?;
        let body: Value = response.into_json().map_err(|err| err.to_string())?;
        body.get("token")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| "没有签发本机令牌".into())
    }

    pub fn issue_daemon_token(server: &str, session: &str) -> Result<String, String> {
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(30))
            .build();
        let response = agent
            .post(&format!("{server}/api/v1/auth/daemon-token"))
            .set("Authorization", &format!("Bearer {session}"))
            .call()
            .map_err(explain)?;
        let body: Value = response.into_json().map_err(|err| err.to_string())?;
        body.get("token")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| "没有签发本机令牌".into())
    }

    pub fn register(
        &self,
        daemon_id: &str,
        device_name: &str,
        runtimes: &[crate::probe::FoundCli],
    ) -> Result<(), String> {
        let runtimes: Vec<Value> = runtimes
            .iter()
            .map(|runtime| {
                json!({
                    "provider": runtime.provider,
                    "name": runtime.name,
                    "version": runtime.version,
                })
            })
            .collect();
        self.agent
            .post(&format!("{}/api/v1/daemon/register", self.server))
            .set("Authorization", &format!("Bearer {}", self.token))
            .send_json(json!({
                "daemonId": daemon_id,
                "deviceName": device_name,
                "runtimes": runtimes,
            }))
            .map_err(explain)?;
        Ok(())
    }

    pub fn recover(&self, daemon_id: &str) -> Result<i64, String> {
        let response = self
            .agent
            .post(&format!("{}/api/v1/daemon/recover", self.server))
            .set("Authorization", &format!("Bearer {}", self.token))
            .send_json(json!({ "daemonId": daemon_id }))
            .map_err(explain)?;
        let body: Value = response.into_json().map_err(|err| err.to_string())?;
        Ok(body.get("interrupted").and_then(Value::as_i64).unwrap_or(0))
    }

    pub fn heartbeat(&self, daemon_id: &str) -> Result<(), String> {
        self.agent
            .post(&format!("{}/api/v1/daemon/heartbeat", self.server))
            .set("Authorization", &format!("Bearer {}", self.token))
            .send_json(json!({ "daemonId": daemon_id }))
            .map_err(explain)?;
        Ok(())
    }

    pub fn claim(&self, daemon_id: &str) -> Result<Option<ClaimedTask>, String> {
        let response = self
            .agent
            .post(&format!("{}/api/v1/daemon/tasks/claim", self.server))
            .set("Authorization", &format!("Bearer {}", self.token))
            .send_json(json!({ "daemonId": daemon_id }))
            .map_err(explain)?;
        if response.status() == 204 {
            return Ok(None);
        }
        let task = response.into_json().map_err(|err| err.to_string())?;
        Ok(Some(task))
    }

    pub fn skill_files(&self, run_id: &str, skill_id: &str) -> Result<Vec<(String, String)>, String> {
        if !attachment_id_ok(run_id) || !attachment_id_ok(skill_id) {
            return Err("挂载编号无效".into());
        }
        let response = self
            .agent
            .get(&format!(
                "{}/api/v1/daemon/runs/{run_id}/skills/{skill_id}/files",
                self.server
            ))
            .set("Authorization", &format!("Bearer {}", self.token))
            .call()
            .map_err(explain)?;
        let body: Value = response.into_json().map_err(|err| err.to_string())?;
        let files = body
            .get("files")
            .and_then(Value::as_array)
            .ok_or_else(|| "技能文件无效".to_string())?;
        let mut out = Vec::new();
        for file in files {
            let path = file.get("path").and_then(Value::as_str).unwrap_or("");
            let content = file.get("content").and_then(Value::as_str).unwrap_or("");
            if path.is_empty() {
                return Err("技能文件无效".into());
            }
            out.push((path.to_string(), content.to_string()));
        }
        Ok(out)
    }

    pub fn mcp_config(&self, run_id: &str, server_id: &str) -> Result<Value, String> {
        if !attachment_id_ok(run_id) || !attachment_id_ok(server_id) {
            return Err("挂载编号无效".into());
        }
        let response = self
            .agent
            .get(&format!(
                "{}/api/v1/daemon/runs/{run_id}/mcp-servers/{server_id}/configuration",
                self.server
            ))
            .set("Authorization", &format!("Bearer {}", self.token))
            .call()
            .map_err(explain)?;
        response.into_json().map_err(|err| err.to_string())
    }

    pub fn download_chat_attachment(&self, id: &str) -> Result<Vec<u8>, String> {
        if !attachment_id_ok(id) {
            return Err("附件编号无效".into());
        }
        let response = self
            .agent
            .get(&format!("{}/api/v1/daemon/chat-attachments/{id}", self.server))
            .set("Authorization", &format!("Bearer {}", self.token))
            .call()
            .map_err(explain)?;
        let mut bytes = Vec::new();
        response
            .into_reader()
            .read_to_end(&mut bytes)
            .map_err(|err| format!("读取附件失败: {err}"))?;
        Ok(bytes)
    }

    pub fn post_chat_events(&self, run_id: &str, events: &[ChatEventReport]) -> Result<(), String> {
        if events.is_empty() {
            return Ok(());
        }
        let events: Vec<Value> = events
            .iter()
            .map(|event| {
                json!({
                    "seq": event.seq,
                    "kind": event.kind,
                    "tool": event.tool,
                    "content": event.content,
                    "inputJson": event.input_json,
                })
            })
            .collect();
        self.agent
            .post(&format!("{}/api/v1/daemon/chat/events", self.server))
            .set("Authorization", &format!("Bearer {}", self.token))
            .send_json(json!({
                "runId": run_id,
                "events": events,
            }))
            .map_err(explain)?;
        Ok(())
    }

    pub fn acp_state(&self, agent_id: &str) -> Result<AcpState, String> {
        let response = self
            .agent
            .get(&format!(
                "{}/api/v1/daemon/agents/{agent_id}/acp",
                self.server
            ))
            .set("Authorization", &format!("Bearer {}", self.token))
            .call()
            .map_err(explain)?;
        response.into_json().map_err(|err| err.to_string())
    }

    pub fn record_acp(
        &self,
        agent_id: &str,
        session_id: Option<&str>,
        connection_count: u64,
    ) -> Result<(), String> {
        self.agent
            .post(&format!(
                "{}/api/v1/daemon/agents/{agent_id}/acp",
                self.server
            ))
            .set("Authorization", &format!("Bearer {}", self.token))
            .send_json(json!({
                "sessionId": session_id,
                "connectionCount": connection_count,
            }))
            .map_err(explain)?;
        Ok(())
    }

    pub fn finish(&self, task_id: &str, run_id: &str, ok: bool, summary: &str) -> Result<(), String> {
        self.finish_with_share(task_id, run_id, ok, summary, &[])
    }

    pub fn finish_with_share(
        &self,
        task_id: &str,
        run_id: &str,
        ok: bool,
        summary: &str,
        share_files: &[ShareFile],
    ) -> Result<(), String> {
        let summary: String = summary.chars().take(8000).collect();
        let files: Vec<Value> = share_files
            .iter()
            .map(|file| json!({ "path": file.path, "body": file.body }))
            .collect();
        self.agent
            .post(&format!(
                "{}/api/v1/daemon/tasks/{task_id}/finish",
                self.server
            ))
            .set("Authorization", &format!("Bearer {}", self.token))
            .send_json(json!({
                "runId": run_id,
                "ok": ok,
                "summary": summary,
                "shareFiles": files,
            }))
            .map_err(explain)?;
        Ok(())
    }

}

fn attachment_id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && id.chars().all(|ch| ch.is_ascii_hexdigit() || ch == '-')
}

fn explain(err: ureq::Error) -> String {
    match err {
        ureq::Error::Status(code, response) => {
            let body = response.into_string().unwrap_or_default();
            if let Ok(value) = serde_json::from_str::<Value>(&body) {
                if let Some(message) = value["error"]["message"].as_str() {
                    return format!("{message} ({code})");
                }
            }
            format!("请求失败 ({code})")
        }
        ureq::Error::Transport(err) => err.to_string(),
    }
}
