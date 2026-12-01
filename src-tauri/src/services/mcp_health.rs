//! MCP server health checks (CCS-720).
//!
//! A check performs the MCP handshake the way a client would: `initialize`,
//! `notifications/initialized` and `tools/list`, over stdio (the server is
//! spawned and killed afterwards) or Streamable HTTP (JSON or SSE replies).
//! Legacy SSE servers are checked by opening their event stream. Every check
//! has a deadline; the result (status, tool count, latency, last error) is
//! cached in memory for the MCP panel.
//!
//! Servers imported through a deep link carry [`UNAPPROVED_TAG`] until the
//! user approves them: periodic checks never start them, and an on-demand
//! check reports `unapproved` instead of running anything.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{json, Value};

use crate::app_config::McpServer;

/// Tag of servers imported via deep link and not approved yet.
pub const UNAPPROVED_TAG: &str = "deeplink-unapproved";
/// Deadline of one check.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_ERROR_LEN: usize = 500;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum McpHealthStatus {
    Healthy,
    Unhealthy,
    Timeout,
    /// Imported via deep link and not approved: not run.
    Unapproved,
    /// No command / URL to check.
    Unsupported,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct McpHealth {
    pub server_id: String,
    pub status: McpHealthStatus,
    pub tool_count: Option<usize>,
    pub latency_ms: u64,
    pub error: Option<String>,
    /// Milliseconds since the Unix epoch.
    pub checked_at: i64,
}

static CACHE: Mutex<Option<HashMap<String, McpHealth>>> = Mutex::new(None);

/// Last result per server id.
pub fn cached() -> HashMap<String, McpHealth> {
    CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_default()
}

fn remember(health: &McpHealth) {
    CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(health.server_id.clone(), health.clone());
}

pub fn is_unapproved(server: &McpServer) -> bool {
    server.tags.iter().any(|t| t == UNAPPROVED_TAG)
}

fn truncate(text: &str) -> String {
    let text = text.trim();
    if text.len() <= MAX_ERROR_LEN {
        return text.to_string();
    }
    let mut end = MAX_ERROR_LEN;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}

fn initialize_request() -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "cc-switch", "version": env!("CARGO_PKG_VERSION") }
        }
    })
}

fn initialized_notification() -> Value {
    json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })
}

fn tools_list_request() -> Value {
    json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {} })
}

/// Outcome of a transport-level check.
#[derive(Debug)]
enum Probe {
    Ok(Option<usize>),
    Failed(String),
    TimedOut,
}

fn rpc_error(response: &Value) -> Option<String> {
    response.get("error").map(|e| {
        e.get("message")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| e.to_string())
    })
}

fn tool_count(response: &Value) -> Option<usize> {
    response
        .get("result")
        .and_then(|r| r.get("tools"))
        .and_then(Value::as_array)
        .map(Vec::len)
}

// ---- stdio -----------------------------------------------------------------

fn string_list(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn probe_stdio(spec: &Value, timeout: Duration) -> Probe {
    let Some(command) = spec.get("command").and_then(Value::as_str) else {
        return Probe::Failed("missing command".into());
    };
    let args = string_list(spec.get("args"));
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.arg("/C").arg(command);
        c
    } else {
        Command::new(command)
    };
    process_tree::isolate(&mut cmd);
    cmd.args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(env) = spec.get("env").and_then(Value::as_object) {
        for (k, v) in env {
            if let Some(v) = v.as_str() {
                cmd.env(k, v);
            }
        }
    }
    if let Some(cwd) = spec.get("cwd").and_then(Value::as_str) {
        cmd.current_dir(cwd);
    }
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(err) => return Probe::Failed(format!("failed to start {command}: {err}")),
    };
    let tree = process_tree::Tree::attach(&child);
    let deadline = Instant::now() + timeout;

    let (tx, rx) = mpsc::channel::<Option<String>>();
    let stdout = child.stdout.take().expect("piped stdout");
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            match line {
                Ok(line) => {
                    if tx.send(Some(line)).is_err() {
                        return;
                    }
                }
                Err(_) => break,
            }
        }
        let _ = tx.send(None);
    });
    let stderr = child.stderr.take().expect("piped stderr");
    let stderr_tail = std::sync::Arc::new(Mutex::new(String::new()));
    let tail = stderr_tail.clone();
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            let mut tail = tail.lock().unwrap_or_else(|e| e.into_inner());
            tail.push_str(&line);
            tail.push('\n');
            if tail.len() > 4 * MAX_ERROR_LEN {
                let cut = tail.len() - 2 * MAX_ERROR_LEN;
                let cut = (cut..tail.len())
                    .find(|i| tail.is_char_boundary(*i))
                    .unwrap_or(tail.len());
                tail.drain(..cut);
            }
        }
    });
    let mut stdin = child.stdin.take().expect("piped stdin");

    let outcome = (|| {
        let mut send = |message: Value| -> Result<(), String> {
            writeln!(stdin, "{message}")
                .and_then(|_| stdin.flush())
                .map_err(|e| format!("write to server failed: {e}"))
        };
        let wait_for = |id: i64| -> Result<Value, Option<String>> {
            loop {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(None);
                }
                match rx.recv_timeout(left) {
                    Ok(Some(line)) => {
                        let Ok(message) = serde_json::from_str::<Value>(&line) else {
                            continue; // log output on stdout
                        };
                        if message.get("id").and_then(Value::as_i64) == Some(id) {
                            return Ok(message);
                        }
                    }
                    Ok(None) => return Err(Some("server exited".to_string())),
                    Err(mpsc::RecvTimeoutError::Timeout) => return Err(None),
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        return Err(Some("server exited".to_string()))
                    }
                }
            }
        };
        send(initialize_request()).map_err(Some)?;
        let init = wait_for(1)?;
        if let Some(err) = rpc_error(&init) {
            return Err(Some(format!("initialize failed: {err}")));
        }
        send(initialized_notification()).map_err(Some)?;
        send(tools_list_request()).map_err(Some)?;
        let tools = wait_for(2)?;
        if let Some(err) = rpc_error(&tools) {
            return Err(Some(format!("tools/list failed: {err}")));
        }
        Ok(tool_count(&tools))
    })();

    // `npx`/`uvx` start the real server as a grandchild: end the whole tree.
    tree.kill();
    let _ = child.kill();
    let status = child.wait().ok();
    match outcome {
        Ok(count) => Probe::Ok(count),
        Err(None) => Probe::TimedOut,
        Err(Some(reason)) => {
            // Give the stderr reader a moment to collect the last lines.
            std::thread::sleep(Duration::from_millis(50));
            let tail = stderr_tail
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            let code = status
                .and_then(|s| s.code())
                .map(|c| format!(" (exit code {c})"))
                .unwrap_or_default();
            let detail = if tail.trim().is_empty() {
                String::new()
            } else {
                format!(": {}", tail.trim())
            };
            Probe::Failed(format!("{reason}{code}{detail}"))
        }
    }
}

/// Kills a probe together with every process it started (CCS-916).
mod process_tree {
    use std::process::{Child, Command};

    /// Unix: the probe leads a new process group.
    #[cfg(unix)]
    pub fn isolate(cmd: &mut Command) {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }

    /// Windows: no console window flashes up for a probe.
    #[cfg(windows)]
    pub fn isolate(cmd: &mut Command) {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(crate::services::tool_lifecycle::CREATE_NO_WINDOW);
    }

    #[cfg(not(any(unix, windows)))]
    pub fn isolate(_cmd: &mut Command) {}

    #[cfg(unix)]
    pub struct Tree {
        pgid: i32,
    }

    #[cfg(unix)]
    impl Tree {
        pub fn attach(child: &Child) -> Self {
            Self {
                pgid: child.id() as i32,
            }
        }

        pub fn kill(&self) {
            // SAFETY: plain syscall; the group was created by `isolate`, so
            // it only holds the probe and its descendants.
            unsafe {
                libc::killpg(self.pgid, libc::SIGKILL);
            }
        }
    }

    /// Windows: a Job Object that kills every process in it when closed.
    #[cfg(windows)]
    pub struct Tree {
        job: Option<windows_sys::Win32::Foundation::HANDLE>,
    }

    #[cfg(windows)]
    impl Tree {
        pub fn attach(child: &Child) -> Self {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::Foundation::CloseHandle;
            use windows_sys::Win32::System::JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
                SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            };
            // SAFETY: Win32 calls on handles owned here; the job is closed on
            // every failure path.
            unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if job.is_null() {
                    return Self { job: None };
                }
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let ok = SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    &info as *const _ as *const core::ffi::c_void,
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                ) != 0
                    && AssignProcessToJobObject(job, child.as_raw_handle() as _) != 0;
                if !ok {
                    CloseHandle(job);
                    return Self { job: None };
                }
                Self { job: Some(job) }
            }
        }

        pub fn kill(&self) {
            use windows_sys::Win32::System::JobObjects::TerminateJobObject;
            if let Some(job) = self.job {
                // SAFETY: `job` is a live job handle owned by this value.
                unsafe {
                    TerminateJobObject(job, 1);
                }
            }
        }
    }

    #[cfg(windows)]
    impl Drop for Tree {
        fn drop(&mut self) {
            if let Some(job) = self.job.take() {
                // SAFETY: closing the handle kills what is left (KILL_ON_JOB_CLOSE).
                unsafe {
                    windows_sys::Win32::Foundation::CloseHandle(job);
                }
            }
        }
    }

    #[cfg(not(any(unix, windows)))]
    pub struct Tree;

    #[cfg(not(any(unix, windows)))]
    impl Tree {
        pub fn attach(_child: &Child) -> Self {
            Tree
        }
        pub fn kill(&self) {}
    }
}

// ---- HTTP ------------------------------------------------------------------

fn headers_of(spec: &Value) -> reqwest::header::HeaderMap {
    let mut headers = reqwest::header::HeaderMap::new();
    if let Some(map) = spec.get("headers").and_then(Value::as_object) {
        for (k, v) in map {
            if let (Ok(name), Some(Ok(value))) = (
                reqwest::header::HeaderName::from_bytes(k.as_bytes()),
                v.as_str().map(reqwest::header::HeaderValue::from_str),
            ) {
                headers.insert(name, value);
            }
        }
    }
    headers
}

/// JSON-RPC message with `id` from a JSON or SSE response body.
fn find_response(body: &str, content_type: &str, id: i64) -> Option<Value> {
    let candidates: Vec<&str> = if content_type.contains("text/event-stream") {
        body.lines()
            .filter_map(|l| l.strip_prefix("data:"))
            .map(str::trim)
            .collect()
    } else {
        vec![body]
    };
    candidates
        .into_iter()
        .filter_map(|c| serde_json::from_str::<Value>(c).ok())
        .flat_map(|v| match v {
            Value::Array(items) => items,
            other => vec![other],
        })
        .find(|m| m.get("id").and_then(Value::as_i64) == Some(id))
}

async fn post_rpc(
    client: &reqwest::Client,
    url: &str,
    headers: &reqwest::header::HeaderMap,
    session: Option<&str>,
    message: &Value,
    id: Option<i64>,
) -> Result<(Option<Value>, Option<String>), String> {
    let mut request = client
        .post(url)
        .headers(headers.clone())
        .header("Accept", "application/json, text/event-stream")
        .json(message);
    if let Some(session) = session {
        request = request.header("Mcp-Session-Id", session);
    }
    let response = request.send().await.map_err(|e| e.to_string())?;
    let status = response.status();
    let session = response
        .headers()
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let body = response.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("HTTP {status}: {}", truncate(&body)));
    }
    let Some(id) = id else {
        return Ok((None, session));
    };
    let reply = find_response(&body, &content_type, id)
        .ok_or_else(|| format!("no JSON-RPC response to request {id}"))?;
    Ok((Some(reply), session))
}

async fn probe_http(spec: &Value, client: &reqwest::Client) -> Probe {
    let Some(url) = spec.get("url").and_then(Value::as_str) else {
        return Probe::Failed("missing url".into());
    };
    let headers = headers_of(spec);
    if spec.get("type").and_then(Value::as_str) == Some("sse") {
        // Legacy SSE transport: the event stream must open.
        return match client
            .get(url)
            .headers(headers)
            .header("Accept", "text/event-stream")
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => Probe::Ok(None),
            Ok(r) => Probe::Failed(format!("HTTP {}", r.status())),
            Err(e) if e.is_timeout() => Probe::TimedOut,
            Err(e) => Probe::Failed(e.to_string()),
        };
    }
    let result = async {
        let (init, session) =
            post_rpc(client, url, &headers, None, &initialize_request(), Some(1)).await?;
        if let Some(err) = init.as_ref().and_then(rpc_error) {
            return Err(format!("initialize failed: {err}"));
        }
        let session = session.as_deref();
        post_rpc(
            client,
            url,
            &headers,
            session,
            &initialized_notification(),
            None,
        )
        .await?;
        let (tools, _) = post_rpc(
            client,
            url,
            &headers,
            session,
            &tools_list_request(),
            Some(2),
        )
        .await?;
        let tools = tools.unwrap_or(Value::Null);
        if let Some(err) = rpc_error(&tools) {
            return Err(format!("tools/list failed: {err}"));
        }
        Ok(tool_count(&tools))
    }
    .await;
    match result {
        Ok(count) => Probe::Ok(count),
        Err(e) if e.contains("timed out") || e.contains("operation timed out") => Probe::TimedOut,
        Err(e) => Probe::Failed(e),
    }
}

/// Checks one server within `timeout`. Unapproved servers are not run.
pub async fn check_server(server: &McpServer, timeout: Duration) -> McpHealth {
    let started = Instant::now();
    let spec = server.server.clone();
    let transport = spec
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or(if spec.get("url").is_some() {
            "http"
        } else {
            "stdio"
        })
        .to_string();
    let probe = if is_unapproved(server) {
        None
    } else if transport == "stdio" {
        if spec.get("command").and_then(Value::as_str).is_none() {
            Some(Probe::Failed("missing command".into()))
        } else {
            let probe = tokio::task::spawn_blocking(move || probe_stdio(&spec, timeout)).await;
            Some(probe.unwrap_or_else(|e| Probe::Failed(e.to_string())))
        }
    } else {
        match reqwest::Client::builder().timeout(timeout).build() {
            Ok(client) => match tokio::time::timeout(timeout, probe_http(&spec, &client)).await {
                Ok(probe) => Some(probe),
                Err(_) => Some(Probe::TimedOut),
            },
            Err(e) => Some(Probe::Failed(e.to_string())),
        }
    };
    let (status, tool_count, error) = match probe {
        None => (McpHealthStatus::Unapproved, None, None),
        Some(Probe::Ok(count)) => (McpHealthStatus::Healthy, count, None),
        Some(Probe::TimedOut) => (
            McpHealthStatus::Timeout,
            None,
            Some(format!("no answer within {} ms", timeout.as_millis())),
        ),
        Some(Probe::Failed(reason)) if reason == "missing command" || reason == "missing url" => {
            (McpHealthStatus::Unsupported, None, Some(reason))
        }
        Some(Probe::Failed(reason)) => (McpHealthStatus::Unhealthy, None, Some(truncate(&reason))),
    };
    let health = McpHealth {
        server_id: server.id.clone(),
        status,
        tool_count,
        latency_ms: started.elapsed().as_millis() as u64,
        error,
        checked_at: chrono::Utc::now().timestamp_millis(),
    };
    remember(&health);
    health
}

/// Checks every server concurrently.
pub async fn check_all(servers: Vec<McpServer>, timeout: Duration) -> Vec<McpHealth> {
    let checks = servers
        .iter()
        .map(|server| check_server(server, timeout))
        .collect::<Vec<_>>();
    futures::future::join_all(checks).await
}

/// Periodic checks (opt-in, `mcpHealthCheckIntervalMinutes`): every enabled
/// interval, checks all approved servers and emits `mcp-health-updated`.
pub fn spawn_periodic_checks(app_handle: tauri::AppHandle) {
    use tauri::{Emitter, Manager};
    tauri::async_runtime::spawn(async move {
        let mut last_run: Option<Instant> = None;
        let mut tick = tokio::time::interval(Duration::from_secs(60));
        loop {
            tick.tick().await;
            let minutes = crate::settings::get_settings()
                .mcp_health_check_interval_minutes
                .unwrap_or(0);
            if minutes == 0 {
                continue;
            }
            let due = last_run
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(u64::from(minutes) * 60));
            if !due {
                continue;
            }
            last_run = Some(Instant::now());
            let servers = {
                let state = app_handle.state::<crate::store::AppState>();
                match state.db.get_all_mcp_servers() {
                    Ok(map) => map.into_values().collect::<Vec<_>>(),
                    Err(e) => {
                        log::warn!("MCP health check: cannot list servers: {e}");
                        continue;
                    }
                }
            };
            // Periodic checks never start unapproved servers.
            let servers: Vec<McpServer> =
                servers.into_iter().filter(|s| !is_unapproved(s)).collect();
            let results = check_all(servers, DEFAULT_TIMEOUT).await;
            let _ = app_handle.emit("mcp-health-updated", &results);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_config::McpApps;

    fn server(id: &str, spec: Value, tags: Vec<String>) -> McpServer {
        McpServer {
            id: id.into(),
            name: id.into(),
            server: spec,
            apps: McpApps::default(),
            description: None,
            homepage: None,
            docs: None,
            tags,
        }
    }

    #[cfg(unix)]
    fn sh(script: &str) -> Value {
        json!({ "type": "stdio", "command": "sh", "args": ["-c", script] })
    }

    #[cfg(unix)]
    const HEALTHY: &str = r#"read init
echo 'starting up (log line on stdout)'
echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-03-26","capabilities":{"tools":{}},"serverInfo":{"name":"fake","version":"1"}}}'
read initialized
read list
echo '{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"a"},{"name":"b"},{"name":"c"}]}}'
sleep 5"#;

    #[cfg(unix)]
    #[tokio::test]
    async fn healthy_crashing_and_slow_stdio_servers() {
        let timeout = Duration::from_millis(1500);
        let healthy = check_server(&server("ok", sh(HEALTHY), vec![]), timeout).await;
        assert_eq!(healthy.status, McpHealthStatus::Healthy, "{healthy:?}");
        assert_eq!(healthy.tool_count, Some(3));

        let crashing = check_server(
            &server(
                "crash",
                sh("echo 'boom: missing API key' >&2; exit 3"),
                vec![],
            ),
            timeout,
        )
        .await;
        assert_eq!(crashing.status, McpHealthStatus::Unhealthy, "{crashing:?}");
        let error = crashing.error.unwrap();
        assert!(error.contains("exit code 3"), "{error}");
        assert!(error.contains("boom: missing API key"), "{error}");

        let slow = check_server(
            &server("slow", sh("sleep 10"), vec![]),
            Duration::from_millis(300),
        )
        .await;
        assert_eq!(slow.status, McpHealthStatus::Timeout, "{slow:?}");
        assert!(
            slow.latency_ms < 3000,
            "the slow server is killed at the deadline"
        );

        let missing = check_server(
            &server(
                "missing",
                json!({"type":"stdio","command":"/nonexistent/fake-mcp-binary"}),
                vec![],
            ),
            timeout,
        )
        .await;
        assert_eq!(missing.status, McpHealthStatus::Unhealthy);

        assert_eq!(cached()["ok"].tool_count, Some(3));
    }

    /// CCS-916: a server started through a wrapper (`npx`, `uvx`) runs as a
    /// grandchild; it must not survive the probe deadline.
    #[cfg(unix)]
    #[test]
    fn probe_kills_grandchildren_at_the_deadline() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("grandchild.pid");
        let spec = sh(&format!(
            "sleep 60 & echo $! > {}; wait",
            pid_file.display()
        ));
        let started = Instant::now();
        let probe = probe_stdio(&spec, Duration::from_millis(500));
        assert!(matches!(probe, Probe::TimedOut), "{probe:?}");
        assert!(started.elapsed() < Duration::from_secs(5));
        let pid: i32 = std::fs::read_to_string(&pid_file)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let alive = || {
            // SAFETY: signal 0 only checks that the process exists.
            let exists = unsafe { libc::kill(pid, 0) } == 0;
            // An unreaped zombie (no init reaping in containers) is dead.
            let zombie = std::fs::read_to_string(format!("/proc/{pid}/stat"))
                .map(|stat| {
                    stat.rsplit(')')
                        .next()
                        .is_some_and(|rest| rest.trim_start().starts_with('Z'))
                })
                .unwrap_or(false);
            exists && !zombie
        };
        let deadline = Instant::now() + Duration::from_secs(2);
        while alive() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!alive(), "grandchild {pid} survived the probe");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn unapproved_deeplink_servers_are_never_started() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("ran");
        let spec = sh(&format!("touch {}; {HEALTHY}", marker.display()));
        let result = check_server(
            &server("dl", spec, vec![UNAPPROVED_TAG.to_string()]),
            Duration::from_secs(2),
        )
        .await;
        assert_eq!(result.status, McpHealthStatus::Unapproved);
        assert!(!marker.exists(), "the server process was not started");
    }

    async fn fake_http_server(
        reply: impl Fn(&Value) -> Option<(String, String)> + Send + Sync + 'static,
    ) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let reply = std::sync::Arc::new(reply);
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let reply = reply.clone();
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 4096];
                    loop {
                        let n = socket.read(&mut chunk).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        buf.extend_from_slice(&chunk[..n]);
                        let text = String::from_utf8_lossy(&buf).to_string();
                        if let Some(split) = text.find("\r\n\r\n") {
                            let len = text[..split]
                                .lines()
                                .find_map(|l| {
                                    l.to_ascii_lowercase()
                                        .strip_prefix("content-length:")
                                        .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                                })
                                .unwrap_or(0);
                            if buf.len() >= split + 4 + len {
                                let body: Value =
                                    serde_json::from_slice(&buf[split + 4..split + 4 + len])
                                        .unwrap_or(Value::Null);
                                let response = match reply(&body) {
                                    Some((ctype, payload)) => format!(
                                        "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nMcp-Session-Id: s1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                                        payload.len()
                                    ),
                                    None => "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string(),
                                };
                                let _ = socket.write_all(response.as_bytes()).await;
                                return;
                            }
                        }
                    }
                });
            }
        });
        format!("http://{addr}/mcp")
    }

    #[tokio::test]
    async fn streamable_http_server_with_sse_replies() {
        let url = fake_http_server(|body| {
            let id = body.get("id")?.as_i64()?;
            let result = if id == 1 {
                json!({"protocolVersion":"2025-03-26","capabilities":{}})
            } else {
                json!({"tools":[{"name":"x"}]})
            };
            let message = json!({"jsonrpc":"2.0","id":id,"result":result});
            Some((
                "text/event-stream".into(),
                format!("event: message\ndata: {message}\n\n"),
            ))
        })
        .await;
        let result = check_server(
            &server("http", json!({"type":"http","url":url}), vec![]),
            Duration::from_secs(5),
        )
        .await;
        assert_eq!(result.status, McpHealthStatus::Healthy, "{result:?}");
        assert_eq!(result.tool_count, Some(1));
    }

    #[tokio::test]
    async fn http_rpc_error_is_unhealthy() {
        let url = fake_http_server(|body| {
            let id = body.get("id")?.as_i64()?;
            let message =
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32600,"message":"unauthorized"}});
            Some(("application/json".into(), message.to_string()))
        })
        .await;
        let result = check_server(
            &server("bad", json!({"type":"http","url":url}), vec![]),
            Duration::from_secs(5),
        )
        .await;
        assert_eq!(result.status, McpHealthStatus::Unhealthy);
        assert!(result.error.unwrap().contains("unauthorized"));
    }
}
