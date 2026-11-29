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
* **Long-lived state** (breakers, Gemini shadow, Codex chat history, failover hysteresis) lives in `ProxySharedState` and survives proxy restarts.
* **Network exposure**: binding to a non-loopback address requires remote clients to send the per-install access token (`proxy/access.rs`).

## Threading

* Synchronous commands run on the Tauri main thread — avoid blocking IO there. Heavy provider commands are `async` and move work onto the blocking pool (`commands/provider.rs::run_blocking`).
* SQLite access is synchronous behind one `Mutex<Connection>` (WAL mode). Hot proxy reads go through `database::ReadCache`; usage inserts run in `spawn_blocking`.

## Frontend

* Server state: `@tanstack/react-query` hooks in `src/lib/query/*` and `src/hooks/*`.
* All IPC goes through `src/lib/tauri.ts` (`invoke`, `CommandError`, `getErrorCode`).
* i18n: `src/i18n/locales/{en,ja,zh,zh-TW}.json`; `pnpm i18n:check` enforces key parity.
