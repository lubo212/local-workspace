use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub struct FoundCli {
    pub provider: String,
    pub name: String,
    pub version: String,
    pub path: PathBuf,
}

const ALLOWLIST: &[(&str, &str)] = &[
    ("codebuddy", "codebuddy"),
    ("claude", "claude"),
    ("cursor-agent", "cursor-agent"),
    ("grok", "grok"),
    ("tcodex", "tcodex"),
];

pub fn probe() -> Vec<FoundCli> {
    ALLOWLIST
        .iter()
        .filter_map(|(provider, bin)| probe_one(provider, bin))
        .collect()
}

fn probe_one(provider: &str, bin: &str) -> Option<FoundCli> {
    let path = which(bin)?;
    let version = read_version(&path)?;
    Some(FoundCli {
        provider: provider.to_string(),
        name: bin.to_string(),
        version,
        path,
    })
}

pub fn which(bin: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(bin);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn read_version(path: &Path) -> Option<String> {
    let mut child = Command::new(path)
        .arg("--version")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let started = Instant::now();
    let status = loop {
        if started.elapsed() > Duration::from_secs(5) {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => return None,
        }
    };
    if !status.success() {
        return None;
    }
    let mut text = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = std::io::Read::read_to_string(&mut stdout, &mut text);
    }
    if text.trim().is_empty() {
        if let Some(mut stderr) = child.stderr.take() {
            let _ = std::io::Read::read_to_string(&mut stderr, &mut text);
        }
    }
    let line = text.lines().find(|line| !line.trim().is_empty())?.trim();
    let version = line.chars().take(80).collect::<String>();
    if version.is_empty() {
        None
    } else {
        Some(version)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn finds_codebuddy_and_skips_failures() {
        let dir = std::env::temp_dir().join(format!("gfs-probe-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let bin = dir.join("codebuddy");
        fs::write(&bin, "#!/bin/sh\necho codebuddy 9.9.9\n").unwrap();
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
        let broken = dir.join("claude");
        fs::write(&broken, "#!/bin/sh\nexit 1\n").unwrap();
        fs::set_permissions(&broken, fs::Permissions::from_mode(0o755)).unwrap();
        let tcodex = dir.join("tcodex");
        fs::write(&tcodex, "#!/bin/sh\necho @tencent/tcodex 0.1.8\n").unwrap();
        fs::set_permissions(&tcodex, fs::Permissions::from_mode(0o755)).unwrap();
        let previous = std::env::var_os("PATH");
        std::env::set_var("PATH", &dir);
        let found = probe();
        match previous {
            Some(value) => std::env::set_var("PATH", value),
            None => std::env::remove_var("PATH"),
        }
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].provider, "codebuddy");
        assert!(found[0].version.contains("9.9.9"));
        assert_eq!(found[1].provider, "tcodex");
        assert!(found[1].version.contains("0.1.8"));
        let _ = fs::remove_dir_all(&dir);
    }
}
