//! WebDAV HTTP transport layer.
//!
//! Low-level HTTP primitives for WebDAV operations (PUT, GET, HEAD, MKCOL, PROPFIND).
//! The sync protocol logic lives in [`super::webdav_sync`].

use reqwest::{Method, RequestBuilder, StatusCode, Url};
use std::time::Duration;

use crate::error::AppError;
use crate::proxy::http_client;
use futures::StreamExt;

const DEFAULT_TIMEOUT_SECS: u64 = 30;
/// Timeout for large file transfers (PUT/GET of db.sql, skills.zip).
const TRANSFER_TIMEOUT_SECS: u64 = 300;

/// Auth pair: `(username, Some(password))`.
pub type WebDavAuth = Option<(String, Option<String>)>;

// ─── WebDAV extension methods ────────────────────────────────

fn method_propfind() -> Method {
    Method::from_bytes(b"PROPFIND").expect("PROPFIND is a valid HTTP method")
}

fn method_mkcol() -> Method {
    Method::from_bytes(b"MKCOL").expect("MKCOL is a valid HTTP method")
}

// ─── URL utilities ───────────────────────────────────────────

/// Parse and validate a WebDAV base URL (must be http or https).
pub fn parse_base_url(raw: &str) -> Result<Url, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::localized(
            "webdav.base_url.required",
            "WebDAV 地址不能为空",
            "WebDAV URL is required.",
        ));
    }
    let url = Url::parse(trimmed).map_err(|e| {
        AppError::localized(
            "webdav.base_url.invalid",
            format!("WebDAV 地址无效: {e}"),
            format!("Invalid WebDAV URL: {e}"),
        )
    })?;
    match url.scheme() {
        "http" | "https" => Ok(url),
        _ => Err(AppError::localized(
            "webdav.base_url.scheme_invalid",
            "WebDAV 仅支持 http/https 地址",
            "WebDAV URL must use http or https.",
        )),
    }
}

/// Build a full URL from a base URL string and path segments.
///
/// Each segment is individually percent-encoded by the `url` crate.
pub fn build_remote_url(base_url: &str, segments: &[String]) -> Result<String, AppError> {
    let mut url = parse_base_url(base_url)?;
    {
        let mut path = url.path_segments_mut().map_err(|_| {
            AppError::localized(
                "webdav.base_url.unusable",
                "WebDAV 地址格式不支持追加路径",
                "WebDAV URL format does not support appending path segments.",
            )
        })?;
        path.pop_if_empty();
        for seg in segments {
            path.push(seg);
        }
    }
    Ok(url.to_string())
}

/// Split a slash-delimited path into non-empty segments.
pub fn path_segments(raw: &str) -> impl Iterator<Item = &str> {
    raw.trim_matches('/').split('/').filter(|s| !s.is_empty())
}

// ─── Auth ────────────────────────────────────────────────────

/// Build auth from username/password. Returns `None` if username is blank.
pub fn auth_from_credentials(username: &str, password: &str) -> WebDavAuth {
    let user = username.trim();
    if user.is_empty() {
        return None;
    }
    Some((user.to_string(), Some(password.to_string())))
}

/// Apply Basic-Auth to a request builder if auth is present.
fn apply_auth(builder: RequestBuilder, auth: &WebDavAuth) -> RequestBuilder {
    match auth {
        Some((user, pass)) => builder.basic_auth(user, pass.as_deref()),
        None => builder,
    }
}

fn webdav_transport_error(
    key: &'static str,
    op_zh: &str,
    op_en: &str,
    target_url: &str,
    err: &reqwest::Error,
) -> AppError {
    let (zh_reason, en_reason) = if err.is_timeout() {
        ("请求超时", "request timed out")
    } else if err.is_connect() {
        ("连接失败", "connection failed")
    } else if err.is_request() {
        ("请求构造失败", "request build failed")
    } else {
        ("网络请求失败", "network request failed")
    };

    let safe_url = redact_url(target_url);
    AppError::localized(
        key,
        format!("WebDAV {op_zh}失败（{zh_reason}）: {safe_url}"),
        format!("WebDAV {op_en} failed ({en_reason}): {safe_url}"),
    )
}

// ─── HTTP operations ─────────────────────────────────────────

/// Test WebDAV connectivity via PROPFIND Depth=0 on the base URL.
pub async fn test_connection(base_url: &str, auth: &WebDavAuth) -> Result<(), AppError> {
    let url = parse_base_url(base_url)?;
    let client = http_client::get();

    let resp = apply_auth(
        client
            .request(method_propfind(), url)
            .header("Depth", "0")
            .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS)),
        auth,
    )
    .send()
    .await
    .map_err(|e| {
        webdav_transport_error(
            "webdav.connection_failed",
            "连接",
            "connection",
            base_url,
            &e,
        )
    })?;

    if resp.status().is_success() || resp.status() == StatusCode::MULTI_STATUS {
        return Ok(());
    }
    Err(webdav_status_error("PROPFIND", resp.status(), base_url))
}

/// Ensure a chain of remote directories exists.
///
/// Uses optimistic MKCOL: try creating first, fall back to PROPFIND verification
/// on ambiguous responses. This halves the round-trips vs PROPFIND-first approach.
pub async fn ensure_remote_directories(
    base_url: &str,
    segments: &[String],
    auth: &WebDavAuth,
) -> Result<(), AppError> {
    if segments.is_empty() {
        return Ok(());
    }
    let client = http_client::get();

    for depth in 1..=segments.len() {
        let prefix = &segments[..depth];
        let url = build_remote_url(base_url, prefix)?;
        let dir_url = if url.ends_with('/') {
            url
        } else {
            format!("{url}/")
        };

        let resp = apply_auth(
            client
                .request(method_mkcol(), &dir_url)
                .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS)),
            auth,
        )
        .send()
        .await
        .map_err(|e| {
            webdav_transport_error(
                "webdav.mkcol_failed",
                "MKCOL 请求",
                "MKCOL request",
                &dir_url,
                &e,
            )
        })?;

        let status = resp.status();
        match status {
            s if s == StatusCode::CREATED || s.is_success() => {
                log::info!("[WebDAV] MKCOL ok: {}", redact_url(&dir_url));
            }
            // Ambiguous — verify directory actually exists via PROPFIND
            s if s == StatusCode::METHOD_NOT_ALLOWED
                || s == StatusCode::CONFLICT
                || s.is_redirection() =>
            {
                if !propfind_exists(&client, &dir_url, auth).await? {
                    return Err(webdav_status_error("MKCOL", status, &dir_url));
                }
            }
            _ => {
                return Err(webdav_status_error("MKCOL", status, &dir_url));
            }
        }
    }
    Ok(())
}

/// PUT bytes to a remote WebDAV URL.
pub async fn put_bytes(
    url: &str,
    auth: &WebDavAuth,
    bytes: Vec<u8>,
    content_type: &str,
) -> Result<(), AppError> {
    let client = http_client::get();
    let body = bytes::Bytes::from(bytes);
    let resp = crate::services::http_retry::send_idempotent(|| {
        apply_auth(
            client
                .put(url)
                .header("Content-Type", content_type)
                .body(body.clone())
                .timeout(Duration::from_secs(TRANSFER_TIMEOUT_SECS)),
            auth,
        )
        .send()
    })
    .await
    .map_err(|e| webdav_transport_error("webdav.put_failed", "PUT 请求", "PUT request", url, &e))?;

    if resp.status().is_success() {
        return Ok(());
    }
    Err(webdav_status_error("PUT", resp.status(), url))
}

/// PUT a local file, streamed in chunks (SYNC-10).
pub async fn put_file(
    url: &str,
    auth: &WebDavAuth,
    path: &std::path::Path,
    content_type: &str,
) -> Result<(), AppError> {
    let len = std::fs::metadata(path)
        .map_err(|e| AppError::io(path, e))?
        .len();
    let client = http_client::get();
    let resp = crate::services::http_retry::send_idempotent(|| {
        apply_auth(
            client
                .put(url)
                .header("Content-Type", content_type)
                .header("Content-Length", len)
                .body(crate::services::sync_stream::file_body(path))
                .timeout(Duration::from_secs(TRANSFER_TIMEOUT_SECS)),
            auth,
        )
        .send()
    })
    .await
    .map_err(|e| webdav_transport_error("webdav.put_failed", "PUT 请求", "PUT request", url, &e))?;
    if resp.status().is_success() {
        return Ok(());
    }
    Err(webdav_status_error("PUT", resp.status(), url))
}

/// GET into a local file, streamed in chunks (SYNC-10). Returns `None` on 404,
/// otherwise the SHA-256 (hex) and size written.
pub async fn get_to_file(
    url: &str,
    auth: &WebDavAuth,
    max_bytes: usize,
    dest: &std::path::Path,
) -> Result<Option<(String, u64)>, AppError> {
    let client = http_client::get();
    let resp = crate::services::http_retry::send_idempotent(|| {
        apply_auth(
            client
                .get(url)
                .timeout(Duration::from_secs(TRANSFER_TIMEOUT_SECS)),
            auth,
        )
        .send()
    })
    .await
    .map_err(|e| webdav_transport_error("webdav.get_failed", "GET 请求", "GET request", url, &e))?;
    if resp.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(webdav_status_error("GET", resp.status(), url));
    }
    ensure_content_length_within_limit(resp.headers(), max_bytes, url)?;
    let written =
        crate::services::sync_stream::stream_to_file(resp, dest, max_bytes as u64, || {
            response_too_large_error(url, max_bytes)
        })
        .await?;
    Ok(Some(written))
}

/// DELETE a remote WebDAV file. A missing file (404) counts as success.
pub async fn delete_remote(url: &str, auth: &WebDavAuth) -> Result<(), AppError> {
    let client = http_client::get();
    let resp = crate::services::http_retry::send_idempotent(|| {
        apply_auth(
            client
                .delete(url)
                .timeout(Duration::from_secs(TRANSFER_TIMEOUT_SECS)),
            auth,
        )
        .send()
    })
    .await
    .map_err(|e| {
        webdav_transport_error(
            "webdav.delete_failed",
            "DELETE 请求",
            "DELETE request",
            url,
            &e,
        )
    })?;
    if resp.status().is_success() || resp.status() == StatusCode::NOT_FOUND {
        return Ok(());
    }
    Err(webdav_status_error("DELETE", resp.status(), url))
}

/// GET bytes from a remote WebDAV URL. Returns `None` on 404.
///
/// On success returns `(body_bytes, optional_etag)`.
pub async fn get_bytes(
    url: &str,
    auth: &WebDavAuth,
    max_bytes: usize,
) -> Result<Option<(Vec<u8>, Option<String>)>, AppError> {
    let client = http_client::get();
    let resp = crate::services::http_retry::send_idempotent(|| {
        apply_auth(
            client
                .get(url)
                .timeout(Duration::from_secs(TRANSFER_TIMEOUT_SECS)),
            auth,
        )
        .send()
    })
    .await
    .map_err(|e| webdav_transport_error("webdav.get_failed", "GET 请求", "GET request", url, &e))?;

    if resp.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(webdav_status_error("GET", resp.status(), url));
    }
    ensure_content_length_within_limit(resp.headers(), max_bytes, url)?;

    let etag = resp
        .headers()
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let mut bytes = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| {
            AppError::localized(
                "webdav.response_read_failed",
                format!("读取 WebDAV 响应失败: {e}"),
                format!("Failed to read WebDAV response: {e}"),
            )
        })?;
        if bytes.len().saturating_add(chunk.len()) > max_bytes {
            return Err(response_too_large_error(url, max_bytes));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(Some((bytes, etag)))
}

/// HEAD request to retrieve the ETag. Returns `None` on 404.
pub async fn head_etag(url: &str, auth: &WebDavAuth) -> Result<Option<String>, AppError> {
    let client = http_client::get();
    let resp = crate::services::http_retry::send_idempotent(|| {
        apply_auth(
            client
                .head(url)
                .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS)),
            auth,
        )
        .send()
    })
    .await
    .map_err(|e| {
        webdav_transport_error("webdav.head_failed", "HEAD 请求", "HEAD request", url, &e)
    })?;

    if resp.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(webdav_status_error("HEAD", resp.status(), url));
    }
    Ok(resp
        .headers()
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string()))
}

/// One child of a remote collection, from a `PROPFIND Depth: 1` listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteEntry {
    /// Decoded last path segment (file or directory name).
    pub name: String,
    pub is_dir: bool,
    pub size: Option<u64>,
    /// Unix seconds, from `getlastmodified` (RFC 1123).
    pub modified_at: Option<i64>,
}

/// Upper bound for a directory listing response body.
const MAX_LISTING_BYTES: usize = 4 * 1024 * 1024;

const PROPFIND_LIST_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:"><d:prop><d:resourcetype/><d:getcontentlength/><d:getlastmodified/></d:prop></d:propfind>"#;

/// List the direct children of a remote collection (`PROPFIND Depth: 1`).
///
/// Returns `None` when the collection does not exist (404). The collection's
/// own entry is left out.
pub async fn list_directory(
    dir_url: &str,
    auth: &WebDavAuth,
) -> Result<Option<Vec<RemoteEntry>>, AppError> {
    let dir_url = if dir_url.ends_with('/') {
        dir_url.to_string()
    } else {
        format!("{dir_url}/")
    };
    let client = http_client::get();
    let resp = crate::services::http_retry::send_idempotent(|| {
        apply_auth(
            client
                .request(method_propfind(), &dir_url)
                .header("Depth", "1")
                .header("Content-Type", "application/xml; charset=utf-8")
                .body(PROPFIND_LIST_BODY)
                .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS)),
            auth,
        )
        .send()
    })
    .await
    .map_err(|e| {
        webdav_transport_error(
            "webdav.propfind_failed",
            "PROPFIND 请求",
            "PROPFIND request",
            &dir_url,
            &e,
        )
    })?;

    let status = resp.status();
    if status == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !(status.is_success() || status == StatusCode::MULTI_STATUS) {
        return Err(webdav_status_error("PROPFIND", status, &dir_url));
    }
    ensure_content_length_within_limit(resp.headers(), MAX_LISTING_BYTES, &dir_url)?;
    let mut body = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| {
            AppError::localized(
                "webdav.response_read_failed",
                format!("读取 WebDAV 响应失败: {e}"),
                format!("Failed to read WebDAV response: {e}"),
            )
        })?;
        if body.len().saturating_add(chunk.len()) > MAX_LISTING_BYTES {
            return Err(response_too_large_error(&dir_url, MAX_LISTING_BYTES));
        }
        body.extend_from_slice(&chunk);
    }
    parse_multistatus(&body, &dir_url).map(Some)
}

/// Parse a `PROPFIND Depth: 1` multistatus body into entries, dropping the
/// entry for the listed collection itself.
fn parse_multistatus(body: &[u8], dir_url: &str) -> Result<Vec<RemoteEntry>, AppError> {
    let records = crate::services::sync_xml::records(
        body,
        "response",
        &["href", "collection", "getcontentlength", "getlastmodified"],
    )
    .map_err(|e| {
        AppError::localized(
            "webdav.propfind_invalid",
            format!("WebDAV 目录列表无法解析: {e}"),
            format!("Could not parse the WebDAV directory listing: {e}"),
        )
    })?;
    let dir_path = Url::parse(dir_url)
        .map(|u| u.path().trim_end_matches('/').to_string())
        .unwrap_or_default();
    let decode = |raw: &str| {
        percent_encoding::percent_decode_str(raw)
            .decode_utf8_lossy()
            .into_owned()
    };
    let decoded_dir = decode(&dir_path);

    let mut entries = Vec::new();
    for record in records {
        let Some(href) = record.get("href") else {
            continue;
        };
        // href may be absolute (`https://host/dav/x`) or a path (`/dav/x`)
        let path = match Url::parse(href) {
            Ok(u) => u.path().to_string(),
            Err(_) => href.clone(),
        };
        let path = decode(path.trim_end_matches('/'));
        if path == decoded_dir || path.is_empty() {
            continue;
        }
        let Some(name) = path.rsplit('/').next().filter(|n| !n.is_empty()) else {
            continue;
        };
        entries.push(RemoteEntry {
            name: name.to_string(),
            is_dir: record.contains_key("collection"),
            size: record
                .get("getcontentlength")
                .and_then(|v| v.parse::<u64>().ok()),
            modified_at: record
                .get("getlastmodified")
                .and_then(|v| chrono::DateTime::parse_from_rfc2822(v).ok())
                .map(|d| d.timestamp()),
        });
    }
    Ok(entries)
}

// ─── Internal helpers ────────────────────────────────────────

/// PROPFIND Depth=0 to check if a remote resource exists.
async fn propfind_exists(
    client: &reqwest::Client,
    url: &str,
    auth: &WebDavAuth,
) -> Result<bool, AppError> {
    let resp = apply_auth(
        client
            .request(method_propfind(), url)
            .header("Depth", "0")
            .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS)),
        auth,
    )
    .send()
    .await;
    match resp {
        Ok(r) => Ok(r.status().is_success() || r.status() == StatusCode::MULTI_STATUS),
        Err(e) => {
            log::warn!(
                "[WebDAV] PROPFIND check failed for {}: {e}",
                redact_url(url)
            );
            Ok(false)
        }
    }
}

// ─── Service detection & error helpers ───────────────────────

/// Check if a URL points to Jianguoyun (坚果云).
pub fn is_jianguoyun(url: &str) -> bool {
    Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_lowercase()))
        .map(|host| host.contains("jianguoyun.com") || host.contains("nutstore"))
        .unwrap_or(false)
}

/// Build an `AppError` with service-specific hints for WebDAV failures.
pub fn webdav_status_error(op: &str, status: StatusCode, url: &str) -> AppError {
    let safe_url = redact_url(url);
    let mut zh = format!("WebDAV {op} 失败: {status} ({safe_url})");
    let mut en = format!("WebDAV {op} failed: {status} ({safe_url})");
    let jgy = is_jianguoyun(url);

    if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
        if jgy {
            zh.push_str("。坚果云请使用「第三方应用密码」，并确认地址指向 /dav/ 下的目录。");
            en.push_str(
                ". For Jianguoyun, use an app-specific password and ensure the URL points under /dav/.",
            );
        } else {
            zh.push_str("。请检查 WebDAV 用户名、密码及目录读写权限。");
            en.push_str(". Please check WebDAV username/password and directory permissions.");
        }
    } else if jgy && (status == StatusCode::NOT_FOUND || status.is_redirection()) {
        zh.push_str("。坚果云常见原因：地址不在 /dav/ 可写目录下。");
        en.push_str(". Common Jianguoyun cause: URL is outside a writable /dav/ directory.");
    } else if op == "MKCOL" && status == StatusCode::CONFLICT {
        if jgy {
            zh.push_str("。坚果云不允许自动创建顶层文件夹，请先在网页端手动创建后重试。");
            en.push_str(
                ". Jianguoyun does not allow creating top-level folders automatically; create it manually first.",
            );
        } else {
            zh.push_str("。请确认上级目录存在。");
            en.push_str(". Please ensure the parent directory exists.");
        }
    }

    AppError::localized("webdav.http.status", zh, en)
}

fn redact_url(raw: &str) -> String {
    match Url::parse(raw) {
        Ok(mut parsed) => {
            let _ = parsed.set_username("");
            let _ = parsed.set_password(None);

            let mut out = format!("{}://", parsed.scheme());
            if let Some(host) = parsed.host_str() {
                out.push_str(host);
            }
            if let Some(port) = parsed.port() {
                out.push(':');
                out.push_str(&port.to_string());
            }
            out.push_str(parsed.path());

            let mut keys: Vec<String> = parsed.query_pairs().map(|(k, _)| k.into_owned()).collect();
            keys.sort();
            keys.dedup();
            if !keys.is_empty() {
                out.push_str("?[keys:");
                out.push_str(&keys.join(","));
                out.push(']');
            }
            out
        }
        Err(_) => raw.split('?').next().unwrap_or(raw).to_string(),
    }
}

fn response_too_large_error(url: &str, max_bytes: usize) -> AppError {
    let max_mb = max_bytes / 1024 / 1024;
    AppError::localized(
        "webdav.response_too_large",
        format!(
            "WebDAV 响应体超过上限（{} MB）: {}",
            max_mb,
            redact_url(url)
        ),
        format!(
            "WebDAV response body exceeds limit ({} MB): {}",
            max_mb,
            redact_url(url)
        ),
    )
}

fn ensure_content_length_within_limit(
    headers: &reqwest::header::HeaderMap,
    max_bytes: usize,
    url: &str,
) -> Result<(), AppError> {
    let Some(content_length) = headers.get(reqwest::header::CONTENT_LENGTH) else {
        return Ok(());
    };
    let Ok(raw) = content_length.to_str() else {
        return Ok(());
    };
    let Ok(value) = raw.parse::<u64>() else {
        return Ok(());
    };
    if value > max_bytes as u64 {
        return Err(response_too_large_error(url, max_bytes));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::{HeaderMap, HeaderValue, CONTENT_LENGTH};

    #[test]
    fn build_remote_url_encodes_path_segments() {
        let url = build_remote_url(
            "https://dav.example.com/remote.php/dav/files/demo/",
            &[
                "cc switch-sync".to_string(),
                "v2".to_string(),
                "db-v6".to_string(),
                "default profile".to_string(),
                "manifest.json".to_string(),
            ],
        )
        .unwrap();
        assert_eq!(
            url,
            "https://dav.example.com/remote.php/dav/files/demo/cc%20switch-sync/v2/db-v6/default%20profile/manifest.json"
        );
        assert!(!url.contains("//cc"), "should not have double-slash");
    }

    #[test]
    fn is_jianguoyun_detects_correctly() {
        assert!(is_jianguoyun("https://dav.jianguoyun.com/dav"));
        assert!(is_jianguoyun("https://dav.jianguoyun.com/dav/folder"));
        assert!(!is_jianguoyun("https://nextcloud.example.com/dav"));
    }

    #[test]
    fn path_segments_splits_correctly() {
        let segs: Vec<_> = path_segments("/a/b/c/").collect();
        assert_eq!(segs, vec!["a", "b", "c"]);

        let segs: Vec<_> = path_segments("single").collect();
        assert_eq!(segs, vec!["single"]);

        let segs: Vec<_> = path_segments("").collect();
        assert!(segs.is_empty());
    }

    #[test]
    fn auth_from_credentials_trims_and_rejects_blank() {
        assert!(auth_from_credentials("  ", "pass").is_none());
        let auth = auth_from_credentials(" user ", "pass");
        assert_eq!(auth, Some(("user".to_string(), Some("pass".to_string()))));
    }

    #[test]
    fn redact_url_hides_credentials_and_query_values() {
        let redacted = redact_url("https://alice:secret@example.com:8443/dav?token=abc&foo=1");
        assert_eq!(redacted, "https://example.com:8443/dav?[keys:foo,token]");
        assert!(!redacted.contains("secret"));
    }

    #[test]
    fn ensure_content_length_within_limit_accepts_missing_or_small_values() {
        let empty = HeaderMap::new();
        assert!(
            ensure_content_length_within_limit(&empty, 1024, "https://dav.example.com").is_ok()
        );

        let mut small = HeaderMap::new();
        small.insert(CONTENT_LENGTH, HeaderValue::from_static("1024"));
        assert!(
            ensure_content_length_within_limit(&small, 1024, "https://dav.example.com").is_ok()
        );
    }

    #[test]
    fn ensure_content_length_within_limit_rejects_oversized_values() {
        let mut large = HeaderMap::new();
        large.insert(CONTENT_LENGTH, HeaderValue::from_static("2048"));

        let err = ensure_content_length_within_limit(&large, 1024, "https://dav.example.com")
            .expect_err("oversized response should be rejected");
        assert!(
            err.to_string().contains("too large") || err.to_string().contains("超过"),
            "unexpected error: {err}"
        );
    }
}

#[cfg(test)]
mod retry_tests {
    /// SYNC-08 AC: a single transient 503 still results in an upload.
    #[tokio::test]
    async fn put_survives_one_transient_503() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let bodies = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let (hits2, bodies2) = (hits.clone(), bodies.clone());
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let n = hits2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let bodies = bodies2.clone();
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 4096];
                    loop {
                        if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            let head = String::from_utf8_lossy(&buf[..end]).to_ascii_lowercase();
                            let len = head
                                .lines()
                                .find_map(|l| l.strip_prefix("content-length:"))
                                .and_then(|v| v.trim().parse::<usize>().ok())
                                .unwrap_or(0);
                            if buf.len() >= end + 4 + len {
                                bodies.lock().unwrap().push(
                                    String::from_utf8_lossy(&buf[end + 4..end + 4 + len])
                                        .to_string(),
                                );
                                break;
                            }
                        }
                        match sock.read(&mut chunk).await {
                            Ok(0) | Err(_) => return,
                            Ok(k) => buf.extend_from_slice(&chunk[..k]),
                        }
                    }
                    let resp: &[u8] = if n == 0 {
                        b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    } else {
                        b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    };
                    let _ = sock.write_all(resp).await;
                });
            }
        });

        let url = format!("http://{addr}/dav/db.sql");
        super::put_bytes(&url, &None, b"payload".to_vec(), "application/sql")
            .await
            .expect("upload after one 503");
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 2);
        assert_eq!(
            *bodies.lock().unwrap(),
            vec!["payload".to_string(), "payload".to_string()],
            "the body is resent intact"
        );
    }

    /// SYNC-10: a file streams up with an explicit Content-Length and back down to a
    /// file with the same hash, without either side holding it in memory.
    #[tokio::test]
    async fn file_put_and_get_round_trip() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let stored = std::sync::Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
        let stored2 = stored.clone();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let stored = stored2.clone();
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = vec![0u8; 65536];
                    let (head, body_start, len) = loop {
                        match sock.read(&mut chunk).await {
                            Ok(0) | Err(_) => return,
                            Ok(n) => buf.extend_from_slice(&chunk[..n]),
                        }
                        if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            let head = String::from_utf8_lossy(&buf[..end]).to_ascii_lowercase();
                            let len = head
                                .lines()
                                .find_map(|l| l.strip_prefix("content-length:"))
                                .and_then(|v| v.trim().parse::<usize>().ok())
                                .unwrap_or(0);
                            break (head, end + 4, len);
                        }
                    };
                    while buf.len() < body_start + len {
                        match sock.read(&mut chunk).await {
                            Ok(0) | Err(_) => return,
                            Ok(n) => buf.extend_from_slice(&chunk[..n]),
                        }
                    }
                    if head.starts_with("put") {
                        *stored.lock().unwrap() = buf[body_start..body_start + len].to_vec();
                        let _ = sock
                            .write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                            .await;
                    } else {
                        let body = stored.lock().unwrap().clone();
                        let header = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = sock.write_all(header.as_bytes()).await;
                        let _ = sock.write_all(&body).await;
                    }
                });
            }
        });

        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("skills.zip");
        let data: Vec<u8> = (0..5_000_000u32).map(|i| (i % 253) as u8).collect();
        std::fs::write(&src, &data).unwrap();
        let url = format!("http://{addr}/dav/skills.zip");

        super::put_file(&url, &None, &src, "application/zip")
            .await
            .unwrap();
        assert_eq!(stored.lock().unwrap().len(), data.len());

        let dest = dir.path().join("down.zip");
        let (sha, size) = super::get_to_file(&url, &None, 10_000_000, &dest)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(size, data.len() as u64);
        assert_eq!(sha, crate::services::sync_protocol::sha256_hex(&data));
        assert_eq!(std::fs::read(&dest).unwrap(), data);

        // The size cap is enforced while streaming.
        let capped = dir.path().join("capped.zip");
        assert!(super::get_to_file(&url, &None, 1_000, &capped)
            .await
            .is_err());
    }
}

/// INFRA-11: WebDAV client against an in-process mock server (PROPFIND / MKCOL /
/// PUT / GET / HEAD / DELETE with Basic auth), covering happy and failure paths.
#[cfg(test)]
mod mock_server_tests {
    use super::*;
    use axum::{
        body::Bytes,
        extract::State,
        http::{HeaderMap, Method, StatusCode as AxStatus, Uri},
        response::{IntoResponse, Response},
        Router,
    };
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct Store {
        files: BTreeMap<String, Vec<u8>>,
        dirs: BTreeSet<String>,
    }

    type Shared = Arc<Mutex<Store>>;

    // "user:pass" base64
    const GOOD_AUTH: &str = "Basic dXNlcjpwYXNz";

    async fn handle(
        State(store): State<Shared>,
        method: Method,
        uri: Uri,
        headers: HeaderMap,
        body: Bytes,
    ) -> Response {
        if headers.get("authorization").and_then(|v| v.to_str().ok()) != Some(GOOD_AUTH) {
            return AxStatus::UNAUTHORIZED.into_response();
        }
        let path = uri.path().trim_end_matches('/').to_string();
        let mut store = store.lock().unwrap();
        match method.as_str() {
            "PROPFIND" => {
                if path.is_empty() || path == "/dav" || store.dirs.contains(&path) {
                    if headers.get("depth").and_then(|v| v.to_str().ok()) != Some("1") {
                        return AxStatus::MULTI_STATUS.into_response();
                    }
                    // Depth 1: the collection itself plus its direct children
                    let child = |p: &str| {
                        p.strip_prefix(&format!("{path}/"))
                            .is_some_and(|rest| !rest.is_empty() && !rest.contains('/'))
                    };
                    let mut xml = format!(
                        "<?xml version=\"1.0\"?><D:multistatus xmlns:D=\"DAV:\"><D:response><D:href>{path}/</D:href><D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop></D:propstat></D:response>"
                    );
                    for dir in store.dirs.iter().filter(|d| child(d)) {
                        xml.push_str(&format!(
                            "<D:response><D:href>{dir}/</D:href><D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop></D:propstat></D:response>"
                        ));
                    }
                    for (file, bytes) in store.files.iter().filter(|(f, _)| child(f)) {
                        xml.push_str(&format!(
                            "<D:response><D:href>{file}</D:href><D:propstat><D:prop><D:resourcetype/><D:getcontentlength>{}</D:getcontentlength><D:getlastmodified>Tue, 01 Dec 2026 10:00:00 GMT</D:getlastmodified></D:prop></D:propstat></D:response>",
                            bytes.len()
                        ));
                    }
                    xml.push_str("</D:multistatus>");
                    (AxStatus::MULTI_STATUS, xml).into_response()
                } else {
                    AxStatus::NOT_FOUND.into_response()
                }
            }
            "MKCOL" => {
                if store.dirs.insert(path) {
                    AxStatus::CREATED.into_response()
                } else {
                    AxStatus::METHOD_NOT_ALLOWED.into_response()
                }
            }
            "PUT" => {
                store.files.insert(path, body.to_vec());
                AxStatus::CREATED.into_response()
            }
            "GET" | "HEAD" => match store.files.get(&path) {
                Some(bytes) => {
                    let etag = format!("\"len-{}\"", bytes.len());
                    let body = if method == Method::HEAD {
                        Vec::new()
                    } else {
                        bytes.clone()
                    };
                    (AxStatus::OK, [("etag", etag)], body).into_response()
                }
                None => AxStatus::NOT_FOUND.into_response(),
            },
            "DELETE" => {
                if store.files.remove(&path).is_some() {
                    AxStatus::NO_CONTENT.into_response()
                } else {
                    AxStatus::NOT_FOUND.into_response()
                }
            }
            _ => AxStatus::METHOD_NOT_ALLOWED.into_response(),
        }
    }

    async fn start_mock() -> (String, Shared) {
        let store: Shared = Arc::default();
        let app = Router::new().fallback(handle).with_state(store.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        (format!("http://127.0.0.1:{port}/dav"), store)
    }

    fn good() -> WebDavAuth {
        auth_from_credentials("user", "pass")
    }

    #[tokio::test]
    async fn connection_test_accepts_multistatus_and_rejects_bad_credentials() {
        let (base, _) = start_mock().await;
        test_connection(&base, &good())
            .await
            .expect("207 is success");
        let err = test_connection(&base, &auth_from_credentials("user", "wrong"))
            .await
            .expect_err("401 must fail");
        assert!(err.to_string().contains("401"), "{err}");
    }

    #[tokio::test]
    async fn mkcol_creates_missing_dirs_and_tolerates_existing_ones() {
        let (base, store) = start_mock().await;
        let segments = vec!["cc-switch".to_string(), "v2".to_string()];
        ensure_remote_directories(&base, &segments, &good())
            .await
            .expect("create chain");
        // Second run: MKCOL answers 405, PROPFIND confirms the directory exists
        ensure_remote_directories(&base, &segments, &good())
            .await
            .expect("existing dirs are fine");
        let dirs = store.lock().unwrap().dirs.clone();
        assert!(dirs.contains("/dav/cc-switch") && dirs.contains("/dav/cc-switch/v2"));
    }

    #[tokio::test]
    async fn put_get_head_delete_round_trip() {
        let (base, _) = start_mock().await;
        let url = build_remote_url(&base, &["db.sql".to_string()]).unwrap();

        assert_eq!(
            get_bytes(&url, &good(), 1024).await.unwrap(),
            None,
            "404 → None"
        );
        assert_eq!(head_etag(&url, &good()).await.unwrap(), None);

        put_bytes(&url, &good(), b"hello".to_vec(), "application/sql")
            .await
            .expect("put");
        let (bytes, etag) = get_bytes(&url, &good(), 1024)
            .await
            .unwrap()
            .expect("found");
        assert_eq!(bytes, b"hello");
        assert_eq!(etag.as_deref(), Some("\"len-5\""));
        assert_eq!(
            head_etag(&url, &good()).await.unwrap().as_deref(),
            Some("\"len-5\"")
        );

        let too_big = get_bytes(&url, &good(), 3).await;
        assert!(too_big.is_err(), "response over max_bytes is rejected");

        delete_remote(&url, &good()).await.expect("delete");
        assert_eq!(get_bytes(&url, &good(), 1024).await.unwrap(), None);
    }

    #[tokio::test]
    async fn file_transfer_streams_through_the_server() {
        let (base, _) = start_mock().await;
        let url = build_remote_url(&base, &["skills.zip".to_string()]).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src.bin");
        let dst = dir.path().join("dst.bin");
        let payload: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&src, &payload).unwrap();

        put_file(&url, &good(), &src, "application/zip")
            .await
            .expect("put file");
        get_to_file(&url, &good(), 1 << 20, &dst)
            .await
            .expect("get file")
            .expect("remote file exists");
        assert_eq!(std::fs::read(&dst).unwrap(), payload);
    }

    #[tokio::test]
    async fn list_directory_returns_children_with_decoded_names() {
        let (base, _) = start_mock().await;
        let segs = vec!["root".to_string(), "shared".to_string()];
        let dir_url = build_remote_url(&base, &segs).unwrap();
        assert_eq!(
            list_directory(&dir_url, &good()).await.unwrap(),
            None,
            "missing collection → None"
        );

        ensure_remote_directories(&base, &segs, &good())
            .await
            .unwrap();
        ensure_remote_directories(
            &base,
            &["root".into(), "shared".into(), "sub".into()],
            &good(),
        )
        .await
        .unwrap();
        for name in ["Team A.json", "项目.json"] {
            let url =
                build_remote_url(&base, &[segs[0].clone(), segs[1].clone(), name.into()]).unwrap();
            put_bytes(&url, &good(), b"{}".to_vec(), "application/json")
                .await
                .unwrap();
        }

        let mut entries = list_directory(&dir_url, &good())
            .await
            .unwrap()
            .expect("collection exists");
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(entries.len(), 3, "{entries:?}");
        assert_eq!(entries[0].name, "Team A.json");
        assert_eq!(entries[0].size, Some(2));
        assert!(!entries[0].is_dir);
        assert!(entries[0].modified_at.is_some());
        assert_eq!(entries[1].name, "sub");
        assert!(entries[1].is_dir);
        assert_eq!(entries[2].name, "项目.json");

        let err = list_directory(&dir_url, &auth_from_credentials("user", "bad"))
            .await
            .expect_err("401 must fail");
        assert!(err.to_string().contains("401"), "{err}");
    }
}
