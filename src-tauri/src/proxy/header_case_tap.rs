//! Per-request capture of the client's original header casing (CCS-108).
//!
//! hyper lowercases header names. The proxy needs the client's exact casing
//! for upstreams that fingerprint it, and previously peeked only the first
//! 8 KB of each TCP connection — so every later request on a keep-alive
//! connection reused the first request's casing. [`HeaderCaseTap`] wraps the
//! client stream, follows HTTP/1.1 framing (heads, `Content-Length` and
//! chunked bodies) over the bytes hyper reads, and queues one
//! [`OriginalHeaderCases`] per request in arrival order. The service pops
//! one entry per request; hyper always reads a request's head before
//! dispatching it, so the entry is available by then.

use super::hyper_client::OriginalHeaderCases;
use std::collections::VecDeque;
use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

/// Heads larger than this are not parsed (casing falls back to defaults).
const MAX_HEAD_BYTES: usize = 64 * 1024;

pub type CaseQueue = Arc<Mutex<VecDeque<OriginalHeaderCases>>>;

#[derive(Debug)]
enum State {
    Head(Vec<u8>),
    Body(u64),
    ChunkSize(Vec<u8>),
    ChunkData(u64),
    ChunkDataEnd(u8),
    Trailers(Vec<u8>),
    /// Framing we can't follow (upgrade, oversized head, parse error).
    Passthrough,
}

/// Incremental HTTP/1.1 request framing tracker.
pub struct FramingTracker {
    state: State,
    queue: CaseQueue,
}

impl FramingTracker {
    pub fn new(queue: CaseQueue) -> Self {
        Self {
            state: State::Head(Vec::new()),
            queue,
        }
    }

    fn push(&self, cases: OriginalHeaderCases) {
        if let Ok(mut q) = self.queue.lock() {
            q.push_back(cases);
        }
    }

    pub fn feed(&mut self, mut data: &[u8]) {
        while !data.is_empty() {
            match &mut self.state {
                State::Passthrough => return,
                State::Head(buf) => {
                    // Skip blank lines between requests (RFC 9112 §2.2).
                    if buf.is_empty() {
                        let skip = data
                            .iter()
                            .take_while(|b| **b == b'\r' || **b == b'\n')
                            .count();
                        data = &data[skip..];
                        if data.is_empty() {
                            return;
                        }
                    }
                    let before = buf.len();
                    buf.extend_from_slice(data);
                    let Some(end) = find(buf, b"\r\n\r\n") else {
                        if buf.len() > MAX_HEAD_BYTES {
                            self.push(OriginalHeaderCases::default());
                            self.state = State::Passthrough;
                        }
                        return;
                    };
                    let head_len = end + 4;
                    let consumed = head_len - before;
                    let head = std::mem::take(buf);
                    data = &data[consumed..];
                    self.on_head(&head[..head_len]);
                }
                State::Body(remaining) => {
                    let n = (*remaining).min(data.len() as u64) as usize;
                    *remaining -= n as u64;
                    data = &data[n..];
                    if *remaining == 0 {
                        self.state = State::Head(Vec::new());
                    }
                }
                State::ChunkSize(line) => match data.iter().position(|b| *b == b'\n') {
                    Some(pos) => {
                        line.extend_from_slice(&data[..pos]);
                        data = &data[pos + 1..];
                        let text = String::from_utf8_lossy(line).to_string();
                        let size_str = text.trim().split(';').next().unwrap_or("").trim();
                        match u64::from_str_radix(size_str, 16) {
                            Ok(0) => self.state = State::Trailers(Vec::new()),
                            Ok(size) => self.state = State::ChunkData(size),
                            Err(_) => self.state = State::Passthrough,
                        }
                    }
                    None => {
                        line.extend_from_slice(data);
                        if line.len() > 1024 {
                            self.state = State::Passthrough;
                        }
                        return;
                    }
                },
                State::ChunkData(remaining) => {
                    let n = (*remaining).min(data.len() as u64) as usize;
                    *remaining -= n as u64;
                    data = &data[n..];
                    if *remaining == 0 {
                        self.state = State::ChunkDataEnd(2);
                    }
                }
                State::ChunkDataEnd(left) => {
                    let n = (*left as usize).min(data.len());
                    *left -= n as u8;
                    data = &data[n..];
                    if *left == 0 {
                        self.state = State::ChunkSize(Vec::new());
                    }
                }
                State::Trailers(buf) => {
                    buf.extend_from_slice(data);
                    // Empty trailer section is a single CRLF.
                    if buf.starts_with(b"\r\n") {
                        let rest = buf[2..].to_vec();
                        self.state = State::Head(Vec::new());
                        self.feed(&rest);
                        return;
                    }
                    if let Some(end) = find(buf, b"\r\n\r\n") {
                        let rest = buf[end + 4..].to_vec();
                        self.state = State::Head(Vec::new());
                        self.feed(&rest);
                    }
                    return;
                }
            }
        }
    }

    fn on_head(&mut self, head: &[u8]) {
        let mut headers = [httparse::EMPTY_HEADER; 128];
        let mut req = httparse::Request::new(&mut headers);
        let parsed = req.parse(head);
        let cases = OriginalHeaderCases::from_raw_bytes(head);
        self.push(cases);
        if !matches!(parsed, Ok(httparse::Status::Complete(_))) {
            self.state = State::Passthrough;
            return;
        }
        let mut content_length: Option<u64> = None;
        let mut chunked = false;
        let mut upgrade = req.method == Some("CONNECT");
        for h in req.headers.iter() {
            let value = String::from_utf8_lossy(h.value).to_ascii_lowercase();
            if h.name.eq_ignore_ascii_case("content-length") {
                content_length = value.trim().parse().ok();
            } else if h.name.eq_ignore_ascii_case("transfer-encoding") {
                chunked = value.split(',').any(|v| v.trim() == "chunked");
            } else if h.name.eq_ignore_ascii_case("upgrade") {
                upgrade = true;
            }
        }
        self.state = if upgrade {
            State::Passthrough
        } else if chunked {
            State::ChunkSize(Vec::new())
        } else {
            match content_length {
                Some(n) if n > 0 => State::Body(n),
                _ => State::Head(Vec::new()),
            }
        };
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// AsyncRead/AsyncWrite wrapper feeding every read byte to a [`FramingTracker`].
pub struct HeaderCaseTap<S> {
    inner: S,
    tracker: FramingTracker,
}

impl<S> HeaderCaseTap<S> {
    pub fn new(inner: S, queue: CaseQueue) -> Self {
        Self {
            inner,
            tracker: FramingTracker::new(queue),
        }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for HeaderCaseTap<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        let polled = Pin::new(&mut self.inner).poll_read(cx, buf);
        if let Poll::Ready(Ok(())) = &polled {
            let new = buf.filled()[before..].to_vec();
            self.tracker.feed(&new);
        }
        polled
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for HeaderCaseTap<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, data)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write_vectored(cx, bufs)
    }
    fn is_write_vectored(&self) -> bool {
        self.inner.is_write_vectored()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(cases: &OriginalHeaderCases) -> Vec<String> {
        cases
            .cases
            .iter()
            .map(|(_, raw)| String::from_utf8_lossy(raw).to_string())
            .collect()
    }

    fn run(chunks: &[&[u8]]) -> Vec<Vec<String>> {
        let queue: CaseQueue = Default::default();
        let mut tracker = FramingTracker::new(queue.clone());
        for c in chunks {
            tracker.feed(c);
        }
        let q = queue.lock().unwrap();
        q.iter().map(names).collect()
    }

    #[test]
    fn each_keep_alive_request_gets_its_own_casing() {
        let stream = b"POST /v1/messages HTTP/1.1\r\nHost: x\r\nX-Api-Key: a\r\nContent-Length: 4\r\n\r\nbody\
POST /v1/messages HTTP/1.1\r\nhost: x\r\nx-API-key: b\r\ncontent-length: 2\r\n\r\nhi";
        let got = run(&[stream]);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0], vec!["Host", "X-Api-Key", "Content-Length"]);
        assert_eq!(got[1], vec!["host", "x-API-key", "content-length"]);
    }

    #[test]
    fn chunked_bodies_and_byte_by_byte_delivery() {
        let stream: &[u8] = b"POST /a HTTP/1.1\r\nTransfer-Encoding: chunked\r\nAA: 1\r\n\r\n4\r\nwiki\r\n5;ext=1\r\npedia\r\n0\r\n\r\n\
GET /b HTTP/1.1\r\nBb: 2\r\n\r\n";
        let bytes: Vec<&[u8]> = stream.chunks(1).collect();
        let got = run(&bytes);
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!(got[0], vec!["Transfer-Encoding", "AA"]);
        assert_eq!(got[1], vec!["Bb"]);
    }

    #[test]
    fn body_bytes_that_look_like_headers_are_not_misparsed() {
        let body = b"\r\n\r\nFake-Header: x\r\n\r\n";
        let mut stream = format!(
            "POST / HTTP/1.1\r\nCase-One: 1\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
        .into_bytes();
        stream.extend_from_slice(body);
        stream.extend_from_slice(b"GET / HTTP/1.1\r\nCase-Two: 2\r\n\r\n");
        let got = run(&[&stream]);
        assert_eq!(
            got,
            vec![vec!["Case-One", "Content-Length"], vec!["Case-Two"]]
        );
    }
}
