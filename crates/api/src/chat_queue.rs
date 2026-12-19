use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingTurn {
    pub text: String,
    #[serde(default)]
    pub skill_id: Option<String>,
    #[serde(default)]
    pub message_id: Option<String>,
}

pub fn parse(raw: Option<&str>) -> Vec<PendingTurn> {
    let Some(raw) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Vec::new();
    };
    serde_json::from_str(raw).unwrap_or_default()
}

pub fn dump(turns: &[PendingTurn]) -> Option<String> {
    if turns.is_empty() {
        None
    } else {
        serde_json::to_string(turns).ok()
    }
}

pub fn queued_count(raw: Option<&str>) -> i64 {
    parse(raw).len() as i64
}

pub fn push(raw: Option<&str>, turn: PendingTurn) -> Option<String> {
    let mut turns = parse(raw);
    turns.push(turn);
    dump(&turns)
}

pub fn pop(raw: Option<&str>) -> (Option<PendingTurn>, Option<String>) {
    let mut turns = parse(raw);
    if turns.is_empty() {
        return (None, None);
    }
    let next = turns.remove(0);
    (Some(next), dump(&turns))
}
