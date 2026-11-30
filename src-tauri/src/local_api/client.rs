//! Client side of the local API (used by `cc-switch-cli`).

use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, ReadHalf, WriteHalf};

use super::server::{codes, Response};
use super::transport::{self, Stream};
use super::Discovery;

const CONNECT_TIMEOUT: Duration = Duration::from_millis(1500);
const CALL_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug)]
pub enum ClientError {
    /// Nothing is listening (the app is not running).
    Unavailable(String),
    /// The token was rejected.
    Unauthorized(String),
    /// The method failed; `app_code` is the `AppError` code when known.
    Rpc {
        code: i64,
        message: String,
        app_code: Option<String>,
    },
    Io(String),
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable(m) => write!(f, "CC Switch is not reachable: {m}"),
            Self::Unauthorized(m) => write!(f, "local API rejected the token: {m}"),
            Self::Rpc {
                message,
                app_code: Some(code),
                ..
            } => write!(f, "{message} [{code}]"),
            Self::Rpc { message, .. } => write!(f, "{message}"),
            Self::Io(m) => write!(f, "local API connection failed: {m}"),
        }
    }
}

pub struct Client {
    reader: BufReader<ReadHalf<Stream>>,
    writer: WriteHalf<Stream>,
    next_id: u64,
}

impl Client {
    /// Connect to `endpoint` and authenticate with `token`.
    pub async fn connect_to(endpoint: &str, token: &str) -> Result<Self, ClientError> {
        let stream = tokio::time::timeout(CONNECT_TIMEOUT, transport::connect(endpoint))
            .await
            .map_err(|_| ClientError::Unavailable("connect timed out".into()))?
            .map_err(|e| ClientError::Unavailable(e.to_string()))?;
        let (r, writer) = tokio::io::split(stream);
        let mut client = Self {
            reader: BufReader::new(r),
            writer,
            next_id: 1,
        };
        match client.call("auth", json!({ "token": token })).await {
            Ok(_) => Ok(client),
            Err(ClientError::Rpc { code, message, .. }) if code == codes::UNAUTHORIZED => {
                Err(ClientError::Unauthorized(message))
            }
            Err(e) => Err(e),
        }
    }

    pub async fn connect(discovery: &Discovery) -> Result<Self, ClientError> {
        Self::connect_to(&discovery.endpoint, &discovery.token).await
    }

    pub async fn call(&mut self, method: &str, params: Value) -> Result<Value, ClientError> {
        let id = self.next_id;
        self.next_id += 1;
        let mut line = serde_json::to_vec(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }))
        .map_err(|e| ClientError::Io(e.to_string()))?;
        line.push(b'\n');
        self.writer
            .write_all(&line)
            .await
            .map_err(|e| ClientError::Io(e.to_string()))?;
        self.writer
            .flush()
            .await
            .map_err(|e| ClientError::Io(e.to_string()))?;

        let mut buf = String::new();
        let n = tokio::time::timeout(CALL_TIMEOUT, self.reader.read_line(&mut buf))
            .await
            .map_err(|_| ClientError::Io("timed out waiting for a response".into()))?
            .map_err(|e| ClientError::Io(e.to_string()))?;
        if n == 0 {
            return Err(ClientError::Io("connection closed".into()));
        }
        let resp: Response =
            serde_json::from_str(buf.trim()).map_err(|e| ClientError::Io(e.to_string()))?;
        if let Some(err) = resp.error {
            return Err(ClientError::Rpc {
                code: err.code,
                message: err.message,
                app_code: err
                    .data
                    .as_ref()
                    .and_then(|d| d.get("code"))
                    .and_then(Value::as_str)
                    .map(str::to_string),
            });
        }
        Ok(resp.result.unwrap_or(Value::Null))
    }
}
