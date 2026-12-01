# ADR-0019: Hand-written OTLP/HTTP JSON trace export, recorded per attempt

- **Status:** Accepted
- **Date:** 2026-12-01
- **Tickets:** OB-08 (also OB-07, OB-11 for the shared "derived data" choices)

## Context

OB-08 asks for an opt-in OpenTelemetry export of proxy traffic: one span per client request with the upstream attempts (failover, retries) as children, carrying provider, model, status, tokens and cost, exported in batches off the request path. Bodies and headers must never be exported. With export off, nothing may run.

The proxy already has per-request metadata (`RequestMeta`, PX-02..PX-10) that the forwarder and the usage logger annotate, and `/metrics` (PX-12) fed from the usage logger.

## Decision

- **No OpenTelemetry SDK.** The `opentelemetry` / `opentelemetry-otlp` crates bring a second async stack (tonic / prost for gRPC, their own batch processors and runtimes) and a large dependency tree for a feature that is off by default. OTLP/HTTP with the JSON encoding is a stable, documented wire format accepted by the OpenTelemetry Collector, Jaeger, Tempo, Honeycomb and others. `proxy/otel.rs` builds `ExportTraceServiceRequest` JSON itself (~100 lines) and posts it with reqwest. gRPC and protobuf encodings are not supported.
- **Attempts are recorded where they happen.** `RequestForwarder::forward` (one upstream call) wraps the old body (`forward_once`) and appends an `AttemptSpan` (provider, outbound model, start/end, upstream status, `error.type` = the `ProxyError` variant) to the request's `RequestMeta`. Failover, same-provider retries and rectifier retries are each a child span, because each is a real upstream request. Nothing is recorded while export is off (one atomic load per attempt).
- **The trace is finished by the usage logger.** `RequestMeta::log_extras` copies the attempts into the log row's extras; `UsageLogger::log_request` hands the finished row to `otel::observe_request_log`, the same hook `/metrics` uses. Tokens and cost therefore match the request log exactly, and requests that never produce a usage row (rejected before forwarding) produce no trace. Side requests (replay / shadow) are not traced.
- **Never bodies, headers or error texts.** Span attributes are a fixed list (app, provider id / name, request / response model, HTTP status, streaming flag, attempt index, token counts, cost, request tag). Upstream error bodies can contain prompts or keys, so a failed attempt only carries its status and `error.type`; session ids are not exported either. The e2e test greps the export for the prompt, the upstream error text and the provider key.
- **Bounded, lossy queue; one task only while on.** `observe_request_log` builds the spans and `try_send`s them into a 1024-trace channel; a full queue drops the trace. One exporter task batches spans (up to 512, flushed every 2 s) and posts them; failures are logged at debug level and not retried. `apply_settings` (proxy start, settings save) starts the task when export is enabled, restarts it when the endpoint, service name or token change, and drops the sender when export is turned off, so the task flushes and ends. `exporter_running()` lets tests assert that nothing runs while export is off.
- **Settings and secrets.** `proxy_otel` in `settings` (`enabled`, `endpoint`, `serviceName`, `token`); the collector token is a keychain reference (`settings/proxy_otel_token`) and the document is part of the FEAT-06 secrets pass. The endpoint may be a base URL (`/v1/traces` is appended) or a full traces URL. Loopback collectors are reached without the global upstream proxy.

## Consequences

- No new dependencies; the exporter is a few hundred lines that tests can drive against a fake collector (`e2e_tests/otel.rs`).
- Traces can be lost (full queue, collector down); they are diagnostics, not records — the request log stays the source of truth.
- Only OTLP/HTTP JSON and bearer-token auth are supported. Collectors that need other headers or gRPC need a local OpenTelemetry Collector in front.
- The root span ends when the usage row is written (end of the stream for streaming requests), so its duration includes the whole response, like `/metrics` latency.
