//! Claude Desktop gateway token check (CCS-910).
//!
//! `/claude-desktop/*` authenticates with the gateway token CC Switch writes
//! into the Claude Desktop profile. The token is compared in constant time
//! and cached in memory (no database read per request); rotating it clears
//! the cache at once, and the cache also expires after [`CACHE_TTL`] so a
//! token changed elsewhere (another process, an import) is picked up.
//!
//! On a network bind, the ingress additionally requires an inbound key from
//! callers that are not on this machine (see `ingress::authenticate`).

use crate::database::Database;
use crate::error::AppError;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// How long a cached token is trusted before it is read again.
const CACHE_TTL: Duration = Duration::from_secs(30);

fn cache() -> &'static Mutex<Option<(String, Instant)>> {
    static CACHE: OnceLock<Mutex<Option<(String, Instant)>>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// Compares two byte strings in time that depends only on their lengths.
pub(crate) fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// The current gateway token, from the cache when it is fresh.
pub fn expected_token(db: &Database) -> Result<String, AppError> {
    if let Ok(guard) = cache().lock() {
        if let Some((token, at)) = guard.as_ref() {
            if at.elapsed() < CACHE_TTL {
                return Ok(token.clone());
            }
        }
    }
    let token = crate::claude_desktop_config::get_or_create_gateway_token(db)?;
    if let Ok(mut guard) = cache().lock() {
        *guard = Some((token.clone(), Instant::now()));
    }
    Ok(token)
}

/// Forgets the cached token (after a rotation).
pub fn invalidate() {
    if let Ok(mut guard) = cache().lock() {
        *guard = None;
    }
}

/// Whether `presented` is the gateway token.
pub fn token_matches(db: &Database, presented: &str) -> Result<bool, AppError> {
    let expected = expected_token(db)?;
    Ok(!presented.is_empty() && constant_time_eq(presented.as_bytes(), expected.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_time_compare() {
        assert!(constant_time_eq(b"ccs-abc", b"ccs-abc"));
        assert!(!constant_time_eq(b"ccs-abc", b"ccs-abd"));
        assert!(!constant_time_eq(b"ccs-abc", b"ccs-ab"));
        assert!(constant_time_eq(b"", b""));
    }

    #[test]
    #[serial_test::serial]
    fn token_is_cached_until_invalidated() {
        let db = Database::memory().unwrap();
        invalidate();
        let token = expected_token(&db).unwrap();
        assert!(token_matches(&db, &token).unwrap());
        assert!(!token_matches(&db, "").unwrap());
        assert!(!token_matches(&db, "ccs-wrong").unwrap());

        // A change in the database is not seen while the cache is fresh:
        // requests do not read the database.
        db.set_setting("claude_desktop_gateway_token", "ccs-rotated")
            .unwrap();
        assert!(token_matches(&db, &token).unwrap());
        assert!(!token_matches(&db, "ccs-rotated").unwrap());

        // Rotation invalidates the cache.
        invalidate();
        assert!(token_matches(&db, "ccs-rotated").unwrap());
        assert!(!token_matches(&db, &token).unwrap());
        invalidate();
    }
}
