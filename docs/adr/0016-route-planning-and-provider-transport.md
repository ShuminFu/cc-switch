# ADR-0016: One route planner, per-provider transport, and scanned prompts

- **Status:** Accepted
- **Date:** 2026-12-01
- **Tickets:** RT-03, RT-04, RT-05, RT-06, RT-07, RT-08, CA-14, CA-15, CA-16, CA-17, QA-06

## Context

Phase 3 adds several things that decide _where_ and _how_ a request leaves the proxy: context-window aware routing with an overflow fallback (RT-04), project / session conditions in routing rules (RT-05), a routing simulator that must agree with real routing (RT-06), a per-provider upstream proxy and CA bundle (RT-07), opt-in secret scanning of prompts (RT-08) and a token-count endpoint (RT-03). The request path itself had known limits from ADR-0013 (Codex bodies read into one buffer, ~2× parsing for bodies of many short strings, no 307/308 for streamed bodies) and ADR-0012 (Responses / Gemini converters re-parsed by the passthrough). QA-06 asked for a soak test of the whole path.

## Decision

- **One planner (`proxy/route_plan.rs`).** `RequestContext::new` no longer assembles the candidate list inline. `route_plan::plan` runs the `ProviderRouter` selection (failover queue, balancing, sticky pins, emergency provider), applies the first matching routing rule and then skips providers whose context window cannot hold the estimated prompt. The simulator calls the same function with `dry_run` (no budget throttle delay) and adds why the remaining queued providers are not candidates (`ProviderRouter::unavailable_reason`). A unit test compares the two orders over the same state.
- **Routing facts.** `RequestFacts` carries a `RequestShape` (a real body, read lazily, or given values for the simulator) plus the active project id, the client working directory (UX-13) and the session id. `project` matches the project id or globs the working directory; `session_id` globs the session id.
- **Context windows.** A provider's `meta.contextWindow` overrides a small built-in table (`model_capabilities::context_window`, values as published by the vendors / models.dev), looked up for the model the provider is actually sent (model mapping, rule rewrite). The prompt is estimated by a character heuristic (`proxy/token_estimate.rs`), and only when a cheap upper bound (string lengths, no scan) exceeds the smallest known window. If no candidate fits, the list is kept and the upstream decides.
- **Overflow is not a provider failure.** A 400/413/422 whose body names a context overflow (`proxy/context_overflow.rs`) releases the breaker permit neutrally and moves on to the next provider with a larger (or unknown) window; providers known to be no larger are skipped. Without one, the error goes back to the client as before. Routing decisions are written to `proxy_request_logs.routing_reason` (schema v27) and shown in the inspector.
- **Per-provider transport (`proxy/outbound_route.rs`).** `meta.outboundProxy` (`direct` or an http/https/socks5 URL) and `meta.caBundle` (a PEM path) form an `OutboundRoute`. The default route keeps the global client; each other route gets one cached reqwest client (`http_client::client_for`) and, on the raw path, its own TLS connector and pool key. Prewarming uses the same route. Only the CA _path_ is stored; provider exports carry the path and team bundles carry no meta at all.
- **Redirects (CA-16).** Sending moved to `forwarder/send.rs`. A 307/308 to the same origin or to any HTTPS URL is followed once by re-running the chunked serializer; other origins lose credential headers and get a new `Host`.
- **Codex bodies (CA-14).** `inbound_decode::read_json_body_decoding` decodes gzip / br / zstd (also stacked) as a stream into 256 KB frames and feeds them to `inbound_json::parse_frames`; compressed frames are released as the decoder reads them. `deflate` keeps the buffered path (zlib vs raw needs a failed attempt first).
- **Element-wise parsing (CA-15).** Pass 1 of `inbound_json` also records the arrays that are values of top-level members and the extent of each element; pass 2 parses those elements one by one from a small buffer and puts a placeholder for the array into the skeleton. Anything irregular (mismatched brackets, empty elements, a non-object root) leaves the document to serde_json.
- **Converter-fed usage for all converters (CA-17).** The Responses and Gemini converters yield one Anthropic event per chunk; `converter_usage::feed_converter_usage` hands `message_start` / `message_delta` to the collector by looking at the start of each chunk, and the collector is marked `fed_by_producer` for every converted Claude stream.
- **Secret scanning (RT-08).** Opt-in per app (`proxy_secret_scan.<app>`): `warn` records an activity event (kinds only, never values), `redact` rewrites the owned request body before routing, `block` answers a protocol-shaped 400. The patterns are the session masking shapes (`session_manager::mask`) with ASCII word boundaries so the regex stays on its DFA path.
- **Token counting (RT-03).** `/v1/messages/count_tokens` is forwarded to Anthropic-format upstreams (credentials, model mapping, outbound route) and otherwise answered from `token_estimate` with `x-cc-switch-estimate: 1`. It never writes usage.
- **Raw connection pool (QA-06 finding).** The soak test showed requests answered twice and 502 "operation was canceled". Two causes: a raw connection went back to the pool when the response _headers_ arrived, so the next request could be written while the previous streamed body was still being read; and the raw request was written _before_ hyper's dummy request was queued, so a fast upstream's answer could reach an idle hyper connection, which rejects it and closes the connection — after the upstream had already served the request, which the stale-connection retry then sent again. Connections now return to the pool only when the body is complete (`release_after_body`), and the raw bytes are written only after hyper has taken the dummy request (`WriteFilter` counts hyper's writes).

## Consequences

- The simulator and real routing cannot drift apart without the order-equality test failing (`simulated_order_equals_request_context_order`).
- Requests with a known-too-small window skip providers that would fail anyway; the estimate errs high for CJK text, so a borderline prompt may skip a provider it would just fit.
- Overflow errors no longer trip breakers. Providers in the built-in table that share a window (all `claude-*` at 200k) do not fall back to each other; a larger window must be declared.
- A wrong `caBundle` path fails that provider's requests with a config error; the global client is unaffected.
- `proxy_request_logs` gains `routing_reason` (v27; the integrator renumbers the migration arm).
- Redacted requests change the bytes on the wire by design; with scanning off nothing is walked.
- The soak runs nightly (`.github/workflows/soak.yml`, 100 clients × 10 min) and for a few seconds in the normal suite.

## Alternatives considered

- Simulating with a copy of the selection logic: simpler to write, but would drift; the shared planner is the acceptance criterion.
- Using models.dev data at runtime for context windows: needs a network fetch or a bundled snapshot; a small table plus the provider override covers the common models.
- A per-provider `reqwest::Client` built on every request: correct but defeats pooling; the cache keeps one client per distinct route.
- Following redirects inside reqwest by buffering large bodies: would bring back the 2× request memory ADR-0013 removed.
- Making `SseUsageCollector` parse lazily in the passthrough: still frames every converted event twice.
