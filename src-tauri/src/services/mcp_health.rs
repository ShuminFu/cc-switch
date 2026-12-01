//! MCP server health check (MCP-F1).
//!
//! Runs the MCP handshake (`initialize` → `notifications/initialized` →
//! `tools/list`) against one server spec and reports status, latency and the
//! tool list.
//!
//! Safety rules:
//! - stdio servers are spawned in their own process group / job with stdin and
//!   stdout piped; the whole exchange is bounded by a timeout and the process
//!   tree is killed afterwards, success or not. Nothing keeps running.
//! - http / sse servers get bounded requests on a client with a per-request
//!   timeout; the streamable-HTTP session is closed with `DELETE`.
//! - env values and header values never reach the log, and every error or
//!   stderr excerpt returned to the UI has them replaced by `***`; URLs are
//!   stripped from transport errors because a query string can carry a key.

use std::collections::HashMap;
use std::pin::Pin;
use std::time::{Duration, Instant};

use bytes::Bytes;
use futures::{Stream, StreamExt};
use serde::Serialize;
use serde_json::{json, Value};

use crate::error::AppError;

/// Default overall timeout. `npx`/`uvx` servers may download on first run.
pub const DEFAULT_TIMEOUT_SECS: u64 = 20;
const MAX_TIMEOUT_SECS: u64 = 120;
/// Tool lists are truncated to this many entries.
const MAX_TOOLS: usize = 200;
/// stderr / error excerpts are capped at this many characters.
const MAX_EXCERPT: usize = 600;
const PROTOCOL_VERSION: &str = "2025-03-26";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum McpHealthStatus {
    Ok,
    Error,
    Timeout,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct McpToolInfo {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct McpHealthReport {
    pub status: McpHealthStatus,
    /// `stdio` | `http` | `sse`
    pub transport: String,
    /// Time until the `initialize` response arrived (includes process start).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latency_ms: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol_version: Option<String>,
    pub tools: Vec<McpToolInfo>,
    pub tools_truncated: bool,
    /// Redacted error message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Redacted tail of the stdio server's stderr, when the check failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stderr_tail: Option<String>,
}

impl McpHealthReport {
    fn new(transport: &str) -> Self {
        Self {
            status: McpHealthStatus::Error,
            transport: transport.to_string(),
            latency_ms: None,
            server_name: None,
            server_version: None,
            protocol_version: None,
            tools: Vec::new(),
            tools_truncated: false,
            error: None,
            stderr_tail: None,
        }
    }
}

/// Collected handshake data before it is turned into a report.
#[derive(Default)]
struct Handshake {
    latency: Option<Duration>,
    init: Option<Value>,
    tools: Option<Value>,
}

fn rpc_initialize() -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": { "name": "cc-switch", "version": env!("CARGO_PKG_VERSION") }
        }
    })
}

fn rpc_initialized() -> Value {
    json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })
}

fn rpc_tools_list() -> Value {
    json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {} })
}

/// Whether the server advertised tools (missing capabilities: try anyway).
fn advertises_tools(init: &Value) -> bool {
    match init.get("capabilities") {
        Some(Value::Object(caps)) => caps.contains_key("tools"),
        _ => true,
    }
}

/// Replaces secret values (env values, header values and their bearer parts)
/// in text shown to the user.
#[derive(Default)]
struct Redactor {
    secrets: Vec<String>,
}

impl Redactor {
    fn from_spec(spec: &Value) -> Self {
        let mut secrets = Vec::new();
        for field in ["env", "headers"] {
            if let Some(map) = spec.get(field).and_then(|v| v.as_object()) {
                for v in map.values().filter_map(|v| v.as_str()) {
                    secrets.push(v.to_string());
                    for part in v.split_whitespace() {
                        secrets.push(part.to_string());
                    }
                }
            }
        }
        // Short values ("1", "true") would mangle unrelated text.
        secrets.retain(|s| s.chars().count() >= 4);
        secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));
        secrets.dedup();
        Self { secrets }
    }

    fn redact(&self, text: &str) -> String {
        let mut out = text.to_string();
        for s in &self.secrets {
            if out.contains(s.as_str()) {
                out = out.replace(s.as_str(), "***");
            }
        }
        truncate_chars(&out, MAX_EXCERPT)
    }
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let tail: String = s
        .chars()
        .rev()
        .take(max)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("…{tail}")
}

/// Turns the JSON-RPC response for `id` into its result or an error message.
fn rpc_result(msg: &Value) -> Result<Value, String> {
    if let Some(err) = msg.get("error") {
        let text = err
            .get("message")
            .and_then(|m| m.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| err.to_string());
        return Err(text);
    }
    Ok(msg.get("result").cloned().unwrap_or(Value::Null))
}

fn is_response_for(msg: &Value, id: i64) -> bool {
    msg.get("id").and_then(|v| v.as_i64()) == Some(id)
        && (msg.get("result").is_some() || msg.get("error").is_some())
}

fn finish(mut report: McpHealthReport, hs: Handshake) -> McpHealthReport {
    report.latency_ms = hs
        .latency
        .map(|d| u32::try_from(d.as_millis()).unwrap_or(u32::MAX));
    if let Some(init) = &hs.init {
        report.protocol_version = init
            .get("protocolVersion")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        if let Some(info) = init.get("serverInfo") {
            report.server_name = info
                .get("name")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            report.server_version = info
                .get("version")
                .and_then(|v| v.as_str())
                .map(str::to_string);
        }
    }
    if let Some(list) = hs
        .tools
        .as_ref()
        .and_then(|t| t.get("tools"))
        .and_then(|t| t.as_array())
    {
        report.tools_truncated = list.len() > MAX_TOOLS;
        report.tools = list
            .iter()
            .take(MAX_TOOLS)
            .filter_map(|t| {
                let name = t.get("name")?.as_str()?.to_string();
                let description = t
                    .get("description")
                    .and_then(|d| d.as_str())
                    .map(|d| truncate_chars(d.trim(), 300));
                Some(McpToolInfo { name, description })
            })
            .collect();
    }
    report
}

/// Check one server spec (`type` / `command` / `url` / … as stored in the DB).
pub async fn check_spec(
    spec: &Value,
    timeout: Duration,
    client: &reqwest::Client,
) -> Result<McpHealthReport, AppError> {
    let mut spec = spec.clone();
    crate::mcp::normalize_server_spec(&mut spec);
    crate::mcp::validate_server_spec(&spec)?;
    let transport = spec
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("stdio")
        .to_string();
    let timeout = timeout.clamp(
        Duration::from_secs(1),
        Duration::from_secs(MAX_TIMEOUT_SECS),
    );
    let redactor = Redactor::from_spec(&spec);
    let report = McpHealthReport::new(&transport);

    let started = Instant::now();
    let outcome = match transport.as_str() {
        "http" => {
            let mut hs = Handshake::default();
            let res =
                tokio::time::timeout(timeout, http_handshake(&spec, client, started, &mut hs))
                    .await;
            (res, hs, None)
        }
        "sse" => {
            let mut hs = Handshake::default();
            let res =
                tokio::time::timeout(timeout, sse_handshake(&spec, client, started, &mut hs)).await;
            (res, hs, None)
        }
        _ => stdio::check(&spec, timeout, started).await,
    };

    let (res, hs, stderr) = outcome;
    let mut report = finish(report, hs);
    match res {
        Ok(Ok(())) => report.status = McpHealthStatus::Ok,
        Ok(Err(e)) => {
            report.status = McpHealthStatus::Error;
            report.error = Some(redactor.redact(&e));
        }
        Err(_) => {
            report.status = McpHealthStatus::Timeout;
            report.error = Some(format!("no response within {}s", timeout.as_secs()));
        }
    }
    if report.status != McpHealthStatus::Ok {
        report.stderr_tail = stderr
            .map(|s| redactor.redact(s.trim()))
            .filter(|s| !s.is_empty());
    }
    log::info!(
        "[MCP-F1] health check transport={} status={:?} latency_ms={:?} tools={}",
        report.transport,
        report.status,
        report.latency_ms,
        report.tools.len()
    );
    Ok(report)
}

// ---------------------------------------------------------------------------
// stdio
// ---------------------------------------------------------------------------

mod stdio {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::process::{Child, ChildStdin, ChildStdout, Command};

    type Lines = tokio::io::Lines<BufReader<ChildStdout>>;

    fn build_command(spec: &Value) -> Result<Command, String> {
        let program = spec
            .get("command")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("missing command")?;
        let args: Vec<String> = spec
            .get("args")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();

        // `npx`, `uvx`, … are .cmd shims on Windows, which CreateProcess cannot
        // start directly; clients run them through cmd as well.
        #[cfg(windows)]
        let mut cmd = {
            // tokio's Command has `creation_flags` built in on Windows.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let mut c = Command::new("cmd");
            c.arg("/C").arg(program).args(&args);
            c.creation_flags(CREATE_NO_WINDOW);
            c
        };
        #[cfg(not(windows))]
        let mut cmd = {
            let mut c = Command::new(program);
            c.args(&args);
            // Own process group, so the whole tree can be killed afterwards.
            c.process_group(0);
            c
        };

        if let Some(env) = spec.get("env").and_then(|v| v.as_object()) {
            for (k, v) in env {
                if let Some(v) = v.as_str() {
                    cmd.env(k, v);
                }
            }
        }
        if let Some(cwd) = spec
            .get("cwd")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
        {
            let cwd = cwd.trim();
            let path = match cwd.strip_prefix("~/") {
                Some(rest) => dirs::home_dir()
                    .map(|h| h.join(rest))
                    .unwrap_or_else(|| cwd.into()),
                None => std::path::PathBuf::from(cwd),
            };
            cmd.current_dir(path);
        }
        cmd.stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        Ok(cmd)
    }

    async fn send(stdin: &mut ChildStdin, msg: &Value) -> Result<(), String> {
        let mut line = msg.to_string();
        line.push('\n');
        stdin
            .write_all(line.as_bytes())
            .await
            .map_err(|e| format!("write to server failed: {e}"))?;
        stdin
            .flush()
            .await
            .map_err(|e| format!("write to server failed: {e}"))
    }

    /// Reads newline-delimited JSON until the response for `id`; other
    /// messages and non-JSON log lines are skipped.
    async fn recv(lines: &mut Lines, id: i64) -> Result<Value, String> {
        loop {
            let line = lines
                .next_line()
                .await
                .map_err(|e| format!("read from server failed: {e}"))?
                .ok_or("server exited before answering")?;
            let Ok(msg) = serde_json::from_str::<Value>(line.trim()) else {
                continue;
            };
            if is_response_for(&msg, id) {
                return rpc_result(&msg);
            }
        }
    }

    async fn handshake(
        stdin: &mut ChildStdin,
        lines: &mut Lines,
        started: Instant,
        hs: &mut Handshake,
    ) -> Result<(), String> {
        send(stdin, &rpc_initialize()).await?;
        let init = recv(lines, 1).await?;
        hs.latency = Some(started.elapsed());
        let wants_tools = advertises_tools(&init);
        hs.init = Some(init);
        send(stdin, &rpc_initialized()).await?;
        if wants_tools {
            send(stdin, &rpc_tools_list()).await?;
            hs.tools = Some(recv(lines, 2).await?);
        }
        Ok(())
    }

    /// Kill the process and everything it started, then reap it.
    pub(super) async fn kill_tree(child: &mut Child) {
        if let Some(pid) = child.id() {
            #[cfg(unix)]
            {
                let _ = std::process::Command::new("kill")
                    .args(["-KILL", "--", &format!("-{pid}")])
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
            }
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt as _;
                const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                let _ = std::process::Command::new("taskkill")
                    .args(["/T", "/F", "/PID", &pid.to_string()])
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .creation_flags(CREATE_NO_WINDOW)
                    .status();
            }
        }
        let _ = child.start_kill();
        let _ = tokio::time::timeout(Duration::from_secs(5), child.wait()).await;
    }

    pub(super) async fn check(
        spec: &Value,
        timeout: Duration,
        started: Instant,
    ) -> (
        Result<Result<(), String>, tokio::time::error::Elapsed>,
        Handshake,
        Option<String>,
    ) {
        let mut hs = Handshake::default();
        let mut cmd = match build_command(spec) {
            Ok(c) => c,
            Err(e) => return (Ok(Err(e)), hs, None),
        };
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => return (Ok(Err(format!("failed to start server: {e}"))), hs, None),
        };
        let (Some(mut stdin), Some(stdout), stderr) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            kill_tree(&mut child).await;
            return (Ok(Err("failed to open server pipes".into())), hs, None);
        };

        // Keep only the last few KB of stderr.
        let stderr_task = stderr.map(|mut err| {
            tokio::spawn(async move {
                let mut tail: Vec<u8> = Vec::new();
                let mut buf = [0u8; 2048];
                while let Ok(n) = err.read(&mut buf).await {
                    if n == 0 {
                        break;
                    }
                    tail.extend_from_slice(&buf[..n]);
                    if tail.len() > 8192 {
                        tail.drain(..tail.len() - 8192);
                    }
                }
                String::from_utf8_lossy(&tail).into_owned()
            })
        });

        let mut lines = BufReader::new(stdout).lines();
        let res =
            tokio::time::timeout(timeout, handshake(&mut stdin, &mut lines, started, &mut hs))
                .await;

        drop(stdin);
        kill_tree(&mut child).await;

        let stderr = match stderr_task {
            Some(task) => tokio::time::timeout(Duration::from_secs(2), task)
                .await
                .ok()
                .and_then(|r| r.ok()),
            None => None,
        };
        (res, hs, stderr)
    }
}

// ---------------------------------------------------------------------------
// HTTP (streamable) and legacy SSE
// ---------------------------------------------------------------------------

type ByteStream = Pin<Box<dyn Stream<Item = Result<Bytes, reqwest::Error>> + Send>>;

/// Minimal `text/event-stream` parser.
#[derive(Default)]
struct SseParser {
    buf: String,
    queue: std::collections::VecDeque<SseEvent>,
}

#[derive(Debug, PartialEq)]
struct SseEvent {
    event: String,
    data: String,
}

impl SseParser {
    fn feed(&mut self, chunk: &[u8]) {
        self.buf
            .push_str(&String::from_utf8_lossy(chunk).replace("\r\n", "\n"));
        while let Some(pos) = self.buf.find("\n\n") {
            let block: String = self.buf.drain(..pos + 2).collect();
            let mut event = String::from("message");
            let mut data: Vec<&str> = Vec::new();
            for line in block.lines() {
                if let Some(v) = line.strip_prefix("event:") {
                    event = v.trim().to_string();
                } else if let Some(v) = line.strip_prefix("data:") {
                    data.push(v.strip_prefix(' ').unwrap_or(v));
                }
            }
            if !data.is_empty() {
                self.queue.push_back(SseEvent {
                    event,
                    data: data.join("\n"),
                });
            }
        }
    }

    #[cfg(test)]
    fn push(&mut self, chunk: &[u8]) -> Vec<SseEvent> {
        self.feed(chunk);
        self.queue.drain(..).collect()
    }
}

fn transport_error(e: reqwest::Error) -> String {
    // The URL can hold an API key in its query string.
    e.without_url().to_string()
}

fn apply_headers(
    mut req: reqwest::RequestBuilder,
    headers: &HashMap<String, String>,
) -> reqwest::RequestBuilder {
    for (k, v) in headers {
        req = req.header(k.as_str(), v.as_str());
    }
    req
}

fn spec_headers(spec: &Value) -> HashMap<String, String> {
    spec.get("headers")
        .and_then(|v| v.as_object())
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

fn spec_url(spec: &Value) -> Result<url::Url, String> {
    let raw = spec
        .get("url")
        .and_then(|v| v.as_str())
        .ok_or("missing url")?;
    let url = url::Url::parse(raw.trim()).map_err(|e| format!("invalid url: {e}"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("url must be http or https".into());
    }
    Ok(url)
}

async fn next_event(stream: &mut ByteStream, parser: &mut SseParser) -> Result<SseEvent, String> {
    loop {
        if let Some(ev) = parser.queue.pop_front() {
            return Ok(ev);
        }
        let chunk = stream
            .next()
            .await
            .ok_or("event stream closed")?
            .map_err(transport_error)?;
        parser.feed(&chunk);
    }
}

async fn next_rpc_from_stream(
    stream: &mut ByteStream,
    parser: &mut SseParser,
    id: i64,
) -> Result<Value, String> {
    loop {
        let ev = next_event(stream, parser).await?;
        if ev.event != "message" {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<Value>(&ev.data) else {
            continue;
        };
        if is_response_for(&msg, id) {
            return rpc_result(&msg);
        }
    }
}

/// Reads the JSON-RPC response for `id` from a streamable-HTTP POST response,
/// which is either `application/json` or an SSE stream.
async fn read_http_response(resp: reqwest::Response, id: i64) -> Result<Value, String> {
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("HTTP {status}"));
    }
    let is_sse = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/event-stream"));
    if is_sse {
        let mut stream: ByteStream = Box::pin(resp.bytes_stream());
        let mut parser = SseParser::default();
        return next_rpc_from_stream(&mut stream, &mut parser, id).await;
    }
    let body: Value = resp
        .json()
        .await
        .map_err(|e| format!("invalid JSON response: {}", transport_error(e)))?;
    // A batch array is allowed as well.
    let msg = match body {
        Value::Array(items) => items
            .into_iter()
            .find(|m| is_response_for(m, id))
            .ok_or("response did not contain the expected id")?,
        other => other,
    };
    if !is_response_for(&msg, id) {
        return Err("response did not contain the expected id".into());
    }
    rpc_result(&msg)
}

async fn http_handshake(
    spec: &Value,
    client: &reqwest::Client,
    started: Instant,
    hs: &mut Handshake,
) -> Result<(), String> {
    let url = spec_url(spec)?;
    let headers = spec_headers(spec);
    let post = |body: &Value, session: Option<&str>, protocol: Option<&str>| {
        let mut req = apply_headers(client.post(url.clone()), &headers)
            .header(
                reqwest::header::ACCEPT,
                "application/json, text/event-stream",
            )
            .json(body);
        if let Some(s) = session {
            req = req.header("Mcp-Session-Id", s);
        }
        if let Some(p) = protocol {
            req = req.header("MCP-Protocol-Version", p);
        }
        req
    };

    let resp = post(&rpc_initialize(), None, None)
        .send()
        .await
        .map_err(transport_error)?;
    let session = resp
        .headers()
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let init = read_http_response(resp, 1).await?;
    hs.latency = Some(started.elapsed());
    let protocol = init
        .get("protocolVersion")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let wants_tools = advertises_tools(&init);
    hs.init = Some(init);

    let _ = post(&rpc_initialized(), session.as_deref(), protocol.as_deref())
        .send()
        .await;
    let result = if wants_tools {
        let resp = post(&rpc_tools_list(), session.as_deref(), protocol.as_deref())
            .send()
            .await
            .map_err(transport_error)?;
        read_http_response(resp, 2).await.map(|t| {
            hs.tools = Some(t);
        })
    } else {
        Ok(())
    };

    if let Some(s) = &session {
        let _ = apply_headers(client.delete(url.clone()), &headers)
            .header("Mcp-Session-Id", s.as_str())
            .timeout(Duration::from_secs(3))
            .send()
            .await;
    }
    result
}

async fn sse_handshake(
    spec: &Value,
    client: &reqwest::Client,
    started: Instant,
    hs: &mut Handshake,
) -> Result<(), String> {
    let url = spec_url(spec)?;
    let headers = spec_headers(spec);
    let resp = apply_headers(client.get(url.clone()), &headers)
        .header(reqwest::header::ACCEPT, "text/event-stream")
        .send()
        .await
        .map_err(transport_error)?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let mut stream: ByteStream = Box::pin(resp.bytes_stream());
    let mut parser = SseParser::default();

    let endpoint = loop {
        let ev = next_event(&mut stream, &mut parser).await?;
        if ev.event == "endpoint" {
            break url
                .join(ev.data.trim())
                .map_err(|e| format!("invalid endpoint: {e}"))?;
        }
    };
    if endpoint.origin() != url.origin() {
        // Never send the configured headers to another host.
        return Err("server announced an endpoint on another origin".into());
    }

    let post = |body: &Value| {
        apply_headers(client.post(endpoint.clone()), &headers)
            .json(body)
            .send()
    };
    check_post(post(&rpc_initialize()).await)?;
    let init = next_rpc_from_stream(&mut stream, &mut parser, 1).await?;
    hs.latency = Some(started.elapsed());
    let wants_tools = advertises_tools(&init);
    hs.init = Some(init);
    let _ = post(&rpc_initialized()).await;
    if wants_tools {
        check_post(post(&rpc_tools_list()).await)?;
        hs.tools = Some(next_rpc_from_stream(&mut stream, &mut parser, 2).await?);
    }
    Ok(())
}

fn check_post(res: Result<reqwest::Response, reqwest::Error>) -> Result<(), String> {
    let resp = res.map_err(transport_error)?;
    if resp.status().is_success() {
        Ok(())
    } else {
        Err(format!("HTTP {}", resp.status()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        extract::State,
        http::{HeaderMap, StatusCode},
        response::IntoResponse,
        routing::{get, post},
        Json, Router,
    };
    use std::sync::{Arc, Mutex};

    fn client() -> reqwest::Client {
        reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap()
    }

    #[test]
    fn redactor_hides_env_and_bearer_values() {
        let spec = json!({
            "env": { "TOKEN": "sk-secret-1234", "DEBUG": "1" },
            "headers": { "Authorization": "Bearer abcd-efgh-ijkl" }
        });
        let r = Redactor::from_spec(&spec);
        let out = r.redact("bad key sk-secret-1234 and abcd-efgh-ijkl, debug=1");
        assert!(!out.contains("sk-secret-1234"));
        assert!(!out.contains("abcd-efgh-ijkl"));
        assert!(out.contains("debug=1"));
    }

    #[test]
    fn sse_parser_splits_events_across_chunks() {
        let mut p = SseParser::default();
        assert!(p.push(b"event: endpoint\r\ndata: /msg?s=1").is_empty());
        let evs = p.push(b"\r\n\r\ndata: {\"a\":1}\n\n");
        assert_eq!(
            evs,
            vec![
                SseEvent {
                    event: "endpoint".into(),
                    data: "/msg?s=1".into()
                },
                SseEvent {
                    event: "message".into(),
                    data: "{\"a\":1}".into()
                }
            ]
        );
    }

    #[cfg(unix)]
    fn fake_stdio_server(extra: &str) -> Value {
        let script = format!(
            r#"read l; echo 'log line on stdout'; echo '{{"jsonrpc":"2.0","id":1,"result":{{"protocolVersion":"2025-03-26","serverInfo":{{"name":"fake","version":"1.2"}},"capabilities":{{"tools":{{}}}}}}}}'; read l; read l; echo '{{"jsonrpc":"2.0","id":2,"result":{{"tools":[{{"name":"echo","description":"Echo it"}}]}}}}'; {extra}"#
        );
        json!({ "type": "stdio", "command": "sh", "args": ["-c", script], "env": { "API_TOKEN": "sk-test-9999" } })
    }

    #[cfg(unix)]
    fn process_alive(marker: &str) -> bool {
        let out = std::process::Command::new("ps")
            .args(["-eo", "args"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .any(|l| l.contains(marker) && !l.contains("ps -eo"))
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn stdio_handshake_lists_tools_and_kills_the_server() {
        // The server would keep running (and spawn a grandchild) after answering.
        let spec = fake_stdio_server("sleep 37.5 & sleep 37.25");
        let started = Instant::now();
        let report = check_spec(&spec, Duration::from_secs(10), &client())
            .await
            .unwrap();
        assert_eq!(report.status, McpHealthStatus::Ok, "{report:?}");
        assert_eq!(report.server_name.as_deref(), Some("fake"));
        assert_eq!(report.server_version.as_deref(), Some("1.2"));
        assert_eq!(report.tools.len(), 1);
        assert_eq!(report.tools[0].name, "echo");
        assert!(report.latency_ms.is_some());
        assert!(started.elapsed() < Duration::from_secs(8));
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(!process_alive("sleep 37.25"), "server left running");
        assert!(!process_alive("sleep 37.5"), "grandchild left running");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn stdio_timeout_kills_the_server_and_redacts_stderr() {
        let spec = json!({
            "command": "sh",
            "args": ["-c", "echo 'auth failed for sk-test-7777' >&2; sleep 38.5"],
            "env": { "API_TOKEN": "sk-test-7777" }
        });
        let report = check_spec(&spec, Duration::from_secs(1), &client())
            .await
            .unwrap();
        assert_eq!(report.status, McpHealthStatus::Timeout);
        let tail = report.stderr_tail.unwrap_or_default();
        assert!(tail.contains("auth failed"), "{tail}");
        assert!(!tail.contains("sk-test-7777"));
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(!process_alive("sleep 38.5"));
    }

    #[tokio::test]
    async fn stdio_missing_command_is_an_error() {
        let spec = json!({ "command": "cc-switch-definitely-missing-binary-xyz" });
        let report = check_spec(&spec, Duration::from_secs(5), &client())
            .await
            .unwrap();
        assert_eq!(report.status, McpHealthStatus::Error);
        assert!(report.error.is_some());
    }

    #[derive(Clone, Default)]
    struct Seen {
        auth: Arc<Mutex<Vec<String>>>,
        deleted: Arc<Mutex<bool>>,
    }

    async fn mcp_post(
        State(seen): State<Seen>,
        headers: HeaderMap,
        Json(body): Json<Value>,
    ) -> axum::response::Response {
        if let Some(a) = headers.get("authorization") {
            seen.auth
                .lock()
                .unwrap()
                .push(a.to_str().unwrap().to_string());
        }
        match body.get("method").and_then(|m| m.as_str()) {
            Some("initialize") => (
                [("mcp-session-id", "sess-1")],
                Json(json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-03-26","serverInfo":{"name":"remote","version":"0.1"},"capabilities":{"tools":{}}}})),
            )
                .into_response(),
            Some("tools/list") => {
                assert_eq!(headers.get("mcp-session-id").unwrap(), "sess-1");
                // Answer as an SSE stream to cover both response shapes.
                (
                    [("content-type", "text/event-stream")],
                    "event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"tools\":[{\"name\":\"a\"},{\"name\":\"b\"}]}}\n\n",
                )
                    .into_response()
            }
            _ => StatusCode::ACCEPTED.into_response(),
        }
    }

    async fn mcp_delete(State(seen): State<Seen>) -> StatusCode {
        *seen.deleted.lock().unwrap() = true;
        StatusCode::OK
    }

    async fn serve(router: Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn http_handshake_lists_tools_and_closes_session() {
        let seen = Seen::default();
        let base = serve(
            Router::new()
                .route("/mcp", post(mcp_post).delete(mcp_delete))
                .with_state(seen.clone()),
        )
        .await;
        let spec = json!({ "type": "http", "url": format!("{base}/mcp"), "headers": { "Authorization": "Bearer tok-1234" } });
        let report = check_spec(&spec, Duration::from_secs(5), &client())
            .await
            .unwrap();
        assert_eq!(report.status, McpHealthStatus::Ok, "{report:?}");
        assert_eq!(report.server_name.as_deref(), Some("remote"));
        assert_eq!(
            report
                .tools
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "b"]
        );
        assert!(seen
            .auth
            .lock()
            .unwrap()
            .iter()
            .all(|a| a == "Bearer tok-1234"));
        assert!(*seen.deleted.lock().unwrap());
    }

    #[tokio::test]
    async fn http_error_status_is_reported_without_secrets() {
        let base = serve(Router::new().route(
            "/mcp",
            post(|| async { (StatusCode::UNAUTHORIZED, "nope") }),
        ))
        .await;
        let spec = json!({ "type": "http", "url": format!("{base}/mcp?key=sk-url-5555"), "headers": { "X-Api-Key": "sk-hdr-5555" } });
        let report = check_spec(&spec, Duration::from_secs(5), &client())
            .await
            .unwrap();
        assert_eq!(report.status, McpHealthStatus::Error);
        let err = report.error.unwrap();
        assert!(err.contains("401"), "{err}");
        assert!(!err.contains("sk-url-5555") && !err.contains("sk-hdr-5555"));
    }

    #[tokio::test]
    async fn legacy_sse_handshake() {
        type Tx = tokio::sync::mpsc::UnboundedSender<String>;
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        let rx = Arc::new(tokio::sync::Mutex::new(Some(rx)));
        let tx: Tx = tx;
        let router = Router::new()
            .route(
                "/sse",
                get({
                    let rx = rx.clone();
                    move || async move {
                        let mut rx = rx.lock().await.take().unwrap();
                        let stream = async_stream::stream! {
                            yield Ok::<_, std::convert::Infallible>("event: endpoint\ndata: /messages?session=1\n\n".to_string());
                            while let Some(msg) = rx.recv().await {
                                yield Ok(format!("event: message\ndata: {msg}\n\n"));
                            }
                        };
                        (
                            [("content-type", "text/event-stream")],
                            axum::body::Body::from_stream(stream),
                        )
                    }
                }),
            )
            .route(
                "/messages",
                post(move |Json(body): Json<Value>| {
                    let tx = tx.clone();
                    async move {
                        match body.get("method").and_then(|m| m.as_str()) {
                            Some("initialize") => {
                                let _ = tx.send(json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2024-11-05","serverInfo":{"name":"legacy"},"capabilities":{"tools":{}}}}).to_string());
                            }
                            Some("tools/list") => {
                                let _ = tx.send(json!({"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"t1"}]}}).to_string());
                            }
                            _ => {}
                        }
                        StatusCode::ACCEPTED
                    }
                }),
            );
        let base = serve(router).await;
        let spec = json!({ "type": "sse", "url": format!("{base}/sse") });
        let report = check_spec(&spec, Duration::from_secs(5), &client())
            .await
            .unwrap();
        assert_eq!(report.status, McpHealthStatus::Ok, "{report:?}");
        assert_eq!(report.server_name.as_deref(), Some("legacy"));
        assert_eq!(report.tools.len(), 1);
    }
}
