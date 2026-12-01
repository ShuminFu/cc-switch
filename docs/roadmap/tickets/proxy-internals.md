# Proxy internals (PRX-xx)

Scope: `src-tauri/src/proxy/`, excluding what the main roadmap already covers (LAN auth/CORS in SEC-02, splitting the god files in REF-11/12, ProtocolBridge in REF-13, the DB hot path in REF-04, and the golden/E2E harnesses in INFRA-08/09).
Line references are against `613fef7`. Every ticket's acceptance test lives in the INFRA-08 E2E harness unless noted otherwise.

---

### PRX-01 · ✅ Done · A client disconnect leaks the HalfOpen probe permit, so the provider is skipped forever
**Type** fix · **P1** · **M** · `proxy/circuit_breaker.rs:~99–103, 138, 315–332`; `forwarder.rs:~435–490`
- **Problem:** `AllowResult` is a plain `Copy` struct. If axum drops the handler future (the client disconnected), neither `record_result` nor `release_permit_neutral` runs. `half_open_requests` stays at 1 and every later probe is denied, while `is_available()` keeps returning true.
- **Steps:**
  1. Add a `HalfOpenPermit` RAII type: an `Arc<CircuitBreaker>` plus an armed flag, released on `Drop`.
  2. Return `Option<HalfOpenPermit>` from `allow_request`.
  3. Make `record_success` and `record_failure` consume the permit.
  4. Remove the `used_half_open_permit: bool` plumbing (about 20 call sites).
- **AC:** a unit test acquires a permit inside a future, drops the future with `tokio::time::timeout`, and the next `allow_request()` is allowed.

### PRX-02 · ✅ Done · A stream that fails mid-way counts as a success
**Type** fix · **P1** · **M** · `forwarder.rs:~492–495`; `response_processor.rs:~715–780`
- **Problem:** success is recorded after the first chunk (`prime_streaming_response`). Idle timeouts and upstream errors later in the stream are logged but never reach the breaker. In HalfOpen, one first byte is enough to close the circuit.
- **Steps:**
  1. Pass a `StreamOutcome` callback into `create_logged_passthrough_stream`.
  2. Report a failure on an error or idle timeout.
  3. For HalfOpen probes, defer `record_success` until the stream ends cleanly.
- **AC:** a mock sends one SSE chunk, then resets the connection. After `failure_threshold` such requests, the breaker is Open.

### PRX-03 · The breaker error rate is a lifetime ratio, and concurrent opens reset the cooldown · ✅ Done
> The error rate now uses a sliding window of the last `min_requests` outcomes. `transition_to_open` is a compare-and-set under the state write lock.

**Type** fix · **P2** · **M** · `circuit_breaker.rs:~268–283, 359–386`
- **Steps:**
  1. Replace the cumulative u32 counters with a sliding window: a ring buffer of the last N outcomes, or 6 time buckets of 10 s.
  2. Make `transition_to_open` a compare-and-set that runs only when the breaker is not already Open.
- **AC:**
  - 1,000 successes followed by `min_requests` failures above the threshold opens the breaker.
  - 10 concurrent `record_failure` calls set `last_opened_at` once.

### PRX-04 · ✅ Done · A 429 trips the breaker, and upstream `Retry-After` and rate-limit headers are dropped
> `UpstreamError` now carries allowlisted headers, which are forwarded by `into_response` and by the Codex error builder. A 429 with a seconds-form `Retry-After` (capped at 120 s) moves that provider to the back of the failover queue for that long; breaker counts are unchanged. `Retry-After` is parsed in both seconds and HTTP-date form (`parse_retry_after`). The failover queue shows a "Rate limited · Ns" badge from `get_rate_limit_cooldowns` (polled every 5 s while failover is on).

**Type** fix · **P1** · **M** · `forwarder.rs:~2236–2252, 2570`; `error.rs:~82–112`
- **Steps:**
  1. Add allowlisted `headers` to `UpstreamError`: `retry-after`, `x-should-retry`, `anthropic-ratelimit-*`, `x-ratelimit-*`, `request-id`, `x-request-id`.
  2. Forward them in `into_response`.
  3. Treat a 429 as a per-provider cooldown for the `Retry-After` duration (capped at 120 s), not as a breaker failure.
  4. Show the cooldown in the UI (PRX-F4).
- **AC:** an upstream 429 with `retry-after: 7` reaches the client with the header, breaker counts are unchanged, and the next request skips that provider for 7 s.

### PRX-05 · ✅ Done · Hop-by-hop and client-identifying request headers are forwarded upstream
**Type** security · **P1** · **S** · `forwarder.rs:~1834–1862, 1983`
- **Problem:** `connection`, `keep-alive`, `te`, `upgrade`, `proxy-connection`, `proxy-authorization`, `x-forwarded-for`, `x-real-ip`, `cookie` and any headers named in `Connection:` all pass through to the upstream. The response side already strips these (`response_processor.rs:~36–47`).
- **Steps:**
  1. Move the stripping into a shared `proxy/headers.rs`.
  2. Apply it to request headers before they are rewritten.
  3. Extend the skip list.
- **AC:** a unit test on the header builder shows none of these headers in `ordered_headers`.

### PRX-06 · ✅ Done · The Gemini `?key=` query is forwarded upstream and logged at INFO
**Type** security · **P1** · **S** · `handlers.rs:~1752`; `gemini_url.rs:~266–279`; `forwarder.rs:~2083`
- **Steps:**
  1. In `merge_queries`, drop `key`, `access_token` and `api_key` from the client query.
  2. Add `redact_url()`.
  3. Use it in every log line that prints a URL. This also absorbs the duplicated redactors in `lib.rs:~95`, `services/webdav.rs:~403` and `services/s3.rs:~232`.
- **AC:** for `GET /v1beta/models?key=abc`, the upstream URL has no `key=abc`, and the logged URL shows `key=***`.

### PRX-07 · Request bodies and SSE payloads are written to logs, and credential headers are not marked sensitive · ✅ Done
> Bodies and SSE payloads are logged only when the new `logProxyBodies` setting is on (toggle under Settings → Advanced → Logs, default off) and the level is debug. Logged bodies are truncated to 2 KB with base64 runs redacted. Auth header values are marked sensitive.

**Type** security · **P2** · **S** · `forwarder.rs:~2084–2091`; `response_processor.rs:~765`; `providers/adapter.rs:~66`
- **Steps:**
  1. Add a separate opt-in setting `log_bodies`, default off.
  2. Truncate logged bodies to about 2 KB and redact base64 images.
  3. Call `hv.set_sensitive(true)` on auth header values.
- **AC:** at debug level with `log_bodies=false`, the logs contain no message content.

### PRX-08 · ✅ Done · The request body limit is not enforced, and decompression is uncapped (zip bomb)
**Type** security · **P1** · **S** · `server.rs:~368`; `handlers.rs:~164, 649–684, 705, 795, 910, 1736`; `content_encoding.rs:~75–100`
- **Problem:** `DefaultBodyLimit` is enforced only by extractors. The handlers read the raw `Request` with `body.collect()`. zstd/gzip decoding has no output cap.
- **Steps:**
  1. Wrap the body in `http_body_util::Limited`; over the limit, return 413.
  2. Decode with a streaming reader through `Read::take(MAX_DECOMPRESSED)`.
- **AC:** a 201 MB POST returns 413 without being buffered. A 1 MB zstd body that inflates beyond the cap returns 413.

### PRX-09 · ✅ Done · Proxy-generated errors have the wrong status and the wrong protocol shape
> Local errors use one status table (`map_proxy_error_to_status`). They now return a single body that fits all three protocols: Anthropic `type:"error"` plus `error.type`, OpenAI `error.message`/`type`/`code`, and Gemini `error.code`/`status`. That replaced per-app `into_protocol_response` variants. A local credential misconfiguration (`AuthError`) now returns 502. The Codex Responses error shape is unchanged.

**Type** fix · **P2** · **M** · `handlers.rs:~174`; `error.rs:~115–167`; `error_mapper.rs:~19–60`; `adapter.rs:~68`
- **Steps:**
  1. Map invalid JSON to `InvalidRequest` (400).
  2. Add `into_protocol_response(app_type)`: Anthropic clients get `{"type":"error","error":{…}}`, OpenAI clients the OpenAI shape, Gemini clients the Gemini shape.
  3. Keep a single status table.
  4. Map a local credential misconfiguration to 502, not 401, so Claude Code doesn't force a re-login.
- **AC:** snapshot tests for every error variant × protocol.

### PRX-10 · ✅ Done · On the hyper path, streaming requests wait for headers using the non-streaming timeout
**Type** fix · **P2** · **S** · `forwarder.rs:~2095–2166`
- **Steps:** compute `header_timeout` once from `request_is_streaming` and use it on both the hyper and reqwest branches.
- **AC:** with first-byte timeout = 5 s, a mock that never sends headers fails over after about 5 s.

### PRX-11 · ✅ Done · The raw-write fallback can send a non-idempotent POST twice
**Type** fix · **P1** · **S** · `hyper_client.rs:~270–292, 417–426, 697`
- **Steps:** return a typed failure stage (`Connect | Tls | Write | Read`) and fall back only on `Connect` or `Tls`.
- **AC:** a mock that accepts the body and then returns garbage sees exactly one request.

### PRX-12 · Three different TLS trust stores across the upstream paths · ✅ Done
> `shared_tls_config()` (webpki plus native roots, with an explicit ring provider) is used by reqwest (`use_preconfigured_tls`, ALPN h2/http1.1), by the hyper connector (`with_tls_config`) and by the raw CONNECT tunnel. Checked live: an HTTPS request through a MITM egress proxy whose CA is only in the native store gets 200 over HTTP/2.

**Type** security/fix · **P2** · **S** · `hyper_client.rs:~62–66, 564–577`; `Cargo.toml:42`
- **Steps:**
  1. Build one shared `rustls::ClientConfig` (webpki roots plus native roots).
  2. Use it on all three paths: `use_preconfigured_tls` for reqwest and `with_tls_config` for the hyper connector.
- **AC:** with a custom root in the native store, all three paths succeed. This matters for corporate MITM CAs.

### PRX-13 · ✅ Done · The raw path has no connection pooling and no connect timeout
> A 10 s timeout now covers TCP connect, the CONNECT tunnel and the TLS handshake on the raw path, and the hyper connector has the same connect timeout. Timeouts are classified as pre-send failures, so failover applies. The raw path now keeps a per-(scheme, host, port, proxy) pool of up to 4 idle `http1::SendRequest` handles (60 s idle limit). A `RawWriter` swaps hyper's placeholder request bytes for the real, case-preserved request bytes on every send, so a connection carries sequential requests. A connection is only picked when `is_ready()` (previous body fully read). If `try_send_request` hands the request back unsent, the next connection is tried; once bytes are written, errors are never retried. Tests: 50 sequential requests use fewer than 5 connections with header casing intact; 12 concurrent requests each get their own response; a server that closes after every response never fails a request.

**Type** perf · **P2** · **M** · `hyper_client.rs:~395–415`
- **Steps:**
  1. Keep a small per-(host, port, proxy) pool of `http1::SendRequest` handles, reused only after the response has been fully consumed.
  2. Apply a 10 s timeout to connect plus TLS.
- **AC:** 50 sequential requests to one host perform fewer than 5 TLS handshakes, and a blackholed IP fails within 10 s.

### PRX-14 · ✅ Done · Inconsistent egress, IPv6 loopback detection, a URL-truncation panic, and CONNECT parsing
**Type** fix · **P2** · **S**
- **Problems:**
  - The hyper path ignores the system proxy while reqwest follows `HTTP(S)_PROXY`.
  - `http_client.rs:~300` doesn't strip the brackets from `[::1]`.
  - `http_client.rs:~329` (`&url[..20]`) panics on a char boundary.
  - `hyper_client.rs:~524` uses `contains(" 200 ")`, which rejects `HTTP/1.1 200\r\n`.
- **Steps:**
  1. Resolve one effective proxy (explicit setting, else environment with `NO_PROXY`) and use it on both paths.
  2. Trim the brackets before the loopback check.
  3. Truncate by chars, not bytes.
  4. Parse the CONNECT status as a number.
- **AC:** one unit test per case.

### PRX-15 · Auth refreshes use the 600 s global client, and Copilot endpoint failures are not cached · ✅ Done
> `AUTH_REQUEST_TIMEOUT` (15 s) on every OAuth/Copilot request; a failed `/copilot_internal/user` endpoint lookup is remembered for 60 s (`endpoint_failures`) and the default endpoint is used meanwhile.
**Type** fix · **P2** · **S** · `http_client.rs:~218`; `codex_oauth_auth.rs:~463`; `copilot_auth.rs:~993–1031, 1337`
- **Steps:**
  1. Add an `http_client::auth_client()` with a 15 s total timeout.
  2. Cache a Copilot endpoint failure for 60 s and use the default endpoint in the meantime.
- **AC:** with GitHub blackholed, the first proxy request starts within about 15 s and later ones start immediately.

### PRX-16 · ✅ Done · OAuth token stores are not durable (risk of losing a rotated refresh token)
**Type** fix · **P2** · **S** · `codex_oauth_auth.rs:~808–832`; `copilot_auth.rs:~1245–1290`
- **Steps:** replace the hand-rolled write+rename (which also deletes the target before renaming on Windows) with `config::atomic_write_secret`, added in `e5a0977`.
- **AC:** the token file is 0600, and no target is deleted before the rename.

### PRX-17 · Stopping the server leaves keep-alive connections running; no connection timeouts or limits · ✅ Done
> Connections are tracked in a `JoinSet`. Stop sends a `watch` signal, and each connection then calls `graceful_shutdown()`. There is a 3 s drain, after which `abort_all` runs. Other limits: a 30 s peek timeout, `header_read_timeout(30 s)` with `TokioTimer`, and a 256-connection `Semaphore` (excess connections are refused). An e2e test confirms an idle keep-alive connection is closed by `stop()`; it fails on the old code.

**Type** fix · **P2** · **M** · `server.rs:~141–207`
- **Steps:**
  1. Track connections in a `JoinSet` with a `CancellationToken`.
  2. On stop, call `graceful_shutdown()` with a drain deadline.
  3. Wrap `peek` in a timeout.
  4. Set `http1::Builder::timer(..).header_read_timeout(30s)`.
  5. Cap concurrent connections with a `Semaphore` (256).
- **AC:** after `stop()`, an existing keep-alive connection gets EOF, and an idle socket is closed after 30 s.

### PRX-18 · The cache injector breaks Anthropic's TTL ordering and miscounts nested breakpoints · ✅ Done
**Type** fix · **P2** · **S** · `cache_injector.rs:~135–167`
- **Steps:**
  1. Find the caller's maximum TTL and give injected breakpoints that come before it the same TTL.
  2. Count existing breakpoints recursively, including inside `tool_result.content[]`.
- **AC:** with a 1 h breakpoint in the last message, tools and system get `ttl:"1h"`. A nested breakpoint counts toward the limit of 4.

### PRX-19 · The media fallback detects document errors but strips only images · ✅ Done
**Type** fix · **P3** · **S** · `media_sanitizer.rs:~78–85, 224–226`
- **Steps:**
  1. Also strip `document`, `input_file` and `file` blocks, each with its own placeholder text.
  2. Retry only when a strippable block is actually present.
- **AC:** a PDF `document` block plus a 400 "unsupported media" results in one retry without the document.

### PRX-20 · SSE usage collection grows with stream length, and SSE framing rescans the whole buffer · ✅ Done
> The new `take_sse_block_resume(buffer, &mut scanned)` remembers how far it has scanned and searches again only from `scanned - 3` (a delimiter can be split across chunks), which makes framing linear. A test feeds a ~5 MB event in 4 KB chunks well inside the time limit. It's wired into the passthrough logger (every stream), the forwarder's stream validator and all streaming transforms (Claude, Gemini, Codex chat, Responses, Codex↔Anthropic, chat history); golden outputs are unchanged. For memory, `SseUsageCollector` now keeps only the first 8 and the last 56 usage events. Every stream parser reads the model or `message_start` from the first events and cumulative usage from the last ones, so nothing is lost; a 20,000-chunk test confirms memory stays flat. This was done in place of a per-protocol `UsageAccumulator`. Step 3: `strip_sse_field` strips the field name, `:` and one optional space with plain `strip_prefix` calls instead of allocating two `format!` strings per line.

**Type** perf · **P2** · **M** · `handler_config.rs:~47–56`; `response_processor.rs:~397`; `sse.rs:~2–23`
- **Steps:**
  1. Replace the `Vec<Value>` with an incremental per-protocol `UsageAccumulator`.
  2. Keep a scan offset in the SSE buffer.
  3. Use `strip_prefix` on byte literals.
- **AC:** memory stays flat for a 20k-chunk Gemini stream, a 5 MB event arriving in 4 KB chunks is parsed in linear time, and the golden usage outputs are unchanged. Coordinate with REF-13, which unifies the SSE codec.

### PRX-21 · Client aborts are logged incorrectly or not at all · ✅ Done
> When the client disconnects mid-stream, the usage-finish guard marks the collector as aborted. All four streaming usage callbacks then log status 499 (`CLIENT_ABORT_STATUS`) instead of 200, keeping any partial usage. Non-streaming: a `NonStreamingAbortGuard` around the body read logs one 499 row (tokens unknown → 0) when the client disconnects before the upstream response is read. `UsageSummary.abortedRequestCount` (status 499) is shown under the request count on the usage page. A dedicated `client_aborted` column was not added — status 499 already identifies these rows.

**Type** fix/feature · **P2** · **M** · `response_processor.rs:~440–452`; `error.rs:~184`
- **Problem:** a streaming abort is logged as a 200 with partial usage. A non-streaming abort logs nothing, even though the upstream still bills it. `ErrorCategory::ClientAbort` is never used.
- **Steps:**
  1. Add `client_aborted` to `RequestLog` and use status 499.
  2. Log non-streaming aborts too, with input tokens estimated or marked unknown.
  3. Show abort counts on the usage page.
- **AC:** killing curl mid-stream produces exactly one 499 row with `is_streaming=1`.

### PRX-22 · ✅ Done · Turning failover off disables every timeout
**Type** fix · **P2** · **S** · `handler_context.rs:~201–279`; `forwarder.rs:~2129`
- **Steps:** separate the timeouts from the failover toggle; with failover off, the idle and first-byte timeouts still apply.
- **AC:** with failover off and idle timeout = 30 s, a stalled stream ends with an SSE error after 30 s.

### PRX-23 · Dead code and the gateway token comparison · ✅ Done
> Removed `health.rs`, `categorize_error` and `update_proxy`; the gateway token is compared in constant time. `StreamIdleTimeout` stays because error mapping still uses it.

**Type** refactor/security · **P3** · **S**
- Remove the placeholder `health.rs`, plus `categorize_error`, `StreamIdleTimeout`, the `_streaming_idle_timeout` parameter (`forwarder.rs:~210`) and `update_proxy` (`http_client.rs:~149–183`, which duplicates `apply_proxy`).
- Claude Desktop gateway (`handlers.rs:~256–280`): cache the token instead of reading it from the DB on every request, and compare it in constant time (`subtle`). This overlaps with SEC-02.

---

## Feature tickets from this area

### PRX-F1 · ✅ Done · Rule-based model routing
**P2 · L.** Replace the `contains("haiku"|"opus"|…)` mapping in `model_mapper.rs:~69–112` with ordered rules per provider: `{ match: glob|regex, target_model, provider_override?, strip_1m? }`. Add a rule-editor UI and show in each request log row which rule matched.
> Rules live in `meta.modelRoutingRules` (`proxy/model_routing.rs`): evaluated in order, case-insensitive, against the model with `[1m]` removed; the first enabled match wins, otherwise the env mapping in `model_mapper.rs` runs unchanged (kept as the fallback rather than replaced). `providerOverride` moves the target provider to the head of the failover chain in `RequestContext::new`, and the overriding rule's target model is applied there. Rules are validated (empty/long pattern, bad regex, no action, duplicate id, unknown/self provider, max 50) by `validate_model_routing_rules` and again when a provider is saved. The editor (with a "test a model" preview) is in the Claude/Codex/Grok Build provider form; the usage log stores the matched rule in `proxy_request_logs.routing_rule` (migration v21→v22) and shows it under the model. Gemini is not covered (its model is in the URL). Unit tests for matching/validation plus E2E tests in `proxy/e2e_features_tests.rs`.

### PRX-F2 · ✅ Done · Active health probes
**P2 · M · uses PRX-01/03.** Fill in `health.rs` with periodic cheap probes (`/v1/models`, or a `max_tokens:1` request) for providers whose breaker is Open or HalfOpen. Recovery then no longer spends a real user request as the probe. Show the probe history.
> `proxy/health_probe.rs`: opt-in (off by default, `health_probe_config` setting), only for taken-over apps and only for providers whose breaker is Open/HalfOpen. The probe is an authenticated `GET …/models` (never a prompt; there is no `max_tokens:1` fallback); managed OAuth accounts (Copilot, Codex OAuth, Google OAuth) are skipped. Rate limits: one probe per provider per interval (60 s–1 h), at most 2 per 15 s tick, manual "probe now" once per 30 s. A 2xx moves Open → HalfOpen early and counts towards closing HalfOpen; a failure re-opens HalfOpen; 404/405 is inconclusive and leaves the breaker alone. History (last 200) is shown under Settings → Proxy → Diagnostics.

### PRX-F3 · ✅ Done · Request inspector and replay
**P3 · L.** Keep a ring buffer of the last N redacted request/response pairs, after header rewrite, model mapping, rectifier and cache injection, together with upstream status and headers. Add "Replay against provider X". This builds on the `[CacheTrace]` hashes (`forwarder.rs:~3390`).
> `proxy/inspector.rs`: the last 50 upstream attempts, captured in `forward()` just before sending. Auth/secret headers and credential query parameters are always redacted; bodies (outbound request, error response) are kept only when "Log proxy request content" is on, and without them an entry cannot be replayed. Replay (`replay_inspector_entry`, refused unless `confirmed`) re-sends the stored client request to the local proxy with a per-server secret header that pins the chosen provider in `RequestContext::new`, so it takes the normal handler → forwarder path; the header is stripped before upstream. Claude Desktop and additive apps are not replayable. The `[CacheTrace]` hashes are not shown.

### PRX-F4 · ✅ Done · Live breaker and cooldown dashboard
**P2 · M.** Expose `get_circuit_breaker_stats` (`provider_router.rs:~217`, currently dead code) as a command. Show the per-provider windowed error rate, HalfOpen permit occupancy, 429 cooldowns from PRX-04, and a manual reset button.
> `get_circuit_breaker_stats` now returns the running breaker's stats; `get_breaker_dashboard` returns per-provider snapshots (state, sliding-window error rate, HalfOpen permits, seconds until HalfOpen, 429 cooldown, traffic latency EWMA). The table sits under each app's failover tab, polls every 3 s while the proxy runs, and has Reset (breaker + cooldown, via `reset_circuit_breaker` + `clear_rate_limit_cooldown`) and "probe now" buttons.
