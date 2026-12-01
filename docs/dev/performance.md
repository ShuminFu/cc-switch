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
