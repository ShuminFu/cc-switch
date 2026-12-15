//! S3 HTTP transport layer.
//!
//! Low-level HTTP primitives for S3 operations (PUT, GET, HEAD).
//! Implements AWS Signature Version 4 request signing.
//! The sync protocol logic lives in the upcoming `s3_sync` module.

use reqwest::StatusCode;
use std::time::Duration;
use url::Url;

use crate::error::AppError;
use crate::proxy::http_client;
use futures::StreamExt;

const DEFAULT_TIMEOUT_SECS: u64 = 30;
/// Timeout for large file transfers (PUT / GET of db.sql, skills.zip, etc.).
const TRANSFER_TIMEOUT_SECS: u64 = 300;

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

/// Returns `true` for AWS official endpoints: empty (the default regional
/// endpoint) or a host under `amazonaws.com` / `amazonaws.com.cn` (CCS-083:
/// matched on the host, not as a substring of the whole endpoint).
fn is_aws_endpoint(endpoint: &str) -> bool {
    if endpoint.is_empty() {
        return true;
    }
    let host = endpoint_host(endpoint);
    ["amazonaws.com", "amazonaws.com.cn"]
        .iter()
        .any(|domain| host == *domain || host.ends_with(&format!(".{domain}")))
}

/// Lowercase host of an endpoint, without scheme, port or path.
fn endpoint_host(endpoint: &str) -> String {
    let (_, rest) = split_scheme_host(endpoint);
    let host = rest.split('/').next().unwrap_or_default();
    let host = host.rsplit_once(':').map_or(host, |(h, _)| h);
    host.to_ascii_lowercase()
}

/// Host and scheme for virtual-hosted-style requests to AWS.
///
/// - empty endpoint: the regional endpoint, `s3.{region}.amazonaws.com`
///   (`.amazonaws.com.cn` for China regions);
/// - the legacy global `s3.amazonaws.com`: the regional endpoint as well, as
///   before, so requests are signed for the bucket's region;
/// - any other AWS host (China, FIPS, dual-stack, VPC endpoints such as
///   `s3-fips.us-east-1.amazonaws.com` or
///   `vpce-1a2b.s3.us-east-1.vpce.amazonaws.com`) is used as entered
///   (CCS-083: it was rewritten to the global commercial host).
fn aws_bucket_host(creds: &S3Credentials) -> (&str, String) {
    let regional = || {
        let suffix = if creds.region.starts_with("cn-") {
            "amazonaws.com.cn"
        } else {
            "amazonaws.com"
        };
        format!("{}.s3.{}.{suffix}", creds.bucket, creds.region)
    };
    if creds.endpoint.is_empty() {
        return ("https", regional());
    }
    let (scheme, rest) = split_scheme_host(&creds.endpoint);
    let host = rest.split('/').next().unwrap_or_default();
    if host.eq_ignore_ascii_case("s3.amazonaws.com") {
        return (scheme, regional());
    }
    // A VPC endpoint can be entered with the bucket already in front.
    if host
        .to_ascii_lowercase()
        .starts_with(&format!("{}.", creds.bucket.to_ascii_lowercase()))
    {
        return (scheme, host.to_string());
    }
    (scheme, format!("{}.{host}", creds.bucket))
}

/// SigV4-encode an object key: every byte outside the RFC 3986 unreserved
/// set is percent-encoded, per segment, `/` kept (CCS-083). The request path
/// is then already in canonical form, and `'`, `(`, `+`, `#`, `?`, ... can no
/// longer break the signature or cut the key short.
fn encode_object_key(key: &str) -> String {
    key.split('/')
        .map(|segment| uri_encode(segment, true))
        .collect::<Vec<_>>()
        .join("/")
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

/// Build the full URL for an S3 object.
///
/// - AWS endpoints use virtual-hosted style: `https://{bucket}.s3.{region}.amazonaws.com/{key}`
/// - Custom endpoints use path style:       `https://{endpoint}/{bucket}/{key}`
fn build_object_url(creds: &S3Credentials, key: &str) -> String {
    let key = encode_object_key(key.trim_start_matches('/'));
    if is_aws_endpoint(&creds.endpoint) {
        let (scheme, host) = aws_bucket_host(creds);
        format!("{scheme}://{host}/{key}")
    } else {
        let (scheme, host) = split_scheme_host(&creds.endpoint);
        format!("{}://{}/{}/{}", scheme, host, creds.bucket, key)
    }
}

/// Build the bucket-level URL (for HEAD bucket / test connection).
fn build_bucket_url(creds: &S3Credentials) -> String {
    if is_aws_endpoint(&creds.endpoint) {
        let (scheme, host) = aws_bucket_host(creds);
        format!("{scheme}://{host}/")
    } else {
        let (scheme, host) = split_scheme_host(&creds.endpoint);
        format!("{}://{}/{}/", scheme, host, creds.bucket)
    }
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
    uri_encode_bytes(input.as_bytes(), encode_slash)
}

fn uri_encode_bytes(input: &[u8], encode_slash: bool) -> String {
    let mut out = String::with_capacity(input.len());
    for &byte in input {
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

/// Decode `%XX` escapes (invalid escapes are kept literally).
fn percent_decode(input: &str) -> Vec<u8> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(value) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(value);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

/// SigV4 canonical URI of a request path: each segment decoded and encoded
/// once with the unreserved set (S3 uses single encoding). For paths built by
/// [`build_object_url`] this is the path itself (CCS-083).
fn canonical_uri_path(path: &str) -> String {
    if path.is_empty() {
        return "/".to_string();
    }
    path.split('/')
        .map(|segment| uri_encode_bytes(&percent_decode(segment), true))
        .collect::<Vec<_>>()
        .join("/")
}

// ─── AWS Signature V4 signing ────────────────────────────────

/// Sign an HTTP request using AWS Signature Version 4.
///
/// Mutates `headers` by adding `host`, `x-amz-date`, `x-amz-content-sha256`,
/// and the final `authorization` header.
fn sign_request(
    method: &str,
    url: &Url,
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

    // Canonical URI: the url crate leaves `!$&'()*+,;=:@` unencoded, but
    // SigV4 requires every byte outside the unreserved set to be encoded.
    let canonical_uri = canonical_uri_path(url.path());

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

/// Build a header value from user-influenced text (endpoint host, access key,
/// content type) without panicking on non-visible-ASCII input (SVC-15).
fn header_value(name: &str, value: &str) -> Result<reqwest::header::HeaderValue, AppError> {
    reqwest::header::HeaderValue::from_str(value).map_err(|_| {
        AppError::localized(
            "s3.header.invalid",
            format!("S3 请求头 {name} 含有无效字符，请检查端点和凭据"),
            format!(
                "S3 request header {name} contains invalid characters; check the endpoint and credentials."
            ),
        )
    })
}

// ─── Error helpers ───────────────────────────────────────────

/// Redact a URL for safe inclusion in error messages (strips query parameters).
fn redact_url(raw: &str) -> String {
    match Url::parse(raw) {
        Ok(parsed) => {
            let mut out = format!("{}://", parsed.scheme());
            if let Some(host) = parsed.host_str() {
                out.push_str(host);
            }
            if let Some(port) = parsed.port() {
                out.push(':');
                out.push_str(&port.to_string());
            }
            out.push_str(parsed.path());
            out
        }
        Err(_) => raw.split('?').next().unwrap_or(raw).to_string(),
    }
}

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

/// The `<Code>` of an S3 XML error body (`<Error><Code>…</Code>…`).
fn s3_error_code(body: &str) -> Option<&str> {
    let start = body.find("<Code>")? + "<Code>".len();
    let len = body[start..].find("</Code>")?;
    let code = body[start..start + len].trim();
    (!code.is_empty()).then_some(code)
}

/// Largest error body read to find the S3 error code.
const MAX_ERROR_BODY_BYTES: usize = 16 * 1024;

/// [`s3_status_error`] for a failed response, with the error code from its
/// XML body (CCS-083 / B10-22).
async fn s3_response_error(op: &str, resp: reqwest::Response, url: &str) -> AppError {
    let status = resp.status();
    let mut body = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(Ok(chunk)) = stream.next().await {
        body.extend_from_slice(&chunk);
        if body.len() >= MAX_ERROR_BODY_BYTES {
            break;
        }
    }
    let text = String::from_utf8_lossy(&body);
    s3_status_error_with_code(op, status, url, s3_error_code(&text))
}

fn s3_status_error(op: &str, status: StatusCode, url: &str) -> AppError {
    s3_status_error_with_code(op, status, url, None)
}

/// Status error with a hint chosen from the S3 error code when there is one:
/// a 403 is not always a wrong key (CCS-083).
fn s3_status_error_with_code(
    op: &str,
    status: StatusCode,
    url: &str,
    code: Option<&str>,
) -> AppError {
    let safe_url = redact_url(url);
    let mut zh = format!("S3 {op} 失败: {status} ({safe_url})");
    let mut en = format!("S3 {op} failed: {status} ({safe_url})");

    let coded: Option<(&'static str, &str, &str)> = match code {
        Some("SignatureDoesNotMatch") => Some((
            "s3.http.signature_mismatch",
            "。请求签名不匹配：请检查 Secret Access Key；若密钥无误，请检查端点是否会改写请求路径。",
            ". The request signature does not match: check the Secret Access Key; if it is correct, check that the endpoint does not rewrite the request path.",
        )),
        Some("RequestTimeTooSkewed") => Some((
            "s3.http.clock_skew",
            "。本机时间与服务器相差过大，请同步系统时钟后重试。",
            ". This computer's clock differs too much from the server's; synchronize the system clock and retry.",
        )),
        Some("AuthorizationHeaderMalformed") => Some((
            "s3.http.region_mismatch",
            "。授权头无效，通常是区域填写错误：请检查区域是否与存储桶所在区域一致。",
            ". The authorization header is malformed, usually because of a wrong region: check that the region matches the bucket's.",
        )),
        Some("InvalidAccessKeyId") => Some((
            "s3.http.invalid_access_key",
            "。Access Key ID 不存在，请检查 Access Key ID。",
            ". The Access Key ID does not exist; check the Access Key ID.",
        )),
        Some("AccessDenied") => Some((
            "s3.http.access_denied",
            "。访问被拒绝：请检查该密钥对此存储桶和路径的权限。",
            ". Access denied: check this key's permissions for the bucket and path.",
        )),
        _ => None,
    };
    if let Some((key, zh_hint, en_hint)) = coded {
        zh.push_str(zh_hint);
        en.push_str(en_hint);
        return AppError::localized(key, zh, en);
    }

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
        format!("S3 响应体超过上限（{} MB）: {}", max_mb, redact_url(url)),
        format!(
            "S3 response body exceeds limit ({} MB): {}",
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
    let url_str = build_bucket_url(creds);
    let url = Url::parse(&url_str).map_err(|e| {
        AppError::localized(
            "s3.url.invalid",
            format!("S3 URL 无效: {e}"),
            format!("Invalid S3 URL: {e}"),
        )
    })?;

    let client = http_client::get();
    let body_hash = sha256_hex(b"");
    let mut headers = reqwest::header::HeaderMap::new();
    sign_request(
        "HEAD",
        &url,
        &mut headers,
        &body_hash,
        creds,
        chrono::Utc::now(),
    )?;

    let resp = client
        .head(url.as_str())
        .headers(headers)
        .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS))
        .send()
        .await
        .map_err(|e| s3_transport_error("s3.connection_failed", "连接", "connection", &e))?;

    if resp.status().is_success() {
        return Ok(());
    }
    Err(s3_status_error("HEAD bucket", resp.status(), &url_str))
}

/// Result of a conditional PUT.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PutOutcome {
    Stored,
    /// `412 Precondition Failed` / `409 ConditionalRequestConflict`: the
    /// object changed since the ETag passed as `If-Match` was observed.
    PreconditionFailed,
}

/// Whether the endpoint is known to honour `If-Match` on PutObject.
///
/// AWS S3 supports conditional writes; S3-compatible services vary (some
/// ignore the header, some reject it), so they rely on the manifest-hash
/// comparison done before the upload instead.
pub(crate) fn supports_conditional_put(creds: &S3Credentials) -> bool {
    is_aws_endpoint(&creds.endpoint)
}

/// Upload bytes to an S3 object, sending `If-Match: <etag>` when set so the
/// write only succeeds if the object is still the one that was checked.
pub(crate) async fn put_object_if_match(
    creds: &S3Credentials,
    key: &str,
    bytes: Vec<u8>,
    content_type: &str,
    if_match: Option<&str>,
) -> Result<PutOutcome, AppError> {
    let url_str = build_object_url(creds, key);
    let url = Url::parse(&url_str).map_err(|e| {
        AppError::localized(
            "s3.url.invalid",
            format!("S3 URL 无效: {e}"),
            format!("Invalid S3 URL: {e}"),
        )
    })?;

    let client = http_client::get();
    let body_hash = sha256_hex(&bytes);
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert("content-type", header_value("content-type", content_type)?);
    if let Some(etag) = if_match {
        let value = reqwest::header::HeaderValue::from_str(etag).map_err(|_| {
            AppError::localized(
                "s3.etag.invalid",
                "S3 ETag 无效",
                "Invalid S3 ETag for conditional upload.",
            )
        })?;
        // Inserted before signing so it is covered by the SigV4 signature.
        headers.insert(reqwest::header::IF_MATCH, value);
    }
    sign_request(
        "PUT",
        &url,
        &mut headers,
        &body_hash,
        creds,
        chrono::Utc::now(),
    )?;

    let resp = client
        .put(url.as_str())
        .headers(headers)
        .body(bytes)
        .timeout(Duration::from_secs(TRANSFER_TIMEOUT_SECS))
        .send()
        .await
        .map_err(|e| s3_transport_error("s3.put_failed", "PUT 请求", "PUT request", &e))?;

    let status = resp.status();
    if status.is_success() {
        return Ok(PutOutcome::Stored);
    }
    if if_match.is_some()
        && (status == StatusCode::PRECONDITION_FAILED || status == StatusCode::CONFLICT)
    {
        return Ok(PutOutcome::PreconditionFailed);
    }
    Err(s3_response_error("PUT", resp, &url_str).await)
}

/// Download an S3 object. Returns `None` if the object does not exist (404).
///
/// On success returns `(body_bytes, optional_etag)`.
pub(crate) async fn get_object(
    creds: &S3Credentials,
    key: &str,
    max_bytes: usize,
) -> Result<Option<(Vec<u8>, Option<String>)>, AppError> {
    let url_str = build_object_url(creds, key);
    let url = Url::parse(&url_str).map_err(|e| {
        AppError::localized(
            "s3.url.invalid",
            format!("S3 URL 无效: {e}"),
            format!("Invalid S3 URL: {e}"),
        )
    })?;

    let client = http_client::get();
    let body_hash = sha256_hex(b"");
    let mut headers = reqwest::header::HeaderMap::new();
    sign_request(
        "GET",
        &url,
        &mut headers,
        &body_hash,
        creds,
        chrono::Utc::now(),
    )?;

    let resp = client
        .get(url.as_str())
        .headers(headers)
        .timeout(Duration::from_secs(TRANSFER_TIMEOUT_SECS))
        .send()
        .await
        .map_err(|e| s3_transport_error("s3.get_failed", "GET 请求", "GET request", &e))?;

    if resp.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(s3_response_error("GET", resp, &url_str).await);
    }
    ensure_content_length_within_limit(resp.headers(), max_bytes, &url_str)?;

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
                "s3.response_read_failed",
                format!("读取 S3 响应失败: {e}"),
                format!("Failed to read S3 response: {e}"),
            )
        })?;
        if bytes.len().saturating_add(chunk.len()) > max_bytes {
            return Err(response_too_large_error(&url_str, max_bytes));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(Some((bytes, etag)))
}

/// Retrieve the ETag of an S3 object via HEAD. Returns `None` on 404.
pub(crate) async fn head_object(
    creds: &S3Credentials,
    key: &str,
) -> Result<Option<String>, AppError> {
    Ok(head_headers(creds, key).await?.and_then(|headers| {
        headers
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string())
    }))
}

/// Size of an S3 object from the `Content-Length` of a HEAD: `None` on 404
/// or when the server sends no length.
pub(crate) async fn object_content_length(
    creds: &S3Credentials,
    key: &str,
) -> Result<Option<u64>, AppError> {
    Ok(head_headers(creds, key)
        .await?
        .and_then(|headers| crate::services::sync_transport::content_length(&headers)))
}

/// DELETE an S3 object; 404 counts as deleted. Used only to remove sync
/// blobs no manifest references any more (CCS-067).
pub(crate) async fn delete_object(creds: &S3Credentials, key: &str) -> Result<(), AppError> {
    let url_str = build_object_url(creds, key);
    let url = Url::parse(&url_str).map_err(|e| {
        AppError::localized(
            "s3.url.invalid",
            format!("S3 URL 无效: {e}"),
            format!("Invalid S3 URL: {e}"),
        )
    })?;
    let client = http_client::get();
    let body_hash = sha256_hex(b"");
    let mut headers = reqwest::header::HeaderMap::new();
    sign_request(
        "DELETE",
        &url,
        &mut headers,
        &body_hash,
        creds,
        chrono::Utc::now(),
    )?;
    let resp = client
        .delete(url.as_str())
        .headers(headers)
        .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS))
        .send()
        .await
        .map_err(|e| s3_transport_error("s3.delete_failed", "DELETE 请求", "DELETE request", &e))?;
    if resp.status().is_success() || resp.status() == StatusCode::NOT_FOUND {
        return Ok(());
    }
    Err(s3_response_error("DELETE", resp, &url_str).await)
}

async fn head_headers(
    creds: &S3Credentials,
    key: &str,
) -> Result<Option<reqwest::header::HeaderMap>, AppError> {
    let url_str = build_object_url(creds, key);
    let url = Url::parse(&url_str).map_err(|e| {
        AppError::localized(
            "s3.url.invalid",
            format!("S3 URL 无效: {e}"),
            format!("Invalid S3 URL: {e}"),
        )
    })?;

    let client = http_client::get();
    let body_hash = sha256_hex(b"");
    let mut headers = reqwest::header::HeaderMap::new();
    sign_request(
        "HEAD",
        &url,
        &mut headers,
        &body_hash,
        creds,
        chrono::Utc::now(),
    )?;

    let resp = client
        .head(url.as_str())
        .headers(headers)
        .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS))
        .send()
        .await
        .map_err(|e| s3_transport_error("s3.head_failed", "HEAD 请求", "HEAD request", &e))?;

    if resp.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(s3_status_error("HEAD", resp.status(), &url_str));
    }
    Ok(Some(resp.headers().clone()))
}

// ─── Tests ───────────────────────────────────────────────────

#[cfg(test)]
mod tests {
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
        sign_request("GET", &url, &mut headers, &body_hash, &creds, now).unwrap();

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
        sign_request("PUT", &url, &mut headers, &body_hash, &creds, now).unwrap();

        let auth = headers.get("authorization").unwrap().to_str().unwrap();
        // content-type must appear in the signed headers
        assert!(
            auth.contains("content-type"),
            "content-type should be in signed headers: {auth}"
        );
    }

    #[test]
    fn signer_rejects_invalid_header_text_instead_of_panicking() {
        let creds = S3Credentials {
            access_key_id: "AKIA\u{7f}BAD".to_string(),
            secret_access_key: "secret".to_string(),
            region: "us-east-1".to_string(),
            bucket: "b".to_string(),
            endpoint: "http://minio.local:9000".to_string(),
        };
        let now = chrono::Utc.with_ymd_and_hms(2024, 1, 1, 0, 0, 0).unwrap();
        let url = Url::parse("http://minio.local:9000/b/key.json").unwrap();
        let mut headers = reqwest::header::HeaderMap::new();
        let err = sign_request("GET", &url, &mut headers, &sha256_hex(b""), &creds, now)
            .expect_err("control char in access key must not panic");
        assert!(
            err.to_string().contains("authorization") || matches!(err, AppError::Localized { .. })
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

    // ── Redact URL ──

    #[test]
    fn redact_url_strips_query_params() {
        let r = redact_url(
            "https://mybucket.s3.us-east-1.amazonaws.com/file.txt?X-Amz-Credential=AKID&X-Amz-Signature=abc",
        );
        assert!(!r.contains("AKID"));
        assert!(!r.contains("abc"));
        assert!(r.contains("mybucket.s3.us-east-1.amazonaws.com"));
        assert!(r.contains("/file.txt"));
    }

    #[test]
    fn redact_url_preserves_path() {
        let r = redact_url("https://minio.local:9000/bucket/path/to/file.json");
        assert_eq!(r, "https://minio.local:9000/bucket/path/to/file.json");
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

    // ── CCS-083: key encoding ──

    /// AWS documentation example "GET Object" (examplebucket/test.txt with a
    /// Range header): the path goes through the canonical request unchanged.
    #[test]
    fn sig_v4_get_object_matches_aws_reference_signature() {
        let creds = S3Credentials {
            access_key_id: "AKIAIOSFODNN7EXAMPLE".to_string(),
            secret_access_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".to_string(),
            region: "us-east-1".to_string(),
            bucket: "examplebucket".to_string(),
            endpoint: String::new(),
        };
        let now = chrono::Utc.with_ymd_and_hms(2013, 5, 24, 0, 0, 0).unwrap();
        let url = Url::parse("https://examplebucket.s3.amazonaws.com/test.txt").unwrap();
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("range", "bytes=0-9".parse().unwrap());
        sign_request("GET", &url, &mut headers, &sha256_hex(b""), &creds, now).unwrap();
        let auth = headers.get("authorization").unwrap().to_str().unwrap();
        assert!(
            auth.ends_with(
                "Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
            ),
            "{auth}"
        );
    }

    /// Every sub-delim the url crate leaves raw in paths is percent-encoded in
    /// the request path, and that path is exactly the SigV4 canonical URI.
    #[test]
    fn object_keys_with_reserved_characters_are_sigv4_encoded() {
        let creds = test_creds("minio.example.com:9000", "us-east-1", "b");
        for (c, encoded) in [
            ('\'', "%27"),
            ('(', "%28"),
            (')', "%29"),
            ('!', "%21"),
            ('*', "%2A"),
            ('@', "%40"),
            (':', "%3A"),
            ('+', "%2B"),
            (',', "%2C"),
            (';', "%3B"),
            ('=', "%3D"),
            ('$', "%24"),
            ('&', "%26"),
        ] {
            let key = format!("root/a{c}b/db.sql");
            let url = Url::parse(&build_object_url(&creds, &key)).unwrap();
            let expected = format!("/b/root/a{encoded}b/db.sql");
            assert_eq!(url.path(), expected, "request path for {c:?}");
            assert_eq!(
                canonical_uri_path(url.path()),
                expected,
                "canonical URI for {c:?}"
            );
        }

        let url = Url::parse(&build_object_url(&creds, "my root/it's (1)/db.sql")).unwrap();
        assert_eq!(url.path(), "/b/my%20root/it%27s%20%281%29/db.sql");
        assert!(url.query().is_none() && url.fragment().is_none());
        // '#' and '?' stay in the key instead of starting a fragment/query.
        let url = Url::parse(&build_object_url(&creds, "root/a#b?c/db.sql")).unwrap();
        assert_eq!(url.path(), "/b/root/a%23b%3Fc/db.sql");
    }

    /// The canonical URI is computed from the path, so a path that was not
    /// pre-encoded still signs as S3 will verify it.
    #[test]
    fn canonical_uri_encodes_raw_sub_delims_once() {
        let url = Url::parse("https://b.s3.us-east-1.amazonaws.com/it's(1)/a%20b").unwrap();
        assert_eq!(canonical_uri_path(url.path()), "/it%27s%281%29/a%20b");
        assert_eq!(canonical_uri_path(""), "/");
        assert_eq!(canonical_uri_path("/"), "/");
    }

    // ── CCS-083: AWS partitions and special endpoints ──

    #[test]
    fn aws_china_fips_dualstack_and_vpc_endpoints_keep_their_host() {
        let cases = [
            (
                "s3.cn-north-1.amazonaws.com.cn",
                "cn-north-1",
                "https://mybucket.s3.cn-north-1.amazonaws.com.cn/k",
            ),
            (
                "s3-fips.us-east-1.amazonaws.com",
                "us-east-1",
                "https://mybucket.s3-fips.us-east-1.amazonaws.com/k",
            ),
            (
                "s3.dualstack.eu-west-1.amazonaws.com",
                "eu-west-1",
                "https://mybucket.s3.dualstack.eu-west-1.amazonaws.com/k",
            ),
            (
                "https://vpce-1a2b3c4d-5e6f.s3.us-east-1.vpce.amazonaws.com",
                "us-east-1",
                "https://mybucket.vpce-1a2b3c4d-5e6f.s3.us-east-1.vpce.amazonaws.com/k",
            ),
            (
                "https://mybucket.vpce-1a2b3c4d-5e6f.s3.us-east-1.vpce.amazonaws.com",
                "us-east-1",
                "https://mybucket.vpce-1a2b3c4d-5e6f.s3.us-east-1.vpce.amazonaws.com/k",
            ),
            // Legacy global endpoint: regional host, as before.
            (
                "s3.amazonaws.com",
                "us-west-2",
                "https://mybucket.s3.us-west-2.amazonaws.com/k",
            ),
            // Default endpoint in a China region.
            (
                "",
                "cn-northwest-1",
                "https://mybucket.s3.cn-northwest-1.amazonaws.com.cn/k",
            ),
        ];
        for (endpoint, region, expected) in cases {
            let creds = test_creds(endpoint, region, "mybucket");
            assert_eq!(build_object_url(&creds, "k"), expected, "{endpoint}");
            assert!(supports_conditional_put(&creds), "{endpoint} is AWS");
        }
        let creds = test_creds("s3.cn-north-1.amazonaws.com.cn", "cn-north-1", "mybucket");
        assert_eq!(
            build_bucket_url(&creds),
            "https://mybucket.s3.cn-north-1.amazonaws.com.cn/"
        );
    }

    #[test]
    fn hosts_that_only_mention_amazonaws_are_not_aws() {
        assert!(!is_aws_endpoint("amazonaws.com.example.org"));
        assert!(!is_aws_endpoint("https://notamazonaws.com"));
        assert!(!is_aws_endpoint("minio.local/amazonaws.com"));
        assert!(is_aws_endpoint("https://S3.EU-WEST-1.AMAZONAWS.COM:443"));
    }

    // ── CCS-083 / B10-22: error codes from the response body ──

    #[test]
    fn s3_error_codes_map_to_distinct_messages() {
        let body = |code: &str| {
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Error><Code>{code}</Code><Message>m</Message></Error>"
            )
        };
        let mut keys = Vec::new();
        for code in [
            "SignatureDoesNotMatch",
            "RequestTimeTooSkewed",
            "AuthorizationHeaderMalformed",
        ] {
            let text = body(code);
            let err = s3_status_error_with_code(
                "PUT",
                StatusCode::FORBIDDEN,
                "https://b.s3.us-east-1.amazonaws.com/k",
                s3_error_code(&text),
            );
            let AppError::Localized { key, zh, en } = err else {
                panic!("localized error expected");
            };
            assert!(!en.contains("Access Key ID and Secret"), "{code}: {en}");
            assert!(!zh.is_empty());
            keys.push(key);
        }
        assert_eq!(
            keys,
            vec![
                "s3.http.signature_mismatch",
                "s3.http.clock_skew",
                "s3.http.region_mismatch"
            ]
        );
        assert_eq!(s3_error_code("no xml"), None);
        assert_eq!(s3_error_code("<Code></Code>"), None);
        let AppError::Localized { key, .. } =
            s3_status_error("HEAD bucket", StatusCode::FORBIDDEN, "https://x/b/")
        else {
            panic!("localized error expected");
        };
        assert_eq!(key, "s3.http.status");
    }

    // ── Helper ──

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
        let r = put_object_if_match(&creds, key, data.to_vec(), "application/json", None).await;
        assert!(r.is_ok(), "PUT failed: {:?}", r.err());
        println!("PASS: put_object {} bytes", data.len());

        // GET
        let r = get_object(&creds, key, 1 << 20).await;
        assert!(r.is_ok(), "GET failed: {:?}", r.err());
        let (body, etag) = r.unwrap().expect("should exist");
        assert_eq!(body, data);
        println!("PASS: get_object {} bytes, etag={:?}", body.len(), etag);

        // HEAD
        let r = head_object(&creds, key).await;
        assert!(r.is_ok(), "HEAD failed: {:?}", r.err());
        assert!(r.unwrap().is_some());
        println!("PASS: head_object OK");

        // 404
        let r = get_object(&creds, "cc-switch-sync/_no_such_key", 1024).await;
        assert!(r.is_ok());
        assert!(r.unwrap().is_none());
        println!("PASS: get_object(404) returned None");

        println!("ALL LIVE S3 TESTS PASSED");
    }

    /// CCS-083: a profile with sub-delims and spaces round-trips against a
    /// real S3/MinIO/R2 endpoint (it used to fail with SignatureDoesNotMatch).
    #[tokio::test]
    #[ignore]
    async fn live_s3_roundtrip_with_special_profile() {
        crate::proxy::http_client::init(None).ok();
        let creds = test_creds();
        let key = "cc-switch-sync/v2/db-v7/a+b (c)/_integration_test.json";
        let data = br#"{"profile":"a+b (c)"}"#;
        put_object_if_match(&creds, key, data.to_vec(), "application/json", None)
            .await
            .expect("PUT with special profile");
        let (body, _) = get_object(&creds, key, 1 << 20)
            .await
            .expect("GET with special profile")
            .expect("object exists");
        assert_eq!(body, data);
        assert!(head_object(&creds, key).await.expect("HEAD").is_some());
        delete_object(&creds, key).await.expect("DELETE");
    }
}
