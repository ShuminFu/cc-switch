//! 通用流式桥接驱动（REF-13 PR 2）：上游字节流 → SSE 事件 → `D.decode_stream`
//! → 规范化事件 → `E.encode_stream` → 客户端 SSE 字节。

use super::{BlockDelta, BlockStart, ContentPart, ProtocolCodec, Response, StreamEvent};
use crate::proxy::sse::{append_utf8_safe, take_sse_block_resume, SseEvent};
use bytes::Bytes;
use futures::stream::{Stream, StreamExt};

/// 把规范化事件编码成客户端字节，每个 SSE 事件一个 chunk
fn encode_events<E: ProtocolCodec>(encoder: &mut E, events: Vec<StreamEvent>) -> Vec<Bytes> {
    events
        .into_iter()
        .flat_map(|event| match encoder.encode_stream(event) {
            Ok(sse) => sse,
            Err(e) => {
                log::error!("[Proxy] stream encode failed: {e}");
                Vec::new()
            }
        })
        .map(|sse| Bytes::from(sse.to_wire()))
        .collect()
}

fn log_decode_error(
    result: Result<Vec<StreamEvent>, crate::proxy::error::ProxyError>,
) -> Vec<StreamEvent> {
    result.unwrap_or_else(|e| {
        log::error!("[Proxy] stream decode failed: {e}");
        Vec::new()
    })
}

/// 用 `decoder` 解码上游 SSE、用 `encoder` 编码给客户端。
///
/// 上游传输出错时只发一个 `stream_error` 并结束（不补发收尾事件，避免把失败
/// 伪装成正常完成）；正常结束时调用 `decoder.finish_stream()`。
pub(crate) fn bridge_sse_stream<D, E, Err>(
    upstream: impl Stream<Item = Result<Bytes, Err>> + Send + 'static,
    mut decoder: D,
    mut encoder: E,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send
where
    D: ProtocolCodec + Send + 'static,
    E: ProtocolCodec + Send + 'static,
    Err: std::error::Error + Send + 'static,
{
    async_stream::stream! {
        let mut buffer = String::new();
        let mut scanned = 0usize;
        let mut utf8_remainder: Vec<u8> = Vec::new();
        let mut errored = false;

        tokio::pin!(upstream);
        while let Some(chunk) = upstream.next().await {
            match chunk {
                Ok(bytes) => {
                    append_utf8_safe(&mut buffer, &mut utf8_remainder, &bytes);
                    while let Some(block) = take_sse_block_resume(&mut buffer, &mut scanned) {
                        for sse in SseEvent::parse_block(&block) {
                            let events = log_decode_error(decoder.decode_stream(sse));
                            for out in encode_events(&mut encoder, events) {
                                yield Ok(out);
                            }
                        }
                    }
                }
                Err(e) => {
                    log::error!("Stream error: {e}");
                    errored = true;
                    let event = StreamEvent::Error {
                        kind: "stream_error".to_string(),
                        message: format!("Stream error: {e}"),
                    };
                    for out in encode_events(&mut encoder, vec![event]) {
                        yield Ok(out);
                    }
                    break;
                }
            }
        }

        if !errored {
            let events = log_decode_error(decoder.finish_stream());
            for out in encode_events(&mut encoder, events) {
                yield Ok(out);
            }
        }
    }
}

/// 块语义的流式桥接驱动（REF-13 PR 3，Codex 两条流式桥接使用）。
///
/// 与 [`bridge_sse_stream`] 的区别：每个 SSE 块作为一个事件交给解码器
/// （[`SseEvent::from_block`]）；解码器报告失败（`stream_failed`）后立即停止读取；
/// 解码器可以要求暂不切块（`hold_stream_buffer`，用于上游无视 `stream:true`
/// 直接返回 JSON 的情况）；正常结束时把未切出的剩余缓冲交给
/// `finish_stream_with_residual`。
pub(crate) fn bridge_sse_block_stream<D, E, Err>(
    upstream: impl Stream<Item = Result<Bytes, Err>> + Send + 'static,
    mut decoder: D,
    mut encoder: E,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send
where
    D: ProtocolCodec + Send + 'static,
    E: ProtocolCodec + Send + 'static,
    Err: std::error::Error + Send + 'static,
{
    async_stream::stream! {
        let mut buffer = String::new();
        let mut scanned = 0usize;
        let mut utf8_remainder: Vec<u8> = Vec::new();
        let mut failed = false;

        tokio::pin!(upstream);
        while let Some(chunk) = upstream.next().await {
            match chunk {
                Ok(bytes) => {
                    append_utf8_safe(&mut buffer, &mut utf8_remainder, &bytes);
                    if !decoder.hold_stream_buffer(&buffer) {
                        while let Some(block) = take_sse_block_resume(&mut buffer, &mut scanned) {
                            if let Some(sse) = SseEvent::from_block(&block) {
                                let events = log_decode_error(decoder.decode_stream(sse));
                                for out in encode_events(&mut encoder, events) {
                                    yield Ok(out);
                                }
                            }
                            if decoder.stream_failed() {
                                failed = true;
                                break;
                            }
                        }
                    }
                    if failed {
                        break;
                    }
                }
                Err(e) => {
                    log::error!("Stream error: {e}");
                    failed = true;
                    if decoder.propagate_transport_error() {
                        yield Err(std::io::Error::other(e.to_string()));
                        break;
                    }
                    let event = StreamEvent::Error {
                        kind: "stream_error".to_string(),
                        message: format!("Stream error: {e}"),
                    };
                    for out in encode_events(&mut encoder, vec![event]) {
                        yield Ok(out);
                    }
                    break;
                }
            }
        }

        if !failed {
            let events = log_decode_error(decoder.finish_stream_with_residual(&buffer));
            for out in encode_events(&mut encoder, events) {
                yield Ok(out);
            }
        }
    }
}

/// 把一组规范化事件一次性编码成客户端字节（非流式上游被要求流式返回时使用）
pub(crate) fn encode_all<E: ProtocolCodec>(
    encoder: &mut E,
    events: Vec<StreamEvent>,
) -> Vec<Bytes> {
    encode_events(encoder, events)
}

/// 完整的非流式响应按流事件重放（上游无视 `stream:true` 返回 JSON 时）：
/// 每个内容块一组 start / delta / stop，`message_start` 的输出用量记为 0
pub(crate) fn response_to_events(response: Response) -> Vec<StreamEvent> {
    let mut start_usage = response.usage.clone();
    start_usage.output_tokens = 0;
    if let Some(json) = start_usage.anthropic.as_mut() {
        json["output_tokens"] = serde_json::json!(0);
    }
    let mut events = vec![StreamEvent::MessageStart {
        id: response.id.unwrap_or_default(),
        model: response.model,
        usage: start_usage,
    }];
    for (index, part) in response.content.into_iter().enumerate() {
        let index = index as u32;
        let (block, deltas) = match part {
            ContentPart::Text { text } | ContentPart::Refusal { text } => (
                BlockStart::Text {
                    initial: String::new(),
                },
                vec![BlockDelta::Text(text)],
            ),
            ContentPart::ToolUse {
                id, name, input, ..
            } => (
                BlockStart::ToolUse {
                    id,
                    name,
                    reasoning: None,
                },
                vec![BlockDelta::ToolInputJson(
                    serde_json::to_string(&input).unwrap_or_else(|_| "{}".to_string()),
                )],
            ),
            ContentPart::Reasoning { text, signature } => (
                BlockStart::Reasoning,
                vec![
                    BlockDelta::Reasoning(text),
                    BlockDelta::Signature(signature.unwrap_or_default()),
                ],
            ),
            ContentPart::RedactedReasoning { data } => (
                BlockStart::NativeReasoning {
                    block: serde_json::json!({"type": "redacted_thinking", "data": data}),
                },
                Vec::new(),
            ),
            _ => continue,
        };
        events.push(StreamEvent::BlockStart { index, block });
        for delta in deltas {
            // 空文本 / 空签名不发增量（工具参数总是发）
            let empty = match &delta {
                BlockDelta::Text(text)
                | BlockDelta::Reasoning(text)
                | BlockDelta::Signature(text) => text.is_empty(),
                _ => false,
            };
            if !empty {
                events.push(StreamEvent::BlockDelta { index, delta });
            }
        }
        events.push(StreamEvent::BlockStop { index });
    }
    events.push(StreamEvent::MessageDelta {
        stop_reason: response.stop_reason,
        usage: Some(response.usage),
    });
    events.push(StreamEvent::MessageStop);
    events
}
