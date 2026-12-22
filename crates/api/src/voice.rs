//! 语音听写与纠偏热词。令牌只从服务器环境或服务器文件读取，不进仓库、不进浏览器。

use std::collections::HashSet;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;
use uuid::Uuid;

use crate::error::Fail;
use crate::time::now_iso;

pub const MODEL: &str = "HY-ASR-3-Stream";
pub const MAX_SECONDS: u32 = 60;
const SAMPLE_RATE: u32 = 16_000;
const BYTES_PER_SAMPLE: usize = 2;
const MAX_PCM_BYTES: usize = (SAMPLE_RATE as usize) * BYTES_PER_SAMPLE * (MAX_SECONDS as usize);
const FRAME_BYTES: usize = 3200;
const DEFAULT_HTTP_BASE: &str = "http://api.taiji.woa.com";
const TOKEN_FILE: &str = "/root/working/sqlite/taiji.token";

const STOPWORDS: &[&str] = &[
    "的", "了", "是", "在", "我", "你", "他", "她", "它", "和", "与", "或", "就", "都", "也", "很",
    "吗", "呢", "吧", "啊", "哦", "嗯", "这", "那", "有", "没", "不", "把", "被", "让", "给", "对",
    "从", "到", "上", "下", "中", "一个", "我们", "你们", "他们", "这个", "那个", "什么", "怎么",
    "可以", "没有", "不是", "还是", "因为", "所以", "如果", "已经", "自己", "the", "a", "an", "is",
    "are", "was", "were", "to", "of", "in", "on", "for", "and", "or", "be",
];

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceStatus {
    pub configured: bool,
    pub model: &'static str,
    pub max_seconds: u32,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingWord {
    pub word: String,
    pub source_asr: String,
    pub source_final: String,
    pub source_surface: String,
    pub created_at: String,
}

pub fn ensure_schema(conn: &Connection) -> Result<(), Fail> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS voice_pending_hotwords (
            id TEXT PRIMARY KEY,
            word TEXT NOT NULL UNIQUE,
            source_asr TEXT NOT NULL,
            source_final TEXT NOT NULL,
            source_surface TEXT NOT NULL,
            created_at TEXT NOT NULL
        );",
    )
    .map_err(|err| Fail::internal(err.to_string()))
}

pub fn status() -> VoiceStatus {
    VoiceStatus {
        configured: taiji_token().is_some(),
        model: MODEL,
        max_seconds: MAX_SECONDS,
    }
}

pub async fn recognize_pcm(pcm: &[u8]) -> Result<String, Fail> {
    if pcm.is_empty() {
        return Err(Fail::bad("没有录到声音"));
    }
    if pcm.len() % 2 != 0 {
        return Err(Fail::bad("音频格式不合法"));
    }
    if pcm.len() > MAX_PCM_BYTES {
        return Err(Fail::bad("单次听写不能超过 60 秒"));
    }
    let token = taiji_token().ok_or_else(missing_token)?;
    match recognize_http(&token, pcm).await {
        Ok(text) => Ok(text),
        Err(http_err) => match recognize_ws(&token, pcm).await {
            Ok(text) => Ok(text),
            Err(_) => Err(http_err),
        },
    }
}

pub fn list_pending(conn: &Connection) -> Result<Vec<PendingWord>, Fail> {
    let mut stmt = conn
        .prepare(
            "SELECT word, source_asr, source_final, source_surface, created_at
             FROM voice_pending_hotwords ORDER BY created_at ASC, word ASC",
        )
        .map_err(|err| Fail::internal(err.to_string()))?;
    let rows = stmt
        .query_map([], |row| {
            Ok(PendingWord {
                word: row.get(0)?,
                source_asr: row.get(1)?,
                source_final: row.get(2)?,
                source_surface: row.get(3)?,
                created_at: row.get(4)?,
            })
        })
        .map_err(|err| Fail::internal(err.to_string()))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|err| Fail::internal(err.to_string()))?);
    }
    Ok(out)
}

pub async fn record_corrections(
    conn_words: HashSet<String>,
    asr_text: &str,
    final_text: &str,
    surface: &str,
) -> Result<Vec<String>, Fail> {
    normalize_surface(surface)?;
    let mut known = conn_words;
    if taiji_token().is_some() {
        if let Ok(cloud) = fetch_hotwords().await {
            known.extend(cloud);
        }
    }
    let mut added = Vec::new();
    for word in extract_corrections(asr_text, final_text) {
        if known.contains(&word) {
            continue;
        }
        known.insert(word.clone());
        added.push(word);
    }
    Ok(added)
}

pub fn insert_pending(
    conn: &Connection,
    words: &[String],
    asr_text: &str,
    final_text: &str,
    surface: &str,
) -> Result<(), Fail> {
    let surface = normalize_surface(surface)?;
    let now = now_iso();
    for word in words {
        conn.execute(
            "INSERT OR IGNORE INTO voice_pending_hotwords
             (id, word, source_asr, source_final, source_surface, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                Uuid::new_v4().to_string(),
                word,
                clip(asr_text, 500),
                clip(final_text, 500),
                surface,
                now
            ],
        )
        .map_err(|err| Fail::internal(err.to_string()))?;
    }
    Ok(())
}

pub fn pending_word_set(conn: &Connection) -> Result<HashSet<String>, Fail> {
    Ok(list_pending(conn)?
        .into_iter()
        .map(|item| item.word)
        .collect())
}

pub async fn cloud_hotwords() -> Result<Vec<String>, Fail> {
    fetch_hotwords().await
}

pub async fn commit_pending(conn_pending: Vec<String>) -> Result<(Vec<String>, usize), Fail> {
    if conn_pending.is_empty() {
        let cloud = fetch_hotwords().await?;
        return Ok((cloud, 0));
    }
    let mut cloud = fetch_hotwords().await?;
    let mut seen: HashSet<String> = cloud.iter().cloned().collect();
    let mut added = 0usize;
    for word in conn_pending {
        if seen.insert(word.clone()) {
            cloud.push(word);
            added += 1;
        }
    }
    set_hotwords(&cloud).await?;
    Ok((cloud, added))
}

pub fn clear_pending_words(conn: &Connection, words: &[String]) -> Result<(), Fail> {
    for word in words {
        conn.execute(
            "DELETE FROM voice_pending_hotwords WHERE word = ?1",
            params![word],
        )
        .map_err(|err| Fail::internal(err.to_string()))?;
    }
    Ok(())
}

pub fn extract_corrections(asr_text: &str, final_text: &str) -> Vec<String> {
    let asr = normalize_text(asr_text);
    let fin = normalize_text(final_text);
    if asr.is_empty() || fin.is_empty() || asr == fin {
        return Vec::new();
    }
    let left = tokenize(&asr);
    let right = tokenize(&fin);
    if left.is_empty() || right.is_empty() {
        return Vec::new();
    }
    if is_rewrite(&left, &right) {
        return Vec::new();
    }
    let ops = diff_ops(&left, &right);
    let mut words = Vec::new();
    let mut seen = HashSet::new();
    for op in ops {
        match op {
            DiffOp::Replace { right: span } => {
                if let Some(word) = expand_word(&right, span.0, span.1) {
                    if seen.insert(word.clone()) {
                        words.push(word);
                    }
                }
            }
            DiffOp::Insert { .. } | DiffOp::Delete => {}
        }
    }
    words
}

fn missing_token() -> Fail {
    Fail {
        status: 503,
        code: "unavailable",
        message: "语音识别还没有配置太极令牌".into(),
    }
}

fn normalize_surface(surface: &str) -> Result<&'static str, Fail> {
    match surface.trim() {
        "chat" => Ok("chat"),
        "draft" => Ok("draft"),
        "project" => Ok("project"),
        "squad" => Ok("squad"),
        _ => Err(Fail::bad("来源不合法")),
    }
}

fn clip(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

fn normalize_text(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn tokenize(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut latin = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            latin.push(ch);
            continue;
        }
        if !latin.is_empty() {
            tokens.push(latin.clone());
            latin.clear();
        }
        if is_cjk(ch) {
            tokens.push(ch.to_string());
        }
    }
    if !latin.is_empty() {
        tokens.push(latin);
    }
    tokens
}

fn is_cjk(ch: char) -> bool {
    matches!(ch,
        '\u{4E00}'..='\u{9FFF}'
        | '\u{3400}'..='\u{4DBF}'
        | '\u{F900}'..='\u{FAFF}'
    )
}

fn is_cjk_token(token: &str) -> bool {
    let mut chars = token.chars();
    matches!((chars.next(), chars.next()), (Some(ch), None) if is_cjk(ch))
}

fn is_rewrite(left: &[String], right: &[String]) -> bool {
    if left.len() < 8 || right.len() < 8 {
        return false;
    }
    let lcs = lcs_len(left, right);
    let max_len = left.len().max(right.len());
    max_len > 0 && (lcs * 100) / max_len < 45
}

fn lcs_len(left: &[String], right: &[String]) -> usize {
    let mut prev = vec![0usize; right.len() + 1];
    let mut curr = vec![0usize; right.len() + 1];
    for a in left {
        for (j, b) in right.iter().enumerate() {
            curr[j + 1] = if a == b {
                prev[j] + 1
            } else {
                curr[j].max(prev[j + 1])
            };
        }
        std::mem::swap(&mut prev, &mut curr);
        curr.fill(0);
    }
    prev[right.len()]
}

#[derive(Debug)]
enum DiffOp {
    Replace { right: (usize, usize) },
    Insert,
    Delete,
}

fn diff_ops(left: &[String], right: &[String]) -> Vec<DiffOp> {
    let n = left.len();
    let m = right.len();
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for i in 0..n {
        for j in 0..m {
            dp[i + 1][j + 1] = if left[i] == right[j] {
                dp[i][j] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let mut i = n;
    let mut j = m;
    let mut rev = Vec::new();
    while i > 0 || j > 0 {
        if i > 0 && j > 0 && left[i - 1] == right[j - 1] {
            i -= 1;
            j -= 1;
            rev.push(Align::Eq);
        } else if j > 0 && (i == 0 || dp[i][j - 1] >= dp[i - 1][j]) {
            j -= 1;
            rev.push(Align::Ins);
        } else {
            i -= 1;
            rev.push(Align::Del);
        }
    }
    rev.reverse();
    let mut ops = Vec::new();
    let mut idx = 0;
    let mut right_pos = 0usize;
    while idx < rev.len() {
        match rev[idx] {
            Align::Eq => {
                right_pos += 1;
                idx += 1;
            }
            Align::Del | Align::Ins => {
                let start_j = right_pos;
                let mut saw_ins = false;
                let mut saw_del = false;
                while idx < rev.len() && !matches!(rev[idx], Align::Eq) {
                    match rev[idx] {
                        Align::Ins => {
                            saw_ins = true;
                            right_pos += 1;
                        }
                        Align::Del => saw_del = true,
                        Align::Eq => {}
                    }
                    idx += 1;
                }
                if saw_ins && saw_del {
                    ops.push(DiffOp::Replace {
                        right: (start_j, right_pos),
                    });
                } else if saw_ins {
                    ops.push(DiffOp::Insert);
                } else if saw_del {
                    ops.push(DiffOp::Delete);
                }
            }
        }
    }
    ops
}

#[derive(Clone, Copy)]
enum Align {
    Eq,
    Del,
    Ins,
}

fn expand_word(tokens: &[String], start: usize, end: usize) -> Option<String> {
    if start >= end || end > tokens.len() {
        return None;
    }
    let mut from = start;
    let mut to = end;
    let joined = join_tokens(&tokens[from..to]);
    if joined.chars().count() < 2 && tokens[from..to].iter().all(|item| is_cjk_token(item)) {
        if from > 0 && is_cjk_token(&tokens[from - 1]) {
            from -= 1;
        } else if to < tokens.len() && is_cjk_token(&tokens[to]) {
            to += 1;
        }
    }
    let word = join_tokens(&tokens[from..to]);
    accept_word(&word)
}

fn join_tokens(tokens: &[String]) -> String {
    let mut out = String::new();
    for token in tokens {
        if !out.is_empty() && !is_cjk_token(token) && !out.chars().last().map(is_cjk).unwrap_or(false)
        {
            out.push(' ');
        }
        out.push_str(token);
    }
    out
}

fn accept_word(word: &str) -> Option<String> {
    let trimmed = word.trim();
    let len = trimmed.chars().count();
    if !(2..=64).contains(&len) {
        return None;
    }
    if STOPWORDS.iter().any(|item| item.eq_ignore_ascii_case(trimmed)) {
        return None;
    }
    if trimmed.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    if trimmed.chars().any(|ch| ch.is_control()) {
        return None;
    }
    Some(trimmed.to_string())
}

fn taiji_token() -> Option<String> {
    for key in [
        "GOOSEFS_TAIJI_TOKEN",
        "TAIJI_API_KEY",
        "HUNYUAN_API_KEY",
        "TAIJI_TOKEN",
    ] {
        if let Ok(value) = std::env::var(key) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    if let Ok(path) = std::env::var("GOOSEFS_TAIJI_TOKEN_FILE") {
        if let Some(token) = read_token_file(&path) {
            return Some(token);
        }
    }
    read_token_file(TOKEN_FILE)
}

fn read_token_file(path: &str) -> Option<String> {
    let raw = std::fs::read_to_string(path).ok()?;
    for line in raw.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(value) = line.strip_prefix("GOOSEFS_TAIJI_TOKEN=") {
            let token = value.trim().trim_matches('"');
            if !token.is_empty() {
                return Some(token.to_string());
            }
        } else if !line.contains('=') {
            return Some(line.to_string());
        }
    }
    None
}

fn http_base() -> String {
    std::env::var("GOOSEFS_TAIJI_BASE")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_HTTP_BASE.to_string())
}

fn ws_base() -> String {
    let base = http_base();
    if let Some(rest) = base.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = base.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        format!("ws://{base}")
    }
}

async fn recognize_http(token: &str, pcm: &[u8]) -> Result<String, Fail> {
    let token = token.to_string();
    let pcm = pcm.to_vec();
    tokio::task::spawn_blocking(move || recognize_http_blocking(&token, &pcm))
        .await
        .map_err(|err| Fail::internal(err.to_string()))?
}

fn recognize_http_blocking(token: &str, pcm: &[u8]) -> Result<String, Fail> {
    let url = format!("{}/openapi/v1/mllm/asr/recognize", http_base());
    let body = json!({
        "request_id": Uuid::new_v4().to_string(),
        "model": MODEL,
        "audio": {
            "base64": base64::Engine::encode(&base64::engine::general_purpose::STANDARD, pcm),
            "format": "pcm",
            "sample_rate": 16000,
            "channel": 1
        },
        "context": { "type": "no_context" },
        "options": {
            "enable_hotword": true,
            "privacy_mode": true,
            "enable_audio_collection": false
        }
    });
    let response = ureq::post(&url)
        .set("Authorization", &format!("Bearer {token}"))
        .set("Content-Type", "application/json; charset=utf-8")
        .timeout(Duration::from_secs(60))
        .send_json(body)
        .map_err(map_ureq)?;
    let value: Value = response
        .into_json()
        .map_err(|err| Fail::internal(err.to_string()))?;
    parse_recognize_text(&value)
}

async fn recognize_ws(token: &str, pcm: &[u8]) -> Result<String, Fail> {
    let url = format!(
        "{}/ws/openapi/v1/mllm/asr/recognize?model={}",
        ws_base(),
        MODEL
    );
    let mut request = url
        .into_client_request()
        .map_err(|err| Fail::internal(err.to_string()))?;
    let header = HeaderValue::from_str(&format!("Bearer {token}"))
        .map_err(|_| Fail::internal("太极令牌无法写入请求头"))?;
    request.headers_mut().insert("Authorization", header);
    let (mut ws, _) = tokio_tungstenite::connect_async(request)
        .await
        .map_err(|err| Fail {
            status: 502,
            code: "bad_gateway",
            message: format!("语音识别连接失败：{err}"),
        })?;
    let voice_id = Uuid::new_v4().to_string();
    let start = json!({
        "event": "asr.start",
        "voice_id": voice_id,
        "model": MODEL,
        "audio": { "format": "pcm", "sample_rate": 16000, "channel": 1 },
        "context": { "type": "no_context" },
        "options": {
            "enable_hotword": true,
            "privacy_mode": true,
            "enable_audio_collection": false
        }
    });
    ws.send(Message::Text(start.to_string().into()))
        .await
        .map_err(|err| Fail::internal(err.to_string()))?;

    let mut started = false;
    let mut latest = String::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(90);
    loop {
        let remain = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remain.is_zero() {
            return Err(Fail {
                status: 504,
                code: "timeout",
                message: "语音识别超时".into(),
            });
        }
        let next = tokio::time::timeout(remain, ws.next())
            .await
            .map_err(|_| Fail {
                status: 504,
                code: "timeout",
                message: "语音识别超时".into(),
            })?;
        let Some(frame) = next else {
            break;
        };
        let frame = frame.map_err(|err| Fail::internal(err.to_string()))?;
        let Message::Text(text) = frame else {
            continue;
        };
        let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        match value.get("event").and_then(Value::as_str) {
            Some("asr.started") if !started => {
                started = true;
                for chunk in pcm.chunks(FRAME_BYTES) {
                    ws.send(Message::Binary(chunk.to_vec().into()))
                        .await
                        .map_err(|err| Fail::internal(err.to_string()))?;
                }
                ws.send(Message::Text(json!({ "event": "asr.end" }).to_string().into()))
                    .await
                    .map_err(|err| Fail::internal(err.to_string()))?;
            }
            Some("asr.result") => {
                if let Some(text) = value.pointer("/data/text").and_then(Value::as_str) {
                    latest = text.to_string();
                }
            }
            Some("asr.done") => {
                let code = value.get("code").and_then(Value::as_i64).unwrap_or(0);
                if code != 0 {
                    let message = value
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("语音识别失败");
                    return Err(Fail {
                        status: 502,
                        code: "bad_gateway",
                        message: message.to_string(),
                    });
                }
                if let Some(text) = value.pointer("/data/text").and_then(Value::as_str) {
                    latest = text.to_string();
                }
                break;
            }
            _ => {}
        }
    }
    if latest.trim().is_empty() {
        return Err(Fail::bad("没有识别出文字"));
    }
    Ok(latest)
}

async fn fetch_hotwords() -> Result<Vec<String>, Fail> {
    let token = taiji_token().ok_or_else(missing_token)?;
    tokio::task::spawn_blocking(move || {
        let url = format!("{}/openapi/v1/mllm/asr/hotword/get", http_base());
        let response = ureq::post(&url)
            .set("Authorization", &format!("Bearer {token}"))
            .set("Content-Type", "application/json; charset=utf-8")
            .timeout(Duration::from_secs(20))
            .send_json(json!({ "request_id": Uuid::new_v4().to_string() }))
            .map_err(map_ureq)?;
        let value: Value = response
            .into_json()
            .map_err(|err| Fail::internal(err.to_string()))?;
        parse_hotword_list(&value)
    })
    .await
    .map_err(|err| Fail::internal(err.to_string()))?
}

async fn set_hotwords(words: &[String]) -> Result<(), Fail> {
    let token = taiji_token().ok_or_else(missing_token)?;
    let words = words.to_vec();
    tokio::task::spawn_blocking(move || {
        let url = format!("{}/openapi/v1/mllm/asr/hotword/set", http_base());
        let response = ureq::post(&url)
            .set("Authorization", &format!("Bearer {token}"))
            .set("Content-Type", "application/json; charset=utf-8")
            .timeout(Duration::from_secs(20))
            .send_json(json!({
                "request_id": Uuid::new_v4().to_string(),
                "hotword_list": words
            }))
            .map_err(map_ureq)?;
        let value: Value = response
            .into_json()
            .map_err(|err| Fail::internal(err.to_string()))?;
        let code = value.get("code").and_then(Value::as_i64).unwrap_or(0);
        if code != 0 {
            let message = value
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("提交热词失败");
            return Err(Fail {
                status: 502,
                code: "bad_gateway",
                message: message.to_string(),
            });
        }
        Ok(())
    })
    .await
    .map_err(|err| Fail::internal(err.to_string()))?
}

fn parse_recognize_text(value: &Value) -> Result<String, Fail> {
    let code = value.get("code").and_then(Value::as_i64).unwrap_or(0);
    if code != 0 {
        let message = value
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("语音识别失败");
        return Err(Fail {
            status: 502,
            code: "bad_gateway",
            message: message.to_string(),
        });
    }
    let text = value
        .pointer("/data/text")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if text.is_empty() {
        return Err(Fail::bad("没有识别出文字"));
    }
    Ok(text)
}

fn parse_hotword_list(value: &Value) -> Result<Vec<String>, Fail> {
    let code = value.get("code").and_then(Value::as_i64).unwrap_or(0);
    if code != 0 {
        let message = value
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("查询热词失败");
        return Err(Fail {
            status: 502,
            code: "bad_gateway",
            message: message.to_string(),
        });
    }
    let mut words = Vec::new();
    let list = value
        .get("hotword_list")
        .and_then(Value::as_array)
        .or_else(|| value.pointer("/data/hotword_list").and_then(Value::as_array));
    if let Some(list) = list {
        for item in list {
            if let Some(word) = item.as_str() {
                let trimmed = word.trim();
                if !trimmed.is_empty() {
                    words.push(trimmed.to_string());
                }
            }
        }
    }
    Ok(words)
}

fn map_ureq(err: ureq::Error) -> Fail {
    match err {
        ureq::Error::Status(401, _) => Fail {
            status: 502,
            code: "bad_gateway",
            message: "太极令牌无效或没有语音识别权限".into(),
        },
        ureq::Error::Status(code, response) => {
            let message = response
                .into_json::<Value>()
                .ok()
                .and_then(|value| {
                    value
                        .get("message")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .unwrap_or_else(|| format!("语音服务返回 {code}"));
            Fail {
                status: 502,
                code: "bad_gateway",
                message,
            }
        }
        ureq::Error::Transport(err) => Fail {
            status: 502,
            code: "bad_gateway",
            message: format!("语音服务连不上：{err}"),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_replaced_correct_word_only() {
        let words = extract_corrections("打开混圆工作台", "打开混元工作台");
        assert_eq!(words, vec!["混元".to_string()]);
    }

    #[test]
    fn keeps_english_replacement() {
        let words = extract_corrections("use goose fs deploy", "use goosefs deploy");
        assert_eq!(words, vec!["goosefs".to_string()]);
    }

    #[test]
    fn ignores_delete_insert_and_rewrite() {
        assert!(extract_corrections("打开混元工作台然后保存", "打开混元工作台").is_empty());
        assert!(extract_corrections("打开混元", "打开混元工作台").is_empty());
        assert!(extract_corrections(
            "今天天气不错我们出去走走吧",
            "请帮我把看板上的逾期任务全部改成待办"
        )
        .is_empty());
    }

    #[test]
    fn uses_final_text_positions_when_prefix_deleted() {
        let words = extract_corrections("请打开混圆工作台", "打开混元工作台");
        assert_eq!(words, vec!["混元".to_string()]);
    }

    #[test]
    fn token_file_reads_plain_line_or_assignment() {
        let dir = std::env::temp_dir();
        let plain = dir.join(format!("goosefs-taiji-plain-{}.token", Uuid::new_v4()));
        let assigned = dir.join(format!("goosefs-taiji-assign-{}.token", Uuid::new_v4()));
        std::fs::write(&plain, "# comment\n\nplain-token-value\n").unwrap();
        std::fs::write(&assigned, "GOOSEFS_TAIJI_TOKEN=assigned-token-value\n").unwrap();
        assert_eq!(
            read_token_file(plain.to_str().unwrap()).as_deref(),
            Some("plain-token-value")
        );
        assert_eq!(
            read_token_file(assigned.to_str().unwrap()).as_deref(),
            Some("assigned-token-value")
        );
        let _ = std::fs::remove_file(&plain);
        let _ = std::fs::remove_file(&assigned);
    }
}
