//! REF-22: typed service errors.
//!
//! A service returns a [`DomainError`] of its own kind enum (`ProviderErrorKind`,
//! `EnvErrorKind`, ...) instead of a bare `String` or `AppError::Message`. Each
//! error carries
//! - a `kind` callers and tests can match on,
//! - the I18N-03 catalog `key` (`src-tauri/locales/*.json`), and
//! - the message rendered in the UI language from that key.
//!
//! The command boundary maps it with `?`: into [`AppError::Localized`] (the
//! key survives) or into the `String` a Tauri command returns.

use crate::error::AppError;

/// A service error of kind `K` with its catalog key and rendered message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DomainError<K> {
    pub kind: K,
    pub key: &'static str,
    pub message: String,
}

impl<K> DomainError<K> {
    pub fn kind(&self) -> &K {
        &self.kind
    }
}

impl<K> std::fmt::Display for DomainError<K> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl<K: std::fmt::Debug> std::error::Error for DomainError<K> {}

impl<K> From<DomainError<K>> for AppError {
    fn from(err: DomainError<K>) -> Self {
        AppError::Localized {
            key: err.key,
            message: err.message,
        }
    }
}

impl<K> From<DomainError<K>> for String {
    fn from(err: DomainError<K>) -> Self {
        err.message
    }
}

/// `domain_err!(Kind::Variant, <catalog key>, args…)`: a [`DomainError`]
/// whose message is the catalog entry rendered with `crate::tr!`.
#[macro_export]
macro_rules! domain_err {
    ($kind:expr, $key:literal $(,)?) => {
        $crate::services::error::DomainError {
            kind: $kind,
            key: $key,
            message: $crate::tr!($key),
        }
    };
    ($kind:expr, $key:literal, $($args:tt)+) => {
        $crate::services::error::DomainError {
            kind: $kind,
            key: $key,
            message: $crate::tr!($key, $($args)+),
        }
    };
}

/// What went wrong in the provider service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderErrorKind {
    /// The provider (or the current one) does not exist.
    NotFound,
    /// The request is not allowed for this provider or app.
    NotAllowed,
    /// A provider with that id already exists.
    AlreadyExists,
    /// The stored or submitted configuration cannot be used.
    InvalidConfig,
    /// Writing or rolling back the live config / backup failed.
    LiveSync,
    /// Encoding a value failed.
    Serialize,
}

/// What went wrong while checking or editing conflicting environment variables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvErrorKind {
    /// Creating, reading or parsing the backup failed.
    Backup,
    /// Reading or writing the Windows registry failed.
    #[cfg_attr(not(windows), allow(dead_code))] // only raised on Windows
    Registry,
    /// Reading or writing a shell configuration file failed.
    File,
    /// The request names an invalid path, variable or source.
    InvalidInput,
}

pub type EnvError = DomainError<EnvErrorKind>;

/// Why a reachability check failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamCheckErrorKind {
    /// Timed out or aborted: worth a retry.
    Timeout,
    /// The connection could not be established (refused, DNS, TLS).
    Connect,
    /// Any other request failure.
    Request,
    /// The provider has no URL to probe.
    NoTarget,
    /// The provider settings do not yield a base URL.
    InvalidConfig,
}

impl StreamCheckErrorKind {
    /// Stable label, reported as `StreamCheckResult::error_category`.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Timeout => "timeout",
            Self::Connect => "connect",
            Self::Request => "request",
            Self::NoTarget => "no_target",
            Self::InvalidConfig => "invalid_config",
        }
    }
}

pub type StreamCheckError = DomainError<StreamCheckErrorKind>;

/// What went wrong in a sync / share / prompt / MCP helper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceErrorKind {
    /// Encryption or key derivation failed.
    Crypto,
    /// Encoding a value failed.
    Serialize,
    /// A file or entry the operation needs is missing.
    NotFound,
    /// Some items of a batch failed.
    Partial,
    /// The system clock is unusable.
    Clock,
    /// The request is invalid.
    InvalidInput,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domain_error_keeps_kind_and_key_across_the_command_boundary() {
        crate::i18n::with_lang(crate::i18n::Lang::En, || {
            let err: DomainError<ProviderErrorKind> = crate::domain_err!(
                ProviderErrorKind::NotFound,
                "provider.notFoundId",
                id = "p1"
            );
            assert_eq!(err.kind(), &ProviderErrorKind::NotFound);
            assert_eq!(err.key, "provider.notFoundId");
            assert!(err.to_string().contains("p1"));

            let app: AppError = err.clone().into();
            assert!(
                matches!(&app, AppError::Localized { key: "provider.notFoundId", message } if *message == err.message)
            );
            let text: String = err.clone().into();
            assert_eq!(text, err.message);
        });
    }

    #[test]
    fn message_follows_the_ui_language() {
        let en = crate::i18n::with_lang(crate::i18n::Lang::En, || {
            crate::domain_err!(EnvErrorKind::InvalidInput, "env.invalidFilePath").message
        });
        let zh = crate::i18n::with_lang(crate::i18n::Lang::Zh, || {
            crate::domain_err!(EnvErrorKind::InvalidInput, "env.invalidFilePath").message
        });
        assert_ne!(en, zh);
    }

    /// REF-22: env-conflict errors report their kind.
    #[test]
    fn env_errors_report_their_kind() {
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("missing.json");
        let err = crate::services::env_manager::restore_from_backup(
            missing.to_string_lossy().to_string(),
        )
        .expect_err("missing backup");
        assert_eq!(err.kind(), &EnvErrorKind::Backup);
        assert_eq!(err.key, "env.readBackupFailed");

        let corrupt = dir.path().join("corrupt.json");
        std::fs::write(&corrupt, "{not json").expect("write");
        let err = crate::services::env_manager::restore_from_backup(
            corrupt.to_string_lossy().to_string(),
        )
        .expect_err("corrupt backup");
        assert_eq!(err.kind(), &EnvErrorKind::Backup);
        assert_eq!(err.key, "env.parseBackupFailed");
    }

    /// REF-22: only timeouts are retried, decided by kind (the message is
    /// localized and no longer parsed).
    #[test]
    fn stream_check_kind_labels_are_stable() {
        assert_eq!(StreamCheckErrorKind::Timeout.as_str(), "timeout");
        assert_eq!(StreamCheckErrorKind::Connect.as_str(), "connect");
        let zh = crate::i18n::with_lang(crate::i18n::Lang::Zh, || {
            crate::domain_err!(StreamCheckErrorKind::Timeout, "streamCheck.timeout")
        });
        assert_eq!(zh.kind(), &StreamCheckErrorKind::Timeout);
        assert!(!zh.message.to_lowercase().contains("timeout"));
    }
}
