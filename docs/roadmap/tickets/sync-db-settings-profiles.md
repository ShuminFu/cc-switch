# Sync, database, settings and profiles (SYNC-xx, DB-xx, SET-xx, PROF-xx)

Out of scope here (already in the main roadmap): WAL and the connection pool (REF-04), duplicate DDL, the pricing seed and numeric costs (REF-05), secrets and keychain (FEAT-12), the S3 header unwrap (FIX-07), non-atomic `save_settings` (FIX-10), migration tests (INFRA-10), and profiles for all apps (FEAT-06).
Line references are against `613fef7`. A mock WebDAV/S3 transport for the tests is part of INFRA-11.

---

## Sync (WebDAV / S3)

### SYNC-01 · ✅ Done · Upload overwrites the remote with no conflict check
**Type** fix · **P1** · **M** · `services/webdav_sync.rs:~64–89, 196–205`; `services/s3_sync.rs:~49–72, 173–182`
- **Problem:** `last_remote_etag` and `last_remote_manifest_hash` are written but never read. When two devices sync, the last upload silently wins.
- **Steps:**
  1. Before uploading, fetch the remote manifest and compare it with the stored `last_remote_*`.
  2. If the remote changed since our last sync, return a `sync.conflict` error carrying both device names and `createdAt` values.
  3. Use `If-Match` (WebDAV) or a conditional PUT (S3) where the backend supports it.
  4. Provide an explicit `force` option.
- **AC:** device A uploads, then a stale device B tries to upload and gets a conflict instead of overwriting. Covered by a test using the mock transport.

### SYNC-02 · ✅ Done · Auto-sync thrashes: push-only, uploads on every write, can't tell when nothing changed
**Type** fix/perf · **P1** · **M** · `s3_auto_sync.rs:~43–56, 106–132`; `sync_protocol.rs:~148–154`; `database/mod.rs:~83–93`
- **Steps:**
  1. Make the manifest hash content-only (exclude `created_at`) and keep it as a `snapshot_id`. Skip the upload when it hasn't changed.
  2. Enforce a minimum upload interval.
  3. Before each auto-upload, and at startup, check the remote first. If the remote is newer, prompt "remote changed, pull?" instead of pushing.
- **AC:** toggling a value off and back on causes 0 extra uploads, and auto-sync never overwrites a remote it hasn't seen.

### SYNC-03 · ✅ Done · A fresh or empty local DB can wipe the remote
**Type** fix · **P1** · **S** · `app_store.rs:~47–53`; `database/backup.rs:~370–384`; `sync_protocol.rs:~105–162`
- **Steps:**
  1. Add provider and MCP counts to the manifest.
  2. Refuse an auto-upload when the local counts are 0, or more than 50% below the remote's, unless the user confirms or forces it.
- **AC:** an auto-upload from an empty DB is blocked with a localized error; a manual force still works.

### SYNC-04 · ✅ Done · Multi-artifact upload is not atomic
> Artifacts are uploaded under content-addressed names (`db-<sha16>.sql`, `skills-<sha16>.zip`) recorded in a new optional `ArtifactMeta.path`, and the manifest is written last, so an interrupted upload leaves the previous manifest and its files intact. Unchanged artifacts already referenced by the remote manifest are not re-uploaded. The manifest's new `retainedPaths` keeps one previous generation; files two generations back are deleted after a successful upload (new `webdav::delete_remote`, `s3::delete_object`). For older clients, fixed-name `db.sql`/`skills.zip` copies are still written after the manifest; those clients verify sha256, so a stale copy only causes a retryable error. Remote paths are validated (no separators or `..`). Tests simulate an interrupted upload on an in-memory remote, generation GC, reuse, and legacy manifests. Known gap: content-addressed files from an upload that was interrupted before its manifest are never referenced and stay until removed manually.
**Type** fix · **P2** · **M** · `webdav_sync.rs:~75–89`; `s3_sync.rs:~58–72`
- **Steps:**
  1. Upload content-addressed artifacts (`db-<sha>.sql`, `skills-<sha>.zip`).
  2. Write the manifest last.
  3. Garbage-collect artifacts that the last N manifests don't reference.
- **AC:** killing an upload partway through leaves the previous snapshot downloadable.

### SYNC-05 · ✅ Done · Device-local state is carried along in synced tables
**Type** fix · **P1** · **M** · `database/backup.rs:~19–34`; `schema.rs:~126–139, 301–307`; `dao/profiles.rs:~5–14`; `dao/settings.rs:~180–240`
- **Problem:** these per-device values are synced:
  - `session_log_sync` offsets
  - `proxy_config` runtime columns (enabled, port)
  - `current_profile_id_*`
  - the `proxy_takeover_*` flags

  After a download, takeover flags say "on" while the live files are not taken over.
- **Steps:**
  1. Add `session_log_sync` to both skip and preserve.
  2. Preserve the device-local `settings` keys and `proxy_config` columns at key level.
  3. Document the list of local-only data.
- **AC:** the `sync_import_preserves_local_only_tables` test is extended to cover these keys.

### SYNC-06 · ✅ Done · Cross-version sync compatibility is under-specified
**Type** fix · **P1** · **M** · `sync_protocol.rs:~27, 62–73`; `database/mod.rs:~55`; `backup.rs:~120–126`
- **Steps:**
  1. Add `schemaVersion` and `appVersion` to the manifest.
  2. Refuse a download when `schemaVersion > SCHEMA_VERSION`, and show "upgrade the app".
  3. Refuse an upload when the remote's version is newer than ours, unless forced.
  4. In CI, check that a schema bump touching synced tables also reviews `DB_COMPAT_VERSION`.
- **AC:** mixed-version tests in both directions.

### SYNC-07 · ✅ Done · Imported or synced SQL runs with no restrictions
**Type** security · **P1** · **S** · `backup.rs:~117–122, 166–177`
- **Problem:** a tampered snapshot can `ATTACH DATABASE '/any/path'` (creating or overwriting files) or run arbitrary PRAGMAs.
- **Steps:** on the temp connection:
  1. Set `SQLITE_LIMIT_ATTACHED = 0`.
  2. Install an authorizer that denies ATTACH/DETACH, `load_extension`, and any PRAGMA not on an allowlist.
- **AC:** importing SQL that contains ATTACH fails and creates no file.

### SYNC-08 · ✅ Done · No retry or backoff, and a failed auto-sync drops the dirty state
> A failed auto-upload now leaves the WebDAV and S3 workers "dirty". They retry on a jittered exponential backoff (30 s, 60 s, 120 s and so on, capped at 30 min, ±20 %) until an upload succeeds, and any new change signal restarts the normal debounce. This means a transient 503, or an edit made while offline, still gets uploaded once the network is back. Tested in `retry_delay_backs_off_with_jitter_and_caps`. The dirty state now survives restarts: a failed upload writes `.{webdav,s3}-auto-sync-pending` in the config dir (a file, because writing the settings table would itself trigger a sync), a successful one removes it, and the worker starts in retry mode when it exists. Per-request retries: the new `services::http_retry::send_idempotent` wraps WebDAV and S3 GET, HEAD, PUT and DELETE. A 5xx, 429, timeout or connection failure is retried up to 3 times (4 attempts) with exponential backoff (0.5 s, 1 s, 2 s, ±25 % jitter). PUT bodies are held as `Bytes` so every attempt resends the full payload; S3 reuses the same SigV4 headers, which stay valid well within the allowed clock skew. Tests: `put_survives_one_transient_503` (real `put_bytes` against a local server returning 503 then 201), plus unit tests for the retry limit, non-retryable errors and jitter bounds.

**Type** fix · **P2** · **M** · `services/webdav.rs:~13–15`; `s3.rs:~15–17`; `s3_auto_sync.rs:~186–188`
- **Steps:**
  1. Retry idempotent requests up to 3 times with jittered exponential backoff on 5xx or timeout.
  2. Persist a "dirty since last successful upload" flag and retry periodically or when the network comes back.
- **AC:** a single transient 503 still results in an upload, and an edit made offline is uploaded after reconnecting.

### SYNC-09 · ✅ Done · WebDAV and S3 sync race each other
> Steps 1 and 2: S3 reuses the WebDAV sync mutex and suppression counter, so a WebDAV download and an S3 upload run one after the other. Step 3: the sync flow's own writes (applying a downloaded snapshot, the post-import sync, and sync-status updates) run inside `as_sync_own_writes`, a thread-local marker. The SQLite update hook fires on the writing thread, so their signals are ignored. Any other change signal that arrives while sync is suppressed is kept and replayed when the last suppression guard drops, so a user edit made during a download still gets auto-uploaded. Sync-status writes also no longer trigger a redundant auto-upload after every sync. Tests cover deferral across threads, own-write filtering and nesting.

**Type** fix · **P2** · **S** · `webdav_sync.rs:~32–43`; `s3_sync.rs:~26–37`; `commands/webdav_sync.rs:~120`; `commands/s3_sync.rs:~112`
- **Steps:**
  1. One sync lock shared by both transports.
  2. One shared suppression guard.
  3. Queue signals that arrive while suppressed and replay them afterwards, instead of dropping them.
- **AC:** a WebDAV download and an S3 upload started at the same time run one after the other.

### SYNC-10 · ✅ Done (db.sql streamed, chunked encryption v2) · Sync artifacts are fully buffered in memory (up to 512 MB each)
> `skills.zip`, the artifact that can actually get large, no longer passes through memory. The snapshot keeps it in a temp file, and uploads stream it in 64 KB chunks (`webdav::put_file`, `s3::put_object_file`; S3 computes the SigV4 payload hash from the file first). Downloads stream into a temp file with an incremental SHA-256 and a size cap (`get_to_file`, `get_object_to_file`), are verified with `verify_artifact_digest`, and the restore unzips straight from that file. Retries rebuild the streaming body for each attempt. Tests: chunk/hash helpers and a 5 MB WebDAV round trip (same hash, cap enforced). `db.sql` streamed too (product-owner decision 2026-12-01). The dump writes line by line into a temp file (`Database::export_sql_for_sync_to`; the secret-resolving and secret-stripping copies are temp-file databases instead of in-memory copies of the whole DB), is hashed from the file and uploaded with the existing streaming `put_file` / `put_object_file`. Downloads go to a temp file (`download_and_verify_to_file` for both artifacts), and the import reads it statement by statement (`SqlStatements`: one line at a time, `sqlite3_complete` decides where a statement ends, so semicolons in strings and trigger bodies are handled like `execute_batch`; header and UTF-8 checked before anything runs, and the header is checked before the skills folder is replaced); the local snapshot used to preserve device-local tables is a temp-file copy too. Encryption format v2 (`services/sync_crypto.rs`, STREAM construction, same XChaCha20-Poly1305 + Argon2id crates): header `CCSENC2\0` ‖ salt ‖ 16-byte random nonce prefix ‖ chunk size, then 64 KiB plaintext chunks each sealed with nonce = prefix ‖ u64 counter and AAD = header ‖ final-chunk flag, so reordering, truncation and a dropped final chunk fail authentication; encryption and decryption hold two chunks, and the decrypted file only replaces the download after the whole stream authenticated. Compatibility: readers accept v1 and v2 (detected by magic, scheme checked against the manifest). Manifests now carry the writer's `capabilities` (`stream-encryption-v2`) and a `devices` list (name, app version, capabilities, last upload) merged on every upload; an older client's upload drops both fields, so the next new writer re-records that device without capabilities. A writer uses v2 only when every other listed device (seen in the last 180 days) can read it and the remote manifest was readable; otherwise it keeps writing v1. v2 manifests use encryption scheme `xchacha20poly1305-argon2id-stream-v2` and declare at least protocol v3: clients that know encryption refuse it with `sync.encryption_unsupported` ("please update"), clients older than FEAT-12 refuse v3 with `sync.manifest_version_incompatible`; neither imports anything. A passphrase snapshot that was not sealed is refused by the upload planner, so plaintext can never go up by mistake. Tests: v2 round trip at every length around chunk boundaries, tamper / truncation / dropped-final-chunk / reorder / trailing-garbage / oversized-chunk-header rejection, per-chunk I/O sizes on a 320 KB stream, a ~6.5 MB synthetic DB dumped → v2-encrypted (size = plaintext + header + 16 bytes per 64 KiB chunk) → imported with at most one statement (< 8 KB) buffered, v1 and v2 snapshot round trips through `decrypt_downloaded`, and a mixed-version sequence (new → new → old client → new writes v1 → old client upgrades → v2; stale peers pruned). Not covered: peak RSS was not measured with a profiler; the v1 path (only while an old peer is known, or when reading v1 snapshots) still holds the artifact in memory; S3 multipart upload is not used (single streaming PUT, as before).
**Type** perf · **P3** · **M** · `sync_protocol.rs:~34, 109–123`; `webdav_sync.rs:~262`; `archive.rs:~78`
- **Steps:** stream to and from temp files, hash incrementally, and send streaming request bodies.
- **AC:** peak RSS during a 200 MB sync stays below about 2× the chunk size.

### SYNC-11 · Skills restore wipes local skills with only a temporary backup, and exec bits are lost · ✅ Done
> Before replacing the skills directory, the restore now writes `backups/skills_<ts>.zip` and keeps the last 5. The zip stores unix modes, and extraction restores rwx only (setuid, setgid and sticky are stripped). The round-trip test checks that a 0o4755 script comes back as 0o755 and that the backup exists.

**Type** fix · **P2** · **S** · `webdav_sync/archive.rs:~41–43, 126, 143–193`
- **Steps:**
  1. Write a persistent `backups/skills_<ts>.zip` before replacing the skills.
  2. Store unix modes in the zip and restore them on extraction.
- **AC:** skill scripts are still executable after a sync round-trip, and a skills backup exists after every download.

---

## Database and backups

### DB-01 · ✅ Done · Backup restore is neither atomic nor validated
**Type** fix · **P1** · **M** · `backup.rs:~574–595`; `commands/import_export.rs:~150–160`; `commands/sync_support.rs:~10–15`
- **Steps:**
  1. Restore into a temp copy first.
  2. Run `PRAGMA integrity_check` and require `user_version <= SCHEMA_VERSION`.
  3. Migrate the temp copy, then backup-copy it into the main DB.
  4. Afterwards, run `run_post_import_sync` and reload settings.
- **AC:** restoring a v99 or corrupt file leaves the main DB untouched, and a successful restore rewrites the live configs.

### DB-02 · Backup rotation deletes named and safety backups; migration backups are never pruned · ✅ Done
> Rotation now only touches `db_backup_*` files, so renamed backups are pinned. Pre-import and pre-restore backups use the `safety_backup_` prefix, keep their own last 3, and are tagged in the UI. Size-based retention: `backupMaxTotalMb` (100 MB – 2 GB or unlimited) prunes the oldest periodic backups after count-based rotation until the total fits, always keeping the newest. Codex migration backups (2026-12-01): `list_codex_migration_backups` lists every `backups/<migration>/<timestamp>` folder of the three Codex history migrations with size and file count; `delete_codex_migration_backup(migration, name)` accepts only those migration names and a single `[A-Za-z0-9_-]` folder name and removes the empty parent. Settings → Backup shows them under "Codex migration backups" with a delete button; deleting a `codex-official-history-unify-v1` folder (the restore ledger used when "unified session history" is turned off) asks with a specific warning. They are still never pruned automatically, because the unify ledger must survive until the user decides. Tests: `lists_and_deletes_migration_backups`, `tests/components/CodexMigrationBackupsSection.test.tsx`.

**Type** fix · **P2** · **S** · `backup.rs:~337–367, 574, 602–662`; `codex_history_migration.rs:~749–754`
- **Steps:**
  1. Rotate only `db_backup_*` files, and treat renamed backups as pinned.
  2. Exclude the pre-restore safety backup from rotation.
  3. Add size-based retention and a list/delete UI for the Codex migration backup directories.
- **AC:** a renamed backup survives 20 periodic backups.

### DB-03 · Sync import and export are slow and hold locks on large DBs · ✅ Done
> `restore_tables` now runs inside one SAVEPOINT (it nests safely in a caller's transaction and rolls back as a whole on error) and reuses one cached INSERT statement per table. A one-off measurement restored 200k rows in 0.8 s on a debug build. Step 2: `export_sql_string_for_sync` now dumps the synced tables straight from the main connection inside a read transaction instead of backing the whole DB (logs included) into RAM first, so lock time and memory scale with the synced tables only.

**Type** perf · **P2** · **M** · `backup.rs:~150–164, 195–229`
- **Steps:**
  1. In `restore_tables`, run one transaction with a cached prepared statement.
  2. For the sync export, copy only the synced tables (or `VACUUM INTO` a temp file) instead of snapshotting the whole DB, logs included, into RAM while holding the mutex.
- **AC:** a download with 200k local log rows finishes in under 5 s, and proxy logging is blocked for no more than 100 ms.

### DB-04 · ✅ Done · A failed JSON→SQLite migration is never retried
**Type** fix · **P1** · **S** · `lib.rs:~391, 452–490`; `database/mod.rs:~131–138`
- **Steps:**
  1. Persist a `json_migration_pending` flag, or delete the fresh DB when the migration fails.
  2. Retry on the next launch and show an init error.
  3. If the pre-migration backup fails, block the migration until the user confirms.
- **AC:** simulate a failure on the first run, relaunch, and the migration succeeds.

### DB-05 · Retention is hard-coded; no DB size visibility or VACUUM control · ✅ Done
> Two new settings, `requestLogRetainDays` (default 30) and `streamCheckRetainDays` (default 7), take effect at the next maintenance run. The `get_storage_stats` command reports DB, WAL and backup sizes plus row counts. `compact_database` runs VACUUM and then `wal_checkpoint(TRUNCATE)`. A new Settings → Backup "Storage" panel shows the sizes and offers retention selectors and a Compact button. Tested in `storage_stats_and_compact_database`. `rollupRetainMonths` (Forever / 6 / 12 / 24 / 36 months) prunes `usage_daily_rollups` during maintenance (`prune_old_rollups`). `backupExcludeLogs` empties `proxy_request_logs` / `stream_check_logs` in the periodic backup copy and VACUUMs it (safety backups stay complete).

**Type** feature · **P2** · **S** · `backup.rs:~271–292`; `lib.rs:~1071, 1085`
- **Steps:**
  1. Add settings `request_log_retain_days`, `stream_check_retain_days` and `rollup_retain_months`.
  2. Add a command that returns DB and backup sizes.
  3. Add a manual "Compact database" action (`VACUUM`).
  4. Add an option to exclude logs from periodic backups.
- **AC:** retention changes take effect at the next maintenance run, and sizes are shown in Settings.

### DB-06 · Codex history rewrite can lose lines appended by a running Codex · ✅ Done
> Session files modified in the last 120 s are treated as in use and not rewritten. The migration returns an error, so it is not marked complete and is retried on the next launch. This is needed because an append through Codex's old file handle would land on the replaced inode. The existing unchanged-since-read check still runs before and after the backup. Two runs in the same second now get distinct backup directories (`_<n>` suffix). Both cases are covered by unit tests.

**Type** fix · **P2** · **S** · `codex_history_migration.rs:~749–754, 1053–1056`
- **Steps:**
  1. Skip files modified in the last N minutes.
  2. After writing, re-check the file and restore from backup if it doesn't match.
  3. Add a counter suffix to `backup_root` so two runs in the same second don't collide.
- **AC:** a test that appends to the file during the rewrite either keeps the line or aborts.

---

## Settings and config dir

### SET-01 · ✅ Done · A corrupt `settings.json` loses every setting
**Type** fix · **P1** · **S** · `settings.rs:~649–656, 683–697`
- **Steps:**
  1. Write the file through `atomic_write_secret` (available since `e5a0977`).
  2. If it fails to parse, move it to `settings.json.corrupt-<ts>`, try `.bak`, and show an init warning.
  3. Keep a last-known-good `.bak`.
- **AC:** truncate the file, restart, and settings are recovered from `.bak` with the corrupt copy kept.

### SET-02 · The config-dir override is inconsistent and switches mid-session · ✅ Done
> `set_app_config_dir_to_store` now checks that the target exists, is a directory and is writable (with a probe file), and rejects it otherwise. It no longer refreshes the cached override, so the new directory takes effect only after a restart (the UI already prompts for one). Until then, backups, imports and logs keep going next to the DB that is actually open. Unit-tested. After saving a new folder, a toast offers "Copy data" (`copy_app_data_to_dir`: SQLite online backup of `cc-switch.db` + the skills store; never overwrites an existing DB). The user manual (en/zh 1.5) now documents that `settings.json` stays in `~/.cc-switch/` so the override can be read before the DB opens.

**Type** fix · **P1** · **M** · `app_store.rs:~69–107`; `backup.rs:~298–302`; `settings.rs:~558–565`
- **Steps:**
  1. Validate that the path exists and is writable.
  2. Apply the override only after a restart, and offer to copy or move the data.
  3. Derive backup paths from the DB that is actually open.
  4. Decide and document where `settings.json` lives.
- **AC:** after changing the override, an import still creates a backup next to the open DB.

---

## Profiles

### PROF-01 · ✅ Done · Profile apply is non-atomic and leaves mixed state
> `ProfileService::apply` now runs under a process-wide mutex, so tray and UI applies cannot interleave. If the provider switch fails, the current-profile marker is left unchanged and a warning explains why. There is no automated test for the failure path because forcing `ProviderService::switch` to fail needs more test setup. When an app's provider switch fails, that app's MCP / skill / prompt toggles are now skipped (reported in the warning) so it never ends up with the old provider plus the new project's extensions. Step 1: the target profile is loaded and parsed before anything else, so a corrupt payload fails before the old profile is autosaved. Each target provider is checked with `validate_provider_settings`; an app whose target is invalid is left completely untouched (no takeover change, no toggles) and the profile is not marked current. Step 3: `apply_detailed` records which apps had takeover active, and those whose provider switch then fails are returned in `restore_takeover`; the command and the tray re-enable takeover for them on the async runtime (the proxy stays running). Integration tests cover the invalid-provider and corrupt-payload paths. Closed 2026-12-01: "toggles that already ran in other apps" can no longer happen, because since FEAT-06 every `ProfileScope` covers exactly one app (`ProfileScope::apps()` returns a single `AppType`), and within that app the MCP / skill / prompt toggles only run after its provider switch succeeded. The takeover-restore path now has an automated test, `failed_profile_switch_restores_takeover`: takeover is enabled on the current provider, a test-only fault flag (`profile::FAIL_NEXT_PROVIDER_SWITCH`, `cfg(test)` only, checked in the new `switch_provider` wrapper) makes the switch fail; the outcome lists Claude in `restore_takeover`, keeps the proxy running, does not mark the profile current, and `ProfileService::restore_takeover` turns takeover back on with the old provider still current. Toggle failures after a successful switch are still reported as warnings rather than rolled back.

**Type** fix · **P2** · **M** · `services/profile.rs:~14, 338–459`
- **Steps:**
  1. Validate the target payload before doing anything.
  2. Take a snapshot before applying; if the provider switch fails, roll back, or at least don't mark the profile as current.
  3. Restore takeover on failure.
  4. Serialize concurrent applies (tray + UI) with a mutex.
- **AC:** when the provider switch fails, the current-profile marker is unchanged and takeover is restored.

### PROF-02 · "No active prompt/provider" is indistinguishable from "not captured" · ✅ Done (prompts)
> I used a backward-compatible flag instead of `Option<Option<_>>`: `promptsCaptured: PerApp<bool>`, which defaults to false, so old payloads keep their behaviour. Snapshots set it to true. Applying a profile whose prompt slot was captured as None disables the active prompt. Covered by the integration test `applying_profile_captured_without_prompt_disables_active_prompt`. Providers have no "no current provider" state to restore, so they are unchanged.

**Type** fix · **P2** · **S** · `services/profile.rs:~117–132, 228–233, 437`
- **Steps:** change the field to `Option<Option<String>>` with a serde migration, and on apply, disable the prompt.
- **AC:** applying a profile captured with no prompt disables the active prompt, verified by a round-trip test.

### PROF-03 · No drift detection, and corrupt payloads are hidden · ✅ Done
> `get_profile_status(scope)` diffs the stored payload against `snapshot_current` (captured slots only, sets order-insensitive); `ProfileDto.corrupt` flags unparsable payloads. The switcher shows an amber dot / "Modified" label with the changed slots, a "Update profile from current state" action, and a "Corrupt" label.
**Type** feature · **P3** · **M** · `commands/profile.rs:~24–31`; `services/profile.rs:~292, 352`
- **Steps:**
  1. Add a `profile_status(scope)` command that diffs `snapshot_current` against the stored payload.
  2. Add `corrupt: true` to the DTO instead of silently defaulting.
- **AC:** the UI shows "modified since applied" and flags corrupt profiles.

---

## Feature tickets from this area

### SYNC-F1 · ✅ Done · Sync conflict UI
**P1 · M · depends on SYNC-01/02/06.** When local and remote have both changed, show the device, time, schema version, and the provider and MCP count deltas. Offer Keep local / Take remote (with an automatic backup) / Cancel.
> Uploads now carry an optional `manifest.summary` (provider / MCP / prompt / skill / project counts; old clients ignore it). The new transport-generic command `sync_check_conflict(transport)` (`commands/sync_remote.rs`, `services/sync_conflict.rs`) reads the remote head, compares its ETag and snapshot id with this device's last sync and rebuilds the local snapshot id, and returns both sides (device, time, schema/app version, counts) plus `remoteChanged` / `localChanged` / `conflict`. Manual Upload runs it first and opens the conflict dialog instead of the overwrite dialog when the remote changed; auto-sync now reports a refused upload as status `conflict`, and the toast has a "Resolve" action. The dialog (one app-wide `SyncConflictHost`) shows a per-category diff and offers Keep local (forced upload) / Take remote (download; disabled when the remote schema is newer) / Cancel. Take remote reports the safety backup made before the import (`backupId` is now returned by both downloads). After a download the local snapshot id is recomputed and stored, so the next conflict check and the auto-sync "unchanged" skip see the imported state as synced. Tests: `sync_conflict` decision tests, `auto_sync_conflict_errors_are_reported_as_conflict`, `tests/components/SyncConflictHost.test.tsx`, and a new `WebdavSyncSection` case. Unverified against a real WebDAV/S3 server.

### SYNC-F2 · ✅ Done · Selective sync
**P2 · M.** Per-category toggles (providers, MCP, prompts, skills, profiles, proxy settings), built by extending the skip/preserve lists (`backup.rs:~19–34`).
> New device-local setting `syncCategories` (Settings → Cloud sync → "What to sync"); `services/sync_categories.rs` maps each category to its tables (providers + provider_endpoints, mcp_servers, prompts, skills + skill_repos + the skills folder, profiles, proxy_config). Turned-off categories are added to the export skip list, and a skills-off upload carries an empty `skills.zip`. A snapshot that leaves categories out records the ones it contains in `manifest.categories` and is written as protocol v4 (`PROTOCOL_VERSION_PARTIAL`), which clients that only know v2/v3 refuse instead of treating the missing categories as deleted. On download only categories that are on here *and* present in the snapshot are applied; the others are added to the preserve list (local rows kept), and the skills folder is replaced only when skills are applied. `validate_basic_state` now runs after the preserved tables are restored, so a snapshot without providers/MCP still imports. Secret stripping is unchanged (it runs on the exported copy). Tests: `sync_categories` unit tests, `selective_sync_skips_and_preserves_categories`, `partial_snapshot_declares_categories_and_version`, the manifest version test, and `tests/components/SyncCategoriesField.test.tsx`. Settings keys owned by a category now follow it (2026-12-01): `category_tables` can list `settings:<key prefix>` entries — providers own `universal_providers` and `common_config_*`, MCP owns `mcp_shared_secret_names`, skills own `skill_auto_check_updates`, proxy owns `routing_strategy_*`, `rectifier_config`, `optimizer_config`, `copilot_optimizer_config` and `health_probe_config`. The SQL dump drops those `settings` rows when the category is off, and import keeps this device's rows for every category that is not applied (`restore_setting_prefixes`). No protocol change: older clients see a snapshot with fewer settings rows. Test `selective_sync_covers_settings_owned_by_a_category`.

### SYNC-F3 · ✅ Done · Remote snapshot history and restore points
**P2 · M · depends on SYNC-04.** Keep the last N content-addressed manifests and add a "Restore from remote snapshot" browser.
> Each upload (WebDAV and S3) archives the previous manifest's exact bytes as `manifest-<sha16>.json` before writing the new one and records it in the new optional `manifest.history` (newest first, `SNAPSHOT_HISTORY_KEEP` = 5): device, time, schema/app version, counts, encryption and the content-addressed files it references. Garbage collection (`plan_upload_with_history`) now deletes only files and archived manifests referenced by snapshots that fell out of the history; re-uploading identical content adds no restore point, and a legacy-layout previous manifest (fixed file names, overwritten by the upload) is not archived. Old clients ignore `history`; when one uploads, it keeps its own one-generation GC. Mitigated (2026-12-01): that GC deletes the files listed in the previous manifest's `retained_paths`, which used to be exactly the newest restore point's files; history-aware uploads now leave out of `retained_paths` every file a restore point keeps, so an old client never sees them as its garbage (test `older_client_upload_keeps_restore_point_files`: three history-aware uploads, one pre-history upload, every earlier restore point still downloads). Remaining limitation: the old client writes a manifest without `history`, so the restore points made before it are no longer listed (their files stay on the remote, unreferenced, until removed by hand); the next history-aware upload starts a new list from the old client's snapshot. New commands `sync_list_remote_snapshots(transport)` and `sync_restore_remote_snapshot(transport, manifestPath)` (archived names are validated as `manifest-<hex>.json`): the restore downloads and verifies that snapshot's artifacts, decrypts with the current passphrase, applies it with the usual safety backup and selective-sync rules, re-syncs live configs, and leaves the remote untouched (the local "last synced snapshot" is cleared so the next upload pushes the restored data). Settings → Cloud sync → "Restore from remote snapshot" lists the snapshots with counts and a diff against the current data. Tests: `snapshot_history_keeps_restore_points_and_collects_the_rest`, `reuploading_identical_content_does_not_add_a_restore_point`, `archived_manifest_names_are_validated`, `tests/components/RemoteSnapshotBrowser.test.tsx`. N is a constant, not a setting.

### DB-F1 · ✅ Done · Backup browser upgrades
**P3 · S.** Pins, notes, size, schema version, a "contains logs" badge, and a diff of provider/MCP counts before restoring.
> Pins and notes are stored in a sidecar `backups/backup-meta.json` (no migration; survives a restore, follows renames, dropped on delete); `set_db_backup_meta` writes them. Pinned backups are skipped by count- and size-based rotation. `list_db_backups` now also returns `pinned`, `note`, `rotates`, `schemaVersion`, `containsLogs` and a `summary` (providers / MCP servers / prompts / skills / projects) read from each backup file opened read-only. The restore dialog compares that summary with the current database (`get_content_summary`) per category and warns when the restore would remove items. Tests: `backup_meta` unit tests (sidecar round-trip, rename, inspection), `content_summary`, `tests/utils/contentSummary.test.ts`, `tests/components/BackupListSection.test.tsx`.

### DB-F2 · ✅ Done · Retention and storage panel
**P2 · S · DB-05 UI.**
> Settings → Backup → Storage now shows the database and WAL sizes separately, backup size and file count, request-log / connectivity-check / daily-rollup row counts and the date of the oldest request log, next to the retention selectors, "exclude logs from backups" and Compact. A new "Clean up now" button (`run_storage_maintenance`) applies the retention settings immediately instead of at the next maintenance run (the maintenance body was split out as `run_retention_maintenance`, shared with the periodic run) and reports how many rows it removed. Tested in `storage_stats_and_compact_database` and `tests/components/StorageSection.test.tsx`.

### SYNC-F4 · ✅ Done · Cross-device usage dashboard
**P3 · M.** Sync only `usage_daily_rollups`, tagged with a device id, so totals cover every machine.
> Opt-in per device (`syncCategories.usage`, "Share usage totals across devices"). No migration: `usage_daily_rollups` stays out of `db.sql` as before; instead each upload carries a separate `usage.json` artifact holding, per device id, that device's daily per-app totals (requests, fresh input / output / cache tokens, cost) for the last 400 days, computed from the rollups plus not-yet-rolled-up request logs with the dashboard's duplicate filter (`services/usage_sync.rs`). The device id is a random UUID in `<config dir>/device-id`, outside the database so a restore or sync never changes it. Uploads download the previous `usage.json`, replace only this device's entry and re-upload (encrypted with the sync passphrase when set); a device that doesn't share carries the existing artifact forward so other devices' totals survive. `usage.json` is excluded from the content snapshot id (usage alone is not a config change) and gets no legacy fixed-name copy; old clients ignore it. Downloads (and the new `sync_refresh_remote_usage`) store the bundle in a sidecar `usage-devices.json`, never in the database. `get_cross_device_usage(days)` combines this device's live totals with the other devices' last-known totals; the usage dashboard shows an "All devices" card (requests, tokens, cost per device and in total, 7/30/90 days, Refresh) once usage is shared or another device's totals are known. Tests: `usage_sync` unit tests (merge, dashboard combination, local aggregation from rollups + logs), `usage_artifact_is_separate_from_config_snapshot`, `tests/components/CrossDeviceUsageCard.test.tsx`. Remaining: per-device rows are not yet merged into the trend chart, model / provider breakdowns stay local-only. Fixed 2026-12-01: an auto-sync upload is no longer skipped as "unchanged" while usage sharing is on and this device's totals changed since they were last uploaded. `usage_sync::shared_usage_stale` compares a SHA-256 of the current `local_daily_usage` with the fingerprint stored in `<config dir>/usage-shared-fingerprint` after the last successful upload (written only after the manifest is in place). Such an upload reuses the content-addressed `db.sql` / `skills.zip` already on the remote, writes the new `usage.json` and manifest, and adds no restore point (same snapshot id). Applies to WebDAV and S3. Test `fingerprint_follows_the_shared_totals`; the skip decision itself is not covered by an automated test (needs a transport).
