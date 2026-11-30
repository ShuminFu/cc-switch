//! Local socket between the CLI and the running app (CCS-718).
//!
//! The app listens on a loopback TCP port (`127.0.0.1`, random port) and
//! writes `{port, token, pid}` to `<config>/cli-endpoint.json`, created with
//! mode 0600 inside the 0700 config directory, so only the same OS user can
//! read the token. Every request must carry that token (compared in
//! constant time); anything else is rejected. One JSON line per request and
//! response, at most [`MAX_REQUEST_BYTES`].
//!
//! Loopback TCP was chosen over a Unix socket / named pipe so one code path
//! works on macOS, Linux and Windows; the token file provides the per-user
//! authentication a socket's file permissions would otherwise give.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::ops::Request;

/// Largest request line accepted by the server.
pub const MAX_REQUEST_BYTES: u64 = 64 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_millis(500);
const IO_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Endpoint {
    pub port: u16,
    pub token: String,
    pub pid: u32,
}

#[derive(Serialize, Deserialize)]
struct WireRequest {
    token: String,
    request: Request,
}

#[derive(Debug, Serialize, Deserialize)]
struct WireResponse {
    ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    data: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

pub fn endpoint_path() -> PathBuf {
    crate::config::get_app_config_dir().join("cli-endpoint.json")
}

fn random_token() -> String {
    use chacha20poly1305::aead::rand_core::RngCore;
    use chacha20poly1305::aead::OsRng;
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Write the endpoint file with owner-only permissions.
fn write_endpoint(path: &Path, endpoint: &Endpoint) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        crate::database::private_fs::create_private_dir_all(dir)
            .map_err(|e| std::io::Error::other(e.to_string()))?;
    }
    // Recreate so a pre-existing file with wider permissions is not reused.
    let _ = std::fs::remove_file(path);
    crate::database::private_fs::ensure_private_file(path)
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    let bytes = serde_json::to_vec(endpoint).map_err(std::io::Error::other)?;
    std::fs::write(path, bytes)
}

pub fn read_endpoint(path: &Path) -> Option<Endpoint> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Handles one authenticated request.
pub type Handler = Arc<dyn Fn(Request) -> Result<Value, String> + Send + Sync>;

/// A running server; dropping it does not stop it, call [`Server::stop`].
pub struct Server {
    pub addr: SocketAddr,
    pub endpoint_file: PathBuf,
    token: String,
    stopped: Arc<AtomicBool>,
}

impl Server {
    /// Stop accepting and remove the endpoint file (if still ours).
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        // Wake the accept loop.
        let _ = TcpStream::connect_timeout(&self.addr, CONNECT_TIMEOUT);
        if read_endpoint(&self.endpoint_file).is_some_and(|e| e.token == self.token) {
            let _ = std::fs::remove_file(&self.endpoint_file);
        }
    }
}

fn handle_connection(stream: TcpStream, token: &str, handler: &Handler) {
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    let mut writer = match stream.try_clone() {
        Ok(w) => w,
        Err(_) => return,
    };
    let mut line = String::new();
    let mut reader = BufReader::new(stream.take(MAX_REQUEST_BYTES));
    if reader.read_line(&mut line).is_err() || !line.ends_with('\n') {
        let _ = respond(&mut writer, Err("request too large or incomplete".into()));
        return;
    }
    let response = match serde_json::from_str::<WireRequest>(&line) {
        Ok(req) if constant_time_eq(req.token.as_bytes(), token.as_bytes()) => handler(req.request),
        Ok(_) => Err("unauthorized".to_string()),
        Err(e) => Err(format!("invalid request: {e}")),
    };
    let _ = respond(&mut writer, response);
}

fn respond(writer: &mut TcpStream, result: Result<Value, String>) -> std::io::Result<()> {
    let wire = match result {
        Ok(data) => WireResponse {
            ok: true,
            data: Some(data),
            error: None,
        },
        Err(error) => WireResponse {
            ok: false,
            data: None,
            error: Some(error),
        },
    };
    let mut bytes = serde_json::to_vec(&wire).map_err(std::io::Error::other)?;
    bytes.push(b'\n');
    writer.write_all(&bytes)?;
    writer.flush()
}

/// Start the server and publish the endpoint file at `endpoint_file`.
pub fn serve_at(endpoint_file: PathBuf, handler: Handler) -> std::io::Result<Server> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let addr = listener.local_addr()?;
    let token = random_token();
    write_endpoint(
        &endpoint_file,
        &Endpoint {
            port: addr.port(),
            token: token.clone(),
            pid: std::process::id(),
        },
    )?;
    let stopped = Arc::new(AtomicBool::new(false));
    let loop_token = token.clone();
    let loop_stopped = stopped.clone();
    std::thread::Builder::new()
        .name("cc-switch-cli-ipc".into())
        .spawn(move || {
            for stream in listener.incoming() {
                if loop_stopped.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                // Loopback only (defence in depth; we bind 127.0.0.1).
                if !stream.peer_addr().is_ok_and(|a| a.ip().is_loopback()) {
                    continue;
                }
                let token = loop_token.clone();
                let handler = handler.clone();
                let _ = std::thread::Builder::new()
                    .name("cc-switch-cli-request".into())
                    .spawn(move || handle_connection(stream, &token, &handler));
            }
        })?;
    Ok(Server {
        addr,
        endpoint_file,
        token,
        stopped,
    })
}

pub fn serve(handler: Handler) -> std::io::Result<Server> {
    serve_at(endpoint_path(), handler)
}

/// Outcome of trying the running app.
#[derive(Debug)]
pub enum ClientError {
    /// No app is listening (no endpoint file, or nothing answers).
    NotRunning,
    /// The app answered with an error.
    Remote(String),
    /// Talking to the app failed half-way.
    Io(String),
}

/// Send one request to the running app described by `endpoint_file`.
pub fn send_to(endpoint_file: &Path, request: &Request) -> Result<Value, ClientError> {
    let endpoint = read_endpoint(endpoint_file).ok_or(ClientError::NotRunning)?;
    let addr = SocketAddr::from(([127, 0, 0, 1], endpoint.port));
    let mut stream =
        TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).map_err(|_| ClientError::NotRunning)?;
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let mut line = serde_json::to_vec(&WireRequest {
        token: endpoint.token,
        request: request.clone(),
    })
    .map_err(|e| ClientError::Io(e.to_string()))?;
    line.push(b'\n');
    stream
        .write_all(&line)
        .map_err(|e| ClientError::Io(e.to_string()))?;
    let mut response = String::new();
    BufReader::new(stream.take(16 * 1024 * 1024))
        .read_line(&mut response)
        .map_err(|e| ClientError::Io(e.to_string()))?;
    if response.is_empty() {
        // A stale endpoint file whose port now belongs to something else.
        return Err(ClientError::NotRunning);
    }
    let wire: WireResponse =
        serde_json::from_str(&response).map_err(|_| ClientError::NotRunning)?;
    if wire.ok {
        Ok(wire.data.unwrap_or(Value::Null))
    } else {
        Err(ClientError::Remote(wire.error.unwrap_or_default()))
    }
}

pub fn send(request: &Request) -> Result<Value, ClientError> {
    send_to(&endpoint_path(), request)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn echo() -> Handler {
        Arc::new(|req| Ok(serde_json::to_value(req).unwrap()))
    }

    #[test]
    fn authenticated_round_trip_and_private_endpoint_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("cli-endpoint.json");
        let server = serve_at(file.clone(), echo()).unwrap();
        #[cfg(unix)]
        assert_eq!(crate::database::private_fs::mode_of(&file), 0o600);
        let value = send_to(&file, &Request::Status).unwrap();
        assert_eq!(value, json!({ "cmd": "status" }));
        server.stop();
        assert!(!file.exists());
        assert!(matches!(
            send_to(&file, &Request::Ping),
            Err(ClientError::NotRunning)
        ));
    }

    #[test]
    fn wrong_token_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("cli-endpoint.json");
        let server = serve_at(file.clone(), echo()).unwrap();
        let mut endpoint = read_endpoint(&file).unwrap();
        endpoint.token = "0".repeat(64);
        let forged = dir.path().join("forged.json");
        std::fs::write(&forged, serde_json::to_vec(&endpoint).unwrap()).unwrap();
        match send_to(&forged, &Request::Ping) {
            Err(ClientError::Remote(e)) => assert_eq!(e, "unauthorized"),
            other => panic!("expected unauthorized, got {other:?}"),
        }
        server.stop();
    }

    #[test]
    fn oversized_request_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("cli-endpoint.json");
        let server = serve_at(file.clone(), echo()).unwrap();
        let mut stream = TcpStream::connect(server.addr).unwrap();
        let big = vec![b'a'; (MAX_REQUEST_BYTES + 10) as usize];
        let _ = stream.write_all(&big);
        let _ = stream.write_all(b"\n");
        let mut response = String::new();
        BufReader::new(stream).read_line(&mut response).unwrap();
        assert!(response.contains("too large"), "{response}");
        server.stop();
    }

    #[test]
    fn stale_endpoint_reads_as_not_running() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("cli-endpoint.json");
        // A port nobody listens on.
        let port = {
            let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            l.local_addr().unwrap().port()
        };
        write_endpoint(
            &file,
            &Endpoint {
                port,
                token: "t".into(),
                pid: 1,
            },
        )
        .unwrap();
        assert!(matches!(
            send_to(&file, &Request::Ping),
            Err(ClientError::NotRunning)
        ));
    }
}
