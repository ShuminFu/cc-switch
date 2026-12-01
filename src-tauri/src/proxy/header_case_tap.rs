//! FIX-32: per-request capture of the client's original header-name casing.
//!
//! hyper lowercases header names when it parses a request, and its own case
//! map is private. The server used to `peek` the first bytes of each TCP
//! connection, so every later request on a keep-alive connection was sent
//! upstream with the *first* request's casing. [`TapIo`] instead observes all
//! bytes hyper reads, follows HTTP/1.1 request framing (heads, fixed-length
//! and chunked bodies) and queues one [`OriginalHeaderCases`] per request
//! head, in order; the service pops one per request it handles.

use super::hyper_client::OriginalHeaderCases;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// Largest request head we keep for case capture (hyper's own limit is lower).
const MAX_HEAD_BYTES: usize = 1024 * 1024;

#[derive(Debug)]
enum Framing {
    /// Waiting for (or inside) a request head.
    Head,
    /// Skipping a fixed-length body.
    Body(u64),
    /// Reading a chunk-size line.
    ChunkSize,
    /// Skipping chunk data plus its trailing CRLF.
    ChunkData(u64),
    /// Reading trailer lines after the last chunk, until an empty line.
    Trailers,
    /// Framing could not be followed; stop capturing for this connection.
    Lost,
}

/// Follows request framing on one connection and records each head's casing.
#[derive(Debug)]
pub(crate) struct HeadTracker {
    framing: Framing,
    buf: Vec<u8>,
    queue: VecDeque<OriginalHeaderCases>,
}

impl Default for HeadTracker {
    fn default() -> Self {
        Self {
            framing: Framing::Head,
            buf: Vec::new(),
            queue: VecDeque::new(),
        }
    }
}

impl HeadTracker {
    /// The casing of the oldest request head not yet handed out.
    pub(crate) fn next_request(&mut self) -> OriginalHeaderCases {
        self.queue.pop_front().unwrap_or_default()
    }

    fn lose(&mut self) {
        self.framing = Framing::Lost;
        self.buf = Vec::new();
        self.queue.clear();
    }

    /// Feed bytes read from the connection.
    pub(crate) fn feed(&mut self, mut data: &[u8]) {
        while !data.is_empty() {
            match self.framing {
                Framing::Lost => return,
                Framing::Body(remaining) => {
                    let take = remaining.min(data.len() as u64);
                    data = &data[take as usize..];
                    self.framing = if remaining == take {
                        Framing::Head
                    } else {
                        Framing::Body(remaining - take)
                    };
                }
                Framing::ChunkData(remaining) => {
                    let take = remaining.min(data.len() as u64);
                    data = &data[take as usize..];
                    self.framing = if remaining == take {
                        Framing::ChunkSize
                    } else {
                        Framing::ChunkData(remaining - take)
                    };
                }
                Framing::Head => {
                    // Skip blank lines between requests (RFC 9112 §2.2).
                    if self.buf.is_empty() {
                        let skip = data
                            .iter()
                            .take_while(|b| **b == b'\r' || **b == b'\n')
                            .count();
                        data = &data[skip..];
                        if data.is_empty() {
                            return;
                        }
                    }
                    let consumed = self.extend_until(data, b"\r\n\r\n");
                    data = &data[consumed..];
                    if !self.buf.ends_with(b"\r\n\r\n") {
                        if self.buf.len() > MAX_HEAD_BYTES {
                            self.lose();
                        }
                        return;
                    }
                    self.finish_head();
                }
                Framing::ChunkSize => {
                    let consumed = self.extend_until(data, b"\r\n");
                    data = &data[consumed..];
                    if !self.buf.ends_with(b"\r\n") {
                        if self.buf.len() > 4096 {
                            self.lose();
                        }
                        return;
                    }
                    match httparse::parse_chunk_size(&self.buf) {
                        Ok(httparse::Status::Complete((_, 0))) => self.framing = Framing::Trailers,
                        Ok(httparse::Status::Complete((_, size))) => {
                            self.framing = Framing::ChunkData(size.saturating_add(2))
                        }
                        _ => {
                            self.lose();
                            return;
                        }
                    }
                    self.buf.clear();
                }
                Framing::Trailers => {
                    let consumed = self.extend_until(data, b"\r\n");
                    data = &data[consumed..];
                    if !self.buf.ends_with(b"\r\n") {
                        if self.buf.len() > MAX_HEAD_BYTES {
                            self.lose();
                        }
                        return;
                    }
                    let end_of_trailers = self.buf.as_slice() == b"\r\n";
                    self.buf.clear();
                    if end_of_trailers {
                        self.framing = Framing::Head;
                    }
                }
            }
        }
    }

    /// Append `data` to `buf` up to and including the first `delimiter`
    /// (which may straddle earlier input); returns the bytes consumed.
    fn extend_until(&mut self, data: &[u8], delimiter: &[u8]) -> usize {
        let start = self.buf.len().saturating_sub(delimiter.len() - 1);
        self.buf.extend_from_slice(data);
        match self.buf[start..]
            .windows(delimiter.len())
            .position(|w| w == delimiter)
        {
            Some(pos) => {
                let end = start + pos + delimiter.len();
                let consumed = data.len() - (self.buf.len() - end);
                self.buf.truncate(end);
                consumed
            }
            None => data.len(),
        }
    }

    fn finish_head(&mut self) {
        let head = std::mem::take(&mut self.buf);
        let mut headers = [httparse::EMPTY_HEADER; 128];
        let mut request = httparse::Request::new(&mut headers);
        match request.parse(&head) {
            Ok(httparse::Status::Complete(_)) => {}
            _ => return self.lose(),
        }
        let mut chunked = false;
        let mut length: Option<u64> = None;
        let mut cases = Vec::with_capacity(request.headers.len());
        for header in request.headers.iter() {
            let lower = header.name.to_ascii_lowercase();
            match lower.as_str() {
                "transfer-encoding" => {
                    chunked |= String::from_utf8_lossy(header.value)
                        .to_ascii_lowercase()
                        .contains("chunked")
                }
                "content-length" => {
                    length = std::str::from_utf8(header.value)
                        .ok()
                        .and_then(|v| v.trim().parse().ok())
                }
                _ => {}
            }
            cases.push((lower, header.name.as_bytes().to_vec()));
        }
        self.queue.push_back(OriginalHeaderCases { cases });
        self.framing = if chunked {
            Framing::ChunkSize
        } else {
            match length {
                Some(0) | None => Framing::Head,
                Some(len) => Framing::Body(len),
            }
        };
    }
}

/// IO wrapper feeding every byte hyper reads into a [`HeadTracker`].
pub(crate) struct TapIo<S> {
    inner: S,
    tracker: Arc<Mutex<HeadTracker>>,
}

impl<S> TapIo<S> {
    pub(crate) fn new(inner: S, tracker: Arc<Mutex<HeadTracker>>) -> Self {
        Self { inner, tracker }
    }
}

pub(crate) fn lock_tracker(tracker: &Mutex<HeadTracker>) -> std::sync::MutexGuard<'_, HeadTracker> {
    tracker.lock().unwrap_or_else(|p| p.into_inner())
}

impl<S: tokio::io::AsyncRead + Unpin> tokio::io::AsyncRead for TapIo<S> {
    fn poll_read(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        let this = self.get_mut();
        let before = buf.filled().len();
        let poll = std::pin::Pin::new(&mut this.inner).poll_read(cx, buf);
        if let std::task::Poll::Ready(Ok(())) = &poll {
            let new = &buf.filled()[before..];
            if !new.is_empty() {
                lock_tracker(&this.tracker).feed(new);
            }
        }
        poll
    }
}

impl<S: tokio::io::AsyncWrite + Unpin> tokio::io::AsyncWrite for TapIo<S> {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        std::pin::Pin::new(&mut self.get_mut().inner).poll_write(cx, buf)
    }

    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }

    fn poll_shutdown(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(cases: &OriginalHeaderCases) -> Vec<String> {
        cases
            .cases
            .iter()
            .map(|(_, raw)| String::from_utf8_lossy(raw).into_owned())
            .collect()
    }

    fn feed_in_chunks(tracker: &mut HeadTracker, wire: &[u8], chunk: usize) {
        for part in wire.chunks(chunk) {
            tracker.feed(part);
        }
    }

    #[test]
    fn each_request_on_a_connection_keeps_its_own_casing() {
        let wire = b"POST /v1/messages HTTP/1.1\r\nHost: a\r\nX-Api-Key: k\r\nContent-Length: 5\r\n\r\nhello\
POST /v1/messages HTTP/1.1\r\nhost: a\r\nx-api-key: k\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n0\r\nX-Trailer: t\r\n\r\n\
\r\nGET /health HTTP/1.1\r\nHOST: a\r\n\r\n";
        for chunk in [1, 2, 7, wire.len()] {
            let mut tracker = HeadTracker::default();
            feed_in_chunks(&mut tracker, wire, chunk);
            assert_eq!(
                names(&tracker.next_request()),
                ["Host", "X-Api-Key", "Content-Length"],
                "chunk {chunk}"
            );
            assert_eq!(
                names(&tracker.next_request()),
                ["host", "x-api-key", "Transfer-Encoding"],
                "chunk {chunk}"
            );
            assert_eq!(names(&tracker.next_request()), ["HOST"], "chunk {chunk}");
            assert!(tracker.next_request().cases.is_empty());
        }
    }

    #[test]
    fn body_bytes_that_look_like_a_request_are_not_heads() {
        let body = b"GET /fake HTTP/1.1\r\nFake: 1\r\n\r\n";
        let mut wire = format!(
            "POST /x HTTP/1.1\r\nHost: a\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
        .into_bytes();
        wire.extend_from_slice(body);
        wire.extend_from_slice(b"GET /y HTTP/1.1\r\nReal: 1\r\n\r\n");
        let mut tracker = HeadTracker::default();
        tracker.feed(&wire);
        assert_eq!(names(&tracker.next_request()), ["Host", "Content-Length"]);
        assert_eq!(names(&tracker.next_request()), ["Real"]);
    }

    #[test]
    fn malformed_framing_stops_capturing_instead_of_misattributing() {
        let mut tracker = HeadTracker::default();
        tracker.feed(b"POST /x HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n");
        tracker.feed(b"GET /y HTTP/1.1\r\nLater: 1\r\n\r\n");
        assert!(tracker.next_request().cases.is_empty());
        assert!(tracker.next_request().cases.is_empty());
    }
}
