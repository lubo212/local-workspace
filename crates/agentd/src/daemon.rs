use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine;

use serde::{Deserialize, Serialize};

use crate::api::Client;
use crate::config::{self, Config};
use crate::probe::{self, FoundCli};
use crate::runner;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StatusFile {
    server: String,
    providers: Vec<String>,
    last_heartbeat: Option<String>,
}

pub fn run(config: Config) -> Result<(), String> {
    let client = Client::new(config.server.clone(), config.token.clone());
    let providers = Arc::new(Mutex::new(Vec::<String>::new()));
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut heartbeat_started = false;

    let mut known: Vec<FoundCli> = Vec::new();
    let mut recovered = false;
    let mut next_probe = Instant::now();
    let device = config::device_name();
    let inflight = Arc::new(AtomicUsize::new(0));
    let pool = Arc::new(crate::acp::Pool::new(
        config.acp_limit(),
        Box::new({
            let server = config.server.clone();
            let token = config.token.clone();
            move |id, session_id, count| {
                Client::new(server.clone(), token.clone()).record_acp(id, session_id, count)
            }
        }),
        crate::acp::mixed_launcher(),
    ));
    loop {
        if Instant::now() >= next_probe {
            let found = probe::probe();
            if found.is_empty() && known.is_empty() {
                stop.store(true, std::sync::atomic::Ordering::Relaxed);
                return Err("没有找到可用的命令行。请先安装 codebuddy，并确认它在 PATH 上。".into());
            }
            if !found.is_empty() {
                match client.register(&config.daemon_id, &device, &found) {
                    Ok(()) => {
                        if let Ok(mut guard) = providers.lock() {
                            *guard = found.iter().map(|item| item.provider.clone()).collect();
                        }
                        if !heartbeat_started {
                            heartbeat_started = true;
                            spawn_heartbeat(&config, Arc::clone(&providers), Arc::clone(&stop));
                        }
                        let _ = write_status(
                            &config.server,
                            &found.iter().map(|item| item.provider.clone()).collect::<Vec<_>>(),
                            None,
                        );
                        log(&format!(
                            "已注册 {}",
                            found
                                .iter()
                                .map(|item| item.provider.as_str())
                                .collect::<Vec<_>>()
                                .join("、")
                        ));
                        known = found;
                    }
                    Err(err) => {
                        log(&format!("注册失败: {err}"));
                        next_probe = Instant::now() + Duration::from_secs(30);
                        thread::sleep(Duration::from_secs(1));
                        continue;
                    }
                }
            } else {
                log("重新探测没有找到命令行，保留上次登记");
            }
            next_probe = Instant::now() + Duration::from_secs(300);
        }
        if !recovered {
            match client.recover(&config.daemon_id) {
                Ok(count) => {
                    recovered = true;
                    if count > 0 {
                        log(&format!("已收回中断的运行 {count}"));
                    }
                }
                Err(err) => {
                    log(&format!("收回中断运行失败: {err}"));
                    thread::sleep(Duration::from_secs(1));
                    continue;
                }
            }
        }
        let limit = config.acp_limit();
        while inflight.load(Ordering::SeqCst) < limit {
            match client.claim(&config.daemon_id) {
                Ok(Some(task)) => {
                    log(&format!("领到任务 {}", task.task_id));
                    let cli = known
                        .iter()
                        .find(|item| item.provider == task.provider)
                        .map(|item| item.path.clone());
                    inflight.fetch_add(1, Ordering::SeqCst);
                    let worker_config = config.clone();
                    let worker_pool = Arc::clone(&pool);
                    let worker_inflight = Arc::clone(&inflight);
                    thread::spawn(move || {
                        run_claimed(&worker_config, &worker_pool, task, cli);
                        worker_inflight.fetch_sub(1, Ordering::SeqCst);
                    });
                }
                Ok(None) => break,
                Err(err) => {
                    log(&format!("认领失败: {err}"));
                    break;
                }
            }
        }
        thread::sleep(Duration::from_secs(1));
    }
}

fn uses_acp(task: &crate::api::ClaimedTask) -> bool {
    matches!(task.kind.as_str(), "chat" | "draft" | "project" | "squad")
        && matches!(task.provider.as_str(), "codebuddy" | "grok")
}

/// 主聊天、草稿、项目聊天和小队都把 ACP 过程上报。小队写入 `squad_events`。
fn reports_chat_process(kind: &str) -> bool {
    matches!(kind, "chat" | "draft" | "project" | "squad")
}

fn run_claimed(
    config: &Config,
    pool: &crate::acp::Pool,
    mut task: crate::api::ClaimedTask,
    cli: Option<std::path::PathBuf>,
) {
    let client = Client::new(config.server.clone(), config.token.clone());
    let dir = if task.kind == "project" {
        std::path::PathBuf::from(task.work_path.trim())
    } else if task.kind == "squad" {
        match config::work_root() {
            Ok(root) => match crate::squad_fs::prepare_squad_dirs(&root, &task.squad_id, &task.agent_id) {
                Ok(dir) => dir,
                Err(err) => {
                    let _ = client.finish(&task.task_id, &task.run_id, false, &err);
                    return;
                }
            },
            Err(err) => {
                let _ = client.finish(&task.task_id, &task.run_id, false, &err);
                return;
            }
        }
    } else {
        match config::work_root() {
            Ok(root) => root.join(runner::work_dir_name(&task.kind, &task.task_id)),
            Err(err) => {
                let _ = client.finish(&task.task_id, &task.run_id, false, &err);
                return;
            }
        }
    };
    if task.kind == "squad" {
        match config::work_root() {
            Ok(root) => match crate::squad_fs::boundary_prompt(&root, &task.squad_id, &task.agent_id) {
                Ok(boundary) => {
                    task.prompt = format!("{boundary}\n\n{}", task.prompt);
                }
                Err(err) => {
                    let _ = client.finish(&task.task_id, &task.run_id, false, &err);
                    return;
                }
            },
            Err(err) => {
                let _ = client.finish(&task.task_id, &task.run_id, false, &err);
                return;
            }
        }
    }
    let prepared = if task.kind == "project" {
        if !dir.is_dir() {
            Err("工作路径不存在".to_string())
        } else {
            crate::mounts::materialize(&client, &task, &dir)
        }
    } else {
        match fs::create_dir_all(&dir) {
            Ok(()) => crate::mounts::materialize(&client, &task, &dir),
            Err(err) => Err(format!("准备工作目录失败: {err}")),
        }
    };
    let (ok, summary) = match prepared {
        Ok(staged) => {
            let outcome = if uses_acp(&task) {
                run_chat(config, pool, &client, &task, &dir, &staged)
            } else {
                runner::execute_in(&task, cli.as_deref(), &dir, &staged)
            };
            drop(staged);
            outcome
        }
        Err(err) => (false, err),
    };
    if let Err(err) = client.finish(&task.task_id, &task.run_id, ok, &summary) {
        log(&format!("回写结果失败: {err}"));
    } else {
        log(if ok { "任务完成" } else { "任务失败" });
    }
}

fn run_chat(
    config: &Config,
    pool: &crate::acp::Pool,
    client: &Client,
    task: &crate::api::ClaimedTask,
    dir: &std::path::Path,
    staged: &crate::mounts::Staged,
) -> (bool, String) {
    let api_credential = task
        .api_credential
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let attachments = match stage_attachments(client, task, dir) {
        Ok(attachments) => attachments,
        Err(err) => return (false, err),
    };
    let paths: Vec<String> = attachments.iter().map(|item| item.relative.clone()).collect();
    let images: Vec<crate::acp::PromptImage> = attachments.into_iter().filter_map(|item| item.image).collect();
    let builtin = if task.kind == "project" {
        crate::acp::SessionAttach::default()
    } else if let Some(credential) = api_credential {
        let Ok(command) = std::env::current_exe() else {
            return (false, "找不到本机进程".into());
        };
        crate::acp::chat_mcp_attach(&command.display().to_string(), &config.server, credential)
    } else {
        crate::acp::SessionAttach::default()
    };
    let attach = match crate::acp::chat_attach_with_mounts(builtin, &staged.skill_dirs, staged.mcp_config.as_deref())
    {
        Ok(attach) => attach,
        Err(err) => return (false, err),
    };
    let workbench_mcp = api_credential
        .and_then(|_| attach.mcp_servers.first())
        .map(|server| server.name());
    let prompt = match task.kind.as_str() {
        "draft" => draft_prompt(&task.agent_description, &task.prompt, workbench_mcp, &paths),
        "project" => project_prompt(&task.agent_description, &task.prompt),
        "squad" => squad_prompt(&task.agent_description, &task.prompt, &task.squad_role),
        _ => chat_prompt(&task.agent_description, &task.prompt, workbench_mcp, &paths),
    };
    let run_id = task.run_id.clone();
    let mut seq = 0_i64;
    let session = if task.resume {
        Some(task.session_id.as_str())
    } else {
        None
    };
    match crate::acp::run_chat_turn_on_pool(
        pool,
        &task.agent_id,
        &task.provider,
        dir,
        session,
        &prompt,
        &images,
        &attach,
        |update| {
            seq += 1;
            if !reports_chat_process(&task.kind) {
                return;
            }
            let event = chat_event(seq, update);
            if let Err(err) = client.post_chat_events(&run_id, &[event]) {
                log(&format!("过程上报失败: {err}"));
            }
        },
    ) {
        Ok(text) => (true, text),
        Err(err) => (false, err),
    }
}

const CHAT_TOOL_HINT: &str = r#"需要录入、纠正或归类工作项时，本轮先调用 work_item_context 获取实时定义。不传参数获取项目列表，随后用 projectId 查该项目的主题（模块）和标签。以当前结果为准，把描述和场景作为归类资料。明确指定优先，其次按描述匹配。仅追问有歧义的字段，在归属明确前先不写入。工作项不指派智能体。

使用同一 MCP 服务的 call 工具写入，路径均以 /api/v1 开头：
- 新建：POST /projects/{projectId}/tasks，正文含 title、显式 themeId 和 labelIds，按需附 descriptionMd。默认主题也使用查询所得 ID。
- 查已有工作项：GET /tasks?project_id={projectId}&title={URL 编码的标题或片段}。纠正前确认匹配的是用户所指的原记录，有多个候选先问。用 PATCH /tasks/{taskId} 更新 labelIds；改主题用 POST /tasks/{taskId}/move，正文含 themeId。调整标签保留其他关联。
- 用户要求长期沿用某个归类规则时，先展示要更新的对象和具体描述，等用户确认后才用 PATCH 保存。项目用 /projects/{id} 的 description，主题用 /themes/{id} 的 description 或 scenarios，标签用 /labels/{id} 的 description。单次纠正只更新工作项。
- 写入后根据工具返回的真实结果回复项目、主题和标签。遇到失败报告实际已保存的记录和失败项。不要输出令牌。
- 总结、继续或更新某条工作项时，先读取描述、子项和工作进展：GET /tasks/{taskId}，以及 GET /tasks/{taskId}/progress。再 GET /tasks/{taskId}/attachments；需要正文时再 GET /tasks/{taskId}/attachments/{attachmentId}。若用户说了做到哪一步，或本轮确实推进了这条工作项，POST /tasks/{taskId}/progress，正文含 bodyMd，写清做了什么、做到哪一步。没有新进展不要写。只是问答、只回答人时不要写。子任务有自己的工作进展。
简单需求直接用上面的新建接口录入正式工作项。不要自行创建工作项草稿。只有用户点名 bollu-requirement-create 时，才按该技能创建一张工作项草稿：POST /drafts，正文含 projectId 和 title，按需附 descriptionMd，然后只回复卡片标题。"#;

const DRAFT_TOOL_HINT: &str = r#"只定义用户消息里给出的那一张工作项草稿。用 call 修改，路径以 /api/v1 开头：
- PATCH /drafts/{草稿 id} 可改 title、descriptionMd、themeId、columnKey、priority、startAt、dueAt。themeId 用 work_item_context 里已有主题的 id。
- POST /drafts/{草稿 id}/items 新建子项，正文含 title。
- PATCH /drafts/{草稿 id}/items/{itemId} 改子项。
- PUT /drafts/{草稿 id}/items/{itemId}/labels 正文含 labelIds。标签只能用已有 id，没有就问，不要新建。
不要调用 POST /projects/{projectId}/tasks，不要把任务交给执行，不要改项目或主题的定义。"#;

struct StagedAttachment {
    relative: String,
    image: Option<crate::acp::PromptImage>,
}

fn stage_attachments(client: &Client, task: &crate::api::ClaimedTask, dir: &Path) -> Result<Vec<StagedAttachment>, String> {
    if task.attachments.is_empty() {
        return Ok(Vec::new());
    }
    let folder = dir.join("attachments");
    fs::create_dir_all(&folder).map_err(|err| format!("准备附件目录失败: {err}"))?;
    let mut staged = Vec::new();
    for item in &task.attachments {
        // 权威文件在 API 机器的 share/chat-attachments/<会话 id>/<附件 id>。
        // 守护进程不直接读那棵目录，只按附件编号向 API 取回。
        let bytes = client.download_chat_attachment(&item.id)?;
        let file_name = format!("{}-{}", item.id, safe_file_name(&item.name));
        let path = folder.join(&file_name);
        fs::write(&path, &bytes).map_err(|err| format!("写入附件失败: {err}"))?;
        staged.push(describe_attachment(&item.id, &item.name, &item.mime, &bytes));
    }
    Ok(staged)
}

fn describe_attachment(id: &str, name: &str, mime: &str, bytes: &[u8]) -> StagedAttachment {
    let relative = format!("attachments/{id}-{}", safe_file_name(name));
    let image = if mime.starts_with("image/") {
        Some(crate::acp::PromptImage {
            mime: mime.to_string(),
            data: base64::engine::general_purpose::STANDARD.encode(bytes),
        })
    } else {
        None
    };
    StagedAttachment { relative, image }
}

fn safe_file_name(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '.' || ch == '-' || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
        if out.len() >= 80 {
            break;
        }
    }
    let trimmed = out.trim_matches('.');
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        "file".to_string()
    } else {
        trimmed.to_string()
    }
}

fn project_prompt(description: &str, user_text: &str) -> String {
    let mut parts = Vec::new();
    let duty = description.trim();
    if !duty.is_empty() {
        parts.push(duty.to_string());
    }
    parts.push("当前目录是这个项目的工作路径。".to_string());
    let body = user_text.trim();
    if !body.is_empty() {
        parts.push(body.to_string());
    }
    parts.join("\n\n")
}

fn squad_prompt(description: &str, user_text: &str, squad_role: &str) -> String {
    let mut parts = Vec::new();
    match squad_role {
        "ask" => parts.push(
            "人在小队房间里直接问你。请回答人，最终答复里写 @人。不要找 PM 验收，不要给其他成员派活，也不要艾特其他成员。"
                .to_string(),
        ),
        "member" => parts.push(
            "你在执行小队任务。做完后在最终答复里艾特 PM。不要艾特其他成员，也不要给其他成员派活。若提示词里给出了看板工作项 id，开工前先用 MCP 的 call 读取该工作项、直接子项、工作进展和附件；需要附件正文时再 GET 单条附件。不要打开附件根目录或共享区原文件。有实际进展后 POST 一条工作进展，写清做了什么、做到哪一步。没有新进展、只是回答人、或没有绑定看板工作项时不要写，也不要编造 id。子任务有自己的工作进展。"
                .to_string(),
        ),
        "pm" => parts.push(
            "你是小队房间里的 PM。只有你能拉人和移出。派活时艾特成员。验收时写通过或退回。不要转述成员做了什么。若小队绑定了看板工作项，开工或继续前先用 MCP 的 call 读取该工作项、直接子项、工作进展和附件；需要附件正文时再 GET 单条附件。不要打开附件根目录或共享区原文件。有实际进展后 POST 一条工作进展。没有新进展、只是回答人、或没有绑定看板工作项时不要写，也不要编造 id。子任务有自己的工作进展。"
                .to_string(),
        ),
        _ => {}
    }
    let body = user_text.trim();
    if !body.is_empty() {
        parts.push(body.to_string());
    }
    let duty = description.trim();
    if !duty.is_empty() {
        parts.push(duty.to_string());
    }
    parts.join("\n\n")
}

fn draft_prompt(description: &str, user_text: &str, workbench_mcp: Option<&str>, paths: &[String]) -> String {
    compose_prompt(description, user_text, workbench_mcp, paths, DRAFT_TOOL_HINT)
}

fn chat_prompt(description: &str, user_text: &str, workbench_mcp: Option<&str>, paths: &[String]) -> String {
    compose_prompt(description, user_text, workbench_mcp, paths, CHAT_TOOL_HINT)
}

fn compose_prompt(
    description: &str,
    user_text: &str,
    workbench_mcp: Option<&str>,
    paths: &[String],
    hint: &str,
) -> String {
    let mut prompt = if description.trim().is_empty() {
        user_text.trim().to_string()
    } else if user_text.trim().is_empty() {
        description.trim().to_string()
    } else {
        format!("{}\n\n{}", description.trim(), user_text.trim())
    };
    if !paths.is_empty() {
        if !prompt.is_empty() {
            prompt.push_str("\n\n");
        }
        prompt.push_str("附件：\n");
        for path in paths {
            prompt.push_str("- ");
            prompt.push_str(path);
            prompt.push('\n');
        }
    }
    if let Some(name) = workbench_mcp {
        prompt.push_str("\n\n工作台 MCP 服务：");
        prompt.push_str(name);
        prompt.push('\n');
        prompt.push_str(hint);
    }
    prompt
}

fn chat_event(seq: i64, update: crate::acp::Update) -> crate::api::ChatEventReport {
    use crate::acp::Update;
    let (kind, tool, content) = match update {
        Update::Thought(text) => ("thinking", None, text),
        Update::Text(text) => ("text", None, text),
        Update::Tool { title, status } => {
            let content = if status.is_empty() { title.clone() } else { status };
            ("tool_use", Some(title), content)
        }
        Update::ToolResult { status, output } => {
            let content = if output.is_empty() { status } else { output };
            ("tool_result", None, content)
        }
    };
    crate::api::ChatEventReport {
        seq,
        kind: kind.to_string(),
        tool,
        content,
        input_json: None,
    }
}

fn spawn_heartbeat(config: &Config, providers: Arc<Mutex<Vec<String>>>, stop: Arc<std::sync::atomic::AtomicBool>) {
    let client = Client::new(config.server.clone(), config.token.clone());
    let daemon_id = config.daemon_id.clone();
    let server = config.server.clone();
    thread::spawn(move || {
        while !stop.load(std::sync::atomic::Ordering::Relaxed) {
            match client.heartbeat(&daemon_id) {
                Ok(()) => {
                    let names = providers.lock().map(|guard| guard.clone()).unwrap_or_default();
                    let _ = write_status(&server, &names, Some(now_stamp()));
                }
                Err(err) => log(&format!("心跳失败: {err}")),
            }
            for _ in 0..30 {
                if stop.load(std::sync::atomic::Ordering::Relaxed) {
                    return;
                }
                thread::sleep(Duration::from_secs(1));
            }
        }
    });
}

fn write_status(server: &str, providers: &[String], last_heartbeat: Option<String>) -> Result<(), String> {
    let path = config::status_path()?;
    let mut previous: Option<StatusFile> = fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok());
    let heartbeat = last_heartbeat.or_else(|| previous.as_mut().and_then(|row| row.last_heartbeat.clone()));
    let body = StatusFile {
        server: server.to_string(),
        providers: providers.to_vec(),
        last_heartbeat: heartbeat,
    };
    let text = serde_json::to_string_pretty(&body).map_err(|err| err.to_string())?;
    fs::write(path, text).map_err(|err| err.to_string())
}

fn now_stamp() -> String {
    chrono_stamp()
}

fn chrono_stamp() -> String {
    // 避免再引 chrono：用秒级 UTC，界面只用来显示有没有心跳。
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_secs())
        .unwrap_or(0);
    format_rfc3339(secs)
}

fn format_rfc3339(secs: u64) -> String {
    let days = secs / 86_400;
    let time = secs % 86_400;
    let hour = time / 3600;
    let minute = (time % 3600) / 60;
    let second = time % 60;
    let (year, month, day) = civil_from_days(days as i64);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y as i32, m as u32, d as u32)
}

#[cfg(test)]
mod tests {
    use super::chat_prompt;

    #[test]
    fn squad_turns_report_chat_process_posts() {
        assert!(super::reports_chat_process("squad"));
        assert!(super::reports_chat_process("chat"));
        assert!(super::reports_chat_process("draft"));
        assert!(super::reports_chat_process("project"));
    }

    #[test]
    fn project_prompt_uses_the_agent_duty_and_the_work_path() {
        let prompt = super::project_prompt("只改这个仓库。", "看一下入口");
        assert!(prompt.contains("只改这个仓库。"));
        assert!(prompt.contains("当前目录是这个项目的工作路径。"));
        assert!(prompt.contains("看一下入口"));
        assert!(!prompt.contains("简单需求直接用上面的新建接口"));
        assert!(!prompt.contains("POST /drafts"));
        assert!(!prompt.contains("/progress"));
    }

    #[test]
    fn squad_prompt_asks_pm_and_member_to_write_progress_but_not_ask() {
        let pm = super::squad_prompt("调度。", "继续", "pm");
        assert!(pm.contains("工作进展"));
        assert!(pm.contains("POST"));
        assert!(pm.contains("附件"));
        assert!(pm.contains("MCP"));
        let member = super::squad_prompt("执行。", "开工", "member");
        assert!(member.contains("工作进展"));
        assert!(member.contains("POST"));
        assert!(member.contains("附件"));
        assert!(member.contains("MCP"));
        let ask = super::squad_prompt("回答。", "这是什么", "ask");
        assert!(!ask.contains("工作进展"));
        assert!(!ask.contains("POST"));
        assert!(!ask.contains("附件"));
    }

    #[test]
    fn chat_prompt_mentions_the_tool_and_not_a_token() {
        let token = "gfs_secret_token";
        let prompt = chat_prompt("回答用户的问题。", "把这件事改到待办", Some("goosefs"), &[]);
        assert!(prompt.contains("call"));
        assert!(prompt.contains("把这件事改到待办"));
        assert!(prompt.contains("简单需求直接用上面的新建接口"));
        assert!(prompt.contains("bollu-requirement-create"));
        assert!(prompt.contains("GET /tasks/{taskId}/progress"));
        assert!(prompt.contains("POST /tasks/{taskId}/progress"));
        assert!(prompt.contains("GET /tasks/{taskId}/attachments"));
        assert!(prompt.contains("GET /tasks/{taskId}/attachments/{attachmentId}"));
        assert!(!prompt.contains("用户提出一条新需求且项目已经明确时，用 call POST /drafts"));
        assert!(!prompt.contains(token));
        let plain = chat_prompt("", "只是问一句", None, &[]);
        assert_eq!(plain, "只是问一句");
    }

    #[test]
    fn image_is_in_the_image_block_and_other_files_are_only_paths() {
        let image = super::describe_attachment("img1", "pic.png", "image/png", b"PNGDATA");
        let document = super::describe_attachment("doc1", "note.pdf", "application/pdf", b"PDFSECRET");
        let prompt = super::chat_prompt(
            "回答用户的问题。",
            "看一下",
            None,
            &[image.relative.clone(), document.relative.clone()],
        );
        assert!(prompt.contains("attachments/img1-pic.png"));
        assert!(prompt.contains("attachments/doc1-note.pdf"));
        assert!(!prompt.contains("PNGDATA"));
        assert!(!prompt.contains("PDFSECRET"));
        let images: Vec<_> = [image, document].into_iter().filter_map(|item| item.image).collect();
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].mime, "image/png");
        let blocks = crate::acp::prompt_content(&prompt, &images);
        let blocks = blocks.as_array().unwrap();
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0]["type"], "text");
        assert!(blocks[0]["text"].as_str().unwrap().contains("attachments/img1-pic.png"));
        assert!(!blocks[0]["text"].as_str().unwrap().contains(&images[0].data));
        assert_eq!(blocks[1]["type"], "image");
        assert_eq!(blocks[1]["mimeType"], "image/png");
        assert_eq!(blocks[1]["data"], images[0].data);
    }
}

fn log(message: &str) {
    let line = format!("{} {message}\n", chrono_stamp());
    let _ = writeln!(std::io::stderr(), "{message}");
    if let Ok(path) = config::log_path() {
        if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = file.write_all(line.as_bytes());
        }
    }
}
