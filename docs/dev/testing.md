# Testing

| Command | What it runs |
|---|---|
| `pnpm test:unit` | Vitest (jsdom + MSW mocks of Tauri commands, `tests/`) |
| `pnpm typecheck` / `pnpm format:check` / `pnpm i18n:check` | static checks |
| `cd src-tauri && cargo test` | Rust unit tests (`#[cfg(test)]` modules and `*/tests.rs`) + integration tests in `src-tauri/tests/` |
| `cargo clippy --tests -- -D warnings` | lints (CI runs clippy on Linux, macOS and Windows) |
| `pnpm test:coverage` | Vitest with coverage; thresholds in `vitest.config.ts`, CI also compares with main's baseline (NX-07) |
| `pnpm gate` | everything CI checks, frontend then Rust |
| `cd src-tauri && cargo bench --features bench --bench proxy_transforms --bench session_scan` | criterion benches (`benches/`): proxy transforms, SSE parsing/streaming, session scan (DX-05) |

## CI layout (DX-02)

* `frontend`: typecheck, lint (`--max-warnings 0`), format, i18n, file sizes, unit tests with coverage.
* `rust-lint` and `rust-test` run in parallel on Linux and share a `Swatinem/rust-cache` key; the cache is only written on main.
* `rust-test` runs `cargo test` as the unprivileged runner user and fails if a test left `/nonexistent` or files in the real `$HOME` behind (NX-11).
* `rust-cross` (Windows x64, macOS, and native ARM64 on `ubuntu-24.04-arm` and `windows-11-arm`, PL-11) runs only when `src-tauri/` changed (always on main). The ARM64 legs run the Rust tests only (clippy runs on the other legs). `Backend Checks` is the single required status for all Rust jobs, so the ARM64 legs are required too. The Windows legs also check that the portable-mode test (PL-09) leaves nothing in `%USERPROFILE%`.
* `bench.yml` runs the criterion benches on main (stored as the baseline) and on PRs touching `src-tauri/`; a bench more than 10% slower than main gets a PR comment.

## Frontend test helpers

* `tests/utils/mockCommand.ts`: answer a Tauri command for one test (`mockCommand("get_x", value | (args) => value | Error)`); other commands answer `null` (generated fallbacks).
* `tests/lib/apiCommandContract.test.ts` checks that every wrapper in `src/lib/api` invokes a command registered in `lib.rs`.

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

* Tests that touch HOME use `CC_SWITCH_TEST_HOME`; never point them at a real profile. CI runs the Rust tests as a non-root user, so writing to root-only paths fails the test.
* Do not assert on UI text in a specific language unless the test sets the language explicitly.
