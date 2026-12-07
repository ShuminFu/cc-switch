# CONFIG — Live config writers, provider service, common config

Reviewed tickets selected for the v3.19 development phase. Each ticket was drafted by an area auditor (carried backlog items were re-validated against the code at commit `8e8ebd9`), checked by two independent adversarial skeptics, then ruled on and amended by a design reviewer. The **Review notes** of a ticket override its proposal where they differ. Line numbers refer to `8e8ebd9`.

| Ticket | Batch | Type | Priority | Effort | Title |
|---|---|---|---|---|---|
| [CONFIG-21](#config-21) | C01 (wave 1) | fix | P1 | M | Refresh live when a universal-provider sync changes the current child, keep child-owned state, and never delete a current child |
| [CONFIG-17](#config-17) | C01 (wave 1) | fix | P2 | M | Serialize update/sync live writes with the per-app switch lock, share the lock across AppState instances and dedupe takeover checks |
| [CONFIG-22](#config-22) | C02 (wave 1) | security | P1 | S | Strip credentials and model/endpoint keys from the Gemini common config extractor |
| [CONFIG-15](#config-15) | C03 (wave 2) | fix | P2 | M | Backfill external live edits before rewriting live when the common config snippet changes |
| [CONFIG-12](#config-12) | C03 (wave 2) | fix | P3 | S | Take at most one OpenClaw/Hermes backup per file during a bulk live sync, so the pre-sync snapshot survives |
| [CONFIG-33](#config-33) | C03 (wave 2) | test | P2 | M | Cover additive-app delete and remove-from-live paths (OpenCode, OpenClaw, Hermes, OMO) with service tests |
| [CONFIG-23](#config-23) | C22 (wave 1) | fix | P2 | S | Keep comments and blank lines that precede the next Hermes top-level section when replacing a section |

---

<a id="config-21"></a>

### CONFIG-21: Refresh live when a universal-provider sync changes the current child, keep child-owned state, and never delete a current child
- **Origin**: new
- **Type**: fix
- **Priority**: P1
- **Effort**: M
- **Files**: src-tauri/src/services/provider/mod.rs, src-tauri/tests/provider_service.rs
- **Problem**:
  - `sync_universal_to_apps` (`services/provider/mod.rs:4062-4115`) only saves the generated children
    `universal-{claude,codex,gemini}-{id}` to the DB (`state.db.save_provider("claude", &claude_provider)?`). It never
    writes live, even when a child is the app's current provider. The command (`commands/provider.rs:844-855`) only
    emits an event, and the frontend only invalidates queries (`App.tsx:389-396`).
  - Sync runs on create, on "Save and sync" and on the Sync button (`src/components/universal/UniversalProviderPanel.tsx:57-60, 90-93, 136-154`);
    a plain edit save does not sync.
  - Example: the user rotates the universal provider's API key and syncs.
    - The DB child has the new key, but `~/.claude/settings.json` keeps the old one.
    - On the next switch-away, the backfill saves the stale live over the child (`mod.rs:2780-2808`).
    - The sync is silently reverted, and the old key is back in the DB.
  - Each sync also resets child-owned state. `to_claude_provider` and its siblings (`provider.rs:870, 917, 982`) set
    `meta: self.meta.clone()`, `sort_index: self.sort_index` and `created_at`, and the DAO update branch writes them
    (`database/dao/providers.rs:204-241`). A child's `commonConfigEnabled`, usage script and drag-sorted position are
    wiped (`is_current` and `in_failover_queue` are preserved by `save_provider`).
  - Deletion skips the current-provider guard of `ProviderService::delete` (`mod.rs:2564-2571`). `delete_universal`
    (`mod.rs:4035-4059`) and the "app disabled" branches of the sync call `let _ = state.db.delete_provider(..)`
    directly, so the current child can be deleted while live still points at it.
- **Proposed solution**:
  1. Extract the `if is_current { .. }` block of `ProviderService::update` (`mod.rs:2434-2500`) into
     `pub(crate) fn apply_current_provider_to_live(state, app_type: &AppType, provider: &Provider) -> Result<(), AppError>`,
     with identical behaviour:
     - takeover owns live (live backup or placeholders): `update_live_backup_from_provider` (ClaudeDesktop writes
       directly), then the proxy-running refresh for Claude/Codex;
     - otherwise: `write_live_with_common_config` plus `McpService::sync_enabled_for_app` (warn on failure).
     `update` calls the helper; its behaviour does not change.
  2. In `sync_universal_to_apps`, fold the three copies into one loop over `[(AppType::Claude, to_claude_provider()), ..]`:
     - Existing child: merge `settings_config` as today. Keep the child's `meta`, `sort_index` and `created_at`.
       Keep the child's `icon`/`icon_color` only when the universal value is `None`. Overwrite `name`, `notes`,
       `website_url`, `category` and the merged settings.
     - `state.db.save_provider(..)?`; a DB error aborts as today.
     - If `get_effective_current_provider(app) == Some(child.id)`, call `apply_current_provider_to_live`. On error,
       record `"{app}: {err}"` and continue with the next app.
     - After the loop, if any live refresh failed, return `Err(AppError::Message(..joined..))`. The DB changes stay,
       as in `update`. The return type stays `Result<bool, AppError>`.
  3. Current-child guard:
     - Add `fn is_provider_current(state, app_type, id) -> Result<bool, AppError>` (local settings current OR DB current:
       exactly the check in `delete`) and use it in `delete`.
     - Replace `delete`'s `AppError::Message("无法删除当前正在使用的供应商")` with
       `AppError::localized("provider.delete_current_forbidden", "无法删除当前正在使用的供应商", "Cannot delete the provider that is currently in use")`.
       The existing test (`tests/provider_service.rs:3247-3266`) already accepts `Localized`.
     - `delete_universal`: before deleting anything, if any enabled child is current, return that error. Nothing is deleted.
     - The "app disabled" branch of the sync: if that child is current, do not delete it. Log a warning and leave it
       as an ordinary provider. Otherwise delete as today.
- **Acceptance criteria**:
  - A universal provider U has an enabled Claude child that is current. After changing U's `apiKey` and syncing,
    `~/.claude/settings.json` has the new `env.ANTHROPIC_AUTH_TOKEN`. Switching to another Claude provider afterwards
    leaves the new key in the DB child.
  - Under takeover (a live backup row exists), sync updates the backup and leaves `settings.json` untouched.
  - A non-current child's sync writes no live file.
  - A child's `meta.commonConfigEnabled = true` and `sort_index` survive a sync; U's edited `notes` reach the child.
  - `delete_universal` with a current child returns `Err`; U and every child still exist.
  - Disabling Claude in U while its child is current: sync returns `Ok`, the child still exists and live is unchanged.
  - Tauri command names and return types (`bool`) do not change.
- **Test plan**:
  - In `tests/provider_service.rs` (`support::lock_test_mutex`, `reset_test_fs`, `create_test_state`; mirror the
    existing `update`-under-takeover tests for the live-backup setup), add:
    - `universal_sync_rewrites_live_for_current_child`
    - `universal_sync_then_switch_keeps_new_key`
    - `universal_sync_under_takeover_updates_backup_only`
    - `universal_sync_non_current_child_does_not_touch_live`
    - `universal_sync_preserves_child_meta_and_sort_index`
    - `delete_universal_refuses_when_child_is_current`
    - `universal_sync_disabling_app_keeps_current_child`
  - Run `cargo test --test provider_service universal` and `cargo test --test provider_service delete`.
- **Risks / compat**:
  - Live is now written on sync, which is what the confirmation dialog already promises (`UniversalProviderPanel.tsx:305-312`).
  - Universal `meta` no longer overwrites an existing child's `meta`. Panel-created universal providers have `meta: None`,
    so nothing useful is lost.
  - The live write runs in a sync command on the main thread and uses `block_on` for the takeover checks, like `update`.
- **Depends on**: none (CONFIG-17 later wraps `apply_current_provider_to_live` in the switch lock)
- **Review notes**:
  - Both skeptics confirmed the stale-live revert and the meta reset.
  - Corrections applied: sync is not run after every save; the `provider.delete_current_forbidden` key did not exist
    (it is now created and used by `delete` too); `notes` is a universal-form field
    (`UniversalProviderFormModal.tsx:200-201`), so the child must not keep its own notes; "return warnings"
    contradicted the unchanged `bool` (now: aggregated `Err` after all apps).
  - Changed: go through the same helper as `update` instead of `sync_current_provider_for_app`, so the proxy-active
    label refresh also happens (skeptic 1). Dropped the move to `universal.rs` (churn in a file CONFIG-15/17/26 edit).
  - Implementer: do not call `ProviderService::update` for children; it validates and normalizes differently and
    would change today's save semantics.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="config-17"></a>

### CONFIG-17: Serialize update/sync live writes with the per-app switch lock, share the lock across AppState instances and dedupe takeover checks
- **Origin**: backlog CONFIG-17
- **Type**: fix
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/services/provider/mod.rs, src-tauri/src/services/provider/live.rs, src-tauri/src/services/proxy.rs, src-tauri/src/store.rs, src-tauri/src/commands/sync_support.rs, src-tauri/src/commands/import_export.rs, src-tauri/src/commands/s3_sync.rs, src-tauri/src/commands/webdav_sync.rs
- **Problem**:
  - `switch` serializes provider writes and takeover toggles per app, but it reads the providers snapshot
    (`get_all_providers`, `mod.rs:2650`) before it takes `lock_switch_for_app` (`:2675-2684`).
  - Four other paths decide between "takeover owns live" and "direct write", then write live without the lock:
    - `update` (`mod.rs:2434-2500`)
    - `sync_current_provider_for_app` (`mod.rs:2900-2947`)
    - `sync_current_provider_for_app_respecting_takeover` (`live.rs:1383-1436`)
    - `reapply_current_codex_official_live` (`mod.rs:58-108`)
    Only the takeover branch locks, inside `update_live_backup_from_provider` (`proxy.rs:2286-2294`). Any of them can
    race `set_takeover_for_app` (which holds the lock from `proxy.rs:735`) and overwrite a freshly taken-over live file
    with direct credentials while the restore backup still holds the old config.
  - The ownership check (live backup exists || `detect_takeover_in_live_config_for_app`) is copied 5 times
    (`mod.rs:74-81`, `:2443-2454`, `:2689-2697`, `:2919-2928`, `live.rs:1407-1414`).
  - The switch locks are per `ProxyService` instance. `ProxyService::new` builds `SwitchLockManager::new()`
    (`proxy.rs:79`), and `AppState::new` builds a new `ProxyService` (`store.rs:14-22`). The restore and import paths
    build a fresh `AppState::new(db)` (`commands/sync_support.rs:11`, `commands/import_export.rs:66`), so a post-restore
    `sync_current_to_live` never contends with the main state's lock.
- **Proposed solution**:
  1. Add `pub(crate) fn live_owned_by_takeover(state, app: &AppType) -> bool` and replace all 5 copies.
  2. Add `pub(crate) fn write_current_provider_live_locked(state, app, provider) -> Result<(), AppError>` for callers
     that already hold the app's lock:
     - takeover owns live: `update_live_backup_from_provider_inner` (make it `pub(crate)`, `proxy.rs:2297`), or
       `write_live_with_common_config` for ClaudeDesktop as today, followed by the existing proxy-running refresh
       (`sync_claude_live_from_provider_while_proxy_active` / `sync_codex_live_from_provider_while_proxy_active`,
       `proxy.rs:343, 360`; they do not take the lock, so calling them under it is safe);
     - otherwise: `write_live_with_common_config`.
     If CONFIG-21 has landed, this is its extracted `apply_current_provider_to_live` with the lock added around it.
  3. Add `fn with_switch_lock<T>(state, app, f: impl FnOnce() -> T) -> T`. For Claude, Codex, Gemini and GrokBuild it
     uses `futures::executor::block_on(lock_switch_for_app)`, as `switch` does. Other apps run unlocked. Use it in
     `update`, in both `sync_current_provider_for_app*` and in `reapply_current_codex_official_live`, around
     "re-read the current provider, decide, write". Inside the lock, load the current provider with
     `state.db.get_provider_by_id` (not `get_all_providers`).
  4. In `switch`, take the lock before `get_all_providers`. The lock depends only on `app_type`, and the OMO and
     ClaudeDesktop early returns are for unlocked apps.
  5. Share the locks: `SwitchLockManager` already derives `Clone` (`proxy/switch_lock.rs:13`). Add
     `ProxyService::switch_locks() -> SwitchLockManager` and `AppState::new_with_switch_locks(db, locks)`. Change
     `run_post_import_sync(db, locks)` and `sync_current_providers_live` to pass `state.proxy_service.switch_locks()`,
     and update the 3 callers (`import_export.rs:51`, `s3_sync.rs:130`, `webdav_sync.rs:138`).
  6. Comment the lock order: the switch lock (tokio) is always taken before `openclaw_write_lock`,
     `hermes_write_lock` or CONFIG-25's `opencode_write_lock` (std).
- **Acceptance criteria**:
  - Every live-writing path for Claude, Codex, Gemini and GrokBuild runs under that app's switch lock, including the
    post-restore sync.
  - One ownership-check implementation remains: `grep -rn "detect_takeover_in_live_config_for_app" src-tauri/src/services/provider`
    shows exactly one call.
  - The MCP re-projection behaviour of each caller is unchanged. The existing takeover tests and
    `tests/provider_service.rs` pass.
- **Test plan**:
  - In `services/provider/mod.rs` tests, add `update_current_provider_waits_for_switch_lock`. The provider is the
    effective current one and there is no live backup. Hold `lock_switch_for_app("claude")` on a tokio runtime and run
    `update` on a std thread. Live is unchanged after 200 ms; after release and join (generous timeout), live is written.
  - In `store.rs` tests (or `commands/sync_support.rs`), add `post_import_state_shares_switch_locks`: while the main
    state holds the lock, `lock_switch_for_app` on the state built by `new_with_switch_locks` does not complete within
    100 ms (`tokio::time::timeout`).
  - Run `cargo test --lib services::provider`, `cargo test --lib store` and `cargo test --test provider_service`.
- **Risks / compat**:
  - Deadlock if a callee locks again. Only `update_live_backup_from_provider` does, so use `_inner` under the lock.
  - `update` now blocks the main thread while `set_takeover_for_app` holds the lock across a proxy start. `switch`
    already does this.
- **Depends on**: CONFIG-21 (ordering only: it extracts the helper this ticket locks; if CONFIG-21 is dropped, lock the inline block in `update` instead)
- **Prior review notes**:
  - The race is real but unlikely, hence P2.
  - The two sync functions are not duplicates. The `mod.rs` one routes additive apps and re-projects MCP; the
    `live.rs` one leaves MCP to `sync_current_to_live`. Share only the locked write helper and keep both.
  - Keep CONFIG-06's ClaudeDesktop platform skip in the `live.rs` function.
- **Review notes**:
  - Both skeptics confirmed it. `SwitchLockManager` already derives `Clone`, so step 5 is only the accessor and the
    constructor; `switch_lock.rs` leaves the file list.
  - The proxy-active refresh functions do not lock, so only `update_live_backup_from_provider` must move to `_inner`.
  - Added: load the provider by id inside the lock. This takes over CONFIG-26's four live call sites
    (`live.rs:1369, 1402`, `mod.rs:63, 2914`).
  - The 200 ms check is a negative timing check; keep it, with a generous join timeout so it cannot flake.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="config-22"></a>

### CONFIG-22: Strip credentials and model/endpoint keys from the Gemini common config extractor
- **Origin**: new
- **Type**: security
- **Priority**: P1
- **Effort**: S
- **Files**: src-tauri/src/services/provider/mod.rs, src-tauri/src/lib.rs
- **Problem**:
  - `extract_gemini_common_config` (`services/provider/mod.rs:3384-3409`) skips only two keys:
    `if key == "GOOGLE_GEMINI_BASE_URL" || key == "GEMINI_API_KEY" { continue; }`. Every other non-empty `.env` value
    goes into the snippet, including `GOOGLE_API_KEY`, `GOOGLE_APPLICATION_CREDENTIALS`, any `*_TOKEN`, and
    `GEMINI_MODEL`, which every preset sets (`geminiProviderPresets.ts:62, 80, 98, ...`).
  - The Claude extractor already strips credentials with `is_sensitive_config_key` (`mod.rs:3177-3214`) plus a list of
    model and endpoint keys (`:3223-3243`).
  - Two paths store the result:
    - At startup, `initialize_common_config_snippets` (`lib.rs:1799-1847`) extracts from the live `.env` for every app
      whose snippet is missing and not cleared (`database/dao/settings.rs:92-95`), on every start until a non-empty
      snippet is stored.
    - The "Extract" button saves immediately (`useGeminiCommonConfig.ts:495-517`).
  - For Gemini the snippet wins over the provider (`json_deep_merge(env, &source)`, `live.rs:792-800`). The new-provider
    form turns common config on by default when a snippet exists, and `applySnippetToEnv` overwrites the preset's env
    keys (`useGeminiCommonConfig.ts:132-143, 291-312`). So:
    - a first-run `GEMINI_MODEL` replaces the model of every newly created Gemini provider, and of existing providers
      that opted in;
    - a Google API key or credentials path is copied into the snippet (DB, exports, WebDAV/S3 sync) and into the
      `.env` of every opted-in third-party provider.
- **Proposed solution**:
  1. In `extract_gemini_common_config`, drop a key when `Self::is_sensitive_config_key(key)` is true (this covers
     `GEMINI_API_KEY`, `GOOGLE_API_KEY`, `GOOGLE_APPLICATION_CREDENTIALS`, `*_TOKEN`) or when it is in a new
     `const GEMINI_PROVIDER_SPECIFIC_EXCLUDES: &[&str] = &["GOOGLE_GEMINI_BASE_URL", "GEMINI_MODEL", "GOOGLE_CLOUD_PROJECT", "GOOGLE_CLOUD_LOCATION", "GOOGLE_GENAI_USE_VERTEXAI"]`.
  2. Update the doc comment. Say that `GOOGLE_CLOUD_PROJECT` is excluded conservatively (it is account-scoped).
  3. Do not migrate stored snippets (a user may have added these keys on purpose). Optional, at most 15 lines: in
     `initialize_common_config_snippets`, when a stored Gemini snippet is not re-extracted, log one `warn` listing the
     **names** (never values) of keys the new extractor would drop.
- **Acceptance criteria**:
  - Extracting from `{env:{GEMINI_API_KEY:"k", GOOGLE_API_KEY:"g", GOOGLE_APPLICATION_CREDENTIALS:"/p", GEMINI_MODEL:"m", GOOGLE_GEMINI_BASE_URL:"u", HTTPS_PROXY:"http://p"}}`
    returns exactly `{"HTTPS_PROXY":"http://p"}`.
  - `extract_common_config_snippet_from_settings(AppType::Gemini, ..)`, the function the startup path calls
    (`lib.rs:1819`), returns no sensitive or model key.
  - The Claude and Codex extractors are unchanged (their existing tests pass).
- **Test plan**:
  - In `services/provider/mod.rs` tests, add:
    - `gemini_extract_strips_credentials_and_model`
    - `gemini_extract_keeps_shareable_keys`
    - `gemini_extract_from_settings_uses_same_filter` (through `extract_common_config_snippet_from_settings`)
  - Run `cargo test --lib extract`.
- **Risks / compat**: Stored snippets are not changed; only new extractions differ. No visibility change is needed:
  `is_sensitive_config_key` is reachable as `Self::` from the same `impl`.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the bug and found it worse than stated (the form default-enables the snippet for new
    providers and overwrites preset values).
  - Correction applied: existing providers only use the snippet if they opt in or already contain its keys
    (`live.rs:678-693`). Whether Gemini CLI then sends `GOOGLE_API_KEY` to a third-party base URL is not verifiable,
    so the security claim is "secret spreading", not exfiltration.
  - Skeptic 2 suggested P2. P1 is kept because the wrong-model override is user-visible on every newly created
    Gemini provider, and the fix is S with no compat risk.
  - Dropped the integration test of `lib.rs` (not callable from tests); the startup path is covered through the
    function it calls.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="config-15"></a>

### CONFIG-15: Backfill external live edits before rewriting live when the common config snippet changes
- **Origin**: backlog CONFIG-15
- **Type**: fix
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/commands/config.rs, src-tauri/src/services/provider/mod.rs, src-tauri/src/services/provider/live.rs, src-tauri/tests/provider_service.rs
- **Problem**:
  - `set_common_config_snippet` (`commands/config.rs:306-376`) reads the old snippet, runs
    `migrate_legacy_common_config_usage`, stores the new snippet, then calls
    `ProviderService::sync_current_provider_for_app` (`:348`, `services/provider/mod.rs:2900-2947`).
  - That rewrites `~/.claude/settings.json`, Codex `config.toml`/`auth.json` or Gemini `.env`/`settings.json` from the
    DB copy of the current provider. For Claude the write replaces the whole file (`live.rs:1162-1165`). Unlike
    `switch` (`mod.rs:2775-2808`), nothing is backfilled first.
  - Edits that Claude Code or Codex made to live since the last switch are lost: plugin enables, permission rules,
    `/model`, hooks. The next switch-away backfill then saves the truncated live into the DB, which makes the loss
    permanent.
  - This happens when the snippet is saved from the Add dialog or from a non-current provider's dialog. The
    current-provider edit dialog loads live (`EditProviderDialog.tsx:100-125`, skipped under takeover), so saving that
    dialog keeps the edits.
  - The Claude snippet editor still calls `setCommonConfigSnippet` on every valid keystroke without awaiting it
    (`useCommonConfigSnippet.ts:270-284`); FEARCH FU-03 fixes that on the frontend.
  - The only tests are the validation tests (`commands/config.rs:378-398`).
- **Proposed solution**:
  1. Move the command body into `ProviderService::set_common_config_snippet(state, app_type: &str, snippet: String)
     -> Result<(), AppError>`. The command becomes a thin wrapper. For `claude`, `codex` and `gemini` it awaits
     `state.proxy_service.lock_switch_for_app(app)` and holds the guard for the whole call. Inside, only non-locking
     helpers may be used: CONFIG-17's `write_current_provider_live_locked` and `update_live_backup_from_provider_inner`.
  2. Order inside the lock:
     - (a) Validate the new snippet and read the old one.
     - (b) Backfill. Do this only when there is an effective current provider, `live_owned_by_takeover` (CONFIG-17) is
       false and `read_live_settings(app)` is `Ok`:
       - Compute `candidate = strip_common_config_from_live_settings(db, app, provider, live)`. It still uses the
         **old** snippet, and it already normalizes Codex `mcp_servers`, the catalog pointer, the unified session
         bucket and the bearer token (`live.rs:864-904, 969-1040`).
       - Compare `candidate` with `provider.settings_config` by parsed value. For Claude and Gemini, use JSON `Value`
         equality. For Codex, compare `auth` as a `Value` and `config` as parsed `toml::Table`, falling back to string
         equality if either side fails to parse.
       - Only if they differ, call a new `fn backfill_provider_from_live(state, app, provider, candidate)` that saves
         it. Extract it from `switch` (`mod.rs:2795-2808`) and reuse it there.
       - Do not call `sync_common_config_snippet_from_live`, because the user is setting the snippet explicitly. Log
         backfill errors and continue.
     - (c) Run `migrate_legacy_common_config_usage(old)` only when the old snippet was non-empty (unchanged).
     - (d) Save the snippet and the cleared flag (unchanged).
     - (e) Write live through `write_current_provider_live_locked` (takeover-aware).
     - (f) Re-project MCP only for Codex, whose MCP tables live in the rewritten `config.toml`. Claude's MCP lives in
       `~/.claude.json`, and Gemini's `settings.json` keeps `mcpServers` through the merge in `write_gemini_live`.
  3. The OMO and OMO Slim branches of the command do not change.
- **Acceptance criteria**:
  - After an external edit to live (`"enabledPlugins": {"x": true}` added to `~/.claude/settings.json`), saving a new
    snippet keeps the key both in live and in the DB provider.
  - Keys removed from the snippet disappear from live and are not saved into the provider.
  - When live already matches the provider (no external edit), `save_provider` is not called for the current
    provider (Claude and Codex), and its `settings_config` is unchanged after 3 saves.
  - Under takeover, nothing is backfilled, and the restore backup is updated as before.
  - For Codex, an official `auth.json` is never copied into a third-party provider (the backfill goes through
    `restore_live_settings_for_provider_backfill`).
- **Test plan**:
  - In `tests/provider_service.rs`, call the new service function directly and add:
    - `set_common_config_snippet_preserves_external_live_edits_claude`
    - `set_common_config_snippet_preserves_external_live_edits_codex`
    - `set_common_config_snippet_removes_dropped_snippet_keys`
    - `set_common_config_snippet_skips_backfill_when_live_unchanged` (Claude and Codex)
    - `set_common_config_snippet_under_takeover_updates_backup_only`
  - Keep the existing validation tests in `commands/config.rs`.
  - Run `cargo test --test provider_service common_config` and `cargo test --lib commands::config`.
- **Risks / compat**:
  - A snippet save now waits for an in-flight switch or takeover toggle. This is intended.
  - The tokio switch mutex is not reentrant: never call a locking helper while holding it.
  - FEARCH FU-03 removes the per-keystroke saves; this ticket is still needed for a single save.
- **Depends on**: CONFIG-17
- **Prior review notes**:
  - The mechanism was confirmed. The impact is narrower because the current-provider edit dialog restores edits.
  - Unserialized fire-and-forget saves made an unlocked backfill dangerous (a backfill under a stale snippet would
    store old snippet keys in the provider). Hence the lock, backfill-only-on-difference, and backfill before the
    legacy migration.
- **Review notes**:
  - Skeptic 1: GrokBuild is irrelevant (the command only handles claude/codex/gemini, and Grok has no common config,
    `live.rs:803-807`). Removed.
  - Skeptic 1: comparing live with `build_effective_settings_with_common_config` would almost never match for Codex,
    because live carries `[mcp_servers]`, `model_catalog_json`, the web_search override and possibly
    `experimental_bearer_token`. Changed to compare the backfill candidate with the stored provider, which reuses
    the existing normalization.
  - Narrowed the MCP re-projection to Codex only.
  - Implementer: do not change `switch`'s backfill behaviour beyond extracting the helper. `switch` still calls
    `sync_common_config_snippet_from_live` before backfilling.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="config-12"></a>

### CONFIG-12: Take at most one OpenClaw/Hermes backup per file during a bulk live sync, so the pre-sync snapshot survives
- **Origin**: backlog CONFIG-12
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/config.rs, src-tauri/src/services/provider/live.rs, src-tauri/src/openclaw_config.rs, src-tauri/src/hermes_config.rs
- **Problem**:
  - `sync_current_to_live` (`services/provider/live.rs:1446-1497`) writes every additive provider one by one in
    `sync_all_providers_to_live` (`:1321-1353`). It then projects MCP servers per server (`McpService::sync_all_enabled`,
    `:1474`), which for Hermes rewrites `config.yaml` once per server
    (`mcp/hermes.rs:188` → `hermes_config::update_mcp_servers_yaml`).
  - Every changing write backs up the *intermediate* state first:
    - OpenClaw: `OpenClawConfigDocument::save` → `create_openclaw_backup(source)` (`openclaw_config.rs:362-366`).
      Unchanged writes already skip (`:347-359`).
    - Hermes: `write_yaml_section_to_config_locked` → `create_hermes_backup(&raw)` (`hermes_config.rs:449-457`).
      Unchanged writes already skip (`:449-451`).
  - Each backup prunes to `effective_backup_retain_count()` files (default 10, `settings.rs:1350-1360`), oldest first
    (`openclaw_config.rs:451-481`, `hermes_config.rs:387-416`).
  - Production callers: SQL import (`commands/import_export.rs:51`), S3 restore (`commands/s3_sync.rs:130`) and
    WebDAV restore (`commands/webdav_sync.rs:138`), all via `run_post_import_sync` (`commands/sync_support.rs:10-18`),
    plus "sync current providers" (`commands/import_export.rs:63-77`).
  - A restore that changes 10 or more OpenClaw or Hermes entries evicts the true pre-restore snapshot, which is the
    one backup the user needs to undo the restore.
- **Proposed solution**:
  1. In `config.rs`, add a thread-local batch scope:
     - `pub struct LiveBackupBatch` (RAII; a depth counter so scopes nest) created by `LiveBackupBatch::begin()`.
     - `pub fn live_backup_allowed(label: &'static str) -> bool`. Outside a batch it always returns `true`. Inside a
       batch it returns `true` the first time per label and records the label, and `false` afterwards. The set is
       cleared when the outermost scope drops.
  2. Before calling `create_openclaw_backup` (in `save`) and `create_hermes_backup` (in
     `write_yaml_section_to_config_locked`), check `live_backup_allowed("openclaw")` / `("hermes")`. When it returns
     `false`, skip the backup and report `backup_path: None`.
  3. Open one `LiveBackupBatch` at the top of `sync_current_to_live`, so it covers the provider loop **and** the MCP
     and skill projection that follow on the same thread.
  4. The first changing write in a batch backs up the file as it was before the batch. A batch in which nothing
     changes creates no backup.
- **Acceptance criteria**:
  - Seed live with 1 OpenClaw provider and the DB with 12 different live-managed ones. One `sync_current_to_live`
    creates exactly one new file in `~/.cc-switch/backups/openclaw`, and its bytes equal the pre-sync file. The same
    holds for Hermes, including when MCP servers are projected into `config.yaml` in the same call.
  - A `sync_current_to_live` that changes nothing creates no backup.
  - A single provider write outside a batch still creates a backup.
  - A write from another thread while a batch is open still creates a backup.
- **Test plan**:
  - In `services/provider/mod.rs` tests (helpers `with_test_home` `:226`, `openclaw_provider` `:314`,
    `hermes_provider` `:336`), add:
    - `bulk_sync_openclaw_creates_single_pre_sync_backup`
    - `bulk_sync_hermes_creates_single_pre_sync_backup`
    - `bulk_sync_without_changes_creates_no_backup`
    - `single_openclaw_write_still_backs_up`
  - In `config.rs` tests, add `live_backup_batch_is_thread_local_and_nests`.
  - Run `cargo test --lib bulk_sync`, `cargo test --lib live_backup_batch` and `cargo test --lib hermes_config openclaw_config`.
- **Risks / compat**: Backup filenames do not change. A panic inside the batch drops the guard. The batch relies on
  the bulk sync being single-threaded; document that in the guard's doc comment.
- **Depends on**: none
- **Prior review notes**:
  - The real value is keeping the undo snapshot, not performance.
  - "Suppress backups during a batch" was chosen over batched writers, which would need upsert semantics, a
    per-entry `ensure_provider_writable` for Hermes and a refactor of `write_live_snapshot`.
  - If CONFIG-18 lands first, the check goes into its shared helper.
- **Review notes**:
  - Skeptics confirmed the problem. Skeptic 1 proposed "first changing write takes the backup, later writes skip"
    instead of "unconditional pre-sync backup + suppression". This avoids an extra backup (and an eviction) on a no-op
    restore and drops the "file exists and non-empty" special case. Adopted.
  - New finding: the Hermes MCP projection in the same `sync_current_to_live` call also creates one backup per
    changed server. So the batch must wrap the whole `sync_current_to_live`, not only `sync_all_providers_to_live`.
  - Priority lowered to P3 (needs 10 or more changed entries in one restore).
  - Pitfall: never hold the batch across threads or across an `await`. CONFIG-25 (OpenCode backups) must call
    `live_backup_allowed("opencode")` through CONFIG-18's helper.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="config-33"></a>

### CONFIG-33: Cover additive-app delete and remove-from-live paths (OpenCode, OpenClaw, Hermes, OMO) with service tests
- **Origin**: new
- **Type**: test
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/services/provider/mod.rs
- **Problem**:
  - `ProviderService::delete` for additive apps (`mod.rs:2512-2562`) and `remove_from_live_config` (`mod.rs:2576-2635`)
    have no tests. The only service delete tests cover Codex and Claude (`tests/provider_service.rs:3145, 3206, 3247`),
    and no test calls `remove_from_live_config`.
  - They hold risky logic:
    - The non-OMO path removes the entry from live first, then deletes the DB row (`:2541-2560`).
    - `check_live_config_exists` (`:2116-2126`) treats a `Some(false)` flag only as a hint and swallows read errors in
      that case, but propagates them when the flag is `None`.
    - The OMO branch deletes the DB row, then deletes the OMO config file only if that provider was current
      (`:2519-2537`). `OmoService::delete_config_file` also removes the OMO plugin entries from `opencode.json` (`omo.rs:213`).
    - `remove_from_live_config` rewrites or deletes the OMO file depending on whether another provider is still
      current (`:2597-2607`), then flips `live_config_managed` to `false` (`:2626-2629`).
    - Hermes `remove_provider` refuses entries that exist only in the read-only `providers:` dict
      (`ensure_provider_writable`, `hermes_config.rs:735-746`); the delete path propagates that before the DB delete.
  - A regression would leave a deleted provider's API key in `opencode.json`, `openclaw.json` or `config.yaml`, or
    delete the OMO config of a still-active provider, and nothing would catch it.
- **Proposed solution**: Characterization tests only (no behaviour change). If a test exposes a bug, file it and mark
  the test `#[ignore = "<bug id>"]`.
- **Acceptance criteria**: These tests exist and pass:
  - `delete_opencode_provider_removes_live_entry_then_db_row`
  - `delete_openclaw_provider_with_stale_unmanaged_flag_still_removes_live_entry` (flag `Some(false)`, entry in live)
  - `delete_additive_provider_keeps_db_row_when_live_unreadable` (flag `None`, unparseable `opencode.json` → `Err`, row kept)
  - `delete_hermes_provider_removes_custom_providers_entry`
  - `delete_hermes_dict_only_provider_returns_err_and_keeps_row`
  - `delete_current_omo_provider_deletes_omo_config_file_and_plugin` (also asserts the OMO plugin entry is gone from `opencode.json`)
  - `delete_non_current_omo_provider_keeps_omo_config_file`
  - `remove_from_live_config_marks_unmanaged_and_keeps_db_row` (OpenClaw)
  - `remove_from_live_config_omo_deletes_file_when_no_current_left`
  - `remove_from_live_config_rejects_claude`
- **Test plan**:
  - Add the tests to the `#[cfg(test)]` module of `services/provider/mod.rs`, which already has `with_test_home`
    (`:226`), `openclaw_provider` (`:314`), `hermes_provider` (`:336`) and `opencode_provider` (`:362`). Add only a
    small OMO fixture (provider with `category: "omo"` plus `set_omo_provider_current`).
  - Run `cargo test --lib services::provider::tests::delete_` and `cargo test --lib services::provider::tests::remove_from_live`.
- **Risks / compat**: Test-only. Out of scope but worth noting: the backend does not stop removing the OpenClaw or
  Hermes default-model provider; only the UI disables the button (`ProviderActions.tsx:146-151`).
- **Depends on**: none (if CONFIG-25 lands first, its lock must not change these assertions)
- **Review notes**:
  - Both skeptics confirmed it. Corrected: the `opencode_provider` fixture already exists. Added the OMO plugin
    assertion (skeptic 1) and the Hermes dict-only test (skeptic 2).
  - Implementer: if the Hermes dict-only case does not behave as described (`Err`, row kept), pin the actual
    behaviour and file a bug instead of changing code here.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="config-23"></a>

### CONFIG-23: Keep comments and blank lines that precede the next Hermes top-level section when replacing a section
- **Origin**: new
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/hermes_config.rs
- **Problem**:
  - `find_yaml_section_range` (`hermes_config.rs:270-295`) ends a section at the next top-level key line.
    `is_top_level_key_line` (`:248-262`) rejects `#` and blank lines, so the comment block and blank lines above the
    next key belong to the previous section. The test `find_section_with_comments_between` (`:1303-1321`) asserts this.
  - `replace_yaml_section` (`:328-360`) writes `raw[..start] + serialized + remove_all_sections(raw[end..])`, and the
    serialized YAML never contains comments. So the header comment of the following section is deleted:
    `"model:\n  default: a\n\n# Agent settings\nagent:\n  max_turns: 1\n"` becomes
    `"model:\n  default: b\nagent:\n  max_turns: 1\n"`.
  - Every switch rewrites `model` (`apply_switch_defaults`, `:932-952`); provider add, edit and delete rewrite
    `custom_providers`; MCP sync rewrites `mcp_servers`. Hermes' example config uses column-0 comment banners above
    sections, so each cc-switch action eats the banner of whichever section follows. The per-write backup is rotated
    away after 10 writes.
- **Proposed solution**:
  1. Add `fn trim_trailing_detached_block(raw: &str, start: usize, end: usize) -> usize`. Walking back line by line from
     `end`, it skips lines that are empty, whitespace-only (including a lone `\r`) or whose first non-whitespace
     character is `#`, at any indentation. It stops at the first content line, never returns a position before the
     end of the section's key line, and always returns a line start.
  2. Apply it in `find_yaml_section_range` to both the next-key end and the EOF end, so trailing comments at EOF
     survive too.
  3. Keep `remove_all_sections` on `find_yaml_section_range` (it inherits the new boundary). In
     `deduplicate_top_level_keys` pass 2 (`:200-228`), use the same helper when dropping a duplicate section, and keep
     its comment ("matching find_yaml_section_range") true.
  4. `serialize_yaml_section` output always ends with `\n`; keep the existing separator logic.
  5. Update `find_section_with_comments_between`: the `model` range is now exactly `"model:\n  default: gpt-4\n"`, and
     the remainder starts with `"\n# This is a comment\n  # indented comment\n\nagent:"`.
- **Acceptance criteria**:
  - Replacing `model` with `{default: b}` in `"model:\n  default: a\n\n# Agent settings\nagent:\n  max_turns: 1\n"`
    gives `"model:\n  default: b\n\n# Agent settings\nagent:\n  max_turns: 1\n"`.
  - The CRLF variant keeps `"# Agent settings\r\nagent:"`.
  - A trailing comment after the last section survives a replace of that section.
  - A comment between two content lines inside the replaced section is still dropped (known limitation; documented).
  - The CRLF and duplicate-section tests (`find_section_handles_crlf`, `replace_section_in_crlf_config_replaces_in_place`,
    `replace_section_removes_residual_duplicates`, `remove_all_sections_strips_every_occurrence`) pass, and the healed
    output still parses.
- **Test plan**:
  - In `hermes_config.rs` tests, add:
    - `replace_section_keeps_next_section_header_comment`
    - `replace_section_keeps_blank_line_separator`
    - `replace_section_crlf_keeps_header_comment`
    - `replace_last_section_keeps_trailing_comment`
    - `remove_duplicate_section_keeps_following_header`
  - Update `find_section_with_comments_between` as specified above.
  - Run `cargo test --lib hermes_config`.
- **Risks / compat**: Comment lines at the end of a section (for example a commented-out entry) now stay in place after
  the re-serialized section instead of being deleted. That is the intended direction (nothing is lost). A `|+`
  block scalar's trailing blank lines stay outside the replaced range, which is harmless.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed it (skeptic 1 traced the example by hand).
  - Both flagged that the existing fixture's indented comment would stop a "column-0 only" walk-back. Decision: the
    walk-back treats comments at any indentation as detached, which preserves more. The new boundary is spelled out
    so the implementer does not invent another one.
  - Extended to EOF and to the dedupe pass for consistency (same helper, same data-loss class).
- **Verdict**: ACCEPT_WITH_CHANGES

---
