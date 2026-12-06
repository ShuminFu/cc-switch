# CONFIG — Provider/config management & live config writers

Reviewed tickets selected for the next phase. Each ticket was drafted by an area auditor, then checked by two independent adversarial skeptics against the code at commit `c06bf59`, then ruled on and amended by a design reviewer. **Review notes** override the original proposal wherever they disagree.

| Ticket | Batch | Type | Priority | Effort | Title |
|---|---|---|---|---|---|
| [CONFIG-01](#config-01) | B06 (wave 1) | fix | P0 | S | Stop wiping ~/.gemini/settings.json when it cannot be parsed |
| [CONFIG-02](#config-02) | B05 (wave 1) | fix | P0 | M | Make ~/.cc-switch/settings.json writes atomic and loading lenient |
| [CONFIG-03](#config-03) | B05 (wave 1) | fix | P1 | S | Stop save_settings from overwriting backend-owned current-provider state |
| [CONFIG-04](#config-04) | B06 (wave 1) | fix | P1 | M | Merge snippet arrays into provider arrays instead of replacing them (fix lost provider array entries) |
| [CONFIG-05](#config-05) | B06 (wave 1) | fix | P1 | S | Preserve unknown OpenCode provider keys through live writes and the startup import |
| [CONFIG-06](#config-06) | B06 (wave 1) | fix | P1 | S | Make sync_current_to_live best-effort per app (one broken app must not skip the rest) |
| [CONFIG-07](#config-07) | B05 (wave 1) | fix | P1 | M | Harden atomic_write (temp mode, fsync, temp cleanup, symlinks, Windows replace) |
| [CONFIG-08](#config-08) | B05 (wave 1) | fix | P1 | M | Make Codex history migrations per-file fault-tolerant and stop orphaning live session files |
| [CONFIG-09](#config-09) | B06 (wave 1) | fix | P1 | M | Make ProviderMeta forward-compatible (don't wipe meta on unknown keys or variants) |
| [CONFIG-10](#config-10) | B23 (wave 2) | security | P2 | M | Create credential-bearing live files and cc-switch backups with owner-only permissions |
| [CONFIG-11](#config-11) | B07 (wave 1) | fix | P2 | S | Make OpenClaw/Hermes typed writes deterministic (stop spurious rewrites and backup churn) |
| [CONFIG-13](#config-13) | B06 (wave 1) | fix | P2 | S | Make Gemini .env parsing and serialization match dotenv |
| [CONFIG-14](#config-14) | B07 (wave 1) | fix | P2 | S | Make the Codex catalog template lookup non-fatal, bounded and memoized |
| [CONFIG-16](#config-16) | B05 (wave 1) | perf | P2 | S | Avoid loading every provider to validate the current provider id |

---

<a id="config-01"></a>

### CONFIG-01: Stop wiping ~/.gemini/settings.json when it cannot be parsed
- **Type**: fix
- **Priority**: P0
- **Effort**: S
- **Files**: src-tauri/src/services/provider/live.rs, src-tauri/src/gemini_config.rs, src-tauri/tests/provider_service.rs
- **Problem**: `write_gemini_live` treats *any* parse failure of `~/.gemini/settings.json` (a `//` comment, a
  trailing comma, a half-written file) as `{}`, then writes the result back. This deletes the user's
  `mcpServers`, theme and tool settings:
  ```rust
  // services/provider/live.rs:1604-1606 (provider has a `config` object)
  let mut merged = if settings_path.exists() {
      read_json_file::<Value>(&settings_path).unwrap_or_else(|_| json!({}))
  } else { json!({}) };
  // … live.rs:1647-1648
  write_json_file(&settings_path, &config_value)?;
  ```
  This is the **common** path. Every Gemini provider saved through the form has a `config` object
  (`src/components/providers/forms/ProviderForm.tsx:1325-1333` always builds `{ env, config }`), and the
  official seed is `{"env":{},"config":{}}` (`database/dao/providers_seed.rs:70`). The switch backfill
  ignores the read error (`mod.rs:~2629` `if let Ok(live_config) = read_live_settings(..)`), so nothing stops
  the wipe. Two more defects: `.env` is written (`live.rs:1636-1643`) before settings.json, and settings.json
  is written twice per switch (`write_json_file`, then `write_packycode_settings()` →
  `update_selected_type`, `gemini_config.rs:294-337`). `update_selected_type` has the same `{}` fallback
  (`gemini_config.rs:303-306`). That fallback is latent only: in normal flow the file is already valid
  JSON when it runs, or `read_json_file(..)?` at `live.rs:1631` has already failed.
- **Proposed solution**:
  1. `gemini_config::read_gemini_settings_value(path: &Path) -> Result<Option<Value>, AppError>`:
     - file missing, or content empty/whitespace-only → `Ok(None)`;
     - `serde_json::from_str` succeeds → `Some(v)`;
     - otherwise try `json5::from_str` (dependency already present). On success, first copy the original bytes
       to `settings.json.cc-switch-bak-<YYYYmmdd_HHMMSS>` in the same directory (never overwrite; add a
       `_N` suffix if the name exists), because the rewrite will drop the comments;
     - both parsers fail, or the root is not an object →
       `Err(AppError::localized("gemini.settings.invalid_json", zh, en))` naming the path and the parse error.
       Never return `{}` on error.
  2. Extract a pure `fn set_selected_type(value: &mut Value, selected_type: &str)` with the exact semantics
     of today's `update_selected_type` body (create `security`/`auth` objects when missing; leave non-object
     values untouched).
  3. Restructure `write_gemini_live`. First compute the env map and run validation
     (`validate_gemini_settings_strict` for the API-key auth types), with no writes yet. Then
     `base = read_gemini_settings_value(path)?.unwrap_or(json!({}))`. If the provider `config` is an
     object, merge its top-level keys into `base`. A non-null, non-object `config` keeps today's error.
     Set `selectedType` on the same `Value`: `"gemini-api-key"` for Packycode/Generic, and
     `"oauth-personal"` for GoogleOfficial **only when** `is_google_official_gemini(provider)` (the guard
     `ensure_google_oauth_security_flag` applies today). Only then write `.env`
     (`write_gemini_env_atomic`), then write settings.json **once**.
  4. Re-implement `update_selected_type` on top of the helper and `set_selected_type`, so other callers
     can no longer wipe the file either.
- **Acceptance criteria**:
  - Switching to a Gemini provider **with a `config` object** while settings.json is neither valid JSON nor
    JSON5 returns an error that names the file. Both `settings.json` and `.env` stay byte-for-byte unchanged.
  - A settings.json with `//` comments or trailing commas is accepted. All existing keys (e.g. `mcpServers`)
    survive, `security.auth.selectedType` is set, and exactly one `settings.json.cc-switch-bak-*` file is
    created. A second switch creates no further backup, because the file is plain JSON by then.
  - An empty (0-byte) settings.json is treated as missing (no error, no backup).
  - settings.json is written at most once per `write_gemini_live` call.
- **Test plan**: `tests/provider_service.rs`. Every seeded provider must have `"config": {}` or a
  non-empty `config` object; without one, current code already errors and the test would pass before the fix:
  `switch_gemini_rejects_unparseable_settings_json_without_writing` (seed settings.json
  `{"mcpServers":{"a":{}},` and a `.env`, provider `{"env":{"GEMINI_API_KEY":"k"},"config":{}}` → `switch`
  errs, both files byte-equal);
  `switch_gemini_preserves_settings_json_with_comments` (JSON5 with a comment and `mcpServers` → keys kept,
  selectedType `gemini-api-key`, one backup file);
  `switch_gemini_treats_empty_settings_json_as_missing`.
  Unit tests in `gemini_config.rs`: `set_selected_type_preserves_siblings`,
  `read_gemini_settings_value_rejects_non_object_root`.
  Run `cargo test --test provider_service gemini` and `cargo test --lib gemini_config`.
- **Risks / compat**: Users with a broken settings.json now get an error instead of silent data loss. That
  is the intent. `switch_normal` updates the current-provider pointer in settings and the DB **before**
  writing live (`mod.rs:2671-2679`), so after the new error the pointer has moved while live has not. This
  is the same pre-existing behavior as for a missing API key; do not try to make switch transactional in this
  ticket. JSONC comments are lost on rewrite (today the whole file is lost), and the backup keeps them.
- **Depends on**: none
- **Review notes**: Both skeptics confirm the data loss at `live.rs:1605`. Skeptic 1 showed that the
  `update_selected_type` fallback cannot be reached in normal flow, so the Problem text now says the
  data loss comes from `live.rs:1605`. Changes from the original: (1) the tests must seed a provider with a
  `config` object, otherwise they are not regression tests; (2) a one-time `.cc-switch-bak-*` backup when the
  JSON5 fallback is used, because the rewrite strips comments; (3) a 0-byte file is treated as missing;
  (4) the switch-pointer caveat is documented. Implementer pitfalls: keep the GoogleOfficial guard
  (`is_google_official_gemini`) when you inline the selectedType write. Validation must run before
  **any** write. `gemini_mcp.rs` keeps its strict JSON reader (out of scope). Localized errors carry their
  own zh/en text, so no locale JSON changes are needed.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B06 `config-live` (wave 1)

<a id="config-02"></a>

### CONFIG-02: Make ~/.cc-switch/settings.json writes atomic and loading lenient
- **Type**: fix
- **Priority**: P0
- **Effort**: M
- **Files**: src-tauri/src/settings.rs
- **Problem**: Device settings (current provider per app, config-dir overrides, WebDAV/S3 credentials,
  migration markers) are written with truncate-then-write. Loading turns any error into defaults:
  - `settings.rs:663-695` `save_settings_file`: on unix,
    `OpenOptions::new().create(true).write(true).truncate(true).mode(0o600).open(&path)` then `write_all`;
    on other platforms `fs::write`. A crash between the truncate and the write leaves an empty or partial file.
  - `settings.rs:639-661` `load_from_file`:
    ```rust
    match serde_json::from_str::<AppSettings>(&content) {
        Ok(mut settings) => { settings.normalize_paths(); settings }
        Err(err) => { log::warn!("解析设置文件失败，将使用默认设置…"); Self::default() }
    }
    ```
    `mutate_settings` (`:760-773`) clones the in-memory (defaulted) value and saves it. The first
    `set_current_provider` or migration-marker write after startup therefore overwrites the user's file with
    defaults, including `webdavSync`/`s3Sync` credentials and `currentProvider*`. A single unknown enum
    value is enough to trigger this, because `skillSyncMethod: SyncMethod` and
    `skillStorageLocation: SkillStorageLocation` are closed enums (`services/skill.rs:26-47`). A downgrade
    after a newer build wrote a new variant resets everything. `reload_settings()` (`:870-878`) uses the
    same loader.
- **Proposed solution**:
  1. Make the I/O testable. Use `fn load_from_path(path: &Path) -> AppSettings` and
     `fn save_settings_to_path(path: &Path, settings: &AppSettings) -> Result<(), AppError>`. The existing
     `load_from_file` and `save_settings_file` become thin wrappers around them.
  2. Saving: serialize, then call
     `crate::config::atomic_write_with_options(path, bytes, AtomicWriteOptions { mode: FileMode::Force(0o600), durable: true })`
     (API from CONFIG-07). This is the same on every platform. Remove the truncate-in-place code.
  3. Add a pure `fn parse_settings_lenient(content: &str) -> Result<(AppSettings, Vec<String>), serde_json::Error>`.
     Try the typed parse first. On error, parse to `Value`, and return `Err` if that fails or the root is not
     an object. Otherwise test each top-level `(k, v)` on its own with
     `serde_json::from_value::<AppSettings>(json!({ k: v }))`. Every field of `AppSettings` has a serde
     default, so this checks exactly one key and costs O(k), not O(k²). Keep the passing keys in a map,
     record the failing keys as dropped, then typed-parse the kept map.
  4. `load_from_path`:
     - read error / missing → defaults (as today);
     - empty or whitespace-only content → defaults, `log::warn!`, **no** backup;
     - lenient parse with no dropped keys → as today;
     - lenient parse with dropped keys → copy the original to `settings.json.invalid-<YYYYmmdd_HHMMSS>`, then
       `log::warn!` the dropped key names (never log their values: they may hold credentials);
     - lenient `Err` (syntax error / non-object root) → copy to `settings.json.corrupt-<ts>`, `log::error!`,
       defaults.
     Backups never overwrite an existing file. Skip the copy when an existing `settings.json.{invalid,corrupt}-*`
     file already has identical bytes, so a broken file does not create a new backup on every launch.
     Backups are written with mode 0600 (they contain credentials).
- **Acceptance criteria**:
  - No code path writes settings.json by truncating in place.
  - A settings file with one invalid top-level field keeps every other field (incl. `webdavSync`,
    `currentProvider*`), and the original is preserved as `settings.json.invalid-*`.
  - A syntactically corrupt file is preserved as `settings.json.corrupt-*` before defaults are used. A
    0-byte file produces no backup. Loading the same broken file twice creates only one backup.
  - On unix, settings.json and the backups have mode `0600` after a save (both new and pre-existing files).
- **Test plan**: unit tests in `settings.rs` that use `tempfile::tempdir()` and the path-taking functions
  (no global env needed):
  `lenient_parse_drops_only_invalid_field` (`skillSyncMethod: "hardlink"` plus `currentProviderClaude: "a"`
  → `current_provider_claude == Some("a")`, dropped == `["skillSyncMethod"]`),
  `lenient_parse_rejects_syntax_error`, `load_backs_up_file_with_dropped_keys`,
  `load_backs_up_corrupt_file_once`, `load_empty_file_makes_no_backup`,
  `save_settings_is_atomic_and_0600` (`#[cfg(unix)]`: mode check, no temp files left in the dir).
  Run `cargo test --lib settings::`.
- **Risks / compat**: The serialized format is unchanged. The lenient path only adds tolerance on read.
  Unknown top-level keys written by a newer build are still dropped on the next save, because `AppSettings`
  has no catch-all. Adding one is deferred: it has the duplicate-key hazard described in CONFIG-09.
- **Depends on**: CONFIG-07
- **Review notes**: Both skeptics confirm the bug. Changes from the original: (1) the parse only works
  per top-level key, so a bad nested field drops the whole object (e.g. `webdavSync` with its password).
  The original file is therefore also backed up whenever **any** key is dropped, not only on syntax
  errors. (2) 0-byte files are skipped, and identical backups are deduplicated. (3) The per-key check is
  O(k), because all fields default. (4) This ticket now depends on CONFIG-07 (`FileMode::Force(0o600)`
  applies the mode to the temp file before the rename, which the skeptic required; Windows also loses the
  pre-delete). (5) Path-taking functions make the tests independent of `CC_SWITCH_TEST_HOME`. Pitfalls:
  keep `normalize_paths()` on both the strict and the lenient path, and never log dropped values.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B05 `config-core` (wave 1)

<a id="config-03"></a>

### CONFIG-03: Stop save_settings from overwriting backend-owned current-provider state
- **Type**: fix
- **Priority**: P1
- **Effort**: S
- **Files**: src-tauri/src/commands/settings.rs, src-tauri/src/settings.rs
- **Problem**: `current_provider_*` in settings.json is the device-level source of truth for "which provider
  is active" (`settings.rs:1003-1026`: the local value wins over DB `is_current`). Only backend code writes it:
  `ProviderService::switch` (`mod.rs:2673`), and the proxy hot-switch (`services/proxy.rs:2526`, reached from
  failover `proxy/failover_switch.rs:102-106`). But `save_settings` persists whatever the frontend sends:
  `merge_settings_for_save` (`commands/settings.rs:13-51`) protects only `webdav_sync`, `s3_sync` and
  `local_migrations`. The frontend sends back a cached copy (`useSettingsForm.ts:110-111` `...data`,
  `useSettings.ts:337-353` `...restSettings`, `ProviderForm.tsx:283`, `UsageScriptModal.tsx:469`,
  `FirstRunNoticeDialog.tsx:30`), and the `provider-switched` listener (`App.tsx:357-361`) never refetches
  `["settings"]`. Repro: while the settings page is open, proxy failover switches Claude A→B, and the user then
  toggles any setting. `currentProviderClaude` reverts to A while the DB and live say B. With takeover off,
  the next switch backfills B's live config **into provider A**. Related defects in `settings.rs`:
  - `update_settings` (`:748-758`) writes the file *before* taking the write lock, so it can interleave with
    `mutate_settings` and leave file ≠ memory. The comment in
    `mark_codex_official_history_unify_migrated_if_enabled` (`:832-848`) assumes the two share the lock.
  - Ten getters use `settings_store().read().ok()?` (`:881, 889, 897, 905, 913, 921, 929, 963, 1107, 1129`).
    A poisoned lock silently returns `None`, which sends every `*_config_dir` override back to the default
    directory, so writes go to the wrong place.
- **Proposed solution**:
  1. Add `fn preserve_backend_owned_fields(target: &mut AppSettings, current: &AppSettings)`. It copies
     the eight `current_provider_*` fields and `local_migrations` from `current`. `merge_settings_for_save`
     calls it (replacing the `local_migrations` line), with a comment that these fields are backend-owned.
  2. Add `pub fn update_settings_with<F: FnOnce(&AppSettings) -> AppSettings>(f: F) -> Result<(AppSettings, AppSettings), AppError>`
     that returns `(previous, saved)`. It takes the write lock (poison-recovering), computes
     `next = f(&guard)`, then `normalize_paths`, `save_settings_file(&next)?`, `*guard = next`, all under
     that one lock. In `save_settings`, replace the `get_settings()` + `update_settings(merged)` pair with
     `update_settings_with(|existing| merge_settings_for_save(incoming, existing))`, so the merge sees the
     state under the lock (no TOCTOU). Do the Codex-unify rollback the same way:
     `update_settings_with(|current| { let mut s = previous.clone(); preserve_backend_owned_fields(&mut s, current); s })`.
  3. `update_settings`: take the write lock first, then save, then assign (the same shape as `mutate_settings`).
  4. Add `fn read_store() -> RwLockReadGuard<'static, AppSettings>` (with `unwrap_or_else(|e| e.into_inner())`
     and a warn log) and use it at all ten `.read().ok()?` sites.
- **Acceptance criteria**:
  - Saving settings with stale or absent `currentProvider*` never changes the persisted current providers.
  - The Codex-unify rollback does not revert a current-provider change made between save and rollback.
  - `update_settings` and `update_settings_with` hold the write lock across the file write and the memory
    update.
  - `grep -n "settings_store().read().ok()" src-tauri/src/settings.rs` returns nothing.
- **Test plan**: extend the tests in `commands/settings.rs` (`#[cfg(test)]` at `:315`):
  `merge_keeps_existing_current_providers` (for every app, incoming `Some("stale")` or `None` vs existing
  `Some("b")` → merged `Some("b")`), and `preserve_backend_owned_fields_copies_all_current_providers`. A
  `#[serial]` test in `settings.rs`: `update_settings_with_passes_locked_state_to_closure`. Run
  `cargo test --lib commands::settings` and `cargo test --lib settings::`.
- **Risks / compat**: The frontend never edits these fields on purpose (only type and schema declarations in
  `src/types.ts:409-415` and `src/lib/schemas/settings.ts:32-35`). Backend paths that call
  `update_settings` directly (profile import, tests) are unaffected.
- **Depends on**: none
- **Review notes**: Both skeptics confirm. Skeptic 1 corrected the impact: staleTime is 0 and the query
  refetches on mount and focus, so the stale window needs a backend switch *while* the settings view or a
  dialog is open. The backfill-corruption chain also needs takeover to be off. The Problem text has been
  narrowed to match. Change from the original: merge **under the write lock** with
  `update_settings_with`, because copying from an `existing` captured before `update_settings` leaves a
  TOCTOU gap. The rollback also goes through it. Coordination: SHELL-07 also edits `commands/settings.rs`
  (a different function), so expect a trivial rebase. Out-of-lane follow-up (frontend): invalidate
  `["settings"]` on `provider-switched`.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B05 `config-core` (wave 1)

<a id="config-04"></a>

### CONFIG-04: Merge snippet arrays into provider arrays instead of replacing them (fix lost provider array entries)
- **Type**: fix
- **Priority**: P1
- **Effort**: M
- **Files**: src-tauri/src/services/provider/live.rs
- **Problem**: Applying and stripping the common-config snippet treat arrays differently. Strip is
  multiset-aware (`json_remove_array_items` `live.rs:230-239`, `toml_remove_array_items` `:338-353`, and the test
  `claude_common_config_array_subset_detection_and_strip_preserve_extra_items` at `:2404` expects
  provider-only items to survive). Apply **replaces** the whole array:
  ```rust
  // live.rs:252-255 (json_deep_merge)
  (target_value, source_value) => { *target_value = source_value.clone(); }
  // live.rs:375-384 (merge_toml_item) — any non-table item, incl. arrays
  *target = source.clone();
  ```
  Flow: the user adds `Bash(ls)` to `permissions.allow` in an opted-in provider. Storage normalization
  (`normalize_provider_common_config_for_storage`, `live.rs:905-939`) strips the snippet's `"Read"` and stores
  `["Bash(ls)"]`. Apply (`live.rs:616-623`) writes the snippet's `["Read"]` only, so `Bash(ls)` never reaches
  settings.json. On switch-away, the backfill strips the snippet from live and saves the result into the
  provider (`mod.rs:2634-2657`). `Bash(ls)` is now gone from the DB as well. The same happens to Codex inline
  TOML arrays.
- **Proposed solution** ("union with exact-match dedupe; positional arrays are atomic"):
  1. Add `const ATOMIC_ARRAY_KEYS: &[&str] = &["notify", "args", "command"];`. These are argv-like
     arrays whose order matters. Codex `notify` is kept in the snippet by `extract_codex_common_config`.
  2. JSON apply (`json_deep_merge`): add a `(Value::Array(t), Value::Array(s))` arm. It appends each source
     item that has no **exactly equal** (`==`), not-yet-matched item in `t`, using multiset matching like
     `json_array_contains_subset` but with `==`. Target order is preserved and new items are appended in
     source order. For keys in `ATOMIC_ARRAY_KEYS`, keep today's replace. Check the key in the parent
     object loop before you recurse.
  3. TOML apply (`merge_toml_item` / `merge_toml_table_like`): when both items are `Value::Array`, use the
     same exact-match union (compare with `toml_value_is_subset` in both directions, or compare the
     decoded values, ignoring decor). Arrays-of-tables (`[[x]]`) keep replace (document it). Atomic keys
     keep replace.
  4. Strip (`json_remove_array_items`, `toml_remove_array_items`): for each source item, first look for an
     **exactly equal** target item, and only then for a subset match. This way a richer provider item, e.g. a
     Claude `hooks` entry that is a superset of a snippet entry, is not removed in place of the snippet copy.
     For atomic keys, remove the array only when it equals the snippet array exactly. Otherwise keep it
     whole, so `notify = ["python3","a.py"]` is no longer reduced to `["a.py"]` when it is stored.
  5. Scalars keep "snippet wins".
- **Acceptance criteria**:
  - For provider settings P and snippet S whose array items are exactly disjoint:
    `remove_common_config_from_settings(apply_common_config_to_settings(P,S),S) == P`, for Claude and Codex.
  - The same holds when P has an object item that is a strict superset of an S item (Claude `hooks` case).
  - Applying S twice yields the same result as applying it once (no duplicates).
  - Codex `notify` (and any `args`/`command` array) is never interleaved. A provider `notify` that differs
    from the snippet survives storage normalization whole.
  - All existing `live.rs` tests pass, including the two `*_array_subset_detection_and_strip_preserve_extra_items`
    tests and the `update_toml_common_config_snippet_*` tests.
- **Test plan**: add to `live.rs` tests: `claude_common_config_apply_unions_arrays_and_roundtrips`,
  `claude_common_config_strip_prefers_exact_hook_item`, `codex_common_config_apply_unions_inline_arrays_and_roundtrips`,
  `common_config_apply_is_idempotent_for_arrays`, `codex_common_config_notify_is_atomic`,
  `update_toml_common_config_snippet_unions_arrays`. Run `cargo test --lib services::provider::live`.
- **Risks / compat**: Providers stored under today's multiset-strip semantics (provider array = provider-only
  items) now get the snippet's items added back in live. That is what the strip semantics always implied,
  and it is backward compatible with persisted data. Users who relied on the snippet *replacing* a provider
  array now get the union. `merge_toml_table_like` is shared with `update_toml_common_config_snippet` (Codex
  editor checkbox, `commands/config.rs:293`), so the editor gets the same union. That is consistent, but
  must be covered by a test. On the next switch-away, provider-only array items move into the shared snippet
  through whole-live re-extraction (`mod.rs:2876-2960`). Scalars already behave this way.
- **Depends on**: none
- **Review notes**: Skeptic 1 confirmed the data loss but showed that a plain union is unsafe. (a) It corrupts
  positional argv arrays such as Codex `notify` into `['a.py','python3','b.py']`. (b) Subset matching on
  object items breaks round-trip and idempotence for Claude hooks. (c) The shared TOML merge also changes the
  Codex editor checkbox. (d) Provider-only items get promoted into the snippet. The editor considered the
  alternative the skeptic offered ("arrays are atomic" everywhere) and rejected it: providers already stored
  with snippet items stripped (today's multiset storage) would then lose the snippet's items in live, which
  breaks persisted data. The final design uses a union with **exact-equality** dedupe, exact-first stripping,
  and atomic handling for argv-like keys. Effort is raised to M. Out of lane: the frontend preview
  `src/utils/providerConfigUtils.ts:13-29` still replaces arrays, so ask the frontend lane to mirror the
  union in a follow-up.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B06 `config-live` (wave 1)

<a id="config-05"></a>

### CONFIG-05: Preserve unknown OpenCode provider keys through live writes and the startup import
- **Type**: fix
- **Priority**: P1
- **Effort**: S
- **Files**: src-tauri/src/provider.rs, src-tauri/src/services/provider/live.rs, src-tauri/src/services/provider/mod.rs
- **Problem**: `OpenCodeProviderConfig` (`provider.rs:885-901`) has only `npm`, `name`, `options` and `models`,
  with **no** flattened catch-all. Its children `OpenCodeProviderOptions` and `OpenCodeModel` do have one
  (`:930-931`, `:948-949`). Every live write goes through it when the parse succeeds (`live.rs:1086-1093`):
  ```rust
  serde_json::from_value::<OpenCodeProviderConfig>(config_to_write.clone());
  …
  Ok(config) => { opencode_config::set_typed_provider(&provider.id, &config)?; }
  ```
  `set_provider` replaces the whole entry (`opencode_config.rs:123-137`), so every other top-level provider
  key is deleted from `opencode.json` on every sync or switch. That includes keys the user added in
  cc-switch's own JSON editor; the frontend keeps them (`useOpencodeFormState.ts:100-108`). It gets worse:
  `import_opencode_providers_from_live` runs on **every startup** (`lib.rs:676-692`). It stores
  `serde_json::to_value(&typed)` and **overwrites** existing DB rows with it (`live.rs:1700-1726`), so the
  key is lost from the DB at the next launch too.
- **Proposed solution**:
  1. Add `#[serde(flatten, default, skip_serializing_if = "IndexMap::is_empty")] pub extra: IndexMap<String, Value>`
     to `OpenCodeProviderConfig`, and update `Default`. Known-field serialization is unchanged.
  2. `import_opencode_providers_from_live`: iterate the raw `opencode_config::get_providers()` map. For
     each entry, `serde_json::from_value::<OpenCodeProviderConfig>(raw.clone())`. On `Err`, log and skip,
     exactly as today. On `Ok`, store the **raw** `Value` as `settings_config` and use only `typed.name` for
     the display name (fallback: the existing name or the id). The existing-row comparison and update logic
     is unchanged.
  3. The live write path keeps `set_typed_provider`, which is now lossless.
- **Acceptance criteria**:
  - A provider entry with an extra top-level key (e.g. `"whitelist": ["a"]`) survives import → DB →
    `sync_current_to_live`. Key and value are equal in `opencode.json` and in the DB row.
  - The JSON produced for an entry with no extra keys is unchanged (same keys and values).
  - Entries that fail the typed parse are still skipped by the import (no behavior change).
- **Test plan**: `services/provider/mod.rs` tests (existing `with_test_home` at `:226` and `opencode_provider`
  at `:362`): `opencode_sync_preserves_unknown_provider_keys`,
  `import_opencode_providers_keeps_unknown_keys`, `import_opencode_providers_still_skips_untyped_entries`.
  Unit test in `provider.rs`: `opencode_provider_config_roundtrips_extra_keys`. Run `cargo test --lib opencode`.
- **Risks / compat**: Additive: keys that used to be dropped now survive. The first launch after the
  upgrade may report each provider whose stored typed normalization differs from live (e.g. an injected
  `"options": {}`) as "updated" once. This is harmless. `write_json_file` sorts keys, so `models: HashMap`
  ordering does not affect the file, and no `IndexMap` change is needed there.
- **Depends on**: none
- **Review notes**: Skeptic 1 confirmed the bug and found it is worse than stated (startup import overwrites
  the DB). They required a scope cut: importing **untyped** live entries (built-in overrides such as
  `"anthropic": {"options": …}`) would surface them as cc-switch providers on every launch. Entries with
  neither `npm` nor `options` would then fail write-back (`live.rs:1101-1113`), and the form could inject the
  default npm. That part is **removed** from this ticket and deferred to a separately designed follow-up. The
  skeptic's suggestion to switch `models` to `IndexMap` is dropped: `write_json_file` sorts keys
  recursively (`config.rs:256-286`), so the file is already deterministic. The OpenCode schema keys named
  in the original (`env`, `api`, `whitelist`, …) are a third-party claim, and the fix does not depend on them.
  The title was changed to match the narrowed scope.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B06 `config-live` (wave 1)

<a id="config-06"></a>

### CONFIG-06: Make sync_current_to_live best-effort per app (one broken app must not skip the rest)
- **Type**: fix
- **Priority**: P1
- **Effort**: S
- **Files**: src-tauri/src/services/provider/live.rs, src-tauri/src/claude_desktop_config.rs, src-tauri/src/commands/sync_support.rs, src-tauri/tests/provider_service.rs
- **Problem**: `sync_current_to_live` runs after SQL import (`commands/import_export.rs:67`), WebDAV/S3 restore
  (`commands/sync_support.rs:12`), and the `sync_current_providers_live` command (`mod.rs:2751`). It aborts at
  the first failing app and skips every later app, plus the skill sync. MCP is already best-effort.
  ```rust
  // live.rs:1278-1289
  for app_type in AppType::all() {
      if app_type.is_additive_mode() { sync_all_providers_to_live(state, &app_type)?; }
      else { sync_current_provider_for_app_respecting_takeover(state, &app_type)?; }
  }
  ```
  The order is Claude, **ClaudeDesktop**, Codex, Gemini, … (`app_config.rs:412-424`). On Linux, a DB restored
  from macOS or Windows with a current `claude-desktop` provider hits `apply_provider` →
  `current_platform_paths()` → `Err(unsupported_platform_error())` (`claude_desktop_config.rs:1208-1227`).
  Codex through Hermes, MCP and skills are then never synced. A Gemini provider with a non-empty `env` but no
  `GEMINI_API_KEY` (`validate_gemini_settings_strict`, `gemini_config.rs:255-276`) has the same effect.
  `run_post_import_sync` then also skips `settings::reload_settings()`. In the other direction,
  `sync_all_providers_to_live` (`live.rs:1173-1200`) swallows every per-provider failure and returns `Ok`.
  `sync_current_to_live` has no test.
- **Proposed solution**:
  1. `sync_all_providers_to_live(state, app) -> Result<Vec<String>, AppError>` returns the failed provider ids
     (messages). It returns `Err` only when loading providers from the DB fails.
     `sync_current_provider_for_app_to_live` keeps `?` on that `Err`, logs any returned failures and still
     returns `Ok`. Its behavior is unchanged.
  2. Make `claude_desktop_config::is_supported_platform` `pub(crate)`. In
     `sync_current_provider_for_app_respecting_takeover`, return `Ok(())` early with a `log::debug!` for
     `AppType::ClaudeDesktop` when `!is_supported_platform()` (this covers both the direct and the takeover branch).
  3. `sync_current_to_live`: follow the pattern of `McpService::sync_all_enabled` (`services/mcp.rs:196-214`).
     For each app, push `"{app}: {err}"` (or `"{app}/{id}: {err}"` for additive failures) into `failures` and
     continue. Then run MCP and skills as today. Return one `AppError::Message("部分应用 live 同步失败: …")`
     if `failures` is non-empty or MCP failed (include the MCP error text).
  4. `run_post_import_sync`: always call `settings::reload_settings()`, then return the sync result.
- **Acceptance criteria**:
  - With a failing Gemini current provider, the Codex `config.toml` and the OpenCode file are still written,
    and the returned error names `gemini`.
  - On Linux, a current claude-desktop provider no longer produces an error, and later apps are synced.
  - Per-provider failures of additive apps appear in the returned error.
  - `sync_current_provider_for_app_to_live` behaves as before when a single additive provider fails.
- **Test plan**: `tests/provider_service.rs`: `sync_current_to_live_continues_after_failing_app` (Gemini
  current provider `{"env":{"GOOGLE_GEMINI_BASE_URL":"https://x"},"config":{}}`, named so that it is not
  detected as Google Official, plus a valid current Codex provider → Codex `config.toml` written, `Err`
  mentions gemini), `sync_current_to_live_ignores_claude_desktop_on_unsupported_platform`
  (`#[cfg(target_os = "linux")]`), and `sync_current_to_live_reports_additive_provider_failures` (an OpenCode
  provider with neither `npm` nor `options`). Run `cargo test --test provider_service sync_current_to_live`.
- **Risks / compat**: Callers already turn the error into a warning (`post_sync_warning_from_result`). More
  work now happens before the error is reported, which is the intended behavior.
- **Depends on**: none
- **Review notes**: Skeptic 1 confirmed and corrected the callers: the "proxy recovery" calls
  (`services/proxy.rs:4361/4485`) are inside `#[cfg(test)]`. The real callers are listed above. Changes
  from the original: (1) `sync_all_providers_to_live` returns `Ok(failures)` instead of `Err`, so the
  `?` path in `sync_current_provider_for_app_to_live` does not start failing; (2) the ClaudeDesktop skip
  lives in the per-app function, so every caller benefits; (3) `reload_settings` always runs; (4) the
  Gemini test seed must have a non-empty env without `GEMINI_API_KEY` (an empty env passes as OAuth).
  CONFIG-12 and CONFIG-17 edit the same functions, so land this ticket first.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B06 `config-live` (wave 1)

<a id="config-07"></a>

### CONFIG-07: Harden atomic_write (temp mode, fsync, temp cleanup, symlinks, Windows replace)
- **Type**: fix
- **Priority**: P1
- **Effort**: M
- **Files**: src-tauri/src/config.rs, src-tauri/src/codex_history_migration.rs
- **Problem**: `config::atomic_write` (`config.rs:296-352`) backs every live writer: `write_json_file` and
  `write_text_file`, plus direct calls in claude_desktop_config, claude_mcp, codex_config,
  codex_history_migration (3), database/backup, gemini_mcp, hermes_config (3), openclaw_config (2) and
  services/omo. It has these defects:
  - The temp file is created with `fs::File::create` (`:317`, umask mode, usually 0644). The original mode is
    copied only after the data is written (`:322-329`), so secrets are briefly world-readable, and new files
    stay at umask mode.
  - Durability: only `f.flush()` (a no-op for `File`), and no `sync_all()` before the rename.
  - Any `?` error leaves `"{file}.tmp.{ts}"` in the user's config dir.
  - On Windows, the target is deleted first (`:332-337` `let _ = fs::remove_file(path)`). `std::fs::rename`
    already replaces existing files there. If another process holds the file with `FILE_SHARE_DELETE`, the
    delete can go pending, the rename can then fail, and no config file is left.
  - If `path` is a **symlink** (dotfiles repos, stow, chezmoi), the rename replaces the link with a regular
    file, and the user's managed copy silently diverges. No writer handles symlinks.
- **Proposed solution**:
  1. Add the API:
     ```rust
     pub enum FileMode {
         Default,        // existing file: keep its mode; new file: 0o666 & !umask (today's behavior)
         NewFile(u32),   // existing file: keep its mode; new file: exactly this mode
         Force(u32),     // always exactly this mode
     }
     pub struct AtomicWriteOptions { pub mode: FileMode, pub durable: bool }
     pub fn atomic_write_with_options(path: &Path, data: &[u8], opts: AtomicWriteOptions) -> Result<(), AppError>
     ```
     `atomic_write(path, data)` stays as a wrapper with `FileMode::Default, durable: true`. Add
     `write_json_file_with_options` and `write_text_file_with_options` for later tickets.
  2. Resolve the target. If `symlink_metadata(path)` says it is a symlink, follow **only the final
     component** with a bounded `read_link` loop (max 8 hops). Join relative targets to the link's parent. Do
     not use `fs::canonicalize`, which resolves directory symlinks and yields `\\?\` paths on Windows.
     A dangling link resolves to its target path.
  3. Create the temp file with `tempfile::Builder::new().prefix(".<name>.").suffix(".tmp").tempfile_in(target_dir)`
     (`tempfile` is already a normal dependency, `Cargo.toml:71`). On unix, set the creation permissions to
     `0o666` for `FileMode::Default` when the target does not exist; the kernel applies the process umask,
     exactly as today. Otherwise create with `0o600`. Write all data, `sync_all()` if `durable`, then set the
     final mode **on the temp file** before the rename: the existing target's mode (`Default`/`NewFile`), `m`
     for a new file with `NewFile(m)`, and `m` for `Force(m)`. Do not read the umask: there is no libc/nix
     dependency, and `umask(2)` is process-global and racy.
  4. `persist(target)`, which replaces atomically on all platforms. The `NamedTempFile` drop guard removes
     the temp on every error path. Delete the `#[cfg(windows)]` pre-delete branch.
  5. If creating the temp in the resolved target's directory fails (e.g. `PermissionDenied`, or a read-only
     FS for home-manager links into `/nix/store`), fall back to today's behavior: write next to the link and
     replace it, with `log::warn!`.
  6. Pass `durable: false` from the bulk session-file rewrites in `codex_history_migration.rs`, because
     `F_FULLFSYNC` on macOS makes a per-file fsync slow.
- **Acceptance criteria**:
  - Writing through a symlink (relative or absolute target, or a dangling one) updates the target and keeps
    the symlink.
  - A failed write (e.g. `path` is a directory) leaves no temp files in the directory.
  - Existing file modes are preserved (`Default`, `NewFile`). `NewFile(0o600)` creates new files as 0600.
    `Force(0o600)` yields 0600 for both new and existing files. A new file with `Default` gets
    `0o666 & !umask`. The temp file is never more permissive than 0600 before its final chmod, except
    in the `Default` new-file case, where it is created directly with the umask mode, as today.
  - `config.rs` contains no `remove_file` before the rename.
- **Test plan**: unit tests in `config.rs`: `atomic_write_follows_symlink_to_target` and
  `atomic_write_follows_relative_and_dangling_symlink` (`#[cfg(unix)]`, `std::os::unix::fs::symlink`),
  `atomic_write_preserves_existing_mode`, `atomic_write_force_mode_applies_to_existing_file`,
  `atomic_write_newfile_mode_only_applies_to_new_files` (`#[cfg(unix)]`),
  `atomic_write_cleans_temp_on_failure` (target path is an existing directory → `Err`, and the dir holds no
  `*.tmp` entry), `atomic_write_replaces_existing_content`. Run `cargo test --lib config::tests` and
  `cargo clippy -- -D warnings`.
- **Risks / compat**: `sync_all` adds latency to single config writes, which is acceptable. Following
  symlinks changes behavior for users who relied on the link being replaced. The fallback keeps the old
  behavior where the target cannot be written. Temp file names change (now hidden and `.tmp`-suffixed),
  which affects nothing that reads them. The Windows path cannot be run in this container. It is covered by
  using `tempfile::persist` (MoveFileExW with REPLACE_EXISTING) and by the Windows CI job.
- **Depends on**: none
- **Review notes**: Skeptic 1 confirmed all defects and raised effort to M. Changes from the original:
  (1) no umask arithmetic. Default-mode new files are created with 0o666 so that the kernel applies
  the umask. (2) Use `tempfile` (0600 temps, cleanup on drop, atomic `persist`). (3) Resolve only the final
  component with a bounded `read_link` loop instead of `canonicalize`. (4) Replace the racy "parent
  writable" pre-check with try-then-fallback. (5) The `durable` opt-out is part of this ticket, and the
  Codex history migration uses it. CONFIG-02, CONFIG-10 and (soft) CONFIG-08 build on this API. Coordination:
  PROXYXFORM-17 proposes its own `write_secret_file_atomic`, which should become a thin wrapper over
  `atomic_write_with_options(.., Force(0o600), durable: true)` if this lands first, or the reverse. SYNC-18
  (DB backup permissions) can also use `Force(0o600)`.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B05 `config-core` (wave 1)

<a id="config-08"></a>

### CONFIG-08: Make Codex history migrations per-file fault-tolerant and stop orphaning live session files
- **Type**: fix
- **Priority**: P1
- **Effort**: M
- **Files**: src-tauri/src/codex_history_migration.rs
- **Problem**: The bucket migrations and the unify restore rewrite each matching `~/.codex/{sessions,archived_sessions}/**/*.jsonl`
  by building a new file and renaming it over the original (`codex_history_migration.rs:1022-1057`):
  ```rust
  ensure_codex_session_file_unchanged(path, modified_before, len_before)?;
  backup_codex_jsonl_file(path, codex_dir, backup_root)?;
  ensure_codex_session_file_unchanged(path, modified_before, len_before)?;
  atomic_write(path, rewritten.as_bytes())?;
  ```
  - A single changed or unreadable file aborts the whole run: there is a `?` per file in
    `migrate_codex_jsonl_files` (`:971-979`) and in the restore loop (`:394-401`). The state-DB step and the
    completion marker are then skipped (`:142-160`, `:237-264`), and every startup retries and fails the same
    way (`lib.rs:610-665`).
  - The mtime/len check cannot protect a session that Codex keeps open and appends to. If Codex keeps the
    rollout file open (third-party behavior, plausible but not verifiable here), appends that follow the
    rename go to the unlinked inode and are lost. The unify migration is spawned right when the user enables
    the toggle (`commands/settings.rs:89-108`), when Codex is likely running.
- **Proposed solution**:
  1. Fault isolation: `rewrite_codex_session_file_lines` returns
     `RewriteOutcome::{Rewritten, Unchanged, SkippedActive, Failed(String)}` instead of `Result<bool>`. The
     migrate and restore loops aggregate the outcomes, log failures, and keep going. Add
     `skipped_files: usize` and `failed_files: usize` to `CodexHistoryProviderBucketMigrationOutcome` and
     `CodexOfficialHistoryRestoreOutcome`. The state-DB step always runs. When any file was skipped or
     failed, do **not** write the completion marker (third-party bucket:
     `mark_codex_third_party_history_provider_bucket_migrated` is not called; unify:
     `mark_codex_official_history_unify_migrated_if_enabled` is not called). The next startup then retries;
     the migration is idempotent.
  2. In-place patch: when the only change to a `session_meta` line is the `model_provider` value and the
     new id is **not longer** than the old one (always true for unify `openai`→`custom` and restore
     `custom`→`openai`, both 6 bytes), find the single raw occurrence of
     `"model_provider"<ws>:<ws>"<old>"` in the line. Build the patched line by replacing `"<old>"` with
     `"<new>"` and padding with ASCII spaces after the closing quote (JSON allows whitespace between tokens).
     Verify that `serde_json::from_str(patched)` equals the expected `Value` (the original with `model_provider`
     replaced). Back up the file (unchanged), re-read the bytes at that offset and confirm they still match,
     then write the patch at that offset through a separately opened read/write handle (no truncate, no
     append). This keeps the inode, so an appending Codex process is unaffected. If there is more than one
     occurrence, the id needs escaping, or verification fails, fall back to step 3.
  3. Rename fallback (different-length ids, or a failed in-place check): keep today's
     rebuild-and-rename, but return `SkippedActive` without touching the file when its mtime is within
     `ACTIVE_SESSION_GRACE = 10 min`. Use `durable: false` (CONFIG-07) if available.
  4. Keep reading **all** lines (rewrite every matching `session_meta`, as today). Do not stop at the first one.
- **Acceptance criteria**:
  - The unify migration of a file that another handle has open for append keeps the inode
    (`std::os::unix::fs::MetadataExt::ino` is unchanged), and data appended after the migration is present in
    the file.
  - A file that needs the rename fallback and was modified less than the grace period ago is left untouched
    and reported as skipped, and the marker is not set. A run after the file is aged migrates it.
  - One unreadable or changed file no longer prevents migration of the other files or of the state DB.
  - Restore (`custom`→`openai`) also uses the in-place path.
- **Test plan**: unit tests in `codex_history_migration.rs` (existing tempdir fixtures from `~:1463`):
  `unify_migration_patches_session_file_in_place` (unix: same inode; open an append handle before the
  migration, append after it, assert both the patch and the appended line), `inplace_patch_pads_shorter_id`,
  `inplace_patch_falls_back_when_ambiguous`, `rename_fallback_skips_recently_modified_file` (age other files
  with `File::set_modified`), `migration_continues_after_single_file_failure` (`#[cfg(unix)]`: make one
  `.jsonl` unreadable with mode 000; return early if it is still readable, i.e. when running as root), and
  `migration_does_not_mark_complete_when_files_skipped`. Run `cargo test --lib codex_history_migration`.
- **Risks / compat**: Some sessions migrate one startup later. There is no format change: a padded line is
  still valid JSON on one line. The grace window is a heuristic for the rename fallback only. Document that it
  cannot protect a session that is idle for longer than the grace period but still open.
- **Depends on**: CONFIG-07 (soft: only for `durable: false`)
- **Review notes**: Skeptic 1 confirmed the failure isolation and marker issues, and flagged that
  "Codex keeps the file open" cannot be verified here. They also pointed out that "on Windows the
  rename fails instead" is doubtful (Rust opens files with `FILE_SHARE_DELETE`), so that sentence was
  removed. They suggested an in-place same-length patch instead of a time heuristic, because the 10-minute
  grace does not protect an idle but open session. The editor adopted it as the primary mechanism, extended
  to shorter ids with whitespace padding and checked by re-parsing, and kept the grace heuristic only for the
  rename fallback. The original "stop at the first `session_meta`" pre-scan is dropped: it would change
  which lines are rewritten. The streaming/memory optimization is deferred (low value). Pitfalls: re-read and
  compare the target bytes right before the positional write; never re-serialize the line on the in-place
  path; keep the backup ledger (restore depends on it). In the mode-000 test, return early when the file is
  still readable after the chmod (the test is running as root, as it may in this container).
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B05 `config-core` (wave 1)

<a id="config-09"></a>

### CONFIG-09: Make ProviderMeta forward-compatible (don't wipe meta on unknown keys or variants)
- **Type**: fix
- **Priority**: P1
- **Effort**: M
- **Files**: src-tauri/src/provider.rs, src-tauri/src/database/dao/providers.rs
- **Problem**: Provider rows are shared across devices and versions through WebDAV/S3 sync, but
  `ProviderMeta` (`provider.rs:393-520`) has no catch-all. It contains closed enums (`ClaudeDesktopMode`
  `:337-342`, `AuthBindingSource` `:311-320`) and required fields inside `UsageScript` (`:225-230`). The DAO
  parses it with `serde_json::from_str(&meta_str).unwrap_or_default()` (`database/dao/providers.rs:48`, `:154`),
  and `save_provider` re-serializes it (`:186-262`):
  - an unknown key written by a newer build is dropped. The next `save_provider` (e.g. the switch backfill,
    `mod.rs:2657`) persists the stripped meta, which then syncs back to the other devices;
  - an unknown enum variant fails the **whole** parse. The meta becomes `Default` (usage script, cost
    multiplier, `commonConfigEnabled`, `liveConfigManaged`, API format…) and is persisted at the next save;
  - a third site, `get_current_omo_provider` (`providers.rs:479-486`), parses strictly and returns
    `AppError::Database`, which breaks OMO switching on an unknown variant.
- **Proposed solution**:
  1. Add `#[serde(flatten, default, skip_serializing_if = "serde_json::Map::is_empty")] pub extra: serde_json::Map<String, Value>`
     as the **last** field of `ProviderMeta`. `Default` still derives.
  2. Add `ProviderMeta::from_json_lenient(s: &str) -> ProviderMeta`. Empty or whitespace input →
     `Default`. Try the typed parse first. On failure, parse to `Value`; if that fails or the value is not an
     object → `Default` plus `log::warn!`. Otherwise check each top-level key on its own with
     `from_value::<ProviderMeta>(json!({k: v}))` (every field is optional or defaulted, so this is O(k)). Keys
     that pass go to a typed map. Keys that fail go **verbatim** into `extra`, except `custom_endpoints`, which
     is dropped because it lives in its own table. Typed-parse the passing keys, then set `extra`. Log once
     per call with the key names.
  3. Add `ProviderMeta::prune_shadowed_extra(&mut self)`: serialize a clone with an empty `extra` to a `Map`,
     then remove from `extra` every key that is present in that map. When the typed field is set, it wins.
     Call it in `save_provider` before serializing (both the insert and the update branch), and at the end of
     `from_json_lenient`.
  4. Use `from_json_lenient` at all three DAO sites (`:48`, `:154`, `:479-486`).
- **Acceptance criteria**:
  - Meta JSON with an unknown key round-trips through `get_all_providers` → `save_provider` → reload with the
    key and value intact.
  - Meta JSON with `"claudeDesktopMode":"hybrid"` keeps all other fields and re-serializes the raw
    `"hybrid"`. After code sets `claude_desktop_mode = Some(Direct)` and saves, the stored JSON contains
    `claudeDesktopMode` exactly once, with value `"direct"`, and it reloads without falling back to defaults.
  - Existing meta JSON serializes identically (no new keys when `extra` is empty).
  - `get_current_omo_provider` succeeds for a meta with an unknown variant.
  - A `u64` field (`maxOutputTokens`) still parses when `extra` is non-empty.
- **Test plan**: `provider.rs` unit tests: `provider_meta_roundtrips_unknown_keys`,
  `provider_meta_lenient_keeps_fields_on_unknown_enum_variant`, `provider_meta_prune_removes_shadowed_extra_key`,
  `provider_meta_u64_parses_with_extra`. DB round-trip in `database/tests.rs` (use `Database::memory()`):
  `save_and_load_provider_preserves_unknown_meta`, `save_provider_never_emits_duplicate_meta_keys`.
  Run `cargo test --lib provider::tests` and `cargo test --lib database`.
- **Risks / compat**: `flatten` buffers through serde's `Content`. `serde_json` has `preserve_order` but not
  `arbitrary_precision` (`Cargo.toml:26`), so numeric fields still parse, as the test checks. The frontend
  already keeps meta keys it does not know (`ProviderForm.tsx:1431-1454` `mergeProviderMeta`), and its
  `ProviderMeta` type (`src/types.ts`) uses only keys the backend already types, so no new keys come from the
  UI.
- **Depends on**: none
- **Review notes**: Skeptic 1 confirmed and found the third (strict) parse site, which is now included.
  The skeptic's duplicate-key hazard is real: `flatten` would emit both the typed key and the shadowing
  `extra` key, and serde-derived parsing then fails with "duplicate field". The editor resolved it with a
  generic `prune_shadowed_extra` (no hand-maintained key list) that runs before every save, plus a test.
  `custom_endpoints` is excluded from `extra`. The per-key check is O(k). Pitfalls: `extra` must be the last
  field; never let a parse failure return an error from the DAO list paths (keep the fallback to `Default`
  with a warning).
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B06 `config-live` (wave 1)

<a id="config-10"></a>

### CONFIG-10: Create credential-bearing live files and cc-switch backups with owner-only permissions
- **Type**: security
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/config.rs, src-tauri/src/codex_config.rs, src-tauri/src/grok_config.rs, src-tauri/src/gemini_config.rs, src-tauri/src/services/proxy.rs, src-tauri/src/services/provider/live.rs, src-tauri/src/opencode_config.rs, src-tauri/src/openclaw_config.rs, src-tauri/src/hermes_config.rs
- **Problem**: `atomic_write` creates the temp file with umask permissions and copies the mode only from an
  existing target (`config.rs:322-329`). Every credential-bearing file that cc-switch **creates** is therefore
  usually world-readable (0644). Examples: Codex `auth.json` (`codex_config.rs:244`, and the takeover
  restore path `services/proxy.rs:2963-2965`), Codex `config.toml` (`:319`, may hold
  `experimental_bearer_token`), Grok `config.toml` with an inline `api_key` (`grok_config.rs:357`,
  `services/proxy.rs:2134`), `~/.claude/settings.json` (env tokens), `opencode.json`, `openclaw.json`, Hermes
  `config.yaml` (all hold `apiKey`s), and the OpenClaw/Hermes backups under `~/.cc-switch/backups/{openclaw,hermes}`
  (`openclaw_config.rs:385-403`, `hermes_config.rs:363-381`), which hold every provider's key. Only the Gemini
  `.env` is hardened, and there with a chmod after the rename (`gemini_config.rs:178-187`), which leaves a
  window.
- **Proposed solution** (uses CONFIG-07's `FileMode::{NewFile, Force}`):
  1. Add `config::write_json_file_private` and `write_text_file_private`: like the existing helpers, but
     using `FileMode::NewFile(0o600)` (CONFIG-07). **New** files are created as 0600, and existing files
     keep their mode.
  2. Use them for the live files that hold credentials: Codex `auth.json` and `config.toml` (in
     `write_codex_live_atomic` and the `proxy.rs` restore branches), Grok `config.toml` (`grok_config.rs`,
     `proxy.rs:2134`), Claude `settings.json` (live write in `live.rs`), `opencode_config::write_opencode_config`,
     the OpenClaw `OpenClawConfigDocument::save` write, and the Hermes config write. Writers that call
     `atomic_write` directly (OpenClaw, Hermes, the auth.json rollback in `codex_config.rs`) use
     `atomic_write_with_options(.., FileMode::NewFile(0o600), durable: true)`.
  3. Gemini `.env`: write with `FileMode::Force(0o600)` (today an existing `.env` is tightened on every write,
     and that must stay) and keep the `0o700` chmod on `~/.gemini`. Remove the chmod after the rename.
  4. Write the OpenClaw/Hermes backup files with `Force(0o600)`. Create the backup directories, and chmod
     them, as `0o700` on unix.
- **Acceptance criteria** (`#[cfg(unix)]`):
  - Newly created auth.json, config.toml (Codex and Grok), Claude settings.json, opencode.json, openclaw.json,
    the Hermes config and the backup files are `0600`. Backup dirs are `0700`.
  - Existing live files keep their prior mode, except `.env`, which is always `0600`. An existing 0644 `.env`
    becomes 0600.
- **Test plan**: `codex_config.rs`: `write_codex_live_atomic_creates_auth_json_0600`,
  `write_codex_live_atomic_keeps_existing_mode`; `gemini_config.rs`: `gemini_env_created_0600`,
  `gemini_env_existing_0644_is_tightened_to_0600`; `hermes_config.rs`: `hermes_backup_is_owner_only` (the
  config must already exist and be non-empty so that a backup is taken); `openclaw_config.rs`:
  `openclaw_backup_dir_is_0700`. All `#[cfg(unix)]` with a temp `CC_SWITCH_TEST_HOME` and `#[serial]`.
  Run `cargo test --lib -- 0600 owner_only 0700`.
- **Risks / compat**: Nothing changes functionally, and Windows ignores the mode. New files become owner-only,
  which matches what the target CLIs expect. The DB file and the DB backups in `~/.cc-switch/backups/` are
  **out of scope**, because SYNC-18 owns them.
- **Depends on**: CONFIG-07
- **Review notes**: Skeptic 2 confirmed the core claim with three corrections. (1) "Drop the post-hoc
  chmod" combined with "existing files keep their mode" would have **loosened** today's `.env` behavior.
  `.env` now uses `Force(0o600)`. (2) The proxy restore paths that write `auth.json` and the Grok config
  were missing; they are now included. (3) The threat model was inconsistent (backups were hardened but
  the primary files holding the same keys were not). The scope now covers all credential-bearing live files
  for **new** files only. DB and DB backups are deferred to SYNC-18. That Codex creates `auth.json` as 0600
  is a third-party claim; it was removed from the rationale. Effort went from S to M because of the number of
  call sites. Pitfall: route each writer through the new helper instead of chmod-ing afterwards.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B23 `permissions` (wave 2)

<a id="config-11"></a>

### CONFIG-11: Make OpenClaw/Hermes typed writes deterministic (stop spurious rewrites and backup churn)
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/openclaw_config.rs, src-tauri/src/hermes_config.rs, src-tauri/src/commands/openclaw.rs
- **Problem**: The OpenClaw typed structs use `HashMap` for flattened unknown keys and maps
  (`openclaw_config.rs:101,103,120,129,139,148,157,159,169,176,189`; Hermes `HermesModelConfig.extra`
  `hermes_config.rs:137`). `serde_json` has `preserve_order`, so the emitted key order is each new
  HashMap's random iteration order. The live path deserializes fresh structs on every sync
  (`live.rs:1125-1130` → `set_typed_provider` → `serde_json::to_value`, `openclaw_config.rs:723-729`), so
  whenever a map has 2 or more entries, the `current_source == next_source` short-circuit in `save()`
  (`:330-345`) misses. Each provider sync then rewrites `openclaw.json` and creates a timestamped backup,
  which rotates out real backups (retain 10, `settings.rs:1077-1086`). Presets such as Longcat (`authHeader`
  plus a model with 4 extra keys) churn on almost every sync. Separately, `set_provider` reads the file twice:
  `read_openclaw_config()` (`:660`), then `OpenClawConfigDocument::load()` inside `write_root_section`
  (`:379-383`). A write that lands between the two reads passes the conflict check in `save()` and is then
  overwritten with the section derived from the first read.
- **Proposed solution**:
  1. Replace these `HashMap`s with `IndexMap` (the serde feature is already enabled), including
     `skip_serializing_if = "IndexMap::is_empty"`, the command parameter and return types in
     `commands/openclaw.rs:65-75` (wire-compatible), and the test constructors
     (`openclaw_config.rs:873,900,985,1013`, `hermes_config.rs:1828,2041`).
  2. Remove the double read. Make `write_root_section` take a closure
     `FnOnce(Option<&Value>) -> Result<Value, AppError>` that derives the new section from the
     **document's own** `original_source` (parsed with `json5`). `set_provider`, `remove_provider` and the
     other `set_*` functions mutate the section inside that closure. `save()` already checks under the lock
     that disk == `original_source`, so this closes the lost-update window without holding the lock from load
     to save (which would need a non-reentrant `save_locked` split).
- **Acceptance criteria**:
  - Writing the same provider config (≥4 extra keys, deserialized **fresh** from JSON on each call) 5 times
    creates exactly one backup, and calls 2–5 return `backup_path: None`.
  - The key order of extra fields in the written file equals the input order.
  - `hermes_config::set_model_config` (or `apply_switch_defaults`) called again with unchanged, freshly
    deserialized input does not create a backup.
  - No OpenClaw `set_*` function reads the file outside `OpenClawConfigDocument::load()`.
- **Test plan**: `openclaw_config.rs`: `typed_provider_rewrite_is_idempotent_with_extra_keys` (loop 5×, call
  `serde_json::from_value::<OpenClawProviderConfig>(json!(…))` **inside** the loop, ≥4 extra keys in one
  map), `typed_provider_preserves_extra_key_order`; `hermes_config.rs`:
  `set_model_config_noop_does_not_create_backup` (same fresh-deserialize loop). Run
  `cargo test --lib openclaw_config` and `cargo test --lib hermes_config`.
- **Risks / compat**: The JSON shape is unchanged. The frontend receives the same objects, now with stable
  key order. The first sync after the upgrade may rewrite once, to normalize key order.
- **Depends on**: none
- **Review notes**: Skeptic 2 confirmed. Changes: (1) the original test plan would pass before the fix,
  because the same struct instance iterates in the same order. The tests now deserialize fresh inside a loop.
  (2) Rather than "hold the lock from load through save" (which deadlocks, because `save()` takes the std
  Mutex itself), the section is derived from the document's own snapshot. This closes the same window more
  simply. (3) The Hermes impact is minor (`apply_switch_defaults` runs only on switch). "Rarely hits" was
  overstated. Coordinate with CONFIG-12 and CONFIG-18, which touch the backup functions in the same files.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B07 `config-misc` (wave 1)

<a id="config-13"></a>

### CONFIG-13: Make Gemini .env parsing and serialization match dotenv
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/gemini_config.rs, src-tauri/src/services/provider/mod.rs, src-tauri/src/provider.rs
- **Problem**: cc-switch's `.env` parser (`gemini_config.rs:26-50`) only splits on the first `=` and trims.
  Keys must be alphanumeric or `_`, and there is no handling of quotes, `export` or comments:
  - `GEMINI_API_KEY="sk-…"` is imported *with the quotes*. Consumers use the value verbatim:
    `extract_credentials` (`services/provider/mod.rs:~3693`), `provider.rs:~164`, and the proxy copy-back
    (`services/proxy.rs:1143-1153`), so the upstream auth fails;
  - `export KEY=…` lines and keys containing `.` or `-` are dropped;
  - `KEY=value # comment` keeps `# comment` in the value;
  - `serialize_env_file` (`:126-141`) writes values raw, so values with `#`, leading or trailing spaces,
    leading quotes or newlines are read differently by a dotenv reader.
  - `parse_env_file_strict` is dead (`#[allow(dead_code)]`, `:73`).
- **Proposed solution** (mirror npm `dotenv` v16 `parse`, which Gemini CLI is believed to use):
  1. `parse_env_file`: accept an optional `export ` prefix, keys matching `[A-Za-z0-9_.-]+`, and `=` (also
     `: `). The value is one of: `'…'` (literal, may span lines), `"…"` (may span lines; afterwards expand
     only `\n` and `\r`, and do **not** unescape `\"`), `` `…` `` (literal), or unquoted (ends at the
     **first** `#`, then trimmed). Ignore blank and `#` lines.
  2. `serialize_env_file`: emit `KEY=value` raw when the value has no `#`, `\r` or `\n`, no leading or trailing
     whitespace, and does not start with `'`, `"` or `` ` ``. Otherwise use `'value'` if it contains no `'`.
     Otherwise use `"value"` if it contains no `"` and no `\` (real newlines become `\n`). Otherwise use
     `` `value` `` if it contains no backtick. If none applies, `log::warn!` and fall back to the
     single-quoted form (documented limitation).
  3. Legacy compatibility: add `pub(crate) fn unquote_legacy_env_value(v: &str) -> &str`, which strips **one**
     pair of matching surrounding quotes (`"`, `'`, `` ` ``) when the value is at least 2 characters. Apply it
     in `serialize_env_file` before choosing a form, and in the `GEMINI_API_KEY`/`GOOGLE_GEMINI_BASE_URL`
     reads in `extract_credentials` and `provider.rs:~164`. Values already stored in the DB with literal
     quotes (from earlier imports, `proxy.rs:1153`, or the frontend's own parser) then keep working.
  4. Delete `parse_env_file_strict`.
- **Acceptance criteria**: table-driven cases parse to dotenv's result: `"a\"b"` → `a\"b`; `abc#def` → `abc`;
  `abc # c` → `abc`; `'x y'` → `x y`; `"line\nnext"` → a newline; `export K=v`; dotted and dashed keys;
  `=` inside the value; empty value; `#` inside quotes kept; a multi-line single-quoted value.
  `parse(serialize(map)) == map` for printable values, including ones with spaces, `#`, `'`, `"` and
  newlines. A DB value `"\"sk-1\""` is serialized as `KEY=sk-1`, and `extract_credentials` returns `sk-1`.
- **Test plan**: `gemini_config.rs` tests `parse_env_file_dotenv_cases`, `serialize_parse_roundtrip_with_special_chars`,
  `serialize_strips_legacy_wrapping_quotes`; a `services/provider/mod.rs` test
  `extract_credentials_unquotes_legacy_gemini_key`. Run `cargo test --lib gemini_config` and
  `cargo test --lib extract_credentials`.
- **Risks / compat**: Plain `KEY=value` files parse identically. Changes for unquoted values: an unquoted value
  containing `#` is now cut at the `#` (dotenv behavior), and imported quoted values lose their quotes (the
  intended fix). That Gemini CLI uses `dotenv.parse` is an external assumption. The serializer's forms are
  read identically by dotenv and by POSIX-shell-like readers for all common API-key and URL values.
- **Depends on**: none
- **Review notes**: Skeptic 2 showed that the original semantics were **not** dotenv-compatible. dotenv does
  not unescape `\"`, so emitting `"a\"b"` would hand Gemini CLI a backslash. It also cuts unquoted values at
  the first `#` with or without a space before it. More importantly, there was a missing backward-compat
  hazard: quoted values already in the DB would have been escaped to `KEY="\"sk..\""` and broken Gemini CLI.
  The serializer now picks its quoting by content (no escapes), and legacy wrapping quotes are normalized.
  The round-trip test is supplemented with dotenv-derived table cases. Out of lane: the frontend parser
  `useGeminiConfigState.ts:57-74` still stores quoted values. That keeps working thanks to the
  normalization, but should be aligned later.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B06 `config-live` (wave 1)

<a id="config-14"></a>

### CONFIG-14: Make the Codex catalog template lookup non-fatal, bounded and memoized
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/codex_config.rs
- **Problem**: For proxy-chat Codex providers with a non-empty `modelCatalog`, every live write calls
  `load_codex_model_catalog_template()` (`codex_config.rs:867-884`):
  - `load_codex_model_template_from_cache()?` (`:636-645`) propagates read and JSON errors of Codex's own
    `models_cache.json` (which Codex rewrites at runtime). A half-written cache therefore aborts the provider
    switch instead of falling back to the bundled or static template.
  - When the cache has no `gpt-5.5` slug or does not exist (typical for users who never connected Codex to
    OpenAI), `load_codex_model_template_from_bundled` (`:807-842`) runs `codex debug models --bundled` with
    `Command::output()` for every existing candidate binary (`codex_cli_candidates()`, `:794-805`) **on every
    switch**, synchronously (`switch_provider` is a sync command, `commands/provider.rs:103`), with no
    timeout.
- **Proposed solution**:
  1. Cache read or parse errors → `log::warn!` and treat as "not found" (fall through to ②, then ③).
  2. Memoize the bundled probe for the process lifetime in a three-state `static BUNDLED_TEMPLATE: OnceLock<Option<Value>>`.
     `Some(None)` means "probed, nothing found". Keep the cache-file lookup unmemoized (it is cheap and picks
     up Codex updates). For testability, implement the memo as a small `struct ProbeMemo(OnceLock<Option<Value>>)`
     with `fn get_or_probe(&self, probe: impl FnOnce() -> Option<Value>)`, and unit-test it on a local instance.
  3. Bound each subprocess at 5 s **without a pipe deadlock**. A single template is about 47 KB, so the bundled
     catalog likely exceeds the 64 KB pipe buffer. Add a generic
     `fn run_with_timeout(cmd: Command, timeout: Duration) -> Option<Output>`. Spawn with piped stdout and
     stderr. Take `child.stdout` and `child.stderr` and read each to the end on its own helper thread, so the
     pipes are drained the whole time. In the calling thread, poll `child.try_wait()` every ~50 ms until the
     deadline. On timeout, `child.kill()` then `child.wait()`, log, and return `None`; the readers then see EOF.
     Join the reader threads and build the `Output`. Use std only (no `wait-timeout` crate). The bundled probe
     calls this helper for each candidate and continues with the next one on `None`.
- **Acceptance criteria**:
  - With an invalid `models_cache.json`, `prepare_codex_config_text_with_model_catalog` succeeds using the next
    source (the static template when `codex` is not installed).
  - `ProbeMemo::get_or_probe` calls the probe at most once, including when it returns `None`.
  - The probe helper returns within ~5 s for a child that never exits (test with a `sh -c 'sleep 30'`
    stand-in on unix), and it reads outputs larger than 64 KB (test with `sh -c 'head -c 200000 /dev/zero | tr "\0" a'`).
- **Test plan**: `codex_config.rs` tests `catalog_template_falls_back_when_cache_is_corrupt` (temp
  `CC_SWITCH_TEST_HOME` with `.codex/models_cache.json = "{"`, `#[serial]`), `probe_memo_runs_once_and_caches_none`,
  `run_with_timeout_kills_hung_child` and `run_with_timeout_drains_large_output` (`#[cfg(unix)]`, on the
  generic helper `fn run_with_timeout(cmd: Command, timeout: Duration) -> Option<Output>`). Run
  `cargo test --lib codex_config`.
- **Risks / compat**: A user who installs the Codex CLI mid-session gets the bundled template after a
  restart. On a developer machine with `codex` installed, the corrupt-cache test goes through the bundled path
  instead of the static one. It only asserts success, so it passes either way.
- **Depends on**: none
- **Review notes**: Skeptic 2 confirmed and flagged a real implementation hazard: a spawn plus `try_wait`
  loop without draining stdout at the same time would block the child on a full pipe, so the timeout would
  fire every time and the probe would never work. The design now drains on a helper thread and has a
  large-output test. The memo is `OnceLock<Option<Value>>` (no Mutex), wrapped so that it can be tested
  without process-global state. "~15 paths" was a guess: the count is 1 plus the number of existing install
  locations. The type was changed to fix, because the main user-visible effect is the aborted switch.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B07 `config-misc` (wave 1)

<a id="config-16"></a>

### CONFIG-16: Avoid loading every provider to validate the current provider id
- **Type**: perf
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/settings.rs, src-tauri/src/database/dao/providers.rs
- **Problem**: `get_effective_current_provider` (`settings.rs:1003-1026`) calls `db.get_all_providers(app)` just to
  check `contains_key(&local_id)`. `get_all_providers` (`database/dao/providers.rs:20-106`) parses every
  provider's `settings_config` and `meta` JSON and runs one extra `provider_endpoints` query per provider,
  all under the connection mutex. It is called from ~28 sites. These include the proxy request path when
  failover is off (`proxy/provider_router.rs:80-91`, which then calls `get_provider_by_id` anyway),
  tray menu builds, and every switch and update.
- **Proposed solution**: add `Database::provider_exists(&self, id: &str, app_type: &str) -> Result<bool, AppError>`
  using `SELECT EXISTS(SELECT 1 FROM providers WHERE id = ?1 AND app_type = ?2)`, following the existing
  `has_any_provider_for_app` (`providers.rs:542-555`). Use it in `get_effective_current_provider`. Semantics are
  unchanged: a row with corrupt JSON still counts as existing, a stale local id is still cleared, and the
  fallback to DB `is_current` still applies.
- **Acceptance criteria**: `get_effective_current_provider` issues no `get_all_providers` call (checked in
  review). Behavior for existing, stale and absent ids is unchanged. `provider_exists` is scoped by app type.
- **Test plan**: `database/tests.rs` (`Database::memory()`): `provider_exists_checks_app_scope`; `settings.rs`
  (`#[serial]`, because the settings store is global): `effective_current_provider_prefers_valid_local_id`,
  `effective_current_provider_clears_stale_local_id_and_falls_back_to_db`. Run
  `cargo test --lib provider_exists` and `cargo test --lib effective_current_provider`.
- **Risks / compat**: None.
- **Depends on**: none
- **Review notes**: Skeptic 2 confirmed everything as stated. `EXISTS` keeps today's semantics for rows with
  unparseable JSON. Coordinate with **SHELL-11**, which adds `effective_current_provider_from(...)` in the
  same area of `settings.rs`. Whichever lands second should build on `provider_exists`. Low risk, high
  frequency: worth doing early.
- **Verdict**: ACCEPT
- **Batch**: B05 `config-core` (wave 1)

