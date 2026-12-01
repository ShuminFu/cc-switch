//! Connection handling: one JSON-RPC request per line, `auth` first.
//! After `events.subscribe` the connection also carries notifications,
//! written between responses (never inside one).

use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::broadcast;

use super::events::{self, ApiEvent};
use super::methods::{dispatch, ApiContext};
use super::spec;
use super::transport::Listener;
use crate::error::AppError;

/// Longest accepted request line.
pub const MAX_LINE: usize = 256 * 1024;
/// A client must authenticate this quickly.
const AUTH_TIMEOUT: Duration = Duration::from_secs(5);
/// Idle connections are closed after this long.
const IDLE_TIMEOUT: Duration = Duration::from_secs(300);
/// Subscribers wait for events, so they are not closed for being quiet.
const SUBSCRIBER_IDLE_TIMEOUT: Duration = Duration::from_secs(30 * 24 * 3600);

/// JSON-RPC error codes used by the API.
pub mod codes {
    pub const PARSE_ERROR: i64 = -32700;
    pub const METHOD_NOT_FOUND: i64 = -32601;
    pub const UNAUTHORIZED: i64 = -32001;
    /// The service returned an `AppError`; `data.code` carries its code.
    pub const APP_ERROR: i64 = -32000;
}

#[derive(Debug, Deserialize)]
pub struct Request {
    #[serde(default)]
    pub id: Value,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Response {
    pub jsonrpc: String,
    pub id: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

impl Response {
    fn ok(id: Value, result: Value) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id,
            result: Some(result),
            error: None,
        }
    }
    fn err(id: Value, code: i64, message: impl Into<String>, data: Option<Value>) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id,
            result: None,
            error: Some(RpcError {
                code,
                message: message.into(),
                data,
            }),
        }
    }
}

/// Length-independent comparison so the token cannot be guessed byte by byte.
pub fn token_matches(expected: &str, given: &str) -> bool {
    let (a, b) = (expected.as_bytes(), given.as_bytes());
    let mut diff = u8::from(a.len() != b.len());
    for (i, x) in a.iter().enumerate() {
        diff |= x ^ b.get(i).copied().unwrap_or(0);
    }
    diff == 0 && !a.is_empty()
}

/// Accept connections forever.
pub async fn serve(mut listener: Listener, ctx: ApiContext, token: Arc<String>) {
    let ctx = Arc::new(ctx);
    loop {
        match listener.accept().await {
            Ok(stream) => {
                let ctx = ctx.clone();
                let token = token.clone();
                tokio::spawn(async move { handle(stream, ctx, token).await });
            }
            Err(e) => {
                log::warn!("[local-api] accept failed: {e}");
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }
    }
}

/// Read one line of at most [`MAX_LINE`] bytes; `None` at EOF.
///
/// Cancel-safe: bytes of an unfinished line stay in `buf` (owned by the
/// caller) when the future is dropped, e.g. because an event arrived first.
async fn read_line<R: AsyncBufReadExt + Unpin>(
    reader: &mut R,
    buf: &mut Vec<u8>,
) -> std::io::Result<Option<Vec<u8>>> {
    loop {
        let available = reader.fill_buf().await?;
        if available.is_empty() {
            return Ok((!buf.is_empty()).then(|| std::mem::take(buf)));
        }
        if let Some(pos) = available.iter().position(|b| *b == b'\n') {
            buf.extend_from_slice(&available[..pos]);
            reader.consume(pos + 1);
            return Ok(Some(std::mem::take(buf)));
        }
        let n = available.len();
        buf.extend_from_slice(available);
        reader.consume(n);
        if buf.len() > MAX_LINE {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "request too large",
            ));
        }
    }
}

async fn write_line<W: AsyncWrite + Unpin, T: Serialize>(
    w: &mut W,
    msg: &T,
) -> std::io::Result<()> {
    let mut line = serde_json::to_vec(msg).unwrap_or_default();
    line.push(b'\n');
    w.write_all(&line).await?;
    w.flush().await
}

async fn write_response<W: AsyncWrite + Unpin>(w: &mut W, resp: &Response) -> std::io::Result<()> {
    write_line(w, resp).await
}

/// An `events.subscribe` on this connection: the receiver and the names
/// it wants (`None` = all).
struct Subscription {
    rx: broadcast::Receiver<ApiEvent>,
    filter: Option<Vec<String>>,
}

impl Subscription {
    fn wants(&self, name: &str) -> bool {
        name == "events.lagged"
            || self
                .filter
                .as_ref()
                .is_none_or(|f| f.iter().any(|n| n == name))
    }
}

/// The JSON-RPC notification for `event`.
fn notification(event: &ApiEvent) -> Value {
    serde_json::json!({
        "jsonrpc": "2.0",
        "method": "event",
        "params": { "event": event.name, "data": event.data, "ts": event.ts },
    })
}

/// Validate `events.subscribe` params: `None` = every event.
fn subscribe_filter(params: &Value) -> Result<Option<Vec<String>>, AppError> {
    let Some(list) = params.get("events").filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let names = list
        .as_array()
        .ok_or_else(|| AppError::InvalidInput("events must be a list of event names".into()))?;
    let mut out = Vec::new();
    for n in names {
        let name = n.as_str().unwrap_or_default();
        if spec::event(name).is_none() {
            return Err(AppError::InvalidInput(format!("unknown event: {name}")));
        }
        out.push(name.to_string());
    }
    Ok((!out.is_empty()).then_some(out))
}

/// Next event for `sub`, or pending forever without a subscription.
async fn next_event(sub: &mut Option<Subscription>) -> ApiEvent {
    let Some(s) = sub.as_mut() else {
        return std::future::pending().await;
    };
    loop {
        match s.rx.recv().await {
            Ok(ev) if s.wants(&ev.name) => return ev,
            Ok(_) => continue,
            Err(broadcast::error::RecvError::Lagged(missed)) => {
                return ApiEvent {
                    name: "events.lagged".into(),
                    data: serde_json::json!({ "missed": missed }),
                    ts: chrono::Utc::now().timestamp_millis(),
                }
            }
            // The bus lives for the whole process; treat a close as idle.
            Err(broadcast::error::RecvError::Closed) => return std::future::pending().await,
        }
    }
}

fn app_error(id: Value, e: &AppError) -> Response {
    Response::err(
        id,
        codes::APP_ERROR,
        e.to_string(),
        Some(serde_json::json!({ "code": e.code() })),
    )
}

/// Serve one connection. Requests are answered in order.
pub async fn handle<S>(stream: S, ctx: Arc<ApiContext>, token: Arc<String>)
where
    S: AsyncRead + AsyncWrite + Unpin + Send,
{
    let (r, mut w) = tokio::io::split(stream);
    let mut reader = BufReader::new(r);
    let mut authed = false;
    let mut pending = Vec::new();
    let mut sub: Option<Subscription> = None;
    loop {
        // Subscribers stay connected while idle; others time out.
        let limit = match (authed, sub.is_some()) {
            (false, _) => AUTH_TIMEOUT,
            (true, false) => IDLE_TIMEOUT,
            (true, true) => SUBSCRIBER_IDLE_TIMEOUT,
        };
        let line = tokio::select! {
            read = tokio::time::timeout(limit, read_line(&mut reader, &mut pending)) => match read {
                Ok(Ok(Some(line))) => line,
                _ => return,
            },
            event = next_event(&mut sub) => {
                if write_line(&mut w, &notification(&event)).await.is_err() {
                    return;
                }
                continue;
            }
        };
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let req: Request = match serde_json::from_slice(&line) {
            Ok(r) => r,
            Err(e) => {
                let resp = Response::err(Value::Null, codes::PARSE_ERROR, e.to_string(), None);
                let _ = write_response(&mut w, &resp).await;
                if !authed {
                    return;
                }
                continue;
            }
        };
        let id = req.id.clone();
        if req.method == "auth" {
            let given = req
                .params
                .get("token")
                .and_then(Value::as_str)
                .unwrap_or("");
            if token_matches(&token, given) {
                authed = true;
                let info = serde_json::json!({
                    "ok": true,
                    "protocol": super::PROTOCOL_VERSION,
                    "appVersion": env!("CARGO_PKG_VERSION"),
                });
                if write_response(&mut w, &Response::ok(id, info))
                    .await
                    .is_err()
                {
                    return;
                }
                continue;
            }
            let _ = write_response(
                &mut w,
                &Response::err(id, codes::UNAUTHORIZED, "invalid token", None),
            )
            .await;
            return;
        }
        if !authed {
            let _ = write_response(
                &mut w,
                &Response::err(id, codes::UNAUTHORIZED, "authenticate first", None),
            )
            .await;
            return;
        }
        let resp = match req.method.as_str() {
            // EX-05: per-connection subscriptions.
            "events.subscribe" => match subscribe_filter(&req.params) {
                Ok(filter) => {
                    let names: Vec<&str> = spec::EVENTS
                        .iter()
                        .map(|e| e.name)
                        .filter(|n| filter.as_ref().is_none_or(|f| f.iter().any(|x| x == n)))
                        .collect();
                    let result = serde_json::json!({ "subscribed": names });
                    match sub.as_mut() {
                        Some(s) => s.filter = filter,
                        None => {
                            sub = Some(Subscription {
                                rx: events::subscribe(),
                                filter,
                            })
                        }
                    }
                    Response::ok(id, result)
                }
                Err(e) => app_error(id, &e),
            },
            "events.unsubscribe" => {
                sub = None;
                Response::ok(id, serde_json::json!({ "subscribed": [] }))
            }
            _ => match dispatch(&ctx, &req.method, req.params).await {
                Ok(result) => Response::ok(id, result),
                Err(super::methods::MethodError::NotFound) => Response::err(
                    id,
                    codes::METHOD_NOT_FOUND,
                    format!("unknown method: {}", req.method),
                    None,
                ),
                Err(super::methods::MethodError::App(e)) => app_error(id, &e),
            },
        };
        if write_response(&mut w, &resp).await.is_err() {
            return;
        }
    }
}
