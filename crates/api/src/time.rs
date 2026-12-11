use chrono::{DateTime, Utc};
use chrono_tz::Asia::Shanghai;

/// UTC ISO，毫秒三位，与 JavaScript `Date.toISOString()` 对齐。
pub fn now_iso() -> String {
    let now = Utc::now();
    format!(
        "{}.{:03}Z",
        now.format("%Y-%m-%dT%H:%M:%S"),
        now.timestamp_subsec_millis()
    )
}

pub fn plus_days_iso(days: i64) -> String {
    let now = Utc::now() + chrono::Duration::days(days);
    format!(
        "{}.{:03}Z",
        now.format("%Y-%m-%dT%H:%M:%S"),
        now.timestamp_subsec_millis()
    )
}

fn is_calendar_day(value: &str) -> bool {
    let b = value.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b[..4].iter().all(u8::is_ascii_digit)
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[8..10].iter().all(u8::is_ascii_digit)
}

/// 与 `packages/types/src/time.ts` 的 `calendarDayInShanghai` 一致。
pub fn calendar_day_in_shanghai(input: &str) -> String {
    let trimmed = input.trim();
    if is_calendar_day(trimmed) {
        return trimmed.to_string();
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return dt.with_timezone(&Shanghai).format("%Y-%m-%d").to_string();
    }
    if trimmed.len() >= 10 && is_calendar_day(&trimmed[..10]) {
        return trimmed[..10].to_string();
    }
    String::new()
}

pub fn today_in_shanghai() -> String {
    Utc::now()
        .with_timezone(&Shanghai)
        .format("%Y-%m-%d")
        .to_string()
}

/// 到期日的上海日历日严格早于今天才算逾期。当天不算。
pub fn is_due_date_overdue(due_at: Option<&str>, today: &str) -> bool {
    let Some(due_at) = due_at.filter(|s| !s.is_empty()) else {
        return false;
    };
    let due_day = calendar_day_in_shanghai(due_at);
    !due_day.is_empty() && !today.is_empty() && due_day.as_str() < today
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_date_is_not_shifted() {
        assert_eq!(calendar_day_in_shanghai("2026-12-03"), "2026-12-03");
    }

    #[test]
    fn utc_evening_is_next_shanghai_day() {
        // 2026-12-03 16:30Z = 2026-12-04 00:30 in Shanghai
        assert_eq!(
            calendar_day_in_shanghai("2026-12-03T16:30:00.000Z"),
            "2026-12-04"
        );
    }

    #[test]
    fn due_today_is_not_overdue() {
        assert!(!is_due_date_overdue(Some("2026-12-03"), "2026-12-03"));
        assert!(is_due_date_overdue(Some("2026-12-02"), "2026-12-03"));
        assert!(!is_due_date_overdue(None, "2026-12-03"));
    }

    #[test]
    fn iso_has_millis_and_z() {
        let value = now_iso();
        assert!(value.ends_with('Z'));
        assert_eq!(value.len(), "2026-12-03T00:00:00.000Z".len());
    }
}
