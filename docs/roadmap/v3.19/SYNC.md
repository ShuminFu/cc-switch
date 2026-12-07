# SYNC — WebDAV/S3 sync, MCP, skills, prompts, env manager, deep-link import

Reviewed tickets selected for the v3.19 development phase. Each ticket was drafted by an area auditor (carried backlog items were re-validated against the code at commit `8e8ebd9`), checked by two independent adversarial skeptics, then ruled on and amended by a design reviewer. The **Review notes** of a ticket override its proposal where they differ. Line numbers refer to `8e8ebd9`.

| Ticket | Batch | Type | Priority | Effort | Title |
|---|---|---|---|---|---|
| [SYNC-16](#sync-16) | C05 (wave 1) | fix | P2 | M | Fix leaked temp dirs and partial skill install/update copies |
| [SYNC-21](#sync-21) | C05 (wave 1) | fix | P1 | M | Never delete or overwrite a user-modified or foreign skill directory in app skill folders |
| [SYNC-14](#sync-14) | C05 (wave 1) | fix | P2 | S | Make skills.zip building tolerant of symlinks (logical entry names, ancestor-chain cycle detection) |
| [SYNC-28](#sync-28) | C06 (wave 2) | perf | P2 | M | Move skill archive extraction, copying and hashing off the async workers and the main thread |
| [SYNC-33](#sync-33) | C07 (wave 1) | refactor | P3 | M | Share the upload orchestration between WebDAV and S3 behind a remote-store trait, with fake-remote tests |
| [SYNC-26](#sync-26) | C07 (wave 1) | perf | P2 | M | Cut auto-sync upload round trips: skip WebDAV directory checks when the manifest is reachable, and skip an unchanged skills.zip only after a remote ETag check |
| [FU-10](#fu-10) | C07 (wave 1) | fix | P2 | S | Show one readable, localized toast per auto-sync failure episode instead of one per local change |
| [FU-11](#fu-11) | C08 (wave 1) | fix | P2 | S | Re-check env conflicts after a failed delete, prune the selection, and localize the stale-line error |
| [SYNC-29](#sync-29) | C08 (wave 1) | feature | P2 | S | Offer Undo after deleting conflicting environment variables |
| [FU-42](#fu-42) | C22 (wave 1) | fix | P2 | S | Do not fail SQL export, SQL import or sync download when the file system rejects chmod |
| [SYNC-13](#sync-13) | C22 (wave 1) | perf | P2 | M | Batch Claude/Gemini MCP projection into one read-modify-write per file, preserving order and unmanaged entries |

---

<a id="sync-16"></a>

### SYNC-16: Fix leaked temp dirs and partial skill install/update copies
- **Origin**: backlog SYNC-16
- **Type**: fix
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/services/skill.rs
- **Problem**:
  - `download_repo` (`services/skill.rs:2548-2593`) turns its `TempDir` into a permanent directory
    (`let _ = temp_dir.keep();` :2551). SYNC-04 removes the directory when every branch fails (:2591) and on
    `ArchiveTooLarge` (:2577), but it still leaks:
    - when a 60 s `timeout(...)` drops the future (`install` :982, `check_updates` :1235, `update_skill` :1345,
      `fetch_repo_skills` :2264);
    - in `fetch_repo_skills` when `self.scan_dir_recursive(..)?` fails (:2283), which skips `remove_dir_all` (:2285);
    - in `install` when the `canonicalize` error arm (:1013-1019) returns before cleanup;
    - on a copy failure (`Self::copy_dir_recursive(&canonical_source, &dest)?;` :1029).
  - `extract_local_zip` (:3170-3198) leaks the same way (`let _ = temp_dir.keep();` :3187). In `install_from_zip`,
    `copy_dir_recursive(..)?` (:3128), `db.save_skill(&skill)?` (:3150) and `sync_to_app_dir(..)?` (:3153) return before
    the cleanup at :3164.
  - `install` copies straight into the final SSOT path (:1029). A failed copy leaves a partial `dest`, and the next
    install **skips the download because `dest.exists()`** (:972) and registers the partial skill.
  - `update_skill` ignores a backup failure, deletes the live dir and only then copies:
    ```rust
    let _ = Self::create_uninstall_backup(&skill);        // :1389 failure ignored
    if dest.exists() { fs::remove_dir_all(&dest)?; }      // :1393-1395
    Self::copy_dir_recursive(&source, &dest)?;            // :1396
    ```
    A copy failure leaves the DB row pointing at a missing or partial dir (the old content survives only if the ignored
    backup happened to succeed).
  - `replace_dest_with_copy` (:2023-2063) removes `dest` before the rename, and if the rename then fails its
    `with_context` closure also removes `tmp` (:2052-2060): both copies are gone.
- **Proposed solution**:
  1. `download_repo` returns a guard, `DownloadedRepo { tmp: tempfile::TempDir, branch: String }` with a `root()` accessor,
     and no `.keep()`.
     - Callers (`install`, `check_updates`, `update_skill`, `fetch_repo_skills`) hold it until they are done and drop
       their manual `remove_dir_all(&temp_dir)` calls.
     - A timeout that drops the future also drops the guard.
     - Between branch attempts keep clearing the contents only (`clear_dir_contents`, as today), not the directory.
     - `extract_local_zip` returns the same kind of guard, held by `install_from_zip` until it returns.
  2. Add `fn stage_and_swap_dir(source: &Path, dest: &Path) -> Result<()>`:
     1. copy into a sibling `.<name>.tmp-<pid>-<nonce>` (on error, remove the tmp; `dest` is untouched);
     2. if `dest` exists, rename it to `.<name>.old-<pid>-<nonce>`;
     3. rename tmp → `dest` (on failure, rename old back and remove tmp);
     4. remove old.

     It does not require `SKILL.md`. Re-implement `replace_dest_with_copy` as `validate_sync_source_dir(..)?` (:2007)
     followed by `stage_and_swap_dir`.
  3. `install`: copy into the SSOT with `stage_and_swap_dir`. When `dest` already exists, keep today's behaviour (adopt it
     without downloading); do not delete or replace an existing unregistered dir.
  4. `update_skill`: `create_uninstall_backup(&skill)?` (`Ok(None)` is fine), then `stage_and_swap_dir`.
- **Acceptance criteria**:
  - `rg '\.keep\(\)' src-tauri/src/services/skill.rs` returns nothing.
  - A forced copy failure in `stage_and_swap_dir` (a dangling symlink in the source makes `fs::copy` fail) leaves an
    existing `dest` byte-identical, with no `.tmp-*`/`.old-*` sibling.
  - The same failure with no prior `dest` leaves no `dest`.
  - A successful swap replaces the content and leaves no siblings.
  - `update_skill` returns an error and leaves the SSOT dir untouched when the backup fails.
  - `replace_dest_with_copy_rejects_empty_source_without_touching_existing_dest` (:4151) and the `tests/skill_sync.rs`
    tests pass.
- **Test plan**:
  - Unit tests in `services/skill.rs` (no chmod, so running as root is fine):
    - `stage_and_swap_keeps_old_dest_on_copy_error`
    - `stage_and_swap_leaves_no_partial_dest_on_copy_error`
    - `stage_and_swap_replaces_content_and_cleans_siblings`
    - `downloaded_repo_tempdir_removed_on_drop` (construct the guard directly)
    - `extract_local_zip_guard_removes_dir_on_drop`
  - No github.com access.
  - Run `cargo test --lib services::skill` and `cargo test --test skill_sync`.
- **Risks / compat**:
  - A crash can leave `.<name>.tmp-*`/`.old-*` dirs. These are hidden from scans, from `sync_to_app` and from sync zips
    (dot-names are skipped everywhere).
  - The success path is unchanged, and install still accepts sources without `SKILL.md`.
  - SYNC-21, SYNC-27 and SYNC-28 build on these helpers.
- **Depends on**: none
- **Prior review notes**:
  - Use a new swap helper (rename old aside, rename new in, with rollback). Do not route install through the old
    `replace_dest_with_copy`, which requires `SKILL.md` and would change install behaviour.
  - Inject the copy failure with a dangling symlink, not chmod, because tests may run as root.
  - Do not scan the global temp dir in tests.
- **Review notes**:
  - Skeptic 1 confirmed every leak and partial-copy path except one: "leaks when every branch fails" was fixed by
    SYNC-04 (`remove_dir_all` before the final `Err`, :2591, and on `ArchiveTooLarge`, :2577). I removed it. I also
    toned down "a copy failure loses the skill" and added the `replace_dest_with_copy` rename-failure case it found
    (:2052-2060), which the swap helper fixes too.
  - I dropped the proposal's "unregistered dest without `SKILL.md` is a leftover partial install: re-download over it".
    A partial copy may already contain `SKILL.md`, so the heuristic is unreliable. In Unified storage an unregistered
    dir can belong to another tool, so replacing it would delete someone else's data (see SYNC-21). The swap helper
    already stops install from leaving new partial dirs.
  - Pitfall for SYNC-28: once extraction moves to `spawn_blocking`, the blocking closure must own the `TempDir` guard (or
    receive it by value and hand it back). Otherwise a timeout drops the guard while the extractor still writes, and
    `create_dir_all` in `extract_zip_archive` recreates a directory that nobody deletes.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="sync-21"></a>

### SYNC-21: Never delete or overwrite a user-modified or foreign skill directory in app skill folders
- **Origin**: new
- **Type**: fix
- **Priority**: P1
- **Effort**: M
- **Files**: src-tauri/src/services/skill.rs, src-tauri/tests/skill_sync.rs
- **Problem**: several paths delete or replace a **real** directory in an app's skills folder, matched only by name
  (case-insensitively, `sync_to_app` :2118-2121) and with no backup. That directory may be the user's own skill with the
  same name, or a Copy-mode copy the user edited (Copy mode is also what Auto falls back to when symlinks fail, e.g. on
  Windows without developer mode).
  - `uninstall` removes the name from **every** app, enabled or not: `for app in AppType::all() { let _ =
    Self::remove_from_app(&skill.directory, &app); }` (`services/skill.rs:1124-1126`). `remove_path` runs
    `fs::remove_dir_all` on real dirs (:1990-2005). The uninstall backup (:1120-1121) only copies the SSOT dir.
  - `sync_to_app`, run for every app by `sync_current_to_live` (`provider/live.rs:1478-1483`) after each cloud download
    and config import, deletes any same-named entry for a skill not enabled for that app:
    `if !skill.apps.is_enabled_for(app) { Self::remove_path(&path)?; }` (:2134-2137).
  - `toggle_app(.., enabled=false)` deletes the app entry (`remove_from_app`, :1702-1703).
  - `sync_to_app_dir` in Auto mode replaces an existing real dir with the SSOT copy
    (`if dest.exists() && !Self::is_symlink(&dest) { Self::replace_dest_with_copy(..) }`, :1938-1940); Symlink mode
    removes it (:1966-1970), and Copy mode replaces it (:1973-1975). `install` reaches this immediately (`save_skill`
    :1091 → `sync_to_app_dir` :1094); so do toggle-enable, update, restore and every `sync_to_app` for enabled skills.
  - `install_from_zip` deletes an existing **unregistered** SSOT dir with the same name
    (`if dest.exists() { let _ = fs::remove_dir_all(&dest); }`, :3123-3126). In Unified storage (`~/.agents/skills`)
    that dir belongs to another tool.
  - The user cannot even see the danger: once a managed skill `foo` exists, `scan_unmanaged` hides every dir named `foo`
    (`managed_dirs.contains`, :1751).
  - Scenario: the user keeps a hand-written `~/.claude/skills/foo` and installs repo skill `foo` for Codex only. The next
    cloud download or provider import runs `sync_to_app(Claude)`, which deletes the hand-written dir permanently.
- **Proposed solution**:
  1. Marker: every copy that `replace_dest_with_copy` materialises (SYNC-16's staged version) gets a hidden file
     `.cc-switch-copy` written into the staging dir before the swap, containing `compute_dir_hash(source)`. Always
     overwrite it (a copied SSOT dir may already contain a stale marker, e.g. after `import_from_apps` imported a marked
     copy). `compute_dir_hash` and skills.zip ignore dot-files, so hashes and archives are unaffected.
  2. `fn classify_app_entry(path: &Path, ssot_dir: &Path, ssot_skill_dir: &Path) -> AppEntry` with:
     - `Missing`;
     - `SsotLink`: a symlink into the SSOT (existing `is_symlink_to_ssot`);
     - `OtherLink`: any other symlink (removing it loses no data);
     - `OwnedCopy`: a real dir whose `compute_dir_hash` equals its marker's hash, or (no marker: legacy copies) equals
       `compute_dir_hash(ssot_skill_dir)`;
     - `Foreign`: anything else (an edited copy, a hand-written dir, a regular file, or a hash error).
  3. `fn backup_app_entry(skill: &InstalledSkill, path: &Path) -> Result<PathBuf>`: factor the body of
     `create_uninstall_backup` (:2857-2913) into `write_skill_backup(skill, source_path)` and call it with the app path,
     so `meta.json`'s `sourcePath` is the app path.
  4. Rules:
     - **App where the skill is disabled** (the `sync_to_app` disabled branch; the uninstall loop for apps not in
       `skill.apps`): remove `SsotLink` and `OwnedCopy` as today; leave `OtherLink` and `Foreign` untouched with a
       `warn!`. Such an entry is not ours.
     - **App where the skill is enabled** and the entry is about to be removed or replaced (the uninstall loop for enabled
       apps; `toggle_app` disable; the replace/remove arms of `sync_to_app_dir`): `SsotLink`/`OtherLink`/`OwnedCopy` as
       today; a `Foreign` entry is first backed up with `backup_app_entry`. If the backup fails, the entry is not touched:
       `toggle_app`, `install`, `install_from_zip` and `restore_from_backup` return the error (`toggle_app` before updating
       the DB); the uninstall loop and `sync_to_app` log a `warn!` and continue.
  5. `install_from_zip`: an existing unregistered SSOT dir with the same name is a conflict. Skip it with a `warn!`,
     exactly like the registered conflict at :3101-3112, instead of deleting it.
- **Acceptance criteria**:
  - Disabled app: a hand-written `~/.claude/skills/foo` (content differs from the SSOT, no marker), with managed `foo`
    enabled only for Codex, is byte-identical after `sync_to_app(Claude)` and after `uninstall(foo)`; no backup is
    created for it.
  - Enabled app: with the same hand-written dir, `toggle_app(foo, Claude, true)` (Copy mode and Auto mode) creates a new
    `skill-backups` entry whose `skill/` dir is byte-identical to the hand-written dir and whose `meta.json` `sourcePath`
    is the app path; the app dir then holds the SSOT copy (Copy mode: with a marker) or a symlink (Auto).
  - An edited Copy-mode copy (marker hash mismatch) is backed up before `toggle_app(.., false)` removes it, and before
    `uninstall` removes it from an enabled app.
  - An unmodified marked copy whose SSOT has since changed is replaced or removed without a backup.
  - When the backup cannot be written, `toggle_app` returns `Err`, the entry is untouched and the DB `apps` is unchanged.
  - Symlinks into the SSOT are removed as today (`sync_to_app_removes_disabled_and_orphaned_ssot_symlinks` passes).
  - `install_from_zip` with an unregistered same-named SSOT dir leaves it byte-identical and installs nothing for that
    name.
- **Test plan**:
  - `tests/skill_sync.rs` (test home, `lock_test_mutex`; switch the sync method to Copy through the public settings API
    where needed):
    - `sync_to_app_leaves_foreign_dir_of_disabled_skill`
    - `uninstall_leaves_foreign_dir_in_disabled_app`
    - `enable_backs_up_foreign_dir_before_replacing`
    - `toggle_disable_backs_up_edited_copy`
    - `unmodified_marked_copy_is_replaced_without_backup`
    - `install_from_zip_skips_unregistered_ssot_dir`
  - Unit tests in `services/skill.rs`: `classify_app_entry_cases` (all five variants, incl. a legacy copy without a
    marker), `copy_marker_is_rewritten`, `toggle_disable_keeps_entry_when_backup_fails`.
  - Run `cargo test --test skill_sync` and `cargo test --lib services::skill`.
- **Risks / compat**:
  - Legacy copies made before this change have no marker. They count as owned only when identical to the SSOT;
    otherwise, in an enabled app, they are backed up once and then carry a marker.
  - The marker file appears inside copied skill dirs; it is hidden and ignored by the hash and by skills.zip.
  - Copy mode: classification hashes each app copy on `sync_to_app` (one extra tree read per skill per app).
  - Backups count toward `SKILL_BACKUP_RETAIN_COUNT = 20` (:355). They are created only for foreign entries in enabled
    apps, which is rare after the first sync.
  - Recovery is a manual copy from `skill-backups/<id>/skill`. `restore_from_backup` refuses while the skill is installed
    (:1630-1641); after an uninstall, a restore re-registers the backed-up content under the managed skill's id.
  - Edits that touch only dot-files are not detected (the hash ignores them).
  - No command, DB or settings change.
- **Depends on**: SYNC-16
- **Review notes**:
  - Both skeptics confirmed every deletion path. They added `toggle_app` disable, which the proposal missed, and showed
    that the proposed "back up and delete everywhere" had two flaws:
    - the restore UI cannot restore such a backup while the skill is installed;
    - backing up and deleting the user's own same-named dir in an app where the managed skill is not even enabled still
      loses it after 20 rotations.
  - I adopted skeptic 2's rule: entries in apps where the skill is disabled are left in place unless they are provably
    ours. Back-up-then-act applies only where the skill is enabled for that app. I removed the claim that the existing
    restore UI recovers these backups.
  - I kept one M ticket. Both skeptics suggested splitting it; the combined design is one classification function used
    at five call sites. Implement it as two commits: (a) classification, disabled-app rules and `install_from_zip`;
    (b) marker and enabled-app backups.
  - Pitfalls:
    - classify before the SSOT dir is removed (uninstall), because legacy-copy detection compares with the SSOT hash;
    - `backup_app_entry` must back up the app path, not use `resolve_uninstall_backup_source` (which prefers the SSOT);
    - SYNC-23's "create only absent entries" never reaches these rules; SYNC-25's re-sync after migration goes through
      `sync_to_app` and is covered.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="sync-14"></a>

### SYNC-14: Make skills.zip building tolerant of symlinks (logical entry names, ancestor-chain cycle detection)
- **Origin**: backlog SYNC-14
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/services/webdav_sync/archive.rs
- **Problem**: `zip_dir_recursive` (`webdav_sync/archive.rs:354-440`) names each entry after the **canonicalized**
  target, not the walked path:
  ```rust
  let real_path = match fs::canonicalize(&path) {          // :376
      Ok(p) if p.starts_with(root) => p,
      Ok(_) => { /* outside root: skip */ continue; }
      Err(_) => path.clone(),                              // :385 dangling link
  };
  let rel = real_path.strip_prefix(root).or_else(|_| path.strip_prefix(root)) // :388-397
  ```
  - A file symlink to a sibling inside the root (`a/LICENSE -> ../b/LICENSE`) emits `b/LICENSE` twice: once while walking
    `a/`, once while walking `b/`. zip 2.4.2's `start_file` (:419) fails with "Duplicate filename"
    (`zip-2.4.2/src/write.rs:1048-1051`), so every upload (manual and auto) fails.
  - A dangling symlink falls back to the raw path (:385), and `File::open(&real_path)` (:426) then fails with `NotFound`.
    This also aborts the upload.
  - Each file is buffered whole: `file.read_to_end(&mut buf)` (:427-429).
  - These links come from Unified storage (`~/.agents/skills`, written by other tools) or manual edits; GitHub installs
    materialise links as copies. The global `visited` set (:38-40, `mark_visited_dir` :442-445) is unchanged since
    27ef8d7; the last phase did not fix any of this.
- **Proposed solution**:
  1. Extract `fn zip_dir_to(source: &Path, dest_zip: &Path) -> Result<(), AppError>`. `zip_skills_ssot` (:19-58) resolves
     the SSOT and delegates to it.
  2. Recurse with a **logical** relative prefix (`parent_rel/name`) and name every entry from it.
  3. `canonicalize` each entry:
     - `Err` (dangling) → `warn!` and skip;
     - outside the canonical root → `warn!` and skip (as today).
  4. Replace the global `visited` set with ancestor-chain detection:
     - keep a `Vec<PathBuf>` of the canonical dirs on the current recursion path;
     - skip (with `warn!`) a dir whose canonical path is already in the chain.

     A directory symlink to a sibling is followed and stored under the link's name. The real directory is still archived
     under its own name.
  5. Keep a `HashSet<String>` of emitted names, and skip duplicates (lossy-name collisions only).
  6. Stream file content with `std::io::copy(&mut file, writer)` instead of `read_to_end`.
- **Acceptance criteria**:
  - These trees zip successfully:
    - a file symlink to a sibling;
    - a dangling symlink;
    - `a/link -> ../b` (sorts before `b`);
    - a cycle `b/loop -> ..`.
  - The archive has all of `b/…`, a copy under `a/link/…`, and nothing under `loop/`.
  - Entries use logical paths.
  - Zipping the same tree twice gives identical bytes.
- **Test plan**:
  - `#[cfg(unix)]` tests in `archive.rs` using `std::os::unix::fs::symlink` on tempdirs, through `zip_dir_to`:
    - `zip_handles_file_symlink_without_duplicate_error`
    - `zip_skips_dangling_symlink`
    - `zip_keeps_real_dir_when_dir_symlink_sorts_first`
    - `zip_skips_symlink_cycle`
    - `zip_output_is_deterministic`
  - Run `cargo test --lib webdav_sync::archive`.
- **Risks / compat**:
  - Symlinked content is now named after the link path; restore treats both as plain files.
  - Link and target are both stored, so the archive can grow (it counts toward the limits SYNC-24 adds).
- **Depends on**: none
- **Prior review notes**:
  - Logical names combined with the existing **global** visited set would let `a/link -> ../b`, walked first, mark `b`
    visited. The real `b/` would then be missing from the archive and deleted on other devices at restore. That is why
    ancestor-chain detection is required, with a test for that ordering.
  - The failure is not silent: auto-sync persists `last_error` and emits an error event, but the user cannot act on it.
- **Review notes**:
  - Skeptic 1 confirmed every claim at 8e8ebd9 (skeptic 2 did not review this item). How often in-root sibling links
    occur is unproven, but when one exists every upload fails, so P2/S stands. No `zip_dir_recursive` test exists today
    (the archive tests cover restore only), so the `zip_dir_to` seam is valuable on its own; SYNC-24 and SYNC-32 reuse
    it for their tests.
  - Pitfall: compare canonical paths in the ancestor chain, but build names only from the logical prefix. Keep the
    `entries.sort_by_key(file_name)` ordering; determinism depends on it.
  - Land before SYNC-24 and SYNC-32 (same function).
- **Verdict**: ACCEPT

---

<a id="sync-28"></a>

### SYNC-28: Move skill archive extraction, copying and hashing off the async workers and the main thread
- **Origin**: new
- **Type**: perf
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/services/skill.rs, src-tauri/src/commands/skill.rs
- **Problem**:
  - The async skill paths do heavy synchronous file-system work directly on tokio worker threads; there is no
    `spawn_blocking` anywhere in `services/skill.rs` or `commands/skill.rs`:
    - `download_and_extract` (`services/skill.rs:2596-2641`) inflates the archive and runs `extract_zip_with_symlinks`
      inline (budget up to 512 MiB / 10 000 entries, :360-363);
    - `install` (:896-1108): `copy_dir_recursive` (:1029), `compute_dir_hash` and the app syncs inline;
    - `update_skill`: scan, backup, copy and hash (:1360-1400);
    - `check_updates`: `scan_dir_recursive` plus `compute_dir_hash` per skill (:1254, :1273);
    - `fetch_repo_skills`: the scan (:2283). `discover_available` (:2165-2193) `join_all`s these in one task, so N repo
      extractions and scans run one after another on the worker polling it.
  - This reduces the runtime's capacity while it runs (other workers can steal queued tasks, so it is not a full stall);
    it matters most on low-core machines that also run the local proxy.
  - Worse, several commands are **synchronous** Tauri commands, which run on the main thread and freeze the UI during
    extraction or copying: `install_skills_from_zip` (:328), `import_skills_from_apps` (:110), `uninstall_skill_unified`
    (:69), `restore_skill_backup` (:77), `toggle_skill_app` (:89, copies in Copy mode), and the legacy
    `uninstall_skill`/`uninstall_skill_for_app` (:266, :275). `migrate_skill_storage` (:162-167) is async but runs the
    synchronous `migrate_storage` (a full tree copy across file systems) inline on a worker.
  - The last phase moved the sync snapshot build/apply to the blocking pool (SYNC-15, `sync_protocol.rs:158`
    `run_blocking`), but not skills.
- **Proposed solution**:
  1. Add one helper in `services/skill.rs`:
     `async fn run_skill_blocking<T: Send + 'static>(f: impl FnOnce() -> anyhow::Result<T> + Send + 'static) -> anyhow::Result<T>`
     using `tauri::async_runtime::spawn_blocking` (as `sync_protocol::run_blocking` does), mapping `JoinError` to an
     error.
  2. `download_and_extract`: after the body is collected, run `ZipArchive::new` plus `extract_zip_with_symlinks` in the
     helper. The closure **owns** SYNC-16's temp-dir guard and returns it with the result. The 60 s `timeout` keeps
     wrapping `download_repo`, so it can now fire during extraction. The caller gets `DOWNLOAD_TIMEOUT` and drops the
     `JoinHandle`, and the closure finishes in the background. When it ends, its output (including the guard) is
     dropped, which removes the temp dir. Document this in a comment.
  3. Wrap the whole post-download section of `install`, `update_skill` (or SYNC-27's `apply_update_from_tree`) and
     `check_updates` (scan plus hash per group) in one closure each, including nested `sync_to_app_dir` copies.
     `scan_dir_recursive` becomes an associated fn, or takes owned data, so it does not borrow `&self`.
  4. `fetch_repo_skills`: run the scan in the helper.
  5. Commands: make `install_skills_from_zip`, `import_skills_from_apps`, `uninstall_skill_unified`,
     `restore_skill_backup`, `toggle_skill_app`, `uninstall_skill` and `uninstall_skill_for_app` `async` and run their
     service call in the helper. Wrap `migrate_skill_storage`'s `migrate_storage` call the same way. Command names,
     arguments and return types are unchanged (the frontend's `invoke` calls do not change).
- **Acceptance criteria**:
  - Explicit call-site list (reviewed in the PR): the extraction in `download_and_extract`, the post-download sections
    of `install`/`update_skill`/`check_updates`, the scan in `fetch_repo_skills`, and the 8 commands above all run
    inside `run_skill_blocking`.
  - A test proves the helper runs its closure on a different thread from the caller (pattern:
    `run_blocking_executes_on_a_different_thread`, `sync_protocol.rs:645`).
  - A test extracts an in-memory GitHub-style zip through the async path (no network) and gets the expected tree.
  - A test shows that dropping the outer future while the closure is still running leaves no temp dir once the closure
    finishes (closure blocked on a channel, outer future dropped, channel released, temp dir gone).
  - Existing skill tests pass; `cargo clippy --all-targets -- -D warnings` is clean.
- **Test plan**:
  - Unit tests in `services/skill.rs`:
    - `run_skill_blocking_uses_another_thread`
    - `extract_repo_archive_on_blocking_pool_produces_tree` (build the zip with `zip::ZipWriter`, as the existing test
      near :3787 does)
    - `dropped_extraction_future_still_cleans_temp_dir`
  - Run `cargo test --lib services::skill`, `cargo test --test skill_sync` and
    `cargo clippy --all-targets -- -D warnings`.
- **Risks / compat**:
  - Values moved into closures need owned `PathBuf`s and `Arc<Database>` clones (already `Send + Sync`).
  - Converting sync commands to async changes the thread they run on, not their API. Commands that take `State<'_, _>`
    must return `Result` (they already do).
  - A timed-out install now returns while extraction finishes in the background; the result is discarded and the temp
    dir removed.
- **Depends on**: SYNC-16 (the guard type is moved into the closures)
- **Review notes**:
  - Both skeptics corrected the proposal's claim that "the timeouts still wrap only the download": every caller wraps
    `download_repo`, which includes extraction, so after this change the timer can fire mid-extraction. Skeptic 2
    showed this would leak the `keep()`-ed temp dir. The closure now owns SYNC-16's guard, and a test covers the
    dropped-future case.
  - Skeptic 1 found the bigger issue the proposal missed: the synchronous commands run on the main thread and freeze the
    UI. They are now in scope (the conversion is mechanical, and the ticket stays M).
  - Skeptic 2: the `rg`-based acceptance criterion was not checkable. Replaced with an explicit call-site list and a
    thread-id test.
  - Toned down the "stalls proxy requests" claim (work stealing limits the effect).
  - Skeptic 1 suggested reusing `sync_protocol::run_blocking`. It returns `AppError`, while skill code uses `anyhow`, so
    add a small skill-local helper built on the same `tauri::async_runtime::spawn_blocking`.
  - FU-41 depends on this ticket: it adds the sync lock around the commands this ticket makes async.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="sync-33"></a>

### SYNC-33: Share the upload orchestration between WebDAV and S3 behind a remote-store trait, with fake-remote tests
- **Origin**: new
- **Type**: refactor
- **Priority**: P3
- **Effort**: M
- **Files**: src-tauri/src/services/sync_protocol.rs, src-tauri/src/services/webdav_sync.rs, src-tauri/src/services/s3_sync.rs
- **Problem**:
  - `services/webdav_sync.rs` and `s3_sync.rs` (389 lines each) implement the same upload flows, differing only in the
    transport calls:
    - `upload` (`webdav_sync.rs:59` / `s3_sync.rs:45`);
    - `upload_auto` (:87 / :68): snapshot, manifest GET, `decide_upload_from_remote_bytes`, then PUT or skip;
    - `put_snapshot` (:123 / :100): db, skills, manifest, ETag, persist.
  - The decision logic is unit-tested in `sync_protocol.rs` (`decide_upload` :696-781, artifact checks :970-1012), but
    no test drives the orchestration: manifest GET → decide → PUT order → persist.
  - **Risk**: a regression such as recording the manifest hash before the PUTs complete, or skipping the persist on the
    unchanged path, would ship unnoticed on one transport.
- **Proposed solution** (upload path only):
  1. In `sync_protocol.rs`, add a trait `RemoteStore` (static dispatch; async fn in traits is fine on the crate's
     rust-version 1.85) with:
     - `async fn prepare(&self) -> Result<()>` (WebDAV: ensure dirs; S3: no-op);
     - `async fn get(&self, name, max) -> Result<Option<(Vec<u8>, Option<String>)>>`;
     - `async fn put(&self, name, bytes, content_type) -> Result<()>`;
     - `async fn head_etag(&self, name) -> Result<Option<String>>`.
  2. Factor `assemble_snapshot(db_sql, skills_zip) -> LocalSnapshot` out of `build_local_snapshot`, so tests can build
     a snapshot from bytes without a DB export or SSOT.
  3. Implement once: `upload_with`, `upload_auto_with` and `put_snapshot_with`. They take the store, a pre-built
     `LocalSnapshot` (or a builder closure), `&WebDavSyncStatus`, and a `persist(manifest_hash, etag)` closure. The
     transport modules keep their public functions as thin wrappers (callers in `commands/*_sync.rs` and the auto-sync
     workers are unchanged).
  4. Downloads stay per transport for now. They differ in error-key prefixes (`webdav.sync.*` vs `s3.sync.*`), payloads
     (WebDAV's `sourceLayout`/`sourcePath`) and the WebDAV legacy-layout fallback.
  5. Add `#[cfg(test)] struct MemoryStore` (a `Mutex<HashMap<String, (Vec<u8>, String /*etag*/)>>`, with a
     failure-injection switch per name).
- **Acceptance criteria**:
  - Upload flows exist once; both transports call them; wire formats, layouts, request order and error keys are
    unchanged.
  - New `MemoryStore` tests:
    - upload, then `upload_auto` with no local change → `"unchanged"`, and the persist closure receives the remote hash;
    - another device writes a new manifest → `upload_auto` returns the `sync.remote_changed` error and PUTs nothing;
    - after the recorded hash matches the remote, `upload_auto` with a new snapshot proceeds;
    - a failing `put` of skills.zip → the manifest is not written and the persist closure is not called.
  - All existing sync tests pass and clippy is clean.
- **Test plan**:
  - In `sync_protocol.rs` tests:
    - `memory_store_upload_auto_unchanged_persists_hash`
    - `memory_store_upload_auto_blocks_on_remote_change`
    - `memory_store_upload_auto_proceeds_after_recorded_hash`
    - `memory_store_failed_put_keeps_manifest_and_status`
  - Run `cargo test --lib sync_protocol`, `cargo test --lib webdav_sync`, `cargo test --lib s3_sync` and
    `cargo clippy --all-targets -- -D warnings`.
- **Risks / compat**:
  - Refactor of the upload path; no wire, layout or settings change.
  - The lock stays at the entry points; nothing in the trait or the shared flows locks.
- **Depends on**: none (land before SYNC-26 if both are scheduled)
- **Review notes**:
  - Both skeptics confirmed the duplication and estimated the full proposal (uploads plus downloads, legacy fallback,
    error-key and payload hooks, end-to-end tests with a DB and SSOT) at L. I narrowed it to the upload path, as both
    suggested, which keeps it M.
  - Dropped the arbitrary "<200 lines" criterion.
  - Made the tests pure by factoring `assemble_snapshot`, so they need no test home or DB.
  - Corrected "untested end to end": the decision logic is tested; the orchestration is not.
  - Downloads can follow as a separate ticket once this pattern has settled.
  - Ordering: SYNC-26's skills.zip skip is then implemented once in `put_snapshot_with` and tested with `MemoryStore`.
    FU-45 (workers) is independent.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="sync-26"></a>

### SYNC-26: Cut auto-sync upload round trips: skip WebDAV directory checks when the manifest is reachable, and skip an unchanged skills.zip only after a remote ETag check
- **Origin**: new
- **Type**: perf
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/services/webdav_sync.rs, src-tauri/src/services/s3_sync.rs, src-tauri/src/services/sync_protocol.rs, src-tauri/src/settings.rs, src-tauri/src/commands/webdav_sync.rs, src-tauri/src/commands/s3_sync.rs, src/types.ts
- **Problem**: every auto-upload is triggered by any provider switch or edit (1 s debounce, `webdav_auto_sync.rs:15`,
  :43-56). Each one:
  - runs `ensure_remote_directories` before anything else (`webdav_sync.rs:95-97`). That sends one MKCOL per path
    segment, plus a PROPFIND when the server answers 405/409/3xx for an existing collection (`webdav.rs:160-221`). With
    the default 4-segment layout (`webdav_sync.rs:369-376`) that is **up to 8 requests** on every upload, although the
    directories exist after the first one;
  - on `Proceed`, PUTs all three artifacts (`put_snapshot`, `webdav_sync.rs:123-160`; `s3_sync.rs:100-134`).
    `skills.zip` is re-uploaded even when only `db.sql` changed, so a provider switch re-sends the whole skills archive
    (typically KB to a few MB; capped at 512 MiB).
  - Steady state today on WebDAV: ~13 HTTP requests plus a full skills.zip transfer per change.
- **Proposed solution**:
  1. **WebDAV directory check** (`upload_auto` only; manual `upload` and `check_connection` unchanged). New order:
     - build the snapshot (`run_blocking(build_local_snapshot)`);
     - GET the manifest;
     - `Ok(Some(_))` proves the collection exists, so skip `ensure_remote_directories`;
     - `Ok(None)` or `Err(_)`: run `ensure_remote_directories`, then GET the manifest again, and use that result (its
       error, if any, is returned as today). This keeps the reason for the comment at :93-95: some servers fail a GET
       below a missing collection with an error, not 404.
     No process-wide cache, so nothing can go stale.
  2. **skills.zip skip, guarded by remote proof** (both transports):
     - Add two fields to `WebDavSyncStatus` (`settings.rs:86-99`, shared by WebDAV and S3):
       `last_skills_zip_sha256: Option<String>` and `last_skills_zip_etag: Option<String>`, both
       `#[serde(default, skip_serializing_if = "Option::is_none")]`. Update every struct literal (`persist_sync_success`
       in both transports, `sync_protocol.rs:679`, `commands/webdav_sync.rs:333`, `commands/s3_sync.rs:328`) and the TS
       type in `src/types.ts`.
     - After a successful skills.zip PUT, HEAD skills.zip (`webdav::head_etag` / `s3::head_object`) and record both
       fields when the snapshot upload completes. When the skip is used, carry both fields forward. The `SkipUnchanged`
       path carries them forward too. A download clears them (the next upload is then a full one).
     - Pure helper in `sync_protocol.rs`:
       `fn can_skip_skills_zip(local_sha: &str, status: &WebDavSyncStatus, remote_etag: Option<&str>) -> bool`. It
       returns true only if `status.last_skills_zip_sha256 == Some(local_sha)`, `status.last_skills_zip_etag` is
       `Some`, and it equals `remote_etag`.
     - In `put_snapshot` (both transports, `upload_auto` path only): if the local skills.zip sha equals the recorded one,
       HEAD the remote skills.zip; skip the PUT when `can_skip_skills_zip` is true. A HEAD error or a missing ETag means
       no skip. `db.sql` and the manifest are always PUT; the manifest stays last.
  3. Steady state with unchanged skills (WebDAV): GET manifest, HEAD skills.zip, PUT db.sql, PUT manifest, HEAD manifest
     = 5 requests and no archive transfer.
- **Acceptance criteria**:
  - `can_skip_skills_zip` truth table: true only with matching sha **and** a recorded ETag equal to the remote one;
    false when the remote ETag differs (another device's partial upload replaced the bytes), is absent, or the HEAD
    failed, and when the local sha differs or nothing is recorded.
  - A status JSON without the new fields deserializes (old settings files), and a status with them round-trips.
  - After a download, both fields are cleared.
  - `upload_auto` on WebDAV with a reachable manifest sends no MKCOL/PROPFIND (tested through the pure decision
    helper, e.g. `needs_directory_check(&manifest_get_result)`, or with SYNC-33's memory store if it landed).
  - Manual uploads still send everything. Existing sync tests pass.
- **Test plan**:
  - Unit tests in `sync_protocol.rs`:
    - `can_skip_skills_zip_truth_table`
    - `status_without_skills_zip_fields_deserializes`
  - Unit tests in `webdav_sync.rs`: `directory_check_skipped_when_manifest_found`,
    `directory_check_runs_on_missing_or_failed_manifest`.
  - If SYNC-33 landed: `MemoryStore` tests `unchanged_skills_zip_is_not_put` and
    `skills_zip_put_when_remote_etag_changed`.
  - Run `cargo test --lib sync_protocol`, `cargo test --lib webdav_sync` and `cargo test --lib s3_sync`.
- **Risks / compat**:
  - Settings gain two optional status fields (additive; older builds ignore them).
  - The skip relies on the server changing the ETag when the object's bytes change. S3 ETags are content MD5s; WebDAV
    servers derive them from content or mtime. With no ETag, nothing is skipped.
  - One extra HEAD when skills.zip did change (to record its ETag).
  - The remote format is unchanged.
- **Depends on**: none (if SYNC-33 is scheduled, land it first and implement this once in the shared orchestration)
- **Review notes**:
  - Skeptic 1 found a correctness hole in the proposed skip (compare the local sha with the remote manifest and require
    `last_error.is_none()`). Device B can PUT a new `skills.zip` and fail before its manifest PUT. A then sees the old
    manifest, skips `skills.zip`, and publishes a manifest pointing at bytes that are no longer there, so every download
    fails `verify_artifact`. Today's full re-upload heals that; the proposal would not.
    The skip now requires a HEAD whose ETag matches the one this device recorded after its own successful PUT.
  - Skeptic 2 showed that the proposed directory cache's "invalidate on PUT 404/409" is not implementable: `put_bytes`
    maps every non-2xx to a localized error and drops the status (`webdav.rs:369-401`). I replaced the cache with
    skeptic 1's stateless rule (skip the directory check when the manifest GET succeeds).
  - Effort raised from S to M (two transports, a status-field addition, both mechanisms). The 512 MiB claim was toned
    down: the request count is the measurable win.
  - Implementer pitfalls:
    - `persist_sync_success` rebuilds the whole status struct (`webdav_sync.rs:245-259`), so the new fields must be
      passed in explicitly; otherwise every success clears them and the skip never fires;
    - record the ETag only after the manifest PUT succeeded (a failed upload must not record a skills.zip ETag).
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-10"></a>

### FU-10: Show one readable, localized toast per auto-sync failure episode instead of one per local change
- **Origin**: follow-up FU-10
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src/App.tsx, src/hooks/useAutoSyncStatusToasts.ts (new), src-tauri/src/services/webdav_auto_sync.rs, src-tauri/src/services/s3_auto_sync.rs, src-tauri/src/error.rs, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/hooks/useAutoSyncStatusToasts.test.tsx (new)
- **Problem**:
  - `src/App.tsx:411-441`: the `webdav-sync-status-updated` / `s3-sync-status-updated` listeners call
    `toast.error(t("settings.webdavSync.autoSyncFailedToast", {error}))` (:420, :436) for every `source:"auto",
    status:"error"` event, with no toast id and no dedupe. The default duration is 2000 ms
    (`src/components/ui/sonner.tsx:17`).
  - Every change to a tracked table runs `upload_auto` after the 1 s debounce (`webdav_auto_sync.rs:15`) and emits the
    error string. Tracked tables (`should_trigger_for_table` :43-56) are providers, MCP, prompts, skills, settings and
    proxy_config. The payload carries only `source`/`status`/`error`, with no code (`emit_auto_sync_status_updated`
    :88-104, the same in `s3_auto_sync.rs`).
  - Once another device uploads, `decide_upload` (`sync_protocol.rs:259-278`) returns `RemoteChanged` until a manual
    download or upload. `remote_changed_error` (:305-315) is an `AppError::Localized` rendered as `"{zh} ({en})"`
    (`error.rs:49-54`), so each toast holds two long paragraphs and disappears after 2 s.
  - Only the two auto workers emit these events (`webdav_auto_sync.rs:101`, `s3_auto_sync.rs:101`); manual sync does not.
  - Result: in a two-device setup, every provider switch or edit on the blocked device shows another unreadable red
    toast.
- **Proposed solution**:
  1. Backend:
     - add `AppError::localized_key(&self) -> Option<&'static str>`;
     - build the auto status payload in a pure `fn auto_status_payload(status: &str, error: Option<&AppError>) -> Value`
       that adds `errorCode` (the localized key, when there is one), used by both workers. If FU-45 has landed, make the
       change once in the shared worker.
  2. Frontend: move the auto-error handling of both listeners into `useAutoSyncStatusToasts({ onOpenSyncSettings })`
     (or into FEARCH-18's `useAppEventBridges` if that has landed):
     - stable toast ids `webdav-auto-sync-error` / `s3-auto-sync-error`;
     - per transport, remember the last shown error key (the `errorCode`, or the text when there is no code) and the time
       it was shown. Suppress an identical error until either an auto `status:"success"` event arrives for that transport
       or 10 minutes have passed since it was shown;
     - the shown toast gets `duration: 10000` and `closeButton`.
  3. For `errorCode === "sync.remote_changed"`, show new keys `settings.webdavSync.remoteChangedToast` /
     `settings.s3Sync.remoteChangedToast` ("Another device updated the cloud copy. Download it first, or upload manually
     to overwrite it."), with an action that opens Settings on the Advanced tab, where Cloud Sync lives
     (`setSettingsDefaultTab("advanced")` + `setCurrentView("settings")`, passed in as `onOpenSyncSettings`).
  4. The `["settings"]` invalidation the listeners do today stays for every event.
- **Acceptance criteria**:
  - Three identical auto error events produce one `toast.error` call.
  - After an auto success event for that transport, the same error shows again.
  - The same error shows again once 10 minutes have passed (fake timers).
  - A different code replaces the toast under the same id.
  - This holds for WebDAV and S3 independently.
  - The remote-changed text comes from the new keys, which exist in all 4 locales; clicking the action calls
    `onOpenSyncSettings`.
  - The Rust payload for `remote_changed_error(..)` contains `"errorCode":"sync.remote_changed"`; a non-localized error
    has no `errorCode`.
- **Test plan**:
  - `tests/hooks/useAutoSyncStatusToasts.test.tsx`: drive events with `emitTauriEvent` (`tests/msw/tauriMocks.ts:41`) and
    mock `sonner`. Cases: `dedupes_repeated_auto_errors`, `success_resets_episode`, `reshows_after_ten_minutes`,
    `different_code_replaces_toast`, `remote_changed_uses_localized_key_and_action`, `transports_are_independent`.
  - Rust unit tests `auto_status_payload_includes_error_code` and `auto_status_payload_without_code` (in the worker
    module, or the shared one after FU-45).
  - Run `pnpm typecheck`, `pnpm test:unit` and `cargo test --lib auto_sync`.
- **Risks / compat**:
  - The event payload gains an additive field.
  - Repeated identical errors are hidden for up to 10 minutes; `last_error` in settings still records each one, and the
    Cloud Sync panel shows it.
- **Depends on**: none (if FU-45 is in the same batch, land FU-45 first; follow FEARCH-18 if it has moved the listeners)
- **Prior review notes**:
  - Status is stored in settings.json, not the DB, so the auto-sync worker does not feed itself; the repeats come from
    the user's own edits.
  - FEARCH-18 moves these listeners unchanged. It is not a duplicate: put the dedupe wherever the listeners end up.
- **Review notes**:
  - Skeptic 1 confirmed the problem and found that "reset on a manual status event" cannot work: manual sync emits no
    such event. A success-only reset would hide a second remote-changed episode that starts after a manual download
    (the next auto upload fails with the same code before any success). I replaced it with "reset on auto success, or
    after 10 minutes". This needs no plumbing from the manual sync mutations.
  - The action opens the Advanced tab: Cloud Sync is an accordion item there (`SettingsPage.tsx:431-450`). Expanding
    the accordion automatically is out of scope.
  - Do not change the `["settings"]` invalidation semantics: FEARCH-18's notes warn against extra refetches.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-11"></a>

### FU-11: Re-check env conflicts after a failed delete, prune the selection, and localize the stale-line error
- **Origin**: follow-up FU-11
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src/components/env/EnvWarningBanner.tsx, src/hooks/useEnvConflicts.ts (new), src/App.tsx, src-tauri/src/services/env_manager.rs, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/EnvWarningBanner.test.tsx (new), tests/hooks/useEnvConflicts.test.tsx (new)
- **Problem**:
  - `EnvWarningBanner.tsx:61-96`: `onDeleted()` (:87), which makes App re-check, runs only on success. The catch
    (:88-94) only toasts `String(error)` and keeps the stale conflicts and selection. There is no re-check control.
  - App re-checks only in `onDeleted` (`App.tsx:1151-1166`) and at startup (:501-522). The app-switch check (:570-600)
    appends by `varName:sourcePath`, where `sourcePath` includes the line number, so a moved line is added again and the
    stale one never goes away. `onDeleted` hides the banner when the list becomes empty and nothing ever shows it
    again except the startup and app-switch checks.
  - `remove_lines` (`env_manager.rs:169-210`) fails the whole call with Chinese-only text:
    `"第 {line_no} 行不存在，文件已被修改"` (:177) and `"第 {line_no} 行已发生变化，不再是 {name} 的赋值"` (:184).
    `plan_file_deletions` wraps it as `format!("{e}（{}），请重新检测环境变量后再试", path)` (:128), but the UI offers no
    way to re-check.
  - Result: after the user edits `~/.zshrc` by hand, every delete fails until the app restarts.
- **Proposed solution**:
  1. Extract the env-conflict state from App into `useEnvConflicts()` returning `{ conflicts, showBanner, refresh,
     dismiss }`:
     - startup check and app-switch merge move in unchanged;
     - `refresh()` calls `checkAllEnvConflicts()`, **replaces** the list, and sets
       `showBanner = list.length > 0 && sessionStorage "env_banner_dismissed" is not set`;
     - `dismiss()` keeps today's session flag.
     App renders the banner from the hook and passes `onRefresh={refresh}`.
  2. Banner: rename `onDeleted` → `onRefresh` and call it in the success **and** the catch branch. Prune
     `selectedConflicts` to keys that still exist in an effect on `conflicts`.
  3. Stale-line marker: `remove_lines` stays unchanged. In `plan_file_deletions` (:126-129), map its error to an
     unwrapped JSON string `{"code":"ENV_CONFLICT_STALE","context":{"path":"…"}}` (same shape as the skill errors) instead
     of the Chinese wrapper. The command passes the string through unchanged (`commands/env.rs:14-16`).
  4. Frontend: a small `parseEnvError(error)` maps `ENV_CONFLICT_STALE` to new key `env.error.staleConflict` ("The shell
     file changed since the last check. The list has been refreshed; review it and try again."). Other errors keep
     today's toast.
- **Acceptance criteria**:
  - `deleteEnvVars` rejects with the marker once, then `checkAllEnvConflicts` returns a changed list:
    - the refresh runs once;
    - the refreshed list is shown;
    - the selection holds no stale keys;
    - a second delete succeeds.
  - After a successful delete that leaves no conflicts, the banner hides; a later `refresh()` that finds conflicts shows
    it again unless the session dismissal flag is set.
  - The English toast for a stale-line error contains the new text and no Chinese.
  - Rust: the stale case of `plan_file_deletions` returns the JSON marker with the path; `remove_lines_rejects_changed_line`
    (:572) still passes, and the file stays byte-identical.
- **Test plan**:
  - `tests/components/EnvWarningBanner.test.tsx` (mock `@/lib/api/env` and `sonner`; a small stateful wrapper that owns
    `conflicts` and implements `onRefresh`, because the banner receives conflicts as props):
    - `refreshes_after_failed_delete`
    - `prunes_selection_after_refresh`
    - `maps_stale_conflict_code_to_localized_text`
  - `tests/hooks/useEnvConflicts.test.tsx`: `refresh_replaces_list_and_reshows_banner`, `refresh_respects_session_dismissal`.
  - Rust: `plan_file_deletions_stale_line_returns_code` in `env_manager.rs` (unix test module).
  - Run `pnpm typecheck`, `pnpm test:unit` and `cargo test --lib env_manager`.
- **Risks / compat**:
  - The error string changes only for the two stale cases; no other caller parses it.
  - The app-switch merge keeps today's append semantics; any stale entry it adds disappears at the next `refresh()`.
  - SYNC-29 builds on `onRefresh` and the re-show logic; land FU-11 first.
- **Depends on**: none
- **Prior review notes**:
  - SYNC-06's Risks assumed "the user re-runs the check", which the UI does not allow.
  - FEARCH-18 moves the env checks into `useStartupNotices`. The refresh must follow them wherever they live.
- **Review notes**:
  - Skeptic 1 found that a JSON marker created inside `remove_lines` would be wrapped by `format!("{e}（path）…")`
    (:128) and no longer parse. I moved the marker to `plan_file_deletions` and left `remove_lines` untouched.
  - Skeptic 1 also noted that the component test needs a stateful wrapper. Both skeptics found (under SYNC-29) that
    App never re-shows a hidden banner. I put the re-show into this ticket's `refresh()`, so SYNC-29 can rely on it, and
    extracted the state into `useEnvConflicts` to make it testable with `renderHook`.
  - I dropped the optional "replace entries on app switch" step: `refresh()` already replaces the whole list.
  - FEARCH-18 (FEARCH lane, P3) plans to move the env checks into `useStartupNotices`. If FU-11 lands first, FEARCH-18
    must call `useEnvConflicts` instead of re-implementing the checks; the FEARCH editor should note this.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="sync-29"></a>

### SYNC-29: Offer Undo after deleting conflicting environment variables
- **Origin**: new
- **Type**: feature
- **Priority**: P2
- **Effort**: S
- **Files**: src/components/env/EnvWarningBanner.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/EnvWarningBanner.test.tsx
- **Problem**:
  - The confirm dialog promises: "A backup will be created automatically before deletion. You can restore it later."
    (`en.json`, `env.confirm.backupNotice`).
  - The backend supports this: the Tauri command `restore_env_backup` (`commands/env.rs:20`, registered in `lib.rs`)
    calls `env_manager::restore_from_backup` (`services/env_manager.rs:398`), which validates the path and re-appends the
    removed lines. `src/lib/api/env.ts:34` exports `restoreEnvBackup(backupPath)`.
  - But no component calls it. After a delete, the success toast only shows the backup path, for 5 s
    (`EnvWarningBanner.tsx:77-84`).
  - To restore, the user must find and hand-edit the JSON backup, although env deletes edit shell rc files, which users
    fear to break.
- **Proposed solution**:
  1. In `handleDelete`, pass an `action` to the success toast:
     `{ label: t("env.delete.undo"), onClick: () => void handleUndo(backupInfo.backupPath) }`, with `duration: 15000`
     and `closeButton: true`.
  2. `handleUndo(path)` must not touch banner-local state (the toast outlives the banner, which unmounts when no
     conflicts remain):
     - a single-use guard (a closure-local flag), so a second click does nothing (restore is not idempotent: it appends);
     - `await restoreEnvBackup(path)`;
     - `toast.success(t("env.restore.success"))`;
     - call FU-11's App-level refresh (`onRefresh`, backed by `useEnvConflicts.refresh`). It replaces the conflict list
       and shows the banner again when the list is non-empty and the user has not dismissed it this session;
     - on error: `toast.error(t("env.restore.error"), { description: String(e) })`.
  3. New keys `env.delete.undo` ("Undo"), `env.restore.success` ("Environment variables restored. Restart the terminal for
     changes to take effect.") and `env.restore.error` ("Failed to restore environment variables") in en/zh/zh-TW/ja.
- **Acceptance criteria**:
  - After a successful delete, the toast has an "Undo" action. Clicking it calls `restoreEnvBackup` with the returned
    `backupPath` once, then shows the restore success toast and calls the refresh callback.
  - A second click does not call `restoreEnvBackup` again.
  - A failing restore shows the error toast.
  - After "select all → delete → Undo", the banner is visible again with the restored conflicts (covered by FU-11's
    hook test with a mocked refresh result, or by an App-level test if FU-11 added one).
  - The keys exist in all 4 locales (localeParity passes).
- **Test plan**:
  - `tests/components/EnvWarningBanner.test.tsx` (created by FU-11): mock `@/lib/api/env` and `sonner`, and capture the
    `action` passed to `toast.success`. Cases:
    - `delete_success_toast_offers_undo`
    - `undo_calls_restore_and_refreshes`
    - `undo_failure_shows_error`
    - `undo_is_single_use`
  - Run `pnpm test:unit` and `pnpm typecheck`.
- **Risks / compat**:
  - Restore appends the lines back at the end of each file (`restore_conflicts`): the content returns, but not at the
    original position. The success text does not claim otherwise.
  - Windows: `restore_single_env` writes REG_SZ, so an original REG_EXPAND_SZ value changes type (pre-existing
    limitation, not fixed here).
  - Frontend only.
- **Depends on**: FU-11
- **Review notes**:
  - Both skeptics found the same blocker: App's `onDeleted` hides the banner with `setShowEnvBanner(false)` when no
    conflicts remain and never shows it again (`App.tsx:1144-1166`). So "call the refresh callback so conflicts
    re-appear" could not work after deleting everything.
  - FU-11 (final version) now owns a `useEnvConflicts` hook whose refresh derives visibility from the list and the
    session dismissal. This ticket therefore depends on FU-11 hard (it was "coordinate") and calls that refresh.
  - Added the single-use guard and test (skeptic 2) and the Windows note.
  - FEARCH-18 must keep the hook's refresh wherever it moves the App side effects.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-42"></a>

### FU-42: Do not fail SQL export, SQL import or sync download when the file system rejects chmod
- **Origin**: follow-up FU-42
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/config.rs, src-tauri/src/database/backup.rs
- **Problem**:
  - `export_sql` (`database/backup.rs:135-149`) writes the user-chosen target with `config::OWNER_ONLY_FILE` =
    `FileMode::Force(0o600)` (`config.rs:324-327`). `chmod_failure_is_fatal` (:556-561) returns true for every `Force(_)`,
    so the write fails when the final chmod fails. On Linux FUSE mounts that reject chmod (GVFS SMB/MTP mounts offered by
    the GTK file chooser, vfat/SMB mounts) "Export SQL" therefore fails, although it worked before SYNC-18 (ca6a792 used
    plain `atomic_write`).
  - `backup_database_file_protecting` (:452-485) creates the backups dir with `create_private_dir_all` (:466;
    `config.rs:361-364`), which makes a failed chmod fatal. It runs before **every SQL import**
    (`import_sql_string_inner` :185), which covers manual import and the sync-download apply (`apply_snapshot` →
    `import_sql_string_for_sync`), and in the periodic backup (:388, :411). `Database::init` deliberately restricts the
    data dir only best-effort and skips it for a user-chosen config-dir override (`database/mod.rs:112-120`). A user whose
    override dir is on a chmod-less file system therefore cannot import or download a sync at all.
- **Proposed solution**:
  1. Add `FileMode::PreferPrivate(u32)`:
     - the temp file is still created 0600 (`temp_create_mode` :529);
     - the final chmod is attempted; a failure logs a warning;
     - `chmod_failure_is_fatal` returns false for it.
  2. Use it in `export_sql`. Keep `OWNER_ONLY_FILE` (fatal) for files inside the app config dir.
  3. Backups dir: extract `fn ensure_backup_dir(dir: &Path, strict: bool) -> Result<(), AppError>`. `strict = true`
     (default config dir) keeps `create_private_dir_all` (fatal); `strict = false` (a config-dir override is set,
     `get_app_config_dir_override().is_some()`) creates the dir and restricts it best-effort with a warning, mirroring
     `Database::init`. The backup file itself is created with `OpenOptions::mode(0o600)` (:509-516), which needs no chmod
     and stays unchanged.
- **Acceptance criteria**:
  - Under `config::with_failing_final_chmod` (:573), `export_sql` succeeds and writes the full dump, both to a new path
    and over an existing 0644 file.
  - The policy table test `chmod_failure_is_fatal_only_for_requested_private_modes` (:1164) gains a non-fatal row for
    `PreferPrivate`.
  - `ensure_backup_dir(dir, false)` succeeds when the directory chmod fails (simulated); `ensure_backup_dir(dir, true)`
    still fails.
  - These tests still pass: `export_sql_is_owner_only_even_when_overwriting` (`backup.rs:1523`),
    `backup_file_and_dir_are_owner_only` (:1495), `failed_chmod_still_fails_newfile_creation_and_force_writes`
    (`config.rs:1199-1210`), `create_private_dir_all_is_0700_and_tightens_existing_dir` (:1272).
- **Test plan**:
  - `backup.rs`: `export_sql_succeeds_when_final_chmod_fails`, `backup_dir_chmod_failure_is_not_fatal_for_override`,
    `backup_dir_chmod_failure_is_fatal_by_default`.
  - For the directory case add a separate test-only hook (e.g. `with_failing_dir_chmod`) in `config.rs`'s
    `set_unix_mode`; do not reuse `FAIL_FINAL_CHMOD`, which existing tests rely on.
  - Run `cargo test --lib database::backup` and `cargo test --lib config`.
- **Risks / compat**:
  - An export onto a chmod-less file system may stay world-readable; this is logged.
  - Backups in an override dir on such a file system keep the file system's permissions; logged.
  - Secret files that cc-switch owns in the default dir stay fatal.
- **Depends on**: none
- **Prior review notes**:
  - AUDIT-CONFIG 2e4004c deliberately kept `Force` fatal for app-owned secrets; this ticket must not weaken that.
  - The backups-dir 0700 requirement comes from the SYNC-18 ticket.
- **Review notes**:
  - Both skeptics confirmed the export regression. Skeptic 2 showed that the fatal backups-dir chmod also blocks every
    SQL import and every sync-download apply for users whose config-dir override sits on such a file system. That is
    worse than the export case, so I made step 3 required (scoped to the override case, like `Database::init`) and
    raised the priority to P2.
  - GVFS ENOTSUP behaviour cannot be reproduced here; the simulated-chmod hooks cover the logic.
  - File ownership: `config.rs`/`backup.rs` are CONFIG/DATA files carried in the SYNC pool. Batch this with DATA work
    (DATA-21/23/33, FU-18 edit `backup.rs`).
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="sync-13"></a>

### SYNC-13: Batch Claude/Gemini MCP projection into one read-modify-write per file, preserving order and unmanaged entries
- **Origin**: backlog SYNC-13
- **Type**: perf
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/services/mcp.rs, src-tauri/src/claude_mcp.rs, src-tauri/src/mcp/claude.rs, src-tauri/src/gemini_mcp.rs, src-tauri/src/mcp/gemini.rs
- **Problem**:
  - `project_servers_to_app` (`services/mcp.rs:230-248`) handles one server at a time:
    `for server in servers.values() { if server.apps.is_enabled_for(app) { Self::sync_server_to_app(..)? } else { Self::remove_server_from_app(..)? } }`.
    - For Claude, every call is a full read, parse and atomic rewrite of `~/.claude.json` (`mcp/claude.rs:116-149` →
      `claude_mcp::read_mcp_servers_map` :327-341 / `set_mcp_servers_map` :345-404). `~/.claude.json` also holds Claude
      Code's per-project state and is often several MB, and Claude Code writes it concurrently, so every extra rewrite is
      I/O and widens the lost-update window.
    - Gemini does the same with `settings.json` (`mcp/gemini.rs:113-144` → `gemini_mcp::set_mcp_servers_map` :76-167).
    - N servers therefore mean N rewrites, and a removal rewrites the file even when the id is absent.
  - Callers that project Claude/Gemini: provider save (`services/provider/mod.rs:2498`), provider switch (:2888),
    `provider/live.rs:1378` (`sync_enabled_for_app`) and `live.rs:1475` (`sync_all_enabled`, run by
    `sync_current_to_live` after every config import and cloud download, `commands/sync_support.rs:14`). (`mod.rs:102`
    is the unified-session toggle and projects Codex only.)
  - Key order is lost: `read_mcp_servers_map() -> Result<std::collections::HashMap<String, Value>, _>`
    (`claude_mcp.rs:327`, same in `gemini_mcp.rs`) goes through a `HashMap`, although `serde_json` has `preserve_order`
    (`Cargo.toml:27`).
  - Every write re-transforms **every** entry, including servers CC Switch does not manage:
    - Gemini: `let final_timeout = startup_ms.max(tool_ms); obj.insert("timeout".to_string(), ...)`
      (`gemini_mcp.rs:152-153`), defaults 10 000 / 60 000 (:131-132). A user's `"timeout": 30000` becomes 60000 on every
      projection, for unmanaged entries **and** managed specs that carry only `timeout`.
    - Claude on Windows: `wrap_command_for_windows(&mut obj)` runs on all entries (`claude_mcp.rs:387-390`).
    - A single non-object entry anywhere aborts the write:
      `return Err(AppError::McpValidation(.. "不是对象"))` (`claude_mcp.rs:363-369`, same in Gemini).
- **Proposed solution**:
  1. Turn the per-entry transforms into pure functions, keeping today's output for managed entries:
     - `claude_mcp::to_live_entry(id: &str, spec: &Value, is_wsl: bool) -> Result<Value, AppError>` (unwrap `server`,
       strip UI fields, Windows wrap);
     - `gemini_mcp::to_live_entry(id: &str, spec: &Value) -> Result<Value, AppError>` (`httpUrl`, strip `type`/UI fields,
       timeout conversion). Exception: a spec with an explicit `timeout` and none of
       `startup_timeout_sec`/`startup_timeout_ms`/`tool_timeout_sec`/`tool_timeout_ms` keeps its `timeout`.
  2. Add `claude_mcp::apply_mcp_changes(upserts: &[(String, Value)], removals: &[String]) -> Result<bool, AppError>` and
     the same in `gemini_mcp`:
     1. read the root once (missing file → `{}`), using the module's existing read helper;
     2. take `root["mcpServers"]` as a `serde_json::Map` in place (create it if absent);
     3. for each upsert, insert `to_live_entry(spec)` only if it differs from the current value (existing keys keep their
        position; new keys are appended);
     4. remove the ids in `removals` that are present;
     5. write only if something changed, through the module's existing write helper, and return whether it wrote.

     Unmanaged entries are never read through `to_live_entry` and never rewritten.
  3. `project_servers_to_app` collects upserts and removals and makes one `apply_mcp_changes` call for Claude and one for
     Gemini, respecting `should_sync_claude_mcp`/`should_sync_gemini_mcp`.
     - `sync_single_server_to_*` and `remove_server_from_*` become one-element wrappers and keep their signatures
       (re-exported from `lib.rs:51-56`).
     - `read_mcp_servers_map`/`set_mcp_servers_map` stay for their other callers (import paths); they are no longer on the
       projection path.
     - Codex, OpenCode, Hermes and Grok Build stay on the per-server path.
  4. Add a `#[cfg(test)] static WRITES: AtomicUsize` counter in each module, incremented on real writes.
- **Acceptance criteria**:
  - `McpService::sync_enabled_for_app(Claude)` with 10 servers (5 enabled, 5 disabled, 2 of the disabled ones present in
    the file) writes `~/.claude.json` exactly once; a second run performs 0 writes (lib unit test, counter).
  - Existing `mcpServers` key order is preserved, and new ids are appended.
  - A Gemini `settings.json` with an unmanaged `"timeout": 30000` entry keeps 30000.
  - A managed Gemini spec with only `timeout: 30000` projects as 30000.
  - An unmanaged non-object entry no longer makes projection fail and is left as is.
  - All `tests/mcp_commands.rs` tests pass unchanged.
- **Test plan**:
  - `claude_mcp.rs` unit tests (`#[serial]`, a temp `CC_SWITCH_TEST_HOME`; use DEVEX-28's shared `TempHome` if it has
    landed):
    - `apply_changes_preserves_key_order`
    - `apply_changes_noop_does_not_write` (counter stays 0)
    - `apply_changes_ignores_unmanaged_non_object_entry`
    - `apply_changes_removing_absent_id_does_not_write`
  - `gemini_mcp.rs`:
    - `gemini_apply_changes_preserves_unmanaged_timeout`
    - `gemini_apply_changes_keeps_explicit_managed_timeout`
    - `gemini_apply_changes_converts_managed_entry` (http → `httpUrl`, `startup_timeout_sec` → `timeout`)
  - `services/mcp.rs` unit test (AppState over `Database::memory()`, `~/.claude/` pre-created):
    `project_servers_writes_claude_json_once`.
  - Run `cargo test --lib claude_mcp`, `cargo test --lib gemini_mcp`, `cargo test --lib services::mcp` and
    `cargo test --test mcp_commands`.
- **Risks / compat**: deliberate, changelog-worthy behaviour changes:
  - Unmanaged Gemini entries keep their own `timeout`, and so do managed timeout-only specs.
  - Unmanaged Claude entries are no longer `cmd /c`-wrapped on Windows (users who relied on CC Switch to "fix"
    hand-added `npx` entries lose that).
  - Non-object unmanaged entries no longer abort projection.
  - Key order becomes stable.

  Other managed output is unchanged.
- **Depends on**: none (order: CONFIG FU-12 → CONFIG-32 → SYNC-13 when they are scheduled together)
- **Prior review notes**:
  - The no-op skip must compare **post-transform** values; otherwise Gemini and Windows entries always look changed.
  - Codex TOML batching stays out of scope to keep this M.
  - The earlier "output identical" claim was wrong: today's writes re-transform unmanaged entries. The changes are listed
    above.
- **Review notes**:
  - Both skeptics confirmed every claim. Skeptic 1 found that the planned
    `tests/mcp_commands.rs::sync_enabled_for_app_writes_claude_json_once` cannot read a `#[cfg(test)]` counter:
    integration tests link the library built without `cfg(test)`, and the `test-hooks` feature (`Cargo.toml:21`) is
    not enabled by the CI `cargo test`. I moved the write-count assertions into lib unit tests (`services/mcp.rs`,
    `claude_mcp.rs`, `gemini_mcp.rs`). The integration suite only has to stay green.
  - I corrected the caller list: `provider/mod.rs:102` is the unified-session toggle and projects Codex only.
  - Implementer pitfalls:
    - CONFIG FU-12 makes the Gemini read path JSONC/BOM-tolerant and backs up a commented `settings.json` before
      rewriting it. CONFIG-32 routes Gemini writes through `write_gemini_settings` (no key sorting). Whichever of these
      has landed, `apply_mcp_changes` must use the same read and write helpers. Do not add a third JSON path.
    - Windows wrapping and UI-field stripping apply only to managed upserts. Compare the transformed managed value with
      the current file value to decide "changed".
    - FEAT-14 (bulk JSON import) still upserts per server through `upsert_server`. It benefits automatically and needs
      no change here.
- **Verdict**: ACCEPT_WITH_CHANGES

---
