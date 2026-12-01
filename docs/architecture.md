# CC Switch Architecture

This page is a contributor-oriented map of the codebase. It describes how the pieces fit together, not every feature. For user-facing documentation see `docs/user-manual/`.

## Processes and layers

CC Switch is a [Tauri 2](https://tauri.app) desktop app:

- **Frontend** (`src/`): React 19 + TypeScript, TanStack Query for server state, react-hook-form + zod for forms, Radix/shadcn UI, i18next (`src/i18n/locales/{en,zh,zh-TW,ja}.json`; English is bundled as the fallback, the active language is loaded on demand).
- **Backend** (`src-tauri/src/`): Rust. Exposes about 290 `#[tauri::command]`s (registered in `lib.rs`), owns all file I/O, the SQLite database, and the local HTTP proxy.

The frontend never touches files directly. It calls commands through the thin wrappers in `src/lib/api/*.ts`.

## Apps, providers and "live" configs

An **app** (`AppType` in `app_config.rs`) is a CLI or desktop client CC Switch manages: Claude Code, Claude Desktop, Codex, Gemini CLI, Grok Build, OpenCode, OpenClaw and Hermes.

A **provider** is a named configuration for an app, such as an API endpoint, key and models.

- The **database is the source of truth** for providers, MCP servers, prompts, skills and projects (`database/`, schema version in `database/mod.rs`, migrations in `database/schema.rs`).
- The **live config** is each app's own file, for example `~/.claude/settings.json`, `~/.codex/config.toml` + `auth.json`, or `~/.gemini/.env`. CC Switch *projects* the current provider (and enabled MCP servers) into it when you switch. **Projection rule:** the database owns MCP servers; after any live rewrite only the affected app's MCP section is re-projected, and a projection failure is a warning, never a failed switch.
- **One registry per app** (`services/app_registry.rs`, `AppLiveConfig`): every service asks `app_registry::get(&app)` for the app's live read/write, takeover (apply / detect / strip placeholders), additive provider handling, MCP sync, config paths and capabilities. The per-app behaviour lives in the `*_config.rs` modules and the `AppLive` / `TakeoverLive` / `AdditiveLive` implementations it names.
- **Switch-mode apps** (Claude, Codex, Gemini, …) have one active provider. **Additive-mode apps** (`AppType::is_additive_mode`: OpenCode, OpenClaw, Hermes) keep several providers in their live config, keyed by a user-editable provider key. The capability table is served by `get_app_capabilities`; the frontend reads the same table from `src/config/appCapabilities.json`, and a backend test fails if the two differ.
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

- `request_guard.rs` + `access_token.rs` are the security boundary: Host/Origin/content-type checks, and every route except `GET /health` needs the per-install access token (or a revocable device token for LAN clients). Takeover writes the token into each client's config. See `SECURITY.md`.
- **Routing data** (failover queue, current provider, proxy config) is read through the read-only pool and cached per app; the cache is invalidated by a generation counter bumped from the SQLite update hook.
- **Takeover** (`services/proxy.rs`) rewrites an app's live config to point at the proxy. The original is backed up in the `proxy_live_backup` table, and crash recovery restores it if the app exits uncleanly. Start and stop are serialized by a lifecycle lock, and per-app switch locks serialize switching against takeover.
- **Failover** decisions are de-duplicated per app (`proxy/failover_switch.rs`).

## Database

- **Connections** (`database/pool.rs`): one writer connection behind a mutex; for an on-disk WAL database also an `r2d2` pool of read-only connections (`Database::read_conn`) for routing, pricing and usage queries, and a dedicated writer thread that batches request logs (250 ms / 100 rows, flushed before backups, exports and exit). Proxy-path DB work runs via `spawn_blocking`, never on tokio workers.
- **Costs** are stored as INTEGER micro-USD (`*_cost_micros`); the API still returns 6-decimal dollar strings.
- **Credentials** in provider settings, MCP configs and live backups are stored as `ccs-secret://` references; the values live in `secrets.vault`, encrypted under a key held in the OS keychain (`secret_vault.rs`). Exports carry resolved values; imports are re-sealed.
- **Migrations**: a brand-new database gets the latest snapshot (`create_tables_on_conn`) stamped with `SCHEMA_VERSION`; existing databases only run the numbered `user_version` steps inside a savepoint. A pre-migration backup is taken *before any DDL*, and a failed backup aborts the upgrade. `database/tests.rs::every_released_schema_version_migrates_to_the_fresh_snapshot` migrates real fresh-install databases from released versions (`tests/fixtures/schema/`) and asserts tables, columns, indexes, CHECKs and seed rows equal a fresh install.
- **Startup maintenance** (FIX-11): `Database::init` only opens and migrates the database. The periodic backup check, stream-log cleanup, `rollup_and_prune(30)` and `incremental_vacuum` run on a background thread 30 s after start (`spawn_startup_maintenance`), at most once per 24 h, and then once a day from a timer.
  - Measured on a 505 MB synthetic database: real schema, 1.45 M usage rows over 180 days, page cache dropped, SQLite built at `-O3`.
  - Before (683bebf3), startup ran `periodic_backup_if_needed` right after `Database::init`. The first start with a backlog took 4 ms (init) + 1.5 s (backup) + 44.7 s (maintenance) = 46.2 s, and held the writer connection the whole time. Later starts took 7 ms because nothing was left to prune.
  - After: init 4 ms + spawning the thread 0.02 ms.
  - Maintenance itself runs in bounded batches (`database/maintenance.rs`): stream-log cleanup, the pre-prune cost backfill, rollup + prune and incremental vacuum each commit at most 2000 rows (or 2048 freed pages) per transaction and release the writer mutex and SQLite's write lock between batches. The batched rollup gives the same database as the former one-shot statements, down to the `avg_latency_ms` doubles: each batch recomputes the weighted mean from the rollup row as it was before the run, and duplicate session rows next to a batch boundary are decided while their whole ±10 min dedup window is still present (`maintenance::tests::batched_rollup_matches_one_shot` compares both paths on a seeded database at several batch sizes; the benchmark compares row counts and rolled-up totals at full size).
  - No full `VACUUM`: it rewrites the file under an exclusive lock. Databases use `auto_vacuum = INCREMENTAL`, so free pages go back to the file system with `PRAGMA incremental_vacuum(2048)` steps. The former `execute_batch("PRAGMA incremental_vacuum;")` freed one page per run (the pragma frees a page per statement step, and `execute_batch` steps once), so before this change a pruned backlog never shrank the file.
  - Benchmark (505 MB, 1.45 M rows, 180-day backlog, 1.21 M rows pruned, page cache dropped, SQLite at `-O3`), with a `set_setting` through the writer mutex and a usage-log insert on its own connection (5 s busy timeout) every 10 ms during the run:

    | | one-shot (before) | batched |
    |---|---|---|
    | total maintenance time | 43.5 s | 171 s |
    | longest single writer hold | 43.5 s | 0.55 s |
    | longest wait, `set_setting` | 43.5 s | 0.68 s |
    | longest wait, usage insert | 5.0 s, then gives up (8 of 49 inserts failed) | 0.40 s, none failed |
    | file after (db + WAL) | 812 MB | 884 MB, 392 MB of pages returned |

    The synthetic rows have timestamps scattered over the table, so every batch touches pages all over the file and rewrites them through the WAL; that is the worst case, and why the batched run takes 4× as long. With timestamps in insertion order, as the proxy writes them (`CC_SWITCH_BENCH_ORDER=chronological`): one-shot 13.0 s held throughout; batched 50.9 s total, longest hold 0.98 s (typically 0.15–0.4 s across runs; the outliers are WAL auto-checkpoints inside a batch commit), longest waits 0.97 s / 0.86 s, file 177 MB after.
  - Checkpointing the WAL from a separate connection between batches was tried and dropped: PASSIVE checkpoints never reset the WAL while other connections keep writing (it grew to 17 GB), and TRUNCATE checkpoints blocked the usage-log writer past its 5 s timeout.
  - Reproduce with the ignored test `database::startup_bench::fix11_cold_start`; the module docs give the command.
- **Sync / import**: `services/sync_protocol.rs` builds `db.sql` + `skills.zip` snapshots for WebDAV and S3, optionally encrypted (`services/sync_crypto.rs`). Imports run under a SQLite authorizer (`database/backup.rs`).

## Frontend structure

- `src/App.tsx` is the shell (view routing, startup checks, event bridge). Everything not on screen at startup is a `React.lazy` chunk: provider add/edit dialogs (forms, CodeMirror, presets), settings, MCP, prompts, skills, sessions, usage dashboard and the usage-script editor. `JsonEditor` and `MarkdownEditor` are lazy wrappers, so CodeMirror loads with the first editor shown. CI enforces an initial-bundle budget (`scripts/check-bundle-size.mjs`) and uploads a bundle report.
- `src/components/providers/forms/ProviderForm.tsx` plus the per-app `*FormFields.tsx` hold the provider editor.
- `src/config/*ProviderPresets.ts` hold the provider presets per app.
- Hooks in `src/hooks/` and query/mutation definitions in `src/lib/query/`.

## How to add …

**A new app** (see also CONTRIBUTING.md)

1. Backend (see CONTRIBUTING.md for details): create `apps/<app>.rs` with its `AppEntry` (`ENTRY`) and `AppLive` impl (plus `AdditiveLive` / `TakeoverLive` when supported), and add one line to `for_each_app!` in `apps/mod.rs`; `cargo test app_registry apps::tests` checks consistency, rejects per-app dispatch in generic code and prints the updated `src/config/appCapabilities.json`. MCP / skills / takeover support additionally needs a schema migration for the app's columns / `proxy_config` row.
2. Add its `AppId` in `src/lib/api/types.ts`, its presets file and form fields, and locale strings in all four locale files (`pnpm check:i18n` enforces parity).

**A new provider preset / vendor**

Add the vendor once to `VENDORS` in `src/config/vendors.ts` (metadata, sponsor flags, base URLs, models), then a row `[vendorId, params?, extra?]` to each app's `src/config/<app>ProviderPresets.ts`; `src/config/presetFactory.ts` builds the presets. Add a pricing row in `seed_model_pricing` (`database/schema.rs`) if the models are new.

## Quality gates

What `.github/workflows/ci.yml` runs on every PR (`pnpm check:all` runs the same frontend and backend steps locally, including `pnpm test:coverage` with its thresholds; the bundle budget needs `pnpm build` first):

- Frontend: `pnpm typecheck`, `pnpm format:check`, `pnpm lint` (ESLint incl. jsx-a11y; per-rule warning counts may not exceed `.eslint-baseline.json`), `pnpm check:a11y` (icon-only buttons need a name, every dialog a description), `pnpm check:i18n`, `pnpm check:test-sleeps` (no test sleeps over 100 ms), `pnpm check:knip` (no unused files, exports or dependencies; config in `knip.jsonc`), `pnpm test:coverage` with a JUnit timing summary, initial-bundle budget.
- Backend on Linux and Windows: `cargo fmt --check`, `cargo clippy --lib --bins --tests -- -D warnings` (`clippy::await_holding_lock` is denied crate-wide, `clippy.toml` bans a few APIs), the unwrap/expect ratchet (`scripts/check-rust-unwraps.sh`), `cargo nextest run --profile ci` (retries; flaky tests and the slowest tests in the job summary). macOS runs the same in `ci-macos.yml` on `main`, nightly, or with the `ci:macos` PR label; it is not a required PR check.
- Coverage (report only): `cargo llvm-cov --features test-hooks` (includes the fault-injection tests).
- Supply chain: `cargo deny check advisories licenses bans sources` (crates.io only, unmaintained crates fail unless listed in `deny.toml`), `pnpm audit --prod --audit-level high`.
- Workflows: actionlint and zizmor (`.github/zizmor.yml`); actions are pinned by commit SHA.
- End to end (`e2e.yml`): a tauri-driver smoke test of a debug build and Claude Code / Codex / Gemini CLI through the token-guarded proxy, against the mock upstream in `tests/e2e/`.

Releasing (preflight, signing, checksums, SBOM, provenance, promotion, key custody) is described in [`docs/releasing.md`](./releasing.md).
