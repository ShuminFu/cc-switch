//! S3 HTTP transport layer.
//!
//! Low-level HTTP primitives for S3 operations (PUT, GET, HEAD).
//! Implements AWS Signature Version 4 request signing.
//! The sync protocol logic lives in the upcoming `s3_sync` module.

use reqwest::StatusCode;
use std::time::Duration;
use url::Url;

use crate::url_redact::redact_url_for_log;

use crate::error::AppError;
use crate::proxy::http_client;
use crate::services::remote_listing::parse_list_objects_v2;
use crate::services::sync_protocol::{
    conditional_header_unsupported, ConditionalPut, PutPrecondition,
};
use crate::services::webdav::path_segments;
use futures::StreamExt;
use reqwest::header::HeaderValue;

const DEFAULT_TIMEOUT_SECS: u64 = 30;
/// Timeout for large file transfers (PUT / GET of db.sql, skills.zip, etc.).
const TRANSFER_TIMEOUT_SECS: u64 = 300;
/// Upper bound for one `ListObjectsV2` response page (at most 1000 keys).
const MAX_LIST_PAGE_BYTES: usize = 8 * 1024 * 1024;
/// A listing stops after this many pages.
const MAX_LIST_PAGES: usize = 100;

// ─── Credentials ─────────────────────────────────────────────

/// S3-compatible storage credentials.
pub(crate) struct S3Credentials {
    pub access_key_id: String,
    pub secret_access_key: String,
    pub region: String,
    pub bucket: String,
    /// Custom endpoint host (e.g. `minio.example.com:9000`).
    /// Empty string means AWS official endpoint.
    pub endpoint: String,
}

// ─── URL construction ────────────────────────────────────────

/// Default S3 host suffix for an AWS region's partition.
///
/// China regions (`cn-*`) live in the `amazonaws.com.cn` partition; everything
/// else uses the global `amazonaws.com` domain.
fn aws_partition_suffix(region: &str) -> &'static str {
    if region.starts_with("cn-") {
        "amazonaws.com.cn"
    } else {
        "amazonaws.com"
    }
}

/// Regional S3 service host for `region` (e.g. `s3.cn-north-1.amazonaws.com.cn`).
fn aws_regional_host(region: &str) -> String {
    format!("s3.{}.{}", region, aws_partition_suffix(region))
}

/// Returns `true` when the endpoint is a standard AWS S3 service host
/// (`s3.<region>.amazonaws.com`, `s3.<region>.amazonaws.com.cn`, dual-stack, …)
/// that supports virtual-hosted-style addressing.
///
/// VPC interface endpoints (`*.vpce.amazonaws.com`) and anything that is not an
/// `s3.`/`s3-` host are treated as custom endpoints and used as given.
fn is_aws_service_host(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    let host = host.split(':').next().unwrap_or_default();
    (host.ends_with(".amazonaws.com") || host.ends_with(".amazonaws.com.cn"))
        && (host.starts_with("s3.") || host.starts_with("s3-"))
        && !host.contains(".vpce.")
}

/// Returns `true` for AWS official endpoints: empty (default AWS for the
/// region's partition) or a standard AWS S3 service host.
#[cfg(test)]
fn is_aws_endpoint(endpoint: &str) -> bool {
    if endpoint.is_empty() {
        return true;
    }
    let (_, rest) = split_scheme_host(endpoint);
    let authority = rest.split('/').next().unwrap_or_default();
    is_aws_service_host(authority)
}

/// Split an endpoint into its scheme and host-with-port parts.
///
/// Preserves the original scheme when one is provided, defaulting to `"https"`
/// when the endpoint is bare (no `://` prefix).
///
/// ```text
/// "http://minio:9000"           → ("http",  "minio:9000")
/// "https://storage.example.com" → ("https", "storage.example.com")
/// "minio:9000"                  → ("https", "minio:9000")
/// "storage.example.com"         → ("https", "storage.example.com")
/// ```
fn split_scheme_host(endpoint: &str) -> (&str, &str) {
    if let Some(rest) = endpoint.strip_prefix("http://") {
        ("http", rest.trim_end_matches('/'))
    } else if let Some(rest) = endpoint.strip_prefix("https://") {
        ("https", rest.trim_end_matches('/'))
    } else {
        ("https", endpoint.trim_end_matches('/'))
    }
}

/// Whether a custom S3 endpoint uses plaintext `http` to a non-loopback host.
/// An empty endpoint (AWS) or a bare host (defaults to https) is never insecure.
pub(crate) fn is_insecure_http_endpoint(endpoint: &str) -> bool {
    let endpoint = endpoint.trim();
    let (scheme, rest) = split_scheme_host(endpoint);
    if scheme != "http" {
        return false;
    }
    match Url::parse(&format!("http://{rest}")) {
        Ok(url) => !crate::services::webdav::is_loopback_url(&url),
        // Unparsable host: be conservative and treat it as remote.
        Err(_) => true,
    }
}

/// Refuse a plaintext `http` S3 endpoint on a non-loopback host unless the user
/// explicitly allowed insecure HTTP (the snapshot carries every provider API key).
pub fn ensure_endpoint_transport_allowed(
    endpoint: &str,
    allow_insecure_http: bool,
) -> Result<(), AppError> {
    if is_insecure_http_endpoint(endpoint) && !allow_insecure_http {
        return Err(AppError::localized(
            "s3.endpoint.insecure_http",
            "S3 端点使用未加密的 http，同步数据会以明文传输。请改用 https，或在设置中明确允许不安全的 HTTP。",
            "The S3 endpoint uses unencrypted http, so synced data travels in cleartext. Use https, or explicitly allow insecure HTTP in the settings.",
        ));
    }
    Ok(())
}

/// Encode a slash-delimited object key as RFC 3986 path segments.
///
/// Empty segments are dropped (so `a//b/` becomes `a/b`, matching WebDAV), and
/// every remaining segment is percent-encoded with the SigV4 rules. The result
/// is used verbatim both on the wire and as the canonical URI.
fn encode_key_path(key: &str) -> String {
    path_segments(key)
        .map(|seg| uri_encode(seg, true))
        .collect::<Vec<_>>()
        .join("/")
}

/// Resolve the request origin (`scheme://authority`) and the encoded path
/// prefix that precedes the object key.
///
/// - AWS endpoints use virtual-hosted style: origin `https://{bucket}.s3.{region}.{partition}`,
///   empty prefix.
/// - Custom endpoints use path style: origin `{scheme}://{host}`, prefix
///   `/{endpoint path}/{bucket}`.
fn origin_and_prefix(creds: &S3Credentials) -> (String, String) {
    let bucket = uri_encode(&creds.bucket, true);
    if creds.endpoint.is_empty() {
        return (
            format!("https://{}.{}", bucket, aws_regional_host(&creds.region)),
            String::new(),
        );
    }

    let (scheme, rest) = split_scheme_host(&creds.endpoint);
    let (authority, base_path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };

    if base_path.trim_matches('/').is_empty() && is_aws_service_host(authority) {
        let host = if authority.eq_ignore_ascii_case("s3.amazonaws.com") {
            aws_regional_host(&creds.region)
        } else {
            authority.to_string()
        };
        return (format!("{scheme}://{bucket}.{host}"), String::new());
    }

    let mut prefix = String::new();
    for seg in path_segments(base_path) {
        prefix.push('/');
        prefix.push_str(&uri_encode(seg, true));
    }
    prefix.push('/');
    prefix.push_str(&bucket);
    (format!("{scheme}://{authority}"), prefix)
}

/// Origin and encoded path (canonical URI) for an S3 object.
fn object_url_parts(creds: &S3Credentials, key: &str) -> (String, String) {
    let (origin, prefix) = origin_and_prefix(creds);
    (origin, format!("{}/{}", prefix, encode_key_path(key)))
}

/// Origin and encoded path (canonical URI) for the bucket root.
fn bucket_url_parts(creds: &S3Credentials) -> (String, String) {
    let (origin, prefix) = origin_and_prefix(creds);
    (origin, format!("{prefix}/"))
}

/// Build the full URL for an S3 object.
#[cfg(test)]
fn build_object_url(creds: &S3Credentials, key: &str) -> String {
    let (origin, path) = object_url_parts(creds, key);
    format!("{origin}{path}")
}

/// Full object URL, for tests in sibling modules.
#[cfg(test)]
pub(crate) fn object_url_for_test(creds: &S3Credentials, key: &str) -> String {
    build_object_url(creds, key)
}

/// Build the bucket-level URL (for HEAD bucket / test connection).
#[cfg(test)]
fn build_bucket_url(creds: &S3Credentials) -> String {
    let (origin, path) = bucket_url_parts(creds);
    format!("{origin}{path}")
}

/// A request target: the URL sent on the wire and the canonical URI that is
/// signed. Both are derived from the same encoded path string.
struct S3Target {
    url: Url,
    url_str: String,
    canonical_uri: String,
}

fn invalid_url_error(detail: impl std::fmt::Display) -> AppError {
    AppError::localized(
        "s3.url.invalid",
        format!("S3 URL 无效: {detail}"),
        format!("Invalid S3 URL: {detail}"),
    )
}

/// Parse `origin + path` and make sure the URL crate kept the path exactly as
/// encoded (e.g. it would collapse `.`/`..` segments), so the signed canonical
/// URI and the request path can never diverge.
fn make_target((origin, path): (String, String)) -> Result<S3Target, AppError> {
    let url_str = format!("{origin}{path}");
    let url = Url::parse(&url_str).map_err(invalid_url_error)?;
    if url.path() != path || url.query().is_some() || url.fragment().is_some() {
        return Err(invalid_url_error(format!(
            "path {} cannot be addressed exactly",
            redact_url_for_log(&url_str)
        )));
    }
    Ok(S3Target {
        url,
        url_str,
        canonical_uri: path,
    })
}

/// Bucket-root target of one `ListObjectsV2` page for the keys under `prefix`.
/// The query is encoded with the SigV4 rules (in canonical order), so what is
/// sent is exactly what [`sign_request`] signs.
fn list_objects_target(
    creds: &S3Credentials,
    prefix: &str,
    continuation_token: Option<&str>,
) -> Result<S3Target, AppError> {
    let mut target = make_target(bucket_url_parts(creds))?;
    let mut query = String::new();
    if let Some(token) = continuation_token {
        query.push_str("continuation-token=");
        query.push_str(&uri_encode(token, true));
        query.push('&');
    }
    query.push_str("delimiter=%2F&list-type=2&prefix=");
    query.push_str(&uri_encode(prefix, true));
    target.url.set_query(Some(&query));
    target.url_str = target.url.to_string();
    Ok(target)
}

fn header_value(name: &str, value: &str) -> Result<HeaderValue, AppError> {
    HeaderValue::from_str(value).map_err(|_| {
        AppError::localized(
            "s3.header.invalid",
            format!("S3 请求头 {name} 包含无效字符，请检查凭据、区域和端点设置"),
            format!(
                "S3 request header {name} contains invalid characters. Please check the credentials, region and endpoint."
            ),
        )
    })
}

// ─── Cryptographic helpers ───────────────────────────────────

fn hmac_sha256(key: &[u8], data: &[u8]) -> Vec<u8> {
    use hmac::{Hmac, Mac};
    type HmacSha256 = Hmac<sha2::Sha256>;
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

fn sha256_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(data))
}

/// Percent-encode following AWS Sig V4 rules (RFC 3986 unreserved characters only).
fn uri_encode(input: &str, encode_slash: bool) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b'/' if !encode_slash => out.push('/'),
            _ => {
                use std::fmt::Write;
                let _ = write!(out, "%{:02X}", byte);
            }
        }
    }
    out
}

// ─── AWS Signature V4 signing ────────────────────────────────

/// Sign an HTTP request using AWS Signature Version 4.
///
/// Mutates `headers` by adding `host`, `x-amz-date`, `x-amz-content-sha256`,
/// and the final `authorization` header.
///
/// `canonical_uri` must be the exact (already RFC 3986-encoded) path sent on
/// the wire; it is signed verbatim.
fn sign_request(
    method: &str,
    url: &Url,
    canonical_uri: &str,
    headers: &mut reqwest::header::HeaderMap,
    body_hash: &str,
    creds: &S3Credentials,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<(), AppError> {
    let timestamp = now.format("%Y%m%dT%H%M%SZ").to_string();
    let datestamp = now.format("%Y%m%d").to_string();

    // ── Step 1: Add required headers ──
    let host_value = match url.port() {
        Some(port) => format!("{}:{}", url.host_str().unwrap_or_default(), port),
        None => url.host_str().unwrap_or_default().to_string(),
    };
    headers.insert("host", header_value("host", &host_value)?);
    headers.insert("x-amz-date", header_value("x-amz-date", &timestamp)?);
    headers.insert(
        "x-amz-content-sha256",
        header_value("x-amz-content-sha256", body_hash)?,
    );

    // ── Step 2: Build canonical request ──

    // Canonical URI: the exact encoded path that is sent on the wire.
    let canonical_uri = if canonical_uri.is_empty() {
        "/"
    } else {
        canonical_uri
    };

    // Canonical query string — sorted, re-encoded per Sig V4 rules.
    let mut query_pairs: Vec<(String, String)> = url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    query_pairs.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let canonical_query = if query_pairs.is_empty() {
        String::new()
    } else {
        query_pairs
            .iter()
            .map(|(k, v)| format!("{}={}", uri_encode(k, true), uri_encode(v, true)))
            .collect::<Vec<_>>()
            .join("&")
    };

    // Canonical headers — sorted by lowercase name.
    let mut header_names: Vec<String> = headers.keys().map(|k| k.as_str().to_lowercase()).collect();
    header_names.sort();
    header_names.dedup();

    let canonical_headers: String = header_names
        .iter()
        .map(|name| {
            let value = headers
                .get(name.as_str())
                .map(|v| v.to_str().unwrap_or("").trim().to_string())
                .unwrap_or_default();
            format!("{}:{}\n", name, value)
        })
        .collect();

    let signed_headers = header_names.join(";");

    let canonical_request = format!(
        "{}\n{}\n{}\n{}\n{}\n{}",
        method, canonical_uri, canonical_query, canonical_headers, signed_headers, body_hash
    );

    // ── Step 3: Build string to sign ──
    let scope = format!("{}/{}/s3/aws4_request", datestamp, creds.region);
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{}\n{}\n{}",
        timestamp,
        scope,
        sha256_hex(canonical_request.as_bytes())
    );

    // ── Step 4: Derive signing key ──
    //   HMAC(HMAC(HMAC(HMAC("AWS4"+secret, date), region), "s3"), "aws4_request")
    let k_date = hmac_sha256(
        format!("AWS4{}", creds.secret_access_key).as_bytes(),
        datestamp.as_bytes(),
    );
    let k_region = hmac_sha256(&k_date, creds.region.as_bytes());
    let k_service = hmac_sha256(&k_region, b"s3");
    let k_signing = hmac_sha256(&k_service, b"aws4_request");

    // ── Step 5: Compute signature ──
    let sig_bytes = hmac_sha256(&k_signing, string_to_sign.as_bytes());
    let signature: String = sig_bytes.iter().map(|b| format!("{:02x}", b)).collect();

    // ── Step 6: Add Authorization header ──
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential={}/{}, SignedHeaders={}, Signature={}",
        creds.access_key_id, scope, signed_headers, signature
    );
    headers.insert(
        "authorization",
        header_value("authorization", &authorization)?,
    );
    Ok(())
}

// ─── Error helpers ───────────────────────────────────────────

fn s3_transport_error(
    key: &'static str,
    op_zh: &str,
    op_en: &str,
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

    AppError::localized(
        key,
        format!("S3 {op_zh}失败（{zh_reason}）"),
        format!("S3 {op_en} failed ({en_reason})"),
    )
}

fn s3_status_error(op: &str, status: StatusCode, url: &str) -> AppError {
    let safe_url = redact_url_for_log(url);
    let mut zh = format!("S3 {op} 失败: {status} ({safe_url})");
    let mut en = format!("S3 {op} failed: {status} ({safe_url})");

    if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
        zh.push_str("。请检查 Access Key ID 和 Secret Access Key。");
        en.push_str(". Please verify your Access Key ID and Secret Access Key.");
    } else if status == StatusCode::NOT_FOUND && op == "HEAD bucket" {
        zh.push_str("。请检查存储桶名称和区域是否正确。");
        en.push_str(". Please check the bucket name and region.");
    }

    AppError::localized("s3.http.status", zh, en)
}

fn response_too_large_error(url: &str, max_bytes: usize) -> AppError {
    let max_mb = max_bytes / 1024 / 1024;
    AppError::localized(
        "s3.response_too_large",
        format!(
            "S3 响应体超过上限（{} MB）: {}",
            max_mb,
            redact_url_for_log(url)
        ),
        format!(
            "S3 response body exceeds limit ({} MB): {}",
            max_mb,
            redact_url_for_log(url)
        ),
    )
}

fn ensure_content_length_within_limit(
    headers: &reqwest::header::HeaderMap,
    max_bytes: usize,
    url: &str,
) -> Result<(), AppError> {
    let Some(cl) = headers.get(reqwest::header::CONTENT_LENGTH) else {
        return Ok(());
    };
    let Ok(raw) = cl.to_str() else {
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

// ─── Transport functions ─────────────────────────────────────

/// Test S3 connectivity by sending HEAD to the bucket root.
pub(crate) async fn test_connection(creds: &S3Credentials) -> Result<(), AppError> {
    let target = make_target(bucket_url_parts(creds))?;

    let client = http_client::get();
    let body_hash = sha256_hex(b"");
    let mut headers = reqwest::header::HeaderMap::new();
    sign_request(
        "HEAD",
        &target.url,
        &target.canonical_uri,
        &mut headers,
        &body_hash,
        creds,
        chrono::Utc::now(),
    )?;

    let resp = client
        .head(target.url.as_str())
        .headers(headers)
        .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS))
        .send()
        .await
        .map_err(|e| s3_transport_error("s3.connection_failed", "连接", "connection", &e))?;

    if resp.status().is_success() {
        return Ok(());
    }
    Err(s3_status_error(
        "HEAD bucket",
        resp.status(),
        &target.url_str,
    ))
}

/// Upload bytes to an S3 object.
pub(crate) async fn put_object(
    creds: &S3Credentials,
    key: &str,
    bytes: Vec<u8>,
    content_type: &str,
) -> Result<(), AppError> {
    let target = make_target(object_url_parts(creds, key))?;

    let client = http_client::get();
    let body_hash = sha256_hex(&bytes);
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert("content-type", header_value("content-type", content_type)?);
    sign_request(
        "PUT",
        &target.url,
        &target.canonical_uri,
        &mut headers,
        &body_hash,
        creds,
        chrono::Utc::now(),
    )?;

    let resp = client
        .put(target.url.as_str())
        .headers(headers)
        .body(bytes)
        .timeout(Duration::from_secs(TRANSFER_TIMEOUT_SECS))
        .send()
        .await
        .map_err(|e| s3_transport_error("s3.put_failed", "PUT 请求", "PUT request", &e))?;

    if resp.status().is_success() {
        return Ok(());
    }
    Err(s3_status_error("PUT", resp.status(), &target.url_str))
}

/// Upload bytes to an S3 object guarded by an optional precondition
/// (S3 conditional writes: `If-Match` / `If-None-Match: *`).
///
/// 412 is reported as [`ConditionalPut::PreconditionFailed`]. A service that
/// rejects the conditional header (400/405/501, e.g. no conditional-write
/// support) gets the PUT once more without it.
pub(crate) async fn put_object_conditional(
    creds: &S3Credentials,
    key: &str,
    bytes: Vec<u8>,
    content_type: &str,
    precondition: Option<&PutPrecondition>,
) -> Result<ConditionalPut, AppError> {
    let target = make_target(object_url_parts(creds, key))?;
    let client = http_client::get();
    let body_hash = sha256_hex(&bytes);

    let build = |precondition: Option<&PutPrecondition>,
                 bytes: Vec<u8>|
     -> Result<reqwest::RequestBuilder, AppError> {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("content-type", header_value("content-type", content_type)?);
        if let Some(precondition) = precondition {
            let (name, value) = precondition.header();
            headers.insert(
                reqwest::header::HeaderName::from_static(name),
                header_value(name, &value)?,
            );
        }
        sign_request(
            "PUT",
            &target.url,
            &target.canonical_uri,
            &mut headers,
            &body_hash,
            creds,
            chrono::Utc::now(),
        )?;
        Ok(client
            .put(target.url.as_str())
            .headers(headers)
            .body(bytes)
            .timeout(Duration::from_secs(TRANSFER_TIMEOUT_SECS)))
    };
    let send = |precondition: Option<&PutPrecondition>, bytes: Vec<u8>| {
        let request = build(precondition, bytes);
        async move {
            request?
                .send()
                .await
                .map_err(|e| s3_transport_error("s3.put_failed", "PUT 请求", "PUT request", &e))
        }
    };

    let mut resp = send(precondition, bytes.clone()).await?;
    if resp.status() == StatusCode::PRECONDITION_FAILED && precondition.is_some() {
        return Ok(ConditionalPut::PreconditionFailed);
    }
    if precondition.is_some() && conditional_header_unsupported(resp.status().as_u16()) {
        log::info!(
            "[S3] Service rejected conditional PUT ({}), retrying without precondition",
            resp.status()
        );
        resp = send(None, bytes).await?;
    }
    if resp.status().is_success() {
        let etag = resp
            .headers()
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());
        return Ok(ConditionalPut::Written(etag));
    }
    Err(s3_status_error("PUT", resp.status(), &target.url_str))
}

/// Download an S3 object. Returns `None` if the object does not exist (404).
///
/// On success returns `(body_bytes, optional_etag)`.
pub(crate) async fn get_object(
    creds: &S3Credentials,
    key: &str,
    max_bytes: usize,
) -> Result<Option<(Vec<u8>, Option<String>)>, AppError> {
    let target = make_target(object_url_parts(creds, key))?;

    let client = http_client::get();
    let body_hash = sha256_hex(b"");
    let mut headers = reqwest::header::HeaderMap::new();
    sign_request(
        "GET",
        &target.url,
        &target.canonical_uri,
        &mut headers,
        &body_hash,
        creds,
        chrono::Utc::now(),
    )?;

    let resp = client
        .get(target.url.as_str())
        .headers(headers)
        .timeout(Duration::from_secs(TRANSFER_TIMEOUT_SECS))
        .send()
        .await
        .map_err(|e| s3_transport_error("s3.get_failed", "GET 请求", "GET request", &e))?;

    if resp.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(s3_status_error("GET", resp.status(), &target.url_str));
    }
    let etag = resp
        .headers()
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());

    let bytes = read_body_limited(resp, max_bytes, &target.url_str).await?;
    Ok(Some((bytes, etag)))
}

/// Read a response body of at most `max_bytes`, checking `Content-Length`
/// first and the streamed length as it arrives.
async fn read_body_limited(
    resp: reqwest::Response,
    max_bytes: usize,
    url: &str,
) -> Result<Vec<u8>, AppError> {
    ensure_content_length_within_limit(resp.headers(), max_bytes, url)?;
    let mut bytes = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| {
            AppError::localized(
                "s3.response_read_failed",
                format!("读取 S3 响应失败: {e}"),
                format!("Failed to read S3 response: {e}"),
            )
        })?;
        if bytes.len().saturating_add(chunk.len()) > max_bytes {
            return Err(response_too_large_error(url, max_bytes));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// HEAD an S3 object, returning `(etag, content_length)`. Returns `None` on 404.
pub(crate) async fn head_object_meta(
    creds: &S3Credentials,
    key: &str,
) -> Result<Option<(Option<String>, Option<u64>)>, AppError> {
    let target = make_target(object_url_parts(creds, key))?;

    let client = http_client::get();
    let body_hash = sha256_hex(b"");
    let mut headers = reqwest::header::HeaderMap::new();
    sign_request(
        "HEAD",
        &target.url,
        &target.canonical_uri,
        &mut headers,
        &body_hash,
        creds,
        chrono::Utc::now(),
    )?;

    let resp = client
        .head(target.url.as_str())
        .headers(headers)
        .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS))
        .send()
        .await
        .map_err(|e| s3_transport_error("s3.head_failed", "HEAD 请求", "HEAD request", &e))?;

    if resp.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(s3_status_error("HEAD", resp.status(), &target.url_str));
    }
    let etag = resp
        .headers()
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let size = resp
        .headers()
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok());
    Ok(Some((etag, size)))
}

/// Delete an S3 object. A missing object is not an error.
pub(crate) async fn delete_object(creds: &S3Credentials, key: &str) -> Result<(), AppError> {
    let target = make_target(object_url_parts(creds, key))?;

    let client = http_client::get();
    let body_hash = sha256_hex(b"");
    let mut headers = reqwest::header::HeaderMap::new();
    sign_request(
        "DELETE",
        &target.url,
        &target.canonical_uri,
        &mut headers,
        &body_hash,
        creds,
        chrono::Utc::now(),
    )?;

    let resp = client
        .delete(target.url.as_str())
        .headers(headers)
        .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS))
        .send()
        .await
        .map_err(|e| s3_transport_error("s3.delete_failed", "DELETE 请求", "DELETE request", &e))?;

    if resp.status().is_success() || resp.status() == StatusCode::NOT_FOUND {
        return Ok(());
    }
    Err(s3_status_error("DELETE", resp.status(), &target.url_str))
}

/// List the objects directly under `prefix` (`ListObjectsV2` with delimiter
/// `/`) as `(key, LastModified)`, following continuation tokens for at most
/// [`MAX_LIST_PAGES`] pages.
pub(crate) async fn list_objects(
    creds: &S3Credentials,
    prefix: &str,
) -> Result<Vec<(String, Option<String>)>, AppError> {
    let client = http_client::get();
    let mut objects = Vec::new();
    let mut continuation: Option<String> = None;
    for _ in 0..MAX_LIST_PAGES {
        let target = list_objects_target(creds, prefix, continuation.as_deref())?;
        let mut headers = reqwest::header::HeaderMap::new();
        sign_request(
            "GET",
            &target.url,
            &target.canonical_uri,
            &mut headers,
            &sha256_hex(b""),
            creds,
            chrono::Utc::now(),
        )?;
        let resp = client
            .get(target.url.as_str())
            .headers(headers)
            .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS))
            .send()
            .await
            .map_err(|e| {
                s3_transport_error("s3.list_failed", "列出对象请求", "list request", &e)
            })?;
        if !resp.status().is_success() {
            return Err(s3_status_error("LIST", resp.status(), &target.url_str));
        }
        let body = read_body_limited(resp, MAX_LIST_PAGE_BYTES, &target.url_str).await?;
        let page = parse_list_objects_v2(&String::from_utf8_lossy(&body));
        objects.extend(page.objects);
        match page.next_continuation_token {
            Some(next) if continuation.as_deref() != Some(next.as_str()) => {
                continuation = Some(next);
            }
            _ => return Ok(objects),
        }
    }
    log::warn!("[S3] Listing of {prefix} stopped after {MAX_LIST_PAGES} pages");
    Ok(objects)
}

// ─── Tests ───────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    #[test]
    fn insecure_http_endpoint_is_refused_unless_allowed() {
        use super::ensure_endpoint_transport_allowed as check;
        for ok in [
            "",
            "https://minio.example.com",
            "minio.example.com:9000",
            "http://127.0.0.1:9000",
            "http://localhost:9000/base",
        ] {
            assert!(check(ok, false).is_ok(), "{ok}");
        }
        for insecure in ["http://192.168.1.20:9000", "http://minio.lan/"] {
            assert!(check(insecure, false).is_err(), "{insecure}");
            assert!(check(insecure, true).is_ok(), "{insecure}");
        }
    }

    use super::*;
    use chrono::TimeZone;

    // ── Crypto helpers ──

    #[test]
    fn sha256_hex_empty_body() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn sha256_hex_known_value() {
        // From the AWS S3 documentation PUT Object example body.
        assert_eq!(
            sha256_hex(b"Welcome to Amazon S3."),
            "44ce7dd67c959e0d3524ffac1771dfbba87d2b6b4b4e99e42034a8b803f8b072"
        );
    }

    #[test]
    fn hmac_sha256_rfc2104_test_vector() {
        // HMAC-SHA256("key", "The quick brown fox jumps over the lazy dog")
        let result = hmac_sha256(b"key", b"The quick brown fox jumps over the lazy dog");
        let hex: String = result.iter().map(|b| format!("{:02x}", b)).collect();
        assert_eq!(
            hex,
            "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"
        );
    }

    // ── URL construction: virtual-hosted vs path-style ──

    #[test]
    fn build_object_url_virtual_hosted_style_aws() {
        let creds = test_creds("", "us-east-1", "mybucket");
        assert_eq!(
            build_object_url(&creds, "path/to/file.json"),
            "https://mybucket.s3.us-east-1.amazonaws.com/path/to/file.json"
        );
    }

    #[test]
    fn build_object_url_virtual_hosted_explicit_aws_endpoint() {
        let creds = test_creds(
            "s3.ap-northeast-1.amazonaws.com",
            "ap-northeast-1",
            "mybucket",
        );
        assert_eq!(
            build_object_url(&creds, "key.txt"),
            "https://mybucket.s3.ap-northeast-1.amazonaws.com/key.txt"
        );
    }

    #[test]
    fn build_object_url_path_style_custom_endpoint() {
        let creds = test_creds("minio.example.com:9000", "us-east-1", "mybucket");
        assert_eq!(
            build_object_url(&creds, "path/to/file.json"),
            "https://minio.example.com:9000/mybucket/path/to/file.json"
        );
    }

    #[test]
    fn build_object_url_strips_leading_slash_from_key() {
        let creds = test_creds("", "us-east-1", "b");
        assert_eq!(
            build_object_url(&creds, "/leading/slash.txt"),
            "https://b.s3.us-east-1.amazonaws.com/leading/slash.txt"
        );
    }

    #[test]
    fn build_bucket_url_aws() {
        let creds = test_creds("", "us-west-2", "testbucket");
        assert_eq!(
            build_bucket_url(&creds),
            "https://testbucket.s3.us-west-2.amazonaws.com/"
        );
    }

    #[test]
    fn build_bucket_url_custom_endpoint() {
        let creds = test_creds("storage.example.com", "us-east-1", "data");
        assert_eq!(
            build_bucket_url(&creds),
            "https://storage.example.com/data/"
        );
    }

    #[test]
    fn build_object_url_endpoint_with_trailing_slash() {
        let creds = test_creds("minio.local:9000/", "us-east-1", "b");
        assert_eq!(
            build_object_url(&creds, "k"),
            "https://minio.local:9000/b/k"
        );
    }

    #[test]
    fn build_object_url_endpoint_with_scheme_prefix() {
        let creds = test_creds("https://minio.local:9000", "us-east-1", "b");
        assert_eq!(
            build_object_url(&creds, "k"),
            "https://minio.local:9000/b/k"
        );
    }

    // ── HTTP scheme preservation (MinIO support) ──

    #[test]
    fn build_object_url_preserves_http_scheme() {
        let creds = test_creds("http://minio:9000", "us-east-1", "mybucket");
        let url = build_object_url(&creds, "path/to/file.json");
        assert!(
            url.starts_with("http://"),
            "expected http:// scheme, got: {url}"
        );
        assert_eq!(url, "http://minio:9000/mybucket/path/to/file.json");
    }

    #[test]
    fn build_object_url_preserves_https_scheme() {
        let creds = test_creds("https://storage.example.com", "us-east-1", "mybucket");
        let url = build_object_url(&creds, "path/to/file.json");
        assert!(
            url.starts_with("https://"),
            "expected https:// scheme, got: {url}"
        );
        assert_eq!(
            url,
            "https://storage.example.com/mybucket/path/to/file.json"
        );
    }

    #[test]
    fn build_object_url_bare_endpoint_defaults_to_https() {
        let creds = test_creds("minio:9000", "us-east-1", "mybucket");
        let url = build_object_url(&creds, "path/to/file.json");
        assert!(
            url.starts_with("https://"),
            "bare endpoint should default to https://, got: {url}"
        );
        assert_eq!(url, "https://minio:9000/mybucket/path/to/file.json");
    }

    #[test]
    fn build_bucket_url_preserves_http_scheme() {
        let creds = test_creds("http://minio:9000", "us-east-1", "data");
        let url = build_bucket_url(&creds);
        assert!(
            url.starts_with("http://"),
            "expected http:// scheme, got: {url}"
        );
        assert_eq!(url, "http://minio:9000/data/");
    }

    // ── Endpoint detection ──

    #[test]
    fn is_aws_endpoint_detection() {
        assert!(is_aws_endpoint(""), "empty string = AWS");
        assert!(is_aws_endpoint("s3.us-east-1.amazonaws.com"));
        assert!(is_aws_endpoint("s3.amazonaws.com"));
        assert!(!is_aws_endpoint("minio.example.com"));
        assert!(!is_aws_endpoint("storage.googleapis.com"));
        assert!(!is_aws_endpoint("r2.cloudflarestorage.com"));
    }

    // ── URI encoding ──

    #[test]
    fn uri_encode_preserves_unreserved_chars() {
        assert_eq!(
            uri_encode("hello-world_test.txt~v2", true),
            "hello-world_test.txt~v2"
        );
    }

    #[test]
    fn uri_encode_encodes_spaces_and_special_chars() {
        assert_eq!(uri_encode("hello world", true), "hello%20world");
        assert_eq!(uri_encode("a+b=c&d", true), "a%2Bb%3Dc%26d");
    }

    #[test]
    fn uri_encode_slash_handling() {
        assert_eq!(uri_encode("path/to/file", false), "path/to/file");
        assert_eq!(uri_encode("path/to/file", true), "path%2Fto%2Ffile");
    }

    // ── AWS Signature V4 signing ──

    #[test]
    fn sig_v4_signing_against_aws_test_vector() {
        // Based on the AWS documentation example: GET /?lifecycle
        // https://docs.aws.amazon.com/AmazonS3/latest/API/sig-v4-header-based-auth.html
        let creds = S3Credentials {
            access_key_id: "AKIAIOSFODNN7EXAMPLE".to_string(),
            secret_access_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".to_string(),
            region: "us-east-1".to_string(),
            bucket: "examplebucket".to_string(),
            endpoint: String::new(),
        };

        let now = chrono::Utc.with_ymd_and_hms(2013, 5, 24, 0, 0, 0).unwrap();
        let url = Url::parse("https://examplebucket.s3.amazonaws.com/?lifecycle").unwrap();
        let body_hash = sha256_hex(b"");

        let mut headers = reqwest::header::HeaderMap::new();
        sign_request("GET", &url, "/", &mut headers, &body_hash, &creds, now).unwrap();

        let auth = headers.get("authorization").unwrap().to_str().unwrap();

        // Verify credential scope
        assert!(
            auth.starts_with(
                "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request"
            ),
            "unexpected credential scope in: {auth}"
        );
        // Verify signed headers
        assert!(
            auth.contains("SignedHeaders=host;x-amz-content-sha256;x-amz-date"),
            "unexpected signed headers in: {auth}"
        );
        // Verify exact signature from AWS documentation
        assert!(
            auth.contains(
                "Signature=fea454ca298b7da1c68078a5d1bdbfbbe0d65c699e0f91ac7a200a0136783543"
            ),
            "signature mismatch in: {auth}"
        );
    }

    #[test]
    fn sig_v4_includes_content_type_when_present() {
        let creds = S3Credentials {
            access_key_id: "TESTKEY".to_string(),
            secret_access_key: "TESTSECRET".to_string(),
            region: "us-east-1".to_string(),
            bucket: "b".to_string(),
            endpoint: String::new(),
        };

        let now = chrono::Utc.with_ymd_and_hms(2024, 1, 1, 0, 0, 0).unwrap();
        let url = Url::parse("https://b.s3.us-east-1.amazonaws.com/key.json").unwrap();
        let body_hash = sha256_hex(b"{}");

        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("content-type", "application/json".parse().unwrap());
        sign_request(
            "PUT",
            &url,
            url.path(),
            &mut headers,
            &body_hash,
            &creds,
            now,
        )
        .unwrap();

        let auth = headers.get("authorization").unwrap().to_str().unwrap();
        // content-type must appear in the signed headers
        assert!(
            auth.contains("content-type"),
            "content-type should be in signed headers: {auth}"
        );
    }

    #[test]
    fn sig_v4_signing_key_derivation() {
        // Verify the signing key derivation chain independently.
        // Using the same AWS example credentials and date.
        let secret = "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY";
        let datestamp = "20130524";
        let region = "us-east-1";

        let k_date = hmac_sha256(format!("AWS4{}", secret).as_bytes(), datestamp.as_bytes());
        let k_region = hmac_sha256(&k_date, region.as_bytes());
        let k_service = hmac_sha256(&k_region, b"s3");
        let k_signing = hmac_sha256(&k_service, b"aws4_request");

        // The signing key should be a 32-byte value (256 bits).
        assert_eq!(k_signing.len(), 32);

        // Verify it is deterministic — computing again yields the same result.
        let k_date2 = hmac_sha256(format!("AWS4{}", secret).as_bytes(), datestamp.as_bytes());
        let k_region2 = hmac_sha256(&k_date2, region.as_bytes());
        let k_service2 = hmac_sha256(&k_region2, b"s3");
        let k_signing2 = hmac_sha256(&k_service2, b"aws4_request");
        assert_eq!(k_signing, k_signing2);
    }

    // ── Encoded keys: wire path == canonical URI (CCS-085) ──

    #[test]
    fn sig_v4_put_object_with_reserved_char_matches_aws_reference_vector() {
        // AWS documentation example "PUT Object": key `test$file.text`, whose
        // canonical URI is `/test%24file.text`.
        let creds = S3Credentials {
            access_key_id: "AKIAIOSFODNN7EXAMPLE".to_string(),
            secret_access_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".to_string(),
            region: "us-east-1".to_string(),
            bucket: "examplebucket".to_string(),
            endpoint: String::new(),
        };
        let path = format!("/{}", encode_key_path("test$file.text"));
        assert_eq!(path, "/test%24file.text");
        let target = make_target(("https://examplebucket.s3.amazonaws.com".to_string(), path))
            .expect("target");
        assert_eq!(target.url.path(), target.canonical_uri);

        let now = chrono::Utc.with_ymd_and_hms(2013, 5, 24, 0, 0, 0).unwrap();
        let body_hash = sha256_hex(b"Welcome to Amazon S3.");
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(
            "date",
            HeaderValue::from_static("Fri, 24 May 2013 00:00:00 GMT"),
        );
        headers.insert(
            "x-amz-storage-class",
            HeaderValue::from_static("REDUCED_REDUNDANCY"),
        );
        sign_request(
            "PUT",
            &target.url,
            &target.canonical_uri,
            &mut headers,
            &body_hash,
            &creds,
            now,
        )
        .unwrap();
        let auth = headers.get("authorization").unwrap().to_str().unwrap();
        assert!(
            auth.contains(
                "SignedHeaders=date;host;x-amz-content-sha256;x-amz-date;x-amz-storage-class"
            ),
            "unexpected signed headers in: {auth}"
        );
        assert!(
            auth.contains(
                "Signature=98ad721746da40c64f1a55b78f14c238d841ea1380cd77a1b5971af0ece108bd"
            ),
            "signature mismatch in: {auth}"
        );
    }

    #[test]
    fn sig_v4_list_objects_matches_aws_reference_vector() {
        // AWS documentation example "GET Bucket (List Objects)":
        // GET /?max-keys=2&prefix=J (CCS-225).
        let creds = S3Credentials {
            access_key_id: "AKIAIOSFODNN7EXAMPLE".to_string(),
            secret_access_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".to_string(),
            region: "us-east-1".to_string(),
            bucket: "examplebucket".to_string(),
            endpoint: String::new(),
        };
        let url =
            Url::parse("https://examplebucket.s3.amazonaws.com/?max-keys=2&prefix=J").unwrap();
        let now = chrono::Utc.with_ymd_and_hms(2013, 5, 24, 0, 0, 0).unwrap();
        let mut headers = reqwest::header::HeaderMap::new();
        sign_request(
            "GET",
            &url,
            "/",
            &mut headers,
            &sha256_hex(b""),
            &creds,
            now,
        )
        .unwrap();
        let auth = headers.get("authorization").unwrap().to_str().unwrap();
        assert!(
            auth.contains(
                "Signature=34b48302e7b5fa45bde8084f4b7868a86f0a534bc59db6670ed5711ef69dc6f7"
            ),
            "signature mismatch in: {auth}"
        );
    }

    #[test]
    fn list_objects_page_request_is_sent_exactly_as_signed() {
        // CCS-225: the prefix and continuation token are encoded once, in
        // canonical order, so the query on the wire is the canonical query.
        // The signature was computed independently from the SigV4 spec.
        let creds = S3Credentials {
            access_key_id: "AKIAIOSFODNN7EXAMPLE".to_string(),
            secret_access_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".to_string(),
            ..test_creds("http://127.0.0.1:9000", "us-east-1", "bucket")
        };
        let target = list_objects_target(
            &creds,
            "cc-switch-sync/v2/db-v6/a b+c/artifacts/",
            Some("tok/=+"),
        )
        .expect("target");
        let canonical_query = "continuation-token=tok%2F%3D%2B&delimiter=%2F&list-type=2\
                               &prefix=cc-switch-sync%2Fv2%2Fdb-v6%2Fa%20b%2Bc%2Fartifacts%2F";
        assert_eq!(target.canonical_uri, "/bucket/");
        assert_eq!(target.url.path(), "/bucket/");
        assert_eq!(target.url.query(), Some(canonical_query));
        assert_eq!(
            target.url_str,
            format!("http://127.0.0.1:9000/bucket/?{canonical_query}")
        );

        let now = chrono::Utc.with_ymd_and_hms(2013, 5, 24, 0, 0, 0).unwrap();
        let mut headers = reqwest::header::HeaderMap::new();
        sign_request(
            "GET",
            &target.url,
            &target.canonical_uri,
            &mut headers,
            &sha256_hex(b""),
            &creds,
            now,
        )
        .unwrap();
        let auth = headers.get("authorization").unwrap().to_str().unwrap();
        assert!(
            auth.contains(
                "Signature=f8505f7282f0bdfad1b63096719136b65967059a2c332b5d572461fdd387b0ef"
            ),
            "signature mismatch in: {auth}"
        );

        let first = list_objects_target(&creds, "root/artifacts/", None).expect("target");
        assert_eq!(
            first.url.query(),
            Some("delimiter=%2F&list-type=2&prefix=root%2Fartifacts%2F")
        );
    }

    #[test]
    fn special_profile_request_path_equals_signed_canonical_uri() {
        let creds = S3Credentials {
            access_key_id: "AKIAIOSFODNN7EXAMPLE".to_string(),
            secret_access_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".to_string(),
            region: "us-east-1".to_string(),
            bucket: "examplebucket".to_string(),
            endpoint: String::new(),
        };
        let key = "cc-switch-sync/v2/db-v6/a+b (mac)#1/db.sql";
        let target = make_target(object_url_parts(&creds, key)).expect("target");
        let expected = "/cc-switch-sync/v2/db-v6/a%2Bb%20%28mac%29%231/db.sql";
        assert_eq!(target.canonical_uri, expected);
        assert_eq!(target.url.path(), expected);
        assert_eq!(target.url.query(), None);
        assert_eq!(target.url.fragment(), None);
        assert_eq!(
            target.url.host_str(),
            Some("examplebucket.s3.us-east-1.amazonaws.com")
        );

        // Reference signature computed with an independent SigV4 implementation
        // over the canonical URI above.
        let now = chrono::Utc.with_ymd_and_hms(2013, 5, 24, 0, 0, 0).unwrap();
        let body_hash = sha256_hex(b"Welcome to Amazon S3.");
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("content-type", HeaderValue::from_static("application/sql"));
        sign_request(
            "PUT",
            &target.url,
            &target.canonical_uri,
            &mut headers,
            &body_hash,
            &creds,
            now,
        )
        .unwrap();
        let auth = headers.get("authorization").unwrap().to_str().unwrap();
        assert!(
            auth.contains(
                "Signature=f9ab59a345e2a950a8669ac924e7e8e50e09a7edc12d75ca677fcb7d96d57817"
            ),
            "signature mismatch in: {auth}"
        );
    }

    #[test]
    fn encode_key_path_normalizes_slashes_and_encodes_reserved_chars() {
        assert_eq!(encode_key_path("/team//v2/a b/"), "team/v2/a%20b");
        assert_eq!(
            encode_key_path("x/+=@:,()!$&'*;?#/y"),
            "x/%2B%3D%40%3A%2C%28%29%21%24%26%27%2A%3B%3F%23/y"
        );
    }

    #[test]
    fn make_target_rejects_dot_segments() {
        let creds = test_creds("", "us-east-1", "b");
        assert!(make_target(object_url_parts(&creds, "root/../x")).is_err());
        assert!(make_target(object_url_parts(&creds, "root/./x")).is_err());
    }

    #[test]
    fn path_style_endpoint_with_base_path_is_encoded_and_signed_as_sent() {
        let creds = test_creds("http://minio:9000/s3 api/", "us-east-1", "data");
        let target = make_target(object_url_parts(&creds, "p/q r")).expect("target");
        assert_eq!(target.canonical_uri, "/s3%20api/data/p/q%20r");
        assert_eq!(target.url.path(), target.canonical_uri);
        assert_eq!(
            target.url.as_str(),
            "http://minio:9000/s3%20api/data/p/q%20r"
        );
    }

    // ── AWS partitions ──

    #[test]
    fn aws_china_endpoint_keeps_china_partition_host() {
        let creds = test_creds(
            "https://s3.cn-north-1.amazonaws.com.cn",
            "cn-north-1",
            "mybucket",
        );
        assert_eq!(
            build_object_url(&creds, "k.json"),
            "https://mybucket.s3.cn-north-1.amazonaws.com.cn/k.json"
        );
        assert_eq!(
            build_bucket_url(&creds),
            "https://mybucket.s3.cn-north-1.amazonaws.com.cn/"
        );
    }

    #[test]
    fn default_endpoint_derives_partition_from_region() {
        let creds = test_creds("", "cn-northwest-1", "mybucket");
        assert_eq!(
            build_object_url(&creds, "k"),
            "https://mybucket.s3.cn-northwest-1.amazonaws.com.cn/k"
        );
        let creds = test_creds("", "eu-west-1", "mybucket");
        assert_eq!(
            build_object_url(&creds, "k"),
            "https://mybucket.s3.eu-west-1.amazonaws.com/k"
        );
    }

    #[test]
    fn vpc_endpoint_is_used_as_given() {
        let creds = test_creds(
            "https://bucket.vpce-0a1b2c3d-e4f5g6h7.s3.us-east-1.vpce.amazonaws.com",
            "us-east-1",
            "mybucket",
        );
        assert!(!is_aws_endpoint(&creds.endpoint));
        assert_eq!(
            build_object_url(&creds, "k"),
            "https://bucket.vpce-0a1b2c3d-e4f5g6h7.s3.us-east-1.vpce.amazonaws.com/mybucket/k"
        );
    }

    // ── Invalid header characters ──

    #[test]
    fn invalid_header_characters_return_error_instead_of_panicking() {
        let mut creds = test_creds("", "us-east-1", "b");
        creds.access_key_id = "AKID\nX".to_string();
        let target = make_target(object_url_parts(&creds, "k")).unwrap();
        let mut headers = reqwest::header::HeaderMap::new();
        let err = sign_request(
            "GET",
            &target.url,
            &target.canonical_uri,
            &mut headers,
            &sha256_hex(b""),
            &creds,
            chrono::Utc::now(),
        )
        .expect_err("control character in access key must be rejected");
        assert!(err.to_string().contains("authorization"), "{err}");

        let mut creds = test_creds("", "us-east-1", "b");
        creds.region = "us-east-1\u{7f}".to_string();
        let mut headers = reqwest::header::HeaderMap::new();
        assert!(sign_request(
            "GET",
            &target.url,
            &target.canonical_uri,
            &mut headers,
            &sha256_hex(b""),
            &creds,
            chrono::Utc::now(),
        )
        .is_err());

        assert!(header_value("content-type", "application/json\r\nX: y").is_err());
    }

    // ── Content-length check ──

    #[test]
    fn ensure_content_length_within_limit_rejects_oversized() {
        use reqwest::header::{HeaderMap, HeaderValue, CONTENT_LENGTH};
        let mut h = HeaderMap::new();
        h.insert(CONTENT_LENGTH, HeaderValue::from_static("2048"));
        assert!(ensure_content_length_within_limit(&h, 1024, "https://example.com").is_err());
    }

    #[test]
    fn ensure_content_length_within_limit_accepts_within_bounds() {
        use reqwest::header::{HeaderMap, HeaderValue, CONTENT_LENGTH};
        let mut h = HeaderMap::new();
        h.insert(CONTENT_LENGTH, HeaderValue::from_static("512"));
        assert!(ensure_content_length_within_limit(&h, 1024, "https://example.com").is_ok());

        let empty = HeaderMap::new();
        assert!(ensure_content_length_within_limit(&empty, 1024, "https://example.com").is_ok());
    }

    // ── Helper ──

    /// Serve one scripted response per connection; record each request head.
    async fn scripted_server(
        responses: Vec<&'static str>,
    ) -> (
        String,
        std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        tokio::task::JoinHandle<()>,
    ) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen_bg = seen.clone();
        let handle = tokio::spawn(async move {
            for response in responses {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                // Read headers + small body (Content-Length bytes).
                loop {
                    let n = socket.read(&mut chunk).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    let text = String::from_utf8_lossy(&buf).to_string();
                    if let Some(idx) = text.find("\r\n\r\n") {
                        let len = text
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                            })
                            .unwrap_or(0);
                        if buf.len() >= idx + 4 + len {
                            break;
                        }
                    }
                }
                seen_bg
                    .lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&buf).to_ascii_lowercase());
                let _ = socket
                    .write_all(
                        format!(
                            "HTTP/1.1 {response}\r\netag: \"new\"\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
                        )
                        .as_bytes(),
                    )
                    .await;
            }
        });
        (base, seen, handle)
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn conditional_put_maps_412_to_precondition_failed() {
        let _no_proxy = crate::test_support::loopback::ensure_no_proxy_for_loopback();
        let (base, seen, server) = scripted_server(vec!["412 Precondition Failed"]).await;
        let creds = test_creds(&base, "us-east-1", "bucket");
        let result = put_object_conditional(
            &creds,
            "manifest.json",
            b"{}".to_vec(),
            "application/json",
            Some(&PutPrecondition::IfMatch("\"old\"".to_string())),
        )
        .await
        .expect("no transport error");
        assert_eq!(result, ConditionalPut::PreconditionFailed);
        let requests = seen.lock().unwrap().clone();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].contains("if-match: \"old\""));
        server.abort();
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn conditional_put_retries_without_header_when_unsupported() {
        let _no_proxy = crate::test_support::loopback::ensure_no_proxy_for_loopback();
        let (base, seen, server) = scripted_server(vec!["501 Not Implemented", "200 OK"]).await;
        let creds = test_creds(&base, "us-east-1", "bucket");
        let result = put_object_conditional(
            &creds,
            "manifest.json",
            b"{}".to_vec(),
            "application/json",
            Some(&PutPrecondition::IfNoneMatch),
        )
        .await
        .expect("fallback upload succeeds");
        assert_eq!(result, ConditionalPut::Written(Some("\"new\"".to_string())));
        let requests = seen.lock().unwrap().clone();
        assert_eq!(requests.len(), 2);
        assert!(requests[0].contains("if-none-match: *"));
        assert!(!requests[1].contains("if-none-match"));
        server.abort();
    }

    fn test_creds(endpoint: &str, region: &str, bucket: &str) -> S3Credentials {
        S3Credentials {
            access_key_id: String::new(),
            secret_access_key: String::new(),
            region: region.to_string(),
            bucket: bucket.to_string(),
            endpoint: endpoint.to_string(),
        }
    }
}

// ─── Live integration tests (run with --ignored) ─────────────

#[cfg(test)]
mod integration_tests {
    use super::*;

    fn test_creds() -> S3Credentials {
        S3Credentials {
            access_key_id: std::env::var("S3_TEST_AK").expect("S3_TEST_AK env required"),
            secret_access_key: std::env::var("S3_TEST_SK").expect("S3_TEST_SK env required"),
            region: std::env::var("S3_TEST_REGION").unwrap_or_else(|_| "us-east-1".to_string()),
            bucket: std::env::var("S3_TEST_BUCKET").expect("S3_TEST_BUCKET env required"),
            endpoint: std::env::var("S3_TEST_ENDPOINT").unwrap_or_default(),
        }
    }

    #[tokio::test]
    #[ignore]
    async fn live_s3_connection() {
        crate::proxy::http_client::init(None).ok();
        let creds = test_creds();
        let result = test_connection(&creds).await;
        assert!(result.is_ok(), "Connection failed: {:?}", result.err());
        println!("PASS: test_connection OK");
    }

    #[tokio::test]
    #[ignore]
    async fn live_s3_put_get_head_roundtrip() {
        crate::proxy::http_client::init(None).ok();
        let creds = test_creds();
        let key = "cc-switch-sync/v2/default/_integration_test.json";
        let data = br#"{"test":true,"ts":12345}"#;

        // PUT
        let r = put_object(&creds, key, data.to_vec(), "application/json").await;
        assert!(r.is_ok(), "PUT failed: {:?}", r.err());
        println!("PASS: put_object {} bytes", data.len());

        // GET
        let r = get_object(&creds, key, 1 << 20).await;
        assert!(r.is_ok(), "GET failed: {:?}", r.err());
        let (body, etag) = r.unwrap().expect("should exist");
        assert_eq!(body, data);
        println!("PASS: get_object {} bytes, etag={:?}", body.len(), etag);

        // HEAD
        let r = head_object_meta(&creds, key).await;
        assert!(r.is_ok(), "HEAD failed: {:?}", r.err());
        assert_eq!(
            r.unwrap().and_then(|(_, size)| size),
            Some(data.len() as u64)
        );
        println!("PASS: head_object_meta OK");

        // DELETE (and deleting again is fine)
        delete_object(&creds, key).await.expect("DELETE");
        delete_object(&creds, key).await.expect("DELETE missing");
        assert!(head_object_meta(&creds, key).await.unwrap().is_none());
        println!("PASS: delete_object OK");

        // 404
        let r = get_object(&creds, "cc-switch-sync/_no_such_key", 1024).await;
        assert!(r.is_ok());
        assert!(r.unwrap().is_none());
        println!("PASS: get_object(404) returned None");

        println!("ALL LIVE S3 TESTS PASSED");
    }
}
