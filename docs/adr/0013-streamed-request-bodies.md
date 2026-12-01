# ADR-0013: Borrowed request bodies, parsed from frames and serialized in chunks

- **Status:** Accepted
- **Date:** 2026-12-01
- **Tickets:** NX-01 (PRX-11 follow-up)

## Context

After PRX-11 a 50 MB request still peaked at ~3x the body in proxy heap: the parsed request kept for retries, a per-attempt copy (`body.clone()` before model mapping, even when nothing changed) and the serialized outbound bytes. Reading the request cost another 2x: `collect().to_bytes()` copies the received frames into one buffer, and `serde_json::from_slice` needs that buffer alive until the parsed value is complete.

## Decision

- **Borrow or clone.** `forward` keeps the outbound body as `Cow<Value>`. Every edit (model mapping, `[1m]` strip, Anthropic history normalization, media prevention, private-field filter, local overrides, request hooks, format transforms) first checks whether it would change anything and only then calls `to_mut()`. A provider that needs no change sends the caller's parsed request as is.
- **Canonical order while writing.** `prepare_upstream_request_body` sorts object keys, which would force a copy of every request. A borrowed body without private fields is instead serialized with sorted keys (`JsonChunks` with `sort_keys`); any code that edits the body first takes a prepared copy, so it sees the same value as before.
- **Chunked serialization** (`proxy/outbound_body.rs`). `JsonChunks` walks the value with an explicit stack and emits ~256 KB chunks, splitting long strings, byte-for-byte equal to `serde_json::to_vec`. `Content-Length` comes from a counting writer. The raw hyper path writes the chunks straight into the connection and re-runs the serializer after a stale pooled connection; reqwest and the hyper-util fallback get a `ChannelBody` (exact size hint) fed through a one-slot channel, polled next to the send future. Bodies up to 256 KB are still buffered.
- **Frame-wise parsing** (`proxy/inbound_json.rs`). Bodies of 1 MB or more are scanned for long (≥ 64 KB) string values with well-formed escapes. The frames are then consumed in order and dropped: long strings are decoded into their own `String`s (grown in 4 MB steps), everything else goes into a small skeleton document with a per-request random placeholder for each long string. serde_json parses the skeleton, and the placeholders are swapped back.

## Consequences

- Peak heap for a 50 MB request is ~1.1x the body for 1 and 3 attempts (`failover_attempts_do_not_copy_a_large_request_body` asserts < 1.5x; the ticket asked for < 2x).
- Bytes on the wire are unchanged (`large_request_bytes_on_the_wire_are_unchanged_across_failover`, unit tests against `serde_json::to_vec` / `canonicalize_value`).
- Streamed bodies cannot be replayed by reqwest, so a 307/308 redirect is not followed for requests over 256 KB (the redirect response is returned as an upstream error). Smaller requests behave as before.
- Parse errors in a large body report positions within the skeleton, not the original body; the message is otherwise serde_json's. Strings with malformed escapes are left in the skeleton, so serde_json reports them exactly.
- New body edits in `forward` must go through `to_mut()` (or `owned_prepared`) instead of mutating a `Value` they own.

## Alternatives considered

- `serde_json::from_reader` over the frames: its scratch buffer holds a second copy of each string (up to 2x for a large one), so it is no better than `from_slice`.
- A complete hand-written JSON parser: avoids the placeholder step but re-implements number parsing and error reporting that serde_json already gets right.
- Serializing on a blocking thread into a channel: simpler than `JsonChunks`, but needs an owned (`'static`) body and so a copy, which is what this change removes.
