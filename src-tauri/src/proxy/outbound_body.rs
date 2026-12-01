//! Streaming serialization of outbound request JSON (NX-01).
//!
//! A large request used to be serialized into one buffer before it was
//! written to the upstream socket, so the proxy briefly held the parsed
//! request, the per-attempt outbound copy and the serialized bytes. Here the
//! outbound [`Value`] is borrowed and written in fixed-size chunks instead:
//!
//! * [`JsonChunks`] walks the value with an explicit stack and appends at most
//!   about [`CHUNK_SIZE`] bytes per call, splitting long strings. Its output is
//!   byte-for-byte what `serde_json::to_vec` produces (optionally with object
//!   keys in sorted order, matching `json_canonical::canonicalize_value`).
//! * `Content-Length` comes from [`serialized_len`], a counting writer, so no
//!   buffer is needed to know the size up front.
//! * The raw hyper path writes the chunks straight into the connection; the
//!   reqwest / hyper-util paths get a [`ChannelBody`] fed through a bounded
//!   channel by [`pump`], driven next to the send future by [`drive`].
//!
//! Small bodies (at most [`STREAM_THRESHOLD`]) are still serialized into one
//! buffer: they cost nothing worth saving and a buffered body keeps the
//! transports' replay features (e.g. reqwest following a 307/308 redirect).

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

use bytes::Bytes;
use serde_json::Value;

/// Size of one serialized chunk.
pub(crate) const CHUNK_SIZE: usize = 256 * 1024;

/// Bodies up to this size are serialized into a single buffer.
pub(crate) const STREAM_THRESHOLD: usize = 256 * 1024;

/// Chunks queued between the serializer and the connection writer.
const CHANNEL_CAPACITY: usize = 1;

/// Headroom so a chunk that overshoots [`CHUNK_SIZE`] by one token (a number
/// or an escape sequence) does not reallocate.
const CHUNK_SLACK: usize = 64;

/// Number of bytes `serde_json::to_writer(value)` produces, counted without
/// allocating. Key order does not change the length.
pub(crate) fn serialized_len(value: &Value) -> usize {
    struct Counter(usize);
    impl std::io::Write for Counter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0 += buf.len();
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut counter = Counter(0);
    // Serializing a `Value` into an infallible writer cannot fail.
    let _ = serde_json::to_writer(&mut counter, value);
    counter.0
}

enum Frame<'a> {
    /// A value that has not been started yet.
    Value(&'a Value),
    /// Remaining (unescaped) bytes of a string, then `suffix`.
    Str(&'a [u8], &'static [u8]),
    Array(std::slice::Iter<'a, Value>, bool),
    Object(std::vec::IntoIter<(&'a str, &'a Value)>, bool),
}

/// Incremental JSON writer over a borrowed [`Value`].
pub(crate) struct JsonChunks<'a> {
    stack: Vec<Frame<'a>>,
    sort_keys: bool,
}

const HEX: &[u8; 16] = b"0123456789abcdef";

/// Append `bytes` escaped exactly like serde_json's compact formatter,
/// stopping once `out` reaches `limit` bytes. Returns the input consumed.
fn escape_into(bytes: &[u8], out: &mut Vec<u8>, limit: usize) -> usize {
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() && out.len() + (i - start) < limit {
        let b = bytes[i];
        let escape = match b {
            b'"' => b'"',
            b'\\' => b'\\',
            0x08 => b'b',
            0x0c => b'f',
            b'\n' => b'n',
            b'\r' => b'r',
            b'\t' => b't',
            0x00..=0x1f => b'u',
            _ => {
                i += 1;
                continue;
            }
        };
        out.extend_from_slice(&bytes[start..i]);
        if escape == b'u' {
            out.extend_from_slice(b"\\u00");
            out.push(HEX[(b >> 4) as usize]);
            out.push(HEX[(b & 0x0f) as usize]);
        } else {
            out.push(b'\\');
            out.push(escape);
        }
        i += 1;
        start = i;
    }
    out.extend_from_slice(&bytes[start..i]);
    i
}

impl<'a> JsonChunks<'a> {
    /// `sort_keys` writes every object's members in key order, as
    /// `json_canonical::canonicalize_value` would store them.
    pub(crate) fn new(value: &'a Value, sort_keys: bool) -> Self {
        Self {
            stack: vec![Frame::Value(value)],
            sort_keys,
        }
    }

    pub(crate) fn is_done(&self) -> bool {
        self.stack.is_empty()
    }

    /// Append serialized bytes to `out` until it holds at least `limit` bytes
    /// (overshooting by at most one small token) or the value is complete.
    pub(crate) fn fill(&mut self, out: &mut Vec<u8>, limit: usize) {
        while out.len() < limit {
            let Some(frame) = self.stack.last_mut() else {
                return;
            };
            match frame {
                Frame::Value(value) => {
                    let value = *value;
                    self.stack.pop();
                    self.begin(value, out);
                }
                Frame::Str(rest, suffix) => {
                    let consumed = escape_into(rest, out, limit);
                    *rest = &rest[consumed..];
                    if rest.is_empty() {
                        out.extend_from_slice(suffix);
                        self.stack.pop();
                    }
                }
                Frame::Array(items, first) => match items.next() {
                    Some(item) => {
                        if !std::mem::replace(first, false) {
                            out.push(b',');
                        }
                        self.stack.push(Frame::Value(item));
                    }
                    None => {
                        out.push(b']');
                        self.stack.pop();
                    }
                },
                Frame::Object(members, first) => match members.next() {
                    Some((key, value)) => {
                        if !std::mem::replace(first, false) {
                            out.push(b',');
                        }
                        out.push(b'"');
                        self.stack.push(Frame::Value(value));
                        self.stack.push(Frame::Str(key.as_bytes(), b"\":"));
                    }
                    None => {
                        out.push(b'}');
                        self.stack.pop();
                    }
                },
            }
        }
    }

    fn begin(&mut self, value: &'a Value, out: &mut Vec<u8>) {
        match value {
            Value::Null => out.extend_from_slice(b"null"),
            Value::Bool(true) => out.extend_from_slice(b"true"),
            Value::Bool(false) => out.extend_from_slice(b"false"),
            Value::Number(number) => {
                // Writing into a Vec cannot fail.
                let _ = serde_json::to_writer(&mut *out, number);
            }
            Value::String(s) => {
                out.push(b'"');
                self.stack.push(Frame::Str(s.as_bytes(), b"\""));
            }
            Value::Array(items) => {
                out.push(b'[');
                self.stack.push(Frame::Array(items.iter(), true));
            }
            Value::Object(map) => {
                out.push(b'{');
                let mut members: Vec<(&str, &Value)> =
                    map.iter().map(|(k, v)| (k.as_str(), v)).collect();
                if self.sort_keys {
                    members.sort_by(|a, b| a.0.cmp(b.0));
                }
                self.stack.push(Frame::Object(members.into_iter(), true));
            }
        }
    }

    /// Serialize the rest of the value into `out` at once.
    pub(crate) fn finish_into(&mut self, out: &mut Vec<u8>) {
        while !self.is_done() {
            self.fill(out, usize::MAX);
        }
    }
}

/// An outbound request body: nothing, or a borrowed JSON value serialized on
/// the fly.
#[derive(Clone, Copy)]
pub(crate) enum OutboundBody<'a> {
    Empty,
    Json {
        value: &'a Value,
        sort_keys: bool,
        len: usize,
    },
}

impl<'a> OutboundBody<'a> {
    pub(crate) fn json(value: &'a Value, sort_keys: bool) -> Self {
        Self::Json {
            value,
            sort_keys,
            len: serialized_len(value),
        }
    }

    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Empty => 0,
            Self::Json { len, .. } => *len,
        }
    }

    /// A fresh serializer over the body (each call starts from the beginning,
    /// e.g. when a stale pooled connection forces a resend).
    pub(crate) fn chunks(&self) -> Option<JsonChunks<'a>> {
        match self {
            Self::Empty => None,
            Self::Json {
                value, sort_keys, ..
            } => Some(JsonChunks::new(value, *sort_keys)),
        }
    }

    /// Whether the body is small enough to go out as one buffer.
    pub(crate) fn is_small(&self) -> bool {
        self.len() <= STREAM_THRESHOLD
    }

    /// The whole body in one exactly-sized buffer.
    pub(crate) fn to_vec(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.len());
        if let Some(mut chunks) = self.chunks() {
            chunks.finish_into(&mut out);
        }
        out
    }

    /// A streaming HTTP body plus the future that feeds it. The future must be
    /// polled alongside the request (see [`drive`]).
    pub(crate) fn channel(&self) -> (ChannelBody, impl Future<Output = ()> + 'a) {
        let (tx, rx) = tokio::sync::mpsc::channel(CHANNEL_CAPACITY);
        let body = ChannelBody {
            rx,
            remaining: self.len() as u64,
        };
        (body, pump(self.chunks(), tx))
    }
}

/// Serialize `chunks` into the channel, one [`CHUNK_SIZE`] buffer at a time.
/// Stops early when the receiving body is dropped.
pub(crate) async fn pump(chunks: Option<JsonChunks<'_>>, tx: tokio::sync::mpsc::Sender<Bytes>) {
    let Some(mut chunks) = chunks else {
        return;
    };
    while !chunks.is_done() {
        let mut buf = Vec::with_capacity(CHUNK_SIZE + CHUNK_SLACK);
        chunks.fill(&mut buf, CHUNK_SIZE);
        if buf.is_empty() || tx.send(Bytes::from(buf)).await.is_err() {
            return;
        }
    }
}

/// Run `send` while polling `pump`; returns as soon as `send` completes (an
/// upstream may answer before the body is fully written, in which case the
/// rest is not serialized).
pub(crate) async fn drive<F, P>(send: F, pump: P) -> F::Output
where
    F: Future,
    P: Future<Output = ()>,
{
    tokio::pin!(send);
    tokio::pin!(pump);
    let mut pumping = true;
    loop {
        tokio::select! {
            biased;
            out = &mut send => return out,
            _ = &mut pump, if pumping => pumping = false,
        }
    }
}

/// HTTP body fed by [`pump`] with an exact size hint, so hyper sends the same
/// `content-length` header it would for a buffered body.
pub struct ChannelBody {
    rx: tokio::sync::mpsc::Receiver<Bytes>,
    remaining: u64,
}

impl http_body::Body for ChannelBody {
    type Data = Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<http_body::Frame<Bytes>, std::io::Error>>> {
        if self.remaining == 0 {
            return Poll::Ready(None);
        }
        match self.rx.poll_recv(cx) {
            Poll::Ready(Some(chunk)) => {
                self.remaining = self.remaining.saturating_sub(chunk.len() as u64);
                Poll::Ready(Some(Ok(http_body::Frame::data(chunk))))
            }
            Poll::Ready(None) => Poll::Ready(Some(Err(std::io::Error::other(
                "request body serializer stopped early",
            )))),
            Poll::Pending => Poll::Pending,
        }
    }

    fn is_end_stream(&self) -> bool {
        self.remaining == 0
    }

    fn size_hint(&self) -> http_body::SizeHint {
        http_body::SizeHint::with_exact(self.remaining)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;
    use serde_json::json;

    fn chunked(value: &Value, sort_keys: bool, limit: usize) -> Vec<u8> {
        let mut chunks = JsonChunks::new(value, sort_keys);
        let mut out = Vec::new();
        let mut buf = Vec::new();
        while !chunks.is_done() {
            buf.clear();
            chunks.fill(&mut buf, limit);
            assert!(!buf.is_empty());
            assert!(
                buf.len() <= limit.saturating_add(32),
                "chunk of {} > {limit}",
                buf.len()
            );
            out.extend_from_slice(&buf);
        }
        out
    }

    fn samples() -> Vec<Value> {
        let control: String = (0u8..0x20).map(char::from).collect();
        vec![
            json!(null),
            json!(true),
            json!(0),
            json!(-12),
            json!(u64::MAX),
            json!(i64::MIN),
            json!(1.5),
            json!(-0.0),
            json!(1e300),
            json!(0.1),
            json!(""),
            json!("plain"),
            json!(control),
            json!("quote \" backslash \\ slash / del \u{7f} é 中文 🎉"),
            json!([]),
            json!({}),
            json!([[], {}, [[]], {"": ""}]),
            json!({"z": 1, "a": [1, 2, {"y": null, "b": "x"}], "m": {"k\"ey": "v\n"}}),
            json!({
                "model": "claude",
                "messages": [{"role": "user", "content": "x".repeat(5000)}],
                "tools": [{"name": "t", "input_schema": {"properties": {"_p": {}}}}]
            }),
        ]
    }

    #[test]
    fn chunks_match_serde_json_for_any_chunk_size() {
        for value in samples() {
            let expected = serde_json::to_vec(&value).unwrap();
            for limit in [1, 2, 3, 7, 64, 1024, usize::MAX] {
                assert_eq!(
                    chunked(&value, false, limit),
                    expected,
                    "{value} at limit {limit}"
                );
            }
            assert_eq!(serialized_len(&value), expected.len());
        }
    }

    #[test]
    fn sorted_keys_match_canonicalized_value() {
        for value in samples() {
            let canonical = crate::proxy::json_canonical::canonicalize_value(value.clone());
            let expected = serde_json::to_vec(&canonical).unwrap();
            for limit in [1, 5, usize::MAX] {
                assert_eq!(chunked(&value, true, limit), expected, "{value}");
            }
        }
    }

    #[test]
    fn long_strings_are_split_into_fixed_size_chunks() {
        let value = json!({"content": "a\"b".repeat(400_000)});
        let mut chunks = JsonChunks::new(&value, false);
        let mut sizes = Vec::new();
        let mut buf = Vec::new();
        while !chunks.is_done() {
            buf.clear();
            chunks.fill(&mut buf, CHUNK_SIZE);
            sizes.push(buf.len());
        }
        assert!(sizes.len() > 4);
        assert!(sizes.iter().all(|&n| n <= CHUNK_SIZE + CHUNK_SLACK));
        assert_eq!(sizes.iter().sum::<usize>(), serialized_len(&value));
    }

    #[tokio::test]
    async fn channel_body_streams_the_serialized_bytes() {
        let value = json!({"content": "é".repeat(600_000), "n": [1, 2.5]});
        let outbound = OutboundBody::json(&value, false);
        assert!(!outbound.is_small());
        let (body, feed) = outbound.channel();
        assert_eq!(
            http_body::Body::size_hint(&body).exact(),
            Some(outbound.len() as u64)
        );
        let collect = async { body.collect().await.unwrap().to_bytes() };
        let (bytes, ()) = tokio::join!(collect, feed);
        assert_eq!(bytes.as_ref(), serde_json::to_vec(&value).unwrap());
        assert_eq!(outbound.to_vec(), serde_json::to_vec(&value).unwrap());
    }

    #[tokio::test]
    async fn dropped_receiver_stops_the_pump() {
        let value = json!("x".repeat(4 * CHUNK_SIZE));
        let outbound = OutboundBody::json(&value, false);
        let (body, feed) = outbound.channel();
        drop(body);
        // Returns instead of blocking on the full channel.
        feed.await;
    }

    #[tokio::test]
    async fn short_stream_is_an_error() {
        let (tx, rx) = tokio::sync::mpsc::channel(1);
        let body = ChannelBody { rx, remaining: 10 };
        tx.send(Bytes::from_static(b"12345")).await.unwrap();
        drop(tx);
        assert!(body.collect().await.is_err());
        assert_eq!(OutboundBody::Empty.to_vec(), Vec::<u8>::new());
        assert_eq!(OutboundBody::Empty.len(), 0);
    }
}
