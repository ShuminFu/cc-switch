# DATA — Database, usage stats, session usage & session manager

Reviewed tickets selected for the next phase. Each ticket was drafted by an area auditor, then checked by two independent adversarial skeptics against the code at commit `c06bf59`, then ruled on and amended by a design reviewer. **Review notes** override the original proposal wherever they disagree.

| Ticket | Batch | Type | Priority | Effort | Title |
|---|---|---|---|---|---|
| [DATA-01](#data-01) | B08 (wave 1) | fix | P0 | S | Validate and stage a backup before restoring it so restore can never wipe the live database |
| [DATA-02](#data-02) | B08 (wave 1) | security | P2 | S | Sandbox imported SQL with a SQLite authorizer (deny ATTACH/VACUUM INTO, non-allowlisted PRAGMAs, triggers/views/vtables) |
| [DATA-03](#data-03) | B09 (wave 1) | fix | P1 | M | Let session re-sync upgrade existing session rows (Claude streaming snapshots; dead Gemini upsert) |
| [DATA-04](#data-04) | B09 (wave 1) | fix | P1 | M | Stop re-importing pruned session history (resumed Gemini/OpenCode sessions; sync download overwriting session_log_sync) |
| [DATA-05](#data-05) | B09 (wave 1) | fix | P2 | S | Never count an unterminated trailing JSONL line as synced |
| [DATA-07](#data-07) | B08 (wave 1) | perf | P1 | S | Run usage Tauri commands on the blocking pool instead of the main thread |
| [DATA-09](#data-09) | B10 (wave 1) | security | P1 | S | Bound usage-script JavaScript execution (time, memory, response size) and run it on the blocking pool |
| [DATA-10](#data-10) | B10 (wave 1) | fix | P1 | S | Fix session-list tail parsing that loses last-activity/summary on multibyte or long last lines |
| [DATA-11](#data-11) | B08 (wave 1) | fix | P2 | S | Stop resurrecting deleted built-in model prices |
| [DATA-13](#data-13) | B10 (wave 1) | security | P2 | S | Harden terminal-resume command construction against shell injection |
| [DATA-18](#data-18) | B09 (wave 1) | refactor | P2 | M | Extract a shared session-usage row writer for the four session parsers |

---

<a id="data-01"></a>

### DATA-01: Validate and stage a backup before restoring it so restore can never wipe the live database
- **Type**: fix
- **Priority**: P0
- **Effort**: S
- **Files**: src-tauri/src/database/backup.rs, src-tauri/src/database/schema.rs (visibility of `ensure_model_pricing_seeded_on_conn` only)
- **Problem**: `restore_from_backup` (backup.rs:552-599) takes the safety backup **before** it opens the file the user
  picked. `backup_database_file` always ends with `cleanup_db_backups` (:332), and that function deletes the oldest `*.db`
  files by mtime beyond `effective_backup_retain_count()` (default 10, minimum 1, settings.rs:1077-1087; :357-365).
  So restoring the **oldest** backup while at the retention limit deletes it. That is always the case with retain=1,
  and with the defaults it happens after about 10 days of periodic backups.
  `Connection::open` (:580-581; rusqlite default flags include `CREATE`) then creates an empty file. Backing up a 0-page
  source re-initialises the destination (bundled sqlite3.c:81926-81929, `if nSrcPage==0 … sqlite3BtreeNewDb`), and the
  command returns `Ok(safety_id)`. The live DB is empty, and the snapshot the user chose is gone. The pre-restore data
  survives only in the safety backup.
  ```rust
  // backup.rs:574-582
  let safety_backup = self.backup_database_file()?;          // -> cleanup_db_backups (:332) may delete `filename`
  ...
  let source_conn = Connection::open(&backup_path)...;       // READ_WRITE | CREATE
  ```
  The source is never validated. Garbage fails only inside `Backup::step`. A backup written by a **newer** app version is
  copied over the live DB before `apply_schema_migrations` rejects it ("数据库版本过新", schema.rs:421-427). The live DB
  is then left at an unsupported version, and the next launch falls into the "upgrade the app" path
  (`stored_user_version_exceeds_supported`, mod.rs:155-167).
- **Proposed solution**:
  1. Keep the filename validation (:553-571).
  2. Open the source with `Connection::open_with_flags(&backup_path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)`,
     so a missing file is an error and is never created.
  3. **Stage** the backup in memory with `Connection::open_in_memory()` and `Backup::new(&src, &mut staged)?.step(-1)`,
     then drop `src`.
  4. Validate the staged copy:
     - `PRAGMA quick_check` must return `ok`.
     - `Self::get_user_version(&staged) <= SCHEMA_VERSION`. Otherwise return
       `AppError::localized("backup.restore.too_new", zh, en)`.
     - `Self::table_exists(&staged, "providers")`. Otherwise return `AppError::localized("backup.restore.invalid_source", zh, en)`.
  5. Bring the staged copy up to date **before touching the live DB**: run `create_tables_on_conn(&staged)`,
     `apply_schema_migrations_on_conn(&staged)` and `ensure_model_pricing_seeded_on_conn(&staged)`. Make the last one
     `pub(super)`. Any error returns `Err`, and the main DB is untouched.
  6. Change rotation to `fn cleanup_db_backups(dir: &Path, protect: &[&Path])`. Protected paths still count toward the
     total but are never deleted.
     - Add `backup_database_file_protecting(&self, protect: &[&Path])`. `backup_database_file()` delegates with `&[]`.
     - Restore calls it with `&[&backup_path]`. The new safety backup is the newest file, so it is never selected.
  7. Lock the main connection and `Backup::new(&staged, &mut main_conn)?.step(-1)`. Remove the post-copy
     `create_tables`/`apply_schema_migrations`/`ensure_model_pricing_seeded` calls on the main DB, because they already
     ran on the staged copy and there must be no failure window after the copy.
- **Acceptance criteria**:
  - With `backup_retain_count = 1`, restoring the oldest backup restores its data, returns a non-empty safety id, and
    leaves the source file on disk.
  - A missing file, a non-SQLite file, an SQLite file without `providers`, or a file with `user_version = SCHEMA_VERSION + 1`
    returns `Err`. In each case the main DB content and `user_version` are unchanged and no file is created at the source path.
  - A valid restore still returns the safety-backup id, and the restored rows are visible. The live DB ends at `SCHEMA_VERSION`.
  - Existing `database::backup` tests pass.
- **Test plan**: Add tests to the `src-tauri/src/database/backup.rs` `mod tests`, all `#[serial]`. Use a guard helper that:
  - sets `CC_SWITCH_TEST_HOME` to a fresh tempdir;
  - creates an empty `<home>/.cc-switch/cc-switch.db`, so `backup_database_file` proceeds. It snapshots the in-memory
    `self.conn`, not that file;
  - sets `backup_retain_count: Some(1)`;
  - restores both in `Drop`.

  Tests:
  - `restore_oldest_backup_at_retention_limit_preserves_data`:
    1. On `Database::memory()`, insert provider `keep-me` and call `backup_database_file()` (file A).
    2. Set A's mtime one hour into the past with `File::options().write(true).open(&a)?.set_modified(..)`. Without
       this, A and the safety backup share a 1-second timestamp, rotation may delete the safety backup instead, and the
       test passes vacuously.
    3. Delete the provider and call `restore_from_backup(A)`.
    4. Assert `keep-me` exists and A still exists. **This test must fail on current code.**
  - `restore_rejects_backup_from_newer_schema`: in `backups/`, create a file DB with a `providers` table and
    `PRAGMA user_version = SCHEMA_VERSION + 1`. Expect `Err`, and that the main rows and `user_version` are unchanged.
  - `restore_rejects_non_sqlite_file` (random bytes in `x.db`) and `restore_rejects_db_without_providers_table`.
  - `restore_missing_file_does_not_create_it`. This is a regression guard; it already passes because of :567.
  - `restore_roundtrip_returns_safety_id_and_current_schema`.
  - Run `cd src-tauri && cargo test --lib database::backup -- --test-threads=1`.
- **Risks / compat**:
  - The staged copy holds the whole DB in RAM. This is the same approach `snapshot_to_memory` already uses for export.
  - The backups dir can briefly hold retain+1 files; the next rotation trims it.
  - No schema or persisted-format change. The new error keys carry zh/en text inline, like `backup.sql.invalid_format`.
  - Read-only open is safe because backups are rollback-journal files written by the backup API.
- **Depends on**: none
- **Review notes**:
  - Both skeptics' evidence was confirmed: rotation at :357-365, CREATE flags, and the 0-page re-init.
  - Changed from the original proposal:
    - (a) Adopted SYNC-01's in-memory staging and moved migrations onto the staged copy. This deletes the original
      step 4 (copy the safety backup back if migrations fail after the copy), which was the S/M-risk part.
    - (b) Protection of the source file is kept for user expectation; correctness no longer depends on it.
    - (c) Fixed the test plan:
      - Only the retention-limit test fails today. The missing-file and corrupt-file tests are regression guards.
      - The mtime must be forced, or the test can pass vacuously.
      - `backup_database_file` needs a `cc-switch.db` file in the test home.
  - **Merge with SYNC-01**: implement once, using this spec. SYNC-17 must extend the new
    `cleanup_db_backups(dir, protect)` rather than add a second rotation function.
  - Pitfall: `ensure_model_pricing_seeded_on_conn` is private to `database::schema`, so widen it to `pub(super)`, not `pub`.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B08 `data-backup` (wave 1)

<a id="data-02"></a>

### DATA-02: Sandbox imported SQL with a SQLite authorizer (deny ATTACH/VACUUM INTO, non-allowlisted PRAGMAs, triggers/views/vtables)
- **Type**: security
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/database/backup.rs
- **Problem**: `import_sql_string_inner` runs user-supplied or remote SQL text with `execute_batch` (backup.rs:119-122).
  The only gate is a header prefix check that anyone can copy (`validate_cc_switch_sql_export`, :166-177).
  - Reachable from file import (`commands/import_export.rs:50`) and from WebDAV/S3 download (`sync_protocol.rs:326` →
    `import_sql_string_for_sync`).
  - A crafted dump can run `ATTACH DATABASE '/any/writable/path' AS e; CREATE TABLE e.t(..)`, which creates or writes
    SQLite files anywhere the user can write. `VACUUM INTO '/path'` does the same.
  - It can enable `PRAGMA writable_schema`.
  - It can plant `CREATE TRIGGER`/`CREATE VIEW` objects, which `Backup` then copies into the live DB (:133-141).
  - rusqlite 0.31 has the `hooks` feature (Cargo.toml:76), so `Connection::authorizer` is available.
- **Proposed solution**:
  - In `import_sql_string_inner`, open `temp_conn`, apply DATA-08's pragmas if that ticket has landed, and then install
    `temp_conn.authorizer(Some(|ctx: AuthContext<'_>| ...))`. It returns `Authorization::Deny` for:
    - `AuthAction::Attach{..}` and `Detach{..}`. This also blocks `VACUUM INTO`, whose internal `ATTACH` is authorized.
    - `Pragma{pragma_name, ..}` unless `pragma_name.eq_ignore_ascii_case("foreign_keys")` or `"user_version"`. These are
      the only pragmas `dump_sql` emits (:396-399).
    - `CreateTrigger`, `CreateTempTrigger`, `CreateView`, `CreateTempView`, `CreateVtable`.
    - Everything else is allowed, including function calls such as `datetime('now')` defaults.
  - After `execute_batch`, also assert `SELECT count(*) FROM sqlite_master WHERE type IN ('trigger','view') = 0` as a
    second guard.
  - Remove the authorizer (`temp_conn.authorizer(None::<fn(AuthContext<'_>) -> Authorization>)`) before
    `create_tables_on_conn`, `apply_schema_migrations_on_conn` and `restore_tables`.
  - Map `SQLITE_AUTH` failures (`ErrorCode::AuthorizationForStatementDenied`) and the second guard to
    `AppError::localized("backup.sql.forbidden_statement", zh, en)`.
- **Acceptance criteria**:
  - Header + `ATTACH DATABASE '<tmp>/evil.db' AS e; CREATE TABLE e.t(x);` returns `Err`, and `<tmp>/evil.db` does not exist.
  - Header + `VACUUM INTO '<tmp>/evil2.db';` returns `Err`, and no file is created.
  - Header + `PRAGMA writable_schema=ON;` (and the mixed-case `PRAGMA Writable_Schema=1;`) returns `Err`.
  - Header + `CREATE TRIGGER …` or `CREATE VIEW …` returns `Err`.
  - The main DB is unchanged after every rejected import.
  - `export_sql_string()` → `import_sql_string()` and `export_sql_string_for_sync()` → `import_sql_string_for_sync()`
    still round-trip, and `sync_import_preserves_local_only_tables` still passes.
- **Test plan**: In `database/backup.rs` tests, all `#[serial]` with the `CC_SWITCH_TEST_HOME` guard from DATA-01,
  because the import calls `backup_database_file` before executing:
  - `import_rejects_attach_database_and_creates_no_file`
  - `import_rejects_vacuum_into`
  - `import_rejects_writable_schema_pragma_any_case`
  - `import_rejects_create_trigger`
  - `import_rejects_create_view`
  - `export_import_roundtrip_still_succeeds` (both the full and the sync variants)

  Build the malicious input as `format!("-- CC Switch SQLite 导出\n{evil}")` on top of a valid export so that
  `validate_basic_state` would otherwise pass. Run `cd src-tauri && cargo test --lib database::backup -- --test-threads=1`.
- **Risks / compat**:
  - Exports only ever contain `PRAGMA foreign_keys`/`user_version`, `BEGIN`, `CREATE TABLE/INDEX`, `INSERT` and `COMMIT`.
  - The schema has no triggers or views; grep finds no `CREATE TRIGGER`/`CREATE VIEW` in `database/`.
  - `dump_sql` would export triggers and views if a future schema added them (:404). The round-trip test will then fail
    and force this deny list to be revisited; add a comment on `dump_sql` saying so.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 confirmed the mechanism. With a Python authorizer it verified that denying Attach also blocks VACUUM INTO,
    that `writable_schema` is denied, and that `foreign_keys`/`user_version` are allowed.
  - Priority lowered from P1 to **P2**. Whoever controls the imported SQL already controls provider `settings_config` and
    MCP `command`s, which post-import sync writes into live CLI configs. This is defense-in-depth, not a new privilege
    boundary.
  - Changes:
    - Added VACUUM INTO and view tests.
    - Pragma names compared case-insensitively.
    - Dropped the redundant `load_extension` deny and the `CreateTemp*` denies (temp objects are not copied by `Backup`).
    - Dropped the "confirm via `git log -p`" step: the clone is shallow, and `dump_sql` is the authority.
  - **Merge with SYNC-02**: implement once, using this spec.
  - Ordering: if DATA-08 lands, its `journal_mode`/`synchronous` pragmas must run **before** the authorizer is
    installed, or they will be denied.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B08 `data-backup` (wave 1)

<a id="data-03"></a>

### DATA-03: Let session re-sync upgrade existing session rows (Claude streaming snapshots; dead Gemini upsert)
- **Type**: fix
- **Priority**: P1
- **Effort**: M
- **Files**: src-tauri/src/services/usage_stats.rs, src-tauri/src/services/session_usage.rs, src-tauri/src/services/session_usage_gemini.rs
- **Problem**:
  - Claude Code writes several JSONL lines per `message.id`. Early `message_start` snapshots have `stop_reason=None`
    and a small `output_tokens`, as documented in the comment at session_usage.rs:320-328.
  - Within one pass the parser keeps the best line (:291-310). But the import gate is now "any billable token"
    (:329-335), so a 60-second sync that lands mid-response inserts the snapshot.
  - On the next pass, only lines after the stored offset are parsed. The final line maps to the same `request_id`
    (`session:<msg_id>`), and `should_skip_session_insert` (usage_stats.rs:352-361) skips it because the id exists.
    `INSERT OR IGNORE` (session_usage.rs:480) would ignore it anyway.

  As a result:
  1. The final output tokens and cost are never recorded.
  2. The stale row never matches the proxy row for the same call. `has_matching_proxy_usage_log` (:372-414) and
     `effective_usage_log_filter` (:297-330) both require `output_tokens` equality. So for users with proxy and session
     logs, input, cache and cost are counted twice.

  Gemini has a dead branch: `insert_gemini_session_entry` calls `should_skip_session_insert` first
  (session_usage_gemini.rs:263), so its `ON CONFLICT(request_id) DO UPDATE` (:302-325, commented "Gemini 全量重读可能携带更新值")
  can never run. OpenCode already avoids the problem by refusing incomplete messages, because "INSERT OR IGNORE 无法回填"
  (session_usage_opencode.rs:237).
- **Proposed solution**:
  - In `usage_stats.rs` add:
    ```rust
    pub(crate) enum SessionWrite { Insert, Update, Skip }
    pub(crate) fn decide_session_write(conn: &Connection, request_id: &str, data_source: &str, key: &DedupKey) -> Result<SessionWrite, AppError>
    ```
    1. `SELECT COALESCE(data_source,'proxy'), model, input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens FROM proxy_request_logs WHERE request_id=?1`.
    2. **Row exists**:
       - Return `Skip` if its data_source differs from `data_source`, if `key.output_tokens < existing.output_tokens`
         (monotonic), or if model and all four token counts are equal.
       - Otherwise return `Update`.
    3. **No row**: return `has_matching_proxy_usage_log(conn, key)` ? `Skip` : `Insert`.
    4. Keep `should_skip_session_insert` for Codex and OpenCode, whose rows are immutable.
  - **Claude** (`insert_session_log_entry`):
    - On `Update`, recompute the costs exactly as on insert, then run
      `UPDATE proxy_request_logs SET model=?, request_model=?, input_tokens=?, output_tokens=?, cache_read_tokens=?, cache_creation_tokens=?, input_cost_usd=?, output_cost_usd=?, cache_read_cost_usd=?, cache_creation_cost_usd=?, total_cost_usd=? WHERE request_id=? AND data_source='session_log'`.
    - Keep `created_at` and `session_id` unchanged.
    - Call `notify_log_recorded()` when `changes() > 0`.
    - Count updates as `imported`.
  - **Gemini**:
    - `Insert` and `Update` both go to the existing UPSERT.
    - Add `AND excluded.output_tokens >= proxy_request_logs.output_tokens` to its `DO UPDATE … WHERE` for monotonicity.
    - `Skip` returns `Ok(false)`.
- **Acceptance criteria**:
  - A Claude snapshot row imported mid-response is upgraded to the final usage on the next sync. Its cost is recomputed
    and `created_at` is unchanged.
  - `output_tokens` never decreases. Rows whose `data_source` is not the parser's own are never modified.
  - With a proxy row whose tokens equal the final usage, `get_usage_summary` counts the call once after the update.
  - Gemini rows whose tokens changed are updated, and the sync reports them as imported.
  - Codex/OpenCode behaviour and all existing session tests are unchanged.
- **Test plan**:
  - `services/session_usage.rs`:
    - `test_resync_updates_snapshot_to_final_usage`:
      1. Write the snapshot line (output 1, no `stop_reason`) and run `sync_single_file`.
      2. Append the final line with the same `message.id` (`stop_reason`, output 1349) and bump the mtime with
         `File::set_modified` (stable since 1.75).
      3. Sync again. Assert output 1349 and a recomputed `total_cost_usd`.
    - `test_updated_session_row_is_deduped_against_proxy_row`: insert a matching proxy row and assert the summary count
      and cost are counted once.
    - `test_resync_never_downgrades_output_tokens`.
    - `test_update_never_touches_foreign_data_source`: hand-insert a row with request_id `session:msg_x` and
      `data_source='proxy'`, then resync a line for `msg_x` and assert the row is untouched.
  - `services/session_usage_gemini.rs`: `test_gemini_resync_updates_changed_tokens`.
  - `services/usage_stats.rs`: table test for `decide_session_write` (no row / same / bigger / smaller / foreign source).
  - Run `cd src-tauri && cargo test --lib services::session_usage services::usage_stats`.
- **Risks / compat**:
  - The UPDATE is scoped by `data_source`. Rows already rolled up (older than about 30 days) cannot be updated, which is
    acceptable because snapshots are finalised within minutes.
  - No schema change.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 confirmed the mechanism. The in-repo comment proves that Claude Code writes snapshot lines, and the Gemini
    UPSERT is provably unreachable.
  - Unverifiable: whether Gemini CLI ever rewrites the tokens of a recorded message. The Gemini half is therefore kept
    minimal: route to the existing UPSERT and add the monotonic guard.
  - Clarified:
    - `created_at` is kept on update, so the dedup window stays anchored to the request start.
    - Updates count as imported.
    - The foreign-data_source guard gets its own test.
  - Land **before** DATA-04, DATA-18 and DATA-06, which all touch the same insert paths. DATA-18 will move
    `decide_session_write` into the shared writer.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B09 `data-sessions` (wave 1)

<a id="data-04"></a>

### DATA-04: Stop re-importing pruned session history (resumed Gemini/OpenCode sessions; sync download overwriting session_log_sync)
- **Type**: fix
- **Priority**: P1
- **Effort**: M
- **Files**: src-tauri/src/database/backup.rs, src-tauri/src/database/dao/usage_rollup.rs, src-tauri/src/database/mod.rs, src-tauri/src/services/session_usage.rs, src-tauri/src/services/session_usage_gemini.rs, src-tauri/src/services/session_usage_opencode.rs
- **Problem**:
  - `rollup_and_prune` aggregates detail rows older than the local-midnight cutoff into `usage_daily_rollups` and then
    deletes **all** of them (usage_rollup.rs:62-190). It runs at startup (mod.rs:151) and daily (backup.rs:276).
  - Session dedup only works while the detail row's `request_id` still exists. Any path that re-encounters already-pruned
    history therefore re-inserts it with its original `created_at`.
  - Summaries count that row next to the existing rollup for that day. The next prune adds it into the rollup again
    (`COALESCE(old.request_count,0) + new_req`, usage_rollup.rs:131-145), so historical usage is permanently inflated.

  Two triggers:
  1. **Resumed old sessions.**
     - Gemini re-parses the whole session JSON on every mtime change and ignores the stored offset
       (`let (last_modified, _last_offset)`, session_usage_gemini.rs:134).
     - OpenCode re-queries every message of a session whose watermark moved (session_usage_opencode.rs:101-115, 207).
     - The session manager offers exactly this action: `gemini --resume` (gemini.rs:172) and `opencode -s` (opencode.rs:152).
  2. **Sync download wipes per-device sync state.**
     - `session_log_sync` is in neither `SYNC_SKIP_TABLES` nor `SYNC_PRESERVE_TABLES` (backup.rs:19-33).
     - `dump_sql` exports it (:432-466), and `import_sql_string_for_sync` replaces the local table with the remote
       device's rows, while local `proxy_request_logs` and `usage_daily_rollups` are preserved.
     - Local files then have no state (other paths) or another machine's offsets (same paths). The next 60 s sync
       re-parses every Claude/Codex/Gemini/OpenCode file from the start and re-inserts all pruned history.
     - Each download followed by a prune adds another copy. With auto-sync between two devices this repeats indefinitely.
- **Proposed solution**:
  - **A. Keep sync state local.** Add `"session_log_sync"` to both `SYNC_SKIP_TABLES` and `SYNC_PRESERVE_TABLES`
    (backup.rs:19-33). An old remote snapshot that still contains rows is harmless: `restore_tables` clears the table and
    copies the local rows back.
  - **B. Pruned-history guard for resumed sessions.**
    - In `usage_rollup.rs` add `pub(crate) const USAGE_DETAIL_RETAIN_DAYS: i64 = 30;`. Use it instead of the literal
      `30` at mod.rs:151 and backup.rs:276.
    - Add `pub(crate) fn session_reimport_cutoff(now: DateTime<Local>) -> Result<i64, AppError>`, which wraps
      `compute_local_midnight_cutoff(now, USAGE_DETAIL_RETAIN_DAYS)`.
    - In `session_usage.rs` add `pub(crate) fn is_pruned_reimport(created_at: i64, has_prior_sync_state: bool, cutoff: i64) -> bool`
      (`has_prior_sync_state && created_at < cutoff`).
    - Gemini (`sync_single_gemini_file`):
      - `has_prior = last_modified > 0`. Compute the cutoff once per file.
      - For each message, compute `created_at` with the same RFC3339 parse the insert uses (factor out a small helper).
      - When `is_pruned_reimport`, count it as skipped and do not insert.
    - OpenCode (`sync_opencode_usage`, per session):
      - `has_prior = sess_last_modified > 0`.
      - Filter `query_result.messages` with a pure helper `filter_pruned_reimports(messages, has_prior, cutoff)` using
        `timestamp_ms / 1000` (only when `timestamp_ms > 0`).
    - Claude/Codex: same-file resync is offset-based and never re-inserts old lines, so no change here. DATA-12 applies the
      same guard to truncation rescans.
- **Acceptance criteria**:
  - `export_sql_string_for_sync()` contains no `INSERT INTO "session_log_sync"`.
  - `import_sql_string_for_sync()` keeps the local `session_log_sync` rows and discards the remote ones.
  - After `rollup_and_prune(30)`, touching a previously synced Gemini file, or adding a message to a previously synced
    OpenCode session, imports only messages newer than the cutoff. `usage_daily_rollups` totals for old days are unchanged.
  - First-time import of a never-synced file or session still imports its full history.
- **Test plan**:
  - `database/backup.rs` (`#[serial]` plus the test-home guard):
    - `sync_export_skips_session_log_sync`
    - `sync_import_preserves_local_session_log_sync`: the local DB has `('/local/a.jsonl',5,10,..)` and the remote has
      `('/remote/b.jsonl',1,1,..)`. After the import, only the local row exists.
  - `services/session_usage_gemini.rs`:
    - `test_resumed_old_session_does_not_reimport_pruned_messages`:
      1. Write a file with one message 40 days old and one recent, and sync.
      2. Run `db.rollup_and_prune(30)` and record the rollup sums.
      3. Append a new message, bump the mtime, and sync.
      4. Assert the old `request_id` is absent, the rollup sums are unchanged, and the new row exists.
    - `test_first_import_of_old_gemini_file_imports_history`
  - `services/session_usage.rs`: table test for `is_pruned_reimport`.
  - `services/session_usage_opencode.rs`: `test_filter_pruned_reimports_only_with_prior_state` (pure).
  - Run `cd src-tauri && cargo test --lib database::backup services::session_usage -- --test-threads=1`.
- **Risks / compat**:
  - A message first seen in an already-synced file or session with a timestamp older than the cutoff is skipped. This
    under-count is deliberate and documented in a code comment.
  - `session_log_sync` content stops travelling between devices. That is intended: it is per-device file state.
  - An older app version that imports a new snapshot will still wipe its own state. That is today's behaviour, not a
    regression.
  - No schema change.
- **Depends on**: DATA-03 (same Gemini file; land it first)
- **Review notes**:
  - Skeptics confirmed the resume mechanism. Skeptic 2's out-of-lane note on `session_log_sync` was verified in code
    (`dump_sql` exports every non-skipped table; the import preserves only `SYNC_PRESERVE_TABLES`) and folded in. It is
    the same double count with the same fix family, and it is the more frequent trigger.
  - **Dropped from the original**:
    - (a) Reinterpreting Gemini's `last_line_offset` as a timestamp watermark.
    - (b) Adding `AND time_updated > ?2` to `query_assistant_messages`. It would break the existing
      `test_query_assistant_messages_skips_incomplete` fixture, which has no `time_updated` column, and it is only a perf
      win.
    - The skeptic's simpler "prior state + rollup cutoff" rule replaces both and needs no persisted-format change.
  - **Not covered, follow-up**: Claude `--resume` may copy history into a *new* JSONL file, which has no prior state.
    This is unverifiable here and should be investigated separately; do not guess in this ticket.
  - Implementer pitfall: reuse the exact cutoff function that prune uses (shared constant). Do not reimplement "now - 30 days".
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B09 `data-sessions` (wave 1)

<a id="data-05"></a>

### DATA-05: Never count an unterminated trailing JSONL line as synced
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/services/session_usage.rs, src-tauri/src/services/session_usage_codex.rs
- **Problem**: Both JSONL parsers increment `line_offset` for every item `BufRead::lines()` yields **before** looking at
  it:
  - a final line without `\n` comes back as `Ok(partial)`;
  - a line cut mid-UTF-8 comes back as `Err`.

  They persist that count:
  ```rust
  // session_usage.rs:207-218 (codex :422-428 identical)
  for line_result in reader.lines() {
      line_offset += 1;
      if line_offset <= last_offset { continue; }
      let line = match line_result { Ok(l) => l, Err(_) => continue, // 容忍不完整的最后一行
  ...
  update_sync_state(db, &file_path_str, file_modified, line_offset)?;   // :354 (codex :589)
  ```
  A sync that overlaps the CLI's write of one line therefore skips that line forever.
  - For Codex it is worse: the completed line is re-parsed later and advances `prev_total`, but its insert is skipped
    (`line_offset <= last_offset`, around :548-552). That delta is lost for good.
- **Proposed solution**:
  - Add a reader in `session_usage.rs`, for example an iterator `CompleteJsonlLines<R: BufRead>` that yields
    `(line_no: i64, line: String)` and exposes `lines_consumed()`. It:
    - uses `read_until(b'\n')` into a reused `Vec<u8>`;
    - strips `\n` and one trailing `\r`;
    - decodes with `String::from_utf8_lossy`;
    - numbers lines exactly like `lines()` (blank lines included);
    - for a final chunk **without** `\n`: yields and counts it only if
      `serde_json::from_slice::<serde::de::IgnoredAny>(chunk.trim_ascii())` succeeds (a complete JSON value). Otherwise it
      stops without counting it.
  - Use it in `sync_single_file` and `sync_single_codex_file`, and persist `lines_consumed()`.
  - `codex_history_replay_boundary` and `read_codex_session_identity` may keep `lines()`. Their numbering is identical for
    terminated lines.
- **Acceptance criteria**:
  - A trailing partial line is not counted. After the writer finishes it, the next sync imports it, for both Claude and Codex.
  - An unterminated but complete JSON final line is imported (no starvation).
  - Line numbering equals `lines()` for fully terminated input, including blank and CRLF lines.
  - Existing session tests stay green.
- **Test plan**:
  - Helper tests in `session_usage.rs`:
    - `complete_lines_numbering_matches_std_lines` (fixture with blank lines, CRLF, an invalid-UTF-8 middle line)
    - `complete_lines_skips_unterminated_partial_json`
    - `complete_lines_accepts_unterminated_complete_json`
  - `session_usage.rs`: `test_partial_trailing_line_is_retried_next_sync`:
    1. Write line 1 plus the first half of line 2 with no newline, and sync.
    2. Assert 1 row and offset 1.
    3. Append the rest plus `\n`, bump the mtime, and sync.
    4. Assert 2 rows.
  - `session_usage_codex.rs`: `test_codex_partial_trailing_event_is_retried` (same pattern with cumulative `token_count`
    events). Assert that the delta of the completed event is inserted.
  - Run `cd src-tauri && cargo test --lib services::session_usage`.
- **Risks / compat**:
  - Stored offsets keep their meaning (count of consumed lines).
  - An invalid-UTF-8 line in the middle of a file is now decoded lossily instead of skipped. That is an improvement, and
    it should be mentioned in the PR.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 confirmed the bug, including the Codex loss.
  - Priority lowered P1 → **P2**, because it needs a sync to race a single write.
  - Rejected the original claim that "a last line that never gets a newline is harmless": such a line would never be
    imported. Hence the complete-JSON acceptance rule, which is safe because a truncated JSON object cannot parse.
  - Added a numbering-parity test, because stored offsets and Codex replay boundaries depend on `lines()` numbering.
  - DATA-12 builds on this reader.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B09 `data-sessions` (wave 1)

<a id="data-07"></a>

### DATA-07: Run usage Tauri commands on the blocking pool instead of the main thread
- **Type**: perf
- **Priority**: P1
- **Effort**: S
- **Files**: src-tauri/src/commands/usage.rs
- **Problem**:
  - All 13 commands in `commands/usage.rs` are synchronous `#[tauri::command] pub fn`, at :12, 31, 48, 67, 86, 105, 116,
    125, 175, 252, 262, 278 and 328.
  - tauri-macros 2.5.5 `body_blocking` (wrapper.rs:359-389) emits `let result = $path(..); kind.block(result, resolver)`,
    so they run inline in the IPC handler on the **main thread**.
  - The dashboard refetches several of them every 30 s (`DEFAULT_REFETCH_INTERVAL_MS`, src/lib/query/usage.ts:10). Each
    runs correlated-EXISTS aggregations.
  - `sync_session_usage` (DataSourceBar.tsx:38) walks every session file.
  - Whenever a background job holds the DB mutex (backup, rollup+vacuum, first session import), the window freezes.
    Debounced `usage-log` events every 200 ms during imports (usage_events.rs:22-66) make this worse.
- **Proposed solution**:
  - Add a private helper in `commands/usage.rs`:
    ```rust
    async fn run_db<T, F>(db: Arc<Database>, f: F) -> Result<T, AppError>
    where F: FnOnce(&Database) -> Result<T, AppError> + Send + 'static, T: Send + 'static
    ```
    It runs `tauri::async_runtime::spawn_blocking(move || f(&db))` and maps the `JoinError` to `AppError::Message`.
  - Convert all 13 commands to `pub async fn` with identical names and parameters. Each one clones `state.db` (an
    `Arc<Database>`), moves owned args into the closure, and keeps returning `Result<_, AppError>`.
  - The `lib.rs` background loops are **out of scope**; they belong to SHELL-10.
- **Acceptance criteria**:
  - No `#[tauri::command]` in `commands/usage.rs` is a sync `fn`.
  - Every command body goes through `run_db`.
  - The invoke handler list and the frontend are unchanged.
  - `cargo clippy --all-targets -- -D warnings`, `cargo test` and `pnpm typecheck` pass.
- **Test plan**: In `commands/usage.rs` `#[cfg(test)]`, add `#[tokio::test]` tests:
  - `run_db_returns_closure_value` on `Database::memory()`;
  - `run_db_maps_panic_to_error`, where a panicking closure yields `Err`, not a panic.

  Then run `cd src-tauri && cargo clippy --all-targets -- -D warnings && cargo test --lib commands::usage`, and `pnpm typecheck`.
- **Risks / compat**:
  - Queries can now be issued concurrently but still serialize on the mutex.
  - The manual `sync_session_usage` could already overlap the 60 s loop, so this adds no new race.
  - Async commands that borrow `State<'_>` must return `Result`; they all already do.
- **Depends on**: DATA-11 (both edit `get_model_pricing`/`delete_model_pricing`; land DATA-11 first)
- **Review notes**:
  - Skeptic 1 confirmed the main-thread execution from the macro source.
  - Narrowed: the `lib.rs` half duplicates **SHELL-10**, which has the better spec with a first-sync delay, so it was
    removed.
  - Effort lowered M → S, because the remaining work is mechanical.
  - **Pitfall**: do **not** "fix" this by adding `#[tauri::command(async)]` to the sync functions. `body_async` calls the
    sync body inside `async move { $path(..) }`, which just moves the blocking work onto a tokio worker shared with the
    local proxy. Use `spawn_blocking`.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B08 `data-backup` (wave 1)

<a id="data-09"></a>

### DATA-09: Bound usage-script JavaScript execution (time, memory, response size) and run it on the blocking pool
- **Type**: security
- **Priority**: P1
- **Effort**: S
- **Files**: src-tauri/src/usage_script.rs
- **Problem**:
  - User-supplied or deep-link-imported JS (deeplink/provider.rs:246-270) is evaluated twice in QuickJS, **synchronously
    inside `async fn execute_usage_script`** (usage_script.rs:9-212): first the config (:34-58), then the config again
    plus `extractor.call` (:115-166).
  - Callers are async commands on Tauri's tokio runtime (`commands/provider.rs:383, 677`).
  - No interrupt handler or memory limit is set; `grep set_interrupt_handler|set_memory_limit` finds nothing.
  - A `while(true){}` in either phase pins a tokio worker at 100% forever. With auto-refresh, stuck workers pile up until
    the runtime that also serves the local proxy starves. Unbounded allocation can OOM the app.
  - The response body is read with `resp.text()` (:262). Its duration is bounded by the ≤30 s request timeout (:227;
    reqwest's timeout covers the body), but its **size** is not.
  - rquickjs 0.8.1 provides `Runtime::set_interrupt_handler` and `set_memory_limit`. The memory limit is effective,
    because the `rust-alloc`/`allocator` features are off.
- **Proposed solution**:
  - Add constants `JS_EXEC_TIMEOUT = 5s`, `JS_MEMORY_LIMIT = 64 MiB` and `MAX_RESPONSE_BYTES = 4 MiB`.
  - Add `fn sandboxed_runtime(deadline: Instant) -> Result<Runtime, AppError>`. It calls
    `set_memory_limit(JS_MEMORY_LIMIT)` and `set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)))`.
    Do **not** call `set_max_stack_size`: QuickJS already defaults to 256 KiB, and 512 KiB would *raise* it.
  - Factor out two pure functions that take the deadline:
    - `fn eval_request_config(script: &str, deadline: Instant) -> Result<RequestConfig, AppError>`
    - `fn run_extractor(script: &str, response_json: &str, deadline: Instant) -> Result<Value, AppError>`

    After any JS error, if `Instant::now() >= deadline`, map it to
    `AppError::localized("usage_script.js_timeout", "脚本执行超时", "Script execution timed out")`.
  - In `execute_usage_script`, run each phase with `tokio::task::spawn_blocking(move || …)`. Create the `Runtime`
    **inside** the closure: the stack-limit baseline is taken on the creating thread. Only `String`s cross threads.
    Map a `JoinError` to an `AppError`.
  - Replace `resp.text()` with a `resp.chunk().await` loop that fails with `usage_script.response_too_large` once more
    than `MAX_RESPONSE_BYTES` have been read. Then decode as UTF-8 (lossy, as `text()` does).
- **Acceptance criteria**:
  - An infinite loop in either phase returns `Err(usage_script.js_timeout)` instead of hanging.
  - A memory bomb returns `Err` and the process survives.
  - A response over 4 MiB returns `usage_script.response_too_large`.
  - Existing usage-script tests and behaviour are unchanged.
- **Test plan**: In `usage_script.rs` tests:
  - `eval_config_infinite_loop_times_out`: `eval_request_config("while(true){}", now+200ms)` returns the timeout error in
    under 2 s.
  - `extractor_infinite_loop_times_out` via `run_extractor`.
  - `memory_bomb_is_rejected`: `let a=[]; while(true) a.push(new Array(1e6).fill(1))` with a 2 s deadline must return
    `Err` (out of memory or timeout).
  - One end-to-end `#[tokio::test] execute_usage_script_rejects_infinite_loop` with `base_url=""` and
    `template_type=Some("custom")`. It is network-free because validation is skipped and eval fails before HTTP. It takes
    about 5 s; mark it with a comment.
  - Run `cd src-tauri && cargo test --lib usage_script`.
- **Risks / compat**:
  - A legitimate script needing more than 5 s of pure JS, or a 64 MiB heap, is very unlikely. The limits are constants.
  - A 4 MiB cap could reject a huge legitimate JSON response; that is acceptable for quota endpoints.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 confirmed the core issue: interrupts are polled on backward jumps (quickjs.c:15913), the memory limit is
    effective, and the closure type fits.
  - Corrected from the original:
    - (a) "No stack limit" is false (default 256 KiB). The `deep_recursion` test would pass today, and
      `set_max_stack_size(512 KiB)` was removed.
    - (b) The response read is time-bounded; only size is unbounded.
  - Changed:
    - Raised the heap to 64 MiB (a parsed 4 MiB JSON can exceed 32 MiB).
    - The deadline is injectable, so tests run in milliseconds.
    - Timeout detection uses the deadline rather than error-string matching.
  - Pitfall: `rquickjs::Runtime` must be created and used on the same blocking thread.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B10 `data-misc` (wave 1)

<a id="data-10"></a>

### DATA-10: Fix session-list tail parsing that loses last-activity/summary on multibyte or long last lines
- **Type**: fix
- **Priority**: P1
- **Effort**: S
- **Files**: src-tauri/src/session_manager/providers/utils.rs, src-tauri/src/session_manager/providers/claude.rs (tests only)
- **Problem**: `read_head_tail_lines` (utils.rs:13-49) seeks to `len - 16 KiB` and collects with `map_while(Result::ok)`:
  ```rust
  // utils.rs:37-48
  let seek_pos = file_len.saturating_sub(16_384);
  ...
  let all_tail: Vec<String> = tail_reader.lines().map_while(Result::ok).collect();
  let skip_first = if seek_pos > 0 { 1 } else { 0 };
  ```
  This fails in two ways:
  1. If the seek lands on a UTF-8 continuation byte, the first partial line is invalid UTF-8, so `lines()` yields `Err`,
     `map_while` stops, and the **whole tail is empty**. This is common in CJK transcripts, because Node's
     `JSON.stringify` and serde_json write non-ASCII raw.
  2. If the last line is longer than 16 KiB (tool results often are), the window holds one partial line, and
     `skip_first` drops it.

  In both cases the callers get no tail: Claude (claude.rs:128), Codex (codex.rs:300), OpenClaw (openclaw.rs:187) and
  Hermes (hermes.rs:312). `last_active_at` is `None`, so sorting (session_manager/mod.rs:87-91,
  `last_active_at.or(created_at)`) falls back to `created_at`. Claude's summary and custom title, which only come from the
  tail (claude.rs:187-221), are lost too. The small-file branch (< 16 KiB) has the same `map_while` truncation on an
  invalid-UTF-8 line.
- **Proposed solution**: Work on raw bytes and keep the signature.
  - **Small files** (< 16 KiB): read all bytes, split on `b'\n'`, strip one trailing `\r`, decode each line with
    `String::from_utf8_lossy`, and drop empty lines. head = first `head_n`, tail = last `tail_n`.
  - **Head** (large files): use a `read_until(b'\n')` loop for up to `head_n` lines, with lossy decoding.
  - **Tail** (large files): `window = 16 KiB`, then loop:
    1. Read `[len - window, len)`.
    2. Split on `b'\n'`. Drop the first segment when `len - window > 0`. Drop empty segments.
    3. If at least one complete line remains, or `window >= min(len, 4 MiB)`, stop. Otherwise double `window`.

    Return the last `tail_n` lines, decoded lossily. **Grow only while there are zero complete lines.** Do not grow to
    satisfy `tail_n`.
  - Factor the tail logic as `fn read_tail_lines(file: &mut (impl Read + Seek), len: u64, tail_n: usize) -> io::Result<(Vec<String>, u64 /*bytes read*/)>`
    so tests can assert the IO amount.
- **Acceptance criteria**:
  - The tail is non-empty when the window starts mid-character.
  - A final line of up to 4 MiB is returned.
  - When the last 16 KiB contain at least one complete line, exactly 16 KiB are read (no growth).
  - Small files with an invalid-UTF-8 line now keep the remaining lines. This is an intentional improvement.
  - Existing session_manager tests pass.
- **Test plan**:
  - In `utils.rs`:
    - `tail_survives_seek_inside_multibyte_char`: lines full of `中文`, with padding computed so that
      `bytes[len-16384]` is a continuation byte. **Assert that inside the test**, so a later refactor cannot make the test
      vacuous.
    - `tail_includes_last_line_longer_than_window` (40 KiB last line).
    - `common_case_reads_single_window` (bytes_read == 16384).
    - `invalid_utf8_line_does_not_truncate_tail`.
    - `small_file_keeps_lines_after_invalid_utf8`.
  - In `claude.rs`: `parse_session_reads_last_active_from_long_final_line`.
  - Run `cd src-tauri && cargo test --lib session_manager`.
- **Risks / compat**:
  - The worst case reads 4 MiB, and only when the last 2 MiB+ hold no newline.
  - No data-format impact.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed both failure modes. The sort is at mod.rs:87-91, not 89-93.
  - **Changed the growth rule.** The original "double until `tail_n` (30) complete lines" would usually grow the window,
    because 30 transcript lines with tool results are often hundreds of KB. `scan_sessions` parses every JSONL on each
    list load, so that would be a large IO regression.
  - Added an IO-amount test that pins the common case to a single 16 KiB read.
  - The small-file branch changes behaviour (lossy decode); the AC wording was updated accordingly.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B10 `data-misc` (wave 1)

<a id="data-11"></a>

### DATA-11: Stop resurrecting deleted built-in model prices
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/database/schema.rs, src-tauri/src/database/dao/model_pricing.rs (new) or src-tauri/src/database/dao/mod.rs, src-tauri/src/commands/usage.rs
- **Problem**:
  - `delete_model_pricing` runs a plain `DELETE` (commands/usage.rs:262-275).
  - Every `get_model_pricing` calls `ensure_model_pricing_seeded()` (:125-127), which re-inserts every built-in price with
    `INSERT OR IGNORE` (schema.rs:1516, 2376; 2746-2755).
  - The delete mutation invalidates and refetches (src/lib/query/usage.ts:383-391), so a deleted built-in price reappears
    immediately.
  - Startup (mod.rs:145), `memory()` (:196), restore (backup.rs:595) and the v1→v2 and v8→v9 migrations (schema.rs:721, 1265) also
    re-seed.
  - The UI shows the delete button for built-in rows, and the confirm text says the action "cannot be undone"
    (en.json:1510). Users cannot remove a built-in entry, for example to let prefix matching fall through to another row.
- **Proposed solution**:
  - In `schema.rs`:
    - Add `const MODEL_PRICING_TOMBSTONES_KEY: &str = "model_pricing_deleted_ids";`.
    - Add `fn load_pricing_tombstones(conn) -> HashSet<String>`. It reads the JSON array from the `settings` table; a
      missing table, missing key or bad JSON means an empty set, with a `log::warn!` on bad JSON.
    - `seed_model_pricing` skips tombstoned ids. That covers init, `memory()`, restore, migrations and reads.
  - Add `Database` methods:
    - `delete_model_pricing(&self, model_id)`: in one transaction, `DELETE` the row and add the id to the tombstone set.
      Always add it, even for user-added ids; this is harmless.
    - `upsert_model_pricing(&self, …)`: `INSERT OR REPLACE` and remove the id from the tombstones, in one transaction.
  - The `delete_model_pricing`/`update_model_pricing` commands delegate to these methods, keeping their names, arguments
    and validation. `update_model_pricing` keeps its cost backfill call.
  - **Keep** the `ensure_model_pricing_seeded()` call in `get_model_pricing`. It is now tombstone-aware.
    `import_sql_string_inner` does not seed, so this call is what fills in new built-ins after importing an old export.
  - `repair_current_model_pricing` is unchanged. It only runs guarded `UPDATE`s and cannot resurrect a row.
- **Acceptance criteria**:
  - A deleted built-in price stays deleted across `get_model_pricing`, `ensure_model_pricing_seeded` and `Database` re-init.
  - Re-adding it via update clears the tombstone.
  - Tombstones survive SQL export/import, because `settings` is exported.
  - Deleting a user-added model works and leaves no visible side effect.
  - Corrupt tombstone JSON does not break seeding.
- **Test plan**: In `database/tests.rs` (or the new dao module):
  - `deleted_builtin_pricing_stays_deleted_after_reseed` (delete `gpt-5-mini`, call `ensure_model_pricing_seeded`, assert
    the row is absent)
  - `upserting_tombstoned_model_clears_tombstone`
  - `deleting_user_added_pricing_is_harmless`
  - `seed_tolerates_corrupt_tombstone_json`
  - `pricing_tombstones_survive_export_import` (`#[serial]` plus the test-home guard)

  Run `cd src-tauri && cargo test --lib pricing database::tests`.
- **Risks / compat**:
  - The new settings key is additive. It travels with WebDAV sync, which is consistent with `model_pricing` itself being
    synced.
  - There is no "restore defaults" path for a deleted built-in other than re-adding it by hand. That is acceptable, and the
    confirm text is now accurate.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed the bug, including the UI evidence.
  - Corrected from the original:
    - (a) `repair_current_model_pricing` needs no tombstone handling, because it is UPDATE-only with old-value guards.
    - (b) **Do not** drop the `ensure_model_pricing_seeded()` call from `get_model_pricing`. `import_sql_string_inner`
      does not seed, so dropping it would leave imported old exports without new built-ins until restart.
  - Added user-added-delete and corrupt-JSON cases.
  - Land before DATA-07, which rewraps the same commands.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B08 `data-backup` (wave 1)

<a id="data-13"></a>

### DATA-13: Harden terminal-resume command construction against shell injection
- **Type**: security
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/session_manager/terminal/mod.rs, src-tauri/src/session_manager/providers/utils.rs, src-tauri/src/session_manager/providers/claude.rs, src-tauri/src/session_manager/providers/codex.rs, src-tauri/src/session_manager/providers/gemini.rs, src-tauri/src/session_manager/providers/grokbuild.rs, src-tauri/src/session_manager/providers/opencode.rs
- **Problem**: `build_shell_command` wraps `cwd` in **double** quotes and escapes only `\` and `"`
  (terminal/mod.rs:309-321):
  ```rust
  format!("cd {} && {}", shell_escape(dir), command)
  fn shell_escape(value: &str) -> String {
      let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
      format!("\"{escaped}\"")
  }
  ```
  - POSIX shells still expand `$(...)`, backticks and `$VAR` inside double quotes.
  - `cwd` comes from the session file (for example claude.rs:148-151), so a project directory named
    `/tmp/x$(touch ~/pwned)` runs code when the user clicks Resume.
  - A plain `~/work/$proj` directory resumes into the wrong path today.
  - Only the launchers that embed cwd in a shell string are affected: **Terminal.app (:33), iTerm (:56), kitty (:117),
    and the custom template (:280-306)**. Ghostty, WezTerm, Kaku and Alacritty pass cwd as a separate argv element.
  - The resume command itself is built from a session id read from file contents: claude.rs:251, codex.rs:414,
    gemini.rs:172, grokbuild.rs:192, opencode.rs:152 and :476. It reaches every launcher without validation, including
    Warp's `exec {command}` script (:225).
  - Runtime is macOS-only (:13-15), but the builders are pure and testable on Linux.
- **Proposed solution**:
  - Make `shell_escape` POSIX single-quote quoting: `'` + `s.replace('\'', "'\\''")` + `'`. Keep `escape_osascript`
    applied afterwards for AppleScript.
  - In `build_shell_command`, return `Err` (make it `Result<String, String>`) for a cwd containing NUL, `\n`, `\r` or `\`.
    Backslashes are refused because fish, a common login shell, treats `\\` and `\'` as escapes inside single quotes. This
    makes quoting unambiguous across sh, bash, zsh and fish.
  - In `launch_custom`, substitute `{cwd}` with `shell_escape(dir)`.
  - Add `pub fn is_safe_session_id(id: &str) -> bool` in `providers/utils.rs`, matching `^[A-Za-z0-9._:-]{1,128}$`
    (hand-rolled; no regex dependency needed). At each of the six sites, set
    `resume_command = is_safe_session_id(&id).then(|| format!(…))`.
- **Acceptance criteria**:
  - For inputs containing `$()`, backticks, `$VAR`, single and double quotes, and spaces, the escaped cwd survives
    `/bin/sh -c "printf %s <escaped>"` byte-for-byte.
  - A cwd with `\`, a newline or NUL is rejected with an error rather than run.
  - Malicious session ids produce `resume_command: None`; the Resume button is already disabled for `None`
    (SessionManagerPage.tsx:1528).
  - UUIDs, UUIDv7, `ses_…` and `session-to-delete` ids still get the unchanged command string.
- **Test plan**:
  - In `terminal/mod.rs`:
    - `shell_escape_prevents_command_substitution`
    - `shell_escape_handles_single_quotes`
    - `#[cfg(unix)] shell_escape_round_trips_through_sh`
    - `build_shell_command_rejects_backslash_and_newline`
    - Update the existing assertion at :380 to `'/tmp/project dir'`.
  - In `utils.rs`: `is_safe_session_id_accepts_known_formats_rejects_metachars`.
  - In `claude.rs`: `parse_session_with_malicious_session_id_has_no_resume_command`.
  - Run `cd src-tauri && cargo test --lib session_manager`.
- **Risks / compat**:
  - The visible command string for normal ids is unchanged.
  - Directories containing a backslash can no longer be resumed via Terminal, iTerm or kitty. This is rare on macOS; the
    error explains why.
  - Custom templates that already quoted `{cwd}` would double-quote it. That path is unreachable from the UI today
    (SessionManagerPage.tsx:430-433); document this in a code comment.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed the escaping flaw and the unvalidated session ids, but showed the affected-terminal list was wrong
    (corrected above).
  - Changed:
    - Added the fish/backslash handling (reject), because the `/bin/sh` round-trip test proves POSIX behaviour only.
    - Made `build_shell_command` fallible instead of silently dropping the `cd`.
  - Threat model: both vectors need a crafted directory name or write access to CLI data dirs, so this is
    defense-in-depth (P2). It also fixes a real correctness bug for directories containing `$`.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B10 `data-misc` (wave 1)

<a id="data-18"></a>

### DATA-18: Extract a shared session-usage row writer for the four session parsers
- **Type**: refactor
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/services/session_usage_store.rs (new), src-tauri/src/services/mod.rs, src-tauri/src/services/session_usage.rs, src-tauri/src/services/session_usage_codex.rs, src-tauri/src/services/session_usage_gemini.rs, src-tauri/src/services/session_usage_opencode.rs
- **Problem**: The four insert functions are near-copies, about 480 lines in total: session_usage.rs:410-522,
  session_usage_codex.rs:595-707, session_usage_gemini.rs:228-358 and session_usage_opencode.rs:312-433. Each repeats:
  - timestamp → epoch conversion with a `now()` fallback;
  - building a `DedupKey` and calling `should_skip_session_insert`;
  - a pricing lookup, a `CostCalculator` call, and five `"0"` strings as the fallback;
  - the same 24-column positional INSERT.

  They have already diverged in undocumented ways:
  - Conflict policy: Gemini uses UPSERT, the others `OR IGNORE`.
  - Return value:
    - Claude (:519) and Codex (:704) return `Ok(true)` even when `OR IGNORE` inserted nothing, which inflates `imported`;
    - OpenCode returns `inserted_rows > 0` (:432);
    - Gemini returns `changes() > 0` (:353).
  - Notification: OpenCode never calls `notify_log_recorded()`.
  - Cost: Claude uses `CostCalculator::calculate`, which is equivalent to `calculate_for_app("claude")`
    (calculator.rs:44-69). OpenCode trusts `msg.cost > 0` (:345-357).
  - Timestamp source: OpenCode's `created_at` comes from epoch ms, not RFC3339.

  Fixes such as DATA-03 and DATA-06 would otherwise have to be applied four times.
- **Proposed solution**:
  1. **First commit: characterization tests.** Pin each parser's `(imported, skipped)` counts and `notify_log_recorded`
     behaviour on the existing fixtures. The current divergences above must be visible in these tests.
  2. Add `services/session_usage_store.rs` with:
     - `pub(crate) struct SessionSource { provider_id, app_type, data_source, provider_type, write_policy }` and consts
       `CLAUDE`, `CODEX`, `GEMINI`, `OPENCODE`. `write_policy` is `Immutable` (Codex, OpenCode) or `Upgradable`
       (Claude, Gemini; the DATA-03 decision).
     - `pub(crate) struct SessionUsageRow { request_id, model, input, output, cache_read, cache_creation, session_id, created_at: i64, cost_override: Option<Decimal> }`.
       Parsers compute `created_at`.
     - `pub(crate) fn parse_session_timestamp(Option<&str>) -> i64` (RFC3339 with `now()` fallback). OpenCode keeps its
       epoch-ms conversion.
     - `fn compute_session_costs(conn, app_type, &row) -> CostColumns`, which uses `calculate_for_app` for all apps and
       honours `cost_override` (OpenCode).
     - `pub(crate) fn write_session_row(conn, &SessionSource, &SessionUsageRow) -> Result<WriteOutcome, AppError>`, where
       `WriteOutcome` is `Inserted | Updated | Skipped`. DATA-06 later batches this.
  3. **Explicit semantic decisions**, each documented in the PR and updated in the characterization tests:
     - `imported` counts only `Inserted | Updated`. This fixes the Claude/Codex inflation.
     - All four sources notify when a row changed. OpenCode gains notifications.
     - `input_token_semantics` is left at its default. This is out of scope; note it for the usage-semantics owner.
  4. The parsers keep file/DB parsing and the DATA-04 guard, and call the store.
- **Acceptance criteria**:
  - The four `insert_*` functions are removed or reduced to building a `SessionUsageRow`.
  - All existing session_usage tests pass. Characterization tests change only where step 3 says so.
  - Stored rows are column-for-column identical for every existing fixture: compare `SELECT * … ORDER BY request_id`
    before and after in a test.
  - clippy is clean.
- **Test plan**:
  - Characterization tests in each parser module first.
  - Then unit tests in `session_usage_store.rs`:
    - `parse_session_timestamp` (valid / invalid / missing);
    - `write_session_row` for insert, skip on proxy match, upgradable update, immutable skip, and cost override.
  - Run `cd src-tauri && cargo test --lib services::session_usage services::usage_stats` and
    `cargo clippy --all-targets -- -D warnings`.
- **Risks / compat**:
  - No stored-format change.
  - The visible behaviour changes are limited to the sync-result counts and OpenCode notifications, both deliberate.
- **Depends on**: DATA-03, DATA-04, DATA-05
- **Review notes**:
  - Skeptic 2 confirmed the duplication and listed divergences the original ticket missed (return semantics,
    notification, calculator, timestamp source, `input_token_semantics`). They are now explicit decisions, guarded by
    characterization tests written first.
  - Replaced the weak "≥150 LOC reduction" criterion with a row-level equality check.
  - **Re-sequenced**: DATA-18 now comes *before* DATA-06, which batches inside this writer. That removes DATA-06 from this
    ticket's dependencies and avoids restructuring four copies twice.
- **Verdict**: ACCEPT_WITH_CHANGES

---

## Follow-up candidates found in review (not ticketed)
- Claude `--resume` may write copied history into a **new** JSONL file. That file has no sync state, so DATA-04's guard
  does not apply. Verify the CLI behaviour first; if it does this, extend the guard, for example by checking whether a
  session rollup row exists for that day.
- Make `Database::memory()` run migrations, so unit tests run on the production schema. This is gated on DATA-17's
  allowlist, and existing tests' seeded data must be checked.
- Set `input_token_semantics` in the shared session writer (DATA-18) for Codex/Gemini rows, whose input includes cache
  reads. This needs the usage-semantics owner.
- Byte-offset resume for Claude JSONL (the deferred half of DATA-12), only if profiling justifies a v16 migration.
- Carried over from the original file:
  - `check_provider_limits` has non-sargable predicates and an unused frontend hook.
  - `backfill_missing_usage_costs_on_conn` does full scans.
  - `local_day_start_rfc3339` has a DST-gap fallback problem.
  - `balance.rs` has no tests.
  - `session_manager::load_messages` does no path validation.
  - WAL + `synchronous=NORMAL` for the main DB would need a guarded rollout because of user-relocated config dirs.

## Out-of-lane notes (from the original, still valid)
- `database/dao/providers.rs:48,154` and `dao/mcp.rs:37-38`: `unwrap_or_default()` on meta JSON silently drops all
  `ProviderMeta` on a parse error. A downgrade followed by a save wipes it. Owner: provider area.
- `proxy/usage/logger.rs:52`: every proxied request does an autocommit INSERT under the global mutex with
  `synchronous=FULL`. Owner: proxy area.
- `get_all_providers` (dao/providers.rs:72-99) has an N+1 query pattern, and `provider_endpoints` has no index on
  `(provider_id, app_type)`. Owner: provider area.
- **Batch**: B09 `data-sessions` (wave 1)

