# Testing

| Command | What it runs |
|---|---|
| `pnpm test:unit` | Vitest (jsdom + MSW mocks of Tauri commands, `tests/`) |
| `pnpm typecheck` / `pnpm format:check` / `pnpm i18n:check` | static checks |
| `cd src-tauri && cargo test` | Rust unit tests (`#[cfg(test)]` modules and `*/tests.rs`) + integration tests in `src-tauri/tests/` |
| `cargo clippy --tests -- -D warnings` | lints (CI runs clippy on Linux, macOS and Windows) |
| `pnpm test:coverage` | Vitest with coverage; thresholds in `vitest.config.ts`, CI also compares with main's baseline (NX-07) |
| `pnpm gate` | everything CI checks, frontend then Rust |
| `pnpm ladle` / `pnpm ladle:build` | component workshop (Ladle, DX-03): stories in `ladle/stories/`, served on :61000 / built to `dist-ladle/`; `pnpm ladle:typecheck` type-checks them |
| `cd src-tauri && cargo bench --features bench --bench proxy_transforms --bench sse_overhead --bench session_scan` | criterion benches (`benches/`): proxy transforms, SSE parsing/streaming, passthrough vs converted streaming (NX-01, [performance.md](performance.md)), session scan (DX-05) |

## CI layout (DX-02)

* `frontend`: typecheck, lint (`--max-warnings 0`), format, i18n, file sizes, unit tests with coverage, and the Ladle stories (type-check + build).
* `rust-lint` and `rust-test` run in parallel on Linux and share a `Swatinem/rust-cache` key; the cache is only written on main.
* `rust-test` also installs `promtool` (official Prometheus release tarball, checksum-verified) and runs `promtool check rules` / `promtool test rules` on `integrations/prometheus/`, plus `promtool check metrics` on the `/metrics` exposition written by `proxy::metrics` tests (`CC_SWITCH_METRICS_SAMPLE=<path>`), PX-12.
* `rust-test` runs the tests once, instrumented with `cargo llvm-cov` (QA-01), as the unprivileged runner user and fails if a test left `/nonexistent` or files in the real `$HOME` behind (NX-11). The job summary shows Rust line / function / region coverage; `scripts/check-rust-coverage.mjs` fails a PR more than 0.5 points below main's stored summary (artifact `rust-coverage-baseline`) or below `RUST_LINE_FLOOR`; lcov is uploaded as `rust-coverage`. Locally: `cargo install cargo-llvm-cov`, `rustup component add llvm-tools-preview`, `CARGO_PROFILE_TEST_DEBUG=0 cargo llvm-cov --manifest-path src-tauri/Cargo.toml --summary-only` (needs ~10 GB free for the instrumented build).
* `visual` (CA-10): Ladle screenshot diffs and axe contrast in Chromium, see below.
* `rust-cross` (Windows x64, macOS, and native ARM64 on `ubuntu-24.04-arm` and `windows-11-arm`, PL-11) runs only when `src-tauri/` changed (always on main). The ARM64 legs run the Rust tests only (clippy runs on the other legs). `Backend Checks` is the single required status for all Rust jobs, so the ARM64 legs are required too. The Windows legs also check that the portable-mode test (PL-09) leaves nothing in `%USERPROFILE%`.
* NX-10: the macOS leg runs clippy `--tests -D warnings` on `aarch64-apple-darwin` (macOS-only code: Keychain, AppleScript launchers) and `secrets::tests::os_keychain_round_trip` against a throwaway unlocked keychain. `keychain-linux` runs the same test against gnome-keyring in `dbus-run-session` (not yet part of `Backend Checks`). The test is a no-op unless `CC_SWITCH_KEYCHAIN_TESTS=1`, so local `cargo test` never touches your keychain.
* `bench.yml` runs the criterion benches on main (stored as the baseline) and on PRs touching `src-tauri/`; a bench more than 10% slower than main gets a PR comment.

## Frontend test helpers

* `tests/utils/mockCommand.ts`: answer a Tauri command for one test (`mockCommand("get_x", value | (args) => value | Error)`); other commands answer `null` (generated fallbacks).
* `tests/lib/apiCommandContract.test.ts` checks that every wrapper in `src/lib/api` invokes a command registered in `lib.rs`.

## Component stories (Ladle, DX-03)

* Stories live in `ladle/stories/*.stories.tsx`, outside `src/`, so they are not part of the app bundle, `pnpm typecheck`, ESLint or the size checks; `pnpm ladle:typecheck` (CI) checks them with `ladle/tsconfig.json`.
* `.ladle/components.tsx` wraps every story in the app's providers (react-query, theme incl. high contrast, i18n, toaster). `.ladle/mockIpc.ts` mocks Tauri IPC: every command answers `null` unless a story calls `setMockCommand("get_x", value)`.
* `.ladle/vite.config.ts` reuses the app's Tailwind theme and the `@/` alias; the app's `vite.config.ts` is untouched.

Accessibility: component tests call `expectNoSeriousA11yViolations()` (`tests/utils/axe.ts`, axe-core); see [accessibility.md](accessibility.md).

### Visual snapshots and contrast (CA-10)

`tests/visual/` (standalone package like `tests/e2e-desktop/`) opens every story of the `pnpm ladle:build` output in Chromium (Playwright), in the light and the dark theme, and

* compares a 1024×768 full-page screenshot with `tests/visual/baselines/<story>--<theme>.png` (pixelmatch, fails above 0.2 % differing pixels; `VISUAL_MAX_DIFF_RATIO` overrides). Rendering is pinned: DejaVu fonts, no animations or caret, scale 1, UTC, `en-US`. Baselines are rendered on Ubuntu 24.04 (the CI job's image);
* runs axe-core with `color-contrast` **enabled** (real layout engine) and fails on any contrast violation and any other serious / critical one. Contrast debt that existed when the check was added is listed in `tests/visual/known-violations.json` (see [accessibility.md](accessibility.md)); a new violation fails, and so does a listed one that is gone (remove it), so the list only shrinks.

```bash
pnpm ladle:build
pnpm install --ignore-workspace --dir tests/visual
pnpm --dir tests/visual test                 # check; diffs in tests/visual/artifacts/
pnpm --dir tests/visual update               # rewrite baselines after an intended UI change
node tests/visual/run.mjs --story=primitives--buttons   # one story
```

CI: the `visual` job in `ci.yml` (uploads `visual-diffs` on failure). If CI renders differently from a local machine, download the artifact's `*.actual.png` files as the new baselines.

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

Newer scenarios live in submodules of `e2e_tests/` (they see the parent's harness):

* `harness.rs`: `Harness::app("codex", &[("p1", codex_settings("p1", &url))], failover, customize)` for any app, `h.post(path, body, headers)`, `peak_for_path` (proxy heap while one request runs) and `plain_upstream_with(status, payload)`.
* `codex_body.rs` (CA-14), `transport.rs` (CA-15, CA-16, RT-07: a CONNECT/forwarding test proxy and a TLS upstream signed by the throwaway CA in `tls_fixture.rs`), `routing_rt.rs` (RT-03..RT-06, RT-08).
* `passthrough.rs` (RT-01, RT-02, CA-18): additive apps (one scenario per protocol: OpenCode/Anthropic, Hermes/OpenAI chat, OpenClaw/Gemini) and Qwen Code through their passthrough routes. These write the app's live file into the test HOME and opt providers in *before* `boot` starts the proxy, then assert the rewritten base URL, the upstream path (`MockUpstream::last_path`), the `app_type` of the usage row, and the byte-exact file after `stop`.
* `remote.rs` (MO-03..MO-06): client keys (revocation → 401 on the next request, usage rows carry the key name, 403 for a missing scope, 429 after repeated failures, the `legacy` token), the dashboard (404 while off, 401 without a key, cookie sign-in) and remote actions (403 for `read` keys, cross-origin refusal, the same `EventSink` events as the UI). The client connects from loopback, so these turn on `require_key_on_loopback` (`proxy serve --require-key`). Redaction of the dashboard JSON is in `proxy/remote/tests.rs`.
* `tests/headless_proxy.rs` (MO-01, MO-07) runs the real `cc-switch-cli` binary without `DISPLAY`: `proxy serve` answers `/health`, serves a request with a client key, logs the key name, refuses a revoked key, refuses a second service on the same database and exits on SIGTERM; `--ssh` goes through a fake `ssh` (`CC_SWITCH_SSH`) and keeps remote error codes.
* `soak.rs` (QA-06): many streaming clients with failover and breaker churn; checks that no request is lost or answered twice and that heap (`test_alloc::live_bytes`) and open file descriptors return within 10% of their post-warm-up values. `proxy_soak_short` runs in the normal suite; the 10-minute, 100-client run is `#[ignore]`d and run nightly by `.github/workflows/soak.yml`:

  ```bash
  cd src-tauri && CC_SWITCH_SOAK_SECS=600 CC_SWITCH_SOAK_CLIENTS=100 \
    cargo test --lib proxy_soak_nightly -- --ignored --nocapture --test-threads=1
  ```

## Desktop E2E (tauri-driver + WebdriverIO, DX-04)

`tests/e2e-desktop/` is a standalone package (own `package.json`, lockfile and `tsconfig.json`; excluded from the root `tsc`, ESLint and Vitest) whose specs drive the real app window through [`tauri-driver`](https://v2.tauri.app/develop/tests/webdriver/) and WebKitWebDriver. It only runs on Linux (no WebDriver for macOS WKWebView) and is meant for CI (`.github/workflows/e2e-desktop.yml`, on PRs touching `src/`, `src-tauri/` or the specs).

* `wdio.conf.ts` gives **every spec file its own** throwaway HOME (`support/home.ts`, created in `beforeSession`, CA-11) seeded with three Claude providers via the legacy `~/.cc-switch/config.json` (migrated into the DB on first start), one Claude Code session under `~/.claude/projects/`, and a `settings.json` that skips the first-run wizard, pins English and shows the proxy switch. tauri-driver, WebKitWebDriver and the app inherit `HOME`, `CC_SWITCH_TEST_HOME` and `XDG_*` pointing there, so a run never touches a real profile and no spec depends on another. Provider variables of the host (`ANTHROPIC_*`, `OPENAI_*`, …) are removed from the app's environment (they would show the env-conflict banner over the header). The capabilities set `wdio:enforceWebDriverClassic` (WebKitWebDriver has no BiDi). A failing test saves a screenshot to `tests/e2e-desktop/artifacts/`.
* Specs (one app session each): `01-app-starts` (window + seeded providers), `02-switch-provider` (Enable → card becomes current and `~/.claude/settings.json` gets the new base URL), `03-open-settings` (header button → settings tabs), `04-zoom` (AX-02), `05-proxy-takeover` (header switch starts the proxy on :15721 and rewrites the live config; a `/v1/messages` request reaches a fake upstream on :18765; switching off restores the URL and stops the proxy), `06-mcp-add-sync` (preset → listed and written to `~/.claude.json`), `07-session-search` (seeded session found by content), `08-import-export` (SQL export without secrets, delete a provider, import → it is back in the list; the Data buttons open GTK file dialogs WebDriver cannot drive and Tauri's `__TAURI_INTERNALS__` is frozen, so the spec calls `export_config_to_file` / `import_config_from_file` through the page's IPC bridge, `support/app.ts` → `ipc()`). Provider cards expose `data-testid="provider-card-<id>"` and `data-current`.
* Flaky specs are **quarantined, not retried**: list them in `tests/e2e-desktop/quarantine.json` with the issue and symptom. The gating run excludes them (`specFileRetries: 0`); `pnpm --dir tests/e2e-desktop test:quarantine` runs only them, in a separate non-gating CI step, so the flake stays visible until it is fixed and removed from the list.
* Locally on Linux:

  ```bash
  sudo apt-get install webkit2gtk-driver xvfb && cargo install tauri-driver --locked
  pnpm tauri build --debug --no-bundle
  pnpm install --ignore-workspace --dir tests/e2e-desktop
  xvfb-run -a pnpm --dir tests/e2e-desktop test   # CC_SWITCH_E2E_APP=<binary> to override
  ```

* `pnpm --dir tests/e2e-desktop typecheck` type-checks the config and specs (CI runs it before the specs).

## Database tests

* `src-tauri/tests/db_init_safety.rs`: newer DB untouched, pre-migration backup, WAL, integrity.
* `database/tests.rs`: v1 → current migration chain with `integrity_check` / `foreign_key_check`.

## Property tests (QA-02)

`proptest` (dev-dependency) drives two-device histories through the real merge rules (`services/sync_props_tests.rs`: convergence, no lost one-sided edits, idempotent re-sync) and member/bundle histories through the real team-bundle diff (`services/team_bundle/props_tests.rs`). Each property runs 1,000 cases in `cargo test` (well under a second). A failing case is shrunk and saved under `src-tauri/proptest-regressions/`; commit that file so the case is replayed first on every run. Scenarios worth keeping as readable fixtures go into `services/sync_fixtures/scenarios.json`, which the folder-transport tests (CL-06) also replay against real databases. The transport contract suite (`services/sync_folder_tests.rs`) runs against the memory and folder transports; add new transports there.

## Notes

* Tests that touch HOME use `CC_SWITCH_TEST_HOME`; never point them at a real profile. CI runs the Rust tests as a non-root user, so writing to root-only paths fails the test.
* Do not assert on UI text in a specific language unless the test sets the language explicitly.
