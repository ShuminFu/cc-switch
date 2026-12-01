//! PL-12: MCP health checks against fake servers.

use super::*;

#[cfg(unix)]
fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only checks for existence.
    if unsafe { libc::kill(pid, 0) } != 0 {
        return false;
    }
    match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(stat) => !stat
            .rsplit(')')
            .next()
            .is_some_and(|rest| rest.trim_start().starts_with('Z')),
        Err(_) => true,
    }
}

/// A stdio MCP server in POSIX sh: answers `initialize` and `tools/list`.
#[cfg(unix)]
const FAKE_STDIO_SERVER: &str = r#"
read l
printf 'starting up\n'
printf '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"fake-%s","version":"1"}}}\n' "$GREETING"
read l
read l
printf '{"jsonrpc":"2.0","method":"notifications/message","params":{}}\n'
printf '{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"echo","description":"Echo the text back","inputSchema":{"type":"object","properties":{"text":{"type":"string"}}}},{"name":"add"}]}}\n'
sleep 30
"#;

#[cfg(unix)]
#[tokio::test]
async fn stdio_server_reports_its_tools_with_only_its_own_env() {
    let spec = json!({
        "type": "stdio",
        "command": "sh",
        "args": ["-c", FAKE_STDIO_SERVER],
        "env": { "GREETING": "hello" }
    });
    let r = check("fake", &spec, Duration::from_secs(10)).await;
    assert_eq!(r.status, McpHealthStatus::Ok, "{r:?}");
    assert_eq!(r.server_name.as_deref(), Some("fake-hello"));
    assert_eq!(r.tools, ["echo", "add"]);
    assert!(r.duration_ms < 10_000);
    // OB-11: definitions are kept and their tokens estimated.
    assert_eq!(r.tool_defs.len(), 2);
    assert_eq!(
        r.tool_defs[0].description.as_deref(),
        Some("Echo the text back")
    );
    assert_eq!(
        r.tool_defs[0].input_schema["properties"]["text"]["type"],
        "string"
    );
    let total: u64 = r.tool_defs.iter().map(|t| t.tokens).sum();
    assert!(total > 10, "{total}");
    assert_eq!(r.context_tokens, Some(total));
}

#[cfg(unix)]
#[tokio::test]
async fn hanging_server_times_out_and_its_process_tree_is_killed() {
    let marker = tempfile::tempdir().unwrap();
    let pids = marker.path().join("pids");
    // Forks a grandchild, then never answers.
    let script =
        "sleep 60 & echo $! >> \"$PIDFILE\"; (sleep 60 & echo $! >> \"$PIDFILE\"; wait) & wait";
    let spec = json!({
        "command": "sh",
        "args": ["-c", script],
        "env": { "PIDFILE": pids.to_string_lossy() }
    });
    let started = Instant::now();
    let r = check("hang", &spec, Duration::from_millis(800)).await;
    assert_eq!(r.status, McpHealthStatus::Timeout);
    assert!(started.elapsed() < Duration::from_secs(5));

    let pids: Vec<i32> = std::fs::read_to_string(&pids)
        .unwrap()
        .lines()
        .filter_map(|l| l.trim().parse().ok())
        .collect();
    assert_eq!(pids.len(), 2, "{pids:?}");
    let deadline = Instant::now() + Duration::from_secs(5);
    while pids.iter().any(|p| alive(*p)) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(pids.iter().all(|p| !alive(*p)), "process tree left running");
}

#[cfg(unix)]
#[tokio::test]
async fn crashing_server_fails_with_its_stderr() {
    let spec = json!({ "command": "sh", "args": ["-c", "echo 'boom: missing token' >&2; exit 3"] });
    let r = check("crash", &spec, Duration::from_secs(5)).await;
    assert_eq!(r.status, McpHealthStatus::Failed);
    assert!(r.message.unwrap().contains("boom: missing token"));
}

#[tokio::test]
async fn missing_command_fails_without_waiting() {
    let spec = json!({ "command": "definitely-not-a-command-ccs" });
    let started = Instant::now();
    let r = check("none", &spec, Duration::from_secs(10)).await;
    assert_eq!(r.status, McpHealthStatus::Failed);
    assert!(started.elapsed() < Duration::from_secs(5));
}

/// A one-shot HTTP server answering each request with the next body.
async fn http_server(responses: Vec<(&'static str, String)>) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        for (ct, body) in responses {
            let Ok((mut sock, _)) = listener.accept().await else {
                return;
            };
            let mut buf = vec![0u8; 16 * 1024];
            let mut read = 0;
            // Read headers + body (Content-Length) of one request.
            loop {
                let n = sock.read(&mut buf[read..]).await.unwrap_or(0);
                if n == 0 {
                    break;
                }
                read += n;
                let text = String::from_utf8_lossy(&buf[..read]).to_string();
                if let Some(end) = text.find("\r\n\r\n") {
                    let len = text
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if read >= end + 4 + len {
                        break;
                    }
                }
            }
            let resp = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: {ct}\r\nmcp-session-id: s1\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        }
    });
    format!("http://127.0.0.1:{}/mcp", addr.port())
}

#[tokio::test]
async fn http_server_is_checked_with_json_and_sse_answers() {
    let init = r#"{"jsonrpc":"2.0","id":1,"result":{"capabilities":{"tools":{}},"serverInfo":{"name":"web"}}}"#;
    let tools = r#"{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"search"}]}}"#;
    let url = http_server(vec![
        ("application/json", init.to_string()),
        ("application/json", String::new()),
        (
            "text/event-stream",
            format!("event: message\ndata: {tools}\n\n"),
        ),
    ])
    .await;
    let r = check(
        "web",
        &json!({"type": "http", "url": url}),
        Duration::from_secs(5),
    )
    .await;
    assert_eq!(r.status, McpHealthStatus::Ok, "{r:?}");
    assert_eq!(r.server_name.as_deref(), Some("web"));
    assert_eq!(r.tools, ["search"]);
}

#[tokio::test]
async fn unreachable_http_server_fails() {
    // Bind and drop to get a closed port.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let spec = json!({"type": "http", "url": format!("http://127.0.0.1:{port}/mcp")});
    let r = check("down", &spec, Duration::from_secs(5)).await;
    assert_eq!(r.status, McpHealthStatus::Failed);
}

#[test]
fn results_are_cached_per_existing_server() {
    let db = Database::memory().unwrap();
    let server = crate::app_config::McpServer {
        id: "a".into(),
        name: "A".into(),
        server: json!({"command": "x"}),
        apps: Default::default(),
        description: None,
        homepage: None,
        docs: None,
        tags: vec![],
    };
    db.save_mcp_server(&server).unwrap();
    let result = |id: &str| McpHealthResult {
        server_id: id.into(),
        status: McpHealthStatus::Ok,
        server_name: None,
        tools: vec!["t".into()],
        message: None,
        duration_ms: 5,
        checked_at: 1,
        signed_in: false,
        tool_defs: vec![],
        context_tokens: None,
    };
    store(&db, &result("a")).unwrap();
    store(&db, &result("gone")).unwrap();
    store(&db, &result("a")).unwrap();
    let cache = cached(&db).unwrap();
    assert_eq!(cache.len(), 1, "results of deleted servers are dropped");
    assert_eq!(cache["a"].tools, ["t"]);
}
