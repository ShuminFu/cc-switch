# Testing

| Command | What it runs |
|---|---|
| `pnpm test:unit` | Vitest (jsdom + MSW mocks of Tauri commands, `tests/`) |
| `pnpm typecheck` / `pnpm format:check` / `pnpm i18n:check` | static checks |
| `cd src-tauri && cargo test` | Rust unit tests (`#[cfg(test)]` modules and `*/tests.rs`) + integration tests in `src-tauri/tests/` |
| `cargo clippy --tests -- -D warnings` | lints (CI runs clippy on Linux, macOS and Windows) |

Accessibility: component tests call `expectNoSeriousA11yViolations()` (`tests/utils/axe.ts`, axe-core); see [accessibility.md](accessibility.md).

## Proxy end-to-end tests

`src-tauri/src/proxy/e2e_tests.rs` starts the real `ProxyService` on an ephemeral port against a scriptable mock upstream:

```rust
let upstream = MockUpstream::default();
upstream.push(MockResponse::Json(200, anthropic_message("hello")));
upstream.push(MockResponse::Sse { chunks: vec!["data: ...\n\n"], delay: Duration::from_millis(10), stall: false });
let url = upstream.clone().serve().await;
let h = Harness::claude(&[("p1", &url)], /* failover */ false).await;
let resp = h.post_messages(SIMPLE_REQUEST).await;
```

* `Harness::claude_with_limits` adds per-provider daily limits; `Harness::claude_custom` lets a test edit each provider (e.g. `meta.api_format`).
* `h.set_policy(&FailoverPolicy { .. })` changes the per-app policy between requests; `h.breaker(id)` reads breaker stats.
* `MockResponse::JsonWithHeaders` (e.g. `Retry-After`), `MockResponse::Slow` (keeps a request in flight) and `upstream.always(..)` (reply once the script is empty). The mock answers `HEAD` (connection pre-warming) without consuming the script.
* `raw_recording_upstream()` records the exact request-head bytes (header casing tests).
* Tests use an isolated HOME (`TestHome`) and are `#[serial]`.
* Usage rows are written asynchronously: poll with `wait_for(|| ...)`. Rows are keyed by the upstream message id, so give each scripted response a distinct `id` when a test needs several rows.
* Traffic-tool scenarios (routing rules, capture, replay, shadow, response cache, hooks, `/metrics`) configure the feature through its module (`routing::save_rules`, `inspector::save_capture_settings`, ...) on `h.db`; `metrics::check_exposition` validates the Prometheus text format.

To add a protocol-bridge regression, capture the upstream SSE transcript (scrub keys), feed it through `MockResponse::Sse`, and assert on what the client receives.

## Database tests

* `src-tauri/tests/db_init_safety.rs`: newer DB untouched, pre-migration backup, WAL, integrity.
* `database/tests.rs`: v1 → current migration chain with `integrity_check` / `foreign_key_check`.

## Notes

* Tests that touch HOME use `CC_SWITCH_TEST_HOME`; never point them at a real profile.
* Do not assert on UI text in a specific language unless the test sets the language explicitly.
