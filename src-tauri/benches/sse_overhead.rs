//! NX-01: cost of protocol conversion on the streaming path.
//!
//! Both benches run what the proxy runs per streamed response, with usage
//! logging on (the default):
//!
//! * `passthrough`: Anthropic SSE from an Anthropic upstream, forwarded by
//!   `create_logged_passthrough_stream` (usage collector with the Claude
//!   event filter).
//! * `converted`: the same answer from an OpenAI chat-completions upstream,
//!   converted by `create_anthropic_sse_stream_with_usage` (which feeds the
//!   usage collector) and then forwarded by the same logged passthrough, as
//!   `handlers/claude.rs` wires it.
//!
//! * `converted_responses` / `converted_gemini` (CA-17): the same answer from
//!   an OpenAI Responses / Gemini upstream, converted and fed to the usage
//!   collector by `feed_converter_usage`, as `handlers/claude.rs` wires it.
//!
//! All streams carry the same text in the same number of deltas, split into
//! network-sized pieces. Budget: every converted case ≤ 2× `passthrough`
//! (numbers in docs/dev/performance.md). Run with
//! `cargo bench --features bench --bench sse_overhead`.

use bytes::Bytes;
use cc_switch_lib::bench_api::{
    claude_stream_usage_event_filter, create_anthropic_sse_stream_from_responses,
    create_anthropic_sse_stream_with_usage, feed_converter_usage, gemini_to_anthropic_sse_stream,
    logged_passthrough_stream, SseUsageCollector, StreamingTimeoutConfig,
};
use criterion::{black_box, criterion_group, criterion_main, BatchSize, Criterion, Throughput};
use futures::{Stream, StreamExt};
use serde_json::{json, Value};

const DELTAS: usize = 500;
const NO_TIMEOUTS: StreamingTimeoutConfig = StreamingTimeoutConfig {
    first_byte_timeout: 0,
    idle_timeout: 0,
};

fn token(i: usize) -> String {
    format!("word{i} ")
}

/// What an OpenAI-compatible upstream sends for `deltas` text tokens.
fn openai_sse(deltas: usize) -> String {
    let mut out = String::new();
    let first = json!({
        "id": "chatcmpl-1", "object": "chat.completion.chunk", "created": 1, "model": "gpt-5",
        "choices": [{ "index": 0, "delta": { "role": "assistant", "content": "" }, "finish_reason": null }]
    });
    out.push_str(&format!("data: {first}\n\n"));
    for i in 0..deltas {
        let chunk = json!({
            "id": "chatcmpl-1", "object": "chat.completion.chunk", "created": 1, "model": "gpt-5",
            "choices": [{ "index": 0, "delta": { "content": token(i) }, "finish_reason": null }]
        });
        out.push_str(&format!("data: {chunk}\n\n"));
    }
    let last = json!({
        "id": "chatcmpl-1", "object": "chat.completion.chunk", "created": 1, "model": "gpt-5",
        "choices": [{ "index": 0, "delta": {}, "finish_reason": "stop" }],
        "usage": { "prompt_tokens": 100, "completion_tokens": deltas, "total_tokens": 100 + deltas }
    });
    out.push_str(&format!("data: {last}\n\ndata: [DONE]\n\n"));
    out
}

/// What an OpenAI Responses upstream sends for the same answer (CA-17).
fn responses_sse(deltas: usize) -> String {
    let mut out = String::new();
    let mut event = |data: Value| {
        let name = data["type"].as_str().unwrap_or_default().to_string();
        out.push_str(&format!("event: {name}\ndata: {data}\n\n"));
    };
    event(
        json!({ "type": "response.created", "response": { "id": "resp_1", "model": "gpt-5", "usage": null } }),
    );
    event(
        json!({ "type": "response.output_item.added", "output_index": 0, "item": { "type": "message", "id": "msg_1", "role": "assistant", "content": [] } }),
    );
    event(
        json!({ "type": "response.content_part.added", "output_index": 0, "content_index": 0, "part": { "type": "output_text", "text": "" } }),
    );
    for i in 0..deltas {
        event(
            json!({ "type": "response.output_text.delta", "output_index": 0, "content_index": 0, "delta": token(i) }),
        );
    }
    event(
        json!({ "type": "response.output_text.done", "output_index": 0, "content_index": 0, "text": "" }),
    );
    event(
        json!({ "type": "response.output_item.done", "output_index": 0, "item": { "type": "message", "id": "msg_1", "role": "assistant", "content": [] } }),
    );
    event(
        json!({ "type": "response.completed", "response": { "id": "resp_1", "model": "gpt-5", "status": "completed", "usage": { "input_tokens": 100, "output_tokens": deltas, "total_tokens": 100 + deltas } } }),
    );
    out
}

/// What a Gemini upstream sends for the same answer (CA-17).
fn gemini_sse(deltas: usize) -> String {
    let mut out = String::new();
    for i in 0..deltas {
        let last = i + 1 == deltas;
        let mut candidate =
            json!({ "content": { "parts": [{ "text": token(i) }], "role": "model" }, "index": 0 });
        if last {
            candidate["finishReason"] = json!("STOP");
        }
        let chunk = json!({
            "candidates": [candidate],
            "usageMetadata": { "promptTokenCount": 100, "candidatesTokenCount": i + 1, "totalTokenCount": 101 + i },
            "modelVersion": "gemini-2.5-pro",
            "responseId": "r1"
        });
        out.push_str(&format!("data: {chunk}\r\n\r\n"));
    }
    out
}

/// What an Anthropic upstream sends for the same answer.
fn anthropic_sse(deltas: usize) -> String {
    let mut out = String::new();
    let mut event = |name: &str, data: Value| {
        out.push_str(&format!("event: {name}\ndata: {data}\n\n"));
    };
    event(
        "message_start",
        json!({ "type": "message_start", "message": { "id": "msg_1", "type": "message", "role": "assistant", "model": "claude-sonnet-4-5", "content": [], "stop_reason": null, "stop_sequence": null, "usage": { "input_tokens": 100, "output_tokens": 0 } } }),
    );
    event(
        "content_block_start",
        json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } }),
    );
    for i in 0..deltas {
        event(
            "content_block_delta",
            json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": token(i) } }),
        );
    }
    event(
        "content_block_stop",
        json!({ "type": "content_block_stop", "index": 0 }),
    );
    event(
        "message_delta",
        json!({ "type": "message_delta", "delta": { "stop_reason": "end_turn", "stop_sequence": null }, "usage": { "output_tokens": deltas } }),
    );
    event("message_stop", json!({ "type": "message_stop" }));
    out
}

/// Upstream bytes in network-sized pieces that split events.
fn pieces(body: &str) -> Vec<Bytes> {
    body.as_bytes()
        .chunks(1400)
        .map(Bytes::copy_from_slice)
        .collect()
}

fn collector() -> SseUsageCollector {
    SseUsageCollector::new(
        std::time::Instant::now(),
        Some(claude_stream_usage_event_filter),
        |events, _| {
            black_box(events.len());
        },
    )
}

fn upstream(pieces: Vec<Bytes>) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send {
    futures::stream::iter(pieces.into_iter().map(Ok::<Bytes, std::io::Error>))
}

async fn drain(stream: impl Stream<Item = Result<Bytes, std::io::Error>> + Send) -> usize {
    let mut stream = std::pin::pin!(stream);
    let mut bytes = 0;
    while let Some(chunk) = stream.next().await {
        bytes += chunk.expect("stream chunk").len();
    }
    bytes
}

fn overhead(c: &mut Criterion) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("runtime");
    let anthropic = pieces(&anthropic_sse(DELTAS));
    let openai = pieces(&openai_sse(DELTAS));
    let responses = pieces(&responses_sse(DELTAS));
    let gemini = pieces(&gemini_sse(DELTAS));

    let mut group = c.benchmark_group("sse_overhead");
    // Same unit for both: one streamed answer of DELTAS text deltas.
    group.throughput(Throughput::Elements(DELTAS as u64));
    group.bench_function("passthrough/500_deltas", |b| {
        b.iter_batched(
            || anthropic.clone(),
            |pieces| {
                runtime.block_on(async move {
                    let out =
                        logged_passthrough_stream(upstream(pieces), Some(collector()), NO_TIMEOUTS);
                    black_box(drain(out).await)
                })
            },
            BatchSize::SmallInput,
        )
    });
    group.bench_function("converted/500_deltas", |b| {
        b.iter_batched(
            || openai.clone(),
            |pieces| {
                runtime.block_on(async move {
                    // As handlers/claude.rs wires it: the converter feeds the
                    // usage collector, the logged passthrough only forwards.
                    let usage = collector().fed_by_producer();
                    let converted = create_anthropic_sse_stream_with_usage(
                        upstream(pieces),
                        Some(usage.clone()),
                    );
                    let out = logged_passthrough_stream(converted, Some(usage), NO_TIMEOUTS);
                    black_box(drain(out).await)
                })
            },
            BatchSize::SmallInput,
        )
    });
    group.bench_function("converted_responses/500_deltas", |b| {
        b.iter_batched(
            || responses.clone(),
            |pieces| {
                runtime.block_on(async move {
                    let usage = collector().fed_by_producer();
                    let converted = feed_converter_usage(
                        create_anthropic_sse_stream_from_responses(upstream(pieces)),
                        Some(usage.clone()),
                    );
                    let out = logged_passthrough_stream(converted, Some(usage), NO_TIMEOUTS);
                    black_box(drain(out).await)
                })
            },
            BatchSize::SmallInput,
        )
    });
    group.bench_function("converted_gemini/500_deltas", |b| {
        b.iter_batched(
            || gemini.clone(),
            |pieces| {
                runtime.block_on(async move {
                    let usage = collector().fed_by_producer();
                    let converted = feed_converter_usage(
                        gemini_to_anthropic_sse_stream(upstream(pieces)),
                        Some(usage.clone()),
                    );
                    let out = logged_passthrough_stream(converted, Some(usage), NO_TIMEOUTS);
                    black_box(drain(out).await)
                })
            },
            BatchSize::SmallInput,
        )
    });
    group.finish();
}

criterion_group!(benches, overhead);
criterion_main!(benches);
