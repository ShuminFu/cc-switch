# CC Switch — Next Phase Plan (post v3.17.0)

_Snapshot: `main` @ `613fef7`, 2026-12-13. Basis: audit of `src-tauri/src` (proxy, services, database, commands), `src/` and `tests/`, CI config. Line numbers are as of this snapshot and will drift._

## 1. Where the codebase is

| Metric | Value |
|---|---|
| Source (Rust + TS/TSX) | ~250k lines |
| Largest Rust files | `services/proxy.rs` 7.2k, `commands/misc.rs` 5.4k (only 12 commands), `proxy/forwarder.rs` 4.8k, `services/usage_stats.rs` 4.2k, `services/provider/mod.rs` 4.0k |
| Largest TS files | `ProviderForm.tsx` 2.6k, `openclawProviderPresets.ts` 2.5k, `WebdavSyncSection.tsx` 1.9k, `SessionManagerPage.tsx` 1.8k, `App.tsx` 1.7k |
| `.unwrap()` in Rust | ~1,240 (most in tests; a handful in request paths) |
| `any` in TS | 79 |
| Rust tests | ~2,060 `#[test]` fns + 12 integration files |
| Frontend lint | **No ESLint configured** (existing `eslint-disable` comments are unenforced) |
| Code splitting | **No `React.lazy` anywhere**; recharts, CodeMirror, flexsearch, prettier, all presets and all 4 locales load at startup |
| i18n | `zh-TW` is missing 30 keys (all `settings.tool*`) |
| MSRV | `Cargo.toml` says `rust-version = 1.85`, toolchain pins `1.95`, CI never checks 1.85 |

**Overall:** The product surface keeps growing (Grok Build, Hermes, OpenClaw, Codex bridges). Quality controls haven't kept up. Each new client or bridge is added by copy-paste: SSE loops are duplicated 8×, vendor presets 6–7×, and auth stores 2×. Meanwhile the god-files keep growing. There are also a few real **security holes** in the import and launch paths.

## 2. Phases

| Phase | Theme | Goal / exit criteria | Tickets |
|---|---|---|---|
| **0** (1 sprint, hotfix → v3.17.1) | Security & data integrity | No zip-slip, no world-readable secrets, no arbitrary SQL from sync. Fuzz/malicious-fixture tests added. | CCS-001 – 010 |
| **1** (1–2 sprints) | Correctness & stability | No panics or hangs reachable from user input or upstream. Provider switch is transactional. Streaming and non-streaming outputs agree. | CCS-011 – 036 |
| **1** (parallel) | Guardrails | ESLint, renderer build, coverage gates and i18n parity run in CI, so phases 2–3 can't regress. | CCS-037 – 042 |
| **2** (2–3 sprints) | Backend structure | Proxy/SSE primitives deduplicated. `misc.rs`, `lib.rs` and `services/proxy.rs` split. Typed errors end to end. | CCS-043 – 072 |
| **3** (2–3 sprints) | Frontend architecture & perf | God-components split, presets data-driven, lazy loading, ErrorBoundary, a11y. | CCS-073 – 094 |
| **4** (continuous) | Test debt | Coverage for untested modules, migration chain, parity fixtures. | CCS-095 – 100 |

**Sequencing rules**
- Phase 0 ships as a patch release before anything else.
- Guardrail tickets (037–042) land early, because the phase 2–3 refactors depend on them.
- Refactors are **behaviour-preserving PRs**: no feature changes mixed in. Each split PR should be mostly moves (review with `git diff --color-moved`).
- Start the SSE primitive work (CCS-043) before the streaming state-machine refactors (CCS-046/047). Those refactors are much smaller once the shared decoder exists.
- Freeze new per-app copy-paste: new clients must use the vendor registry (CCS-084) and the provider-form strategy registry (CCS-076) once those land.

**Priority key:** P0 = security/data loss · P1 = user-visible bug / stability · P2 = maintainability · P3 = polish.
**Size key:** S ≤ ½ day · M ≤ 2 days · L ≤ 1 week.

---

## 3. Tickets

### Phase 0 — Security & data integrity

#### CCS-001 · P0 · S · Zip-slip in skill repo archive extraction
- **Where:** `src-tauri/src/services/skill.rs:2274-2305` (`download_and_extract`)
- **Problem:** `dest.join(relative_path)` uses the raw `file.name()` after stripping the root prefix. An entry `root/../../x` writes outside the temp dir.
- **Fix:** Use `file.enclosed_name()` (as `extract_local_zip` already does at :2697) and reject any path that doesn't stay under `dest`. Validate symlink targets the same way.
- **Done when:** A malicious-zip test with `..`, absolute paths and an outward symlink fails cleanly.

#### CCS-002 · P0 · M · Unbounded skill archive download/extraction (zip bomb)
- **Where:** `services/skill.rs:2255-2257`, `:2695-2717`
- **Problem:** The whole download is buffered in memory, and extraction has no cap on total bytes or entry count.
- **Fix:** Stream the download to a temp file. Enforce limits on max download bytes, max uncompressed bytes and max entries, with clear errors.

#### CCS-003 · P0 · S · Provider API keys written to predictable, world-readable temp file
- **Where:** `commands/misc.rs:2720-2775` (`launch_terminal_with_env`)
- **Problem:** The file is named `claude_{providerId}_{pid}.json` in the shared `/tmp` and written with `fs::write`, so it is 0644. Other users can read it, and the predictable name allows symlink and pre-creation attacks.
- **Fix:** Use `tempfile::Builder` with a random name, `O_EXCL` and 0600, under the app config dir. Delete the file after the launch.

#### CCS-004 · P0 · S · Unsanitized `providerId` used in a filesystem path
- **Where:** `commands/misc.rs:2724-2728`
- **Problem:** A frontend-supplied id is interpolated into a filename, so path traversal is possible.
- **Fix:** Remove the id from the filename (covered by CCS-003's random name), or pass it through `sanitize_provider_name` (`config.rs:240`).

#### CCS-005 · P0 · M · `atomic_write` is not durable and briefly exposes secrets
- **Where:** `src-tauri/src/config.rs:297-345`
- **Problem:**
  - New files are created with umask perms; perms are only copied when a target already exists.
  - There is no `sync_all()` before the rename.
  - On Windows the code does `remove_file` then `rename`, which is not atomic.
- **Fix:** Use `NamedTempFile` in the same dir with 0600 (or the target's mode), fsync the file and its directory, then `persist()` (ReplaceFileW on Windows).
- **Done when:** A unix test asserts 0600 on newly created credential files.

#### CCS-006 · P0 · S · Credential live files not consistently 0600
- **Where:** `gemini_config.rs:156-189` (chmod after write: race), `codex_config.rs:244` (`auth.json` never chmod'd), Claude settings with keys.
- **Fix:** Add a `write_secret_file()` helper (built on CCS-005) and use it for every credential-bearing live file.

#### CCS-007 · P0 · M · SQL import from WebDAV/S3 can execute arbitrary SQL
- **Where:** `database/backup.rs:120-122`, validation at `:166`
- **Problem:** `execute_batch` runs untrusted sync payloads after only a header-prefix check. `ATTACH DATABASE '/any/path'` or `VACUUM INTO` can create files anywhere.
- **Fix:** On `temp_conn`, set `SQLITE_LIMIT_ATTACHED=0` and install an authorizer that denies ATTACH, PRAGMA writes and VACUUM. Longer term, parse the dump into an allowlist of INSERT statements.
- **Done when:** A test shows a payload with `ATTACH` is rejected.

#### CCS-008 · P0 · S · Skill directory copy follows symlinks / unbounded recursion
- **Where:** `services/skill.rs:2314-2330` (`copy_dir_recursive`)
- **Problem:** `path.is_dir()` follows symlinks, so a copy can pull in files from outside the tree or loop forever.
- **Fix:** Use `symlink_metadata`, skip symlinks (or validate them against the root), and add a depth limit.

#### CCS-009 · P1 · S · Consolidate safe-filename validation
- **Where:** `database/backup.rs:553-560, 604`, `services/skill.rs:2396-2408`
- **Problem:** The `..`, `/` and `\` checks are duplicated, and none of them reject absolute or drive-prefixed (`C:`) names.
- **Fix:** One `validate_safe_filename()` with unit tests, used everywhere.

#### CCS-010 · P1 · S · Panic on non-ASCII S3 credentials
- **Where:** `services/s3.rs:145-147, 226, 380`
- **Problem:** `authorization.parse().unwrap()` panics on user-entered keys with non-ASCII or control characters.
- **Fix:** Use `HeaderValue::from_str(..)?` and make `sign_request` return `Result`.

### Phase 1 — Correctness & stability

#### CCS-011 · P1 · M · Provider switch is not transactional
- **Where:** `services/provider/mod.rs:2672-2683` (`switch_normal`)
- **Problem:** The current provider is persisted to settings and the DB *before* `write_live_with_common_config`. If the write fails, the UI shows the new provider while the live file still holds the old config.
- **Fix:** Write the live file first and persist after, or roll back `set_current_provider` on failure. Add a failure-injection test.

#### CCS-012 · P1 · S · Codex live-write rollback errors are swallowed
- **Where:** `codex_config.rs:244-255`
- **Problem:** `let _ = atomic_write(..)` and `let _ = delete_file(..)` mean a failed rollback can leave `config.toml` and `auth.json` mismatched without any log.
- **Fix:** Log rollback failures and return a combined error, following the pattern in `services/provider/mod.rs:~2712`.

#### CCS-013 · P1 · M · Unversioned schema changes with ignored errors
- **Where:** `database/schema.rs:367-404` (`create_tables_on_conn`)
- **Problem:** `let _ = conn.execute("ALTER TABLE …")` runs outside the `SAVEPOINT schema_migration`, so real failures are hidden and the schema drifts outside versioning.
- **Fix:** Move these into numbered migrations, or at minimum log errors and run them inside the savepoint.

#### CCS-014 · P1 · S · One panic permanently disables the database
- **Where:** `database/mod.rs:64-70` (`lock_conn!`)
- **Problem:** A poisoned mutex is turned into a permanent `AppError::Database` until the app restarts.
- **Fix:** Recover with `PoisonError::into_inner()` (SQLite state is transactional) or switch to `parking_lot::Mutex`.

#### CCS-015 · P1 · S · Skill branch retries reuse a dirty temp dir and leak it on failure
- **Where:** `services/skill.rs:2200-2236` (`download_repo`)
- **Problem:** When `main` fails partway, `master` is extracted into the same dir, mixing the two trees. If every branch fails, the `keep()`'d dir is never removed.
- **Fix:** Use a fresh `TempDir` per attempt and keep the RAII guard instead of `keep()`.

#### CCS-016 · P1 · S · Temp dirs leak on early-return error paths
- **Where:** `services/skill.rs:2537-2553` (`install_from_zip`), `:675-701`, `:978-1064`
- **Fix:** Have the extract functions return a `TempDir` or a drop guard, so cleanup happens automatically on `?`.

#### CCS-017 · P1 · M · Proxy `update_config` restart can lose track of a running server
- **Where:** `services/proxy.rs:3051-3075`
- **Problem:** `server_guard.take()` runs before `stop()`. If stop or port persistence fails, `self.server` is `None` while the listener may still be alive.
- **Fix:** Take only after a successful stop, or restore the handle on error. Add tests for each failure branch.

#### CCS-018 · P1 · S · Failover switch dedup marker is not cancellation-safe
- **Where:** `proxy/failover_switch.rs:52-69` (`try_switch`)
- **Problem:** If the future is dropped mid-`do_switch`, the key stays in `pending_switches` forever, so every later switch for that app is skipped.
- **Fix:** Use an RAII guard that removes the key in `Drop`.

#### CCS-019 · P2 · S · `provider-switched` event emitted when nothing switched
- **Where:** `proxy/failover_switch.rs:117-126`
- **Fix:** Emit only when `switched == true`.

#### CCS-020 · P1 · M · Header-case capture is per connection, not per request
- **Where:** `proxy/server.rs:159-174`
- **Problem:** `stream.peek()` runs once per TCP connection, so keep-alive requests reuse the first request's header casings. A single peek may also return only part of the headers.
- **Fix:** Capture casing per request (hyper `preserve_header_case` or a per-request parse), or peek until `\r\n\r\n` with a timeout.

#### CCS-021 · P1 · S · Malformed client bodies return 500 instead of 400
- **Where:** `proxy/handlers.rs:172/175, 704/708, 794/798, 909/913, 1735/1743`
- **Fix:** One `read_json_body()` helper that returns `ProxyError::InvalidRequest`. Replace all 5 copies.

#### CCS-022 · P1 · S · Gemini `finish_reason` mapping differs between streaming and non-streaming
- **Where:** `proxy/providers/streaming_gemini.rs:18` vs `transform_gemini.rs:1142`
- **Problem:** For an unknown reason with tool calls, streaming returns `tool_use` and non-streaming returns `end_turn`.
- **Fix:** One shared mapping, tested from both paths.

#### CCS-023 · P1 · S · OpenAI `finish_reason`→`stop_reason` mapping has drifted
- **Where:** `proxy/providers/streaming.rs:701` (ignores `has_tool_use`) vs `transform.rs:644-659`
- **Fix:** One `map_openai_finish_reason(reason, has_tool_use)` used by both.

#### CCS-024 · P1 · M · Multi-line SSE `data:` fields parsed incorrectly
- **Where:** `proxy/providers/streaming.rs:185-187`, `response_processor.rs:749`, `response_handler.rs:90`
- **Problem:** Each `data:` line is parsed as separate JSON. The SSE spec (and `handlers.rs:1997 sse_block_parts`) joins the lines with `\n`.
- **Fix:** Resolved by the shared decoder (CCS-043). Add a regression test for a multi-line data event.

#### CCS-025 · P1 · S · SSE frames silently emit an empty `data:` on serialization failure
- **Where:** 20 sites in `streaming.rs`, 35 in `streaming_responses.rs` (`serde_json::to_string(..).unwrap_or_default()`)
- **Fix:** A shared `sse::encode(event, &Value) -> Bytes` that logs on failure and emits an error event. Delete the local `anthropic_sse` and `encode_sse` helpers.

#### CCS-026 · P1 · S · Replace fragile `unwrap`/`expect` in production paths
- **Where:**
  - `proxy/providers/claude.rs:213,219`
  - `transform_codex_anthropic.rs:411,839`
  - `proxy/handlers.rs:2138`
  - `services/proxy.rs:146-157`
  - `hermes_config.rs:285`
- **Problem:** Each relies on a check made separately from the access, so a refactor can turn it into a panic.
- **Fix:** Use `if let` or `let-else` so the check and the access are one step. Add `clippy::unwrap_used` as a warning for non-test code in `proxy/`.

#### CCS-027 · P2 · S · Subscription credential `expect` relies on a cross-value invariant
- **Where:** `services/subscription.rs:1260, 1296, 1338`
- **Fix:** Make `Valid` carry the token (`CredentialStatus::Valid(token)`), which removes the `expect`.

#### CCS-028 · P1 · M · `block_on` in sync `switch_provider` can freeze the UI
- **Where:** `services/provider/mod.rs:75, 83, 2299-2338, 2534-2578`; the command at `commands/provider.rs:103`
- **Problem:** A sync Tauri command runs on the main thread and `block_on`s async locks and DB futures, so the UI can freeze or deadlock.
- **Fix:** Make `switch` and `update` async end to end, or make the command async and wrap the work in `spawn_blocking`.

#### CCS-029 · P2 · M · `async fn` DAO methods do blocking SQLite IO
- **Where:** `database/dao/proxy.rs:810` (`get_live_backup`) and similar
- **Fix:** Make them sync, and call them through `spawn_blocking` from async contexts.

#### CCS-030 · P1 · S · `get_tool_versions` blocks the runtime and probes tools serially
- **Where:** `commands/misc.rs:153-178`
- **Fix:** Wrap the probes in `spawn_blocking` and run them in parallel with `join_all`, as `probe_tool_installations` does.

#### CCS-031 · P1 · S · CLI probes and lifecycle actions have no timeout
- **Where:** `commands/misc.rs:217, 236, 1009-1012, 1239, 1669, 1894`
- **Problem:** A CLI that hangs (auth prompt, broken shim) hangs the command forever.
- **Fix:** Add a timeout with kill on expiry (tokio `Command` + `timeout`, or `wait-timeout`).

#### CCS-032 · P1 · S · RwLock held across an OAuth token refresh
- **Where:** `proxy/forwarder.rs:1571, 1622`
- **Problem:** The `copilot_state` / `codex_state` read guard stays held across `get_valid_token_for_account().await` (an HTTP refresh), so login and logout block.
- **Fix:** Clone the `Arc` out of the guard and drop the guard before the await.

#### CCS-033 · P1 · S · Global circuit-breaker write lock held across a DB query
- **Where:** `proxy/provider_router.rs:243-266`
- **Fix:** Load the config before taking the write lock, then double-check and insert.

#### CCS-034 · P2 · S · Circuit-breaker map never shrinks and caches fallback config forever
- **Where:** `proxy/provider_router.rs:20, 263`
- **Fix:** Prune breakers on provider delete or config change, and don't cache the `default()` used when the config failed to load.

#### CCS-035 · P1 · M · Unbounded SSE buffer with O(n²) rescans
- **Where:** `proxy/sse.rs:8` (`take_sse_block`) and every caller
- **Problem:** An upstream that never sends `\n\n` grows the buffer without bound, and every chunk rescans it from the start.
- **Fix:** Cap the event size (e.g. 8 MiB) with an error when exceeded, and track the last scan offset. Implement this in CCS-043.

#### CCS-036 · P1 · M · No size cap on upstream bodies; no timeout when failover is off
- **Where:** `proxy/hyper_client.rs:163` (`bytes()`), `response_processor.rs:89`
- **Problem:** With failover off, `body_timeout` is `ZERO`, so a stalled upstream hangs the request forever. There is also no limit on body size.
- **Fix:** Use `http_body_util::Limited` and always apply an upper-bound timeout.

### Phase 1 (parallel) — Guardrails

#### CCS-037 · P1 · M · Introduce ESLint
- **Where:** repo root, `package.json`, CI
- **Problem:** No ESLint is configured, yet there are `eslint-disable` comments in `AboutSection.tsx:424`, `lib/userAgent.ts:14` and `lib/requestOverrides.ts:72`.
- **Fix:**
  - Add `eslint.config.js` with typescript-eslint, react-hooks and jsx-a11y.
  - Add a `pnpm lint` script and a CI step.
  - Start with `no-explicit-any` as a warning and react-hooks rules as errors.
  - Add `no-restricted-imports` for `@tauri-apps/api/core` outside `src/lib/api`.

#### CCS-038 · P1 · S · CI: build the renderer, enforce coverage, format-check tests
- **Where:** `.github/workflows/ci.yml`, `package.json`
- **Fix:**
  - Add a `pnpm build:renderer` step.
  - Run `vitest run --coverage` with thresholds (ratchet upward).
  - Extend the prettier glob to `tests/**`.

#### CCS-039 · P1 · S · Fill zh-TW gaps and add a locale key-parity test
- **Where:** `src/i18n/locales/zh-TW.json`
- **Problem:** 30 keys are missing (`settings.tool*`, `settings.updateAllTools`, …). zh-TW also has 2 keys that en lacks (`settings.oneClickInstall`, `providerForm.partnerPromotion.aicoding`).
- **Fix:** Translate the missing keys, reconcile the extras, and add a vitest that asserts identical key sets across all locales.

#### CCS-040 · P2 · S · Verify the declared MSRV in CI
- **Where:** `src-tauri/Cargo.toml` (`rust-version = 1.85.0`), `rust-toolchain.toml` (`1.95`)
- **Fix:** Add a `cargo +1.85 check` job, or bump `rust-version` to the real minimum.

#### CCS-041 · P2 · S · Move tests out of `src/`
- **Where:** `src/utils/grokBuildConfig.test.ts`, `providerConfigUtils.test.ts`, `providerIcon.test.ts`, `src/lib/version.test.ts`
- **Fix:** Move them to `tests/utils` and `tests/lib`, and exclude test files from the app tsconfig.

#### CCS-042 · P2 · M · Remove blanket `#[allow(dead_code)]` and dead proxy modules
- **Where:** ~60 allows (`proxy/usage/parser.rs`, `providers/gemini_shadow.rs`, `providers/mod.rs`, `proxy/mod.rs:40-59`)
- **Dead code:**
  - Placeholder or unused modules: `proxy/health.rs` (placeholder), `proxy/response_handler.rs` (entirely unused), `providers/models/{anthropic,openai}.rs`.
  - Never-constructed items: `error.rs:189 categorize_error` and the variants `StreamIdleTimeout` and `ClientAbort`.
- **Fix:** Delete the dead code and drop the allows so the compiler reports dead code again.

### Phase 2 — Backend structure

#### CCS-043 · P2 · M · Shared `SseDecoder` replaces 8 copy-pasted decode loops
- **Where:** `forwarder.rs:2365`, `response_handler.rs:86`, `response_processor.rs:743`, `streaming.rs:179`, `streaming_gemini.rs:264`, `streaming_codex_chat.rs:742`, `streaming_codex_anthropic.rs:684`, `streaming_responses.rs:333`
- **Fix:** `proxy/sse.rs::SseDecoder { feed(&[u8]) -> impl Iterator<SseEvent> }`. It is UTF-8 safe, joins multi-line data, and caps sizes. Resolves CCS-024 and CCS-035.

#### CCS-044 · P2 · L · Split `forward()` (~1,120 lines)
- **Where:** `proxy/forwarder.rs:1114-2234`
- **Fix:** Extract `build_request`, `resolve_auth_headers`, `select_transport` (hyper vs reqwest) and `send_with_timeouts`, and unit-test each one.

#### CCS-045 · P2 · L · Make `forward_with_retry_inner` (~730 lines) an explicit retry state machine
- **Where:** `proxy/forwarder.rs:386`
- **Fix:** A `RetryLoop` struct with `attempt`, `classify`, `record_breaker` and `advance` steps.

#### CCS-046 · P2 · L · Extract the Responses→Anthropic stream state machine
- **Where:** `proxy/providers/streaming_responses.rs:293-1538` (a single ~1,245-line `async_stream!`)
- **Fix:** A `ResponsesToAnthropicState::handle_event(&mut self, ev) -> Vec<Bytes>`, unit-tested without a live stream.

#### CCS-047 · P2 · M · Same state extraction for the OpenAI and Gemini stream converters
- **Where:** `streaming.rs:149` (~526 lines), `streaming_gemini.rs:237` (~346 lines)

#### CCS-048 · P2 · M · Shared `ResponsesEmitter` for the Codex streaming state machines
- **Where:** `base_response`, `ensure_response_started`, `has_substantive_output` and `failed_event` are duplicated in `streaming_codex_chat.rs` and `streaming_codex_anthropic.rs`. `extract_chat_sse_error` (`:824`) and `extract_anthropic_sse_error` (`:508`) are near-identical.
- **Fix:** Put the shared emitter and one `sse::extract_error` in `codex_chat_common.rs` / `sse.rs`.

#### CCS-049 · P2 · M · Generic OAuth `AccountStore<T>` and `ManagedTokenProvider`
- **Where:**
  - `copilot_auth.rs` and `codex_oauth_auth.rs` duplicate `write_store_atomic`, `load_from_disk_sync`, `sorted_accounts`, `fallback_default_account_id` and `is_expiring_soon`.
  - `forwarder.rs:1566-1660` copy-pastes the token resolution for both providers.
- **Fix:** A shared store generic over the account type, plus a trait so the forwarder has one `resolve_managed_auth`.

#### CCS-050 · P2 · S · Single ProxyError→HTTP status table
- **Where:** `proxy/error.rs:80-160` (has an `unreachable!` at :159) vs `error_mapper.rs:19`
- **Fix:** Make `IntoResponse` delegate to `map_proxy_error_to_status`.

#### CCS-051 · P2 · S · One body-timeout policy
- **Where:**
  - `forwarder.rs:2243-2257` and `response_processor.rs:89-100` duplicate the read timeout.
  - The `auto_failover_enabled && timeout > 0` expression is repeated at `handlers.rs:512, 1097, 1251, 1473` and `response_processor.rs:218`.
- **Fix:** `AppProxyConfig::body_timeout()` plus one `read_body_with_timeout()`.

#### CCS-052 · P2 · M · Generic transform-handler pipeline
- **Where:** `handlers.rs:370` (`handle_claude_transform`, ~267 lines), `:987`, `:1220`
- **Problem:** Each handler repeats setup → forward → stream/non-stream split → usage log.
- **Fix:** `run_transform_pipeline<T: TransformSpec>`.

#### CCS-053 · P2 · M · Move SSE→JSON aggregators out of `handlers.rs`
- **Where:** `handlers.rs:2022` (`chat_sse_to_response_value`, ~261 lines), `:1814`, `:2295` (`merge_tool_call_delta`, duplicated from `streaming.rs`)
- **Fix:** Move them under `providers/` and share one accumulator type with the streaming converters.

#### CCS-054 · P2 · M · Shared Codex tool-mapping module
- **Where:** `transform_codex_chat.rs` (3.5k lines) and `transform_codex_anthropic.rs` (2.7k) both define `TOOL_SEARCH_PROXY_NAME` and duplicate the custom-tool handling.
- **Fix:** Add `providers/codex_tools.rs`, and split `convert_input_to_messages` (~222 lines) and `responses_request_to_anthropic` (~213 lines) per item type.

#### CCS-055 · P2 · S · Centralise proxy tunables and spoofed client identities
- **Where:**
  - `http_client.rs:218-221` (600 s / 30 s / pool 10 / 60 s keepalive)
  - `forwarder.rs:2096` (600 s), `:2129` (24 h), `:1470`, `:2750` (`claude-cli/1.0.119`)
  - `server.rs:235, 368` (200 MiB)
  - `copilot_auth.rs:136-139` (`vscode/1.110.1`, `copilot-chat/0.38.2`)
  - `gemini_shadow.rs:119`, `codex_chat_history.rs:10`
- **Fix:** A `proxy/constants.rs` for the values, with the user-tunable ones moved into `ProxyConfig`. Keep the client versions in one place so they're easy to bump.

#### CCS-056 · P2 · L · Split `services/proxy.rs` (7.2k lines) and add a `HotSwitchTxn`
- **Where:** `sync_live_config_to_provider` (:973), `set_takeover_for_app` (:730), `hot_switch_provider_inner` (:2404), and the 6-parameter `rollback_hot_switch_preparation` (:433). Tests start at :3181.
- **Fix:** Per-app takeover modules (claude/codex/gemini/…), a transaction struct that holds the rollback state, and tests in `services/proxy/tests.rs`.

#### CCS-057 · P2 · M · Extract tool-version probing from `commands/misc.rs`
- **Where:** `commands/misc.rs:716-1290` (semver, npm/GitHub/PyPI latest, WSL probe). The whole file is 5.4k lines with only 12 commands.
- **Fix:** `services/tool_version.rs` plus a thin `commands/tool_versions.rs`. Move the related tests too.

#### CCS-058 · P2 · M · Extract CLI search paths and install enumeration
- **Where:** `commands/misc.rs:1290-2600` (mise/nvm/Windows managers, installation enumeration, brew/npm upgrade commands, conflict detection)
- **Fix:** `services/tool_install/{search_paths,installations,commands}.rs`, with the related tests.

#### CCS-059 · P2 · M · Extract terminal launchers per OS
- **Where:** `commands/misc.rs:2600-3525` (Terminal/iTerm2/Ghostty/Warp, Linux, Windows)
- **Fix:** Move them under `session_manager/terminal/` with one file per OS. Also remove the duplicate base-URL env push at `misc.rs:642-660`.

#### CCS-060 · P2 · S · One tested `shell_quote` module
- **Where:** `commands/misc.rs:706-716, 2000-2075, 2845-2871, 3271-3312` (POSIX, batch, AppleScript and Windows quoting)
- **Fix:** Consolidate into one module with property tests for each quoting dialect.

#### CCS-061 · P2 · M · Break up the 880-line `lib.rs` setup closure
- **Where:** `lib.rs:318-1200`
- **Fix:** Named steps: `init_logging`, `init_database_or_recover`, `run_first_launch_imports`, `register_deeplinks`, `build_tray`, `spawn_startup_tasks`.

#### CCS-062 · P3 · S · Group command registration by domain
- **Where:** `lib.rs:1201-1529` (~330 hand-edited lines in `generate_handler!`)
- **Fix:** A per-module `handlers!()` macro, combined in one place.

#### CCS-063 · P2 · M · Move model-pricing seed data out of `schema.rs`
- **Where:** `database/schema.rs:1516-2746` (~1,200 lines of tuples)
- **Fix:** An `include_str!` JSON/TOML data file plus a validation test (no duplicate model ids, non-negative prices).

#### CCS-064 · P2 · S · One backup rotate-and-write helper
- **Where:** `hermes_config.rs:363-400`, `openclaw_config.rs:385-420`, `database/backup.rs:337`, `services/config.rs:17-41`, `services/skill.rs:2370`
- **Fix:** `backup::rotate_and_write(dir, prefix, ext, contents, keep)`.

#### CCS-065 · P3 · S · Shared crypto utilities
- **Where:** `coding_plan.rs:802-815` (`volc_hmac_sha256`, `volc_sha256_hex`) duplicates `s3.rs:95`.
- **Fix:** A `crypto_util` module.

#### CCS-066 · P2 · L · Commands return `AppError`, not `String`
- **Where:** `commands/*.rs` (258 `map_err(|e| e.to_string())`, ~200 `Result<_, String>`)
- **Problem:** `AppError` is already `Serialize` with localized variants, but the commands flatten it to a string.
- **Fix:** Migrate the commands domain by domain. The frontend then gets structured `{kind, message}` errors. Prerequisite for CCS-091.

#### CCS-067 · P2 · M · Replace the skill service's JSON-in-string error protocol
- **Where:** `services/skill.rs:8` (`anyhow` + `format_skill_error`)
- **Fix:** A `SkillError` / `AppError::Localized` variant.

#### CCS-068 · P2 · M · Split pricing resolution and daily trends out of `usage_stats.rs`
- **Where:** `services/usage_stats.rs:1945-2250` (`find_model_pricing*`, `strip_*`), `:835-1175` (`get_daily_trends`, ~340 lines)
- **Fix:** `services/pricing.rs`, and break the trends query into helpers.

#### CCS-069 · P3 · S · Resolve the deeplink remote-fetch TODO
- **Where:** `deeplink/provider.rs:595`
- **Fix:** Implement it with the same safety limits as CCS-002, or delete the dead path.

#### CCS-070 · P2 · M · Shared config-file adapter for per-app live config modules
- **Where:** `codex_config.rs` (3.5k lines), `hermes_config.rs` (2.4k), `claude_desktop_config.rs` (2.2k), `openclaw_config.rs`, `opencode_config.rs`, `gemini_config.rs`, `grok_config.rs`
- **Problem:** Each module re-implements read / atomic-write / backup / rollback.
- **Fix:** A `LiveConfigStore` trait (path, format, `secret: bool`) built on CCS-005, CCS-006 and CCS-064. Migrate one app per PR.

#### CCS-071 · P2 · M · Split `codex_history_migration.rs` (2.6k lines)
- **Fix:** Separate scanning, transformation and DB write. Add fixture-based tests for each stage.

#### CCS-072 · P3 · S · Clippy pedantic subset for the proxy crate area
- **Fix:** Enable `clippy::unwrap_used`, `expect_used`, `await_holding_lock` and `large_futures` as warnings in non-test proxy code. Fix the existing hits or `#[allow]` them with a justification.

### Phase 3 — Frontend architecture & performance

#### CCS-073 · P2 · L · Decompose `App.tsx` (1,673 lines)
- **Where:** `src/App.tsx` (25 state/effect hooks; header 1060-1580; view switch 895-970)
- **Fix:**
  - Extract `<AppHeader>`, a `useAppView` hook, a `useStartupMigrations` hook (515-560) and `<ViewRouter>`.
  - Type the panel refs (`useRef<any>` at 255-258) with exported imperative-handle types.

#### CCS-074 · P2 · S · Remove the dead session-fallback effect; hoist the app-order constants
- **Where:** `App.tsx:222-235` (a condition that can never be true), `:193-219` (`visibleApps` fallback rebuilt every render; `getFirstVisibleApp` duplicates the AppId order)
- **Fix:** Delete the dead effect. Add shared `DEFAULT_VISIBLE_APPS` and `APP_ORDER` in `appConfig`, used by `AppVisibilitySettings.tsx` too.

#### CCS-075 · P3 · S · Typed `-webkit-app-region` styles
- **Where:** `App.tsx:1064, 1069, 1143-1153, 1256, 1275, 1286` (8× `as any`)
- **Fix:** `.drag` / `.no-drag` CSS classes, or a `CSSProperties` augmentation.

#### CCS-076 · P2 · L · Per-app strategy registry for `ProviderForm` (2,578 lines)
- **Where:** `ProviderForm.tsx` (40+ `appId` branches; `handleSubmit` at :998; a six-level ternary for the default config at :384-396)
- **Fix:**
  - `providerFormStrategies: Record<AppId, {defaultConfig, FieldsComponent, useAppState, buildSubmitPayload}>`.
  - Per-app serializers in a `providerSubmit/` module, each unit-tested.

#### CCS-077 · P2 · S · Remove the sync-state-from-props effects in `ProviderForm`
- **Where:** `ProviderForm.tsx:344-376`, `:649`
- **Fix:** Remount with `key={initialData?.id ?? appId}` and initialise the state lazily.

#### CCS-078 · P1 · S · Session manager shows an empty list on backend error
- **Where:** `SessionManagerPage.tsx:192, 323` (only `isLoading` is read)
- **Fix:** Add an error state with a Retry button that calls `refetch`.

#### CCS-079 · P2 · L · Decompose `SessionManagerPage` (1,753 lines)
- **Fix:** Extract `useSessionGroupExpansion` (109-275), `useSessionSelection` (442-565), `<SessionListPane>`, `<SessionDetailPane>` (323-393) and `<BatchDeleteBar>`.

#### CCS-080 · P2 · L · Decompose `WebdavSyncSection` (1,867 lines, 28 `useState`)
- **Fix:** `<WebdavConfigForm>`, `<S3ConfigForm>`, a shared `useSyncActions(backend)` hook and a `syncPresets.ts` data file.

#### CCS-081 · P2 · M · Decompose `UsageScriptModal` (1,621 lines)
- **Fix:**
  - Move the templates to `config/usageTemplates.ts`, memoised on `t` (currently rebuilt every render at :215).
  - Put each template's tester in a `usageTesters` map.

#### CCS-082 · P2 · S · Typed `getProviderCredentials(appId, config)`
- **Where:** `UsageScriptModal.tsx:236-289` (11× `(config as any)`), which duplicates `getApiKeyFromConfig` (`providerConfigUtils.ts:155`) and the backend `resolve_usage_credentials`
- **Fix:** A single typed util with tests.

#### CCS-083 · P2 · M · Decompose `AboutSection` (1,272 lines)
- **Fix:** Extract `useToolVersions` (a ref-held loader, which removes the `exhaustive-deps` disable at :410-424), `<ToolVersionList>` and `installCommands.ts`.

#### CCS-084 · P2 · L · Data-driven vendor registry for provider presets
- **Where:** `src/config/*ProviderPresets.ts` (~11.1k lines). DeepSeek, GLM, Kimi, MiniMax, OpenRouter and TheRouter are each copied 6–7×; e.g. the DeepSeek URL appears at claudeDesktop:403, claude:342, codex:432, hermes:499, openclaw:626 and opencode:694.
- **Fix:**
  - One vendor registry (name, URLs, icon, partner flags, base endpoints), with thin per-app adapters for the protocol-specific fields.
  - Move the shared types into `presetTypes.ts`; today they live in `claudeProviderPresets.ts`.
  - A snapshot test proves the generated presets match the current ones.

#### CCS-085 · P2 · S · Preset invariant test across all apps
- **Fix:** A parameterised test over every `*ProviderPresets` export checking unique ids and names, valid URLs and required fields.

#### CCS-086 · P2 · M · Split `providerConfigUtils.ts` (1,534 lines)
- **Fix:**
  - Split into `jsonCommonConfig.ts`, `apiKeyConfig.ts` and `codexTomlEdit.ts` (the ~25 regex TOML editors).
  - Replace `any` with `unknown` and type guards.
  - Keep a single `isPlainObject`; it is duplicated in `lib/requestOverrides.ts:76` and `useGeminiCommonConfig.ts:26`.

#### CCS-087 · P2 · M · Burn down `any` (79 occurrences)
- **Order:** `UsageScriptModal` (13), `App` (12), `tomlUtils` (7), `providerConfigUtils` (6), `useTemplateValues` (6), `useCodexConfigState` (5), `McpFormModal` (5), `lib/updater` (4).
- **Done when:** `no-explicit-any` is promoted to error.

#### CCS-088 · P2 · S · Route proxy hooks through `proxyApi`
- **Where:** `hooks/useProxyStatus.ts:69, 94, 126, 176`, `hooks/useProxyConfig.ts:27`

#### CCS-089 · P2 · M · Centralise all Tauri `invoke` calls behind a typed `call<T>()`
- **Where:**
  - Direct invokes in `DatabaseUpgrade.tsx:271,282` (duplicates `settingsApi.openExternal`), `App.tsx:520,538`, `theme-provider.tsx:109`, `lib/clipboard.ts:5` and `main.tsx:79`.
  - The repeated `async x(){return await invoke(..)}` boilerplate in ~25 api files.
- **Fix:** One helper that normalises errors with `extractErrorMessage`. Unit-test it with `tests/msw/tauriMocks.ts`, and enforce it with the lint rule from CCS-037.

#### CCS-090 · P1 · M · Code-split views and heavy deps
- **Where:** `App.tsx:60-97`, `SettingsPage.tsx:51`, `ProviderForm.tsx:30-56`, `i18n/index.ts:4-7`, `UsageScriptModal.tsx:19-21`. Today flexsearch, recharts, CodeMirror, prettier, every preset file and all 4 locales load at startup.
- **Fix:**
  - `React.lazy` the views and load presets per app.
  - `await import()` prettier in the format handler.
  - Lazy-load non-active locales.
  - Add `manualChunks` in `vite.config.ts`.
- **Done when:** The initial JS bundle is measured before and after and recorded in the PR.

#### CCS-091 · P1 · S · Add ErrorBoundaries
- **Where:** `src/main.tsx` (none exist)
- **Problem:** Any render exception white-screens the app.
- **Fix:** A root boundary plus one per lazy view, with Reload and Copy-diagnostics actions.

#### CCS-092 · P2 · M · Backend error codes instead of matching Chinese substrings
- **Where:** `src/utils/errorUtils.ts:45-60+` (`translateMcpBackendError` matches e.g. "MCP 服务器 ID 不能为空")
- **Fix:** Map the `AppError` kinds (CCS-066) to i18n keys.

#### CCS-093 · P2 · M · i18n hygiene: hard-coded strings and misleading fallbacks
- **Where:**
  - Hard-coded strings: `contexts/UpdateContext.tsx:94` ("检查更新失败") and `main.tsx:53`.
  - `t("k") || "中文"` fallbacks that never fire: `UsageScriptModal.tsx:373-406` and 7 sites in `McpConfirmation.tsx`.
  - ~140+ Chinese `defaultValue`s even though `fallbackLng` is `en` (`CodexFormFields` 53, `SessionManagerPage` 48, `AutoFailoverConfigPanel` 37).
- **Fix:** Route the strings through `t`, strip the `defaultValue`s, and add i18next-parser to CI.

#### CCS-094 · P2 · M · Accessibility pass on icon buttons
- **Where:** 98 `size="icon"` buttons vs 46 `aria-label`s. Worst offenders: `ProviderActions.tsx`, `SessionManagerPage.tsx`, `UniversalProviderCard.tsx`; also `App.tsx:1157-1170, 1566-1572` and `OpenCodeFormFields.tsx:782-787`.
- **Fix:** Add labels, and make `aria-label` required by type when `size="icon"` in `components/ui/button.tsx`.

### Phase 4 — Test debt

#### CCS-095 · P1 · M · Malicious-archive and filesystem-safety test suite
- **Covers:** `download_and_extract`, `extract_local_zip`, `resolve_symlinks_in_dir`, `install_from_zip`, `copy_dir_recursive`
- **Cases:** `..` entries, absolute paths, outward symlinks, symlink loops, a zip bomb within limits. Locks in CCS-001, 002, 008, 015 and 016.

#### CCS-096 · P1 · M · Complete migration-chain tests
- **Where:** `database/schema.rs:430-515`. These steps are untested: `v5→6`, `v6→7`, `v7→8`, `v8→9`, `v11→12`.
- **Fix:** A table-driven test where a fixture at each version N migrates to `SCHEMA_VERSION` and passes integrity checks.

#### CCS-097 · P1 · M · Streaming vs non-streaming parity fixtures
- **Fix:** Feed the same upstream fixtures (OpenAI chat, Responses, Gemini, Codex) through both paths and assert an identical `stop_reason`, content and usage. Catches CCS-022 and 023 class bugs.

#### CCS-098 · P2 · M · Tests for untested proxy modules
- **Where:** `failover_switch.rs` (dedup and cancellation), `switch_lock.rs`, `server.rs` (routing table, header case, stop timeout), `handler_config.rs`, `codex_chat_common.rs`, `adapter.rs`, and the `IntoResponse` impl in `error.rs`.

#### CCS-099 · P2 · M · Backend service coverage gaps
- **Where:** `services/subscription.rs` (1,372 lines, 1 test: quota parsing and credential status), `commands/skill.rs` (0 tests), `services/s3.rs` signing (known AWS SigV4 vectors).

#### CCS-100 · P2 · L · Frontend coverage gaps
- **Untested today:** `DeepLinkImportDialog` (730 lines), `ProxyPanel` (755), `UniversalProviderFormModal` (724), `CodexFormFields` (1,027), `PromptPanel`, `UnifiedMcpPanel`, `ProfileSwitcher`, `AgentsPanel`, `WorkspaceFilesPanel`, `UpdateContext`; hooks `useSessionSearch` and `useBackupManager`; utils `errorUtils` and `formatters`. `UsageScriptModal` has only one test file referencing it.
- **Fix:** Prioritise the credential and test flows in `UsageScriptModal`, then `DeepLinkImportDialog` and `CodexFormFields`.

---

## 4. Summary by priority

| Priority | Count | Tickets |
|---|---|---|
| P0 | 8 | 001–008 |
| P1 | 33 | 009–018, 020–026, 028, 030–033, 035–039, 078, 090, 091, 095–097 |
| P2 | 54 | 019, 027, 029, 034, 040–061, 063–064, 066–068, 070–071, 073–074, 076–077, 079–089, 092–094, 098–100 |
| P3 | 5 | 062, 065, 069, 072, 075 |

**Recommended first sprint:** 001–010 (security patch release), 037–039 (guardrails), 028 and 031 (UI freezes and hangs), 091 (ErrorBoundary).
