//! Client side of the local API (used by `cc-switch-cli`). Event
//! notifications (EX-05) that arrive between responses are queued for
//! [`Client::next_event`].

use std::collections::VecDeque;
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
    /// Notifications that arrived while waiting for a response (EX-05).
    events: VecDeque<Value>,
    /// Bytes of a line not completed when a wait timed out.
    partial: Vec<u8>,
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
            events: VecDeque::new(),
            partial: Vec::new(),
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

        let resp: Response = loop {
            let line = self
                .read_message(CALL_TIMEOUT)
                .await?
                .ok_or_else(|| ClientError::Io("timed out waiting for a response".into()))?;
            if is_notification(&line) {
                self.events.push_back(line);
                continue;
            }
            break serde_json::from_value(line).map_err(|e| ClientError::Io(e.to_string()))?;
        };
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

    /// One message line, or `None` when nothing arrived within `wait`.
    async fn read_message(&mut self, wait: Duration) -> Result<Option<Value>, ClientError> {
        // `read_until` keeps what it read in `partial` when the timeout
        // cancels it, so a line split across the deadline is not lost.
        let read = tokio::time::timeout(wait, self.reader.read_until(b'\n', &mut self.partial));
        match read.await {
            Err(_) => return Ok(None),
            Ok(r) => r.map_err(|e| ClientError::Io(e.to_string()))?,
        };
        if !self.partial.ends_with(b"\n") {
            return Err(ClientError::Io("connection closed".into()));
        }
        let line = std::mem::take(&mut self.partial);
        serde_json::from_slice(line.trim_ascii())
            .map(Some)
            .map_err(|e| ClientError::Io(e.to_string()))
    }

    /// The next event notification's `params` (`{ event, data, ts }`) after
    /// `events.subscribe`, or `None` when none arrives within `wait`.
    pub async fn next_event(&mut self, wait: Duration) -> Result<Option<Value>, ClientError> {
        let deadline = tokio::time::Instant::now() + wait;
        loop {
            if let Some(ev) = self.events.pop_front() {
                return Ok(Some(ev.get("params").cloned().unwrap_or(Value::Null)));
            }
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            match self.read_message(left).await? {
                Some(msg) if is_notification(&msg) => self.events.push_back(msg),
                Some(_) => {} // a stray response: nothing is waiting for it
                None => return Ok(None),
            }
        }
    }
}

/// A server-initiated message (no id, has a method).
fn is_notification(msg: &Value) -> bool {
    msg.get("method").is_some() && msg.get("id").is_none_or(Value::is_null)
}
