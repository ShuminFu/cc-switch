//! DX-05: proxy hot paths — request/response format transforms and SSE
//! stream conversion. Run with
//! `cargo bench --features bench --bench proxy_transforms`.

use bytes::Bytes;
use cc_switch_lib::bench_api::{
    anthropic_sse_to_message_value, anthropic_to_openai_with_reasoning_content,
    anthropic_to_responses, create_anthropic_sse_stream, openai_to_anthropic,
    responses_to_anthropic,
};
use criterion::{black_box, criterion_group, criterion_main, BatchSize, Criterion, Throughput};
use futures::StreamExt;
use serde_json::{json, Value};

/// A realistic Claude Code request: system prompt, tools and a few turns
/// with tool use / tool results.
fn anthropic_request(turns: usize) -> Value {
    let mut messages = Vec::new();
    for i in 0..turns {
        messages.push(json!({
            "role": "user",
            "content": [{ "type": "text", "text": format!("Step {i}: please refactor module {i} and run the tests. ").repeat(8) }]
        }));
        messages.push(json!({
            "role": "assistant",
            "content": [
                { "type": "text", "text": "Running the tests now." },
                { "type": "tool_use", "id": format!("toolu_{i}"), "name": "Bash", "input": { "command": "cargo test", "timeout": 120000 } }
            ]
        }));
        messages.push(json!({
            "role": "user",
            "content": [{ "type": "tool_result", "tool_use_id": format!("toolu_{i}"), "content": "test result: ok. 2408 passed\n".repeat(20) }]
        }));
    }
    let tools: Vec<Value> = (0..12)
        .map(|i| {
            json!({
                "name": format!("tool_{i}"),
                "description": "Does something useful with files and returns a summary.",
                "input_schema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "file path" },
                        "limit": { "type": "integer", "minimum": 1 },
                        "flags": { "type": "array", "items": { "type": "string" } }
                    },
                    "required": ["path"]
                }
            })
        })
        .collect();
    json!({
        "model": "claude-sonnet-4-5",
        "max_tokens": 8192,
        "stream": true,
        "system": [{ "type": "text", "text": "You are Claude Code. ".repeat(200) }],
        "tools": tools,
        "messages": messages,
    })
}

fn openai_response() -> Value {
    json!({
        "id": "chatcmpl-1",
        "object": "chat.completion",
        "model": "gpt-5",
        "choices": [{
            "index": 0,
            "finish_reason": "tool_calls",
            "message": {
                "role": "assistant",
                "content": "I'll look at the file first. ".repeat(40),
                "tool_calls": [{
                    "id": "call_1",
                    "type": "function",
                    "function": { "name": "Read", "arguments": "{\"path\":\"src/main.rs\",\"limit\":200}" }
                }]
            }
        }],
        "usage": { "prompt_tokens": 12000, "completion_tokens": 800, "total_tokens": 12800 }
    })
}

fn responses_response() -> Value {
    json!({
        "id": "resp_1",
        "object": "response",
        "status": "completed",
        "model": "gpt-5-codex",
        "output": [
            { "type": "reasoning", "id": "rs_1", "summary": [{ "type": "summary_text", "text": "Thinking about it. ".repeat(20) }] },
            { "type": "message", "id": "msg_1", "role": "assistant", "content": [{ "type": "output_text", "text": "Done. ".repeat(100) }] },
            { "type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "Bash", "arguments": "{\"command\":\"ls\"}" }
        ],
        "usage": { "input_tokens": 9000, "output_tokens": 700, "input_tokens_details": { "cached_tokens": 4000 } }
    })
}

/// OpenAI chat-completions SSE with `chunks` content deltas.
fn openai_sse(chunks: usize) -> String {
    let mut out = String::new();
    for i in 0..chunks {
        let chunk = json!({
            "id": "chatcmpl-1",
            "model": "gpt-5",
            "choices": [{ "index": 0, "delta": { "content": format!("token{i} ") }, "finish_reason": null }]
        });
        out.push_str(&format!("data: {chunk}\n\n"));
    }
    let last = json!({
        "id": "chatcmpl-1",
        "model": "gpt-5",
        "choices": [{ "index": 0, "delta": {}, "finish_reason": "stop" }],
        "usage": { "prompt_tokens": 100, "completion_tokens": chunks, "total_tokens": 100 + chunks }
    });
    out.push_str(&format!("data: {last}\n\ndata: [DONE]\n\n"));
    out
}

/// Anthropic SSE for a message with `deltas` text deltas.
fn anthropic_sse(deltas: usize) -> String {
    let mut out = String::new();
    let mut event = |name: &str, data: Value| {
        out.push_str(&format!("event: {name}\ndata: {data}\n\n"));
    };
    event(
        "message_start",
        json!({ "type": "message_start", "message": { "id": "msg_1", "type": "message", "role": "assistant", "model": "claude-sonnet-4-5", "content": [], "usage": { "input_tokens": 100, "output_tokens": 0 } } }),
    );
    event(
        "content_block_start",
        json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } }),
    );
    for i in 0..deltas {
        event(
            "content_block_delta",
            json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": format!("word{i} ") } }),
        );
    }
    event(
        "content_block_stop",
        json!({ "type": "content_block_stop", "index": 0 }),
    );
    event(
        "message_delta",
        json!({ "type": "message_delta", "delta": { "stop_reason": "end_turn" }, "usage": { "output_tokens": deltas } }),
    );
    event("message_stop", json!({ "type": "message_stop" }));
    out
}

fn transforms(c: &mut Criterion) {
    let mut group = c.benchmark_group("transform");
    let request = anthropic_request(20);
    group.throughput(Throughput::Bytes(request.to_string().len() as u64));
    group.bench_function("anthropic_to_openai/20_turns", |b| {
        b.iter_batched(
            || request.clone(),
            |body| {
                black_box(
                    anthropic_to_openai_with_reasoning_content(body, false).expect("transform"),
                )
            },
            BatchSize::SmallInput,
        )
    });
    group.bench_function("anthropic_to_responses/20_turns", |b| {
        b.iter_batched(
            || request.clone(),
            |body| {
                black_box(
                    anthropic_to_responses(body, Some("cache"), false, false).expect("transform"),
                )
            },
            BatchSize::SmallInput,
        )
    });
    group.finish();

    let mut group = c.benchmark_group("response");
    let openai = openai_response();
    group.bench_function("openai_to_anthropic", |b| {
        b.iter_batched(
            || openai.clone(),
            |body| black_box(openai_to_anthropic(body).expect("transform")),
            BatchSize::SmallInput,
        )
    });
    let responses = responses_response();
    group.bench_function("responses_to_anthropic", |b| {
        b.iter_batched(
            || responses.clone(),
            |body| black_box(responses_to_anthropic(body).expect("transform")),
            BatchSize::SmallInput,
        )
    });
    group.finish();
}

fn sse(c: &mut Criterion) {
    let mut group = c.benchmark_group("sse");

    let body = anthropic_sse(500);
    group.throughput(Throughput::Bytes(body.len() as u64));
    group.bench_function("parse_anthropic_sse/500_deltas", |b| {
        b.iter(|| black_box(anthropic_sse_to_message_value(black_box(&body)).expect("parse")))
    });

    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("runtime");
    let upstream = openai_sse(500);
    // Upstream bytes arrive in network-sized pieces that split events.
    let pieces: Vec<Bytes> = upstream
        .as_bytes()
        .chunks(1400)
        .map(Bytes::copy_from_slice)
        .collect();
    group.throughput(Throughput::Bytes(upstream.len() as u64));
    group.bench_function("openai_stream_to_anthropic/500_chunks", |b| {
        b.iter_batched(
            || pieces.clone(),
            |pieces| {
                runtime.block_on(async move {
                    let input =
                        futures::stream::iter(pieces.into_iter().map(Ok::<Bytes, std::io::Error>));
                    let out: Vec<_> = create_anthropic_sse_stream(input).collect().await;
                    black_box(out.len())
                })
            },
            BatchSize::SmallInput,
        )
    });
    group.finish();
}

criterion_group!(benches, transforms, sse);
criterion_main!(benches);
