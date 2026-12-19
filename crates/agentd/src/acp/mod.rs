mod attach;
mod link;
mod process;
mod protocol;

use std::collections::HashMap;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use attach::{EnvPair, McpServer};
pub use attach::SessionAttach;
#[cfg(test)]
pub use link::prompt_content;
pub use link::{PromptImage, Update};
use link::{Host, Link, Opened, PermissionAnswer, PermissionRequest};
pub use process::launch_codebuddy;
pub use process::launch_grok;

#[allow(dead_code)]
pub(crate) fn launcher(provider: &str) -> Launcher {
    if provider == "grok" {
        Box::new(|_provider, cwd| launch_grok(cwd))
    } else {
        Box::new(|_provider, cwd| launch_codebuddy(cwd))
    }
}

pub(crate) fn mixed_launcher() -> Launcher {
    Box::new(|provider, cwd| {
        if provider == "grok" {
            launch_grok(cwd)
        } else {
            launch_codebuddy(cwd)
        }
    })
}

/// 一个进程里同时最多这么多路 ACP。每个智能体同时只占一路。
pub const MAX_CONNECTIONS: usize = 8;

type Recorder = Box<dyn Fn(&str, Option<&str>, u64) -> Result<(), String> + Send + Sync>;
type Launcher = Box<dyn Fn(&str, &Path) -> Result<Opened, String> + Send + Sync>;

#[derive(Clone)]
struct Slot {
    session_id: String,
    link: Arc<Mutex<Link>>,
    stop: Arc<dyn Fn() + Send + Sync>,
}

pub struct Pool {
    total: usize,
    slots: Mutex<HashMap<String, Slot>>,
    record: Recorder,
    launch: Launcher,
}

impl Pool {
    pub fn new(total: usize, record: Recorder, launch: Launcher) -> Self {
        Self {
            total: total.max(1),
            slots: Mutex::new(HashMap::new()),
            record,
            launch,
        }
    }

    pub fn connect(
        &self,
        agent_id: &str,
        provider: &str,
        cwd: &Path,
        session_id: Option<&str>,
        attach: &SessionAttach,
        host: &mut dyn Host,
    ) -> Result<String, String> {
        let agent_id = agent_id.trim();
        if agent_id.is_empty() || agent_id.contains('/') || agent_id.contains('\\') {
            return Err("智能体无效".into());
        }
        {
            let slots = self.slots.lock().map_err(|_| "ACP 连接已关闭".to_string())?;
            if slots.contains_key(agent_id) {
                return Err("这个智能体已经有 ACP 连接".into());
            }
            if slots.len() >= self.total {
                return Err("ACP 连接已满".into());
            }
        }
        let opened = (self.launch)(provider, cwd)?;
        let stop = Arc::clone(&opened.stop);
        let cwd_text = cwd.display().to_string();
        let link = match Link::handshake(opened, &cwd_text, session_id, attach, host) {
            Ok(link) => link,
            Err(err) => {
                stop();
                return Err(err.message);
            }
        };
        let kept = link.session_id().to_string();
        let slot = Slot {
            session_id: kept.clone(),
            link: Arc::new(Mutex::new(link)),
            stop: Arc::clone(&stop),
        };
        {
            let mut slots = self.slots.lock().map_err(|_| "ACP 连接已关闭".to_string())?;
            if slots.contains_key(agent_id) {
                drop(slots);
                stop();
                return Err("这个智能体已经有 ACP 连接".into());
            }
            if slots.len() >= self.total {
                drop(slots);
                stop();
                return Err("ACP 连接已满".into());
            }
            slots.insert(agent_id.to_string(), slot);
        }
        if let Err(err) = (self.record)(agent_id, Some(&kept), 1) {
            self.drop_slot(agent_id, true);
            return Err(err);
        }
        Ok(kept)
    }

    pub fn prompt(&self, agent_id: &str, text: &str, host: &mut dyn Host) -> Result<String, String> {
        self.prompt_with_images(agent_id, text, &[], host)
    }

    pub fn prompt_with_images(
        &self,
        agent_id: &str,
        text: &str,
        images: &[PromptImage],
        host: &mut dyn Host,
    ) -> Result<String, String> {
        let slot = {
            let slots = self.slots.lock().map_err(|_| "ACP 连接已关闭".to_string())?;
            slots
                .get(agent_id.trim())
                .cloned()
                .ok_or_else(|| "这个智能体还没有 ACP 连接".to_string())?
        };
        let mut link = slot.link.lock().map_err(|_| "ACP 连接已关闭".to_string())?;
        match link.prompt(text, images, host) {
            Ok(reason) => Ok(reason),
            Err(err) => {
                let broken = err.broken;
                let message = err.message;
                drop(link);
                if broken {
                    self.drop_slot(agent_id.trim(), true);
                }
                Err(message)
            }
        }
    }

    /// 关掉这一路。连接已经不在时也成功，方便重复关闭。
    pub fn close(&self, agent_id: &str) -> Result<(), String> {
        self.drop_slot(agent_id.trim(), true);
        Ok(())
    }

    fn drop_slot(&self, agent_id: &str, record: bool) {
        let Some(slot) = self
            .slots
            .lock()
            .ok()
            .and_then(|mut slots| slots.remove(agent_id))
        else {
            return;
        };
        if let Ok(mut link) = slot.link.try_lock() {
            let _ = link.cancel();
        }
        (slot.stop)();
        if record {
            let _ = (self.record)(agent_id, Some(&slot.session_id), 0);
        }
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        let slots = match self.slots.lock() {
            Ok(mut slots) => std::mem::take(&mut *slots),
            Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
        };
        for (agent_id, slot) in slots {
            (slot.stop)();
            let _ = (self.record)(&agent_id, Some(&slot.session_id), 0);
        }
    }
}

pub fn run(args: impl Iterator<Item = String>) -> Result<(), String> {
    let mut agent_id = None;
    let mut cwd = None;
    let mut text = None;
    let mut close_only = false;
    let mut attach = SessionAttach::default();
    let mut args = args.peekable();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "close"
                if agent_id.is_none()
                    && cwd.is_none()
                    && text.is_none()
                    && attach.mcp_servers.is_empty()
                    && attach.skills.is_empty()
                    && !close_only =>
            {
                close_only = true;
            }
            "--agent" => agent_id = args.next(),
            "--cwd" => cwd = args.next(),
            "--text" => text = args.next(),
            "--mcp" => {
                let path = args.next().ok_or("请提供 --mcp 的文件")?;
                attach::push_mcp_file(&mut attach, Path::new(&path))?;
            }
            "--skill" => {
                let path = args.next().ok_or("请提供 --skill 的目录")?;
                attach::push_skill(&mut attach, Path::new(&path))?;
            }
            other => return Err(format!("未知参数 {other}")),
        }
    }
    let agent_id = agent_id.ok_or("请提供 --agent")?.trim().to_string();
    if agent_id.is_empty() {
        return Err("请提供 --agent".into());
    }
    let config = crate::config::load()?;
    let client = crate::api::Client::new(config.server, config.token);
    if close_only {
        if !attach.mcp_servers.is_empty() || !attach.skills.is_empty() {
            return Err("关闭连接时不能带 skill 或 MCP".into());
        }
        let state = client.acp_state(&agent_id)?;
        client.record_acp(&agent_id, state.session_id.as_deref(), 0)?;
        println!("已把连接数记为 0。如果刚才那次还开着，请在那边输入 /close。");
        return Ok(());
    }
    let state = client.acp_state(&agent_id)?;
    if state.connection_count != 0 {
        return Err("这个智能体已经有 ACP 连接。若上次进程已经退出，先执行 goosefs-agent acp close --agent <id>".into());
    }
    let cwd = match cwd {
        Some(value) => PathBuf::from(value),
        None => crate::config::work_root()?.join(format!("acp-{agent_id}")),
    };
    fs::create_dir_all(&cwd).map_err(|err| format!("准备工作目录失败: {err}"))?;
    let agent_for_record = agent_id.clone();
    let server = client_server(&client);
    let token = client_token(&client);
    let pool = Pool::new(
        MAX_CONNECTIONS,
        Box::new(move |id, session_id, count| {
            if id != agent_for_record {
                return Ok(());
            }
            crate::api::Client::new(server.clone(), token.clone()).record_acp(id, session_id, count)
        }),
        Box::new(|_provider, cwd| launch_codebuddy(cwd)),
    );
    let mut host = CliHost;
    let session_id = pool.connect(&agent_id, "codebuddy", &cwd, state.session_id.as_deref(), &attach, &mut host)?;
    println!("已接入，会话 {session_id}。输入一句开始，/close 结束。需要授权时输入 allow 或 reject。");
    if !attach.mcp_servers.is_empty() || !attach.skills.is_empty() {
        let mcp_names: Vec<&str> = attach.mcp_servers.iter().map(|server| server.name()).collect();
        let skill_names: Vec<&str> = attach.skills.iter().map(|skill| skill.name.as_str()).collect();
        println!(
            "这一路的 MCP：{}。这一路的 skill：{}。",
            join_names(&mcp_names),
            join_names(&skill_names)
        );
    }
    if let Some(text) = text {
        speak(&pool, &agent_id, &text, &mut host)?;
    }
    let stdin = io::stdin();
    loop {
        let mut line = String::new();
        let read = stdin.lock().read_line(&mut line).map_err(|err| err.to_string())?;
        if read == 0 {
            break;
        }
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if line == "/close" {
            break;
        }
        speak(&pool, &agent_id, line, &mut host)?;
    }
    pool.close(&agent_id)?;
    println!("已关闭。会话编号仍留在这个智能体上。");
    Ok(())
}

fn join_names(names: &[&str]) -> String {
    if names.is_empty() {
        "无".into()
    } else {
        names.join("、")
    }
}

/// 答疑的一轮。拉起 codebuddy --acp，有旧编号就装回，打完这一句就关掉。编号留在智能体上。
pub fn chat_attach_with_mounts(
    mut attach: SessionAttach,
    skill_dirs: &[PathBuf],
    mcp_file: Option<&Path>,
) -> Result<SessionAttach, String> {
    if let Some(path) = mcp_file {
        attach::push_chat_mcp_file(&mut attach, path)?;
    }
    for dir in skill_dirs {
        attach::push_skill(&mut attach, dir)?;
    }
    Ok(attach)
}

pub fn chat_mcp_attach(command: &str, base: &str, token: &str) -> SessionAttach {
    let mut attach = SessionAttach::default();
    attach.mcp_servers.push(McpServer::Stdio {
        name: "goosefs".into(),
        command: command.to_string(),
        args: vec!["api-mcp".into()],
        env: vec![
            EnvPair {
                name: "GOOSEFS_API_BASE".into(),
                value: base.to_string(),
            },
            EnvPair {
                name: "GOOSEFS_API_CREDENTIAL".into(),
                value: token.to_string(),
            },
        ],
    });
    attach
}

pub fn run_chat_turn(
    agent_id: &str,
    cwd: &Path,
    session_id: Option<&str>,
    prompt: &str,
    images: &[PromptImage],
    attach: &SessionAttach,
    record: Recorder,
    launch: Launcher,
    report: impl FnMut(Update),
) -> Result<String, String> {
    let pool = Pool::new(MAX_CONNECTIONS, record, launch);
    run_chat_turn_on_pool(&pool, agent_id, "codebuddy", cwd, session_id, prompt, images, attach, report)
}

pub fn run_chat_turn_on_pool(
    pool: &Pool,
    agent_id: &str,
    provider: &str,
    cwd: &Path,
    session_id: Option<&str>,
    prompt: &str,
    images: &[PromptImage],
    attach: &SessionAttach,
    report: impl FnMut(Update),
) -> Result<String, String> {
    let mut host = ChatHost {
        reply: String::new(),
        report,
        prompting: false,
    };
    let existing = session_id.map(str::trim).filter(|value| !value.is_empty());
    if let Err(err) = pool.connect(agent_id, provider, cwd, existing, attach, &mut host) {
        if existing.is_none() {
            return Err(err);
        }
        pool.connect(agent_id, provider, cwd, None, attach, &mut host)?;
    }
    host.prompting = true;
    let prompted = pool.prompt_with_images(agent_id, prompt, images, &mut host);
    let reply = std::mem::take(&mut host.reply);
    pool.close(agent_id)?;
    prompted?;
    Ok(reply)
}

struct ChatHost<F> {
    reply: String,
    report: F,
    prompting: bool,
}

impl<F: FnMut(Update)> Host for ChatHost<F> {
    fn on_update(&mut self, update: Update) {
        // session/load replays conversation history before the live prompt.
        if !self.prompting {
            return;
        }
        if let Update::Text(text) = &update {
            self.reply.push_str(text);
        }
        (self.report)(update);
    }

    fn on_permission(&mut self, _request: &PermissionRequest) -> PermissionAnswer {
        PermissionAnswer::AllowOnce
    }
}

fn speak(pool: &Pool, agent_id: &str, text: &str, host: &mut CliHost) -> Result<(), String> {
    match pool.prompt(agent_id, text, host) {
        Ok(reason) => {
            println!("{}", stop_label(&reason));
            Ok(())
        }
        Err(err) => Err(err),
    }
}

fn stop_label(reason: &str) -> String {
    match reason {
        "end_turn" => "这一轮结束".into(),
        "cancelled" => "这一轮已取消".into(),
        "max_tokens" => "这一轮达到长度上限".into(),
        "refusal" => "这一轮被拒绝".into(),
        other => format!("这一轮结束（{other}）"),
    }
}

struct CliHost;

impl Host for CliHost {
    fn on_update(&mut self, update: Update) {
        match update {
            Update::Thought(text) => println!("思考 {text}"),
            Update::Text(text) => println!("{text}"),
            Update::Tool { title, status } => {
                if status.is_empty() {
                    println!("工具 {title}");
                } else {
                    println!("工具 {title} {status}");
                }
            }
            Update::ToolResult { status, output } => {
                if output.is_empty() {
                    println!("结果 {status}");
                } else {
                    println!("结果 {status} {output}");
                }
            }
        }
    }

    fn on_permission(&mut self, request: &PermissionRequest) -> PermissionAnswer {
        println!("需要授权：{}（{}）", request.title, request.tool);
        for option in &request.options {
            println!("  {} {}", option.name, option.kind);
        }
        println!("输入 allow 或 reject");
        let _ = io::stdout().flush();
        let mut line = String::new();
        if io::stdin().read_line(&mut line).is_err() {
            return PermissionAnswer::RejectOnce;
        }
        if line.trim() == "allow" {
            PermissionAnswer::AllowOnce
        } else {
            PermissionAnswer::RejectOnce
        }
    }
}

fn client_server(client: &crate::api::Client) -> String {
    client.server.clone()
}

fn client_token(client: &crate::api::Client) -> String {
    client.token.clone()
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;
    use std::path::Path;
    use std::sync::mpsc;
    use std::time::Duration;

    use serde_json::json;

    use super::link::{PermissionAnswer, PermissionRequest, Update};
    use super::protocol::{self, Incoming};
    use super::*;

    struct ScriptHost {
        answer: PermissionAnswer,
        updates: Vec<String>,
    }

    impl Host for ScriptHost {
        fn on_update(&mut self, update: Update) {
            let label = match update {
                Update::Thought(text) => format!("thought:{text}"),
                Update::Text(text) => format!("text:{text}"),
                Update::Tool { title, .. } => format!("tool:{title}"),
                Update::ToolResult { output, .. } => format!("result:{output}"),
            };
            self.updates.push(label);
        }

        fn on_permission(&mut self, _request: &PermissionRequest) -> PermissionAnswer {
            self.answer
        }
    }

    fn pair() -> (UnixStream, Opened) {
        let (peer, host) = UnixStream::pair().unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        peer.set_write_timeout(Some(Duration::from_secs(2))).unwrap();
        let reader = host.try_clone().unwrap();
        let shutdown = host.try_clone().unwrap();
        let opened = Opened {
            reader: BufReader::new(Box::new(reader)),
            writer: Box::new(host),
            stop: Arc::new(move || {
                let _ = shutdown.shutdown(std::net::Shutdown::Both);
            }),
        };
        (peer, opened)
    }

    fn read_msg(reader: &mut impl BufRead) -> Incoming {
        let mut line = String::new();
        let read = reader.read_line(&mut line).unwrap();
        assert!(read > 0, "peer 提前断开: {line}");
        protocol::parse(line.trim()).unwrap()
    }

    fn write_frame(stream: &mut UnixStream, frame: &str) {
        stream.write_all(frame.as_bytes()).unwrap();
        stream.flush().unwrap();
    }

    struct Peer {
        stream: UnixStream,
        reader: BufReader<UnixStream>,
    }

    impl Peer {
        fn new(stream: UnixStream) -> Self {
            let reader = BufReader::new(stream.try_clone().unwrap());
            Self { stream, reader }
        }

        fn next(&mut self) -> Incoming {
            read_msg(&mut self.reader)
        }

        fn send(&mut self, frame: &str) {
            write_frame(&mut self.stream, frame);
        }
    }

    fn serve_turn(peer: UnixStream, load_id: Option<&str>, allow_option: &str) {
        let mut peer = Peer::new(peer);
        match peer.next() {
            Incoming::Request { id, method, .. } => {
                assert_eq!(method, "initialize");
                peer.send(&protocol::response(&id, json!({"protocolVersion": 1})));
            }
            other => panic!("expected initialize, got {other:?}"),
        }
        match peer.next() {
            Incoming::Request { id, method, params } => {
                if let Some(load_id) = load_id {
                    assert_eq!(method, "session/load");
                    assert_eq!(params["sessionId"], load_id);
                } else {
                    assert_eq!(method, "session/new");
                }
                peer.send(&protocol::response(
                    &id,
                    json!({"sessionId": load_id.unwrap_or("sess-1")}),
                ));
            }
            other => panic!("expected session, got {other:?}"),
        }
        match peer.next() {
            Incoming::Request { id, method, .. } => {
                assert_eq!(method, "session/prompt");
                peer.send(&protocol::note(
                    "session/update",
                    json!({"sessionId": "sess-1", "update": {
                        "sessionUpdate": "agent_thought_chunk",
                        "content": { "type": "text", "text": "先看目录" }
                    }}),
                ));
                peer.send(&protocol::request(
                    90,
                    "session/request_permission",
                    json!({
                        "toolCall": { "toolCallId": "t1", "title": "pwd", "kind": "execute" },
                        "options": [
                            { "optionId": allow_option, "name": "允许", "kind": "allow_once" },
                            { "optionId": "no", "name": "拒绝", "kind": "reject_once" }
                        ]
                    }),
                ));
                match peer.next() {
                    Incoming::Response { id, result } => {
                        assert_eq!(id, json!(90));
                        assert_eq!(result["outcome"]["optionId"], allow_option);
                    }
                    other => panic!("expected permission response, got {other:?}"),
                }
                peer.send(&protocol::note(
                    "session/update",
                    json!({"update": {
                        "sessionUpdate": "tool_call",
                        "toolCallId": "t1",
                        "title": "pwd",
                        "status": "completed"
                    }}),
                ));
                peer.send(&protocol::response(&id, json!({"stopReason": "end_turn"})));
            }
            other => panic!("expected prompt, got {other:?}"),
        }
    }

    fn recorder() -> (Arc<Mutex<Vec<(String, Option<String>, u64)>>>, Recorder) {
        let records = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&records);
        let record: Recorder = Box::new(move |agent, session, count| {
            kept.lock().unwrap().push((agent.to_string(), session.map(str::to_string), count));
            Ok(())
        });
        (records, record)
    }

    #[test]
    fn connect_prompt_and_close_record_one_session() {
        let (tx, rx) = mpsc::channel();
        let (records, record) = recorder();
        let pool = Pool::new(
            1,
            record,
            Box::new(move |_provider, _cwd| {
                let (peer, opened) = pair();
                tx.send(peer).map_err(|err| err.to_string())?;
                Ok(opened)
            }),
        );
        let agent = "agent-a";
        std::thread::spawn(move || {
            let peer = rx.recv().unwrap();
            serve_turn(peer, None, "yes");
        });
        let mut host = ScriptHost {
            answer: PermissionAnswer::AllowOnce,
            updates: Vec::new(),
        };
        let session = pool
            .connect(agent, "codebuddy", Path::new("/tmp"), None, &SessionAttach::default(), &mut host)
            .unwrap();
        assert_eq!(session, "sess-1");
        let reason = pool.prompt(agent, "看一下当前目录", &mut host).unwrap();
        assert_eq!(reason, "end_turn");
        assert_eq!(host.updates, vec!["thought:先看目录".to_string(), "tool:pwd".to_string()]);
        pool.close(agent).unwrap();
        let saved = records.lock().unwrap().clone();
        assert_eq!(
            saved,
            vec![
                ("agent-a".into(), Some("sess-1".into()), 1),
                ("agent-a".into(), Some("sess-1".into()), 0),
            ]
        );
        let err = pool.prompt(agent, "再来一次", &mut host).unwrap_err();
        assert_eq!(err, "这个智能体还没有 ACP 连接");
    }

    #[test]
    fn second_agent_waits_when_the_pool_is_full_and_load_reuses_the_session() {
        let (tx, rx) = mpsc::channel();
        let (_records, record) = recorder();
        let pool = Pool::new(
            1,
            record,
            Box::new(move |_provider, _cwd| {
                let (peer, opened) = pair();
                tx.send(peer).map_err(|err| err.to_string())?;
                Ok(opened)
            }),
        );
        std::thread::spawn(move || {
            let peer = rx.recv_timeout(Duration::from_secs(2)).unwrap();
            let mut peer = Peer::new(peer);
            match peer.next() {
                Incoming::Request { id, method, .. } => {
                    assert_eq!(method, "initialize");
                    peer.send(&protocol::response(&id, json!({"protocolVersion": 1})));
                }
                other => panic!("unexpected {other:?}"),
            }
            match peer.next() {
                Incoming::Request { id, method, params } => {
                    assert_eq!(method, "session/load");
                    assert_eq!(params["sessionId"], "sess-keep");
                    peer.send(&protocol::response(&id, json!({"sessionId": "sess-keep"})));
                }
                other => panic!("unexpected {other:?}"),
            }
            let _ = peer.next();
        });
        let mut host = ScriptHost {
            answer: PermissionAnswer::RejectOnce,
            updates: Vec::new(),
        };
        let session = pool
            .connect(
                "agent-a",
                "codebuddy",
                Path::new("/tmp"),
                Some("sess-keep"),
                &SessionAttach::default(),
                &mut host,
            )
            .unwrap();
        assert_eq!(session, "sess-keep");
        let err = pool
            .connect("agent-b", "codebuddy", Path::new("/tmp"), None, &SessionAttach::default(), &mut host)
            .unwrap_err();
        assert_eq!(err, "ACP 连接已满");
        let err = pool
            .connect(
                "agent-a",
                "codebuddy",
                Path::new("/tmp"),
                Some("sess-keep"),
                &SessionAttach::default(),
                &mut host,
            )
            .unwrap_err();
        assert_eq!(err, "这个智能体已经有 ACP 连接");
        pool.close("agent-a").unwrap();
    }

    #[test]
    fn close_sends_cancel_before_the_process_stops() {
        let (tx, rx) = mpsc::channel();
        let (_records, record) = recorder();
        let pool = Pool::new(
            4,
            record,
            Box::new(move |_provider, _cwd| {
                let (peer, opened) = pair();
                tx.send(peer).map_err(|err| err.to_string())?;
                Ok(opened)
            }),
        );
        let handle = std::thread::spawn(move || {
            let peer = rx.recv().unwrap();
            let mut peer = Peer::new(peer);
            if let Incoming::Request { id, .. } = peer.next() {
                peer.send(&protocol::response(&id, json!({"protocolVersion": 1})));
            }
            if let Incoming::Request { id, .. } = peer.next() {
                peer.send(&protocol::response(&id, json!({"sessionId": "sess-1"})));
            }
            match peer.next() {
                Incoming::Note { method, params } => {
                    assert_eq!(method, "session/cancel");
                    assert_eq!(params["sessionId"], "sess-1");
                }
                other => panic!("expected cancel, got {other:?}"),
            }
        });
        let mut host = ScriptHost {
            answer: PermissionAnswer::RejectOnce,
            updates: Vec::new(),
        };
        pool.connect("agent-a", "codebuddy", Path::new("/tmp"), None, &SessionAttach::default(), &mut host)
            .unwrap();
        pool.close("agent-a").unwrap();
        handle.join().unwrap();
    }

    #[test]
    fn chat_turn_loads_the_old_session_and_keeps_the_reply() {
        let (tx, rx) = mpsc::channel();
        let (records, record) = recorder();
        let handle = std::thread::spawn(move || {
            let mut peer = Peer::new(rx.recv().unwrap());
            match peer.next() {
                Incoming::Request { id, method, .. } => {
                    assert_eq!(method, "initialize");
                    peer.send(&protocol::response(&id, json!({"protocolVersion": 1})));
                }
                other => panic!("expected initialize, got {other:?}"),
            }
            match peer.next() {
                Incoming::Request { id, method, params } => {
                    assert_eq!(method, "session/load");
                    assert_eq!(params["sessionId"], "sess-keep");
                    assert!(params.get("_meta").is_none());
                    peer.send(&protocol::note(
                        "session/update",
                        json!({"sessionId": "sess-keep", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "旧回复"}}}),
                    ));
                    peer.send(&protocol::response(&id, json!({})));
                }
                other => panic!("expected load, got {other:?}"),
            }
            match peer.next() {
                Incoming::Request { id, method, params } => {
                    assert_eq!(method, "session/prompt");
                    assert_eq!(params["prompt"][0]["text"], "你好");
                    peer.send(&protocol::note(
                        "session/update",
                        json!({"sessionId": "sess-keep", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "好的"}}}),
                    ));
                    peer.send(&protocol::response(&id, json!({"stopReason": "end_turn"})));
                }
                other => panic!("expected prompt, got {other:?}"),
            }
            match peer.next() {
                Incoming::Note { method, params } => {
                    assert_eq!(method, "session/cancel");
                    assert_eq!(params["sessionId"], "sess-keep");
                }
                other => panic!("expected cancel, got {other:?}"),
            }
        });
        let mut seen = Vec::new();
        let reply = run_chat_turn(
            "agent-a",
            Path::new("/tmp"),
            Some("sess-keep"),
            "你好",
            &[],
            &SessionAttach::default(),
            record,
            Box::new(move |_provider, _cwd| {
                let (peer, opened) = pair();
                tx.send(peer).map_err(|err| err.to_string())?;
                Ok(opened)
            }),
            |update| seen.push(update),
        )
        .unwrap();
        assert_eq!(reply, "好的");
        assert!(matches!(seen.as_slice(), [Update::Text(text)] if text == "好的"));
        handle.join().unwrap();
        let saved = records.lock().unwrap();
        assert_eq!(saved.len(), 2);
        assert_eq!(saved[0].1.as_deref(), Some("sess-keep"));
        assert_eq!(saved[0].2, 1);
        assert_eq!(saved[1].2, 0);
    }

    #[test]
    fn chat_attach_puts_the_token_only_in_the_mcp_env() {
        let token = "gfs_secret";
        let attach = chat_mcp_attach("/usr/bin/goosefs-agent", "http://127.0.0.1:8787", token);
        let (_method, params) = attach::session_params("/tmp/chat", None, &attach);
        let server = &params["mcpServers"][0];
        assert_eq!(server["name"], "goosefs");
        assert_eq!(server["args"][0], "api-mcp");
        assert_eq!(server["env"][1]["name"], "GOOSEFS_API_CREDENTIAL");
        assert_eq!(server["env"][1]["value"], token);
        assert!(!params["cwd"].as_str().unwrap_or("").contains(token));
        assert!(params.get("prompt").is_none());
    }

    #[test]
    fn mounted_goosefs_keeps_the_builtin_server_under_an_alias() {
        let root = std::env::temp_dir().join(format!("goosefs-attach-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let skill = root.join("记事");
        fs::create_dir_all(&skill).unwrap();
        fs::write(skill.join("SKILL.md"), "hello").unwrap();
        let mcp = root.join("mcp.json");
        fs::write(
            &mcp,
            r#"{"mcpServers":{"goosefs":{"type":"stdio","command":"/bin/mounted","args":[],"env":{}},"other":{"type":"stdio","command":"/bin/other","args":[],"env":{}}}}"#,
        )
        .unwrap();
        let builtin = chat_mcp_attach("/usr/bin/goosefs-agent", "http://127.0.0.1:8787", "gfs_secret");
        let attach = chat_attach_with_mounts(builtin, &[skill], Some(&mcp)).unwrap();
        let (_method, params) = attach::session_params("/tmp/chat", None, &attach);
        let servers = params["mcpServers"].as_array().unwrap();
        let goosefs: Vec<_> = servers.iter().filter(|server| server["name"] == "goosefs").collect();
        assert_eq!(goosefs.len(), 1);
        assert_eq!(goosefs[0]["command"], "/bin/mounted");
        assert_eq!(servers[0]["name"], "goosefs-workbench");
        assert_eq!(servers[0]["command"], "/usr/bin/goosefs-agent");
        assert!(servers.iter().any(|server| server["name"] == "other"));
        assert_eq!(params["_meta"]["goosefs"]["skills"][0]["name"], "记事");
        let _ = fs::remove_dir_all(&root);
    }

}
