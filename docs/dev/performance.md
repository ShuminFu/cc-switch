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
| `latency_percentiles/1m_rows`: p50 / p95 latency and first token per provider and model, 30 days | < 200 ms | 583 ms before QA-07, **44 ms** after (day cache warm) |

QA-07 brought the latency report under its budget without giving up exact percentiles ([ADR-0025](../adr/0025-latency-day-cache.md)): closed UTC days come from `latency_day_cache` (12 bytes per eligible request, filled on first use, dropped by triggers whenever a row of the day changes), only the partial days at the edges of the range are read from the log. Measured on this VM (criterion median, 10 samples):

| `latency_percentiles/…` | before | after |
|---|---|---|
| `1m_rows` (cache warm, the steady state) | 583 ms | **44 ms** |
| `1m_rows_cold` (empty cache: first report after the upgrade fills 30 days) | — | 700 ms (once) |

The cold case is kept out of the user's path: `Database::warm_latency_day_cache` fills every closed day in the background at start-up and from the periodic usage job (a week per lock, skipping cached days), so a report reads the cache. Only a report requested before the first warm-up after the v35 upgrade has finished fills days itself (`warm_up_fills_every_closed_day_before_the_first_report`).

What else changed: the row filter keeps SQLite on the `created_at` index (`+l.status_code`, `+l.latency_ms`; with the status index a few hours of log took ~230 ms because the planner walked every successful row), `select_percentiles` counts the top 16 significant bits instead of selecting for inputs of 4,096 values or more (exact; latencies below 65 s are counted directly), and the sparkline bucket no longer uses i128 arithmetic per row. Equality with the log-only report is tested (`day_cache_gives_the_same_report_as_the_log`).

The status line never runs `Database::init` (no migrations, no keychain); it opens the file read-only and runs indexed queries. Percentiles are exact (nearest rank).

## Start-up and usage-query budgets (QA-07)

Benches: `src-tauri/benches/startup.rs` and `src-tauri/benches/usage_queries.rs`, both run by `bench.yml`. The absolute budgets live in `src-tauri/benches/budgets.json` and are checked by `scripts/check-bench-budgets.mjs` after the benches; independently, `github-action-benchmark` fails the job when a bench is more than **20 %** slower than the latest `main` run (and comments from 10 %).

| bench | budget | measured |
|---|---|---|
| `startup/first_paint_100k_rows`: what the first paint waits for in the backend — open the database (schema check, idempotent table setup), settings, every app's providers and current provider; 100k logged requests | < 50 ms | 2.2 ms |
| `statusline/100k_rows` | < 50 ms | 2.8 ms |
| `latency_percentiles/1m_rows` | < 200 ms | 44 ms |
| `dashboard/today_1m_rows`: the usage dashboard's default range (today): summary, trends, providers and models together, 1M rows in the table | < 200 ms | 70 ms |
| `dashboard/summary_1m_rows` (30 days) | regression only | 560 ms |
| `dashboard/trends_1m_rows` (30 days) | regression only | 1,140 ms |
| `dashboard/providers_1m_rows` (30 days) | regression only | 1,560 ms |
| `dashboard/models_1m_rows` (30 days) | regression only | 930 ms |

The 30-day dashboard aggregates over 1M raw rows are far above 200 ms: each is a full SQL aggregate (with the session-duplicate filter and provider join) over every row of the range. They are tracked for regressions only. Getting them under 200 ms needs pre-aggregated recent days (the way `usage_daily_rollups` already covers pruned days); that is a follow-up, not part of QA-07. The dashboard opens on "today", which is within budget.

The start-up bench covers the backend's share of the first paint only; the WebView's share (script parse and first render) is kept small by the code splitting of FE-03 and is not benchmarked here.

## Long lists (AX-04)

The session list, the provider list and the live request inspector mount only the rows near the viewport once they are longer than 60 / 40 / 60 rows (`@tanstack/react-virtual`; the provider list keeps dnd-kit keyboard sorting by keeping the dragged card mounted). Bench: `pnpm bench:lists` (`scripts/bench-virtual-lists.mjs`) builds `tests/perf/virtual-lists` for production, opens it in headless Chrome over the DevTools protocol and measures the first render (render, layout and first frame) and 120 frames of scrolling (300 px per frame). Budget: first render < **300 ms**, scrolling > **50 fps**; the script exits 1 otherwise.

| case | first render before | first render after | scrolling after |
|---|---|---|---|
| 5,000 sessions, flat | 2,485 ms | **120 ms** | 59 fps (p95 frame 16.8 ms) |
| 5,000 sessions, grouped by provider and folder | 1,869 ms | **33 ms** | 60 fps |
| 500 provider cards | 914 ms | **74 ms** | 58.5 fps |

Headless Chrome 158 on the shared VM, software rendering. jsdom tests (`tests/components/VirtualLists.test.tsx`) check the mounted row count, keyboard access, dnd-kit keyboard sorting across the virtualized provider list and axe.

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
