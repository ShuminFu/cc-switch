# Session manager, tray and platform integration (SESS-xx, PLAT-xx, REL-xx)

Out of scope here (already in the main roadmap): cross-platform resume (FEAT-02), shell injection (SEC-05, ✅ done), unifying the terminal launchers (REF-14), session masking/export (FEAT-03), pin/tags (FEAT-04), list virtualization (PERF-02), the FlexSearch rebuild (PERF-03), the temp key file (SEC-04, ✅ done), Authenticode signing (INFRA-05), update channels (FEAT-14), packaging (FEAT-16), and the `lib.rs` split (REF-15).
Line references are against `613fef7`.

---

## Session manager

### SESS-01 · ✅ Done · Title and last-active time are lost when the final JSONL line exceeds 16 KB
**Type** fix · **P1** · **S** · `session_manager/providers/utils.rs:~36–46`; `claude.rs:~128, 187–219`; `codex.rs:~300`
- **Problem:** the tail reader always discards the first, partial line of a 16 KB window. If the last record is a large tool result, nothing is left. No parser falls back to the file's mtime.
- **Steps:**
  1. Grow the window adaptively (16 KB → 256 KB → 1 MB) until it holds at least one complete line.
  2. Fall back to `metadata.modified()` for the last-active time.
- **AC:** a fixture whose last line is 200 KB still yields `last_active_at`.

### SESS-02 · Incremental session index cache · ✅ Done (in memory)
> `cached_session_parse` keyed by (mtime, size) now covers Claude, Codex (thread titles applied on top of the cached parse), Gemini and Grok Build; stale entries are pruned per root. Optional SQLite persistence not done.
**Type** perf · **P1** · **M** · `session_manager/mod.rs:~59–95`; `src/lib/query/queries.ts:~307–312`
- **Problem:** every call rescans all 7 providers, and window focus triggers a refetch.
- **Steps:**
  1. Keep a `HashMap<PathBuf, (mtime, size, SessionMeta)>` in AppState and re-parse only files that changed.
  2. Optionally persist it to SQLite.
- **AC:** a second scan of 2,000 unchanged sessions takes under 50 ms.

### SESS-03 · OpenCode and Gemini load whole files just to list sessions · ✅ Done
> Gemini session listing now stream-deserializes into a small head struct. A custom visitor takes the first non-empty user message and skips the rest of `messages[]` with `IgnoredAny`, so no `Value` tree is built for the conversation (test with 2,000 messages). OpenCode sorts message files by their time-ordered ids, reads only `id` and `role`, and stops at the first user message. No benchmark was recorded.

**Type** perf · **P1** · **M** · `opencode.rs:~481–500`; `gemini.rs:~141`
- **Steps:**
  1. OpenCode: sort message files and stop at the first user message.
  2. Gemini: use a streaming parse with `IgnoredAny` for `messages[1..]`, or cap the bytes read.
- **AC:** a benchmark shows scan time scaling with the number of sessions, not the number of messages.

### SESS-04 · ✅ Done · `get_session_messages` is unbounded and has no pagination
> `get_session_messages` now cuts each message to 32 KB (on a character boundary) and records `truncatedBytes`, which keeps the IPC payload of very large sessions small. The new `get_session_message_full` command returns a single message, and the UI shows "Load full message (N KB)"; copying a truncated message fetches the full text first. The message list was already virtualized. Paging: the new `get_session_messages_page(offset, limit)` returns `{messages, offset, hasMore}`. For Claude sessions the parser streams the file and stops as soon as the page is full; other providers parse fully and slice. `get_session_message_full` also stops at the requested index. The UI uses an infinite query (500 messages per page): the next page loads when the virtualized list scrolls within 20 rows of the end, the count badge shows `N+` while more exist, and message indices stay global, so "Load full message" still works. Measured on a generated 200 MB Claude session: first page in 10 ms versus 2.05 s for a full parse. Tests: Rust paging unit tests and `useSessionMessagesQuery.test.tsx`. Search within a session covers only the pages loaded so far.

**Type** perf · **P2** · **M** · `commands/session_manager.rs:~14–25`; `claude.rs:~32–83`
- **Steps:** add offset/limit or cursor parameters, truncate each message at 32 KB with an "expand" command, and return `total`.
- **AC:** a 200 MB session shows its first page in under 1 s.

### SESS-05 · ✅ Done · `load_messages` skips the provider-root check, allowing an arbitrary file read
**Type** security · **P2** · **S** · `session_manager/mod.rs:~97–117, 145–195`; `opencode.rs`/`hermes.rs` `load_messages_sqlite`
- **Steps:** reuse `provider_roots` plus `canonicalize_existing_path`, as delete already does. A sqlite path must equal the known DB path.
- **AC:** a path outside the provider roots returns an error, mirroring `rejects_source_path_outside_provider_root`.

### SESS-06 · ✅ Done · Directory walkers follow symlinks with no depth limit
**Type** robustness · **P2** · **S** · `claude.rs:~268–285`; `opencode.rs:~583`
- **Steps:** use `walkdir` with `follow_links(false)` and a `max_depth`.
- **AC:** a symlink-loop fixture terminates.

### SESS-07 · Per-provider scan failures are silent · ✅ Done
> A panicking provider scanner used to be swallowed by `unwrap_or_default`. It is now recorded as a `ProviderScanIssue`, logged at warn, and returned by the new `get_session_scan_issues` command. SessionManagerPage shows a banner listing the failing sources. Per-file skip counts are done too: parsers call `utils::mark_corrupt(path)` only for files that cannot be read or are not valid JSON / JSONL at all (JSONL: no non-empty line in the head/tail window parses; Gemini / OpenCode / Grok Build: the JSON file fails to parse), never for well-formed files that just aren't sessions (sub-agent transcripts, missing ids). The count is a thread-local per scanner thread, so concurrent scans don't mix; the SESS-02 parse cache remembers the corrupt flag so a cached corrupt file is still counted on later scans. `ProviderScanIssue` is now `{ providerId, error: string | null, skippedFiles }`; providers with skipped files get an entry (logged at warn) and the session page shows a second banner, e.g. "Unreadable session files were skipped: claude (1)"; the Doctor check reports the count. Test `corrupt_session_file_is_reported_as_skipped` (a valid and a garbage Claude JSONL: the valid one is listed, the issue says 1 skipped file) plus a cache test.

**Type** ux/observability · **P2** · **S** · `mod.rs:~69–75`
- **Steps:**
  1. Return `ScanReport { sessions, provider_errors: [{ provider, error, skipped_files }] }`.
  2. Log the errors at warn.
  3. Show a banner in SessionManagerPage.
- **AC:** a corrupt file appears in the UI as "1 file skipped".

### SESS-08 · Live session updates through a file watcher · ✅ Done
> `session_manager/watcher.rs` watches the Claude, Codex, Gemini, Grok Build and OpenClaw session roots (`notify` 8), debounces 500 ms and emits `sessions-changed`; the session page invalidates on it and the sessions query no longer refetches on window focus. Shared with USE-06 through `watcher::changes()`.
**Type** feature/perf · **P2** · **M**
- **Steps:**
  1. Add `notify` with a 500 ms debounce that updates the SESS-02 cache.
  2. Emit `sessions-changed`; the frontend invalidates on that event and stops refetching on focus.
  3. Share the watcher with USE-06.
- **AC:** a new Claude session appears within about 1 s.

### SESS-09 · SQLite session reads and deletes have no `busy_timeout` · ✅ Done
> Every OpenCode and Hermes session connection sets `busy_timeout(2s)`. Deletes now run in an `IMMEDIATE` transaction, so the write lock is taken up front and a busy tool is waited on instead of failing.

**Type** fix · **P2** · **S** · `hermes.rs:~60, 192, 253`; `opencode.rs:~102, 233, 402`
- **Steps:** set `busy_timeout(2s)` on these connections and run deletes inside an `IMMEDIATE` transaction.
- **AC:** deleting while the tool is running retries instead of failing with "database is locked".

---

## Tray, window and lifecycle

### PLAT-01 · ✅ Done · Tray rebuild calls `block_on` from async callers; rebuild code is duplicated in 5 places
> All event-driven rebuild sites (tray Auto click, tray provider switch, failover switch, the failover command) now go through `request_tray_rebuild`. It merges requests within 100 ms into one rebuild on a blocking thread, so async callers never build the menu inline. `refresh_tray_menu` now logs menu-build errors instead of dropping them. The per-app takeover check in `create_tray_menu` now uses a synchronous `has_live_backup_sync` (no `block_on`, no backup blob read). The Auto handler already runs inside `spawn_blocking`, so its `block_on` calls never occupy an async worker; the only remaining wait is the `is_running` fallback while the server lock is held for start/stop, which is intentional. The `update_tray_menu` command now goes through `request_tray_rebuild` too.
**Type** fix/refactor · **P1** · **M** · `tray.rs:~568, 612, 674, 908–918`; `lib.rs:~197`; `proxy/failover_switch.rs:~113`; `commands/failover.rs:~175`
- **Steps:**
  1. Cache whether the proxy is running in an `AtomicBool` that is updated on start and stop.
  2. Route every caller through a debounced `refresh_tray_menu`.
  3. Log rebuild errors instead of dropping them.
- **AC:** no `block_on` left in `tray.rs`, a single entry point, and 10 switches in a burst cause 1 rebuild.

### PLAT-02 · ✅ Done · Tray locale falls back to Simplified Chinese, and its strings live outside i18n
**Type** i18n · **P2** · **S** · `tray.rs:~67–140, 1179–1186`
- **Steps:**
  1. Fall back to `en`.
  2. Generate the tray strings from `src/i18n/locales/*.json` at build time in `build.rs`, under a `tray.*` namespace.
- **AC:** a `de-DE` system gets the English tray, and adding a key needs no Rust change.

### PLAT-03 · The tray covers only 4 of 8 apps · ✅ Done (all switch-mode apps)
> The tray now covers every app with a single current provider (Claude, Claude Desktop, Codex, Gemini, Grok Build). OpenCode, OpenClaw and Hermes are additive (several providers enabled at once), which a single-choice tray menu can't represent; they are intentionally left out.
> Claude Desktop now has its own tray section (prefix `claude-desktop_`, filtered by `visible_apps`), and a test guarantees no section prefix shadows another. Not added: OpenCode, OpenClaw and Hermes. They are additive apps with several providers live at once and no single current one, so they need a different menu shape (checkboxes for in-config) rather than the radio-style switch menu.

**Type** feature · **P3** · **S** · `tray.rs:~157–186`
- **Steps:** add sections for Claude Desktop, OpenCode, OpenClaw and Hermes, filtered by `visible_apps`.

### PLAT-04 · ✅ Done · Single-instance re-activation doesn't restore the taskbar or Dock entry
**Type** fix · **P1** · **S** · `lib.rs:~260–300`; `tray.rs:~947–963`; `lightweight.rs:~36–95`
- **Steps:** add one `show_main_window(app)` helper that resets skip-taskbar and the tray policy. Use it from the tray, single-instance, deep-link and lightweight paths.
- **AC:** relaunching after close-to-tray restores the taskbar entry on Windows and the Dock icon on macOS.

### PLAT-05 · ✅ Done · Auto-launch registers a transient AppImage path and never reconciles it
**Type** fix · **P1** · **S** · `auto_launch.rs:~19–31`; `settings.rs:~359`; `lib.rs:~1175`
- **Steps:**
  1. Prefer `$APPIMAGE` over `current_exe()`.
  2. At startup, re-register when the registered path doesn't match.
  3. Pass `--autostart` and apply `silent_startup` only to login launches.
- **AC:** AppImage autostart survives a reboot, and a manual launch still shows the window.

### PLAT-06 · ✅ Done · The log file is deleted on every startup, the cap is 1 GiB, and the level starts at Trace
**Type** observability · **P1** · **S** · `lib.rs:~349–369, 968–976`
- **Steps:**
  1. Keep the previous run's log as `cc-switch.prev.log` instead of deleting it.
  2. Cap logs at 10 MB × 3 files.
  3. Read the log level from settings before the logging plugin initializes, defaulting to Info.
- **AC:** after a crash and relaunch, the previous log still exists, and the log directory stays at or under 30 MB.

### PLAT-07 · ✅ Done · Crash backtraces are unsymbolicated, and `crash.log` grows forever unseen
> `crash.log` now rotates to `crash.log.old` once it passes 1 MB. The panic hook also writes a `crash.pending` summary. On the next launch `take_last_crash` returns it once and then deletes it, and the app shows a "CC Switch crashed last time" toast with an "Open log folder" action. Covered by unit tests. Step 1: each crash report now has a "Symbolication" section listing every frame's instruction pointer as an offset from `cc_switch_crash_anchor`, a `#[no_mangle]` function. The offsets stay valid under ASLR, and the shipped binary stays stripped, so its size is unchanged. `scripts/symbolicate-crash.py crash.log <unstripped binary>` finds the anchor with `nm`, adds the offsets, and resolves them with `llvm-symbolizer`/`addr2line`. Build the unstripped binary from the release tag with `CARGO_PROFILE_RELEASE_STRIP=none cargo build --release`; stripping happens at link time, so code addresses match. Checked end to end: a report produced by the test binary resolves to the right functions and source lines.

**Type** observability · **P2** · **M** · `Cargo.toml:~110`; `panic_hook.rs:~139, 176`
- **Steps:**
  1. Ship split debuginfo as release artifacts, or log the module base and offsets so traces can be symbolicated.
  2. Truncate `crash.log` at 1 MB.
  3. On the next launch, show a "CC Switch crashed last time" dialog once per crash (see PLAT-F4).
- **AC:** a release panic can be symbolicated with CI tooling.

### PLAT-08 · ✅ Done · The env conflict checker sends raw secret values to the UI and misses common shells
**Type** security/ux · **P1** · **S** · `services/env_checker.rs`; `src/components/env/EnvWarningBanner.tsx:~199`
- **Steps:**
  1. Mask values (`sk-…abcd`) before they cross IPC.
  2. Also check `~/.zshenv`, fish `config.fish`, PowerShell `$PROFILE`, and `launchctl getenv` on macOS.
  3. Drive the keywords from per-app data, adding grok, opencode and hermes.
- **AC:** a test asserts no full key ever crosses IPC, and exports in fish and zshenv are detected.

### PLAT-09 · Tool version check is sequential, blocks async workers, and downloads the full npm packument · ✅ Done
> Tools are probed concurrently with `join_all`, versions come from `/-/package/{pkg}/dist-tags`, each request has an 8 s timeout, and successful remote lookups are cached for 10 minutes per (tool, local version).

**Type** perf · **P1** · **M** · `commands/misc.rs:~153–178, 900–909, 1000–1013`; `proxy/http_client.rs:~218`
- **Steps:**
  1. Probe all tools concurrently with `join_all`.
  2. Run each version probe under `spawn_blocking` with a 10 s process timeout.
  3. Query `/-/package/{pkg}/dist-tags`, or send the abbreviated-metadata `Accept` header.
  4. Use an 8 s per-request timeout and cache results for 10 minutes.
- **AC:** all versions show in under 3 s, and a hung registry fails within 8 s per tool.

### PLAT-10 · Tool install and update has no timeout, cancel or progress; the Windows `.bat` name is predictable · ✅ Done
> Installs and updates now run through `output_with_timeout`: the pipes are drained on separate threads, and the process is killed once it passes 15 minutes (unit tests cover a normal command and a hung one). The Windows `.bat` is created with `tempfile::Builder`, so its name is random, and it is deleted afterwards. The Windows build was type-checked and clippy-checked with `--target x86_64-pc-windows-gnu`; that run also turned up and fixed two pre-existing unused-import warnings. Output is now read line by line and pushed as `tool-lifecycle-log` events; `cancel_tool_lifecycle_action` kills the running installer. The About page shows the last 8 output lines and a Cancel button while an install/update runs. Unit tests cover cancel and line delivery.

**Type** ux/robustness · **P2** · **M** · `misc.rs:~213–246`
- **Steps:**
  1. Spawn the process and stream stdout and stderr as `tool-lifecycle-log` events.
  2. Add a cancel command and a 15-minute timeout.
  3. Create the `.bat` with `tempfile::Builder` so the name is random.
- **AC:** the UI shows live output and a Cancel button, and a hung install is killed at the timeout.

### PLAT-11 · Speedtest takes a single sample, the warm-up is ineffective, and inputs are unbounded · ✅ Done
> The warm-up now reads the response body (up to 64 KB) so the connection is actually reused. Each URL gets 3 timed samples, and the result reports the median plus jitter (max − min), with jitter shown as "±N ms" in the UI. Sampling stops at the first timeout or connect error. Input is limited to 20 URLs and http/https only. Unit tests cover the limits and the median.

**Type** quality · **P3** · **S** · `services/speedtest.rs:~72–105`
- **Steps:** consume the warm-up body, take 3 samples and report median and jitter, cap at 20 URLs, and allow http(s) only.

### PLAT-12 · ✅ Done · Rename `stream_check` to `reachability` and fill in error categories
> `error_category` is filled (dns / connect / tls / timeout / request / config) by classifying the `reqwest::Error` and its source chain, and retries are decided from the category. Rename: the modules are now `services/reachability.rs`, `commands/reachability.rs` and `dao/reachability.rs`. Types are `ReachabilityService` / `ReachabilityResult` / `ReachabilityConfig`, and the commands are `check_provider_reachability`, `check_all_providers_reachability`, `get_reachability_config` and `save_reachability_config`. On the frontend, `useReachabilityCheck`, the API wrappers and the query helpers were renamed. Persisted names were left unchanged so existing data and settings keep working without a migration: the `stream_check_logs` table and index, the `stream_check_config` settings key, the `streamCheckRetainDays` setting and the i18n keys.
**Type** refactor · **P3** · **S** · `services/stream_check.rs:~1–17, 226–268`
- **Steps:** after the rename, populate `error_category` (dns, connect, tls, timeout) from `reqwest::Error`, and decide retries from that category instead of matching strings.

---

## Hardening

### PLAT-13 · CSP and the asset protocol are broader than needed · ✅ Done
> Done in the Phase 0 security batch: tightened `connect-src`, no `http:` in `img-src`, `object-src 'none'; base-uri 'self'; frame-ancestors 'none'`, asset protocol disabled, and the `protocol-asset` feature removed.

**Type** security · **P2** · **S** · `tauri.conf.json:~29–33`
- **Steps:**
  1. Set `connect-src 'self' ipc: http://ipc.localhost https://models.dev`.
  2. Remove `http:` from `img-src`.
  3. Add `object-src 'none'; base-uri 'self'; frame-ancestors 'none'`.
  4. Disable the unused asset protocol.
- **AC:** a smoke test of every page passes with the tightened CSP.

### PLAT-14 · ✅ Done · No command ACL: all ~289 commands are callable from the webview
> `build.rs` parses `generate_handler![...]` in `src/bootstrap/handlers.rs` (moved from `src/lib.rs` in REF-15; the single source of truth, 310 commands) and declares them with `AppManifest::commands`, so Tauri now denies any app command no capability grants. It also writes `permissions/app-sets.toml` with two sets: `app-commands` and `app-high-risk` (`run_tool_lifecycle_action`, `launch_session_terminal`, `open_provider_terminal`, `launch_hermes_dashboard`, `open_external`, `test_api_endpoints`, `testUsageScript`, `install_update_and_restart`). `capabilities/default.json` grants both to the `main` window, which is the only window. Tauri resolves every identifier at build time, so a typo fails the build. `tests/command_acl.rs` is the CI check: it fails if a registered command is not granted, or if a high-risk command slips into the regular set. Per-command TOMLs under `permissions/autogenerated/` are gitignored because they are regenerated on every build. `tests/command_acl_runtime.rs` checks the ACL at runtime with Tauri's mock runtime and the real context: a regular and a high-risk command are accepted from the `main` window, and an undeclared command is rejected. The real GUI was not launched in this environment.
**Type** security hardening · **P2** · **L** · `capabilities/default.json`; `build.rs`
- **Steps:**
  1. Generate permissions with `tauri_build::try_build(Attributes::new().app_manifest(AppManifest::new().commands(&[...])))`.
  2. Grant them explicitly in the capability file.
  3. Group the high-risk commands (`run_tool_lifecycle_action`, `launch_session_terminal`, `open_external`, `test_endpoints`) into a separate permission set.
- **AC:** a CI check fails when a command is missing from the capability file.

---

## Release

### REL-01 · `latest.json` assembly is fragile · ✅ Done
> Built with `jq`, notes come from the release body, every platform key is asserted, and each `.sig` is verified with `minisign -V` against the pubkey in `tauri.conf.json` before assembly.
**Type** release · **P2** · **S** · `.github/workflows/release.yml:~657–733`
- **Steps:**
  1. Build the file with `jq`.
  2. Take the notes from the release body instead of the hard-coded "Release $TAG".
  3. Assert that every expected platform key is present.
  4. Verify each signature with `minisign -V` against the public key in `tauri.conf.json`.
- **AC:** the job fails when a platform is missing, and the update dialog shows the real release notes.

---

## Feature tickets from this area

### PLAT-F1 · Diagnostics bundle export · ✅ Done
> status: "Export diagnostics" (Doctor panel and crash prompt) calls `export_diagnostics_bundle`, which zips `README.txt`, `system.json` (app / OS / arch / schema + DB `user_version`), `doctor.json` (all checks, config locations and the masked env-conflict report), `tool-versions.json` (the UI's cached version report), `settings.json` (every secret-looking field blanked via `sync_secrets::redact_value`), the tail (5 MiB) of every `logs/*.log` (current, previous, rotated) and `crash.log` / `crash.log.old`. Every entry goes through `session_manager::redact::redact_secrets` and the home directory becomes `~`. Tests: `services/doctor/bundle.rs`.
**P2 · M.** One click zips the current and previous logs, `crash.log`, app and OS versions, the tool version report, the masked env-conflict report, redacted settings and the schema version.

### PLAT-F2 · In-app log viewer · ✅ Done
> status: Doctor panel → Logs (`LogViewer.tsx`) reads the redacted tail (last 2 MiB) of `cc-switch.log` or the previous run's `cc-switch.prev.log` through `read_app_log`: level filter, search (applied after redaction), follow mode (3 s), runtime log level (existing `set_log_config` → `set_max_level`), copy the last 200 lines, open the log folder. Tests: `services/doctor/logs.rs`, `tests/components/LogViewer.test.tsx`.
**P3 · M.** Tail the log with level filters and search, change the log level at runtime (`commands/settings.rs:~713` already calls `set_max_level`), and copy the last 200 lines.

### PLAT-F3 · Health dashboard · ✅ Done
> status: merged into the Doctor panel (UX-F6): proxy status / broken takeover, circuit-breaker state (unhealthy providers while the proxy runs), tool health (via the tool update check), env conflicts, updater status (app update row) and session-scan errors. `useHealthMonitor` refreshes the report every 30 min and pushes the overall state to the tray with `set_tray_health`: the tooltip and a top menu item ("🔴/🟠/🔵 N problems · M tool updates") that opens the Doctor; Tauri cannot recolour the tray icon portably, so the badge is the emoji marker in the tooltip and menu. Per-provider reachability probes are not run by the dashboard (they cost requests); it reports the breaker's view instead.
**P2 · M.** One page combining provider reachability, proxy status and breaker state (PRX-F4), tool health, env conflicts, updater status and session-scan errors. Mirror the overall status as a red/amber/green tray badge.

### PLAT-F4 · Crash recovery prompt · ✅ Done
> status: replaces the PLAT-07 toast with `CrashRecoveryDialog`: View (redacted `crash.log` tail via `get_crash_report`), Export bundle (PLAT-F1), Report on GitHub (prefilled `issues/new` URL with version, OS, summary and a bounded, redacted log tail), open log folder. `take_last_crash` now redacts the summary too. Tests: `commands/doctor.rs` (URL redaction / length), `tests/components/CrashRecoveryDialog.test.tsx`.
**P2 · S · depends on PLAT-07.** On launch, offer View, Export bundle, or Open a prefilled, redacted GitHub issue.

### PLAT-F5 · Tool update notifications · ✅ Done
> status: "Update all" with streamed output already existed in About (PLAT-09/10). Added: `useHealthMonitor` checks tool versions once every 24 h (last check kept per viewer in localStorage, first check 30 s after launch), writes the results into the same query cache About uses, shows a toast with a "View" action that opens About, and counts outdated tools in the tray badge. Tests: `tests/lib/health.test.ts`, `tests/hooks/useHealthMonitor.test.tsx`.
**P3 · S · depends on PLAT-09/10.** Check every 24 hours, show a tray badge, and offer "update all" with streamed output.

### PLAT-F6 · Startup self-check · ✅ Done
> status: `services/doctor/startup.rs`, run 8 s after launch as part of the Doctor report (a toast offers to open the Doctor when anything is wrong): log directory writable (write probe), auto-launch on in settings but not registered (fix: re-register for the current path), single-instance channel (Linux: no D-Bus session bus means a second launch starts a second copy), and the main window on a connected monitor (≥100×50 px visible on one monitor; fix: centre). Tests: unit tests for each rule.
**P3 · S.** Check the auto-launch path, the single-instance socket, that the log directory is writable, and that the window is on a connected monitor.
