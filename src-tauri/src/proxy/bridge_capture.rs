//! Opt-in capture of bridged traffic for the REF-04 recorded corpus.
//!
//! Off by default. When the environment variable [`CAPTURE_DIR_ENV`]
//! (`CC_SWITCH_BRIDGE_CAPTURE_DIR`) names a directory, every bridged request
//! body and upstream response (JSON body or the raw SSE stream) is appended to
//! `<dir>/bridge_capture.jsonl` as one corpus line in the schema
//! `bridge::corpus` reads:
//!
//! ```json
//! {"id": "...", "kind": "o2a_stream", "source": "capture:cc-switch/<version>",
//!  "captured_at": "<RFC 3339>", "input": ...}
//! ```
//!
//! `kind` and `input` match the corpus kinds (see
//! `src-tauri/tests/fixtures/bridge/README.md`); `expected` is left out and is
//! filled by the corpus recorder. Headers, URLs, provider names and base URLs
//! are never written. Before a line is written its input goes through
//! [`sanitize_value`] / [`sanitize_sse`]: credential-bearing fields (API keys,
//! Authorization / x-api-key, bearer / OAuth tokens, `encrypted_content`,
//! thinking signatures, redacted-thinking data, account ids, emails, user ids,
//! session / prompt-cache keys) are replaced with [`REDACTED`], and every string
//! is passed through [`crate::log_redact::redact_secrets`] plus an email and
//! JWT mask.
//!
//! Capturing never affects the proxied traffic: write failures are logged and
//! dropped, and a stream that ends with an error or is dropped before its end
//! is not written.

use bytes::Bytes;
use futures::Stream;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::task::{Context, Poll};

/// Environment variable naming the capture directory. Unset or empty = off.
pub const CAPTURE_DIR_ENV: &str = "CC_SWITCH_BRIDGE_CAPTURE_DIR";
/// File (inside the capture directory) the corpus lines are appended to.
pub const CAPTURE_FILE_NAME: &str = "bridge_capture.jsonl";
/// Replacement for every stripped secret.
pub const REDACTED: &str = "[REDACTED]";
/// Streams larger than this are not captured (the buffer is released).
const MAX_CAPTURE_BYTES: usize = 16 * 1024 * 1024;
/// SEC-14: the capture file is rotated to [`CAPTURE_ROTATED_FILE_NAME`] once
/// it would grow past this, so capture never uses more than twice this much.
pub const MAX_CAPTURE_FILE_BYTES: u64 = 64 * 1024 * 1024;
/// The one rotated capture file kept (the previous one is replaced).
pub const CAPTURE_ROTATED_FILE_NAME: &str = "bridge_capture.1.jsonl";

static WRITE_LOCK: Mutex<()> = Mutex::new(());
static SEQUENCE: AtomicU64 = AtomicU64::new(0);

static EMAIL: Lazy<Option<Regex>> =
    Lazy::new(|| Regex::new(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}").ok());
static JWT: Lazy<Option<Regex>> =
    Lazy::new(|| Regex::new(r"eyJ[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]*").ok());

/// The capture directory, when capture is on.
pub fn capture_dir() -> Option<PathBuf> {
    std::env::var_os(CAPTURE_DIR_ENV)
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
}

/// Whether capture is on.
pub fn enabled() -> bool {
    capture_dir().is_some()
}

/// Capture one non-streaming case. `input` is only built when capture is on.
pub fn capture_with(kind: &str, input: impl FnOnce() -> Value) {
    if let Some(dir) = capture_dir() {
        if let Err(error) = write_case(&dir, kind, input()) {
            log::warn!("[BridgeCapture] failed to write a {kind} case: {error}");
        }
    }
}

/// Append one sanitized corpus line for `kind` / `input` to `dir`.
///
/// SEC-14: the file is created owner-only (0600 on Unix, and tightened if an
/// older build left it world-readable) and rotated once it reaches
/// [`MAX_CAPTURE_FILE_BYTES`], keeping one previous file.
pub fn write_case(dir: &Path, kind: &str, input: Value) -> std::io::Result<()> {
    let line = serde_json::to_string(&build_line(kind, input)).map_err(std::io::Error::other)?;
    append_line_capped(dir, &format!("{line}\n"), MAX_CAPTURE_FILE_BYTES)
}

/// Append `line` to the capture file in `dir`, rotating first when the file
/// would grow past `cap` bytes.
fn append_line_capped(dir: &Path, line: &str, cap: u64) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let _guard = WRITE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let path = dir.join(CAPTURE_FILE_NAME);
    let current = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    if current > 0 && current + line.len() as u64 > cap {
        std::fs::rename(&path, dir.join(CAPTURE_ROTATED_FILE_NAME))?;
    }
    let mut file = open_private_append(&path)?;
    file.write_all(line.as_bytes())
}

/// Open `path` for appending, owner-only.
fn open_private_append(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        options.mode(0o600);
        let file = options.open(path)?;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        Ok(file)
    }
    #[cfg(not(unix))]
    {
        options.open(path)
    }
}

/// The corpus line for `kind` / `input`, with the input sanitized.
pub fn build_line(kind: &str, input: Value) -> Value {
    let now = chrono::Utc::now();
    let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
    json!({
        "id": format!("capture-{kind}-{}-{sequence}", now.timestamp_millis()),
        "kind": kind,
        "source": format!("capture:cc-switch/{}", env!("CARGO_PKG_VERSION")),
        "captured_at": now.to_rfc3339(),
        "input": sanitize_input(kind, input),
    })
}

/// Sanitize a corpus input of `kind`: SSE text (bare, or under `sse`) goes
/// through [`sanitize_sse`], everything else through [`sanitize_value`].
pub fn sanitize_input(kind: &str, input: Value) -> Value {
    if !kind.ends_with("_stream") {
        return sanitize_value(input);
    }
    match input {
        Value::String(sse) => Value::String(sanitize_sse(&sse)),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, value)| match (key.as_str(), value) {
                    ("sse", Value::String(sse)) => (key, Value::String(sanitize_sse(&sse))),
                    (_, value) => (key, sanitize_value(value)),
                })
                .collect(),
        ),
        other => sanitize_value(other),
    }
}

fn normalized_key(key: &str) -> String {
    key.chars()
        .filter(|c| *c != '_' && *c != '-')
        .flat_map(char::to_lowercase)
        .collect()
}

/// Keys whose string values carry credentials or identify the account.
fn is_secret_key(key: &str) -> bool {
    matches!(
        normalized_key(key).as_str(),
        "apikey"
            | "xapikey"
            | "xgoogapikey"
            | "authorization"
            | "proxyauthorization"
            | "cookie"
            | "setcookie"
            | "token"
            | "accesstoken"
            | "refreshtoken"
            | "idtoken"
            | "authtoken"
            | "bearertoken"
            | "oauthtoken"
            | "secret"
            | "clientsecret"
            | "password"
            | "encryptedcontent"
            | "signature"
            | "thoughtsignature"
            | "accountid"
            | "chatgptaccountid"
            | "organizationid"
            | "email"
            | "userid"
            | "user"
            | "safetyidentifier"
            | "sessionid"
            | "promptcachekey"
            | "cachekey"
    )
}

/// Mask secrets inside free text.
pub fn sanitize_string(input: &str) -> String {
    let mut out = crate::log_redact::redact_secrets(input);
    if let Some(email) = EMAIL.as_ref() {
        if email.is_match(&out) {
            out = email.replace_all(&out, "[REDACTED_EMAIL]").into_owned();
        }
    }
    if let Some(jwt) = JWT.as_ref() {
        if jwt.is_match(&out) {
            out = jwt.replace_all(&out, "[REDACTED_JWT]").into_owned();
        }
    }
    out
}

/// A string holding a JSON object or array (tool-call `arguments`, tool
/// results) is cleaned as JSON, so key-based rules apply inside it too; it is
/// re-serialized only when something was stripped.
fn sanitize_embedded_json(text: &str) -> String {
    let trimmed = text.trim_start();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        if let Ok(value) = serde_json::from_str::<Value>(text) {
            let clean = sanitize_value(value.clone());
            if clean == value {
                return text.to_string();
            }
            return serde_json::to_string(&clean).unwrap_or_else(|_| sanitize_string(text));
        }
    }
    sanitize_string(text)
}

/// Strip secrets from a JSON value (see the module docs). Idempotent.
pub fn sanitize_value(value: Value) -> Value {
    match value {
        Value::String(text) => Value::String(sanitize_embedded_json(&text)),
        Value::Array(items) => Value::Array(items.into_iter().map(sanitize_value).collect()),
        Value::Object(map) => {
            let redacted_thinking =
                map.get("type").and_then(Value::as_str) == Some("redacted_thinking");
            // OpenAI logprobs entries carry the sampled text under `token`.
            let logprob_entry = map.contains_key("logprob");
            let mut out = Map::with_capacity(map.len());
            for (key, value) in map {
                let value = match value {
                    Value::String(_)
                        if is_secret_key(&key) && !(logprob_entry && key == "token") =>
                    {
                        Value::String(REDACTED.into())
                    }
                    Value::String(_) if redacted_thinking && key == "data" => {
                        Value::String(REDACTED.into())
                    }
                    other => sanitize_value(other),
                };
                out.insert(key, value);
            }
            Value::Object(out)
        }
        other => other,
    }
}

/// Strip secrets from SSE text. `data:` lines holding JSON are sanitized as
/// JSON (and re-serialized only when something was stripped, so clean events
/// stay byte-identical); other lines are sanitized as text. Idempotent.
pub fn sanitize_sse(sse: &str) -> String {
    let mut out = String::with_capacity(sse.len());
    for segment in sse.split_inclusive('\n') {
        let (line, ending) = match segment.strip_suffix("\r\n") {
            Some(line) => (line, "\r\n"),
            None => match segment.strip_suffix('\n') {
                Some(line) => (line, "\n"),
                None => (segment, ""),
            },
        };
        out.push_str(&sanitize_sse_line(line));
        out.push_str(ending);
    }
    out
}

fn sanitize_sse_line(line: &str) -> String {
    if let Some(rest) = line.strip_prefix("data:") {
        let payload = rest.trim_start();
        let prefix = &line[..line.len() - payload.len()];
        if let Ok(value) = serde_json::from_str::<Value>(payload) {
            if value.is_object() || value.is_array() {
                let clean = sanitize_value(value.clone());
                if clean == value {
                    return line.to_string();
                }
                return format!(
                    "{prefix}{}",
                    serde_json::to_string(&clean).unwrap_or_default()
                );
            }
        }
    }
    sanitize_string(line)
}

/// Pass `stream` through unchanged; when capture is on, also buffer it and
/// write it as one `kind` case once it ends cleanly. With `request`, the input
/// is `{"request": request, "sse": <text>}` (the Codex `_stream` kinds),
/// otherwise the bare SSE text.
pub fn tap_sse<S, E>(
    stream: S,
    kind: &'static str,
    request: Option<Value>,
) -> Pin<Box<dyn Stream<Item = Result<Bytes, E>> + Send>>
where
    S: Stream<Item = Result<Bytes, E>> + Send + 'static,
    E: Send + 'static,
{
    match capture_dir() {
        Some(dir) => Box::pin(SseTap {
            inner: Box::pin(stream),
            buf: Vec::new(),
            state: TapState::Open,
            kind,
            request,
            dir,
        }),
        None => Box::pin(stream),
    }
}

#[derive(PartialEq)]
enum TapState {
    Open,
    /// Too large, errored or already written: nothing more to do.
    Closed,
}

struct SseTap<E> {
    inner: Pin<Box<dyn Stream<Item = Result<Bytes, E>> + Send>>,
    buf: Vec<u8>,
    state: TapState,
    kind: &'static str,
    request: Option<Value>,
    dir: PathBuf,
}

impl<E> SseTap<E> {
    fn finish(&mut self) {
        if self.state != TapState::Open {
            return;
        }
        self.state = TapState::Closed;
        let sse = String::from_utf8_lossy(&std::mem::take(&mut self.buf)).into_owned();
        let input = match self.request.take() {
            Some(request) => json!({ "request": request, "sse": sse }),
            None => Value::String(sse),
        };
        if let Err(error) = write_case(&self.dir, self.kind, input) {
            log::warn!(
                "[BridgeCapture] failed to write a {} case: {error}",
                self.kind
            );
        }
    }
}

impl<E> Stream for SseTap<E> {
    type Item = Result<Bytes, E>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        match this.inner.as_mut().poll_next(cx) {
            Poll::Ready(Some(Ok(bytes))) => {
                if this.state == TapState::Open {
                    if this.buf.len() + bytes.len() > MAX_CAPTURE_BYTES {
                        this.state = TapState::Closed;
                        this.buf = Vec::new();
                    } else {
                        this.buf.extend_from_slice(&bytes);
                    }
                }
                Poll::Ready(Some(Ok(bytes)))
            }
            Poll::Ready(Some(Err(error))) => {
                this.state = TapState::Closed;
                this.buf = Vec::new();
                Poll::Ready(Some(Err(error)))
            }
            Poll::Ready(None) => {
                this.finish();
                Poll::Ready(None)
            }
            Poll::Pending => Poll::Pending,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;

    /// Every secret planted by the tests below; none may survive capture.
    const SECRETS: &[&str] = &[
        "sk-ant-api03-PLANTEDsecretKEY0123456789",
        "sk-proj-PLANTEDopenaiKEY0123456789",
        "PLANTEDbearerTOKEN0123456789",
        "AIzaSyPLANTEDgoogleKEY0123456789abc",
        "eyJhbGciOiJSUzI1NiJ9.eyJzdWIiOiJQTEFOVEVEIn0.PLANTEDjwtSIG",
        "gAAAAABPLANTEDencryptedCONTENT",
        "EqQBCkgIARABGAIiQPLANTEDsignature",
        "CiQBPLANTEDthoughtSIGNATURE",
        "PLANTEDredactedTHINKINGdata",
        "acct_PLANTEDaccount",
        "planted.user@example.com",
        "user_PLANTEDuserID_account_abc_session_def",
        "PLANTEDcacheKEY",
        "PLANTEDrefreshTOKEN",
    ];

    fn assert_clean(line: &str) {
        for secret in SECRETS {
            assert!(!line.contains(secret), "secret {secret} leaked into {line}");
        }
    }

    fn anthropic_request() -> Value {
        json!({
            "model": "claude-sonnet-4-5",
            "max_tokens": 1024,
            "metadata": {"user_id": "user_PLANTEDuserID_account_abc_session_def"},
            "system": "Key for the tool: sk-ant-api03-PLANTEDsecretKEY0123456789",
            "messages": [
                {"role": "user", "content": [
                    {"type": "text", "text": "mail planted.user@example.com, header Authorization: Bearer PLANTEDbearerTOKEN0123456789"}
                ]},
                {"role": "assistant", "content": [
                    {"type": "thinking", "thinking": "ok", "signature": "EqQBCkgIARABGAIiQPLANTEDsignature"},
                    {"type": "redacted_thinking", "data": "PLANTEDredactedTHINKINGdata"},
                    {"type": "tool_use", "id": "toolu_1", "name": "login",
                     "input": {"api_key": "AIzaSyPLANTEDgoogleKEY0123456789abc", "token": "eyJhbGciOiJSUzI1NiJ9.eyJzdWIiOiJQTEFOVEVEIn0.PLANTEDjwtSIG"}}
                ]}
            ],
            "tools": [{"name": "login", "input_schema": {"type": "object", "properties": {"token": {"type": "string"}}, "required": ["token"]}}]
        })
    }

    #[test]
    fn captured_request_line_contains_no_secret() {
        let input = json!({
            "body": anthropic_request(),
            "cache_key": "PLANTEDcacheKEY",
            "codex_oauth": true,
            "fast_mode": false
        });
        let line = serde_json::to_string(&build_line("a2resp", input)).unwrap();
        assert_clean(&line);
        let parsed: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(parsed["kind"], "a2resp");
        assert!(parsed["source"].as_str().unwrap().starts_with("capture:"));
        assert!(parsed.get("expected").is_none());
        // Shape survives: tool schemas keep a property literally named `token`.
        let body = &parsed["input"]["body"];
        assert_eq!(
            body["tools"][0]["input_schema"]["properties"]["token"]["type"],
            "string"
        );
        assert_eq!(body["messages"][1]["content"][0]["signature"], REDACTED);
        assert_eq!(body["messages"][1]["content"][1]["data"], REDACTED);
        assert_eq!(body["metadata"]["user_id"], REDACTED);
        assert_eq!(parsed["input"]["cache_key"], REDACTED);
        assert_eq!(parsed["input"]["codex_oauth"], true);
    }

    #[test]
    fn captured_response_line_contains_no_secret() {
        let response = json!({
            "id": "resp_1",
            "object": "response",
            "user": "planted.user@example.com",
            "output": [
                {"type": "reasoning", "id": "rs_1", "encrypted_content": "gAAAAABPLANTEDencryptedCONTENT", "summary": []},
                {"type": "function_call", "call_id": "call_1", "name": "f",
                 "arguments": "{\"refresh_token\":\"PLANTEDrefreshTOKEN\",\"account_id\":\"acct_PLANTEDaccount\"}"}
            ]
        });
        let line = serde_json::to_string(&build_line("r2a", response)).unwrap();
        assert_clean(&line);
    }

    #[test]
    fn captured_gemini_response_masks_thought_signatures() {
        let response = json!({
            "candidates": [{"content": {"role": "model", "parts": [
                {"functionCall": {"name": "f", "args": {}}, "thoughtSignature": "CiQBPLANTEDthoughtSIGNATURE"}
            ]}}]
        });
        let line = serde_json::to_string(&build_line("g2a", response)).unwrap();
        assert_clean(&line);
    }

    const SECRET_SSE: &str = concat!(
        "event: response.output_item.done\n",
        "data: {\"type\":\"response.output_item.done\",\"item\":{\"type\":\"reasoning\",\"encrypted_content\":\"gAAAAABPLANTEDencryptedCONTENT\"}}\n\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"use sk-proj-PLANTEDopenaiKEY0123456789\"}}]}\r\n\r\n",
        "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"signature_delta\",\"signature\":\"EqQBCkgIARABGAIiQPLANTEDsignature\"}}\n\n",
        ": comment Bearer PLANTEDbearerTOKEN0123456789\n",
        "data: not json planted.user@example.com\n\n",
        "data: {\"type\":\"ping\"}\n\n",
        "data: [DONE]\n\n",
    );

    #[test]
    fn sanitize_sse_strips_secrets_and_keeps_clean_events_verbatim() {
        let clean = sanitize_sse(SECRET_SSE);
        assert_clean(&clean);
        assert!(clean.contains("data: {\"type\":\"ping\"}\n\n"));
        assert!(clean.contains("data: [DONE]\n\n"));
        assert!(clean.contains("\r\n\r\n"), "line endings are kept");
        assert!(clean.contains("event: response.output_item.done\n"));
        assert_eq!(sanitize_sse(&clean), clean, "idempotent");
    }

    #[test]
    fn sanitize_value_is_idempotent() {
        let once = sanitize_value(anthropic_request());
        assert_eq!(sanitize_value(once.clone()), once);
    }

    #[tokio::test]
    async fn tapped_stream_is_written_once_and_contains_no_secret() {
        let dir = tempfile::tempdir().unwrap();
        let chunks: Vec<Result<Bytes, std::io::Error>> = SECRET_SSE
            .as_bytes()
            .chunks(17)
            .map(|c| Ok(Bytes::copy_from_slice(c)))
            .collect();
        let tap = SseTap {
            inner: Box::pin(futures::stream::iter(chunks)),
            buf: Vec::new(),
            state: TapState::Open,
            kind: "c2r_stream",
            request: Some(json!({"model": "m", "user": "planted.user@example.com", "input": "hi"})),
            dir: dir.path().to_path_buf(),
        };
        let passed: Vec<u8> = tap.map(|item| item.unwrap().to_vec()).concat().await;
        // The client sees the original bytes.
        assert_eq!(passed, SECRET_SSE.as_bytes());

        let written = std::fs::read_to_string(dir.path().join(CAPTURE_FILE_NAME)).unwrap();
        assert_eq!(written.lines().count(), 1);
        assert_clean(&written);
        let line: Value = serde_json::from_str(written.trim()).unwrap();
        assert_eq!(line["kind"], "c2r_stream");
        assert_eq!(line["input"]["request"]["user"], REDACTED);
        assert!(line["input"]["sse"]
            .as_str()
            .unwrap()
            .contains("data: [DONE]"));
    }

    #[tokio::test]
    async fn errored_stream_is_not_written() {
        let dir = tempfile::tempdir().unwrap();
        let tap = SseTap {
            inner: Box::pin(futures::stream::iter(vec![
                Ok(Bytes::from_static(b"data: {}\n\n")),
                Err(std::io::Error::other("reset")),
            ])),
            buf: Vec::new(),
            state: TapState::Open,
            kind: "o2a_stream",
            request: None,
            dir: dir.path().to_path_buf(),
        };
        let _ = tap.collect::<Vec<_>>().await;
        assert!(!dir.path().join(CAPTURE_FILE_NAME).exists());
    }

    /// SEC-14: capture files are owner-only and the total stays under twice
    /// the cap (one current file plus one rotated file).
    #[test]
    fn capture_files_are_private_and_capped() {
        let dir = tempfile::tempdir().unwrap();
        let line = format!("{}\n", "x".repeat(99));
        for _ in 0..50 {
            append_line_capped(dir.path(), &line, 1000).unwrap();
        }
        let current = dir.path().join(CAPTURE_FILE_NAME);
        let rotated = dir.path().join(CAPTURE_ROTATED_FILE_NAME);
        let size = |p: &Path| std::fs::metadata(p).unwrap().len();
        assert!(size(&current) <= 1000);
        assert!(size(&rotated) <= 1000);
        let files = std::fs::read_dir(dir.path()).unwrap().count();
        assert_eq!(files, 2, "only the current and one rotated file are kept");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for p in [&current, &rotated] {
                assert_eq!(
                    std::fs::metadata(p).unwrap().permissions().mode() & 0o777,
                    0o600
                );
            }
        }
    }

    #[test]
    fn write_case_appends_lines() {
        let dir = tempfile::tempdir().unwrap();
        write_case(dir.path(), "o2a", json!({"id": "a"})).unwrap();
        write_case(dir.path(), "o2a", json!({"id": "b"})).unwrap();
        let written = std::fs::read_to_string(dir.path().join(CAPTURE_FILE_NAME)).unwrap();
        let ids: Vec<Value> = written
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap()["input"]["id"].clone())
            .collect();
        assert_eq!(ids, vec![json!("a"), json!("b")]);
    }
}
