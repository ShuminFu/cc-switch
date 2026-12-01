# Database

* File: `~/.cc-switch/cc-switch.db` (SQLite, WAL mode, `busy_timeout` 5s).
* Version: `PRAGMA user_version`, current value `SCHEMA_VERSION` in `src-tauri/src/database/mod.rs`.

## Startup order (`Database::init`)

1. Open the file, enable foreign keys.
2. Read `user_version`; **refuse a newer database without touching it**.
3. Enable WAL / `synchronous=NORMAL` / `busy_timeout`.
4. If `0 < version < SCHEMA_VERSION`: take a backup with the SQLite backup API into `~/.cc-switch/backups/db_backup_*.db`.
5. `create_tables` (idempotent `CREATE ... IF NOT EXISTS` + legacy repairs), then `apply_schema_migrations` inside a SAVEPOINT.
6. Seed built-in model pricing (`src/resources/model_pricing.json`).
7. Housekeeping (log pruning, rollups, incremental vacuum) runs on a background thread after init.

## Integrity check and recovery (SR-05)

* After init, the startup maintenance thread runs `PRAGMA quick_check` (`database/integrity.rs`). The result is kept in `init_status` (`get_db_integrity_status`); a failure also emits `db-integrity-failed`, and `DatabaseIntegrityDialog` offers:
  * **Restore latest backup**: the newest `backups/*.db` that passes `quick_check` is copied into the open connection with the SQLite backup API, then migrations run (`recover_db_from_backup`);
  * **Export readable data**: every row that can still be read, table by table, as SQL in the regular export format (`export_readable_db`, importable with Import);
  * **Start fresh**: the content is replaced by an empty database (`recover_db_start_fresh`).
  Both destructive options first copy the damaged file to `backups/corrupt_<ts>.db.bak`; the app restarts afterwards.
* When `Database::init` itself fails with a corruption error (`malformed`, `not a database`), the native dialog offers *Restore latest backup* / *Start fresh* before the generic retry/exit dialog. Both move the damaged file (and WAL/SHM) aside and write a `.readable.sql` export next to it.
* Tests corrupt real database files: `database::integrity::tests`.

## Layout

| File | Content |
|---|---|
| `database/schema.rs` | table creation + schema helpers (`has_column`, `add_column_if_missing`, ...) |
| `database/migrations.rs` | `apply_schema_migrations` and every `migrate_vN_to_vN+1` |
| `database/pricing_seed.rs` | seeding / repairing built-in prices from the JSON resource |
| `database/dao/*.rs` | per-table data access |
| `database/backup.rs` | snapshots, SQL export/import, restore |

## Adding a migration

1. Bump `SCHEMA_VERSION`.
2. Add `migrate_vN_to_vN+1(conn)` in `migrations.rs` and a `N => { ...; Self::set_user_version(conn, N+1)?; }` arm in the loop.
3. Make it idempotent (`add_column_if_missing`, `CREATE ... IF NOT EXISTS`).
4. Add a test in `migrations.rs` that builds the previous schema, runs the migration and checks the data. `tests/db_init_safety.rs` and the v1→current chain test in `database/tests.rs` must keep passing.

## Per-app enablement (REF-02)

Which apps an MCP server or skill is enabled for lives in `resource_app_enablement(resource_type, resource_id, app, enabled)`, with `resource_type` `mcp` or `skill`. Supporting a new app needs **no migration**. The DAO writes a row for every `AppType`, and readers ignore app ids they don't know.

The table is the only source of truth. The legacy `enabled_<app>` columns on `mcp_servers`/`skills` were dropped in **v22** (NX-04): the migration first copies the columns of any resource that has no rows yet (pre-v17 data, old backups restored through SQL import / `restore_from_backup`, which re-run migrations), then rebuilds both tables without them (`schema::MCP_SERVERS_COLUMNS` / `SKILLS_COLUMNS`). A resource without rows is disabled for every app.

## Usage dimensions (CO-04, v19)

`proxy_request_logs.project_id` holds the active project profile id (or `cwd:<path>` for session-log rows); `usage_daily_rollups` has `project_id` in its primary key (`''` = none). Cost-control settings (budgets, quotas, webhook, digest, anomaly, retention) are JSON values in the `settings` table under `usage_*` keys (`services/usage_controls/`).

## Proxy traffic tools (PX-02..PX-10, v20)

* `routing_rules(id, app_type, name, enabled, sort_index, conditions JSON, target_provider_id, model_rewrite, …)`: ordered routing rules (PX-02).
* `proxy_request_bodies(capture_id, app_type, endpoint, request_body, response_body, *_truncated, created_at)`: redacted captured bodies, deleted after 24 h (PX-03).
* `proxy_tagged_logs(id, tag, app_type, provider_id, …, total_cost_usd, latency_ms, status_code, error_message, created_at)`: replay / shadow requests (PX-04/05), kept out of `proxy_request_logs` so they never count toward limits; pruned after 30 days.
* `provider_hooks(app_type, provider_id, enabled, script, updated_at)`: QuickJS hooks (PX-10).
* `proxy_request_logs` gains `routing_rule_id`, `routing_rule_name`, `queue_wait_ms`, `request_tag` (`cache_hit`) and `capture_id`.
* Feature settings are JSON in `settings`: `proxy_body_capture`, `proxy_metrics`, `proxy_shadow.<app>`, `proxy_response_cache.<app>`.

## Routing reasons (RT-04, v27)

* `proxy_request_logs.routing_reason TEXT`: why providers were skipped or moved for the request (`<provider>: context_window (estimated N > window M)`, `<provider>: context_overflow (window M), retried on a larger window`), `; `-separated; shown in the live inspector.
* Secret scanning (RT-08) stores its mode as JSON in `settings` under `proxy_secret_scan.<app>`; no table.
* Provider network settings (RT-07) and context windows (RT-04) live in the provider `meta` JSON (`outboundProxy`, `caBundle` — a path only — and `contextWindow`); no migration.

## Session annotations and agent libraries (AG-06, AG-07, AG-11, v28)

* `session_annotations(provider_id, session_id, pinned, note, tags JSON, updated_at)`: pins, notes and tags of sessions (`dao/session_annotations.rs`). Keyed by provider + session id, never by file path, so they survive a full re-index and moved session files. An annotation with no pin, note or tag is deleted. Local to the device (in `SYNC_SKIP_TABLES` / `SYNC_PRESERVE_TABLES`, like `session_index`).
* `subagents(id, name, content, created_at, updated_at)` and `slash_commands(…)`: the subagent (AG-06) and slash-command (AG-07) libraries. `content` is the Markdown file byte for byte; per-app enablement is in `resource_app_enablement` with `resource_type` `agent` / `command`. Both are sync records (`agent:<id>`, `command:<id>`) and team-bundle items.
* `library_versions(id, kind, item_id, content, source, created_at)`: edit history of both libraries (newest 50 per item, like `prompt_versions`).
* The v28 migration only creates tables, so it is idempotent.

## Cost & observability (OB-01..OB-06, v29)

* `proxy_request_logs.saved_cost_usd TEXT` (v29): for response-cache hits (`request_tag = 'cache_hit'`), the cost the hit avoided — the cached response's usage priced like a real request. The hit row itself keeps no tokens and cost 0.
* Budgets stay JSON in `settings.usage_budgets`; the new scopes (`session`, `project` with `projectId`), periods (`weekly` with `weekStart`, `rolling` with `rollingHours`) and `unpricedUsdPerMtok` are optional fields, so older budget lists still parse. Session spend uses `idx_request_logs_session`; rolling windows use the `(provider_id, app_type, created_at)` / `created_at` indexes.
* The Claude Code status line (OB-03) is recorded in `live-overlay.json` (`claudeStatusLine`), not in the database.

## Prices

Edit `src-tauri/src/resources/model_pricing.json` (USD per million tokens, strings). `builtin_pricing_json_is_valid` checks ids are unique and prices are non-negative numbers.

## Sync change log (TS-01, v22)

`sync_changelog(record_key, kind, content_hash, base_hash, updated_at, device_id)` has one row per synced record (`provider:claude/<id>`, `mcp:<id>`, `skill:<id>`, `prompt:<app>/<id>`, `profile:<id>`, `skill_repo:<owner>/<name>`, `setting:<key>`). `content_hash` is the hash of the record's current canonical JSON (`NULL` = deleted locally), `base_hash` the hash at the last successful sync; `updated_at`/`device_id` say when and where it last changed. The log is refreshed by scanning (`services/sync_records.rs::refresh_changelog`), so no DAO needs to write it. It is a local-only table (`SYNC_SKIP_TABLES` / `SYNC_PRESERVE_TABLES`). Device id and other device-local sync settings live in `~/.cc-switch/sync-local.json` (`services/sync_local.rs`).

## Session full-text search (UX-11, v23)

* `session_fts` is an FTS5 virtual table (`tokenize = 'trigram'`: case-insensitive substring matches, CJK works) with one row per session message: `content` (masked text, at most 64 K characters per message) plus unindexed `provider`, `source_path`, `msg_index`, `role`.
* `session_fts_state(provider, source_path, session_id, stamp, indexed_at)` records which version of each session is indexed. `stamp` is `<size>:<mtime ns>` for file sessions and `ts:<last activity>` for sessions read from SQLite stores (OpenCode, Hermes).
* `session_manager/search.rs` syncs incrementally after every session listing (background thread, one at a time): only sessions whose stamp changed are re-read; sessions that disappeared are dropped. Deleting a session removes it right away.
* Text goes through `session_manager::mask::mask_secrets` (same patterns as the transcript "mask secrets" toggle) **before** it is indexed, so the index never holds credentials.
* The `session_search_index` setting (`"false"` = off) disables it; turning it off deletes every indexed row.
* Both tables are derived, local data: `dump_sql` skips every `session_fts*` object (schema and rows), so SQL exports / sync snapshots never carry them, and import recreates them empty (the index rebuilds).
* Queries: terms of 3+ characters become quoted FTS5 phrases joined with `AND`; shorter terms are `content LIKE` filters. `search_over_1000_sessions_is_fast_when_warm` checks < 200 ms for 1,000 sessions × 20 messages.

## Session attribution hints (UX-13, v23)

`proxy_request_logs` gains `client_session` (1 = the client sent its session id, 0 = generated by the proxy, NULL = logged before v23 or not proxied) and `client_cwd` (working directory named in the request prompt), with a partial index on `client_cwd`. Used by `services/session_cost.rs`; see `docs/dev/architecture.md` (Sessions) for the matching rules and their accuracy.

## Prompt history (PL-14, v24)

`prompt_versions(id, app_type, prompt_id, name, content, source, created_at)` keeps the edit history of every prompt (`dao/prompt_versions.rs`). `PromptService::upsert_prompt` appends a row per save (`source = edit`; a save identical to the newest version is collapsed), back-filling the live file appends `live`, restores append `restore`, and the v24 migration seeds one `initial` row per existing prompt. Only the newest 50 versions per prompt are kept. `created_at` is Unix **milliseconds**. `restore_prompt_version` rewrites the live prompt file with `atomic_write` *before* updating the row when the prompt is active, so a failed write leaves both unchanged.

## Composed, shared and templated prompts (AG-13, AG-14, CA-13, v26)

`prompts` gains `sort_index INTEGER` (order of composed prompts, `NULL` = by `created_at`), `target_apps TEXT` (JSON array of other app ids the prompt is also written to, `NULL` = own app only) and `templated BOOLEAN NOT NULL DEFAULT 0` (render `{{variables}}` at write time). The v26 migration only adds the columns (`add_column_if_missing`), so existing rows keep their meaning and single-prompt files are untouched. (v25 is reserved: `24 → 25` is a no-op step that keeps versions sequential.)

Settings keys: `prompt_compose.<app>` (`"true"`: several prompts between `<!-- cc-switch:begin/end <id> -->` markers), `prompt_variables` (JSON map of global variables), `prompt_project_context` (JSON `{name, dir?, variables}` of the active project, set on profile activation). Version history keeps the template text, never the rendered file.

## Provider uptime history (OB-07, v30)

* `provider_uptime_hourly(app_type, provider_id, hour, success_count, error_count, rate_limited_count)`: proxied requests per provider and UTC hour (`hour` = unix seconds of the hour start). Success = status 2xx/3xx, rate limited = 429, everything else is an error; session-log rows and response-cache hits are not counted (`dao/provider_uptime.rs`).
* Derived data, rebuilt idempotently from `proxy_request_logs`: every hour the raw logs still cover is recomputed (`rebuild_provider_uptime`) at startup, for the last two hours by the periodic job and by `get_provider_uptime`.
* Retention (CO-10): right before raw logs are pruned, the rollup is rebuilt and the hours before the cutoff are frozen (`settings.provider_uptime_frozen_before`), so a later rebuild never recomputes them from the partial remainder; hourly rows are kept 90 days. The table is listed in the storage panel and is local-only (`SYNC_SKIP_TABLES` / `SYNC_PRESERVE_TABLES`).
* The provider card shows a 30-day bar (`ProviderUptimeBar`), and the usage digest (CO-08) lists the busiest providers of the period, lowest uptime first, with their 30-day history (`DigestSummary.uptime`).

## Synced prompt history (CL-01, v31)

* `prompt_versions.uid TEXT` with a unique index: a content-derived id (first 32 hex digits of SHA-256 over app, prompt id, `created_at`, source, name and content; `dao::prompt_versions::prompt_version_uid`). The same version gets the same id on every device, so the history syncs record by record (`prompt_version:<uid>`) and merges as a set. Two identical rows on one device get `<uid>-<row id>` for the second one.
* `ensure_prompt_version_uids` adds the column, fills it and creates the index; it runs from `create_tables` (before any migration inserts history rows) and as the v30 → v31 step. Idempotent.
* History is read and pruned by `created_at DESC, id DESC` (synced rows are inserted later than they were written).
* `routing_rules` and `provider_hooks` sync as records too (no schema change); `routing::save_rules` keeps the timestamps of unchanged rules.

## Client keys (MO-05, v34)

* `proxy_client_keys(id, name, key_hash, key_prefix, scopes, created_at, last_used_at, revoked_at, expires_at, device_label, pairing)`: named keys for remote (LAN) clients (`dao/client_keys.rs`). Only the SHA-256 of a key is stored (`key_hash`, unique); `key_prefix` (`ccsk_` + 4 characters) helps recognise it. `scopes` is a comma list of `proxy`, `read`, `control`. Revoking sets `revoked_at`; names are unique among active keys (case-insensitive). Pairing keys (MO-06) have `pairing = 1` and `expires_at` = creation + 10 min until their first use, which clears `expires_at` and records `device_label`; unused expired ones are deleted when the list is read. `last_used_at` is written at most once a minute per key.
* `proxy_request_logs.client_key_name TEXT` (+ partial index): the key a remote request authenticated with (`legacy` for the SEC-05 token, `NULL` for local clients).
* Local-only: `proxy_client_keys` is in `SYNC_SKIP_TABLES` (keys grant access to this machine).
* Settings: `proxy_web_dashboard` (`"true"` = dashboard on, MO-03), `proxy_remote_access_token_revoked` (`"true"` = the legacy token is revoked). Both are read without the settings cache, so a headless proxy sees changes made by the desktop app.
* 33 → 34 creates the table and column (`migrations/v34.rs`, idempotent); 31 → 32 → 33 are reserved no-op steps.
