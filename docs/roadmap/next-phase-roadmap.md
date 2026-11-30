# CC Switch — Next-Phase Roadmap (post v3.17.0)

> Baseline: `main` @ `613fef7` (v3.17.0 + 9 commits). All `file:line` references are relative to
> `src-tauri/src/` (backend) or `src/` (frontend) unless stated otherwise, and are accurate as of that
> commit. Line numbers will drift — use the symbol names as the stable anchor.

## Implementation status (branch `claude/great-fermat-29wq27`)

All 76 tickets have been worked; the table records what landed and what remains.
✅ = acceptance criteria met · 🟡 = landed with a documented gap.

| Ticket(s) | Status | Notes |
|---|---|---|
| CCS-001 … 013 (P0) | ✅ | Shell-injection fix, script sandbox, env-cleanup allowlist, atomic/0600 writes, settings recovery, private temp files, SQL authorizer, safe restore, migration backup abort, safe ZIP extraction, token/log redaction, deep-link sync command, AppImage autostart. |
| CCS-101 … 105 | ✅ | Permit guard, stream-outcome accounting, single-lock breaker with rolling window, failover-aware bypass, config cache + WAL + DB writes off tokio. |
| CCS-106 … 111 | ✅ | SSE normalisation (EOF flush, size cap), truncated-stream errors, graceful shutdown + header timeout, failover dedup guard, cache-injector fix, dead code removed. CCS-108 header casing is captured per request via a framing-aware stream tap (e2e-tested on keep-alive). |
| CCS-112 … 119 | ✅ | Blocking IO moved off runtime/main thread, switch rollback, shared AppState for post-import sync, partial-failure resync, sync conflict detection, robustness batch. |
| CCS-116, 117 | ✅ | Re-read-and-merge writes; bounded symlink-safe scans with byte-offset incremental sync. |
| CCS-120 … 128, 131 | ✅ | Frontend bug fixes, a11y, i18n parity + `check:i18n`, ESLint (0 warnings, hooks rules as errors). |
| CCS-129 | ✅ | `AppError::Coded`, code→i18n mapping; no Chinese string matching left in `errorUtils`/`tomlUtils`. |
| CCS-130, 133, 134 | ✅ | CI: all-targets clippy, cargo-deny, renderer build, coverage, block_on guard, lint/i18n, release gated on CI; migration ladder; in-process proxy e2e harness. |
| CCS-132 | ✅ | Backfill across DAOs, migration, import/export, endpoints, auth, proxy modules. Found and fixed `provider_endpoints.last_used` persistence (schema v17). |
| CCS-201 | ✅ | `proxy/codec/`: typed lossless canonical model (`codec/model.rs`: `CanonicalRequest{model, system, messages, tools, tool_choice, sampling, reasoning, stream, extras}`, typed `Block`s with per-block `cache_control`, `CanonicalResponse` with typed usage/stop reason; round-trip byte-identical over every golden Anthropic document). `ProtocolCodec` trait with `AnthropicCodec`/`ResponsesCodec`/`ChatCodec`/`GeminiCodec` and `bridge_request`/`bridge_response`/`bridge_stream` (client ∘ upstream) used by every bridge entry point; Anthropic→Chat/Responses/Gemini requests and Chat/Responses/Gemini→Anthropic responses go through the typed model. Non-stream aggregation = `StreamDecoder` + `StreamCollector` (bespoke `handlers.rs` aggregators removed; 64 aggregation goldens). Production LOC of the 10 transform/streaming modules 10,433 → 5,268 (−49.5 %). All golden files byte-identical. Kept on the source document by design: Responses⇄Chat (Codex namespaces/custom tools/reasoning config have no Anthropic form); `CanonicalStream` remains an SSE byte stream with canonical events in `codec/stream.rs`. |
| CCS-202 | ✅ | `SseDecoder` + `SseEvent` used by the Chat/Gemini/Codex-Chat/history/usage loops. The two converters that also sniff raw JSON keep their own buffer. |
| CCS-203 | ✅ | Forwarder split into `forwarder/{mod,attempt,retry,response,headers,helpers,tests}.rs`; bookkeeping deduplicated; every file < 1,000 lines. |
| CCS-204, 205 | ✅ | `AppAdapter` registry with rotating pre-write backups; `services/proxy` split by concern with typed `ProxyServiceError`. |
| CCS-206 | ✅ | `misc.rs` split, unified `TerminalLauncher`, argv matrix tests for every platform, and real-launch tests run in CI on all three OSes ([E2E run](https://github.com/ShuminFu/cc-switch/actions/runs/46342757880)): gnome-terminal, konsole, xfce4-terminal (Linux, Xvfb); cmd, PowerShell, Windows Terminal (`windows-latest`); Terminal.app cold and warm (`macos-latest`). Fixed on the way: Windows launches blocked until the terminal window closed (`.output()` on inherited pipes). |
| CCS-207, 208, 211, 215 | ✅ | `bootstrap.rs` steps, provider service split, pricing JSON, dead code/JSONC. |
| CCS-209 | ✅ | `skill/` module split, RAII temp guards, shared `SecureTokenStore`. |
| CCS-210 | ✅ | `SessionProvider` registry with per-provider scan errors. |
| CCS-212 | ✅ | Vendor registry (one file per vendor), per-app templates, shared model table; preset code −50.5 % with byte-identical snapshots. 8 one-off presets remain on the raw builder. |
| CCS-213 | ✅ | App.tsx 463 lines; ProviderForm 429 lines; sections own their state and submit through `AppFormAdapter`s; timer-based sync guards replaced. |
| CCS-214 | ✅ | Typed command map (`typedInvoke`), registration test against `generate_handler!`, `any` → 0. |
| CCS-301 … 303 | ✅ | E2E-encrypted sync (Argon2id + XChaCha20-Poly1305), conflict UI, remote snapshot history + restore, structured JSON sync bundle. |
| CCS-304 | ✅ | OS keychain for OAuth tokens, sync secrets and (opt-in) provider API keys, including keys embedded in Codex/Grok TOML config text (formatting preserved). |
| CCS-305, 306 | ✅ | Session index + FTS5, caches, paged transcripts, search snippets; resume on all platforms with templates and masking. Release build, 10k sessions: warm list ~29 ms, cold ~170 ms, search 1–21 ms, indexing ~1 s. |
| CCS-307 … 309 | ✅ | Active health probing (opt-in), trace IDs + metrics, request inspector — backend and UI. |
| CCS-310 | ✅ | Signed remote pricing updates + release asset + opt-out toggle. |
| CCS-311 | ✅ | Deep-link `configUrl` with HTTPS/redirect/size/host checks; dialog shows the fetched content. |
| CCS-312, 313 | ✅ | Failover before the first token; persisted Codex Chat history. |
| CCS-314 | ✅ | WebDriver smoke suite (first run, add from preset, switch, start routing, open session manager) passing on Linux (WebKitWebDriver/Xvfb) and Windows (msedgedriver/WebView2); macOS (no tauri-driver backend) runs a bundled-app start check. Runs nightly and on harness changes ([E2E run](https://github.com/ShuminFu/cc-switch/actions/runs/46342757880)). Fixed on the way: `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` was overridden by wry's defaults; header Add/session buttons clipped off-screen at the 900px minimum window width. |

## 0. Why this roadmap

v3.15 → v3.17 was a feature-velocity phase: 7 client apps, project profiles, Codex OAuth takeover,
four protocol bridges, cache-write accounting. The codebase grew to **~148k lines of Rust** and
**~81k lines of TS/TSX**, and the commit log shows the cost: most recent commits are
`fix(proxy)`, `fix(cache)`, `fix(usage)`, `harden …` — i.e. the same bridge / accounting code is
being patched repeatedly because the logic is duplicated across modules.

A four-track audit of the code (proxy · providers/config/DB/sync · frontend · sessions/skills/MCP/CI)
found:

| Category | Count | Highlights |
|---|---|---|
| Security issues | 9 | shell injection on session resume, unsandboxed usage scripts, arbitrary file write via env-cleanup IPC, plaintext tokens/secrets in sync, unrestricted SQL import |
| Data-loss / integrity bugs | 9 | Windows atomic-write deletes target first, non-atomic `settings.json`, switch commits DB before live write, blind last-write-wins sync |
| Reliability bugs | 17 | circuit-breaker permit leak, mid-stream failures counted as success, blocking IO on tokio + main thread, SSE tail-event loss |
| Frontend bugs | 10 | live-config load wipes edits, duplicate `useProxyStatus`, device-code polling overlap, untranslated strings |
| God files > 2k lines | 25 | `services/proxy.rs` 7.2k, `commands/misc.rs` 5.4k, `forwarder.rs` 4.8k, `ProviderForm.tsx` 2.6k |
| CI gaps | 8 | no ESLint, clippy misses tests, no `cargo-deny`, release not gated on CI |

### Guiding principles for the next phase
1. **Stop the bleeding first** — security and data-loss fixes ship as a 3.17.x patch before anything else.
2. **Refactor where the churn is** — protocol bridges, SSE decoding, per-app config adapters and
   presets are where fixes keep landing; consolidating them pays for itself.
3. **Every refactor lands behind tests** — snapshot/golden tests first, then move code.
4. **Features build on the refactors** — encrypted sync needs the sync-safety work; the session index
   needs the `SessionProvider` trait; the request inspector needs tracing.

---

## 1. Phases at a glance

| Phase | Target release | Duration (est.) | Theme | Exit criteria |
|---|---|---|---|---|
| **P0 — Hardening** | v3.17.1 / v3.17.2 | 2 weeks | Security + data-loss fixes | All P0 tickets closed; no known RCE/arbitrary-write paths; atomic writes everywhere |
| **P1 — Reliability** | v3.18.0 | 4 weeks | Proxy correctness, async hygiene, sync safety, CI | Breaker/SSE fixes with regression tests; zero blocking calls on tokio/main thread; CI has lint + audit + `--all-targets` |
| **P2 — Architecture** | v3.19.0 | 6–8 weeks | Consolidation refactors | `AppAdapter`, `ProtocolCodec`/`SseDecoder`, preset registry, typed IPC; no file > 2.5k lines in touched areas |
| **P3 — Features** | v3.20.0 → v4.0 | 8+ weeks | User-facing capabilities | Encrypted sync w/ conflicts, keychain, session index + cross-platform resume, request inspector, health probing |

Dependency graph (high level):

```
P0 security ──► P1 async hygiene ──► P2 AppAdapter ──────────► P3 encrypted sync / keyring
              │                    └► P2 SessionProvider ────► P3 session index, Win/Linux resume
              └► P1 sync ETag ─────────────────────────────► P3 conflict UI, snapshot history
P1 breaker/SSE fixes ──► P2 SseDecoder + ProtocolCodec ──► P3 mid-stream failover, inspector
P1 tracing ───────────────────────────────────────────► P3 request inspector / metrics UI
P1 ESLint + i18n CI ──► P2 ProviderForm split + preset registry + typed IPC
```

---

## 2. Ticket conventions

- **ID**: `CCS-<phase><nn>` (e.g. `CCS-001` = P0, `CCS-101` = P1, `CCS-201` = P2, `CCS-301` = P3).
- **Type**: `fix` · `security` · `refactor` · `feature` · `test` · `ci` · `docs`.
- **Priority**: `P0` (blocker) · `P1` (must for phase) · `P2` (should) · `P3` (nice to have).
- **Effort**: `S` ≤ 1 day · `M` 2–4 days · `L` 1–2 weeks · `XL` > 2 weeks (should be split).
- **Area labels**: `area:proxy` `area:providers` `area:db` `area:sync` `area:sessions` `area:skills`
  `area:mcp` `area:auth` `area:frontend` `area:i18n` `area:ci` `area:tray` `area:usage`.
- Every ticket has **Acceptance criteria** — a ticket is not done until they are all met and a
  regression test exists (where testable).

---

## 3. Phase 0 — Hardening (v3.17.1 / v3.17.2)

### CCS-001 · Shell injection when resuming a session in a terminal
`security` · **P0** · M · `area:sessions`

**Problem.** `session_manager/terminal/mod.rs:318` `shell_escape` wraps values in double quotes and
only escapes `\` and `"` — `$()` and backticks still expand. The `cwd` comes from untrusted session
JSONL (`payload.cwd`). The resume command is built with `format!("claude --resume {session_id}")`
where `session_id` is parsed from file content and never validated
(`session_manager/providers/{claude.rs:251, codex.rs:414, gemini.rs:172, opencode.rs:152, grokbuild.rs:192}`).
`launch_custom` substitutes `{cwd}`/`{command}` unquoted into `sh -c`. Finally,
`commands/session_manager.rs:28` accepts an arbitrary `command` string over IPC, so any XSS in the
webview becomes arbitrary command execution. A malicious repo that plants a crafted session file is
enough to trigger it when the user clicks "Resume".

**Proposed fix.**
1. IPC takes `(provider_id, session_id, cwd?)` — **not** a command string. The backend builds the
   command from a per-provider template.
2. Validate `session_id` against `^[A-Za-z0-9._:-]{1,128}$`; reject otherwise.
3. Replace `shell_escape` with POSIX single-quote escaping (`'` → `'\''`); for AppleScript keep
   `escape_osascript` but feed it the already single-quoted string.
4. Prefer passing `cwd` as an argv / `--working-directory` flag over `cd … &&` where the terminal supports it.
5. Warp: write the temp launch script into the app cache dir (not the user's project dir), 0700,
   random name, removed on failure.

**Acceptance criteria.**
- [ ] Unit tests: cwd containing `$(touch /tmp/x)`, `` `id` ``, `'`, `"`, newline, spaces → resulting
      command line executes no subshell (assert on the produced string and on a real `sh -c` run in test).
- [ ] Session IDs failing validation produce a typed error and a UI toast; no launch.
- [ ] `commands/session_manager.rs` no longer exposes a free-form command parameter.
- [ ] No temp files left in project directories after success or failure.

---

### CCS-002 · Sandbox usage-script execution (rquickjs)
`security` · **P0** · M · `area:usage`

**Problem.** `usage_script.rs:34,115` creates `rquickjs::Runtime::new()` and evals user/deeplink JS
with **no interrupt handler, memory limit or stack limit**, inline in an `async fn` (no
`spawn_blocking`). `timeout_secs` only bounds the HTTP call. `while(1){}` permanently pins a tokio
worker; a few of them freeze the proxy. `build_script_with_vars` (`:401`) splices the API key into
JS **source text**, so a key containing `"` breaks the script or injects code.
`deeplink/provider.rs:246-266` auto-enables a script from a deep link (`enabled = !code.is_empty()`)
with a link-supplied `auto_query_interval`.

**Proposed fix.**
- `runtime.set_interrupt_handler` with a deadline (default 10 s, max 60 s);
  `set_memory_limit(32 MiB)`; `set_max_stack_size(1 MiB)`.
- Run the whole evaluation in `tokio::task::spawn_blocking`.
- Pass `apiKey`, `baseUrl`, etc. as JS globals / function args, never via string templating.
- Deep-link import: scripts are imported **disabled**; user must review and enable in the UI.
  Clamp `auto_query_interval` to ≥ 60 s.

**Acceptance criteria.**
- [ ] Tests: infinite loop terminates within deadline with a typed `ScriptTimeout` error;
      `new Array(1e9)` fails with `ScriptOOM`; deep recursion fails cleanly.
- [ ] Test: API key containing `"`, `\`, `${}` and newlines round-trips unchanged.
- [ ] Deep-link imported script shows as disabled with a "review script" CTA.

---

### CCS-003 · Env-conflict cleanup allows arbitrary file writes over IPC
`security` · **P0** · M · `area:providers`

**Problem.** `services/env_manager.rs:105-140,200-220` and `commands/env.rs:14,20`: the frontend
supplies `source_path` and backup path; the backend rewrites/appends to whatever file is named.
Delete ignores the reported line and removes **every** line assigning the variable; writes are
non-atomic and drop the trailing newline; restore appends `export K=V` unquoted; the backup JSON
(`:43-63`) stores secret values in plaintext with default permissions.

**Proposed fix.**
- Backend re-detects conflicts; IPC references a conflict by opaque ID returned from detection.
- Only allow edits to the known shell-rc allowlist (`~/.zshrc`, `~/.bashrc`, `~/.bash_profile`,
  `~/.profile`, `~/.config/fish/config.fish`, PowerShell profile) resolved on the backend.
- Remove only the exact detected line (verify content before removing).
- Atomic write (via CCS-004 helper), preserve trailing newline, shell-quote restored values.
- Backup file 0600; optionally store secret values in keyring (ties to CCS-304).

**Acceptance criteria.**
- [ ] IPC rejects paths not in the allowlist (test).
- [ ] Removing one of two `export FOO=` lines removes only the detected one (test).
- [ ] Restore of a value with spaces/quotes produces a valid, sourceable line (test runs `sh -n`).

---

### CCS-004 · Make `atomic_write` actually atomic, durable and private
`fix` · **P0** · S · `area:providers`

**Problem.** `config.rs:332-341` (Windows branch) does `fs::remove_file(path)` **before**
`fs::rename` — if the rename fails (AV/indexer lock) the user's live config is gone and only
`*.tmp.<ts>` remains. `std::fs::rename` on Windows already uses `MoveFileExW(REPLACE_EXISTING)`, so
the delete is unnecessary. The tmp file is only `flush()`ed, never `sync_all()`ed. Permissions are
copied only when the target exists (`:323-330`), so a **first** write of Codex `auth.json`
(`codex_config.rs:243`) lands as 0644 with an API key inside.

**Proposed fix.** Replace with `tempfile::NamedTempFile::new_in(parent)` → write → `sync_all` →
`persist(path)`; add `atomic_write_with_mode(path, data, 0o600)` and use it for every file containing
credentials (Claude `settings.json`, Codex `auth.json`, Gemini `.env`, OpenCode/OpenClaw/Hermes
configs, cc-switch `settings.json`). Fsync the parent dir on Unix.

**Acceptance criteria.**
- [ ] No `remove_file` before rename anywhere in the write path.
- [ ] Test: newly created credential file has mode 0600 on Unix.
- [ ] Test: simulated rename failure leaves the original file intact.
- [ ] `grep -rn "fs::write" src-tauri/src` shows no remaining writes of user config files outside the helper
      (claude_plugin.rs:83,117 converted).

---

### CCS-005 · Make cc-switch `settings.json` writes atomic; don't silently reset on parse error
`fix` · **P0** · S · `area:providers`

**Problem.** `settings.rs:664-700` truncates + writes in place; a crash mid-write loses current-provider
pointers and the WebDAV/S3 credentials. `settings.rs:640-660` treats a parse error as
`Self::default()`, and the next save overwrites the corrupt file with defaults — permanent loss.

**Fix.** Use `atomic_write_with_mode(…, 0o600)` (CCS-004). On parse error: rename to
`settings.json.corrupt-<ts>`, log, show a startup dialog offering restore from the latest backup.

**Acceptance criteria.**
- [ ] Test: corrupt settings file is preserved as `.corrupt-*` and an error surfaces to the UI.
- [ ] Test: settings file mode is 0600.

---

### CCS-006 · Predictable temp files containing API keys (terminal launch)
`security` · **P0** · S · `area:providers`

**Problem.** `commands/misc.rs:2719-2775` and `:3122` write
`temp_dir()/claude_{provider_id}_{pid}.json` (contains the API key) with `fs::write` — default mode,
follows symlinks, `provider_id` unsanitised; removed only by a shell `trap` when the terminal exits.
`:3343-3350` writes `cc_switch_{label}_{pid}.sh` the same way (symlink race in shared `/tmp`).

**Fix.** `tempfile::Builder::new().prefix("cc-switch-").rand_bytes(12).permissions(0o600)` in the
app's private cache dir; sanitise IDs; on app start, sweep stale `cc-switch-*` temp files older than 24 h.

**Acceptance criteria.**
- [ ] Temp files are 0600, randomly named, not in world-writable dirs on Unix.
- [ ] Startup sweep test.

---

### CCS-007 · Harden SQL import / sync restore against malicious SQL
`security` · **P0** · M · `area:db` `area:sync`

**Problem.** `database/backup.rs:111-122,166-177` only checks the header prefix and then runs
`temp_conn.execute_batch(sql_content)`. SQL arrives from user files **and from WebDAV/S3**.
`ATTACH DATABASE '/path/x' AS y; CREATE TABLE y.t …` writes arbitrary files; `load_extension` may be
reachable depending on build flags.

**Fix.** Install a `rusqlite` authorizer (`Connection::authorizer`) on the import connection that
denies `SQLITE_ATTACH`, `SQLITE_DETACH`, `SQLITE_PRAGMA` (except an allowlist), and function calls to
`load_extension`; also `conn.set_limit(SQLITE_LIMIT_ATTACHED, 0)`. Longer-term (P3) move sync to a
structured JSON format.

**Acceptance criteria.**
- [ ] Test: import containing `ATTACH DATABASE` fails with a clear error and creates no file.
- [ ] Test: legitimate exported dump from current version still imports.

---

### CCS-008 · Restore-from-backup migrates in place and skips live sync
`fix` · **P0** · S · `area:db`

**Problem.** `database/backup.rs:552-597` overwrites the main DB **before** `apply_schema_migrations`;
a backup from a newer app version leaves the main DB unusable (safety backup exists but isn't
auto-restored). Restore never calls `run_post_import_sync`, so live CLI configs stay stale (import
and WebDAV paths do call it).

**Fix.** Mirror `import_sql_string_inner`: restore into a temp DB → migrate → validate
`user_version <= supported` → swap → `run_post_import_sync`. On any error, auto-restore the safety backup.

**Acceptance criteria.**
- [ ] Test: restoring a backup with a newer `user_version` is rejected; main DB untouched.
- [ ] Test: after restore, live config of current provider matches DB.

---

### CCS-009 · Abort migration if pre-migration backup fails
`fix` · **P0** · S · `area:db`

**Problem.** `database/mod.rs:126-141` logs "Pre-migration backup failed, continuing migration".
`create_tables()` also runs before the backup, so the backup isn't pristine.

**Fix.** Take the backup before any DDL; if it fails, show a blocking dialog (retry / continue at
own risk / quit). Wire F4: "Restore pre-migration backup" button on the migration-error dialog
(`lib.rs:~1951`).

**Acceptance criteria.**
- [ ] Test: backup failure aborts migration (unless explicitly overridden).
- [ ] Backup file byte-equals the pre-start DB.

---

### CCS-010 · Skill ZIP download: zip-slip, size caps, temp-dir leaks
`security` · **P0** · S–M · `area:skills`

**Problem.** `services/skill.rs:2238-2312` uses `file.name()` instead of `enclosed_name()` (the
local-ZIP path at `:2697` does it right); buffers the whole response with no size cap (zip bomb);
extracts synchronously in an `async fn`; retrying the next branch extracts into the same partially
populated dir (`:2217-2230`); temp dir leaks on timeout/early `?` (`:1916-1937`); `copy_dir_recursive`
(`:2314`) follows symlinks.

**Fix.** One shared `safe_extract(zip, dest, limits)` used by both paths: `enclosed_name()`, max
entries (e.g. 5 000), max total uncompressed size (e.g. 200 MiB), max ratio; reject symlink entries;
`spawn_blocking`; fresh `TempDir` per attempt with RAII cleanup; `copy_dir_recursive` skips symlinks.

**Acceptance criteria.**
- [ ] Tests: `../evil` entry rejected; symlink entry rejected; bomb exceeding limits rejected;
      temp dir removed on every error path.

---

### CCS-011 · Remove token-returning IPC commands; stop logging secrets
`security` · **P0** · S · `area:auth` `area:proxy`

**Problem.**
- `commands/copilot.rs:156,166` (`copilot_get_token`, `copilot_get_token_for_account`) return raw
  OAuth tokens to the webview; the frontend never calls them (`src/lib/api/copilot.ts:121` is dead).
- `proxy/forwarder.rs:2083` logs the full upstream URL at **INFO**; Gemini passes `?key=` through
  (`proxy/gemini_url.rs:266`), so API keys land in log files.
- `forwarder.rs:2085` logs full request bodies at DEBUG; `handlers.rs:545,550,1113,1118` log full
  upstream bodies at ERROR.

**Fix.** Delete the two commands + dead TS wrapper. Add `proxy::redact::{redact_url, redact_headers,
truncate_body}` and route every URL/body log through it (query keys `key`, `api_key`, `token`,
`access_token`; headers `authorization`, `x-api-key`, `x-goog-api-key`, `cookie`). Bodies truncated
to 2 KB at ERROR.

**Acceptance criteria.**
- [ ] `rg 'log::(info|warn|error)!.*\{url\}'` returns only redacted call sites.
- [ ] Unit tests for redaction helpers.

---

### CCS-012 · Async deep-link import calls blocking `switch` on the runtime
`fix` · **P0** · S · `area:providers`

**Problem.** `commands/deeplink.rs:46-56` (async) → `deeplink/provider.rs:131-132` →
`services/provider/mod.rs:2534,2545` call `futures::executor::block_on`. The repo's own comment at
`commands/profile.rs:162-164` notes this panics on a runtime thread.

**Fix.** Wrap in `tokio::task::spawn_blocking` (short-term). Long-term handled by CCS-104.

**Acceptance criteria.**
- [ ] Integration test: deep-link import with `enabled=true` under a multi-thread tokio runtime
      completes without panic.

---

### CCS-013 · Linux AppImage autostart points at a transient mount path
`fix` · P1 · S · `area:tray`

**Problem.** `auto_launch.rs:21-29` registers `current_exe()`, which for AppImage is
`/tmp/.mount_XXXX/…` — gone after reboot.

**Fix.** If `$APPIMAGE` is set, register that path instead.

**Acceptance criteria.** [ ] Unit test with mocked env; manual verification on an AppImage build.

---

## 4. Phase 1 — Reliability (v3.18.0)

### 4.1 Proxy correctness

#### CCS-101 · Circuit-breaker HalfOpen permit leaks on client disconnect
`fix` · **P1** · S · `area:proxy`

**Problem.** `proxy/forwarder.rs:435-495`: the permit from `allow_provider_request` is released only
by explicit `record_*`/`release_permit_neutral` calls. If the client disconnects mid-forward, axum
drops the future → permit never released. `allow_half_open_probe`
(`proxy/circuit_breaker.rs:313`, limit 1) then rejects forever; `transition_to_half_open` only resets
the counter when coming from Open → provider stuck in HalfOpen until restart.

**Fix.** RAII `HalfOpenPermit` guard: `Drop` → `release_permit_neutral`; `record_result(self, …)`
consumes and disarms it.

**Acceptance criteria.**
- [ ] Test: acquire permit, drop future without recording → breaker accepts the next probe.

#### CCS-102 · Mid-stream failures are recorded as success
`fix` · **P1** · M · `area:proxy`

**Problem.** Success is recorded when response headers arrive (`forwarder.rs:495`,
`record_success_result` at `:241`). No `record_result` call exists in `response_processor.rs` or any
`streaming_*.rs`. Upstream SSE `error` events, idle timeouts and truncated streams all count as success,
so the breaker never trips for providers that fail mid-stream (the most common real-world failure).

**Fix.** Defer the breaker outcome for streaming responses: the stream wrapper (extend
`SseUsageFinishGuard`) reports `Success | Failure(kind)` to the router when the stream ends; headers-OK
only releases the "connect" phase. Non-streaming unchanged.

**Acceptance criteria.**
- [ ] Tests with a mock upstream: SSE `error` event, idle timeout, and truncated stream each increment
      `failed_requests`; a clean `[DONE]`/`message_stop` records success exactly once.

#### CCS-103 · Circuit-breaker state machine: single lock, rolling window, defaults, eviction
`fix` · P1 · M · `area:proxy`

**Problems.**
1. `circuit_breaker.rs:358-362` writes `state` and `last_opened_at` under separate locks; readers
   (`:131-152`, `:163-168`) can see new `Open` + stale timestamp → immediate HalfOpen.
2. In-flight results that finish during HalfOpen with `used_half_open_permit=false` count toward
   `success_threshold` (`:209-221`).
3. Error rate is lifetime (`total_requests`/`failed_requests` reset only in `transition_to_closed`,
   `:378-385`) → long-lived healthy providers never trip on error rate.
4. Default failure threshold is `5` in `provider_router.rs:137` but `4` in `circuit_breaker.rs:68`;
   `CircuitBreakerConfig` built twice (`From<&AppProxyConfig>` and by hand at `provider_router.rs:255`).
5. Breakers are never evicted when a provider is deleted.

**Fix.** `Mutex<Inner { state, opened_at, generation, window: RingBuffer<Outcome> }>`; results carry
the `generation` they started in and are ignored if stale; rolling window (e.g. last 50 requests or
60 s); single `CircuitBreakerConfig::from(&AppProxyConfig)`; evict on provider delete.

**Acceptance criteria.**
- [ ] Loom or stress test for concurrent transitions.
- [ ] Test: 1 000 successes then 10/20 failures trips the error-rate threshold.
- [ ] Test: stale in-flight success after re-open does not close the breaker.

#### CCS-104 · Single-surviving provider bypasses the breaker
`fix` · P1 · S · `area:proxy`

**Problem.** `forwarder.rs:412` `bypass_circuit_breaker = providers.len() == 1` is evaluated **after**
`select_providers` filters out open breakers (`provider_router.rs:55-61`). With failover enabled and all
but one provider open, the survivor (possibly HalfOpen) gets unlimited traffic.

**Fix.** Bypass only when failover is disabled (single configured provider), not when the filtered list has one entry.

**Acceptance criteria.** [ ] Test covering failover-on with N−1 open breakers.

#### CCS-105 · Lock held across DB await in provider router; DB on tokio workers
`fix` · P1 · M · `area:proxy` `area:db`

**Problem.** `provider_router.rs:243-263` holds `circuit_breakers.write()` while awaiting
`get_proxy_config_for_app`, serialising routing across all apps. The DB is a
`std::sync::Mutex<Connection>` (`database/mod.rs:80`) with no WAL; each proxied request does ≥ 3
synchronous DB reads on tokio workers and the proxy has zero `spawn_blocking`.

**Fix.** Build breaker outside the lock (double-checked insert); cache per-app proxy config in an
`ArcSwap` invalidated on settings change; move per-request DB writes (usage logging, breaker
persistence) to a bounded mpsc → dedicated writer thread; enable WAL + `busy_timeout`.

**Acceptance criteria.**
- [ ] Load test (e.g. 200 concurrent streaming requests against a mock) shows no head-of-line blocking
      across apps; p99 routing overhead < 5 ms.
- [ ] `PRAGMA journal_mode` = `wal` after startup.

#### CCS-106 · SSE: tail event lost without trailing blank line; truncated Chat streams look clean
`fix` · **P1** · S · `area:proxy`

**Problem.** `streaming.rs:177-645`, `streaming_codex_chat.rs:738+`, `streaming_gemini.rs:262+`, and
the usage collector `response_processor.rs:743` don't flush the buffer at EOF — a final usage /
finish chunk without `\n\n` is dropped (`streaming_codex_anthropic.rs:722` and
`streaming_responses.rs:368` do flush). In `streaming.rs:649-669`, an upstream that ends with no
`finish_reason` and no `[DONE]` produces no `message_delta`/`message_stop`/error and leaves blocks
open. `streaming.rs:190` parses each `data:` line separately while others join multi-line data.

**Fix (short-term, before CCS-202).** Add EOF flush to the four modules; emit an Anthropic `error`
event (`overloaded_error`/`api_error`) + close blocks on truncation; join multi-line `data:`.

**Acceptance criteria.**
- [ ] Per-module tests: stream ending without delimiter; stream ending without finish/DONE; multi-line data.

#### CCS-107 · SSE buffer has no size cap
`fix` · P1 · S · `area:proxy`

**Problem.** `proxy/sse.rs:9` / `take_sse_block`: an upstream that never sends a delimiter grows the
buffer without bound; `SseUsageCollector::push` (`response_processor.rs:398`) retains every event when
the stream filter is `None`.

**Fix.** 8 MiB per-event cap → fail stream with an error event; collector keeps only usage-bearing events.

**Acceptance criteria.** [ ] Test feeding 16 MiB without delimiter terminates with error, memory bounded.

#### CCS-108 · Proxy server: per-request header casing, graceful shutdown, header timeout
`fix` · P1 · M · `area:proxy`

**Problem.** `proxy/server.rs:158-180` peeks the first 8 KB of the TCP stream once per connection and
reuses `OriginalHeaderCases` for every keep-alive request. `server.rs:204` stop only breaks the accept
loop; connection tasks keep running. No `header_read_timeout` on `http1::Builder`.

**Fix.** Capture header case per request (hyper's `preserve_header_case` + per-request extension);
connection tracker (`tokio_util::task::TaskTracker` + `CancellationToken`) drained with a 10 s deadline on stop;
`header_read_timeout(30s)`.

**Acceptance criteria.**
- [ ] Test: two keep-alive requests with different header casing both forwarded with their own casing.
- [ ] Test: stop returns only after in-flight connections finish or deadline elapses.

#### CCS-109 · Failover switch dedup key leaks on panic/cancel
`fix` · P2 · S · `area:proxy`

`failover_switch.rs:50-69` cleans the `try_switch` key after an await, not via a guard → a cancelled
task blocks switching to that provider forever. Fix with a drop guard. **AC:** cancellation test.

#### CCS-110 · Cache injector marks empty system text block
`fix` · P2 · S · `area:proxy`

`cache_injector.rs:47-58` converts `system: ""` into a text block with `cache_control`; Anthropic
rejects `cache_control` on empty text. Skip empty blocks. **AC:** unit test.

#### CCS-111 · Remove proxy dead code
`refactor` · P2 · S · `area:proxy`

`response_handler.rs` (`StreamHandler`, `NonStreamHandler`, `ResponseDispatcher` — all
`#[allow(dead_code)]`), `health.rs` placeholder (until CCS-307), unused `_streaming_idle_timeout`
(`forwarder.rs:210`). **AC:** `rg 'allow\(dead_code\)' src-tauri/src/proxy` count reduced; build green.

### 4.2 Async hygiene & config integrity

#### CCS-112 · Eliminate blocking calls on the main thread and tokio workers
`fix` · **P1** · M · `area:usage` `area:tray`

**Problem.**
- `commands/usage.rs:279` `sync_session_usage` is a **sync** `#[tauri::command]` → runs on the main
  thread → UI freezes during full rescans.
- Session-usage loop (`lib.rs:1093-1140`) does sync FS + SQLite scans every 60 s inside `async_runtime::spawn`.
- `services/subscription.rs:131,497,801` `std::process::Command` (`security`) inside async.
- `tray.rs:534-561,675,712` `futures::executor::block_on` on tokio futures while building the menu.
- 39 `block_on` sites total (`rg 'executor::block_on' src-tauri/src`).

**Fix.** Make commands `async` + `spawn_blocking`; `tokio::process::Command`; tray actions spawn async
tasks and refresh the menu on completion. Add clippy lints `await_holding_lock`,
`await_holding_refcell_ref`, and a CI grep gate that fails on new `executor::block_on`.

**Acceptance criteria.**
- [ ] `block_on` count ≤ 5, each with a justification comment.
- [ ] Manual: UI stays responsive (no beachball) during a full session-usage rescan of 5 000 files.

#### CCS-113 · Provider switch commits DB/settings before live write (no rollback)
`fix` · **P1** · M · `area:providers`

**Problem.** `services/provider/mod.rs:2672-2680` sets current provider in settings.json and DB, then
`write_live_with_common_config(...)?`. If the live write fails, the UI shows the new provider while the
CLI still uses the old one. OMO path (`:2614-2617`) ignores the delete result (`let _ =`).

**Fix.** Two-phase switch: snapshot live file(s) → write live → commit pointers; on commit failure,
restore snapshot. Surface OMO delete errors.

**Acceptance criteria.**
- [ ] Test: injected live-write failure leaves DB pointer, settings pointer and live file unchanged.

#### CCS-114 · Post-import sync constructs a second `ProxyService`
`fix` · P1 · S · `area:sync`

`commands/sync_support.rs:10-14` + `store.rs:14-21`: `AppState::new(db)` builds a fresh `ProxyService`
(new `switch_locks`, `server: None`) → locking and takeover detection bypass the real instance,
`is_running()` always false. Pass the real `AppState` (`Arc` clone). **AC:** test that takeover state
is respected during post-import sync.

#### CCS-115 · One broken app aborts full re-sync
`fix` · P1 · S · `area:providers`

`services/provider/live.rs:1278-1305` uses `?` inside the per-app loop — after a cloud download has
replaced the DB, one corrupt live file prevents other apps, MCP and skills from syncing. Collect
per-app errors (like the MCP path) and return a `SyncReport`. **AC:** test with one corrupt app config.

#### CCS-116 · Lost updates on files co-written by other CLIs
`fix` · P1 · M · `area:mcp` `area:sessions`

`claude_mcp.rs:197-269` does an unlocked read-modify-write of `~/.claude.json` (Claude Code writes it
constantly); `claude_plugin.rs:83,117` uses plain `fs::write`; `codex_history_migration.rs` rewrites
JSONL while Codex may be appending.

**Fix.** Atomic write (CCS-004) + re-read-and-merge immediately before write + mtime/size compare
(retry up to 3×); history migration skips files modified within the last 60 s.

**Acceptance criteria.** [ ] Test: concurrent external modification between read and write is preserved.

#### CCS-117 · Session scans: symlink loops, unbounded depth, full re-reads
`fix` · P1 · S · `area:sessions` `area:usage`

`session_manager/providers/claude.rs:268`, `codex.rs:504`, `services/session_usage.rs:124-160`
recurse with `path.is_dir()` (follows symlinks, no depth guard → stack overflow on loops). Incremental
usage sync re-reads changed files from byte 0 (`session_usage.rs:203-213`).

**Fix.** `walkdir` with `follow_links(false)`, `max_depth(8)`; persist byte offset + inode/size and seek.

**Acceptance criteria.** [ ] Test with a symlink loop; [ ] benchmark: appending one line to a 50 MB JSONL re-reads < 1 KB.

#### CCS-118 · Sync upload: detect remote changes (ETag) before overwrite
`fix` · **P1** · M · `area:sync`

**Problem.** `services/webdav_sync.rs:64-106`, `s3_sync.rs:~60-90`, auto-upload
`webdav_auto_sync.rs:106-136`: `last_remote_etag` / `last_remote_manifest_hash` are **written but
never read** (verified: only assignments in `s3_sync.rs:179`, `webdav_sync.rs:202`). Auto-sync on every
DB change blindly overwrites newer remote data from another device. Upload order db → skills →
manifest means concurrent uploaders leave mixed artifacts.

**Fix.**
1. Before upload: HEAD manifest; if ETag ≠ `last_remote_etag` → **conflict**, pause auto-sync, notify UI.
2. Conditional PUT (`If-Match` on WebDAV, `If-Match` precondition on S3 where supported).
3. Upload artifacts under `snapshots/<uuid>/`, then swap `manifest.json` last (manifest points at snapshot).
4. Keep last N=5 snapshots remotely (feeds CCS-302).

**Acceptance criteria.**
- [ ] Mock WebDAV/S3 server tests: concurrent uploads from two "devices" → exactly one wins, the
      other gets `SyncConflict`; remote is never in a mixed state.

#### CCS-119 · Minor backend robustness batch
`fix` · P2 · S · `area:sync` `area:db`

- `services/s3.rs:145-147,226,380`: `.parse().unwrap()` on header values from user input → panic on non-ASCII. Return error.
- `codex_config.rs:248-253`: rollback errors dropped with `let _ =` → log + surface.
- `database/schema.rs:337-396`: ~12 migration statements `let _ = conn.execute` → only ignore
  "duplicate column" errors explicitly.
- `codex_state_db.rs:18` hard-codes `state_5.sqlite` → glob `state_*.sqlite`, pick highest.

**AC:** each item has a test or is covered by an existing one.

### 4.3 Frontend reliability

#### CCS-120 · Edit dialog: late live-config load wipes user edits
`fix` · **P1** · S · `area:frontend`

`components/providers/EditProviderDialog.tsx:45-178` + `ProviderForm.tsx:649-651`: the form renders
with DB config, then async `liveSettings` arrives → `initialData` changes → `form.reset()` discards
typing; saving before load overwrites live with DB data. `providersApi.getCurrent` rejection is
unhandled (`try/finally`, `:101`).

**Fix.** Render skeleton until `hasLoadedLive`; reset only on first load; add `catch` + toast.
**AC:** RTL test: type before live resolves → edits retained / form disabled until loaded.

#### CCS-121 · Deduplicate `useProxyStatus` and centralise query keys
`fix` · P1 · S→M · `area:frontend`

Two hooks share `["proxyStatus"]` with different polling (`hooks/useProxyStatus.ts:19-31` 2 s,
`lib/query/proxy.ts:12-18` 5 s always) → constant polling when proxy stopped. Add/delete provider
mutations (`lib/query/mutations.ts:15-110,197-230`) don't invalidate `["failoverQueue"]` /
`["availableProvidersForFailover"]`. `"providers"` appears as a literal 23×, `"skills"` 21×.

**Fix.** Single `queryKeys` factory (`lib/query/keys.ts`) + `invalidateProviderScope(appId)` helper;
one `useProxyStatus`. **AC:** no raw string query keys (lint rule / grep gate); failover lists refresh after add/delete.

#### CCS-122 · Device-code OAuth polling overlaps and ignores `slow_down`
`fix` · P1 · S · `area:frontend` `area:auth`

`components/providers/forms/hooks/useManagedAuth.ts:116-121`: async poll on `setInterval` overlaps
slow requests; `slow_down` swallowed (RFC 8628 §3.5 requires +5 s); timeout message hard-coded English.
**Fix.** Recursive `setTimeout`, honour `slow_down`, i18n message. **AC:** fake-timer test.

#### CCS-123 · Unsaved-changes guard + proper dialog stack
`fix` · P1 · M · `area:frontend`

`components/common/FullScreenPanel.tsx:60-84` and `App.tsx:600-621` both register `keydown` on
`window`, so `stopPropagation` is ineffective; App relies on `document.body.style.overflow === "hidden"`.
Escape closes edit panels with unsaved changes; no dirty-guard on provider/MCP/prompt/WebDAV forms.
`FullScreenPanel` has no `role="dialog"`, `aria-modal`, focus trap or focus restore.

**Fix.** Rebuild `FullScreenPanel` on Radix Dialog (handles stack, focus, a11y); `useDirtyGuard(form)`
prompting on close/Escape/navigation. **AC:** tests for nested-panel Escape and dirty prompt.

#### CCS-124 · Provider form validation holes
`fix` · P2 · S · `area:frontend`

Empty name is a confirmable "soft issue" (`ProviderForm.tsx:1031-1038`); `settingsConfig` passes
`null`/`[]`/`1` (`lib/schemas/provider.ts:39` only `JSON.parse`s). Require name; `z.record` after parse.
**AC:** schema unit tests.

#### CCS-125 · Deep-link dialog race and listener churn
`fix` · P2 · S · `area:frontend`

`DeepLinkImportDialog.tsx:51-98`: async `mergeDeeplinkConfig` can resolve after a newer request and
overwrite it; listener re-subscribes on every language change (`[t]` dep). Request-sequence token + `t` in ref.
**AC:** test with two rapid events.

#### CCS-126 · Consistent clipboard + env-conflict banner accumulation
`fix` · P3 · S · `area:frontend`

`SessionManagerPage.tsx:396`, `AboutSection.tsx:505`, `ProxyPanel.tsx:333` use `navigator.clipboard`
(fails in Linux webview) → use `lib/clipboard.ts#copyText`. Env-conflict banner (`App.tsx:560-575`)
accumulates conflicts across app switches and never clears → scope per app.

#### CCS-127 · Accessibility pass
`fix` · P2 · M · `area:frontend`

38/98 `size="icon"` buttons lack `aria-label`/`title` (e.g. `App.tsx:1157`,
`UniversalProviderFormModal.tsx:436`, `OpenCodeFormFields.tsx:780/893/1030/1115`,
`ClaudeFormFields.tsx:446`, `BasicFormFields.tsx:89`); 6 clickable `div`/`span` without role/keyboard
(`EndpointSpeedTest.tsx:569`, `OmoFormFields.tsx:1090`, `ProviderAdvancedConfig.tsx:59`,
`UsageDateRangePicker.tsx:259`, `DailyMemoryPanel.tsx:474,523`).
**AC:** `eslint-plugin-jsx-a11y` (CCS-131) passes with zero errors.

### 4.4 i18n

#### CCS-128 · i18n key parity and Chinese-fallback cleanup
`fix` · **P1** · M · `area:i18n`

Measured (union = 2 585 keys; locales zh, zh-TW, en, ja):
- zh-TW missing **30** keys (all `settings.*` tool install/update); en/zh/ja missing 2
  (`settings.oneClickInstall`, `providerForm.partnerPromotion.aicoding`).
- **10 keys used in code exist in no locale** (`App.tsx:757`, `GrokBuildProviderForm.tsx:304`,
  `ProviderForm.tsx:1071`, `useCodexCommonConfig.ts:324`, `ClaudeDesktopRouteToggle.tsx:45`,
  `FailoverToggle.tsx:46`, `RequestDetailPanel.tsx:289`, `useProviderActions.ts:218`,
  `useProxyStatus.ts:72,84`) — en/ja users see Chinese `defaultValue`s.
- **696** lines use Chinese `defaultValue`/fallbacks; **241** lines of hard-coded Chinese with no i18n
  (incl. all zod validation messages `lib/schemas/common.ts:9-95`, `lib/schemas/provider.ts:8-44`,
  `main.tsx:53`, `DatabaseUpgrade.tsx:152,205`, `ProviderList.tsx:308-340`,
  `HealthStatusIndicator.tsx:16-28`, `ProviderHealthBadge.tsx:27-46`).
- Untranslated (identical to en, >12 chars): ja 51, zh 46, zh-TW 44.

**Fix.** Add missing keys; remove Chinese `defaultValue`s (keys must exist); schemas take `t`;
i18next `missingKeyHandler` in dev; CI script `scripts/check-i18n.mjs` (parity + used-keys-exist).

**Acceptance criteria.**
- [ ] CI fails on missing keys in any locale or used-but-undefined keys.
- [ ] Zero Chinese literals outside locale files (grep gate with allowlist for preset names).

#### CCS-129 · Structured error codes instead of matching Chinese strings
`refactor` · P1 · M · `area:frontend` `area:providers`

`src/utils/errorUtils.ts:53-64` does `msg.includes("MCP 服务器 ID 不能为空")`. Backend `AppError`
should serialise as `{ code: "mcp.id_empty", params: {…}, message }`; frontend maps `code` → i18n key.
Also unblocks localised backend errors. **AC:** `errorUtils` has no CJK literals; contract test per code.

### 4.5 CI & tooling

#### CCS-130 · CI hardening batch
`ci` · **P1** · S · `area:ci`

- `cargo clippy --all-targets --all-features -- -D warnings` (currently misses test code).
- Add `cargo-deny` (advisories, licenses, bans, sources) with `deny.toml`; `pnpm audit --prod` (warn).
- Add `pnpm build:renderer` step (catches Vite-only errors that `tsc` misses).
- `release.yml`: `needs:` a CI job (or `workflow_run` on CI success) — releases currently don't gate on tests.
- Pin third-party actions by commit SHA; enable Dependabot for `cargo`, `npm`, `github-actions`.
- Coverage: `cargo llvm-cov` + `vitest --coverage` uploaded as artifacts (no threshold yet).

**AC:** all jobs green on `main`; a PR that introduces a RustSec advisory fails CI.

#### CCS-131 · Introduce ESLint (react-hooks, jsx-a11y, no-raw-invoke)
`ci` · **P1** · M · `area:frontend` `area:ci`

No ESLint config exists, so nothing enforces `react-hooks/exhaustive-deps` (root cause of several
frontend bugs). Add flat config with `@typescript-eslint`, `react-hooks`, `jsx-a11y`, and a
`no-restricted-imports` rule banning `@tauri-apps/api/core#invoke` outside `src/lib/api/**`.
Land with existing violations baselined (warn), flip to error per directory.

**AC:** `pnpm lint` in CI; `react-hooks/rules-of-hooks` = error from day one.

#### CCS-132 · Thin-coverage test backfill (P0/P1 areas)
`test` · P1 · L · multiple

Backend modules with no tests: `opencode_config.rs`, `database/migration.rs`,
`commands/import_export.rs`, `services/provider/endpoints.rs`, `services/provider/gemini_auth.rs`,
`proxy/{failover_switch,server,switch_lock,error,handler_config}.rs`, `proxy/providers/{adapter,codex_chat_common}.rs`,
`balance.rs`, `lightweight.rs`, `linux_fix.rs`, DAO `failover/mcp/prompts/settings/skills/stream_check/universal_providers`.
Frontend with no tests: `UsageScriptModal` (1.6k lines), `DeepLinkImportDialog`, `DatabaseUpgrade`,
`useManagedAuth`, Copilot/Codex OAuth sections, `EndpointSpeedTest`, failover/circuit-breaker panels,
Codex/Gemini/Hermes/OpenClaw/Omo form fields, all of `src/lib/api`.

**Split into sub-tickets per module; AC per sub-ticket: happy path + top 2 error paths.**

#### CCS-133 · Schema migration ladder fixtures
`test` · P1 · M · `area:db`

Only v12→13, 13→14, 14→15 have tests (`database/schema.rs:2911-3002`). Add fixture DBs for v1–v11
(generated from tagged releases) under `src-tauri/tests/fixtures/db/` and a test migrating each to
latest + asserting invariants. **AC:** test matrix passes; new migrations require a fixture.

#### CCS-134 · End-to-end proxy harness with mock upstreams
`test` · **P1** · M · `area:proxy`

No test exercises handler → forwarder → transform → stream. Build `tests/proxy_e2e.rs` with an
in-process axum mock upstream per protocol (Anthropic, Responses, Chat, Gemini) supporting scripted
SSE (delays, errors, truncation, missing delimiters). Required by CCS-101/102/106 and the P2 codec
refactor (golden transcripts).

**AC:** ≥ 1 scenario per bridge direction; runs in < 30 s in CI.

---

## 5. Phase 2 — Architecture (v3.19.0)

> Rule for this phase: **golden/snapshot tests land first, code moves second**, in separate PRs.

### CCS-201 · `ProtocolCodec` — canonical message/usage model for protocol bridges
`refactor` · **P1** · L · `area:proxy`

**Problem.** Near-duplicate mappers across transform/streaming modules:
- tool choice: `map_tool_choice` (gemini), `map_tool_choice_to_anthropic`, `_to_chat`,
  `_to_responses`, `responses_tool_choice_to_chat`
- stop/finish: `map_stop_reason` (`streaming.rs`), `map_finish_reason` ×2
  (`streaming_gemini.rs`, `transform_gemini.rs`), `map_responses_stop_reason`,
  `map_anthropic_stop_reason_to_status`, `response_status_from_finish_reason`
- usage: `build_anthropic_usage`, `…_from_responses`, `…_json`, `chat_usage_to_responses_usage`,
  `build_responses_usage_from_anthropic`, `merge_usage`
- cache tokens: `extract_cache_read/write_tokens` (`streaming.rs:675`) vs
  `openai_cache_read/write_tokens` (`usage/parser.rs:12`) — the drift behind repeated
  `fix(usage)`/`fix(cache)` commits.

**Design.**
```rust
// proxy/codec/mod.rs
pub struct CanonicalRequest { model, system: Vec<Block>, messages: Vec<Message>, tools, tool_choice, sampling, reasoning, cache_hints, extras: Map }
pub struct CanonicalUsage { input, output, cache_read, cache_write_5m, cache_write_1h, reasoning }
pub enum CanonicalStreamEvent { MessageStart{..}, BlockStart{..}, Delta{..}, BlockStop, Usage(CanonicalUsage), Stop(StopReason), Error(ErrorKind) }

pub trait ProtocolCodec {
    fn decode_request(&self, v: Value) -> Result<CanonicalRequest>;
    fn encode_request(&self, r: &CanonicalRequest, target: &TargetCaps) -> Result<Value>;
    fn decode_stream(&self) -> Box<dyn StreamDecoder>;   // upstream SSE → canonical events
    fn encode_stream(&self) -> Box<dyn StreamEncoder>;   // canonical events → client SSE
    fn decode_response(&self, v: Value) -> Result<CanonicalResponse>;
    fn encode_response(&self, r: &CanonicalResponse) -> Result<Value>;
}
```
Implementations: `AnthropicCodec`, `ResponsesCodec`, `ChatCodec`, `GeminiCodec`. Bridges become
`client_codec ∘ upstream_codec`. Non-stream aggregation = run the stream decoder + collector
(eliminates the three bespoke aggregators: `handlers.rs:1814` `responses_sse_to_response_value`,
`handlers.rs:2022` `chat_sse_to_response_value`, `transform_codex_anthropic.rs:1259`
`anthropic_sse_to_message_value`).

**Migration plan.** (1) Golden tests: record request/response/SSE fixtures for every bridge
direction from current code (CCS-134). (2) Introduce codec + canonical types alongside. (3) Port one
direction per PR behind a feature flag (`proxy.codec_v2`), compare outputs in tests. (4) Delete old modules.

**Acceptance criteria.**
- [ ] All golden fixtures byte-equal (modulo documented, intentional fixes).
- [ ] One usage extractor for cache read/write tokens used by both proxy & usage logger.
- [ ] `transform_*.rs` + `streaming_*.rs` LOC reduced ≥ 35 %.

### CCS-202 · Shared `SseDecoder`
`refactor` · P1 · M · `area:proxy` · blocks CCS-201

Replace the 7 reimplementations of buffer + `append_utf8_safe` + `take_sse_block` + event loop
(`streaming.rs:177`, `streaming_codex_chat.rs:741`, `streaming_gemini.rs:264`,
`streaming_responses.rs:333`, `streaming_codex_anthropic.rs:684`, `response_processor.rs:743`,
`codex_chat_history.rs`) with `SseDecoder: Stream<Item = Result<SseEvent>>` handling UTF-8 boundaries,
CRLF, multi-line `data:`, comments, EOF flush and size cap (subsumes CCS-106/107).

**AC:** property tests (random chunk splits of valid SSE produce identical events); all streaming modules use it.

### CCS-203 · Split `forwarder.rs` (4.8k lines)
`refactor` · P1 · M–L · `area:proxy`

`forward()` ≈ 1 120 lines (`:1114`), `forward_with_retry_inner` ≈ 728 (`:386`). The success block
(record result, update `current_providers`, status, spawn `try_switch`, recompute `success_rate`) is
copied ~5×; `success_rate =` appears 9× (`:530,633,692,781,844,870,942,992,1054`).

**Target layout.**
```
proxy/forward/
  mod.rs            // Forwarder::forward (orchestration only, < 300 lines)
  attempt.rs        // single upstream attempt
  outcome.rs        // on_attempt_success / on_attempt_failure (single source)
  retry_policy.rs   // RetryPolicy trait: ThinkingRectifier, BudgetRectifier, MediaFallback, Failover
  request_build.rs  // URL, headers, body filtering, redaction-aware logging
```
**AC:** no file > 1 000 lines; `success_rate` computed in one place; e2e harness green.

### CCS-204 · `AppAdapter` trait for the 7 client apps
`refactor` · **P1** · L · `area:providers`

**Problem.** Per-app `match app_type` dispatch repeated in `services/provider/live.rs:182,491,561,618,1017,1310,1458`
and `services/provider/mod.rs:3072-3310`; each `*_config.rs` exposes the same roles under different names
(`get_codex_config_dir`/`get_gemini_dir`/`get_opencode_dir`…, `read_codex_live_settings`/`read_gemini_env`/…,
`write_codex_live_for_provider`/`write_gemini_env_atomic`/…, `validate_config_toml` in both codex and grok, etc.).
Live-file backups are inconsistent: Hermes (`hermes_config.rs:363-410`) and OpenClaw
(`openclaw_config.rs:355-361`) have their own; Claude/Codex/Gemini/OpenCode have none.

**Design.**
```rust
pub enum LiveMode { Exclusive, Additive }
pub trait AppAdapter: Send + Sync {
    fn app(&self) -> AppType;
    fn paths(&self) -> AppPaths;                 // config dir, live files, backup dir
    fn mode(&self) -> LiveMode;
    fn read_live(&self) -> Result<LiveSnapshot>;
    fn write_live(&self, p: &Provider, common: Option<&CommonConfig>) -> Result<()>;
    fn remove_from_live(&self, id: &str) -> Result<()>;           // Additive only
    fn extract_common_config(&self, live: &LiveSnapshot) -> Result<CommonConfig>;
    fn strip_common_config(&self, cfg: &mut Value) -> Result<()>;
    fn credentials(&self, p: &Provider) -> Credentials;           // api key, base url
    fn apply_takeover(&self, cfg: &mut Value, proxy: &ProxyEndpoint) -> Result<()>;
    fn detect_takeover(&self, live: &LiveSnapshot) -> bool;
    fn mcp_projection(&self) -> Option<&dyn McpProjection>;
    fn validate(&self, cfg: &Value) -> Result<()>;
}
```
Shared `backup_before_write` (rotating, last 5) applied uniformly by the registry, not per adapter.

**Migration plan.** One app per PR (start with Gemini — smallest), keeping old free functions as thin
shims until all callers move. `services/proxy.rs` (7.2k lines) takeover/restore per app moves into
`apply_takeover`/`detect_takeover` (see CCS-205).

**AC:** `live.rs` and `services/provider/mod.rs` contain no `match app_type` for live IO; every app
gets rotating pre-write backups; existing integration tests green.

### CCS-205 · Split `services/proxy.rs` (7.2k lines) with typed errors
`refactor` · P1 · L · `area:proxy` · depends on CCS-204

Live-config backup, takeover, restore and hot-switch for 7 apps in one file with `String` errors.
Move per-app logic into `AppAdapter`; keep `ProxyService` as lifecycle orchestration; introduce
`ProxyServiceError` (thiserror). **AC:** file < 1 500 lines; no `Result<_, String>` in the module.

### CCS-206 · Split `commands/misc.rs` (5.4k lines) and unify terminal launchers
`refactor` · P1 · M · `area:providers` `area:sessions`

`commands/misc.rs:114-2600` = tool discovery/version probe/WSL/npm/brew/pypi/upgrade synthesis;
`:2602-3520` = terminal launchers (15 `allow(dead_code)`). `session_manager/terminal/mod.rs` is a
second, macOS-only launcher implementation; Warp URL code duplicated (`:230`).

**Target.** `services/tool_lifecycle/{discovery,versions,install}.rs`; one
`services/terminal/` with `trait TerminalLauncher { fn id(); fn available(); fn launch(&LaunchSpec) }`
and impls for Terminal.app, iTerm2, Warp, kitty, WezTerm/Kaku, Ghostty, gnome-terminal, konsole,
xfce4-terminal, alacritty, Windows Terminal, PowerShell, cmd. Both the provider-launch and session-resume
features consume it. Builds on the escaping rules of CCS-001.

**AC:** `commands/misc.rs` < 800 lines (thin command wrappers); one launcher implementation; launcher unit tests per platform (cfg-gated).

### CCS-207 · `lib.rs` bootstrap module
`refactor` · P2 · M · `area:providers`

`lib.rs:318-1200` `setup` closure ≈ 880 lines (logging, DB init, migration dialogs, nine import/seed
steps, deep links, tray, managers, proxy recovery, WebKit flags). Move to `bootstrap/` with ordered,
individually testable steps: `fn run(app) -> Result<()>` calling `steps::{logging, database, migrations, imports, deeplink, tray, proxy_recovery, platform_fixes}`.
Each step reports timing (feeds startup-time telemetry in logs).

**AC:** `setup` closure < 60 lines; per-step timing logged at startup.

### CCS-208 · Split `services/provider/mod.rs` (4k lines)
`refactor` · P2 · M · `area:providers`

1 840 lines of inline tests at the top (`:118-1958`); common-config extraction (`:3072-3310`);
validation/credential extraction (`:3428-3858`); universal providers (`:3858+`). Split into
`tests.rs`, `common_config.rs` (folded into `AppAdapter` where per-app), `validation.rs`, `universal.rs`.

### CCS-209 · Split `services/skill.rs` (3.1k lines) and OAuth stores
`refactor` · P2 · M · `area:skills` `area:auth`

`skill.rs` → `skill/{download, extract, sync, backup, discovery}.rs` with RAII temp guards (builds on CCS-010).
`copilot_auth.rs` (2.1k) and `codex_oauth_auth.rs` duplicate `write_store_atomic`, migration, file
layout → shared `auth/token_store.rs` (`SecureTokenStore` trait; file impl now, keyring impl in CCS-304).

### CCS-210 · `SessionProvider` trait + registry
`refactor` · P1 · M · `area:sessions`

Hand-written fan-out over 7 providers (`session_manager/mod.rs:58-93`), string dispatch in
`load_messages`, `collect_jsonl_files` duplicated; a panicking scan thread silently yields an empty
list (`unwrap_or_default`). Implement PRD §6.1:

```rust
pub trait SessionProvider: Send + Sync {
    fn id(&self) -> &'static str;
    fn roots(&self, overrides: &PathOverrides) -> Vec<PathBuf>;
    fn scan(&self, since: Option<SystemTime>) -> Result<Vec<SessionMeta>>;
    fn load_messages(&self, meta: &SessionMeta, page: Page) -> Result<MessagePage>;
    fn resume_spec(&self, meta: &SessionMeta) -> Option<ResumeSpec>;  // validated id + cwd
}
```
Scan returns `Vec<ProviderScanResult { provider, sessions, error: Option<String> }>` so the UI shows
per-provider errors (PRD §8.2). **AC:** adding a provider requires one file + one registry line.

### CCS-211 · Pricing data out of `schema.rs`
`refactor` · P2 · M · `area:usage` `area:db`

`database/schema.rs:1516-2745`: ~83 seeded models + ~350 lines of `repair_current_model_pricing`
hard-coding old→new tuples. Move to `resources/pricing.json` (`{ seed_version, models: [...] }`)
loaded via `include_str!`; repairs become a declarative diff keyed by `seed_version`; user-edited rows
(flag `source = 'user'`) never overwritten. Enables CCS-310 (remote pricing updates).

**AC:** schema.rs < 1 500 lines; test that user-edited prices survive a seed bump.

### CCS-212 · Single preset registry (frontend)
`refactor` · **P1** · L · `area:frontend`

~10.6k lines across 7 `src/config/*ProviderPresets.ts`; of 72 vendor hosts, 63 appear in ≥ 3 apps and
55 in ≥ 5. Name, URLs, partner flags, theme, icon, category, endpoint candidates are repeated in every
file — every sponsor/link change touches 6–7 files (cf. v3.17 "SudoCode across six clients",
"Code0.ai link across all seven app presets").

**Shape.**
```ts
interface VendorPreset {
  id: string; name: string; nameKey?: string;
  websiteUrl: string; apiKeyUrl?: string;
  category: ProviderCategory; isPartner?: boolean; primePartner?: boolean; partnerPromotionKey?: string;
  icon?: string; iconColor?: string; theme?: PresetTheme; endpointCandidates?: string[];
  apps: Partial<{
    claude:        { baseUrl: string; apiFormat?: ApiFormat; apiKeyField?: string; models?: ClaudeModels; env?: Record<string,string> };
    claudeDesktop: { baseUrl: string; models?: ClaudeModels };
    codex:         { baseUrl: string; wireApi: "responses" | "chat" | "anthropic"; model: string; modelCatalog?: CodexCatalog };
    gemini:        { baseUrl: string; model: string };
    opencode:      { npm: string; models: OpenCodeModels };
    openclaw:      { api: string; models: OpenClawModels };
    hermes:        { baseUrl: string; model: string };
  }>;
}
```
`src/config/vendors/*.ts` (one file per vendor) + `build<App>Preset(vendor)` producing today's shapes.

**Migration.** (1) Snapshot test of every current preset's generated output. (2) Introduce registry +
builders; generate old arrays from it. (3) Snapshots must match. (4) Delete old files.

**AC:** snapshot parity; adding a vendor to all apps = one file; LOC ↓ ≥ 50 %.

### CCS-213 · Split `ProviderForm.tsx` (2.6k) and `App.tsx` (1.7k) via `AppFormAdapter`
`refactor` · P1 · L · `area:frontend` · depends on CCS-131, CCS-212

ProviderForm: 28 `useState`, 95 `appId === "…"` branches. App.tsx: 12 effects, 4 `useRef<any>`
(`:255-258`), 24 per-app branches.

- `AppFormAdapter<T>` per app: `{ defaultConfig, Fields, validate(values) → issues, toSettingsConfig, fromProvider }`
  registered by `AppId`; ProviderForm becomes a shell (preset picker, basic fields, `adapter.Fields`, submit).
- App.tsx → `useStartupChecks` (`:480-590`), `useAppEventBridge` (`:351-420`), `<TitleBar>` (`:1060-1290`), view router.
- Replace ~15 `isUpdatingRef + setTimeout(0)` sync guards (`useBaseUrlState.ts:103,128,153`,
  `useCodexCommonConfig.ts:230,293,353,456`, `useGeminiCommonConfig.ts`, `useCommonConfigSnippet.ts`)
  with one canonical structured state + derived text (reducer).
- Move per-app credential extraction out of `UsageScriptModal.tsx:236-289` into the adapter.

**AC:** ProviderForm < 600 lines, App.tsx < 500; no `setTimeout(0)` sync guards; form tests for every app adapter.

### CCS-214 · Typed IPC (tauri-specta) and `any` elimination
`refactor` · P1 · M–L · `area:frontend`

268 command strings, hand-written return generics; raw `invoke` outside `lib/api`
(`hooks/useProxyStatus.ts` ×9, `DatabaseUpgrade.tsx` ×4, `App.tsx:520,538`, `theme-provider.tsx:109`).
Adopt `tauri-specta` (generates `bindings.ts` with typed commands + events) — or `ts-rs` for DTOs as
a minimum. CI check that generated bindings are up to date. Remove 76 `any`s (UsageScriptModal 13,
App 12 — fix with one `CSSProperties` augmentation for `WebkitAppRegion`, tomlUtils 7, …).

**AC:** `invoke` only in generated bindings; `any` count ≤ 10 with justification comments.

### CCS-215 · Housekeeping: dead Codex per-provider files, JSONC parser
`refactor` · P3 · S

- `codex_config.rs:180-208` per-provider file support is `allow(dead_code)` → decide: delete.
- `services/omo.rs:345` hand-rolled JSONC stripper (no trailing commas; drops comments on write) →
  `jsonc-parser` crate with CST editing to preserve comments.

---

## 6. Phase 3 — Features (v3.20.0 → v4.0)

### CCS-301 · End-to-end encrypted sync
`feature` · **P1** · L · `area:sync` · depends on CCS-118, CCS-007

Today `db.sql` (containing every provider API key in `settings_config` and `proxy_live_backup.original_config`)
is uploaded to WebDAV/S3 in plaintext (`services/sync_protocol.rs:1-30`).

**Scope.**
- Passphrase-derived key (Argon2id, per-sync-root salt in manifest) → XChaCha20-Poly1305 (or `age`) over each artifact.
- Manifest v2: `{ version: 2, encryption: { kdf, salt, params }, snapshot_id, device_id, created_at, artifacts: [{path, sha256, size}] }`.
- Passphrase stored in OS keychain (CCS-304); "forgot passphrase" = re-initialise remote.
- Migration: v1 remote detected → prompt to upgrade; keep download-only v1 support for one release.

**AC:** remote contains no plaintext provider keys (test greps uploaded bytes); wrong passphrase → clear error, no partial apply.

### CCS-302 · Sync conflict UI and remote snapshot history
`feature` · P1 · M · `area:sync` `area:frontend` · depends on CCS-118

When CCS-118 detects a conflict: banner + dialog "Remote changed on *<device>* at *<time>*" with
**Keep local (overwrite remote)** / **Use remote (overwrite local)** / **Show diff** (providers, MCP,
prompts, skills counts + changed names). Settings → Sync shows remote snapshot history (last 5) with restore.

**AC:** auto-sync pauses on conflict until resolved; restore from any of last 5 snapshots.

### CCS-303 · Structured sync format (replace raw SQL)
`feature` · P2 · L · `area:sync` `area:db`

Replace `db.sql` with a versioned JSON bundle of logical entities (providers, MCP, prompts, skills meta,
settings subset) → no SQL execution from remote, enables per-entity merge (future: three-way merge
by entity `updated_at`). Keep SQL import for local backup files (hardened by CCS-007).

### CCS-304 · OS keychain for secrets
`feature` · **P1** · L · `area:auth` `area:providers`

Copilot/Codex OAuth tokens (`proxy/providers/copilot_auth.rs:437,1245-1295`,
`codex_oauth_auth.rs:238,784-816`) are plaintext JSON (0600 on Unix only; Windows has no ACL; Windows
path does remove-then-rename at `copilot_auth.rs:1291`). WebDAV password / S3 secret plaintext in
`settings.json` (`settings.rs:120,197`).

**Scope.** `keyring` crate behind `SecureTokenStore` (CCS-209): macOS Keychain, Windows Credential
Manager, Secret Service on Linux with automatic file fallback (0600) when unavailable (headless/Flatpak
w/o portal). One-time migration on startup; settings show storage backend in use. Provider API keys in
SQLite: optional "store provider keys in keychain" setting (keys replaced with `keyring:<id>` refs) — P2 follow-up.

**AC:** after migration no token/password remains on disk in plaintext (when keychain available); fallback path tested on Linux CI without Secret Service.

### CCS-305 · Session index + incremental scanning
`feature` · P1 · M · `area:sessions` · depends on CCS-210, CCS-117

PRD FR-1/FR-2/FR-5/FR-8 unmet: every `list_sessions` rescans everything; transcripts loaded whole.
SQLite `session_index(provider, session_id, path, mtime, size, title, cwd, first_ts, last_ts, msg_count)`
+ FTS5 table on message text; background incremental refresh keyed on mtime/size; paginated
`load_messages(page, page_size)`; backend search (title, cwd, content) with highlighting.

**AC:** list of 10 000 sessions < 200 ms warm; search across content < 500 ms; transcript view streams pages.

### CCS-306 · Session resume on Windows & Linux; configurable templates
`feature` · P1 · M · `area:sessions` · depends on CCS-001, CCS-206

`session_manager/terminal/mod.rs:13-15` returns "only supported on macOS" and the button is hidden
(`SessionManagerPage.tsx:421`), although `commands/misc.rs` already supports gnome-terminal, konsole,
Windows Terminal. After CCS-206 unify, enable all platforms. Also: user-configurable resume command
templates per provider (FR-9) with `{session_id}`/`{cwd}` placeholders (escaped by the backend);
auto-fallback to "copy command" on launch failure (FR-11); resume commands for Hermes & OpenClaw
(`hermes.rs:146`, `openclaw.rs:298`); per-provider data path overrides in Settings (FR-3); masking of
sensitive strings in transcript view (PRD §7: keys matching `sk-…`, `Bearer …`).

**AC:** resume works on Windows Terminal, gnome-terminal, konsole (manual QA matrix); templates validated.

### CCS-307 · Active health probing for providers
`feature` · P2 · M · `area:proxy` · depends on CCS-103

`proxy/health.rs` is a placeholder ("占位实现"); HalfOpen recovery relies on live traffic only.
Background prober (opt-in per app): when a breaker is Open, send a minimal request (1-token completion
or `/models` where supported, never for official OAuth entries — cf. v3.17 fix) at backoff intervals;
success → HalfOpen. Expose breaker state via the currently dead `get_stats`/`get_state`
(`circuit_breaker.rs:281-297`) in the failover panel.

**AC:** UI shows Closed/Open/HalfOpen + next probe time; probing cost bounded (max 1 probe/min/provider).

### CCS-308 · Proxy observability: tracing, request IDs, metrics
`feature` · P1 · M · `area:proxy` `area:usage`

No `tracing`, metrics, or request-ID correlation across attempts/logs/usage rows. Adopt `tracing` with
spans `request{id, app, model}` → `attempt{n, provider}`; request ID propagated into usage rows and
returned to clients as `x-cc-switch-request-id`; in-memory counters (attempts, failovers, breaker
transitions, TTFB histogram, bridge errors by kind) exposed via a `get_proxy_metrics` command and a
small panel. Log format keeps current `[TAG]` codes (`log_codes.rs`).

**AC:** one request ID ties log lines, usage row and UI detail view together.

### CCS-309 · Request inspector & replay
`feature` · P2 · M · `area:proxy` `area:frontend` · depends on CCS-308, CCS-011

Opt-in ring buffer (default 50 entries, max 2 MB each, memory only) of redacted
`{client request, upstream request, upstream response/SSE, client response}` per request ID. UI:
side-by-side view of bridge input/output, copy-as-curl (redacted), "replay against provider X".
High value for debugging bridge regressions that today require users to send debug logs.

**AC:** redaction verified by tests; disabled by default; one-click "export redacted bundle" for bug reports.

### CCS-310 · Remote pricing updates
`feature` · P3 · M · `area:usage` · depends on CCS-211

Fetch signed `pricing.json` from the release channel (same minisign key as updater) on startup/daily;
apply if `seed_version` newer; never overwrite `source='user'` rows. Removes the need for an app
release for every new model price (≈ 5–8 pricing commits per release today).

### CCS-311 · Deep-link remote `config_url`
`feature` · P2 · M · `area:providers` · depends on CCS-002

`deeplink/provider.rs:594-598` TODO. HTTPS only; 256 KB cap; `application/json|toml|text/plain`;
10 s timeout; no redirects to non-HTTPS; the confirmation dialog shows the URL host prominently and
the fetched content before import; usage scripts imported disabled (CCS-002).

### CCS-312 · Mid-stream resilience: retry before first token
`feature` · P3 · L · `area:proxy` · depends on CCS-201, CCS-102

Failover today happens only before response headers. Add "retry until first content token": buffer
upstream events until the first content delta (bounded by N ms/bytes); if the upstream errors before
that, transparently fail over. After the first token is sent, surface a clean error event (no
mid-stream splice).

### CCS-313 · Persist Codex Chat history store
`feature` · P3 · S–M · `area:proxy`

`proxy/providers/codex_chat_history.rs` is an in-memory 512-entry LRU; `previous_response_id`
stitching breaks after app restart. Persist to SQLite with TTL (24 h) and size cap, or document the
limitation in the routing guides.

### CCS-314 · E2E UI tests (tauri-driver / WebDriver)
`test` · P2 · L · `area:ci`

Smoke suite on Linux CI (xvfb): first run, add provider from preset, switch, start proxy, open session
manager. Nightly on macOS/Windows runners.

---

## 7. Suggested sprint plan

| Sprint (2 wks) | Tickets |
|---|---|
| S1 — v3.17.1 | CCS-001, 002, 003, 004, 005, 006, 011, 012 |
| S2 — v3.17.2 | CCS-007, 008, 009, 010, 013, 130, 131 (baseline), 134 |
| S3 | CCS-101, 102, 104, 106, 107, 112, 113, 120, 121, 122 |
| S4 — v3.18.0 | CCS-103, 105, 108, 114–119, 123, 128, 129, 133 |
| S5 | CCS-202, 204 (Gemini, Claude), 210, 212 (snapshot + registry), 132 (ongoing) |
| S6 | CCS-201 (Anthropic↔Responses), 203, 204 (Codex, OpenCode), 206 |
| S7 — v3.19.0 | CCS-201 (remaining), 204/205 (remaining), 207–209, 211, 213, 214 |
| S8–S9 — v3.20.0 | CCS-301, 302, 304, 305, 306, 308 |
| S10+ | CCS-303, 307, 309–314 |

## 8. Risks & open questions

1. **Codec refactor regressions** — the bridges are where most user-visible bugs live. Mitigation:
   golden fixtures (CCS-134) + `codec_v2` flag with a one-release fallback.
2. **Keychain on Linux** — Secret Service may be absent (minimal WMs, Flatpak without portal);
   file fallback must stay first-class.
3. **Encrypted sync migration** — users with multiple devices on mixed versions; plan one release of
   dual-read support and a clear in-app upgrade prompt.
4. **Preset registry** — sponsor/partner metadata is business-sensitive; snapshot tests must make any
   unintended change to partner ordering/links fail loudly.
5. **Scope of `AppAdapter`** — Claude Desktop (macOS/Windows only) and OMO are unusual; confirm they
   fit the trait or get explicit escape hatches.
6. **Decision needed:** keep raw-SQL backup format for local export long-term, or move entirely to
   the structured bundle (CCS-303)?
