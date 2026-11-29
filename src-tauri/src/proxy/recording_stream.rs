//! A transparent stream wrapper that remembers recently read bytes so the
//! original header casing of *each* request on a keep-alive connection can be
//! recovered after hyper has parsed (and lower-cased) the headers (PRX-05).

use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

/// Upper bound on remembered bytes per connection.
const MAX_RECORDED_BYTES: usize = 1024 * 1024;

/// Shared view of the bytes recently read from a connection.
#[derive(Clone, Default)]
pub struct ReadRecorder(Arc<Mutex<Vec<u8>>>);

impl ReadRecorder {
    fn record(&self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let mut buf = self.0.lock().unwrap_or_else(|e| e.into_inner());
        buf.extend_from_slice(bytes);
        if buf.len() > MAX_RECORDED_BYTES {
            let excess = buf.len() - MAX_RECORDED_BYTES;
            buf.drain(..excess);
        }
    }

    /// Return the raw bytes of the most recent request head whose request line
    /// is `"{method} {target} HTTP/1."`, then forget everything recorded so
    /// far (the next request's head will be appended after this point).
    pub fn take_request_head(&self, method: &str, target: &str) -> Option<Vec<u8>> {
        let mut buf = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let needle = format!("{method} {target} HTTP/1.");
        let needle = needle.as_bytes();
        let start = buf.windows(needle.len()).rposition(|w| w == needle)?;
        let rest = &buf[start..];
        let end = rest
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .map(|p| p + 4)
            .unwrap_or(rest.len());
        let head = rest[..end].to_vec();
        buf.clear();
        Some(head)
    }
}

/// Stream wrapper that records everything read through it.
pub struct RecordingStream<S> {
    inner: S,
    recorder: ReadRecorder,
}

impl<S> RecordingStream<S> {
    pub fn new(inner: S) -> (Self, ReadRecorder) {
        let recorder = ReadRecorder::default();
        (
            Self {
                inner,
                recorder: recorder.clone(),
            },
            recorder,
        )
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for RecordingStream<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let result = Pin::new(&mut self.inner).poll_read(cx, buf);
        if let Poll::Ready(Ok(())) = &result {
            let new_bytes = &buf.filled()[before..];
            self.recorder.record(new_bytes);
        }
        result
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for RecordingStream<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, data)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[std::io::IoSlice<'_>],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write_vectored(cx, bufs)
    }

    fn is_write_vectored(&self) -> bool {
        self.inner.is_write_vectored()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_most_recent_matching_head_per_request() {
        let rec = ReadRecorder::default();
        rec.record(b"POST /v1/messages HTTP/1.1\r\nX-Api-Key: a\r\nContent-Length: 2\r\n\r\n{}");
        let first = rec.take_request_head("POST", "/v1/messages").unwrap();
        assert!(first.ends_with(b"\r\n\r\n"));
        assert!(String::from_utf8_lossy(&first).contains("X-Api-Key"));

        // Second request on the same connection with different casing.
        rec.record(b"POST /v1/messages HTTP/1.1\r\nx-API-key: b\r\nAnthropic-Beta: z\r\n\r\n");
        let second = rec.take_request_head("POST", "/v1/messages").unwrap();
        let text = String::from_utf8_lossy(&second);
        assert!(text.contains("x-API-key"));
        assert!(text.contains("Anthropic-Beta"));
        assert!(!text.contains("X-Api-Key"));
    }

    #[test]
    fn missing_head_returns_none() {
        let rec = ReadRecorder::default();
        rec.record(b"garbage");
        assert!(rec.take_request_head("POST", "/v1/messages").is_none());
    }

    #[test]
    fn recording_is_bounded() {
        let rec = ReadRecorder::default();
        rec.record(&vec![b'x'; MAX_RECORDED_BYTES * 2]);
        assert_eq!(rec.0.lock().unwrap().len(), MAX_RECORDED_BYTES);
    }
}
