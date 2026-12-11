use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use rusqlite::{params, Connection, OptionalExtension};
use scrypt::{scrypt, Params};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use uuid::Uuid;

use crate::error::Fail;
use crate::time::{now_iso, plus_days_iso};

pub const STUB_PASSWORD_HASH: &str = "phase2-demo-not-for-auth";
const SESSION_DAYS: i64 = 30;

#[derive(Clone)]
pub struct AuthUser {
    pub id: String,
    pub account: String,
}

pub struct SessionIssued {
    pub token: String,
    pub expires_at: String,
    pub user: AuthUser,
}

/// Node `crypto.scryptSync(password, salt, 64)` 默认参数：N=16384, r=8, p=1。
pub fn hash_password(password: &str, salt: Option<&[u8]>) -> Result<String, Fail> {
    let owned;
    let salt = if let Some(salt) = salt {
        salt
    } else {
        owned = random_bytes(16);
        owned.as_slice()
    };
    let hash = scrypt_hash(password.as_bytes(), salt)?;
    Ok(format!(
        "scrypt${}${}",
        STANDARD.encode(salt),
        STANDARD.encode(hash)
    ))
}

pub fn verify_password(password: &str, stored: &str) -> bool {
    let Some(rest) = stored.strip_prefix("scrypt$") else {
        return false;
    };
    let Some((salt_b64, hash_b64)) = rest.split_once('$') else {
        return false;
    };
    if rest.split('$').count() != 2 {
        return false;
    }
    let Ok(salt) = STANDARD.decode(salt_b64) else {
        return false;
    };
    let Ok(expected) = STANDARD.decode(hash_b64) else {
        return false;
    };
    let Ok(actual) = scrypt_hash(password.as_bytes(), &salt) else {
        return false;
    };
    if actual.len() != expected.len() {
        return false;
    }
    bool::from(actual.ct_eq(&expected))
}

fn scrypt_hash(password: &[u8], salt: &[u8]) -> Result<Vec<u8>, Fail> {
    let params = Params::new(14, 8, 1, 64).map_err(|err| Fail::internal(err.to_string()))?;
    let mut output = vec![0u8; 64];
    scrypt(password, salt, &params, &mut output).map_err(|err| Fail::internal(err.to_string()))?;
    Ok(output)
}

pub fn hash_token(raw: &str) -> String {
    let digest = Sha256::digest(raw.as_bytes());
    hex::encode(digest)
}

pub fn new_id() -> String {
    Uuid::new_v4().to_string()
}

fn random_bytes(len: usize) -> Vec<u8> {
    use std::fs::File;
    use std::io::Read;
    let mut buf = vec![0u8; len];
    let mut file = File::open("/dev/urandom").expect("urandom");
    file.read_exact(&mut buf).expect("urandom read");
    buf
}

fn new_token() -> String {
    URL_SAFE_NO_PAD.encode(random_bytes(32))
}

pub fn bootstrap_password() -> String {
    std::env::var("AUTH_BOOTSTRAP_PASSWORD").unwrap_or_else(|_| "demo".to_string())
}

pub fn upgrade_stub_passwords(conn: &Connection) -> Result<(), Fail> {
    let password = bootstrap_password();
    let mut stmt = conn
        .prepare("SELECT id, account, password_hash FROM users")
        .map_err(|err| Fail::internal(err.to_string()))?;
    let rows: Vec<(String, String, String)> = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .map_err(|err| Fail::internal(err.to_string()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| Fail::internal(err.to_string()))?;
    for (id, account, hash) in rows {
        if hash != STUB_PASSWORD_HASH {
            continue;
        }
        let next = hash_password(&password, None)?;
        conn.execute(
            "UPDATE users SET password_hash = ?1 WHERE id = ?2",
            params![next, id],
        )
        .map_err(|err| Fail::internal(err.to_string()))?;
        println!("已升级账号「{account}」的占位密码哈希");
    }
    Ok(())
}

pub fn login(conn: &Connection, account: &str, password: &str) -> Result<Option<SessionIssued>, Fail> {
    let trimmed = account.trim();
    if trimmed.is_empty() || password.is_empty() {
        return Ok(None);
    }
    let row: Option<(String, String, String)> = conn
        .query_row(
            "SELECT id, account, password_hash FROM users WHERE account = ?1",
            params![trimmed],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(|err| Fail::internal(err.to_string()))?;
    let Some((id, account, mut hash)) = row else {
        return Ok(None);
    };
    if hash == STUB_PASSWORD_HASH {
        let bootstrap = bootstrap_password();
        if password != bootstrap {
            return Ok(None);
        }
        hash = hash_password(password, None)?;
        conn.execute(
            "UPDATE users SET password_hash = ?1 WHERE id = ?2",
            params![hash, id],
        )
        .map_err(|err| Fail::internal(err.to_string()))?;
    } else if !verify_password(password, &hash) {
        return Ok(None);
    }
    Ok(Some(insert_session(conn, &id, &account)?))
}

fn insert_session(conn: &Connection, user_id: &str, account: &str) -> Result<SessionIssued, Fail> {
    let token = new_token();
    let expires_at = plus_days_iso(SESSION_DAYS);
    conn.execute(
        "INSERT INTO sessions (id, user_id, token_hash, expires_at) VALUES (?1, ?2, ?3, ?4)",
        params![new_id(), user_id, hash_token(&token), expires_at],
    )
    .map_err(|err| Fail::internal(err.to_string()))?;
    Ok(SessionIssued {
        token,
        expires_at,
        user: AuthUser {
            id: user_id.to_string(),
            account: account.to_string(),
        },
    })
}

pub fn logout(conn: &Connection, raw_token: Option<&str>) -> Result<(), Fail> {
    let Some(raw_token) = raw_token else {
        return Ok(());
    };
    conn.execute(
        "DELETE FROM sessions WHERE token_hash = ?1",
        params![hash_token(raw_token)],
    )
    .map_err(|err| Fail::internal(err.to_string()))?;
    Ok(())
}

pub fn resolve_session(conn: &Connection, raw_token: Option<&str>) -> Result<Option<AuthUser>, Fail> {
    let Some(raw_token) = raw_token.filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    let row: Option<(String, String, String, String)> = conn
        .query_row(
            "SELECT sessions.id, sessions.expires_at, users.id, users.account
             FROM sessions INNER JOIN users ON sessions.user_id = users.id
             WHERE sessions.token_hash = ?1",
            params![hash_token(raw_token)],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()
        .map_err(|err| Fail::internal(err.to_string()))?;
    let Some((session_id, expires_at, user_id, account)) = row else {
        return Ok(None);
    };
    if expires_at.as_str() < now_iso().as_str() {
        conn.execute("DELETE FROM sessions WHERE id = ?1", params![session_id])
            .map_err(|err| Fail::internal(err.to_string()))?;
        return Ok(None);
    }
    Ok(Some(AuthUser {
        id: user_id,
        account,
    }))
}

pub fn refresh_session(
    conn: &Connection,
    raw_token: Option<&str>,
) -> Result<Option<SessionIssued>, Fail> {
    let Some(user) = resolve_session(conn, raw_token)? else {
        return Ok(None);
    };
    let Some(raw_token) = raw_token else {
        return Ok(None);
    };
    logout(conn, Some(raw_token))?;
    insert_session(conn, &user.id, &user.account).map(Some)
}

pub fn purge_expired_sessions(conn: &Connection) -> Result<(), Fail> {
    conn.execute(
        "DELETE FROM sessions WHERE expires_at < ?1",
        params![now_iso()],
    )
    .map_err(|err| Fail::internal(err.to_string()))?;
    Ok(())
}

pub fn bearer_from_header(header: Option<&str>) -> Option<String> {
    let header = header?.trim();
    let (scheme, token) = header.split_once(|c: char| c.is_whitespace())?;
    let token = token.trim();
    if !scheme.eq_ignore_ascii_case("bearer") || token.is_empty() {
        return None;
    }
    Some(token.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_node_scrypt_vector() {
        let stored = "scrypt$MDEyMzQ1Njc4OWFiY2RlZg==$8Kv/XF0AAMIIMtus92D6LPwVYNG7YdSCKVL9eCDhIi4v5k6TMmOh3JVOGvYVjduSWSKunRZYvfFGZ/j2A18nEQ==";
        assert!(verify_password("demo", stored));
        assert!(!verify_password("nope", stored));
        assert!(!verify_password("demo", "phase2-demo-not-for-auth"));
    }

    #[test]
    fn round_trip_matches_node_shape() {
        let salt = b"0123456789abcdef";
        let stored = hash_password("demo", Some(salt)).unwrap();
        assert!(stored.starts_with("scrypt$MDEyMzQ1Njc4OWFiY2RlZg==$"));
        assert!(verify_password("demo", &stored));
    }

    #[test]
    fn token_hash_is_sha256_hex() {
        assert_eq!(hash_token("abc").len(), 64);
        assert!(hash_token("abc").chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn bearer_parser() {
        assert_eq!(
            bearer_from_header(Some("Bearer secret-token")),
            Some("secret-token".into())
        );
        assert_eq!(bearer_from_header(Some("basic x")), None);
    }
}
