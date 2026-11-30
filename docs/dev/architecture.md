# Architecture

CC Switch is a Tauri v2 desktop app: a React 18 + TypeScript UI (`src/`) on top of a Rust backend (`src-tauri/src/`). The backend owns all state; the UI talks to it only through Tauri commands.

```
┌──────────── React UI (src/) ────────────┐
│ views/components ─ react-query hooks    │
│        │                                │
│  src/lib/api/*  ──►  src/lib/tauri.ts   │  invoke() + CommandError normalisation
└───────────────────────│─────────────────┘
                        ▼  Tauri IPC (JSON)
┌──────────── Rust backend (src-tauri/src/) ───────────────────────────────┐
│ commands/*      thin #[tauri::command] wrappers (validation, threading)  │
│ services/*      business logic (provider, proxy, mcp, skills, sync, ...) │
│ database/*      SQLite (rusqlite) — single source of truth (SSOT)        │
│ *_config.rs     per-app live-config readers/writers (Claude, Codex, ...) │
│ app_adapter.rs  registry of supported apps + capabilities                │
│ proxy/*         local HTTP proxy (failover, protocol bridges, usage)     │
└──────────────────────────────────────────────────────────────────────────┘
```

## Core model: SSOT database → live configs

* Providers, MCP servers, skills, prompts and settings live in `~/.cc-switch/cc-switch.db`.
* Each app (Claude Code, Codex, Gemini CLI, Grok Build, OpenCode, OpenClaw, Hermes, Claude Desktop) has a **live config** on disk that the CLI itself reads (e.g. `~/.claude/settings.json`, `~/.codex/config.toml` + `auth.json`).
* *Switching* a provider = write the provider's settings (plus the app's common-config snippet) into the live config. See `services/provider/switch.rs` and `services/provider/live/`.
* *Additive* apps (OpenCode, OpenClaw, Hermes) keep several providers in the live config at once instead of one current provider.
* All config writes go through `config::atomic_write` (temp file + fsync + rename; new files `0600`). `clippy.toml` forbids raw `std::fs::write` outside tests.
* `config::capture_writes` runs writers as a dry run: `atomic_write` / `delete_file` record instead of writing, and readers that use `config::read_to_string_overlaid` / `overlay_exists` see the recorded state. `ProviderService::preview_switch` uses it to show a masked per-file diff before a switch (UX-07). New live-config readers should use the overlay helpers.
* `atomic_write` also records a fingerprint of every file it writes (`config::own_writes`). `services/live_watch.rs` watches the live configs (notify, debounced) and reports only changes that do not match CC Switch's own last write (UX-08).

## Local proxy (`proxy/`)

```
client CLI ──► server.rs (hyper accept loop, access control, header-case recording)
                 │
                 ▼
          handlers/{claude,codex,gemini}.rs ── RequestContext (config snapshot, provider list)
                 │
                 ▼
          forwarder/retry.rs  ── tries providers in failover order
                 │               (circuit_breaker.rs, provider_router.rs, spend limits)
                 ▼
          forwarder/attempt.rs ── model mapping, body transform, headers, transport
                 │                  (hyper_client.rs raw-write path w/ pooling, or reqwest)
                 ▼
          providers/transform_*.rs / streaming_*.rs  protocol bridges
          (Anthropic ⇄ Chat ⇄ Responses ⇄ Gemini; SSE via sse.rs)
                 │
                 ▼
          response_processor.rs ── usage collection → usage/logger.rs (SQLite)
```

* **Takeover**: when the proxy "takes over" an app, its live config is rewritten to point at the proxy with the placeholder key `PROXY_MANAGED`; the original is backed up and restored on stop (`services/proxy/`).
* **Failover**: with auto-failover on, providers in the failover queue are tried in order; each has a circuit breaker (sliding-window error rate + consecutive failures). Automatic live-config switches have a 5-minute dwell (`failover_switch.rs`).
* **Failover policy** (`FailoverPolicy`, JSON in the `settings` table under `failover_policy.<app>`) also controls:
  * **Rate-limit parking** (PX-01, `rate_limit.rs`): a 429/503 with `Retry-After` / `anthropic-ratelimit-*-reset` / `x-ratelimit-reset-*` parks the provider in its breaker until the reset (1 s – 1 h) instead of counting a failure. The UI shows "rate limited until HH:MM" (`CircuitBreakerStats.rateLimitedUntil`).
  * **Balancing** (PX-06, `balancing.rs`): `ordered` (queue order), `weighted` (static weights; others stay as fallbacks) or `fastest` (EWMA of time-to-first-byte from real traffic and health probes). Breaker, park and spend-limit filtering runs first.
  * **Sticky sessions** (PX-07): a conversation (client session id, else a hash of system prompt + first message) is pinned to the provider that served it for `stickyTtlSeconds`; it only moves when that provider is unavailable or fails.
  * **Concurrency limits** (PX-08): per-provider semaphores; a full provider is skipped, the last candidate waits up to `queueTimeoutMs`. The slot is held until the response body ends.
  * **All providers down** (PX-14): the client gets a 503 in its own protocol (Anthropic `overloaded_error`, OpenAI `error.code`, Gemini `UNAVAILABLE`) naming the providers and the next probe time, plus `Retry-After`. An opt-in emergency provider is appended as the last resort and ignores breakers and the attempt cap.
* **Long-lived state** (breakers, Gemini shadow, Codex chat history, failover hysteresis) lives in `ProxySharedState` and survives proxy restarts.

### Upstream connections (PX-13)

* Anthropic-format Claude providers use the raw HTTP/1.1 path in `hyper_client.rs` (exact header casing, pooled keep-alive connections). Everything else uses the shared reqwest client (HTTP/1.1, pooled).
* `prewarm.rs` opens one pooled connection per routable provider (failover queue, or the current provider) when the proxy starts, after a provider switch and when failover / the queue changes, so the first request skips TCP + TLS setup (`prewarm_cuts_first_request_ttfb` e2e). Raw-path providers get an idle connection put into the raw pool; reqwest-path providers get a credential-less `HEAD` on the base URL.
* **HTTP/2: evaluated, not adopted.** (1) HTTP/2 lowercases header names on the wire, which defeats the header-case fidelity the raw path exists for (PRX-05), and the Anthropic-format upstreams are exactly the ones that need it. (2) The reqwest path would need the `http2` feature and ALPN; relays in front of OpenAI-compatible APIs are inconsistent about h2 with long-lived SSE, so a regression is likely for little gain. (3) The first-request cost was the handshake, which pooling plus pre-warming already removes; CLI workloads stay well within HTTP/1.1 keep-alive pools (8 idle connections per host). Revisit if a provider requires h2 or connection counts become a problem.
* **Network exposure**: binding to a non-loopback address requires remote clients to send the per-install access token (`proxy/access.rs`).

## Sync, teams and backups (N3)

* **Merge sync** (`services/sync_merge.rs`, TS-01): records (`services/sync_records.rs`) are compared three-way — local hash, remote hash (from the remote `db.sql`), and the base hash at the last sync in `sync_changelog`. One-sided changes merge automatically; true conflicts are returned to the UI (`SyncConflictDialog`) and resolved per record. The merged database is uploaded as a normal snapshot (plus `changelog.json`), so older clients still read it. Transports implement `SyncTransport` (`services/sync_transport.rs`: WebDAV, S3, memory for tests). The legacy whole-snapshot mode stays behind `syncMode = "snapshot"` for one release.
* **Background sync** (`services/sync_poll.rs`, TS-02): polls the manifest hash, pulls only when it changed and nothing local is unsynced; exponential backoff on errors.
* **Devices / passphrase rotation** (TS-05): `devices.json` next to the manifest; rotation re-encrypts every artifact and stamps `passphraseRotatedAt` so other devices get `sync.passphrase_rotated`.
* **Team bundles** (`services/team_bundle.rs`, TS-03), **git export** (`services/git_export.rs`, TS-04), **scheduled encrypted backups** (`services/scheduled_backup.rs`, TS-06) and **key rotation** (`services/key_rotation.rs`, TS-07).

## Threading

* Synchronous commands run on the Tauri main thread — avoid blocking IO there. Heavy provider commands are `async` and move work onto the blocking pool (`commands/provider.rs::run_blocking`).
* SQLite access is synchronous behind one `Mutex<Connection>` (WAL mode). Hot proxy reads go through `database::ReadCache`; usage inserts run in `spawn_blocking`.

## Frontend

* Server state: `@tanstack/react-query` hooks in `src/lib/query/*` and `src/hooks/*`.
* All IPC goes through `src/lib/tauri.ts` (`invoke`, `CommandError`, `getErrorCode`).
* i18n: `src/i18n/locales/{en,ja,zh,zh-TW}.json`; `pnpm i18n:check` enforces key parity.
