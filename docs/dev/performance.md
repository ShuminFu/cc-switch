# Performance budgets

## Streaming conversion overhead (NX-01)

Budget: a streamed answer that the proxy converts (OpenAI Chat upstream → Anthropic SSE for Claude Code) costs at most **2×** the same answer passed through from an Anthropic upstream.

Bench: `src-tauri/benches/sse_overhead.rs` (`cd src-tauri && cargo bench --features bench --bench sse_overhead`; also run by `bench.yml`). Both cases carry 500 text deltas in 1,400-byte upstream pieces and run what the proxy runs with usage logging on:

* `passthrough`: Anthropic SSE through `create_logged_passthrough_stream` with the Claude usage-event filter.
* `converted`: OpenAI Chat SSE through `create_anthropic_sse_stream_with_usage`, then the same logged passthrough, wired as in `proxy/handlers/claude.rs`.

Release build (`profile.bench`, opt-level 3), shared Linux VM, criterion median of 100 samples (expect ±10% noise between runs):

| | passthrough | converted | ratio |
|---|---|---|---|
| before NX-01 | 697 µs | 1,795 µs | 2.57× |
| after NX-01 | 232 µs | 407 µs | **1.76×** |

What changed (output bytes are unchanged; `write_content_block_delta_matches_json_macro_output` and the e2e scenario `converted_chat_stream_logs_usage_from_the_converter` pin that down):

* `sse::find_sse_delimiter`: one scan to the first event delimiter instead of three searches over the whole buffer per event (both paths).
* `sse::strip_sse_field` no longer formats two prefix strings per line (both paths).
* Converter: blocks are borrowed from the buffer (`sse::next_sse_block`, drained once per upstream chunk), the `data` payload is read without building a line vector (`sse::sse_block_data`), and chunk strings are deserialized as borrowed `Cow<str>`.
* Converter: token deltas (`text_delta`, `thinking_delta`, `input_json_delta`) are written straight into the output buffer instead of `json!` → `to_string` → `format!`, and all events produced from one upstream chunk go out as one chunk.
* Usage: the converter pushes the `message_start` / `message_delta` events it emits into the usage collector (`SseUsageCollector::fed_by_producer`), so the logged passthrough forwards the converted bytes without re-parsing them. The Responses and Gemini converters keep the old path.

## Request memory (NX-01)

Budget: proxying a large request costs less than **2×** the body in proxy heap, for one attempt and for three failover attempts alike.

Measurement: `proxy::e2e_tests::failover_attempts_do_not_copy_a_large_request_body` (`cd src-tauri && cargo test --lib failover_attempts_do_not_copy -- --nocapture`). A 50 MB Claude request goes through the real proxy to one provider, then to three (503, 502, 200); `test_alloc` reports the peak heap allocated on the proxy's runtime thread. The test asserts < 1.5× (headroom over the measured value) and prints:

| | 1 attempt | 3 attempts | × body |
|---|---|---|---|
| before PRX-11 | | | ~7× |
| after PRX-11 | 152.3 MB | 152.3 MB | 3.05× |
| NX-01, outbound streaming only | 102.6 MB | 103.2 MB | 2.06× |
| after NX-01 | 57.7 MB | 57.0 MB | **1.15×** |

What changed (bytes on the wire are unchanged; `large_request_bytes_on_the_wire_are_unchanged_across_failover` and the `outbound_body` / `inbound_json` unit tests compare against `serde_json`; design in [ADR-0013](../adr/0013-streamed-request-bodies.md)):

* Outbound: `forward` borrows the parsed request (`Cow<Value>`) and copies it only when an edit actually changes it (model mapping, `[1m]` strip, normalization, private-field filter, overrides, hooks, transforms). Canonical key order is applied while serializing.
* Outbound: the body is serialized in 256 KB chunks straight into the upstream connection (`proxy/outbound_body.rs`); `Content-Length` is counted, not buffered. A stale pooled connection re-runs the serializer. Bodies up to 256 KB are still sent as one buffer.
* Inbound: requests of 1 MB or more are parsed from the received frames (`proxy/inbound_json.rs`), which are dropped as they are read; long string values are decoded on their own and the rest goes through `serde_json`. Before, `collect().to_bytes()` plus `from_slice` held the raw body twice over.

Known limits: a large body made of many short strings (no single string value ≥ 64 KB) still parses through one contiguous buffer (~2× while parsing); reqwest does not follow a 307/308 redirect for a streamed (> 256 KB) body; the Codex handlers, which may need to decompress the body first, still read it into one buffer.
