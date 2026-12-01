//! Typed errors of the proxy service (REF-22).
//!
//! Every message the service produces itself is a backend catalog entry
//! (I18N-03): [`ProxyServiceError::Localized`] keeps its catalog `key`, so
//! callers and tests can tell failures apart without parsing text that is
//! rendered in the UI language. Errors of lower layers keep their own type
//! ([`AppError`]) or, where that layer still reports plain text, are carried
//! as [`ProxyServiceError::Other`]. Commands map the error to their
//! boundary type (`String` / [`AppError`]) only when they return.

use crate::error::AppError;

#[derive(Debug, thiserror::Error)]
pub enum ProxyServiceError {
    /// A catalog message: `key` is its I18N-03 key, `message` the rendered
    /// text.
    #[error("{message}")]
    Localized { key: &'static str, message: String },
    /// An error of the data / config layer.
    #[error(transparent)]
    App(#[from] AppError),
    /// A lower layer that reports errors as text.
    #[error("{0}")]
    Other(String),
}

impl ProxyServiceError {
    /// The catalog key of a [`ProxyServiceError::Localized`] error.
    pub fn key(&self) -> Option<&'static str> {
        match self {
            ProxyServiceError::Localized { key, .. } => Some(key),
            ProxyServiceError::App(AppError::Localized { key, .. }) => Some(key),
            _ => None,
        }
    }

    /// Wrap a text error of a lower layer.
    pub fn other(message: impl Into<String>) -> Self {
        ProxyServiceError::Other(message.into())
    }
}

impl From<ProxyServiceError> for AppError {
    fn from(error: ProxyServiceError) -> Self {
        match error {
            ProxyServiceError::Localized { key, message } => AppError::Localized { key, message },
            ProxyServiceError::App(error) => error,
            ProxyServiceError::Other(message) => AppError::Message(message),
        }
    }
}

/// Command boundary: Tauri commands report errors as text.
impl From<ProxyServiceError> for String {
    fn from(error: ProxyServiceError) -> Self {
        error.to_string()
    }
}

/// `proxy_err!("key", args…)`: a [`ProxyServiceError::Localized`] built with
/// [`crate::tr!`] (same argument forms).
macro_rules! proxy_err {
    ($key:literal $(, $($rest:tt)+)?) => {
        $crate::services::proxy::error::ProxyServiceError::Localized {
            key: $key,
            message: $crate::tr!($key $(, $($rest)+)?),
        }
    };
}
pub(crate) use proxy_err;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localized_errors_keep_their_catalog_key() {
        let error = proxy_err!("proxy.appNotSupported");
        assert_eq!(error.key(), Some("proxy.appNotSupported"));
        assert_eq!(error.to_string(), crate::tr!("proxy.appNotSupported"));

        let e = "disk full";
        let error = proxy_err!("proxy.deleteBackupFailed", e);
        assert_eq!(error.key(), Some("proxy.deleteBackupFailed"));
        assert!(error.to_string().contains("disk full"));
    }

    /// REF-22 AC: no `Result<_, String>` left in `services/proxy`.
    #[test]
    fn service_has_no_string_errors() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/services/proxy");
        let mut stack = vec![root];
        let mut offenders = Vec::new();
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).expect("read dir") {
                let path = entry.expect("dir entry").path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                let text = std::fs::read_to_string(&path).expect("read source");
                // Comments dropped, whitespace collapsed (multi-line
                // signatures match too).
                let code: Vec<&str> = text
                    .lines()
                    .map(|line| line.split("//").next().unwrap_or_default())
                    .collect();
                let flat: String = code
                    .join(" ")
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                let mut from = 0;
                while let Some(at) = flat[from..].find("Result<") {
                    let start = from + at + "Result<".len();
                    let mut depth = 1;
                    let mut end = start;
                    for (i, c) in flat[start..].char_indices() {
                        match c {
                            '<' => depth += 1,
                            '>' => {
                                depth -= 1;
                                if depth == 0 {
                                    end = start + i;
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                    if flat[start..end].trim_end().ends_with(", String") {
                        offenders.push(format!(
                            "{}: Result<{}>",
                            path.display(),
                            &flat[start..end]
                        ));
                    }
                    from = start;
                }
            }
        }
        assert!(offenders.is_empty(), "{}", offenders.join("\n"));
    }

    #[test]
    fn errors_map_to_the_command_boundary_types() {
        let app: AppError = proxy_err!("proxy.appNotSupported").into();
        assert!(matches!(
            app,
            AppError::Localized {
                key: "proxy.appNotSupported",
                ..
            }
        ));

        let app: AppError = ProxyServiceError::from(AppError::Database("x".into())).into();
        assert!(matches!(app, AppError::Database(_)));

        let text: String = ProxyServiceError::other("plain").into();
        assert_eq!(text, "plain");
        assert_eq!(ProxyServiceError::other("plain").key(), None);
    }
}
