# CC Switch — Next-Phase Roadmap (post v3.17.0)

> Status: **Proposal** · Drafted 2026-11-29 against `main` @ `613fef7` (v3.17.0 + 11 commits)
> Scope: fixes, refactors and features for the next 3 minor releases.
> Source: a full read-only audit of `src-tauri/src` (Rust, ~148k lines) and `src` (React/TS, ~81k lines).
> The highest-severity findings were checked by hand.
> `file:line` refs are as of `613fef7`.

---

## 0. Executive summary

v3.17 shipped a lot of features: project profiles, Codex official takeover, Grok Build, and bridge hardening.
That speed has left debt in three areas.

1. **Security exposure in the local trust boundary.**
   - Unauthenticated proxy routes that inject real upstream keys.
   - Sync import that executes remote SQL verbatim.
   - A zip-slip in skill download.
   - API keys written to world-readable `/tmp` files.
   - Usage scripts running in a QuickJS sandbox with no CPU or memory limit.
2. **Concurrency and durability.**
   - A single `std::sync::Mutex<Connection>` with no WAL is hit on every proxied request.
   - Provider switching runs `block_on` on the Tauri main thread.
   - Several user-owned files (`settings.json`, shell rc files, `~/.claude/config.json`) are written non-atomically.
3. **Structural debt that slows every feature.**
   - God files: `services/proxy.rs` 7.2k lines, `commands/misc.rs` 5.4k, `ProviderForm.tsx` 2.6k, `App.tsx` 1.7k.
   - No shared abstraction for the 7 per-app live configs.
   - About 18k lines of point-to-point protocol bridges with 5–6 copies of each mapper.
   - About 12.8k lines of copy-pasted provider presets.
   - No ESLint; i18n keys drift between locales.

Proposed sequencing:

| Release | Theme | Duration (est.) | Exit criteria |
|---|---|---|---|
| **v3.17.1** | Security & data-loss hotfix | 1–2 wks | All P0 tickets closed; regression tests added |
| **v3.18.0** | Stability, correctness, guardrails | 3–4 wks | No main-thread `block_on` in commands; WAL + pooled DB; ESLint + i18n parity in CI |
| **v3.19.0** | Structural refactor (no user-visible change) | 4–6 wks | `AppLiveConfig` trait; proxy service split; bridge IR for ≥2 protocols; ProviderForm adapters; vendor registry |
| **v3.20.0** | Features on the new foundation | 4–6 wks | Keychain secrets, encrypted sync, proxy access tokens, remote deep-link config, UI for hidden backend features |

Refactors (v3.19) are deliberately placed **after** the guardrails (v3.18). ESLint, the i18n parity test, and the concurrency and migration tests make the large moves safe.

---

## 1. Ticket conventions

- **ID prefixes:**
  - `SEC` security
  - `FIX` bug fix
  - `REF` refactor
  - `PERF` performance
  - `QA` tests/CI/tooling
  - `I18N` localization
  - `A11Y` accessibility
  - `FEAT` feature
  - `DOC` docs
- **Priority:**
  - **P0** ship in a hotfix
  - **P1** next minor
  - **P2** planned
  - **P3** nice to have
- **Size:**
  - **S** ≤1 day
  - **M** 2–4 days
  - **L** 1–2 weeks
  - **XL** >2 weeks (split before starting)
- **Suggested labels:** `type:*`, `area:proxy|db|sync|providers|skills|mcp|frontend|i18n|ci`, `prio:P*`, `size:*`, `milestone:v3.17.1|v3.18|v3.19|v3.20`.

Each ticket below lists **Problem**, **Where**, **Proposal**, **Acceptance criteria (AC)** and **Depends on** where relevant.

---

## 2. Milestone v3.17.1 — Security & data-loss hotfix

### SEC-01 · Zip-slip in skill archive download · P0 · S
- **Where:** `src-tauri/src/services/skill.rs:2273-2289` (`download_and_extract`).
- **Problem:**
  - The code computes `dest.join(relative_path)`, where `relative_path` is the raw `file.name()` with only the root prefix stripped.
  - An entry such as `root/../../.zshrc` writes outside `dest`.
  - Symlink entries are also materialised.
  - The sibling `extract_local_zip` (~2697) and `webdav_sync/archive.rs:115` already use `enclosed_name()`.
- **Proposal:**
  - Use `file.enclosed_name()` and reject `None`.
  - Canonicalize and assert `starts_with(dest)`.
  - Reject symlink targets that resolve outside `dest`.
  - Cap the total uncompressed size (e.g. 100 MB) and the entry count (e.g. 10k).
  - Stream to disk instead of buffering the whole archive (~2255).
  - Extract a shared `safe_extract_zip()` used by all three call sites.
- **AC:**
  - Unit tests with crafted archives for `../`, absolute paths, symlink escape and a zip bomb all return an error and write nothing outside `dest`.

### SEC-02 · Sync import executes arbitrary remote SQL · P0 · M
- **Where:**
  - `src-tauri/src/database/backup.rs:115-126` (`execute_batch(sql_content)`)
  - header check `backup.rs:166-177`
  - callers in `services/webdav_sync*`, `services/s3_sync.rs`
- **Problem:** A compromised or MITM'd WebDAV/S3 remote can ship a dump containing any of:
  - `ATTACH DATABASE` (writes arbitrary files),
  - `CREATE TRIGGER` (persistent logic that survives the swap),
  - silently rewritten provider `base_url`s, which exfiltrates every API key on the next request.
- **Proposal:**
  - Install a `rusqlite` authorizer (`Connection::authorizer`) on the temp import connection. Allow only `INSERT` into known tables and the schema DDL that our own exporter emits. Deny `ATTACH`, `TRIGGER`, `VIEW`, `PRAGMA` writes and `load_extension`.
  - After import, diff provider `base_url`s against local values. If any changed, show a confirmation dialog listing them before the swap.
- **AC:**
  - Fixture dumps containing `ATTACH`, a trigger, or a view are rejected with a clear localized error.
  - A legitimate dump from v3.15, v3.16 and v3.17 still imports.
- **Follow-up:** FEAT-02 (encrypted sync payloads).

### SEC-03 · Local proxy injects real keys for unauthenticated callers · P0 · M
- **Where:**
  - `src-tauri/src/proxy/handlers.rs:256-281` (only `/claude-desktop/*` checks a token)
  - router in `proxy/server.rs`
  - bind address `proxy/types.rs:45`, `services/proxy.rs:1474`
- **Problem:**
  - Any local process can POST to `/v1/messages`, `/v1/responses`, `/chat/completions` or `/v1beta/*` and spend the user's credits.
  - So can any web page, because a `text/plain` "simple" POST needs no CORS preflight, and DNS rebinding works because `Host` is not checked.
  - The user can bind to `0.0.0.0` without any warning, which exposes this to the LAN.
  - The token comparison is not constant-time.
- **Proposal (hotfix part):**
  1. Reject requests whose `Host` is not `127.0.0.1:<port>`, `localhost:<port>` or `[::1]:<port>`, unless the bind is non-loopback.
  2. Reject requests carrying a browser `Origin` header, or `Sec-Fetch-Site: cross-site`.
  3. Require `Content-Type: application/json` on POST routes.
  4. Use `subtle::ConstantTimeEq` for the Claude Desktop token.
  5. Show a warning dialog and require an explicit opt-in when saving a non-loopback listen address.
- **AC:**
  - Integration test: a request with a foreign `Host` gets 403.
  - Integration test: a request with `Origin: https://evil.example` gets 403.
  - Integration test: a `text/plain` body gets 415.
  - Integration test: CLI-style requests (no Origin, loopback Host) still pass.
- **Follow-up:** FEAT-03 (per-client access tokens).

### SEC-04 · API keys written to world-readable, predictable temp files · P0 · S
- **Where:**
  - `src-tauri/src/commands/misc.rs:2724-2773` (`/tmp/claude_<provider_id>_<pid>.json`)
  - similar paths at `misc.rs:2788`, `3121`, `3344`
- **Problem:**
  - The files are created with the default 0644 mode in shared `/tmp`, so other users can read them.
  - The path is predictable, which allows symlink attacks.
  - `provider_id` is not sanitised in the filename.
  - The file is only deleted on shell EXIT.
- **Proposal:**
  - Use `tempfile::Builder` with a random suffix, creating the file with 0600 and `O_EXCL`, under `$XDG_RUNTIME_DIR` or the app cache dir.
  - Sanitise the id.
  - Delete the file after the terminal has read it, or pass the values via env instead.
- **AC:**
  - On Linux and macOS the file mode is 0600 and the name is unpredictable.
  - A test asserts the mode.

### SEC-05 · Usage scripts can hang or OOM the backend · P0 · M
- **Where:** `src-tauri/src/usage_script.rs:30-96, 115-203, 227, 401-420, 497-500`.
- **Problem:**
  - User and deep-link-imported JS runs synchronously inside an async fn, with no interrupt handler, memory limit or stack limit. `while(true){}` pins a tokio worker forever.
  - The script is evaluated twice.
  - Template variables, including the API key, are spliced raw into the JS source (an injection risk).
  - The "custom" template skips the HTTPS and same-origin checks.
- **Proposal:**
  - Run evaluation in `spawn_blocking`.
  - Set `runtime.set_memory_limit(32MB)`, `set_max_stack_size(1MB)`, and an interrupt handler with a 2 s deadline.
  - Evaluate once and cache the extracted request config.
  - Pass variables as a frozen global object (`ctx.globals().set("vars", …)`) instead of string-splicing.
  - Require HTTPS for the custom template, except for loopback.
- **AC:**
  - Tests: an infinite loop returns a "timeout" error within 3 s.
  - Tests: allocating a 1 GB string returns a "memory limit" error.
  - Tests: a key containing `"` or `\` does not break the script.

### SEC-06 · Secrets leaked to logs · P0 · S
- **Where:**
  - `src-tauri/src/lib.rs:143` (raw deep-link URL at debug level; it may contain `apiKey=`)
  - `proxy/handlers.rs:545,550,1113,1118` (full upstream body at error level)
- **Proposal:**
  - Drop the raw URL log; the redacted one already exists at `lib.rs:142`.
  - Truncate logged bodies to 2 KB and run them through a redactor that masks `sk-…`, `Bearer …`, `"api_key"`, `"x-api-key"`.
- **AC:**
  - A grep test over the log output in the deep-link and proxy-error integration tests finds no key material.

### FIX-01 · Legacy proxy-config migration falls back to port 5000 · P0 · S
- **Where:** `src-tauri/src/database/schema.rs:765`.
- **Problem:** On any query error in the old single-row → per-app migration, the fallback becomes `("127.0.0.1", 5000, …)`. The app default is **15721**, so the user's address and port are silently reset.
- **Proposal:**
  - Use the shared default constant from `proxy/types.rs`.
  - Propagate real errors instead of `unwrap_or_else` (only "no row" should fall back).
- **AC:** A migration test where the legacy table is missing a column keeps or uses 15721.

### FIX-02 · Non-atomic writes of user-owned files · P0 · M
- **Where:**
  - `settings.rs:678-697` (`settings.json`, holds the WebDAV password and S3 secret; truncate+write)
  - `claude_plugin.rs:83,117` (`~/.claude/config.json`)
  - `services/env_manager.rs:139,216,220` (shell rc files, rewritten in place; values unquoted)
  - `services/skill.rs:2447`
- **Proposal:**
  - Route all of these through `config::atomic_write` (after FIX-03).
  - In `env_manager`, single-quote values with escaping (`'…'"'"'…'`) and keep a `.cc-switch.bak` of the rc file.
- **AC:**
  - Killing the process mid-write (tested via a `test-hooks` fault-injection point) leaves the old file intact.
  - A value containing spaces or `$HOME` round-trips literally.

### FIX-03 · Harden `atomic_write` and unify the copies · P0 · S
- **Where:**
  - `src-tauri/src/config.rs:297-345`
  - duplicates in `proxy/providers/copilot_auth.rs:1270-1279`, `codex_oauth_auth.rs:811-817`
- **Problem:**
  - No `fsync` of the file or its parent directory.
  - On Windows it does remove-then-rename, leaving a window with no file.
  - New files inherit the umask, so a fresh `~/.codex/auth.json` is 0644.
- **Proposal:** a single `atomic_write(path, bytes, AtomicOpts { mode: Option<u32>, preserve_mode: bool })` that does:
  - create a temp file in the same dir,
  - write and `sync_all`,
  - rename (`MoveFileExW(MOVEFILE_REPLACE_EXISTING)` on Windows),
  - fsync the dir (Unix),
  - preserve an existing mode, or default to 0600 for secret-bearing files.
- **AC:**
  - Unit tests for mode preservation and the default.
  - The OAuth stores use the shared helper.

---

## 3. Milestone v3.18.0 — Stability, correctness & guardrails

### 3.1 Backend correctness and concurrency

#### FIX-04 · Database: WAL, busy_timeout, and getting SQLite off async workers · P1 · L
- **Where:**
  - `src-tauri/src/database/mod.rs:78` (single `std::sync::Mutex<Connection>`)
  - ~25 `async fn` DAOs that lock synchronously (e.g. `database/dao/proxy.rs:61`)
  - hot path `proxy/provider_router.rs:43,53,88,91,135` and `proxy/usage/logger.rs:52,207`
- **Problem:**
  - Every proxied request contends on one global lock with usage-stats queries, sync and backups, so tail latency spikes.
  - A blocking lock on a tokio worker can starve the runtime.
- **Proposal:**
  1. `PRAGMA journal_mode=WAL; synchronous=NORMAL; busy_timeout=5000`.
  2. Move to `r2d2_sqlite`: one writer plus N readers, or a dedicated DB actor thread with an mpsc channel.
  3. Wrap DAO calls from async contexts in `spawn_blocking`.
  4. Batch usage-log inserts through a bounded channel, flushing every 250 ms or 100 rows.
- **AC:**
  - Benchmark: 200 concurrent proxied requests while a 90-day usage query runs. Proxy-added p99 latency < 20 ms, versus the current baseline (record it).
  - No `Mutex<Connection>` lock taken on a tokio worker in the proxy path (enforced by a review checklist or a clippy `await_holding_lock` deny).

#### FIX-05 · Remove `block_on` from sync Tauri commands (main-thread freezes) · P1 · M
- **Where:**
  - `services/provider/mod.rs:2535-2580` (12 sites in the file)
  - `services/proxy.rs:505, 929-951`
  - `services/provider/live.rs:1243,1258`
  - `claude_desktop_config.rs:918`
  - reached from the sync command `commands/provider.rs:103`
- **Problem:**
  - Tauri runs sync commands on the main thread.
  - `futures::executor::block_on` waits on switch locks that `update_config` can hold for up to 5 s, so the UI freezes.
  - Any tokio-only primitive inside would panic, because the main thread has no runtime context.
- **Proposal:** convert the affected commands to `async` and `.await` directly. Add a clippy `disallowed-methods` rule for `futures::executor::block_on` outside tests.
- **AC:**
  - `rg "executor::block_on" src-tauri/src` returns test-only hits.
  - A switch during a proxy restart no longer freezes the window (manual QA script in the PR).

#### FIX-06 · Proxy start/takeover race · P1 · M
- **Where:** `services/proxy.rs:518-571` (`start`: check at ~541, store at ~568 after `.await`) and `:606` (`start_with_takeover` takes no per-app switch locks).
- **Problem:**
  - Concurrent starts from the UI, the tray, failover auto-enable or profile apply can build two servers.
  - Takeover rewrites every live config without holding the switch locks.
- **Proposal:**
  - A `tokio::sync::Mutex<()>` lifecycle lock held across the whole start, stop and restart.
  - An explicit state machine: `Stopped | Starting | Running | Stopping`.
  - Takeover acquires per-app switch locks in a fixed `AppType` order to avoid deadlock.
- **AC:** A test spawns 10 concurrent `start()` calls: exactly one server binds, and the others get `AlreadyRunning` or wait.

#### FIX-07 · Failover switch dedup key is per provider, not per app · P1 · S
- **Where:** `src-tauri/src/proxy/failover_switch.rs:29` (`"{app}:{provider}"`).
- **Problem:** Two concurrent failures that pick different targets for the same app both execute, and the final provider flaps.
- **Proposal:** key on `app`; coalesce to the latest decision; add a debounce of 2 s.
- **AC:** New tests (this file has none) cover concurrent failures → a single switch.

#### FIX-08 · Silent error swallowing in the skills service · P1 · M
- **Where:**
  - `services/skill.rs` has 29 `let _ =`. The worst: backup failure ignored before deleting files (1056), symlink resync ignored (1210), hash update ignored (957, 1128), rollback delete ignored (1331).
  - `temp_dir.keep()` leaks temp dirs (2203, 2691).
  - `commands/provider.rs:123-128` ignores config-snippet persistence errors.
- **Proposal:**
  - Make a backup failure abort the uninstall.
  - Collect the non-fatal errors into a `Vec<Warning>` returned to the UI as a toast.
  - Use `TempDir` guards.
- **AC:**
  - `rg "let _ = " services/skill.rs` count ≤ 5, each with a comment justifying it.
  - The uninstall test with a read-only backup dir fails safely.

#### FIX-09 · Panic in S3 signing on unusual credentials · P1 · S
- **Where:** `services/s3.rs:145-147, 226, 380` (`HeaderValue::parse().unwrap()`).
- **Proposal:** map to `AppError::InvalidInput("S3 access key contains invalid characters")`; validate on save in the UI.
- **AC:** A unit test with a non-ASCII key returns an error and does not panic.

#### FIX-10 · Migration safety: backup before any DDL; stop on backup failure · P1 · M
- **Where:** `database/mod.rs:120-131`, `database/schema.rs:327-403`.
- **Problem:**
  - `create_tables()` runs unversioned `ALTER TABLE` and `DROP TABLE failover_queue`, with errors ignored (`let _ =`), **before** the pre-migration backup.
  - A failed backup only logs a warning.
  - DDL is duplicated between `create_tables` and the migrations (`proxy_request_logs` at 197/676; `model_pricing` at 236/709/1254).
- **Proposal:**
  1. Take the backup first whenever `user_version < SCHEMA_VERSION`.
  2. Abort with the recovery dialog if the backup fails, unless the DB is fresh.
  3. Move the idempotent ALTERs into numbered migrations.
  4. `create_tables` creates only the v1 baseline, or the latest snapshot for new installs, with a test asserting `snapshot == baseline + all migrations`.
- **AC:**
  - A schema-equivalence test (sqlite_master diff) for a fresh install versus migrating from each of v1, v5, v10, v13, v14.
  - The backup-failure path is tested.

#### FIX-11 · Startup does heavy maintenance synchronously · P2 · S
- **Where:** `database/mod.rs:142-154` (`rollup_and_prune(30)` and `incremental_vacuum` inside `Database::init`).
- **Proposal:** defer to a background task 30 s after startup, and skip if one ran within 24 h.
- **AC:** Cold start on a 500 MB DB improves (measure before/after in the PR).

### 3.2 Frontend correctness

#### FIX-12 · Settings form reset by background sync events · P1 · S
- **Where:**
  - `src/hooks/useSettingsForm.ts:103-134` copies query data into local state on every `data` change.
  - `src/App.tsx:407, 423` invalidate `["settings"]` on every WebDAV/S3 sync-status event.
- **Problem:** An auto-sync while the user is editing wipes unsaved edits.
- **Proposal:**
  - Initialise once per dialog open.
  - On later `data` changes, merge only fields the user hasn't touched (`dirtyFields`), or show a "Settings changed elsewhere — reload?" banner.
- **AC:** A vitest test: edit a field → emit a sync-status event → the edit persists.

#### FIX-13 · Single-flag saves overwrite newer settings · P1 · S
- **Where:**
  - `UsageScriptModal.tsx:468`, `ProviderForm.tsx:282`, `FirstRunNoticeDialog.tsx:29` save the entire cached settings object.
  - They strip `webdavSync` but not `s3Sync`; compare `useSettings.ts:199-200`.
- **Proposal:** a backend `set_setting_flag(key, value)` (or a `patch_settings(partial)`) command plus a frontend `settingsApi.patch()`. Migrate all three call sites.
- **AC:**
  - No remaining frontend call to `saveSettings` outside the settings dialog.
  - A test covers a concurrent patch.

#### FIX-14 · Hermes provider-key rename silently dropped on edit · P1 · S
- **Where:** `EditProviderDialog.tsx:192-196` only honours `providerKey` for opencode/openclaw. `ProviderForm.tsx:1115-1138` validates it as editable for Hermes too.
- **Proposal:** include `hermes`. Better still, make the set derive from an app capability table (see REF-12).
- **AC:** An edit-dialog test renames a Hermes provider key and the backend receives it.

#### FIX-15 · Unhandled promise rejections & missing error toasts · P1 · M
- **Where:**
  - `App.tsx:663` (`removeFromLiveConfig`, no try/catch)
  - `useProviderActions.ts:140, 323` (re-throw into callers that don't catch)
  - `AboutSection.tsx:870`, `WorkspaceFilesPanel.tsx:89`, `DailyMemoryPanel.tsx:357`, `UsageScriptModal.tsx:1309, 1399`
  - `useTauriEvent.ts:22` (voids the async handler)
- **Proposal:**
  - Add catches with localized toasts.
  - `useTauriEvent` wraps the handler in `.catch(reportError)`.
  - A global `unhandledrejection` listener that logs to the backend log.
- **AC:** With `@typescript-eslint/no-floating-promises` enabled (QA-01), no errors in `src/`.

#### FIX-16 · S3 preset dropdown always resets to "AWS S3" · P2 · S
- **Where:** `WebdavSyncSection.tsx:276`.
- **Proposal:** a `detectS3Preset(endpoint)` mirroring the WebDAV `detectPreset` (`:307, :372`).
- **AC:** Save an R2 endpoint, reload, and R2 is selected.

#### FIX-17 · Fragile dialog detection for Escape · P2 · S
- **Where:** `App.tsx:610` checks `document.body.style.overflow === "hidden"`.
- **Proposal:** track open dialogs via a context counter, or check `document.querySelector('[role="dialog"][data-state="open"]')`.

#### FIX-18 · Hard-coded copy suffix & strings · P2 · S
- **Where:** `App.tsx:718` (`" copy"`), `AgentsPanel.tsx:14-18`, `UniversalProviderFormModal.tsx:601`.
- **Proposal:** move to i18n keys (`provider.duplicateSuffix`, etc.).

### 3.3 i18n

#### I18N-01 · Add missing locale keys · P1 · S
- **zh-TW is missing 30 `settings.tool*` keys** (`toolActionDone`, `toolConflictHint`, `toolUpgradeConfirmTitle`, `updateAllTools`, …), so the About → tool manager shows English.
- **10 keys used in code exist in no locale**, so every language shows the Chinese `defaultValue`:
  - `provider.duplicateLiveIdsLoadFailed` (`App.tsx:757`)
  - `providerForm.providerKeyStatusLoading` (`ProviderForm.tsx:1071`)
  - `providerForm.requiredFields` (`GrokBuildProviderForm.tsx:304`)
  - `proxy.server.stopped` and `proxy.server.stopFailed` (`useProxyStatus.ts:72`)
  - `notifications.proxyReasonClaudeDesktop` (`useProviderActions.ts:218`)
  - `failover.tooltip.takeoverRequired` (`FailoverToggle.tsx:46`)
  - `claudeDesktop.route.stopBlockedByTakeover` (`ClaudeDesktopRouteToggle.tsx:45`)
  - `codexConfig.noCommonConfigToApply` (`useCodexCommonConfig.ts:324`)
  - `usage.unpriced` (`RequestLogTable.tsx:280`)
- **Orphans to delete** (zh-TW only): `providerForm.partnerPromotion.aicoding`, `settings.oneClickInstall`.
- **AC:** QA-02 passes.

#### I18N-02 · Retire inline Chinese `defaultValue`s · P2 · M
- About 697 inline defaults act as a second source of truth. Top files:
  - `SessionManagerPage` (43)
  - `CodexFormFields` (37)
  - `RequestDetailPanel` (36)
  - `ProxyPanel` (33)
  - `AutoFailoverConfigPanel` (26)
  - `CircuitBreakerConfigPanel` (25)
- **Proposal:** codemod them out once QA-02 guarantees every key exists in `en`.
- **AC:** `rg "defaultValue:" src | wc -l` returns 0, or only dynamic keys with a justification.

#### I18N-03 · Backend localized errors audit · P3 · M
- Many `AppError` strings are Chinese-only (e.g. `backup.rs:122`, `handlers.rs:263`).
- **Proposal:** route user-facing errors through `AppError::localized(key, zh, en)` (already exists in `usage_script.rs:33`), or return error codes that the frontend translates.

### 3.4 Guardrails (QA / CI)

#### QA-01 · Introduce ESLint (react-hooks + TS rules) · P1 · M
- **Problem:** No ESLint config exists. CI runs only typecheck, prettier and vitest (`.github/workflows/ci.yml:48-54`), so stale closures and missing deps go undetected. The one `exhaustive-deps` disable (`AboutSection.tsx:424`) suppresses a rule that never runs.
- **Proposal:**
  - Use ESLint 9 flat config with `typescript-eslint` (type-aware), `eslint-plugin-react-hooks` (`rules-of-hooks: error`, `exhaustive-deps: warn`→`error`), `no-floating-promises`, `no-explicit-any: warn`, `jsx-a11y` (recommended).
  - Land it with a baseline: errors are fixed, warnings get a ratchet count stored in CI.
- **AC:**
  - `pnpm lint` exists and runs in CI.
  - The warning count can only go down (a script compares against `.eslint-baseline.json`).

#### QA-02 · Locale key-parity test · P1 · S
- **Proposal:** a vitest test that:
  - loads all `src/i18n/locales/*.json` and asserts identical key sets;
  - statically scans `src/**/*.{ts,tsx}` for `t("…")` literal keys and asserts each exists in `en`.
- **AC:** It fails on today's tree and passes after I18N-01.

#### QA-03 · Rust lint ratchet · P1 · S
- **Proposal:** in `clippy.toml` / `lib.rs`:
  - `#![deny(clippy::await_holding_lock)]`
  - `disallowed-methods` for `futures::executor::block_on` and `std::fs::write` (non-test; use `atomic_write`)
  - `#![warn(clippy::unwrap_used)]` with a per-module allowlist
- Track the counts: ~1244 `.unwrap()` and ~1551 `expect(` today, most of them in tests.

#### QA-04 · Concurrency & lifecycle tests for the proxy · P1 · M
- **Missing coverage:** `proxy/server.rs`, `proxy/failover_switch.rs`, `commands/proxy.rs` and `commands/global_proxy.rs` have no tests.
- **Proposal:**
  - An integration harness that starts the proxy on port 0 against a mock upstream (an axum test server).
  - Cover start/stop/restart, takeover + switch interleaving, failover under concurrent errors, and the SEC-03 Host/Origin checks.
- **AC:** Runs in CI on all 3 OSes in under 60 s.

#### QA-05 · Migration matrix tests · P1 · M
- **Proposal:**
  - Check in golden DB fixtures for v1, v5, v10, v12, v13, v14 (generated by older builds), plus sync SQL dumps from v3.15, v3.16 and v3.17.
  - Assert they migrate to the current schema, with schema equivalence and data preserved.
- **Depends on:** FIX-10.

#### QA-06 · Coverage for untested backend modules · P2 · L
- No tests:
  - `services/mcp.rs` (546 lines), `mcp/codex.rs` (678)
  - `services/balance.rs`
  - `database/migration.rs` (JSON→SQLite)
  - `dao/settings.rs`, `dao/skills.rs`
  - `services/prompt.rs`, `services/config.rs`
  - `opencode_config.rs`, `claude_plugin.rs`, `gemini_mcp.rs`, `codex_chat_common.rs`
- Thin tests:
  - `services/skill.rs` (3150 lines, 5 tests)
  - `services/subscription.rs` (1372 lines, 1 test)
  - `env_manager.rs` (1 test)
  - `webdav_sync.rs` (2 tests)
- **AC:** Each of these modules has ≥1 happy-path and ≥1 failure-path test. Coverage is measured with `cargo llvm-cov` (report only, no gate).

#### QA-07 · Frontend coverage for untested surfaces · P2 · L
- Untested:
  - `CodexFormFields`, `HermesFormFields`, `OpenClawFormFields`, `OmoFormFields`
  - `ProxyPanel` failover/circuit-breaker panels, `FailoverQueueManager`
  - `UnifiedMcpPanel`, `PromptPanel`
  - the Universal provider modal
  - `DeepLinkImportDialog`, `EndpointSpeedTest`, `theme-provider`, `lib/updater`
  - `setApiKeyInConfig`
  - Hermes, Gemini and ClaudeDesktop presets
- **Proposal:** add `@vitest/coverage-v8`, report in CI, and require ≥1 test per listed module.

### 3.5 Accessibility

#### A11Y-01 · Label icon-only buttons · P2 · M
- About 52 of 135 icon buttons have no `aria-label` or `title`. Confirmed examples:
  - `FullScreenPanel.tsx:128` (Back, on every full-screen panel)
  - `EnvWarningBanner.tsx:150`
  - `ModelInputWithFetch.tsx:60,101`
  - `BackupListSection.tsx:328,337`
  - `OpenCodeFormFields.tsx:780/893/1030/1115`
  - `OpenClawFormFields.tsx:370/431/448`
  - `ClaudeDesktopProviderForm.tsx:726/895/1126`
  - `AboutSection.tsx:958/974/988/1189`
  - `UsageDateRangePicker.tsx:409/437`
  - `SessionToc.tsx:85`
- **Proposal:** an `<IconButton label=…>` wrapper that requires a label at the type level; migrate. `SessionManagerPage` is the reference implementation.

#### A11Y-02 · Clickable divs & dialog descriptions · P2 · S
- Clickable `div`s with no role or keyboard handler: `EndpointSpeedTest.tsx:569`, `ProviderAdvancedConfig.tsx:59`, `UsageDateRangePicker.tsx:259`, `DailyMemoryPanel.tsx:474,523`.
- Dialogs missing `DialogDescription` (Radix warns): `BasicFormFields`, `RequestDetailPanel`, `SettingsPage`, `SessionToc`, `PromptFormModal`, `McpWizardModal`.

---

## 4. Milestone v3.19.0 — Structural refactor (behaviour-preserving)

> Rule for this milestone: **no user-visible behaviour change per PR**. Each ticket lands as a series of mechanical PRs (move first, then rewrite), each green on the v3.18 guardrails.

### 4.1 Backend

#### REF-01 · `AppLiveConfig` trait + registry for per-app live configs · P1 · XL (split)
- **Problem:**
  - 7 modules (`codex_config.rs`, `gemini_config.rs`, `grok_config.rs`, `hermes_config.rs`, `openclaw_config.rs`, `opencode_config.rs`, `claude_desktop_config.rs`, plus Claude in `config.rs`) share no trait.
  - Dispatch is about 59 `match app_type` sites, with 91 `AppType::` references in `services/provider/live.rs` alone.
  - Duplicated `read_*_live`, `write_*_live`, `cleanup_*_takeover_placeholders` and `is_*_live_taken_over` in `services/proxy.rs:2035-2270, 2776-3010`.
- **Proposal:**
  ```rust
  trait AppLiveConfig: Send + Sync {
      fn app(&self) -> AppType;
      fn paths(&self) -> LivePaths;
      fn read_live(&self) -> Result<LiveSnapshot>;
      fn write_live(&self, p: &Provider, opts: WriteOpts) -> Result<()>;  // always atomic
      fn apply_takeover(&self, proxy: &ProxyEndpoint) -> Result<TakeoverBackup>;
      fn restore_takeover(&self, b: TakeoverBackup) -> Result<()>;
      fn strip_placeholders(&self) -> Result<bool>;
      fn is_taken_over(&self) -> Result<bool>;
      fn sync_mcp(&self, servers: &[McpServer]) -> Result<McpSyncReport>;
      fn capabilities(&self) -> AppCapabilities; // proxy? mcp? skills? prompts? provider_key editable?
  }
  ```
  - `AppRegistry::get(AppType) -> &dyn AppLiveConfig`.
  - Expose `capabilities()` to the frontend through a `get_app_capabilities` command (this feeds REF-12).
- **Plan:**
  1. Define the trait and implement it for Gemini, the smallest app, behind the existing functions.
  2. Migrate one app per PR.
  3. Delete the match arms.
- **AC:**
  - `match app_type` sites in `services/` ≤ 10.
  - Adding a new app requires one module plus a registry line (documented in `CONTRIBUTING.md`).

#### REF-02 · Split `services/proxy.rs` (3.2k code + 4k tests) · P1 · L
- **Proposed layout:**
  - `services/proxy/lifecycle.rs` (518-606, 1261-1370, 3012-3180)
  - `takeover.rs` (606-960, 1528-1712)
  - `backup.rs` (1372-1466, 1714-1850, 2284-2395)
  - `recovery.rs` (1857-2280)
  - `hot_switch.rs` (2395-2700)
  - the per-app field rewriting (82-410, 2694-3010) moves into the REF-01 implementations
  - tests move to `services/proxy/tests/*.rs`
- **Depends on:** REF-01 (partially), FIX-06.

#### REF-03 · Split `proxy/forwarder.rs` · P1 · L
- **Problem:** `forward_with_retry_inner` (386-1114, about 730 lines) and `forward` (1114-2234, about 1120 lines) do too much.
- **Proposed layout:**
  - `retry_loop.rs` (failover and circuit-breaker recording)
  - `rectifiers.rs` (media/budget/thinking retry policies behind a `Rectifier` trait: `fn applies(&err) -> bool; fn rewrite(&mut req)`)
  - `request_builder.rs` (URL/endpoint rewrites 2711-3082)
  - `auth_injection.rs` (Copilot, Codex OAuth, API key, header-case preservation)
  - `overrides.rs` (3210-3360)
  - `response_validation.rs` (2234-2400)
- **AC:** No function in `proxy/` is longer than 200 lines (checked with clippy `too_many_lines` set to 200).

#### REF-04 · Protocol-bridge intermediate representation · P1 · XL (split)
- **Problem:**
  - About 18k lines of point-to-point converters in `proxy/providers/transform*.rs` and `streaming*.rs`.
  - 6 usage mappers, 5 tool_choice mappers, 6 stop-reason mappers, 2 image converters, 2 schema cleaners (`transform.rs:494` vs `gemini_schema.rs`), and SSE parsing repeated in 3 files.
  - Each recent bridge fix (v3.17 "fail closed", "preserve reasoning", #5310, #5508, #4706) had to be applied per pair.
- **Proposal:**
  - Define `bridge::ir::{Request, Message, ContentBlock, Tool, ToolChoice, Usage, StopReason, StreamEvent}`.
  - Write one decoder and one encoder per protocol (Anthropic Messages, OpenAI Chat, OpenAI Responses, Gemini), plus a shared `sse::Codec`.
  - The pairwise transforms become `encode_B(decode_A(x))`.
- **Plan:**
  1. Extract the shared leaf mappers (usage, stop reason, tool_choice, image, schema clean) into `bridge/common.rs` with a golden-test table, keeping the existing transforms. This step alone removes most of the duplication.
  2. Introduce the IR for non-streaming Anthropic↔Chat.
  3. Port the others pair by pair behind a feature flag, with **differential tests**: old transform and new pipeline must produce identical JSON over a corpus of recorded requests and responses.
- **AC:**
  - Recorded-traffic corpus (≥200 cases, secrets stripped) in `src-tauri/tests/fixtures/bridge/`.
  - Zero diffs before each old transform is deleted.
- **Dead code to remove along the way:** `proxy/response_handler.rs` (unused, 232 lines), `adapter.rs::transform_response`, `proxy/error.rs::categorize_error`.

#### REF-05 · Split `commands/misc.rs` (5.4k) · P2 · M
- **Proposed layout:**
  - `commands/app_info.rs` (open URL, clipboard, update check, portable mode, init/migration results, theme)
  - `commands/tool_versions.rs`
  - `commands/tool_lifecycle.rs` (install/update, WSL)
  - `services/terminal/{macos,linux,windows}.rs`, merged with `session_manager/terminal/mod.rs` (the Warp URL logic is duplicated: `misc.rs:3076` vs `terminal/mod.rs:230`)
- Replace its 15 `#[allow(dead_code)]` with `#[cfg(target_os)]`.

#### REF-06 · Split `lib.rs::run()` (lines 227-1689) · P2 · M
- **Proposed layout:**
  - `bootstrap/{logging,db_init,tray,deeplink,background_tasks,proxy_restore}.rs`
  - per-domain `commands::<domain>::handlers()` macros, combined in `generate_handler!` (about 287 commands today)
- **AC:** `run()` is under 150 lines.

#### REF-07 · Split `services/usage_stats.rs` & `services/provider/mod.rs` · P2 · M
- `usage/{query_builder,reports,limits,backfill,pricing}.rs`. Pricing and model-ID normalization (1874-2270) become pure functions with table tests.
- `provider/{crud,switch,common_config,endpoints,universal}.rs`. Move the 1.8k lines of tests out of the top of `mod.rs` (lines 119-1957).
- Store cost as an integer of micro-USD instead of TEXT (a migration). Aggregates currently rely on implicit casts.

#### REF-08 · Split `codex_config.rs` (1.9k code) · P2 · M
- `codex/{paths,live_write,catalog,cli_discovery,toml_edit,proxy_route}.rs`. Folds into the REF-01 Codex implementation.

#### REF-09 · Dead-code sweep · P3 · S
- There are 118 `#[allow(dead_code|unused)]`. For each: delete it, `cfg`-gate it, or document it.
- Targets: `proxy/handler_config.rs:181`, `gemini_shadow.rs` (7 allows), `proxy/error.rs:38-76,184-190`.

### 4.2 Frontend

#### REF-10 · ProviderForm → per-app adapters · P1 · XL (split)
- **Problem:**
  - `ProviderForm.tsx` is 2578 lines. It runs every app's state hooks on every render (Codex `:574/:747`, Gemini `:772/:831`, OpenCode `:854`, OMO `:874`, OpenClaw `:881`, Hermes `:893`).
  - It has 95 `appId === "…"` checks, about 560 lines of inline submit/payload building (`:1000-1560`), and 6 parallel `useApiKeyLink`s.
- **Proposal:**
  ```ts
  interface ProviderFormAdapter<TState> {
    appId: AppId;
    defaults(initial?: Provider): TState;
    useAppState(form: UseFormReturn<ProviderFormValues>): TState;
    validate(values, state): FieldErrors;
    buildPayload(values, state): ProviderPayload;
    Fields: React.FC<{ state: TState }>;
    Editor?: React.FC<{ state: TState }>;
  }
  ```
  - `ProviderForm` keeps only the shell: name, icon, notes, preset selector, advanced/pricing.
  - Only the active adapter's hooks mount.
- **Plan:** 1 PR per app, starting with Gemini, the smallest. Existing tests must pass unchanged.
- **AC:**
  - `ProviderForm.tsx` is under 500 lines.
  - No `appId ===` branching outside the adapter registry.

#### REF-11 · Single form-state source of truth · P1 · M
- **Problem:**
  - react-hook-form holds only 6 fields (`ProviderForm.tsx:379-407`), while about 28 `useState`s mirror `initialData.meta` (`:291-611`).
  - The reset effect (`:344-377`) resets only some of them: fast mode, impersonate, API format and account IDs are never reset.
- **Proposal:**
  - Move `meta` into the RHF + zod schema.
  - Replace prop drilling with `useFormContext()`. `ClaudeFormFields` takes about 137 props and the call site passes about 75 (`:2089`).
- **Depends on:** REF-10.
- **AC:**
  - Opening provider A's edit dialog, then provider B's, shows only B's values. Add a regression test for each previously-unreset field.

#### REF-12 · App capability table on the frontend · P2 · S
- Replace scattered app checks (e.g. `EditProviderDialog.tsx:192`) with `capabilities[appId].providerKeyEditable`, fed by REF-01's `get_app_capabilities`, or a static TS table until then.

#### REF-13 · Data-driven vendor registry for presets · P1 · L
- **Problem:**
  - 8 preset files (about 12.8k lines) and 7 near-identical preset interfaces.
  - 57 of 122 vendors appear in 5 or more apps, and 62 of 78 website URLs repeat in 3 or more apps.
  - Every sponsor or URL change (e.g. the v3.17 Code0 link across 7 apps, the SudoCode swap across 6) means editing N files.
- **Proposal:**
  - `src/config/vendors/registry.ts`: one entry per vendor holding `{ id, name, websiteUrl, apiKeyUrl, isPartner, partnerPromotionKey, icon, iconColor, category, endpoints: { claude?: {...}, codex?: {...}, gemini?: {...}, … }, models }`.
  - Per-app preset files become generators (`toClaudePreset(vendor)`).
  - Keep non-vendor or app-specific presets as explicit overrides.
- **AC:**
  - Generated preset arrays are deep-equal to today's arrays: a snapshot test written **before** the migration.
  - Total preset source is ≤ 50 % of today's.
  - A sponsor change touches one file.

#### REF-14 · Decompose `App.tsx` · P2 · M
- Extract:
  - `useStartupChecks` (`:493-592`)
  - `useAppEventBridge` (`:351-446`, reusing `useTauriEvent`)
  - `useWindowControls` (`:448-491, :860-887`)
  - provider page actions into `useProviderActions` (`:656-802`)
  - a view registry map in place of the `renderContent` switch (`:894-970`)
- **AC:** `App.tsx` is under 400 lines.

#### REF-15 · Generic sync-backend hook (WebDAV/S3) · P2 · M
- **Problem:** `WebdavSyncSection.tsx` (1867 lines) holds two copied state machines: 28 `useState`, 26 `useCallback`.
- **Proposal:** a `useSyncBackend(kind)` hook, plus `<WebdavForm>`, `<S3Form>` and shared `<SyncActions>`/confirm dialogs. Fixes FIX-16 for free.

#### REF-16 · Decompose SessionManagerPage, UsageScriptModal, AboutSection · P2 · M
- **SessionManagerPage:** `useSessionListState`, `useSessionSelection`, `<SessionList>`, `<SessionDetail>`.
- **UsageScriptModal:**
  - `usageTemplates.ts`;
  - a typed `extractProviderCredentials(appId, config)` that removes 13 `any`s;
  - a strategy map instead of 5 copied test branches (`:511-646`).
- **AboutSection:** `<ToolManager>` + `useToolLifecycle`; move the install scripts (`:109-160`) to the backend.

#### REF-17 · Split `providerConfigUtils.ts` & a format-preserving TOML editor · P2 · M
- Split into `jsonCommonConfig.ts`, `apiKey.ts` and `codexTomlEdit.ts`.
- Replace about 25 regex line-editors (`:526-1534`) with calls to the backend `toml_edit`, which v3.17 already uses for the common-config merge. This gives one TOML implementation with comment preservation.
- Remove the stale `@iarna/toml` comment (`tomlUtils.ts:27`).

#### REF-18 · API layer & query-key factory · P2 · M
- **Problem:**
  - Raw `invoke` bypasses `src/lib/api`: `App.tsx:520,538`, `useProxyStatus.ts:69/94/126/176`, `useProxyConfig.ts:27`, `DatabaseUpgrade.tsx:271/282`, `theme-provider.tsx:109`.
  - There are 166 literal query keys (`providers` ×23, `skills` ×21, `proxyStatus` ×18).
- **Proposal:**
  - `src/lib/query/keys.ts` (a TkDodo-style factory).
  - ESLint `no-restricted-imports` on `@tauri-apps/api/core` outside `src/lib/api`.

#### REF-19 · Type-safety pass · P3 · M
- Remove about 79 `any`s. Hotspots:
  - `UsageScriptModal` 13
  - `App.tsx` 12
  - `tomlUtils` 7
  - `providerConfigUtils` 6
  - `useTemplateValues` 6
  - `useCodexConfigState` 5
  - `McpFormModal` 5
- Replace about 153 `console.*` calls with a `logger` that forwards to the backend log.
- **Optional:** generate TS types from Rust with `specta`/`tauri-specta` so command signatures cannot drift.

---

## 5. Milestone v3.20.0 — Features

### FEAT-01 · OS keychain for secrets · P1 · L
- **Problem:**
  - Provider API keys sit in plaintext SQLite (`providers.settings_config`).
  - The WebDAV password and S3 secret sit in `settings.json`.
  - DB backups (`~/.cc-switch/backups/*.db`) copy all of it with default permissions.
- **Proposal:**
  - Use the `keyring` crate (macOS Keychain, Windows Credential Manager, Secret Service on Linux, with a fallback to an AES-GCM-encrypted file keyed by a keychain-stored master key).
  - The DB stores a `secret_ref`. Secrets are resolved only when writing live configs or forwarding.
  - Migrate existing secrets on upgrade, opt-in at first and then the default.
  - Export/sync carries secrets only in encrypted form (FEAT-02).
  - Set backups to 0600.
- **AC:**
  - After migration, `sqlite3 cc-switch.db .dump | grep -c sk-` returns 0.
  - Switching, proxying and sync still work.
  - Headless Linux without Secret Service falls back gracefully with a warning.
- **Risk:** live config files (`~/.claude/settings.json`, `~/.codex/auth.json`) still hold keys by design. Document this.

### FEAT-02 · End-to-end encrypted sync payloads · P1 · M
- **Problem:** WebDAV/S3 uploads are a full plaintext dump including API keys (`sync_protocol.rs:105-110`), and WebDAV over plain `http` is allowed (`services/webdav.rs:49`).
- **Proposal:**
  - Use a user-set sync passphrase → Argon2id → XChaCha20-Poly1305 to encrypt the archive.
  - Bump the format with a version header and keep reading old unencrypted payloads with a warning.
  - Default to HTTPS-only, allowing `http` only for private and loopback hosts behind an explicit toggle.
- **Depends on:** SEC-02.
- **AC:**
  - Round-trip test.
  - A wrong passphrase gives a clear error.
  - Old v3.17 payloads import.

### FEAT-03 · Proxy access tokens & client allowlist · P1 · M
- Builds on SEC-03.
- **Proposal:**
  - Generate a per-install proxy token.
  - Takeover writes it as the client's auth value instead of the `PROXY_MANAGED` placeholder, so every route requires `Authorization: Bearer <token>` or `x-api-key: <token>`.
  - Settings UI shows the token, regenerate, and an optional "allow LAN clients" toggle with a per-client token list.
- **AC:**
  - Requests without the token get 401.
  - All takeover flows (Claude, Codex incl. official OAuth, Gemini, Grok, Claude Desktop) still work end-to-end.

### FEAT-04 · Remote `config_url` in deep links · P2 · M
- **Where:** `src-tauri/src/deeplink/provider.rs:595` (the only TODO in the tree).
- **Proposal:**
  - HTTPS only, with no redirects to non-HTTPS.
  - Block private, loopback and link-local IPs after DNS resolution (SSRF).
  - 256 KB size cap and a 10 s timeout.
  - Content-type check for JSON/TOML.
  - Show the fetched content and the source host in the existing confirmation dialog before import.
- **AC:** Tests for a private-IP block, an oversize file, a redirect to http, and the happy path.

### FEAT-05 · Deep-link MCP import hardening & preview · P2 · S
- **Problem:** `deeplink/mcp.rs:90-120` stores arbitrary stdio `command` specs and can enable existing servers for more apps without showing it.
- **Proposal:**
  - The import dialog shows the exact command, args and env, plus which apps will be enabled.
  - Highlight shell interpreters (`sh -c`, `bash`, `powershell`, `curl | sh`).
  - Never re-enable existing servers without an explicit checkbox.

### FEAT-06 · Surface backend-only features in the UI · P2 · M
- These commands are registered (`lib.rs:1201+`) but unused by the frontend:
  - `get/set_copilot_optimizer_config`: add a Copilot optimizer section under Proxy settings.
  - `enter/exit/is_lightweight_mode` (tray only today): add a Settings toggle and a keyboard shortcut.
  - `get_hermes_live_provider`: show live-vs-DB drift in the Hermes edit dialog, as OpenClaw does.
  - `get_claude_plugin_status`, `is_claude_plugin_applied`, `read_claude_plugin_config`, `get_claude_config_status`, `get_config_status`: add a "Config health" panel (see FEAT-08). Delete any that remain unused.
  - `import_from_deeplink` (non-unified): delete it.

### FEAT-07 · Decide the "Agents" view · P3 · S
- `App.tsx:106,152,944` is a "Coming Soon" placeholder that only a stale localStorage value can reach.
- **Decision needed:** ship the scope (e.g. manage Claude Code sub-agents in `~/.claude/agents/*.md`, reusing the Prompts/Skills editors) or delete it.
- Either way, clear the stale `view=agents` value on startup.

### FEAT-08 · Config health / doctor panel · P2 · M
- **Proposal:** one screen that runs non-destructive checks:
  - live config parseable per app;
  - takeover placeholders without a running proxy (the logic exists in `services/proxy.rs` recovery);
  - env-var conflicts (the `EnvWarningBanner` logic exists);
  - file permissions (0600 on secret files);
  - DB integrity (`PRAGMA integrity_check`);
  - proxy reachable and port free;
  - CLI tool versions.
- Offer a one-click fix where one exists, and "Copy diagnostic report" (redacted) for bug reports.
- **AC:** Each check has a unit test, and the report contains no secrets (redactor test).

### FEAT-09 · Usage-script hardening UX · P3 · S
- After SEC-05:
  - show script runtime and errors in the modal;
  - mark deep-link-imported scripts as "untrusted" until the user opens and saves them once;
  - enforce a minimum auto-query interval (e.g. 60 s).

### FEAT-10 · Profile auto-activation by working directory (proposal) · P3 · L
- Project Profiles shipped in v3.17, but the user must switch manually.
- **Proposal:**
  - Optional rules (`path glob → profile`).
  - The session-launch/terminal integration and the tray apply the matching profile before launch.
  - A `cc-switch profile apply <name>` CLI entry (Tauri CLI plugin) so shell hooks (`direnv`, `chpwd`) can call it.
- **Needs product validation** before committing.

---

## 6. Performance

### PERF-01 · Code-split heavy views · P2 · M
- **Problem:** no `React.lazy` or `manualChunks` (`vite.config.ts`). All of these load up front:
  - Recharts
  - CodeMirror (json/js/markdown)
  - flexsearch
  - framer-motion (11 files)
  - all presets
  - 4 locales (about 660 KB JSON)
- **Proposal:**
  - Lazy-load the Usage, Sessions, UsageScriptModal and editor views.
  - Lazy-load non-active locales with `i18next-resources-to-backend`.
  - Add `rollup-plugin-visualizer` output to CI artifacts.
- **AC:** Initial JS bundle −40 % (record the baseline).

### PERF-02 · Remove runtime Prettier from the bundle · P2 · S
- **Problem:** `UsageScriptModal.tsx:19-21` imports `prettier/standalone` + babel + estree at runtime (over 1 MB). `prettier` is only a devDependency, and the imports mix v2 and v3 paths.
- **Proposal:** lazy `import()` on "Format" click, with `prettier` moved to dependencies, or drop formatting in favour of CodeMirror's built-in indentation.

### PERF-03 · Batch usage-log writes · P2 · S
- Covered by FIX-04 step 4; listed separately for tracking.

---

## 7. Dependency hygiene

### QA-08 · Remove unused deps, upgrade majors · P2 · M
- **Remove (no imports in `src`):**
  - `@lobehub/icons-static-svg` (icons are already extracted into `src/icons/extracted`)
  - `jsonc-parser`
  - `@radix-ui/react-visually-hidden`
  - `@tauri-apps/plugin-store`, and check whether the Rust `tauri-plugin-store` registration is still needed
- **Upgrades, each its own PR:**
  1. Vitest 2 → 3 and jsdom 25 → 26 (low risk)
  2. `@types/node` 20 → 22, and bump Node 20 → 22 in CI
  3. React 18 → 19 (after QA-01, so hook-rule fallout is visible)
  4. Tailwind 3 → 4 (L; do it last, possibly in v3.21)
- **Rust:** add `cargo deny` (licenses, advisories, duplicate versions) to CI.

---

## 8. Docs

### DOC-01 · Architecture overview for contributors · P2 · S
- Write `docs/architecture.md`, covering:
  - the app/provider model, live config vs DB ownership (the v3.17 MCP "projection" rule);
  - the proxy pipeline (router → forwarder → bridge → usage);
  - takeover/backup/recovery;
  - sync format;
  - how to add a new app (after REF-01) or a new vendor (after REF-13).

### DOC-02 · Security model doc · P2 · S
- Write `SECURITY.md` additions describing:
  - the local proxy trust boundary (SEC-03/FEAT-03);
  - where secrets live (FEAT-01);
  - sync encryption (FEAT-02);
  - the usage-script sandbox limits (SEC-05).

---

## 9. Dependency graph (critical path)

```
SEC-01..06, FIX-01..03  ──►  v3.17.1
FIX-03 ──► FIX-02
FIX-10 ──► QA-05
SEC-02 ──► FEAT-02
SEC-03 ──► FEAT-03
SEC-05 ──► FEAT-09
QA-01, QA-02, QA-03, QA-04 ──► (all v3.19 REF-*)
FIX-06 ──► REF-02
REF-01 ──► REF-02, REF-08, REF-12, FEAT-08
REF-10 ──► REF-11
REF-13 needs only its snapshot test first
FIX-04 ──► PERF-03
FEAT-01 ──► FEAT-02 (secrets travel only encrypted)
```

## 10. Ticket index

| ID | Title | Type | Prio | Size | Milestone |
|---|---|---|---|---|---|
| SEC-01 | Zip-slip in skill archive download | sec | P0 | S | v3.17.1 |
| SEC-02 | Sync import executes arbitrary SQL | sec | P0 | M | v3.17.1 |
| SEC-03 | Proxy Host/Origin/content-type guards | sec | P0 | M | v3.17.1 |
| SEC-04 | API keys in world-readable temp files | sec | P0 | S | v3.17.1 |
| SEC-05 | Usage-script sandbox limits | sec | P0 | M | v3.17.1 |
| SEC-06 | Secrets in logs | sec | P0 | S | v3.17.1 |
| FIX-01 | Port-5000 fallback in legacy migration | fix | P0 | S | v3.17.1 |
| FIX-02 | Non-atomic user-file writes | fix | P0 | M | v3.17.1 |
| FIX-03 | Harden & unify `atomic_write` | fix | P0 | S | v3.17.1 |
| FIX-04 | DB WAL + pool + off async workers | fix/perf | P1 | L | v3.18 |
| FIX-05 | Remove main-thread `block_on` | fix | P1 | M | v3.18 |
| FIX-06 | Proxy start/takeover race | fix | P1 | M | v3.18 |
| FIX-07 | Failover dedup per app | fix | P1 | S | v3.18 |
| FIX-08 | Skills error swallowing | fix | P1 | M | v3.18 |
| FIX-09 | S3 signing panic | fix | P1 | S | v3.18 |
| FIX-10 | Migration backup ordering & DDL dedup | fix | P1 | M | v3.18 |
| FIX-11 | Defer startup maintenance | perf | P2 | S | v3.18 |
| FIX-12 | Settings form reset by sync events | fix | P1 | S | v3.18 |
| FIX-13 | Single-flag settings saves | fix | P1 | S | v3.18 |
| FIX-14 | Hermes provider-key rename dropped | fix | P1 | S | v3.18 |
| FIX-15 | Unhandled rejections / missing toasts | fix | P1 | M | v3.18 |
| FIX-16 | S3 preset detection | fix | P2 | S | v3.18 |
| FIX-17 | Fragile dialog detection | fix | P2 | S | v3.18 |
| FIX-18 | Hard-coded strings | fix | P2 | S | v3.18 |
| I18N-01 | Missing locale keys | i18n | P1 | S | v3.18 |
| I18N-02 | Retire inline defaultValues | i18n | P2 | M | v3.18 |
| I18N-03 | Localize backend errors | i18n | P3 | M | v3.19 |
| QA-01 | ESLint | qa | P1 | M | v3.18 |
| QA-02 | Locale parity test | qa | P1 | S | v3.18 |
| QA-03 | Clippy ratchet | qa | P1 | S | v3.18 |
| QA-04 | Proxy concurrency tests | qa | P1 | M | v3.18 |
| QA-05 | Migration matrix tests | qa | P1 | M | v3.18 |
| QA-06 | Backend coverage gaps | qa | P2 | L | v3.18–19 |
| QA-07 | Frontend coverage gaps | qa | P2 | L | v3.18–19 |
| QA-08 | Dep cleanup & upgrades | qa | P2 | M | v3.19–20 |
| A11Y-01 | Label icon buttons | a11y | P2 | M | v3.18 |
| A11Y-02 | Clickable divs & dialog descriptions | a11y | P2 | S | v3.18 |
| REF-01 | `AppLiveConfig` trait + registry | ref | P1 | XL | v3.19 |
| REF-02 | Split services/proxy.rs | ref | P1 | L | v3.19 |
| REF-03 | Split forwarder.rs | ref | P1 | L | v3.19 |
| REF-04 | Bridge IR + shared mappers | ref | P1 | XL | v3.19 |
| REF-05 | Split commands/misc.rs | ref | P2 | M | v3.19 |
| REF-06 | Split lib.rs run() | ref | P2 | M | v3.19 |
| REF-07 | Split usage_stats & provider/mod | ref | P2 | M | v3.19 |
| REF-08 | Split codex_config.rs | ref | P2 | M | v3.19 |
| REF-09 | Dead-code sweep | ref | P3 | S | v3.19 |
| REF-10 | ProviderForm adapters | ref | P1 | XL | v3.19 |
| REF-11 | Single form-state source | ref | P1 | M | v3.19 |
| REF-12 | Frontend capability table | ref | P2 | S | v3.19 |
| REF-13 | Vendor preset registry | ref | P1 | L | v3.19 |
| REF-14 | Decompose App.tsx | ref | P2 | M | v3.19 |
| REF-15 | Generic sync-backend hook | ref | P2 | M | v3.19 |
| REF-16 | Decompose Sessions/UsageScript/About | ref | P2 | M | v3.19 |
| REF-17 | Split providerConfigUtils, single TOML editor | ref | P2 | M | v3.19 |
| REF-18 | API layer & query-key factory | ref | P2 | M | v3.19 |
| REF-19 | Type-safety pass | ref | P3 | M | v3.19 |
| FEAT-01 | OS keychain for secrets | feat | P1 | L | v3.20 |
| FEAT-02 | Encrypted sync payloads | feat | P1 | M | v3.20 |
| FEAT-03 | Proxy access tokens | feat | P1 | M | v3.20 |
| FEAT-04 | Remote deep-link config_url | feat | P2 | M | v3.20 |
| FEAT-05 | Deep-link MCP import preview | feat | P2 | S | v3.20 |
| FEAT-06 | UI for backend-only features | feat | P2 | M | v3.20 |
| FEAT-07 | Decide Agents view | feat | P3 | S | v3.20 |
| FEAT-08 | Config health / doctor panel | feat | P2 | M | v3.20 |
| FEAT-09 | Usage-script UX hardening | feat | P3 | S | v3.20 |
| FEAT-10 | Profile auto-activation by cwd | feat | P3 | L | v3.20+ |
| PERF-01 | Code-split heavy views | perf | P2 | M | v3.19 |
| PERF-02 | Remove runtime Prettier | perf | P2 | S | v3.18 |
| PERF-03 | Batch usage-log writes | perf | P2 | S | v3.18 |
| DOC-01 | Architecture overview | doc | P2 | S | v3.19 |
| DOC-02 | Security model doc | doc | P2 | S | v3.20 |

**Totals:** 71 tickets: 6 SEC, 18 FIX, 19 REF, 10 FEAT, 8 QA, 3 I18N, 2 A11Y, 3 PERF, 2 DOC. 9 of them are P0 for the hotfix.

---

## 11. Implementation status (branch `claude/brave-heisenberg-x4ruww`)

Legend: ✅ done · 🟡 partly done (what remains is listed) · ⏸ deferred (with reason)

Status as of the final merge (CI green on ubuntu/macOS/windows; independent per-ticket audits plus a walkthrough of the built app): 70 ✅, 1 🟡 (REF-04 recorded-traffic count). Items that still need a person or another OS: the tray / restart-race steps of `docs/qa/fix-05-async-switch.md` on a desktop, Codex/Gemini/Grok/Claude Desktop clients through the token-guarded proxy, and recording real bridge traffic for REF-04.

| ID | Status | Notes |
|---|---|---|
| SEC-01 | ✅ | One `services/safe_zip.rs::safe_extract_zip` for skill downloads (streamed to a temp file), local ZIP imports and WebDAV/S3 restore: names, declared sizes, inflated bytes and entry count capped; escaping symlinks are errors. 13 `safe_zip` tests (traversal, absolute path, symlink escape, three zip-bomb shapes) + `archive::restore_extraction_rejects_traversal_and_bombs`. |
| SEC-02 | ✅ | SQLite authorizer on SQL import (`rejects_attach_database`, `rejects_trigger_and_view`); endpoint-host changes need review before a sync swap. `exports_from_earlier_releases_still_import` covers real 3.13.0 / 3.15.0 / 3.16.5 / 3.17.0 exports on both import paths. |
| SEC-03 | ✅ | `request_guard` (Host / Origin / Sec-Fetch-Site / simple content types), constant-time compare; `proxy_guard_rejects_browser_style_requests_over_http` (403/403/415) while CLI-style requests pass. |
| SEC-04 | ✅ | Launch files under `$XDG_RUNTIME_DIR/cc-switch` (0700, owner-checked) with temp-dir fallback; `O_EXCL`, 0600 data / 0700 scripts, 24 h sweep. Tests: `launch_files_are_owner_only`, `exclusive_create_refuses_symlink`, `uses_private_dir_under_xdg_runtime_dir`. macOS/Windows paths verified by CI only. |
| SEC-05 | ✅ | Usage scripts evaluated once; template values reach the script through a frozen `vars` global; 2 s interrupt, 32 MB heap, 1 MB stack. `huge_allocation_hits_memory_limit` asserts `usage_script.memory_limit`; `script_is_evaluated_only_once`, `template_values_are_not_spliced_into_source`. |
| SEC-06 | ✅ | Captured-log tests `deeplink_import_logs_no_raw_url_or_key` and `proxy_upstream_errors_log_only_redacted_truncated_bodies`; they found and fixed two leaks (retry warnings, debug body logging). |
| FIX-01 | ✅ | Legacy migration keeps address/port, falls back to 15721 (`legacy_proxy_config_*` tests). |
| FIX-02 | ✅ | Every target goes through `atomic_write*`; `killed_mid_write_leaves_old_file_intact` aborts a child process at each fault point; `home_rc_file_round_trips_value_with_spaces_and_dollar_home` reads the value back through `sh`. |
| FIX-03 | ✅ | One `atomic_write_with` (create_new temp, fsync, rename, dir fsync); OAuth stores use it. Windows rename semantics covered by CI only. |
| FIX-04 | ✅ | WAL + busy_timeout + r2d2 read pool; `#![deny(clippy::await_holding_lock)]`. Re-measured `proxy_path_latency_benchmark` (debug): p99 10.55 s → 17.7 ms. |
| FIX-05 | ✅ | 0 non-test `futures::executor::block_on` (clippy `disallowed-methods`); switch / update / profile apply / deep-link import are async; manual QA script `docs/qa/fix-05-async-switch.md`: hot switch under takeover and deep-link import (running, `enabled=false`, cold start) run on Linux; tray and restart-race steps still need a desktop. Running it found that cold-start deep links were ignored on Linux/Windows; fixed (`take_pending_deeplink`). |
| FIX-06 | ✅ | `concurrent_starts_create_a_single_server` (10 concurrent starts, one bind). |
| FIX-07 | ✅ | Per-app gate with 2 s debounce; `gated_switch` race test runs 33 tokio tasks on 8 workers (exactly one claude switch, codex unaffected, cooldown holds) plus 16 racing real `try_switch` calls leave nothing in flight. |
| FIX-08 | ✅ | One commented `let _ =` left in `skill.rs`, no `keep()`; uninstall/update return `warnings`, shown in a localized warning toast; `uninstall_with_read_only_backup_dir_fails_safely`, `UnifiedSkillsPanel.warnings.test.tsx`. |
| FIX-09 | ✅ | S3 SigV4 returns errors for invalid header values (`sig_v4_returns_error_for_non_ascii_access_key`). |
| FIX-10 | ✅ | Numbered migrations; `every_released_schema_version_migrates_to_the_fresh_snapshot` (v1/5/10/12/13/14), `every_schema_fixture_preserves_all_rows_through_migration`; found and fixed user-price loss in v1→v2 and v8→v9. |
| FIX-11 | ✅ | Startup does no synchronous maintenance; delayed 30 s thread, at most once per 24 h (`init_and_startup_do_no_maintenance_synchronously`). 505 MB DB: first start 46.2 s → 4 ms (`database::startup_bench::fix11_cold_start`). The delayed maintenance now runs in bounded batches (`database/maintenance.rs`, ≤2000 rows per transaction, results equal to the one-shot path at every batch size): longest lock hold 43.5 s → 0.55 s, concurrent usage inserts no longer time out; total run is slower (171 s worst-case random layout, 51 s chronological). It also fixed incremental vacuum, which used to free one page per run. The WAL file is not truncated after a run. |
| FIX-12 | ✅ | `tests/integration/settingsSyncEvent.test.tsx` mounts the real event bridge and form, emits real `webdav-/s3-sync-status-updated` events: unsaved edits survive, untouched fields refresh. |
| FIX-13 | ✅ | `settingsApi.patch` for partial saves; `concurrent_patches_do_not_lose_updates`. |
| FIX-14 | ✅ | Rename reaches `onSubmit` with `originalId` for Hermes/OpenCode/OpenClaw (`EditProviderDialog.test.tsx`). |
| FIX-15 | ✅ | `no-floating-promises` = error, 0 violations; `openLink` / `BrowserLink` toast on failure; workspace panels toast on open-folder failure (`WorkspacePanels.test.tsx`, `openLink.test.tsx`). |
| FIX-16 | ✅ | R2 preset restored after reload (`useS3SyncState.test.tsx`). |
| FIX-17 | ✅ | Dialog detection via `[role=dialog][data-state=open]` (`useAppNavigation.test.tsx`). |
| FIX-18 | ✅ | `provider.duplicateName` in all locales; no hard-coded " copy". |
| I18N-01 | ✅ | `pnpm check:i18n` + `localeParity.test.ts`; 4 locales at parity. |
| I18N-02 | ✅ | No static-key / CJK `t()` fallbacks (`scripts/check-i18n-fallbacks.mjs`, `noInlineFallbacks.test.ts`); 4 remaining defaults are dynamic-key passthroughs. |
| I18N-03 | ✅ | Backend user-facing messages come from `src-tauri/locales/{zh,zh-TW,en,ja}.json` (715 keys) in the UI language: 628 Chinese-only and 225 zh/en-pair sites → 0. `scripts/check-backend-i18n.mjs` (in `check:i18n`) blocks new ones; en/ja rendering tests. zh-TW reviewed against a Taiwan terminology glossary (CONTRIBUTING.md; 563 backend / 292 frontend entries fixed) and guarded by `scripts/check-zh-tw.mjs`; a native-speaker pass is still welcome. |
| A11Y-01 | ✅ | `IconButton` requires a label; `check:a11y` (203 files) in CI. |
| A11Y-02 | ✅ | Real `DialogDescription`s (23 dialogs checked by `check-dialog-descriptions`); no nested interactive elements (DailyMemoryPanel, EndpointSpeedTest rows now sibling buttons, tested). |
| QA-01 | ✅ | ESLint 9 type-aware + jsx-a11y + `exhaustive-deps` error; `pnpm lint` enforces `.eslint-baseline.json` (4 warnings). |
| QA-02 | ✅ | `check:i18n` + test + CI step; fails on the pre-branch tree, passes now. |
| QA-03 | ✅ | unwrap/expect warn crate-wide with a ratchet (`scripts/check-rust-unwraps.sh`, baseline 36); `std::fs::write` and executor `block_on` banned in shipped code. |
| QA-04 | ✅ | Mock-upstream proxy tests (`proxy/server_tests.rs`, `commands/proxy_command_tests.rs` incl. `reset_circuit_breaker_state`); found and fixed keep-alive forwarding after stop and a double-billing replay. Backend suite runs on ubuntu/macOS/windows CI. |
| QA-05 | ✅ | Schema fixtures v1–v14 and sync dumps 3.13–3.17 with full row-preservation checks. |
| QA-06 | ✅ | Happy- and failure-path tests for the listed modules, including prompts (enabled-delete refused, unknown id, missing file), settings/skills DAO (corrupt JSON, SQL failure, poisoned lock), `gemini_mcp` (invalid JSON untouched, non-object root/servers); llvm-cov report job in CI. |
| QA-07 | ✅ | Tests for every listed frontend module; coverage via `@vitest/coverage-v8` uploaded by CI (lines 64%, branches 76%). |
| QA-08 | ✅ | Unused deps removed (incl. `@lobehub/icons-static-svg`; `scripts/extract-icons.cjs` takes the icon source as an argument); Node 22; `cargo deny` advisories/licenses/bans in CI (duplicate crate versions warn rather than fail: the Tauri tree has many). |
| REF-01 | ✅ | `for_each_app!` in `src-tauri/src/apps/mod.rs` + one `apps/<app>.rs` `AppEntry` per app; 0 exhaustive `AppType` matches / per-app checks outside `apps/` (was 20 / 42); crate-wide guard `generic_code_does_not_dispatch_on_concrete_apps`. A throwaway dummy app took 3 files (module, registry line, pasted capability JSON). Apps with MCP/skills/takeover still need a migration / proxy row (documented in CONTRIBUTING.md). |
| REF-02 | ✅ | `services/proxy/{mod,lifecycle,takeover,backup,recovery,hot_switch}.rs` + `proxy/apps/*`; largest non-test file 577 lines. |
| REF-03 | ✅ | 0 functions over 200 lines in `src/proxy` (clippy `too_many_lines`); `Rectifier` trait, `overrides.rs`. |
| REF-04 | 🟡 | All bridges go through the IR (`proxy/providers/bridge/`); 1,270 generated cases + 409 cases from recorded payloads match the pre-IR code byte for byte. **Remaining:** the AC asks for ≥200 *recorded* cases; there are 166 recorded/vendor-published payloads (9 known real API output). Opt-in capture (`CC_SWITCH_BRIDGE_CAPTURE_DIR`, secrets stripped, `proxy/bridge_capture.rs`) is in place — needs someone with provider keys to record real traffic (see `tests/fixtures/bridge/README.md`). Accepted as partial by the project owner for this phase; the remaining recorded cases are follow-up work. |
| REF-05 | ✅ | `commands/misc/*` and `services/terminal/*` split; one Warp launcher; 1 documented allow. |
| REF-06 | ✅ | `run()` is 17 lines over `bootstrap/*`; per-domain `handlers()`; `every_command_is_registered_once` (299). |
| REF-07 | ✅ | `usage_stats/*` and `provider/*` split; integer micro-USD costs; table tests for every pricing-name normalizer. |
| REF-08 | ✅ | `codex_config.rs` 181 lines over `paths/live_write/catalog/cli_discovery/toml_edit/routing`. |
| REF-09 | ✅ | `allow(dead_code|unused)` 118 → 6, each justified or cfg-scoped. |
| REF-10 | ✅ | Add/edit dialogs: 0 `appId` comparisons (was 25), `src/components/providers/**` 69 → 0; logic in `forms/adapters/dialogAdapters.ts` + `src/config/appTraits.ts`; ESLint rule + `providerAppBranching.test.ts`. |
| REF-11 | ✅ | `ProviderForm.switchProvider.test.tsx` (A-then-B for every meta field). |
| REF-12 | ✅ | `appCapabilities.{ts,json}` pinned to the Rust registry by a test. |
| REF-13 | ✅ | Presets from one vendor table (5,320 lines ≤ 5,373); deep-equal to the old arrays. |
| REF-14 | ✅ | `App.tsx` 383 lines. |
| REF-15 | ✅ | Sync settings split; `WebdavSyncSection.tsx` 216 lines. |
| REF-16 | ✅ | `UsageScriptModal` 453 lines with a strategy map; install commands from the backend. |
| REF-17 | ✅ | Regex TOML editors deleted; Codex/Grok forms edit through backend `toml_edit` with an ordered edit queue that waits for valid TOML (verified in the app: edits queued while invalid apply once it parses). |
| REF-18 | ✅ | No raw `invoke` outside `src/lib/api`; query keys from the factory, lint also catches keys hidden in `*_KEY` constants. |
| REF-19 | ✅ | 0 `console.*` outside `src/lib/log.ts`; `no-console` error. |
| PERF-01 | ✅ | Lazy views, editors and locales; initial JS 1,401 KB vs 3,580 KB baseline (−61%), CI budget check + visualizer artifact. |
| PERF-02 | ✅ | Prettier loaded on demand in separate chunks. |
| PERF-03 | ✅ | Batched usage-log writer (bounded queue, 250 ms / 100 rows), flushed before backup/export and on exit. |
| FEAT-01 | ✅ | Vault seals JSON keys and credentials inside TOML `config` strings (Grok `api_key`, Codex `experimental_bearer_token`). Verified in the app with a real Secret Service keyring: the DB dump contains no `sk-` string, live `~/.grok/config.toml` and the edit form get the real key. TOML quote style (basic/literal/multi-line, escapes) round-trips byte-identically. |
| FEAT-02 | ✅ | Argon2id + XChaCha20-Poly1305 sync encryption for WebDAV/S3; HTTPS required except LAN/loopback. |
| FEAT-03 | ✅ | Token guard on every route except `/health`; verified against the built app: no token / wrong token → 401, token via `x-api-key`, `Authorization: Bearer` or `x-cc-switch-token` passes the guard. Real Claude Code CLI verified end to end against a mock upstream: the takeover token is accepted, the provider key (not the proxy token) goes upstream, a wrong token is rejected before forwarding. Codex/Gemini/Grok/Claude Desktop clients not exercised here. |
| FEAT-04 | ✅ | Remote config fetch: https, public-IP pinning, no redirects, 10 s / 256 KB caps, content-type check; tested against a local server. |
| FEAT-05 | ✅ | MCP deep-link confirmation shows command/env (secrets masked), risky-command warning, opt-in merge of existing servers. |
| FEAT-06 | ✅ | Lightweight-mode toggle + shortcut, Copilot optimizer panel, Hermes/OpenClaw live-fragment edit (tested), unused commands removed. |
| FEAT-07 | ✅ | Stale `agents` view falls back to Providers. |
| FEAT-08 | ✅ | Health check covers every registry app's live files (per-app facts in `AppEntry.doctor`), takeover for every takeover app, 7 CLI versions, localized details; verified in the app incl. "Fix permissions" (644 → 600). |
| FEAT-09 | ✅ | Deep-link scripts stored `untrusted` (Rust test), never auto-run until saved; inline errors, duration, interval limits enforced in the backend too. |
| FEAT-10 | ✅ | Glob/prefix directory rules applied on session resume and provider terminal; `cc-switch profile apply` CLI honours stop-proxy and signals a running app (`profile_signal.rs`) to reload and refresh tray/UI; rules-editor and wiring tests. Tray auto-apply was not added (the ticket marks the tray part as needing product validation). |
| DOC-01 | ✅ | `docs/architecture.md` (registry, proxy pipeline, DB, sync, adding an app). |
| DOC-02 | ✅ | `SECURITY.md` security model (proxy trust boundary, secrets, sync crypto, SQL authorizer, script sandbox). |

Only Linux was compiled and tested locally. Windows was checked with a cross-target `cargo check`. The macOS-only code paths were not compiled here (an Objective-C build script needs Apple's toolchain); CI's macOS job covers them.
