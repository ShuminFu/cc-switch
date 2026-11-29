//! Fetching a deep link's remote `configUrl` (CCS-311).
//!
//! The content is fetched once, when the confirmation dialog is prepared, and
//! embedded into the request as inline (base64) config. The dialog shows the
//! host and the fetched content, and the import uses exactly that content —
//! nothing is fetched again at import time.
//!
//! Restrictions: HTTPS only (also for every redirect, at most 3), no
//! credentials in the URL, no loopback/private/link-local hosts, 10 s
//! timeout, 256 KB cap, `application/json`, TOML or `text/plain` only.

use std::net::IpAddr;
use std::time::Duration;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use futures::StreamExt;
use url::Url;

use crate::error::AppError;

pub const MAX_REMOTE_CONFIG_BYTES: usize = 256 * 1024;
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_REDIRECTS: usize = 3;

fn invalid(msg: impl Into<String>) -> AppError {
    AppError::InvalidInput(msg.into())
}

fn is_forbidden_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.octets()[0] == 100 && (v4.octets()[1] & 0xc0) == 64 // CGNAT
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || (v6.segments()[0] & 0xfe00) == 0xfc00 // unique local
                || (v6.segments()[0] & 0xffc0) == 0xfe80 // link local
                || v6.to_ipv4_mapped().is_some_and(|v4| is_forbidden_ip(IpAddr::V4(v4)))
        }
    }
}

/// Validate a config URL (also applied to every redirect target).
pub fn validate_config_url(raw: &str) -> Result<Url, AppError> {
    let url = Url::parse(raw.trim()).map_err(|e| invalid(format!("Invalid config URL: {e}")))?;
    validate_url(&url)?;
    Ok(url)
}

fn validate_url(url: &Url) -> Result<(), AppError> {
    if url.scheme() != "https" {
        return Err(invalid("Config URL must use HTTPS"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(invalid("Config URL must not contain credentials"));
    }
    let host = url
        .host_str()
        .ok_or_else(|| invalid("Config URL has no host"))?;
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    if bare.eq_ignore_ascii_case("localhost") || bare.ends_with(".localhost") {
        return Err(invalid("Config URL must not point to this machine"));
    }
    if let Ok(ip) = bare.parse::<IpAddr>() {
        if is_forbidden_ip(ip) {
            return Err(invalid(
                "Config URL must not point to a local or private address",
            ));
        }
    }
    Ok(())
}

/// Config format implied by a response content type, or an error when the
/// content type is not accepted.
pub fn format_for_content_type(content_type: Option<&str>) -> Result<&'static str, AppError> {
    let mime = content_type
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match mime.as_str() {
        "application/json" => Ok("json"),
        "application/toml" | "application/x-toml" | "text/toml" | "text/x-toml" => Ok("toml"),
        "text/plain" => Ok("text"),
        other => Err(invalid(format!(
            "Unsupported config content type: {}",
            if other.is_empty() { "<none>" } else { other }
        ))),
    }
}

/// Fetched remote config.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteConfig {
    pub host: String,
    pub content: String,
    /// `json` / `toml`, or `text` when the server sent `text/plain`.
    pub format: &'static str,
}

/// Fetch `raw_url` with all restrictions applied.
pub async fn fetch_remote_config(raw_url: &str) -> Result<RemoteConfig, AppError> {
    let url = validate_config_url(raw_url)?;
    let host = url.host_str().unwrap_or_default().to_string();

    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= MAX_REDIRECTS {
                attempt.error("too many redirects")
            } else if validate_url(attempt.url()).is_err() {
                attempt.error("redirect to a non-HTTPS or local URL")
            } else {
                attempt.follow()
            }
        }))
        .timeout(FETCH_TIMEOUT)
        .build()
        .map_err(|e| AppError::Message(format!("Failed to create HTTP client: {e}")))?;

    let resp = client
        .get(url)
        .header("Accept", "application/json, application/toml, text/plain")
        .send()
        .await
        .map_err(|e| AppError::Message(format!("Failed to fetch remote config: {e}")))?;
    if !resp.status().is_success() {
        return Err(AppError::Message(format!(
            "Failed to fetch remote config: HTTP {}",
            resp.status()
        )));
    }
    let format = format_for_content_type(
        resp.headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
    )?;
    if resp
        .content_length()
        .is_some_and(|len| len as usize > MAX_REMOTE_CONFIG_BYTES)
    {
        return Err(too_large());
    }
    let mut body = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk =
            chunk.map_err(|e| AppError::Message(format!("Failed to read remote config: {e}")))?;
        if body.len() + chunk.len() > MAX_REMOTE_CONFIG_BYTES {
            return Err(too_large());
        }
        body.extend_from_slice(&chunk);
    }
    let content = String::from_utf8(body).map_err(|_| invalid("Remote config is not UTF-8"))?;
    Ok(RemoteConfig {
        host,
        content,
        format,
    })
}

fn too_large() -> AppError {
    invalid(format!(
        "Remote config exceeds {} KB",
        MAX_REMOTE_CONFIG_BYTES / 1024
    ))
}

/// Embed fetched content into the request as inline config, so the content
/// shown in the dialog is exactly what gets imported.
pub fn embed_remote_config(
    mut request: super::DeepLinkImportRequest,
    remote: &RemoteConfig,
) -> super::DeepLinkImportRequest {
    request.config = Some(STANDARD.encode(remote.content.as_bytes()));
    if request.config_format.is_none() && remote.format != "text" {
        request.config_format = Some(remote.format.to_string());
    }
    request.config_url_host = Some(remote.host.clone());
    request
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_https_urls_are_accepted() {
        assert!(validate_config_url("https://example.com/c.json").is_ok());
        for bad in [
            "http://example.com/c.json",
            "ftp://example.com/c.json",
            "file:///etc/passwd",
            "https://user:pw@example.com/c.json",
            "https://localhost/c.json",
            "https://127.0.0.1/c.json",
            "https://10.0.0.1/c.json",
            "https://192.168.1.2/c.json",
            "https://169.254.169.254/latest",
            "https://[::1]/c.json",
            "https://[fd00::1]/c.json",
            "not a url",
        ] {
            assert!(
                validate_config_url(bad).is_err(),
                "{bad} should be rejected"
            );
        }
    }

    #[test]
    fn content_type_allowlist() {
        assert_eq!(
            format_for_content_type(Some("application/json; charset=utf-8")).unwrap(),
            "json"
        );
        assert_eq!(
            format_for_content_type(Some("application/toml")).unwrap(),
            "toml"
        );
        assert_eq!(format_for_content_type(Some("text/plain")).unwrap(), "text");
        assert!(format_for_content_type(Some("text/html")).is_err());
        assert!(format_for_content_type(Some("application/octet-stream")).is_err());
        assert!(format_for_content_type(None).is_err());
    }

    #[tokio::test]
    async fn plain_http_is_refused_before_any_request() {
        let err = fetch_remote_config("http://example.com/x.json")
            .await
            .unwrap_err();
        assert!(err.to_string().contains("HTTPS"));
    }

    #[test]
    fn embedding_keeps_declared_format_and_records_host() {
        let request = super::super::DeepLinkImportRequest {
            config_url: Some("https://cfg.example.com/a.toml".into()),
            config_url_host: None,
            ..Default::default()
        };
        let remote = RemoteConfig {
            host: "cfg.example.com".into(),
            content: "a = 1".into(),
            format: "toml",
        };
        let merged = embed_remote_config(request, &remote);
        assert_eq!(merged.config_format.as_deref(), Some("toml"));
        assert_eq!(merged.config_url_host.as_deref(), Some("cfg.example.com"));
        assert_eq!(STANDARD.decode(merged.config.unwrap()).unwrap(), b"a = 1");
    }
}
