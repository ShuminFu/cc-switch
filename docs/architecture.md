# CC Switch Architecture

This page is a contributor-oriented map of the codebase. It describes how the pieces fit together, not every feature. For user-facing documentation see `docs/user-manual/`.

## Processes and layers

CC Switch is a [Tauri 2](https://tauri.app) desktop app:

- **Frontend** (`src/`): React 18 + TypeScript, TanStack Query for server state, react-hook-form + zod for forms, Radix/shadcn UI, i18next (`src/i18n/locales/{en,zh,zh-TW,ja}.json`).
- **Backend** (`src-tauri/src/`): Rust. Exposes about 290 `#[tauri::command]`s (registered in `lib.rs`), owns all file I/O, the SQLite database, and the local HTTP proxy.

The frontend never touches files directly. It calls commands through the thin wrappers in `src/lib/api/*.ts`.

## Apps, providers and "live" configs

An **app** (`AppType` in `app_config.rs`) is a CLI or desktop client CC Switch manages: Claude Code, Claude Desktop, Codex, Gemini CLI, Grok Build, OpenCode, OpenClaw and Hermes.

A **provider** is a named configuration for an app, such as an API endpoint, key and models.

- The **database is the source of truth** for providers, MCP servers, prompts, skills and projects (`database/`, schema version in `database/mod.rs`, migrations in `database/schema.rs`).
- The **live config** is each app's own file, for example `~/.claude/settings.json`, `~/.codex/config.toml` + `auth.json`, or `~/.gemini/.env`. CC Switch *projects* the current provider (and enabled MCP servers) into it when you switch. Per-app read/write code lives in `*_config.rs` modules and `services/provider/live.rs`.
- **Switch-mode apps** (Claude, Codex, Gemini, …) have one active provider. **Additive-mode apps** (`AppType::is_additive_mode`: OpenCode, OpenClaw, Hermes) keep several providers in their live config, keyed by a user-editable provider key. The frontend mirror of this table is `src/config/appCapabilities.ts`.
- All writes to user files go through `config::atomic_write` / `atomic_write_private`: a temp file is written with `O_EXCL`, fsynced, renamed over the target, and the directory fsynced. Existing permissions are preserved, and new secret-bearing files get `0600`.

## Local proxy

`proxy/` is an axum app served by a manual hyper accept loop (`proxy/server.rs`). The loop preserves header casing and records the peer address.

```
client CLI ─▶ request_guard ─▶ handlers (per protocol) ─▶ provider_router (pick provider,
                                                            circuit breaker, failover)
                                   │                          ▼
                                   │                      forwarder (auth injection, rectifier
                                   │                      retries, URL rewrites)
                                   ▼                          ▼
                            protocol bridges            upstream API
                    (proxy/providers/transform_*.rs,
                     streaming_*.rs)
                                   ▼
                     usage logger (proxy/usage/) ─▶ SQLite (blocking pool)
```

- `request_guard.rs` is the security boundary: Host/Origin/content-type checks and the LAN token. See `SECURITY.md`.
- **Takeover** (`services/proxy.rs`) rewrites an app's live config to point at the proxy. The original is backed up in the `proxy_live_backup` table, and crash recovery restores it if the app exits uncleanly. Start and stop are serialized by a lifecycle lock, and per-app switch locks serialize switching against takeover.
- **Failover** decisions are de-duplicated per app (`proxy/failover_switch.rs`).

## Database

- One `rusqlite` connection behind a mutex. WAL mode and `busy_timeout` are enabled for the default config dir. Heavy queries (usage statistics) and proxy usage writes run on the blocking pool, never on the UI thread or tokio workers.
- **Migrations** are sequential `user_version` steps inside a savepoint. A pre-migration backup is taken *before any DDL*, and a failed backup aborts the upgrade. `database/tests.rs::migrated_legacy_schema_matches_fresh_install` asserts that databases migrated from historical schemas end up identical to a fresh install.
- **Sync / import**: `services/sync_protocol.rs` builds `db.sql` + `skills.zip` snapshots for WebDAV and S3, optionally encrypted (`services/sync_crypto.rs`). Imports run under a SQLite authorizer (`database/backup.rs`).

## Frontend structure

- `src/App.tsx` is the shell (view routing, startup checks, event bridge). Heavy views (sessions, usage dashboard, usage-script editor) are `React.lazy` chunks.
- `src/components/providers/forms/ProviderForm.tsx` plus the per-app `*FormFields.tsx` hold the provider editor.
- `src/config/*ProviderPresets.ts` hold the provider presets per app.
- Hooks in `src/hooks/` and query/mutation definitions in `src/lib/query/`.

## How to add …

**A new app**

1. Add an `AppType` variant (`app_config.rs`) and its live-config module (`<app>_config.rs`): paths, read, write (atomic), and takeover/placeholder handling if it supports the proxy.
2. Wire it into `services/provider/live.rs` and, if applicable, `services/proxy.rs`.
3. Add its `AppId` in `src/lib/api/types.ts`, its capabilities in `src/config/appCapabilities.ts`, its presets file and form fields.
4. Add locale strings to all four locale files (`pnpm check:i18n` enforces parity).

**A new provider preset / vendor**

Add an entry to the relevant `src/config/<app>ProviderPresets.ts`, and a pricing row in `seed_model_pricing` (`database/schema.rs`) if the models are new.

## Quality gates

- `pnpm typecheck`, `pnpm lint` (ESLint with a warning ratchet), `pnpm format:check`, `pnpm check:i18n`, `pnpm test:unit`
- `cargo fmt --check`, `cargo clippy -- -D warnings` (`clippy::await_holding_lock` is denied crate-wide), `cargo test --features test-hooks`
