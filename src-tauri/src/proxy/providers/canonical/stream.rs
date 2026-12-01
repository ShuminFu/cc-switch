//! 通用流式桥接驱动（REF-13 PR 2）：上游字节流 → SSE 事件 → `D.decode_stream`
//! → 规范化事件 → `E.encode_stream` → 客户端 SSE 字节。

use super::{ProtocolCodec, StreamEvent};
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
