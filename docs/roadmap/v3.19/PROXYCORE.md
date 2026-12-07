# PROXYCORE — Proxy server, forwarding, failover, circuit breaker, logging

Reviewed tickets selected for the v3.19 development phase. Each ticket was drafted by an area auditor (carried backlog items were re-validated against the code at commit `8e8ebd9`), checked by two independent adversarial skeptics, then ruled on and amended by a design reviewer. The **Review notes** of a ticket override its proposal where they differ. Line numbers refer to `8e8ebd9`.

| Ticket | Batch | Type | Priority | Effort | Title |
|---|---|---|---|---|---|
| [PROXYCORE-17](#proxycore-17) | C11 (wave 1) | refactor | P3 | S | Remove dead proxy modules and re-exports |
| [PROXYCORE-22](#proxycore-22) | C11 (wave 1) | fix | P2 | M | Fix the raw CONNECT tunnel: decode proxy credentials, handle IPv6 hosts, parse the status code, never bypass the proxy |
| [PROXYCORE-32](#proxycore-32) | C11 (wave 1) | test | P2 | M | Cover the same-provider rectifier and media retry flows in forward_with_retry_inner with scripted-upstream tests |

---

<a id="proxycore-17"></a>

### PROXYCORE-17: Remove dead proxy modules and re-exports
- **Origin**: backlog PROXYCORE-17
- **Type**: refactor
- **Priority**: P3
- **Effort**: S
- **Files**: `src-tauri/src/proxy/response_handler.rs` (delete), `src-tauri/src/proxy/health.rs` (delete), `src-tauri/src/proxy/handler_config.rs`, `src-tauri/src/proxy/session.rs`, `src-tauri/src/proxy/error.rs`, `src-tauri/src/proxy/http_client.rs`, `src-tauri/src/proxy/mod.rs`
- **Problem**: About 600 lines of unused code still compile through `#[allow(dead_code)]` or re-exports at 8e8ebd9:
  - `response_handler.rs` (232 lines): `StreamHandler`, `NonStreamHandler`, `ResponseType`, referenced only by
    `pub mod response_handler;` (`mod.rs:29`) and `pub use response_handler::{…}` (`mod.rs:53`).
  - `health.rs` (7 lines, `pub struct HealthChecker;`), `mod health;` at `mod.rs:20`.
  - `handler_config.rs:183-228`: `HandlerConfig` and four `*_HANDLER_CONFIG` constants with no users.
  - `session.rs`: `ClientFormat` (`:19`) and `ProxySession` (`:112`) plus their tests, used only by
    `response_handler.rs` and the re-export at `mod.rs:55-57`.
  - `error.rs:233-251` `categorize_error` (no callers; the forwarder uses `categorize_proxy_error`,
    `forwarder.rs:2517`); `http_client.rs:149-188` `update_proxy` and `:210-213` `is_proxy_enabled` (no callers in
    Rust or TS).
- **Proposed solution**:
  - Delete `response_handler.rs`, `health.rs` and their `mod`/`pub use` lines. Delete `HandlerConfig`,
    `*_HANDLER_CONFIG`, `ClientFormat`, `ProxySession` (+tests), `categorize_error`, `update_proxy`, `is_proxy_enabled`.
  - Keep `UsageParserConfig`/`*_PARSER_CONFIG`, `extract_session_id`/`SessionIdResult`/`SessionIdSource`, and
    `ErrorCategory` including `ClientAbort` (matched in `forward_with_retry_inner`).
  - Narrow the `session` re-export. Run clippy and delete anything newly dead, or confirm it is still used.
- **Acceptance criteria**:
  - `response_handler.rs` and `health.rs` no longer exist.
  - `grep -rn "HandlerConfig\b\|ProxySession\|ClientFormat\|categorize_error\b\|fn update_proxy\b\|fn is_proxy_enabled" src-tauri/src`
    returns nothing.
  - `cargo clippy --all-targets -- -D warnings` and `cargo test --lib` pass.
- **Test plan**: `cargo test --lib -- proxy:: && cargo clippy --all-targets -- -D warnings`. Only tests of deleted code
  are removed (`sse.rs:92-111` already covers the one useful `response_handler.rs` test).
- **Risks / compat**: None externally (`mod proxy;` is private). `TokenUsage::from_codex_stream_events` and
  `from_openrouter_response` lose their last non-test caller but already carry `#[allow(dead_code)]`; deleting them is
  optional.
- **Depends on**: none
- **Prior review notes**: Keep `ErrorCategory::ClientAbort`. `sse.rs` already has its own `strip_sse_field` test.
  Out of lane: `FEUX.md` cited the dead `response_handler.rs` as the live idle-timeout path; the live path is
  `response_processor.rs`.
- **Review notes**:
  - Skeptic 2 confirmed every item at 8e8ebd9 and that clippy stays green.
  - Coordination: PROXYCORE-30 changes `build_client`, and `update_proxy` is one of its callers. Whichever lands second
    adjusts.
  - PROXYXFORM's out-of-lane note says this ticket covers a "dead `ProviderType::from_app_type_and_config`". That is
    wrong: it is called at `forwarder.rs:676`. Do not delete it.
- **Verdict**: ACCEPT

---

<a id="proxycore-22"></a>

### PROXYCORE-22: Fix the raw CONNECT tunnel: decode proxy credentials, handle IPv6 hosts, parse the status code, never bypass the proxy
- **Origin**: new
- **Type**: fix
- **Priority**: P2
- **Effort**: M
- **Files**: `src-tauri/src/proxy/hyper_client.rs`, `src-tauri/Cargo.toml`
- **Problem**:
  - Native Claude requests use the raw path (`should_preserve_exact_header_case`, `forwarder.rs:3124`). With an HTTP(S)
    upstream proxy configured they tunnel through `connect_via_proxy` (`hyper_client.rs:564-676`), and raw errors never
    fall back to the hyper-util client (`raw_error_allows_fallback`, `:64-66`). Any bug here fails every native Claude
    request, while Codex/Gemini (reqwest) work with the same setting.
  - **Credentials stay percent-encoded**: `let credentials = format!("{}:{}", parsed.username(), password);`
    (`:583-587`). `url::Url::username()/password()` return the percent-encoded form. The settings UI builds the proxy
    URL through WHATWG `URL.username`/`URL.password` setters (`src/components/settings/GlobalProxySettings.tsx:49-58`),
    which percent-encode `@ : / # ? ; = [ ] space %` and non-ASCII. reqwest 0.12.28 decodes userinfo for the same URL
    (`reqwest/src/proxy.rs:749-750`). So any such password typed in the UI makes native Claude get 407 (`AuthError`)
    while the other apps work.
  - **IPv6 hosts keep brackets**: `parsed.host_str()` returns `[::1]` (`:575-577`), and
    `connect_tcp_with_timeout("[::1]", ..)` (`:80`) fails to resolve it; the TLS `ServerName::try_from` for an
    `https://[..]` proxy fails the same way. The target side has the same issue: `http::Uri::host()` keeps the brackets
    (`hyper_client.rs:484`), so the direct connect (`:500-504`) and the target TLS `ServerName` (`:508-509`) fail for an
    IPv6 upstream base URL. Without a proxy the before-write fallback hides it; with a proxy, TLS to an IPv6 target
    fails.
  - **Status check by substring**: `if !status_line.contains(" 200 ")` (`:637`) rejects `HTTP/1.1 200\r\n` (a
    non-compliant proxy omitting the reason phrase) and every other 2xx; the `contains(" 407 ")` check (`:638`) is
    substring-based too.
  - **Unbounded header drain**: the loop at `:648-657` reads lines until a blank line with no line or byte limit (the
    whole send is under a timeout, so this is a memory concern only).
  - **Configured proxy bypassed when the header-case capture is empty**: `send_request` takes the raw path only when
    `OriginalHeaderCases` is non-empty (`:355-357`). When the peek captured nothing (`server.rs:486-489` returns an
    empty capture on a peek error), the request goes to the hyper-util fallback, which has no proxy support (`:392`),
    and connects directly even though the user configured a proxy.
  - `connect_via_proxy` has no tests (only `raw_errors_never_fallback_with_upstream_proxy` tests the predicate).
- **Proposed solution**:
  - Add `percent-encoding = "2"` as a direct dependency (2.3.2 is already in `Cargo.lock` through `url`; nothing new is
    compiled). Add `fn proxy_basic_auth(parsed: &url::Url) -> Option<String>` that percent-decodes the username and
    password with `percent_decode_str(..).decode_utf8_lossy()` (as reqwest does) before base64.
  - Add `fn strip_ipv6_brackets(host: &str) -> &str` and use it for the proxy TCP connect and proxy TLS server name
    (`parsed.host()` with `Host::Ipv6(ip)` → `ip.to_string()` is equivalent), and for the target direct connect and
    target TLS `ServerName`. Keep the brackets in the `CONNECT [v6]:port` request line and the `Host` header.
  - `fn parse_connect_status(line: &str) -> Option<u16>`: split on ASCII whitespace, require an `HTTP/1.` prefix on the
    first token, parse the second as `u16`. Accept 200..=299; 407 → `AuthError`; anything else → `ForwardFailed` with
    the trimmed line.
  - Cap the drain loop at 100 lines / 16 KiB total and fail with `ForwardFailed` beyond it.
  - In `send_request`, when `proxy_url.is_some()`, always take the raw path, using `OriginalHeaderCases::default()`
    when nothing was captured (`build_raw_request` then emits every header in lowercase). The hyper-util fallback stays
    for the no-proxy case only.
- **Acceptance criteria**:
  - A proxy URL `http://user:p%40ss@127.0.0.1:PORT` sends `Proxy-Authorization: Basic base64("user:p@ss")`.
  - `http://[::1]:PORT` as proxy connects (test skipped when the host has no IPv6 loopback).
  - `HTTP/1.1 200\r\n\r\n` and `HTTP/1.0 200 Connection established` establish the tunnel; `HTTP/1.1 407 …` returns
    `AuthError`; `HTTP/1.1 502 …` returns `ForwardFailed`; 101 header lines return `ForwardFailed`.
  - With a proxy configured and an empty capture, the request reaches the fake proxy as a `CONNECT`, not the target
    directly.
- **Test plan**:
  - Pure: `proxy_basic_auth_percent_decodes_userinfo`, `strip_ipv6_brackets_variants`, `parse_connect_status_variants`.
  - Loopback, in the `hyper_client.rs` tests: a `TcpListener` fake proxy that captures the CONNECT head and replies with
    a scripted status line (then, for the success cases, serves a plain HTTP response for an `http://` target):
    `connect_via_proxy_sends_decoded_credentials`, `connect_via_proxy_accepts_status_without_reason`,
    `connect_via_proxy_maps_407_to_auth_error`, `connect_via_proxy_rejects_endless_headers`,
    `connect_via_proxy_ipv6_proxy_host` (skip without IPv6), `send_request_without_captured_cases_still_uses_proxy`.
  - `cargo test --lib -- proxy::hyper_client`
- **Risks / compat**: Proxies that worked before keep working (decoding is a no-op for unencoded credentials). A
  request whose capture is empty now goes through the configured proxy with lowercase header names instead of directly
  with hyper's casing; that is the user's configured routing. No persisted data.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the ticket and found it stronger than written: the UI's own username/password fields always
    percent-encode, so this is a real, reproducible bug for any password with special characters.
  - Skeptic 2 added the target-side bracket problem (TLS `ServerName` for an IPv6 upstream) and the proxy bypass when
    the capture is empty; skeptic 1 noted the direct path's IPv6 host. I folded all three in, which moves the ticket
    from upper S to M.
  - Corrections: the fallback is the hyper-util client, not reqwest; the drain cap is hardening (the send is already
    under a timeout); `HTTP/1.1 200\r\n` comes only from non-compliant proxies, but parsing the code is still right.
  - Pitfall: do not add the decoded credentials to any log line; the DEBUG log is redacted by PROXYCORE-04.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxycore-32"></a>

### PROXYCORE-32: Cover the same-provider rectifier and media retry flows in forward_with_retry_inner with scripted-upstream tests
- **Origin**: new
- **Type**: test
- **Priority**: P2
- **Effort**: M
- **Files**: `src-tauri/src/proxy/e2e_tests.rs`, `src-tauri/src/proxy/test_support.rs`
- **Problem**:
  - `forward_with_retry_inner` (`forwarder.rs:552-1050`) contains three near-duplicate same-provider retry blocks:
    media fallback (`:683-757`), thinking-signature rectifier (`:760-850`, log codes RECT-001..006) and thinking-budget
    rectifier (`:852-945`, RECT-010..014).
  - Each re-calls `forward()` and then either records success (`on_attempt_success`) or goes through
    `handle_rectifier_retry_failure` (`:455-503`), which fails over on Timeout/ForwardFailed/5xx and returns otherwise,
    releasing the HalfOpen permit.
  - The rectifier flags are per provider by design (declared inside the provider loop, `:581-586`, with a comment
    saying so), and each provider starts from a fresh copy of the original body (`:620-633`). A second provider that
    also returns a signature 400 is rectified again. Because every retry path returns or `continue`s, the "already
    retried" branches (RECT-005 at `:767-777`, RECT-013 at `:865-875`) are unreachable today.
  - Existing tests cover only the trigger predicates (`media_retry_should_trigger` tests at `forwarder.rs:5240-5417`,
    plus the rectifier modules' own tests), timeouts and cancellation; the 4 e2e tests (`e2e_tests.rs:30`, `:104`,
    `:145`, `:205`) cover none of these flows. Nothing checks that the retry sends the rectified body to the same
    upstream, that a failed retry fails over or returns correctly, that the next provider gets the original body, or
    that health and request status are recorded once.
  - These paths run for every Claude user with extended thinking or images, and PROXYCORE-29 and PROXYCORE-31 refactor
    around them.
- **Proposed solution**:
  - Add e2e tests with `MockUpstream::start(vec![MockAction::Respond(..), ..])` (responses are scripted by arrival
    order, `test_support.rs:336-338`) and `start_proxy_with_claude_providers`.
  - Add small `test_support` body builders: `claude_body_with_signed_thinking()`, `claude_body_with_budget(n)`,
    `claude_body_with_image()`, and `anthropic_error_body(message)` producing
    `{"type":"error","error":{"type":"invalid_request_error","message":…}}`.
  - Fixtures must match the trigger predicates:
    - signature: `"Invalid 'signature' in 'thinking' block"` (needs invalid + signature + thinking + block,
      `thinking_rectifier.rs:43-50`);
    - budget: `"thinking.budget_tokens: Input should be greater than or equal to 1024"` (needs budget_tokens + thinking
      + a 1024 constraint, `thinking_budget_rectifier.rs:62-68`);
    - media: `"This model does not support image input"` (needs an image mention plus an unsupported hint,
      `media_sanitizer.rs:78-110`), with a model id that is not in the text-only registry, so media prevention does not
      strip the image before sending.
  - Assert the upstream requests through `requests()[i].body_json()`, the client status, `proxy.server.get_status()`
    counters and `request_log_rows`. The rectifier config is read from the DB per request (`handler_context.rs:106`),
    so case 7 can write it with `db.set_rectifier_config(..)` after the proxy starts.
- **Acceptance criteria**: The new tests pass on 8e8ebd9 and cover:
  1. signature 400 → retry on the same upstream without thinking blocks → 200 returned;
  2. two providers: signature 400 → retry 500 → fails over to p2, which receives the original body (thinking blocks
     intact) and answers 200;
  3. two providers: p1 signature 400 → retry 500 → p2 signature 400 → p2 is rectified independently and its retry
     succeeds (pins the per-provider semantics);
  4. signature 400 → retry 400 → that error is returned, no failover;
  5. budget 400 → retry with an adjusted `budget_tokens` → 200;
  6. image-unsupported 400 → retry with the `[Unsupported Image]` marker → 200;
  7. rectifier disabled (`RectifierConfig.enabled = false`) → no retry, the 400 is returned.
  - Optional: RECT-006 (signature error with nothing to rectify → the client error is returned).
- **Test plan**:
  - `e2e_tests.rs`: `e2e_signature_rectifier_retries_same_provider`, `e2e_signature_rectifier_retry_5xx_fails_over_with_original_body`,
    `e2e_signature_rectifier_runs_independently_per_provider`, `e2e_signature_rectifier_retry_4xx_returns_error`,
    `e2e_budget_rectifier_retries_with_adjusted_budget`, `e2e_media_fallback_retries_with_marker`,
    `e2e_rectifier_disabled_does_not_retry`.
  - `cargo test --lib -- proxy::e2e_tests`
- **Risks / compat**: Test-only. The two-provider cases run with the breaker enabled (single-provider lists bypass it,
  `forwarder.rs:578`), so they also exercise permit release through `handle_rectifier_retry_failure`.
- **Depends on**: none
- **Review notes**:
  - Both skeptics found a factual error: the original claimed the rectifier flags stop a second rectification on later
    providers. They are per provider, and p2 gets the original body. I fixed the Problem, reworded AC 2, and added
    case 3 to pin the per-provider behaviour. The RECT-005/RECT-013 branches are unreachable; leave them alone here
    (deleting them is a separate cleanup).
  - Both corrected the budget fixture (it must contain "thinking") and specified the media fixture. I added a
    two-provider case for permit release (skeptic 2) and the optional RECT-006 case (skeptic 1).
  - I dropped the dependency on FU-29 (skeptic 1): the files differ, and `e2e_tests.rs`/`test_support.rs` already
    share one harness.
- **Verdict**: ACCEPT_WITH_CHANGES

---
