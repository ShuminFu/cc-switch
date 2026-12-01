//! MO-01: `cc-switch-cli proxy serve` as a real process without a display:
//! it serves an e2e request, logs usage with the client key's name, honours
//! revocation, holds the per-database lock and stops on SIGTERM.
//! MO-07: `--ssh` through a fake `ssh` that runs the remote command locally.
#![allow(clippy::disallowed_methods)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use cc_switch_lib::{Database, Provider};
use serde_json::{json, Value};

fn cli(home: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_cc-switch-cli"));
    cmd.env("CC_SWITCH_TEST_HOME", home)
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY");
    cmd
}

/// A one-reply-per-connection upstream answering every request with an
/// Anthropic message.
fn mock_upstream() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for (n, stream) in listener.incoming().enumerate() {
            let Ok(mut stream) = stream else { continue };
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut len = 0usize;
                let mut method = String::new();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 {
                        return;
                    }
                    if method.is_empty() {
                        method = line.clone();
                    }
                    let l = line.to_ascii_lowercase();
                    if let Some(v) = l.strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap_or(0);
                    }
                    if line == "\r\n" {
                        break;
                    }
                }
                let mut body = vec![0; len];
                let _ = reader.read_exact(&mut body);
                let payload = json!({
                    "id": format!("msg_{n}"), "type": "message", "role": "assistant",
                    "model": "claude-test", "content": [{"type": "text", "text": "hi"}],
                    "stop_reason": "end_turn", "usage": {"input_tokens": 3, "output_tokens": 2}
                })
                .to_string();
                let body = if method.starts_with("HEAD") {
                    ""
                } else {
                    payload.as_str()
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    payload.len()
                );
            });
        }
    });
    format!("http://{addr}")
}

/// Minimal HTTP/1.1 client: returns (status, body).
fn http(
    port: u16,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nhost: 127.0.0.1:{port}\r\nconnection: close\r\ncontent-length: {}\r\n",
        body.len()
    );
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    stream.write_all(req.as_bytes()).unwrap();
    let mut resp = String::new();
    let _ = stream.read_to_string(&mut resp);
    let status = resp
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let body = resp
        .split_once("\r\n\r\n")
        .map(|(_, b)| b.to_string())
        .unwrap_or_default();
    (status, body)
}

fn hash(key: &str) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(key.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A second connection to the service's database (WAL allows it).
fn sql(home: &Path) -> rusqlite::Connection {
    let conn = rusqlite::Connection::open(home.join(".cc-switch/cc-switch.db")).unwrap();
    conn.busy_timeout(Duration::from_secs(5)).unwrap();
    conn
}

struct Serve(Child);

impl Drop for Serve {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start_serve(home: &Path, extra: &[&str]) -> (Serve, u16) {
    let mut child = cli(home)
        .args(["--json", "proxy", "serve", "--listen", "127.0.0.1:0"])
        .args(extra)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn serve");
    let stdout = child.stdout.take().unwrap();
    let mut line = String::new();
    BufReader::new(stdout).read_line(&mut line).unwrap();
    let v: Value =
        serde_json::from_str(line.trim()).unwrap_or_else(|_| panic!("serve said: {line}"));
    (Serve(child), v["port"].as_u64().unwrap() as u16)
}

fn wait_for<T>(mut f: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < deadline, "condition not met in time");
        std::thread::sleep(Duration::from_millis(50));
    }
}

const REQUEST: &str =
    r#"{"model":"claude-test","max_tokens":16,"messages":[{"role":"user","content":"hi"}]}"#;

#[test]
#[serial_test::serial]
fn headless_proxy_serves_logs_usage_and_honours_keys() {
    let home = tempfile::tempdir().unwrap();
    let upstream = mock_upstream();
    let key = "ccsk_headlessTestKey0123456789abcdefghijklmnopqrs";
    std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
    {
        let db = Database::init().expect("init db");
        let p = Provider::with_id(
            "p1".into(),
            "P1".into(),
            json!({"env": {"ANTHROPIC_BASE_URL": upstream, "ANTHROPIC_AUTH_TOKEN": "key-p1"}}),
            None,
        );
        db.save_provider("claude", &p).unwrap();
        db.set_current_provider("claude", "p1").unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let mut app = db.get_proxy_config_for_app("claude").await.unwrap();
            app.enabled = true;
            db.update_proxy_config_for_app(app).await.unwrap();
        });
        sql(home.path())
            .execute(
                "INSERT INTO proxy_client_keys (id, name, key_hash, key_prefix, scopes, created_at)
             VALUES ('k1', 'build-box', ?1, 'ccsk_head', 'proxy', 0)",
                [hash(key)],
            )
            .unwrap();
    }

    let (mut serve, port) = start_serve(home.path(), &["--require-key"]);

    // Liveness is open; everything else needs the key.
    assert_eq!(http(port, "GET", "/health", &[], "").0, 200);
    let json_headers = [
        ("content-type", "application/json"),
        ("anthropic-version", "2023-06-01"),
    ];
    assert_eq!(
        http(port, "POST", "/v1/messages", &json_headers, REQUEST).0,
        401
    );
    let bearer = format!("Bearer {key}");
    let mut with_key = json_headers.to_vec();
    with_key.push(("authorization", &bearer));
    let (status, body) = http(port, "POST", "/v1/messages", &with_key, REQUEST);
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("\"hi\""), "{body}");

    // Usage is logged with the key name (read through a second connection).
    let conn = sql(home.path());
    let name: String = wait_for(|| {
        conn.query_row(
            "SELECT client_key_name FROM proxy_request_logs WHERE client_key_name IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .ok()
    });
    assert_eq!(name, "build-box");

    // A second service on the same database is refused.
    let out = cli(home.path())
        .args(["proxy", "serve", "--listen", "127.0.0.1:0"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("running elsewhere"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // Revoked in the database: the next request is refused.
    conn.execute(
        "UPDATE proxy_client_keys SET revoked_at = 1 WHERE id = 'k1'",
        [],
    )
    .unwrap();
    assert_eq!(
        http(port, "POST", "/v1/messages", &with_key, REQUEST).0,
        401
    );

    #[cfg(unix)]
    {
        let pid = serve.0.id().to_string();
        assert!(Command::new("kill")
            .args(["-TERM", &pid])
            .status()
            .unwrap()
            .success());
        let status = wait_for(|| serve.0.try_wait().ok().flatten());
        assert!(status.success(), "clean exit on SIGTERM: {status:?}");
        // The lock is released: a new service starts.
        let (_again, port2) = start_serve(home.path(), &[]);
        assert_eq!(http(port2, "GET", "/health", &[], "").0, 200);
    }
    let _ = &mut serve;
}

/// MO-07: the fake `ssh` drops its options and the host, then runs the
/// remote command with `sh -c`, i.e. on this machine.
#[cfg(unix)]
#[test]
#[serial_test::serial]
fn ssh_runs_the_remote_cli_and_keeps_error_codes() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
    {
        let db = Database::init().expect("init db");
        let p = Provider::with_id(
            "a".into(),
            "Alpha".into(),
            json!({"env": {"ANTHROPIC_BASE_URL": "https://a.example", "ANTHROPIC_AUTH_TOKEN": "sk"}}),
            None,
        );
        db.save_provider("claude", &p).unwrap();
        db.set_current_provider("claude", "a").unwrap();
    }
    let fake = home.path().join("fake-ssh");
    let log = home.path().join("ssh-args.log");
    std::fs::write(
        &fake,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\nwhile [ \"$1\" != \"--\" ]; do shift; done\nshift; shift\nexec sh -c \"$1\"\n",
            log.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let remote_cli = env!("CARGO_BIN_EXE_cc-switch-cli");
    let run = |args: &[&str]| {
        cli(home.path())
            .env("CC_SWITCH_SSH", &fake)
            .args(["--ssh", "dev@box", "--ssh-cli", remote_cli])
            .args(args)
            .output()
            .unwrap()
    };

    let out = run(&["list", "claude"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("* Alpha  (a)"));
    let args = std::fs::read_to_string(&log).unwrap();
    assert!(args.starts_with("-T\n--\ndev@box\n"), "{args}");
    assert!(args.contains("--json list claude"), "{args}");

    let out = run(&["--json", "list", "claude"]);
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v[0]["current"], "a");

    // A remote failure keeps its exit code and AppError code.
    let out = run(&["--yes", "--json", "switch", "claude", "Nope"]);
    assert_eq!(out.status.code(), Some(1));
    let err: Value = serde_json::from_str(String::from_utf8_lossy(&out.stderr).trim()).unwrap();
    assert_eq!(err["error"]["code"], "INVALID_INPUT");
    let out = run(&["--yes", "switch", "claude", "Nope"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("no claude provider named 'Nope'"));

    // ssh itself failing maps to "unreachable".
    let out = cli(home.path())
        .env("CC_SWITCH_SSH", "/bin/false")
        .args(["--ssh", "dev@box", "status"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let out = cli(home.path())
        .env("CC_SWITCH_SSH", home.path().join("missing-ssh"))
        .args(["--ssh", "dev@box", "status"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3));
}
