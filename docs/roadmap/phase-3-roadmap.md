# CC Switch — Phase 3 Roadmap

Status: proposal · Base: `claude/brave-heisenberg-x4ruww` @ `393e3ffe` (after the 71-ticket roadmap in
[`next-phase-roadmap.md`](./next-phase-roadmap.md)) · Tickets: **81**

This roadmap comes from three read-only surveys of the code as it stands after the previous roadmap
(backend, frontend, infra/security/release), deduplicated against the 71 finished tickets. Every
ticket cites the code it is about (`path:line` at `393e3ffe`); line numbers drift, so treat them
as starting points. IDs continue the previous numbering so they never collide; `REL-` (release
engineering) and `UX-` are new prefixes.

Sizes: **S** ≤ 1 day · **M** 2–4 days · **L** ≥ 1 week. Priority: **P0** data loss / security /
broken behaviour, **P1** high-value or widely felt, **P2** polish and structure.

## 1. Themes

1. **Don't lose user data.** Several paths still overwrite or silently blank user state: stopping
   takeover clobbers live-config edits, backup restore migrates in place, corrupt rows and
   unparseable configs are replaced by defaults, sync uploads are last-writer-wins, forms close
   without asking.
2. **The proxy under real load.** Circuit-breaker states can wedge, stream failures are invisible to
   failover, timeouts differ per transport, and every request does ~8–10 SQLite reads plus a fresh
   TLS handshake on the direct Claude path.
3. **Close the remaining security gaps** around sync review, LAN mode, custom usage scripts,
   installer scripts, file permissions and the release pipeline itself.
4. **Make failures visible.** Query errors render as "no data", keychain fallback is a log line,
   crash logs are deleted on restart.
5. **Ship it properly.** Signed Windows builds, checksums/SBOM, a working stable update channel, a
   CI matrix that cannot hang on a missing macOS runner, and user docs for the last phase's features.

## 2. Milestones

| Milestone | Goal | Tickets |
|---|---|---|
| **v3.18.1 — data safety** | No path silently loses user data or keys | FIX-19…FIX-27, SEC-07, SEC-08, REL-01, REL-02 |
| **v3.19 — proxy & security** | Proxy correct and fast under load; remaining security gaps closed | FIX-28…FIX-32, PERF-04…PERF-09, SEC-09…SEC-14 |
| **v3.20 — UX & visibility** | Failures visible, forms safe, lists fast, a11y/i18n follow-ups | UX-01…UX-10, A11Y-03…A11Y-05, I18N-04, I18N-05, FEAT-11…FEAT-16 |
| **v3.21 — structure & release** | Pay down remaining structure debt; release pipeline hardened | REF-20…REF-27, QA-09…QA-14, REL-03…REL-06, DOC-03…DOC-05 |

Carry-overs from the previous roadmap are folded in: REF-04's recorded-traffic gap (QA-14), the
untrimmed WAL (PERF-08), macOS CI runner availability (REL-01), and the untested Codex / Gemini /
Grok / Claude Desktop clients (QA-13).

---

## 3. Tickets

### 3.1 Fixes — data safety (P0)

#### FIX-19 · Stopping takeover wipes live-config edits made during takeover — P0 · M
- **Evidence:** `services/proxy/recovery.rs:16-19,76` restores the backup taken at takeover start by
  writing it whole (`services/proxy/apps/claude.rs:305-313`). A second restore path
  (`recovery.rs:8`, `restore_live_config_for_app_inner`) skips the placeholder check.
- **Problem:** anything Claude Code or the user changed in `settings.json` while the proxy owned it
  (permissions, hooks, plugins, model) is lost when takeover ends.
- **Proposal:** record the keys takeover touched; on release, revert only those keys against the
  current live file (3-way: backup ∘ touched-keys ∘ current). One restore path.
- **AC:** test — enable takeover, edit an unrelated key in live, release: the edit survives and the
  takeover keys are restored; same for Codex TOML (comments kept) and Gemini `.env`.

#### FIX-20 · Backup restore migrates the live database in place — P0 · M
- **Evidence:** `database/backup.rs:642-694` copies the backup into the main connection with
  `Backup::step(-1)`, then runs `initialize_schema()`; no `integrity_check`, no trigger/view check
  (unlike the SEC-02 SQL import path).
- **Problem:** a failed migration leaves the live DB at the old schema or half-migrated.
- **Proposal:** stage like `import_sql_string_inner`: copy to a temp file, integrity-check, run the
  SEC-02 authorizer checks, migrate and validate there, then swap.
- **AC:** tests — a backup whose migration fails leaves the live DB byte-identical; a corrupt
  backup is rejected with a localized error; a v12 backup restores and migrates.

#### FIX-21 · Corrupt provider rows are silently replaced and written back — P0 · S
- **Evidence:** `database/dao/providers.rs:47,157` map unparseable `settings_config` to `Null` and
  bad `meta` to default; later `save_provider` (e.g. switch backfill) persists the empty value.
- **Proposal:** return an error or a `corrupt` marker that is read-only in the UI; never write back
  a parse-fallback value.
- **AC:** test — a corrupt row survives a switch unchanged and is shown with a repair hint.

#### FIX-22 · Unparseable Gemini `settings.json` is replaced by `{}` — P0 · S
- **Evidence:** `services/provider/live.rs:1065`, `gemini_config.rs:300`
  (`unwrap_or_else(|_| json!({}))`, then write back).
- **Proposal:** fail with a localized error, or parse JSONC/JSON5 (the health check already accepts
  JSON5) and preserve comments where possible.
- **AC:** test — a settings file with a comment or a trailing comma is never overwritten with `{}`.

#### FIX-23 · `atomic_write` replaces symlinked configs with regular files — P0 · S
- **Evidence:** `config.rs:341-447` renames the temp file onto `path`; dotfile managers (stow,
  chezmoi) symlink `~/.claude/settings.json`, `~/.codex/config.toml`.
- **Proposal:** resolve the symlink target and write there; retry rename on Windows sharing
  violations; sweep stale `.tmp.PID.*` files at startup.
- **AC:** test — writing through a symlink keeps the link and updates the target; stale temp files
  older than 1 h are removed.

#### FIX-24 · Sync uploads are last-writer-wins — P0 · M
- **Evidence:** `services/webdav_sync.rs:64-107`, `services/s3_sync.rs` upload artifacts and manifest
  without comparing the stored `last_remote_etag` / manifest hash.
- **Problem:** two devices with auto-sync silently discard one side's changes.
- **Proposal:** conditional upload (`If-Match` on WebDAV, ETag precondition / HEAD compare on S3);
  on conflict stop, surface a conflict state in the sync card, offer "keep local / take remote".
- **AC:** test against the in-process WebDAV mock and an S3 mock: a stale device's upload is
  refused and reported.

#### FIX-25 · Provider switch: incomplete locking, no rollback, DB error read as "not taken over" — P0 · M
- **Evidence:** `services/provider/switch.rs:42-51` locks only takeover-capable apps;
  `switch_normal` (`:106-232`) commits backfill → settings → `is_current` → live with no rollback;
  `:56-62` maps a `get_live_backup` DB error to "not taken over" and writes over a taken-over file;
  blocking I/O inside `async`.
- **Proposal:** per-app lock for every app; compensating rollback when the live write fails;
  propagate DB errors; `spawn_blocking`.
- **AC:** tests — concurrent switches for a non-takeover app serialize; a failing live write leaves
  DB, settings and live unchanged; a DB error aborts the switch.

#### FIX-26 · Session-usage import skips or under-counts messages — P0 · M
- **Evidence:** `services/session_usage.rs:200-216` advances `line_offset` past a partial trailing
  line; `:410-445` keeps the first (`message_start`) snapshot and drops the final row via
  `INSERT OR IGNORE`; one lock per row; same model in `session_usage_codex.rs:424-557`.
- **Proposal:** byte offsets that stop at the last `\n`; upsert when the new row has
  `stop_reason` or more output tokens; one transaction per file.
- **AC:** tests — a file written in two halves imports every message once; final token counts win.

#### FIX-27 · Secret vault never forgets, and unresolved references become empty keys — P0 · S
- **Evidence:** `secret_vault.rs` has no remove path (deleted providers' keys stay recoverable);
  `:577-608` turns unresolvable `ccs-secret://` references into `""`, which a later save persists;
  `master_key()` (`:80-115`) can block on a keychain prompt while holding a global mutex.
- **Proposal:** delete vault entries with the provider (and GC orphans at startup); keep unresolved
  references as-is and mark the provider "key unavailable" instead of blanking; take the keychain
  read outside the mutex.
- **AC:** tests — deleting a provider removes its entries; restoring a DB on a machine without the
  vault key leaves references intact and shows the state (see UX-04).

### 3.2 Fixes — proxy and services (P1)

#### FIX-28 · Circuit breaker wedges in HalfOpen when a probe is cancelled — P1 · S
- **Evidence:** `proxy/circuit_breaker.rs:302-320` hands out one half-open slot; it is released only
  by explicit calls (`forwarder/retry.rs:87,147,182,361`). A client disconnect drops the future.
- **Proposal:** `HalfOpenPermit` guard released on `Drop`.
- **AC:** test — dropping the forward future mid-probe lets the next request probe.

#### FIX-29 · Stream failures after headers never reach the breaker — P1 · M
- **Evidence:** `forwarder/retry.rs:78-88` records success when headers arrive;
  `response_processor.rs` never calls `provider_router.record_result`.
- **Proposal:** decide success/failure in the stream finish guard (`SseUsageFinishGuard`): idle
  timeout, truncated stream or SSE `error` event count as failures.
- **AC:** test with the mock upstream — a provider that drops every stream halfway opens its breaker.

#### FIX-30 · Breaker error rate never slides; defaults disagree; DB read under the global lock — P1 · S
- **Evidence:** `circuit_breaker.rs:213,240-283` counts since the last close (u32, no window);
  default threshold 5 in `provider_router.rs:197-200` vs 4 in `circuit_breaker.rs:66`;
  `provider_router.rs:300-311` awaits a DB read while holding `circuit_breakers.write()`.
- **Proposal:** sliding window (last N requests or 60 s); one `From<&AppProxyConfig>`; read config
  before taking the lock.
- **AC:** tests — an outage after hours of success opens the breaker; routing for app B is not
  blocked while app A's breaker is created.

#### FIX-31 · Timeout policy differs per transport; `streaming_idle_timeout` is dropped — P1 · S
- **Evidence:** `forwarder.rs:230` ignores `_streaming_idle_timeout`; failover-off sets timeouts to
  0 (`handler_context.rs:198-213`) which becomes 600 s on the raw path (`forwarder/send.rs:35-39`)
  but the client-wide 600 s on reqwest (`http_client.rs:168`); the raw path waits for headers with
  the non-streaming timeout (`send.rs:89-104`).
- **Proposal:** one `TimeoutPolicy` used by both transports.
- **AC:** per-transport tests for first-byte, idle and total timeouts.

#### FIX-32 · Proxy correctness odds and ends — P1 · S
- **Evidence:**
  - malformed client JSON → 500 `Internal` (`handlers.rs:174-175,732,822,942,1794`);
  - keep-alive header-case map captured once per TCP connection (`server.rs:160-175`);
  - `get_circuit_breaker_stats` always returns `None` (`commands/proxy.rs:466-475`);
  - raw direct path ignores `HTTPS_PROXY` / `NO_PROXY` (`send.rs:42`, `hyper_client.rs:303`) —
    confirm manually first.
- **Proposal:** `BadRequest` → 400; per-request header-case capture; wire or delete the stats
  command; resolve env proxies on the raw path.
- **AC:** a test per item (two requests on one keep-alive connection keep their own header case).

#### FIX-33 · Sync auto-trigger loops and misfires — P1 · S
- **Evidence:** a WebDAV download suppresses only WebDAV auto-sync (`commands/webdav_sync.rs:117`,
  S3 likewise `commands/s3_sync.rs:110`) so the other backend re-uploads at once; the suppression
  counter is process-global (`webdav_auto_sync.rs:19,38-40`); local-only settings writes such as
  `last_startup_maintenance_at` (`database/mod.rs:269`) trigger uploads; failed uploads are not
  retried; the two auto-sync modules are copies.
- **Proposal:** one generic `AutoSync<Backend>`; downloads suppress all backends; skip local-only
  keys; retry with backoff.
- **AC:** tests — download on one backend does not upload on the other; maintenance writes don't
  trigger a sync.

#### FIX-34 · MCP projection rewrites `~/.claude.json` once per server and reorders it — P1 · M
- **Evidence:** `services/mcp.rs:177-195` calls `sync_single_server_to_claude` per server, each a
  full read/atomic-write of a multi-MB file (`mcp/claude.rs:117-150`); `claude_mcp.rs:323-341`
  goes through a `HashMap`, shuffling `mcpServers`; DB-then-live writes leave mismatches on failure.
- **Proposal:** batched projection — read once, apply the diff, write once — with `IndexMap`.
- **AC:** test — projecting 20 servers writes the file once and keeps order.

#### FIX-35 · Long-running Tauri commands still run on the main thread — P1 · M
- **Evidence:** 86 synchronous `#[tauri::command] pub fn` (e.g. `commands/usage.rs:308`
  `sync_session_usage`, `commands/skill.rs:327` `install_skills_from_zip`, `:110`
  `import_skills_from_apps`, `commands/provider.rs:63` `delete_provider`).
- **Proposal:** make I/O commands `async` with `spawn_blocking`; add a test that fails on new sync
  commands outside an allow-list of trivial getters.
- **AC:** guard test in `commands/`; window stays responsive during a session-usage sync of 10k files.

#### FIX-36 · Skills hashing/copying follow symlinks — P1 · S
- **Evidence:** `services/skill.rs:795-835` and `:2318-2333` use `path.is_dir()`; a loop recurses
  forever, a link to `~/.ssh` is hashed and copied into the SSOT and synced.
- **Proposal:** `symlink_metadata`; skip links that leave the skill root (same rule as `safe_zip`).
- **AC:** tests — a symlink loop and an escaping link are skipped with a warning.

#### FIX-37 · OS shutdown leaves CLIs pointing at a dead proxy — P1 · S
- **Evidence:** no SIGTERM / logoff handling; cleanup only on tray exit (`lib.rs:152-176`); up to
  250 ms of queued usage logs dropped.
- **Proposal:** handle SIGTERM / `WM_ENDSESSION` / `applicationWillTerminate`; restore takeover and
  flush the usage writer; keep startup recovery as the safety net.
- **AC:** test — SIGTERM during takeover restores live configs.

#### FIX-38 · Deleted providers keep breaker and health state; sort saves every provider — P2 · S
- **Evidence:** `dao/providers.rs:289-297` doesn't drop the in-memory breaker; sort order calls
  `save_provider` per provider (`services/provider/mod.rs:183-198`), each resealing secrets and
  bumping the routing generation, without a transaction.
- **Proposal:** drop breaker/health on delete; single `UPDATE … SET sort_index` in one transaction.
- **AC:** tests for both.

### 3.3 Security

#### SEC-07 · Sync review misses MCP commands, new providers and empty-host providers — P0 · M
- **Evidence:** `services/sync_protocol.rs:477-495` `diff_endpoints` skips providers with an empty
  local host set (official/default-URL providers), ignores newly added providers (including a new
  *current* provider), and never looks at `mcp_servers`; `run_post_import_sync`
  (`commands/sync_support.rs:10-15`) projects MCP commands into live configs → code execution on
  the next CLI start.
- **Proposal:** extend the SEC-02 review to empty-before hosts, added/current providers, and
  added/changed MCP `command`/`args`/`env`, reusing the FEAT-05 masked preview.
- **AC:** tests — each of the three cases requires approval before anything is applied.

#### SEC-08 · Sync carries device-local proxy tokens and LAN settings — P0 · M
- **Evidence:** `database/backup.rs:19-35` (`SYNC_SKIP_TABLES` / `SYNC_PRESERVE_TABLES`) exclude
  neither `settings` keys `proxy_access_token`, `proxy_client_tokens`, `proxy_allow_lan_clients`
  (`proxy/access_token.rs:30-34`) nor `proxy_config.listen_address`.
- **Problem:** importing a snapshot replaces this machine's install token (taken-over CLIs start
  getting 401) and can turn on LAN mode / `0.0.0.0` everywhere.
- **Proposal:** treat these as device-local: excluded from export, preserved on import; invalidate
  the in-memory token cache on import.
- **AC:** test — import keeps local tokens and bind address.

#### SEC-09 · LAN mode hardening — P1 · M
- **Evidence:** `request_guard.rs:198` loads `AcceptedTokens` from the DB (3 reads) on every request;
  failed tokens are not throttled and each is logged (`:216-221`); body limit 200 MB for all peers
  (`server.rs:417`); plaintext HTTP.
- **Proposal:** cache accepted tokens in memory (invalidate on change); per-peer backoff and
  rate-limited warnings; smaller body limit for remote peers; show last-used time / peer IP per
  device token; optional self-signed TLS listener for LAN mode, or a prominent warning.
- **AC:** tests — 100 bad tokens from one peer are throttled and logged once per window; accepted
  tokens update without a restart.

#### SEC-10 · Custom usage-script templates can reach LAN / link-local hosts — P1 · S
- **Evidence:** `usage_script.rs:694-696,716,725` skip URL validation for custom templates;
  `:523` reads the whole response; `:486-502` any method, headers, body.
- **Proposal:** apply FEAT-04's public-IP pinning to non-loopback custom URLs behind an explicit
  "allow private network" switch; 1 MB response cap; no redirects (or re-check each hop).
- **AC:** tests — `169.254.169.254` refused by default; oversize responses fail cleanly.

#### SEC-11 · Tool installer runs a script from a third party's `main` branch — P1 · S
- **Evidence:** `commands/misc/tool_lifecycle.rs:203-214` pipes
  `raw.githubusercontent.com/NousResearch/hermes-agent/main/scripts/install.sh` (and `install.ps1`
  via `iex`, `-ExecutionPolicy Bypass`).
- **Proposal:** pin to a release tag/commit or the vendor's own installer host; show the exact
  command and source before running; test an allow-list of installer hosts.
- **AC:** guard test on installer URLs; confirmation dialog shows the command.

#### SEC-12 · Exports, the database and logs are not owner-only — P1 · S
- **Evidence:** `commands/import_export.rs:21-28` → `atomic_write` (umask) for a SQL export with
  resolved API keys; `database/mod.rs:149` creates `cc-switch.db`/`-wal`/`-shm` with default
  permissions; backups are `chmod`ed after creation (`backup.rs:405-411`);
  `health_check.rs:354-373` "Fix permissions" doesn't cover the DB, `secrets.vault`, `logs/`,
  `crash.log`, and is a no-op on Windows.
- **Proposal:** `~/.cc-switch` 0700, DB / backups / exports created 0600; optional passphrase
  encryption for exports (FEAT-02 format); extend the health check; on Windows report ACLs granting
  other users access.
- **AC:** tests for modes at creation; health check lists and fixes these files.

#### SEC-13 · CSP wider than needed — P1 · S
- **Evidence:** `src-tauri/tauri.conf.json:29` allows `img-src … https: http:` and
  `connect-src … https: http:`; the only renderer fetch is `https://models.dev/api.json`
  (`ModelsDevPickerDialog.tsx:28,165`); SVG is injected via `dangerouslySetInnerHTML`
  (`ProviderIcon.tsx`).
- **Proposal:** narrow to `'self' ipc: http://ipc.localhost https://models.dev` (or move the fetch
  to the backend), `img-src 'self' data:`, add `object-src 'none'; base-uri 'none';
  frame-ancestors 'none'`; a test pinning CSP and `capabilities/default.json`.
- **AC:** pinned-config test; app works end-to-end with the tightened CSP.

#### SEC-14 · Capture mode and crash logs leak more than needed — P2 · S
- **Evidence:** `proxy/bridge_capture.rs:80-91` appends with default mode and no total cap, no UI
  indicator; `panic_hook.rs:171` appends `crash.log` unbounded, default mode, unredacted.
- **Proposal:** 0600 files, a total cap with rotation, a persistent "capture active" indicator;
  redact panic messages with `log_redact`, keep the last 5 entries / 1 MB.
- **AC:** tests for modes, caps and redaction.

### 3.4 Performance

#### PERF-04 · Per-request SQLite reads on the proxy hot path — P1 · M
- **Evidence:** `handler_context.rs:96-107` (proxy + rectifier + optimizer + copilot configs),
  `get_setting` goes through the writer mutex (`dao/settings.rs:17-18`), current-provider mode does
  two uncached reads (`provider_router.rs:109-133`), `record_result` re-reads config (`:197`),
  pricing does three more (`usage/logger.rs:213-254`) including a vault unseal on the async thread;
  25 `pub async fn` in `dao/proxy.rs` are synchronous SQLite.
- **Proposal:** an `Arc<AppRoutingSnapshot>` per app (configs, current provider, pricing),
  invalidated by `routing_generation`; honest sync DAO called through `run_blocking`.
- **AC:** a counting test: ≤ 1 DB read per proxied request at steady state; p99 latency in the
  existing benchmark does not regress.

#### PERF-05 · Connection reuse on the direct Claude path — P1 · M
- **Evidence:** `hyper_client.rs:408-470` `send_raw_request` opens TCP + TLS per request
  (`send.rs:50-52` notes it); all Anthropic-format traffic takes this path
  (`forwarder/helpers.rs:573-588`).
- **Proposal:** a keyed pool of `http1::SendRequest` reused after a response completes, or send via
  hyper with header-order/case preservation and drop the raw writer.
- **AC:** mock-upstream test — 10 sequential requests use one connection; header order/case unchanged.

#### PERF-06 · Request/response copies and unbounded buffering — P1 · S
- **Evidence:** body copied ~6 times per request (`handlers.rs:200`, `forwarder.rs:401-413,589`,
  `hyper_client.rs:628`), `ctx.get_providers()` clones the provider list per request;
  `ProxyResponse::bytes()` (`hyper_client.rs:161-185`) has no cap; `sse.rs:8-23` rescans and
  drains the buffer quadratically, allocates per line, and grows without a cap.
- **Proposal:** body by value + `Arc` on retry; 64 MB cap on buffered upstream bodies (→ 502); SSE
  codec keeps a scan position, static prefixes, 8 MB cap.
- **AC:** bridge corpus still byte-identical; a 1 MB SSE body decodes in linear time (bench).

#### PERF-07 · Health writes per request — P1 · S
- **Evidence:** `provider_router.rs:216-233` spawns a task per request that does SELECT +
  `INSERT OR REPLACE` on the writer (`dao/proxy.rs:622-682`); out-of-order completion corrupts
  `consecutive_failures`.
- **Proposal:** keep health in memory (from the breaker) and flush periodically through the PERF-03
  writer.
- **AC:** test — 100 concurrent results produce the right final counters; ≤ 1 write per second.

#### PERF-08 · WAL never truncated; custom config dirs lose WAL entirely — P1 · S
- **Evidence:** no `wal_checkpoint(TRUNCATE)` / `journal_size_limit` outside the bench (carried
  over from FIX-11); `database/mod.rs:304-306` disables WAL whenever a custom directory is set,
  losing the FIX-04 read pool and PERF-03 writer even on local disks.
- **Proposal:** checkpoint(TRUNCATE) after maintenance when idle + `journal_size_limit`; detect
  network filesystems instead of keying on "override set".
- **AC:** WAL ≤ 64 MB after the FIX-11 bench; WAL on for a local custom dir.

#### PERF-09 · Health-check integrity check and backups hold the writer lock — P1 · S
- **Evidence:** `services/health_check.rs:692-697` runs `PRAGMA integrity_check` on the writer;
  `backup.rs:395-404` holds the writer for a full `step(-1)` copy; `probe_cli` (`:578-640`) can
  deadlock on large `--version` output.
- **Proposal:** run integrity on a read-only pooled connection; backups via `VACUUM INTO` or
  incremental `step(N)` from a reader; read probe stdout on a thread.
- **AC:** concurrent-writer wait during health check and backup < 1 s on the 505 MB bench DB.

#### PERF-10 · Spend-limit and price lookups can't use indexes — P2 · S
- **Evidence:** `services/usage_stats/limits.rs:46,65` filter on
  `date(datetime(created_at,'unixepoch','localtime'))`; `usage_stats/pricing.rs:15-39` runs up to 2N
  queries per logged request; `:99-106` builds `LIKE "{model}-%"` without `ESCAPE`.
- **Proposal:** compute local-midnight/month-start in Rust and filter `created_at >= ?`; in-memory
  price table invalidated on edit; escape `LIKE`.
- **AC:** `EXPLAIN QUERY PLAN` uses the index; model ids containing `_`/`%` match exactly.

#### PERF-11 · Frontend polling and refetch storms — P1 · S
- **Evidence:** every `ProviderCard` polls breaker health every 5 s (`ProviderCard.tsx:156`,
  `lib/query/failover.ts:13-21`) even for apps without takeover or with the proxy stopped; global
  `staleTime: 0` + `refetchOnWindowFocus: true` (`lib/query/queryClient.ts:3-15`); duplicate
  `useProxyStatus` on one key with different intervals (`lib/query/proxy.ts:13-19`,
  `hooks/useProxyStatus.ts:20-27`); cards not memoized and re-render on every poll
  (`ProviderList.tsx:405-418`); each card runs its own `useCodexTomlFields`.
- **Proposal:** health polling only when proxy running + takeover on, as one batched per-app query;
  `staleTime` ~30 s, focus refetch opt-in; one proxy-status source; memoized cards with stable
  callbacks.
- **AC:** with 30 providers and the proxy stopped, 0 health IPC calls per minute; render count per
  poll ≤ 1 for unchanged cards (test).

#### PERF-12 · Virtualize long lists; lazy icons — P2 · M
- **Evidence:** `components/sessions/SessionList.tsx:556-696` renders every session; the
  135 KB `icons/extracted/index.ts` loads eagerly via `ProviderIcon.tsx:2-8`.
- **Proposal:** virtualize flat and grouped session views (`@tanstack/react-virtual` is already a
  dependency); per-icon lazy assets with eager metadata only.
- **AC:** 5,000 sessions scroll and filter smoothly (render ≤ visible rows); initial JS drops by the
  icon payload (PERF-01 budget updated).

### 3.5 Refactors

#### REF-20 · Split `proxy/handlers.rs` and finish the IR for SSE aggregation — P2 · M
- **Evidence:** `handlers.rs` is 2,522 lines with long functions (`:2080` 257, `:1024` 237,
  `:434` 228); three SSE→JSON aggregators outside the IR (`handlers.rs:1872,2080`,
  `transform_codex_anthropic.rs:212`), `sse_block_parts` duplicates `sse::SseFrame::parse`.
- **Proposal:** `handlers/{claude,codex,gemini,errors,aggregate}.rs`; aggregators built on
  `sse::Codec` and the REF-04 stream decoders.
- **AC:** no file in `src/proxy` over 800 lines; bridge corpus byte-identical.

#### REF-21 · One usage-logging path, per-app token semantics in the registry — P2 · S
- **Evidence:** `handlers.rs:2451-2518` vs `response_processor.rs:624-689`; `usage/logger.rs:67`
  `matches!(app_type, "codex"|"gemini"|"grokbuild")`; adapter-name string matches
  (`forwarder/helpers.rs:579`, `forwarder.rs:208,561`).
- **Proposal:** one function; token semantics and adapter traits on `AppEntry`; extend the REF-01
  guard to string matches on app ids.
- **AC:** guard test catches a planted `"codex" ==`.

#### REF-22 · Typed service errors instead of `String` — P2 · M
- **Evidence:** 105 service/proxy functions return `Result<_, String>` (62 in `services/proxy`), 111
  `AppError::Message(…)`.
- **Proposal:** `ProxyServiceError` / domain enums with I18N-03 keys; map at the command boundary.
- **AC:** `services/proxy` has no `Result<_, String>`; error-kind tests.

#### REF-23 · Pricing seed data and other oversized backend files — P2 · L
- **Evidence:** `database/schema.rs` 3,368 lines (`seed_model_pricing` 880 lines and
  `repair_current_model_pricing` 347 lines of data); `services/skill.rs` 3,239; `hermes_config.rs`
  2,451; `services/provider/live.rs` 2,331; `services/coding_plan.rs` 2,238;
  `claude_desktop_config.rs` 2,198; `copilot_auth.rs` 2,039; `tray.rs` 1,612
  (`create_tray_menu` 266); `bootstrap/startup_tasks.rs:121` 304-line function.
- **Proposal:** pricing seed → embedded JSON with a content-pinning test; split the rest along the
  REF-05/07 pattern; decide a retirement date for `codex_history_migration.rs` (2,630 lines).
- **AC:** no non-test Rust file over 1,500 lines; pricing seed identical (test).

#### REF-24 · Remove dead code and duplicated helpers — P2 · S
- **Evidence:**
  - Backend: deprecated MCP v3.6 layer (`services/mcp.rs:197-240`, used by `commands/mcp.rs:63,153`),
    deprecated settings DAO (`dao/settings.rs:187-240`), four copies of a per-key mutex map
    (`switch_lock.rs:15`, `copilot_auth.rs:413,421`, `codex_oauth_auth.rs:227`), unused
    `providers.limit_daily_usd` column (`schema.rs:49,794`).
  - Frontend (~1,600 lines never imported): `usage/DataSourceBar.tsx`,
    `providers/HealthStatusIndicator.tsx`, `prompts/PromptFormModal.tsx`, `ColorPicker.tsx`,
    `mode-toggle.tsx`, `icons/TerminalIcons.tsx`, `skills/RepoManager.tsx`,
    `proxy/CircuitBreakerConfigPanel.tsx`, `hooks/useDebouncedValue.ts`, `hooks/useProxyConfig.ts`,
    `lib/schemas/{common,mcp,settings}.ts`; dead proxy hooks in `lib/query/proxy.ts`.
- **Proposal:** delete; extract `KeyedMutex`; add `knip` (frontend) to CI.
- **AC:** knip clean in CI; `KeyedMutex` used in all four places.

#### REF-25 · Shared model-list editor and model fetching for provider forms — P2 · M
- **Evidence:** near-identical add/fetch/remove in `OpenClawFormFields.tsx:119-175`,
  `HermesFormFields.tsx:218-262`, `OpenCodeFormFields.tsx:225-280`; `fetchModelsForConfig(…).then`
  in 7 forms with no stale-result guard; `expandedModels` keyed by index — removing a row expands
  the wrong one.
- **Proposal:** `useModelListEditor` + `useFetchModels` (mutation with cancellation); stable ids.
- **AC:** test — removing row 1 keeps row 2's expanded state; a slow fetch for an old URL is ignored.

#### REF-26 · Split the largest frontend components — P2 · L
- **Evidence:** `OmoFormFields.tsx` 1,275, `ClaudeDesktopProviderForm.tsx` 1,075,
  `OpenCodeFormFields.tsx` 1,063, `ClaudeFormFields.tsx` 990, `CodexFormFields.tsx` 908,
  `UnifiedSkillsPanel.tsx` 906, `McpFormModal.tsx` 749, `DeepLinkImportDialog.tsx` 745,
  `ProxyPanel.tsx` 723, `SessionList.tsx` 703, `ProviderCard.tsx` 601.
- **Proposal:** REF-14/16 pattern (state hook + presentational parts), starting with ProviderCard,
  ProxyPanel and DeepLinkImportDialog (also untested — see QA-10).
- **AC:** no component over 600 lines; behaviour covered by tests before each split.

#### REF-27 · App names and lists from the registry everywhere; prompts on react-query — P2 · S
- **Evidence:** "Grok Build" ternaries and name maps in `lib/query/failover.ts:233-241`,
  `hooks/useProxyStatus.ts:110-119`, `proxy/FailoverToggle.tsx:36-43`, `proxy/ProxyToggle.tsx:44`,
  `proxy/ProxyPanel.tsx:290,452`, `AppSwitcher.tsx:55-63`, `settings/tools/toolConfig.ts:66`,
  `sessions/useSessionListState.ts:16-24`; prompts use hand-rolled state + a window CustomEvent
  (`hooks/usePromptActions.ts:6-33`, `DeepLinkImportDialog.tsx:170`, `PromptPanel.tsx:57`).
- **Proposal:** read labels from `appConfig`; extend `providerAppBranching.test.ts` to
  `src/components/proxy`, `src/lib/query`, `src/hooks`; move prompts to `queryKeys.prompts`.
- **AC:** guard test covers the new directories; no `CustomEvent` for prompts.

### 3.6 UX

#### UX-01 · Query failures render as "no data" — P0 · M
- **Evidence:** no `isError` handling in `usage/RequestLogTable.tsx` (`:187-196`), `UsageHero.tsx`,
  `UsageTrendChart.tsx`, `ModelStatsTable.tsx`, `ProviderStatsTable.tsx`, `ProfileSwitcher.tsx`,
  `ProfileManageDialog.tsx`; `mcp/UnifiedMcpPanel.tsx:152-167` and `SessionList.tsx:546-553` show
  "No servers/sessions" on failure; no global `QueryCache.onError`.
- **Proposal:** a shared `<QueryState>` (loading / error + retry / empty) and a de-duplicated global
  background-error toast.
- **AC:** test per view — a rejected query shows the error state with retry, never the empty state.

#### UX-02 · No guard against discarding unsaved form edits — P0 · M
- **Evidence:** no dirty check in providers / MCP / prompts / universal forms;
  `common/FullScreenPanel.tsx:63-80` closes on Esc/Back immediately.
- **Proposal:** `onRequestClose` on `FullScreenPanel` → discard dialog when the form is dirty
  (react-hook-form `isDirty`).
- **AC:** tests — Esc on a dirty add/edit form asks; clean forms close at once.

#### UX-03 · Nested full-screen panels: Esc closes the outer panel, scroll lock released early — P0 · S
- **Evidence:** each panel adds its own `window` keydown listener (`FullScreenPanel.tsx:82`), the
  outer one runs first; nested panels in `EndpointSpeedTest.tsx:483` and
  `CommonConfigEditor.tsx:260`; every cleanup sets `body.style.overflow = ""`.
- **Proposal:** a panel stack in context (top panel handles Esc), ref-counted scroll lock. Folds into
  A11Y-03.
- **AC:** test — Esc in the speed-test panel closes only it; the form behind keeps its input.

#### UX-04 · Show vault / keychain state and recovery — P1 · S
- **Evidence:** fallback is a one-time `log::warn!` (`secret_vault.rs:17-19`,
  `secret_store.rs:41-66`); Flatpak lacks `org.freedesktop.secrets` (REL-05) so keys stay inline
  silently.
- **Proposal:** `ProviderSecretsCard` and the health check show "encrypted with keychain / stored in
  database / key unavailable"; warn before a restore would leave references unresolved; document
  migration (DOC-03).
- **AC:** UI tests for each state.

#### UX-05 · Destructive actions: pending state, cancel-as-error, undo — P1 · S
- **Evidence:** `ConfirmDialog.tsx:14-27` has no pending state (async confirms can fire twice);
  `hooks/useImportExport.ts` (~`:120-126`) toasts an error when the save dialog is cancelled;
  provider/MCP deletes have no undo.
- **Proposal:** `ConfirmDialog` awaits `onConfirm` and disables; dialog cancel is silent; undo
  toast for provider and MCP deletes (soft-delete for 10 s).
- **AC:** tests for double-click, cancel and undo.

#### UX-06 · Request log: details, filters, export, stable paging — P1 · M
- **Evidence:** `usage/RequestDetailPanel.tsx` (306 lines) is never mounted; rows have no click
  handler (`RequestLogTable.tsx:200`); status filter fixed to 200/400/401/429/500 (`:131-136`);
  no CSV/JSON export; filters reset on navigation (`UsageDashboard.tsx:90`); no
  `keepPreviousData`, so pages blank.
- **Proposal:** open details on row click / Enter; class filters (2xx/4xx/5xx, errors only) + free
  code; export of the filtered range; persisted filters; `keepPreviousData`.
- **AC:** tests for details, filter, export content and no blank between pages.

#### UX-07 · Search, filter and bulk actions across lists — P1 · M
- **Evidence:** provider search only via Ctrl/Cmd+F (`ProviderList.tsx:261`) and only name/notes/
  website (`:286-295`); no search in MCP, installed skills or prompts; session search doesn't cover
  message content (`hooks/useSessionSearch.ts:36-44`).
- **Proposal:** a shared list toolbar (search + bulk select/enable/disable) for providers, MCP,
  skills and prompts; base URL and model in provider search; backend full-text session search.
- **AC:** tests per list.

#### UX-08 · Settings: consistent save model and search — P2 · M
- **Evidence:** General/Proxy/Usage auto-save (`SettingsPage.tsx:195-219`), Advanced has an explicit
  Save (`:552-570`) and silently keeps pending edits on tab switch.
- **Proposal:** Advanced auto-saves via `settingsApi.patch` (FIX-13); settings search across tabs.
- **AC:** no explicit Save button; search finds a setting in any tab.

#### UX-09 · Deep-link import: consent before remote fetch, queue, no partial import — P1 · S
- **Evidence:** `DeepLinkImportDialog.tsx:55-72` imports the unmerged payload after a failed merge;
  a second link overwrites the open request; `configUrl` is fetched before the user agrees.
- **Proposal:** "this link will fetch config from {host}" → fetch on confirm; block import on merge
  failure unless the user chooses "import without remote config"; queue incoming links.
- **AC:** tests for each.

#### UX-10 · Drag reorder is not optimistic — P2 · S
- **Evidence:** `hooks/useDragSort.ts:56-105` awaits the save and invalidation; the card snaps back
  and a success toast fires every drag.
- **Proposal:** optimistic cache update with rollback; no success toast.
- **AC:** test — order persists immediately; a failed save rolls back with an error toast.

### 3.7 Accessibility and i18n

#### A11Y-03 · `FullScreenPanel` is not an accessible dialog — P1 · M
- **Evidence:** `common/FullScreenPanel.tsx:90-160` is a `motion.div` without `role="dialog"`,
  `aria-modal`, labelling, focus trap, initial focus or focus restore; it hosts 15 editors.
- **Proposal:** build on Radix `Dialog` (full-screen variant) together with UX-03; extend
  `check-dialog-descriptions` to it.
- **AC:** axe-style test — focus trapped, restored on close, labelled.

#### A11Y-04 · Labels, state semantics and keyboard support — P1 · M
- **Evidence:** unlabelled `Switch`es in `RectifierConfigPanel.tsx:76-199`, `LogConfigPanel.tsx:57`,
  `ProxyPanel.tsx:257,292,392`, `FailoverQueueManager.tsx:134`, `HermesMemoryPanel.tsx:70`,
  `OpenClawFormFields.tsx:267,446`; `AppSwitcher.tsx:79-90` lacks `aria-pressed`/roving focus;
  `UsageDateRangePicker.tsx` has no grid keyboard handling; `UsageTrendChart.tsx` has no text
  alternative and declares `CustomTooltip` inside render (`:103`).
- **Proposal:** extend `check:a11y` to `Switch`/`Checkbox`/`SelectTrigger` labelling; roving
  tabindex on the app switcher; WAI-ARIA grid for the date picker; "view as table" for the chart.
- **AC:** `check:a11y` rule + tests for keyboard navigation.

#### A11Y-05 · Reduced motion, contrast and minimum text size — P2 · S
- **Evidence:** no `prefers-reduced-motion` handling anywhere (14 framer-motion files, 96
  `animate-spin/pulse`); 47 × `text-[10px]`, 2 × `text-[9px]`, 25 × `text-muted-foreground/30–/60`.
- **Proposal:** `<MotionConfig reducedMotion="user">` + `motion-reduce:` variants; 11 px floor;
  contrast audit of muted tokens in both themes; lint for text opacity < /70.
- **AC:** lint rule in CI; reduced-motion test.

#### I18N-04 · Validation and error strings outside the i18n catalogs — P1 · S
- **Evidence:** zod messages in Chinese for every user (`lib/schemas/provider.ts:8-44`, used by
  `ClaudeDesktopProviderForm.tsx:47`, `GrokBuildProviderForm.tsx:18`, `adapters/formSchema.ts:2`);
  `lib/query/queries.ts:152-156` classifies errors by matching "请求失败"; backend profile warnings
  are English-only `format!` (`services/profile.rs:340-445`) and slip past the CJK-based check.
- **Proposal:** zod `errorMap` through `t()`; error codes instead of string matching; profile
  warnings through `tr!`; extend `check-i18n-fallbacks` to CJK literals in `.ts` and the backend
  check to English-only user-facing `format!` in known paths.
- **AC:** checks fail on a planted string; ja validation message shown in ja.

#### I18N-05 · Plurals and locale-aware formatting — P2 · M
- **Evidence:** 0 `_one`/`_other` keys, 21 "(s)" strings in en; `lang→locale` mapping duplicated
  (`usage/format.ts:48-56`, `RequestDetailPanel.tsx:23-30`, `useDragSort.ts:23-28`, no `ja`);
  OS-locale formatting in `RequestLogTable.tsx:249`, `UnifiedSkillsPanel.tsx:65`,
  `SkillCard.tsx:92`, `ModelStatsTable.tsx:71`, `UsageHero.tsx:271`; hard-coded `zh-CN` collation
  (`useOmoModelSource.ts:224`, `useOpenClawModelOptions.ts:58`); 4 relative-time helpers; "$" +
  `toFixed`.
- **Proposal:** `useAppLocale()` (Number/DateTime/RelativeTime/PluralRules from the UI language);
  i18next plural keys; lint against bare `toLocaleString()`.
- **AC:** plural tests in en/ja; dates follow the UI language, not the OS.

### 3.8 Features

#### FEAT-11 · Enforce spend limits in the proxy — P1 · M
- **Evidence:** `limitDailyUsd`/`limitMonthlyUsd` are only read by a UI query
  (`services/usage_stats/limits.rs:7-94`); nothing in `proxy/` enforces them.
- **Proposal:** in `select_providers`, skip (failover) or 429 (single provider) a provider over its
  limit; surface "limit reached" on the card and in the tray; depends on PERF-10.
- **AC:** mock-upstream test — the request after the limit fails over / returns 429 with a clear
  message.

#### FEAT-12 · Diagnostics bundle and log retention — P1 · S
- **Evidence:** `bootstrap/logging.rs:31` deletes the previous log at every start; `:47-49`
  `KeepSome(2)` with a 1 GB cap; release builds strip symbols (`Cargo.toml:120`); the health report
  (`health_check.rs:52-60`) has no log tail.
- **Proposal:** keep `cc-switch.prev.log`, cap at 10–20 MB; "Export diagnostics" (redacted health
  report + log tail + crash summary + versions, zipped); upload split debug symbols in releases
  (REL-04).
- **AC:** after a crash and relaunch the previous log exists; the bundle contains no secrets (test).

#### FEAT-13 · Share a provider as a deep link; copy to another app — P2 · M
- **Evidence:** import exists (`ccswitch://`), export doesn't; no "copy to app".
- **Proposal:** "Share" creates a `ccswitch://` link (secrets omitted unless explicitly included,
  with a warning); "Copy to…" maps fields between apps via the registry.
- **AC:** round-trip test: share → import yields the same provider minus secrets.

#### FEAT-14 · Command palette and shortcut sheet — P2 · M
- **Evidence:** `cmdk` installed but used only by `OmoFormFields` / `ProfileSwitcher`; shortcuts
  scattered (`ProviderList.tsx:256`, `useAppNavigation.ts:127`, …) with no help.
- **Proposal:** Ctrl/Cmd+K palette (switch provider/app, open settings sections, run health check);
  `?` sheet; Ctrl+1…N for apps.
- **AC:** keyboard-only test: switch provider in ≤ 4 keystrokes.

#### FEAT-15 · Update-check setting and privacy statement — P2 · S
- **Evidence:** `contexts/UpdateContext.tsx:119-127` always checks 1 s after start; no privacy /
  outbound-hosts documentation.
- **Proposal:** "Check for updates automatically" setting; PRIVACY section listing outbound hosts
  (GitHub updater, models.dev, usage endpoints, configured providers) and stating there is no
  telemetry.
- **AC:** setting respected (test); doc page in en/zh/ja.

#### FEAT-16 · Session export and in-session find — P2 · S
- **Evidence:** sessions can be viewed and resumed but not exported; no find within a session.
- **Proposal:** export to Markdown/JSON (redacted); Ctrl+F inside `SessionDetail`.
- **AC:** export test; find highlights and scrolls to matches.

### 3.9 Quality and testing

#### QA-09 · Tests for the riskiest untested UI — P1 · L
- **Evidence (lcov line %):** 0% — `ProviderCard.tsx`, `ProviderActions.tsx`, `McpWizardModal.tsx`,
  `DatabaseUpgrade.tsx`, `UsageHero.tsx`, `UsageTrendChart.tsx`, `PricingConfigPanel.tsx`;
  < 10% — `BackupListSection.tsx` 3.4, `ProxyPanel.tsx` 4.2, `UsageDateRangePicker` 2.9,
  `lib/query/failover.ts` 8.1; untested — `ProfileSwitcher`, `SessionList` batch delete,
  `useToolLifecycle`, `HealthCheckPanel`, `FirstRunNoticeDialog`.
- **Proposal:** order: backup restore, DatabaseUpgrade, ProviderCard actions, session batch delete,
  proxy takeover toggles, profile apply; coverage ratchet in `vitest.config.ts`.
- **AC:** each listed file ≥ 60% lines; ratchet fails CI on regression.

#### QA-10 · Backend unit tests for transport and takeover internals — P1 · M
- **Evidence:** no unit tests in `proxy/server.rs`, `forwarder/send.rs`, `forwarder/retry.rs`,
  `services/proxy/{takeover,lifecycle,hot_switch}.rs` (integration only), `mcp/claude.rs`,
  `mcp/gemini.rs`, `bootstrap/startup_tasks.rs`; `hyper_client.rs` hand-writes HTTP (CONNECT,
  duplicate headers — `build_raw_request` drops extra values, `:657-684`) with one test.
- **Proposal:** unit tests for each; fix the duplicate-header drop.
- **AC:** each file has tests for its error paths; duplicate headers preserved.

#### QA-11 · End-to-end smoke test of the built app — P1 · L
- **Evidence:** no Playwright / tauri-driver; the manual walkthroughs of the last phase were done
  with xdotool on Xvfb.
- **Proposal:** tauri-driver (WebDriver) smoke on Linux CI: start, switch provider, open settings,
  deep-link import, proxy on/off with a mock upstream; screenshots as artifacts.
- **AC:** job green on Linux; runs in < 10 min.

#### QA-12 · Deterministic time in tests — P2 · S
- **Evidence:** wall-clock assertions (`usage_script.rs:826,840` `< 3s`), ~30 `sleep`s in Rust tests
  (`forwarder/tests.rs:320`, `database/pool_tests.rs`), real 2 s debounce in the FIX-07 tests,
  `vitest.config.ts:15` 20 s timeout.
- **Proposal:** injected clock / `tokio::time::pause`; `cargo nextest` with a flaky report;
  record job durations.
- **AC:** no test sleeps > 100 ms; suite time tracked in CI.

#### QA-13 · Real clients through the token-guarded proxy — P1 · M
- **Evidence:** only Claude Code CLI was verified end-to-end (mock upstream); Codex, Gemini CLI,
  Grok and Claude Desktop untested (carry-over).
- **Proposal:** a scripted harness (mock upstreams for Anthropic / Responses / Gemini) that installs
  each CLI in CI and runs one prompt through takeover, asserting token handling.
- **AC:** job green for Claude Code, Codex and Gemini CLI; Claude Desktop documented as manual.

#### QA-14 · Recorded bridge traffic to ≥ 200 cases (REF-04 carry-over) — P1 · S (+ access)
- **Evidence:** 166 recorded/vendor payloads (9 known real); capture tooling exists
  (`proxy/bridge_capture.rs`).
- **Proposal:** a maintainer with provider keys records a session per bridge direction with
  `CC_SWITCH_BRIDGE_CAPTURE_DIR`, reviews, appends; the corpus test enforces ≥ 200 recorded cases.
- **AC:** REF-04 closed; count asserted in the test.

### 3.10 Release engineering and CI

#### REL-01 · CI matrix cannot hang; macOS not a blocker — P0 · S
- **Evidence:** `ci.yml:99` uses `macos-latest`; no job sets `timeout-minutes`; macOS was cancelled
  three times without a runner; `concurrency` (`ci.yml:11-13`) cancels in-progress runs on `main`.
- **Proposal:** pin `macos-14`/`15`; job timeouts (backend 45, frontend 20 min); macOS on `main`,
  nightly or a PR label, non-required on PRs; `cancel-in-progress` only for pull requests; use the
  pinned toolchain (`dtolnay/rust-toolchain@1.95`) and `Swatinem/rust-cache`.
- **AC:** a missing macOS runner fails fast with a clear status; PR checks don't wait on it.

#### REL-02 · Release workflow: secret handling and least privilege — P0 · S
- **Evidence:** `release.yml:164` echoes the first 10 characters of the signing key on a format
  error; secrets spliced into shell (`:137,143,184-185,196,204`); `contents: write` for every
  build job (`:8-9`); third-party actions not pinned by SHA.
- **Proposal:** pass secrets via `env:`; remove the prefix echo; `contents: read` by default, write
  only in the publish jobs; pin actions by SHA.
- **AC:** actionlint/zizmor clean in CI.

#### REL-03 · Checksums, provenance and SBOM — P1 · M
- **Evidence:** only Tauri `.sig` files are published (`release.yml:550-567`).
- **Proposal:** `SHA256SUMS`, `actions/attest-build-provenance`, CycloneDX SBOM (cargo + npm);
  verification steps in SECURITY.md.
- **AC:** a release has all three; `gh attestation verify` documented and passing.

#### REL-04 · Windows code signing and debug symbols — P1 · M (+ certificate)
- **Evidence:** no Authenticode signing (`release.yml:260-271`, `tauri.conf.json:47-51`); symbols
  stripped (`Cargo.toml:120`).
- **Proposal:** Azure Trusted Signing or an OV/EV cert via `bundle.windows.signCommand`, verified
  in CI; upload split debug info / `.pdb` / `.dSYM` as release artifacts.
- **AC:** signed MSI and portable exe; symbols attached.

#### REL-05 · Update channel, release gate and packaging fixes — P1 · S
- **Evidence:** releases are published as `prerelease: true` (`release.yml:612`) while the updater
  reads `releases/latest` (`tauri.conf.json:65`), so updates need a manual promotion; `notes` is
  `"Release $TAG"` (`:690`); no tests or tag/version check before shipping; unused flatpak packages
  (`:69-70`); Flatpak lacks `org.freedesktop.secrets` and `MimeType=x-scheme-handler/ccswitch`
  and grants `--filesystem=home`; AppImage deep-link handler keeps a stale `Exec` path
  (`bootstrap/deeplink.rs:179-193`).
- **Proposal:** a "promote" workflow (or stable/beta endpoints); real notes from
  `docs/release-notes`; a preflight job (version matches tag, CI green on the SHA); fix the Flatpak
  manifest and desktop file; re-register the handler when `Exec` differs from the current binary.
- **AC:** a dry-run release passes preflight; Flatpak build reaches the keychain.

#### REL-06 · Supply-chain checks and dependency policy — P2 · S
- **Evidence:** no `sources` check in `cargo deny` (`ci.yml:199`, `deny.toml`), `unmaintained =
  "workspace"`; no npm audit / osv-scanner; Dependabot groups everything into one PR per ecosystem;
  `packageManager`/`engines` missing from `package.json`.
- **Proposal:** `[sources]` crates.io-only, unmaintained for all deps (with an ignore list);
  `pnpm audit --prod --audit-level high` or osv-scanner; split Dependabot groups (security / patch /
  minor / major); add `packageManager` and `engines`.
- **AC:** CI job for npm audit; deny sources check enabled.

### 3.11 Documentation

#### DOC-03 · User manual for last phase's features — P1 · M
- **Evidence:** no user docs for the secret vault/keychain fallback, proxy access & device tokens and
  LAN mode, sync encryption, `cc-switch profile apply`, directory rules, capture mode; `CHANGELOG.md`
  stops at 3.17.0.
- **Proposal:** pages in en/zh/ja under `docs/user-manual/`; an Unreleased changelog section.
- **AC:** every FEAT ticket of the previous roadmap has a user-facing page or section.

#### DOC-04 · Contributor docs match the toolchain and CI — P2 · S
- **Evidence:** `CONTRIBUTING.md:23-24`, `README.md:442,444` say Node 18+ / Rust 1.85+ (repo pins
  Rust 1.95, CI Node 22); the command table (`CONTRIBUTING.md:37-47`) omits `check:i18n`,
  `check:a11y`, `test:coverage`, the unwrap ratchet, `cargo deny`, `--features test-hooks`,
  `CC_SWITCH_DISABLE_KEYCHAIN`; `docs/architecture.md:97` describes a CI command CI doesn't run;
  `SECURITY.md:97` still describes the pre-SEC-05 template escaping; stray root files
  (`deplink.html`, `session-manager.md`).
- **Proposal:** fix the docs; a `pnpm check:all` that mirrors CI; integration tests never touch the
  real keychain by default (set `CC_SWITCH_DISABLE_KEYCHAIN` in test support or a cargo `[env]`).
- **AC:** a fresh clone following CONTRIBUTING passes `pnpm check:all` without touching the OS
  keychain.

#### DOC-05 · Release and key-custody runbook — P2 · S
- **Evidence:** no documentation of updater key custody/rotation (`tauri.conf.json:63`), promotion,
  notarisation or Windows signing.
- **Proposal:** "Releasing" section in `docs/architecture.md` (or `docs/releasing.md`).
- **AC:** a maintainer can cut a release from the doc alone (reviewed by a second maintainer).

---

## 4. Summary

| Group | Tickets | P0 | P1 | P2 |
|---|---:|---:|---:|---:|
| Fixes (FIX-19…38) | 20 | 9 | 10 | 1 |
| Security (SEC-07…14) | 8 | 2 | 5 | 1 |
| Performance (PERF-04…12) | 9 | 0 | 7 | 2 |
| Refactors (REF-20…27) | 8 | 0 | 0 | 8 |
| UX (UX-01…10) | 10 | 3 | 5 | 2 |
| A11Y / I18N | 5 | 0 | 3 | 2 |
| Features (FEAT-11…16) | 6 | 0 | 2 | 4 |
| Quality (QA-09…14) | 6 | 0 | 5 | 1 |
| Release / CI (REL-01…06) | 6 | 2 | 3 | 1 |
| Docs (DOC-03…05) | 3 | 0 | 1 | 2 |
| **Total** | **81** | **16** | **41** | **24** |

Dependencies worth noting: FEAT-11 needs PERF-10; UX-03 and A11Y-03 should land together; UX-04
pairs with FIX-27 and REL-05 (Flatpak keychain); QA-13 builds on QA-11's harness; REF-20 is easier
after PERF-06.

## 5. Status

Implemented on `claude/brave-heisenberg-x4ruww`, then checked by four independent read-only audits at `56cb3336`. Every gap the audits found was fixed in a follow-up batch and merged at `3aebb9bc`. Gates at that commit, run locally:

- `cargo nextest run --profile ci`: 2739 passed, 0 failed, 0 flaky.
- clippy `-D warnings`: clean on Linux and on `x86_64-pc-windows-gnu`.
- Unwrap ratchet: 36 (baseline 36).
- `pnpm test:coverage`: 184 files and 1241 tests passed. Coverage is 80.9% lines, 81.6% branches and 65.6% functions; the ratchet was raised to these numbers.
- typecheck, lint, format, `check:i18n`, `check:a11y`, `check:knip`, `check:test-sleeps`: all pass.
- `pnpm audit --prod --audit-level high`: clean.
- e2e against `pnpm tauri build --debug --no-bundle`: smoke 10/10. Real clients 14/14 with claude 2.1.333, codex 0.172.0 and gemini-cli 0.71.1.

GitHub Actions is disabled on the repository, so none of this has run in CI.

Legend:
- ✅ done, acceptance criteria verified locally.
- 🟡 done in code, but one criterion needs a credential, another OS, a real release or a human.
- ⛔ blocked on access.

| ID | Status | Evidence / remaining |
|---|---|---|
| FIX-19 | ✅ | `fix19_claude_edit_during_takeover_survives_release`, `fix19_codex_toml_edit_and_comments_survive_release` (`release_merge.rs`) |
| FIX-20 | ✅ | Staged restore: `fix20_failed_migration_leaves_live_db_byte_identical`, `fix20_corrupt_backup_is_rejected_with_localized_error` |
| FIX-21 | ✅ | `fix21_corrupt_row_survives_switch_unchanged_and_is_read_only`, `fix21_corrupt_meta_is_marked_not_defaulted`; `ProviderDataStateBadge.test.tsx` |
| FIX-22 | ✅ | JSON5/JSONC Gemini settings: `fix22_jsonc_settings_are_kept_on_every_write_path`, `fix22_unparseable_settings_are_never_replaced`. Comments are preserved only in the `.bak` when the file is rewritten (documented). |
| FIX-23 | ✅ | `fix23_atomic_write_through_symlink_keeps_link_and_updates_target`, `fix23_dangling_and_looping_links`, `fix23_sweep_covers_symlink_target_dirs` |
| FIX-24 | ✅ | Conditional uploads, content-addressed artifacts with the manifest written last (a6995297, c2b6eaa7); conflict UI in `WebdavSyncSection.test.tsx` |
| FIX-25 | ✅ | `SwitchUndo` also restores the common-config snippet: `fix25_failing_live_write_restores_the_common_config_snippet`, `fix25_failing_live_write_leaves_db_settings_and_live_unchanged`, `fix25_concurrent_switches_for_non_takeover_app_serialize` |
| FIX-26 | ✅ | Schema v18 byte offsets, v20 Codex `parse_state`: `fix26_resumes_at_byte_offset_and_stops_at_last_newline`, `fix26_truncated_or_rotated_file_restarts_from_the_start` |
| FIX-27 | ✅ | `fix27_deleting_provider_removes_its_vault_entries`, `fix27_startup_sweep_removes_orphans_only`; keyUnavailable marker in the UI |
| FIX-28 | ✅ | `HalfOpenPermit`: `dropping_a_probe_future_frees_the_half_open_slot`, `permit_is_released_once_and_never_frees_a_later_probe` |
| FIX-29 | ✅ | Stream verdicts reach the breaker: `provider_that_drops_every_stream_halfway_opens_its_breaker` (deterministic under nextest) |
| FIX-30 | ✅ | Sliding window with one shared default: `window_forgets_outcomes_older_than_its_span` |
| FIX-31 | ✅ | `timeout_policy.rs`: `idle_timeout_applies_on_both_transports` |
| FIX-32 | ✅ | `header_case_tap.rs`; `malformed_client_json_is_a_bad_request` covers both Gemini routes |
| FIX-33 | ✅ | `services/auto_sync.rs`, a generic module that ignores its own writes; edits made during a download are uploaded afterwards (ca3d8848) |
| FIX-34 | ✅ | One `~/.claude.json` write per projection, key order kept, DB rolled back on failure (6dcab7ac) |
| FIX-35 | ✅ | `run_blocking` for 79 commands; `run_blocking_keeps_other_tasks_running`; 10k-file sync measurement (114db00d) |
| FIX-36 | ✅ | `symlink_loops_and_escaping_links_are_skipped` (`services/skill`) |
| FIX-37 | 🟡 | `fix37_sigterm_during_takeover_restores_live_configs` (Linux). The macOS and Windows shutdown paths are untested. |
| FIX-38 | ✅ | `fix38_deleted_provider_does_not_fail_the_health_flush`, `fix38_health_batch_skips_rows_of_deleted_providers` |
| SEC-07 | ✅ | `empty_host_provider_gaining_a_host_requires_approval`, `added_or_changed_mcp_commands_require_approval`, `env_only_change_and_reenabled_mcp_server_require_approval` |
| SEC-08 | ✅ | `sec08_sync_keeps_device_local_tokens_and_bind_address` covers the access token, the Desktop gateway token, the bind address and the LAN TLS settings |
| SEC-09 | 🟡 | LAN TLS (rcgen), per-peer backoff keyed per IPv4 address or IPv6 /64 and capped at 4096 peers, 32 concurrent handshakes; `/claude-desktop/*` follows the remote-peer rules, including LAN-off. Tests: `bad_tokens_from_one_peer_are_throttled_and_logged_once`, `lan_tls_listener_serves_https_with_the_pinned_certificate`, `desktop_gateway_refuses_remote_peers_while_lan_clients_are_disabled`. Remaining: manual test from a second device. |
| SEC-10 | ✅ | `custom_template_refuses_metadata_and_lan_by_default`, `oversize_usage_responses_fail_cleanly` |
| SEC-11 | 🟡 | Hermes installer pinned to f97608f1; `installer_urls_are_allow_listed_and_pinned`. Remaining: on Windows the confirm dialog shows the base64 `-EncodedCommand` and an empty source list. |
| SEC-12 | 🟡 | `sec12_new_db_backup_and_export_are_owner_only`, `sec12_fix_permissions_tightens_files_and_directories`. Remaining: the Windows ACL report needs a real NTFS profile. |
| SEC-13 | ✅ | CSP pinned in `tauriSecurityConfig.test.ts`; the e2e smoke test passes 10/10 against a real debug build with that CSP. |
| SEC-14 | ✅ | `capture_files_are_private_and_capped`, `crash_log_is_capped_in_bytes`, `panic_messages_are_redacted` |
| PERF-04 | ✅ | 1 DB access per 20 proxied requests (`steady_state_proxying_costs_at_most_one_db_read_per_request`); pooled p99 51.6 µs (debug) |
| PERF-05 | ✅ | Raw pool plus `TCP_NODELAY`: `sequential_raw_requests_reuse_one_connection`, `back_to_back_requests_reuse_the_returning_connection` (0.09 s, no longer flaky) |
| PERF-06 | ✅ | Every SSE path uses the linear, capped `sse::Codec`; `bridges_frame_large_bodies_in_linear_time` (1 MB 99 ms, 2 MB 205 ms); bridge corpora byte-identical |
| PERF-07 | ✅ | `concurrent_results_give_exact_health_and_batched_writes` |
| PERF-08 | ✅ | `maintenance_truncates_the_wal`; 505 MB DB: WAL 0.0 MB after the TRUNCATE checkpoint |
| PERF-09 | 🟡 | Backup and integrity check run on reader connections; longest writer wait 931 ms (debug, loaded box). Remaining: re-measure on an idle release build. |
| PERF-10 | ✅ | `spend_query_plan_uses_indexes`, `like_wildcards_in_model_ids_match_exactly` |
| PERF-11 | ✅ | `ProviderListPolling` (0 health IPC with the proxy stopped); failover queue uses one batched per-app query |
| PERF-12 | ✅ | `SessionListVirtualization` (5,000 sessions); initial bundle 1,322 KB against a 1,420 KB limit |
| REF-20 | ✅ | All `src/proxy` files ≤ 800 lines with no exceptions; aggregators on the IR checked against an oracle; corpora byte-identical. The Chat aggregator stays outside the IR on purpose. |
| REF-21 | ✅ | One `log_usage` path; `app_id_string_comparisons_are_detected` |
| REF-22 | ✅ | `ProxyServiceError`/`DomainError`; `service_has_no_string_errors` finds 0. Non-proxy modules (terminal, subscription, coding_plan, …) still have 54 `Result<_, String>`; tracked as follow-up. |
| REF-23 | ✅ | Pricing seed moved to JSON, identical to the old literals (174 + 27 rows); crate file guard ≤ 1500 lines |
| REF-24 | ✅ | knip 6.45.1 in CI; `KeyedMutex`; MCP v3.6 removed; `limit_daily_usd` dropped (v19) |
| REF-25 | ✅ | `useModelListEditor.test.tsx` |
| REF-26 | ✅ | Largest `.tsx` 572 lines; `componentSize.test.ts` guards 600 |
| REF-27 | ✅ | `providerAppBranching.test.ts`; the session app filter comes from the registry |
| UX-01 | ✅ | `QueryErrorStates.test.tsx`, `queryClientToast.test.tsx` |
| UX-02 | ✅ | `UnsavedChangesGuard.test.tsx` covers add and edit modes |
| UX-03 | ✅ | `FullScreenPanel.test.tsx` (nested Esc, scroll lock) |
| UX-04 | ✅ | `SecretVaultStatus.test.tsx` |
| UX-05 | ✅ | `DestructiveActions.test.tsx` covers single and bulk undo |
| UX-06 | ✅ | `RequestLogTable.ux06.test.tsx` |
| UX-07 | ✅ | `ListToolbar` on providers, MCP, skills and prompts; provider bulk delete (guarded, undoable) and failover-queue actions; content search across sessions |
| UX-08 | ✅ | No Save buttons in Settings (`useAutoSave`); the test expands every section; cross-tab search |
| UX-09 | ✅ | `DeepLinkImportDialog.test.tsx` (consent, queue, no partial import; command fields removed and listed) |
| UX-10 | ✅ | `useDragSort.test.tsx` |
| A11Y-03 | ✅ | Radix-based `FullScreenPanel`; toasts stay clickable over modals (`ToasterInModal.test.tsx`). Keyboard users cannot Tab to a toast while a modal is open (focus trap); design follow-up. |
| A11Y-04 | ✅ | `check-form-control-labels.mjs` in `check:a11y`; `keyboardNavigation.test.tsx` |
| A11Y-05 | ✅ | ESLint text-size and contrast rule; reduced motion stops transitions, spinners keep turning (`reducedMotion.test.tsx`) |
| I18N-04 | ✅ | `validationMessages.test.tsx`, `backendEnglishMessages.test.ts`, `errorCode` |
| I18N-05 | ✅ | `pluralsAndLocale.test.tsx`, `collation.test.ts`; locale currency ticks |
| FEAT-11 | ✅ | `request_after_spend_limit_fails_over`, `request_after_spend_limit_is_refused_with_429` |
| FEAT-12 | ✅ | `previous_log_survives_a_relaunch`, `bundle_contains_no_secrets` (includes gateway, proxy and GitHub tokens) |
| FEAT-13 | ✅ | Share links strip header, URL and auth credentials (one test per app); imports drop command-bearing fields and list them (`import_safety.rs`). A shared Codex provider no longer carries its `mcp_servers`. |
| FEAT-14 | ✅ | `CommandPalette` tests (switch a provider in 3 keystrokes, shortcut sheet) |
| FEAT-15 | ✅ | `UpdateAutoCheck`; privacy page lists every host (en/zh/ja). Remaining: native-speaker review of zh and ja. |
| FEAT-16 | ✅ | `markdown_has_header_roles_and_no_secrets`, `export_rejects_source_outside_provider_roots`, `export_file_is_private`; `SessionDetailFind` |
| QA-09 | ✅ | Coverage ratchet with per-file floors; every listed file ≥ 60% |
| QA-10 | ✅ | Transport, takeover and MCP error-path tests; `connection_errors_are_retryable_forward_failures` passes under nextest (rustls provider installed in production code) |
| QA-11 | 🟡 | `tests/e2e/smoke.mjs` 10/10 in 3.6 s locally. Remaining: "green on Linux CI in < 10 min" needs Actions enabled. |
| QA-12 | ✅ | `check:test-sleeps` also flags non-literal durations; no test sleeps over 100 ms; wall-clock asserts removed |
| QA-13 | 🟡 | `real-clients.mjs` 14/14 locally for Claude Code, Codex and Gemini; `docs/qa/qa-13-real-clients.md`. Remaining: CI run; Claude Desktop is manual (macOS/Windows). |
| QA-14 | ⛔ | Recorded corpus unchanged at 409 cases from 166 payloads. Needs real API keys (declined), so REF-04 stays partial. |
| REL-01 | 🟡 | `ci-macos.yml` with a queue watchdog; timeouts; `workflows.test.ts`. Remaining: runner and branch-protection behaviour can only be checked on GitHub. |
| REL-02 | ✅ | actionlint and zizmor (offline) clean; actions SHA-pinned and checked against their tags; least-privilege permissions |
| REL-03 | 🟡 | `SHA256SUMS`, CycloneDX SBOMs and attestation steps; verified with dummy assets. Remaining: a real tagged release. |
| REL-04 | 🟡 | Windows signing script; `.pdb`, `.dSYM` and Linux split debug info (`objcopy`) published. Remaining: a code-signing certificate. |
| REL-05 | 🟡 | Preflight with dry run, `release-promote.yml`, Flatpak secrets permission, deep-link MIME type. Remaining: an Actions dry run and a Flatpak keychain check. |
| REL-06 | ✅ | `cargo deny` sources check; npm audit job passes after the zod 4.6.7 and smol-toml 1.9.1 upgrades. One moderate i18next advisory remains until a major upgrade. |
| DOC-03 | ✅ | `docs/user-manual/{en,zh,ja}/6-security/`; `userManual.test.ts` |
| DOC-04 | ✅ | `check:all` runs `test:coverage`, as CI does; docs match the toolchain |
| DOC-05 | 🟡 | `docs/releasing.md` runbook. Remaining: review by a second maintainer. |

Totals: 68 ✅, 12 🟡, 1 ⛔.
