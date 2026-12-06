# PROXYCORE — Proxy core (forwarding, retry/failover, server, logging)

Reviewed tickets selected for the next phase. Each ticket was drafted by an area auditor, then checked by two independent adversarial skeptics against the code at commit `c06bf59`, then ruled on and amended by a design reviewer. **Review notes** override the original proposal wherever they disagree.

| Ticket | Batch | Type | Priority | Effort | Title |
|---|---|---|---|---|---|
| [PROXYCORE-01](#proxycore-01) | B01 (wave 1) | fix | P1 | M | Release circuit-breaker HalfOpen permits through an RAII guard so cancelled requests cannot wedge a provider |
| [PROXYCORE-02](#proxycore-02) | B01 (wave 1) | fix | P1 | M | Apply the first-byte timeout to the hyper path's header wait and bound the error/validate body reads in forward() |
| [PROXYCORE-03](#proxycore-03) | B02 (wave 1) | fix | P1 | S | Stop replaying a request through the hyper-util fallback after the raw request was written |
| [PROXYCORE-05](#proxycore-05) | B02 (wave 1) | fix | P1 | S | Fix the char-boundary panic and userinfo leak in mask_url's fallback |
| [PROXYCORE-06](#proxycore-06) | B02 (wave 1) | fix | P2 | S | Enforce the request body size limit and return 400 for malformed request JSON |
| [PROXYCORE-07](#proxycore-07) | B02 (wave 1) | security | P2 | S | Cap decompressed body size in content_encoding |
| [PROXYCORE-11](#proxycore-11) | B02 (wave 1) | fix | P2 | M | Shut down client connections on ProxyServer::stop and enable header-read and peek timeouts |
| [PROXYCORE-12](#proxycore-12) | B01 (wave 1) | refactor | P2 | M | Deduplicate success and client-error bookkeeping in forward_with_retry_inner |
| [PROXYCORE-15](#proxycore-15) | B21 (wave 2) | fix | P1 | M | Make the "enable logging" switch take effect at runtime, honour it for failed requests, and bound stored error text |
| [PROXYCORE-16](#proxycore-16) | B21 (wave 2) | test | P2 | M | Add an end-to-end proxy test harness with a mock upstream (core scenarios) |
| [PROXYCORE-18](#proxycore-18) | B01 (wave 1) | fix | P2 | S | Make failover hot-switches a no-op when the target is already current or a newer switch happened |

---

<a id="proxycore-01"></a>

### PROXYCORE-01: Release circuit-breaker HalfOpen permits through an RAII guard so cancelled requests cannot wedge a provider
- **Type**: fix
- **Priority**: P1
- **Effort**: M
- **Files**: `src-tauri/src/proxy/circuit_breaker.rs`, `src-tauri/src/proxy/provider_router.rs`, `src-tauri/src/proxy/forwarder.rs`
- **Problem**:
  - **The permit is a bare counter.** `allow_half_open_probe` (`circuit_breaker.rs:315-333`) does `half_open_requests.fetch_add(1)` with a maximum of 1. The only release is an explicit `release_half_open_permit()` (`:339`), called from `record_success`/`record_failure` (`:203`, `:230`) or from `ProviderRouter::release_permit_neutral` (`provider_router.rs:182-194`).
  - **The permit is held across a long await.** The forwarder takes it at `forwarder.rs:435-443` and then awaits `self.forward(..)` (`:479-490`), which can last for the header wait plus the body buffer.
  - **A client cancel drops the future without a release.** The handler awaits `forward_with_retry` inline (`handlers.rs:195-206`). The server runs `http1::Builder::new().preserve_header_case(true).serve_connection(..)` (`server.rs:194-197`) with hyper's default `half_close = false`. When the client disconnects mid-request (for example, Esc in Claude Code), hyper detects the EOF and drops the service future. No release call runs, so the permit leaks.
  - **The leaked permit never expires.** `transition_to_half_open` (`:367-377`) resets the counter only when the breaker comes from Open. The provider stays HalfOpen with the counter at 1:
    - `is_available()` reports it as available (`:138`), so the router keeps selecting it;
    - `allow_request` denies it forever, so the forwarder silently skips it (`forwarder.rs:445-447`);
    - only a manual reset or an app restart recovers it.
    - If every queued provider is wedged this way, the user gets `NoAvailableProvider` (`forwarder.rs:1069-1083`).
  - **Scope.** This affects failover with 2 or more queued providers only (`forwarder.rs:412`).
  - **The explicit release sites have their own cancellation window.** `ProviderRouter::record_result` awaits `db.get_proxy_config_for_app` and `get_or_create_circuit_breaker` (`provider_router.rs:126-148`) before releasing. `record_success`/`record_failure` also await `state.read()`/`config.read()` before releasing.
- **Proposed solution**:
  1. In `circuit_breaker.rs`, add `pub struct HalfOpenPermit { counter: Arc<AtomicU32>, armed: bool }`.
     - The counter is the breaker's existing `half_open_requests` Arc.
     - Move the CAS loop out of `release_half_open_permit` into a private `fn release_counter(&AtomicU32)`.
     - Add `pub fn release(mut self)`, which is sync and disarms the guard.
     - Add `impl Drop`, which releases if still armed. Do not implement `Clone`.
  2. Change `AllowResult` to `{ allowed: bool, permit: Option<HalfOpenPermit> }`.
     - It is no longer `Copy`.
     - Add `fn used_half_open_permit(&self) -> bool { self.permit.is_some() }`.
     - `allow_half_open_probe` returns the permit.
  3. Replace every `used_half_open_permit: bool` parameter with `permit: Option<HalfOpenPermit>`. This covers:
     - `CircuitBreaker::record_success` and `record_failure`;
     - `ProviderRouter::record_result` and `release_permit_neutral`;
     - the forwarder helpers `record_success_result` and `handle_rectifier_retry_failure`.

     Inside `record_success`/`record_failure`, call `permit.release()` exactly where `release_half_open_permit()` is called today, so release still happens before the state transition. Because the permit is moved into these futures, a drop at any await point releases it through `Drop`.
  4. In `forward_with_retry_inner`, keep `let mut permit: Option<HalfOpenPermit>` per attempt and pass `permit.take()` into each existing record/release call. Every `continue`, `return` or future drop then releases exactly once.
  5. Delete `CircuitBreaker::release_half_open_permit` if it has no callers left, so clippy stays clean.
  6. Do **not** add the time-based stale-permit reclaim from the original proposal.
- **Acceptance criteria**:
  - Dropping a `forward_with_retry` future while a HalfOpen probe is in flight leaves the provider probe-able: `router.allow_provider_request(P1).allowed == true`.
  - Every acquired permit is released exactly once on every path: success, retryable failure, non-retryable failure, rectifier retry, early return and drop. The counter never stays above 0 once the request future is gone.
  - There is still at most one concurrent HalfOpen probe per breaker.
  - `grep -n "used_half_open_permit: bool" src-tauri/src/proxy/{circuit_breaker,provider_router,forwarder}.rs` returns nothing.
  - All existing tests pass after a mechanical call-site update (`record_result(.., false, ..)` becomes `None`). clippy is clean.
- **Test plan**:
  - `circuit_breaker.rs` tests:
    - `half_open_permit_released_on_drop`
    - `half_open_permit_explicit_release_then_drop_releases_once`
    - `half_open_failure_with_permit_transitions_to_open`
  - `provider_router.rs` tests. Reuse the fixture of `test_release_permit_neutral_frees_half_open_slot`: `TempHome` + `#[serial]`, and `update_circuit_breaker_config` with threshold 1 and timeout 0.
    - `dropped_permit_frees_half_open_slot`
    - `record_result_future_dropped_before_poll_frees_slot`: build the `record_result(.., Some(permit), ..)` future, drop it unpolled, and assert `allow_provider_request(..).allowed`.
  - `forwarder.rs` test `cancelled_half_open_probe_releases_permit`:
    - Add a test helper `test_forwarder_with_db(db, non_streaming, first_byte, max_attempts)`, because the existing `test_forwarder` (`forwarder.rs:3492`) hides its DB.
    - Seed two Claude providers. Set P1's `settings_config.env.ANTHROPIC_BASE_URL` to a loopback `tokio::net::TcpListener` that accepts and never replies. Add a failover queue and set `auto_failover_enabled`.
    - Set breaker threshold 1 and timeout 0 **before** the first breaker is created, because config is read once in `get_or_create_circuit_breaker`.
    - Trip P1 with one `record_result(P1, None, false, ..)`.
    - Run `tokio::time::timeout(300ms, fwd.forward_with_retry(.. vec![P1, P2] ..))` and expect `Elapsed`.
    - Assert `router.allow_provider_request(P1).allowed`.
    - Use `TempHome` + `#[serial]`.
  - Command: `cargo test --lib -- proxy::circuit_breaker proxy::provider_router proxy::forwarder`
- **Risks / compat**: All signature changes are crate-internal. The release-vs-transition ordering is unchanged. No persisted data changes.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the leak path: client EOF drops the inline `forward_with_retry` future.
  - Changes from the original:
    - **Removed "disarm right before `record_result`".** It leaves a cancellation window, because `record_result` awaits the DB and a lock before it releases. The permit is now moved *into* the release point instead.
    - **Dropped the `max(timeout, 600s)` stale-reclaim.** A legitimate probe can last up to about 2400s (UI caps `nonStreamingTimeout` at 1200 for both the header and body phases), so that threshold would break the one-probe guarantee. The guard also covers panics, because `panic = "unwind"` drops it.
    - **Corrected facts:** the server builder is at `server.rs:194-197`, and `half_close` is simply the default. There *is* an existing neutral-release test (`provider_router.rs:473`), so the claim of "no release test" was wrong.
  - Pitfalls for the implementer:
    - `record_success_result` spawns a task for non-HalfOpen successes. A HalfOpen success must stay awaited inline, with the permit moved in.
    - Never hold the permit in a struct that outlives the attempt.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B01 `proxy-retry` (wave 1)

<a id="proxycore-02"></a>

### PROXYCORE-02: Apply the first-byte timeout to the hyper path's header wait and bound the error/validate body reads in forward()
- **Type**: fix
- **Priority**: P1
- **Effort**: M
- **Files**: `src-tauri/src/proxy/forwarder.rs`
- **Problem**:
  1. **The hyper path waits 600s for headers on streaming requests.** Claude and `anthropic`-format providers take the hyper path (`should_preserve_exact_header_case`, `forwarder.rs:3141-3156`), which is the main Claude Code path. That path waits for response headers with `timeout = non_streaming_timeout || 600s` (`:2095-2099`), passed at `:2162-2171`, even for streaming requests. The reqwest branch already uses `streaming_first_byte_timeout` for the header wait (`:2137-2150`).

     A hung upstream therefore blocks failover for 600s instead of the configured first-byte timeout (default 60s).
  2. **Error bodies are read with no time or size bound.** `let raw = response.bytes().await?;` (`:2212`) has no timeout and no cap.
     - For `ProxyResponse::Hyper`, `bytes()` is a plain `collect()` (`hyper_client.rs:161-167`), and the hyper timeout covers only the header phase (`hyper_client.rs:273-278`).
     - For reqwest streaming requests the per-request timeout is 24h (`:2126-2129`).
     - So an upstream that sends `500` headers and then stalls the body hangs the request.
  3. **Two validate paths are unbounded for streaming requests that got JSON back.** `validate_codex_anthropic_success_response` (`:2272`) and `validate_responses_success_response` (`:2297`) read the remainder unbounded on the streaming+JSON branch (`:2185-2197`), where `prime_streaming_response` consumed only the first chunk.
- **Proposed solution**:
  - Compute once, before the branch: `let header_timeout = if request_is_streaming && !self.streaming_first_byte_timeout.is_zero() { self.streaming_first_byte_timeout } else { timeout };`. Use it in the reqwest branch (replacing the inline computation) and pass it to `hyper_client::send_request` on the hyper branch.
  - Add `async fn read_body_bounded(response: ProxyResponse, deadline: Duration, max_bytes: usize) -> Result<(Bytes, BodyReadOutcome), ProxyError>`.
    - `BodyReadOutcome` is `Complete`, `Truncated` or `TimedOut`.
    - It reads frames from `bytes_stream()` against a single deadline (`tokio::time::timeout_at`) and stops once `max_bytes` is reached.
  - **Error-status bodies (`:2212`):** `deadline = timeout` (the non-streaming timeout, or 600s when it is 0) and `max_bytes = 1 MiB`.
    - On `Truncated` or `TimedOut`, keep the bytes read so far, append the marker `"…[truncated]"`, and still return `ProxyError::UpstreamError { status, body }`.
    - This keeps status-based failover categorisation (`categorize_proxy_error`, `:2537`) intact.
  - **Validate paths (`:2272`, `:2297`):** `deadline = timeout` and `max_bytes = 64 MiB`. `TimedOut` returns `ProxyError::Timeout`, and `Truncated` returns `ProxyError::ForwardFailed("response body exceeds limit")`.
- **Acceptance criteria**:
  - A streaming request to a Claude provider whose upstream never sends headers fails with `ProxyError::Timeout` after about `streaming_first_byte_timeout`. This holds for both the raw path (with `OriginalHeaderCases` in extensions) and the hyper-util fallback path.
  - An upstream that sends error headers and then stalls produces `UpstreamError { status }` within the body deadline.
  - Error bodies larger than 1 MiB are truncated, and the stored body is at most 1 MiB plus the marker.
  - With failover disabled, timeouts are 0 and behaviour stays at the 600s default.
- **Test plan**:
  - In `forwarder.rs` tests, use `test_forwarder(non_streaming, first_byte)`. Sub-second `Duration`s work. Add a loopback `TcpListener` mock, a Claude provider with `ANTHROPIC_BASE_URL=http://127.0.0.1:<port>`, and `"stream": true` in the body. Use a single provider, so the breaker is bypassed.
  - Tests:
    - `hyper_fallback_streaming_header_wait_uses_first_byte_timeout`: non_streaming=30s, first_byte=200ms, the mock accepts and stays silent. Assert `Timeout` in under 2s.
    - `hyper_raw_streaming_header_wait_uses_first_byte_timeout`: same setup, plus `OriginalHeaderCases::from_raw_bytes(b"POST / HTTP/1.1\r\nHost: x\r\n\r\n")` in extensions.
    - `error_body_stall_returns_upstream_error_within_deadline`: non_streaming=300ms. The mock writes `HTTP/1.1 500 Internal Server Error\r\nContent-Length: 100\r\n\r\n` and stalls. Assert `UpstreamError { status: 500, .. }` in under 2s.
    - `error_body_is_size_capped`: the mock sends a 2 MiB error body. Assert `body.len() <= 1 MiB + marker`.
  - Command: `cargo test --lib -- proxy::forwarder`
- **Risks / compat**:
  - On the hyper path the header timeout also covers connect, TLS, CONNECT tunnelling and the request-body upload. A very large upload on a slow link can now hit the first-byte timeout (default 60s). The reqwest branch already behaves this way, and it is the documented meaning of the setting.
  - A truncated JSON error body becomes non-JSON and is wrapped as a string by `ProxyError::into_response` (`error.rs:90-102`). That is acceptable.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the issue.
  - Changes from the original:
    - A stalled or oversized *error* body now still yields `UpstreamError` with the known status, instead of a generic error. This preserves 4xx/5xx failover semantics.
    - The 64 MiB validate cap does **not** bound memory for non-streaming requests. Those bodies are already fully buffered at `:2250` in `prepare_success_response_for_failover` and are `Buffered` by the time validation runs, so do not claim otherwise.
    - Added a raw-path test, because the raw and fallback paths are separate code.
  - Coordinate with PROXYCORE-03, which edits `hyper_client::send_request` timeouts. Pass `header_timeout` into whichever signature exists when you land.
  - Do not change `response_processor` timeouts here; that belongs to the FEUX/PROXYXFORM areas.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B01 `proxy-retry` (wave 1)

<a id="proxycore-03"></a>

### PROXYCORE-03: Stop replaying a request through the hyper-util fallback after the raw request was written
- **Type**: fix
- **Priority**: P1
- **Effort**: S
- **Files**: `src-tauri/src/proxy/hyper_client.rs`
- **Problem**: In `hyper_client.rs:280-291`, any `Err` from `send_raw_request` falls through to the hyper-util client when no upstream proxy is configured:
  ```rust
  match result {
      Ok(resp) => return Ok(resp),
      Err(e) => {
          if proxy_url.is_some() { return Err(e); }
          log::warn!("[HyperClient] Raw write failed, falling back to hyper-util: {e}");
  ```
  - **Errors after the request is on the wire also fall through.** That includes `"Write failed"`/`"Flush failed"` (`:415-435`) and the `do_hyper_response` handshake/parse errors (`:675-699`).
  - **The usual retry justification does not apply.** The raw path opens a fresh TCP connection every time (`:396-404`), so "stale pooled connection, retry is safe" is not true here. An upstream that read the whole POST and then reset the connection can receive and bill it twice.
  - **Latency can roughly double.** The fallback starts a fresh full `timeout` (`:303-306`).
  - **There is no connect timeout.** `TcpStream::connect` has none (`:399-403`).
  - **There is no HTTP/2 reason for the fallback.** Both the raw path and the fallback client are HTTP/1-only (`hyper_client.rs:62-66` `enable_http1()`).
- **Proposed solution**:
  - Change `send_raw_request` to return `Result<ProxyResponse, RawSendError>`, with `struct RawSendError { stage: RawStage, error: ProxyError }` and `enum RawStage { BeforeWrite, AfterWrite }`.
    - **BeforeWrite:** URI without a host (`:384-386`), CONNECT-tunnel errors, TCP connect error or timeout, invalid server name (`:408-409`), TLS handshake.
    - **AfterWrite:** write, flush, handshake or response-parse errors. A partial write is conservatively treated as written.
  - Add the pure fn `fn raw_error_allows_fallback(stage: RawStage, upstream_proxy_configured: bool) -> bool`. It returns `stage == BeforeWrite && !upstream_proxy_configured`. Only those errors fall back; `AfterWrite` errors return their `ProxyError` (`ForwardFailed`) so the forwarder's normal failover applies.
  - Wrap `TcpStream::connect` in `tokio::time::timeout(Duration::from_secs(30), ..)`, matching reqwest's `connect_timeout` at `http_client.rs:219`.
  - Measure `let started = Instant::now()` before the raw attempt. Give the fallback `timeout.saturating_sub(started.elapsed())`, and return `ProxyError::Timeout` when that is zero.
- **Acceptance criteria**:
  - When the upstream reads the full request and closes without responding, exactly one request reaches it.
  - Errors before any byte is written still fall back when no upstream proxy is set.
  - Total wall time of `send_request` is at most the configured timeout plus scheduling slack.
- **Test plan**:
  - In `hyper_client.rs` tests, add `no_replay_after_request_written`:
    - A `tokio::net::TcpListener` mock loops over `accept()`. For each connection it reads until `\r\n\r\n` plus the `Content-Length` body, increments an `Arc<AtomicUsize>` **before** dropping the socket, and then drops it.
    - Call `send_request(uri "http://127.0.0.1:<port>/v1/messages", POST, headers with content-type, extensions with OriginalHeaderCases::from_raw_bytes(..), body, 5s, None)`.
    - Assert `Err` and `count == 1`. Today the count is 2.
  - Pure tests:
    - `raw_before_write_errors_allow_fallback`
    - `raw_after_write_errors_do_not_fallback`
    - `raw_errors_never_fallback_with_upstream_proxy`
  - Command: `cargo test --lib -- proxy::hyper_client`
- **Risks / compat**:
  - Flaky upstreams that previously "worked" through the silent second send now surface an error and go through normal failover. That is intended.
  - With a single provider and failover off, the user now sees the error instead of a hidden retry.
- **Depends on**: none
- **Review notes**:
  - Confirmed by skeptic 1. Correction: reqwest's `connect_timeout` is at `http_client.rs:219`.
  - The stages were simplified from Connect/Tls/Write/Response to BeforeWrite/AfterWrite, and pre-connect errors are explicitly included in BeforeWrite.
  - The TLS-stage fallback has little value, because the fallback client trusts webpki roots only while the raw path also trusts native roots. Keep it for compatibility, but it is not an acceptance target.
  - Coordinate with PROXYCORE-02, which changes which timeout value is passed in.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B02 `proxy-server` (wave 1)

<a id="proxycore-05"></a>

### PROXYCORE-05: Fix the char-boundary panic and userinfo leak in mask_url's fallback
- **Type**: fix
- **Priority**: P1
- **Effort**: S
- **Files**: `src-tauri/src/proxy/http_client.rs`
- **Problem**:
  - When `url::Url::parse` fails, `mask_url` byte-slices the input (`http_client.rs:329-333`):
    ```rust
    } else {
        if url.len() > 20 {
            format!("{}...", &url[..20])
    ```
  - A non-ASCII input whose byte 20 is not a char boundary panics. Example: `代理服务器地址127.0.0.1:7890`, which has 7 CJK chars (21 bytes) before the ASCII part.
  - **How it is reached.** `set_global_proxy_url`, a **sync** Tauri command (`commands/global_proxy.rs:35`), calls `validate_proxy`, then `build_client`, then `Url::parse(url).map_err(|e| format!(.., mask_url(url), e))` (`http_client.rs:232-233`). That closure runs at every log level, and the frontend does not validate the format.
  - **Impact.** Sync commands run on the main thread and `panic = "unwind"` (`Cargo.toml`). The user gets a panic instead of an `Err`, and the panic may take down the app.
  - **Secondary issue.** For ASCII typos such as `http//user:pass@host`, the first 20 bytes print the password. Impact is low, because the error goes back to the same user.
- **Proposed solution**: In the fallback branch:
  - strip everything up to and including the last `@`;
  - truncate by chars with `s.chars().take(20).collect::<String>()`, adding `...` when truncated;
  - never byte-slice.
- **Acceptance criteria**:
  - `mask_url` never panics for any UTF-8 input.
  - The output never contains the userinfo, i.e. the text before the last `@`.
- **Test plan**:
  - `http_client.rs` tests:
    - `mask_url_non_ascii_invalid_does_not_panic`: inputs `"代理服务器地址错误错误错误"` and `"代理服务器地址127.0.0.1:7890"`.
    - `mask_url_unparsable_with_userinfo_hides_password`: input `"http//user:secretpw@host:1"`; assert no `secretpw`.
    - A loop over multibyte strings of lengths 15-30 bytes, asserting no panic.
  - Command: `cargo test --lib -- proxy::http_client`
- **Risks / compat**: None. The output is display-only.
- **Depends on**: none
- **Review notes**:
  - Confirmed by both reviewers. The fix and tests are unchanged.
  - Line numbers corrected to `:329-333`.
  - Priority raised to P1: it is a panic on a main-thread sync command, reachable by a user typing non-ASCII text into a settings field, and the fix is trivial.
  - Land before PROXYCORE-04, which reuses this fallback.
- **Verdict**: ACCEPT
- **Batch**: B02 `proxy-server` (wave 1)

<a id="proxycore-06"></a>

### PROXYCORE-06: Enforce the request body size limit and return 400 for malformed request JSON
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: `src-tauri/src/proxy/handlers.rs`, `src-tauri/src/proxy/server.rs`, `src-tauri/src/proxy/error.rs`, `src-tauri/src/proxy/error_mapper.rs`, `src-tauri/src/proxy/forwarder.rs`
- **Problem**:
  - **The configured limit is never applied.** `server.rs:368` installs `.layer(DefaultBodyLimit::max(200 * 1024 * 1024))`. In axum-core 0.4.5 that layer only inserts an extension (`default_body_limit.rs:196-199`). The limit is applied only by the `Bytes`/`Json`/`String` extractors through `with_limited_body`, and the `Request` extractor returns the request untouched.
  - **Every handler collects the raw body unbounded.** The five sites are `handlers.rs:169-175`, `:701-708`, `:791-798`, `:906-913` and `:1732-1743`:
    ```rust
    let body_bytes = body.collect().await
        .map_err(|e| ProxyError::Internal(format!("Failed to read request body: {e}")))?.to_bytes();
    let body: Value = serde_json::from_slice(&body_bytes)
        .map_err(|e| ProxyError::Internal(format!("Failed to parse request body: {e}")))?;
    ```
  - **Who can exploit it.** Any client can make the app buffer an arbitrarily large body. That includes LAN clients when the listen address is `0.0.0.0`, which `ProxyPanel.tsx` allows.
  - **Malformed JSON returns 500.** It maps to `ProxyError::Internal` (`error.rs:156-158`) instead of 400 (`InvalidRequest`, `:150`), so clients retry a request that can never succeed.
- **Proposed solution**:
  - In `handlers.rs`, add `pub(crate) const MAX_REQUEST_BODY_BYTES: usize = 200 * 1024 * 1024;` and use it in `server.rs`'s `DefaultBodyLimit`.
  - Add `async fn read_body_limited(body: axum::body::Body, limit: usize) -> Result<Bytes, ProxyError>` using `axum::body::to_bytes(body, limit)`.
    - If `err.into_inner().downcast_ref::<http_body_util::LengthLimitError>()` matches, return `ProxyError::PayloadTooLarge`.
    - Any other read error returns `ProxyError::InvalidRequest("Failed to read request body: ..")`.
  - Add `fn parse_json_body(bytes: &[u8]) -> Result<Value, ProxyError>`, which maps parse errors to `InvalidRequest`.
  - Replace the 5 sites:
    - The Codex sites keep `decode_codex_request_body` between read and parse.
    - Gemini keeps "empty body becomes `Value::Null`" (`:1737-1741`).
  - Add the new variant `ProxyError::PayloadTooLarge` (`#[error("请求体过大")]`) and handle it in each of these matches:
    - `error.rs` `into_response` → 413;
    - `error_mapper::map_proxy_error_to_status` → 413, added **explicitly**, because that match has a `_ => 500` wildcard;
    - `error_mapper::get_error_message`;
    - `handlers.rs` `codex_proxy_error_code` → `"cc_switch_payload_too_large"` (the compiler enforces this one);
    - `forwarder.rs` `categorize_proxy_error` → NonRetryable, if that match is exhaustive.
- **Acceptance criteria**:
  - A body over the limit gets 413 without the whole body being buffered.
  - Invalid JSON gets 400 (`InvalidRequest`).
  - A Gemini GET with an empty body still works.
  - All existing handler tests pass.
- **Test plan**:
  - `handlers.rs` tests:
    - `read_body_limited_rejects_over_limit`: `Body::from(vec![b' '; 1025])` with limit 1024 gives `PayloadTooLarge`.
    - `read_body_limited_ok`
    - `parse_json_body_invalid_is_invalid_request`
  - `error_mapper.rs` test `payload_too_large_maps_to_413`.
  - `error.rs` test `payload_too_large_into_response_is_413`.
  - Command: `cargo test --lib -- proxy::handlers proxy::error_mapper proxy::error`
- **Risks / compat**:
  - Clients that sent invalid JSON now get 400 instead of 500. That is correct.
  - The new enum variant is compiler-checked except where a wildcard arm exists. Grep for `match` on `ProxyError` and add it explicitly.
- **Depends on**: none
- **Review notes**:
  - Confirmed against the axum-core source.
  - Changes from the original:
    - The single `read_json_body -> (Bytes, Value)` helper was split into a limited read and a parse helper, because the Codex paths decompress in between and Gemini needs empty-body-to-Null.
    - Body read errors now map to `InvalidRequest`, not `ForwardFailed`. A broken client upload is not a 502.
    - Flagged the `error_mapper` wildcard.
  - Alternative the implementer may use: `axum::RequestExt::with_limited_body()` before `into_parts()`.
  - If PROXYCORE-07 has landed, map its decompression-limit sentinel error on the Codex request path to `PayloadTooLarge` as well.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B02 `proxy-server` (wave 1)

<a id="proxycore-07"></a>

### PROXYCORE-07: Cap decompressed body size in content_encoding
- **Type**: security
- **Priority**: P2
- **Effort**: S
- **Files**: `src-tauri/src/proxy/content_encoding.rs`, `src-tauri/src/proxy/handlers.rs`
- **Problem**: `decompress_single` (`content_encoding.rs:31-66`) inflates with no output bound:
  - gzip: `read_to_end` at `:33-37`
  - deflate: zlib, then a raw-deflate retry, at `:39-55`
  - brotli: `BrotliDecompress` at `:58`
  - zstd: `zstd::stream::decode_all` at `:63`

  It runs on client request bodies (`decode_codex_request_body`, `handlers.rs:648-685`) and on upstream bodies (`forwarder.rs:2214`, `:2274`, `:2299`; `response_processor.rs:114`). A KB-sized gzip or zstd bomb can expand to many GB and crash the app, taking every proxied CLI session with it.
- **Proposed solution**:
  - Add `pub(crate) const MAX_DECOMPRESSED_BYTES: usize = 256 * 1024 * 1024;`.
  - Add `pub(crate) fn decompress_body_limited(encoding, body, limit) -> Result<Option<Vec<u8>>, io::Error>`. Each stage reads through `Read::take(limit as u64 + 1)` into a `Vec`, and errors if `len > limit`.
  - Use streaming readers:
    - gzip: `flate2::read::GzDecoder` (keep single-member semantics; do not switch to `MultiGzDecoder`)
    - deflate: `ZlibDecoder` / `DeflateDecoder`
    - brotli: `brotli::Decompressor::new(body, 4096)` (exists in brotli 7 and 8)
    - zstd: `zstd::stream::read::Decoder::new(body)?` (multi-frame, like `decode_all`)
  - Deflate: if the zlib attempt hits the limit, return the limit error **immediately**. Do not fall through to the raw-deflate retry, which would inflate the bomb a second time.
  - Return `io::Error::new(ErrorKind::InvalidData, DecompressLimitExceeded { limit })`, where `DecompressLimitExceeded` is a small error type. Callers can then downcast it via `err.get_ref()`.
  - Make `decompress_body` delegate with `MAX_DECOMPRESSED_BYTES`. Stacked encodings apply the cap per stage.
  - Response side: no change is needed. On `Err`, the existing callers already fall back to raw bytes, so memory stays bounded by the compressed size.
  - Request side: `decode_codex_request_body` already maps errors to `InvalidRequest` (400). If PROXYCORE-06 has landed, map the limit error to `PayloadTooLarge` (413) instead.
- **Acceptance criteria**:
  - For each of gzip, deflate (zlib and raw), br and zstd: a payload that inflates past the limit returns `Err` with the limit sentinel. The decoder never buffers more than O(limit).
  - Normal payloads and stacked encodings round-trip unchanged. All existing `content_encoding` tests pass.
- **Test plan**:
  - In `content_encoding.rs` tests, compress `vec![0u8; 4 MiB]` with each codec and call `decompress_body_limited` with limit 1 MiB.
    - `gzip_bomb_is_rejected`
    - `deflate_zlib_bomb_is_rejected_without_raw_retry`: assert the error downcasts to `DecompressLimitExceeded`.
    - `raw_deflate_bomb_is_rejected`
    - `brotli_bomb_is_rejected`
    - `zstd_bomb_is_rejected`
    - `within_limit_roundtrips`
    - `stacked_encoding_limit_applies_per_stage`
  - Command: `cargo test --lib -- proxy::content_encoding`
- **Risks / compat**:
  - Legitimate bodies over 256 MiB decompressed would fail. That is unrealistic for LLM JSON.
  - No new dependencies.
  - DEVEX-05 bumps brotli 7→8, and the `Decompressor` API is the same in both.
- **Depends on**: none
- **Review notes**:
  - Confirmed. Line numbers corrected (brotli `:58`, zstd `:63`).
  - The "peak allocation ≤ limit + one buffer" criterion was replaced: `Vec` doubling can transiently reach about 2× the limit, and no test can measure it.
  - Added the deflate no-retry rule and the sentinel error type, so PROXYCORE-06 can map it to 413.
  - Dropped `forwarder.rs` and `response_processor.rs` from Files. Their existing `Err` fallbacks already behave correctly once `decompress_body` is bounded.
  - Kept a single 256 MiB limit for simplicity. Skeptic 1's 64 MiB request cap is optional.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B02 `proxy-server` (wave 1)

<a id="proxycore-11"></a>

### PROXYCORE-11: Shut down client connections on ProxyServer::stop and enable header-read and peek timeouts
- **Type**: fix
- **Priority**: P2
- **Effort**: M
- **Files**: `src-tauri/src/proxy/server.rs`
- **Problem**:
  - **Connection tasks are never tracked.** Per-connection tasks are fire-and-forget (`server.rs:155-202`), and `stop()` only signals the accept loop (`:225-258`).
    - After "stop", keep-alive connections from CLIs keep being served by the old `ProxyState`. Their stats and logs go to an orphaned state, and disabling the proxy does not stop proxying for connected clients.
    - The per-connection tasks left behind by PROXYCORE-10's race leak the same way.
  - **hyper's header timeout is inert.** No `timer()` is configured, so hyper 1.8.1's default 30s `header_read_timeout` does nothing: `Time::check` returns `None` and only warns.
  - **The peek can wait forever.** `stream.peek(..)` (`:161`) has no timeout, so a connection that never sends a byte pins a task forever.
- **Proposed solution**:
  - Add a `tokio::sync::watch::channel(false)` for connection shutdown. Its sender lives in the accept-loop task.
  - Keep connection tasks in a `tokio::task::JoinSet` owned by the accept loop. Add a select arm `Some(_) = conns.join_next(), if !conns.is_empty() => {}` to reap finished tasks, otherwise the JoinSet keeps finished results forever.
  - Per connection:
    - `let conn = builder.serve_connection(..); tokio::pin!(conn);`
    - `select!` on `conn` vs. `shutdown_rx.changed()`;
    - on a change **or** `Err` (the sender was dropped), call `conn.as_mut().graceful_shutdown()` and then keep awaiting `conn`.
  - On shutdown, the accept loop:
    1. stops accepting;
    2. sends `true` on the watch;
    3. moves the JoinSet into a detached drain task that waits up to `DRAIN_TIMEOUT = 5s` and then calls `abort_all()`;
    4. exits immediately.

     As a result, `stop()` latency is unchanged, and so is the exit path `stop_with_restore_keep_state` (`services/proxy.rs:1339-1346`), which restores Live configs only after `stop()` returns.
  - Builder: `.timer(hyper_util::rt::TokioTimer::new()).header_read_timeout(HEADER_READ_TIMEOUT)` with `HEADER_READ_TIMEOUT = 120s`.
    - In hyper this timer also acts as the **keep-alive idle timeout**.
    - 120s is deliberately longer than reqwest's 90s pool idle (used by Codex) and undici's 4s, so clients always close idle connections first.
  - Wrap `peek` in `tokio::time::timeout(HEADER_READ_TIMEOUT, ..)`, and drop the connection on timeout.
  - Make the timeouts injectable for tests with `ProxyServer::with_timeouts(self, ServerTimeouts { header_read, drain }) -> Self`, used only by tests.
- **Acceptance criteria**:
  - After `stop()`, an idle keep-alive client connection is closed (read returns 0) within 1s.
  - `stop()` returns in about the same time as today, even with an in-flight request.
  - A connection that sends no bytes is closed after the header/peek timeout.
  - Finished connection tasks do not accumulate in the JoinSet.
- **Test plan**:
  - Add a `#[cfg(test)] mod tests` in `server.rs`. Use `ProxyServer::new(ProxyConfig { listen_address: "127.0.0.1".into(), listen_port: 0, ..Default::default() }, Arc::new(Database::memory()?), None)`.
  - Tests:
    - `stop_closes_idle_keepalive_connection`: with a raw `TcpStream`, send `GET /health HTTP/1.1\r\nHost: x\r\n\r\n` and read the response. Call `stop()`, then assert `read()` returns 0 within 2s. This fails today.
    - `silent_connection_is_closed_after_header_timeout`: `header_read = 200ms`. Connect and send nothing. Assert EOF within 2s.
    - `idle_keepalive_closed_after_header_timeout`: `header_read = 200ms`. Send one request, then idle. Assert EOF within 2s. This documents the idle-timeout semantics.
  - Command: `cargo test --lib -- proxy::server`
- **Risks / compat**:
  - Long SSE streams are cut 5s after stop. That is acceptable, because the user asked to stop.
  - `ActiveConnectionGuard` drops correctly on abort, and with PROXYCORE-01 the HalfOpen permits do too.
  - The process-global `set_proxy_port` interacts with other server tests (see "Common facts").
- **Depends on**: none
- **Review notes**:
  - Confirmed by skeptic 2, who also raised four risks. All are addressed:
    1. The header timer doubles as an idle keep-alive timeout, so 120s was chosen deliberately instead of 30s.
    2. A drain awaited inside `stop()` would delay Live restore on app exit, so the drain now runs in the background.
    3. `update_config` holding the server write lock becomes moot once PROXYCORE-09 deletes it, and `stop()` no longer waits for the drain anyway.
    4. A dropped watch sender is treated as shutdown.
  - Added JoinSet reaping, which the original missed.
  - `tokio::time::pause()` is unavailable (no `test-util`), so use injectable timeouts.
  - Line drift corrected: serve_connection is at `:194-197`, peek at `:161`.
  - DEVEX-05 may touch the `tower` import in this file. Rebase trivially.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B02 `proxy-server` (wave 1)

<a id="proxycore-12"></a>

### PROXYCORE-12: Deduplicate success and client-error bookkeeping in forward_with_retry_inner
- **Type**: refactor
- **Priority**: P2
- **Effort**: M
- **Files**: `src-tauri/src/proxy/forwarder.rs`
- **Problem**:
  - `forward_with_retry_inner` spans `forwarder.rs:386-1107`, about 720 lines.
  - **Success epilogue, 4 identical copies:** `:492-543`, `:591-646`, `:737-795`, `:903-955` (`status.success_requests += 1` at 510, 613, 759 and 923). Each copy does:
    - record the breaker result;
    - insert into `current_providers`;
    - update status;
    - conditionally bump `failover_count` and spawn `try_switch`;
    - recompute `success_rate`.
  - **Client-error epilogue, 5 copies:** `:678-699`, `:829-851`, `:855-878`, `:980-999` and `:1040-1062`, each doing neutral permit release, `failed_requests += 1`, `last_error` and `success_rate`. A 6th copy is the tail of the separate helper `handle_rectifier_retry_failure` (`:323-336`).
  - **The `success_rate` recompute appears 9 or more times.**
  - **Why it matters.** PROXYCORE-01 (permit plumbing), PROXYCORE-15 (bounded `last_error`) and PROXYCORE-18 (the `try_switch` argument) each have to touch every copy.
- **Proposed solution**:
  - `fn recompute_success_rate(status: &mut ProxyStatus)`.
  - `async fn on_attempt_success(&self, provider: &Provider, app_type_str: &str, permit: Option<HalfOpenPermit>)`. It covers the breaker record (PROXYCORE-01 semantics: HalfOpen awaited inline, Closed spawned), `current_providers`, status, and the failover switch spawn.
  - `async fn on_client_error(&self, provider: &Provider, app_type_str: &str, permit: Option<HalfOpenPermit>, err: &ProxyError)`. It does neutral release, the status update and `last_error`.
  - Replace all copies, including the tail of `handle_rectifier_retry_failure`.
  - Optional (do not block on it): fold the three rectifier-retry blocks into one helper.
- **Acceptance criteria**:
  - `grep -c "status.success_requests += 1" src-tauri/src/proxy/forwarder.rs` == 1.
  - `grep -c "status.failed_requests += 1" src-tauri/src/proxy/forwarder.rs` ≤ 3: the helper plus the two terminal "all failed" and "none attempted" paths.
  - `grep -c "status.success_requests as f32" src-tauri/src/proxy/forwarder.rs` == 1.
  - All existing forwarder tests (66 today) pass unchanged. clippy is clean.
- **Test plan**:
  - Add `forwarder.rs` tests:
    - `on_attempt_success_updates_status_and_failover_count`: use `test_forwarder`, set `current_provider_id_at_start` to a different id, and assert `failover_count == 1` and `success_requests == 1`. With `app_handle: None`, `try_switch` is a harmless no-op.
    - `on_client_error_counts_failure_and_sets_last_error`
  - Command: `cargo test --lib -- proxy::forwarder`
- **Risks / compat**: Pure refactor with no behaviour change. Keep `ErrorCategory::ClientAbort` in the match at `:1040`.
- **Depends on**: PROXYCORE-01
- **Review notes**:
  - Confirmed by skeptic 2; all line numbers are accurate.
  - Changes from the original:
    - Replaced the brittle "≥250 lines removed" criterion with grep counts. rustfmt keeps each call site at roughly 8-10 lines, so the realistic saving is about 230 lines.
    - Corrected the claim about the 6th copy: it lives in the separate helper `handle_rectifier_retry_failure`.
  - Helpers must take `Option<HalfOpenPermit>` per PROXYCORE-01's design. Land after 01.
  - PROXYCORE-15 and 18 should rebase onto these helpers if this ticket lands first.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B01 `proxy-retry` (wave 1)

<a id="proxycore-15"></a>

### PROXYCORE-15: Make the "enable logging" switch take effect at runtime, honour it for failed requests, and bound stored error text
- **Type**: fix
- **Priority**: P1
- **Effort**: M
- **Files**: `src-tauri/src/proxy/handlers.rs`, `src-tauri/src/proxy/error.rs`, `src-tauri/src/proxy/error_mapper.rs`, `src-tauri/src/proxy/forwarder.rs`, `src-tauri/src/proxy/server.rs`, `src-tauri/src/services/proxy.rs`, `src-tauri/src/commands/proxy.rs`
- **Problem**:
  - **The switch never reaches the running server (missed in the original).**
    - The UI "Enable Logging" switch is rendered only while the proxy runs (`ProxyPanel.tsx:412`, inside the `isRunning` branch). It calls `update_global_proxy_config` (`commands/proxy.rs:104-113`), which **only writes the DB**.
    - The running server reads `state.config.enable_logging` (`response_processor.rs:465-472`, `:566-571`, `:605-611`). That value is refreshed only by `ProxyServer::apply_runtime_config` (`server.rs:373`), and its only caller is the dead `update_config` path (see PROXYCORE-09).
    - Result: toggling logging has **no effect until the proxy restarts**.
  - **Failed requests ignore the switch entirely.** `log_forward_error` (`handlers.rs:2351-2378`) writes to the DB with no `enable_logging` check. It is called from 5 handlers (`:212`, `:737`, `:828`, `:943`, `:1780`).
  - **The stored error message is unbounded.** It comes from `get_error_message(error)`, which embeds the full upstream error body (`error_mapper.rs:69-72`). That body is read without a size bound until PROXYCORE-02 lands.
  - **`last_error` shows escaped Debug output.** `#[error("上游错误 (状态码 {status}): {body:?}")]` (`error.rs:42`) uses Debug formatting. `ProxyStatus.last_error`, which the UI polls, is set to `e.to_string()` at `forwarder.rs:328, 690, 842, 868, 990, 1052` (and `:1023` embeds `{e}`). The result is an escaped `Some("...")` blob, even though a bounded `summarize_proxy_error` already exists (`forwarder.rs:2651`).
- **Proposed solution**:
  1. **Runtime propagation.**
     - Add `ProxyServer::set_runtime_enable_logging(&self, enabled: bool)`, which sets only `state.config.write().await.enable_logging`. Do **not** reuse `apply_runtime_config`, which overwrites the listen fields.
     - Add `ProxyService::update_global_config(&self, config: GlobalProxyConfig) -> Result<(), String>`. It writes the DB as today and then, if a server is running, calls `set_runtime_enable_logging(config.enable_logging)`.
     - The `update_global_proxy_config` command calls this method. The command's name and signature are unchanged.
  2. **Gate failed-request logging.** At the top of `log_forward_error`, return early when `!crate::proxy::response_processor::usage_logging_enabled(state)`, reusing the existing helper.
  3. **Bound the stored message.** Add `fn bounded_error_log_message(error: &ProxyError) -> String`, which truncates `get_error_message` output to 4096 chars (char-safe, with a `…` marker). Use it in `log_forward_error`.
  4. **Fix the `UpstreamError` Display.** Change it to `#[error("上游错误 (状态码 {status}){}", fmt_upstream_body(body))]`, where the helper renders `": <body truncated to 500 chars>"` or nothing. There is no Debug formatting.
  5. **Use the summary for `last_error`.** Set `status.last_error` from `summarize_proxy_error(&e)` at the sites listed above. If PROXYCORE-12 has landed, do this in its helpers.
- **Acceptance criteria**:
  - After `update_global_config(enable_logging=false)` on a running service, the running server's `state.config.enable_logging` is `false` with no restart. The reverse also holds.
  - With logging disabled, failed requests write no `proxy_request_logs` rows.
  - The stored `error_message` is at most 4096 chars, and `ProxyError::UpstreamError` Display is at most about 550 chars and never contains `Some(`.
  - `grep -rn "上游错误" src/` is still empty, so no frontend depends on the text.
- **Test plan**:
  - `services/proxy.rs` test `update_global_config_applies_logging_flag_to_running_server`: use the ephemeral-port start fixture and `TempHome`/`#[serial]` as in existing start tests. Expose a `#[cfg(test)]` or `pub(crate)` getter `runtime_logging_enabled()` on `ProxyServer`.
  - `handlers.rs` tests, on pure helpers only (no `RequestContext` needed):
    - `bounded_error_log_message_truncates_char_safe`
    - `log_forward_error_skips_when_logging_disabled`: if constructing `ProxyState` and `RequestContext` is too heavy, instead extract `fn should_log_forward_error(state: &ProxyState) -> bool` and test it with `ProxyServer::new(..)`'s state.
  - `error.rs` test `upstream_error_display_is_bounded_and_not_debug`.
  - `forwarder.rs` test `last_error_uses_summary`: drive one non-retryable error through `test_forwarder` or the PROXYCORE-12 helper.
  - Command: `cargo test --lib -- proxy::handlers proxy::error proxy::forwarder services::proxy`
- **Risks / compat**:
  - The error text format changes in `last_error`, provider-health `last_error` (via `record_result(.., Some(e.to_string()))`) and Codex error messages. That is a desired side effect.
  - No persisted schema changes. The Tauri command name is unchanged.
- **Depends on**: none (rebase onto PROXYCORE-12 if it landed first)
- **Review notes**:
  - Skeptic 2 confirmed this and found the **missed runtime-propagation bug**. The editor verified it:
    - `state.config` is consumed only for `enable_logging`;
    - `apply_runtime_config` has only the dead caller;
    - the switch only renders while the proxy is running.
  - That makes it a user-visible P1, and effort grows to M.
  - Dropped the `spawn_blocking` move of the error-log DB write: the write is fast, only happens on errors, and moving it complicates tests.
  - Reuse `usage_logging_enabled`.
  - No existing handler test builds a `RequestContext`, so test pure helpers.
  - Coordinate with PROXYCORE-09, which deletes `apply_runtime_config`. This ticket must not depend on that method.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B21 `proxy-logging-e2e` (wave 2)

<a id="proxycore-16"></a>

### PROXYCORE-16: Add an end-to-end proxy test harness with a mock upstream (core scenarios)
- **Type**: test
- **Priority**: P2
- **Effort**: M
- **Files**: `src-tauri/src/proxy/test_support.rs` (new, `#[cfg(test)]`), `src-tauri/src/proxy/e2e_tests.rs` (new, `#[cfg(test)]`), `src-tauri/src/proxy/mod.rs`
- **Problem**:
  - **The riskiest behaviour is only tested piecewise.** That covers the accept loop, header-case capture, multi-provider failover and streaming passthrough with usage recording.
  - **The coverage gap:**
    - `server.rs` has 0 tests;
    - there is no mock upstream under `src/proxy` or `services/proxy.rs` (the only one in the crate, `services/coding_plan.rs`, uses std `TcpListener` mocks);
    - `tests/proxy_commands.rs` covers only pricing;
    - existing service tests start servers but never send HTTP through them.
- **Proposed solution**:
  - `test_support::MockUpstream`:
    - binds `127.0.0.1:0` with `tokio::net::TcpListener` and serves scripted responses per connection: status, headers, body chunks with optional delays, stall, or close-after-read;
    - records each received request (raw head bytes and body) in an `Arc<Mutex<Vec<..>>>`;
    - exposes `url()`.
  - `test_support::start_proxy_with_claude_providers(n, mocks)`:
    - inside `TempHome`, seed `Database::memory()` with N Claude providers whose `settings_config.env.ANTHROPIC_BASE_URL = mock.url()`;
    - add a failover queue and set `auto_failover_enabled` and `enabled` for claude;
    - start `ProxyServer` on `127.0.0.1:0` and return the server, DB and port.
  - Add 3 scenarios in `e2e_tests.rs`, all `#[tokio::test] #[serial]`. Call the proxy with `reqwest::Client::builder().no_proxy().build()`, or with a raw `TcpStream` when exact header case matters.
    1. `e2e_non_streaming_passthrough_preserves_header_case`: send `X-Custom-Case: 1` and assert the mock saw `X-Custom-Case` verbatim and the body round-trips.
    2. `e2e_failover_500_then_success_updates_status`: P1 returns 500 and P2 returns 200. Assert the client gets 200, `get_status().failover_count == 1` and `current_provider_id == Some(P2)`. Do **not** assert a hot switch: with `app_handle: None`, `do_switch` never hot-switches.
    3. `e2e_streaming_sse_passthrough_records_usage`: the mock streams Anthropic SSE with `message_start`/`message_delta` usage. Poll `proxy_request_logs` (or the usage DAO) with a deadline of 3s until a row with the expected tokens appears, because rows are written by spawned tasks.
- **Acceptance criteria**:
  - The 3 scenarios pass offline, with no env-proxy dependency, in under 10s total.
  - `MockUpstream` is reusable by later tickets (01, 02, 03, 08).
- **Test plan**: Command: `cargo test --lib -- proxy::e2e_tests`
- **Risks / compat**:
  - Timing flakiness is limited by tiny configured timeouts, polling with deadlines, and no fixed sleeps.
  - The process-global `set_proxy_port` and the `http_client` tests that mutate `HTTP_PROXY` are known shared state. Using the hyper path (Claude providers) avoids the env-proxy interaction.
  - Tests only; no production change.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed the gap but flagged effort (top of M, possibly L) and feasibility.
  - Changes from the original:
    - Narrowed to the harness plus 3 scenarios.
    - Renamed the failover scenario to assert `failover_count` and `current_provider_id`, because no hot switch happens without an AppHandle.
    - Added `TempHome` + `#[serial]` (`RequestContext::new` reads the global settings store) and polling for usage rows.
    - Moved the tests out of `server.rs` into `e2e_tests.rs`, to avoid colliding with PROXYCORE-11's `server.rs` test module.
  - **Deferred:**
    - The first-byte-timeout scenario, covered by PROXYCORE-02's forwarder tests.
    - The half-open cancel scenario, covered by PROXYCORE-01's forwarder test.
    - Either can be added later as an S follow-up on this harness.
  - "No mock upstream anywhere" was overstated (`services/coding_plan.rs` has std mocks).
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B21 `proxy-logging-e2e` (wave 2)

<a id="proxycore-18"></a>

### PROXYCORE-18: Make failover hot-switches a no-op when the target is already current or a newer switch happened
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: `src-tauri/src/services/proxy.rs`, `src-tauri/src/proxy/failover_switch.rs`, `src-tauri/src/proxy/forwarder.rs`
- **Problem**:
  - **Every success on a non-start provider spawns `try_switch`.** See `forwarder.rs:512-527` and its three copies.
  - **Deduplication is only for concurrent calls.** `pending_switches` dedups only concurrent identical keys and removes the key as soon as one finishes (`failover_switch.rs:51-69`).
  - **Each stale switch rewrites config.** `do_switch` calls `hot_switch_provider` unconditionally when an AppHandle exists (`:100-107`) and bails only afterwards, on `!switched` (`:109-111`). `hot_switch_provider_inner` computes `logical_target_changed` (`services/proxy.rs:2435`) but still rewrites:
    - the live backup;
    - the Claude live file (`write_claude_live`);
    - settings;
    - the DB.
  - **Bursts multiply the writes.** A burst of parallel Claude Code requests that all started before the first switch landed causes N redundant config-file rewrites, racing with user edits.
  - **A stale switch can undo a manual switch (missed in the original).** Suppose a request started on P1 and succeeded on P2. If the user manually switched to P3 meanwhile, that request's late `try_switch(P2)` flips the user back to P2.
- **Proposed solution**:
  - Add `pub(crate) async fn failover_switch_provider(&self, app_type: &str, target_id: &str, expected_current: Option<&str>) -> Result<HotSwitchOutcome, String>` in `services/proxy.rs`. Under `self.switch_locks.lock_for_app(app_type)`, the same lock `hot_switch_provider` takes, it:
    1. reads `current = crate::settings::get_effective_current_provider(&self.db, &app)`;
    2. if `current.as_deref() == Some(target_id)`, returns `HotSwitchOutcome { logical_target_changed: false }` with no writes;
    3. if `expected_current` is non-empty and `current.as_deref() != expected_current`, returns the same no-op with a debug log, because a newer switch superseded this one;
    4. otherwise calls `hot_switch_provider_inner`.
  - Give `FailoverSwitchManager::try_switch`/`do_switch` an `expected_current: &str` argument, and make `do_switch` call `failover_switch_provider`.
  - The forwarder passes `self.current_provider_id_at_start`. It is `""` when the local current provider is unknown, in which case the CAS is skipped. This is one site after PROXYCORE-12, or four before it.
  - Manual switching (`hot_switch_provider` callers at `services/provider/mod.rs:2581` and `services/proxy.rs:2680`) is unchanged.
- **Acceptance criteria**:
  - A failover switch to the already-current provider performs no backup, live, settings or DB writes and returns `logical_target_changed == false`.
  - A failover switch whose `expected_current` differs from the current provider is a no-op.
  - Manual `hot_switch_provider` semantics are unchanged; the existing hot-switch tests pass.
- **Test plan**:
  - In `services/proxy.rs` tests, reuse the fixture of `hot_switch_provider_serializes_same_app_switches` (`:5509-5560`: `TempHome`, `#[serial]`, `reload_settings`, providers a/b/c, current a, a seeded live backup).
    - `failover_switch_to_current_provider_is_noop`:
      1. switch to b via `failover_switch_provider("claude","b",Some("a"))` and expect changed;
      2. overwrite the live backup with the sentinel `"{\"sentinel\":1}"` via `db.save_live_backup`;
      3. call `failover_switch_provider("claude","b",Some("a"))` again;
      4. assert `!logical_target_changed` and that the backup still equals the sentinel.
    - `failover_switch_superseded_by_newer_switch_is_noop`: with current b, call `failover_switch_provider("claude","c",Some("a"))`. Assert it is a no-op and current is still b.
  - Command: `cargo test --lib -- services::proxy::tests::failover_switch`
- **Risks / compat**:
  - Failover no longer re-syncs live config when the target is already current. That is intended.
  - Manual re-selection still re-syncs, because it uses a separate method.
- **Depends on**: none (rebase onto PROXYCORE-12 if it landed first)
- **Review notes**:
  - Confirmed by skeptic 2. Line drift: `failover_switch.rs:65-69`, `:100-107` and `:109-111`.
  - Replaced the original design:
    - The `HotSwitchSource` parameter was API churn.
    - The `do_switch`-level check sat outside the switch lock (a TOCTOU race), and a pure `already_current()` helper would still need `TempHome`.
    - The new method runs under the per-app switch lock and is testable without an AppHandle.
  - Added the `expected_current` compare-and-swap, which fixes the stale-switch-overrides-manual-switch race skeptic 2 flagged as unaddressed. It is a few lines in the same code.
  - Cross-area: SHELL-11 refactors the tray-menu rebuild inside `do_switch` (`failover_switch.rs:112-118`). Keep this change confined to the hot-switch call so the two rebase cleanly.
- **Verdict**: ACCEPT_WITH_CHANGES

---

## Out-of-lane notes (carried over, unchanged in substance)

- **Tray `block_on` on tokio futures** (SHELL area): `tray.rs:534,537,546,558,675,712` call `futures::executor::block_on(proxy_service.start())` and similar on the UI thread.
- **LAN bind without auth** (UI plus proxy): with listen address `0.0.0.0`, the proxy endpoints accept unauthenticated LAN requests. A follow-up could require a bearer token whenever the bind is non-loopback.
- **Gemini client `?key=` forwarded upstream** (providers area): `gemini_url::merge_queries` keeps the client query, so a client-supplied `key=` is sent upstream.
- **Redirects on the shared reqwest client**: `x-api-key` and `x-goog-api-key` survive a cross-host 307/308, and 301/302 turn a POST into a GET. This needs a design decision on a dedicated forwarding client with `Policy::none()`.
- **`get_circuit_breaker_stats` is a stub** (`commands/proxy.rs:443-455`): a candidate feature ticket for the UI area.
- **Per-request SQLite reads** in `RequestContext::new` and `ProviderRouter::record_result`: deferred until there are measurements.
- **FEUX citation**: `FEUX.md:654` cites the dead `response_handler.rs:79`. The live idle-timeout path is in `response_processor.rs`.
- **Batch**: B01 `proxy-retry` (wave 1)

