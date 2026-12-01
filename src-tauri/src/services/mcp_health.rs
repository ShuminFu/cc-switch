//! MCP server health check (PL-12).
//!
//! * **stdio** servers are started through SR-07's
//!   [`crate::process_util::isolated`]: minimal environment (no provider keys,
//!   only the server's own `env` block), a private temp working directory, and
//!   the whole process tree is killed when the check ends or times out
//!   ([`CHECK_TIMEOUT`], 10 s). The check speaks MCP over stdio: `initialize`,
//!   `notifications/initialized`, `tools/list`.
//! * **http** (streamable HTTP) servers get the same three messages as POSTs
//!   (JSON or SSE answers, `Mcp-Session-Id` honoured); legacy **sse** servers
//!   are only checked for an event stream.
//!
//! Results are cached in the `settings` table (`mcp_health_cache`) and shown
//! as a badge next to each server. Headers and env values are never logged.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::database::Database;
use crate::error::AppError;
use crate::process_util::isolated::{IsolatedChild, IsolatedOptions};
use crate::services::mcp_context::McpToolDef;

pub const CHECK_TIMEOUT: Duration = Duration::from_secs(10);
const CACHE_SETTING: &str = "mcp_health_cache";
const PROTOCOL_VERSION: &str = "2025-06-18";
const MAX_TOOLS: usize = 200;

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum McpHealthStatus {
    /// Answered `initialize` (and `tools/list` where supported).
    Ok,
    /// Could not start, exited or answered with an error.
    Failed,
    /// No answer within the time limit; the process tree was killed.
    Timeout,
    /// EX-04: a remote server answered 401 with an OAuth `WWW-Authenticate`
    /// challenge: reachable, but CC Switch has to sign in first.
    NeedsSignIn,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpHealthResult {
    pub server_id: String,
    pub status: McpHealthStatus,
    /// `serverInfo.name` from the `initialize` answer.
    pub server_name: Option<String>,
    pub tools: Vec<String>,
    pub message: Option<String>,
    #[cfg_attr(test, ts(type = "number"))]
    pub duration_ms: u64,
    /// Unix milliseconds.
    #[cfg_attr(test, ts(type = "number"))]
    pub checked_at: i64,
    /// EX-04: CC Switch holds an OAuth token for this server.
    #[serde(default)]
    pub signed_in: bool,
    /// OB-11: description and input schema of every listed tool.
    #[serde(default)]
    pub tool_defs: Vec<McpToolDef>,
    /// OB-11: estimated tokens the tool definitions add to the context
    /// (`None` when the tools could not be listed).
    #[serde(default)]
    #[cfg_attr(test, ts(type = "number | null"))]
    pub context_tokens: Option<u64>,
}

#[derive(Debug, Default)]
struct Outcome {
    server_name: Option<String>,
    tools: Vec<String>,
    tool_defs: Vec<McpToolDef>,
    listed: bool,
    message: Option<String>,
}

impl Outcome {
    /// Keep names and definitions (OB-11) of a `tools/list` result.
    fn set_tools(&mut self, result: &Value) {
        self.tools = tool_names(result);
        self.tool_defs = result
            .get("tools")
            .and_then(Value::as_array)
            .map(|tools| {
                tools
                    .iter()
                    .filter_map(McpToolDef::from_listing)
                    .take(MAX_TOOLS)
                    .collect()
            })
            .unwrap_or_default();
        self.listed = true;
    }
}

fn rpc(id: u64, method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

fn initialize_request() -> Value {
    rpc(
        1,
        "initialize",
        json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": { "name": "cc-switch-health-check", "version": env!("CARGO_PKG_VERSION") },
        }),
    )
}

fn initialized_notification() -> Value {
    json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })
}

fn tool_names(result: &Value) -> Vec<String> {
    result
        .get("tools")
        .and_then(Value::as_array)
        .map(|tools| {
            tools
                .iter()
                .filter_map(|t| t.get("name").and_then(Value::as_str))
                .take(MAX_TOOLS)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn rpc_error(resp: &Value) -> Option<String> {
    resp.get("error").map(|e| {
        e.get("message")
            .and_then(Value::as_str)
            .unwrap_or("error")
            .to_string()
    })
}

fn string_map(spec: &Value, key: &str) -> Vec<(String, String)> {
    spec.get(key)
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// stdio
// ---------------------------------------------------------------------------

enum StdioError {
    Failed(String),
    Timeout,
}

fn stdio_command(command: &str, args: &[String]) -> Command {
    // `npx`, `uvx` … are `.cmd` shims on Windows, which only `cmd` resolves.
    #[cfg(windows)]
    {
        let mut cmd = Command::new("cmd");
        cmd.arg("/C").arg(command).args(args);
        cmd
    }
    #[cfg(not(windows))]
    {
        let mut cmd = Command::new(command);
        cmd.args(args);
        cmd
    }
}

fn check_stdio(spec: &Value, timeout: Duration) -> Result<Outcome, StdioError> {
    let command = spec
        .get("command")
        .and_then(Value::as_str)
        .filter(|c| !c.trim().is_empty())
        .ok_or_else(|| StdioError::Failed("no command".into()))?;
    let args: Vec<String> = spec
        .get("args")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let env = string_map(spec, "env")
        .into_iter()
        .map(|(k, v)| (OsString::from(k), OsString::from(v)))
        .collect();
    let mut cmd = stdio_command(command, &args);
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let opts = IsolatedOptions {
        timeout,
        env,
        max_output: 64 * 1024,
    };
    // Dropping `child` kills the whole tree and removes its temp cwd.
    let mut child = IsolatedChild::spawn(&mut cmd, &opts)
        .map_err(|e| StdioError::Failed(format!("cannot start '{command}': {e}")))?;
    let deadline = Instant::now() + timeout;
    let mut stdin = child.child_mut().stdin.take().expect("piped stdin");
    let stdout = child.child_mut().stdout.take().expect("piped stdout");
    let stderr = child.child_mut().stderr.take();

    // Keep the tail of stderr for the error message.
    let stderr_tail = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut s) = stderr {
            let mut chunk = [0u8; 4096];
            while let Ok(n) = s.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
                if buf.len() > 8192 {
                    buf.drain(..buf.len() - 4096);
                }
            }
        }
        String::from_utf8_lossy(&buf).trim().to_string()
    });
    let (tx, rx) = mpsc::channel::<Value>();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            // Servers sometimes print banners on stdout; skip non-JSON lines.
            if let Ok(v) = serde_json::from_str::<Value>(line.trim()) {
                if tx.send(v).is_err() {
                    break;
                }
            }
        }
    });

    let mut send = |msg: &Value| -> Result<(), StdioError> {
        writeln!(stdin, "{msg}")
            .and_then(|_| stdin.flush())
            .map_err(|e| StdioError::Failed(format!("server closed stdin: {e}")))
    };
    let wait_for = |id: u64| -> Result<Value, StdioError> {
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(StdioError::Timeout);
            }
            match rx.recv_timeout(left) {
                Ok(msg) if msg.get("id").and_then(Value::as_u64) == Some(id) => return Ok(msg),
                Ok(_) => continue, // notifications / server requests
                Err(mpsc::RecvTimeoutError::Timeout) => return Err(StdioError::Timeout),
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(StdioError::Failed("server exited".into()))
                }
            }
        }
    };

    let result = (|| {
        send(&initialize_request())?;
        let init = wait_for(1)?;
        if let Some(e) = rpc_error(&init) {
            return Err(StdioError::Failed(format!("initialize failed: {e}")));
        }
        let mut out = Outcome {
            server_name: init
                .pointer("/result/serverInfo/name")
                .and_then(Value::as_str)
                .map(str::to_string),
            ..Default::default()
        };
        send(&initialized_notification())?;
        if init.pointer("/result/capabilities/tools").is_some() {
            send(&rpc(2, "tools/list", json!({})))?;
            let tools = wait_for(2)?;
            match rpc_error(&tools) {
                Some(e) => out.message = Some(format!("tools/list failed: {e}")),
                None => out.set_tools(tools.get("result").unwrap_or(&Value::Null)),
            }
        }
        Ok(out)
    })();
    child.kill_tree();
    drop(child);
    match result {
        Err(StdioError::Failed(msg)) => {
            let tail = stderr_tail.join().unwrap_or_default();
            let skip = tail.chars().count().saturating_sub(300);
            let tail: String = tail.chars().skip(skip).collect();
            Err(StdioError::Failed(if tail.is_empty() {
                msg
            } else {
                format!("{msg}: {tail}")
            }))
        }
        other => other,
    }
}

// ---------------------------------------------------------------------------
// http / sse
// ---------------------------------------------------------------------------

/// Message of a check that ended in an OAuth challenge (EX-04).
const SIGN_IN_MESSAGE: &str = "needs sign-in (OAuth)";

/// `Some(message)` when `resp` is a 401 with an OAuth bearer challenge.
fn sign_in_required(resp: &reqwest::Response) -> Option<String> {
    if resp.status() != reqwest::StatusCode::UNAUTHORIZED {
        return None;
    }
    resp.headers()
        .get("www-authenticate")
        .and_then(|v| v.to_str().ok())
        .filter(|h| crate::services::mcp_oauth::is_bearer_challenge(h))
        .map(|_| SIGN_IN_MESSAGE.to_string())
}

pub(crate) fn http_client(url: &str) -> reqwest::Client {
    let loopback = reqwest::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .is_some_and(|h| h == "localhost" || h == "127.0.0.1" || h == "[::1]" || h == "::1");
    if loopback {
        // A local server must not go through an upstream proxy.
        reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap_or_else(|_| crate::proxy::http_client::get())
    } else {
        crate::proxy::http_client::get()
    }
}

/// The JSON-RPC answer with `id` in a JSON or SSE body.
fn find_response(content_type: &str, body: &str, id: u64) -> Option<Value> {
    let matches = |v: &Value| v.get("id").and_then(Value::as_u64) == Some(id);
    if content_type.contains("text/event-stream") {
        body.lines()
            .filter_map(|l| l.strip_prefix("data:"))
            .filter_map(|d| serde_json::from_str::<Value>(d.trim()).ok())
            .find(matches)
    } else {
        let v: Value = serde_json::from_str(body).ok()?;
        match v {
            Value::Array(items) => items.into_iter().find(matches),
            v if matches(&v) => Some(v),
            _ => None,
        }
    }
}

async fn check_http(spec: &Value) -> Result<Outcome, String> {
    let url = spec
        .get("url")
        .and_then(Value::as_str)
        .ok_or("no url")?
        .to_string();
    let client = http_client(&url);
    let headers = string_map(spec, "headers");
    let is_sse = spec.get("type").and_then(Value::as_str) == Some("sse");

    if is_sse {
        let mut req = client.get(&url).header("Accept", "text/event-stream");
        for (k, v) in &headers {
            req = req.header(k, v);
        }
        let resp = req.send().await.map_err(|e| e.without_url().to_string())?;
        let ct = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        if let Some(m) = sign_in_required(&resp) {
            return Err(m);
        }
        if !resp.status().is_success() {
            return Err(format!("HTTP {}", resp.status()));
        }
        if !ct.contains("text/event-stream") {
            return Err(format!("not an event stream ({ct})"));
        }
        return Ok(Outcome {
            message: Some(
                "sse: event stream reachable (tools are not listed for legacy SSE)".into(),
            ),
            ..Default::default()
        });
    }

    let post = |session: Option<String>, body: Value| {
        let mut req = client
            .post(&url)
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json")
            .header("MCP-Protocol-Version", PROTOCOL_VERSION);
        for (k, v) in &headers {
            req = req.header(k, v);
        }
        if let Some(s) = session {
            req = req.header("Mcp-Session-Id", s);
        }
        req.json(&body).send()
    };
    let resp = post(None, initialize_request())
        .await
        .map_err(|e| e.without_url().to_string())?;
    if let Some(m) = sign_in_required(&resp) {
        return Err(m);
    }
    if !resp.status().is_success() {
        return Err(format!("initialize: HTTP {}", resp.status()));
    }
    let session = resp
        .headers()
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let ct = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let body = resp.text().await.map_err(|e| e.without_url().to_string())?;
    let init = find_response(&ct, &body, 1).ok_or("no initialize response")?;
    if let Some(e) = rpc_error(&init) {
        return Err(format!("initialize failed: {e}"));
    }
    let mut out = Outcome {
        server_name: init
            .pointer("/result/serverInfo/name")
            .and_then(Value::as_str)
            .map(str::to_string),
        ..Default::default()
    };
    let _ = post(session.clone(), initialized_notification()).await;
    if init.pointer("/result/capabilities/tools").is_some() {
        let resp = post(session.clone(), rpc(2, "tools/list", json!({})))
            .await
            .map_err(|e| e.without_url().to_string())?;
        let ct = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        let body = resp.text().await.map_err(|e| e.without_url().to_string())?;
        match find_response(&ct, &body, 2) {
            Some(r) => match rpc_error(&r) {
                Some(e) => out.message = Some(format!("tools/list failed: {e}")),
                None => out.set_tools(r.get("result").unwrap_or(&Value::Null)),
            },
            None => out.message = Some("no tools/list response".into()),
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// entry points
// ---------------------------------------------------------------------------

/// Check one server spec (`McpServer.server`) within `timeout`.
pub async fn check(server_id: &str, spec: &Value, timeout: Duration) -> McpHealthResult {
    let started = Instant::now();
    let kind = spec.get("type").and_then(Value::as_str).unwrap_or("stdio");
    let (status, outcome) = match kind {
        "http" | "sse" => match tokio::time::timeout(timeout, check_http(spec)).await {
            Ok(Ok(o)) => (McpHealthStatus::Ok, o),
            Ok(Err(msg)) if msg == SIGN_IN_MESSAGE => (
                McpHealthStatus::NeedsSignIn,
                Outcome {
                    message: Some(msg),
                    ..Default::default()
                },
            ),
            Ok(Err(msg)) => (
                McpHealthStatus::Failed,
                Outcome {
                    message: Some(msg),
                    ..Default::default()
                },
            ),
            Err(_) => (McpHealthStatus::Timeout, Outcome::default()),
        },
        "stdio" => {
            let spec = spec.clone();
            let joined = tokio::task::spawn_blocking(move || check_stdio(&spec, timeout)).await;
            match joined {
                Ok(Ok(o)) => (McpHealthStatus::Ok, o),
                Ok(Err(StdioError::Timeout)) => (McpHealthStatus::Timeout, Outcome::default()),
                Ok(Err(StdioError::Failed(msg))) => (
                    McpHealthStatus::Failed,
                    Outcome {
                        message: Some(msg),
                        ..Default::default()
                    },
                ),
                Err(e) => (
                    McpHealthStatus::Failed,
                    Outcome {
                        message: Some(format!("check task failed: {e}")),
                        ..Default::default()
                    },
                ),
            }
        }
        other => (
            McpHealthStatus::Failed,
            Outcome {
                message: Some(format!("unsupported server type '{other}'")),
                ..Default::default()
            },
        ),
    };
    let context_tokens = (status == McpHealthStatus::Ok && outcome.listed)
        .then(|| crate::services::mcp_context::total_tokens(&outcome.tool_defs));
    McpHealthResult {
        server_id: server_id.to_string(),
        status,
        server_name: outcome.server_name,
        tools: outcome.tools,
        tool_defs: outcome.tool_defs,
        context_tokens,
        message: outcome.message,
        duration_ms: started.elapsed().as_millis() as u64,
        checked_at: chrono::Utc::now().timestamp_millis(),
        signed_in: false,
    }
}

/// Cached results by server id.
pub fn cached(db: &Database) -> Result<HashMap<String, McpHealthResult>, AppError> {
    Ok(db
        .get_setting(CACHE_SETTING)?
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default())
}

/// Store a result (results of servers that no longer exist are dropped).
pub fn store(db: &Database, result: &McpHealthResult) -> Result<(), AppError> {
    let existing: std::collections::HashSet<String> =
        db.get_all_mcp_servers()?.into_keys().collect();
    let mut cache = cached(db)?;
    cache.retain(|id, _| existing.contains(id));
    cache.insert(result.server_id.clone(), result.clone());
    let text =
        serde_json::to_string(&cache).map_err(|source| AppError::JsonSerialize { source })?;
    db.set_setting(CACHE_SETTING, &text)
}

/// Check a configured server and cache the result.
pub async fn check_configured(db: &Database, server_id: &str) -> Result<McpHealthResult, AppError> {
    let server = db
        .get_all_mcp_servers()?
        .shift_remove(server_id)
        .ok_or_else(|| AppError::InvalidInput(format!("MCP server '{server_id}' not found")))?;
    let mut spec = server.server.clone();
    // EX-04: a token from "Sign in" is used for this check only.
    if let Some(token) = crate::services::mcp_oauth::access_token(db, server_id).await {
        with_bearer(&mut spec, &token);
    }
    let mut result = check(server_id, &spec, CHECK_TIMEOUT).await;
    result.signed_in = crate::services::mcp_oauth::load(db, server_id).is_some();
    store(db, &result)?;
    Ok(result)
}

/// Add `Authorization: Bearer <token>` unless the spec sets its own.
fn with_bearer(spec: &mut Value, token: &str) {
    let Some(obj) = spec.as_object_mut() else {
        return;
    };
    let headers = obj
        .entry("headers")
        .or_insert_with(|| Value::Object(Default::default()));
    if let Some(h) = headers.as_object_mut() {
        if !h.keys().any(|k| k.eq_ignore_ascii_case("authorization")) {
            h.insert("Authorization".into(), format!("Bearer {token}").into());
        }
    }
}

#[cfg(test)]
#[path = "mcp_health_tests.rs"]
mod tests;
