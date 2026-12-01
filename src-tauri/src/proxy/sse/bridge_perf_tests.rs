//! PERF-06: the protocol bridges frame large SSE bodies in linear time
//! (they share [`super::Codec`]).

// ─── PERF-06: the protocol bridges frame in linear time too ───────

/// Drive `bridge` over `body` delivered in `chunk`-byte pieces; returns
/// the output bytes and the best of three wall times.
fn time_bridge<S>(
    body: &str,
    chunk: usize,
    bridge: impl Fn(
        futures::stream::Iter<std::vec::IntoIter<Result<bytes::Bytes, std::io::Error>>>,
    ) -> S,
) -> (usize, std::time::Duration)
where
    S: futures::Stream<Item = Result<bytes::Bytes, std::io::Error>>,
{
    use futures::StreamExt;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("runtime");
    let mut out = 0;
    let mut best = std::time::Duration::MAX;
    for _ in 0..3 {
        let parts: Vec<Result<bytes::Bytes, std::io::Error>> = body
            .as_bytes()
            .chunks(chunk)
            .map(|c| Ok(bytes::Bytes::copy_from_slice(c)))
            .collect();
        let started = std::time::Instant::now();
        out = runtime.block_on(async {
            let stream = bridge(futures::stream::iter(parts));
            futures::pin_mut!(stream);
            let mut n = 0;
            while let Some(item) = stream.next().await {
                n += item.map(|b| b.len()).unwrap_or(0);
            }
            n
        });
        best = best.min(started.elapsed());
    }
    (out, best)
}

fn assert_roughly_linear(name: &str, t1: std::time::Duration, t2: std::time::Duration) {
    println!("{name}: 1 MB {t1:?}; 2 MB {t2:?}");
    assert!(
        t2 < t1 * 3 + std::time::Duration::from_millis(50),
        "{name}: doubling the input took {t1:?} -> {t2:?}"
    );
}

/// One `size`-byte text delta as a Chat Completions / Anthropic event.
fn chat_body(size: usize) -> String {
    format!(
        "data: {{\"id\":\"c\",\"choices\":[{{\"index\":0,\"delta\":{{\"content\":\"{}\"}}}}]}}\n\n\
         data: {{\"id\":\"c\",\"choices\":[{{\"index\":0,\"delta\":{{}},\"finish_reason\":\"stop\"}}]}}\n\n\
         data: [DONE]\n\n",
        "x".repeat(size)
    )
}

fn anthropic_body(size: usize) -> String {
    format!(
        "event: message_start\ndata: {{\"type\":\"message_start\",\"message\":{{\"id\":\"m\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude\",\"content\":[],\"usage\":{{\"input_tokens\":1,\"output_tokens\":0}}}}}}\n\n\
         event: content_block_start\ndata: {{\"type\":\"content_block_start\",\"index\":0,\"content_block\":{{\"type\":\"text\",\"text\":\"\"}}}}\n\n\
         event: content_block_delta\ndata: {{\"type\":\"content_block_delta\",\"index\":0,\"delta\":{{\"type\":\"text_delta\",\"text\":\"{}\"}}}}\n\n\
         event: content_block_stop\ndata: {{\"type\":\"content_block_stop\",\"index\":0}}\n\n\
         event: message_delta\ndata: {{\"type\":\"message_delta\",\"delta\":{{\"stop_reason\":\"end_turn\"}},\"usage\":{{\"output_tokens\":1}}}}\n\n\
         event: message_stop\ndata: {{\"type\":\"message_stop\"}}\n\n",
        "x".repeat(size)
    )
}

/// Many small Chat Completions events in one body.
fn chat_events(size: usize) -> String {
    let event =
        "data: {\"id\":\"c\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hello\"}}]}\n\n";
    event.repeat(size / event.len()) + "data: [DONE]\n\n"
}

// PERF-06 AC: the Codex bridges (Chat → Responses, Anthropic →
// Responses), the Responses history recorder and the buffered Anthropic
// decoder used to re-scan their whole buffer on every chunk (quadratic:
// a 1 MB event in 64-byte chunks took minutes). They share the codec
// now; doubling the input must not much more than double the time.
#[test]
fn bridges_frame_large_bodies_in_linear_time() {
    use crate::proxy::providers::{
        codex_chat_history, streaming_codex_anthropic, streaming_codex_chat,
    };
    const MB: usize = 1 << 20;

    // One huge event, 64-byte chunks.
    let (one, two) = (chat_body(MB), chat_body(2 * MB));
    let (o1, t1) = time_bridge(
        &one,
        64,
        streaming_codex_chat::create_responses_sse_stream_from_chat,
    );
    let (o2, t2) = time_bridge(
        &two,
        64,
        streaming_codex_chat::create_responses_sse_stream_from_chat,
    );
    assert!(
        o1 > MB && o2 > 2 * MB,
        "the delta came through: {o1} / {o2}"
    );
    assert_roughly_linear("chat -> responses, one event in 64 B chunks", t1, t2);

    // Many small events in one chunk.
    let (one, two) = (chat_events(MB), chat_events(2 * MB));
    let (_, t1) = time_bridge(
        &one,
        one.len(),
        streaming_codex_chat::create_responses_sse_stream_from_chat,
    );
    let (_, t2) = time_bridge(
        &two,
        two.len(),
        streaming_codex_chat::create_responses_sse_stream_from_chat,
    );
    assert_roughly_linear("chat -> responses, many events in one chunk", t1, t2);

    let (one, two) = (anthropic_body(MB), anthropic_body(2 * MB));
    let (o1, t1) = time_bridge(
        &one,
        64,
        streaming_codex_anthropic::create_responses_sse_stream_from_anthropic,
    );
    let (o2, t2) = time_bridge(
        &two,
        64,
        streaming_codex_anthropic::create_responses_sse_stream_from_anthropic,
    );
    assert!(
        o1 > MB && o2 > 2 * MB,
        "the delta came through: {o1} / {o2}"
    );
    assert_roughly_linear("anthropic -> responses, one event in 64 B chunks", t1, t2);

    let history = std::sync::Arc::new(codex_chat_history::CodexChatHistoryStore::default());
    let (one, two) = (chat_body(MB), chat_body(2 * MB));
    let record = |s| codex_chat_history::record_responses_sse_stream(s, history.clone());
    let (o1, t1) = time_bridge(&one, 64, record);
    let (_, t2) = time_bridge(&two, 64, record);
    assert_eq!(o1, one.len(), "the recorder passes bytes through");
    assert_roughly_linear("responses history recorder, 64 B chunks", t1, t2);

    let time_decode = |body: &str| {
        (0..3)
            .map(|_| {
                let started = std::time::Instant::now();
                let decoded = streaming_codex_anthropic::decode_anthropic_sse_body(body);
                assert!(!decoded.events.is_empty());
                started.elapsed()
            })
            .min()
            .unwrap_or_default()
    };
    let many = |size: usize| {
        let event = "event: ping\ndata: {\"type\":\"ping\"}\n\n";
        event.repeat(size / event.len()) + &anthropic_body(16)
    };
    let (one, two) = (many(MB), many(2 * MB));
    assert_roughly_linear(
        "buffered anthropic decode, many events",
        time_decode(&one),
        time_decode(&two),
    );
}
