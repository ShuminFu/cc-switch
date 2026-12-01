# ADR-0010: Protocol converters feed the usage collector directly

- **Status:** Accepted
- **Date:** 2026-12-01
- **Tickets:** NX-01

## Context

For a converted stream (OpenAI Chat upstream → Anthropic SSE), the proxy framed and parsed every event twice: once in the converter, and again in `create_logged_passthrough_stream`, which re-read the converted output only to find the `message_start` / `message_delta` events for usage logging. Converted streaming cost 2.6× a plain passthrough (docs/dev/performance.md).

## Decision

- The OpenAI Chat converter (`create_anthropic_sse_stream_with_usage`) pushes the `message_start` / `message_delta` events it emits into the request's `SseUsageCollector`.
- Such a collector is marked `fed_by_producer()`; the logged passthrough then forwards the bytes without parsing them, but still owns timeouts and calls `finish()` (or the drop guard does) exactly as before.
- The Responses and Gemini converters keep the old re-parsing path until they are migrated the same way.

## Consequences

- Usage rows are unchanged (the parser only reads those two event types); `converted_chat_stream_logs_usage_from_the_converter` covers it end to end.
- Debug logging of individual converted events (`<<< SSE 事件`) only reports them as data lines for this path.
- A new converter must either feed the collector itself or leave it unmarked.

## Alternatives considered

Making the logged passthrough cheaper for every stream (e.g. skipping events by a buffer-wide filter check) speeds up both paths but keeps the duplicate work on the converted one.
