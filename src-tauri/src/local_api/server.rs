//! Connection handling: one JSON-RPC request per line, `auth` first.

use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};

use super::methods::{dispatch, ApiContext};
use super::transport::Listener;

/// Longest accepted request line.
pub const MAX_LINE: usize = 256 * 1024;
/// A client must authenticate this quickly.
const AUTH_TIMEOUT: Duration = Duration::from_secs(5);
/// Idle connections are closed after this long.
const IDLE_TIMEOUT: Duration = Duration::from_secs(300);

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
async fn read_line<R: AsyncBufReadExt + Unpin>(reader: &mut R) -> std::io::Result<Option<Vec<u8>>> {
    let mut buf = Vec::new();
    loop {
        let available = reader.fill_buf().await?;
        if available.is_empty() {
            return Ok((!buf.is_empty()).then_some(buf));
        }
        if let Some(pos) = available.iter().position(|b| *b == b'\n') {
            buf.extend_from_slice(&available[..pos]);
            reader.consume(pos + 1);
            return Ok(Some(buf));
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

async fn write_response<W: AsyncWrite + Unpin>(w: &mut W, resp: &Response) -> std::io::Result<()> {
    let mut line = serde_json::to_vec(resp).unwrap_or_default();
    line.push(b'\n');
    w.write_all(&line).await?;
    w.flush().await
}

/// Serve one connection. Requests are answered in order.
pub async fn handle<S>(stream: S, ctx: Arc<ApiContext>, token: Arc<String>)
where
    S: AsyncRead + AsyncWrite + Unpin + Send,
{
    let (r, mut w) = tokio::io::split(stream);
    let mut reader = BufReader::new(r);
    let mut authed = false;
    loop {
        let limit = if authed { IDLE_TIMEOUT } else { AUTH_TIMEOUT };
        let line = match tokio::time::timeout(limit, read_line(&mut reader)).await {
            Ok(Ok(Some(line))) => line,
            _ => return,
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
        let resp = match dispatch(&ctx, &req.method, req.params).await {
            Ok(result) => Response::ok(id, result),
            Err(super::methods::MethodError::NotFound) => Response::err(
                id,
                codes::METHOD_NOT_FOUND,
                format!("unknown method: {}", req.method),
                None,
            ),
            Err(super::methods::MethodError::App(e)) => Response::err(
                id,
                codes::APP_ERROR,
                e.to_string(),
                Some(serde_json::json!({ "code": e.code() })),
            ),
        };
        if write_response(&mut w, &resp).await.is_err() {
            return;
        }
    }
}
