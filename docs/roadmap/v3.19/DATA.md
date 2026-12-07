# DATA — SQLite, usage, sessions, backup, usage scripts

Reviewed tickets selected for the v3.19 development phase. Each ticket was drafted by an area auditor (carried backlog items were re-validated against the code at commit `8e8ebd9`), checked by two independent adversarial skeptics, then ruled on and amended by a design reviewer. The **Review notes** of a ticket override its proposal where they differ. Line numbers refer to `8e8ebd9`.

| Ticket | Batch | Type | Priority | Effort | Title |
|---|---|---|---|---|---|
| [DATA-23](#data-23) | C01 (wave 1) | security | P3 | S | Validate backup filenames with one helper that rejects drive prefixes and Windows-invalid new names |
| [DATA-21](#data-21) | C01 (wave 1) | fix | P1 | S | Re-sync live configs after restoring a database backup and report partial failures |
| [DATA-06](#data-06) | C04 (wave 1) | perf | P2 | M | Write each file's session-usage rows in chunked transactions and keep the sync state on transient DB errors |
| [DATA-17](#data-17) | C04 (wave 1) | test | P2 | S | Add schema parity and idempotency tests for the migration chain |
| [DATA-16](#data-16) | C04 (wave 1) | test | P2 | S | Add unit tests for subscription credential parsing and expiry logic |
| [FU-02](#fu-02) | C12 (wave 1) | security | P2 | M | Make the usage-script time limit cover regex backtracking by upgrading rquickjs to 0.11 |
| [DATA-27](#data-27) | C17 (wave 1) | perf | P2 | S | Cache pricing misses and reuse prepared statements in the usage-cost backfill |
| [DATA-30](#data-30) | C17 (wave 1) | feature | P2 | M | Export the filtered request log to CSV (paged backend export plus an "Export CSV" button) |
| [DATA-14](#data-14) | C18 (wave 1) | security | P3 | S | Detect balance / coding-plan providers by URL host, not substring |
| [DATA-29](#data-29) | C18 (wave 1) | feature | P2 | M | Show per-session token usage and cost for Claude Code and Codex sessions in the session manager |
| [FU-16](#fu-16) | C20 (wave 1) | i18n | P3 | S | Stop showing Simplified Chinese usage-script errors to Japanese users and to first-run users whose language is not set |
| [DATA-08](#data-08) | C22 (wave 1) | perf | P2 | S | Restore preserved local tables in one transaction with a reused statement during sync import |

---

<a id="data-23"></a>

### DATA-23: Validate backup filenames with one helper that rejects drive prefixes and Windows-invalid new names
- **Origin**: new
- **Type**: security
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/database/backup.rs
- **Problem**:
  - `restore_from_backup` (backup.rs:786-795), `rename_backup` (:916-925, old name) and `delete_backup` (:979-988)
    each duplicate the check `contains("..") || contains('/') || contains('\\') || !ends_with(".db")` and then call
    `backup_dir.join(filename)`.
  - The check does not reject a drive prefix. On Windows, `C:evil.db` has a prefix but no root, and `Path::join`
    with such a component **replaces** the base path (documented std behaviour). So:
    - `delete_db_backup("C:evil.db")` deletes `evil.db` in drive C's current directory;
    - restore would read that file.
  - The new name in `rename_backup` (:927-951) comes from free text (BackupListSection.tsx, `editValue.trim()`) and
    rejects only `..`, `/`, `\` and NUL:
    - `C:x` escapes the backups folder on Windows;
    - Windows-invalid characters (`<>:"|?*`, control characters, reserved device names such as `CON`, trailing dot or
      space) fail later with a confusing IO error.
  - The length check `name_part.len() > 100` (:936) counts **bytes**, while the message says "max 100 characters",
    so a 34-character CJK name is rejected.
- **Proposed solution**:
  - Add a pure `fn validate_backup_file_name(name: &str, rules: NameRules) -> Result<(), AppError>`, where
    `NameRules { strict: bool, windows_paths: bool }`.
  - Rules for **existing names** (restore, delete, the rename source), called with
    `strict: false, windows_paths: cfg!(windows)`:
    - non-empty;
    - `Path::new(name).components()` yields exactly one `Component::Normal`, equal to `name`;
    - no `/`, `\` or NUL;
    - ends with `.db`;
    - if `windows_paths`, no `:` at all (NTFS names cannot contain it, so this only rejects prefix/stream syntax).

    On Unix, existing names such as `before 10:30.db` stay manageable.
  - Rules for **new rename targets**, called with `strict: true` regardless of platform:
    - everything above, plus no `:`, `<`, `>`, `"`, `|`, `?`, `*` and no control characters (< 0x20);
    - no Windows reserved device stem (case-insensitive `CON`, `PRN`, `AUX`, `NUL`, `COM0-9`, `LPT0-9`, compared on
      the part before the first `.`);
    - no trailing `.` or space in the name part;
    - name part ≤ 100 **characters** (`chars().count()`) and the whole file name ≤ 255 bytes.
  - Keep the existing messages: "Invalid backup filename" (existing names), "Invalid characters in new name", "Name
    too long (max 100 characters)", "New name cannot be empty". Remove the three inline checks.
- **Acceptance criteria**:
  - Existing-name rules (all three operations):
    - `../x.db`, `a/b.db`, `a\b.db`, empty and `x.txt` are rejected on every platform;
    - `C:evil.db` and `a:b.db` are rejected with `windows_paths: true`;
    - `before 10:30.db` is accepted with `windows_paths: false`.
  - New-name rules: `C:x`, `x?`, `a:b`, `NUL`, `con.backup`, `name.` and `x<y` are rejected. A 100-character CJK name
    is accepted if ≤ 255 bytes; a 101-character name is rejected. Ordinary names (incl. CJK) are accepted.
  - No duplicate inline checks remain in the three functions.
- **Test plan**:
  - `backup_file_name_validation_table` in backup.rs: pure, no filesystem; every case runs with both `windows_paths`
    values on Linux.
  - `rename_backup_rejects_drive_prefixed_new_name` using `BackupTestHome`.
  - Run `cargo test --lib database::backup -- --test-threads=1`.
- **Risks / compat**:
  - On Unix, a user can no longer *rename to* a name containing `:` or the other Windows-invalid characters. That is
    intended, for portable names. Existing such backups remain restorable, renamable and deletable.
  - Auto-generated names are unaffected.
- **Depends on**: none. It lands first in the backup group; DATA-33 reuses the helper. SYNC-17 does not edit
  `rename_backup` itself but shares the file.
- **Review notes**:
  - Both skeptics confirmed the triplication and the drive-prefix behaviour.
  - Changes:
    - The acceptance list previously said all three operations reject `x?.db`, contradicting the mitigation. It now
      states which rule applies to which operation.
    - Per skeptic 2, `:` is **not** rejected in existing names on Unix, to avoid stranding `before 10:30.db`.
    - The `windows_paths` flag makes the Windows rules testable on Linux.
    - Folded in the bytes-vs-characters length bug.
    - Corrected the current limit: it is 103 bytes, not 104.
  - The realistic benefit is the rename UX; the escape needs a compromised webview or a user typing a drive prefix.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="data-21"></a>

### DATA-21: Re-sync live configs after restoring a database backup and report partial failures
- **Origin**: new
- **Type**: fix
- **Priority**: P1
- **Effort**: S
- **Files**: src-tauri/src/commands/import_export.rs, src-tauri/src/commands/sync_support.rs, src-tauri/src/database/backup.rs (tests only), src/lib/api/settings.ts, src/hooks/useBackupManager.ts, src/components/settings/BackupListSection.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/BackupListSection.test.tsx (new)
- **Problem**:
  - Every other path that replaces the database projects the new state to the live CLI configs:
    - SQL import runs `run_post_import_sync` (import_export.rs:51);
    - so do WebDAV (webdav_sync.rs:138) and S3 (s3_sync.rs:130);
    - the frontend SQL import additionally calls `syncCurrentProvidersLiveSafe()` and refreshes the tray via
      `App.handleImportSuccess` (useImportExport.ts:102-104, App.tsx:876-880).
  - `run_post_import_sync` (sync_support.rs:10-18) calls `ProviderService::sync_current_to_live` (providers, MCP and
    skills) and `settings::reload_settings()`.
  - Restore skips all of this:
    - `restore_db_backup` (import_export.rs:151-161) only calls `db.restore_from_backup(&filename)` and returns the
      safety backup id;
    - `Database::restore_from_backup` (backup.rs:785-831) does no live sync either;
    - the frontend restore mutation only invalidates queries (useBackupManager.ts:21-28), and
      `BackupListSection.handleRestore` (:87-110) shows "Restore successful".
  - After a restore, the DB holds the restored providers, MCP servers and skills, but `~/.claude/settings.json`, Codex
    `config.toml`, the MCP files and the skill folders still hold the pre-restore state.
  - The effective current provider prefers the device-local `settings.json` id when that id exists in the restored DB
    (`get_effective_current_provider`, settings.rs:1263-1300). So the usual divergence is that the restored
    *content* of the current provider, MCP and skills is not live, or else a different current provider. The tray
    menu is not refreshed either.
- **Proposed solution**:
  - Backend:
    - Add `pub(crate) fn restore_and_sync(db: Arc<Database>, filename: &str, sync: impl FnOnce(Arc<Database>) -> Result<(), AppError>) -> Result<Value, AppError>`
      in commands/import_export.rs. It does three things:
      - runs `db.restore_from_backup(filename)?`; on error it returns without syncing;
      - then runs `let warning = post_sync_warning_from_result(Ok(sync(db.clone())))` and logs any warning;
      - returns `restore_payload_with_warning(safety_id, warning)` = `{ "success": true, "backupId": .., "warning"?: .. }`.
        Add that function next to `success_payload_with_warning` in sync_support.rs and reuse `attach_warning`.
    - `restore_db_backup` runs `restore_and_sync(db, &filename, run_post_import_sync)` inside its existing
      `spawn_blocking` and returns `Result<Value, String>`. The command name and parameters are unchanged.
  - Frontend:
    - `backupsApi.restoreDbBackup(filename): Promise<{ backupId: string; warning?: string }>`;
    - `useBackupManager.restoreMutation.onSuccess` keeps the invalidation and refetch, and additionally calls
      `providersApi.updateTrayMenu()` best-effort (try/catch + console.error);
    - `handleRestore` shows the existing success toast with `result.backupId`. When `result.warning` is set, it also
      shows `toast.warning(t("settings.backupManager.restorePartialSuccess"), { description: result.warning })`.
  - i18n, in all four locales:
    - add `settings.backupManager.restorePartialSuccess` ("Backup restored, but syncing the live configuration
      failed. Switch providers once to retry.");
    - append one sentence to `settings.backupManager.confirmMessage` saying that the current providers' live
      configuration, MCP and skills will be rewritten from the restored data.
- **Acceptance criteria**:
  - After `restore_db_backup`, `sync_current_to_live` has run.
  - A post-restore sync failure still returns success with a `warning` field; the restore itself is not rolled back.
  - A failed restore (invalid name, too-new backup) returns `Err` and never calls the sync.
  - Its only caller (`backupsApi.restoreDbBackup`) is updated. The frontend does **not** additionally call
    `syncCurrentProvidersLiveSafe`.
  - The new and changed keys exist in en, zh, zh-TW and ja (`pnpm test:unit` locale parity passes).
- **Test plan**:
  - Rust:
    - `restore_payload_with_warning_includes_warning_only_when_present` (sync_support.rs tests).
    - In **backup.rs tests**, where the private `BackupTestHome` lives, call
      `crate::commands::import_export::restore_and_sync` with a stub sync:
      - `restore_and_sync_runs_sync_after_restore` (the stub records the call);
      - `restore_and_sync_reports_sync_failure_as_warning`;
      - `restore_and_sync_skips_sync_when_restore_fails` (invalid filename).
  - Vitest `tests/components/BackupListSection.test.tsx`: mock `backupsApi` and `sonner`;
    - the success toast for `{ backupId }`;
    - the warning toast for `{ backupId, warning }`;
    - the error toast on reject.
  - Run `cargo test --lib commands::sync_support database::backup -- --test-threads=1`, then
    `pnpm vitest run tests/components/BackupListSection.test.tsx && pnpm typecheck`.
- **Risks / compat**:
  - The command's return type changes from a string to an object; its only caller is updated in the same ticket.
  - Live files are overwritten from the restored data without a backfill of the pre-restore live state. This is the
    same semantics as SQL import, and the confirm text now says so.
  - `sync_current_to_live` already respects proxy takeover (services/provider/live.rs:1465).
- **Depends on**: DATA-23 (same file; ordering only).
- **Review notes**:
  - Both skeptics confirmed the bug and corrected the wording about "the current provider"; the Problem now
    describes the content drift.
  - Changes:
    - the test location: `BackupTestHome` is private to backup.rs tests, so the restore tests live there;
    - backend approach only; no second frontend sync;
    - added the tray refresh, the confirm-text sentence, and the "no sync on failed restore" criterion.
  - `settings::reload_settings()` inside `run_post_import_sync` is a harmless no-op here.
  - P1 is kept: it is a clear user-visible inconsistency with an S fix. Restore is rare, which is why the value is 4
    and not 5.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="data-06"></a>

### DATA-06: Write each file's session-usage rows in chunked transactions and keep the sync state on transient DB errors
- **Origin**: backlog DATA-06
- **Type**: perf
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/services/session_usage_store.rs, src-tauri/src/services/session_usage.rs, src-tauri/src/services/session_usage_codex.rs, src-tauri/src/services/session_usage_gemini.rs, src-tauri/src/services/session_usage_opencode.rs
- **Problem**:
  - DATA-18 unified the row writer (`write_session_row`, session_usage_store.rs:271-307). Every parser still calls it
    once per row, through a helper that takes the global DB mutex for that single row:
    - Claude `insert_session_log_entry` (session_usage.rs:502-520, lock at :507);
    - Codex `insert_codex_session_entry` (session_usage_codex.rs:591-611, lock at :599);
    - Gemini `insert_gemini_session_entry` (session_usage_gemini.rs:240-261, lock at :248);
    - OpenCode `insert_opencode_message` (session_usage_opencode.rs:371-396, lock at :377).
  - No transaction wraps these loops. The main DB sets only `foreign_keys`/`auto_vacuum` pragmas (database/mod.rs), so
    each row is an autocommit with a rollback-journal fsync (`synchronous=FULL`). A first import of 10^4 to 10^5
    messages costs that many fsyncs, and the dashboard queries wait on the same mutex in between.
  - `write_session_row` calls `notify_log_recorded()` for every imported row (session_usage_store.rs:304-306).
  - Insert errors are swallowed while the offset still advances, so rows lost to a transient error (`SQLITE_FULL`, IO)
    are never retried:
    - Claude: `Err(e) => { log::warn!(..); skipped += 1; }` (session_usage.rs:417-424), then `update_sync_state(..)`
      (:428);
    - Codex: :566-573, then :583;
    - Gemini: :211-216, then :221.
    - OpenCode already keeps its state on *any* row error (session_usage_opencode.rs:144-150). Its rows therefore
      retry every 60 s forever when one row fails deterministically.
- **Proposed solution**:
  1. Parsers collect rows per file first. Claude and Gemini already build them before writing. Codex pushes rows in
     its parse loop instead of inserting inline. OpenCode collects them per session.
     - `SessionUsageRow<'a>` borrows `&str` fields, so collecting across loop iterations needs owned storage, for
       example a small owned row struct that is borrowed at write time.
  2. Add `write_session_rows_batched(db, source: &SessionSource, rows: &[SessionUsageRow], state: Option<SyncStateUpdate>) -> Result<WriteStats, AppError>`
     to session_usage_store.rs. For each chunk of **200** rows:
     - lock the DB, open `unchecked_transaction()`, and use `prepare_cached` statements;
     - run the existing `decide_session_write` / `should_skip_session_insert` + insert/update for each row;
     - on a **non-transient** row error, log it, count the row as skipped and continue (today's semantics);
     - on a **transient** error, drop the transaction (rollback) and return `Err`. Transient means
       `is_transient_db_error` is true: `DatabaseBusy`, `DatabaseLocked`, `DiskFull`, `SystemIoFailure` or
       `OutOfMemory`; a failing `commit()` also counts as transient;
     - commit, then release the lock between chunks.

     The sync-state upsert runs inside the last chunk's transaction. When the file is retried, rows from earlier
     committed chunks are deduped by `request_id`.
  3. Callers: on `Err`, push to `errors` and do **not** advance that file's state. For OpenCode this covers both that
     session's state and the DB-level state, as today.
  4. Call `notify_log_recorded()` once per file when `WriteStats` reports an inserted or updated row. Remove the
     per-row notify from `write_session_row`; any remaining single-row caller notifies itself.
- **Acceptance criteria**:
  - A file with n rows commits in at most ceil(n/200)+1 transactions. Count them with `commit_hook`; the rusqlite
    `hooks` feature is enabled.
  - A transient failure leaves that file's sync state untouched, and the next pass imports every row exactly once.
  - A deterministic single-row failure skips only that row and advances the state. This includes OpenCode, which
    changes behaviour: today it never advances on a row error.
  - Imported counts and costs for all existing session_usage* fixtures are unchanged.
  - Importing one file with 100 rows records exactly one `notify_log_recorded` call, counted with the
    `usage_events::test_support` thread-local counter.
- **Test plan**: in `services/session_usage.rs` / `session_usage_store.rs` / `session_usage_opencode.rs` tests:
  - `test_transient_db_error_does_not_advance_offset`:
    - 2,000-line Claude fixture on `Database::memory()`;
    - set `PRAGMA max_page_count` to the current `page_count` so growth fails with `SQLITE_FULL`;
    - sync → one error entry and state `(0,0)`;
    - raise the limit and re-sync → 2,000 rows, each exactly once.
  - `test_deterministic_row_error_is_skipped_and_offset_advances`:
    - add `CREATE TRIGGER … BEFORE INSERT ON proxy_request_logs WHEN NEW.request_id='session:msg_bad' BEGIN SELECT RAISE(ABORT,'boom'); END`;
    - all other rows are imported and the state advances.
  - `test_opencode_deterministic_row_error_advances_state`, with the same trigger technique.
  - `test_bulk_import_commits_in_chunks` (1,200 rows → ≤ 7 commits).
  - `test_codex_transient_failure_is_retried`.
  - `test_file_import_notifies_once`.
  - `is_transient_db_error_classifies_codes`, built from constructed `rusqlite::Error::SqliteFailure` values.
  - Run `cargo test --lib services::session_usage`.
- **Risks / compat**:
  - The lock is held for one chunk instead of one row. Each row also runs an uncached pricing lookup and the proxy
    dedup EXISTS, which is why the chunk is 200 rows: roughly 10-40 ms of lock hold.
  - Ordering against proxy rows is unchanged. No schema change.
- **Depends on**: none. Lands first in the `sync_single_file` group (DATA-06 → DATA-12 → FU-15).
- **Prior review notes**:
  - Per-row autocommit and swallowed errors were confirmed by review and are still true at 8e8ebd9.
  - Caching `get_sync_state` per file was dropped. A PK lookup is cheap, and caching would have to replicate the Codex
    archived-session inheritance (session_usage_codex.rs:~188-204).
  - Fail only on transient errors. Failing the whole file on a deterministic error would re-read it every 60 s
    forever.
  - The trigger test is the deterministic case: `RAISE(ABORT)` is a constraint error, not a transient one.
- **Review notes**:
  - Both skeptics confirmed every claim. Codex retry is safe because the parser re-reads from line 0 to rebuild
    `prev_total`.
  - Changes from the proposal:
    - Chunk size is 200, not 500, to bound lock hold.
    - The OpenCode behaviour change is now explicit and has its own test.
    - The commit count was adjusted to match the chunk size.
  - **Implementer pitfall:** every DB error in this path is turned into `AppError::Database(String)` (`impl
    From&lt;rusqlite::Error>`, error.rs:102-105, and the `map_err(|e| AppError::Database(format!(..)))` calls in
    session_usage_store.rs). That loses the SQLite error code. Classify the error at the `rusqlite::Error` level
    (`e.sqlite_error_code()`) **before** stringifying, for example with an internal
    `enum RowWriteError { Transient(AppError), Row(AppError) }`. Do not try to parse error strings.
  - Keep `decide_session_write` semantics byte-for-byte (Upgradable vs Immutable policies).
  - PROXYCORE's per-row proxy logger autocommit is out of scope.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="data-17"></a>

### DATA-17: Add schema parity and idempotency tests for the migration chain
- **Origin**: backlog DATA-17
- **Type**: test
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/database/tests.rs
- **Problem**:
  - Nothing compares the schema of a fresh install with that of an upgraded install.
    - `Database::init` (database/mod.rs:108-182) runs `create_tables()` then `apply_schema_migrations()`.
    - `create_tables_on_conn` (schema.rs:29-410) never sets `user_version`, so a fresh install runs the whole v0→v15
      chain (`apply_schema_migrations_on_conn`, schema.rs:420) on top of freshly created tables.
    - Upgraded installs run `create_tables` over old tables plus migrations from their stored version.
  - Existing tests only spot-check a few columns (`get_column_info`, database/tests.rs:130 and its users).
  - `Database::memory()` (mod.rs:201-217) runs `create_tables` and seeding **without migrations**. Every unit test
    built on it uses a schema that no production user has: for example, it lacks
    `providers.cost_multiplier`/`limit_daily_usd`/`limit_monthly_usd`/`provider_type`, which `migrate_v1_to_v2` adds
    (schema.rs:600-610).
  - Nothing runs `create_tables` + migrations twice, which every launch does.
- **Proposed solution**: in database/tests.rs:
  - Add a helper `schema_snapshot(conn) -> BTreeMap<String, TableShape>`:
    - columns from `PRAGMA table_info`, sorted by name (**ignore column order**): name, uppercased type, notnull,
      normalized default (strip one level of `'…'`/`"…"` quoting), pk;
    - indexes from `PRAGMA index_list`/`index_info`, ignoring `origin` `pk`/`u` autoindexes, `sqlite_autoindex_*`
      and `sqlite_sequence`;
    - if any partial index exists, compare its `sqlite_master.sql` WHERE clause.
  - Baseline = production fresh install: empty DB + `create_tables_on_conn` + `apply_schema_migrations_on_conn`.
  - Tests:
    - `fresh_and_migrated_v0_schemas_match` (`LEGACY_SCHEMA_SQL`, tests.rs:14);
    - `fresh_and_migrated_v1_schemas_match` (`V3_8_SCHEMA_V1_SQL`, tests.rs:57);
    - `migrations_are_idempotent`: run the chain twice; snapshots, `user_version`, and the seeded
      `model_pricing`/`proxy_config` counts are equal;
    - `memory_schema_matches_production_except_allowlist`:
      - every table and column of `memory()` exists in the baseline;
      - the columns missing from `memory()` must equal an **exact** `MEMORY_MISSING_COLUMNS` list, with one comment
        per entry. The test fails on a new missing column *and* on a stale allowlist entry.
  - Any other drift goes into a commented `KNOWN_DRIFT` allowlist plus a follow-up note. Do not add migrations or
    bump `SCHEMA_VERSION`.
- **Acceptance criteria**:
  - The tests pass on the current schema with only documented allowlist entries.
  - Adding a column or index to only `create_tables_on_conn`, or only to a migration, makes at least one test fail.
    Verify this once locally; do not commit it.
- **Test plan**: `cargo test --lib database::tests::fresh_and_migrated database::tests::migrations_are_idempotent database::tests::memory_schema`.
- **Risks / compat**: test-only. If the allowlists grow beyond about 5 entries, stop and report instead of
  normalizing the differences away.
- **Depends on**: none.
- **Prior review notes**:
  - Fresh installs do get the v1→v2 columns, because init always runs the full chain. The real divergence is
    `Database::memory()`.
  - Making `memory()` run migrations is the long-term fix but may change seeded data in many tests; deferred.
- **Review notes**:
  - Skeptic 2 confirmed the claims; there is no existing parity test (grep for `schema_snapshot`/`index_list` is
    empty).
  - Changes:
    - `MEMORY_MISSING_COLUMNS` is an exact list (fail on stale entries too);
    - default-value quote normalization;
    - column order ignored, because add-column migrations append at the end;
    - origin-based autoindex filtering;
    - corrected `memory()` line numbers.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="data-16"></a>

### DATA-16: Add unit tests for subscription credential parsing and expiry logic
- **Origin**: backlog DATA-16
- **Type**: test
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/services/subscription.rs
- **Problem**:
  - `services/subscription.rs` (1372 lines) has a single test (`window_seconds_map_to_expected_tier_names`,
    :1356-1372).
  - The pure functions that decide every tray and quota credential state are untested:
    - `parse_claude_credentials_json` (:179) and `is_token_expired` (:246, which reads `SystemTime::now()`);
    - `parse_codex_credentials_json` (:540) and `is_codex_token_stale` (:608, which reads `SystemTime::now()`);
    - `parse_gemini_keychain_json` (:834, gated `#[cfg(target_os = "macos")]` at :833) and
      `parse_gemini_file_json` (:917);
    - `extract_project_id` (:1024) and `classify_gemini_model` (:1037).
- **Proposed solution**:
  - Split `is_token_expired(v)` into `is_token_expired_at(v, now_secs)`, and `is_codex_token_stale(s)` into
    `is_codex_token_stale_at(s, now_secs)`. The old names become thin wrappers.
  - Widen the gate on `parse_gemini_keychain_json` to `#[cfg(any(target_os = "macos", test))]` so Linux CI runs its
    tests.
  - The Gemini parsers have no `_at` variant. Use a far-past expiry (`1`) and a far-future one (`i64::MAX / 2`).
  - Add table-driven tests for every early return:
    - valid, expired, and unparsable expiry (an unparsable expiry counts as valid);
    - a missing or empty token → `ParseError`;
    - API-key mode → `NotFound`;
    - stale after 8 days → `Expired`;
    - the Gemini keychain and file variants;
    - project-id extraction and model classification.
  - Pin the current quirks with comments, without fixing them:
    - a float `expiresAt` is treated as not expired (`as_u64()` → None);
    - an ISO date before 1970 wraps (`as u64`) and is treated as not expired.
- **Acceptance criteria**:
  - At least 20 assertions cover every early return of the listed functions.
  - The tests are deterministic (no wall clock in the `_at` tests) and use no network.
  - `cargo test` on Linux runs the Gemini keychain tests.
  - Production behaviour is unchanged (the wrappers keep their signatures).
- **Test plan**:
  - Add these groups to the `subscription.rs` `#[cfg(test)] mod tests`: `claude_credentials_*`, `token_expiry_*`,
    `codex_credentials_*`, `codex_stale_*`, `gemini_keychain_*`, `gemini_file_*`, `extract_project_id_*`,
    `classify_gemini_model_*`.
  - Run `cargo test --lib services::subscription` and `cargo clippy --all-targets -- -D warnings`.
- **Risks / compat**: the widened cfg compiles the keychain parser into Linux test builds only.
- **Depends on**: none.
- **Prior review notes**:
  - The cfg-gate change is required; otherwise the keychain tests never compile or run in CI.
  - Use the explicit determinism strategy for the Gemini parsers, and add the two quirk-pinning cases.
- **Review notes**:
  - Skeptic 1 confirmed every line reference and both quirks.
  - `now_millis()` (:1349) is not cfg-gated, so the widened gate compiles on Linux without dead-code warnings.
  - No changes.
- **Verdict**: ACCEPT

---

<a id="fu-02"></a>

### FU-02: Make the usage-script time limit cover regex backtracking by upgrading rquickjs to 0.11
- **Origin**: follow-up FU-02
- **Type**: security
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/Cargo.toml, src-tauri/Cargo.lock, src-tauri/src/usage_script.rs
- **Problem**:
  - DATA-09 bounds JS run time only through the QuickJS interrupt handler (`sandboxed_runtime`,
    usage_script.rs:90-100). `run_js_blocking` (:73-85) awaits `spawn_blocking` with no outer timeout.
  - Cargo.toml pins `rquickjs = "0.8"` (:70, features `array-buffer`, `classes`; :101 is the windows-aarch64 entry
    with `bindgen`), and Cargo.lock locks 0.8.1.
  - The bundled libregexp in 0.8.1 never polls the interrupt handler inside `lre_exec`. Catastrophic backtracking
    (`/(a+)+$/.test('a'.repeat(40)+'b')`) therefore runs for hours, holding a blocking thread and a CPU core, and the
    usage query never returns. Scripts can come from deep links.
  - The following was verified against the crates.io sources:
    - rquickjs-sys 0.11.0 has `lre_poll_timeout` (libregexp.c:2057, called at :2098, :2211, :2277 and :2453);
    - `lre_check_timeout` (quickjs.c:45851) calls the runtime interrupt handler;
    - rquickjs 0.11.0 declares `rust-version = 1.85`, which equals our MSRV (Cargo.toml:9). 0.12+ requires 1.87, and
      0.10 requires 1.82.
  - rquickjs-core 0.11.0 keeps the APIs used here:
    - `set_interrupt_handler` (base.rs:89) and `set_memory_limit` (:123);
    - `InterruptHandler` is still `Box<dyn FnMut() -> bool>`;
    - `CaughtError::from_error` (result.rs:547) and `CatchResultExt` (:605);
    - `json_parse` and `json_stringify`.
- **Proposed solution**:
  1. Bump both Cargo.toml entries to `rquickjs = "0.11"` (same features) and update Cargo.lock
     (`cargo update -p rquickjs`, so rquickjs-core, -macro and -sys move together).
  2. Fix any compile breaks in usage_script.rs. They are expected to be small: signature or path changes only.
  3. Keep `map_js_error`'s deadline-based mapping (:123), so that an interrupted regex reports
     `usage_script.js_timeout`.
  4. Hardening: wrap the `spawn_blocking` await in `run_js_blocking` with
     `tokio::time::timeout(JS_EXEC_TIMEOUT + 2s)` and return `js_timeout` when it fires. This makes the command always
     return even if some path is not interruptible. It does not free the thread, so step 1 is still required.
- **Acceptance criteria**:
  - New tests: `run_extractor` with an extractor evaluating `/(a+)+$/.test("a".repeat(40)+"b")` and a 300 ms deadline
    returns `Err` with key `usage_script.js_timeout` within 2 s. The same holds for `eval_request_config`.
  - Existing usage_script tests pass: `eval_config_infinite_loop_times_out` (:838),
    `extractor_infinite_loop_times_out` (:849), `memory_bomb_is_rejected` (:862),
    `js_error_before_deadline_keeps_its_own_key` (:879), `eval_request_config_and_run_extractor_keep_working` (:819),
    and the BOM/charset and body-limit tests.
  - Cargo.lock contains a single rquickjs version, and `cargo tree -d` shows no duplicate rquickjs-sys.
- **Test plan**: add `regex_backtracking_in_extractor_times_out` and `regex_backtracking_in_config_times_out` to the
  usage_script.rs tests. Run `cargo test --lib usage_script && cargo clippy --all-targets -- -D warnings`.
- **Risks / compat**:
  - rquickjs-sys 0.11 bundles a newer QuickJS, which may differ in edge JS semantics. The existing script tests cover
    this.
  - The windows-aarch64 build runs **only in `.github/workflows/release.yml`**, not in PR CI, and cannot be checked in
    the Linux container. A break would only show up at release; say so in the commit body.
  - `"0.11"` allows later 0.11.x releases. CI uses stable Rust and has no MSRV job, so a future `cargo update` could
    pull in a 0.11.x that needs a newer rust-version. Cargo.lock pins the version for now.
- **Depends on**: none. FU-17 edits the same error mapping and lands after it.
- **Prior review notes**:
  - The 0.8.1 probe ran 13.9 s past a 500 ms deadline, and the time doubles per character. 0.9.0 has no regex
    polling.
  - Keep the deadline mapping. The outer timeout is optional hardening only.
  - Pin 0.11, not 0.12+, because of MSRV 1.85.
- **Review notes**:
  - Skeptic 2 re-verified the 0.11 claims against the downloaded sources.
  - Changes: the risk text states that windows-arm64 is release-only, and notes the 0.11.x MSRV drift.
  - Keep the `[target.'cfg(all(windows, aarch64))'] rquickjs = { features = ["bindgen"] }` entry. rquickjs-sys 0.11
    ships prebuilt aarch64-pc-windows-msvc bindings, so the entry may become unnecessary, but dropping it can only be
    validated by a release build; leave that to a follow-up.
  - The end-to-end template check suggested by a skeptic is already covered by
    `eval_request_config_and_run_extractor_keep_working` (:819).
  - Do not run `cargo update` without `-p`: only the rquickjs family may move.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="data-27"></a>

### DATA-27: Cache pricing misses and reuse prepared statements in the usage-cost backfill
- **Origin**: new
- **Type**: perf
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/services/usage_stats.rs
- **Problem**:
  - `backfill_missing_usage_costs_on_conn` (usage_stats.rs:1725-1781) runs:
    - at startup (lib.rs:1116);
    - before `rollup_and_prune` when rows older than the cutoff exist, about daily (dao/usage_rollup.rs:~101);
    - after each pricing upsert (commands/usage.rs:280).

    It loads every zero-cost row with tokens and calls `maybe_backfill_log_costs` per row.
  - The per-run pricing cache stores only **hits**. `get_model_pricing_cached` (:1874-1900) returns `Ok(None)`
    without caching a miss, so every row of a real but unpriced model (local or relay models such as
    `my-local-llm`) repeats `find_model_pricing_row` (:1954-1978): one exact `query_row` per candidate, then one
    `LIKE '{candidate}-%'` query per candidate.
  - `query_model_pricing_exact`/`_prefix` (:2009-2056) use `conn.query_row(sql, ..)`, which re-prepares the
    statement on every call. Rows of unpriced models never get a cost, so they are re-checked on every run.
    20,000 such rows × ~3 candidates ≈ 100k statement preparations and executions under the DB mutex at startup.
  - The maintainers already work around this cost: ModelsDevPickerDialog.tsx:212 restricts the picker to single
    select "to avoid a full zero-cost backfill scan per imported model".
  - The same cache is used per page by `get_request_logs` (:1549-1553) and by request detail (:1589-1590).
  - Separately, `query_model_pricing_prefix` builds `LIKE '{model_id}-%'` without escaping `%`/`_`, so a model id
    containing `_` can prefix-match an unrelated price. `log_pricing_scope_matches` (Rust `strip_prefix`) already
    treats the prefix literally, so SQL and Rust disagree.
- **Proposed solution**:
  1. Change the cache type to `HashMap<String, Option<PricingInfo>>` in `get_model_pricing_cached`,
     `get_log_model_pricing_cached` and `maybe_backfill_log_costs`, and insert `None` on a miss. All three
     `HashMap::new()` call sites infer the new type.
  2. Use `conn.prepare_cached(..)?.query_row(..)` in `query_model_pricing_exact` and `query_model_pricing_prefix`.
  3. Escape `\`, `%` and `_` in the prefix pattern and add `ESCAPE '\'`, so the SQL prefix match is literal like
     `log_pricing_scope_matches`.
  4. Add a `#[cfg(test)]` thread-local counter of `find_model_pricing_row` calls, in the style of
     `usage_events::test_support`.
- **Acceptance criteria**:
  - A backfill over 5,000 zero-cost rows of the unpriced model `my-local-llm` calls `find_model_pricing_row` exactly
    once and updates 0 rows. Do not use `unknown`, which runs no SQL at all because its candidates are empty.
  - The prefix lookup for candidate `gpt_4` does not match a price row `gptX4-foo`, and does match `gpt_4-foo`.
  - All existing backfill tests pass unchanged and computed costs are identical: startup, scoped after
    `update_model_pricing`, the aliased `openrouter/anthropic/claude-sonnet-4.5:free`, and historic
    `input_token_semantics`.
- **Test plan**: in the usage_stats.rs tests, add `backfill_caches_pricing_misses`,
  `prefix_pricing_match_is_literal` and `request_logs_page_caches_misses` (a page of 20 rows of one unpriced model →
  1 lookup). Run `cargo test --lib services::usage_stats`.
- **Risks / compat**: none for persisted data. Each cache lives for one call only, so a price added mid-run is seen
  by the next run (same as today for hits). The LIKE escaping only removes accidental wildcard matches.
- **Depends on**: none. Rebase with FEAT-03/FEAT-04 if they edit `get_request_logs` first.
- **Review notes**:
  - Both skeptics confirmed the cost and recommended narrowing.
  - Narrowed from M to S:
    - The two-phase DISTINCT-key load was dropped. Materializing the rows costs tens of ms; the repeated SQL is the
      real cost, and caching misses plus `prepare_cached` removes nearly all of it.
    - If the two-phase load is ever revived, its key is only `(pricing_model, model, request_model)`, the fields
      `get_log_model_pricing_cached` reads (:1903-1945). It must reproduce `log_pricing_scope_matches` exactly.
      That revival is also when the picker could allow multi-select.
  - Folded in the unescaped-LIKE note from the original out-of-lane list (same function, one line).
  - The acceptance test now uses a real unpriced model name.
  - Do not change `log_pricing_scope_matches` or the placeholder rules.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="data-30"></a>

### DATA-30: Export the filtered request log to CSV (paged backend export plus an "Export CSV" button)
- **Origin**: new (merged DATA-30 + FEAT-03)
- **Type**: feature
- **Priority**: P2
- **Effort**: M
- **Files**:
  - backend: src-tauri/src/services/usage_stats.rs, src-tauri/src/services/request_log_csv.rs (new),
    src-tauri/src/services/mod.rs, src-tauri/src/commands/usage.rs, src-tauri/src/lib.rs (invoke list)
  - frontend: src/types/usage.ts, src/lib/api/usage.ts, src/components/usage/requestLogExport.ts (new),
    src/components/usage/RequestLogTable.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json
  - tests: tests/components/RequestLogTable.test.tsx, tests/components/requestLogExport.test.ts (new)
  - Not changed: src-tauri/src/commands/import_export.rs (`save_file_dialog`), src-tauri/capabilities/default.json,
    Cargo.toml and package.json (no new dependency).
- **Problem**:
  - The request log can only be read 20 rows at a time. `RequestLogTable.tsx:76` has `const pageSize = 20`, and there
    is no export of any kind for it. The only data export in the app is the full SQL dump
    (`commands/import_export.rs:19-38`, `export_config_to_file`). Users who reconcile spend against a relay or provider
    invoice, or who report costs to a team, must copy the table page by page.
  - `commands/usage.rs` has no export command. Its read commands run on the blocking pool via `run_db`
    (`commands/usage.rs:18-26`).
  - The log query cannot be reused. `get_request_logs` (`services/usage_stats.rs:1466-1563`) builds its WHERE clause
    inline (`:1474-1510`): the dedup filter `effective_usage_log_filter("l")`, the folded app type
    (`folded_app_type_sql`, so `claude` also matches `claude-desktop`), `push_provider_model_filters` (which needs the
    `providers p` join), the status code and the date range. The 26-column projection (`:1528-1535`) is also inline.
    A second query would have to copy both.
  - The table does not show stored costs as they are. It shows them after a per-row cost backfill:
    `maybe_backfill_log_costs(&conn, &mut log, &mut pricing_cache)` (`:1549-1555`, body `:1783-1870`) recomputes a
    zero-cost row that has tokens and a known price, then writes the result back with `UPDATE`. A raw SQL export would
    show `$0` for such rows where the table shows a price. This is rare, because a backfill also runs at startup
    (`lib.rs:1116`) and after each pricing update (`commands/usage.rs:280`), but it is possible.
  - Two more table semantics a raw dump would lose:
    - Input tokens. For `codex`, `gemini` and `grokbuild` the stored `input_tokens` includes cache reads
      (`services/sql_helpers.rs:19`, `CACHE_INCLUSIVE_APP_TYPES`). The table cell shows the fresh value
      (`RequestLogTable.tsx:270-282`, `getFreshInputTokens`, raw only in a tooltip), and every dashboard total uses
      `fresh_input_sql` (`sql_helpers.rs:34`). A CSV with only the raw column double-counts cache reads when a user adds
      `input_tokens + cache_read_tokens`.
    - Unpriced rows. The table shows "Unpriced" instead of `$0` for a 2xx row with tokens, zero cost and a non-zero
      multiplier (`isUnpricedUsage`, `src/types/usage.ts:255-268`; `RequestLogTable.tsx:228`, `:310`). A CSV with only
      `total_cost_usd = 0` makes unknown cost look like free usage.
  - Two facts the export must respect:
    - Every log write needs the same lock. `Database` is one `Mutex<Connection>` (`database/mod.rs:80-82`), and each
      proxied request's log INSERT takes it (`proxy/usage/logger.rs:52`, INSERT at `:81`). An export that keeps the
      lock for 100k rows stalls live traffic logging.
    - Timestamps are not unique. `created_at` is in whole seconds (`logger.rs:73`,
      `chrono::Utc::now().timestamp()`), and the table orders by `l.created_at DESC` alone (`:1540`). Many rows can
      share a second, so neither the order of tied rows nor `OFFSET` paging is stable.
  - The range is not part of `effectiveFilters` (`RequestLogTable.tsx:78-86`: appType, providerName, model,
    statusCode). `useRequestLogs` adds it at fetch time: `{ ...filters, ...resolveUsageRange(range) }`
    (`src/lib/query/usage.ts:326`).
  - `session_id` exists on `proxy_request_logs` (`database/schema.rs:212`) and the logger fills it (`logger.rs:111`).
    The 26-column projection read by `row_to_request_log_detail` (`usage_stats.rs:162-204`) does not include it.
  - Detail rows are kept for 30 days (`USAGE_DETAIL_RETAIN_DAYS`, `database/dao/usage_rollup.rs:13`). Older days exist
    only as daily rollups, so they cannot be exported. Users need to be told.
- **Proposed solution**:
  1. **Shared filter, projection and order (usage_stats.rs).**
     - Move the condition and parameter building of `get_request_logs` (`:1474-1510`) into
       `fn request_log_where(filters: &LogFilters) -> Result<(Vec<String>, Vec<Box<dyn rusqlite::ToSql>>), AppError>`.
       It returns the conditions (not yet joined) and their params, so the export can push its keyset conditions
       before joining with `" AND "`. Behaviour must not change.
     - The function returns `Result` so that FEUX-28's `InvalidInput` for an unknown status class fits later
       without changing the callers.
     - The conditions reference `p.` when a provider filter is set, so every caller must keep the
       `LEFT JOIN providers p ON l.provider_id = p.id AND l.app_type = p.app_type` join.
     - Move the 26-column SELECT list of `get_request_logs` (`:1528-1535`, with `provider_name_coalesce("l", "p")`)
       into `fn request_log_select_columns() -> String`, and use it in both queries. Its order is the one the doc
       comment of `row_to_request_log_detail` requires. Leave `get_request_detail` and the backfill query as they are.
     - Add `const REQUEST_LOG_ORDER: &str = "ORDER BY l.created_at DESC, l.request_id DESC"`. Use it in
       `get_request_logs`, which today orders by `l.created_at DESC` alone, and in the export. `request_id` is the
       primary key (`schema.rs:203`), so the order is total and tied rows come out in the same order in the table and
       in the CSV.
  2. **Page fetch with keyset and cost parity (usage_stats.rs).** Add crate-visible
     `struct RequestLogExportRow { detail: RequestLogDetail, session_id: Option<String>, input_tokens_fresh: i64 }` and
     `struct RequestLogCursor { created_at: i64, request_id: String }`. Then add
     `pub(crate) fn fetch_request_log_page(&self, filters: &LogFilters, after: Option<&RequestLogCursor>, limit: u32)
     -> Result&lt;Vec&lt;RequestLogExportRow>, AppError>`:
     - It takes `lock_conn!` itself and returns owned rows with the lock released, so each page is its own critical
       section.
     - SELECT `request_log_select_columns()`, then `l.session_id` as column 26 and `{fresh_input_sql("l")}` as
       column 27 (the helper is already imported, `usage_stats.rs:8`). Map each row with
       `row_to_request_log_detail(row)`, `row.get::<_, Option<String>>(26)` and `row.get::<_, i64>(27)`.
     - When `after` is set, push the keyset conditions `l.created_at <= ?` and
       `(l.created_at < ? OR l.request_id < ?)`, then `REQUEST_LOG_ORDER` and `LIMIT ?`. Never use `OFFSET`. The plain
       `<=` conjunct gives SQLite an index range on `idx_request_logs_created_at` (`schema.rs:220`); the `OR` alone
       does not.
     - Collect the page into a `Vec` first and drop the statement. Then open `conn.unchecked_transaction()`, call
       `Self::maybe_backfill_log_costs(&tx, &mut row.detail, &mut pricing_cache)` for each row (a fresh `HashMap` per
       page), and commit. This mirrors `backfill_missing_usage_costs_on_conn` (`:1760-1772`), so a page costs at most
       one commit rather than one autocommit (one journal fsync) per backfilled row.
  3. **CSV writer (new `services/request_log_csv.rs`, registered in `services/mod.rs`).**
     - Constants: `REQUEST_LOG_CSV_MAX_ROWS: u64 = 100_000` and `REQUEST_LOG_CSV_PAGE_ROWS: u32 = 1_000`. A
       1,000-row page keeps each lock hold short (one page of SELECT plus its dedup `EXISTS` lookups and backfill);
       100 lock acquisitions for a full export cost nothing measurable.
     - Result type: `#[derive(Serialize)] #[serde(rename_all = "camelCase")] pub struct RequestLogCsvExport { rows:
       u64, truncated: bool }`.
     - `pub(crate) fn csv_field(s: &str) -> Cow<'_, str>`:
       - if the text starts with `=`, `+`, `-`, `@`, TAB or CR, prefix it with `'`, which blocks spreadsheet formula
         injection (model, provider and error text come from upstreams and user config);
       - then quote per RFC 4180 when the text contains `,`, `"`, CR or LF, and double any inner quotes.
     - `fn is_unpriced(d: &RequestLogDetail) -> bool`, the Rust twin of `isUnpricedUsage`: status 200-299, at least one
       of the four token counts > 0, `total_cost_usd` parses as a `Decimal` equal to zero, and `cost_multiplier` does
       not parse as zero (an unparsable multiplier counts as non-zero). Evaluate it after the backfill.
     - `pub(crate) fn write_request_logs_csv&lt;W: Write>(db: &Database, filters: &LogFilters, out: &mut W, max_rows: u64,
       page_rows: u32) -> Result&lt;RequestLogCsvExport, AppError>`:
       - Fix a snapshot end before the first page: `let now = Utc::now().timestamp();` and set `end_date =
         min(filters.end_date.unwrap_or(now), now)` on a clone of the filters. The keyset already excludes rows
         newer than the cursor; the bound also fixes the first page.
       - Write a UTF-8 BOM (`\u{FEFF}`) so Excel opens CJK provider names correctly. Then write the header and use
         CRLF line ends. With no matching row the file is the BOM plus the header, and `rows` is 0.
       - Loop over pages with `limit = min(page_rows, remaining + 1)`, where `remaining = max_rows - written`. A row
         beyond `max_rows` is not written and sets `truncated = true`. Stop on a short page. The cursor is the last
         row of the previous page.
       - Format and write each page after `fetch_request_log_page` has returned, so file I/O never runs under the DB
         lock. Writing between fetches also gives waiting proxy INSERTs a window to take the (unfair) `std` mutex.
     - Columns, in this fixed order, with a stable English header that is not localized (24 columns):
       `request_id, created_at_unix, time_local, app_type, provider, model, request_model, pricing_model,
       status_code, is_streaming, input_tokens_fresh, input_tokens_raw, output_tokens, cache_read_tokens,
       cache_creation_tokens, cost_multiplier, total_cost_usd, unpriced, latency_ms, first_token_ms, duration_ms,
       data_source, session_id, error_message`.
       - `time_local` is RFC 3339 with the local offset, from `Local.timestamp_opt(ts, 0).single()` and
         `to_rfc3339()`. Write an empty cell when that returns `None`, instead of failing the export.
       - `app_type` is the raw stored value: `claude-desktop` stays itself, as in the table projection.
       - `provider` is the display name, the same `provider_name_coalesce` value the table shows. It falls back to
         `provider_id`, so it is never empty.
       - `input_tokens_fresh` is column 27 (`fresh_input_sql`, the dashboard semantics). `input_tokens_raw` is the
         stored `input_tokens`.
       - `is_streaming` and `unpriced` are `true` or `false`.
       - `data_source` is the raw value, with NULL written as `proxy` (`data_source_expr` semantics).
       - Missing optional values are empty cells.
       - Numbers come only from typed values. Costs and the multiplier are parsed with `Decimal::from_str` and written
         with `to_string()` (full stored precision, not the table's 4-digit display), and a parse failure gives an
         empty cell. Every text cell goes through `csv_field`.
       - `error_message` needs no length cap: failed-request messages are truncated to 4,096 characters at write time
         (`proxy/handlers.rs:2407`), below Excel's 32,767-character cell limit.
     - `pub(crate) fn resolve_csv_export_path(raw: &str) -> Result<PathBuf, AppError>`, returning `InvalidInput` unless:
       - the path is absolute (`Path::is_absolute`);
       - it has a file name and its extension is `csv` in any case (`Path::extension()` +
         `eq_ignore_ascii_case`). `/dir/report` (no extension), `/dir/report.txt` and `/dir/.csv` (Rust sees no
         extension) are all rejected. The path is never rewritten, so the file written is always the file the user
         confirmed in the dialog, including the dialog's overwrite prompt.
     - `pub(crate) fn export_request_logs_csv_to_path(db, filters, path) -> Result<RequestLogCsvExport, AppError>`:
       - Create `tempfile::Builder::new().prefix(".cc-switch-requests-").suffix(".tmp").tempfile_in(parent)`.
         `tempfile` is already a runtime dependency (`Cargo.toml:75`, used at `config.rs:620`). `config::atomic_write`
         is not usable here because it takes the whole content as `&[u8]`.
       - Wrap the file in a `BufWriter`, call `write_request_logs_csv`, then take the file back with
         `into_inner()` (map its error with `into_error()`), and `persist(path)`.
       - On any error the temp file is dropped and removed, and an existing target is left untouched.
  4. **Command.** In `commands/usage.rs`:
     `#[tauri::command] pub async fn export_request_logs_csv(state, filters: LogFilters, file_path: String) ->
     Result&lt;RequestLogCsvExport, AppError>`. It resolves the path, then calls `export_request_logs_csv_to_path` inside
     `run_db`. Register it in `lib.rs` after `commands::get_request_detail` (`:1470`). The CSV content never crosses
     IPC; only the path in and `{ rows, truncated }` out.
  5. **Frontend.**
     - `src/types/usage.ts`: `export interface RequestLogCsvExport { rows: number; truncated: boolean }`.
     - `src/lib/api/usage.ts`: `exportRequestLogsCsv(filters: LogFilters, filePath: string)` calls
       `invoke("export_request_logs_csv", { filters, filePath })`.
     - New `src/components/usage/requestLogExport.ts`:
       - `REQUEST_LOG_CSV_DIALOG_FILTERS = [{ name: "CSV", extensions: ["csv"] }]`;
       - `requestLogCsvFileName(now: Date)` returns `cc-switch-requests-YYYYMMDD.csv` (local date, the same padding as
         `useImportExport.ts:146`);
       - `isCsvPath(path: string)`, the twin of the backend rule: take the base name after the last `/` or `\`, and
         return true only if it ends in `.csv` (any case) and is longer than `.csv`.
     - `RequestLogTable.tsx`: add an "Export CSV" button (lucide `Download` icon, visible text) at the end of the
       toolbar row (`:134-166`), pushed right with `ml-auto`. Its `title` is `t("usage.export.hint")`, the retention
       and cap note. The click handler:
       1. Set `exporting = true` first, so the button is disabled while the dialog is open and while the command runs.
          Reset it in `finally`.
       2. Call `save({ defaultPath: requestLogCsvFileName(new Date()), filters: REQUEST_LOG_CSV_DIALOG_FILTERS })` from
          `@tauri-apps/plugin-dialog`. It is already a dependency (`package.json:76`, used in `src/main.tsx:15`), and
          `dialog:default` (`capabilities/default.json`) includes `allow-save`.
       3. If the dialog returns `null` (cancelled), return silently: no call and no toast.
       4. If `!isCsvPath(path)`, show `toast.error(t("usage.export.invalidExtension"))` and return. (Linux GTK dialogs
          do not add the extension themselves.)
       5. Otherwise call `usageApi.exportRequestLogsCsv({ ...effectiveFilters, ...resolveUsageRange(range) }, path)`.
          This is the same filter set and range resolution as `useRequestLogs`, resolved after the dialog closes.
       6. On success, show `usage.export.success`, or `usage.export.truncated` when `truncated`. Both take
          `{ rows: fmtInt(rows, locale) }`. On failure show `usage.export.failed` with
          `{ message: extractErrorMessage(e) }` (`src/utils/errorUtils.ts:6`).
     - i18n: add `usage.export.{button,hint,success,truncated,failed,invalidExtension}` to the top-level `usage` object
       in all four locale files (en.json `usage` starts at `:1453`; it has no `export` key yet). Suggested text:
       - en: "Export CSV"; "Export every request that matches the current filters and range as CSV (newest first, up
         to 100,000 rows). Request details are kept for 30 days; older days only exist as daily totals and are not
         exported."; "Exported {{rows}} requests"; "Exported the newest {{rows}} requests. More rows matched — narrow
         the range to export the rest."; "CSV export failed: {{message}}"; "Choose a file name that ends in .csv".
       - zh: "导出 CSV"; "将符合当前筛选条件和时间范围的请求导出为 CSV（按时间倒序，最多 100,000 行）。请求明细仅保留 30
         天，更早的日期只保留每日汇总，不会被导出。"; "已导出 {{rows}} 条请求记录"; "已导出最新的 {{rows}}
         条请求记录。匹配的记录更多，请缩小时间范围后导出其余部分。"; "CSV 导出失败：{{message}}"; "请选择以 .csv 结尾的文件名".
       - zh-TW: "匯出 CSV"; "將符合目前篩選條件與時間範圍的請求匯出為 CSV（依時間由新到舊，最多 100,000 列）。請求明細僅保留 30
         天，更早的日期只保留每日彙總，不會匯出。"; "已匯出 {{rows}} 筆請求記錄"; "已匯出最新的 {{rows}}
         筆請求記錄。符合的記錄更多，請縮小時間範圍後再匯出其餘部分。"; "CSV 匯出失敗：{{message}}"; "請選擇以 .csv 結尾的檔案名稱".
       - ja: "CSV をエクスポート"; "現在のフィルターと期間に一致するリクエストを CSV でエクスポートします（新しい順、最大 100,000
         行）。リクエストの詳細は 30 日間のみ保持され、それより古い日は日別の集計のみのためエクスポートされません。"; "{{rows}}
         件のリクエストをエクスポートしました"; "最新の {{rows}} 件をエクスポートしました。さらに一致する行があります。残りは期間を絞り込んでエクスポートしてください。";
         "CSV のエクスポートに失敗しました: {{message}}"; ".csv で終わるファイル名を指定してください".
- **Acceptance criteria**:
  - **Same rows as the table.** Use a fixture with proxy rows, a session row hidden by a matching proxy row, a
    `claude-desktop` row, mixed status codes, and at least three rows that share one `created_at`. With `page_rows = 2`:
    - the set of `request_id`s in the CSV equals the union of all `get_request_logs` pages for the same filters, and
      the data-row count equals `total`;
    - this holds for: no filter, `app_type = "claude"` (includes the desktop row), a provider name, a model,
      `status_code`, and a start/end range;
    - rows are ordered by `(created_at DESC, request_id DESC)`, and `get_request_logs` returns the same order.
  - **Same costs as the table.** On a fresh `Database::memory()`, a row with stored `total_cost_usd = "0"`, tokens, and
    a priced model (`gpt-5.5`, as in `test_backfill_missing_usage_costs_uses_new_gpt_5_5_pricing`, `:2471`) is
    exported with a non-zero `total_cost_usd` (`35.000000` for that fixture) and `unpriced = false`. The value equals,
    as a `Decimal`, the `total_cost_usd` that `get_request_logs` returns for that row, and the stored row has been
    backfilled.
  - **Unpriced flag.** A 2xx row with tokens, cost 0, multiplier `1` and a model with no price has `unpriced = true`.
    The same row with multiplier `0`, a 500 row, a row without tokens, and a priced row have `unpriced = false`.
  - **Input tokens.** A `codex` row stored with `input_tokens = 1000`, `cache_read_tokens = 300` and the default
    (legacy) semantics has `input_tokens_fresh = 700` and `input_tokens_raw = 1000`. A `claude` row has both equal.
  - **Keyset paging.** Between two `fetch_request_log_page` calls, insert (with deterministic ids) a row newer than the
    cursor, a row in the cursor's second with a higher `request_id`, and a row in the cursor's second with a lower
    `request_id`. The second call returns neither of the first two, returns the third exactly once, and no
    `request_id` appears twice across the pages.
  - **Lock discipline.**
    - Inserting a row with `lock_conn!(db.conn)` between two page fetches in the same test succeeds without a deadlock.
    - A probe `Write` implementation whose `write` asserts `db.conn.try_lock().is_ok()` receives the whole export, so
      the writer never holds the lock while it writes output.
  - **Row cap.** With `max_rows = 2`, 3 matching rows give 2 data rows and `truncated: true`, and exactly 2 matching
    rows give `truncated: false`. Both hold with `page_rows = 1` and `page_rows = 5`.
  - **File format.**
    - The output starts with the UTF-8 BOM, then the 24-column header above, and uses CRLF line ends.
    - With no matching row the output is the BOM, the header and nothing else, and `rows` is 0.
    - `time_local` parses as RFC 3339 and its timestamp equals `created_at_unix`. Do not assert a literal time
      string, because it depends on the TZ.
    - `csv_field` turns `a,b` into `"a,b"`, `say "hi"` into `"say ""hi"""`, and `l1\nl2` into `"l1\nl2"`.
      `=HYPERLINK("x")` becomes `"'=HYPERLINK(""x"")"`, and `+1`, `-1`, `@x` and `\tx` get a leading `'`. `a=b` is
      unchanged.
  - **Path rules** (build absolute paths from `tempfile::tempdir()`, never literal `/x/...`, because `cargo test` also
    runs on Windows in CI, `.github/workflows/ci.yml:65`).
    - `<dir>/a.csv` and `<dir>/a.CSV` are accepted and returned unchanged.
    - `<dir>/a`, `<dir>/a.txt`, `<dir>/.csv` and the relative `a.csv` are rejected with `InvalidInput`.
    - A successful export leaves only the target file in the directory, with no `.tmp` left over. Exporting over an
      existing file replaces its content.
    - An export whose writer fails (e.g. the parent directory does not exist) returns an error and leaves an existing
      target unchanged.
  - **Unchanged behaviour.** The existing `get_request_logs` / `get_request_detail` tests pass unchanged.
    `save_file_dialog` and its callers (`useImportExport.ts:148`, `src/lib/api/vscode.ts:85`) are not modified.
  - **UI.**
    - The button opens the save dialog with the default name `cc-switch-requests-YYYYMMDD.csv` and the CSV filter.
    - It then calls the command with `effectiveFilters` plus `resolveUsageRange(range)`. `appType: "all"` is sent as
      `undefined`.
    - Cancelling sends no command and shows no toast. A non-`.csv` path shows the invalid-extension toast and sends no
      command. A truncated result shows the truncation toast. A rejected command shows the failure toast.
    - The button is disabled from the click until the export settles, so a second click cannot open a second dialog.
    - `isCsvPath` accepts `/d/a.csv` and `C:\d\a.CSV`, and rejects `/d/a`, `/d/a.txt`, `/d/.csv` and `/d.csv/a`.
  - **i18n.** All `usage.export.*` keys exist in en, zh, zh-TW and ja, and `tests/i18n` passes.
- **Test plan**:
  - Rust, `services/request_log_csv.rs` `#[cfg(test)]` module (use `Database::memory()`, a local insert helper with
    `session_id` and `input_token_semantics` parameters, and `tempfile::tempdir()`):
    - `csv_field_quotes_commas_quotes_and_newlines`
    - `csv_field_neutralizes_formula_prefixes`
    - `export_writes_bom_header_and_crlf` (also the header-only case with no match)
    - `export_matches_paged_request_logs_for_each_filter` (`page_rows = 2`, includes tied timestamps)
    - `export_costs_match_table_after_backfill`
    - `export_marks_unpriced_rows_like_the_table`
    - `export_writes_fresh_and_raw_input_tokens`
    - `export_truncates_at_max_rows` (`page_rows` 1 and 5)
    - `export_never_writes_while_holding_db_lock` (probe writer)
    - `export_time_local_matches_unix_timestamp`
    - `resolve_csv_export_path_rules`
    - `export_to_path_writes_atomically_and_leaves_no_temp_file` (new target, existing target, failing writer)
  - Rust, `services/usage_stats.rs` tests:
    - `fetch_request_log_page_keyset_skips_rows_inserted_above_cursor` (fetch page 1, insert the three rows above under
      `lock_conn!`, fetch page 2)
    - `get_request_logs_orders_ties_by_request_id`
  - Vitest, `tests/components/RequestLogTable.test.tsx`: mock `@tauri-apps/plugin-dialog` (`save`), `@/lib/api/usage`
    (`usageApi.exportRequestLogsCsv`) and `sonner` (`toast`), as `tests/components/DailyMemoryPanel.test.tsx:20`
    does. Cases:
    - `"export saves the CSV with the current filters and range"` (custom range with fixed start/end and
      `liveEndTime` unset, so `resolveUsageRange` is deterministic)
    - `"cancelling the save dialog does not export"`
    - `"a non-csv file name is rejected without exporting"`
    - `"a truncated export shows the truncation toast"`
    - `"a failed export shows the error toast"`
    - `"the export button is disabled while the dialog is open"` (keep `save` pending, click twice, `save` called once)
  - Vitest, `tests/components/requestLogExport.test.ts` (new): `requestLogCsvFileName(new Date(2026, 11, 7))` →
    `cc-switch-requests-20261207.csv`, and the `isCsvPath` cases above.
  - Commands:
    - `cd src-tauri && cargo test --lib request_log_csv && cargo test --lib services::usage_stats && cargo clippy
      --all-targets -- -D warnings && cargo fmt --check`
    - `pnpm vitest run tests/components/RequestLogTable.test.tsx tests/components/requestLogExport.test.ts tests/i18n
      && pnpm typecheck && pnpm format:check`
- **Risks / compat**:
  - The change is additive: one new command, no schema change, no new dependency, and no change to
    `save_file_dialog`. Adding the `request_id DESC` tiebreaker to `get_request_logs` only fixes the order of rows that
    share a second.
  - Lock contention is bounded by one 1,000-row page plus its backfill. Proxy log INSERTs run between pages, while the
    previous page is formatted and written.
  - Memory is flat: one page of owned rows and an 8 KiB `BufWriter`, never a whole-file `String`, and nothing crosses
    IPC.
  - Snapshot semantics:
    - Proxy rows logged after the export starts are excluded by the end bound and the keyset.
    - Session-sync rows imported during the export with an older `created_at` may or may not appear, but never twice.
    - A `rollup_and_prune` that runs mid-export can remove the oldest rows before they are read.
  - Like the table, the export runs the cost backfill, so it can `UPDATE` stored zero-cost rows. That is the existing
    read-side behaviour of `get_request_logs`, not new.
  - The command writes to a path supplied by the webview, but only DB-derived content, only to an absolute path with
    a `.csv` extension, and only by renaming a temp file created next to it. The temp file has the `tempfile` default
    mode `0600` on Unix, so the CSV is owner-only, which suits usage data. Replacing an existing file therefore also
    resets its mode to `0600`, and a symlink at the target is replaced by a regular file.
  - On Windows the final rename fails while the target is open in Excel. The user gets the failure toast, the temp
    file is removed and the old file is kept.
  - Spreadsheets may still treat values such as `1e5` in a model name as numbers, and Excel in locales whose list
    separator is `;` opens a comma CSV as one column (import it via Data > From Text). The formula guard covers the
    dangerous prefixes only.
  - `100,000` appears in the Rust constant and in the four hint/truncation strings. Change them together.
- **Depends on**: none. Coordinate with:
  - **FEUX-28**, which adds `status_class` to `LogFilters`. Its predicate must go into `request_log_where`. Whichever
    ticket lands second rebases. Both edit the RequestLogTable toolbar and the `ui/select` mock in the same test file.
    The export spreads `effectiveFilters`, so it picks up `statusClass` without further UI work.
  - **DATA-27**, which changes the pricing-cache value type. The new per-page `HashMap::new()` infers it, so this is a
    rebase only.
  - **FEUX-16**, which moves `getLocaleFromLanguage` and edits other `RequestLogTable.tsx` lines. Rebase only.
- **Review notes**:
  - Merge history. The DATA editor rejected DATA-30 as a duplicate of FEAT-03, and the FEAT editor rejected FEAT-03 as
    a duplicate of DATA-30, so neither ticket survived. This is the one merged ticket. DATA owns it (backend), and it
    includes the frontend button.
  - Taken from DATA-30:
    - paged reads that release the DB mutex between pages (FEAT-03 built a ~30 MB `String` under `lock_conn!`, which
      both FEAT skeptics flagged);
    - the `.csv` check;
    - plugin-dialog `save()` in the frontend instead of new `save_file_dialog` parameters. Verified: `dialog:default`
      includes `allow-save` (tauri-plugin-dialog 2.6.0 `permissions/default.toml`);
    - the extracted WHERE builder;
    - the `session_id` column;
    - temp file plus rename.
  - Taken from FEAT-03:
    - the `truncated` flag, detected via `max_rows + 1`;
    - the fixed header with `created_at_unix` next to RFC 3339 `time_local`;
    - the default name `cc-switch-requests-YYYYMMDD.csv`;
    - cancel does nothing;
    - the 30-day retention note (`USAGE_DETAIL_RETAIN_DAYS`) in the button hint;
    - raw `data_source` values (FU-21's Source-column translation is UI-only);
    - ISO times, which avoid FEUX-16's locale formatting;
    - numeric cells are never prefixed.
  - Taken from the four skeptic reviews and both editor notes:
    - keyset paging on `(created_at, request_id)` instead of `OFFSET` with lock release (DATA s1/s2, DATA editor
      point 2);
    - cost parity through `row_to_request_log_detail` plus `maybe_backfill_log_costs` (DATA s1/s2, FEAT s1/s2, both
      editors). The acceptance criteria now say "same cost values";
    - the same `resolveUsageRange` as `useRequestLogs` (DATA s1, DATA editor point 3);
    - `session_id` selected explicitly (DATA s1, DATA editor point 4);
    - `save_file_dialog` left unchanged (FEAT s1/s2).
  - Dropped to stay within M:
    - FEAT-03's `save_file_dialog` filter parameters, the `settingsApi.saveFileDialog` change and the
      `tests/msw/handlers.ts` edit;
    - DATA-30's SQL-snapshot test of the WHERE builder, which is brittle. The behavioural parity test across all
      filters replaces it;
    - progress events, cancellation, export of rollup (pre-30-day) data, and localized CSV headers.
  - Editor additions, each cheap:
    - `request_id` and `cost_multiplier` columns;
    - the UTF-8 BOM for Excel and CJK names;
    - the `request_id DESC` tiebreaker shared with the table;
    - a snapshot end bound;
    - one transaction per page for backfill writes;
    - numbers formatted from typed values.
  - Adversarial pass on the merged text (all checked at 8e8ebd9):
    - Page size cut from 5,000 to 1,000 rows, so a page's lock hold (SELECT with a correlated dedup `EXISTS` per
      session row, plus backfill) stays short; the claim "a few to tens of ms" for 5,000 rows was not measured.
    - The "append `.csv` when the extension is missing, unless that file exists" rule was dropped. It wrote a file the
      dialog never confirmed, its exists-check raced with the later overwriting `persist`, and the frontend helper
      (`hasNonCsvExtension`) had to let extension-less paths through, so the two sides disagreed. Both sides now share
      one rule: absolute, extension `.csv` in any case.
    - Path tests use `tempdir()` paths: the literal `/x/a.csv` is not absolute on Windows, where CI runs `cargo test`.
    - Added `input_tokens_fresh` (from the existing `fresh_input_sql`) next to the raw value, and the `unpriced`
      flag, so the CSV keeps the two table semantics a raw dump loses.
    - The 26-column projection is shared (`request_log_select_columns`) instead of copied a second time.
    - `request_log_where` returns the condition list, so the keyset conditions are pushed rather than string-appended.
    - Added tests for lock discipline during writes (probe writer), the empty export, the failure toast, double-click
      and the failing-writer path.
  - Scope. This is the top of M: about 12 Rust and 8 Vitest cases. If it runs long, land steps 1-4 (backend and
    command, all Rust tests) first and step 5 (UI) second. The command is usable on its own.
  - Implementer pitfalls:
    1. Never use `LIMIT … OFFSET` across lock releases. Keep the plain `<=` conjunct in the keyset predicate, or
       SQLite may fall back to a full scan.
    2. `request_log_where` emits `p.name` for the provider filter. The export SELECT must keep the `providers p`
       join.
    3. Keep the 26-column order exactly as the doc comment of `row_to_request_log_detail` requires, and append
       `session_id` as index 26 and the fresh input as index 27. Do not reorder.
    4. Collect a page before running backfill `UPDATE`s. Do not update while the SELECT statement is still stepping.
    5. Drop the lock before formatting or writing. `fetch_request_log_page` must return owned rows.
    6. Do not reuse `local_datetime_from_timestamp` (`usage_stats.rs:426`). It returns `Err`, which would abort the
       export. Write an empty cell instead.
    7. Do not add the `csv` crate. The writer is about 20 lines. The tests can split on CRLF, because the fixtures put
       no newlines in any field except the `csv_field` unit cases.
    8. Strip the BOM before comparing headers in tests.
    9. The frontend must spread `resolveUsageRange(range)` after the dialog returns, not reuse a memoized range. A live
       `endDate` would otherwise be stale.
    10. Use `{{rows}}`, not `{{count}}`, in the toasts, so i18next plural lookup is not triggered.
    11. Do not let a `BufWriter` drop flush the temp file: a flush error on drop is silently lost. Call `into_inner()`
        and propagate its error before `persist`.
    12. If DATA-31 (deferred) ever makes retention configurable, update the hint text.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="data-14"></a>

### DATA-14: Detect balance / coding-plan providers by URL host, not substring
- **Origin**: backlog DATA-14
- **Type**: security
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/services/balance.rs, src-tauri/src/services/coding_plan.rs, src/config/codingPlanProviders.ts, src/config/balanceProviders.ts (new, extracted from UsageScriptModal.tsx), src/components/UsageScriptModal.tsx, tests/config/codingPlanProviders.test.ts (new), tests/config/balanceProviders.test.ts (new)
- **Problem**: provider detection is a lowercase **substring** match on the whole URL, and the configured API key is
  then sent to the vendor's hard-coded official host:
  ```rust
  // balance.rs:26-43
  if url.contains("api.deepseek.com") { Some(BalanceProvider::DeepSeek) } ... else if url.contains("openrouter.ai") { ... }
  // coding_plan.rs:25-46
  if url.contains("api.kimi.com/coding") ... else if url.contains("open.bigmodel.cn") || url.contains("bigmodel.cn") ...
  ```
  - For example, `query_deepseek` sends `Authorization: Bearer {api_key}` to `https://api.deepseek.com/user/balance`
    (balance.rs:74-83). `zhipu_quota_base` (coding_plan.rs:308-314) also picks the host by substring.
  - A relay base URL that merely contains such a string in its path or query sends the relay's key to an unrelated
    vendor. Examples: `https://relay.example.com/openrouter.ai/v1`, `https://gw.example.com/bigmodel.cn/anthropic`.
  - The frontend uses the same substring regexes:
    - `CODING_PLAN_PROVIDERS` (src/config/codingPlanProviders.ts:21-56, including the `zhipu_team` entry
      `/bigmodel\.cn/i` at :36; `detectCodingPlanProvider` at :59-66);
    - `BALANCE_PROVIDERS` (src/components/UsageScriptModal.tsx:144-160).
- **Proposed solution**:
  - Rust:
    - add `pub(crate) fn parse_base_url_host_path(base_url: &str) -> Option<(String, String)>` in coding_plan.rs. It
      trims the input, prefixes `https://` when there is no `://`, parses with `url::Url` (already a dependency,
      Cargo.toml:76), and lowercases host and path. balance.rs reuses it;
    - add `fn host_matches(host, domain) -> bool { host == domain || host.ends_with(&format!(".{domain}")) }`.
  - Match table:

    | Provider | Rule |
    |---|---|
    | DeepSeek | host == `api.deepseek.com` |
    | StepFun | host ∈ {`api.stepfun.ai`, `api.stepfun.com`} |
    | SiliconFlow CN / EN | host == `api.siliconflow.cn` / `api.siliconflow.com` |
    | OpenRouter | `host_matches(host, "openrouter.ai")` |
    | Novita | host == `api.novita.ai` |
    | Kimi | host == `api.kimi.com` and path starts with `/coding` |
    | Zhipu CN / EN (incl. Zhipu team) | `host_matches(host, "bigmodel.cn")` / `host_matches(host, "api.z.ai")` |
    | MiniMax CN / EN | host == `api.minimaxi.com` / `api.minimax.io` |
    | ZenMux | **unchanged**: Rust `contains("zenmux")`, frontend `/zenmux\./i`. It queries the user's own `base_url` (`query_zenmux`, coding_plan.rs:495-503), so it is not a leak vector, and the loopback tests use `http://127.0.0.1:{port}/zenmux` (:1989, :2008) |
    | Volcengine | `host_matches(host, "volces.com")` and path starts with `/api/coding` |

  - `zhipu_quota_base` uses the parsed host: `bigmodel.cn` → `https://open.bigmodel.cn`, otherwise
    `https://api.z.ai`.
  - Frontend:
    - add a shared `parseBaseUrl` (`new URL` with the same `https://` fallback, wrapped in try/catch → `null`) and a
      `matchesBaseUrl(baseUrl)` per entry in codingPlanProviders.ts, covering all entries including `zhipu_team`;
    - move `BALANCE_PROVIDERS`/`detectBalanceProvider` into `src/config/balanceProviders.ts` and use it from
      UsageScriptModal.tsx.
- **Acceptance criteria**:
  - Path- or query-embedded relay URLs return "Unknown provider" in Rust and `null` in TS.
  - Every built-in preset base URL that matched before still matches, in Rust and TS.
  - The scheme-less `open.bigmodel.cn/api/anthropic` still resolves to Zhipu CN.
  - `https://api.zenmux.com/...` and the loopback ZenMux test URLs still resolve to ZenMux.
  - `evilbigmodel.cn` does not match Zhipu.
- **Test plan**:
  - Rust, in both modules: `detect_provider_ignores_substring_in_path_or_query`,
    `detect_provider_accepts_scheme_less_urls`, `host_matches_requires_dot_boundary`.
  - Vitest `tests/config/codingPlanProviders.test.ts` and `tests/config/balanceProviders.test.ts`:
    - relay URLs → `null`;
    - every preset URL → the expected id (grep `src/config/*ProviderPresets.ts` for bigmodel, z.ai, kimi, minimax,
      volces, deepseek, stepfun, siliconflow, openrouter, novita);
    - scheme-less URLs;
    - ZenMux;
    - an invalid URL string → `null` (no throw).
  - Run `cargo test --lib services::balance services::coding_plan`, then
    `pnpm vitest run tests/config && pnpm typecheck`.
- **Risks / compat**: unusual legitimate hosts lose auto-detection; dot-boundary suffix matching mitigates this. No new
  strings.
- **Depends on**: none. DATA-28 (same files) lands after it.
- **Prior review notes**:
  - Impact is rated low: it needs an unusual relay URL, the official vendor rejects the foreign key, and only
    coding-plan auto-enable is automatic. Hence P3.
  - ZenMux stays substring-based. The second frontend table must be covered too. Scheme-less URLs need the fallback.
    Suffix matching needs a dot boundary.
- **Review notes**:
  - Skeptic 1 confirmed every claim and checked that every preset base URL satisfies the host rules.
  - Changes:
    - the `zhipu_team` frontend entry is explicitly in scope;
    - the ZenMux patterns stay as they are in both languages (decided, not left open);
    - `new URL` must not throw out of `detect*`;
    - a balance test file was added.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="data-29"></a>

### DATA-29: Show per-session token usage and cost for Claude Code and Codex sessions in the session manager
- **Origin**: new
- **Type**: feature
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/services/usage_stats.rs, src-tauri/src/commands/usage.rs, src-tauri/src/lib.rs (invoke list), src/lib/api/usage.ts, src/lib/query/usage.ts, src/types/usage.ts, src/components/sessions/SessionUsageSummary.tsx (new), src/components/sessions/SessionManagerPage.tsx (one insertion), src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/SessionUsageSummary.test.tsx (new)
- **Problem**:
  - The session manager (SessionManagerPage.tsx, `selectedSession` :335, messages via `useSessionMessagesQuery` :354,
    detail header :1600-1645) shows messages but no cost.
  - The dashboard cannot filter by session (`LogFilters` has no session field, usage_stats.rs:101-111).
  - Users cannot answer "what did this conversation cost?", although usage rows carry a session id and
    `idx_request_logs_session` indexes it (database/schema.rs:228).
  - Which rows carry which id depends on the path. Session rows that match a proxy row are never inserted
    (`should_skip_session_insert`), and the read filter hides the rest. So for proxied traffic the **proxy row** is
    the surviving row, and it carries the proxy's session id:
    - Claude: header `x-claude-code-session-id` or `metadata.user_id` `_session_` (proxy/session.rs:263-283, :326-353).
      This equals the JSONL `sessionId` that the session manager and session-log import use (session_usage.rs:284-305).
    - Codex: `format!("codex_{session_id}")` from the `session_id` header or `metadata.session_id`
      (proxy/session.rs:287-316). The session-log rows use the thread id (session_usage_codex.rs:560-566).
    - Gemini, OpenCode and other clients without metadata get a random `Uuid::new_v4()` (:370-372). Their proxied
      usage is **not attributable** to a session.
- **Proposed solution**:
  - Backend:
    - Add `Database::get_session_usage(provider_id: &str, session_id: &str) -> Result<Option<SessionUsageSummary>, AppError>`.
    - Supported providers and the ids they match:
      - `claude` → app_type `claude`, ids `[session_id]`;
      - `codex` → app_type `codex`, ids `[session_id, "codex_" + session_id]`;
      - any other provider → `Ok(None)`.
    - The query sums requests, input/output/cache-read/cache-write tokens and `SUM(CAST(total_cost_usd AS REAL))`
      (same cost pattern as the existing summaries), plus `MIN`/`MAX(created_at)`:
      `FROM proxy_request_logs l WHERE l.app_type = ?1 AND l.session_id IN (…) AND {effective_usage_log_filter("l")}`,
      so proxy and session copies are not double counted.
    - It returns `None` when no rows match. `SessionUsageSummary` is serialized camelCase.
    - Add the command `get_session_usage(providerId, sessionId)` via `run_db`, registered in lib.rs.
  - Frontend:
    - `usageApi.getSessionUsage`.
    - `useSessionUsageQuery(providerId, sessionId)`: key `[...usageKeys.all, "session", providerId, sessionId]`,
      `enabled` only for `claude`/`codex`, `staleTime: 30_000`.
    - New `SessionUsageSummary` component in the detail header (one line in SessionManagerPage.tsx). It shows
      "{{requests}} requests · {{tokens}} tokens · {{cost}}" using the existing usage formatting helpers, with a
      tooltip hint.
    - It renders nothing while loading, on error, for `null` and for unsupported providers.
  - i18n `sessionManager.usage.*` in all four locales. The hint says that this covers proxy and imported
    session-log usage of the last 30 days, that older history is kept only as daily totals, and that copied
    (forked) history counts toward the original session.
- **Acceptance criteria**:
  - Claude: a proxy row with session S, a session row for S that duplicates it (hidden by the filter) and one unique
    session row for S → 2 requests with the summed tokens and cost.
  - Codex: a proxy row with session `codex_T` and a unique session-log row with session T → 2 requests.
  - Unknown session → `null`. Gemini/OpenCode → `null`, with no backend query from the UI. The UI renders nothing and
    shows no error toast.
  - New strings exist in all four locales, and `pnpm typecheck` passes.
- **Test plan**:
  - Rust, usage_stats.rs tests (use the existing `insert_usage_log`-style helper):
    - `session_usage_summary_dedups_proxy_copies_claude`;
    - `session_usage_summary_matches_codex_prefixed_proxy_rows`;
    - `session_usage_summary_none_for_unknown_session`;
    - `session_usage_summary_none_for_unsupported_provider`.
  - Vitest `tests/components/SessionUsageSummary.test.tsx`: renders the summary from a mocked API result; renders
    nothing for `null` and for `gemini`.
  - Run `cargo test --lib services::usage_stats`, then
    `pnpm vitest run tests/components/SessionUsageSummary.test.tsx && pnpm typecheck`.
- **Risks / compat**:
  - The command and the UI are additive, and the query is a read-only lookup on an indexed column.
  - The Codex mapping assumes that the Codex CLI's `session_id` header equals the rollout thread id. This is
    unverified; if it differs, Codex summaries show only session-log rows (an under-count, never a double count).
  - Older Claude CLIs that send no session header get random proxy ids, and their proxied usage is under-counted.
- **Depends on**: none. One-line insertion into SessionManagerPage.tsx; rebase with FEUX-29/FEAT-05/FEAT-12 if they
  land first.
- **Review notes**:
  - Both skeptics: the feature is useful, but the proposed `session_id = ? AND effective filter` query under-counts
    every proxied Codex/Gemini/OpenCode session, because the surviving proxy row carries a different id.
  - Changes:
    - v1 is narrowed to Claude, plus Codex with the `codex_` prefix;
    - other providers are hidden (no "partial" UI);
    - the provider → app/ids mapping lives in the backend only;
    - Codex-prefix and dedup acceptance cases were added;
    - the summary is a separate component, to keep the 2,000-line page diff to one line.
  - Do not add a session filter to `LogFilters` in this ticket.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-16"></a>

### FU-16: Stop showing Simplified Chinese usage-script errors to Japanese users and to first-run users whose language is not set
- **Origin**: follow-up FU-16
- **Type**: i18n
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/services/provider/usage.rs, src-tauri/src/ui_language.rs (new, shared with SHELL FU-35; or extend it if FU-35 landed first), src-tauri/src/tray.rs, src-tauri/src/lib.rs (module declaration only)
- **Problem**:
  - services/provider/usage.rs:72-85:
    ```rust
    let lang = settings::get_settings().language.unwrap_or_else(|| "zh".to_string());
    ... AppError::Localized { zh, en, .. } => { if lang == "en" { en } else { zh } }
    ```
  - A user with language `ja` gets Simplified Chinese for every **usage-script** error. That covers the
    `usage_script.*` `AppError::Localized` errors and the `usage_script.data_format_error` mapping. Balance and
    coding-plan errors are plain English strings and do not go through this code.
  - On a fresh install, `language` stays unset until the user saves settings (normalized at settings.rs:686-691). An
    English-OS user therefore sees an English UI but Chinese errors.
  - The tray already resolves the language correctly: `map_locale_to_tray_language` (tray.rs:67) and
    `detect_system_tray_language` (tray.rs:89, via `sys_locale`) mirror the frontend's `getInitialLanguage`, where an
    unknown locale maps to `zh`.
  - `AppError::Localized` carries only `zh` and `en` (error.rs:49-54).
- **Proposed solution**:
  1. Shared helper module `src-tauri/src/ui_language.rs`, coordinated with SHELL FU-35; whichever ticket lands first
     creates it:
     - `pub(crate) fn map_locale_to_ui_language(locale: &str) -> Option<&'static str>`. It is the tray mapping
       without the fallback: zh, zh-TW (TW/HK/MO/Hant), ja, en.
     - `pub(crate) fn resolve_ui_language(setting: Option<&str>, system_locale: Option<&str>, fallback: &'static str) -> &'static str`.
       An explicit valid setting wins.
     - The tray keeps `map_locale_to_tray_language` as a thin wrapper (`.unwrap_or("zh")`), so its tests stay
       unchanged.
  2. Add `pub(crate) fn pick_localized<'a>(lang: &str, zh: &'a str, en: &'a str) -> &'a str`: `zh*` → zh, otherwise
     en.
  3. In services/provider/usage.rs, use
     `resolve_ui_language(settings.language.as_deref(), sys_locale::get_locale().as_deref(), "zh")`. The `"zh"`
     fallback matches the frontend default. Then apply `pick_localized`.
- **Acceptance criteria**:
  - Unit tests for `pick_localized`: `ja` → en; `en` → en; `zh` and `zh-TW` → zh.
  - Unit tests for `resolve_ui_language`:
    - unset + `en-US` → en;
    - unset + `zh-CN` → zh;
    - unset + `ja-JP` → ja (then en text via `pick_localized`);
    - unset + `fr-FR` → the fallback;
    - an explicit setting wins over the locale.
  - The tray mapping tests pass unchanged.
  - The inline `if lang == "en"` check is gone from services/provider/usage.rs.
- **Test plan**: tests in `ui_language.rs` and services/provider/usage.rs (pure helpers; no settings or global
  mutation). Run `cargo test --lib ui_language services::provider::usage tray`.
- **Risks / compat**: zh-TW users keep Simplified Chinese, which is acceptable because no zh-TW text exists. No
  frontend change.
- **Depends on**: none. If FU-35 landed first, reuse its module and extend it, without renaming.
- **Prior review notes**: optional extension, not in scope: return the AppError key in `UsageResult` so the frontend
  can translate known `usage_script.*` keys.
- **Review notes**:
  - Skeptic 2 confirmed the bug and corrected its scope: only usage-script errors are affected, not balance or
    coding-plan errors. The Problem and title now say so.
  - Change: FU-35 (SHELL) proposed `resolve_ui_language(setting, system_locale, fallback)` in a new `ui_language.rs`,
    while the earlier FU-16 text put a differently shaped `resolve_ui_language` in settings.rs. To avoid two helpers
    with the same name, both tickets now use one module and one signature. FU-16 passes the fallback `"zh"`; FU-35's
    dialogs pass `"en"`.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="data-08"></a>

### DATA-08: Restore preserved local tables in one transaction with a reused statement during sync import
- **Origin**: backlog DATA-08
- **Type**: perf
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/database/backup.rs
- **Problem**:
  - On WebDAV/S3 download, `import_sql_string_inner` (backup.rs:176-241) restores the local-only tables listed in
    `SYNC_PRESERVE_TABLES` (:38-45): up to 30 days of `proxy_request_logs`, rollups, stream-check logs, live backups
    and `session_log_sync`.
  - `restore_tables` (:301-362) copies them one row at a time with
    `target_conn.execute(&insert_sql, rusqlite::params_from_iter(values.iter()))` (:354-356). That re-prepares the
    statement for every row and autocommits each one.
  - `temp_conn` is a real file (`NamedTempFile` + `Connection::open`, :194-200) with the default rollback journal and
    `synchronous=FULL`. Every row therefore creates, fsyncs and deletes a journal. Tens of thousands of rows make
    each sync download slow, worst on macOS/Windows temp dirs.
- **Proposed solution**:
  - In `restore_tables`, wrap all tables in `let tx = target_conn.unchecked_transaction()?` and prepare the insert
    once per table (`let mut insert = tx.prepare(&insert_sql)?`). Commit at the end; on error, drop `tx` (rollback).
  - Right after opening `temp_conn` and **before** the authorizer is installed (:202-204, "Any connection pragmas this
    import needs must be applied above this line"), run:
    - `temp_conn.pragma_update(None, "journal_mode", "MEMORY")?`
    - `temp_conn.pragma_update(None, "synchronous", "OFF")?`

    The file is thrown away; durability comes from the final `Backup` into the main DB.
- **Acceptance criteria**:
  - `restore_tables` performs exactly one commit for all preserved tables, counted by a commit-hook counter in the
    test.
  - Preserved row counts and values are identical to before.
  - Errors still propagate and abort the import before the main DB is touched.
- **Test plan**: in `database/backup.rs` tests (`#[serial]`, using `BackupTestHome`):
  - `sync_import_preserves_large_local_log_table`: insert 20,000 `proxy_request_logs` rows locally (in one tx),
    import a remote sync export, and assert 20,000 rows with identical token/cost sums.
  - `restore_tables_commits_once`: call `restore_tables` directly with a `commit_hook` counter; expect exactly one
    commit.
  - Run `cargo test --lib database::backup -- --test-threads=1`.
- **Risks / compat**: the temp DB is never reused, so relaxed durability is safe there. No format change.
- **Depends on**: none. DATA-02's authorizer is implemented; keep the pragmas above it. Same function as DATA-34
  (independent hunks, same batch).
- **Prior review notes**:
  - Impact is platform-dependent (Linux `/tmp` is often tmpfs), so P2.
  - There is no "failure leaves no partial rows" criterion: on any error the whole import aborts and the temp DB is
    discarded before the `Backup`.
  - Use `pragma_update`, not raw `execute`: `journal_mode` returns a row. In rusqlite 0.31, `pragma_update` goes
    through `execute_batch`, which handles that.
  - Possible follow-up, not in scope: `snapshot_to_memory` (:185-189) copies the whole main DB although only the
    preserved tables are needed.
- **Review notes**:
  - Skeptic 1 confirmed every claim. The `hooks` feature is enabled (Cargo.toml:80), so the commit-hook test works.
  - Only line references were corrected (`SYNC_PRESERVE_TABLES` is at :38-45).
  - Do not move the pragmas below the `temp_conn.authorizer(Some(import_sql_authorizer))` call, or the authorizer
    denies them.
- **Verdict**: ACCEPT

---
