# CC Switch — Next-Phase Tickets

Companion to [README.md](./README.md). All references are relative to the repo root at baseline commit `613fef7`; `src-tauri/src/` is abbreviated `rs/`.

**Legend**
- **Type:** `fix` · `refactor` · `feature` · `chore` · `docs` · `test`
- **Priority:**
  - `P0`: must ship in the next patch release.
  - `P1`: in the current milestone.
  - `P2`: next milestone.
  - `P3`: opportunistic.
- **Size:**
  - `S`: up to 1 day.
  - `M`: 2–4 days.
  - `L`: 1–2 weeks.
  - `XL`: more than 2 weeks; split it before starting.
- **Milestone:** M0 Hardening · M1 Proxy reliability · M2 Backend foundations · M3 Frontend foundations · M4 Features · CI (continuous)

> ⚠️ **Security tickets (SEC-\*) describe exploitable issues.** If the repository is public, file them as private GitHub Security Advisories (see `SECURITY.md`), not public issues, until the fix is released.

---

## SEC — Security

### SEC-01 · Zip-slip path traversal in skill archive extraction
`fix` · **P0** · security, skills · Size **S** · **M0**

**Evidence**
- `rs/services/skill.rs:2276-2303` strips the root prefix from `file.name()` and then calls `dest.join(relative_path)` without validating the path.
  - An entry such as `repo-main/../../../.zshrc` writes outside `dest`.
  - The symlink pass, `resolve_symlinks_in_dir` (`:2306`), copies link targets that also come from the archive.
- Other extractors already do this correctly with `enclosed_name()`: `skill.rs:2697` and `rs/services/webdav_sync/archive.rs:115`.
- Skill repos can be added by deeplink with `enabled` defaulting to true (`rs/deeplink/skill.rs:42`).
- The whole download is buffered in memory with no size cap (`skill.rs:2255`).

**Proposal**
1. Use `file.enclosed_name()`. Skip and log any entry that returns `None`, then strip the root from the sanitized path.
2. Check that each resolved symlink target stays inside `dest` after canonicalization. Reject absolute targets and targets that escape.
3. Cap the archive download size (e.g. 50 MB) and the total uncompressed size and entry count, to guard against zip bombs.
4. Extract one shared `safe_extract_zip(archive, dest, opts)` helper and use it at all three call sites.

**Acceptance criteria**
- [ ] A unit test with a crafted zip containing `../` entries and an escaping symlink: nothing is written outside `dest`, and an error or warning is returned.
- [ ] A unit test with an over-limit archive gets a clear `ARCHIVE_TOO_LARGE` error.
- [ ] All three extract sites use the shared helper.

**Depends on:** —

---

### SEC-02 · MCP deeplink import writes unvalidated commands to every app's live config
`fix` · **P0** · security, mcp, deeplink · Size **M** · **M0**

**Evidence**
- `rs/deeplink/mcp.rs:96-138` builds an `McpServer` from base64 JSON and calls `McpService::upsert_server`. That persists the server and syncs it into the live config of each enabled app, so any stdio `command` and `args` are accepted.
- `rs/mcp/validation.rs:8` `validate_server_spec` is only called when importing from live files (`rs/mcp/codex.rs:214` etc.), never on upsert.
- The parsed `enabled` deeplink parameter (`rs/deeplink/parser.rs:285`) is ignored for MCP, so the target apps are always enabled.

**Proposal**
1. Call `validate_server_spec` inside `McpService::upsert_server`, so every entry point is covered.
2. Respect `enabled=false` in deeplinks: import the server but leave every app disabled.
3. In `DeepLinkImportDialog`, show the exact `command`, `args`, `env` keys and URL, with a "this will run a local program" warning, and require explicit confirmation per server. Check what the dialog shows today and close the gaps.
4. Default MCP servers imported by deeplink to *disabled* unless the user ticks the apps in the dialog.

**Acceptance criteria**
- [ ] An invalid spec (missing command, bad type, non-URL `url`) is rejected on upsert, with a test.
- [ ] A deeplink with `enabled=false` results in no live-config writes, with a test.
- [ ] The import dialog renders the command line and env key names, with a component test.

**Depends on:** —

---

### SEC-03 · API keys written to predictable, world-readable temp files when launching a terminal
`fix` · **P0** · security · Size **S** · **M0**

**Evidence**
- `rs/commands/misc.rs:2724-2773` writes `$TMP/claude_{provider_id}_{pid}.json`, containing every env secret, with a plain `std::fs::write`. That means:
  - default umask, typically 0644;
  - a predictable name, so a pre-planted symlink is followed;
  - `provider_id` is not sanitized in the filename.
- The launcher script is chmod 0755 (`misc.rs:2814`).
- `ANTHROPIC_BASE_URL` is pushed twice (`misc.rs:2650-2660`).

**Proposal**
1. Use `tempfile::Builder` with a random suffix. Create the file with mode 0600 on unix (`OpenOptions::mode`). On Windows, rely on the per-user `%TEMP%` ACL.
2. Sanitize `provider_id` to `[A-Za-z0-9_-]`.
3. Delete the file after the terminal process has read it: have the launcher script `rm` it after `claude --settings` starts, or use a short TTL cleanup on the next app start.
4. Set the launcher script to 0700.
5. De-duplicate the env vars.

**Acceptance criteria**
- [ ] A unix test asserts mode `0o600` on the temp file and that the file name contains no raw provider id.
- [ ] Stale `claude_*.json` files older than 1 hour are removed on startup.
- [ ] No env var appears twice.

**Depends on:** —

---

### SEC-04 · Newly created secret-bearing files get default (0644) permissions
`fix` · **P1** · security, config · Size **S** · **M0**

**Evidence**
- `rs/config.rs:323-330`: `atomic_write` only copies the mode from an *existing* target. New files are created with the umask default. This covers:
  - Claude `settings.json`, which holds `ANTHROPIC_AUTH_TOKEN`;
  - Codex `auth.json`;
  - OpenCode, OpenClaw and Hermes configs;
  - `cc-switch.db`.
- Only Gemini `.env` is forced to 0600 (`rs/gemini_config.rs:181-186`).
- `rs/settings.rs:683-690` sets `mode(0o600)`, but that only applies when the file is created, and the write truncates in place rather than being atomic.

**Proposal**
- Add `atomic_write_secret(path, data)`, which creates the temp file with mode 0600 and keeps it on rename.
- Use it for every file that can contain credentials.
- On startup, tighten the permissions of existing known secret files if they are group- or world-readable, and log once.
- Make `settings.rs` writes atomic.

**Acceptance criteria**
- [ ] A unix test: a fresh write of each secret file gives mode 0600.
- [ ] A startup permission-tightening test.
- [ ] `settings.rs` uses the atomic helper.

**Depends on:** FIX-01 (same function)

---

### SEC-05 · Proxy routes inject real credentials without authenticating the caller
`fix` · **P0** · security, proxy · Size **M** · **M0**

**Evidence**
- Only the Claude Desktop routes check a token (`rs/proxy/handlers.rs:256-283`), and that check uses a non-constant-time `!=`.
- Every other route (`/v1/messages`, `/responses`, `/chat/completions`, `/v1beta/*`, `/grokbuild/*`) forwards requests using the stored provider API key and requires no auth.
- `listen_address` accepts `0.0.0.0` (`rs/services/proxy.rs:1474-1477`). With that setting, anyone on the LAN can spend the user's API credit.

**Proposal**
1. When `listen_address` is not loopback, *require* a per-install proxy token. Accept it as a `Bearer` token or `x-api-key` header, matching the placeholder key that takeover already writes into live configs. Reject everything else with 401.
2. Compare tokens in constant time (`subtle::ConstantTimeEq`).
3. In the UI, show a red warning when binding to a non-loopback address, and ask for confirmation.
4. Optional: let loopback-only deployments enforce the token too, behind a setting.

**Acceptance criteria**
- [ ] An end-to-end test (QA-04 harness, or a minimal server test until it exists): a non-loopback bind without the token returns 401, and with the token returns 200.
- [ ] Takeover-written live configs include the token, so CLIs keep working.
- [ ] The settings UI shows the warning, and i18n strings are added for all locales.

**Depends on:** —

---

### SEC-06 · Usage scripts run in QuickJS without memory or time limits
`fix` · **P1** · security, usage · Size **S** · **M0**

**Evidence**
- `rs/usage_script.rs:33-60` creates a runtime without `set_memory_limit`, `set_max_stack_size` or an interrupt handler.
- A script containing `while(true){}` pins a worker thread forever.
- A user-pasted or deeplink-imported script is untrusted input.

**Proposal**
- Set a memory limit (e.g. 32 MB) and a stack limit.
- Install an interrupt handler with a deadline (e.g. 10 s, configurable).
- Run the script in `spawn_blocking`, wrapped in a `tokio::time::timeout`.

**Acceptance criteria**
- [ ] Tests: an infinite loop returns a timeout error within the deadline, and a memory bomb returns an OOM error. The app stays responsive.

**Depends on:** —

---

### SEC-07 · `load_messages` skips the provider-root containment check
`fix` · **P1** · security, sessions · Size **S** · **M0**

**Evidence:** `rs/session_manager/mod.rs:96-115` reads any `source_path` passed in from the frontend. `delete_session` checks the path against the provider root (`mod.rs:198-212`), but `load_messages` does not.

**Proposal:** Move the root check into a shared `resolve_session_path(provider, path)` helper and call it from both functions.

**Acceptance criteria**
- [ ] A test shows that `load_messages` with a path outside the provider root returns an error.

**Depends on:** —

---

### SEC-08 · User-supplied S3 endpoint can panic the app
`fix` · **P1** · sync · Size **S** · **M0**

**Evidence:** `rs/services/s3.rs:145-147`, `:226` and `:380` call `.parse().unwrap()` on `HeaderValue`s built from the user's endpoint host. A host with invalid header characters panics.

**Proposal:** Map parse failures to `AppError::InvalidInput` with a localized message, and validate the endpoint when the settings are saved.

**Acceptance criteria**
- [ ] A test with an endpoint containing `\n` or a space returns an error and does not panic.

**Depends on:** —

---

### SEC-09 · Debug logs contain full request/response bodies and may contain credentials
`fix` · **P2** · security, proxy, logging · Size **S** · **M1**

**Evidence:** `rs/proxy/forwarder.rs:2085-2091` and `rs/proxy/response_processor.rs:227-231` log full bodies at debug level. Users attach logs to bug reports.

**Proposal**
- Add a `redact` module that masks `authorization`, `x-api-key`, `api-key` and `x-goog-api-key` headers, and any JSON keys matching `*key*`, `*token*` or `*secret*`.
- Truncate logged bodies to 2 KB unless a `verbose_body_logging` setting is turned on explicitly.

**Acceptance criteria**
- [ ] Unit tests for redaction.
- [ ] A grep of the log output in the end-to-end tests shows no test secret.

**Depends on:** —

---

## FIX — Core correctness & data safety

### FIX-01 · Windows `atomic_write` deletes the target before renaming (data loss on failure)
`fix` · **P0** · config, windows · Size **S** · **M0**

**Evidence**
- `rs/config.rs:335-337` calls `fs::remove_file(path)` and then `fs::rename(tmp, path)`. If the rename fails (the file is locked by an editor or antivirus, for example), the user's `settings.json` or `config.toml` is gone.
- The comment's premise is wrong: `std::fs::rename` on Windows uses `MoveFileExW(MOVEFILE_REPLACE_EXISTING)` and already replaces the target.
- Neither the file nor the directory is fsynced; only `flush` is called (`:320`).
- The temp file is left behind on error.

**Proposal**
1. Remove the `remove_file` call. If rename fails with sharing-violation codes, retry with backoff (3 attempts, 50/100/200 ms).
2. Call `sync_all()` on the temp file, and fsync the parent directory on unix.
3. Use a guard that deletes the temp file on any error path.

**Acceptance criteria**
- [ ] A Windows CI test (already in the matrix): rename over an existing file succeeds; when the rename fails, the original file is still there.
- [ ] No `*.tmp.*` files remain after a forced error.

**Depends on:** —

---

### FIX-02 · DB init mutates the schema before the pre-migration backup and before the "DB too new" check
`fix` · **P0** · database · Size **M** · **M0**

**Evidence**
- `rs/database/mod.rs:118-137` calls `db.create_tables()` *before* the backup, and outside the migration SAVEPOINT.
- `create_tables_on_conn` runs `ALTER`, `DROP TABLE failover_queue` and a `proxy_config` rewrite (`rs/database/schema.rs:366-405`), and swallows many errors with `let _ =`.
- The "database is newer than app" check (`schema.rs:421`) runs after that, so an older app build can modify a newer DB before it refuses to start.
- Heavy maintenance (`rollup_and_prune`, `incremental_vacuum`) runs synchronously at startup (`mod.rs:146-159`).

**Proposal**
1. Order the steps as: open → read `user_version` → refuse if newer → back up if `0 < v < SCHEMA_VERSION` → `create_tables` + migrations in one transaction.
2. Move the legacy repairs (the `DROP`/`ALTER` statements) out of `create_tables` and into numbered migrations.
3. Replace the `let _ =` calls with logged errors, or propagate them where correctness depends on the result.
4. Move prune and vacuum to a background task started after the window is shown.

**Acceptance criteria**
- [ ] A test: a DB with `user_version = SCHEMA_VERSION + 1` is left byte-for-byte unchanged after `Database::init` fails.
- [ ] A test: upgrading from v14 creates a backup before any schema change.
- [ ] Cold startup on a 500 MB usage DB is not blocked by vacuum (measure before and after).

**Depends on:** QA-05 (shares fixtures)

---

### FIX-03 · Enable SQLite WAL mode and busy_timeout
`fix` · **P1** · database, performance · Size **S** · **M2**

**Evidence:** `rs/database/mod.rs:78-80` uses one `Mutex<Connection>` with no `journal_mode=WAL` and no `busy_timeout`. The proxy writes usage logs and health data on every request while the UI reads stats at the same time. Sync and backup also open the file.

**Proposal**
- Set `PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; busy_timeout=5000`.
- Make sure backup/export uses the SQLite backup API, or checkpoints before copying, so the `-wal` file is not missed.
- Optional (larger, links to PRX-15): split into a writer connection and a read pool.

**Acceptance criteria**
- [ ] Backup and restore round-trip tests pass in WAL mode.
- [ ] Concurrent UI stat queries during a proxy load test (QA-04) produce no `database is locked` errors.

**Depends on:** —

---

### FIX-04 · Shell rc editor (`env_manager`) breaks Windows paths, removes too much, writes non-atomically
`fix` · **P1** · env, windows · Size **M** · **M2**

**Evidence**
- `rs/services/env_manager.rs:109,204` splits `source_path` on `:`, which breaks `C:\...`. Use `rsplit_once(':')`.
- Restore appends an unquoted `export K=V` (`:217`), so values containing spaces or `$` are corrupted.
- Delete removes *every* line that sets the variable, not just the reported line (`:120-136`).
- Writes use raw `fs::write` (`:63,139,220`).
- `~/.cc-switch/env-backups` has no retention policy.

**Proposal**
- Parse `path:line` with `rsplit_once`.
- Shell-quote restored values.
- Delete only the exact reported line number, after re-verifying that line's content.
- Use `atomic_write`.
- Apply the backup retention setting.

**Acceptance criteria**
- [ ] Unit tests for Windows paths, quoting, and single-line deletion.
- [ ] Backups beyond the retention count are pruned.

**Depends on:** FIX-01

---

### FIX-05 · Remaining raw `fs::write` calls on user config files
`fix` · **P2** · config · Size **S** · **M2**

**Evidence:** `rs/claude_plugin.rs:83,117` (`~/.claude/config.json`), `rs/services/config.rs:34`, `rs/services/skill.rs:2447`.

**Proposal:** Switch these to `atomic_write`, and add a `clippy::disallowed_methods` rule for `std::fs::write` under `src-tauri/src`, with an allowlist for tests.

**Acceptance criteria**
- [ ] The clippy lint is active, and CI fails on any new raw `fs::write` outside the allowlist.

**Depends on:** FIX-01

---

### FIX-06 · Writing Claude `settings.json` re-sorts all user keys
`fix` · **P2** · config, ux · Size **S** · **M2**

**Evidence:** `rs/config.rs:274`: `write_json_file` sorts every key, so each switch reorders the user's hand-edited file and produces noisy diffs for users who keep dotfiles in git.

**Proposal:** Enable `serde_json`'s `preserve_order` feature (if it doesn't break other code paths), or merge into the existing document while keeping key order. Sort only keys that CC Switch inserts.

**Acceptance criteria**
- [ ] A round-trip test: switching a provider leaves the order of untouched keys unchanged.

**Depends on:** —

---

### FIX-07 · `codex debug models` subprocess has no timeout and flashes a console on Windows
`fix` · **P1** · codex, windows · Size **S** · **M0**

**Evidence:** `rs/codex_config.rs:807-842` runs `codex debug models --bundled` synchronously during a provider write. There is no timeout and no `CREATE_NO_WINDOW` flag.

**Proposal**
- Add a 5 s timeout and kill the process on expiry.
- Set `CREATE_NO_WINDOW` on Windows.
- Cache the result per Codex binary path + mtime.
- Run it off the main thread.

**Acceptance criteria**
- [ ] A hung fake `codex` binary in a test does not block the save for more than 5 s.
- [ ] No console window appears on Windows (manual QA checklist item).

**Depends on:** —

---

## PRX — Proxy fixes & hardening

### PRX-01 · Raw-write fallback can send the same POST upstream twice (double billing)
`fix` · **P0** · proxy · Size **S** · **M0**

**Evidence**
- `rs/proxy/hyper_client.rs:281-290`: when `send_raw_request` fails for *any* reason, the code falls back to the hyper-util client and sends the request again.
- This includes failures after the request has been fully written, such as "Response parse failed" (`:704`). The upstream may already have processed (and billed) the first request.

**Proposal**
- Introduce a `RawSendError` enum with two kinds:
  - `BeforeWrite`: DNS, connect, TLS handshake.
  - `AfterWrite`: write completed, response failed.
- Fall back only on `BeforeWrite`. Surface `AfterWrite` as an upstream error, which the failover logic then handles.

**Acceptance criteria**
- [ ] A mock-upstream test (QA-04, or a local `TcpListener` test) where the server accepts the request and then sends garbage: exactly one request is received.

**Depends on:** —

---

### PRX-02 · With failover off, all timeouts are disabled — a stalled stream can hang for 24 h
`fix` · **P1** · proxy · Size **S** · **M1**

**Evidence**
- `rs/proxy/handler_context.rs:198-217` and `:262-277` deliberately pass `(0,0,0)` when `auto_failover_enabled` is false.
- For streaming, reqwest then has only its 24 h total timeout (`rs/proxy/forwarder.rs:2127`).
- The `_streaming_idle_timeout` parameter (`forwarder.rs:210`) is unused.
- The intent ("no timeout and no switching") is reasonable for slow reasoning models, but a dead TCP stream should never hang a CLI for hours.

**Proposal**
- Always apply a *safety* idle timeout between SSE chunks (default 300 s, configurable, 0 means off) and a safety connect timeout (30 s), whatever the failover setting.
- Keep the user-tunable first-byte and non-streaming timeouts tied to failover, as today.
- Wire up the unused idle-timeout parameter.

**Acceptance criteria**
- [ ] An end-to-end test: an upstream that sends headers and then stalls is cut off after the safety idle timeout, with a clean SSE error event to the client.
- [ ] The settings UI documents the safety idle timeout.

**Depends on:** QA-04

---

### PRX-03 · Hyper raw path ignores `streaming_first_byte_timeout`
`fix` · **P1** · proxy · Size **S** · **M1**

**Evidence:** `rs/proxy/forwarder.rs:2095-2099` and `:2166` pass the non-streaming timeout (or 600 s) to the hyper path when waiting for headers, while the reqwest path uses the first-byte timeout (`:2137-2150`). Native Claude traffic goes through the hyper path.

**Proposal:** Compute one `TransportTimeouts { connect, first_byte, idle, total }` struct and pass it to both transports.

**Acceptance criteria**
- [ ] The same end-to-end timeout test passes on both the hyper and reqwest transports.

**Depends on:** QA-04

---

### PRX-04 · Raw hyper path opens a new TCP+TLS connection per request
`fix` · **P2** · proxy, performance · Size **M** · **M1**

**Evidence:** `rs/proxy/hyper_client.rs:396-415` performs a handshake for every request, with no pooling. This adds roughly 100–300 ms of latency per Claude request on high-RTT links.

**Proposal**
- Keep a small per-`(host, port, proxy)` pool of HTTP/1.1 `SendRequest` handles, with an idle TTL of 90 s and a maximum of 8 per host.
- Alternatively, reuse hyper-util's pool with a custom connector that preserves header case.

**Acceptance criteria**
- [ ] A benchmark: 20 sequential requests to a local TLS mock do 1 to 2 handshakes instead of 20.
- [ ] Header-case preservation tests still pass.

**Depends on:** PRX-01

---

### PRX-05 · Header-case map is captured once per connection, then reused for all keep-alive requests
`fix` · **P1** · proxy · Size **M** · **M1**

**Evidence:** `rs/proxy/server.rs:159-175` peeks the first 8 KB of a connection once. Later requests on the same keep-alive connection reuse the first request's casing map, and headers beyond 8 KB are lost.

**Proposal**
- Capture header casing per request, using hyper's `preserve_header_case`, which puts `HeaderCaseMap` in the request extensions.
- This should let the manual peek go away entirely. Validate that with a spike first.

**Acceptance criteria**
- [ ] A test with two requests on one keep-alive connection that use different header sets: the forwarded casing matches each request.
- [ ] Headers beyond 8 KB are preserved.

**Depends on:** QA-04

---

### PRX-06 · Lifecycle races: lock held across `.await`, check-then-act start, no rollback on failed restart
`fix` · **P1** · proxy · Size **M** · **M1**

**Evidence**
- `rs/proxy/provider_router.rs:243-263` holds the breaker-map write lock while it awaits `get_proxy_config_for_app`.
- `rs/services/proxy.rs:549-567`: `start()` checks state and then acts without holding a lock, so two concurrent starts can create two servers.
- `services/proxy.rs:3049-3087`: `update_config`
  - holds the server write lock across `stop()` (up to 5 s) and `start()`;
  - if `stop()` fails, the server has already been dropped;
  - if `start()` fails, nothing rolls back and the live configs still point at the old port.
- `services/proxy.rs:504-508` calls `futures::executor::block_on` on a tokio `RwLock`.

**Proposal**
- Wrap lifecycle in a `ProxyLifecycle` state machine (`Stopped | Starting | Running | Stopping`) behind a `tokio::Mutex`, so all transitions are serialized.
- Load the config before taking the breaker lock.
- On a failed restart, try to restart on the previous config and emit a UI event.
- Make `set_app_handle` async, or use a `OnceCell`.

**Acceptance criteria**
- [ ] A test: 10 concurrent `start()` calls produce one listener.
- [ ] A test: when `update_config` is given an occupied port, the old server is restored and an error event is emitted.

**Depends on:** —

---

### PRX-07 · Proxy restart discards breaker state and conversation history; stop doesn't drain
`fix` · **P2** · proxy · Size **M** · **M1**

**Evidence**
- Every restart builds a fresh `ProxyState` (`rs/proxy/server.rs:68-84`). That loses:
  - circuit breakers;
  - the `GeminiShadowStore`;
  - the `CodexChatHistoryStore`, which breaks `previous_response_id` chains.
- `stop()` breaks the accept loop but does not drain in-flight connections (`server.rs:204-206`).

**Proposal**
- Hoist the long-lived stores into `ProxyService` and pass them into each new server via `Arc`.
- Implement a graceful shutdown: stop accepting, wait up to N seconds (default 10) for in-flight requests, then abort.

**Acceptance criteria**
- [ ] A test: after a restart caused by changing a timeout setting, a Codex `previous_response_id` follow-up still resolves.
- [ ] An in-flight stream finishes during a graceful stop.

**Depends on:** PRX-06

---

### PRX-08 · Circuit breaker correctness: non-atomic transitions, lifetime counters, inconsistent defaults
`fix` · **P1** · proxy, failover · Size **M** · **M1**

**Evidence**
- `rs/proxy/circuit_breaker.rs:204-226` and `:231-287` read the state and then transition without holding the lock.
- Error-rate counters are lifetime totals while the breaker is Closed (`:380-387`), so old successes dilute new failures.
- The defaults disagree: the threshold falls back to 5 in `provider_router.rs:137` but is 4 in `CircuitBreakerConfig::default` (`circuit_breaker.rs:66`).
- The config conversion is duplicated (`provider_router.rs:255-261` versus `From` at `circuit_breaker.rs:51`).
- `let _ = record_result(...)` ignores errors (`forwarder.rs:301`).

**Proposal**
- Put the state and counters in one `Mutex<Inner>`, with transitions as methods on `Inner`.
- Use a sliding window, either time-based (e.g. 60 s buckets) or count-based (the last N requests).
- Keep one defaults source, via `From<&AppProxyConfig>`.
- Log `record_result` errors.

**Acceptance criteria**
- [ ] Property and unit tests: concurrent failures open the breaker exactly once; error-rate tripping works on the window; HalfOpen lets exactly one probe through.
- [ ] The defaults are asserted equal in a test.

**Depends on:** QA-04

---

### PRX-09 · Fail-back flapping rewrites live configs on every recovery
`fix` · **P1** · proxy, failover · Size **M** · **M1**

**Evidence**
- `rs/proxy/forwarder.rs:512-526`: any success on a provider other than the current one calls `FailoverSwitchManager::try_switch`, which calls `hot_switch_provider`.
  - That rewrites live config files on disk and updates the tray.
  - When P1 recovers this fires again, and fail-back is counted as a `failover_count`.
- `try_switch` errors are dropped (`:525`).

**Proposal**
- Add hysteresis: switch only after K consecutive successes on the new provider, *or* when the breaker on the current provider is Open.
- Add a minimum dwell time (e.g. 5 min) before failing back.
- Count fail-back separately.
- Log `try_switch` errors and show them in the activity center (FEAT-15).
- The policy knobs are exposed in FEAT-13.

**Acceptance criteria**
- [ ] An end-to-end test where an upstream alternates 500/200 every request produces at most one live-config write per dwell window.

**Depends on:** PRX-08

---

### PRX-10 · Replace ~9 hand-rolled SSE loops with one `SseDecoder` (fixes truncated final events)
`refactor` + `fix` · **P1** · proxy, streaming · Size **L** · **M1**

**Evidence**
- `take_sse_block` (`rs/proxy/sse.rs:8-23`) has no buffer cap, rescans the whole buffer on every chunk (O(n²)), and does not handle CR-only delimiters.
- A final event without a trailing blank line is **dropped** in `streaming.rs`, `streaming_gemini.rs:264`, `streaming_codex_chat.rs:742` and `response_processor.rs:746`. Only `streaming_responses.rs:368` and `streaming_codex_anthropic.rs:722` flush the remainder.
  - In the Codex Chat bridge this fabricates a `"length"` finish (`streaming_codex_chat.rs:808-812`).
- Multi-line `data:` fields are parsed line by line instead of being joined (`response_processor.rs:749`, `streaming.rs:186`).
- The loop is copied at `response_processor.rs:743`, `forwarder.rs:2365`, `streaming.rs:179`, `streaming_gemini.rs:264`, `streaming_codex_chat.rs:742`, `streaming_responses.rs:333`, `streaming_codex_anthropic.rs:684`, `codex_chat_history.rs:381` and the dead `response_handler.rs:86`.

**Proposal**
- Add a `proxy/sse/decoder.rs` with `SseDecoder { buf, utf8_remainder, max_event_bytes }`. It provides:
  - `fn push(&mut self, bytes) -> impl Iterator<Item = SseEvent>`;
  - `fn finish(self) -> Option<SseEvent>`.
- Make it spec-compliant: CRLF, CR and LF delimiters; multi-line `data:` joining; `event:`, `id:` and `retry:` fields; comments; and a cap that returns an error.
- Wrap it in `SseStream<S: Stream<Item=Bytes>>`.
- Migrate one bridge per PR.

**Acceptance criteria**
- [ ] The decoder has a fuzz/property test (no panic, round-trip) and spec conformance tests.
- [ ] Each bridge has a test for a "final event without trailing blank line" that gets the correct finish reason.
- [ ] All 9 loops are gone, and `grep -n "find(\"\\n\\n\")" rs/proxy` returns nothing.

**Depends on:** QA-04

---

### PRX-11 · Bound memory: response buffering caps and no per-attempt body clones
`fix` · **P2** · proxy, performance · Size **M** · **M1**

**Evidence**
- Non-streaming bodies are fully buffered with no cap: `rs/proxy/response_processor.rs:89-100`, `hyper_client.rs:161`, and the fake-stream aggregators at `handlers.rs:1814,2022`.
- The request body (up to 200 MB, `server.rs:368`) is cloned for every provider attempt (`forwarder.rs:451-463`) and again in `handlers.rs:200`.
- `CodexChatHistoryStore` is capped by count (512) but not by bytes (`codex_chat_history.rs:10`).

**Proposal**
- Keep the request body as `bytes::Bytes`, which is cheap to clone, plus a parsed `Arc<Value>`.
- Cap non-streaming response size (default 64 MB) and return 502 with a clear error above it.
- Add a byte budget to the history store, with LRU eviction.
- Lower the default request limit to 32 MB and make it configurable.

**Acceptance criteria**
- [ ] A memory test: a 50 MB request with 3 failover attempts adds no memory over a single attempt and stays under 3× the body size in peak heap. (Amended 2026-11-30 by the owner from "under 2×": the parsed request kept for retries plus the per-attempt transformed copy make ~2–3× the floor without a transport redesign.)
- [ ] The history store evicts by bytes.

**Depends on:** —

---

### PRX-12 · Malformed client JSON returns 500 instead of 400
`fix` · **P2** · proxy · Size **S** · **M1**

**Evidence:** `rs/proxy/handlers.rs:175`, `708` and `798` map body parse errors to `ProxyError::Internal`. This misleads users and counts against the breaker as a provider error.

**Proposal**
- Add `ProxyError::InvalidRequest(String)`, which maps to 400 and a protocol-appropriate error envelope (Anthropic, OpenAI or Gemini shape).
- Make sure it is breaker-neutral.
- Add tests for `error.rs` status mapping, which is currently untested, and remove the `unreachable!` at `error.rs:159`.

**Acceptance criteria**
- [ ] Each route returns 400 with the right error shape for invalid JSON, and the breaker is not affected.

**Depends on:** —

---

### PRX-13 · Usage is logged even when logging is disabled, if the config lock is contended
`fix` · **P2** · proxy, usage · Size **S** · **M1**

**Evidence:** `config.try_read().unwrap_or(true)` at `rs/proxy/response_processor.rs:465-469`, `567` and `605-611`.

**Proposal:** Snapshot the logging flag into `RequestContext` when the request starts, so no lock is needed later.

**Acceptance criteria**
- [ ] A test with logging disabled under lock contention: no rows are written.

**Depends on:** —

---

### PRX-14 · Unify stop-reason mapping and usage builders across protocol bridges
`refactor` + `fix` · **P1** · proxy · Size **M** · **M1**

**Evidence**
- Stop-reason mapping exists in 7 places and the copies disagree:
  - `transform.rs:643-659` and `streaming.rs:701` map `content_filter` to `end_turn`, while both Gemini maps return `refusal`.
  - `transform_gemini.rs:1142` maps an unknown reason to `end_turn` even when there is a tool call, but `streaming_gemini.rs:18` maps the same case to `tool_use`.
- Usage builders are duplicated 6 times: `streaming.rs:104`, `transform_responses.rs:431`, `transform_gemini.rs:1101`, `transform_codex_anthropic.rs:144`, `transform_codex_chat.rs:1672`, and inline in `transform.rs`.
- SSE→JSON aggregators are duplicated 3 times: `handlers.rs:1814`, `handlers.rs:2022`, `transform_codex_anthropic.rs:1259`.
- Usage logging is duplicated: `handlers.rs:2385` `log_usage` and `response_processor.rs:620`.

**Proposal**
- Create `proxy/protocol/{stop_reason.rs, usage.rs}`. Each defines one canonical intermediate enum, plus `from_openai`, `from_gemini`, `from_responses`, `to_anthropic` and so on.
- Use a table-driven test matrix with every reason × every direction.
- Make streaming and non-streaming share the same functions.

**Acceptance criteria**
- [ ] Streaming and non-streaming produce identical stop reasons for the same upstream reason (matrix test).
- [ ] `content_filter` maps to `refusal` everywhere (document the decision).
- [ ] There is one `log_usage` implementation.

**Depends on:** PRX-10 (recommended order)

---

### PRX-15 · Synchronous SQLite calls on tokio workers in the request hot path
`refactor` · **P2** · proxy, performance · Size **L** · **M2**

**Evidence**
- Each request makes about 7 synchronous DB operations behind a single `std::Mutex`:
  - `handler_context.rs:99-108`;
  - `provider_router.rs:43-58`;
  - the health writes at `:151`;
  - the usage insert at `usage/logger.rs:52`.
- There is no `spawn_blocking` anywhere under `proxy/`.

**Proposal**
- Add an in-memory `ProxyConfigSnapshot`, refreshed on change events via the DB update hook (`rs/database/mod.rs:82-93`), so requests read config without the DB.
- Batch usage and health writes through an mpsc channel to a single writer task, flushing every 250 ms or every N rows.

**Acceptance criteria**
- [ ] A load test (50 concurrent streams against a mock upstream) shows no tokio worker blocked for more than 10 ms, measured with `tokio-console` or a blocking detector.
- [ ] p99 proxy overhead is under 5 ms.

**Depends on:** FIX-03, QA-04

---

## REF — Backend refactors

### REF-01 · Introduce an `AppAdapter` trait to replace per-app `match` sprawl
`refactor` · **P1** · architecture · Size **XL** (split per app) · **M2**

**Evidence**
- `AppType` is a closed enum (`rs/app_config.rs:370-384`). Behaviour is spread across 35+ `match app_type` arms, for example:
  - `rs/services/provider/live.rs:1016-1167` (`write_live_snapshot`);
  - `rs/services/mcp.rs:31-48`, which has a copy-pasted block per app;
  - `rs/session_manager/mod.rs:106,162,198`;
  - `rs/deeplink/parser.rs:81-89,263-273`, whose app lists are hardcoded and already inconsistent (the `grok` alias appears only for MCP, and `claude-desktop` is missing).
- The per-app modules (`codex_config.rs`, `gemini_config.rs`, `grok_config.rs`, `hermes_config.rs`, `openclaw_config.rs`, `opencode_config.rs`, `claude_desktop_config.rs`) are free functions with differing APIs.

**Proposal**
```rust
pub trait AppAdapter: Send + Sync {
    fn app(&self) -> AppType;
    fn id(&self) -> &'static str;                 // "claude", "codex", …
    fn aliases(&self) -> &'static [&'static str];  // deeplink/CLI aliases
    fn is_additive(&self) -> bool;
    fn live_paths(&self) -> LivePaths;
    fn read_live(&self) -> Result<LiveSnapshot, AppError>;
    fn write_live(&self, p: &Provider, ctx: &WriteCtx) -> Result<(), AppError>;
    fn remove_from_live(&self, provider_id: &str) -> Result<(), AppError>;
    fn mcp(&self) -> Option<&dyn McpTarget>;
    fn skills_dir(&self) -> Option<PathBuf>;
    fn session_source(&self) -> Option<&dyn SessionSource>;
    fn takeover(&self) -> Option<&dyn TakeoverTarget>; // see REF-08
}
pub fn adapter(app: AppType) -> &'static dyn AppAdapter;
```

**Rollout plan**
- (a) Define the trait plus a registry, and implement it for Claude by delegating to existing functions, so no behaviour changes.
- (b) Implement it for the remaining apps.
- (c) Switch the call sites one at a time: live, then MCP, then sessions, then deeplink.
- (d) Delete the `match` arms.

**Acceptance criteria**
- [ ] `grep -c "match app_type" rs/` (excluding `app_config.rs`) is 5 or fewer.
- [ ] Deeplink, MCP and session app lists all come from the registry, with a test asserting every `AppType` has an adapter.
- [ ] Existing integration tests pass unchanged.

**Depends on:** —

---

### REF-02 · Normalize per-app enablement into a table (no migration per new app)
`refactor` · **P1** · database · Size **L** · **M2**

**Evidence**
- `mcp_servers` and `skills` have one bool column per app (`enabled_claude` … `enabled_hermes`, `rs/database/schema.rs:67-70,94-99`).
- Grok Build needed migration v14→v15 (`schema.rs:1493`).
- The `McpApps` and `SkillApps` structs (`rs/app_config.rs:9-21,90-102`) repeat a field per app and have no `openclaw` or `claude_desktop` field.

**Proposal**
- New table `resource_app_enablement(resource_type TEXT, resource_id TEXT, app TEXT, enabled INTEGER, PRIMARY KEY(...))`.
- A migration copies the existing column data across. Keep the old columns for one release so a downgrade still works, then drop them.
- Replace the structs with `BTreeSet<AppType>` and keep `serde` compatibility for the export format, using a custom (de)serializer that accepts the old shape.

**Acceptance criteria**
- [ ] Migration chain test (QA-05) from v12 through the new version, with data preserved.
- [ ] Import of an old export JSON still works.
- [ ] Adding a fake `AppType` in a test needs no migration.

**Depends on:** REF-01, FIX-02, QA-05

---

### REF-03 · Structured `AppError` across all commands (`{ code, message, params }`)
`refactor` · **P1** · ipc, errors · Size **L** · **M2**

**Evidence**
- 244 of 267 commands return `Result<_, String>`.
- `AppError` serializes to a flat string (`rs/error.rs:108-121`), which loses `Localized.key`.
- `AppError::Database(String)` drops the rusqlite source error (`error.rs:101-104`).
- The frontend maps errors by matching **Chinese backend strings** (`src/utils/errorUtils.ts:41+`), so any change to a Rust message breaks the UI.
- `services/skill.rs` uses `anyhow`, and `env_manager` uses `String` errors.

**Proposal**
- Serialize `AppError` as `{ code: "SKILL_DOWNLOAD_FAILED", message, params: {...} }`.
- Give each variant a stable code.
- Convert commands module by module: provider → proxy → mcp → skill → misc.
- Keep `Display` for logs.

**Acceptance criteria**
- [ ] Every command returns `Result<T, AppError>`; a clippy or grep CI check rejects `Result<_, String>` in `rs/commands`.
- [ ] `errorUtils.ts` maps by `code`, and its Chinese regex table is deleted.
- [ ] Error codes are documented in `docs/dev/error-codes.md`.

**Depends on:** —

---

### REF-04 · Generate TypeScript bindings for commands and DTOs (tauri-specta)
`refactor` · **P1** · ipc · Size **L** · **M2**

**Evidence**
- 268 distinct `invoke("…")` string names exist in `src/lib/api/*`.
- `src/types.ts` (737 lines) is synced to the Rust types by hand.
- There is no `specta` or `ts-rs` dependency in `src-tauri/Cargo.toml`.

**Proposal**
- Adopt `tauri-specta` v2.
- Derive `specta::Type` on the DTOs.
- Generate `src/lib/bindings.ts` in `build.rs` or with a `pnpm gen:bindings` script, and check the generated file in.
- CI fails if regenerating produces a diff.
- Migrate `src/lib/api/*` onto the generated functions gradually.

**Acceptance criteria**
- [ ] The bindings file is generated and CI checks it for drift.
- [ ] At least the provider, proxy and settings APIs use the generated calls.
- [ ] Duplicate hand-written types are removed from `types.ts`.

**Depends on:** REF-03 (so the error type is generated too)

---

### REF-05 · Make commands async and remove `futures::executor::block_on`
`refactor` + `fix` · **P1** · performance, stability · Size **L** · **M2**

**Evidence**
- 97 commands are synchronous `pub fn`, for example 25 in `rs/commands/provider.rs` and 14 in `rs/commands/skill.rs`. In Tauri v2 these run on the main thread and freeze the UI during IO.
- `block_on` is called on async DB and proxy work from synchronous service code:
  - `rs/services/provider/mod.rs:75,83,2299-2338,2534-2578,2775-2792`;
  - `live.rs:1243,1258`;
  - `services/proxy.rs:504-508`.
- That code is reached from `switch_provider` (`commands/provider.rs:103`). It risks a deadlock if it is ever called from a tokio worker.

**Proposal**
- Mark the commands `async`.
- Run blocking FS and DB work in `tauri::async_runtime::spawn_blocking`.
- Make the service functions that need proxy state async all the way down.
- Add a clippy `disallowed_methods` rule for `futures::executor::block_on`.

**Acceptance criteria**
- [ ] No `block_on` remains in non-test code (lint enforced).
- [ ] A manual QA check shows switching providers while the proxy is busy does not freeze the window.

**Depends on:** —

---

### REF-06 · Split `commands/misc.rs` (5.4k lines) and unify terminal launchers
`refactor` · **P1** · architecture · Size **M** · **M2**

**Evidence**
- `rs/commands/misc.rs` has 5,414 lines but only 12 commands. It contains:
  - tool version probing (`1000-1960`);
  - tool lifecycle (`181-715`, `2116-2500`);
  - the npm registry client (`803-963`);
  - per-OS terminal launch (macOS `2778-3097`, Linux `3098-3214`, Windows `3215-3342`);
  - 115 tests (`3537-5414`).
- `rs/session_manager/terminal/mod.rs` duplicates the Warp launcher (`:230` versus `misc.rs:3076`).
- CLI path discovery for nvm, fnm and volta is implemented twice: `misc.rs:1290-1630` and `codex_config.rs:649-805`.

**Proposal**
- Split into `rs/tooling/{probe.rs, lifecycle.rs, npm_registry.rs, cli_discovery.rs}` and `rs/terminal/{mod.rs, macos.rs, linux.rs, windows.rs}` (with a `TerminalLauncher` trait).
- Leave thin command wrappers in `commands/tooling.rs`.
- Move the tests to `tests/` or `#[cfg(test)] mod tests` files.
- Make this a mechanical move first, then dedupe.

**Acceptance criteria**
- [ ] `misc.rs` is gone or under 300 lines.
- [ ] There is one CLI discovery implementation and one terminal launcher module, used by both the provider "open terminal" feature and the session manager.

**Depends on:** — (unblocks FEAT-04)

---

### REF-07 · Split `services/provider/mod.rs` (4k) and `live.rs` (2.6k)
`refactor` · **P2** · architecture · Size **M** · **M2**

**Evidence**
- An inline test module of about 1,840 lines sits at the *top* of `rs/services/provider/mod.rs` (`118-1958`).
- The rest of the file is CRUD (`2088-2500`; `update` alone is about 230 lines), switch (`2503-2800`), common-config (`2804-3320`), validation (`3428-3845`) and universal providers (`3858+`).
- `live.rs` mixes JSON/TOML merge utilities (`193-455`) with per-app writers.

**Proposal**
- Split into `provider/{crud.rs, switch.rs, common_config.rs, validation.rs, universal.rs, tests.rs}`.
- Move the merge utilities to `rs/util/merge.rs`.
- The per-app writers move into the adapters (REF-01).

**Acceptance criteria**
- [ ] No file in `services/provider/` exceeds 1,000 non-test lines.
- [ ] The diff is a pure move, verified by `git diff --color-moved`.

**Depends on:** — (pairs with REF-01)

---

### REF-08 · Split proxy god files and add a `TakeoverTarget` trait
`refactor` · **P1** · proxy · Size **L** · **M1/M2**

**Evidence**
- `rs/services/proxy.rs` (7,215 lines: 3,180 of code and 4,030 of tests) contains four near-copies of `read_*`, `write_*`, `cleanup_*` and `is_*_taken_over` (`2035-2140`, `2200-2283`, `2776-3011`).
- `rs/proxy/forwarder.rs` has about 3,460 lines of code.
- `rs/proxy/handlers.rs` has about 2,436 lines of code.

**Proposal**
- **`forwarder/`:**
  - `retry.rs` (`386-1112`)
  - `rectify_retry.rs` (`543-1040`, `282`)
  - `prepare.rs` (`1125-1560`)
  - `headers.rs` (`1562-2030`)
  - `transport.rs` (`2093-2170`)
  - `validate.rs`
  - `endpoint.rs`
  - `overrides.rs` (`3210-3357`)
  - `logging.rs`
- **`handlers/`:**
  - `claude.rs` (`117-637`)
  - `codex.rs` (`692-1375`)
  - `codex_errors.rs` (`1467-1722`)
  - `gemini.rs`
  - `sse_aggregate.rs` (merged with `transform_codex_anthropic.rs:1259`)
- **`services/proxy/`:**
  - `lifecycle.rs`
  - `takeover/{claude,codex,gemini,grok}.rs` behind `trait TakeoverTarget { fn is_taken_over; fn take_over; fn restore; fn backup }`
  - `backup.rs`
  - `hot_switch.rs`
  - `tests.rs`

**Acceptance criteria**
- [ ] No proxy file exceeds 1,500 non-test lines.
- [ ] Takeover logic for the four apps goes through the trait.
- [ ] Moves land as separate PRs from behaviour changes.

**Depends on:** ideally after PRX-10 and PRX-14, to avoid merge conflicts

---

### REF-09 · `schema.rs`: migration table + move pricing seed data to a resource file
`refactor` · **P2** · database · Size **M** · **M2**

**Evidence**
- `rs/database/schema.rs` is 3,024 lines.
- `seed_model_pricing` (`1516-2398`) is about 880 lines of hard-coded data, and most pricing churn in the changelog lands here.
- Migrations run in a linear `while` loop (`415-523`) with inline functions.

**Proposal**
- Move each migration to `database/migrations/vNN.rs` and register them in `const MIGRATIONS: &[(u32, fn(&Transaction) -> Result<()>)]`.
- Move the pricing data to `rs/resources/model_pricing.json`, loaded with `include_str!` and validated by a test (no duplicate model ids, non-negative prices).
- This feeds FEAT-08 (remote catalog).

**Acceptance criteria**
- [ ] `schema.rs` is under 600 lines.
- [ ] The pricing JSON has a schema test.
- [ ] The QA-05 migration chain tests pass.

**Depends on:** FIX-02, QA-05

---

### REF-10 · Split `codex_config.rs` (3.5k lines)
`refactor` · **P2** · codex · Size **M** · **M2**

**Evidence:** `rs/codex_config.rs` contains:
- paths and IO (`158-320`)
- auth (`322-420`)
- model catalog and CLI discovery (`425-1220`)
- bearer token (`1221-1340`)
- official route and session bucket (`1368-1700`)
- `toml_edit` helpers (`1809-1913`)
- tests (`1914+`)

There is also a dead `_old_config` variable at `:227`. Codex is the single largest source of fixes (68 changelog bullets).

**Proposal:** Split into a `codex/` module along those boundaries. CLI discovery moves to `tooling/cli_discovery.rs` (REF-06).

**Acceptance criteria**
- [ ] No codex file exceeds 1,000 non-test lines.
- [ ] It is a pure move followed by a dedupe PR.

**Depends on:** REF-06

---

### REF-11 · Split `lib.rs` startup and move imports off the synchronous setup path
`refactor` · **P2** · startup · Size **M** · **M2**

**Evidence:** `rs/lib.rs` `run()` covers lines `227-1529`. Setup synchronously runs about 15 imports (MCP, providers, OMO, prompts) at `~453-830` before the window is usable. All 267 commands are registered in one `generate_handler!` (`:1201`).

**Proposal**
- Create `startup/{db_init.rs, imports.rs, tray.rs, deeplink.rs, background.rs}`.
- Run the imports in a background task that emits progress events. The UI shows a non-blocking "syncing configs…" toast.

**Acceptance criteria**
- [ ] The time from launch to first paint is reduced; measure it and record the before and after in the PR.
- [ ] `run()` is under 200 lines.

**Depends on:** FIX-02

---

### REF-12 · Remove dead code and unused config fields
`chore` · **P2** · hygiene · Size **S** · **M2**

**Evidence**
- `rs/proxy/response_handler.rs` is dead apart from a re-export (`proxy/mod.rs:49`).
- `proxy/health.rs` is a placeholder `HealthChecker` (see FEAT-03).
- `providers/models/{anthropic,openai}.rs` are marked `#![allow(dead_code)]`.
- `gemini_shadow.rs:124-274` contains dead APIs.
- The global `ProxyConfig` fields `max_retries`, `request_timeout` and `streaming_*` (`proxy/types.rs:10-27`) are saved but never read.
- There are `#[allow(dead_code)]` markers at `provider_defaults.rs:6,13,186`, `codex_config.rs:181,197`, `gemini_config.rs:73`, `openclaw_config.rs:164`, `config.rs:224,236`, `live.rs:944,960` and `skill.rs:208,212`.
- `src/components/agents/AgentsPanel.tsx` is a stub (see FE-10).

**Proposal**
- Delete the dead code, or file a ticket for anything worth keeping.
- Deprecate the unused global proxy fields in a migration.

**Acceptance criteria**
- [ ] The number of `allow(dead_code)` markers in non-test code is reduced by at least 80%.
- [ ] The unused fields are removed from both the UI and the DB.

**Depends on:** —

---

### REF-13 · Usage stats: move cost backfill off the read path, make limit queries indexable
`refactor` + `fix` · **P2** · usage, performance · Size **M** · **M2**

**Evidence**
- Cost backfill does a full scan and loads every zero-cost row into memory on each run (`rs/services/usage_stats.rs:1729-1747`). Unpriced models stay at zero and are rescanned forever.
- The read path writes during backfill (`:1553`, `:1590`).
- `check_provider_limits` uses date expressions on the column, so the index cannot be used (`:1638`).

**Proposal**
- Add a `cost_status` column (`priced` / `unpriced` / `pending`).
- Backfill only `pending` rows, in a background job that runs after a pricing change.
- Store `created_at` as unix ms and query by range.
- Split pricing resolution (`1783-2275`) into `pricing_resolve.rs` and the SQL helpers (`210-508`) into `usage_sql.rs`.

**Acceptance criteria**
- [ ] `EXPLAIN QUERY PLAN` for the limit check uses the index.
- [ ] Stats endpoints perform no writes.
- [ ] A backfill benchmark on 1M rows completes in under 5 s.

**Depends on:** REF-09

---

## FE — Frontend fixes & refactors

### FE-01 · Split `ProviderForm.tsx` (2.6k lines) into per-app strategies
`refactor` · **P1** · frontend, providers · Size **L** · **M3**

**Evidence**
- `src/components/providers/forms/ProviderForm.tsx` has 2,578 lines, 95 `appId ===` branches and 28 `useState` calls.
- `handleSubmit` runs from `998` to about `1660` and has 27 app branches.
- React Hook Form manages only 4 fields (`:403-407`); per-app state lives in 22 hooks under `forms/hooks/`.
- The preset → endpoint-candidate logic is in `AddProviderDialog.tsx:174-200`.

**Proposal**
```ts
interface ProviderFormStrategy<S> {
  appId: AppId;
  useAppState(initial?: Provider): S;
  defaultSettings(): SettingsConfig;
  applyPreset(preset: Preset, state: S): void;
  validate(state: S, t: TFunction): FieldErrors;
  buildPayload(base: BaseFields, state: S): ProviderInput;
  Fields: React.FC<{ state: S }>;
  endpointCandidates?(preset: Preset): string[];
}
```
- Put the strategies in `forms/apps/{claude,codex,gemini,opencode,openclaw,hermes,grokbuild}.tsx`.
- The shell keeps the shared fields, the preset selector and the common-config modal.
- Move `normalizeCodexCatalogModelsForSave` (`:137`) to utils.

**Acceptance criteria**
- [ ] `ProviderForm.tsx` is under 600 lines with zero `appId ===` branches.
- [ ] Every strategy has submit-path tests, including the codex, gemini, openclaw and hermes submit paths that are untested today.
- [ ] The existing dialog tests pass.

**Depends on:** FE-02 (stable preset IDs)

---

### FE-02 · Vendor registry for presets + stable preset IDs
`refactor` + `fix` · **P1** · frontend, presets · Size **L** · **M3**

**Evidence**
- There are 7 per-app preset files totalling 11.2k lines in `src/config/`, each with its own interface (`claudeProviderPresets.ts:25-74`, `openclawProviderPresets.ts:20-44`).
- They name 84 distinct vendors. 51 vendors appear in 6 or more files, and 18 appear in all 7. Each copy repeats `websiteUrl`, `apiKeyUrl`, `isPartner`, `partnerPromotionKey`, `icon`, `iconColor` and `endpointCandidates`.
- **Bug risk:** preset IDs are array indexes (`` `codex-${index}` ``, `ProviderForm.tsx:667+`) and are parsed back with `parseInt` (`AddProviderDialog.tsx:134-200`). Reordering a preset file silently changes which preset gets selected.

**Proposal**
- Add `src/config/presets/vendors.ts`: one record per vendor with its metadata.
- Each per-app file keeps only `{ id, vendorId, baseUrl, models, settingsTemplate }`.
- Use stable string IDs such as `"deepseek.claude"`.
- Add a test asserting the IDs are unique and every `vendorId` resolves.
- Design the registry as JSON-serializable so it can later be served remotely (FEAT-08).

**Acceptance criteria**
- [ ] Preset files shrink by at least 40% in total.
- [ ] No index-based preset IDs remain.
- [ ] A snapshot test shows the rendered preset list is unchanged.

**Depends on:** —

---

### FE-03 · App shell: navigation hook, event bridges, code splitting, lazy locales
`refactor` · **P1** · frontend, performance · Size **L** · **M3**

**Evidence**
- `src/App.tsx` has 1,673 lines, 13 `useState` and 12 `useEffect`.
- Views are a 14-member union chosen by a `switch` (`:896`), and the title is a chain of comparisons (`:1172-1191`).
- The app ID list is duplicated (`App.tsx:125-134` versus `config/appConfig.tsx:18-27`).
- Event listeners and migration/sync effects are inline (`:351-379`, `:540-620`).
- Nothing is lazy-loaded:
  - there is no `React.lazy` anywhere;
  - all four locales (about 664 KB) are imported statically (`src/i18n/index.ts:4-7`);
  - `src/icons/extracted/index.ts` is 135 KB;
  - CodeMirror, recharts, framer-motion and flexsearch all land in the main chunk.

**Proposal**
- Add `useViewNavigation` (with view metadata in a registry: id, title key, component, lazy loader), `useAppEventBridges`, `AppHeader` and `ProviderListView`.
- Use `React.lazy` for every non-default view.
- Add Vite `manualChunks` for codemirror, recharts and motion.
- Load locales on demand with i18next resources-to-backend, keeping only the active locale plus `en` as the fallback.
- Use a single `APP_IDS` source.

**Acceptance criteria**
- [ ] Record the initial chunk size before and after in the PR; the target is a reduction of at least 40%.
- [ ] `App.tsx` is under 500 lines.
- [ ] The saved-view restore still works and drops unknown or removed views gracefully.

**Depends on:** FE-10

---

### FE-04 · Route all `invoke` calls through the API layer
`refactor` · **P2** · frontend, ipc · Size **S** · **M3**

**Evidence**
- Direct `invoke` calls bypass `src/lib/api`:
  - `src/hooks/useProxyStatus.ts:26,69,94,126,176`, which duplicates `proxyApi` (`src/lib/api/proxy.ts:21-93`);
  - `useProxyConfig.ts:27`;
  - `theme-provider.tsx:109`;
  - `DatabaseUpgrade.tsx`;
  - `main.tsx`;
  - `lib/clipboard.ts`.

**Proposal**
- Replace the direct calls with the API modules, or with the generated bindings once REF-04 lands.
- Add an ESLint `no-restricted-imports` rule for `@tauri-apps/api/core` outside `src/lib/api`.

**Acceptance criteria**
- [ ] The lint rule is active with zero violations.

**Depends on:** QA-01 (and REF-04 if available)

---

### FE-05 · Consistent mutation error handling + unhandled promise fix
`fix` · **P1** · frontend, ux · Size **M** · **M3**

**Evidence**
- These mutations have no `onError`:
  - `useSkills.ts` (10 of 10)
  - `useMcp.ts` (4 of 4)
  - `useBackupManager.ts` (4 of 4)
  - `useOpenClaw.ts` (3 of 3)
  - `lib/query/omo.ts` (2 of 2)
  - `lib/query/usage.ts` (2 of 2)
  - `failover.ts` (4 of 5)
  - `proxy.ts` (3 of 7)
  - `useSaveSettingsMutation` (`mutations.ts:383-394`)
- `queryClient.ts:3-15` has no global `MutationCache`/`QueryCache` `onError`.
- `main.tsx:67-74` wraps `void listen(...)` in a try/catch that cannot catch the async rejection.

**Proposal**
- Add a global `MutationCache({ onError })` that shows a localized toast from `AppError.code` (REF-03) unless the mutation sets `meta: { silentError: true }`.
- Add `.catch` handlers to the `listen` calls.
- Add a `window.onunhandledrejection` logger.

**Acceptance criteria**
- [ ] A test: a failing mutation in each of the listed hooks shows a toast.
- [ ] No unhandled rejections appear in the vitest run.

**Depends on:** REF-03 (soft)

---

### FE-06 · Edit dialog may wipe unsaved edits on background refetch
`fix` · **P1** · frontend, providers · Size **S** · **M3** · *needs repro*

**Evidence**
- `ProviderForm.tsx:649-651` calls `form.reset(defaultValues)` whenever `initialData` changes.
- `EditProviderDialog.tsx:162-179` memoizes `initialData` on `provider?.meta`, which is an object reference.
- With `staleTime: 0` and `refetchOnWindowFocus: true` (`src/lib/query/queryClient.ts`), switching windows while the dialog is open can produce a new reference and reset the form.

**Proposal**
1. Write a repro test.
2. Reset only when `provider.id` changes or the dialog opens.
3. Give the providers query a sensible `staleTime` (e.g. 30 s).
4. Pause refetching while a form is dirty.

**Acceptance criteria**
- [ ] A test: edit a field, trigger a refetch, and the edit is preserved.

**Depends on:** —

---

### FE-07 · i18n completeness, parity, and no Chinese-only fallbacks
`fix` · **P1** · i18n · Size **M** · **M0 (part a) / M3 (part b)**

**Evidence**
- **(a) Keys missing from every locale.** 10 keys exist only as Chinese `defaultValue`s, so en and ja users see Chinese:
  - `proxy.server.stopped` and `proxy.server.stopFailed` (`useProxyStatus.ts:72,84`)
  - `providerForm.requiredFields` (`GrokBuildProviderForm.tsx:304`)
  - `providerForm.providerKeyStatusLoading` (`ProviderForm.tsx:1071,1100`)
  - `claudeDesktop.route.stopBlockedByTakeover`
  - `failover.tooltip.takeoverRequired`
  - `notifications.proxyReasonClaudeDesktop`
  - `provider.duplicateLiveIdsLoadFailed`
  - `codexConfig.noCommonConfigToApply`
  - `usage.unpriced`
- **(a) zh-TW gaps.** zh-TW is missing 30 `settings.tool*` keys and has 2 stray keys.
- **(b) Chinese-only validation.** Zod and validation messages are hard-coded in Chinese:
  - `src/lib/schemas/common.ts:9-95`
  - `lib/schemas/provider.ts:8-40`
  - `providerConfigUtils.ts:75-83`
  - `useCommonConfigSnippet.ts:261,340`
  - `useCodexTomlValidation.ts:30`
- **(b) Chinese fallbacks.** 696 lines carry Chinese `defaultValue` fallbacks.
- **(b) Ineffective fallbacks.** `UsageScriptModal.tsx` uses `t(k) || "..."` six times, and the fallback never fires.
- **(b) Wrong default language.** Unsupported system languages fall back to `zh` (`src/i18n/index.ts:11,60`).

**Proposal**
- **(a)** Add the missing keys to en, ja, zh and zh-TW.
- **(b)** Pass the translation function into zod schemas (or use error-map keys) instead of literal strings.
- **(b)** Remove the Chinese `defaultValue`s with a codemod, keeping only en defaults if any.
- **(b)** Make the fallback language `en`.
- **(b)** Remove the `|| "..."` patterns.

**Acceptance criteria**
- [ ] (a) The parity script (QA-02) reports 0 missing keys across all 4 locales.
- [ ] (b) A grep for CJK characters in `src/**/*.{ts,tsx}`, excluding `i18n/locales`, preset display names and tests, returns 0.
- [ ] (b) The default language for an unsupported locale is `en`.

**Depends on:** QA-02

---

### FE-08 · Accessibility pass: icon buttons, clickable divs, automated checks
`fix` · **P2** · a11y · Size **M** · **M3**

**Evidence**
- Of 97 `size="icon"` buttons, 91 have no `aria-label` and 67 have neither `aria-label` nor `title`. The worst files are `App.tsx`, `ProviderActions.tsx`, `OpenCodeFormFields.tsx`, `UniversalProviderCard.tsx`, `ProfileManageDialog.tsx`, `BackupListSection.tsx`, `GlobalProxySettings.tsx` and `SessionManagerPage.tsx`.
- Clickable `div`/`span` elements have no role or keyboard handler: `EndpointSpeedTest.tsx:569`, `OmoFormFields.tsx:1090`, `ProviderAdvancedConfig.tsx:59`, `UsageDateRangePicker.tsx:259`, `DailyMemoryPanel.tsx:474,523`.

**Proposal**
- Make the `IconButton` wrapper require a `label` prop, which renders as both `aria-label` and a tooltip.
- Convert the clickable divs to buttons.
- Add `vitest-axe` to the main view tests.
- Add an ESLint `jsx-a11y` rule.

**Acceptance criteria**
- [ ] Every icon-only button has an accessible name (lint enforced).
- [ ] The axe tests for the main views report 0 serious or critical violations.

**Depends on:** QA-01

---

### FE-09 · Replace 2–5 s proxy polling with backend events
`refactor` · **P2** · performance · Size **M** · **M3**

**Evidence:** Proxy queries poll every 2–5 s (`src/lib/query/proxy.ts:16,27,38`, `useProxyStatus.ts:28`), and `ProviderList.tsx:198` polls every 5 s. Together with refetch-on-focus, this means constant IPC traffic and DB reads while the app is idle.

**Proposal**
- Emit `proxy://status`, `proxy://provider-health` and `failover://switched` events from Rust.
- Invalidate or set query data from a single event bridge.
- Keep a slow 60 s poll as a safety net.

**Acceptance criteria**
- [ ] IPC calls per minute while idle are reduced by at least 90%, measured with a dev counter.
- [ ] Status updates appear within 500 ms of a change.

**Depends on:** —

---

### FE-10 · Remove or hide the "Agents — Coming Soon" stub view
`fix` · **P3** · ux · Size **S** · **M3**

**Evidence:** `src/components/agents/AgentsPanel.tsx:14-18` hard-codes English text and has an unused prop. `agents` is still a valid saved view (`App.tsx:106,152,944`), so users can land on an empty page after a restart.

**Proposal:** Remove the view, or hide it behind a dev flag, and migrate a saved `agents` view to `providers`.

**Acceptance criteria**
- [ ] A test: a stored `agents` view restores to `providers`.

**Depends on:** —

---

### FE-11 · Split remaining oversized components
`refactor` · **P2** · frontend · Size **L** · **M3**

**Evidence**
- `WebdavSyncSection.tsx`: 1,867 lines, 28 `useState`.
- `SessionManagerPage.tsx`: 1,753 lines.
- `UsageScriptModal.tsx`: 1,621 lines.
- `AboutSection.tsx`: 1,272 lines, 15 `useState`, all calls imperative.
- `OmoFormFields.tsx` (1,321), `OpenCodeFormFields.tsx` (1,147), `ClaudeDesktopProviderForm.tsx` (1,175), `ClaudeFormFields.tsx` (1,045), `CodexFormFields.tsx` (1,027).
- `providerConfigUtils.ts`: 1,534 lines.

**Proposal**
- `WebdavSyncSection` → WebDAV and S3 subforms plus a presets module.
- `UsageScriptModal` → one component per template mode (copilot, official, coding-plan, volcengine, zhipu, custom).
- `AboutSection` → `ToolManager` plus react-query hooks for versions and lifecycle.
- `SessionManagerPage` → list, detail, toolbar and a `useSessionFilters` hook.
- `providerConfigUtils` → `json.ts`, `toml.ts` and `env.ts`.

**Acceptance criteria**
- [ ] No component file exceeds 800 lines.
- [ ] Existing tests pass, and new hooks have unit tests.

**Depends on:** —

---

### FE-12 · Eliminate `any` hot spots
`chore` · **P3** · typescript · Size **S** · **M3**

**Evidence:** There are 79 `any` occurrences. The top files are:
- `UsageScriptModal.tsx` (13)
- `App.tsx` (12, mostly `WebkitAppRegion` style casts at `1064-1153`)
- `tomlUtils.ts` (7)
- `useTemplateValues.ts` (6)
- `providerConfigUtils.ts` (6)

**Proposal**
- Add a typed `dragRegion` CSS helper.
- Use proper TOML and JSON value types.
- Turn on `@typescript-eslint/no-explicit-any` as a warning, then make it an error.

**Acceptance criteria**
- [ ] There are fewer than 10 `any` occurrences, each with a justification comment.

**Depends on:** QA-01

---

## FEAT — Features

### FEAT-01 · Show circuit-breaker state per provider in the UI
`feature` · **P1** · proxy, failover · Size **M** · **M1**

**Evidence**
- `get_circuit_breaker_stats` always returns `Ok(None)` (`rs/commands/proxy.rs:443-454`, with a comment saying "return None for now").
- The frontend already queries it (`src/lib/query/failover.ts:86`).
- The router method behind it is `#[allow(dead_code)]` (`rs/proxy/provider_router.rs:216`).

**Proposal**
- Expose the breaker snapshot (`state`, `consecutive_failures`, `window_error_rate`, `opened_at`, `next_probe_at`) through `ProxyService`.
- In the failover queue UI, show a badge per provider (Closed / Open / HalfOpen) with a tooltip and a "reset breaker" action.

**Acceptance criteria**
- [ ] When the proxy is running, the command returns live stats; when it is stopped, it returns `None`.
- [ ] The UI badge updates via an event (FE-09) or a poll.
- [ ] "Reset breaker" works, with a test.

**Depends on:** PRX-08

---

### FEAT-02 · Enforce provider daily/monthly spend limits in the proxy
`feature` · **P1** · proxy, usage · Size **M** · **M1**

**Evidence:** `limitDailyUsd` and `limitMonthlyUsd` can be configured, but they are display-only. The only path to them is a command (`rs/commands/usage.rs:252-257`); the proxy never calls `check_provider_limits` (`rs/services/usage_stats.rs:1599`).

**Proposal**
- Before each attempt, check the cached spend for the provider (refresh at most every 30 s).
- If the provider is over its limit:
  - with failover on, skip it the same way as an Open breaker, and record the reason `limit_exceeded`;
  - with failover off, return 429 with an explanatory error in the right protocol shape.
- Notify the user when 80% and 100% of the limit is reached.

**Acceptance criteria**
- [ ] End-to-end test: with the limit exceeded and failover on, the request goes to the next provider; with failover off, the client gets a 429 with a clear message.
- [ ] The notification appears once per threshold per period.

**Depends on:** REF-13 (indexable limit query), QA-04

---

### FEAT-03 · Active health probes for open breakers
`feature` · **P2** · proxy, failover · Size **M** · **M4**

**Evidence:** `rs/proxy/health.rs` is a placeholder `HealthChecker`. Breakers only recover through live traffic, so a provider whose breaker is open is never re-tested while failover keeps routing around it.

**Proposal**
- While a breaker is Open, run a background probe per provider: a cheap model-list call or a minimal 1-token request, configurable per provider. Use exponential backoff from 30 s to 10 min.
- A successful probe moves the breaker to HalfOpen.
- Make probe cost opt-in, and reuse the existing stream-check / model-test feature.

**Acceptance criteria**
- [ ] End-to-end test: an upstream that recovers is detected without any client traffic.
- [ ] Probes respect the user's proxy settings and are logged separately from usage.

**Depends on:** PRX-08

---

### FEAT-04 · One-click session resume on Windows and Linux
`feature` · **P1** · sessions · Size **M** · **M4**

**Evidence:** `rs/session_manager/terminal/mod.rs:13` returns "Terminal resume is only supported on macOS". Working Windows and Linux terminal launchers already exist in `rs/commands/misc.rs` (`:2719`, `:3098-3342`).

**Proposal**
- Use the unified `terminal/` module from REF-06.
- Support these terminals:
  - Windows: Windows Terminal, PowerShell, cmd.
  - Linux: gnome-terminal, konsole, kitty, alacritty, wezterm, xterm.
- Remember the last terminal used, per the PRD FR-12.
- Add configurable resume-command templates per provider.

**Acceptance criteria**
- [ ] Resume works on all 3 OSes (manual QA matrix in the PR).
- [ ] Fallback to "copy command" when no terminal is found.
- [ ] Unit tests cover command construction and quoting per OS.

**Depends on:** REF-06

---

### FEAT-05 · Persistent, incremental session index + sensitive-info masking
`feature` · **P2** · sessions, performance · Size **L** · **M4**

**Evidence:** `scan_sessions()` (`rs/session_manager/mod.rs:58`) does a full threaded rescan on every list call. The persistent index and incremental updates in `session-manager.md` FR-2 are not built, and nothing masks or redacts sensitive content.

**Proposal**
- Add a `session_index` table keyed by (provider, path), holding mtime, size, title, cwd, message count and last timestamp. Rescan only changed files, optionally triggered by `notify`-based file watching.
- Add a "mask secrets" display toggle: regex patterns for `sk-…`, `AKIA…`, bearer tokens, and env-style `KEY=…`.

**Acceptance criteria**
- [ ] Listing 1,000 sessions takes under 300 ms on a warm index (benchmark in the PR).
- [ ] With masking on, known token patterns are hidden in the detail view and on copy, with tests.

**Depends on:** —

---

### FEAT-06 · Store secrets in the OS keychain
`feature` · **P1** · security · Size **L** · **M4**

**Evidence**
- The WebDAV password and S3 secret are stored in plaintext in `settings.json` (`rs/settings.rs:120,197`).
- Provider API keys are stored in plaintext in `cc-switch.db`.
- There is no keyring dependency.

**Proposal**
- Add the `keyring` crate: macOS Keychain, Windows Credential Manager, and Secret Service on Linux.
- The DB stores a `secret_ref` instead of the value.
- Migrate on first launch, behind a setting that is on by default where a keychain is available. Fall back to plaintext with a visible warning.
- Export/import (`import_export_sync`) can include or exclude secrets, with an explicit choice.
- Note: live CLI config files still need plaintext keys, because the CLIs read them. This feature protects CC Switch's own stores.

**Acceptance criteria**
- [ ] After migration, no API key remains in the DB or `settings.json` (test against a fixture DB).
- [ ] The headless Linux fallback path is tested.
- [ ] A downgrade path is documented.

**Depends on:** SEC-04

---

### FEAT-07 · End-to-end encrypted WebDAV/S3 sync payloads
`feature` · **P1** · sync, security · Size **M** · **M4**

**Evidence:** The `db.sql` sync payload is uploaded unredacted (`rs/services/sync_protocol.rs:109`), including every provider API key.

**Proposal**
- Add an optional passphrase for sync.
- Derive the key with Argon2id and encrypt with XChaCha20-Poly1305 (the `age` crate is an alternative).
- Add a versioned envelope header to the payload.
- Remote devices prompt for the passphrase once, and it is stored in the keychain (FEAT-06).

**Acceptance criteria**
- [ ] An encrypted upload/download round-trip test passes.
- [ ] A wrong passphrase gives a clear error.
- [ ] An unencrypted legacy payload still imports.

**Depends on:** FEAT-06 (soft)

---

### FEAT-08 · Remote, signed preset & pricing catalog
`feature` · **P1** · presets, pricing · Size **L** · **M4**

**Evidence**
- Most "Added/Changed" changelog entries are preset or sponsor churn and pricing seeds.
- Presets are compiled into the frontend (11.2k lines) and pricing into `schema.rs` (about 880 lines), so every update needs an app release.
- Pricing import from models.dev exists, but the defaults are still hand-seeded.

**Proposal**
- Publish `catalog.json` (vendors, presets and pricing) as a release asset or on a static host, signed with the existing minisign key.
- The app fetches it on a schedule (default daily, can be disabled), verifies the signature, and caches it. The bundled copy is the fallback.
- Use a CI job to regenerate the pricing section from models.dev.

**Acceptance criteria**
- [ ] A tampered catalog is rejected (test).
- [ ] Offline startup uses the bundled catalog.
- [ ] A preset-only change can ship without a new app release (demonstrated once).

**Depends on:** FE-02, REF-09

---

### FEAT-09 · Project profiles: directory auto-activation and import/export
`feature` · **P1** · profiles · Size **L** · **M4**

**Evidence:** Project profiles shipped in 3.17 (schema v12) with a manual switcher. Users of per-directory tooling would expect the profile to switch on `cd`.

**Proposal**
- Support a `.cc-switch.toml` (or a profile-to-path mapping in the DB). A shell hook (`cc-switch hook zsh|bash|fish|pwsh`) or the session launcher activates the matching profile when the user enters the directory.
- Share profiles through deeplink or JSON export/import.
- Guard against unexpected writes: auto-activation only applies to apps that support project-scoped config, otherwise it asks first.

**Acceptance criteria**
- [ ] A design doc is approved first.
- [ ] Hook scripts have tests.
- [ ] Profile import/export round-trips.

**Depends on:** —

---

### FEAT-10 · Deeplink completion: claude-desktop target, `config_url`, unified app list
`feature` · **P2** · deeplink · Size **M** · **M4**

**Evidence**
- Remote fetch for `config_url` is unimplemented (TODO at `rs/deeplink/provider.rs:594-598`).
- Providers cannot target `claude-desktop` (`rs/deeplink/parser.rs:82`).
- App lists are hardcoded and inconsistent (`parser.rs:81-89,263-273`).
- OpenClaw MCP is unsupported (`deeplink/mcp.rs:166-169`).

**Proposal**
- Derive app lists from the `AppAdapter` registry (REF-01).
- Implement `config_url`: HTTPS only, a size cap, a content-type check, and the full config shown in the confirmation dialog.
- Allow `claude-desktop` as a target.

**Acceptance criteria**
- [ ] Integration tests in `src-tauri/tests/deeplink_import.rs` (currently 2 tests) cover every app, `config_url` success, oversize rejection, and non-HTTPS rejection.

**Depends on:** REF-01, SEC-02

---

### FEAT-11 · MCP parity across apps
`feature` · **P2** · mcp · Size **M** · **M4**

**Evidence**
- `sync_enabled_to_*` exists only for Claude, Codex and Gemini (`rs/mcp/mod.rs:23-40`). There is no equivalent for Grok Build, Hermes or OpenCode, and no OpenClaw MCP support.
- `rs/services/mcp.rs`, `rs/mcp/{claude,codex,gemini}.rs` and `dao/mcp.rs` have no tests.

**Proposal:** Implement `McpTarget` (REF-01) for every app whose CLI supports MCP, and add round-trip tests (read → write → read) per app.

**Acceptance criteria**
- [ ] Every app whose CLI supports MCP has an `McpTarget`, with a round-trip test.
- [ ] The UI enablement matrix is derived from the adapter capabilities.

**Depends on:** REF-01, REF-02

---

### FEAT-12 · Spike: proxy/takeover for OpenCode, OpenClaw and Hermes
`feature` (spike) · **P3** · proxy · Size **M** · **M4**

**Evidence:** Takeover and routes cover only Claude, Codex, Gemini and Grok Build (`rs/services/proxy.rs:1528-1580`, `rs/proxy/server.rs:291-366`). Users of the additive-mode apps get no failover or usage tracking.

**Proposal:** Write a 1–2 page design: which protocol each app speaks, how its config would point at the proxy, and how additive mode interacts with takeover. Then decide go or no-go.

**Acceptance criteria**
- [ ] The design doc is merged under `docs/dev/`.
- [ ] Follow-up tickets are filed if the decision is "go".

**Depends on:** REF-08

---

### FEAT-13 · Configurable failover policies (retry, backoff, fail-back)
`feature` · **P2** · proxy, failover · Size **M** · **M4**

**Evidence:** Each provider is tried exactly once per request (`rs/proxy/forwarder.rs:478`). There is no per-provider retry, no backoff, and no setting for fail-back behaviour.

**Proposal**
- Per-app policy settings:
  - per-provider retries on 429/5xx with jittered backoff, honouring `Retry-After`;
  - fail-back mode: `immediate` / `after-dwell` / `manual`;
  - dwell time.
- Defaults should match today's behaviour, except the hysteresis added in PRX-09.

**Acceptance criteria**
- [ ] End-to-end tests for each policy mode.
- [ ] Settings UI with i18n strings in all 4 locales.

**Depends on:** PRX-09

---

### FEAT-14 · German locale (app + manual)
`feature` · **P3** · i18n · Size **M** · **M4**

**Evidence:** `README_DE.md` exists, but the app has no `de` locale and there is no `docs/user-manual/de`.

**Proposal:** Add `src/i18n/locales/de.json` (community or machine-assisted translation, then reviewed) once FE-07 has removed the hardcoded strings.

**Acceptance criteria**
- [ ] The parity check passes for `de`.
- [ ] System locale `de-*` is auto-selected.

**Depends on:** FE-07, QA-02

---

### FEAT-15 · Activity center (notifications & background events)
`feature` · **P2** · ux · Size **M** · **M4**

**Evidence:** Failover switches, sync results, migrations, env conflicts and import results surface as transient toasts wired inline in `App.tsx`, or not at all: for example, `try_switch` errors are dropped (`forwarder.rs:525`).

**Proposal**
- Add an in-app activity log as a bell icon with a drawer, backed by a capped table of 500 entries.
- Event types: failover switched, breaker opened, limit reached, sync done/failed, migration done, import results.
- Optional OS notifications, per type.

**Acceptance criteria**
- [ ] Events persist across restarts.
- [ ] A "mark all read" action.
- [ ] Each event type has a component test.

**Depends on:** FE-03, FE-09

---

### FEAT-16 · Undo / trash for destructive actions
`feature` · **P2** · ux · Size **M** · **M4**

**Evidence:** Deleting a provider, an MCP server or a skill, and `removeFromLiveConfig` (`src/App.tsx:663`), all act immediately with no way to undo.

**Proposal**
- Soft-delete with a 10 s "Undo" toast.
- A trash view keeps items for 30 days.
- Live-config removal snapshots the previous live content for restore.

**Acceptance criteria**
- [ ] Undo restores the DB row and the live config, with a test.
- [ ] The trash is purged after its retention period.

**Depends on:** —

---

### FEAT-17 · Release channels (stable/beta) with real release notes in the updater
`feature` · **P2** · release · Size **M** · **M4**

**Evidence**
- Every GitHub release is published with `prerelease: true` (`.github/workflows/release.yml:612`).
- `latest.json` notes are just `"Release $TAG"`, and the release body is a hardcoded Chinese template.
- The updater has a single endpoint (`src-tauri/tauri.conf.json:62-66`).

**Proposal**
- Two update endpoints (`latest.json` and `beta.json`) and a channel setting in the app.
- Inject the matching `docs/release-notes/vX.Y.Z-{lang}.md` into the update manifest, and show localized notes in the update dialog.
- Publish stable releases as non-prerelease.

**Acceptance criteria**
- [ ] A beta tag such as `v3.18.0-beta.1` publishes only to the beta channel.
- [ ] The update dialog shows real notes in the user's locale.

**Depends on:** QA-11

---

## QA — CI, testing, release engineering

### QA-01 · Add ESLint (typescript-eslint, react-hooks, jsx-a11y) to CI
`chore` · **P1** · ci, frontend · Size **M** · **M3**

**Evidence:** There is no ESLint dependency or config, and CI runs only typecheck, format and tests (`.github/workflows/ci.yml:48-54`). `CONTRIBUTING.md:45,60` documents a `pnpm lint` script that doesn't exist. `react-hooks/exhaustive-deps` is not enforced anywhere.

**Proposal**
- Add an ESLint flat config with these rules:
  - `@typescript-eslint/recommended`
  - `react-hooks`
  - `jsx-a11y`
  - `no-restricted-imports` (FE-04)
- Phase 1: warnings only, plus a baseline file.
- Phase 2: errors on changed files.
- Phase 3: errors everywhere.

**Acceptance criteria**
- [ ] `pnpm lint` exists and runs in CI.
- [ ] `exhaustive-deps` is an error for new code.

**Depends on:** —

---

### QA-02 · i18n key-parity check in CI
`chore` · **P1** · ci, i18n · Size **S** · **M0**

**Evidence:** Key counts per locale are en 2,583, ja 2,583, zh 2,583 and zh-TW 2,555. 10 keys used in code exist in no locale (see FE-07). `.github/labeler.yml:26` points at the wrong locale path (`src/locales/**`).

**Proposal**
- Add `scripts/check-i18n.ts`, which:
  - loads all locale files;
  - fails on missing or extra keys relative to `en`;
  - fails on `t("literal")` keys that are absent from `en`, collected with a static scan;
  - warns on unused keys.

**Acceptance criteria**
- [ ] The CI job fails on any locale drift.
- [ ] It passes after FE-07a.

**Depends on:** —

---

### QA-03 · Supply-chain scanning: cargo-deny, pnpm audit, CodeQL
`chore` · **P1** · ci, security · Size **S** · **CI**

**Evidence:** CI has no `cargo audit` or `cargo deny`, no `pnpm audit`, no CodeQL and no SBOM. Dependabot is configured (weekly), which covers updates but not advisories on pinned transitive dependencies.

**Proposal**
- Add `cargo-deny` covering advisories, licenses, bans and sources.
- Add `pnpm audit --prod` at high severity.
- Add CodeQL for JS/TS and Rust.
- Add a CycloneDX SBOM to release artifacts.

**Acceptance criteria**
- [ ] The jobs run on PRs and weekly.
- [ ] Existing findings are triaged into tickets or an allowlist with justification.

**Depends on:** —

---

### QA-04 · Proxy end-to-end test harness with a mock upstream
`test` · **P0 for M1** · proxy · Size **L** · **M1 (first)**

**Evidence**
- No test starts `ProxyServer` against a mock upstream, and there is no wiremock or httpmock dependency.
- `src-tauri/tests/proxy_commands.rs` has only 2 pricing tests.
- These modules have 0 tests: `server.rs`, `error.rs`, `failover_switch.rs`, `switch_lock.rs`, `handler_config.rs`, `providers/adapter.rs`, `codex_chat_common.rs`.
- Proxy plus Codex account for about 130 changelog fix bullets.

**Proposal**
- Add `src-tauri/tests/proxy_e2e/` with a scriptable mock upstream built on axum or wiremock. It should support:
  - scripted SSE chunk sequences with delays;
  - stalls and disconnects;
  - status codes;
  - header capture (casing).
- Fixtures are SSE transcripts recorded from real upstreams, with secrets scrubbed.
- Provide helpers to start a proxy on an ephemeral port with an in-memory DB.
- Initial scenarios:
  - the 5 bridges × (stream, non-stream);
  - failover on 5xx;
  - fail-back;
  - timeouts;
  - final event without a trailing delimiter;
  - malformed client JSON;
  - auth (SEC-05).

**Acceptance criteria**
- [ ] The harness runs in `cargo test` on all 3 OS CI runners in under 60 s.
- [ ] At least 25 scenarios are covered.
- [ ] A README explains how to record a new fixture.

**Depends on:** —

---

### QA-05 · Migration chain tests from every historical schema version
`test` · **P1** · database · Size **M** · **M0/M2**

**Evidence:** Migration tests exist only for v0/1→, v4 and v10–15 (`rs/database/tests.rs:187-895`, `schema.rs:2911-3002`). There is no full-chain test, no test that `create_tables` is safe on an old or newer DB, and the JSON→SQLite path (`database/migration.rs`) has 0 tests.

**Proposal**
- Commit golden DB fixtures for each released schema version (v1…v15), generated from tagged builds and kept small.
- Test each fixture migrating to latest, then assert invariants: row counts, no NULLs in required columns, foreign keys hold, and `PRAGMA integrity_check`.
- Add a "newer DB" refusal test (FIX-02).

**Acceptance criteria**
- [ ] Every fixture migrates to latest successfully.
- [ ] Adding a new migration without a fixture bump fails CI.

**Depends on:** —

---

### QA-06 · Frontend test gaps + coverage thresholds
`test` · **P2** · frontend · Size **L** · **M3**

**Evidence**
- 437 tests exist, but these have none:
  - **Hooks:** `useSkills`, `useMcp`, `useBackupManager`, `useOpenClaw`, `useHermes`, `useGlobalProxy`, `useProxyConfig`, `useSessionSearch`, `useStreamCheck`, `useTauriEvent`.
  - **Components:** `DeepLinkImportDialog`, `ProxyPanel`, `AutoFailoverConfigPanel`, `FailoverQueueManager`, `CircuitBreakerConfigPanel`, `CodexFormFields`, `GeminiFormFields`, `OpenClawFormFields`, `HermesFormFields`, `EndpointSpeedTest`, `ProfileManageDialog`, `BackupListSection`.
  - **Utilities:** `errorUtils`.
- MSW mocks about 59 of the 268 commands (`tests/msw/handlers.ts`).
- `vitest.config.ts` has no coverage thresholds.

**Proposal**
- Enable v8 coverage and publish it as a CI artifact. Set an initial threshold at the current baseline, then ratchet it up.
- Add tests for the listed hooks and components, prioritizing DeepLinkImportDialog (SEC-02) and the failover panels.
- Generate MSW handlers from the bindings (REF-04).

**Acceptance criteria**
- [ ] Coverage is reported on every PR.
- [ ] The threshold is enforced.
- [ ] Every listed item has at least one test.

**Depends on:** REF-04 (soft)

---

### QA-07 · Build the app bundle on PRs (catch packaging breakage early)
`chore` · **P2** · ci · Size **S** · **CI**

**Evidence:** CI never runs `vite build` or `tauri build`. Packaging breakage shows up only at tag time, in `release.yml`.

**Proposal**
- Add a PR job that runs `pnpm build:renderer` and `tauri build --no-bundle` (or `--bundles deb`) on Linux, with Rust and pnpm caching.
- Run the full bundle matrix nightly.
- Report bundle size (ties into FE-03).

**Acceptance criteria**
- [ ] PR builds run in under 15 min with caching.
- [ ] The nightly matrix runs green.

**Depends on:** —

---

### QA-08 · Use the pinned Rust toolchain consistently
`chore` · **P1** · ci · Size **S** · **M0**

**Evidence:** CI and release use `dtolnay/rust-toolchain@stable`, while `rust-toolchain.toml` pins `1.95`. `CONTRIBUTING.md` says "Rust 1.85+". This allows CI and local builds to differ.

**Proposal:** Have the workflows read `rust-toolchain.toml` (or let rustup honour it), and fix CONTRIBUTING.

**Acceptance criteria**
- [ ] One source of truth for the toolchain version.
- [ ] Docs match.

**Depends on:** —

---

### QA-09 · Code signing for Windows (Authenticode) and Linux packages
`chore` · **P2** · release · Size **M** · **CI**

**Evidence:** Windows MSI and exe files are not Authenticode-signed, so users see SmartScreen warnings. Only the minisign updater signature exists. Linux deb and rpm packages are unsigned.

**Proposal**
- Sign Windows builds with Azure Trusted Signing or an OV/EV certificate, via a signtool step or Tauri's `signCommand`.
- GPG-sign the deb and rpm packages and publish the public key.
- Document verification in the README.

**Acceptance criteria**
- [ ] Windows artifacts pass `signtool verify`.
- [ ] Linux packages verify with the published key.

**Depends on:** budget and certificate decision (owner)

---

### QA-10 · Flatpak: build it or drop it
`chore` · **P3** · release, linux · Size **M** · **CI**

**Evidence:** `release.yml:69-70` installs flatpak and flatpak-builder but never builds a bundle. The metainfo has no `<releases>` block. The manifest uses GNOME 46 with `--filesystem=home`, so it isn't Flathub-ready.

**Proposal:** Decide on one of:
- (a) build the `.flatpak` bundle in release CI and add `<releases>`, generated from the changelog; or
- (b) remove the unused apt install and mark flatpak as community-maintained.

**Acceptance criteria**
- [ ] A decision is recorded and implemented.
- [ ] No dead CI steps remain.

**Depends on:** —

---

### QA-11 · Release automation: version bump, Unreleased changelog, notes
`chore` · **P2** · release · Size **M** · **CI**

**Evidence**
- `tauri.conf.json`, `Cargo.toml` and `package.json` versions are bumped by hand (commit `c154d30`).
- CHANGELOG has no `Unreleased` section, so post-3.17.0 commits such as `1c0ee0c` (Grok Build) and `997be22` aren't recorded.
- `latest.json` is hand-assembled in bash (`release.yml:636-739`).

**Proposal**
- Add `scripts/release.ts <version>`. It bumps all 3 files, moves `Unreleased` to the new version, and creates a tag.
- Optionally adopt Conventional Commits tooling (`git-cliff`) to draft the changelog.
- Replace the bash JSON assembly with a small script that has tests.

**Acceptance criteria**
- [ ] A single command prepares a release.
- [ ] A CI check ensures the 3 version strings match.

**Depends on:** —

---

### QA-12 · Fix repo automation paper cuts
`chore` · **P1** · ci · Size **S** · **M0**

**Evidence**
- `.github/labeler.yml:26` uses `src/locales/**`, but the real path is `src/i18n/locales/**`.
- The PR template has no checklist items for `cargo test`, `cargo fmt` or `pnpm test:unit`.
- `claude.yml` references a CLAUDE.md that doesn't exist.

**Proposal**
- Fix the labeler path.
- Extend the PR template checklist.
- Add CLAUDE.md / AGENTS.md (see DOC-01).

**Acceptance criteria**
- [ ] The i18n label fires on a locale PR.
- [ ] The template is updated.

**Depends on:** —

---

## DOC — Documentation

### DOC-01 · Architecture & contributor docs (+ CLAUDE.md/AGENTS.md)
`docs` · **P1** · docs · Size **M** · **M2**

**Evidence:** There are no architecture docs, ADRs or testing guide. The proxy pipeline, DB schema and migrations, provider and live-config projection model, and command map are all undocumented. `claude.yml` expects a CLAUDE.md.

**Proposal**
- Add `docs/dev/` with:
  - `architecture.md`: a component diagram, the request flow through the proxy, and the provider → live projection;
  - `database.md`: tables, the migration policy, and how to add a migration;
  - `adding-an-app.md`: written once REF-01 lands;
  - `testing.md`: covering QA-04 and QA-05;
  - `error-codes.md` (REF-03);
  - `adr/` for decisions such as the keychain, catalog signing and SSE decoder.
- Add a root `CLAUDE.md` / `AGENTS.md` with build, test and conventions.

**Acceptance criteria**
- [ ] A new contributor can add a migration and a proxy test using only the docs. Validate this with one external contributor.

**Depends on:** —

---

### DOC-02 · Fix stale CONTRIBUTING.md
`docs` · **P1** · docs · Size **S** · **M0**

**Evidence:**
- Wrong i18n paths: `src/locales/*/translation.json` at `CONTRIBUTING.md:116-118` and `244-246`. The real path is `src/i18n/locales/*.json`.
- It documents a `pnpm lint` script that doesn't exist.
- It says Node 18+, but CI uses Node 20.
- It omits zh-TW.
- The Rust version is wrong (see QA-08).

**Proposal:** Correct all of the above, and link to `docs/dev/`.

**Acceptance criteria**
- [ ] Every command in CONTRIBUTING runs successfully on a fresh clone.

**Depends on:** QA-01 (for `pnpm lint`)

---

### DOC-03 · User manual: 3.17 features and corrections
`docs` · **P2** · docs · Size **M** · **M3**

**Evidence**
- The last manual update was 2026-07-08.
- There is no page for Project profiles and no mention of Grok Build.
- `en/3-extensions/3.4-sessions.md:9` gives the Claude sessions path as `~/.cache/claude/projects`. The code uses the config dir plus `projects` (`rs/session_manager/providers/claude.rs:18`).
- The same page says "six session sources", but there are now 8 providers.
- `proxy-guide` exists only in Chinese.

**Proposal**
- Add the profiles and Grok Build pages in en, ja and zh.
- Fix the sessions page.
- Translate the proxy guide.
- Add a docs checklist item to the PR template for user-facing changes.

**Acceptance criteria**
- [ ] The manual covers every top-level view in the app, in all 3 manual locales.

**Depends on:** —

---

### DOC-04 · Move and refresh the Session Manager PRD
`docs` · **P3** · docs · Size **S** · **M4**

**Evidence:** `session-manager.md` sits at the repo root, is written in Chinese, and describes the macOS-only v1 plan. The implementation has gone beyond it (7 providers, deletion, grouped view), but FR-2 (index), FR-11 on other OSes, and masking are still missing.

**Proposal**
- Move it to `docs/dev/specs/session-manager-v1.md`.
- Write `session-manager-v2.md` covering FEAT-04 and FEAT-05.

**Acceptance criteria**
- [ ] The repo root no longer contains spec docs.
- [ ] The v2 spec is linked from FEAT-04 and FEAT-05.

**Depends on:** —

---

### DOC-05 · Threat model in SECURITY.md
`docs` · **P2** · security · Size **S** · **M2**

**Evidence:** `SECURITY.md` has a reporting process but no threat model. It doesn't cover the local proxy (network exposure, credential injection), the deeplink trust boundary, the usage script sandbox, or credential storage.

**Proposal:** Add a "Security model" section that covers trust boundaries, what CC Switch stores and where, and recommended settings. Reference SEC-* and FEAT-06/07.

**Acceptance criteria**
- [ ] The section is reviewed by the maintainer and linked from the README.

**Depends on:** SEC-05, FEAT-06 (to describe the final state)
