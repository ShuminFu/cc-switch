//! OAuth refresh credentials in the OS keychain (CCS-038, PROV-10).
//!
//! The GitHub token of a Copilot account and the ChatGPT refresh token of a
//! Codex account grant long-lived account access. They are kept in the
//! keychain under `oauth/<provider>/<namespace>/<account id>`; the JSON store
//! (`copilot_auth.json`, `codex_oauth_auth.json`) records only
//! `…InKeychain: true` and an empty token, so a backup or a cloud-synced
//! config dir carries no token material.
//!
//! - **Namespace:** a random id stored in the JSON file itself. Two config
//!   dirs (a config-dir override) never share or delete each other's items,
//!   and moving the config dir keeps its items reachable.
//! - **Save** ([`OAuthTokenVault::externalize`]): the keychain is written
//!   first, then the JSON without the token. When the keychain is
//!   unavailable the token stays in the JSON (0600 on Unix) as before and a
//!   warning is logged once.
//! - **Load** ([`OAuthTokenVault::internalize`]): flagged tokens are read
//!   back. A failed read leaves the token empty but keeps the flag
//!   ("unresolved"), so the entry is never deleted or overwritten blank; it
//!   is read again before the next use ([`OAuthTokenVault::resolve`]).
//!   Plaintext tokens left by older versions are reported so the caller
//!   rewrites the store at once (one-time migration).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use sha2::{Digest, Sha256};

use super::{SecretBackend, SecretError};

fn digest(value: &str) -> [u8; 32] {
    Sha256::digest(value.as_bytes()).into()
}

/// Keychain storage for one provider's per-account OAuth tokens.
pub struct OAuthTokenVault {
    provider: &'static str,
    backend: &'static dyn SecretBackend,
    namespace: Mutex<Option<String>>,
    /// Digest of the value last written to / read from each account, so
    /// frequent saves do not rewrite unchanged keychain items.
    stored: Mutex<HashMap<String, [u8; 32]>>,
    fallback_warned: AtomicBool,
}

/// What [`OAuthTokenVault::internalize`] found for one account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadedToken {
    /// Token available in memory (from the keychain, or flagged off and
    /// empty: nothing to do).
    Ready,
    /// A plaintext token from the JSON file: rewrite the store to move it.
    Plaintext,
    /// The keychain read failed; the flag is kept and the read retried.
    Unresolved,
}

impl OAuthTokenVault {
    /// Vault over the process-wide [`super::backend`].
    pub fn new(provider: &'static str) -> Self {
        Self::with_backend(provider, super::backend())
    }

    pub fn with_backend(provider: &'static str, backend: &'static dyn SecretBackend) -> Self {
        Self {
            provider,
            backend,
            namespace: Mutex::new(None),
            stored: Mutex::new(HashMap::new()),
            fallback_warned: AtomicBool::new(false),
        }
    }

    fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        m.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Namespace read from the JSON store (`None` for a store written before
    /// CCS-038).
    pub fn set_namespace(&self, namespace: Option<String>) {
        *Self::lock(&self.namespace) = namespace.filter(|ns| !ns.trim().is_empty());
    }

    /// Namespace to write into the JSON store, created on first use.
    pub fn namespace(&self) -> String {
        Self::lock(&self.namespace)
            .get_or_insert_with(|| uuid::Uuid::new_v4().simple().to_string())
            .clone()
    }

    fn account(&self, namespace: &str, id: &str) -> String {
        format!("oauth/{}/{namespace}/{id}", self.provider)
    }

    /// Prepare the on-disk copy of one account's token: move it to the
    /// keychain and blank it. On failure the token stays (fallback) and the
    /// flag is cleared. An empty token keeps its flag (unresolved entries are
    /// never touched).
    pub fn externalize(&self, id: &str, token: &mut String, in_keychain: &mut bool) {
        if token.is_empty() {
            return;
        }
        let account = self.account(&self.namespace(), id);
        let hash = digest(token);
        let cached = Self::lock(&self.stored).get(&account) == Some(&hash);
        if cached {
            token.clear();
            *in_keychain = true;
            return;
        }
        match self.backend.set(&account, token) {
            Ok(()) => {
                Self::lock(&self.stored).insert(account, hash);
                token.clear();
                *in_keychain = true;
            }
            Err(err) => {
                if !self.fallback_warned.swap(true, Ordering::Relaxed) {
                    log::warn!(
                        "[Secrets] Cannot store the {} OAuth token in the OS keychain ({}: {err}); keeping it in the auth file (owner-only file permissions on Unix).",
                        self.provider,
                        self.backend.name()
                    );
                }
                *in_keychain = false;
            }
        }
    }

    /// Fill a token flagged as in the keychain into a freshly loaded account.
    pub fn internalize(&self, id: &str, token: &mut String, in_keychain: &mut bool) -> LoadedToken {
        if !*in_keychain {
            return if token.is_empty() {
                LoadedToken::Ready
            } else {
                LoadedToken::Plaintext
            };
        }
        if !token.is_empty() {
            // Both a file value and a flag: the file value is newer (written
            // during a keychain outage by another build); it wins.
            return LoadedToken::Plaintext;
        }
        let Some(namespace) = Self::lock(&self.namespace).clone() else {
            log::warn!(
                "[Secrets] {} account {} is marked as stored in the keychain but the auth file has no keychain namespace; sign in again.",
                self.provider,
                super::log_id(id)
            );
            *in_keychain = false;
            return LoadedToken::Ready;
        };
        let account = self.account(&namespace, id);
        match self.backend.get(&account) {
            Ok(Some(secret)) => {
                Self::lock(&self.stored).insert(account, digest(&secret));
                *token = secret;
                LoadedToken::Ready
            }
            Ok(None) => {
                log::warn!(
                    "[Secrets] {} account {} is marked as stored in the keychain but no entry was found; sign in again.",
                    self.provider,
                    super::log_id(id)
                );
                *in_keychain = false;
                LoadedToken::Ready
            }
            Err(err) => {
                let level = match err {
                    SecretError::Unavailable(_) => log::Level::Warn,
                    SecretError::Failed(_) => log::Level::Error,
                };
                log::log!(
                    level,
                    "[Secrets] Cannot read the {} OAuth token of {} from the keychain ({err}); retrying before the next use. The stored entry is kept.",
                    self.provider,
                    super::log_id(id)
                );
                LoadedToken::Unresolved
            }
        }
    }

    /// Retry an unresolved token (flag set, token empty) before it is used.
    /// Returns true when the token was filled in.
    pub fn resolve(&self, id: &str, token: &mut String, in_keychain: &mut bool) -> bool {
        if !*in_keychain || !token.is_empty() {
            return false;
        }
        self.internalize(id, token, in_keychain) == LoadedToken::Ready && !token.is_empty()
    }

    /// Delete an account's keychain item (account removed or signed out).
    pub fn forget(&self, id: &str) {
        let Some(namespace) = Self::lock(&self.namespace).clone() else {
            return;
        };
        let account = self.account(&namespace, id);
        Self::lock(&self.stored).remove(&account);
        if let Err(err) = self.backend.delete(&account) {
            log::warn!(
                "[Secrets] Failed to delete the {} OAuth token of {} from the keychain: {err}",
                self.provider,
                super::log_id(id)
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{MemoryBackend, UnavailableBackend};
    use super::*;

    fn memory() -> &'static MemoryBackend {
        Box::leak(Box::new(MemoryBackend::new()))
    }

    #[test]
    fn externalize_then_internalize_round_trips_through_the_keychain() {
        let backend = memory();
        let vault = OAuthTokenVault::with_backend("copilot", backend);
        let (mut token, mut flag) = ("gho_secret".to_string(), false);
        vault.externalize("1", &mut token, &mut flag);
        assert!(token.is_empty() && flag);
        let ns = vault.namespace();
        assert_eq!(
            backend
                .get(&format!("oauth/copilot/{ns}/1"))
                .unwrap()
                .as_deref(),
            Some("gho_secret")
        );

        let restarted = OAuthTokenVault::with_backend("copilot", backend);
        restarted.set_namespace(Some(ns));
        assert_eq!(
            restarted.internalize("1", &mut token, &mut flag),
            LoadedToken::Ready
        );
        assert_eq!(token, "gho_secret");

        restarted.forget("1");
        let (mut token, mut flag) = (String::new(), true);
        restarted.internalize("1", &mut token, &mut flag);
        assert!(token.is_empty() && !flag, "deleted entry clears the flag");
    }

    #[test]
    fn unavailable_keychain_keeps_the_plaintext_fallback() {
        static NONE: UnavailableBackend = UnavailableBackend;
        let vault = OAuthTokenVault::with_backend("codex", &NONE);
        let (mut token, mut flag) = ("rt_secret".to_string(), true);
        vault.externalize("a", &mut token, &mut flag);
        assert_eq!(token, "rt_secret");
        assert!(!flag);
        assert_eq!(
            vault.internalize("a", &mut token, &mut flag),
            LoadedToken::Plaintext
        );
    }

    #[test]
    fn namespaces_keep_two_stores_apart() {
        let backend = memory();
        let a = OAuthTokenVault::with_backend("copilot", backend);
        let b = OAuthTokenVault::with_backend("copilot", backend);
        let (mut ta, mut fa) = ("token-a".to_string(), false);
        let (mut tb, mut fb) = ("token-b".to_string(), false);
        a.externalize("1", &mut ta, &mut fa);
        b.externalize("1", &mut tb, &mut fb);
        b.forget("1");
        let mut flag = true;
        assert_eq!(a.internalize("1", &mut ta, &mut flag), LoadedToken::Ready);
        assert_eq!(ta, "token-a");
    }
}
