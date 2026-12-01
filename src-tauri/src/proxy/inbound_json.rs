//! Reading a JSON request body without holding it twice (NX-01).
//!
//! `collect().to_bytes()` + `serde_json::from_slice` keeps the raw body and
//! the parsed [`Value`] alive at the same time (and `to_bytes` itself copies
//! the received frames into one buffer), so a 50 MB request peaked at 2x
//! before the proxy did anything with it.
//!
//! Large bodies are therefore parsed from the received frames in two passes:
//!
//! 1. A scan finds long string *values* (the bulk of any large request:
//!    message text, tool results, base64 images) that are plain to decode
//!    (valid escapes, no raw control characters).
//! 2. The frames are consumed in order and dropped as soon as they are read:
//!    everything outside those strings is copied into a small "skeleton"
//!    document in which each long string is replaced by a unique placeholder,
//!    and each long string is decoded into its own `String`, grown in steps.
//!
//! serde_json then parses the skeleton (so structure, numbers, short strings
//! and every syntax error are handled by serde_json itself) and the
//! placeholders are swapped for the decoded strings. The result is identical
//! to `serde_json::from_slice` on the whole body.
//!
//! CA-15: a body made of many short strings (10,000 messages of a few KB)
//! has no long string to cut out, so the skeleton would be the whole body.
//! Pass 1 therefore also finds the arrays that are values of top-level
//! members (`messages`, `input`, `contents`, …) and the extent of each of
//! their elements; pass 2 parses those elements one at a time from a small
//! buffer (and drops the frames behind them), and the skeleton only holds a
//! placeholder for the whole array. Only one element is ever buffered twice.

use bytes::Bytes;
use http_body_util::BodyExt;
use serde_json::Value;

use super::ProxyError;

/// Bodies below this size are parsed with `serde_json::from_slice` directly.
const LARGE_BODY: usize = 1024 * 1024;

/// String values at least this long (raw, in bytes) are decoded outside the
/// skeleton.
const LONG_STRING: usize = 64 * 1024;

/// Growth step of a decoded long string.
const GROW_STEP: usize = 4 * 1024 * 1024;

const PLACEHOLDER_PREFIX: &str = "\u{0}ccs-nx01-";

fn read_error(e: impl std::fmt::Display) -> ProxyError {
    ProxyError::Internal(format!("Failed to read request body: {e}"))
}

fn parse_error(e: impl std::fmt::Display) -> ProxyError {
    ProxyError::InvalidRequest(format!("Failed to parse request body: {e}"))
}

/// Read a request body and parse it as JSON. An empty body yields `None`.
pub(crate) async fn read_json_body<B>(body: B) -> Result<Option<Value>, ProxyError>
where
    B: http_body::Body<Data = Bytes> + Unpin,
    B::Error: std::fmt::Display,
{
    let mut body = body;
    let mut frames: Vec<Bytes> = Vec::new();
    let mut total = 0usize;
    while let Some(frame) = body.frame().await {
        if let Ok(data) = frame.map_err(read_error)?.into_data() {
            if !data.is_empty() {
                total += data.len();
                frames.push(data);
            }
        }
    }
    if total == 0 {
        return Ok(None);
    }
    parse_frames(frames, total).map(Some)
}

/// Like [`read_json_body`], but an empty body is the same parse error
/// `serde_json::from_slice` reports for it.
pub(crate) async fn read_required_json_body<B>(body: B) -> Result<Value, ProxyError>
where
    B: http_body::Body<Data = Bytes> + Unpin,
    B::Error: std::fmt::Display,
{
    match read_json_body(body).await? {
        Some(value) => Ok(value),
        None => serde_json::from_slice(b"").map_err(parse_error),
    }
}

/// Parse a JSON document received as `frames` (`total` bytes in all).
pub(crate) fn parse_frames(frames: Vec<Bytes>, total: usize) -> Result<Value, ProxyError> {
    if total < LARGE_BODY {
        return match frames.as_slice() {
            [single] => serde_json::from_slice(single).map_err(parse_error),
            _ => serde_json::from_slice(&frames.concat()).map_err(parse_error),
        };
    }
    let layout = scan(&frames);
    if layout.spans.is_empty() && layout.arrays.is_empty() {
        return serde_json::from_slice(&frames.concat()).map_err(parse_error);
    }
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let split = split_frames(frames, total, &layout, &nonce)?;
    assemble(split, &nonce)
}

/// QA-03: the large-body path for any input, with `long_string` as the
/// threshold for long strings and split arrays (instead of 64 KB), so the
/// fuzzer reaches the scanner, the unescaper and the array splitting with
/// small documents. Not used by the proxy.
#[cfg(any(test, feature = "fuzzing"))]
pub(crate) fn parse_frames_split(
    frames: Vec<Bytes>,
    long_string: usize,
) -> Result<Value, ProxyError> {
    let total = frames.iter().map(Bytes::len).sum();
    let layout = scan_with(&frames, long_string.max(1));
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let split = split_frames(frames, total, &layout, &nonce)?;
    assemble(split, &nonce)
}

/// Parse the skeleton and put the long strings and split arrays back.
fn assemble(split: Split, nonce: &str) -> Result<Value, ProxyError> {
    let Split {
        skeleton,
        mut strings,
        mut arrays,
    } = split;
    let mut value: Value = serde_json::from_slice(&skeleton).map_err(parse_error)?;
    drop(skeleton);
    restore_placeholders(
        &mut value,
        &format!("{PLACEHOLDER_PREFIX}{nonce}-"),
        &mut strings,
        &mut arrays,
    );
    Ok(value)
}

/// A long string value: raw content in `start..end` (between the quotes).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Span {
    start: usize,
    end: usize,
    escaped: bool,
}

/// An array that is the value of a top-level member (CA-15): `[` at
/// `start`, `]` at `end - 1`, and each element's raw bytes.
#[derive(Debug, Clone, PartialEq)]
struct ArraySpan {
    start: usize,
    end: usize,
    elements: Vec<(usize, usize)>,
}

/// What pass 1 found.
#[derive(Debug, Default)]
struct Layout {
    spans: Vec<Span>,
    arrays: Vec<ArraySpan>,
}

fn is_high_surrogate(unit: u32) -> bool {
    (0xD800..=0xDBFF).contains(&unit)
}

fn is_low_surrogate(unit: u32) -> bool {
    (0xDC00..=0xDFFF).contains(&unit)
}

/// Structure tracking for pass 1 (CA-15): finds the arrays that are values
/// of top-level object members and the extent of each of their elements.
/// Anything irregular (mismatched brackets, empty elements) drops the array
/// concerned, or all of them, so serde_json reports the error itself.
#[derive(Default)]
struct Structure {
    /// Minimum raw length of a split array (QA-03: lowered by the fuzzer).
    long_string: usize,
    /// Open brackets outside strings.
    stack: Vec<u8>,
    /// The document is an object (first byte `{`).
    object_root: bool,
    seen_root: bool,
    broken: bool,
    current: Option<ArrayScan>,
    arrays: Vec<ArraySpan>,
}

struct ArrayScan {
    start: usize,
    elements: Vec<(usize, usize)>,
    element_start: Option<usize>,
    /// End of the last non-whitespace byte seen in the current element.
    last_end: usize,
    /// A `,` was seen and no element has started since.
    after_comma: bool,
    valid: bool,
}

impl Structure {
    /// A byte outside any string (whitespace already skipped by the caller
    /// only where noted).
    fn outside(&mut self, b: u8, pos: usize) {
        if self.broken || matches!(b, b' ' | b'\t' | b'\n' | b'\r') {
            return;
        }
        if !self.seen_root {
            self.seen_root = true;
            self.object_root = b == b'{';
        }
        let depth = self.stack.len();
        if let Some(scan) = self.current.as_mut() {
            if depth == 2 {
                match b {
                    b',' => {
                        match scan.element_start.take() {
                            Some(start) => scan.elements.push((start, scan.last_end)),
                            None => scan.valid = false,
                        }
                        scan.after_comma = true;
                        return;
                    }
                    b']' => {
                        match scan.element_start.take() {
                            Some(start) => scan.elements.push((start, scan.last_end)),
                            None if scan.after_comma => scan.valid = false,
                            None => {}
                        }
                        self.stack.pop();
                        let scan = self.current.take().expect("array scan");
                        if scan.valid && pos + 1 - scan.start >= self.long_string {
                            self.arrays.push(ArraySpan {
                                start: scan.start,
                                end: pos + 1,
                                elements: scan.elements,
                            });
                        }
                        return;
                    }
                    _ => {
                        if scan.element_start.is_none() {
                            scan.element_start = Some(pos);
                            scan.after_comma = false;
                        }
                    }
                }
            }
            scan.last_end = pos + 1;
        } else if depth == 1 && self.object_root && b == b'[' {
            self.current = Some(ArrayScan {
                start: pos,
                elements: Vec::new(),
                element_start: None,
                last_end: pos + 1,
                after_comma: false,
                valid: true,
            });
        }
        match b {
            b'{' | b'[' => self.stack.push(b),
            b'}' | b']' => {
                let open = if b == b'}' { b'{' } else { b'[' };
                if self.stack.pop() != Some(open) {
                    self.broken = true;
                }
            }
            _ => {}
        }
    }

    /// The closing quote of a string (its bytes belong to the element).
    fn string_end(&mut self, pos: usize) {
        if let Some(scan) = self.current.as_mut() {
            scan.last_end = pos + 1;
        }
    }

    fn finish(self) -> Vec<ArraySpan> {
        if self.broken || !self.stack.is_empty() || !self.object_root {
            return Vec::new();
        }
        self.arrays
    }
}

/// Pass 1: locate long string values whose escapes are all well formed, and
/// the top-level member arrays (CA-15).
fn scan(frames: &[Bytes]) -> Layout {
    scan_with(frames, LONG_STRING)
}

/// [`scan`] with a custom long-string threshold (QA-03: the fuzz target
/// lowers it so small inputs reach every path).
fn scan_with(frames: &[Bytes], long_string: usize) -> Layout {
    enum State {
        Outside,
        /// After a candidate string: whitespace until we know it is not a key.
        AfterString(Span),
        InString,
        Escape,
        Hex(u8, u32),
    }

    let mut spans = Vec::new();
    let mut structure = Structure {
        long_string,
        ..Structure::default()
    };
    let mut state = State::Outside;
    let mut start = 0;
    let mut escaped = false;
    let mut plain = true;
    // A leading surrogate waiting for its trailing half.
    let mut pending_high = false;
    let mut pos = 0usize;

    for frame in frames {
        for &b in frame.iter() {
            loop {
                match state {
                    State::AfterString(span) => match b {
                        b' ' | b'\t' | b'\n' | b'\r' => break,
                        b':' => {
                            state = State::Outside;
                            continue;
                        }
                        _ => {
                            spans.push(span);
                            state = State::Outside;
                            continue;
                        }
                    },
                    State::Outside => {
                        structure.outside(b, pos);
                        if b == b'"' {
                            state = State::InString;
                            start = pos + 1;
                            escaped = false;
                            plain = true;
                            pending_high = false;
                        }
                    }
                    State::InString => match b {
                        b'"' => {
                            structure.string_end(pos);
                            if pending_high {
                                plain = false;
                            }
                            state = if plain && pos - start >= long_string {
                                State::AfterString(Span {
                                    start,
                                    end: pos,
                                    escaped,
                                })
                            } else {
                                State::Outside
                            };
                        }
                        b'\\' => {
                            escaped = true;
                            state = State::Escape;
                        }
                        _ => {
                            if b < 0x20 || pending_high {
                                plain = false;
                                pending_high = false;
                            }
                        }
                    },
                    State::Escape => {
                        if b == b'u' {
                            state = State::Hex(0, 0);
                        } else {
                            if !matches!(b, b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't')
                                || pending_high
                            {
                                plain = false;
                                pending_high = false;
                            }
                            state = State::InString;
                        }
                    }
                    State::Hex(n, unit) => {
                        let Some(digit) = (b as char).to_digit(16) else {
                            // Malformed: leave the string to serde_json, and
                            // re-read this byte as string content.
                            plain = false;
                            pending_high = false;
                            state = State::InString;
                            continue;
                        };
                        let unit = unit << 4 | digit;
                        if n < 3 {
                            state = State::Hex(n + 1, unit);
                        } else {
                            if pending_high {
                                pending_high = false;
                                if !is_low_surrogate(unit) {
                                    plain = false;
                                }
                            } else if is_high_surrogate(unit) {
                                pending_high = true;
                            } else if is_low_surrogate(unit) {
                                plain = false;
                            }
                            state = State::InString;
                        }
                    }
                }
                break;
            }
            pos += 1;
        }
    }
    if let State::AfterString(span) = state {
        spans.push(span);
    }
    let arrays = if matches!(state, State::Outside | State::AfterString(_)) {
        structure.finish()
    } else {
        Vec::new()
    };
    Layout { spans, arrays }
}

/// Decodes the escapes of a (pass-1 validated) string incrementally.
#[derive(Default)]
struct Unescaper {
    state: UnescapeState,
    high: Option<u32>,
}

#[derive(Default)]
enum UnescapeState {
    #[default]
    Normal,
    Escape,
    Hex(u8, u32),
}

impl Unescaper {
    fn push(&mut self, input: &[u8], out: &mut Vec<u8>) {
        let mut i = 0;
        while i < input.len() {
            match self.state {
                UnescapeState::Normal => {
                    let run = input[i..]
                        .iter()
                        .position(|&b| b == b'\\')
                        .unwrap_or(input.len() - i);
                    out.extend_from_slice(&input[i..i + run]);
                    i += run;
                    if i < input.len() {
                        self.state = UnescapeState::Escape;
                        i += 1;
                    }
                }
                UnescapeState::Escape => {
                    let b = input[i];
                    i += 1;
                    let byte = match b {
                        b'b' => 0x08,
                        b'f' => 0x0c,
                        b'n' => b'\n',
                        b'r' => b'\r',
                        b't' => b'\t',
                        b'u' => {
                            self.state = UnescapeState::Hex(0, 0);
                            continue;
                        }
                        other => other, // '"', '\\', '/'
                    };
                    out.push(byte);
                    self.state = UnescapeState::Normal;
                }
                UnescapeState::Hex(n, unit) => {
                    let digit = (input[i] as char).to_digit(16).unwrap_or(0);
                    i += 1;
                    let unit = unit << 4 | digit;
                    if n < 3 {
                        self.state = UnescapeState::Hex(n + 1, unit);
                        continue;
                    }
                    self.state = UnescapeState::Normal;
                    let code = match self.high.take() {
                        Some(high) => 0x10000 + ((high - 0xD800) << 10) + (unit - 0xDC00),
                        None if is_high_surrogate(unit) => {
                            self.high = Some(unit);
                            continue;
                        }
                        None => unit,
                    };
                    let ch = char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER);
                    let mut utf8 = [0u8; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut utf8).as_bytes());
                }
            }
        }
    }
}

/// Where copied bytes go in pass 2.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Target {
    Skeleton,
    Element,
}

/// One step of pass 2, in body order.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Segment {
    Copy {
        end: usize,
        target: Target,
    },
    Skip {
        end: usize,
    },
    /// Decode long string `index` (its raw bytes end at `end`); a placeholder
    /// goes into `target`.
    Str {
        index: usize,
        end: usize,
        target: Target,
    },
    /// Placeholder for split array `index` in the skeleton (no bytes).
    ArrayStart {
        index: usize,
    },
    /// The current element is complete: parse it into array `index`.
    ElementEnd {
        index: usize,
    },
}

/// Plan pass 2 from the layout (segments cover `0..total` in order).
fn plan_segments(layout: &Layout, total: usize) -> Vec<Segment> {
    let mut segments = Vec::new();
    let mut spans = layout.spans.iter().enumerate().peekable();
    // Copy `from..to` into `target`, cutting out the long strings inside it.
    let mut copy = |segments: &mut Vec<Segment>, from: usize, to: usize, target: Target| {
        let mut at = from;
        while let Some((index, span)) = spans.peek().copied() {
            if span.start >= to {
                break;
            }
            spans.next();
            if span.start < at {
                continue;
            }
            if span.start > at {
                segments.push(Segment::Copy {
                    end: span.start,
                    target,
                });
            }
            segments.push(Segment::Str {
                index,
                end: span.end,
                target,
            });
            at = span.end;
        }
        if to > at {
            segments.push(Segment::Copy { end: to, target });
        }
    };
    let mut pos = 0;
    for (index, array) in layout.arrays.iter().enumerate() {
        copy(&mut segments, pos, array.start, Target::Skeleton);
        segments.push(Segment::ArrayStart { index });
        for &(start, end) in &array.elements {
            segments.push(Segment::Skip { end: start });
            copy(&mut segments, start, end, Target::Element);
            segments.push(Segment::ElementEnd { index });
        }
        segments.push(Segment::Skip { end: array.end });
        pos = array.end;
    }
    copy(&mut segments, pos, total, Target::Skeleton);
    segments
}

/// Result of pass 2.
struct Split {
    skeleton: Vec<u8>,
    strings: Vec<Option<String>>,
    arrays: Vec<Option<Vec<Value>>>,
}

/// Received frames read front to back; each frame is dropped once consumed.
struct FrameCursor {
    frames: std::collections::VecDeque<Bytes>,
    pos: usize,
}

impl FrameCursor {
    /// Hand the bytes up to `end` to `f`, piece by piece.
    fn advance(&mut self, end: usize, mut f: impl FnMut(&[u8])) {
        while self.pos < end {
            let Some(front) = self.frames.front_mut() else {
                return;
            };
            let take = (end - self.pos).min(front.len());
            f(&front[..take]);
            self.pos += take;
            if take == front.len() {
                self.frames.pop_front();
            } else {
                *front = front.slice(take..);
            }
        }
    }
}

fn placeholder(out: &mut Vec<u8>, nonce: &str, tag: &str, index: usize) {
    out.extend_from_slice(b"\\u0000");
    out.extend_from_slice(&PLACEHOLDER_PREFIX.as_bytes()[1..]);
    out.extend_from_slice(nonce.as_bytes());
    out.extend_from_slice(format!("-{tag}{index}").as_bytes());
}

/// Pass 2: consume the frames into a skeleton document, decoded long strings
/// and the parsed elements of split arrays.
fn split_frames(
    frames: Vec<Bytes>,
    total: usize,
    layout: &Layout,
    nonce: &str,
) -> Result<Split, ProxyError> {
    let long_bytes: usize = layout.spans.iter().map(|s| s.end - s.start).sum();
    let array_bytes: usize = layout.arrays.iter().map(|a| a.end - a.start).sum();
    let placeholder_len = 8 + PLACEHOLDER_PREFIX.len() + nonce.len() + 12;
    let skeleton_len = total.saturating_sub(long_bytes + array_bytes)
        + (layout.spans.len() + layout.arrays.len()) * placeholder_len;
    let mut skeleton = Vec::with_capacity(skeleton_len.min(total));
    let mut element: Vec<u8> = Vec::new();
    let mut strings: Vec<Option<String>> = Vec::with_capacity(layout.spans.len());
    let mut arrays: Vec<Option<Vec<Value>>> = layout
        .arrays
        .iter()
        .map(|a| Some(Vec::with_capacity(a.elements.len())))
        .collect();
    let prefix = format!("{PLACEHOLDER_PREFIX}{nonce}-");
    let mut cursor = FrameCursor {
        frames: frames.into(),
        pos: 0,
    };

    for segment in plan_segments(layout, total) {
        match segment {
            Segment::Copy { end, target } => {
                let out = match target {
                    Target::Skeleton => &mut skeleton,
                    Target::Element => &mut element,
                };
                cursor.advance(end, |piece| out.extend_from_slice(piece));
            }
            Segment::Skip { end } => cursor.advance(end, |_| {}),
            Segment::Str { index, end, target } => {
                let span = layout.spans[index];
                let out = match target {
                    Target::Skeleton => &mut skeleton,
                    Target::Element => &mut element,
                };
                placeholder(out, nonce, "", index);
                let span_len = span.end - span.start + 4;
                let mut buf: Vec<u8> = Vec::new();
                let mut unescaper = Unescaper::default();
                cursor.advance(end, |piece| {
                    // Decoding never outgrows its input, except for an escape
                    // that started in the previous piece (at most 4 bytes).
                    let needed = buf.len() + piece.len() + 4;
                    if needed > buf.capacity() {
                        let want = needed
                            .max(buf.capacity() + GROW_STEP)
                            .min(span_len.max(needed));
                        buf.reserve_exact(want - buf.len());
                    }
                    if span.escaped {
                        unescaper.push(piece, &mut buf);
                    } else {
                        buf.extend_from_slice(piece);
                    }
                });
                if cursor.pos < end {
                    return Err(parse_error("EOF while parsing a string"));
                }
                let s = String::from_utf8(buf)
                    .map_err(|_| parse_error("invalid unicode code point in a string value"))?;
                strings.push(Some(s));
            }
            Segment::ArrayStart { index } => {
                skeleton.push(b'"');
                placeholder(&mut skeleton, nonce, "a", index);
                skeleton.push(b'"');
            }
            Segment::ElementEnd { index } => {
                let mut value: Value = serde_json::from_slice(&element).map_err(parse_error)?;
                restore_placeholders(&mut value, &prefix, &mut strings, &mut []);
                if let Some(items) = arrays[index].as_mut() {
                    items.push(value);
                }
                if element.capacity() > LONG_STRING {
                    element = Vec::new();
                } else {
                    element.clear();
                }
            }
        }
    }
    Ok(Split {
        skeleton,
        strings,
        arrays,
    })
}

/// Swap placeholders back for the decoded strings and split arrays.
fn restore_placeholders(
    value: &mut Value,
    prefix: &str,
    strings: &mut [Option<String>],
    arrays: &mut [Option<Vec<Value>>],
) {
    match value {
        Value::String(s) => {
            let Some(rest) = s.strip_prefix(prefix) else {
                return;
            };
            if let Some(index) = rest.strip_prefix('a').and_then(|i| i.parse::<usize>().ok()) {
                if let Some(items) = arrays.get_mut(index).and_then(Option::take) {
                    *value = Value::Array(items);
                }
            } else if let Ok(index) = rest.parse::<usize>() {
                if let Some(original) = strings.get_mut(index).and_then(Option::take) {
                    *s = original;
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                restore_placeholders(item, prefix, strings, arrays);
            }
        }
        Value::Object(map) => {
            for item in map.values_mut() {
                restore_placeholders(item, prefix, strings, arrays);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Split `raw` into frames of `size` bytes and parse them on the large path.
    fn parse_in_frames(raw: &[u8], size: usize) -> Result<Value, String> {
        let frames: Vec<Bytes> = raw.chunks(size).map(Bytes::copy_from_slice).collect();
        let layout = scan(&frames);
        let nonce = "0123456789abcdef";
        let split = split_frames(frames, raw.len(), &layout, nonce).map_err(|e| e.to_string())?;
        assemble(split, nonce).map_err(|e| e.to_string())
    }

    fn long(piece: &str) -> String {
        piece.repeat(LONG_STRING / piece.len() + 3)
    }

    #[test]
    fn matches_from_slice_for_valid_documents() {
        let docs = vec![
            json!({"model": "m", "messages": [{"role": "user", "content": long("x")}]}),
            json!({"a": long("line\n\"quoted\"\t\\ é 中文 🎉 \u{1}"), "b": [long("y"), 1, 2.5, null]}),
            json!([long("z"), {"k": long("w")}, long("\u{7f}/")]),
            json!({"empty": "", "short": "s", "n": -1, "big": long("q")}),
            json!(long("root")),
        ];
        for doc in docs {
            let raw = serde_json::to_vec(&doc).unwrap();
            for size in [1, 7, 4096, raw.len()] {
                if size == 1 && raw.len() > 400_000 {
                    continue;
                }
                assert_eq!(
                    parse_in_frames(&raw, size).unwrap(),
                    doc,
                    "frame size {size}"
                );
            }
            let frames = raw.chunks(8192).map(Bytes::copy_from_slice).collect();
            assert_eq!(parse_frames(frames, raw.len()).unwrap(), doc);
        }
    }

    #[test]
    fn hand_written_escapes_and_whitespace_match_from_slice() {
        let body = long("ab");
        let raw = format!(
            "{{ \"text\" : \"{body}\\u00e9\\ud83c\\udf89\\/\\b\\f\" ,\n \"{body}\"\n:\t\"{body}\" , \"list\": [ \"{body}\" ] }}"
        );
        let expected: Value = serde_json::from_str(&raw).unwrap();
        for size in [3, 1000, raw.len()] {
            assert_eq!(parse_in_frames(raw.as_bytes(), size).unwrap(), expected);
        }
        // Keys are never extracted.
        let layout = scan(&[Bytes::from(raw.clone())]);
        assert_eq!(layout.spans.len(), 3);
    }

    #[test]
    fn irregular_strings_are_left_to_serde_json() {
        let body = long("a");
        for bad in [
            format!("{{\"s\": \"{body}\\ud800\"}}"),
            format!("{{\"s\": \"{body}\\udc00x\"}}"),
            format!("{{\"s\": \"{body}\\ud800\\u0041\"}}"),
            format!("{{\"s\": \"{body}\\x\"}}"),
            format!("{{\"s\": \"{body}\\u12g4\"}}"),
            format!("{{\"s\": \"{body}\u{1}\"}}"),
            format!("{{\"s\": \"{body}\""),
            format!("{{\"s\": \"{body}\" \"t\"}}"),
        ] {
            assert!(
                serde_json::from_str::<Value>(&bad).is_err(),
                "fixture must be invalid: {}",
                &bad[bad.len() - 20..]
            );
            assert!(parse_in_frames(bad.as_bytes(), 4096).is_err());
        }
        // A lone surrogate inside a short string is still serde_json's error.
        let raw = format!("{{\"a\": \"{body}\", \"b\": \"\\ud800\"}}");
        let err = parse_in_frames(raw.as_bytes(), 4096).unwrap_err();
        assert!(err.contains("hex escape"), "{err}");
    }

    #[test]
    fn invalid_utf8_in_a_long_string_is_rejected() {
        let mut raw = b"{\"s\": \"".to_vec();
        raw.extend(std::iter::repeat_n(b'a', LONG_STRING));
        raw.extend_from_slice(&[0xff, b'"', b'}']);
        assert!(serde_json::from_slice::<Value>(&raw).is_err());
        assert!(parse_in_frames(&raw, 4096).is_err());
    }

    #[test]
    fn a_user_string_that_looks_like_a_placeholder_is_kept() {
        let body = long("x");
        let doc = json!({
            "a": body,
            "b": format!("{PLACEHOLDER_PREFIX}0123456789abcdef-0"),
            "c": format!("{PLACEHOLDER_PREFIX}other-0"),
        });
        // The nonce differs per request, so only the real placeholder matches.
        let raw = serde_json::to_vec(&doc).unwrap();
        let frames = raw.chunks(8192).map(Bytes::copy_from_slice).collect();
        assert_eq!(parse_frames(frames, raw.len()).unwrap(), doc);
    }

    /// Differential check against `serde_json::from_slice` on generated
    /// documents with long strings full of (valid and invalid) escapes.
    #[test]
    fn randomized_documents_agree_with_from_slice() {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let pieces = [
            "a",
            "é",
            "中",
            "🎉",
            "\\n",
            "\\\"",
            "\\\\",
            "\\/",
            "\\b",
            "\\f",
            "\\r",
            "\\t",
            "\\u0041",
            "\\u00e9",
            "\\u4e2d",
            "\\ud83c\\udf89",
            "\\uD83D\\uDE00",
            " ",
        ];
        let rare = ["\\ud800", "\\udc00", "\\x", "\\u12", "\u{1}", "\\uZZZZ"];
        for round in 0..60 {
            let mut doc = String::from("{");
            let members = 1 + next(4);
            for m in 0..members {
                if m > 0 {
                    doc.push_str(if next(2) == 0 { "," } else { " ,\n " });
                }
                doc.push_str(&format!("\"k{m}\""));
                doc.push_str(if next(2) == 0 { ":" } else { " : " });
                let mut s = String::from("\"");
                let target = if next(3) == 0 {
                    100
                } else {
                    LONG_STRING + next(5000)
                };
                while s.len() < target {
                    s.push_str(pieces[next(pieces.len())]);
                }
                if round % 5 == 0 && next(2) == 0 {
                    s.push_str(rare[next(rare.len())]);
                }
                s.push('"');
                if next(4) == 0 {
                    doc.push_str(&format!("[{s}, 1.5e3, {{\"n\": {s}}}]"));
                } else {
                    doc.push_str(&s);
                }
            }
            doc.push('}');
            let expected = serde_json::from_slice::<Value>(doc.as_bytes());
            let frame = 1 + next(20_000);
            let actual = parse_in_frames(doc.as_bytes(), frame);
            match expected {
                Ok(expected) => assert_eq!(actual.unwrap(), expected, "round {round}"),
                Err(_) => assert!(actual.is_err(), "round {round} must fail"),
            }
        }
    }

    /// A document whose bulk is a top-level array of many short messages.
    fn many_messages(count: usize, text_len: usize) -> Value {
        let messages: Vec<Value> = (0..count)
            .map(|i| {
                json!({
                    "role": if i % 2 == 0 { "user" } else { "assistant" },
                    "content": format!("{i}: {}", "é\"x\n".repeat(text_len / 4)),
                })
            })
            .collect();
        json!({"model": "m", "max_tokens": 16, "messages": messages, "stream": false})
    }

    #[test]
    fn top_level_arrays_are_parsed_element_by_element() {
        let doc = many_messages(400, 400);
        let raw = serde_json::to_vec(&doc).unwrap();
        let layout = scan(&[Bytes::from(raw.clone())]);
        assert!(layout.spans.is_empty());
        assert_eq!(layout.arrays.len(), 1);
        assert_eq!(layout.arrays[0].elements.len(), 400);
        for size in [7, 4096, raw.len()] {
            assert_eq!(
                parse_in_frames(&raw, size).unwrap(),
                doc,
                "frame size {size}"
            );
        }

        // Long strings inside elements, nested arrays, odd whitespace and
        // empty arrays; several split arrays in one document.
        let body = long("q");
        let raw = format!(
            "{{ \"a\" : [ {{\"t\": \"{body}\", \"n\": [1, [2, {{}}], []]}} ,\n \"{body}\" , 3.5e1 , null , [] ] ,\
             \"empty\": [], \"b\":[\"{body}\",{{\"k\":[\"{body}\"]}}], \"s\": \"{body}\" }}"
        );
        let expected: Value = serde_json::from_str(&raw).unwrap();
        let layout = scan(&[Bytes::from(raw.clone())]);
        assert_eq!(layout.arrays.len(), 2);
        for size in [3, 1000, raw.len()] {
            assert_eq!(parse_in_frames(raw.as_bytes(), size).unwrap(), expected);
        }
    }

    #[test]
    fn malformed_arrays_are_left_to_serde_json() {
        let pad = "x".repeat(LONG_STRING);
        for bad in [
            format!("{{\"a\": [\"{pad}\",, 1]}}"),
            format!("{{\"a\": [\"{pad}\", 1,]}}"),
            format!("{{\"a\": [, \"{pad}\"]}}"),
            format!("{{\"a\": [\"{pad}\" 1]}}"),
            format!("{{\"a\": [\"{pad}\", 1}}"),
            format!("{{\"a\": [\"{pad}\", {{\"k\": 1]]}}"),
            format!("{{\"a\": [\"{pad}\", tru]}}"),
            format!("{{\"a\": [\"{pad}\", 1]}} trailing"),
            format!("{{\"a\": [\"{pad}\", 1]"),
        ] {
            assert!(
                serde_json::from_str::<Value>(&bad).is_err(),
                "fixture must be invalid"
            );
            assert!(
                parse_in_frames(bad.as_bytes(), 4096).is_err(),
                "{}",
                &bad[bad.len() - 12..]
            );
        }
        // A root array is not split, but still parses.
        let doc = json!([pad, [1, 2], {"a": [pad]}]);
        let raw = serde_json::to_vec(&doc).unwrap();
        assert!(scan(&[Bytes::from(raw.clone())]).arrays.is_empty());
        assert_eq!(parse_in_frames(&raw, 4096).unwrap(), doc);
    }

    /// Differential check on generated documents with large top-level arrays.
    #[test]
    fn randomized_array_documents_agree_with_from_slice() {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let values = [
            "1",
            "-2.5e3",
            "true",
            "null",
            "\"s\"",
            "\"\\u00e9\\n\"",
            "{}",
            "[]",
            "{\"k\": [1, {\"x\": \"y\"}]}",
            "[[[]]]",
        ];
        for round in 0..40 {
            let mut doc = String::from("{\"head\": 1");
            for m in 0..1 + next(3) {
                doc.push_str(&format!(", \"arr{m}\" :["));
                let count = 50 + next(400);
                for i in 0..count {
                    if i > 0 {
                        doc.push_str(if next(2) == 0 { "," } else { " ,\n" });
                    }
                    if next(7) == 0 {
                        doc.push_str(&format!("\"{}\"", "z".repeat(LONG_STRING + next(100))));
                    } else {
                        doc.push_str(&format!(
                            "{{\"role\":\"user\",\"content\":\"{}\",\"v\":{}}}",
                            "w".repeat(next(300)),
                            values[next(values.len())]
                        ));
                    }
                }
                if round % 6 == 0 && next(2) == 0 {
                    doc.push_str(["", ",", " 1 2"][next(3)]);
                }
                doc.push(']');
            }
            doc.push('}');
            let expected = serde_json::from_slice::<Value>(doc.as_bytes());
            let actual = parse_in_frames(doc.as_bytes(), 1 + next(30_000));
            match expected {
                Ok(expected) => assert_eq!(actual.unwrap(), expected, "round {round}"),
                Err(_) => assert!(actual.is_err(), "round {round} must fail"),
            }
        }
    }

    /// CA-15 acceptance: a 50 MB body of 10,000 short messages peaks below
    /// 1.5x the body while it is received and parsed (was ~2x).
    #[test]
    fn many_short_messages_parse_below_one_and_a_half_times_the_body() {
        const BODY: usize = 50 * 1024 * 1024;
        let text = "x".repeat(BODY / 10_000 - 40);
        let messages: Vec<String> = (0..10_000)
            .map(|i| format!("{{\"role\":\"user\",\"content\":\"{i} {text}\"}}"))
            .collect();
        let raw = format!("{{\"model\":\"m\",\"messages\":[{}]}}", messages.join(","));
        drop(messages);
        let total = raw.len();
        crate::test_alloc::start();
        let frames: Vec<Bytes> = raw
            .as_bytes()
            .chunks(64 * 1024)
            .map(Bytes::copy_from_slice)
            .collect();
        let value = parse_frames(frames, total).unwrap();
        let peak = crate::test_alloc::stop();
        assert_eq!(value["messages"].as_array().unwrap().len(), 10_000);
        assert_eq!(
            value["messages"][9_999]["content"].as_str().unwrap().len(),
            text.len() + 5
        );
        eprintln!(
            "CA-15 parse peak: {:.1} MB for a {:.1} MB body",
            peak as f64 / 1048576.0,
            total as f64 / 1048576.0
        );
        assert!(peak < total + total / 2, "peak {peak} >= 1.5x {total}");
    }

    #[tokio::test]
    async fn read_json_body_handles_empty_small_and_large_bodies() {
        let empty = http_body_util::Full::new(Bytes::new());
        assert_eq!(read_json_body(empty).await.unwrap(), None);

        let small = http_body_util::Full::new(Bytes::from_static(b"{\"a\":1}"));
        assert_eq!(read_json_body(small).await.unwrap(), Some(json!({"a": 1})));

        let bad = http_body_util::Full::new(Bytes::from_static(b"{\"a\":"));
        let err = read_json_body(bad).await.unwrap_err().to_string();
        assert!(err.contains("Failed to parse request body"), "{err}");

        let doc = json!({"content": "é\n".repeat(LARGE_BODY)});
        let raw = serde_json::to_vec(&doc).unwrap();
        let stream = futures::stream::iter(
            raw.chunks(16 * 1024)
                .map(|c| Ok::<_, std::io::Error>(http_body::Frame::data(Bytes::copy_from_slice(c))))
                .collect::<Vec<_>>(),
        );
        let body = http_body_util::StreamBody::new(stream);
        assert_eq!(read_json_body(body).await.unwrap(), Some(doc));
    }
}
