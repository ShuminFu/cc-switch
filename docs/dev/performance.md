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
* Usage: the converter pushes the `message_start` / `message_delta` events it emits into the usage collector (`SseUsageCollector::fed_by_producer`), so the logged passthrough forwards the converted bytes without re-parsing them.

### Responses and Gemini converters (CA-17)

The bench has two more cases with the same 500-delta answer: `converted_responses` (OpenAI Responses SSE → `create_anthropic_sse_stream_from_responses`) and `converted_gemini` (Gemini SSE → `create_anthropic_sse_stream_from_gemini`), both wired as `handlers/claude.rs` does (`feed_converter_usage` + a producer-fed collector). Same machine and settings as above, but the shared VM was busier (passthrough measured 204–260 µs across runs):

| | passthrough | chat | responses | gemini |
|---|---|---|---|---|
| before CA-17 (old usage path) | 224 µs | 408 µs | 1,001 µs (4.5×) | 2,097 µs (9.4×) |
| after CA-17 | 204 µs | 245 µs (1.20×) | 319 µs (**1.56×**) | 345 µs (**1.69×**) |

What changed (bytes unchanged: `converter_usage::tests::fast_paths_write_the_same_bytes` runs both converters with and without the fast paths and compares the output; `*_feeds_the_same_usage` compares the logged usage with the old re-parsing path):

* Both converters feed the usage collector (`proxy/providers/converter_usage.rs`): they yield one event per chunk, so the two usage events are recognised by the chunk prefix and parsed alone.
* Text deltas take a fast path: Responses `response.output_text.delta` into the open text block, and Gemini chunks that are exactly one candidate with one plain text part, are read into borrowed structs and written with `write_content_block_delta` (no `Value`, no `json!`, no `format!`). Gemini batches the deltas of one upstream piece into one chunk and keeps the latest `usageMetadata` as raw JSON until it is read.
* `sse::find_sse_delimiter` and `sse::sse_block_data` use `memchr` instead of byte-by-byte scans (all streaming paths; the chat converter got faster too).

## Secret scanning (RT-08)

Budget: scanning a 1 MB prompt adds < **5 ms**. Bench: `src-tauri/benches/secret_scan.rs` (`cargo bench --features bench --bench secret_scan`): a 1 MB Claude request of mixed English, code (`MAX_TOKENS=4096` on every line, a near-miss that matches the assignment shape) and CJK text, scanned by `secret_scan::scan_body`.

| | 1 MB prompt |
|---|---|
| first version (capture groups per match) | 6.24 ms |
| match text classified directly | **2.49 ms** |

With scanning off (the default) the body is not walked at all.

## Status line and latency percentiles (OB-03, OB-04)

Bench: `src-tauri/benches/usage_queries.rs` (`cargo bench --features bench --bench usage_queries`). The database is seeded by `bench_api::seed_usage_database` (30 days of proxied requests over 8 providers, 6 models, 500 sessions and three budgets).

| | budget | measured |
|---|---|---|
| `statusline/100k_rows`: open read-only + provider, session cost, today, nearest budget | < 50 ms | 2.4 ms |
| `latency_percentiles/1m_rows`: p50 / p95 latency and first token per provider and model, 30 days | < 200 ms | 583 ms (over budget, see below) |

The latency query is over its budget: on this VM SQLite alone needs ~350 ms to scan 1M wide rows through the `created_at` index (~220 ms as a full table scan, ~155 ms with a narrow covering index), before grouping. Exact percentiles need every value in the range, so reaching < 200 ms needs either a dedicated covering index (write cost on every logged request) or per-day latency histograms (approximate). Neither is in place yet; ranges of a few days (the common case) are proportionally faster. Rust-side work uses O(n) selection (`select_percentiles`) instead of sorting.

The status line never runs `Database::init` (no migrations, no keychain); it opens the file read-only and runs indexed queries. Percentiles are exact (nearest rank) over one scan of the range, grouped in Rust without allocating per row.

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

Phase 3 removed the three known limits of NX-01 (design in [ADR-0016](../adr/0016-route-planning-and-provider-transport.md)):

| measured with `test_alloc` (proxy runtime thread) | 1 attempt | 3 attempts | × body |
|---|---|---|---|
| Claude 50 MB, one long string (`failover_attempts_do_not_copy_a_large_request_body`) | 57.0 MB | 57.0 MB | 1.14× |
| Codex `/responses` 50 MB plain (CA-14, `codex_responses_attempts_do_not_copy_a_large_request_body`) | 57.0 MB | 56.6 MB | 1.14× |
| Codex `/responses` 50 MB sent as zstd (CA-14) | 54.4 MB | 54.4 MB | 1.09× |
| Claude 50 MB of 10,000 short messages (CA-15, `many_short_messages_do_not_double_the_request_body`) | 57.9 MB | | 1.16× |
| `parse_frames` alone on that body (CA-15 unit test) | 55.1 MB | | 1.10× |

* CA-14: the Codex handlers parse with `inbound_decode::read_json_body_decoding`: gzip / br / zstd bodies (also stacked) are decoded as a stream into 256 KB frames, compressed frames are dropped as they are read, and the frames go through `inbound_json`. `deflate` keeps the buffered decoder.
* CA-15: `inbound_json` also splits the arrays that are values of top-level members (`messages`, `input`, `contents`) into elements, which are parsed one at a time from a small buffer; the skeleton keeps one placeholder per array. Bytes on the wire are unchanged (`many_short_messages_bytes_on_the_wire_are_unchanged`).
* CA-16: a 307/308 to the same origin or to HTTPS is followed once by re-running the chunked serializer (`forwarder/send.rs`; `streamed_request_follows_307_and_308_redirects`).
