mod acp;
mod api;
mod api_mcp;
mod config;
mod daemon;
mod mounts;
mod probe;
mod runner;
mod squad_fs;

use std::fs;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

fn main() {
    let mut args = std::env::args().skip(1);
    let command = args.next().unwrap_or_else(|| "help".into());
    let result = match command.as_str() {
        "login" => cmd_login(args),
        "start" => cmd_start(args),
        "status" => cmd_status(),
        "stop" => cmd_stop(),
        "acp" => acp::run(args),
        "api-mcp" => api_mcp::run(),
        "help" | "--help" | "-h" => {
            print_usage();
            Ok(())
        }
        other => Err(format!("未知命令 {other}")),
    };
    if let Err(err) = result {
        eprintln!("{err}");
        std::process::exit(1);
    }
}

fn print_usage() {
    println!(
        "用法:\n  \
         goosefs-agent login --server http://127.0.0.1:8787\n  \
         goosefs-agent login --server http://127.0.0.1:8787 --token gfs_...\n  \
         goosefs-agent start [--foreground]\n  \
         goosefs-agent status\n  \
         goosefs-agent stop\n  \
         goosefs-agent acp --agent <智能体 id> [--cwd 目录] [--text 第一句] [--mcp 配置.json] [--skill 目录]\n  \
         goosefs-agent acp close --agent <智能体 id>\n  \
         goosefs-agent api-mcp"
    );
}

fn cmd_login(args: impl Iterator<Item = String>) -> Result<(), String> {
    let mut server = None;
    let mut account = None;
    let mut password = None;
    let mut token = None;
    let mut args = args.peekable();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--server" => server = args.next(),
            "--account" => account = args.next(),
            "--password" => password = args.next(),
            "--token" => token = args.next(),
            other => return Err(format!("未知参数 {other}")),
        }
    }
    let server = config::trim_server(&server.ok_or("请提供 --server")?)?;
    let existing = config::load().ok();
    let daemon_id = config::daemon_id_or_new(existing.as_ref().map(|row| row.daemon_id.clone()))?;
    let token = if let Some(token) = token {
        let token = token.trim().to_string();
        if !token.starts_with("gfs_") {
            return Err("令牌要以 gfs_ 开头".into());
        }
        token
    } else if account.is_some() || password.is_some() {
        let account = account.ok_or("请提供 --account")?;
        let password = password.ok_or("请提供 --password")?;
        let session = api::Client::login(&server, account.trim(), &password)?;
        api::Client::issue_daemon_token(&server, &session)?
    } else {
        api::Client::machine_login(&server)?
    };
    config::save(&config::Config {
        server: server.clone(),
        token,
        daemon_id,
        max_acp: existing.as_ref().map(|row| row.acp_limit()).unwrap_or(8),
        work_root: existing.as_ref().and_then(|row| row.work_root.clone()),
    })?;
    println!("已登录 {server}，配置写在 ~/.goosefs-agent/config.json");
    Ok(())
}

fn cmd_start(args: impl Iterator<Item = String>) -> Result<(), String> {
    let mut foreground = false;
    for arg in args {
        if arg == "--foreground" {
            foreground = true;
        } else {
            return Err(format!("未知参数 {arg}"));
        }
    }
    let config = config::load()?;
    config::ensure_dir()?;
    config::ensure_work_root()?;
    if foreground {
        fs::write(config::pid_path()?, std::process::id().to_string()).map_err(|err| err.to_string())?;
        let result = daemon::run(config);
        let _ = fs::remove_file(config::pid_path()?);
        return result;
    }
    if pid_alive()?.is_some() {
        return Err("本机进程已经在运行。先执行 goosefs-agent stop".into());
    }
    let log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(config::log_path()?)
        .map_err(|err| err.to_string())?;
    let child = Command::new(std::env::current_exe().map_err(|err| err.to_string())?)
        .arg("start")
        .arg("--foreground")
        .stdin(Stdio::null())
        .stdout(Stdio::from(log.try_clone().map_err(|err| err.to_string())?))
        .stderr(Stdio::from(log))
        .process_group(0)
        .spawn()
        .map_err(|err| format!("启动失败: {err}"))?;
    fs::write(config::pid_path()?, child.id().to_string()).map_err(|err| err.to_string())?;
    println!("已在后台启动，pid {}", child.id());
    Ok(())
}

fn cmd_status() -> Result<(), String> {
    let config = config::load().ok();
    match pid_alive()? {
        Some(pid) => println!("进程：运行中（pid {pid}）"),
        None => println!("进程：未运行"),
    }
    if let Some(config) = &config {
        println!("服务器：{}", config.server);
    } else {
        println!("服务器：尚未登录");
    }
    let status_path = config::status_path()?;
    if let Ok(text) = fs::read_to_string(&status_path) {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
            let providers = value["providers"]
                .as_array()
                .map(|rows| {
                    rows.iter()
                        .filter_map(|row| row.as_str())
                        .collect::<Vec<_>>()
                        .join("、")
                })
                .filter(|text| !text.is_empty())
                .unwrap_or_else(|| "无".into());
            println!("运行时：{providers}");
            match value["lastHeartbeat"].as_str() {
                Some(stamp) => println!("最后心跳：{stamp}"),
                None => println!("最后心跳：还没有"),
            }
            return Ok(());
        }
    }
    println!("运行时：尚未注册");
    Ok(())
}

fn cmd_stop() -> Result<(), String> {
    let Some(pid) = read_pid()? else {
        println!("本机进程没有在运行");
        return Ok(());
    };
    if !process_exists(pid) {
        let _ = fs::remove_file(config::pid_path()?);
        println!("本机进程没有在运行");
        return Ok(());
    }
    let _ = Command::new("kill").arg(pid.to_string()).status();
    for _ in 0..20 {
        if !process_exists(pid) {
            let _ = fs::remove_file(config::pid_path()?);
            println!("已停止");
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let _ = Command::new("kill").args(["-9", &pid.to_string()]).status();
    let _ = fs::remove_file(config::pid_path()?);
    println!("已停止");
    Ok(())
}

fn pid_alive() -> Result<Option<u32>, String> {
    let Some(pid) = read_pid()? else {
        return Ok(None);
    };
    if process_exists(pid) {
        Ok(Some(pid))
    } else {
        Ok(None)
    }
}

fn read_pid() -> Result<Option<u32>, String> {
    let path = config::pid_path()?;
    let Ok(text) = fs::read_to_string(path) else {
        return Ok(None);
    };
    Ok(text.trim().parse::<u32>().ok())
}

fn process_exists(pid: u32) -> bool {
    std::path::Path::new(&format!("/proc/{pid}")).is_dir()
}
