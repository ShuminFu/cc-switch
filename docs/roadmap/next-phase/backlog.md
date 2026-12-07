# Backlog — reviewed and accepted, deferred past this phase

These tickets survived cross-review but fell below the 100-ticket cut (lower value per effort, P3, or depending on deferred work). They keep their full reviewed text so a later phase can pick them up directly.

The last section, [Follow-ups found during implementation](#follow-ups-found-during-implementation), adds 45
verified open items that came up while the 100 tickets were implemented, reviewed and audited (see
[STATUS.md](STATUS.md)).

**Superseded by v3.19:** every open item on this page (the deferred tickets and FU-01..FU-45) was carried into
the v3.19 plan, re-validated against the code at `8e8ebd9` and cross-reviewed again. See
[../v3.19/README.md](../v3.19/README.md) for the selected tickets and [../v3.19/backlog.md](../v3.19/backlog.md)
for the rest; the current text of each item is there, not here.

| Ticket | Type | Priority | Effort | Value | Title |
|---|---|---|---|---|---|
| [CONFIG-12](#config-12) | fix | P2 | S | 3 | Take one backup per additive live file during bulk sync instead of one per provider |
| [CONFIG-15](#config-15) | fix | P2 | M | 2 | Backfill external live edits before rewriting live when the common config snippet changes |
| [CONFIG-17](#config-17) | fix | P2 | M | 2 | Serialize update/sync live writes with the per-app switch lock and dedupe takeover checks |
| [CONFIG-18](#config-18) | refactor | P3 | M | 2 | Share live-config backup rotation (OpenClaw/Hermes/OpenCode) and delete dead config code |
| [DATA-06](#data-06) | perf | P2 | M | 2 | Write each file's session-usage rows in chunked transactions and retry files only on transient DB errors |
| [DATA-08](#data-08) | perf | P2 | S | 3 | Restore preserved local tables in one transaction with a reused statement during sync import |
| [DATA-12](#data-12) | perf | P3 | S | 2 | Skip already-synced Claude JSONL lines without decoding them, and rescan truncated files safely |
| [DATA-14](#data-14) | security | P3 | S | 2 | Detect balance / coding-plan providers by URL host, not substring |
| [DATA-15](#data-15) | fix | P2 | S | 2 | Set busy_timeout on external OpenCode/Hermes SQLite connections and stop ignoring Hermes child-delete errors |
| [DATA-16](#data-16) | test | P2 | S | 2 | Add unit tests for subscription credential parsing and expiry logic |
| [DATA-17](#data-17) | test | P2 | S | 3 | Add schema parity and idempotency tests for the migration chain |
| [DEVEX-05](#devex-05) | refactor | P2 | S | 3 | Remove unused Rust crates and deduplicate major versions our manifest causes |
| [DEVEX-06](#devex-06) | devex | P2 | S | 3 | Make the declared MSRV true and run CI on the pinned toolchain with --locked |
| [DEVEX-07](#devex-07) | devex | P2 | M | 3 | Upgrade vitest to 3.2 so tests use the app's Vite, add coverage, and typecheck the config files |
| [DEVEX-09](#devex-09) | devex | P3 | S | 2 | Extend Prettier to tests and root config files |
| [DEVEX-10](#devex-10) | devex | P2 | M | 3 | Add the pnpm lint (ESLint) gate that CONTRIBUTING already promises |
| [DEVEX-11](#devex-11) | devex | P2 | M | 3 | Generate the updater latest.json with a tested script and fail the release on missing updater artifacts |
| [DEVEX-13](#devex-13) | security | P2 | S | 3 | Close latent secret-exposure gaps in the Vite config and workflows |
| [DEVEX-14](#devex-14) | test | P3 | S | 3 | Make unmocked Tauri commands fail loudly in tests and mock the remaining Tauri modules |
| [DEVEX-15](#devex-15) | fix | P3 | S | 3 | Restore main-window size and centering in tauri.windows.conf.json |
| [DEVEX-16](#devex-16) | docs | P3 | S | 3 | Fix contributor-facing drift in docs, the labeler, issue and PR templates, and stale config |
| [DEVEX-17](#devex-17) | refactor | P3 | S | 2 | Remove the broken icon scripts and unused npm dependencies; guard icon metadata with a test |
| [FEARCH-05](#fearch-05) | perf | P3 | M | 2 | Gate other apps' provider queries and common-config loaders in ProviderForm behind the active appId |
| [FEARCH-06](#fearch-06) | perf | P3 | M | 2 | Lazy-load secondary views and the provider dialogs to shrink the startup bundle |
| [FEARCH-11](#fearch-11) | i18n | P2 | S | 3 | Localize the provider form's zod validation messages and delete dead schema files |
| [FEARCH-12](#fearch-12) | fix | P3 | S | 2 | Make drag-sort optimistic with rollback and keep one provider comparator |
| [FEARCH-13](#fearch-13) | test | P2 | M | 3 | Add unit tests for the untested provider config helpers (common snippet, API key, wire_api) |
| [FEARCH-14](#fearch-14) | refactor | P3 | M | 2 | Extract ProviderForm's provider-meta assembly into a pure tested helper |
| [FEARCH-15](#fearch-15) | refactor | P3 | S | 3 | Deduplicate provider-key field UI and validation for OpenCode/OpenClaw/Hermes |
| [FEARCH-16](#fearch-16) | refactor | P3 | S | 2 | Resolve Add-dialog presets by the same ids as the forms and extract the new-provider payload builder |
| [FEARCH-18](#fearch-18) | refactor | P3 | M | 2 | Decompose App.tsx side effects into hooks and type the panel refs |
| [FEUX-16](#feux-16) | i18n | P2 | M | 3 | Format dates, numbers and relative times with the app UI language (usage + sessions + footers), and fix Japanese 億 |
| [FEUX-17](#feux-17) | fix | P2 | S | 2 | Validate auto-failover settings with a tested pure validator (idle timeout 0 or 60–600 s) and delete the dead CircuitBreakerConfigPanel |
| [FEUX-18](#feux-18) | feature | P3 | S | 2 | Add a search filter to the installed Skills and MCP server lists |
| [PROXYCORE-04](#proxycore-04) | security | P2 | S | 2 | Redact URL credentials, proxy userinfo and unbounded upstream bodies from proxy logs and error strings |
| [PROXYCORE-08](#proxycore-08) | fix | P3 | S | 2 | Strip hop-by-hop and Connection-nominated request headers before forwarding upstream |
| [PROXYCORE-09](#proxycore-09) | refactor | P3 | S | 2 | Remove the unused update_proxy_config command and its non-transactional restart path |
| [PROXYCORE-10](#proxycore-10) | fix | P3 | S | 2 | Serialize ProxyService::start so concurrent starts cannot double-bind |
| [PROXYCORE-13](#proxycore-13) | perf | P3 | M | 2 | Prepare upstream request bodies in place (filter, canonicalize, Copilot merge) |
| [PROXYCORE-14](#proxycore-14) | fix | P3 | S | 2 | Harden the passthrough SSE inspector: allocation-free field strip, flush the trailing event, bound the buffer |
| [PROXYCORE-17](#proxycore-17) | refactor | P3 | S | 2 | Remove dead proxy modules and re-exports |
| [PROXYXFORM-07](#proxyxform-07) | fix | P2 | M | 3 | Preserve typed function_call_output content items (text/images) on the Codex Responses→Chat path |
| [PROXYXFORM-10](#proxyxform-10) | fix | P2 | M | 3 | Normalize tool definitions and tool_choice for Chat / Responses / Gemini conversions |
| [PROXYXFORM-12](#proxyxform-12) | fix | P2 | S | 3 | Unify Gemini finish-reason mapping and surface tool-call failure reasons (MALFORMED_FUNCTION_CALL) |
| [PROXYXFORM-14](#proxyxform-14) | refactor | P3 | M | 2 | Introduce shared anthropic_sse event builders and migrate the three Anthropic-output converters |
| [PROXYXFORM-16](#proxyxform-16) | perf | P3 | S | 2 | Remove redundant deep clones from the Gemini shadow-store and chunk paths |
| [PROXYXFORM-17](#proxyxform-17) | security | P3 | M | 2 | Harden OAuth token stores: reuse the hardened atomic writer, serialize saves, redact secret Debug output |
| [SHELL-06](#shell-06) | perf | P2 | S | 3 | Take only a shared lock in the Copilot/Codex device-flow poll commands so logins don't stall proxied traffic |
| [SHELL-11](#shell-11) | perf | P3 | S | 2 | Route every tray rebuild through one coalesced, off-async-worker refresh_tray_menu |
| [SHELL-13](#shell-13) | fix | P2 | S | 3 | Clamp and leniently load the connectivity-check config (timeout 0, unbounded retries, corrupt JSON) |
| [SHELL-14](#shell-14) | devex | P2 | S | 3 | Keep the previous session's log, bound log and crash.log size, and stop setting RUST_BACKTRACE process-wide |
| [SHELL-17](#shell-17) | refactor | P3 | S | 2 | Move tool version reporting (get_tool_versions, semver, registry fetch) into commands/misc/tool_versions.rs |
| [SHELL-18](#shell-18) | refactor | P3 | M | 2 | Extract the startup import phase from the setup closure into a tested startup::imports module (table-driven MCP/OMO/prompt imports) |
| [SYNC-13](#sync-13) | perf | P2 | M | 3 | Batch Claude/Gemini MCP projection into one read-modify-write per file, preserving order and unmanaged entries |
| [SYNC-14](#sync-14) | fix | P2 | S | 3 | Make skills.zip building tolerant of symlinks (logical entry names, ancestor-chain cycle detection) |
| [SYNC-16](#sync-16) | fix | P2 | M | 3 | Fix leaked temp dirs and partial skill install/update copies |
| [SYNC-17](#sync-17) | feature | P3 | S | 2 | Keep user-renamed DB backups out of automatic rotation |

## Rejected during review

| Ticket | Reason |
|---|---|
| DEVEX-18 | No defect (v3.17.0 shipped with the same mismatch), Dependabot cannot co-bump the two ecosystems, the alignment test would fail on routine cargo bumps, and the CLI bump changes all release bundling in ways that cannot be verified on Linux. |
| FEUX-02 | DEVEX-02 (parity and placeholders) and DEVEX-03 (used keys) duplicate this ticket; its only unique part, the dynamic key families, moved into FEUX-01. |
| SYNC-01 | The bug is real and confirmed, but it duplicates DATA-01, whose merged spec in DATA.final.md already includes this ticket's in-memory staging, so it should be built once there. |
| SYNC-02 | It is the same authorizer as DATA-02, whose canonical spec already includes this ticket's VACUUM INTO and view tests. |

---

<a id="config-12"></a>

### CONFIG-12: Take one backup per additive live file during bulk sync instead of one per provider
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/services/provider/live.rs, src-tauri/src/openclaw_config.rs, src-tauri/src/hermes_config.rs, src-tauri/src/config.rs
- **Problem**: `sync_all_providers_to_live` (`live.rs:1173-1200`) calls `write_live_with_common_config` once per
  provider. For OpenClaw and Hermes, every write that changes the file creates a timestamped backup of the
  *intermediate* state (`openclaw_config.rs:353-357`, `hermes_config.rs:444-452`). A config import or a
  WebDAV/S3 restore (the production callers of `sync_current_to_live`) with more than `retain` (default 10)
  changed providers makes `cleanup_*_backups` delete the oldest backups by mtime. The oldest one is the
  true pre-import snapshot, so the backup the user needs to undo the import is gone.
- **Proposed solution**:
  1. In `config.rs`, add a thread-local scoped guard:
     `pub struct LiveBackupBatch` (RAII; nesting via a counter) and `pub fn live_backups_suppressed() -> bool`.
  2. In `create_openclaw_backup` and `create_hermes_backup` (or in CONFIG-18's shared helper, if that has
     landed), return `Ok(None)`/skip when `live_backups_suppressed()`. Adapt the callers so that a suppressed
     backup yields `backup_path: None`.
  3. In `sync_all_providers_to_live`, for OpenClaw and Hermes: if the live file exists and is non-empty, take
     one backup of its current content first (through the normal backup function, before entering the
     guard), then enter `LiveBackupBatch` for the loop.
- **Acceptance criteria**:
  - Syncing ≥12 changed OpenClaw (and Hermes) providers through `sync_current_to_live` creates exactly one
    new backup per file, and its content equals the pre-sync file.
  - Single-provider writes outside the bulk sync still create a backup as before.
  - Suppression applies only to the thread running the bulk sync.
- **Test plan**: `services/provider/mod.rs` tests (`with_test_home`, `openclaw_provider`, `hermes_provider`):
  `bulk_sync_openclaw_creates_single_pre_sync_backup` (seed live with one provider, DB with 12 different
  ones → count files in `~/.cc-switch/backups/openclaw` == 1, content == seed),
  `bulk_sync_hermes_creates_single_pre_sync_backup`, `single_openclaw_write_still_backs_up`. Run
  `cargo test --lib bulk_sync`.
- **Risks / compat**: The thread-local guard only works because the loop is single-threaded. Document this
  next to the guard. Backup filenames are unchanged.
- **Depends on**: CONFIG-06
- **Review notes**: Skeptic 2 showed that the perf framing is weak. In production,
  `sync_all_providers_to_live` runs only on config import and cloud restore, so the cost is milliseconds.
  The real value is **backup eviction**. The editor took the skeptic's cheaper alternative (one pre-sync
  backup plus suppression, S) instead of the original batch writers (M). Those needed upsert semantics,
  per-entry `ensure_provider_writable` for Hermes, and a fragment refactor of `write_live_snapshot`, and are
  deferred. The type changed from perf to fix. It depends on CONFIG-06 because both edit
  `sync_all_providers_to_live`. If CONFIG-18 lands first, put the suppression check in its shared backup
  helper; otherwise CONFIG-18 moves it there.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="config-15"></a>

### CONFIG-15: Backfill external live edits before rewriting live when the common config snippet changes
- **Type**: fix
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/commands/config.rs, src-tauri/src/services/provider/mod.rs, src-tauri/tests/provider_service.rs
- **Problem**: `set_common_config_snippet` (`commands/config.rs:307-352`) runs the legacy migration, stores the
  new snippet, then calls `ProviderService::sync_current_provider_for_app` (`mod.rs:2755-2802`). That rewrites
  `settings.json`/`config.toml` in full from the DB copy of the current provider (`live.rs:1018-1022`).
  Unlike `switch` (`mod.rs:2625-2660`), nothing is backfilled first. Anything Claude Code or Codex wrote to
  live since the last switch (plugin enables, permission rules, `/model`, hooks) is discarded when the
  snippet is saved from the **Add** dialog, from a **non-current** provider's dialog, or when the current
  provider's edit dialog is then cancelled. The edit dialog of the current provider loads from live
  (`EditProviderDialog.tsx:100-110`), so saving that dialog restores the edits. A later switch then backfills
  the already-truncated live into the DB, which makes the loss permanent. The command has no test.
  Complication: the Claude snippet editor calls `setCommonConfigSnippet` on **every keystroke that yields
  valid JSON**, fire-and-forget (`useCommonConfigSnippet.ts:231-275`). Several async commands can therefore
  run at once, and nothing serializes them.
- **Proposed solution**:
  1. Move the command body into
     `ProviderService::set_common_config_snippet(state, app: AppType, snippet: String) -> Result<(), AppError>`.
     The command becomes a thin wrapper. For Claude, Codex and Gemini it first awaits
     `state.proxy_service.lock_switch_for_app(app)` and holds the guard for the whole operation. It then calls
     the service function, which must only use the `_locked` helpers from CONFIG-17 (no re-locking).
  2. Order inside the lock:
     (a) read the old snippet. (b) **Backfill**: if there is a current provider, takeover does not own live
     (`live_owned_by_takeover`, CONFIG-17 helper) and `read_live_settings(app)` succeeds, compare live
     against what cc-switch would write for (provider, old snippet). Use
     `build_effective_settings_with_common_config` and compare parsed values: JSON `Value` equality for Claude
     and Gemini; for Codex, parsed `toml::Table` plus auth `Value`. When they differ, run **only** the
     strip-and-save part of the switch backfill. Extract
     `fn backfill_provider_from_live(state, app, provider, live) -> Result<(), AppError>` from `switch_normal`
     (`strip_common_config_from_live_settings` + `save_provider`), and reuse it in `switch_normal`. Do **not**
     call `sync_common_config_snippet_from_live`: the user is setting the snippet explicitly. Log backfill
     errors and continue. (c) `migrate_legacy_common_config_usage` with the old snippet (as today). (d) Save the
     snippet and the cleared flag. (e) Write live for the current provider through
     `write_current_provider_live_locked` (CONFIG-17).
  3. The OMO branch of the command is unchanged.
- **Acceptance criteria**:
  - After an external edit to live (e.g. add `"enabledPlugins": {"x": true}` to `~/.claude/settings.json`),
    saving a new snippet keeps that key in live and in the DB provider.
  - Keys removed from the snippet disappear from live and are **not** saved into the provider.
  - When live already equals what cc-switch would write (the keystroke case), `save_provider` is not called
    for the current provider.
  - Under takeover, nothing is backfilled and the restore backup is updated as before.
  - For Codex, the backfill goes through the same official-auth handling as switch
    (`restore_live_settings_for_provider_backfill`), so an official `auth.json` is never copied into a
    third-party provider.
- **Test plan**: `tests/provider_service.rs`: `set_common_config_snippet_preserves_external_live_edits_claude`,
  `…_codex`, `set_common_config_snippet_removes_dropped_snippet_keys`, `set_common_config_snippet_skips_backfill_when_live_unchanged`
  (assert that the provider's `settings_config` is unchanged after three successive snippet saves with no
  external edits). Run `cargo test --test provider_service common_config`.
- **Risks / compat**: Holding the switch lock makes each snippet save wait for an in-flight switch or
  takeover toggle, which is intended. Debouncing the Claude editor's per-keystroke saves is a frontend
  follow-up (out of lane). It is not required for correctness once the backend serializes the saves.
- **Depends on**: CONFIG-17
- **Review notes**: Skeptic 2 confirmed the mechanism and narrowed the impact (the current-provider edit
  dialog restores edits). The Problem text now reflects that. The skeptic also found a serious hazard
  in the original fix: the snippet editor runs this command on every valid keystroke, concurrently. Without
  serialization, a backfill under a stale snippet would persist old snippet keys into the provider, which
  is permanent DB contamination. Required changes, all adopted: (a) per-app serialization through the switch
  lock; (b) backfill only when live differs from the expected effective settings under the old snippet;
  (c) a defined order relative to `migrate_legacy_common_config_usage` (backfill first). The editor also
  excluded snippet re-extraction from the reused backfill. This depends on CONFIG-17 for the
  `_locked`/ownership helpers. Pitfall: the tokio switch mutex is not reentrant, so never call a function
  that locks again while holding it.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="config-17"></a>

### CONFIG-17: Serialize update/sync live writes with the per-app switch lock and dedupe takeover checks
- **Type**: fix
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/services/provider/mod.rs, src-tauri/src/services/provider/live.rs, src-tauri/src/services/proxy.rs
- **Problem**: `switch` documents that provider writes and takeover toggles must be serialized per app, and it
  takes `lock_switch_for_app` (`mod.rs:2525-2538`, Claude/Codex/Gemini/GrokBuild). But it takes the lock
  only **after** reading the providers snapshot it later writes (`mod.rs:2504`). Four other paths decide
  between "takeover" and "direct write" and then write live **without** the lock: `update` (`mod.rs:2288-2357`;
  the command is sync and runs on the main thread), `sync_current_provider_for_app` (`mod.rs:2755-2802`),
  `sync_current_provider_for_app_respecting_takeover` (`live.rs:1229-1276`) and
  `reapply_current_codex_official_live` (`mod.rs:58-108`). If one of them races `set_takeover_for_app`
  (async, holds the lock, `proxy.rs:729-733`), it can overwrite a freshly taken-over live file with direct
  credentials while the restore backup holds the old config. The window is small: the check and the write
  are microseconds apart, while takeover first starts the proxy. The same ownership check is copy-pasted 5
  times (`mod.rs:74-81, 2296-2305, 2544-2551, 2774-2782`, `live.rs:1243-1249`).
- **Proposed solution**:
  1. `pub(crate) fn live_owned_by_takeover(state, app: &AppType) -> bool` (live backup exists ||
     `detect_takeover_in_live_config_for_app`). Replace all 5 copies with it.
  2. `pub(crate) fn write_current_provider_live_locked(state, app, provider) -> Result<(), AppError>`: the
     caller must hold the app's switch lock. If owned by takeover, call `update_live_backup_from_provider_inner`
     (make it `pub(crate)` in `proxy.rs:2295`), or `write_live_with_common_config` for ClaudeDesktop as today.
     Otherwise call `write_live_with_common_config`.
  3. `fn with_switch_lock<T>(state, app, f: impl FnOnce() -> T) -> T`: for the four locked apps, call
     `futures::executor::block_on(lock_switch_for_app)`, as `switch` does today; other apps run unlocked. Use
     it in `update`, in both `sync_current_provider_for_app*` functions and in
     `reapply_current_codex_official_live`, around the "decide + write" part (including re-reading the
     current provider inside the lock).
  4. Keep both sync functions, because they differ on purpose. The `mod.rs` version routes additive apps
     and re-projects MCP for the app through `sync_current_provider_for_app_to_live`. The `live.rs` version
     leaves MCP to `sync_current_to_live`. Share only the locked write helper.
  5. In `switch`, take the lock **before** `get_all_providers`. The lock condition depends only on `app_type`,
     so the OMO and ClaudeDesktop early returns (which are unlocked apps) are unaffected.
  6. Add a comment stating the lock order: the switch lock (tokio) is always taken before `openclaw_write_lock`
     or `hermes_write_lock` (std).
- **Acceptance criteria**: every live-writing path for Claude/Codex/Gemini/GrokBuild runs under the app's switch
  lock, and only one ownership-check implementation remains. Existing takeover tests and `tests/provider_service.rs`
  pass. MCP re-projection behavior of each caller is unchanged.
- **Test plan**: `services/provider/mod.rs` test `update_current_provider_waits_for_switch_lock`. Make the provider
  the effective current one and ensure no takeover backup exists, otherwise `update` never writes live. Hold
  `lock_switch_for_app("claude")` on a tokio runtime, run `ProviderService::update` on a std thread, assert live
  is unchanged after 200 ms, release, join, assert live was written. Run `cargo test --lib services::provider`
  and `cargo test --test provider_service`.
- **Risks / compat**: Deadlock if any callee re-acquires the tokio mutex. Within these paths only
  `update_live_backup_from_provider` re-locks (`proxy.rs:2284-2292`), so always use the `_inner` variant under
  the lock. Blocking the main thread on the lock while `set_takeover_for_app` holds it across `self.start()`
  already happens in `switch`. Extending that to `update` and `reapply` has the same exposure: a short UI
  stall during a takeover toggle.
- **Depends on**: CONFIG-06
- **Review notes**: Skeptic 2 confirmed. The race is real but unlikely (P2 kept). Changes: (1) "delete
  one of the two sync functions" is replaced by "share the locked helper": the functions are not duplicates
  (MCP re-projection and additive routing differ). (2) `_inner` becomes `pub(crate)`, and the deadlock audit
  is spelled out. (3) The test preconditions are specified (current provider, no backup). This depends on
  CONFIG-06 because both edit `sync_current_provider_for_app_respecting_takeover` (CONFIG-06 adds the
  ClaudeDesktop platform skip; keep it). CONFIG-15 builds on `live_owned_by_takeover` and
  `write_current_provider_live_locked`.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="config-18"></a>

### CONFIG-18: Share live-config backup rotation (OpenClaw/Hermes/OpenCode) and delete dead config code
- **Type**: refactor
- **Priority**: P3
- **Effort**: M
- **Files**: src-tauri/src/config.rs, src-tauri/src/openclaw_config.rs, src-tauri/src/hermes_config.rs, src-tauri/src/opencode_config.rs, src-tauri/src/provider_defaults.rs, src-tauri/src/lib.rs, src-tauri/src/services/provider/live.rs, src-tauri/src/codex_config.rs
- **Problem**:
  - `create_openclaw_backup`/`cleanup_openclaw_backups` (`openclaw_config.rs:385-436`) and
    `create_hermes_backup`/`cleanup_hermes_backups` (`hermes_config.rs:363-414`) are the same code apart from the
    subdirectory and the extension.
  - `opencode.json` gets no backup at all before full rewrites. It is also always rewritten
    (`write_opencode_config`, `opencode_config.rs:106-111`, has no unchanged check), and `write_json_file`
    re-sorts keys and strips JSONC comments.
  - Dead code is kept alive with `#[allow(dead_code)]`: all of `provider_defaults.rs` (238 lines; the only
    reference is `lib.rs:31 mod provider_defaults;`), `LiveSnapshot` (`live.rs:942-1013`, never constructed),
    `sanitize_provider_name` and `get_provider_config_path` (`config.rs:223-243`; `tests/provider_service.rs:15`
    has its own copy), `get_codex_provider_paths` and `delete_codex_provider_config` (`codex_config.rs:180-208`),
    and `get_opencode_env_path` (`opencode_config.rs:84`).
- **Proposed solution**:
  1. Delete the dead items above, plus any imports they leave unused.
  2. Add `config::rotate_live_backup(app_label: &str, ext: &str, source: &[u8]) -> Result<PathBuf, AppError>`.
     It writes `~/.cc-switch/backups/<app_label>/<app_label>_<YYYYmmdd_HHMMSS>[_N].<ext>` and cleans up with
     `effective_backup_retain_count()`, matching only files with that app's prefix and extension inside its own
     subdir. Use it in OpenClaw (`openclaw`, `json5`; the cleanup still accepts legacy `.json`) and Hermes
     (`hermes`, `yaml`/`yml`). Filenames stay unchanged. If CONFIG-12's suppression guard exists, check it
     here and remove the per-app checks.
  3. OpenCode: in `write_opencode_config`, serialize first, compare with the current file bytes, and **skip
     both the write and the backup** when they are equal. Otherwise, if the file exists and is non-empty, call
     `rotate_live_backup("opencode", "json", current)` before writing.
- **Acceptance criteria**: no `#[allow(dead_code)]` remains on the listed items (they are gone); one backup
  implementation is used by three apps; `opencode.json` backups appear under `~/.cc-switch/backups/opencode/`
  only for writes that change the file; an unchanged OpenCode write (e.g. re-syncing the same provider or a
  no-op MCP toggle) neither writes nor backs up; `cargo clippy -- -D warnings` is clean.
- **Test plan**: `config.rs`: `rotate_live_backup_keeps_retain_count`, `rotate_live_backup_ignores_other_apps_files`;
  `opencode_config.rs`: `write_opencode_config_skips_unchanged`, `write_opencode_config_backs_up_before_change`.
  The existing OpenClaw/Hermes backup tests must pass unchanged. Run `cargo test` and `cargo clippy -- -D warnings`.
- **Risks / compat**: Backup filenames are unchanged for OpenClaw and Hermes. `ConfigService` and
  `tests/import_export_sync.rs` are **not** touched in this ticket.
- **Depends on**: CONFIG-12
- **Review notes**: Skeptic 2 confirmed all the dead-code claims and corrected two points. (1)
  `ConfigService::sync_codex_live` *does* use the catalog logic; only the snippet is bypassed. (2) Adding
  OpenCode backups without an unchanged check would back up on every MCP toggle and every provider in a bulk
  sync, evicting meaningful backups. The ticket was larger than M, so the editor narrowed it to dead-code
  deletion plus the shared backup helper plus OpenCode unchanged-skip and backup. **Deferred** to a
  follow-up: removing `ConfigService` and porting `tests/import_export_sync.rs`. Several of its tests (e.g.
  `sync_codex_provider_with_config_only_token_backfills_auth` `:147`,
  `sync_codex_provider_preserves_user_model_provider_id_after_migration` `:214`) assert
  ConfigService-specific `MultiAppConfig` readback and need per-test judgment (M on its own). This depends on
  CONFIG-12 to avoid conflicting edits in the backup functions.
- **Verdict**: ACCEPT_WITH_CHANGES

---

## Out-of-lane notes (carried forward, updated)
- Frontend `src/utils/providerConfigUtils.ts:13-29` `deepMerge` replaces arrays. After CONFIG-04 the editor
  preview should union arrays (exact-match dedupe, atomic `notify`/`args`/`command`) to match the backend.
- Frontend `provider-switched` listener (`src/App.tsx:357-361`) and `useSwitchProviderMutation`
  (`src/lib/query/mutations.ts:270-305`) never invalidate `["settings"]`. CONFIG-03 fixes this on the server
  side, but the cache should also be refreshed.
- The Claude common-config editor saves the snippet on every valid keystroke (`useCommonConfigSnippet.ts:231-275`).
  It should be debounced. CONFIG-15 makes the backend safe either way.
- The frontend Gemini `.env` parser (`useGeminiConfigState.ts:57-74`) keeps literal quotes. Align it with
  CONFIG-13.
- Importing OpenCode live entries that the typed model cannot parse (built-in overrides without `npm`) was
  deliberately cut from CONFIG-05. It needs a product decision (show them? make them read-only?).
- DB file / DB backup permissions: SYNC-18. Token-store atomic writer: PROXYXFORM-17 (reuse CONFIG-07's API).
- Database DAO `get_all_providers` (`database/dao/providers.rs:69-100`) runs one `provider_endpoints` query per
  provider (N+1), and maps an unparseable `settings_config` to `Value::Null` silently (`:45`), which the next save
  persists.
- Proxy `ProviderRouter::select_providers` (`proxy/provider_router.rs:51-55`) loads and parses all providers on
  every request when failover is on. Consider a cache that is invalidated on provider writes.
- `write_json_file` (`config.rs:274-286`) re-sorts whole user files alphabetically and drops JSONC comments
  (`~/.claude/settings.json`, `opencode.json`, Gemini `settings.json`). A comment-preserving section writer
  like OpenClaw's `OpenClawConfigDocument` could be generalized.
- Hermes `set_provider` (`hermes_config.rs:842-854`) re-adds any on-disk field missing from the UI payload, so a
  field deleted in cc-switch (e.g. switching from `api_key` to `key_env`) can never be removed from the YAML.
- `AppSettings` has no catch-all, so unknown keys from a newer build are dropped at the next save (CONFIG-02
  defers this because of the duplicate-key hazard; reuse CONFIG-09's prune approach if it is ever added).

<a id="data-06"></a>

### DATA-06: Write each file's session-usage rows in chunked transactions and retry files only on transient DB errors
- **Type**: perf
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/services/session_usage_store.rs (from DATA-18), src-tauri/src/services/session_usage.rs, src-tauri/src/services/session_usage_codex.rs, src-tauri/src/services/session_usage_gemini.rs, src-tauri/src/services/session_usage_opencode.rs
- **Problem**:
  - Every imported row re-acquires the global `Mutex<Connection>`, runs two lookups and does an **autocommit** INSERT.
    This happens in Claude (session_usage.rs:410-522), Codex (session_usage_codex.rs:595-707), Gemini
    (session_usage_gemini.rs:228-358) and OpenCode (session_usage_opencode.rs:312-433).
  - No `journal_mode`/`synchronous` pragma exists in `src-tauri/src`, so the main DB uses the rollback journal with
    `synchronous=FULL`. Each row is a separately journaled, fsync'd transaction. First-launch imports of
    10^4–10^5 messages therefore cost that many fsyncs, which is slowest on Windows.
  - Insert errors are swallowed while the offset still advances (Claude :343-354, Codex :578-589, Gemini :202-212), so
    rows lost to a transient error (`SQLITE_FULL`, IO) are never retried. OpenCode already handles this correctly
    (:118-150).
- **Proposed solution**: Build this on DATA-18's shared writer.
  1. Parsers collect rows first. Claude and Gemini already do. Codex should push `SessionUsageRow`s during its parse loop
     instead of inserting inline. OpenCode collects per session.
  2. Add `write_session_rows_batched(db, source, rows, state: Option<SyncStateUpdate>) -> Result<WriteStats, AppError>`.
     For each chunk of 500 rows:
     - lock, open `unchecked_transaction()`, and use `prepare_cached` statements;
     - write each row through the DATA-03 decision;
     - on a **non-transient** row error: log it, count it as skipped and continue (today's semantics, so a bad row cannot
       block a file forever);
     - on a **transient** error (`is_transient_db_error`: `DatabaseBusy`, `DatabaseLocked`, `DiskFull`,
       `SystemIoFailure`, `OutOfMemory`): drop the transaction (rollback) and return `Err`;
     - commit and release the lock between chunks.

     The sync-state update runs in the last chunk's transaction. Rows from earlier committed chunks are deduped by
     `request_id` when the file is retried.
  3. Callers: on `Err`, push to `errors` and do **not** advance that file's state (OpenCode: that session's state and the
     file-level state, as today).
  4. Call `notify_log_recorded()` once per file when any row changed.
- **Acceptance criteria**:
  - A file with n rows commits in at most ceil(n/500)+1 transactions, counted with `commit_hook` (hooks feature is enabled).
  - A transient failure leaves that file's sync state untouched. The next pass imports every row exactly once.
  - A deterministic single-row failure skips only that row and advances the state.
  - Imported counts and costs for all existing fixtures are identical.
- **Test plan**:
  - `test_transient_db_error_does_not_advance_offset`:
    1. Write a 2,000-line Claude fixture.
    2. Set `PRAGMA max_page_count` to the current `page_count` on the memory DB, so growth fails with `SQLITE_FULL`.
    3. Sync and expect `Err`/an error entry and state `(0,0)`.
    4. Raise `max_page_count`, re-sync, and expect 2,000 rows exactly once.
  - `test_deterministic_row_error_is_skipped_and_offset_advances`: add a
    `TRIGGER … BEFORE INSERT ON proxy_request_logs WHEN NEW.request_id='session:msg_bad' BEGIN SELECT RAISE(ABORT,'boom'); END`.
    Assert all other rows are imported and the state advanced.
  - `test_bulk_import_commits_in_chunks` (1,200 rows; commit count ≤ 4).
  - `test_codex_transient_failure_is_retried`.
  - Unit test for `is_transient_db_error` using constructed `rusqlite::Error::SqliteFailure` values.
  - Run `cd src-tauri && cargo test --lib services::session_usage`.
- **Risks / compat**:
  - The lock is now held for one chunk instead of one row; the chunk size bounds this.
  - Lookup ordering against proxy rows is unchanged.
  - No schema change.
- **Depends on**: DATA-18 (and transitively DATA-03, DATA-05)
- **Review notes**:
  - Skeptic 1: the per-row autocommit and the swallowed errors are confirmed.
  - The `get_sync_state`-per-file cost is negligible (a PK lookup), and caching it would have to replicate the Codex
    archived-session inheritance (session_usage_codex.rs:171-210). That part is **dropped**.
  - The original "fail the whole file on any error" semantics was changed to transient-only. Otherwise a deterministic
    error would re-read the file every 60 s forever.
  - Re-sequenced after DATA-18. Doing it first means restructuring four divergent copies and then refactoring them again.
  - Test assertions were re-phrased so they hold with chunking. The trigger test is now the "deterministic" case, because
    `RAISE(ABORT)` is a constraint error, not a transient one.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="data-08"></a>

### DATA-08: Restore preserved local tables in one transaction with a reused statement during sync import
- **Type**: perf
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/database/backup.rs
- **Problem**:
  - On WebDAV/S3 download, `import_sql_string_for_sync` restores the local-only tables (backup.rs:27-33): up to 30 days of
    `proxy_request_logs`, plus rollups, stream-check logs and live backups.
  - `restore_tables` (:179-232) restores them into the temp import DB one row at a time with `target_conn.execute(&insert_sql, …)`
    (:226-228). That call re-prepares the statement every time and autocommits.
  - `temp_conn` is a real file (`NamedTempFile`, :111-118) with the default rollback journal and `synchronous=FULL`, so
    every row creates, fsyncs and deletes a journal.
  - Tens of thousands of rows make a sync download slow. It is worst on Windows `%TEMP%`; on a Linux tmpfs it is mostly
    journal churn.
- **Proposed solution**:
  - In `restore_tables`, open `let tx = target_conn.unchecked_transaction()?` around all tables and
    `let mut insert = tx.prepare(&insert_sql)?` once per table. Commit at the end; on error, drop `tx` (rollback).
  - Right after opening `temp_conn` in `import_sql_string_inner`, and **before** DATA-02's authorizer is installed, run
    `temp_conn.pragma_update(None, "journal_mode", "MEMORY")?` and `temp_conn.pragma_update(None, "synchronous", "OFF")?`.
    It is a throwaway file, and durability comes from the final `Backup` into the main DB.
- **Acceptance criteria**:
  - `restore_tables` performs a single commit for all preserved tables, checked with a `commit_hook` counter in the test.
  - Preserved row counts and values are identical to before.
  - Errors still propagate and abort the import before the main DB is touched.
- **Test plan**: In `database/backup.rs`, all `#[serial]` with the test-home guard:
  - `sync_import_preserves_large_local_log_table`: insert 20,000 `proxy_request_logs` rows (inside one tx) into the local
    memory DB, import a remote sync export, and assert 20,000 rows with identical sums.
  - `restore_tables_commits_once`: call `restore_tables` directly with a `commit_hook` counter, and assert exactly 1 commit.
  - Run `cd src-tauri && cargo test --lib database::backup -- --test-threads=1`.
- **Risks / compat**: The temp DB is never reused, so relaxed durability is safe there. No format change.
- **Depends on**: DATA-02 (both edit `import_sql_string_inner`; pragmas must precede the authorizer)
- **Review notes**:
  - Skeptic 1 confirmed the mechanism and noted the impact is platform-dependent. Priority lowered P1 → **P2**.
  - Dropped the "failure leaves no partial rows" criterion and its test. On any error the whole import aborts and the temp
    DB is discarded before the `Backup` (:117-141), so it is not a user-visible property.
  - Replaced it with a commit-count assertion that actually tests the perf change.
  - Use `pragma_update`, not raw `execute`. `journal_mode` returns a row; `pragma_update` goes through `execute_batch`,
    which tolerates that.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="data-12"></a>

### DATA-12: Skip already-synced Claude JSONL lines without decoding them, and rescan truncated files safely
- **Type**: perf
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/services/session_usage.rs
- **Problem**:
  - `sync_single_file` reopens each changed JSONL from byte 0 (session_usage.rs:198-214). For every already-processed
    line it allocates a `String` and validates UTF-8 just to skip it:
    `for line_result in reader.lines() { line_offset += 1; if line_offset <= last_offset { continue; } …`.
  - Active transcripts change every minute, and long sessions reach tens of MB, so each 60 s tick re-decodes them in full.
  - A file rewritten shorter, or replaced at the same path, is mishandled. The first `min(old_n, new_n)` lines of the new
    content are skipped once, and the offset then resets to the new count. Those lines are lost. This is rare because
    Claude transcripts are append-only with UUID names.
- **Proposed solution** (no schema change):
  - Before the parse loop, skip `last_offset` lines with `BufRead::skip_until(b'\n')`. It has been stable since Rust 1.83
    (MSRV 1.85). It does no allocation or decoding. Then continue with DATA-05's complete-line reader, numbering from
    `last_offset`.
  - **Truncation**: if EOF is reached before `last_offset` lines were skipped, log at info level, seek to 0 and rescan the
    whole file. During that rescan, apply DATA-04's `is_pruned_reimport(created_at, /*has_prior*/ true, cutoff)` to every
    message, so history older than the rollup cutoff is not re-inserted. `request_id` dedup handles rows within retention.
  - **Deferred**: the original `last_byte_offset` column, the v15→v16 migration and the seek-to-byte-offset logic. Do these
    only if profiling shows the remaining sequential scan matters.
- **Acceptance criteria**:
  - Import results for all existing fixtures are identical.
  - After a sync of N lines plus 1 appended line, only the new line is parsed and the stored offset is N+1.
  - A file that became shorter than its stored offset is rescanned in the same pass. Its recent messages are imported, and
    messages older than the cutoff are not.
  - No `SCHEMA_VERSION` change.
- **Test plan**: In `services/session_usage.rs`:
  - `test_resume_skips_synced_lines` (3 lines synced, 1 appended → 1 new row, offset 4)
  - `test_truncated_file_is_rescanned` (sync 5 lines; rewrite the file with 2 different assistant messages and bump the
    mtime; sync → both imported, offset 2)
  - `test_truncated_rescan_skips_pruned_history` (the rewritten file contains a message older than the cutoff → not
    inserted)

  Run `cd src-tauri && cargo test --lib services::session_usage`.
- **Risks / compat**: No persisted-format change. Downgrades are unaffected.
- **Depends on**: DATA-05, DATA-04
- **Review notes**:
  - Skeptic 2 confirmed the core cost but called "hundreds of MB" unverified and the truncation case mostly theoretical.
    It also flagged that `session_log_sync` travels across devices (now fixed in DATA-04) and that rescans double-count
    pruned rows.
  - **Narrowed**: dropped the schema bump and the byte-offset seeking. Re-reading from the page cache with `skip_until`
    removes most of the CPU cost (allocation and UTF-8 validation) at no compat risk. A byte offset would add a v16
    migration plus mid-line-seek hazards for little extra gain.
  - Priority lowered P2 → P3; effort lowered M → S.
  - The truncation rescan reuses DATA-04's guard, so it cannot double-count.
  - Pitfall: the skip must count the same lines DATA-05's reader counts. Use `skip_until` only for the first `last_offset`
    lines, and treat a `0`-byte return as EOF.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="data-14"></a>

### DATA-14: Detect balance / coding-plan providers by URL host, not substring
- **Type**: security
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/services/balance.rs, src-tauri/src/services/coding_plan.rs, src/config/codingPlanProviders.ts, src/config/balanceProviders.ts (new, extracted from UsageScriptModal.tsx), src/components/UsageScriptModal.tsx, tests/config/codingPlanProviders.test.ts (new)
- **Problem**: Provider detection is a lowercase **substring** match on the whole URL:
  ```rust
  // balance.rs:26-43 / coding_plan.rs:25-45
  if url.contains("api.deepseek.com") { Some(BalanceProvider::DeepSeek) }
  ... else if url.contains("openrouter.ai") { ... }
  if url.contains("api.kimi.com/coding") ... else if url.contains("open.bigmodel.cn") || url.contains("bigmodel.cn") ...
  ```
  - The configured API key is then sent to the vendor's hard-coded official host. For example, balance.rs:74-80 sends it
    to `https://api.deepseek.com/user/balance`, and `zhipu_quota_base` (coding_plan.rs:307-313) picks the host by
    substring.
  - So a relay base URL that only *contains* such a string in its path or query sends the relay's key to an unrelated
    vendor. Examples: `https://relay.example.com/openrouter.ai/v1`, `https://gw.example.com/bigmodel.cn/anthropic`.
  - The frontend uses the same substring regexes: `src/config/codingPlanProviders.ts:22-54`, and `BALANCE_PROVIDERS` in
    `src/components/UsageScriptModal.tsx:144-160` (also used at :1012).
  - For new Claude providers the frontend auto-enables token-plan queries (`useProviderActions.ts:85` →
    `injectCodingPlanUsageScript`).
- **Proposed solution**:
  - Rust: add `pub(crate) fn parse_base_url_host_path(base_url: &str) -> Option<(String /*host*/, String /*path*/)>` in
    `coding_plan.rs` and reuse it from `balance.rs`. It:
    - trims the input and prefixes `https://` when there is no `://`;
    - parses with `url::Url`;
    - lowercases the host and the path.

    Add `fn host_matches(host, domain) -> bool { host == domain || host.ends_with(&format!(".{domain}")) }`.
  - Match table:

  | Provider | Rule |
  |---|---|
  | DeepSeek | host == `api.deepseek.com` |
  | StepFun | host ∈ {`api.stepfun.ai`, `api.stepfun.com`} |
  | SiliconFlow CN / EN | host == `api.siliconflow.cn` / `api.siliconflow.com` |
  | OpenRouter | `host_matches(host, "openrouter.ai")` |
  | Novita | host == `api.novita.ai` |
  | Kimi | host == `api.kimi.com` and path starts with `/coding` |
  | Zhipu CN | `host_matches(host, "bigmodel.cn")` |
  | Zhipu EN | `host_matches(host, "api.z.ai")` |
  | MiniMax CN / EN | host == `api.minimaxi.com` / `api.minimax.io` |
  | ZenMux | **unchanged** (substring `zenmux` anywhere). It queries the user's own `base_url` (`query_zenmux`, coding_plan.rs:495-503), so it is not a leak vector. Keeping it also keeps the `api.zenmux.com` placeholder (UsageScriptModal.tsx:1244) and the loopback tests (`http://127.0.0.1:{port}/zenmux`, coding_plan.rs:1955-2010) working. |
  | Volcengine | `host_matches(host, "volces.com")` and path starts with `/api/coding` |

  - `zhipu_quota_base` uses the parsed host: `bigmodel.cn` → `https://open.bigmodel.cn`, otherwise `https://api.z.ai`.
  - Frontend:
    - Add an exported `matchesBaseUrl(baseUrl)` predicate per entry in `codingPlanProviders.ts`, built on a shared
      `parseBaseUrl` (`new URL`, with the same `https://` fallback). Keep `pattern` only if the dropdown still needs it.
    - Move `BALANCE_PROVIDERS`/`detectBalanceProvider` into `src/config/balanceProviders.ts` (exported, same rules). Use it
      at UsageScriptModal.tsx:157-160 and :1012.
- **Acceptance criteria**:
  - Path- or query-embedded relay URLs return "Unknown provider" (Rust) or `null` (TS).
  - Every built-in preset base URL that matched before still matches, in both Rust and TS.
  - Scheme-less `open.bigmodel.cn/api/anthropic` still resolves to Zhipu CN.
  - `https://api.zenmux.com/...` and the loopback ZenMux test URLs still resolve to ZenMux.
- **Test plan**:
  - Rust: `detect_provider_ignores_substring_in_path_or_query`, `detect_provider_accepts_scheme_less_urls` and
    `host_matches_requires_dot_boundary` (`evilbigmodel.cn` must not match) in both modules.
  - Vitest: `tests/config/codingPlanProviders.test.ts` covers coding-plan and balance detection:
    - relay URLs → `null`;
    - preset URLs → ids (grep `src/config/*ProviderPresets.ts` for the bigmodel, z.ai, kimi, minimax, volces, deepseek,
      stepfun, siliconflow, openrouter and novita URLs and list them);
    - scheme-less URLs;
    - ZenMux.
  - Run `cd src-tauri && cargo test --lib services::balance services::coding_plan`, then
    `pnpm vitest run tests/config/codingPlanProviders.test.ts && pnpm typecheck`.
- **Risks / compat**:
  - Unusual legitimate hosts lose auto-detection. Suffix matching with a dot boundary mitigates this.
  - The frontend change is small; prettier must pass. No new strings, so no i18n work.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed the substring detection but rated the impact low:
    - it needs an unusual relay URL;
    - the key goes to the official vendor, which rejects it;
    - only coding-plan auto-enable is automatic, while the balance template is merely pre-selected.

    Priority lowered P2 → **P3**.
  - Fixed factual problems in the proposal:
    - (a) The ZenMux rule would have broken `api.zenmux.com`. ZenMux is not a leak vector, so it is left as is, and the
      `#[cfg(test)]` loopback allowance is no longer needed.
    - (b) Added the second frontend table (UsageScriptModal.tsx:144-160, :1012) and moved it to a testable module.
    - (c) Added the `https://` fallback for scheme-less URLs.
    - (d) Suffix matching now requires a dot boundary.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="data-15"></a>

### DATA-15: Set busy_timeout on external OpenCode/Hermes SQLite connections and stop ignoring Hermes child-delete errors
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/session_manager/providers/utils.rs, src-tauri/src/session_manager/providers/opencode.rs, src-tauri/src/session_manager/providers/hermes.rs, src-tauri/src/services/session_usage_opencode.rs
- **Problem**:
  - The Codex state-DB reader sets `busy_timeout(2s)` and explains why: "Codex keeps this DB open and write-locked while
    running; without a busy timeout a read during a write fails immediately" (codex.rs:146-155).
  - The OpenCode and Hermes connections do not:
    - opencode.rs:102 (scan), :233 (load) and :402 (delete, read-write);
    - hermes.rs:60 (scan), :192 (load) and :253 (delete, read-write);
    - services/session_usage_opencode.rs:86 (usage sync).
  - **Writers**: a delete issued while the CLI holds the write lock fails immediately with `SQLITE_BUSY` ("database is
    locked"), in WAL and rollback mode alike.
  - **Readers**: they are mostly unaffected for OpenCode, which runs in WAL (session_usage_opencode.rs:60-62). Busy reads
    can still happen during WAL recovery or checkpoints, or when Hermes runs in rollback mode. The scan swallows such
    errors into an empty list (`prepare`/`query_map` error arms, opencode.rs:105-125).
  - The delete paths use `Connection::open`, which **creates** an empty DB file if the expected path is missing.
  - The Hermes delete ignores a failed child delete: `let _ = tx.execute("DELETE FROM messages …")` (hermes.rs:260).
- **Proposed solution**:
  - In `providers/utils.rs` add `pub fn open_external_sqlite(path: &Path, writable: bool) -> rusqlite::Result<Connection>`.
    It opens with `SQLITE_OPEN_READ_ONLY` or `SQLITE_OPEN_READ_WRITE` (never `CREATE`) plus `SQLITE_OPEN_NO_MUTEX`
    (keep `URI` if any site needs it), then calls `busy_timeout(Duration::from_secs(2))`.
  - Use the helper at all seven sites. The usage sync reuses it from `session_usage_opencode.rs`.
  - Hermes: factor `fn delete_hermes_session_rows(conn: &Connection, session_id: &str) -> rusqlite::Result<usize>`.
    1. If the `messages` table exists (same `sqlite_master` check style as hermes.rs:69-79), run
       `DELETE FROM messages …` and propagate errors with `?`.
    2. Then delete from `sessions`.

    `delete_session_sqlite` calls it inside its transaction.
- **Acceptance criteria**:
  - A write through `open_external_sqlite` while another connection holds a write lock released after 300 ms succeeds.
  - Opening a missing path does not create a file.
  - A Hermes DB without a `messages` table can still delete sessions.
  - A failing `messages` delete aborts the transaction and leaves the session row in place.
  - Existing OpenCode/Hermes tests pass.
- **Test plan**:
  - In `utils.rs`, using a tempfile DB:
    - `open_external_sqlite_waits_for_writer_lock`: the writer connection runs `BEGIN IMMEDIATE` and an insert; a thread
      commits after 300 ms; the helper's RW connection runs a `DELETE` and gets `Ok`.
    - `open_external_sqlite_does_not_create_missing_db`.
  - In `hermes.rs`, with in-memory or tempfile fixtures and no `HERMES_HOME` needed:
    - `delete_rows_tolerates_missing_messages_table`
    - `delete_rows_propagates_messages_error` (a `messages` table with a `BEFORE DELETE` trigger that does `RAISE(ABORT)`;
      assert `Err` and that the session row still exists after rollback)
  - Run `cd src-tauri && cargo test --lib session_manager services::session_usage_opencode`.
- **Risks / compat**:
  - The worst case adds 2 s of latency when the DB is genuinely stuck.
  - Read-only flags are unchanged for scan and load.
  - FTS5 triggers on `messages` are fine, because bundled SQLite compiles with FTS5.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2: writer contention is the real value. The read-side "sessions silently disappear" claim is overstated for
    OpenCode (WAL), so the problem statement was corrected.
  - Changed:
    - Propagating the Hermes child-delete error is now guarded by a table-existence check, so schemas without `messages`
      do not regress.
    - The helper never creates files.
    - Tests target the pure helper and a factored Hermes function, so they need no `HERMES_HOME` or settings overrides
      and cannot race the `hermes_config.rs` env test.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="data-16"></a>

### DATA-16: Add unit tests for subscription credential parsing and expiry logic
- **Type**: test
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/services/subscription.rs
- **Problem**: `services/subscription.rs` (1372 lines) has a single test (`window_seconds_map_to_expected_tier_names`,
  :1360). The pure functions that decide every tray and quota credential state are untested:
  - `parse_claude_credentials_json` (:179-243)
  - `is_token_expired` (:246-283, reads `SystemTime::now()`)
  - `parse_codex_credentials_json` (:540-605)
  - `is_codex_token_stale` (:608-620, reads `SystemTime::now()`)
  - `parse_gemini_keychain_json` (:834; **`#[cfg(target_os = "macos")]`** at :833)
  - `parse_gemini_file_json` (:917)
  - `extract_project_id` (:1024)
  - `classify_gemini_model` (:1037)
- **Proposed solution**:
  - Refactor `is_token_expired(v)` into `is_token_expired_at(v, now_secs)` and `is_codex_token_stale(s)` into
    `is_codex_token_stale_at(s, now_secs)`. The old names become thin wrappers.
  - Widen the gate on `parse_gemini_keychain_json` to `#[cfg(any(target_os = "macos", test))]` so its tests compile and
    run in Linux CI.
  - The Gemini parsers have no `_at` variant. Keep their tests deterministic with far-past (`1`) and far-future
    (`i64::MAX / 2`) expiry values.
  - Add table-driven tests for every early return:
    - valid, expired, and unparsable expiry (which counts as valid);
    - missing or empty token → `ParseError`;
    - API-key mode → `NotFound`;
    - stale after 8 days → `Expired`;
    - the Gemini keychain/file variants and project-id extraction;
    - model classification.
  - Also **pin current quirks** with comments, without fixing them:
    - a float `expiresAt` is treated as not expired (`as_u64()` returns None);
    - an ISO date before 1970 wraps (`as u64`) and is treated as not expired.
- **Acceptance criteria**:
  - At least 20 assertions covering every early return of the listed functions.
  - Deterministic (no wall-clock dependence in the `_at` tests) and no network.
  - `cargo test` on Linux runs the Gemini keychain tests.
  - Production behaviour is unchanged.
- **Test plan**: Add to `subscription.rs` `#[cfg(test)] mod tests`:
  - `claude_credentials_*`
  - `token_expiry_*`
  - `codex_credentials_*`
  - `codex_stale_*`
  - `gemini_keychain_*`
  - `gemini_file_*`
  - `extract_project_id_*`
  - `classify_gemini_model_*`

  Run `cd src-tauri && cargo test --lib services::subscription` and `cargo clippy --all-targets -- -D warnings`.
- **Risks / compat**:
  - The wrappers preserve signatures, so behaviour is unchanged.
  - The widened cfg compiles the function into Linux test builds only.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed the gap and the line numbers.
  - Added the cfg-gate fix. Without it the keychain tests either fail to compile or never run in CI.
  - Added the explicit determinism strategy for the Gemini parsers and two quirk-pinning cases.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="data-17"></a>

### DATA-17: Add schema parity and idempotency tests for the migration chain
- **Type**: test
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/database/tests.rs
- **Problem**:
  - Nothing compares the schema a fresh install ends up with against the schema of an upgraded install.
  - Production init (database/mod.rs:123-140) always runs `create_tables()` **then** `apply_schema_migrations()`.
    `create_tables_on_conn` never sets `user_version`, so a fresh install starts at 0 and runs the whole v0→v15 chain on
    top of the freshly created tables.
  - Upgraded installs instead run `create_tables` over old tables plus migrations from their stored version.
  - Existing tests spot-check a few columns (database/tests.rs:187-330, 564-700).
  - A column added to only one path would break queries for one user population only.
  - `Database::memory()` (mod.rs:183-197) runs `create_tables` and seeding **without migrations**, so every unit test
    built on it uses a schema no production user has. For example, it lacks `providers.cost_multiplier`,
    `limit_daily_usd`, `limit_monthly_usd` and `provider_type`, which `migrate_v1_to_v2` adds (schema.rs:595-605). Today
    those are legacy columns that no code queries.
  - Partial idempotency coverage exists (tests.rs:506 re-runs `create_tables_on_conn`), but nothing re-runs
    `create_tables` plus migrations twice, which startup does on every launch.
- **Proposed solution**: In `database/tests.rs`:
  - Add a helper `schema_snapshot(conn) -> BTreeMap<String /*table*/, TableShape>`. `TableShape` holds:
    - columns from `PRAGMA table_info`, **sorted by name**, as (name, normalized type, notnull, normalized default, pk);
    - index names and columns from `PRAGMA index_list`/`index_info`.

    Normalization:
    - Uppercase types and map `BOOLEAN`→`INTEGER` only if the allowlist needs it.
    - Unquote defaults, and treat `'1.0'` and `'1'` the same only if justified.
    - Ignore `sqlite_autoindex_*` and `sqlite_sequence`.
  - Define the baseline as the **production fresh install**: empty DB + `create_tables_on_conn` + `apply_schema_migrations_on_conn`.
  - Tests:
    - `fresh_and_migrated_v0_schemas_match`: `LEGACY_SCHEMA_SQL` (tests.rs:14) + `create_tables_on_conn` + migrations,
      compared with the baseline.
    - `fresh_and_migrated_v1_schemas_match`: the same with `V3_8_SCHEMA_V1_SQL` (tests.rs:57).
    - `migrations_are_idempotent`: run `create_tables_on_conn` + migrations twice. The snapshots, `user_version` and the
      seeded row counts (`model_pricing`, `proxy_config`) must be equal.
    - `memory_schema_is_subset_of_production`: every table and column in `Database::memory()` exists in the baseline. The
      reverse direction is checked against an explicit `MEMORY_MISSING_COLUMNS` allowlist (the providers legacy columns
      above), with a comment per entry. This catches a future column added only via migration but used by code tested on
      `memory()`.
  - Any other drift found goes into a commented `KNOWN_DRIFT` allowlist **and a follow-up note**. Do **not** add
    migrations or bump `SCHEMA_VERSION` in this ticket.
- **Acceptance criteria**:
  - The tests pass on the current schema with only documented allowlist entries.
  - Adding a column or index to only `create_tables_on_conn` or only a migration makes at least one test fail. Verify this
    once locally by temporarily adding a column; do not commit that change.
- **Test plan**: Run `cd src-tauri && cargo test --lib database::tests::fresh_and_migrated database::tests::migrations_are_idempotent database::tests::memory_schema`.
- **Risks / compat**:
  - Test-only.
  - If the allowlist grows beyond about 5 entries, stop and report rather than normalizing differences away.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 refuted the cited drift *for production*: fresh installs do get the v1→v2 columns, because init always runs
    the full chain from v0. The real divergence is `Database::memory()`, which affects test fidelity.
  - The problem statement was corrected and the baseline redefined accordingly.
  - Added the memory()-vs-production check.
  - Specified sorted columns and normalization.
  - Explicitly forbade migrations in this ticket, so the effort stays S and nothing conflicts on `SCHEMA_VERSION`.
  - Making `memory()` run migrations is the real long-term fix but could change seeded data in many existing tests; it is
    deferred.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="devex-05"></a>

### DEVEX-05: Remove unused Rust crates and deduplicate major versions our manifest causes
- **Type**: refactor
- **Priority**: P2
- **Effort**: S
- **Files**: `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`
- **Problem**:
  - **Unused direct deps** (zero uses in `src-tauri/src`, `tests` or `build.rs`):
    - `tower-http = { version = "0.5", features = ["cors"] }` (`Cargo.toml:53`).
    - `http-body = "1"` (:58). Only `http_body_util` is used.
    - `objc2 = "0.5"` and `objc2-app-kit = { version = "0.2", features = ["NSColor"] }` (:99-101). These are the
      only entries of the `cfg(target_os = "macos")` dependency table. They pull a second objc2 stack next to
      Tauri's `objc2 0.6`.
  - **Duplicates that exist only because of our pins** (the version on the left is pulled only by `cc-switch`):

    | Crate | Our pin | Version used elsewhere |
    |---|---|---|
    | `tower` | 0.4.13 | 0.5.3 (axum, reqwest, tower-http 0.6) |
    | `tower-http` | 0.5.2 | — |
    | `brotli` | 7.0.0 | 8.0.2 (Tauri) |
    | `webpki-roots` | 0.26.11 | 1.0.6 (0.26.11 is a shim over it) |
    | `dirs` | 5.0.1 | 6.0.0 (Tauri, wry, tray-icon); 4.0.0 (auto-launch) |

  - The APIs we use are unchanged in the newer versions:
    - `tower::Service` (`proxy/server.rs:190`): tower 0.5.3 `lib.rs:219` re-exports `tower_service::Service`
      unconditionally.
    - `brotli::BrotliDecompress` (`proxy/content_encoding.rs:58`) keeps the same signature in brotli 8.
    - `webpki_roots::TLS_SERVER_ROOTS` (`proxy/hyper_client.rs:569`) exists in 1.0.6.
    - The `dirs` 5 and 6 platform modules are byte-identical.
- **Proposed solution**:
  - Delete `tower-http`, `http-body` and the whole macOS table (`objc2`, `objc2-app-kit`).
  - Change the pins to `tower = "0.5"`, `brotli = "8"`, `webpki-roots = "1"` and `dirs = "6"`.
  - Regenerate the lockfile with `cargo tree --offline --manifest-path src-tauri/Cargo.toml`, or any `cargo check`.
  - **Do not** use `cargo update -p tower …`. It fails with "specification `tower` is ambiguous".
  - No source change is expected.
- **Acceptance criteria**:
  - `cargo tree -i tower@0.4.13 --offline --manifest-path src-tauri/Cargo.toml` errors with "not found".
  - `cargo tree -d` no longer lists `tower`, `tower-http`, `brotli`, `brotli-decompressor` or `webpki-roots` as
    duplicates. `dirs` 5 and `dirs-sys` 0.4 are gone.
  - The `Cargo.lock` diff only **removes** these packages:
    - `tower 0.4.13`, `tower-http 0.5.2`
    - `brotli 7`, `brotli-decompressor 4`
    - `webpki-roots 0.26.11`
    - `dirs 5`, `dirs-sys 0.4`
    - the `objc2 0.5` / `objc-sys` / `block2 0.5` / `objc2-* 0.2` family

    It does not bump any other package.
  - `cargo clippy --all-targets -- -D warnings` and `cargo test` pass on Linux.
- **Test plan**:
  - Run `cargo test --manifest-path src-tauri/Cargo.toml --lib proxy::` (content-encoding and hyper-client tests),
    then the full `cargo test`.
  - Run the `cargo tree` checks above and `git diff --stat src-tauri/Cargo.lock`.
- **Risks / compat**:
  - The macOS-only removal cannot be compiled here. Grep finds 0 uses of `objc2` or `NSColor`, so rely on the
    macOS CI leg.
  - The brotli 8 decoder is behaviour-compatible, and PROXYCORE-07 relies on the same `Decompressor` API.
  - Feature unification is unchanged: axum's `tower-log` keeps `tracing/log` enabled.
  - No user-data impact.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 confirmed every claim on a scratch copy. It corrected the `cargo update` command (ambiguous spec)
    and showed that a plain resolve removes exactly the listed packages offline.
  - If `Cargo.lock` conflicts with SHELL-15 (which drops the `protocol-asset` feature) or another
    dependency-changing ticket, regenerate it with `cargo tree --offline`. Never hand-merge it.
  - PROXYCORE-11 edits `proxy/server.rs`. The `tower::Service` path is unchanged, so no code conflict is
    expected.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="devex-06"></a>

### DEVEX-06: Make the declared MSRV true and run CI on the pinned toolchain with `--locked`
- **Type**: devex
- **Priority**: P2
- **Effort**: S
- **Files**: `src-tauri/Cargo.toml`, `.github/workflows/ci.yml`, `.github/workflows/release.yml`, plus any Rust
  source flagged by newly enabled MSRV-gated clippy lints
- **Problem**:
  - `src-tauri/Cargo.toml:9` declares `rust-version = "1.85.0"`, but the committed lockfile cannot build on 1.85:
    - `time 0.3.47` / `time-core` / `time-macros`, `image 0.25.10` and `home 0.5.12` declare 1.88.
    - `zbus 5.14` / `zvariant 5.10` declare 1.87.
  - Clippy uses `rust-version` as its MSRV, so lints that suggest newer std APIs are silently disabled, even
    though the only toolchain ever used is `rust-toolchain.toml` → `channel = "1.95"`.
  - CI and release install `dtolnay/rust-toolchain@stable` (`ci.yml:67-70`, `release.yml:40-41`). The first
    `cargo` call then switches to 1.95 from `rust-toolchain.toml`, so every job installs two toolchains.
  - `cargo clippy` and `cargo test` run without `--locked` (`ci.yml:102,105`), so CI can test a different
    dependency set than the committed `Cargo.lock`. `cargo tree --locked` passes today.
  - The cache key (`ci.yml:91`) ignores the toolchain, so toolchain bumps restore stale `target/` directories.
- **Proposed solution**:
  1. Set `rust-version = "1.95"`, the only version CI actually verifies on all platforms.
     - Run `cargo clippy --all-targets -- -D warnings` and fix any newly enabled MSRV-gated lints with the
       mechanical suggestions.
     - If more than about 30 sites need fixes, set `"1.88"` instead (the highest `rust-version` among the locally
       available locked crates) and report it.
  2. In `ci.yml` (backend job) and `release.yml` (release job), before the Rust setup, add:
     ```yaml
     - name: Read Rust toolchain channel
       id: rust-toolchain
       shell: bash
       run: |
         ch=$(sed -nE 's/^channel *= *"([^"]+)".*/\1/p' rust-toolchain.toml)
         test -n "$ch"
         echo "channel=$ch" >> "$GITHUB_OUTPUT"
     ```
     - Replace `dtolnay/rust-toolchain@stable` with `dtolnay/rust-toolchain@master` and
       `toolchain: ${{ steps.rust-toolchain.outputs.channel }}`.
     - In CI, keep `components: rustfmt, clippy`.
     - Keep the existing `rustup target add` steps.
  3. Add `--locked` to the clippy and test steps in `ci.yml`.
  4. Change the cache key to
     `${{ runner.os }}-cargo-${{ steps.rust-toolchain.outputs.channel }}-${{ hashFiles('src-tauri/Cargo.lock') }}`,
     with restore-keys `${{ runner.os }}-cargo-${{ steps.rust-toolchain.outputs.channel }}-`.
- **Acceptance criteria**:
  - `rust-version` is `"1.95"`, or `"1.88"` with a reported reason.
  - `cargo clippy --locked --all-targets -- -D warnings` and `cargo test --locked` pass locally.
  - Neither workflow contains `dtolnay/rust-toolchain@stable`, and both parse as YAML.
  - The toolchain channel is read from `rust-toolchain.toml`, not hard-coded in YAML.
- **Test plan**:
  - Run the two cargo commands with `--manifest-path src-tauri/Cargo.toml`.
  - Parse both workflows with
    `python3 -c 'import yaml,sys;[yaml.safe_load(open(f)) for f in sys.argv[1:]]' .github/workflows/ci.yml .github/workflows/release.yml`.
- **Risks / compat**:
  - Downstream packagers on an older rustc get a clear MSRV error instead of a confusing one.
  - Clippy fallout from the newly enabled lints is unmeasured. A grep for the main suspect
    (`manual_is_multiple_of`, `% n == 0`) finds 0 hits.
  - `dtolnay/rust-toolchain@master` keeps the action's "install rustup if missing" step for the
    `windows-11-arm` and `ubuntu-22.04-arm` partner images.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 confirmed the false MSRV, with 1.88 as the true floor among available sources.
    - I re-ran the scan over every locked crate whose source is in the local registry.
    - The 195 macOS- and Windows-only crates are not available offline, so 1.88 is only a lower bound. That is
      why this ticket prefers `1.95`, which CI verifies.
  - Dropped the "components applied to the wrong toolchain" claim. It is harmless, because `rust-toolchain.toml`
    lists the same components.
  - **Do not** replace the action with a bare `run: rustup toolchain install`. That drops the rustup bootstrap on
    the partner ARM images.
  - **Do not** use `actions-rust-lang/setup-rust-toolchain`. It defaults `RUSTFLAGS=-D warnings` and adds its own
    cache, which changes build semantics.
  - The `windows-11-arm` leg already runs `shell: bash` steps (`release.yml:133-134`), so the read step is safe
    there.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="devex-07"></a>

### DEVEX-07: Upgrade vitest to 3.2 so tests use the app's Vite, add coverage, and typecheck the config files
- **Type**: devex
- **Priority**: P2
- **Effort**: M
- **Files**: `package.json`, `pnpm-lock.yaml`, `vitest.config.ts`, `.gitignore`, plus test files affected by
  vitest 3 mock semantics
- **Problem**:
  - `package.json` pins `"vite": "^7.3.0"` but `"vitest": "^2.0.5"`.
    - The lockfile resolves `vitest@2.1.9`, which depends on `vite 5.4.19`, as does `vite-node@2.1.9`.
    - The app itself uses `vite@7.3.0`.
    - Tests therefore transform code with a different Vite major than the shipped bundle, and two Vite majors
      are installed.
  - `pnpm typecheck` (`tsc --noEmit`) never checks `tsconfig.node.json`, which is only a `references` entry.
    Running `tsc -p tsconfig.node.json --noEmit` fails today with
    `vitest.config.ts(6,13): error TS2769 … Plugin<any> (vite@7.3.0) is not assignable to PluginOption (vite@5.4.19)`.
  - `vitest.config.ts:16-18` configures `coverage.reporter`, but no coverage provider is installed. The command
    the READMEs document (`README*.md:517`, `pnpm test:unit --coverage`) cannot run.
- **Proposed solution**:
  1. Bump `vitest` to `^3.2` (it supports vite 5, 6 and 7). Add `@vitest/coverage-v8` with the **same** version
     range. Do not jump to vitest 4.
  2. Configure coverage:
     - `provider: "v8"` and `include: ["src/**/*.{ts,tsx}"]`.
     - `exclude`: test files, `src/i18n/locales/**`, `src/icons/**` and `src/main.tsx`.
     - Keep `reporter: ["text", "lcov"]`. No thresholds yet.
     - Add the script `"test:coverage": "vitest run --coverage"` and add `coverage/` to `.gitignore`.
  3. Change `"typecheck"` to `tsc --noEmit && tsc -p tsconfig.node.json --noEmit`.
     `tsconfig.node.tsbuildinfo` is already ignored by `*.tsbuildinfo`.
  4. Fix any tests broken by vitest 3 semantics. The main one: `mockReset()` now restores the original
     `vi.fn(impl)` implementation instead of a no-op.
- **Acceptance criteria**:
  - `pnpm why vite` shows a single `vite@7.x`.
  - `pnpm typecheck` passes, including `vitest.config.ts`.
  - `pnpm test:unit` passes with no fewer tests than before (462 at HEAD).
  - `pnpm test:coverage` and the documented `pnpm test:unit --coverage` both write `coverage/lcov.info`.
- **Test plan**: `pnpm install && pnpm typecheck && pnpm test:unit && pnpm test:coverage`.
- **Risks / compat**:
  - There are 107 `mockReset` / `resetAllMocks` / `restoreAllMocks` / `mockRestore` call sites across 68 test
    files, so some fallout is expected (hence M).
  - No runtime code changes.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 reproduced the TS2769 error and the two installed Vite majors. `@vitejs/plugin-react@4.7.0`
    already supports vite 7, so it needs no bump.
  - **Scheduling**: this needs registry access and `pnpm install`. Run it in the serial dependency step, not in
    the shared-`node_modules` parallel batch.
  - If more than about 25 test files need semantic fixes, stop and report rather than rewriting tests broadly.
  - Do not add coverage thresholds, and do not change `setupTests.ts` behaviour beyond what the upgrade needs.
  - After this lands, the README `--coverage` lines become true. DEVEX-16 deliberately leaves them alone.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="devex-09"></a>

### DEVEX-09: Extend Prettier to tests and root config files
- **Type**: devex
- **Priority**: P3
- **Effort**: S
- **Files**: `package.json`, about 9 test files, `vite.config.ts`, `tsconfig.node.json`, `components.json`,
  `postcss.config.cjs`, `tailwind.config.cjs`
- **Problem**:
  - `package.json:13-14` formats and checks only `src/**/*.{js,jsx,ts,tsx,css,json}`.
  - A read-only `prettier --check` (prettier 3.6.2) finds drift in 9 of 75 test files:
    `GlobalProxySettings`, `PricingEditModal`, `ProviderList`, `WebdavSyncSection`, `mimoTokenPlanPresets`,
    `useCommonConfigSave`, `useSettings`, `keepLastGoodUsage` and `providerConfigUtils.codex`.
  - It also finds drift in `vite.config.ts`, `tsconfig.node.json`, `components.json`, `postcss.config.cjs` and
    `tailwind.config.cjs`.
  - The CI format gate (`ci.yml:50-51`) never sees these files.
- **Proposed solution**:
  - Change both scripts to cover
    `"src/**/*.{js,jsx,ts,tsx,css,json}" "tests/**/*.{ts,tsx}" "*.{ts,cjs,json}"` (`--check` and `--write`).
  - Do **not** add a `scripts/**` glob. Prettier 3 exits with code 2 when a pattern matches no files, and
    DEVEX-17 deletes `scripts/*.js`. DEVEX-11 adds `"scripts/**/*.mjs"` itself when it creates that directory.
  - No `.prettierignore` is needed with explicit globs.
  - Run `pnpm format` once and commit only the formatting changes.
- **Acceptance criteria**:
  - `pnpm format:check` passes and covers `tests/**` and the root configs.
  - The diff touches only files that `prettier --check` reported.
  - `pnpm typecheck` and `pnpm test:unit` still pass.
- **Test plan**: `pnpm format && pnpm format:check && pnpm typecheck && pnpm test:unit`.
- **Risks / compat**:
  - A one-time reformat of test files conflicts with any open branch that edits them.
  - Once this lands, every ticket's new test files must be Prettier-clean. The implementation brief already
    requires `prettier --write` on changed files.
- **Depends on**: none. Land last; see the landing order.
- **Review notes**:
  - Skeptic 1 reproduced the 9 + 5 files and the unmatched-glob exit code 2.
  - Removed the scripts glob and the redundant `.prettierignore`.
  - **Land after every other ticket in the batch** and re-run `pnpm format` at landing time. Several of the
    affected tests (`ProviderList`, `useSettings`, `WebdavSyncSection`, `GlobalProxySettings`,
    `PricingEditModal`) are edited by other areas' tickets.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="devex-10"></a>

### DEVEX-10: Add the `pnpm lint` (ESLint) gate that CONTRIBUTING already promises
- **Type**: devex
- **Priority**: P2
- **Effort**: M
- **Files**: `package.json`, `pnpm-lock.yaml`, `eslint.config.js` (new), `.github/workflows/ci.yml`, plus any source
  violating error-level rules
- **Problem**:
  - `CONTRIBUTING.md` documents a linter that does not exist: `:45` (`| pnpm lint | ESLint check |`), `:60`
    ("ESLint for linting") and the zh copy at `:173` and `:188`.
  - `package.json` has no `lint` script and no eslint dependency.
  - The code carries 3 disable directives, so people run ESLint ad hoc:
    - `src/components/settings/AboutSection.tsx:424` `react-hooks/exhaustive-deps`
    - `src/lib/userAgent.ts:14` `no-control-regex`
    - `src/lib/requestOverrides.ts:72` `no-control-regex`
  - Rules-of-hooks violations are runtime bugs that tsc cannot catch.
  - CI runs only typecheck, format and unit tests.
- **Proposed solution**:
  1. Add devDependencies `eslint@^9`, `typescript-eslint@^8` (used for its parser only) and
     `eslint-plugin-react-hooks@^5`. That is 3 packages, none of them bundled. `@eslint/js` and `globals` are not
     needed for this rule set.
  2. Create a flat `eslint.config.js` (ESM, because the package is `"type": "module"`):
     - Global ignores: `dist/**`, `src-tauri/**`, `scripts/**`, `coverage/**`, `node_modules/**`.
     - One config object for `src/**/*.{ts,tsx}` and `tests/**/*.{ts,tsx}` with `tseslint.parser` (JSX enabled)
       and `plugins: { "react-hooks": reactHooks }`.
     - Rules:
       - `react-hooks/rules-of-hooks: "error"`
       - `react-hooks/exhaustive-deps: "warn"`
       - `no-debugger`, `no-control-regex`, `no-dupe-keys`, `no-unreachable`: all `"error"`
     - **No** `recommended` presets and no type-aware rules.
  3. Add the script `"lint": "eslint src tests"` and a `pnpm lint` step in the CI frontend job. Warnings do not
     fail the build.
  4. Fix any error-level violations.
- **Acceptance criteria**:
  - `pnpm lint` exits 0.
  - A deliberately conditional `useState` in a component makes it exit non-zero.
  - It does not lint `dist/`, `src-tauri/target/**` or `scripts/`.
  - CI runs it.
- **Test plan**:
  - `pnpm install && pnpm lint`.
  - Negative check: add a temporary rules-of-hooks violation and confirm the failure.
  - `pnpm typecheck && pnpm test:unit`.
- **Risks / compat**:
  - Adds 3 devDependencies.
  - The number of existing rules-of-hooks violations is unknown. Tests that call hooks from lowercase helpers
    get "called in function X that is neither a component nor a hook".
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed. It found that `eslint .` would parse generated files such as
    `src-tauri/target/**/__global-api-script.js` and `dist/**` as ES modules and fail. That is fixed by global
    ignores plus explicit `src tests` paths.
  - **Scheduling**: needs registry access and `pnpm install`, so use the serial dependency step.
  - Pin ESLint 9. `eslint-plugin-react-hooks@5` does not declare ESLint 10.
  - Do not use plugin v6/v7 or its `recommended` config, which turns on many React Compiler rules.
  - If more than about 20 error sites need fixing, stop and report.
  - Fix violations by renaming helpers to `useX`/PascalCase or restructuring the code. Do not add new
    `eslint-disable` comments.
  - CONTRIBUTING needs no edit once this lands.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="devex-11"></a>

### DEVEX-11: Generate the updater `latest.json` with a tested script and fail the release on missing updater artifacts
- **Type**: devex
- **Priority**: P2
- **Effort**: M
- **Files**: `scripts/release/build-latest-json.mjs` (new), `tests/scripts/buildLatestJson.test.ts` (new),
  `.github/workflows/release.yml`, `package.json` (format globs, only if DEVEX-09 has landed)
- **Problem**:
  - Every installed client polls the auto-update manifest at `tauri.conf.json:64-66` →
    `releases/latest/download/latest.json`.
  - That manifest is assembled by about 75 lines of untested bash `echo` (`release.yml:657-733`).
    - A platform is added only if both its URL and `.sig` were found (`:701-728`). A missing platform is
      **silently omitted**.
    - The upstream asset steps only warn when updater artifacts are missing:
      - Windows x64 MSI or sig: `:469`, `:474`
      - AppImage or sig: `:528`, `:531`
      - macOS `.sig`: `:314`
  - The realistic trigger is a *green* build whose bundle output path or file name changed, for example after a
    Tauri CLI upgrade. That would publish a manifest that drops a platform's users from auto-update.
    - Failed legs cannot publish, because `publish-release` has `needs: release` (`:590`).
    - The signing step already exits on an empty secret (`:137-141`).
    - Releases are created with `prerelease: true` (`:612`), so the manifest goes live only after a maintainer
      promotes the release.
  - `gh release download "$TAG" --dir dl` (`:655`) downloads every installer just to read the `.sig` files.
- **Proposed solution**:
  1. Write `scripts/release/build-latest-json.mjs` (Node ≥ 18, no dependencies).
     - CLI: `--dir <dir> --tag vX.Y.Z --repo owner/name --out <file> [--require <comma list>] [--pub-date <iso>]`.
     - Map file name to platform keys exactly, checking arm64 before x64:

       | Asset suffix | Platform keys |
       |---|---|
       | `*-macOS.tar.gz` | `darwin-aarch64` and `darwin-x86_64` (one universal tarball) |
       | `*-Windows-arm64.msi` | `windows-aarch64` |
       | `*-Windows.msi` | `windows-x86_64` |
       | `*-Linux-arm64.AppImage` or `.appimage` | `linux-aarch64` |
       | `*-Linux-x86_64.AppImage` or `.appimage` | `linux-x86_64` |

     - Ignore any other `.sig` with a note on stderr.
     - Trim signatures and reject empty ones.
     - Output `{ version: tag without "v", notes: "Release <tag>", pub_date, platforms: { <key>: { signature, url } } }`
       using `JSON.stringify(obj, null, 2)`.
       - `url` is `https://github.com/<repo>/releases/download/<tag>/<file>`.
       - `pub_date` is UTC ISO without milliseconds, or the `--pub-date` value.
     - The default `--require` is all six keys. Exit 1 and list any missing platforms.
  2. In the `assemble-latest-json` job:
     - Add `actions/checkout@v6`.
     - Change the download to `gh release download "$TAG" --dir dl --repo "$GITHUB_REPOSITORY" --pattern '*.sig'`.
     - Replace the bash generator with
       `node scripts/release/build-latest-json.mjs --dir dl --tag "$TAG" --repo "$REPO" --out latest.json`. The
       runner's preinstalled Node is enough; adding `actions/setup-node` with `node-version-file` is optional.
  3. Make updater artifacts mandatory upstream:
     - Windows x64: a missing MSI or MSI `.sig` → `throw`, as ARM64 already does at `:466-472`.
     - Linux: a missing AppImage or AppImage `.sig` → `exit 1`.
     - macOS: a missing `.tar.gz.sig` → `exit 1`.
     - Portable zip, `.deb` and `.rpm` stay optional.
- **Acceptance criteria**:
  - The script's output parses as JSON and is **schema-compatible** with the old manifest (same keys and
    nesting).
  - A missing required platform exits non-zero with a message naming it.
  - `release.yml` parses as YAML, no longer contains the `echo '{'` generator, and downloads only `*.sig`.
- **Test plan**:
  - `tests/scripts/buildLatestJson.test.ts` (`// @vitest-environment node`):
    - Create a temp dir (`fs.mkdtempSync`) with fake `.sig` files named like the real assets,
      e.g. `CC-Switch-v1.2.3-macOS.tar.gz.sig`, `…-Windows.msi.sig`, `…-Windows-arm64.msi.sig`,
      `…-Linux-x86_64.AppImage.sig` and `…-Linux-arm64.AppImage.sig`.
    - Run the script with `execFileSync(process.execPath, [...])`.
  - Cases:
    - "maps all six platform keys with correct URLs"
    - "darwin keys share the universal tarball"
    - "fails listing windows-x86_64 when its sig is absent"
    - "ignores stray sigs such as foo.deb.sig"
    - "rejects an empty signature and trims whitespace"
    - "`--require` override allows partial output"
    - "deterministic output with --pub-date"
  - Run `pnpm vitest run tests/scripts`.
- **Risks / compat**:
  - The stricter checks can block a release that would previously have shipped an incomplete manifest. That is
    intended.
  - The Tauri updater parses JSON, so the whitespace changes are harmless.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed the code facts but showed the failure scenario was overstated. A failed leg cannot
    publish, signatures are base64 (so escaping is moot), the release is a prerelease until promoted, and the
    output is "schema-compatible", not "byte-compatible".
  - The ticket is kept as defensive hardening of the single most critical release artifact. It becomes more
    valuable if anyone bumps the Tauri CLI.
  - Test via `execFileSync`. Do not import the `.mjs` from TypeScript, because `allowJs` is off and the import
    would fail typecheck.
  - If DEVEX-09 has landed, add `"scripts/**/*.mjs"` to both Prettier globs in this PR.
  - Coordinate `release.yml` edits with DEVEX-12, 13, 08 and 06 (see the landing order).
  - Release-workflow behaviour itself cannot be run here. The script tests and the YAML parse are the gate.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="devex-13"></a>

### DEVEX-13: Close latent secret-exposure gaps in the Vite config and workflows
- **Type**: security
- **Priority**: P2
- **Effort**: S
- **Files**: `vite.config.ts`, `.github/workflows/ci.yml`, `.github/workflows/release.yml`,
  `tests/config/buildSecurity.test.ts` (new)
- **Problem**:
  1. `vite.config.ts:30` has `envPrefix: ["VITE_", "TAURI_"]`.
     - Vite 7.3's `loadEnv` copies every `process.env` key that matches a prefix into the client env.
     - During releases, `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` are written to
       `$GITHUB_ENV` (`release.yml:183-186`) before `pnpm tauri build` runs `beforeBuildCommand:
       pnpm run build:renderer`.
     - Today only `import.meta.env.DEV` is referenced (`src/components/settings/SettingsPage.tsx:162`), so
       nothing leaks yet.
     - Any future wholesale `import.meta.env` access would inline the **updater signing key** into the shipped
       JS.
     - Tauri 2's own variables use the `TAURI_ENV_` prefix.
  2. `.github/workflows/ci.yml` has no `permissions:` block, so the token gets the repository default scope.
  3. Secrets in `release.yml` are expanded directly into script bodies:
     - The signing key at `:137`, `:143` and `:184-185`.
     - The Apple secrets at `:196`, `:204`, `:207`, `:212` and `:215`.
     - On the format-error path, `:164` prints the first 10 characters of the key. GitHub masks only whole
       secret values.
     - More important: the value written to `GITHUB_ENV` is `KEY_B64` (`:173`), a re-encoding of the rebuilt key
       file. It is not the registered secret, so GitHub does **not** mask it in later logs.
- **Proposed solution**:
  1. Set `envPrefix: ["VITE_", "TAURI_ENV_"]`.
  2. In `ci.yml`, add top-level `permissions: { contents: read }` and `persist-credentials: false` on checkout.
  3. In `release.yml`:
     - Pass secrets through each step's `env:` map (`TAURI_KEY_RAW`, `TAURI_KEY_PASSWORD`, `APPLE_CERTIFICATE`,
       `APPLE_CERTIFICATE_PASSWORD`, `KEYCHAIN_PASSWORD`) and reference them as quoted shell variables.
     - Delete the key-prefix `echo` at `:164`.
     - Add `echo "::add-mask::$KEY_B64"` before writing it to `$GITHUB_ENV`.
     - Keep one `env:` map per step.
  4. Add `tests/config/buildSecurity.test.ts` (node env). Read files as **text**; do not import `vite.config.ts`,
     which pulls in `code-inspector-plugin`. Assert:
     - `envPrefix` contains no exact `"TAURI_"` entry.
     - Every line in `.github/workflows/*.yml` that contains `${{ secrets.` is a YAML map entry of the form
       `^\s*[A-Za-z_][A-Za-z0-9_]*:\s*\$\{\{\s*secrets\.[A-Za-z0-9_]+\s*\}\}\s*$`. That covers `env:` and
       `with:` entries, including `claude.yml:52`.
     - `release.yml` contains `::add-mask::`.
- **Acceptance criteria**:
  - The test passes.
  - `grep -n 'head -c 10' .github/workflows/release.yml` finds nothing.
  - `pnpm build:renderer` passes, and both workflows parse as YAML.
- **Test plan**: `pnpm vitest run tests/config/buildSecurity.test.ts`, `pnpm build:renderer`, and the YAML parse.
- **Risks / compat**:
  - Any future code that wants Tauri build variables must use `import.meta.env.TAURI_ENV_*`, which are Tauri 2's
    actual names. Nothing uses them today.
  - `persist-credentials: false` is safe because CI never pushes.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed all items as latent hygiene and added the missing `::add-mask::` for the re-encoded key.
    That matters more than the 10-character echo.
  - **Moved out**: removing `assetProtocol` and the `protocol-asset` feature now belongs to **SHELL-15**, which
    already removes both, adds a Rust config test and narrows the CSP. Do not touch `tauri.conf.json` or
    `Cargo.toml` here.
  - Dropped the "often read/write default" claim, which is unverifiable.
  - Tauri's docs write `'TAURI_ENV_*'`, with a literal `*` that matches nothing. Use `TAURI_ENV_`.
  - This ticket is second in the `release.yml` chain and first in the `ci.yml` chain.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="devex-14"></a>

### DEVEX-14: Make unmocked Tauri commands fail loudly in tests and mock the remaining Tauri modules
- **Type**: test
- **Priority**: P3
- **Effort**: S
- **Files**: `tests/msw/handlers.ts`, `tests/msw/tauriMocks.ts`, `tests/msw/unmocked.ts` (new), `tests/setupTests.ts`,
  `tests/msw/harness.test.ts` (new)
- **Problem**:
  - The mock layer routes unknown commands to the network:
    - `tests/msw/tauriMocks.ts:7-30` routes every `invoke(cmd)` to `fetch("http://tauri.local/" + cmd)`.
    - `tests/msw/handlers.ts` defines 58 handlers and no catch-all.
    - `tests/setupTests.ts:11` uses `onUnhandledRequest: "warn"`.
  - An unmocked command does a real DNS lookup, which fails fast here (ENOTFOUND). The rejection is swallowed by
    TanStack Query or a `try/catch`, so tests pass while silently exercising error paths.
  - A read-only `vitest run` at HEAD (462 tests) logs exactly 18 MSW warnings from 2 commands:
    - `get_installed_skills`, 14 times, from `tests/components/SettingsDialog.test.tsx` and
      `tests/integration/SettingsDialog.test.tsx`.
    - `list_profiles`, 4 times, from `tests/integration/App.test.tsx`.
  - `@tauri-apps/api/window` is not mocked. `getCurrentWindow()` throws in jsdom (`App.tsx:454`, `:484`), which
    logs 8 stack traces in the App integration test.
  - `plugin-process`, `plugin-dialog` and `api/app` are also unmocked.
  - The event-listener map (`tauriMocks.ts:31`) is never cleared. No leak was demonstrated, because every
    `listen()` user unsubscribes on unmount, but resetting it is cheap defence.
- **Proposed solution**:
  1. Add handlers for `get_installed_skills` (→ `[]`) and `list_profiles`. The latter returns a value of the
     `ProfilesResponse` shape from `src/lib/api/profiles.ts`; use the empty/default shape.
  2. Add `tests/msw/unmocked.ts` exporting `recordUnmockedTauriCommand(cmd)` and `takeUnmockedTauriCommands()`.
     - Append a final catch-all to `handlers`:
       `http.post(\`${TAURI_ENDPOINT}/:command\`, ...)`.
     - It records the command, writes `console.error("[test] unmocked Tauri command: <cmd>")`, and returns
       `HttpResponse.text("[test] unmocked Tauri command: <cmd>", { status: 501 })`, so `invoke` rejects with the
       name.
     - `server.use()` overrides are prepended, so they still win.
  3. Update `setupTests.ts`:
     - Use `onUnhandledRequest: "error"`, so non-Tauri URLs cannot reach the network.
     - At the **end** of `afterEach`, after `cleanup()`, the state reset, `server.resetHandlers()` and
       `vi.clearAllMocks()`:
       - call `resetTauriEventListeners()` (new export of `tauriMocks.ts`);
       - throw if `takeUnmockedTauriCommands()` is non-empty, with a message listing the commands.
  4. In `tauriMocks.ts`, add default `vi.mock`s:
     - `@tauri-apps/api/window`: `getCurrentWindow()` returns a stub with async no-op `minimize`,
       `toggleMaximize`, `close` and `setDecorations`, `isMaximized → false`, and `onResized → unlisten fn`.
     - `@tauri-apps/plugin-process`: `exit` and `relaunch` as `vi.fn()`.
     - `@tauri-apps/plugin-dialog`: `message`, `ask → false`, `confirm → false`, `open → null`, `save → null`.
     - `@tauri-apps/api/app`: `getVersion → "0.0.0-test"`.
     - Test-file `vi.mock`s still override these. `tests/hooks/useProxyStatus.test.tsx` already overrides the
       setup mock of `api/core` this way.
- **Acceptance criteria**:
  - `pnpm test:unit` passes with **zero** MSW "unhandled request" warnings and no `getCurrentWindow` stack traces.
  - Invoking an unknown command in a test fails that test with a message naming the command.
- **Test plan**: `tests/msw/harness.test.ts` with these cases:
  - "unmocked invoke rejects with the command name". Call `invoke("definitely_unmocked")`, assert the rejection
    message, then call `takeUnmockedTauriCommands()` inside the test so `afterEach` stays green.
  - "server.use override beats the catch-all".
  - "event listeners are reset between tests". Two sequential `it`s: the first registers via `listen` **without**
    unlistening; the second emits and asserts the handler was not called.

  Then run `pnpm test:unit`.
- **Risks / compat**:
  - New tests from other areas that trigger unmocked commands will fail after merge. That is intended, but it
    adds integration work; see the review notes.
  - Mocking `getVersion` may change what `AboutSection` renders in SettingsDialog tests. Run the whole suite.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 refuted "slow or hanging DNS" (it fails in 7 ms) and the listener-leak claim. It also showed that a
    501 catch-all on its own would make unmocked commands *quieter*, because MSW's warning would disappear. That
    is fixed with recording, `console.error` and the `afterEach` assertion.
  - Added the missing `@tauri-apps/api/window` mock.
  - Effort M→S: the editor's measured run shows only 2 commands need handlers. Priority P2→P3.
  - The `afterEach` check must run **last**, so that a throw does not skip cleanup.
  - **Landing**: merge after the other areas' new component tests, or have the integrator add handlers for any
    command they trigger.
  - Async work that outlives a test may be attributed to the next test in the same file. Fix this with a
    handler, not by weakening the check.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="devex-15"></a>

### DEVEX-15: Restore main-window size and centering in `tauri.windows.conf.json`
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: `src-tauri/tauri.windows.conf.json`, `tests/config/tauriPlatformConfig.test.ts` (new)
- **Problem**:
  - Tauri merges the platform config with JSON Merge Patch (RFC 7396): `tauri-utils-2.8.3/src/config/parse.rs`
    calls `json_patch::merge`. That merge **replaces arrays wholesale** (`json-patch-3.0.1/src/lib.rs:661-678`).
  - `src-tauri/tauri.windows.conf.json` redefines `app.windows` with only 6 fields: label, `title: "CC Switch"`,
    `titleBarStyle`, visible, minWidth and minHeight.
  - On Windows the merged main window therefore loses `width: 1000`, `height: 650` and `center: true`
    (`tauri.conf.json:18-25`).
    - It falls back to Tauri's defaults, 800×600 (`tauri-utils-2.8.3/src/config.rs:2053-2059`), clamped by
      `minWidth` to 900×600, and is not centred.
    - `resizable` and `fullscreen` defaults match the base values, so they do not matter.
  - No Rust code sizes or centres the window. The window-state plugin (`lib.rs:314-316`) masks the problem once a
    state file exists.
  - The bug shows on first launch, after the state file is deleted, and when lightweight mode re-creates the
    window from config (`src-tauri/src/lightweight.rs:58-66`) without saved state.
- **Proposed solution**:
  - Add `"width": 1000, "height": 650, "center": true` to the Windows override. Keep `title: "CC Switch"`,
    `titleBarStyle`, `visible`, `minWidth` and `minHeight`.
  - Add `tests/config/tauriPlatformConfig.test.ts` (node env):
    - Implement RFC 7396 merge in about 15 lines.
    - Merge `tauri.conf.json` with `tauri.windows.conf.json`.
    - Assert the merged `main` window has `width === 1000`, `height === 650`, `center === true`,
      `minWidth === 900`, `minHeight === 600` and `title === "CC Switch"`.
    - Also assert generically that every key of the base main window except `title` and `titleBarStyle` keeps
      its base value.
- **Acceptance criteria**:
  - The test passes.
  - It fails if `width` or `center` is removed from the Windows file.
  - Both JSON files remain valid.
- **Test plan**: `pnpm vitest run tests/config/tauriPlatformConfig.test.ts`, with cases "windows main window
  inherits size and centering" and "windows overrides only title and titleBarStyle".
- **Risks / compat**:
  - Config-only change.
  - Existing users keep their saved window state, because the window-state plugin restores over the config.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed the merge semantics in the crate sources.
  - Corrections:
    - Only width, height and center matter.
    - There is no "reset window" feature.
    - The original acceptance criterion "cargo check parses both files" was wrong on Linux, because tauri-build
      reads only the target platform's file. The vitest merge test is the only gate.
  - Priority P2→P3: cosmetic, first launch only.
  - Note for maintainers, not in scope: the base config's `title` is `""`, so Linux uses an empty window title.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="devex-16"></a>

### DEVEX-16: Fix contributor-facing drift in docs, the labeler, issue and PR templates, and stale config
- **Type**: docs
- **Priority**: P3
- **Effort**: S
- **Files**:
  - `CONTRIBUTING.md`
  - `README.md`, `README_ZH.md`, `README_JA.md`, `README_DE.md`: Development Guide and Project Structure sections
    only
  - `.github/labeler.yml`
  - `.github/ISSUE_TEMPLATE/{bug_report,feature_request,question}.yml`
  - `.github/pull_request_template.md`
  - `.github/workflows/stale.yml`
  - `flatpak/README.md`
- **Problem**:
  - `CONTRIBUTING.md` is stale in several places:
    - `:15` says "translations for English, Chinese, and Japanese".
    - `:113-118`, and the zh copy at `:241-246`, say "three languages" and list
      `src/locales/{en,zh,ja}/translation.json`. The real files are `src/i18n/locales/{en,zh,zh-TW,ja}.json`.
  - The README project tree (`README*.md:553`, ZH `:556`) shows `├── locales/` directly under `src/`.
  - Stated prerequisites are out of date:
    - `CONTRIBUTING.md:23-24` and `:151-152`, and `README*.md:442-444` (ZH `:445-447`), say
      "Node.js 18+ / pnpm 8+ / Rust 1.85+".
    - Vite 7 needs Node `^20.19.0 || >=22.12.0`, `.node-version` is 22.12.0, the lockfile is v9 (pnpm ≥ 9; CI uses
      pnpm 10), and the toolchain is pinned to Rust 1.95 in `rust-toolchain.toml`.
  - `README*.md:495-496` say "Run tests with test-hooks feature" (`cargo test --features test-hooks`). That
    feature only toggles `doc(hidden)` (`src-tauri/src/commands/provider.rs:93,140`), so the command is just
    `cargo test`.
  - `CONTRIBUTING.md:62` / `:190` say "Command names must use camelCase".
    - Commands are snake_case (`invoke("get_init_error")`, `invoke("restart_app")`); only argument keys are
      camelCase (`{ appType }`).
    - Only 2 of 265 command names are camelCase legacy (`queryProviderUsage`, `testUsageScript`).
  - `.github/labeler.yml:26` `"src/locales/**"` matches nothing, so the `i18n` label never applies. `:8`
    `"index.html"` is redundant with `src/**`.
  - The "Related App" dropdowns in `bug_report.yml:49-55`, `feature_request.yml` and `question.yml` lack
    Claude Desktop, Grok Build and Hermes, which are first-class apps (`src/lib/api/types.ts:2-10`).
  - The PR template checklist omits `pnpm test:unit`, `cargo fmt --check` and `cargo test`, all of which CI runs.
  - `stale.yml:40-41` has `exempt-issue-created-after: '2020-01-01'`, which is not an `actions/stale` input. Its
    comment claims a reaction-based exemption that does not exist.
  - `flatpak/README.md:3` says the manifest is used "via CI", but no workflow builds a flatpak.
- **Proposed solution**: Correct each item using wording that is **true at HEAD**:
  - i18n: `src/i18n/locales/{en,zh,zh-TW,ja}.json`, four languages, "add every key to all four files". Update the
    README trees to `├── i18n/` and `│   └── locales/`.
  - Prerequisites: "Node.js 22 LTS (see `.node-version`; Vite 7 needs ≥ 20.19), pnpm 10, Rust: rustup installs
    the pinned toolchain from `rust-toolchain.toml` automatically".
  - Replace the `test-hooks` example with plain `cargo test`.
  - Replace the camelCase rule with: "Command names are snake_case; argument keys passed from the frontend are
    camelCase. Do not add new camelCase command names."
  - Labeler: change `:26` to `src/i18n/locales/**` and drop the redundant `index.html`.
  - Add the 3 apps to the three templates, keeping "Other" last.
  - Extend the PR checklist with the three missing commands.
  - Delete the invalid stale input and its comment.
  - Change the flatpak README wording to "local builds".
- **Acceptance criteria**:
  - This grep returns nothing:
    `grep -rnE "src/locales|Node\.js 18\+|pnpm 8\+|Rust 1\.85|three languages|三种语言|English, Chinese, and Japanese|features test-hooks|must use camelCase|命令名必须使用 camelCase" CONTRIBUTING.md README*.md .github`
  - `grep -n "^│   ├── locales/" README*.md` returns nothing.
  - All `.github/**/*.yml` files parse as YAML.
  - Every labeler glob matches an existing path.
  - Marketing and sponsor sections are untouched: the diff stays inside the listed sections.
- **Test plan**:
  - Run the two greps above.
  - Run `python3 -c "import yaml,glob;[yaml.safe_load(open(f)) for f in glob.glob('.github/**/*.yml',recursive=True)]"`.
  - Check the labeler globs with `ls src/i18n/locales`.
- **Risks / compat**: Docs and repo metadata only.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed nearly everything. Corrections it made:
    - 2 camelCase commands exist.
    - `index.html` is redundant, not broken.
    - `CONTRIBUTING.md:15` is stale too.
    - The acceptance grep missed the README tree line.
    - The original wording depended on DEVEX-02 and DEVEX-08.
  - The wording is now true at HEAD, so this ticket has no dependencies.
  - Leave the `pnpm lint` row, the "ESLint for linting" line and the README `--coverage` examples **untouched**.
    DEVEX-10 and DEVEX-07 make those true. If either is dropped from the plan, remove the corresponding lines in
    a follow-up.
  - Do not edit README marketing or sponsor sections.
  - Priority P2→P3.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="devex-17"></a>

### DEVEX-17: Remove the broken icon scripts and unused npm dependencies; guard icon metadata with a test
- **Type**: refactor
- **Priority**: P3
- **Effort**: S
- **Files**:
  - Delete: `scripts/extract-icons.js`, `scripts/filter-icons.js`
  - Edit: `package.json`, `pnpm-lock.yaml`, `pnpm-workspace.yaml`, `.gitignore`, `src/icons/extracted/index.ts`
    (header comment only)
  - New: `tests/icons/iconMetadata.test.ts`
- **Problem**:
  - The two scripts are broken:
    - `package.json:5` declares `"type": "module"`, but both scripts use `require` and `__dirname`, so both throw
      on start.
    - `filter-icons.js:96` requires `./generate-icon-index.js`, which does not exist.
    - If someone fixed and ran `extract-icons.js`, it would **overwrite** the hand-maintained
      `src/icons/extracted/index.ts` (`:99`), `metadata.ts` (`:165`) and `README.md` (`:204`).
    - `index.ts:1-2` still says "Auto-generated … Do not edit manually", which is false.
  - Runtime dependencies with zero imports in `src/`, `tests/` or the configs:
    - `jsonc-parser`
    - `@radix-ui/react-visually-hidden`
    - `@tauri-apps/plugin-store` (the Rust plugin is used; the JS binding never is)
    - `@lobehub/icons-static-svg` (used only by the broken script)
  - `prettier` is a devDependency but is imported at runtime (`src/components/UsageScriptModal.tsx:19-21`).
  - `pnpm-workspace.yaml` allow-lists builds for `@tailwindcss/oxide`. That package is absent from the lockfile;
    the repo uses Tailwind 3.4.
  - `.gitignore` lists `extract-icons.js` and `filter-icons.js` even though both are tracked.
- **Proposed solution**:
  - Delete both scripts and their `.gitignore` lines.
  - Remove the 4 unused dependencies and move `prettier` to `dependencies`. Update the lockfile with
    `pnpm install --lockfile-only`, which does not touch `node_modules`.
  - Drop the stale `@tailwindcss/oxide` entry.
  - Replace the index header with "Maintained by hand: add the asset file and an entry here (and in
    metadata.ts)".
  - Add `tests/icons/iconMetadata.test.ts`: every key of `iconMetadata` (`@/icons/extracted/metadata`) exists in
    `icons` or `iconUrls` (`@/icons/extracted`). There are 85 metadata keys, and 0 are missing today.
- **Acceptance criteria**:
  - `pnpm install --frozen-lockfile` succeeds with the updated lockfile.
  - `pnpm typecheck`, `pnpm test:unit` and `pnpm build:renderer` pass.
  - `grep -rn "icons-static-svg\|jsonc-parser\|react-visually-hidden\|plugin-store" package.json src` returns
    nothing.
  - No file under `src/icons/extracted/` is deleted.
- **Test plan**:
  - Run `pnpm install --lockfile-only` and `pnpm install --frozen-lockfile --offline`, if allowed.
  - Then `pnpm typecheck && pnpm vitest run tests/icons && pnpm build:renderer`.
- **Risks / compat**:
  - The bundle is unaffected.
  - `@radix-ui/react-visually-hidden` stays as a transitive dependency of other Radix packages, which is fine.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed the facts but showed the original test spec would misfire:
    - 69 of 95 files are SVG sources inlined as strings.
    - `claw.svg`, `claude.svg`, `openai.svg` and `gemini.svg` are imported by `BrandIcons.tsx:7-10`, not by
      `index.ts`.
    - "iconUrls ⊂ iconList" is tautological (`index.ts:133-135`).
  - Dropped the orphan-asset rule entirely. Under a precise rule only `algocode.svg` is truly unreferenced
    (`amuxapi-icon.svg` is the source of the inlined `amux` icon). Icon files may be partner branding, so do
    **not** delete any.
  - Kept only the metadata guard.
  - **Scheduling**: if the batch forbids even `pnpm install --lockfile-only`, do the script, header, `.gitignore`
    and test parts in the batch, and leave the `package.json` and lockfile edits to the serial dependency step.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="fearch-05"></a>

### FEARCH-05: Gate other apps' provider queries and common-config loaders in ProviderForm behind the active appId
- **Type**: perf
- **Priority**: P3
- **Effort**: M
- **Files**: `src/lib/query/queries.ts`, `src/components/providers/forms/ProviderForm.tsx`, `src/components/providers/forms/hooks/useOpenclawFormState.ts`, `src/components/providers/forms/hooks/useHermesFormState.ts`, `src/components/providers/forms/hooks/useOmoModelSource.ts`, `src/components/providers/forms/hooks/useCodexCommonConfig.ts`, `src/components/providers/forms/hooks/useGeminiCommonConfig.ts`, `tests/hooks/useCodexCommonConfig.test.tsx` (new), `tests/hooks/useGeminiCommonConfig.test.tsx` (new), `tests/lib/providersQuery.test.tsx` (new)
- **Problem**: Opening the provider form for any app runs other apps' work.
  - **Three extra provider lists**: `useOpenclawFormState.ts:62` `useProvidersQuery("openclaw")`,
    `useHermesFormState.ts:81` `useProvidersQuery("hermes")` and `useOmoModelSource.ts:48`
    `useProvidersQuery("opencode")`.
    - All three run unconditionally. `useProvidersQuery` has no `enabled` option (`queries.ts:51-90`).
    - With `staleTime: 0` that is 6 extra IPCs (`getAll` + `getCurrent`) on every form open.
  - **Codex common-config hook**: `ProviderForm.tsx:747-754` calls `useCodexCommonConfig` with
    `initialData: undefined` for non-codex apps.
    - Its "new mode" effect (`useCodexCommonConfig.ts:253-292`) loads the codex snippet (`:127`).
    - If the snippet has content, it calls the TOML backend (`configApi.updateTomlCommonConfigSnippet`) and
      `onConfigChange`, which mutates unused Codex editor state while the user edits a Claude provider.
  - **Gemini common-config hook**: same pattern (`useGeminiCommonConfig.ts`).
  - This is wasteful but not functionally harmful. Claude submit never reads `codexConfig`, and
    `commonConfigEnabled` is chosen per app.
  - The codebase already has the right pattern: `useCommonConfigSnippet({ ..., enabled: appId === "claude" })`
    (`ProviderForm.tsx:735`) and `useOpenClawLiveProviderIds(appId === "openclaw")`.
- **Proposed solution**:
  1. **Query option**: add `enabled?: boolean` to `UseProvidersQueryOptions` and forward it as
     `enabled: options?.enabled ?? true`.
  2. **OpenClaw and Hermes form state**: both hooks already receive `appId`. Call
     `useProvidersQuery("openclaw", { enabled: appId === "openclaw" })` and
     `useProvidersQuery("hermes", { enabled: appId === "hermes" })`.
  3. **OMO model source**: `useOmoModelSource` gets a new `enabled` param, and ProviderForm passes
     `appId === "opencode"`.
     - It gates only the providers query.
     - Do not gate it by `isOmoCategory`: `existingOpencodeKeys` feeds the regular OpenCode duplicate-key check
       (`ProviderForm.tsx:905-913`).
  4. **Common-config hooks**: `useCodexCommonConfig` and `useGeminiCommonConfig` get `enabled?: boolean`
     (default `true`). ProviderForm passes `appId === "codex"` / `appId === "gemini"`.
     - When disabled: skip the snippet load (set `isLoading` false), skip every effect that calls `configApi` or
       `onConfigChange`, and return the same default shape.
     - Mirror `useCommonConfigSnippet`'s `enabled` handling.
  5. **Leave `useCopilotAuth()` / `useCodexOauth()` ungated** (see review notes).
- **Acceptance criteria**:
  - `useProvidersQuery(app, { enabled: false })` issues no `get_providers`/`get_current_provider`.
  - `useOpenclawFormState`/`useHermesFormState` with another appId issue no `get_providers` for their app.
  - `useCodexCommonConfig({ enabled: false })` and `useGeminiCommonConfig({ enabled: false })` call no `configApi`
    method and never call `onConfigChange`.
  - Existing form and hook tests pass unchanged.
- **Test plan**:
  - `tests/lib/providersQuery.test.tsx` (new), with an MSW counter: `"enabled=false issues no get_providers"`.
  - `tests/hooks/useCodexCommonConfig.test.tsx` (new), with `vi.mock("@/lib/api")` for `configApi`:
    - `"enabled=false: no snippet load, no TOML call, no onConfigChange"`;
    - `"enabled default: loads snippet"`.
  - `tests/hooks/useGeminiCommonConfig.test.tsx` (new): the same two cases.
  - Run `pnpm vitest run tests/hooks tests/lib && pnpm typecheck`.
- **Risks / compat**:
  - The disabled hooks must return stable default shapes (empty arrays, `false`, the default snippet), so render
    code is unaffected.
  - `appId` is fixed for a form instance, so the effects never need to re-run when `enabled` flips.
- **Depends on**: FEARCH-07 (both edit `useProvidersQuery`; land 07 first)
- **Review notes**:
  - Skeptic 1 confirmed the wasted queries and effects, and found a **regression in the original plan**.
    - `codex_oauth` is a **Claude** (and Claude Desktop) preset type.
    - `useCodexOauth().isAuthenticated` feeds `ClaudeFormFields` and the hard submit gate at
      `ProviderForm.tsx:1157`.
    - Gating it to `appId === "codex"` would block saving every Claude Codex-OAuth provider.
    - The auth queries are cheap (staleTime 30 s, shared with CopilotAuthSection/CodexOAuthSection), so that part
      is **dropped entirely**.
  - Gating `existingOpencodeKeys` by appId rather than `isOmoCategory` is mandatory.
  - The ProviderForm-render acceptance criterion is restated at hook level, because there is no ProviderForm
    render harness.
  - Re-prioritized to P3: the cost is invisible IPC work. Effort is M because of the two common-config hooks and
    three new test files.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="fearch-06"></a>

### FEARCH-06: Lazy-load secondary views and the provider dialogs to shrink the startup bundle
- **Type**: perf
- **Priority**: P3
- **Effort**: M
- **Files**: `src/App.tsx`, `src/components/skills/SkillsPage.tsx`, `src/components/skills/skillsHeaderActions.ts` (new), `src/config/hermesProviderPresets.ts`, `src/utils/hermesProviderSource.ts` (new), `src/components/providers/ProviderCard.tsx`, `tests/integration/App.test.tsx`
- **Problem**:
  - There is no `React.lazy` anywhere in `src`, and `vite.config.ts` has no chunking config.
  - App statically imports every page and panel (`App.tsx:60-97`): `SettingsPage` (which pulls in recharts through
    `UsageDashboard`), `UsageScriptModal`, `UnifiedMcpPanel`, `PromptPanel`, `SkillsPage`, `UnifiedSkillsPanel`,
    `AgentsPanel`, `UniversalProviderPanel`, `SessionManagerPage`, `WorkspaceFilesPanel` and the OpenClaw/Hermes
    panels.
  - It also imports `AddProviderDialog`/`EditProviderDialog`. These pull in `ProviderForm`, every preset file
    (openclaw 65 KB, opencode 53 KB, codex 46 KB, claude 45 KB, hermes 44 KB of source) and CodeMirror.
  - Everything is parsed at startup, although the default view is the provider list.
  - Two value imports pin code to the entry chunk:
    - `getSkillsPageHeaderActions` is a value export of `SkillsPage.tsx:82` that App uses.
    - `ProviderCard.tsx:18` imports `isHermesReadOnlyProvider` from the 44 KB `@/config/hermesProviderPresets`.
- **Proposed solution**:
  1. **Lazy views**: convert these to `lazy(() => import(...).then(m => ({ default: m.X })))` (or a plain `lazy`
     for default exports): SettingsPage, UsageScriptModal, UnifiedMcpPanel, PromptPanel, SkillsPage,
     UnifiedSkillsPanel, AgentsPanel, UniversalProviderPanel, SessionManagerPage, WorkspaceFilesPanel, EnvPanel,
     ToolsPanel, AgentsDefaultsPanel and HermesMemoryPanel.
     - Keep these eager: ProviderList, AppSwitcher, ProfileSwitcher, the proxy toggles, ConfirmDialog,
       DeepLinkImportDialog, FirstRunNoticeDialog, EnvWarningBanner, OpenClawHealthBanner and UpdateBadge.
     - Type-only imports (`import type { SkillsPageSource }`) are fine.
  2. **Suspense placement**: put `<Suspense fallback={<ViewSpinner/>}>` **inside** each view's existing
     `motion.div`, so the `AnimatePresence` keys and transitions are unchanged.
  3. **Dialogs**: lazy-load `AddProviderDialog`/`EditProviderDialog` behind a "mounted once opened" latch:
     `const [addMounted, setAddMounted] = useState(false)`, set true the first time `isAddOpen` becomes true, then
     `{addMounted && <Suspense fallback={null}><AddProviderDialog open={isAddOpen} … /></Suspense>}`. Do the same
     for edit, keyed on `editingProvider !== null`.
     - After the first open, the dialogs stay mounted as today, so the exit animation and state behaviour are
       unchanged.
  4. **Move the skills helper**: move `SKILLS_PAGE_HEADER_ACTIONS` and `getSkillsPageHeaderActions`, plus the
     `SkillsPageSource` type, to `src/components/skills/skillsHeaderActions.ts`. Re-export them from
     `SkillsPage.tsx`. App imports the new module.
  5. **Move the Hermes helper**: move `isHermesReadOnlyProvider` and its two marker constants to
     `src/utils/hermesProviderSource.ts`. Re-export them from `hermesProviderPresets.ts`. ProviderCard imports the
     small module.
  6. **No `vite.config.ts` change**:
     - Once their importers are lazy, CodeMirror and recharts split naturally.
     - framer-motion and @dnd-kit are needed by the initial view anyway.
     - Skipping the change also avoids conflicts with DEVEX-09 and DEVEX-13.
- **Acceptance criteria**:
  - App.tsx has no static value import of the 16 modules listed in steps 1 and 3.
  - ProviderCard does not import `@/config/hermesProviderPresets`.
  - `pnpm build:renderer` (a plain Vite build, which runs in the container) emits separate chunks for the lazy
    views, with `@codemirror` and `recharts` code outside the entry chunk. Record the before/after entry-chunk size
    in the commit body. This is informational, not a gate.
  - `tests/integration/App.test.tsx` passes.
  - No behaviour change apart from a spinner on the first navigation to a view.
- **Test plan**:
  - Update `tests/integration/App.test.tsx` to use `await screen.findBy…` after view switches and dialog opens.
    `vi.mock` also applies to dynamic imports.
  - Add `"lazy settings view renders after navigation"` and `"add-provider dialog mounts on first open and stays mounted"`.
  - Run `pnpm vitest run tests/integration && pnpm typecheck && pnpm build:renderer`.
- **Risks / compat**:
  - Imperative refs (`promptPanelRef`, `mcpPanelRef`, `skillsPageRef`, `unifiedSkillsPanelRef`) are `null` until
    the chunk loads.
    - Verify every call site tolerates `null`. `App.tsx:1386` `execute(skillsPageRef.current)` passes the raw
      value, so check `execute`.
  - The Tauri CSP is unaffected: the chunks are same-origin scripts. SHELL-15 narrows only `connect-src`.
  - No persisted data.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 confirmed the facts and found three flaws in the plan. Changes:
    - Dropped `manualChunks`: no startup gain for framer-motion and @dnd-kit.
    - Added the `isHermesReadOnlyProvider` move. Without it, the Hermes presets stay in the entry chunk.
    - Replaced "mount dialogs only when open" with a latch. Unmounting on close removes the Radix/FullScreenPanel
      exit animation and resets state, which contradicts the "no behaviour change" criterion.
  - Value is modest: Tauri serves local assets, so the saving is JS parse and eval time. Hence P3.
  - Keep the scope tight. Do not lazy-load ProviderList or anything in the header.
  - Watch for a Suspense fallback flash inside `AnimatePresence mode="wait"`. Wrapping inside the `motion.div` is
    required.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="fearch-11"></a>

### FEARCH-11: Localize the provider form's zod validation messages and delete dead schema files
- **Type**: i18n
- **Priority**: P2
- **Effort**: S
- **Files**: `src/lib/schemas/provider.ts`, `src/lib/schemas/common.ts` (delete), `src/lib/schemas/mcp.ts` (delete), `src/lib/schemas/settings.ts` (delete), `src/i18n/locales/{en,zh,zh-TW,ja}.json`, `tests/lib/providerSchema.test.ts` (new)
- **Problem**:
  - The provider form schema hard-codes Chinese messages (`src/lib/schemas/provider.ts:38-53`):
    ```ts
    websiteUrl: z.string().url("请输入有效的网址").optional().or(z.literal("")),
    settingsConfig: z.string().min(1, "请填写配置内容").superRefine(... message: parseJsonError(error) ...)
    ```
  - `parseJsonError` (`:6-36`) builds Chinese strings and even rewrites English engine text ("意外的", "符号", "预期").
  - These messages reach the UI through `<FormMessage>`: the `settingsConfig` error field
    (`ProviderForm.tsx:1844-1854`) and the `websiteUrl` field (`BasicFormFields.tsx:160-170`).
  - All three provider forms use `zodResolver(providerSchema)`: `ProviderForm.tsx:404`,
    `GrokBuildProviderForm.tsx:159` and `ClaudeDesktopProviderForm.tsx:345`.
  - English and Japanese users see Chinese validation errors.
  - `src/lib/schemas/common.ts`, `mcp.ts` and `settings.ts` have no importers in `src/` or `tests/`. They are dead
    code.
- **Proposed solution**:
  1. **Lazy messages**: keep the single exported `providerSchema`, so the three callers stay untouched. Make the
     messages lazy with zod 4 error callbacks that read the default i18next instance at validation time:
     - `import i18n from "i18next"`. Do **not** import `@/i18n`, which initializes resources on import.
     - `websiteUrl`: `z.string().url({ error: () => i18n.t("providerForm.websiteUrlInvalid", { defaultValue: "请输入有效的网址" }) })`.
     - `.min(1, { error: () => i18n.t("providerForm.fillConfigContent", { defaultValue: "请填写配置内容" }) })`.
       The key already exists in all 4 locales and is unused.
     - `parseJsonError` returns `i18n.t("providerForm.configJsonErrorPosition", { detail, position })`,
       `…configJsonErrorLineColumn` `{ line, column }`, `…configJsonErrorDetail` `{ detail }`, or the existing
       `providerForm.configJsonError` for non-`SyntaxError` input.
     - Drop the Chinese word substitutions. `detail` is the engine's message.
  2. **New keys**: add `providerForm.websiteUrlInvalid`, `configJsonErrorPosition`, `configJsonErrorLineColumn` and
     `configJsonErrorDetail` to all 4 locales.
  3. **Delete** the three dead schema files.
- **Acceptance criteria**:
  - No CJK literal remains in `src/lib/schemas/provider.ts` outside `defaultValue`s.
  - Validation messages follow the current i18n language without recreating the schema.
  - `src/lib/schemas/` contains only `provider.ts`.
  - `pnpm typecheck` and `pnpm format:check` pass.
- **Test plan**: `tests/lib/providerSchema.test.ts` (new).
  - Setup: `i18n.addResourceBundle("zh", "translation", { providerForm: { websiteUrlInvalid: "URL_INVALID", fillConfigContent: "CONFIG_REQUIRED", configJsonErrorPosition: "JSONERR {{position}}", configJsonErrorLineColumn: "JSONERR {{line}}:{{column}}", configJsonErrorDetail: "JSONERR {{detail}}" } }, true, true)`.
  - Cases:
    - `"invalid websiteUrl yields the translated message"`;
    - `"empty settingsConfig yields the translated required message"`;
    - `"invalid JSON yields a configJsonError* message"`: assert the message starts with `JSONERR`, because V8's
      wording varies across Node versions;
    - `"messages follow a resource change without recreating the schema"`.
  - Run `pnpm vitest run tests/lib/providerSchema.test.ts && pnpm typecheck && pnpm format:check`.
- **Risks / compat**:
  - The resolver and schema identity are unchanged, so form behaviour is unchanged.
  - CONFIG-03's notes mention `schemas/settings.ts:32-35` only as a type declaration, not an importer, so deleting
    it is safe.
- **Depends on**: DEVEX-03
- **Review notes**:
  - Skeptic 2 confirmed all facts: 7 keys missing everywhere, Chinese zod messages, 3 dead files.
  - Parts 1 (add the 7 keys) and 4 (the used-key guard test) are strict subsets of **DEVEX-03**, which adds those
    keys plus 3 more and a repo-wide `tests/i18n/usedKeys.test.ts`.
    - Both parts are removed here, to avoid locale-file conflicts and duplicate guards.
    - If DEVEX-03 is not in the final plan, restore them.
  - Chose zod 4 lazy `error` callbacks over a `createProviderSchema(t)` factory. A non-memoized factory would give
    `zodResolver` a new schema on every render.
  - `z.ZodIssueCode.custom` is deprecated in zod 4 but works. Do not churn it.
  - Tests run with empty i18n resources (`tests/setupTests.ts:12-22`), hence the `addResourceBundle` setup.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="fearch-12"></a>

### FEARCH-12: Make drag-sort optimistic with rollback and keep one provider comparator
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: `src/hooks/useDragSort.ts`, `src/lib/query/queries.ts`, `src/utils/providerSort.ts` (new), `tests/hooks/useDragSort.test.tsx`, `tests/utils/providerSort.test.ts` (new)
- **Problem**:
  1. **Snap-back**: `handleDragEnd` (`useDragSort.ts:54-110`) awaits `providersApi.updateSortOrder` and then
     invalidates. Nothing writes the new order into the cache first. After the drop, dnd-kit resets its transforms
     and the card snaps back to its old slot until the IPC and the refetch finish.
  2. **Two comparators**:
     - The display order comes from `useDragSort.ts:20-41`, which uses a locale-aware name tie-break when either
       `createdAt` is missing.
     - `queries.ts:24-45` `sortProviders` uses `sortIndex ?? MAX_SAFE_INTEGER`, missing `createdAt` treated as 0,
       and a fixed `"zh-CN"` locale.
     - No consumer depends on the order of `data.providers`: App only filters, and `useDragSort` re-sorts.
     - `Object.fromEntries` would re-order integer-like ids anyway, so the query-side sort is dead weight.
- **Proposed solution**:
  1. **Shared comparator**: move the display comparator from `useDragSort` into `src/utils/providerSort.ts`
     **unchanged**, as `compareProviders(a, b, locale)` and `sortProviderList(providers, locale)`, keeping the
     i18n-language → locale mapping. `useDragSort` uses it.
  2. **Query**: delete `sortProviders` from `queries.ts`. The query returns `providers` as received.
  3. **Optimistic update** in `handleDragEnd`:
     1. Compute `updates`.
     2. `await queryClient.cancelQueries({ queryKey: ["providers", appId] })`.
     3. Snapshot `previous = getQueryData<ProvidersQueryData>(["providers", appId])`.
     4. If `previous` exists, `setQueryData` with each provider's new `sortIndex`.
     5. Call the API.
     6. On error, restore `previous` (if any) and show the existing error toast.
     7. `finally`: invalidate `["providers", appId]` and `["failoverQueue", appId]`.
     - Keep the inner try around `updateTrayMenu`.
     - Keep the success toast as is (changing it is a product decision).
- **Acceptance criteria**:
  - The cache reflects the new order before the API resolves.
  - On API rejection, the cache equals the snapshot.
  - With no seeded cache, nothing throws.
  - `queries.ts` contains no sorting.
  - The display order for the existing `useDragSort` fixtures is unchanged.
- **Test plan**:
  - `tests/hooks/useDragSort.test.tsx`:
    - `"applies optimistic order before API resolves"`: seed `["providers", appId]`, use a deferred
      `updateSortOrder` promise, and assert `getQueryData` before resolving;
    - `"rolls back cache on failure"`;
    - `"works without a seeded cache"`.
    - Existing tests stay.
  - `tests/utils/providerSort.test.ts`: cases for both or one `sortIndex` set, missing `createdAt`, equal
    `createdAt`, the name tie-break per locale, and equal `sortIndex`.
  - Run `pnpm vitest run tests/hooks/useDragSort.test.tsx tests/utils/providerSort.test.ts`.
- **Risks / compat**:
  - The visible order is unchanged, because the display comparator is kept as is.
  - `sortIndex` persistence is unchanged.
- **Depends on**: FEARCH-07 (both edit `useProvidersQuery`'s `queryFn`)
- **Review notes**:
  - Skeptic 2 confirmed the missing optimistic update.
  - Refuted two claims:
    - The race with the 10 s refetch is already neutralized by `invalidateQueries` (`cancelRefetch: true`). The
      new `cancelQueries` matters only because of the new optimistic write.
    - The comparator mismatch is duplication, not a visible bug.
  - Changed the original "unify on one rule (order may change once)" to **keep the display comparator and delete
    the query-side sort**, so no user sees a reorder.
  - Re-labelled from perf to fix (UX snap-back), P3.
  - Test pitfall: `providersApi.updateTrayMenu` is not in the test's `vi.mock("@/lib/api")`. It throws inside the
    inner try today, so keep that try.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="fearch-13"></a>

### FEARCH-13: Add unit tests for the untested provider config helpers (common snippet, API key, wire_api)
- **Type**: test
- **Priority**: P2
- **Effort**: M
- **Files**: `tests/utils/providerConfigUtils.json.test.ts` (new), `tests/utils/providerConfigUtils.codex.test.ts`, `src/utils/providerConfigUtils.ts` (delete `getCodexBaseUrl` only)
- **Problem**:
  - `src/utils/providerConfigUtils.ts` (1534 lines) has exported helpers on the save path with no direct tests:
    - `updateCommonConfigSnippet` (92), `hasCommonConfigSnippet` (139), `getApiKeyFromConfig` (155),
      `applyTemplateValues` (203), `hasApiKeyField` (248) and `setApiKeyInConfig` (280);
    - `hasTomlCommonConfigSnippet` (352) and `isCodexChatWireApi` (709);
    - `setCodexWireApi` (791). It runs on every non-official Codex submit with a non-empty config
      (`ProviderForm.tsx:1287-1290`) and in a form effect (`:632`).
  - They deep-merge and strip user JSON and do TOML line surgery. A regression corrupts saved provider configs.
  - `getCodexBaseUrl` (1242) has no callers.
  - `tests/hooks/useApiKeyState.test.tsx` covers `setApiKeyInConfig` for claude only, indirectly.
- **Proposed solution**:
  - Add table-driven vitest suites that pin **current** behaviour.
  - Delete the dead `getCodexBaseUrl`.
  - No other production change. If a test exposes a real bug, keep the test as `it.todo` or a `// BUG:` comment
    and report it as a follow-up.
- **Acceptance criteria**:
  - Each listed function except the deleted one has at least 3 cases, including malformed input.
  - `grep -rn getCodexBaseUrl src` is empty.
  - The suite is green, and `pnpm typecheck` passes.
- **Test plan**:
  - `tests/utils/providerConfigUtils.json.test.ts`:
    - `updateCommonConfigSnippet`:
      - enable merges nested `env`;
      - disable removes only the snippet keys;
      - an invalid snippet returns `error`; assert truthiness, not the Chinese text;
      - an enable → disable round trip restores the original **when config and snippet are disjoint**;
      - a separate case documents that a pre-existing key with the same value as the snippet is also removed on
        disable. This is current behaviour of `deepRemove`, `:31-49`.
    - `hasCommonConfigSnippet`: subset, non-subset, invalid JSON.
    - `getApiKeyFromConfig` / `hasApiKeyField` / `setApiKeyInConfig` per app type:
      - claude `ANTHROPIC_AUTH_TOKEN` vs `ANTHROPIC_API_KEY` via `apiKeyField`;
      - **codex uses `env.CODEX_API_KEY`** (`:185-188`, `:265-267`, `:314-323`), not `auth.OPENAI_API_KEY`;
      - gemini env;
      - `createIfMissing` true and false.
    - `applyTemplateValues`: replaces `${VAR}` and leaves unknown placeholders.
  - `tests/utils/providerConfigUtils.codex.test.ts`:
    - `setCodexWireApi`: adds to the provider section, replaces an existing value, no provider section, CRLF input,
      idempotent;
    - `isCodexChatWireApi`;
    - `hasTomlCommonConfigSnippet`.
  - Run `pnpm vitest run tests/utils && pnpm typecheck`.
- **Risks / compat**: Tests only, plus one dead-function deletion.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed every line number and the lack of tests.
  - Fixed the plan's factual errors:
    - Codex keys live in `env.CODEX_API_KEY`. That branch is probably vestigial, so pin it rather than "fix" it.
    - Delete `getCodexBaseUrl` instead of testing it.
    - The round trip holds only for disjoint data.
    - Assert `error` truthiness, not the Chinese text.
  - **Do not add array-valued snippet cases** that pin array *replacement*. After CONFIG-04, the frontend
    `deepMerge` (`:13-29`) is expected to move to an array union.
  - Effort is M at most; S+ is realistic.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="fearch-14"></a>

### FEARCH-14: Extract ProviderForm's provider-meta assembly into a pure tested helper
- **Type**: refactor
- **Priority**: P3
- **Effort**: M
- **Files**: `src/components/providers/forms/ProviderForm.tsx`, `src/components/providers/forms/helpers/buildProviderMeta.ts` (new), `tests/components/buildProviderMeta.test.ts` (new)
- **Problem**:
  - `performSubmit` (`ProviderForm.tsx:1259-1566`, about 300 lines) mixes per-app `settingsConfig` assembly,
    provider-key selection, endpoint handling and a roughly 110-line `meta` builder (`:1452-1562`), inside a
    2578-line component.
  - The meta builder decides persisted fields: `apiFormat`, `apiKeyField`, `authBinding`, `isFullUrl`,
    `codexChatReasoning`, `promptCacheRouting`, the pricing fields, `localProxyRequestOverrides`, and so on.
  - None of it is unit-testable today. The only ProviderForm test covers `normalizeCodexCatalogModelsForSave`.
  - The add-mode endpoint block contains dead code: `needsClearEndpoints` (`:1424-1432`) sits inside
    `if (!isEditMode && draftCustomEndpoints.length > 0)`, so `draftCustomEndpoints.length === 0` is always false.
- **Proposed solution**:
  1. **Extract** `buildProviderMeta(input: ProviderMetaInput, deps: { now: () => number }): ProviderMeta | undefined`
     covering:
     - the add-mode custom-endpoint merge and the partner flags (`:1411-1450`);
     - `baseMeta`/`providerType` (`:1452-1456`);
     - the `nextMeta` literal (`:1458-1555`);
     - the `codexFastMode` deletion (`:1557-1559`).
     - `input` is a plain object with exactly the values used today: `appId`, `category`, `isEditMode`,
       `initialMeta`, `payloadMeta`, `draftCustomEndpoints`, `activePreset` (partner fields), `templatePreset`
       (`providerType`), the three common-config flags, `endpointAutoSelect`, `isCopilotProvider`,
       `isCodexOauthProvider`, the two account ids, `codexFastMode`, `localCodexApiFormat`, `codexChatReasoning`,
       `promptCacheRouting`, `customUserAgent`, `overridesResult` + `shouldApply`, `pricingConfig`,
       `localApiFormat`, `localApiKeyField`, the three codex-anthropic fields, `supportsFullUrl` and
       `localIsFullUrl`.
     - Move the code **verbatim** (same expression order and conditions). Only replace `Date.now()` with
       `deps.now()`.
  2. **Delete** the dead `needsClearEndpoints` branch. Keep `mergeProviderMeta(initialData?.meta, customEndpointsToSave)`.
  3. **ProviderForm** calls `payload.meta = buildProviderMeta(collectMetaInput(), { now: Date.now })`.
  4. **Out of scope (deferred)**:
     - extracting per-app `settingsConfig` assembly and provider-key selection; FEARCH-02 already extracts
       Codex/Gemini;
     - the random OMO key at `:1372-1376`. It is dead, because `mutations.ts:58-64` regenerates OMO ids, but
       harmless. Leave it.
     - GrokBuildProviderForm adopting the helper.
- **Acceptance criteria**:
  - `performSubmit` builds `meta` only through `buildProviderMeta`.
  - ProviderForm.tsx shrinks by at least 100 lines.
  - `buildProviderMeta` has the tests below.
  - `pnpm typecheck` and the existing tests pass.
- **Test plan**: `tests/components/buildProviderMeta.test.ts`.
  - Claude:
    - custom with `apiFormat` `openai_chat` and `apiKeyField` `ANTHROPIC_API_KEY`;
    - official: `apiFormat`/`apiKeyField` undefined.
  - Codex:
    - `openai_chat` with `codexChatReasoning` and non-`auto` `promptCacheRouting`;
    - `anthropic` with `impersonateClaudeCode` and `maxOutputTokens`: `""` and `"0"` → undefined, `"4096"` → 4096.
  - Auth:
    - Copilot → `authBinding` and `githubAccountId`;
    - `codex_oauth` → `authBinding` and `codexFastMode` kept;
    - not codex-oauth → `"codexFastMode" in meta === false`.
  - Pricing: enabled/disabled; `pricingModelSource` `inherit` → undefined.
  - `isFullUrl`: only when supported and non-official.
  - Add-mode draft endpoints → `custom_endpoints` with the injected `now`. Partner `isPartner` and
    `partnerPromotionKey`.
  - Edit mode: unknown keys from `initialMeta` are preserved.
  - `commonConfigEnabled` is chosen per app.
  - Run `pnpm vitest run tests/components/buildProviderMeta.test.ts && pnpm typecheck`.
- **Risks / compat**:
  - Behaviour drift in persisted `meta`. A pre-refactor characterization test is not feasible: the logic lives in
    the component closure, and there is no ProviderForm render harness.
  - Mitigations: a verbatim move, a reviewer line-by-line diff of the moved block, and tests derived from the
    original conditions.
- **Depends on**: FEARCH-02 (both edit `performSubmit`)
- **Review notes**:
  - Skeptic 2 confirmed the structure and both dead-code claims.
  - Skeptic 2 showed that "write snapshots against the pre-refactor code first" is impossible, and that the full
    `buildProviderPayload` input (35-40 fields plus `Date.now`/`randomUUID`) pushes the original past M.
  - Narrowed to the meta builder, which has the highest persisted-data value and the fewest moving parts.
    Settings-config and provider-key extraction are deferred to a follow-up.
  - Keep the random OMO key untouched. Removing it couples correctness to `mutations.ts`.
  - Sequence after FEARCH-02. FEARCH-15 and FEARCH-16 edit other regions of the same file.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="fearch-15"></a>

### FEARCH-15: Deduplicate provider-key field UI and validation for OpenCode/OpenClaw/Hermes
- **Type**: refactor
- **Priority**: P3
- **Effort**: S
- **Files**: `src/components/providers/forms/ProviderForm.tsx`, `src/components/providers/forms/ProviderKeyField.tsx` (new), `src/components/providers/forms/helpers/validateProviderKey.ts` (new), `tests/components/ProviderKeyField.test.tsx` (new), `tests/components/validateProviderKey.test.ts` (new)
- **Problem**:
  - The key input with its inline messages is copy-pasted three times (`ProviderForm.tsx:1876-2084`, about 70 lines
    each). The copies differ only in:
    - the i18n prefix (`opencode.*`, `openclaw.*`, `hermes.form.*`);
    - the setter;
    - Hermes passing English `defaultValue`s;
    - the OpenCode block being gated by `!isAnyOmoCategory`.
  - The submit validation is triplicated (`:1054-1139`):
    ```ts
    const keyPattern = /^[a-z0-9]+(-[a-z0-9]+)*$/;
    if (appId === "opencode" && !isAnyOmoCategory) {
      if (!opencodeForm.opencodeProviderKey.trim()) { toast.error(t("opencode.providerKeyRequired")); return; }
      if (!keyPattern.test(opencodeForm.opencodeProviderKey)) { toast.error(t("opencode.providerKeyInvalid")); return; }
      if (isProviderKeyLockStateLoading) { toast.error(t("providerForm.providerKeyStatusLoading", ...)); return; }
      if (!isProviderKeyLocked && additiveExistingProviderKeys.includes(...)) { toast.error(t("opencode.providerKeyDuplicate")); return; }
    ```
  - The JSX re-inlines the regex nine more times (`:1903, 1919, 1932, 1969, 1985, 1998, 2039, 2055, 2068`).
- **Proposed solution**:
  1. **Helpers**: `helpers/validateProviderKey.ts` exports:
     - `PROVIDER_KEY_PATTERN`;
     - `validateProviderKey(key, { existingKeys, locked, lockLoading })` → the first failing code in today's
       order: `"required"` → `"invalid"` → `"loading"` → `"duplicate"` (only when `!locked`), or `null`;
     - `getProviderKeyInlineIssues(key, { existingKeys, locked })` → `{ invalid: boolean; duplicate: boolean }`,
       where `invalid` requires a non-empty key.
  2. **Field component**: `ProviderKeyField` takes `{ id, value, onChange, i18n: { label, placeholder, hint, lockedHint, invalid, duplicate } (keys + defaultValues), existingKeys, locked, lockLoading }`.
     - It renders the label with `*`, an input that keeps the existing `toLowerCase().replace(/[^a-z0-9-]/g, "")`
       transform, and `disabled={locked || lockLoading}`.
     - It shows the destructive border, the duplicate and invalid messages (both can show at once, as today), and
       the hint or locked hint otherwise.
  3. **ProviderForm**:
     - Use `ProviderKeyField` in the three `beforeNameSlot` branches, keeping the DOM ids `opencode-key`,
       `openclaw-key` and `hermes-key`.
     - Replace the three submit blocks with one loop over a per-app message map. `"loading"` →
       `providerForm.providerKeyStatusLoading`.
     - Keep the OpenCode `modelsRequired` soft issue outside the helper.
- **Acceptance criteria**:
  - The regex is defined once.
  - The three call sites use `ProviderKeyField`.
  - The i18n keys, `defaultValue`s, check order and DOM ids are unchanged.
  - An empty key shows the hint, not an error.
- **Test plan**:
  - `tests/components/validateProviderKey.test.ts`: the order of codes, `duplicate` ignored when `locked`, and
    `invalid` false for an empty key.
  - `tests/components/ProviderKeyField.test.tsx`:
    - `"lowercases and strips invalid chars"`;
    - `"shows duplicate message when not locked"`;
    - `"shows invalid and duplicate together"`;
    - `"shows locked hint and is disabled when locked"`;
    - `"disabled while lock state loading"`;
    - `"empty value shows hint"`.
  - Run `pnpm vitest run tests/components/ProviderKeyField.test.tsx tests/components/validateProviderKey.test.ts && pnpm typecheck`.
- **Risks / compat**: A pure UI refactor. No test references the DOM ids today, but keep them.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed every line and noted the risk: `"required"` must not drive an inline error, because an
    empty key shows the hint today. `"loading"` gets no new inline message; the field is already disabled.
  - Added the separate inline-issues function, because today's UI can show `invalid` and `duplicate` at once.
    A single-code return would change that.
  - Re-prioritized to P3 (maintainability).
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="fearch-16"></a>

### FEARCH-16: Resolve Add-dialog presets by the same ids as the forms and extract the new-provider payload builder
- **Type**: refactor
- **Priority**: P3
- **Effort**: S
- **Files**: `src/components/providers/AddProviderDialog.tsx`, `src/components/providers/forms/ProviderForm.tsx`, `src/components/providers/forms/ClaudeDesktopProviderForm.tsx`, `src/components/providers/forms/helpers/presetEntries.ts` (new), `src/components/providers/helpers/buildNewProviderPayload.ts` (new), `tests/components/buildNewProviderPayload.test.ts` (new)
- **Problem**:
  - ProviderForm builds Claude preset ids from the **filtered** list (`ProviderForm.tsx:699-704`):
    ```ts
    return providerPresets.filter((p) => !p.hidden)
      .map<PresetEntry>((preset, index) => ({ id: `claude-${index}`, preset }));
    ```
  - AddProviderDialog resolves them by index into the **unfiltered** array (`AddProviderDialog.tsx:170-185`):
    `const presets = providerPresets; const presetIndex = parseInt(values.presetId.replace("claude-", "")); … presets[presetIndex].endpointCandidates`.
  - `hidden?: boolean` exists on the type (`claudeProviderPresets.ts:69`). No preset sets it today, so this is
    **latent**. The first hidden preset would attach another preset's endpoint candidates.
  - The ~200-line `handleSubmit` (`AddProviderDialog.tsx:110-311`) repeats the index-parsing block for
    claude-desktop, codex, gemini and claude (`:134-150`, `:175-229`), and is untested; the dialog test mocks
    ProviderForm.
  - ClaudeDesktopProviderForm builds its own `claude-desktop-${index}` ids (`:354-361`).
- **Proposed solution**:
  1. **Shared preset ids**: `forms/helpers/presetEntries.ts` exports `getPresetEntries(appId)`, which reproduces
     today's ids exactly for claude (filtered), claude-desktop, codex, gemini, opencode, openclaw and hermes. It also
     exports `findPresetById(appId, presetId)`. ProviderForm and ClaudeDesktopProviderForm use
     `useMemo(() => getPresetEntries(appId), [appId])`.
  2. **Pure builder**: `helpers/buildNewProviderPayload.ts` exports `buildNewProviderPayload(appId, values)`. It
     returns the `providerData` that AddProviderDialog builds today:
     - base fields, category and meta;
     - the claude-desktop and codex official-seed flags via `findPresetById`;
     - `providerKey` for additive apps, using FEARCH-09's `isAdditiveProviderApp`;
     - endpoint URL collection (preset `endpointCandidates` via `findPresetById`, claude-desktop `baseUrl`, and the
       config-derived URLs), skipped when custom endpoints exist or `presetCategory === "omo"`.
  3. **Dialog**: AddProviderDialog calls the builder and keeps only the mutation and close logic.
- **Acceptance criteria**:
  - AddProviderDialog contains no `parseInt(values.presetId…)`.
  - With a mocked preset list containing a hidden preset, the correct preset's endpoints are attached.
  - Payloads for existing presets are unchanged.
  - Preset ids produced by `getPresetEntries` equal the ids the forms produce today.
- **Test plan**: `tests/components/buildNewProviderPayload.test.ts`, with `vi.mock` of `@/config/claudeProviderPresets`
  for the hidden case. Cases:
  - `"claude preset endpoints resolved via filtered ids"`;
  - `"codex official preset sets ensureCodexOfficialSeed"`;
  - `"claude-desktop official preset sets ensureClaudeDesktopOfficialSeed"`;
  - `"custom endpoints in meta skip auto-collection"`;
  - `"omo category skips endpoints"`;
  - `"omo-slim still collects endpoints (current behaviour)"`;
  - `"hermes passes providerKey"`;
  - `"getPresetEntries ids match legacy scheme per app"`.
  - Run `pnpm vitest run tests/components && pnpm typecheck`.
- **Risks / compat**:
  - Preset ids are not persisted. `presetId` is used only for the seed flags and endpoint collection, so there is
    no data-compatibility risk.
- **Depends on**: FEARCH-09
- **Review notes**:
  - Skeptic 2 confirmed the divergence but showed it is **latent** (no `hidden: true` preset), hence P3.
  - Added claude-desktop to `getPresetEntries`.
  - The `omo-slim` question is decided: keep today's behaviour (only `omo` skips collection) and pin it with a
    test. Changing it is out of scope.
  - Land after FEARCH-09, which edits the same AddProviderDialog block.
  - Keep `PresetEntry` typing compatible with both forms, using a generic or a union if the preset types differ.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="fearch-18"></a>

### FEARCH-18: Decompose App.tsx side effects into hooks and type the panel refs
- **Type**: refactor
- **Priority**: P3
- **Effort**: M
- **Files**: `src/App.tsx`, `src/hooks/useAppEventBridges.ts` (new), `src/hooks/useStartupNotices.ts` (new), `src/hooks/useUsageEventBridge.ts`, `src/lib/platform.ts`, `src/components/common/FullScreenPanel.tsx`, `src/lib/api/settings.ts` (or the module that owns the migration wrappers), `tests/integration/App.test.tsx`, `tests/hooks/useAppEventBridges.test.tsx` (new)
- **Problem**: App.tsx is 1673 lines and owns many unrelated concerns.
  - **Provider-switched subscription**: hand-rolled (`App.tsx:351-379`). It re-subscribes whenever `activeApp`
    changes and only refetches `if (event.appType === activeApp)`.
  - **Other handlers**: five `useTauriEvent` handlers (`:381-446`).
  - **Env-conflict checks**: `:493-515` and `:563-592`.
  - **Startup notices**: raw `invoke("get_migration_result")` / `invoke("get_skills_migration_result")`
    (`:517-561`).
  - **Untyped refs**: four `useRef<any>(null)` panel refs (`:255-258`), although the handle types are already
    exported: `PromptPanelHandle`, `UnifiedMcpPanelHandle`, `SkillsPageHandle`, `UnifiedSkillsPanelHandle`.
  - **Style casts**: eight `as any` casts (`:1064, 1069, 1143, 1149, 1153, 1256, 1275, 1286`), because
    `DRAG_REGION_STYLE` is typed `Record<string, unknown>` (`src/lib/platform.ts:46`).
  - **Sessions fallback**: the effect (`:222-236`) and `hasSessionSupport` (`:295-302`) repeat the same app list.
    Both are always true today, but they guard future apps.
  - **Boilerplate**: `useUsageEventBridge.ts` re-implements the `listen`/dispose boilerplate without the try/catch
    that `useTauriEvent` has.
- **Proposed solution**:
  - **(a)** `useAppEventBridges()` built on `useTauriEvent`:
    - On `provider-switched`, `invalidateQueries({ queryKey: ["providers", event.appType] })`. This covers
      non-active apps and needs no re-subscribe on app change. Backend `appType` strings match `AppId`.
    - Move in the existing universal, profile, sync and proxy-warning handlers unchanged.
  - **(b)** `useStartupNotices()`: the migration and env-conflict checks, with typed API wrappers
    (`getMigrationResult()`, `getSkillsMigrationResult()`) that call the same command names.
    - Keep **run-once** semantics with a `useRef` guard. The backend commands are take-once
      (`commands/misc.rs:88-96`).
  - **(c)** Typed refs: `useRef<PromptPanelHandle>(null)` and so on, importing the existing types with
    `import type`.
  - **(d)** Drag-region style:
    - Retype it as `DRAG_REGION_STYLE: React.CSSProperties & { WebkitAppRegion?: "drag" | "no-drag" }`, through a
      `TauriDragStyle` type.
    - Remove the 8 casts in App.tsx and the casts at `FullScreenPanel.tsx:117,126`.
  - **(e)** Rewrite `useUsageEventBridge` on `useTauriEvent`.
  - **(f)** Replace the duplicated sessions app list with one `SESSION_SUPPORTED_APPS` set, used by both the
    fallback effect and `hasSessionSupport`. Do not delete the guard.
- **Acceptance criteria**:
  - App.tsx shrinks by at least 150 lines.
  - App.tsx has no `useRef<any>` and no `as any`.
  - A `provider-switched` event for a non-active app invalidates that app's providers query.
  - The migration notices fire once per launch.
  - App integration tests pass.
- **Test plan**:
  - `tests/hooks/useAppEventBridges.test.tsx`, using `emitTauriEvent` and a spy on `invalidateQueries`:
    - `"provider-switched invalidates the event's app providers"`;
    - `"unsubscribes on unmount"`.
  - Keep `tests/integration/App.test.tsx` green. MSW already mocks both migration commands
    (`tests/msw/handlers.ts:43-44`).
  - Run `pnpm vitest run tests/hooks tests/integration && pnpm typecheck`.
- **Risks / compat**:
  - The change is purely structural. Event names and command names stay identical.
  - If the work runs over M, defer (b) to a follow-up ticket and land (a), (c), (d), (e) and (f).
- **Depends on**: FEARCH-04, FEARCH-06, FEARCH-07, FEARCH-08 (same App.tsx regions; land last)
- **Review notes**:
  - Skeptic 2 confirmed the structure, with corrections:
    - The handle types are already exported, so (c) is just imports.
    - The sessions fallback is a future-proofing guard. It is consolidated, not deleted.
    - Ignoring other apps' switches is low-impact (staleTime 0 refetches on tab change), but invalidating by
      `event.appType` is cleaner.
    - Retyping `DRAG_REGION_STYLE` touches `FullScreenPanel.tsx`.
  - Do **not** add `["settings"]` invalidation to the switch handler here. CONFIG-03 fixes the stale-settings
    overwrite on the backend, and refetching settings mid-edit could reset an open settings form.
  - SHELL-01 restructures `DeepLinkImportDialog`. This ticket must not touch the deep-link listener.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="feux-16"></a>

### FEUX-16: Format dates, numbers and relative times with the app UI language (usage + sessions + footers), and fix Japanese 億
- **Type**: i18n
- **Priority**: P2
- **Effort**: M
- **Files**: src/i18n/format.ts (new), src/components/usage/format.ts, src/components/usage/ProviderStatsTable.tsx, src/components/usage/ModelStatsTable.tsx, src/components/usage/UsageHero.tsx, src/components/usage/DataSourceBar.tsx, src/components/usage/RequestLogTable.tsx, src/components/sessions/utils.ts, src/components/sessions/SessionItem.tsx, src/components/sessions/SessionMessageItem.tsx, src/components/sessions/SessionManagerPage.tsx, src/components/UsageFooter.tsx, src/components/SubscriptionQuotaFooter.tsx, src/components/CopilotQuotaFooter.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/i18n/format.test.ts (new), tests/components/usageFormat.test.ts
- **Problem**:
  - **OS locale instead of app language**: many call sites format with the WebView's OS locale rather than the
    language chosen in Settings. In the scope of this ticket:
    - `sessions/utils.ts:91` (`new Date(value).toLocaleString()`) and `:109`;
    - `ProviderStatsTable.tsx:82,85`, `ModelStatsTable.tsx:79,82`;
    - `UsageHero.tsx:277,279,295`, `DataSourceBar.tsx:92`;
    - `usage/format.ts:91`.
    - Example: an English UI on a German OS shows `6.12.2026, 14:03:00` and `1.234`.
  - **Mixed formatting**: `RequestLogTable.tsx:248` renders ``Raw: ${log.inputTokens.toLocaleString()}``, which is
    hard-coded English and OS-locale, next to `fmtInt(x, locale)` at :252. The key `usage.rawInputLabel` = "Raw"
    already exists.
  - **Relative time implemented four times**: `UsageFooter.tsx:431-450`, `SubscriptionQuotaFooter.tsx:82-93`,
    `CopilotQuotaFooter.tsx:21-32` and `sessions/utils.ts:93-110`. None uses plurals:
    - en `usage.daysAgo` = "{{count}} day ago", which renders "3 day ago";
    - `sessionManager.daysAgo` = "{{count}} days ago", which renders "1 days ago".
  - **Japanese digits**: Japanese gets the Simplified-Chinese 亿 (`usage/format.ts:88-91`); Japanese uses 億 (万 is
    correct).
- **Proposed solution**:
  - **New `src/i18n/format.ts`**:
    - `toIntlLocale(lang)`: moved from usage's `getLocaleFromLanguage`, which is kept as a re-export from
      `usage/format.ts` so existing imports keep working.
    - `formatDateTime(value: number | string | Date, locale, opts?: Intl.DateTimeFormatOptions)`.
    - `formatDate(value, locale, opts?)`.
    - `formatNumber(n, locale, opts?)`.
    - `formatRelativeTime(ts, now, locale, { justNowLabel, absoluteAfterDays? })`:
      - under 60 s returns `justNowLabel`;
      - then minutes, hours and days via `new Intl.RelativeTimeFormat(locale, { numeric: "always" })`;
      - when `absoluteAfterDays` is set and `days >= absoluteAfterDays`, returns `formatDate(ts, locale)`.
    - `useAppLocale()`: returns `toIntlLocale(i18n.resolvedLanguage ?? i18n.language)`.
  - **Relative-time copies**: replace all four.
    - Footers: no cutoff, as today.
    - Sessions: `absoluteAfterDays: 7`, preserving today's behaviour.
    - `sessions/utils.ts` stays React-free and takes `locale` as a parameter. Update its callers:
      `SessionItem.tsx:~103`, `SessionManagerPage.tsx:~1446`, `SessionMessageItem.tsx:~85`.
  - **Locale cleanup**: remove `usage.{minutesAgo,hoursAgo,daysAgo}` and `sessionManager.{minutesAgo,hoursAgo,daysAgo}`
    from all four locales, after `grep -rn "minutesAgo\|hoursAgo\|daysAgo" src` shows no remaining users. Keep the
    `justNow` keys.
  - **`formatTokensShort`**:
    - ja gets 億/万.
    - Pass the locale to `toLocaleString` in the CJK branches (`zh-CN`/`ja-JP`).
  - **Raw label**: localize it as ``${t("usage.rawInputLabel")}: ${fmtInt(log.inputTokens, locale)}``.
  - **Call sites**: migrate the usage/ and sessions/ sites listed above to the helpers.
- **Acceptance criteria**:
  - `grep -rnE "toLocale(Date|Time)?String\(\)" src/components/usage src/components/sessions src/components/UsageFooter.tsx src/components/SubscriptionQuotaFooter.tsx src/components/CopilotQuotaFooter.tsx`
    returns nothing. `usage/format.ts:96` may keep `toLocaleString()` only for values below 1000, or pass the
    locale.
  - Relative times read "1 day ago", "3 days ago", "5 minutes ago", "5分钟前" and "3 日前". Session times older
    than 7 days show an absolute date.
  - `formatTokensShort(123456789, "ja", 2) === "1.23 億"`. The existing zh-TW expectations in
    `usageFormat.test.ts` still pass.
  - DEVEX-02 parity holds after the key removals, and `pnpm typecheck` passes.
- **Test plan**:
  - `tests/i18n/format.test.ts`:
    - `"relative time pluralizes per locale"` (en-US, zh-CN, zh-TW, ja-JP).
    - `"just now under 60s"`.
    - `"absoluteAfterDays switches to a date"`.
    - `"formatDateTime uses requested locale"`: pass `timeZone: "UTC"`.
    - `"formatNumber groups digits per locale"` (en-US `1,234`, de-DE `1.234`).
  - `tests/components/usageFormat.test.ts`: `"formats Japanese token units with 億/万"`.
  - Run `pnpm vitest run tests/i18n/format.test.ts tests/components/usageFormat.test.ts`, then `pnpm test:unit`.
- **Risks / compat**:
  - Wording changes slightly: "5 min ago" becomes "5 minutes ago". Use the default long style; footers have room.
  - Node's ICU in CI and the WebView's ICU may differ in spacing (e.g. zh-TW "5 分鐘前"), so assert exactly only
    on Node output.
  - `Intl.RelativeTimeFormat` is available in every supported WebView (macOS minimum 12.0 means Safari 15+ WebKit).
  - No persisted data is involved.
- **Depends on**: FEUX-10, FEUX-11
- **Review notes**:
  - Skeptic 2 verified all call sites, the plural bugs, the ja 亿 bug and the Intl output.
  - Added the missing `absoluteAfterDays` option; without it, sessions would show "45 days ago".
  - Narrowed to an M core because the original (about 20 files) sat at the ceiling. **Deferred** to a follow-up S
    ticket: `BackupListSection.tsx:44`, `WebdavSyncSection.tsx:153,939,953`, `UnifiedSkillsPanel.tsx:64` and
    `SkillCard.tsx:96`. Use the new helpers there later.
  - `RequestDetailPanel.tsx` formatting is owned by FEUX-10, which already moves it to `fmtInt`/`fmtUsd`.
  - Land after FEUX-10, FEUX-11 and the sessions chain (FEUX-07/13/08/09) to minimise conflicts in
    `RequestLogTable.tsx` and `SessionManagerPage.tsx`.
  - DEVEX-02's parity test is a soft guard for the key removals.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="feux-17"></a>

### FEUX-17: Validate auto-failover settings with a tested pure validator (idle timeout 0 or 60–600 s) and delete the dead CircuitBreakerConfigPanel
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src/components/proxy/AutoFailoverConfigPanel.tsx, src/components/proxy/failoverValidation.ts (new), src/components/proxy/CircuitBreakerConfigPanel.tsx (delete), src/lib/query/failover.ts, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/failoverValidation.test.ts (new), tests/components/AutoFailoverConfigPanel.test.tsx (new)
- **Problem**:
  - **Range contradicts the documentation**:
    - `AutoFailoverConfigPanel.tsx:68-78` allows `streamingIdleTimeout: { min: 0, max: 600 }`.
    - The hint `proxy.autoFailover.streamingIdleHint` says "range 60-600s, 0 to disable" in all four locales
      (rendered at :347-352), and so does the manual (`docs/user-manual/en/4-proxy/4.3-failover.md:124`).
    - Values 1-59 are therefore accepted and saved.
  - **No backend validation**: `commands/proxy.rs:133-143` → `dao/proxy.rs:275-300` writes the value as-is.
  - **Effect**: with failover enabled, the value becomes a hard per-chunk idle timeout,
    `tokio::time::timeout(idle, stream.next())` (`src-tauri/src/proxy/response_processor.rs:700-725`, fed by
    `ctx.streaming_timeout_config()`). A value of 5 aborts any stream that pauses for 5 s.
  - **Errors as a toast only**: validation errors appear as a single toast (:151-158), and inputs are never marked
    invalid.
  - **Dead panel**: `CircuitBreakerConfigPanel.tsx` (356 lines) is imported nowhere and duplicates the parse/range
    logic. Its hooks `useCircuitBreakerConfig`/`useUpdateCircuitBreakerConfig` (`lib/query/failover.ts:59,69`) are
    used only by it.
- **Proposed solution**:
  - **New `failoverValidation.ts`**: `validateFailoverForm(form)` returns
    `{ ok: boolean; values: FailoverValues; errors: Partial<Record<FailoverField, { min: number; max: number; allowZero?: boolean }>> }`.
    - Keep the `^-?\d+$` parsing and the existing ranges.
    - The idle rule becomes `0 || 60..600`.
  - **Component**:
    - Invalid inputs get `aria-invalid="true"` and an inline message linked with `aria-describedby`:
      `proxy.autoFailover.rangeError` ("Must be between {{min}} and {{max}}") or `rangeErrorOrZero` ("Must be 0 or
      between {{min}} and {{max}}"). Add both to all four locales.
    - Keep the summary toast.
  - **Delete** `CircuitBreakerConfigPanel.tsx` and the two hooks only it uses. Keep the `failoverApi` functions.
- **Acceptance criteria**:
  - Saving idle timeout 30 is rejected inline, and no mutation is called. 0, 60 and 600 are accepted.
  - The validator has table tests.
  - The dead file and hooks are removed; `grep -rn "CircuitBreakerConfigPanel\|useCircuitBreakerConfig\b" src`
    is empty, and typecheck passes.
- **Test plan**:
  - `tests/components/failoverValidation.test.ts`:
    - idle: 0 ok, 30 error, 59 error, 60 ok, 600 ok, 601 error;
    - `"abc"` error, `"-1"` error;
    - firstByte: 0 error, 1 ok;
    - maxRetries: 10 ok, 11 error;
    - errorRate: 100 ok.
  - `tests/components/AutoFailoverConfigPanel.test.tsx`: mock the query hooks the component imports.
    `"rejects idle timeout below 60 inline"` expects `aria-invalid="true"` and `mutateAsync` not called.
  - Run `pnpm vitest run tests/components/failoverValidation.test.ts tests/components/AutoFailoverConfigPanel.test.tsx`.
- **Risks / compat**:
  - A user who already stored 1-59 keeps the value. When they next save *any* failover field, they are asked to fix
    it; the inline error makes this clear.
  - Stored data is never rewritten automatically.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed the problem, and corrected the backend citation: `response_handler.rs:79` is dead code. The
    live timeout is in `response_processor.rs:700-725`. The effect is as claimed.
  - The extended-thinking rationale is unverified. The justification rests on the UI contradicting its own hint and
    the manual.
  - Out-of-lane follow-up: a backend clamp or validation in the command, so imports cannot store 1-59.
  - `lib/query/failover.ts` is also edited by FEARCH-03, in different functions. Rebase if needed.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="feux-18"></a>

### FEUX-18: Add a search filter to the installed Skills and MCP server lists
- **Type**: feature
- **Priority**: P3
- **Effort**: S
- **Files**: src/components/common/ListSearchInput.tsx (new), src/components/common/matchesQuery.ts (new), src/components/skills/UnifiedSkillsPanel.tsx, src/components/mcp/UnifiedMcpPanel.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/matchesQuery.test.ts (new), tests/components/UnifiedSkillsPanel.test.tsx, tests/components/UnifiedMcpPanel.test.tsx (new)
- **Problem**:
  - Both management lists render every entry, with no way to narrow them: `UnifiedMcpPanel.tsx:171`
    (`serverEntries.map(...)`) and `UnifiedSkillsPanel.tsx:424` (`skills.map(...)`).
  - The discovery page already has a name/repo search (`SkillsPage.tsx:322-351`).
  - Users with dozens of skills or MCP servers have to scroll and scan to toggle per-app enablement.
- **Proposed solution**:
  - **`matchesQuery(query, fields: (string | undefined)[])`** (pure): case-insensitive; whitespace-separated terms
    must all match some field; an empty query matches everything.
  - **Match fields**:
    - MCP: `id`, `name`, `description`, `tags`, `server.command`, `server.url`.
    - Skill: `name`, `description`, `directory`, `` `${repoOwner}/${repoName}` ``.
  - **`ListSearchInput`**:
    - Search icon, `aria-label`, and a clear button named `common.clear`.
    - Escape clears the query. App ignores Escape inside editable targets, so this does not navigate.
    - Place it next to `AppCountBar`.
  - **Filtering**:
    - Compute the filtered arrays with `useMemo`.
    - `isLast` must use the **filtered** array length (MCP :180, Skills :436).
    - `AppCountBar` counts stay as totals.
  - **Empty result**: show `common.noMatches` ("No matches for “{{query}}”"; new key in all four locales), not the
    "nothing installed" empty state.
  - **State**: the search state is local and not persisted.
- **Acceptance criteria**:
  - Typing filters rows live, and clearing restores the full list.
  - Enable/disable toggles still work on filtered rows.
  - The last visible row has no trailing border.
  - An empty result shows the no-match message.
- **Test plan**:
  - `tests/components/matchesQuery.test.ts`: multi-term AND, case-insensitivity, undefined fields, empty query.
  - `tests/components/UnifiedSkillsPanel.test.tsx`: `"filters installed skills by search query"`.
  - `tests/components/UnifiedMcpPanel.test.tsx` (new; mock `@/hooks/useMcp`): `"filters servers by command and tag"`
    and `"shows no-match state"`.
  - Run `pnpm vitest run tests/components/matchesQuery.test.ts tests/components/UnifiedSkillsPanel.test.tsx tests/components/UnifiedMcpPanel.test.tsx`.
- **Risks / compat**: UI only.
- **Depends on**: FEUX-13
- **Review notes**:
  - Skeptic 2 confirmed this as a feature gap, not a bug.
  - Corrected the SkillsPage line range.
  - Added the filtered `isLast` amendment and the explicit `common.noMatches` key.
  - Land after FEUX-13, which edits the same row-action containers in both panels.
- **Verdict**: ACCEPT_WITH_CHANGES

---

## Follow-ups surfaced by review (not ticketed in FEUX; for the orchestrator)
1. **Backend (PROXYCORE): IPv6 proxy listen addresses cannot bind.** `src-tauri/src/proxy/server.rs:100-103` parses
   `format!("{}:{}", addr, port)` without brackets. Fix: `SocketAddr::new(addr.parse::<IpAddr>()?, port)`, plus a
   unit test. S, P2.
2. **McpFormModal: pasting the standard `{"mcpServers":{"x":{…}}}` wrapper sets the ID to `mcpServers` and bypasses
   `singleServerObjectRequired`.** `parseSmartMcpJson` unwraps first (`src/utils/formatters.ts:43-57`), and the
   validation runs on the unwrapped config (`McpFormModal.tsx:244-253`).
   - Fix: unwrap `mcpServers` with exactly one entry into its id and config; with several entries, show the error.
   - Add a pure-function test. S, P2.
3. **Backend clamp for `streaming_idle_timeout`** (0 or 60-600) in the proxy config command. This complements
   FEUX-17. S, P3.
4. **Deferred from FEUX-16**: move the remaining OS-locale date formatting (`BackupListSection.tsx:44`,
   `WebdavSyncSection.tsx:153,939,953`, `UnifiedSkillsPanel.tsx:64`, `SkillCard.tsx:96`) to the new
   `src/i18n/format.ts` helpers. S, P3.
5. **Settings cloud-sync form**: the Radix Accordion/Tabs unmount unsaved WebDAV/S3 edits
   (`WebdavSyncSection.tsx:243-293`). This is the same root cause as FEUX-04.
6. **Deep link**: the remote `configUrl` is fetched before the user consents (`DeepLinkImportDialog.tsx:56-60`).
   This may belong to SYNC-07/SHELL.
7. **English plurals**: 48 en strings interpolate `{{count}}` with no `_one` variant. Adding en-only `_one` keys
   requires the DEVEX-02 parity test to ignore plural suffixes.
8. **Sponsor content (do not change)**: `partnerPromotionKey: "google-official"` (`src/config/geminiProviderPresets.ts:45`)
   has no en key. DEVEX-03's proposed partner-key assertion would fail on today's tree.

<a id="proxycore-04"></a>

### PROXYCORE-04: Redact URL credentials, proxy userinfo and unbounded upstream bodies from proxy logs and error strings
- **Type**: security
- **Priority**: P2
- **Effort**: S
- **Files**: `src-tauri/src/proxy/forwarder.rs`, `src-tauri/src/proxy/hyper_client.rs`, `src-tauri/src/proxy/handlers.rs`, `src-tauri/src/proxy/http_client.rs`
- **Problem**: The runtime log level comes from the DB log config, default `info` (`lib.rs:969-978`). INFO lines are therefore persisted to `cc-switch.log` by default.
  - **Full upstream URL at INFO on every request.** `log::info!("[{tag}] >>> 请求 URL: {url} (model={request_model})");` (`forwarder.rs:2083`) logs the URL with its query string.
    - Adapters send credentials in headers, and taken-over clients send the `PROXY_MANAGED` placeholder.
    - The real exposure is therefore a user-built base URL containing `?key=...`, which `gemini_url::merge_queries` keeps. This is uncommon but possible.
  - **reqwest error strings embed the full URL.** `map_reqwest_send_error` (`forwarder.rs:3187-3195`) uses `error.to_string()`, and reqwest 0.12's Display appends `for url (..)`. That string flows into `status.last_error`, provider health and the request-log DB.
  - **Proxy userinfo and query at DEBUG only.** `hyper_client.rs:260-266` logs `uri={uri}` and `proxy={:?}` (which can contain `user:pass@`) at DEBUG.
  - **Five unbounded upstream-body ERROR logs.** They contain model output:
    - `handlers.rs:545`
    - `handlers.rs:550`
    - `handlers.rs:1113`
    - `handlers.rs:1118`
    - `handlers.rs:1273`
- **Proposed solution**:
  - Add `pub(crate) fn redact_url_for_log(url: &str) -> String` in `http_client.rs`, next to `mask_url`.
    - Parse with `url::Url` and clear the username and password.
    - Replace the values of query keys matching case-insensitively `key|api_key|api-key|apikey|access_token|access-token|token|auth|sig|signature` with `***`. Keep the path and all other query pairs.
    - On parse failure, use the char-safe fallback from PROXYCORE-05.
    - No regex.
  - Use it in the log at `forwarder.rs:2083`.
  - In the debug log at `hyper_client.rs:260-266`, use it for `uri` and `mask_url` for the proxy.
  - Rework `map_reqwest_send_error`:
    - capture `error.url().map(|u| redact_url_for_log(u.as_str()))` first;
    - build the message from `error.without_url()`;
    - append ` (url: <redacted>)`.
  - Make `summarize_text_for_log` (`forwarder.rs:3197`) `pub(crate)` and use `summarize_text_for_log(&body_str, 2000)` at all five handler sites. Do not create a new module.
- **Acceptance criteria**:
  - `grep -n "body: {body_str}" src-tauri/src/proxy/handlers.rs` returns nothing.
  - `grep -n "请求 URL: {url}" src-tauri/src/proxy/forwarder.rs` returns nothing.
  - `map_reqwest_send_error` output never contains a credential query value.
- **Test plan**:
  - `http_client.rs` tests:
    - `redact_url_for_log_masks_key_query`: input `https://h/v1beta/models/x:generateContent?alt=sse&key=AIza123`. The output contains `alt=sse` and `key=***` and does not contain `AIza123`.
    - `redact_url_for_log_strips_userinfo`
    - `redact_url_for_log_non_ascii_unparsable_does_not_panic`
  - `forwarder.rs` test `map_reqwest_send_error_omits_url_query`:
    - Build `reqwest::Client::builder().no_proxy().build()`. Without `no_proxy()`, the container's `HTTP_PROXY` turns the refused connection into an `Ok(403)`.
    - Send to `http://127.0.0.1:1/?key=secret` and assert `!msg.contains("secret")`.
  - Command: `cargo test --lib -- proxy::http_client proxy::forwarder`
- **Risks / compat**:
  - Debugging gets slightly harder, but non-credential query keys and the path are kept.
  - `last_error` text changes slightly. No persisted schema changes.
- **Depends on**: PROXYCORE-05 (same file; reuses the char-safe fallback)
- **Review notes**:
  - Skeptic 1 rated this PARTIALLY_CONFIRMED, and the editor agrees. The URL-key leak is mostly theoretical, and the userinfo leak is DEBUG-only. So the priority is lowered from P1 to P2.
  - Added the 3 missed body-log sites (`:1113`, `:1118`, `:1273`). Without them the acceptance criterion would fail.
  - Corrected the "all levels from Trace" claim: the plugin is built at Trace, but `set_max_level` comes from the DB config, default info.
  - Keep the redaction list conservative, and do not redact path segments.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="proxycore-08"></a>

### PROXYCORE-08: Strip hop-by-hop and Connection-nominated request headers before forwarding upstream
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: `src-tauri/src/proxy/forwarder.rs`
- **Problem**:
  - **The skip list misses the RFC 9110 §7.6.1 hop-by-hop headers.** The unconditional skip list in the `forward()` header loop (`forwarder.rs:1834-1865`) drops `content-length`, `transfer-encoding`, `x-forwarded-*`, CDN headers and trace headers. It does not drop `connection`, `keep-alive`, `proxy-connection`, `te`, `trailer`, `upgrade`, `proxy-authorization`, or headers named in `Connection:`.
  - **hyper keeps them and the raw path writes them.** hyper 1.8.1 keeps these headers in the request `HeaderMap`, and `build_raw_request` (`hyper_client.rs:582-659`) writes every header still in the map.
  - **The rest of the file already treats them as special.** The same file protects them from overrides (`is_protected_local_proxy_override_header`, `forwarder.rs:3309-3330`), and the response side strips them (`response_processor.rs:36-47`).
  - **Practical impact today is small.** Only `Connection: keep-alive` from Node clients flows through, which is harmless on the single-use raw connection. This is protocol hygiene that prevents surprises such as `Upgrade` or `Connection: close` leaking upstream.
- **Proposed solution**:
  - Add pure helpers in `forwarder.rs`:
    - `fn connection_nominated_headers(headers: &HeaderMap) -> HashSet<String>`: lowercased, comma-split, trimmed tokens from every `Connection` value.
    - `fn is_hop_by_hop_request_header(name: &str, nominated: &HashSet<String>) -> bool`: true for the 7 names above or any nominated token.
  - In `forward()`, compute `nominated` once before the loop. Add the check directly after the existing unconditional skip list:
    ```rust
    if is_hop_by_hop_request_header(key_str, &nominated) { continue; }
    ```
  - Never let nominated tokens remove `host`, `authorization`, `x-api-key` or `x-goog-api-key`. Filter these names out of `nominated`, because the forwarder replaces them itself.
- **Acceptance criteria**:
  - The upstream request never contains `Connection`, `Keep-Alive`, `Proxy-Connection`, `TE`, `Trailer`, `Upgrade`, `Proxy-Authorization`, or a header nominated by `Connection`.
  - Header order and auth replacement are otherwise unchanged, and all existing forwarder tests pass.
- **Test plan**:
  - Pure tests:
    - `connection_nominated_headers_parses_tokens`
    - `is_hop_by_hop_request_header_covers_rfc_list`
    - `nominated_tokens_never_strip_auth_or_host`
  - Wire-level test `forward_strips_hop_by_hop_request_headers`:
    - A loopback mock captures the raw request head and replies `HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}`.
    - Use a Claude provider, non-streaming, with client headers `Connection: keep-alive, X-Foo`, `X-Foo: 1`, `Keep-Alive: 5`, `TE: trailers`, `Upgrade: h2c`, `X-Keep: 1`.
    - Assert none of the stripped headers appear and that `X-Keep` does.
    - If PROXYCORE-16's `MockUpstream` exists, reuse it.
  - Command: `cargo test --lib -- proxy::forwarder`
- **Risks / compat**: Low. No supported CLI depends on these headers reaching the upstream.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 rated this PARTIALLY_CONFIRMED. "Proxy-Authorization credential leak" is implausible, because CLIs address cc-switch as an origin. Priority lowered to P3.
  - Narrowed: the ~235-line `build_upstream_headers` extraction (an M refactor in the hot path) is **deferred**. Revisit it after 02, 04 and 12 land, to avoid churn on `forward()`.
  - Added `trailer`, and the auth/host protection for nominated tokens.
  - The raw path emits headers in client wire order from `OriginalHeaderCases`, but it only emits names still present in the map. Removing a header from `ordered_headers` is therefore sufficient.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="proxycore-09"></a>

### PROXYCORE-09: Remove the unused update_proxy_config command and its non-transactional restart path
- **Type**: refactor
- **Priority**: P3
- **Effort**: S
- **Files**: `src-tauri/src/commands/proxy.rs`, `src-tauri/src/lib.rs`, `src-tauri/src/services/proxy.rs`, `src-tauri/src/proxy/server.rs`, `src/hooks/useProxyConfig.ts`, `src/lib/query/proxy.ts`, `src/lib/api/proxy.ts`
- **Problem**:
  - **The restart path is not transactional.** `ProxyService::update_config` (`services/proxy.rs:3033-3123`) persists the new config first (`:3045-3048`), stops the server (`:3061-3066`), then binds (`:3068-3073`). A bind failure leaves the proxy stopped with a bad config persisted.
  - **The path is dead.** Its only caller is the `update_proxy_config` command (`commands/proxy.rs:78-84`, registered at `lib.rs:1380`). The only frontend callers are two `useProxyConfig` hooks (`src/hooks/useProxyConfig.ts:14-27` and `src/lib/query/proxy.ts:137-166`, via `proxyApi.updateProxyConfig` at `src/lib/api/proxy.ts:70-72`), and neither is imported anywhere.
  - **The shipped UI does not use it.** The UI edits address and port only while the proxy is stopped (`ProxyPanel.tsx:515-517`, and the hint at `:347-350`), and saves through the DB-only `update_global_proxy_config`.
  - **Why it still matters.** The data-loss scenario in the original ticket is unreachable. But the dead path is an untested trap that a future UI change could wire up. It also complicates PROXYCORE-10 and PROXYCORE-11: it holds `self.server.write()` across `stop()`.
- **Proposed solution**:
  - Delete the `update_proxy_config` Tauri command and its registration in `lib.rs`.
  - Delete `ProxyService::update_config`.
  - Delete `ProxyServer::apply_runtime_config` if it has no remaining callers. PROXYCORE-15 adds its own narrow setter and must not reuse this method.
  - Frontend:
    - delete `src/hooks/useProxyConfig.ts`;
    - delete `useProxyConfig` from `src/lib/query/proxy.ts`;
    - delete `proxyApi.updateProxyConfig` from `src/lib/api/proxy.ts`.
  - Keep `get_proxy_config` and `proxyApi.getProxyConfig`.
- **Acceptance criteria**:
  - `grep -rn "update_proxy_config\b\|updateProxyConfig\b\|useProxyConfig" src src-tauri/src` returns nothing. `update_proxy_config_for_app` and `updateProxyConfigForApp` remain.
  - `pnpm typecheck`, `pnpm test:unit`, `cargo clippy -- -D warnings` and `cargo test` pass.
- **Test plan**: Deletion only, so no new tests. Run `pnpm typecheck && pnpm test:unit`, then from `src-tauri/` run `cargo clippy -- -D warnings && cargo test --lib -- services::proxy proxy::`.
- **Risks / compat**: The removed IPC command has no callers. No persisted data changes.
- **Depends on**: none (if PROXYCORE-15 lands first and still references `apply_runtime_config`, keep that method)
- **Review notes**:
  - Skeptic 1 **refuted the original ticket**: the user impact "every taken-over CLI loses connectivity" cannot be triggered from the shipped UI. The editor re-checked:
    - `grep useProxyConfig` finds only the two definitions;
    - the logging and port editors call `update_global_proxy_config`, which is DB-only;
    - the port editor renders only when the proxy is not running.
  - The transactional rewrite is **rejected**. This ticket is re-scoped to deleting the dead path, as both the skeptic and the orchestrator suggested. The dependency on PROXYCORE-10 is dropped.
  - Do not touch `update_global_proxy_config`. PROXYCORE-15 extends it.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="proxycore-10"></a>

### PROXYCORE-10: Serialize ProxyService::start so concurrent starts cannot double-bind
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: `src-tauri/src/services/proxy.rs`
- **Problem**:
  - **Check-then-act race.** `start()` checks under a read lock (`services/proxy.rs:542`), binds (`:553-558`), persists the ephemeral port (`:559-566`), and assigns under a separate write lock (`:568`).
  - **Concurrent callers.** `set_takeover_for_app` holds only a per-app lock (`:733`) before `if !self.is_running().await { self.start().await?; }` (`:737-739`). Toggling two apps concurrently, via UI and tray, can therefore run `start()` twice. Startup restore is sequential (`lib.rs:1781-1802`) and is not a source.
  - **Fixed-port consequence (the production case; the UI enforces 1024-65535).** The second caller gets "address in use", and that app's takeover toggle errors.
  - **Port-0 consequence (tests or a manual DB edit).** The interleaving persist(B), persist(A), assign(A), assign(B) leaves the DB port pointing at A while the live server listens on B. Takeover then writes a dead port.
  - **Correction to the original ticket.** There is no orphaned accept loop. Overwriting `Some(server)` drops its `oneshot::Sender`, and `_ = &mut shutdown_rx => break` (`server.rs:204-206`) exits on the error. Per-connection tasks do survive, but that is PROXYCORE-11.
- **Proposed solution**: In `start()`:
  - take `let mut guard = self.server.write().await;` first;
  - if it is `Some`, return the current info;
  - otherwise do the DB reads and updates, bind, persist, and set `*guard = Some(server)`.

  This cannot deadlock: `ProxyServer::start` and `persist_ephemeral_listen_port_if_needed` never touch `self.server`.
- **Acceptance criteria**:
  - Two concurrent `start()` calls produce exactly one running server, and both return the same port.
  - The DB-persisted port equals `get_status().port`.
- **Test plan**:
  - In `services/proxy.rs` tests, add `concurrent_start_yields_single_server`. Use the same fixture as existing start tests (`use_ephemeral_proxy_port`, plus `TempHome`/`#[serial]` if those tests use it). This test is deterministic and **fails on today's code**:
    ```rust
    let guard = svc.server.write().await;            // park both starters
    let (a, b, _) = tokio::join!(svc.start(), svc.start(), async {
        tokio::task::yield_now().await; drop(guard);
    });
    // assert a, b Ok and a.port == b.port; assert db listen_port == svc.get_status().port; svc.stop()
    ```
  - Command: `cargo test --lib -- services::proxy::tests::concurrent_start`
- **Risks / compat**: `is_running()`/`get_status()` readers wait for the bind (milliseconds).
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 rated this PARTIALLY_CONFIRMED, and the editor verified:
    - the orphan claim is wrong;
    - port 0 is not reachable from the UI;
    - the original `tokio::join!(start(), start())` test would pass on today's code, because `start()` never suspends before the assignment.
  - Replaced the test with the lock-parking version above, which reproduces the race deterministically without production test hooks.
  - Priority lowered to P3: the window is milliseconds and needs two near-simultaneous toggles.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="proxycore-13"></a>

### PROXYCORE-13: Prepare upstream request bodies in place (filter, canonicalize, Copilot merge)
- **Type**: perf
- **Priority**: P3
- **Effort**: M
- **Files**: `src-tauri/src/proxy/body_filter.rs`, `src-tauri/src/proxy/json_canonical.rs`, `src-tauri/src/proxy/copilot_optimizer.rs`, `src-tauri/src/proxy/forwarder.rs`
- **Problem**:
  - `prepare_upstream_request_body` = `canonicalize_value(filter_private_params_with_whitelist(body, &[]))` (`forwarder.rs:3358-3360`). It runs once per attempt, and twice when body overrides apply (`:1527-1537`).
  - **The filter clones keys it never needs.** It re-collects every object map and pushes `key.clone()` into a path vector for each retained key (`body_filter.rs:93`), but only `path.last()` is ever read (`:83`).
  - **Canonicalization reallocates every map.** `canonicalize_value` collects every map into a `Vec`, sorts it, and reinserts into a new map (`json_canonical.rs:6-21`).
  - **The Copilot merge deep-clones twice.** `copilot_optimizer::merge_tool_results` phase 2 deep-clones the whole `messages` array (`:233`) and then each message again (`:259`).
  - **Impact is unmeasured.** The by-value passes *move* leaf data, so their overhead is map reallocation plus one `String` clone per key. The largest deep copies per attempt are `body.clone()` at `forwarder.rs:451-463` and `:1160/1164`, and those are out of scope here.
- **Proposed solution**:
  - Add `filter_private_params_in_place(&mut Value, whitelist)`:
    - use `Map::retain`;
    - recurse with `parent_key: Option<&str>` instead of a cloned `Vec<String>`;
    - keep the existing rule that arrays pass the parent key through, so objects inside an array under `"properties"` still count as schema-name maps (`body_filter.rs:110-114`);
    - keep the `removed_keys` debug logging.
  - Replace the body of `canonicalize_value` with `let mut v = value; v.sort_all_objects(); v`. serde_json 1.0.149 provides `Value::sort_all_objects()`, which under `preserve_order` sorts IndexMap keys by the same `String` ordering. Do not write a new recursive function.
  - `merge_tool_results` phase 2:
    - `std::mem::take` the messages array and move messages with `into_iter()`;
    - keep the current semantics that **every** run of tool-result-only messages, including a run of length 1, is rebuilt as `{"role":"user","content":[..]}`;
    - do not add an early return that changes singleton output.
  - Make the by-value wrappers delegate to the in-place versions, so callers are unchanged. Use the in-place versions in `prepare_upstream_request_body`.
- **Acceptance criteria**:
  - Output is byte-identical to the current implementation for all existing fixtures and the new equivalence cases.
  - The filter clones no key `String`.
  - `merge_tool_results` performs no `messages.clone()` and no per-message `.clone()`.
- **Test plan**:
  - `body_filter.rs` test `in_place_filter_matches_by_value_filter`: use the existing fixtures, a nested `properties` schema-name map, and an array of objects under `properties` that contain `_`-prefixed keys.
  - `json_canonical.rs` test `canonicalize_matches_previous_algorithm`: keep a private copy of the old sort-and-reinsert implementation in the test module and compare serialized output on nested fixtures.
  - `copilot_optimizer.rs` tests:
    - `merge_tool_results_rebuilds_single_tool_result_message`: pins the singleton behaviour.
    - `merge_tool_results_merges_consecutive_runs`
    - `merge_tool_results_preserves_non_tool_messages`
  - Command: `cargo test --lib -- proxy::body_filter proxy::json_canonical proxy::copilot_optimizer`
- **Risks / compat**: Prompt-cache stability depends on canonical key ordering, and the equivalence tests guard it. Behaviour is unchanged.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 rated this PARTIALLY_CONFIRMED: the impact is overstated and unmeasured. Priority lowered to P3.
  - Use `Value::sort_all_objects()`.
  - The proposed early return in `merge_tool_results` was **removed**. It would change output for single tool-result-only messages, which are currently rebuilt as `{role, content}`, and that breaks byte-identity.
  - Deferred: removing the per-provider `body.clone()`, which is where most of the copying is. It needs a design for provider-specific mutation.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="proxycore-14"></a>

### PROXYCORE-14: Harden the passthrough SSE inspector: allocation-free field strip, flush the trailing event, bound the buffer
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: `src-tauri/src/proxy/sse.rs`, `src-tauri/src/proxy/response_processor.rs`
- **Problem**:
  - **`strip_sse_field` allocates on the hot streaming path.** It calls `format!` for every line (`sse.rs:2-5`): one `String` when the line matches and two when it does not.
  - **A trailing event is never processed.** `create_logged_passthrough_stream` (`response_processor.rs:677`) `break`s on `None` (`:785-788`) and calls `c.finish()` (`:792-794`) without processing what is left in `buffer`. A final usage event without a trailing blank line is lost.
    - Spec-conformant upstreams (Anthropic, OpenAI, Gemini) always terminate their events, so this only affects non-conformant relays.
  - **The inspection buffer is unbounded.** It is used whenever a usage collector exists or DEBUG is on (`:688-689`, `:743`). If no delimiter ever arrives, for example a non-SSE body served with `stream: true`, it grows without bound and duplicates the whole response in memory.
- **Proposed solution**:
  - `strip_sse_field`: `line.strip_prefix(field)?.strip_prefix(':').map(|r| r.strip_prefix(' ').unwrap_or(r))`. This has the same semantics and no allocation.
  - In the passthrough stream, factor the per-block processing into a local `async` closure or helper. In the `None` arm:
    - flush `utf8_remainder` lossily;
    - if `inspect_sse_events && !buffer.trim().is_empty()`, process `buffer` as a final block;
    - then call `finish()`.
  - Add `const MAX_SSE_INSPECT_BUFFER: usize = 32 * 1024 * 1024`. If `buffer.len()` exceeds it after appending:
    - log a warning once;
    - clear `buffer`;
    - stop inspecting for the rest of the stream with a local `inspect_overflowed = true`.

    Bytes still pass through unchanged, and `finish()` still runs.
  - Do **not** change `take_sse_block` delimiters or add multi-line `data:` joining. That was speculative and is out of scope.
- **Acceptance criteria**:
  - A stream that ends with `data: {"type":"message_delta","usage":{..}}` and no blank line delivers that event to the collector.
  - The passthrough byte stream is unchanged in all cases.
  - The inspection buffer never exceeds about 32 MiB plus one chunk.
  - The existing `strip_sse_field` and `take_sse_block` tests in `sse.rs:92-133` pass unchanged.
- **Test plan**:
  - `sse.rs` test `strip_sse_field_rejects_prefix_collisions`: `"database: x"` with field `"data"` gives `None`.
  - `response_processor.rs` tests. Build `SseUsageCollector::new(Instant::now(), None, move |events, _| { *captured.lock() = events })` and feed `futures::stream::iter` chunks.
    - `passthrough_flushes_trailing_event_without_blank_line`
    - `passthrough_inspect_buffer_overflow_disables_inspection`: use a test-only smaller cap via a const generic or a parameterised inner fn, so the test does not allocate 32 MiB.
  - Command: `cargo test --lib -- proxy::sse proxy::response_processor`
- **Risks / compat**:
  - `take_sse_block` is untouched, so the `proxy/providers/**` callers are unaffected.
  - A partially received final event fails JSON parsing and is ignored, as today.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 rated this PARTIALLY_CONFIRMED: the impact is speculative, CR-only support is useless because consumers split with `str::lines()`, and a 4 MiB cap could cut multi-MB Gemini image events.
  - Narrowed accordingly:
    - dropped the new delimiters and multi-line joining;
    - raised the cap to 32 MiB, and on overflow the stream now stops inspecting instead of clearing mid-event and continuing.
  - Correction to both skeptics: `sse.rs:92-111` **already** has `strip_sse_field_accepts_optional_space`, a superset of the `response_handler.rs` test. No test needs to move before PROXYCORE-17.
  - Priority lowered to P3.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="proxycore-17"></a>

### PROXYCORE-17: Remove dead proxy modules and re-exports
- **Type**: refactor
- **Priority**: P3
- **Effort**: S
- **Files**: `src-tauri/src/proxy/response_handler.rs` (delete), `src-tauri/src/proxy/health.rs` (delete), `src-tauri/src/proxy/handler_config.rs`, `src-tauri/src/proxy/session.rs`, `src-tauri/src/proxy/error.rs`, `src-tauri/src/proxy/http_client.rs`, `src-tauri/src/proxy/mod.rs`
- **Problem**: About 600 lines of unused code, kept compiling with `#[allow(dead_code)]` or `#[allow(unused_imports)]` re-exports:
  - `response_handler.rs` (232 lines). `StreamHandler`, `NonStreamHandler` and `ResponseType` are referenced only by `pub mod response_handler;` and the re-export at `proxy/mod.rs:27,49`.
  - `health.rs`, a 7-line placeholder: `pub struct HealthChecker;` (`mod health;` at `mod.rs:18`).
  - `handler_config.rs:183-228`. `HandlerConfig` and the four `*_HANDLER_CONFIG` constants have no users; `handlers.rs:14-17` imports only the parser configs and filters.
  - `session.rs`. `ClientFormat` and `ProxySession` (`session.rs:18-190`, plus their tests) are used only by `response_handler.rs` and the re-export at `mod.rs:52`.
  - `error.rs:189-207`. `categorize_error`, which is `#[allow(dead_code)]` with no callers.
  - `http_client.rs:150` (`update_proxy`) and `:211` (`is_proxy_enabled`). Both are `#[allow(dead_code)]` with no callers.
- **Proposed solution**:
  - Delete `response_handler.rs` and `health.rs`, with their `mod` and `pub use` lines.
  - Delete `HandlerConfig`, `*_HANDLER_CONFIG`, `ClientFormat`, `ProxySession` and their tests, `categorize_error`, `update_proxy` and `is_proxy_enabled`.
  - **Keep:**
    - `UsageParserConfig` and the `*_PARSER_CONFIG` constants;
    - `extract_session_id`, `SessionIdResult` and `SessionIdSource`;
    - the `ErrorCategory` enum **including** `ClientAbort`, which is matched at `forwarder.rs:1040` and already carries `#[allow(dead_code)]`.
  - Update the `session` re-export in `mod.rs` to the kept items.
  - Run `cargo clippy -- -D warnings`. For anything newly dead, delete it if it is unused outside tests, or confirm it is still used. `TokenUsage::from_openrouter_response` (`usage/parser.rs:232-233`) already has `#[allow(dead_code)]` and will not fail clippy; deleting it and its test is optional.
- **Acceptance criteria**:
  - `src-tauri/src/proxy/response_handler.rs` and `health.rs` no longer exist.
  - `grep -rn "HandlerConfig\b\|ProxySession\|ClientFormat\|categorize_error\|fn update_proxy\b\|fn is_proxy_enabled" src-tauri/src` returns nothing.
  - `cargo clippy -- -D warnings` and `cargo test --lib` pass.
- **Test plan**: Command: `cargo test --lib -- proxy:: && cargo clippy -- -D warnings`. Only tests that exercised the deleted code are removed.
- **Risks / compat**: None externally. `mod proxy;` is private in `lib.rs:32`, so no integration test can import these items.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed this. Corrections and changes:
    - The integration-test import risk is moot, because the module is private.
    - **Keep `ErrorCategory::ClientAbort`.** It is used at `forwarder.rs:1040`, and removing it would touch `forwarder.rs`, conflicting with 01 and 12.
    - `from_openrouter_response` already carries `#[allow(dead_code)]`, so skeptic 2's clippy-failure concern does not apply.
    - `sse.rs` already has its own `strip_sse_field` test, so nothing needs moving.
  - Out of lane (FEUX): `FEUX.md:654` cites the dead `response_handler.rs:79` as the live idle-timeout path. The live path is `response_processor.rs` (around `:705-720`). The FEUX owner should fix that citation.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="proxyxform-07"></a>

### PROXYXFORM-07: Preserve typed `function_call_output` content items (text/images) on the Codex Responses→Chat path
- **Type**: fix
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/proxy/providers/transform_codex_chat.rs
- **Problem**: Codex sends `function_call_output.output` as an array of content items for image-producing tools
  (`view_image`, MCP image results). The Chat conversion stringifies it:
  ```rust
  // transform_codex_chat.rs:635-639
  let output = match item.get("output") {
      Some(Value::String(s)) => canonicalize_json_string_if_parseable(s),
      Some(v) => canonical_json_string(v),
      None => String::new(),
  };
  ```
  Base64 `input_image` data URLs therefore become huge text inside the `tool` message. The Codex→Anthropic path already
  parses these arrays (`transform_codex_anthropic.rs:721-777`, test `test_structured_tool_output_preserves_text_and_image_blocks`).
  Codex media prevention runs **after** this transform (`forwarder.rs:1415-1436` transform, then `:1521-1523`
  `apply_media_prevention`), and the sanitizer cannot see base64 inside a tool string. So today these images also
  bypass the user's text-only-model protection.
- **Proposed solution**:
  - In the `function_call_output` branch, special-case **only** arrays whose elements are all objects with `type` in
    {`input_text`, `output_text`, `input_image`, `input_file`}:
    - The tool content is the joined text of the text items, or `[see attached media]` if there is none.
    - Image and file items go into a new `pending_tool_media: Vec<Value>`, converted with the same rules as
      `responses_content_to_chat_content` for the user role.
    - Every other array, such as plain strings, and every other value keeps the current behaviour.
  - Flush `pending_tool_media` as one message `{"role":"user","content":[{"type":"text","text":"[attachments from tool outputs]"}, …image_url parts]}`
    when the contiguous run of output items ends. That is right before processing any item that is not
    `function_call_output` / `custom_tool_call_output` / `tool_search_output`, and at the end of input before the final
    `flush_pending_tool_calls` / `attach_pending_reasoning_to_previous_assistant`. The flush must not touch
    `pending_reasoning` or `last_assistant_index`. At that point pending reasoning has already been consumed by
    `flush_pending_tool_calls` in the output branch.
  - Do **not** add `TOOL_RESULT_ERROR_MARKER` detection. Codex clients never emit it; only `anthropic_to_responses` adds it.
- **Acceptance criteria**:
  - No `;base64,` substring appears in any `role:"tool"` content.
  - Tool messages stay contiguous, and the images appear in the following `user` message as `image_url` parts.
  - Plain-string arrays are unchanged: `responses_request_to_chat_keeps_multiple_tool_calls_adjacent_to_outputs`
    (`:2828-2874`, expects `"[\"main.rs\",\"lib.rs\"]"`) passes unmodified.
  - `reasoning_content` attachment for a later `reasoning → function_call` group is unchanged.
- **Test plan**: `transform_codex_chat.rs` tests: `function_call_output_text_items_become_plain_text`,
  `function_call_output_image_is_moved_after_tool_group`, `parallel_outputs_keep_tool_messages_contiguous_before_moved_images`,
  `moved_images_do_not_disturb_following_reasoning_and_tool_call`, `mixed_string_array_output_still_uses_canonical_json`.
  Run `cargo test --lib -- proxy::providers::transform_codex_chat::`.
- **Risks / compat**: The images now become Chat `image_url` parts, which the post-transform sanitizer handles (test
  `confirmed_text_only_models_replace_chat_image_url_before_send`). Text-only models are better protected than today.
  Vision-less upstreams the heuristic does not know are covered by the reactive media retry.
- **Depends on**: none
- **Review notes**: Skeptic 1 found two factual errors, both corrected.
  - (1) A Chat-side array-output test exists and must stay green, so only typed content-item arrays are special-cased.
  - (2) Media prevention runs *after* this transform. That makes the fix more valuable, since the sanitizer can now
    see the images.
  - Also dropped the dead error-marker detection and added a reasoning-bookkeeping test.
  - Effort raised to M because of that bookkeeping.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="proxyxform-10"></a>

### PROXYXFORM-10: Normalize tool definitions and tool_choice for Chat / Responses / Gemini conversions
- **Type**: fix
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/proxy/providers/transform.rs, src-tauri/src/proxy/providers/transform_responses.rs,
  src-tauri/src/proxy/providers/transform_gemini.rs
- **Problem**: All three Anthropic→X converters filter out only `BatchTool` and turn every other tool into a function
  (`transform.rs:203-221`, `transform_responses.rs:244-262`, `transform_gemini.rs:84-103`):
  ```rust
  .filter(|t| t.get("type").and_then(|v| v.as_str()) != Some("BatchTool"))
  .map(|t| json!({"type":"function","function":{
      "name": t.get("name")…, "description": t.get("description"),   // None → null (Chat/Responses)
      "parameters": clean_schema(t.get("input_schema").cloned().unwrap_or(json!({})))}}))
  ```
  - Anthropic server and versioned tools, such as `{"type":"web_search_20250305","name":"web_search"}` as sent by
    public Claude Code's WebSearch sub-request (an assumption that no fixture in the repo confirms), become empty-schema
    fake functions. The model may "call" them, producing tool_use blocks that nothing executes. Nothing in the proxy
    recognizes server tools.
  - Chat and Responses serialize `description` as `null` when it is absent. Gemini already writes `""`
    (`gemini_schema.rs:223`).
  - `tool_choice` / `toolConfig` is forwarded even when no tools survive (`transform.rs:225-227`,
    `transform_responses.rs:266-268`, `transform_gemini.rs:105-107`). Today that is rare, but it becomes common once
    server tools are dropped, so the guard is a required part of this change. The Codex→Chat path already guards it
    (`transform_codex_chat.rs:323-335`).
  - `tool_choice.disable_parallel_tool_use:true` is ignored on Chat and Responses, while the reverse direction maps it
    (`transform_codex_anthropic.rs:422-430`).
- **Proposed solution**:
  - Add a shared `pub(crate) fn is_convertible_client_tool(tool: &Value) -> bool` in transform.rs. It returns `false`
    for `BatchTool` and for an empty or missing `name`, and `true` when `type` is absent or `"custom"`. It also returns
    `true` for any other `type` that still carries an object `input_schema`, a defensive rule for client-defined tools.
    Everything else returns `false`; this covers server and versioned tools such as `web_search_*`, `bash_*`,
    `text_editor_*`, `computer_*` and `code_execution_*`. Log dropped tool types once per request at `debug`.
  - Chat and Responses emit `description` only when it is a string.
  - If no tools survive, omit `tool_choice` (Chat/Responses) and skip `map_tool_choice` entirely for Gemini, so an
    unsupported tool_choice type cannot fail a request that has no tools. If `tool_choice` forces a tool name that was
    dropped, omit it as well.
  - Chat and Responses map `disable_parallel_tool_use == true` to `parallel_tool_calls:false`, only when tools are
    present. The Codex OAuth branch keeps injecting its defaults (`tools: []`, `parallel_tool_calls:false`,
    `transform_responses.rs:313-324`) unchanged.
  - Native `web_search` mapping for Responses upstreams is out of scope.
- **Acceptance criteria**:
  - Typed server tools never appear as functions or function declarations.
  - Typed tools with an `input_schema` are kept.
  - No `"description": null` appears.
  - `tool_choice` / `toolConfig` is never sent without tools, and a forced choice of a dropped tool is omitted.
  - `parallel_tool_calls:false` is emitted when requested.
  - Codex OAuth defaults still appear.
- **Test plan**:
  - `transform.rs`: `server_tools_are_not_converted_to_functions`, `typed_tool_with_input_schema_is_kept`,
    `tool_choice_dropped_when_no_tools_survive`, `forced_tool_choice_for_dropped_tool_is_omitted`,
    `disable_parallel_tool_use_sets_parallel_tool_calls_false`, `missing_description_is_omitted`.
  - `transform_responses.rs`: the same six, plus `codex_oauth_defaults_still_injected_without_tools`.
    **Update** `test_anthropic_to_responses_tool_choice_any_to_required` (`:1052`) and
    `test_anthropic_to_responses_tool_choice_tool_to_function` (`:1065`) to include a `get_weather` tool, since they
    currently send `tool_choice` without tools.
  - `transform_gemini.rs`: `server_tools_are_not_function_declarations`, `tool_config_dropped_without_tools`,
    `unknown_tool_choice_without_tools_does_not_fail`.
  - Run `cargo test --lib -- proxy::providers::transform`.
- **Risks / compat**: A request whose only tool was a server tool now has no tools, so the model answers in text
  instead of emitting an unexecutable call. Typed client tools without a schema (Claude Desktop `bash_*` and similar)
  are now dropped. They were already broken as schema-less functions; document this in a comment.
- **Depends on**: none
- **Review notes**: Skeptic 2 rated this partially confirmed.
  - Corrections:
    - The Gemini null-description claim is removed.
    - The WebSearch payload is marked as an assumption.
    - The two Responses tests that will break are listed for update.
  - Additions:
    - Skip Gemini `map_tool_choice` when no tools survive.
    - Add a Codex OAuth regression assertion.
    - Use the more conservative allow-rule (keep typed tools that carry `input_schema`), so unknown client-defined
      typed tools are not dropped.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="proxyxform-12"></a>

### PROXYXFORM-12: Unify Gemini finish-reason mapping and surface tool-call failure reasons (MALFORMED_FUNCTION_CALL)
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/proxy/providers/transform_gemini.rs, src-tauri/src/proxy/providers/streaming_gemini.rs
- **Problem**: Two `map_finish_reason` copies diverge:
  - Non-streaming (`transform_gemini.rs:1142-1166`) warns on unknown values and maps them to `end_turn` *even when tools
    were called*.
  - Streaming (`streaming_gemini.rs:18-33`) is silent, maps unknown values plus tool calls to `tool_use`, and has an
    extra `blocked` flag.
  - The same input therefore maps differently: `OTHER` plus a tool call becomes `tool_use` when streaming and `end_turn`
    otherwise.
  - Gemini's `MALFORMED_FUNCTION_CALL` / `UNEXPECTED_TOOL_CALL` (and similar) usually come with no parts. They then
    produce an *empty* `end_turn` message, and Claude Code silently stops mid-task.
  - `IMAGE_SAFETY` and other image-safety reasons map to `end_turn` instead of `refusal`.
- **Proposed solution**:
  - Add one `pub(crate) fn map_gemini_finish_reason(reason: Option<&str>, has_tool_use: bool, blocked: bool) -> &'static str`
    in transform_gemini.rs and use it on both paths:
    - `blocked` → `refusal`.
    - `MAX_TOKENS` → `max_tokens`.
    - `SAFETY|RECITATION|SPII|BLOCKLIST|PROHIBITED_CONTENT|IMAGE_SAFETY|IMAGE_PROHIBITED_CONTENT|IMAGE_RECITATION` → `refusal`.
    - Everything else (`STOP`, `FINISH_REASON_UNSPECIFIED`, `None`, `MALFORMED_FUNCTION_CALL`, `UNEXPECTED_TOOL_CALL`,
      `TOO_MANY_TOOL_CALLS`, `OTHER`, `LANGUAGE`, unknown) → `tool_use` if `has_tool_use`, else `end_turn`, with a
      `log::warn!` for unknown values.
  - Add `pub(crate) fn gemini_finish_notice(reason, finish_message) -> Option<String>`. For
    `MALFORMED_FUNCTION_CALL|UNEXPECTED_TOOL_CALL|TOO_MANY_TOOL_CALLS` it returns
    `"[Gemini stopped: <REASON>] <finishMessage?>"`.
  - When the response has no other visible content (no text and no tool_use), emit the notice as a text block. Mirror
    the existing `blocked_text` handling: on the streaming path, the shadow text falls back to the notice
    (`streaming_gemini.rs:470-475`). On the non-streaming path, the recorded shadow turn gets a text part equal to the
    notice when the parts are empty. This keeps shadow turns aligned with the assistant messages the client keeps.
  - Leave usage unchanged (see Review notes).
- **Acceptance criteria**:
  - Streaming and non-streaming map every row of a shared reason table identically, including unknown reasons with tool calls.
  - A malformed-call response with no parts contains a visible text block on both paths.
  - Image-safety reasons map to `refusal`.
  - Shadow replay stays aligned after a notice turn.
- **Test plan**:
  - `transform_gemini.rs`: `finish_reason_table_matches_between_paths` (table-driven through both public conversion
    paths), `malformed_function_call_is_surfaced_as_text`, `unknown_reason_with_tool_call_is_tool_use`,
    `image_safety_maps_to_refusal`, `notice_turn_keeps_shadow_alignment` (notice turn, then a normal turn, then replay).
  - `streaming_gemini.rs`: `streaming_malformed_function_call_emits_text_block`.
  - Run `cargo test --lib -- proxy::providers::transform_gemini proxy::providers::streaming_gemini`.
- **Risks / compat**: More reasons map to `refusal`, which triggers Claude Code's policy-violation UX. That already
  happens for `SAFETY`, so the behaviour is consistent. Streams carrying these reasons have a finishReason, so
  PROXYXFORM-03's "nothing produced → stream_truncated" rule does not apply to them.
- **Depends on**: PROXYXFORM-03
- **Review notes**: Skeptic 2 rated this partially confirmed.
  - **Usage changes removed**. `total - prompt` is deliberate (`usage/parser.rs:438-441` documents that it already
    includes candidates and thoughts), so thinking-model numbers would not change. `toolUsePromptTokenCount` only
    appears with built-in Gemini tools that this proxy never sends. Changing only `build_anthropic_usage` would also
    diverge from `parser.rs::from_gemini_response`.
  - Unknown reasons with tool calls unify on `tool_use`, the streaming behaviour.
  - Added the shadow-alignment requirement for notice turns, following the 03 review's positional-matching finding.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="proxyxform-14"></a>

### PROXYXFORM-14: Introduce shared `anthropic_sse` event builders and migrate the three Anthropic-output converters
- **Type**: refactor
- **Priority**: P3
- **Effort**: M
- **Files**: src-tauri/src/proxy/providers/anthropic_sse.rs (new), src-tauri/src/proxy/providers/mod.rs,
  src-tauri/src/proxy/providers/streaming.rs, src-tauri/src/proxy/providers/streaming_responses.rs,
  src-tauri/src/proxy/providers/streaming_gemini.rs
- **Problem**:
  - The Responses-output side has one envelope module (`codex_responses_sse.rs:1-25`).
  - The Anthropic-output side has three private serializers: `streaming_responses.rs:27 anthropic_sse`,
    `:53 anthropic_error_sse` and `streaming_gemini.rs:229 encode_sse`.
  - It also has 20 inline `format!("event: …\ndata: {}\n\n", serde_json::to_string(&event).unwrap_or_default())` sites
    in streaming.rs and 35 in streaming_responses.rs (non-test).
  - The `message_start` JSON is hand-built 8 times in streaming_responses.rs.
  - This is boilerplate: every emission takes 5-8 lines, which makes the state machines hard to read and review.
- **Proposed solution**:
  - **Step 0, its own commit**: record semantic snapshots. For each converter, add 2-3 tests that run a representative
    transcript and compare the full list of `(event name, parsed data)` against an inline `json!` expectation. Normalize
    ids that match `is_synthesized_tool_call_id` and `toolu_ccs_*`. Also add a raw-bytes snapshot for one transcript per
    converter. These must pass both before and after the refactor.
  - Add `anthropic_sse.rs` with pure builders that return `Bytes`:
    - `message_start(id, model, usage)`, `text_block_start(i)`, `thinking_block_start(i)`, `tool_use_block_start(i, id, name)`;
    - `redacted_thinking_block_start(i, data)`, `text_delta`, `thinking_delta`, `signature_delta`, `input_json_delta`;
    - `block_stop(i)`, `message_delta(stop, usage)`, `message_stop()`, `error(type, message)`;
    - `message_json_to_events(&Value) -> Vec<Bytes>`, moved from the replay half of `responses_json_to_anthropic_sse`.
  - **Insert JSON keys in exactly the current order.** `serde_json` is built with `preserve_order`
    (`src-tauri/Cargo.toml:26`), so bytes depend on insertion order.
  - Replace all inline sites and the three private serializers. No behaviour change.
- **Acceptance criteria**:
  - Zero `format!("event: ` remain in the non-test code of the three converters.
  - All existing tests, the Step 0 snapshot tests and the PROXYXFORM-13 contract checks pass unchanged.
  - The non-test LOC reduction is reported in the PR, roughly 200-300 lines expected.
- **Test plan**: byte-exact unit tests in anthropic_sse.rs for each builder (`builder_message_start_bytes`,
  `builder_error_bytes`, `builder_tool_use_block_start_bytes`, …), plus the Step 0 snapshots. Run
  `cargo test --lib -- proxy::providers::` and clippy.
- **Risks / compat**:
  - Large merge-conflict surface, about 70 sites in three files that 01/02/03/08/12/13/15/16 also edit. Land this
    **after all of them** and never in parallel.
  - Pure refactor: no runtime or format changes.
- **Depends on**: PROXYXFORM-01, PROXYXFORM-02, PROXYXFORM-03, PROXYXFORM-08, PROXYXFORM-12, PROXYXFORM-13,
  PROXYXFORM-15, PROXYXFORM-16
- **Review notes**: Skeptic 2 rated this partially confirmed.
  - Corrections:
    - The rationale "duplication is why fixes landed in only one converter" is withdrawn. Missing fixes live in each
      state machine, which builders do not share. The value is boilerplate reduction and readability only, so the
      priority drops to P3.
    - PROXYXFORM-13 no longer provides goldens, and parsed JSONL never guarded bytes anyway. The snapshot and byte
      tests are now this ticket's Step 0.
    - Key-order preservation is called out explicitly.
    - The LOC target is changed to "non-test, reported".
    - The dependency list is expanded to every ticket that touches these files.
  - Follow-up (not in this ticket): with `message_json_to_events` available, the Chat converter's JSON-body fallback
    deferred from 01 becomes a small change.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="proxyxform-16"></a>

### PROXYXFORM-16: Remove redundant deep clones from the Gemini shadow-store and chunk paths
- **Type**: perf
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/proxy/providers/gemini_shadow.rs, src-tauri/src/proxy/providers/transform_gemini.rs,
  src-tauri/src/proxy/providers/streaming_gemini.rs
- **Problem**:
  - `get_session` (`gemini_shadow.rs:190-205`, called on every Gemini request) deep-clones every stored turn under the
    write lock via `snapshot_session` (`:256-264`, `turns: session.turns.iter().cloned().collect()`).
  - `record_assistant_turn` (`:138-163`) builds a second full snapshot that both production callers discard
    (`transform_gemini.rs:268`, `streaming_gemini.rs:486`).
  - Per stream chunk, the parts are cloned and rectified twice: once at `streaming_gemini.rs:347-353`, then again
    inside `extract_tool_calls` (`:43-48`), which also doubles the "Rectified tool args" info log.
  - The non-streaming path clones `parts` redundantly (`transform_gemini.rs:166-174`; `parts` is not used after it is
    cloned).
  - The impact is modest. The forwarder already clones the request body on each attempt (`forwarder.rs:1159,1164`), and
    the lock is held for well under a millisecond. This is a cheap cleanup.
- **Proposed solution**:
  - Store turns as `Arc<GeminiAssistantTurn>`, so `GeminiShadowSessionSnapshot.turns` becomes
    `Vec<Arc<GeminiAssistantTurn>>` and snapshots are cheap. Update the internal functions that take
    `&[GeminiAssistantTurn]` in transform_gemini.rs.
  - Make `record_assistant_turn` return `()`. Tests that need the state call `get_session`.
  - Give `extract_tool_calls` already-rectified parts and remove its internal `rectify_tool_call_parts` call. Rename
    it to `tool_calls_from_rectified_parts`.
  - Move `parts` instead of cloning it in the non-streaming path.
  - Keep the existing `RwLock` and locking strategy. With `Arc` turns there is no contention worth changing.
- **Acceptance criteria**:
  - No deep `turns.iter().cloned()` of owned turns remains on the request path.
  - `record_assistant_turn` allocates no snapshot.
  - `extract_tool_calls` / `tool_calls_from_rectified_parts` no longer calls `rectify_tool_call_parts`.
  - All shadow and Gemini tests pass.
- **Test plan**: run the existing gemini_shadow, transform_gemini and streaming_gemini tests, updated for the new return
  type. Add `shadow_snapshot_shares_turn_allocation` (`Arc::ptr_eq` across two `get_session` snapshots). Run
  `cargo test --lib -- proxy::providers::gemini_shadow proxy::providers::transform_gemini proxy::providers::streaming_gemini`.
- **Risks / compat**: In-memory only, with no persisted format. The snapshot type changes, so update the internal call
  sites and tests.
- **Depends on**: PROXYXFORM-12 (serializes the `streaming_gemini.rs` edits after 03 and 12)
- **Review notes**: Skeptic 2 rated this partially confirmed. The impact was overstated, so this is now P3 with a
  narrowed scope.
  - **Dropped**: the read-lock-then-upgrade change. `std::sync::RwLock` cannot upgrade, and it is unnecessary once
    turns are `Arc`.
  - **Dropped**: the proposed `rectification_runs_once_per_chunk` test. Rectification is idempotent, so the test could
    not detect a regression. The structural criterion replaces it.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="proxyxform-17"></a>

### PROXYXFORM-17: Harden OAuth token stores: reuse the hardened atomic writer, serialize saves, redact secret Debug output
- **Type**: security
- **Priority**: P3
- **Effort**: M
- **Files**: src-tauri/src/proxy/providers/copilot_auth.rs, src-tauri/src/proxy/providers/codex_oauth_auth.rs,
  src-tauri/src/proxy/providers/auth.rs, src-tauri/src/proxy/providers/gemini.rs
- **Problem**:
  - `write_store_atomic` is duplicated in `copilot_auth.rs:1245-1299` and `codex_oauth_auth.rs:783-837`. The two copies
    are identical apart from the error type.
    - Both only call `flush()` before `rename`; there is no `sync_all`.
    - Both leak the `*.tmp.<ts>` file when `write_all` or `rename` fails.
    - On Windows they delete the target before renaming, which opens a window with no token file even though
      `std::fs::rename` already replaces.
    - On unix they force mode 0600 on the final file (`copilot_auth.rs:1279`).
  - `save_to_disk` takes a snapshot under a read lock, awaits `resolve_default_account_id()`, then writes, with no save
    serialization (`codex_oauth_auth.rs:863-884`, `copilot_auth.rs:1483-1503`).
    - Codex rotates refresh tokens (`codex_oauth_auth.rs:536-545`), so two overlapping saves can persist an older
      snapshot. That is a revoked refresh token, which forces a re-login after restart.
    - The race is low-probability and effectively Codex-only. Copilot saves are user-driven.
  - Many secret-bearing structs derive `Debug` with their raw secrets:
    - `AuthInfo` (`auth.rs:8-16`);
    - `OAuthCredentials` (`gemini.rs:17-24`);
    - `CopilotToken`, `CopilotTokenResponse`, `GitHubOAuthResponse`, `GitHubDeviceCodeResponse.device_code`,
      `GitHubAccountData` (copilot_auth.rs);
    - `CachedAccessToken`, `CodexAccountData`, `OAuthTokenResponse`, `DevicePollSuccess` (codex_oauth_auth.rs).

    No current log line prints them; this is purely defensive hardening.
- **Proposed solution**:
  - Delete both `write_store_atomic` copies. Call CONFIG-07's `crate::config::atomic_write_with_mode(&path, bytes, Some(0o600))`,
    mapping its error into `CopilotAuthError` / `CodexOAuthError`. On unix, afterwards, **enforce 0600 on the final
    file** even if an older file had a looser mode. CONFIG-07 preserves an existing file's mode, but today's writer
    forces 0600, and that guarantee must stay. Do not add a Windows pre-delete.
  - Add `save_lock: tokio::sync::Mutex<()>` to each manager and hold it across snapshot, default resolution and write
    in `save_to_disk`.
  - Replace the derived `Debug` with manual impls that print `<redacted>` for secret fields, keeping non-secret fields
    visible. Cover every struct listed above, plus any other struct in these four files that holds a token, code,
    verifier or secret.
  - Out of scope: deduplicating `get_refresh_lock`, `sorted_accounts` and the like. No new `token_store.rs`.
- **Acceptance criteria**:
  - No `write_store_atomic` implementation remains; both stores use the shared writer.
  - On unix the token files are 0600 after every save, including when the existing file was 0644.
  - Concurrent `save_to_disk` calls persist the latest in-memory state.
  - `format!("{:?}", x)` contains no secret substring for any listed struct.
  - The on-disk JSON format is unchanged.
- **Test plan**:
  - `codex_oauth_auth.rs`: `store_written_with_0600_mode` (cfg unix), `existing_0644_store_is_tightened_to_0600`
    (cfg unix), and `concurrent_saves_persist_latest_state`. The last one validates the fixed behaviour; it is not
    expected to fail reliably on the old code.
  - `copilot_auth.rs`: the same 0600 test.
  - `auth.rs`, `gemini.rs`, `copilot_auth.rs`, `codex_oauth_auth.rs`: `debug_output_redacts_secrets`.
  - Temp-file cleanup on failure is CONFIG-07's test responsibility.
  - Run `cargo test --lib -- proxy::providers::codex_oauth_auth proxy::providers::copilot_auth proxy::providers::auth proxy::providers::gemini`.
- **Risks / compat**:
  - The file format is unchanged; only the write mechanics change.
  - `sync_all` adds a little latency on rare saves.
  - Tests run as root in CI, so failure injection must not rely on permission denial.
- **Depends on**: CONFIG-07
- **Review notes**: Skeptic 2 rated this partially confirmed and flagged a key overlap. **CONFIG-07** adds
  `config::atomic_write_with_mode` with a 0600 temp file, `sync_all`, cleanup on every error path, and no Windows
  pre-delete, which is exactly the proposed `write_secret_file_atomic`.
  - The ticket now depends on CONFIG-07 instead of creating a third writer, and `token_store.rs` is dropped.
  - Added: an explicit "force 0600" step, because CONFIG-07 preserves an existing file's mode.
  - Added: the missing secret structs.
  - Corrected: the save-race risk is effectively Codex-only and low-probability, and no current log leaks secrets.
    Priority is lowered to P3.
- **Verdict**: ACCEPT_WITH_CHANGES

---

## Deferred items (not ticketed here)
- **Chat JSON-body fallback** (split from 01): when the client asked for streaming but the upstream returns 200
  `application/json`, the stream is empty today. The preferred fix is a content-type check in
  `handlers.rs::should_use_claude_transform_streaming`, which covers both Chat and Gemini. That is PROXYCORE's lane.
  Alternatively, after 14, call `anthropic_sse::message_json_to_events(openai_to_anthropic(body))` inside the Chat converter.
- **Chat `file` parts for PDFs** (from 05): needs model-capability plumbing into `convert_message_to_openai`.
- **Migrating the Codex `<think>` handling to `InlineThinkSplitter`** (from 15).
- Minor observations from the original file remain valid as follow-up candidates:
  - The Responses `Read`-tool arg flush on early `response.completed`.
  - The Copilot whitespace guard ending the turn with `max_tokens`.
  - `ProviderType::from_app_type_and_config` delegation.
  - The Gemini OAuth refresh flow.

<a id="shell-06"></a>

### SHELL-06: Take only a shared lock in the Copilot/Codex device-flow poll commands so logins don't stall proxied traffic
- **Type**: perf
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/commands/auth.rs, src-tauri/src/commands/copilot.rs
- **Problem**:
  - `CopilotAuthState` / `CodexOAuthState` wrap managers that synchronize internally: every field is `Arc<RwLock<..>>` (`copilot_auth.rs:411-432`, `codex_oauth_auth.rs:223-234`).
  - The device-flow **poll** commands still take the exclusive outer lock and hold it across up to three GitHub round trips (`copilot_auth.rs:634-708`). The global client timeout is 600 s (`proxy/http_client.rs:217`). Example from `copilot.rs:43-46`:
    ```rust
    let auth_manager = state.0.write().await;
    match auth_manager.poll_for_token(&device_code, github_domain.as_deref()).await {
    ```
  - Poll sites: `copilot.rs:43` (`copilot_poll_for_auth`), `copilot.rs:72` (`copilot_poll_for_account`), `auth.rs:121` and `auth.rs:137` (Copilot and Codex branches of `auth_poll_for_account`).
  - The forwarder takes `read()` on every Copilot or Codex-OAuth request (`proxy/forwarder.rs:1299,1573,1624,2471,2505`). Proxied traffic therefore waits on each poll. Polls run every ≥8 s, and only during an active login (`useManagedAuth.ts:78`).
- **Proposed solution**:
  1. Change exactly the four poll sites to `.0.read().await`.
  2. **Keep `.write()`** for remove-account, set-default and logout (`auth.rs:243,250,270,277,296,300`; `copilot.rs:105,118,146`). These do no network I/O, and their exclusivity is load-bearing. `get_valid_token_for_account` checks the token cache before checking that the account exists (`copilot_auth.rs:731-739`), and a refresh inserts the token after its network call. The outer write lock makes remove and logout wait for in-flight refreshes. Without it, a removed or logged-out account's token can be re-inserted and served for about 30 minutes.
  3. Add doc comments on both state structs. They say the managers synchronize internally, the outer write lock exists only as a barrier against in-flight token refreshes for remove, logout and set-default, and nobody may hold the write lock across network I/O.
  4. Extract `pub(crate) async fn copilot_poll_inner(state: &CopilotAuthState, device_code: &str, domain: Option<&str>) -> Result<Option<GitHubAccount>, CopilotAuthError>` and `pub(crate) async fn codex_poll_inner(state: &CodexOAuthState, device_code: &str) -> Result<Option<GitHubAccount>, CodexOAuthError>`. Commands keep their signatures and call these.
- **Acceptance criteria**:
  - The four poll sites use `read()`.
  - `grep -c "\.0\.write()" src-tauri/src/commands/auth.rs` is 6 and the same count for `copilot.rs` is 3; only remove, set-default and logout remain.
  - A poll completes while another task holds a read guard.
- **Test plan**:
  - `#[tokio::test] copilot_poll_does_not_need_exclusive_lock`: build state over `CopilotAuthManager::new(tempdir)`, hold `state.0.read().await`, and call `copilot_poll_inner(&state, "x", Some("user@host"))` under `tokio::time::timeout(1s)`. It returns `InvalidDomain` without network I/O, because `normalize_github_domain` rejects userinfo (`copilot_auth.rs:115-116`).
  - `codex_poll_does_not_need_exclusive_lock`: same with `CodexOAuthManager::new(tempdir)` and an unknown device code, which returns `TokenFetchFailed` before any I/O (`codex_oauth_auth.rs:328-337`).
  - Run `cargo test --lib commands::`.
- **Risks / compat**: tokio's RwLock is write-preferring. A user-initiated remove or logout queued behind an in-flight poll still blocks new forwarder readers until the poll ends, as it does today. Overlapping polls were already possible (the frontend's `setInterval` does not await). Account inserts are keyed by user id and are idempotent. No data format change.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 rated this PARTIALLY_CONFIRMED and found that the blanket `write`→`read` conversion introduces a token-resurrection race.
  - **Narrowed** the change to the four network-bound poll sites.
  - **Lowered** priority to P2: the stall happens only during an active login.
  - **Replaced** the test, which used `remove_account` (that must stay exclusive), with network-free poll tests.
  - PROXYXFORM-17 edits the manager internals (token stores), not these commands, so there is no conflict.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="shell-11"></a>

### SHELL-11: Route every tray rebuild through one coalesced, off-async-worker `refresh_tray_menu`
- **Type**: perf
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/tray.rs, src-tauri/src/lib.rs, src-tauri/src/proxy/failover_switch.rs, src-tauri/src/commands/failover.rs
- **Problem**:
  - **Inline copies.** `tray::refresh_tray_menu` (`tray.rs:908-920`) already serves 6 callers: `lightweight.rs:28,53,93`, `tray.rs:408,463` and `commands/profile.rs:92`. Five inline copies of `create_tray_menu` + `tray_by_id` + `set_menu` remain:
    - `lib.rs:197-210` (`update_tray_menu`)
    - `tray.rs:568-572` (Auto click, deleted by SHELL-12)
    - `tray.rs:612-616`
    - `proxy/failover_switch.rs:112-118`
    - `commands/failover.rs:175-179`

    Their error handling differs: `let _ =`, or create errors swallowed.
  - **Blocking work on tokio workers.** `create_tray_menu` runs `futures::executor::block_on` (`tray.rs:675,712`). Each `MenuItem::with_id` is a blocking main-thread round trip (`run_item_main_thread!`, `tauri-2.10.3/src/menu/mod.rs:25-38`). It is called directly on tokio workers from the async `update_tray_menu` command and from the failover task (`forwarder.rs:524`).
  - **Redundant rebuilds.** The frontend calls `update_tray_menu` after most mutations (about 10 call sites) and never uses the returned boolean.
- **Proposed solution**:
  1. Add `struct RebuildCoalescer { scheduled: AtomicBool }` with:
     - `fn try_schedule(&self) -> bool`: `!swap(true)`.
     - `fn begin_run(&self)`: `store(false)` **before** reading state, so a request arriving mid-rebuild schedules another pass.

     Add a static `TRAY_MENU_REBUILD`.
  2. `refresh_tray_menu(app)`: if `try_schedule()`, run `tauri::async_runtime::spawn_blocking` → sleep 50 ms → `begin_run()` → `create_tray_menu` (log `Err`) → `tray_by_id` → `set_menu` (log `Err`).
  3. Replace the inline copies with `crate::tray::refresh_tray_menu(app)`. `update_tray_menu` becomes `refresh_tray_menu(&app); Ok(app.tray_by_id(tray::TRAY_ID).is_some())`, keeping its name and signature.
  4. Rename the existing **label** coalescer `TRAY_REBUILD_SCHEDULED` (`tray.rs:1007`) to `TRAY_LABEL_UPDATE_SCHEDULED`; do not reuse it.
  5. No `settings.rs` change: CONFIG-16 removes the double provider load in `get_effective_current_provider`.
- **Acceptance criteria**:
  - `grep -rn "set_menu(" src-tauri/src` hits only the `refresh_tray_menu` worker.
  - `grep -rn "create_tray_menu(" src-tauri/src` hits only the initial tray build in setup (`lib.rs:911`) and the worker.
  - The `update_tray_menu` IPC name and return type are unchanged.
- **Test plan**: In `tray.rs` tests: `coalescer_first_request_schedules`, `coalescer_second_request_while_pending_is_merged`, `coalescer_request_after_begin_run_schedules_again`. Run `cargo test --lib tray` and `pnpm test:unit`.
- **Risks / compat**:
  - The tray updates ≥50 ms later.
  - `update_tray_menu` no longer surfaces `set_menu` errors; no caller reads them, and they are logged.
  - A deferred rebuild after exit is a no-op once the tray is gone.
  - Rebuilding while a macOS menu is open still closes it (unchanged).
- **Depends on**: SHELL-12 (it deletes one of the inline copies; land it first)
- **Review notes**:
  - Skeptic 2 confirmed the problem and pointed out that `refresh_tray_menu` is already the shared helper, so the real work is converting 5 inline copies.
  - **Removed** the `effective_current_provider_from` part: CONFIG-16 covers it, and its test wrote `settings.json` to disk.
  - **Added** a testable coalescer type, the label-flag rename, and the "store(false) before reading state" ordering.
  - Downgraded to P3/S.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="shell-13"></a>

### SHELL-13: Clamp and leniently load the connectivity-check config (timeout 0, unbounded retries, corrupt JSON)
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/services/stream_check.rs, src-tauri/src/database/dao/stream_check.rs, src/components/usage/ConnectivityCheckConfigPanel.tsx, tests/components/ConnectivityCheckConfigPanel.test.tsx (new)
- **Problem**:
  - `StreamCheckConfig` values are saved and used without checks. `parseNum` accepts any integer (`ConnectivityCheckConfigPanel.tsx:50-53`), and HTML `min`/`max` do not constrain typed input. The command saves as-is (`commands/stream_check.rs:121-127`), and the DAO getter returns stored values unvalidated (`database/dao/stream_check.rs:43-49`). The service then uses them directly:
    ```rust
    for attempt in 0..=config.max_retries {                                 // services/stream_check.rs:96
    let timeout = std::time::Duration::from_secs(config.timeout_secs);      // :147
    ```
  - `timeoutSecs: 0` fails immediately: reqwest 0.12 polls the total timeout before the connection. The timeout is then retried as "retryable". `maxRetries: 1000` makes one check run for hours.
  - `degradedThresholdMs: 0` marks every provider Degraded (`:257-263`).
  - Corrupt or partial stored JSON makes the getter return `Err`, which breaks every check. The struct has no `#[serde(default)]`.
  - Negative values are already rejected by the `u32`/`u64` types.
- **Proposed solution**:
  1. In `services/stream_check.rs`:
     - Add consts `TIMEOUT_SECS_RANGE = 2..=60`, `MAX_RETRIES_RANGE = 0..=5`, `DEGRADED_THRESHOLD_MS_RANGE = 1000..=30000`. These match the UI `min`/`max` at `ConnectivityCheckConfigPanel.tsx:110-111, 124-125, 140-142`.
     - Add `pub fn sanitized(self) -> Self`.
     - Add struct-level `#[serde(default)]`, which uses the existing `Default` impl.
  2. In the DAO (the single choke point):
     - `get_stream_check_config` returns `.sanitized()`. On a JSON parse error it logs a warning and returns `StreamCheckConfig::default()`.
     - The save path sanitizes before persisting. This covers the `get_stream_check_config` command and both check commands.
  3. Frontend:
     - Export the same bounds as consts, and make `parseNum` clamp to them.
     - After a successful save, call `setConfig` with the clamped values (stringified) so the inputs show what was stored.
- **Acceptance criteria**:
  - Saving `{timeoutSecs: 0, maxRetries: 1000, degradedThresholdMs: 0}` persists `{2, 5, 1000}`.
  - A legacy out-of-range stored value is returned clamped by the getter command.
  - Corrupt stored JSON yields defaults plus a warning instead of an error.
  - In-range values are unchanged.
  - The panel shows the clamped values after save.
- **Test plan**:
  - Rust:
    - `sanitized_clamps_out_of_range_values`
    - `sanitized_keeps_in_range_values`
    - `default_is_already_sanitized`
    - `deserializes_partial_legacy_json`
    - `dao_get_returns_default_on_corrupt_json` (`Database::memory()`, `set_setting("stream_check_config", "{")`)
    - `dao_get_sanitizes_stored_values`
  - Vitest `tests/components/ConnectivityCheckConfigPanel.test.tsx`: mock the stream-check API, type `0` into the timeout field and save. Assert the save payload has `timeoutSecs: 2` and the input shows `2`.
  - Run `cargo test --lib stream_check`, `pnpm test:unit`, `pnpm typecheck`.
- **Risks / compat**: The stored JSON shape is unchanged. Unknown legacy fields are ignored (no `deny_unknown_fields`). Users who typed a threshold below 1000 ms get 1000. No new i18n strings.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed this.
  - **Corrected** the threshold range to the real UI bounds (1000..=30000; the original 100..=120000 did not match).
  - **Moved** the clamp into the DAO getter and save path, so the getter command is covered.
  - **Added** the frontend `setConfig` after save: changing `parseNum` alone does not update the inputs.
  - **Folded in** the out-of-lane "corrupt JSON breaks every check" note, which touches the same getter.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="shell-14"></a>

### SHELL-14: Keep the previous session's log, bound log and crash.log size, and stop setting RUST_BACKTRACE process-wide
- **Type**: devex
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/lib.rs, src-tauri/src/panic_hook.rs
- **Problem**:
  - **Previous log deleted.** Every startup deletes the previous session's log (`lib.rs:349-351`), so after a crash or freeze the log needed for diagnosis is gone:
    ```rust
    let log_file_path = log_dir.join("cc-switch.log");
    let _ = std::fs::remove_file(&log_file_path);
    ```
  - **Oversized log cap.** Rotation is `KeepSome(2)` with a 1 GB cap (`lib.rs:365-369`). In tauri-plugin-log 2.8.0, `rotate` keeps `keep_count - 1` archives and then archives the active file (`tauri-plugin-log-2.8.0/src/lib.rs:186-260`). The worst case is therefore two archived 1 GB files plus the active one, about **3 GB**, in a directory users often sync. The comment at `lib.rs:363-365` ("n-2 运算 … 不保留轮转文件") is wrong for 2.8.0.
  - **Unbounded crash.log.** The panic hook appends a full report to `crash.log` on every panic (`panic_hook.rs:171`), and nothing truncates it. With `panic = "unwind"` (`Cargo.toml:109`), recurring task panics grow it without bound.
  - **Global RUST_BACKTRACE.** `setup_panic_hook` sets `RUST_BACKTRACE=1` process-wide (`panic_hook.rs:82-84`) even though it already uses `Backtrace::force_capture()` (`:137`). Child processes inherit the variable, and every `anyhow::Error` captures a backtrace.
- **Proposed solution**:
  1. In `panic_hook.rs` (so `cargo test --lib panic_hook` finds the tests):
     - `pub fn rotate_previous_log(dir: &Path)` renames `cc-switch.log` → `cc-switch.prev.log`. `fs::rename` replaces an existing destination on Unix and Windows, and errors are ignored.
     - Add a comment that the name must not start with `cc-switch_`, because the plugin's `remove_old_files` prunes only `cc-switch_<date>.log`.
     - `pub(crate) fn rotate_if_oversized(path: &Path, max_bytes: u64)`: if `metadata.len() > max_bytes`, rename to `<name>.old`. Ignore all errors, no `unwrap`, no large allocations, because it runs inside the panic hook.
     - Call `rotate_if_oversized` in the hook before opening `crash.log`, with `const CRASH_LOG_MAX_BYTES: u64 = 2 * 1024 * 1024`.
  2. In `lib.rs`:
     - Replace the `remove_file` with `panic_hook::rotate_previous_log(&log_dir)`.
     - Add `const LOG_MAX_FILE_SIZE: u128 = 64 * 1024 * 1024` (the builder takes `u128`).
     - Use `RotationStrategy::KeepSome(1)`. This is underflow-safe in 2.8.0, which computes `1 - 1 = 0`. The worst case becomes 64 MB active + one 64 MB archive + the prev log.
     - Rewrite the comment accordingly.
  3. Delete the `set_var("RUST_BACKTRACE", "1")` block.
- **Acceptance criteria**:
  - After startup, `cc-switch.prev.log` holds the previous session's log.
  - `crash.log` never exceeds the cap plus one entry.
  - `grep -rn RUST_BACKTRACE src-tauri/src` returns nothing.
  - Crash entries still contain a backtrace (`force_capture`).
  - The log size uses the named const, and the rotation comment is correct.
- **Test plan**: tempdir tests in `panic_hook.rs`:
  - `rotate_previous_log_moves_existing_file`
  - `rotate_previous_log_replaces_older_prev`
  - `rotate_previous_log_noop_when_missing`
  - `rotate_if_oversized_moves_large_file`
  - `rotate_if_oversized_keeps_small_file`
  - `rotate_if_oversized_ignores_missing_file`

  Run `cargo test --lib panic_hook`.
- **Risks / compat**:
  - There is one extra file in `logs/`.
  - On the first start, the plugin prunes extra archived `cc-switch_<date>.log` files down to 1.
  - If `tauri-plugin-log` is upgraded, re-check the `KeepSome` semantics; say so in the comment.
  - Release builds strip symbols, so backtraces are address-only. That is unchanged.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed this.
  - **Corrected** the line numbers and the worst case (about 3 GB, not 1 GB). I verified the 2.8.0 `rotate` code.
  - **Added** `KeepSome(1)` and the fix for the stale comment.
  - **Placed** the helpers in `panic_hook.rs` so the stated test filter works.
  - Pitfall: `rotate_if_oversized` runs inside a panic; it must not panic itself.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="shell-17"></a>

### SHELL-17: Move tool version reporting (`get_tool_versions`, semver, registry fetch) into `commands/misc/tool_versions.rs`
- **Type**: refactor
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/commands/misc.rs, src-tauri/src/commands/misc/tool_versions.rs (new)
- **Problem**: CLI tool management makes up about 2,500 lines of `misc.rs`, interleaved: lifecycle at `:180-712` and `:1944-2595`, versions at `:716-973`, and probing at `:976-1942`. The versions slice is self-contained and almost cfg-free (4 cfg lines). It is also where SHELL-09 just changed the code.
- **Proposed solution**:
  - Using the SHELL-16 technique (`mod tool_versions;` in `misc.rs`, `use super::*;` in the child), move these items verbatim:
    - `get_tool_versions` (`:152-178`) and `get_single_tool_version_impl` (`:715-800`)
    - `npm_prerelease_tags`, `parse_semver`, `compare_semver`, `pick_latest_version`
    - `npm_dist_tags_url`, `fetch_npm_dist_tags`, `fetch_npm_latest_for_tool`
    - `fetch_github_latest_version`, `fetch_pypi_latest_version`
    - their tests (the `compare_semver` / `pick_latest_version` / `npm_dist_tags_url` tests at about `:3700-3780`)
  - **Keep in `misc.rs`**: `ToolVersion` (also used at `:979, :1741`), `VALID_TOOLS`, `extract_version` / `VERSION_RE` (probe code), and all probe and lifecycle code.
  - Add `pub use tool_versions::get_tool_versions;`.
- **Acceptance criteria**:
  - The move is verbatim.
  - The cfg attribute and `#[test]` counts summed across files are preserved.
  - The IPC name is unchanged.
  - `cargo test`, `cargo clippy -- -D warnings` and `cargo fmt --check` are clean on Linux.
- **Test plan**: Run `cargo test --lib commands::misc` and `cargo clippy -- -D warnings`. Compare the count-script output before and after.
- **Risks / compat**: Low: the code is almost cfg-free. Keep the stray `#[tauri::command]` on `get_single_tool_version_impl` as is, since this is a pure move.
- **Depends on**: SHELL-09, SHELL-16
- **Review notes**:
  - Skeptic 2 rated the original PARTIALLY_CONFIRMED and borderline L: about 2,500 code lines plus about 1,500 test lines moving into 3 files, with about 48 platform-gated tests that cannot be compiled here. I **narrowed** it to the cleanest S slice.
  - **Deferred** to future tickets, each S/M using the same child-module technique with count checks: `probe.rs` (`ShellProbe`, `try_get_version*`, `scan_cli_version`, search paths, `enumerate_tool_installations`) and `lifecycle.rs` (command builders, anchoring, `run_tool_lifecycle_*`, `probe_tool_installations`).
  - **Corrected** the test count: `misc.rs` has 115 tests, not 113.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="shell-18"></a>

### SHELL-18: Extract the startup import phase from the `setup` closure into a tested `startup::imports` module (table-driven MCP/OMO/prompt imports)
- **Type**: refactor
- **Priority**: P3
- **Effort**: M
- **Files**: src-tauri/src/lib.rs, src-tauri/src/startup/mod.rs (new), src-tauri/src/startup/imports.rs (new), src-tauri/tests/startup_imports.rs (new)
- **Problem**: The `.setup(|app| { ... })` closure spans `lib.rs:318-1200`, and none of it can be unit-tested. The import phase (`lib.rs:494-836`) is the largest self-contained part, and it is copy-paste heavy:
  - six near-identical MCP import `match` blocks (`:764-810`)
  - two OMO blocks that differ only by variant (`:710-758`); `OmoVariant` carries `category` and `label`
  - a prompts loop (`:817-825`)

  There is no timing data for this phase.
- **Proposed solution**:
  - `startup::imports::import_skills_and_providers(state: &AppState)` = `lib.rs:494-607`:
    - default skill repos
    - skills SSOT migration
    - live import + official seed
    - the first-run log line
  - `startup::imports::spawn_codex_history_migrations(db: Arc<Database>)` = `lib.rs:608-669`. It is still a spawned blocking task, and setup calls it **between** the two phases so the order is identical. The integration test does not call it.
  - `startup::imports::import_live_extras(state: &AppState)` = `lib.rs:677-836`:
    - OpenCode/OpenClaw/Hermes live imports.
    - The OMO imports as one loop over `[&omo::STANDARD, &omo::SLIM]`, building each log string from the variant so the text is identical.
    - The MCP imports via `const MCP_IMPORTERS: &[(&str, fn(&AppState) -> Result<usize, AppError>)]` in today's order.
    - The prompts import, keeping **today's explicit app list**.
  - Wrap both phases in one `log::info!("startup imports took {} ms", …)`.
  - Make both phase functions `pub` and re-export them from the crate root so an integration test can call them.
  - `migrate_app_config_dir_from_settings` needs an `AppHandle` and stays in setup right after the phases. If SHELL-07 landed first, it is already gone.
  - Preserve the ordering comments (`lib.rs:552-556`) verbatim.
- **Acceptance criteria**:
  - The setup closure shrinks by ≥300 lines.
  - Step order is identical.
  - The sorted set of `log::` format strings in the moved code is identical before and after, plus the one new timing line. Check with `grep -o 'log::[a-z]*!("[^"]*"' | sort` on the old block versus the new module.
  - Both phases are callable from `src-tauri/tests`.
- **Test plan**: `src-tauri/tests/startup_imports.rs`, using `support.rs` (`ensure_test_home`, `reset_test_fs`, and the shared test mutex pattern of the other integration tests) and `AppState::new(Arc::new(Database::memory()?))`:
  - `startup_imports_on_empty_home_are_ok`: both phases run without panic, and the skill-repo table is non-empty afterwards.
  - `startup_imports_are_idempotent`: run twice; the provider and MCP counts are unchanged.

  Run `cargo test --test startup_imports` and `cargo clippy -- -D warnings`.
- **Risks / compat**: The step order matters, as the comments explain. The moved code contains no platform-gated blocks; keep it that way.
- **Depends on**: SHELL-07 (recommended: it deletes the adjacent `migrate_app_config_dir_from_settings` call)
- **Review notes**:
  - Skeptic 2 rated the original PARTIALLY_CONFIRMED and effectively L: six dependency tickets and about 900 lines. I **narrowed** it to the import phase, which can land early.
  - **Kept** the explicit prompts app list. `AppType::all()` includes `ClaudeDesktop`, whose `prompt_file_path` errors (`prompt_files.rs:13-18`), so deriving the list would add a warning on every first launch.
  - **Split** the codex-history spawn out so the test stays hermetic.
  - Moved the test to `src-tauri/tests`, where `support.rs` can be reused.
  - **Deferred** to later tickets: logging/DB-open extraction (after SHELL-07/08/14), and background-task extraction plus a per-phase `PhaseTimer` (after SHELL-10).
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="sync-13"></a>

### SYNC-13: Batch Claude/Gemini MCP projection into one read-modify-write per file, preserving order and unmanaged entries
- **Type**: perf
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/services/mcp.rs, src-tauri/src/claude_mcp.rs, src-tauri/src/mcp/claude.rs, src-tauri/src/gemini_mcp.rs, src-tauri/src/mcp/gemini.rs, src-tauri/tests/mcp_commands.rs
- **Problem**:
  - `project_servers_to_app` (`services/mcp.rs:225-246`) loops over all servers. Each upsert or removal re-reads,
    re-parses and atomically rewrites the whole live file:
    - Claude: `mcp/claude.rs:118-149` → `claude_mcp::read_mcp_servers_map`/`set_mcp_servers_map`;
    - Gemini: `mcp/gemini.rs:113-144`.
  - A removal rewrites the file even when the id is absent.
  - Callers sit on the provider save and switch paths: `services/provider/mod.rs:2353, 2743` and `live.rs:1224`.
    `~/.claude.json` also holds Claude Code's project history and is written concurrently by Claude Code, so N rewrites
    per switch cost time and widen the lost-update window.
  - Every write goes through a `HashMap` (`claude_mcp.rs:327-339`) before being inserted into a `preserve_order`
    `serde_json::Map`, so the `mcpServers` key order is re-randomized on every write.
  - The per-server rewrite also re-transforms **every** entry in the file, including servers CC Switch does not manage:
    - Gemini `set_mcp_servers_map` (`gemini_mcp.rs:76-166`) recomputes `timeout = max(startup, tool)` with a 60 000 ms
      default. A user-set `timeout` (e.g. 30 000) on any server, managed or not, is overwritten with 60 000 on every
      projection. **This is a pre-existing correctness bug.**
    - Claude on Windows: `wrap_command_for_windows` wraps unmanaged entries too.
    - One non-object entry anywhere aborts the whole write (`claude_mcp.rs:363-369`).
- **Proposed solution**:
  1. Per-entry transforms become pure functions:
     - `claude_mcp::to_live_entry(spec: &Value, is_wsl: bool) -> Result<Value>`: strip the UI fields, apply the Windows
       wrap;
     - `gemini_mcp::to_live_entry(spec: &Value) -> Result<Value>`: `httpUrl`, strip `type`/UI fields, timeout
       conversion.

     Existing behaviour for **managed** entries stays identical.
  2. `claude_mcp::apply_mcp_changes(upserts: &[(String, Value)], removals: &[String]) -> Result<bool>`, and the same for
     `gemini_mcp`:
     1. read the root once (missing file → `{}`, as today);
     2. take `root["mcpServers"]` as a `serde_json::Map`, in place;
     3. for each upsert, compute `to_live_entry` and insert only if different from the existing value (existing keys
        keep their position; new keys are appended);
     4. remove the ids in `removals`;
     5. write **only if** something changed, and return whether a write happened.

     Unmanaged entries are never touched.
  3. `project_servers_to_app` collects upserts and removals for Claude and Gemini and makes one `apply_mcp_changes` call
     per app (respecting `should_sync_claude_mcp`/`should_sync_gemini_mcp`). `sync_single_server_to_*` and
     `remove_server_from_*` become one-element wrappers over the same function, keeping their public signatures
     (they are re-exported from `lib.rs:50-56`).
  4. Codex, OpenCode, Hermes and Grok Build stay on the per-server path (deferred).
  5. Add a `#[cfg(test)]` write counter (`static WRITES: AtomicUsize`) in each module, incremented on actual writes.
- **Acceptance criteria**:
  - `sync_enabled_for_app(Claude)` with 10 servers (5 enabled, 5 disabled) performs exactly 1 write of
    `~/.claude.json`, or 0 if nothing changed.
  - Running it a second time performs 0 writes, and on unix the file's inode and mtime are unchanged.
  - Existing key order in `mcpServers` is preserved, and newly added ids are appended.
  - A Gemini `settings.json` containing an unmanaged server with `"timeout": 30000` keeps 30000 after projection.
  - An unmanaged non-object entry in `mcpServers` no longer makes projection fail.
  - All `tests/mcp_commands.rs` tests pass.
- **Test plan**:
  - Unit tests in `claude_mcp.rs` (`#[serial]`, test home):
    - `apply_changes_preserves_key_order`
    - `apply_changes_noop_does_not_write` (counter, plus inode and mtime on unix)
    - `apply_changes_ignores_unmanaged_non_object_entry`
  - In `gemini_mcp.rs`:
    - `gemini_apply_changes_preserves_unmanaged_timeout`
    - `gemini_apply_changes_converts_managed_entry` (http → `httpUrl`, `startup_timeout_sec` → `timeout`)
  - Integration test in `tests/mcp_commands.rs`: `sync_enabled_for_app_writes_claude_json_once` (pre-create
    `~/.claude/`).
  - Run `cargo test --lib claude_mcp`, `cargo test --lib gemini_mcp` and `cargo test --test mcp_commands`.
- **Risks / compat** (deliberate behaviour changes, to be listed in the changelog):
  - Unmanaged Gemini entries keep their own `timeout` and other fields.
  - Unmanaged Claude entries are no longer `cmd /c`-wrapped on Windows.
  - Non-object unmanaged entries no longer abort projection.
  - Key order becomes stable.
  - Managed entries are byte-identical to today's output.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed the problem and showed that the original "output formatting identical" claim was wrong: the
    current writes re-transform every entry, including the Gemini timeout clobbering (a pre-existing bug), the Windows
    wrap and the non-object abort. Those changes are now stated, and the Linux-testable ones are tested.
  - The no-op skip compares **post-transform** values; otherwise Gemini and Windows would always look changed.
  - "At most one write" is measured with a counter, not an inode.
  - Scope narrowed to Claude and Gemini (JSON). Codex TOML batching is deferred to keep this M.
  - SYNC-07 also edits `services/mcp.rs`, in different functions (`upsert_server`).
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="sync-14"></a>

### SYNC-14: Make `skills.zip` building tolerant of symlinks (logical entry names, ancestor-chain cycle detection)
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/services/webdav_sync/archive.rs
- **Problem**: `zip_dir_recursive` (`webdav_sync/archive.rs:207-293`) names entries after the **canonicalized** target
  (:229-251), not the walked path.
  - A file symlink to a sibling inside the root (`a/LICENSE -> ../b/LICENSE`) emits `b/LICENSE` while walking `a/`, and
    again while walking `b/`. zip 2.4 `start_file` returns `InvalidArchive("Duplicate filename")`, so every upload
    fails. Auto-sync persists `last_error` and emits an error status event, but the user cannot act on it.
  - A dangling symlink: `canonicalize` fails, the code falls back to the raw path (:239), and `File::open` (:279)
    returns `NotFound`, which also aborts the upload.

  Such links mostly come from Unified storage (`~/.agents/skills`, populated by other tools) or from manual edits. The
  app's own GitHub installs materialise links as copies.
  ```rust
  let real_path = match fs::canonicalize(&path) {
      Ok(p) if p.starts_with(root) => p,
      Ok(_) => { /* skip outside */ continue; }
      Err(_) => path.clone(),                               // dangling link -> later open() error
  };
  let rel = real_path.strip_prefix(root).or_else(|_| path.strip_prefix(root))...; // canonical name
  ```
- **Proposed solution**:
  1. Extract `fn zip_dir_to(source: &Path, dest_zip: &Path) -> Result<(), AppError>`. `zip_skills_ssot` resolves the SSOT
     and delegates to it, so the walker can be tested without the SSOT.
  2. Recurse with a **logical** relative prefix (`rel = parent_rel + "/" + name`) and name every entry from it.
  3. For each entry, `canonicalize` it:
     - `Err` (dangling) → `warn!` and skip;
     - outside the canonical root → `warn!` and skip (as today).
  4. Replace the global `visited` set with **ancestor-chain** cycle detection. Keep a `Vec<PathBuf>` of the canonical
     directories on the current recursion path: push on enter, pop on exit. If a directory's canonical path is already
     in the chain, skip it with a `warn!` (a cycle). A directory symlink to a sibling is followed, and its content is
     stored under the link's logical name; the real directory is still archived under its own name.
  5. Keep a `HashSet<String>` of emitted names and skip duplicates (lossy `to_string_lossy` collisions only).
- **Acceptance criteria**:
  - Each of these trees zips successfully:
    - a file symlink to a sibling file;
    - a dangling symlink;
    - `a/link -> ../b` (sorting before `b`);
    - a cycle `b/loop -> ..`.
  - The archive contains `b/…` in full and `a/link/…` as a copy, and no entry under `loop/`.
  - Entries use logical paths.
  - Zipping the same tree twice produces identical bytes.
- **Test plan**:
  - `#[cfg(unix)]` unit tests in `archive.rs`, using `std::os::unix::fs::symlink` on tempdirs:
    - `zip_handles_file_symlink_without_duplicate_error`
    - `zip_skips_dangling_symlink`
    - `zip_keeps_real_dir_when_dir_symlink_sorts_first`
    - `zip_skips_symlink_cycle`
    - `zip_output_is_deterministic`
  - Run `cargo test --lib webdav_sync::archive`.
- **Risks / compat**:
  - Entry names for symlinked content change from the target path to the link path. Restore treats both as plain files.
  - Link and target are both stored, so the archive can grow; this counts toward `MAX_SYNC_ARTIFACT_BYTES`.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed the duplicate and dangling failures against zip 2.4.2. It found a design flaw in the original
    fix: logical names combined with the existing **global** visited set would let `a/link -> ../b`, walked first, mark
    `b` as visited, so the real `b/` is skipped. That skill would then be **missing** from the archive and deleted on
    other devices after restore.
  - Replaced with ancestor-chain detection, plus a test for that ordering.
  - "Fails silently" corrected: an error status is shown.
  - Same file as SYNC-09 (the restore half): land one after the other.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="sync-16"></a>

### SYNC-16: Fix leaked temp dirs and partial skill install/update copies
- **Type**: fix
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/services/skill.rs
- **Problem**:
  - `download_repo` (`services/skill.rs:2200-2235`) converts its tempdir into a permanent directory with `.keep()`
    (:2203). It extracts every branch attempt into the **same** directory, so partial trees from failed branches mix
    with later ones. It leaks the directory in these cases:
    - when every branch fails (:2234);
    - when a 60 s `timeout(...)` drops the future (:653, :903, :1012, :1917);
    - in `fetch_repo_skills` when `scan_dir_recursive(...)?` fails (:1935);
    - in `install`'s `canonicalize` error arm (:683-689);
    - on a copy failure (:700).
  - `install` copies straight into the final SSOT path (`copy_dir_recursive(&canonical_source, &dest)?`, :700). If the
    copy fails, a partial `dest` remains. The next install **skips the download because `dest.exists()`** (:644) and
    registers the partial skill.
  - `update_skill` (:1056-1062) ignores a backup failure, deletes the live dir, and only then copies. A copy failure
    loses the skill:
    ```rust
    let _ = Self::create_uninstall_backup(&skill);     // failure ignored
    if dest.exists() { fs::remove_dir_all(&dest)?; }
    Self::copy_dir_recursive(&source, &dest)?;         // failure here = skill lost
    ```
- **Proposed solution**:
  1. `download_repo` returns `(tempfile::TempDir, String)`. Remove `.keep()`.
     - Each branch attempt extracts into a fresh `tmp.path().join(format!("attempt-{i}"))`, removed on failure. The
       successful attempt's path is returned through the guard, e.g. a small struct
       `DownloadedRepo { _tmp: TempDir, root: PathBuf, branch: String }`.
     - Callers (`install`, `check_updates`, `update_skill`, `fetch_repo_skills`) hold the guard until they are done and
       drop their manual `remove_dir_all(&temp_dir)` calls.
     - Timeouts dropping the future now also drop the guard.
  2. Add `fn stage_and_swap_dir(source: &Path, dest: &Path) -> Result<()>`:
     1. copy `source` into a sibling `.<name>.tmp-<pid>-<nonce>` (on error, remove the temp and return `Err`; `dest` is
        untouched);
     2. if `dest` exists, rename `dest → .<name>.old-<pid>-<nonce>`;
     3. rename `tmp → dest`; on failure, rename `old` back and remove `tmp`;
     4. remove `old`.

     It does **not** require `SKILL.md`. Re-implement `replace_dest_with_copy` (:1682-1720) as
     `validate_sync_source_dir(...)?` followed by `stage_and_swap_dir`, which keeps its current contract.
  3. `install`:
     - replace the direct `copy_dir_recursive(.., &dest)` with `stage_and_swap_dir`;
     - when `dest` exists but is not registered in the DB and contains no `SKILL.md`, treat it as a leftover partial
       install: log it and re-download instead of skipping.
  4. `update_skill`:
     - `create_uninstall_backup(&skill)?`, so the update aborts with the error if the backup fails. `Ok(None)` (nothing
       to back up) is fine.
     - then `stage_and_swap_dir(&source, &dest)`.
- **Acceptance criteria**:
  - `rg '\.keep\(\)' src-tauri/src/services/skill.rs` returns nothing in `download_repo`.
  - A forced copy failure in `stage_and_swap_dir` (a dangling symlink in the source tree makes `fs::copy` fail with
    `NotFound`) leaves an existing `dest` byte-identical, and no `.tmp-*`/`.old-*` sibling remains.
  - The same failure with no pre-existing `dest` leaves no `dest`.
  - A successful swap replaces the content, and no siblings remain.
  - `replace_dest_with_copy` still rejects a source without `SKILL.md` (its existing test passes).
  - Existing `skill_sync` tests pass.
- **Test plan**:
  - Unit tests in `services/skill.rs`. Run as root is fine: they use a dangling symlink, not chmod.
    - `stage_and_swap_keeps_old_dest_on_copy_error`
    - `stage_and_swap_leaves_no_partial_dest_on_copy_error`
    - `stage_and_swap_replaces_content_and_cleans_siblings`
    - `downloaded_repo_tempdir_removed_on_drop` (construct the guard directly; no network)
  - Do **not** hit github.com in tests.
  - Run `cargo test --lib services::skill` and `cargo test --test skill_sync`.
- **Risks / compat**:
  - On a crash, `.<name>.tmp-*`/`.old-*` dirs may remain in the SSOT. They are hidden from sync zips (dot-names) and
    from scans; note them as manual cleanup.
  - The success path is unchanged.
  - The install path still accepts sources without `SKILL.md`.
- **Depends on**: SYNC-04
- **Review notes**:
  - Skeptic 2 confirmed every claim and found two more leak paths (:683, :700), which are now covered by the RAII
    guard. Corrections:
    - `replace_dest_with_copy` is remove-then-rename, not atomic, and requires `SKILL.md`. Routing install through it
      would change install behaviour. A new swap helper (rename old aside, then rename new in, with rollback) is used
      instead, and `replace_dest_with_copy` is rebuilt on top of it.
    - The test plan was fixed: "source missing SKILL.md" tests validation, not copy failure. Tests run as root, so chmod
      injection fails. A dangling symlink is used instead, and global-temp-dir scanning was dropped.
  - Depends on SYNC-04, which rewrites `download_and_extract`.
  - SYNC-03 adds validator calls to `update_skill`. Rebase as needed.
- **Verdict**: ACCEPT_WITH_CHANGES

<a id="sync-17"></a>

### SYNC-17: Keep user-renamed DB backups out of automatic rotation
- **Type**: feature
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/database/backup.rs, src/lib/api/settings.ts, src/components/settings/BackupListSection.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json
- **Problem**:
  - `cleanup_db_backups` (`database/backup.rs:337-367`) counts every `*.db` in `backups/` and deletes the oldest by mtime
    beyond `effective_backup_retain_count()`.
  - `rename_backup` (:602-662) keeps the `.db` extension. A backup the user renamed to label it (e.g. `before-upgrade`)
    is therefore deleted once it becomes the oldest, and it uses up a retention slot meanwhile.
  - Auto-generated names follow `db_backup_%Y%m%d_%H%M%S[_N].db` (:311-319). That is the only producer of `.db` files
    in `backups/`; "Backup Now" uses the same format.
  - No UI text currently promises either behaviour.
- **Proposed solution**:
  1. Build on DATA-01's `cleanup_db_backups(dir, protect)`. Refactor it into
     `fn cleanup_db_backups_with_retain(dir: &Path, retain: usize, protect: &[&Path]) -> Result<(), AppError>`, which is
     pure apart from the filesystem. `cleanup_db_backups` reads `effective_backup_retain_count()` and delegates.
  2. Only files whose names match `^db_backup_\d{8}_\d{6}(_\d+)?\.db$` are counted and rotated. Other `.db` files are
     never deleted automatically.
  3. `BackupEntry` gains `is_auto: bool`, additive. The struct is `rename_all = "camelCase"`, so it serializes as
     `isAuto`. The only frontend type change is an optional `isAuto?: boolean` on `BackupEntry` in `src/lib/api/settings.ts:343`.
  4. `BackupListSection` shows a one-line hint under the retention selector:
     `settings.backupManager.renamedKeptHint` ("Renamed backups are kept permanently and don't count toward
     retention."), in all four locales.
- **Acceptance criteria**:
  - With retain=2, a `keep-me.db` and five auto backups with distinct mtimes: after cleanup, `keep-me.db` and the two
    newest auto backups remain.
  - Paths in `protect` are never deleted.
  - `list_backups` returns `isAuto: false` for `keep-me.db` and `true` for auto names.
  - The hint key exists in all four locales, and `pnpm typecheck` passes.
- **Test plan**:
  - Pure tempdir tests in `backup.rs` (no settings mutation and no `#[serial]` needed):
    - `rotation_ignores_renamed_backups`
    - `rotation_respects_protect_list`
    - `auto_backup_name_pattern_matches_suffixed_names`
  - Run `cargo test --lib database::backup`, `pnpm typecheck` and `pnpm test:unit`.
- **Risks / compat**:
  - Renamed backups now accumulate until the user deletes them; the hint states this.
  - Renaming a file into the auto pattern makes it rotatable again, which is fine.
  - `periodic_backup_if_needed` (:236-268) also looks at renamed files' mtimes. This is harmless, because rename
    preserves mtime.
- **Depends on**: DATA-01
- **Review notes**:
  - Skeptic 2 confirmed the code behaviour but showed that "users rename to protect" is a product assumption: there is
    no UI promise. The ticket was therefore retyped as a **feature** (P3), with an explicit UI hint so the behaviour
    becomes documented.
  - Refactored for a pure `retain`-parameter test.
  - The dependency was retargeted from SYNC-01 (rejected) to **DATA-01**, which introduces the `protect` parameter this
    ticket must extend. Do not add a second rotation function.
- **Verdict**: ACCEPT_WITH_CHANGES

## Follow-ups found during implementation

These items come from notes that implementers and reviewers left while the 24 batches were built and reviewed, and from out-of-scope or uncertain remarks in the post-merge integration audits (see [STATUS.md](STATUS.md)). Each note was checked against the merged code at `83f6c07` by an area triage; notes already resolved by a later batch or an audit fix, duplicates of tickets above, and non-problems were dropped. A second, independent reviewer then re-checked every kept item. Items found from more than one area were merged. Line numbers refer to `83f6c07`.

**45 items** — priorities: P1 1, P2 10, P3 34; types: fix 28, i18n 4, security 3, test 3, perf 2, refactor 2, docs 2, a11y 1.

| ID | Area | Type | Priority | Effort | Title |
|---|---|---|---|---|---|
| [FU-01](#fu-01) | CONFIG | fix | P1 | M | Make the frontend common-config merge, subset check and strip treat arrays like the backend, so opening and saving an opted-in Claude provider no longer drops its own array items |
| [FU-02](#fu-02) | DATA | security | P2 | M | Make the usage-script time limit cover regex backtracking (upgrade rquickjs to >=0.10) |
| [FU-03](#fu-03) | FRONTEND | fix | P2 | S | Save the Claude common-config snippet once on Save; make Cancel discard (match the Codex/Gemini modals) |
| [FU-04](#fu-04) | FRONTEND | fix | P2 | S | MCP form: unwrap a pasted {"mcpServers":{…}} wrapper into id + spec instead of using "mcpServers" as the server id |
| [FU-05](#fu-05) | PROXYCORE | fix | P2 | S | Bind IPv6 proxy listen addresses (parse an IpAddr, then build SocketAddr::new) |
| [FU-06](#fu-06) | PROXYXFORM | fix | P2 | M | Convert a 200 JSON body returned for a streaming Claude request into Anthropic SSE in the Chat→Anthropic and Gemini→Anthropic converters |
| [FU-07](#fu-07) | PROXYXFORM | fix | P2 | S | Codex Chat→Responses stream: ignore placeholder `error` fields, fail on finish_reason "error", parse a final event without its trailing blank line (same placeholder rule for Gemini) |
| [FU-08](#fu-08) | PROXYXFORM | fix | P2 | M | Unquote legacy Gemini env values in the proxy adapter, and make the Gemini .env editor parse and serialize like dotenv |
| [FU-09](#fu-09) | SHELL | fix | P2 | S | Restore the taskbar button (Windows) when the single-instance callback shows the main window, using one shared show_main_window helper |
| [FU-10](#fu-10) | SYNC | fix | P2 | S | Show one readable, localized toast per auto-sync failure episode instead of one per local change |
| [FU-11](#fu-11) | SYNC | fix | P2 | S | Re-check env conflicts after a failed delete, prune the selection, and localize the stale-line error |
| [FU-12](#fu-12) | CONFIG | fix | P3 | S | Accept JSONC/BOM ~/.gemini/settings.json in live read, default import and Gemini MCP sync |
| [FU-13](#fu-13) | CONFIG | fix | P3 | S | Keep MCP headers stored under `http_headers` when exporting HTTP/SSE specs to Codex and Grok Build (fall back on export, normalize to `headers` on save) |
| [FU-14](#fu-14) | CONFIG | fix | P3 | S | Run the Codex bundled-template probe without a console window on Windows and kill its process group on timeout |
| [FU-15](#fu-15) | DATA | fix | P3 | S | Do not re-import pruned history copied into branched/forked Claude sessions (forkedFrom entries) |
| [FU-16](#fu-16) | DATA | i18n | P3 | S | Stop showing Simplified Chinese usage-query errors to Japanese users and to first-run users whose language is not set |
| [FU-17](#fu-17) | DATA | fix | P3 | S | Show the real JS exception text for usage-script errors instead of 'Exception generated by QuickJS' |
| [FU-18](#fu-18) | DATA | test | P3 | S | Make periodic_maintenance_runs_even_when_auto_backup_disabled restore global settings and use a private test home |
| [FU-19](#fu-19) | DEVEX | test | P3 | S | Extend the usedKeys guard to i18n keys held in data (descKey/nameKey/tooltipKey, label/hint maps, error-code maps) |
| [FU-20](#fu-20) | DEVEX | perf | P3 | S | Build only the .app bundle in the macOS release leg (stop building the discarded Tauri DMG) |
| [FU-21](#fu-21) | FRONTEND | i18n | P3 | S | Translate the request log's Source column and guard every template-literal i18n key family |
| [FU-22](#fu-22) | FRONTEND | refactor | P3 | S | Delete the dead is_proxy_running / is_live_takeover_active / get_request_detail IPC surface and its frontend wrappers |
| [FU-23](#fu-23) | FRONTEND | a11y | P3 | S | Make the daily-memory delete control a real keyboard-reachable button outside the row button |
| [FU-24](#fu-24) | FRONTEND | security | P3 | S | Deep-link confirm: show Claude config env keys and values in full instead of truncating them |
| [FU-25](#fu-25) | FRONTEND | fix | P3 | M | Confirm before leaving the Hermes memory view with unsaved MEMORY.md/USER.md drafts |
| [FU-26](#fu-26) | PROXYCORE | security | P3 | S | Cap raw non-streaming 2xx upstream body reads (ProxyResponse::bytes has no size limit) |
| [FU-27](#fu-27) | PROXYCORE | fix | P3 | S | Base the circuit-breaker-reset recovery switch on the effective current provider and pass it as expected_current |
| [FU-28](#fu-28) | PROXYCORE | fix | P3 | S | Stop a stale HalfOpen permit from releasing the next HalfOpen cycle's probe slot (generation-tag the counter) |
| [FU-29](#fu-29) | PROXYCORE | test | P3 | S | Replace the proxy-area copies of test helpers with test_support (TempHome, MockUpstream, install_rustls_provider) |
| [FU-30](#fu-30) | PROXYXFORM | fix | P3 | S | Use the forwarder's Codex base_url resolver for chat-vs-responses, prompt-cache and reasoning routing |
| [FU-31](#fu-31) | PROXYXFORM | fix | P3 | S | Close blocks opened after the first finish_reason before emitting the deferred message_delta (Chat→Anthropic stream) |
| [FU-32](#fu-32) | PROXYXFORM | fix | P3 | M | Move the Codex Chat→Responses inline &lt;think> handling onto InlineThinkSplitter |
| [FU-33](#fu-33) | PROXYXFORM | fix | P3 | S | Flush held-back Read tool arguments when response.completed arrives before the tool's done events (Responses→Anthropic) |
| [FU-34](#fu-34) | PROXYXFORM | fix | P3 | S | Drop non-default temperature/top_p for OpenAI reasoning models on Chat Completions (and Responses) upstreams |
| [FU-35](#fu-35) | SHELL | i18n | P3 | S | Choose the native startup dialogs' language from settings.language or the system locale (as the tray does), and add zh-TW and ja texts |
| [FU-36](#fu-36) | SHELL | fix | P3 | S | Queue deep-link parse errors like import requests so the error toast survives cold start and lightweight mode, and drop the raw URL from the deeplink-error payload |
| [FU-37](#fu-37) | SHELL | fix | P3 | M | Route 'Restart now' through restart_process so the consumed cold-start deep link is not re-executed, and close the Windows-updater replay gap with a one-shot marker file |
| [FU-38](#fu-38) | SHELL | fix | P3 | S | Skip the Linux autostart self-heal in debug builds so `tauri dev` cannot repoint the user's login entry to target/debug |
| [FU-39](#fu-39) | SHELL | perf | P3 | S | Fall back to the npm packument only after an HTTP or body failure, not after a transport timeout (a blackholed registry stalls each About-page tool card for 20-30 s) |
| [FU-40](#fu-40) | SYNC | docs | P3 | S | Add CHANGELOG entries for the auto-upload remote-changed guard and the S3 key and path-validation changes |
| [FU-41](#fu-41) | SYNC | fix | P3 | M | Serialize SkillService SSOT mutations with the shared sync lock |
| [FU-42](#fu-42) | SYNC | fix | P3 | S | Do not fail SQL export when the target file system rejects chmod |
| [FU-43](#fu-43) | SYNC | i18n | P3 | S | Map INVALID_SKILL_DIRECTORY to a localized skills error and guard that every backend skill error code is mapped |
| [FU-44](#fu-44) | SYNC | docs | P3 | S | Fix the deep-link manual's MCP and prompt examples and document the SYNC-07 import rules |
| [FU-45](#fu-45) | SYNC | refactor | P3 | M | Merge the WebDAV and S3 auto-sync workers into one generic worker |

<a id="fu-01"></a>

### FU-01 — Make the frontend common-config merge, subset check and strip treat arrays like the backend, so opening and saving an opted-in Claude provider no longer drops its own array items

- **Area**: CONFIG / FRONTEND (src/utils/providerConfigUtils.ts, src/components/providers/forms/hooks/useCommonConfigSnippet.ts)
- **Type**: fix · **Priority**: P1 · **Effort**: M
- **Related backlog ticket**: FEARCH-13 — FEARCH-13 (test-only) creates the same tests/utils/providerConfigUtils.json.test.ts and leaves out array-valued snippet cases until deepMerge moves to a union (backlog.md:1839-1840). Not a duplicate: this item makes the union change and adds those array cases. Whichever lands second extends the file.

**Evidence**

Checked at 83f6c07.
- src/utils/providerConfigUtils.ts:
  - :13-29 deepMerge replaces every array (comment at :24);
  - :31-49 deepRemove deletes an array only when isSubset matches the whole array;
  - :51-65 isSubset requires equal-length arrays compared by position;
  - :124-128 is the enable path.
- useCommonConfigSnippet.ts:125-158, edit-mode init: hasCommon comes from initialEnabled, which is meta.commonConfigEnabled (ProviderForm.tsx:712-713). When hasCommonConfigSnippet reports the snippet missing (:144), the hook calls updateCommonConfigSnippet(..., true) and pushes the result into the form through onConfigChange, without any user action.
- useCommonConfigSnippet.ts:327-345 re-derives the toggle from the same positional check on every config edit. ProviderForm.tsx:1439-1447 submits that flag as meta.commonConfigEnabled.
- The wiring is Claude-only (ProviderForm.tsx:699-716). These are the only callers.
- EditProviderDialog.tsx:100-110 and :133-136: for the current provider (outside proxy takeover) the dialog uses the live settings, and for other providers it uses the stripped DB value. Both paths fail.
- The backend has used multiset union, exact-first strip and atomic notify/args/command since CONFIG-04 (src-tauri/src/services/provider/live.rs:194-327): ATOMIC_ARRAY_KEYS :199, json_array_contains_subset :227, json_remove_array_items :248, json_deep_merge :282, json_deep_remove :306. The backend's json_is_subset (:205) treats every array, atomic keys included, as a multiset.
- Saving strips the snippet through normalize_provider_common_config_for_storage (live.rs:1049-1079), called at services/provider/mod.rs:2243 (add) and :2298 (update).
- The Rust reference tests are in live.rs:2589-2830: claude_common_config_apply_unions_arrays_and_roundtrips :2663, claude_common_config_strip_prefers_exact_hook_item :2705, common_config_apply_is_idempotent_for_arrays :2799.
- Reproduced by bundling the real module with esbuild and running it in node:
  - Stored {permissions:{allow:["Read"]}} plus snippet {permissions:{allow:["Bash(git status)"]}} merges to allow ["Bash(git status)"].
  - hasCommonConfigSnippet on ["Read","Bash(git status)"] returns false.
  - Disabling on that value returns it unchanged.
- No backlog ticket covers this. backlog.md:305-306 has only an out-of-lane note. FEARCH-13 (backlog.md:1784ff) is test-only: it plans tests/utils/providerConfigUtils.json.test.ts (the file does not exist yet) and says not to pin array replacement because the union is still to come (:1839-1840).

**Problem**

The Claude editor's snippet merge still replaces arrays, while the backend has unioned them since CONFIG-04. Example: the common snippet is {"permissions":{"allow":["Read"]}}, and an opted-in Claude provider has its own permissions.allow ["Bash(ls)"].
- Non-current provider: the DB copy has the snippet stripped and holds ["Bash(ls)"].
- Current provider: the dialog reads live, which holds ["Bash(ls)","Read"]. hasCommonConfigSnippet returns false because the lengths differ.

In both cases, opening Edit auto-merges and the editor shows allow ["Read"]. Any save, even a rename or a save with no edits, submits that array. Backend normalization then strips "Read", so Bash(ls) is gone for good from the DB and from live.

A simple way to hit it: add a provider-only item to a shared array in the editor and save. That works the first time, and the next open-and-save loses the item. This is the same permanent data loss that CONFIG-04 (P1) fixed in the backend, now coming back through the UI.

Related symptoms:
- Adding an item to a snippet array in the editor makes the positional check fail. The toggle silently flips off, and the provider is saved with commonConfigEnabled=false.
- For the current provider loaded from live, the checkbox reports the snippet as not applied.
- Turning the toggle off cannot remove the snippet items from a unioned array.

**Proposal**

Port the CONFIG-04 rules (live.rs:194-327) into providerConfigUtils.ts:
- Add ATOMIC_ARRAY_KEYS = notify/args/command and a stable deep-equal helper.
- deepMerge: for array/array pairs, keep the target order and append each snippet item that has no exactly equal, not-yet-matched target item (multiset dedupe). Atomic keys and scalars take the snippet value.
- isSubset (used by hasCommonConfigSnippet): treat arrays as a multiset, as json_array_contains_subset does: each snippet item must subset-match a distinct target item. Drop the positional comparison. For atomic keys require exact equality. This is stricter than the backend's json_is_subset, which does not special-case atomic keys, but it matches the strip below, so the toggle reports the snippet as applied only when disabling would actually remove it.
- deepRemove: for each snippet item, remove the exactly equal target item first, and fall back to a subset match. Delete the key once the array is empty. Remove atomic keys only on exact equality.

Add table tests in the new tests/utils/providerConfigUtils.json.test.ts. Backlog FEARCH-13 plans the same file, and these tests cover the array cases it deferred. Where practical, share the inputs with the live.rs tests. Also add a hook- or form-level test for the edit-mode init path.

**Acceptance criteria**

- updateCommonConfigSnippet(P,S,true) on stored permissions.allow ["Bash(ls)"] with snippet ["Read"] gives ["Bash(ls)","Read"]. Applying it again adds no duplicates.
- hasCommonConfigSnippet returns true for a config whose array is a superset of the snippet array (allow ["Read","B"] with snippet ["B"]). Adding an extra array item in the editor no longer turns the toggle off.
- Disabling on allow ["Read","B"] with snippet ["B"] gives ["Read"]. A key that only the snippet had is removed entirely.
- When P and S have disjoint array items, updateCommonConfigSnippet(updateCommonConfigSnippet(P,S,true),S,false) == P.
- notify/args/command arrays are replaced as a whole on enable, and removed on disable only when exactly equal.
- For the shared table inputs, the TS results equal the backend json_deep_merge and json_deep_remove results.
- A ProviderForm/hook edit test: an opted-in Claude provider (commonConfigEnabled) stored with ["Bash(ls)"] keeps Bash(ls) in the submitted settingsConfig, and meta.commonConfigEnabled stays true.
- The new table tests are in tests/utils/providerConfigUtils.json.test.ts.
- pnpm typecheck and the unit tests pass.

**Source**

B06 implementer follow-up 1 and review summary (CONFIG-04); B05 impl follow-up 1 and review (CONFIG-04 frontend lane); CONFIG-04 Review notes; backlog.md:305 out-of-lane note (providerConfigUtils deepMerge, not a ticket); FEARCH-13 (backlog) review note. Priority P1: a plain open-and-save permanently loses provider data, the same severity as CONFIG-04. Found by both the CONFIG and FRONTEND triage.

<a id="fu-02"></a>

### FU-02 — Make the usage-script time limit cover regex backtracking (upgrade rquickjs to >=0.10)

- **Area**: DATA
- **Type**: security · **Priority**: P2 · **Effort**: M

**Evidence**

Re-checked at 83f6c07. src-tauri/Cargo.toml:70 (generic) and :101 (windows-aarch64 `bindgen` entry) both pin rquickjs 0.8, and Cargo.lock:4574-4612 locks rquickjs/-core/-macro/-sys 0.8.1. src-tauri/src/usage_script.rs:90-100 (sandboxed_runtime) enforces the deadline only through set_interrupt_handler, and :73-85 (run_js_blocking) awaits spawn_blocking with no outer timeout. Neither services/provider/usage.rs:22 nor its callers add a timeout. In rquickjs-sys-0.8.1/quickjs/libregexp.c the only check inside lre_exec is lre_check_stack_overflow (:1699, defined at :2589). Nothing there polls the interrupt handler. I downloaded rquickjs-sys 0.9.0 and 0.10.0 from crates.io. 0.9.0 has no lre_check_timeout. 0.10.0 has lre_poll_timeout (libregexp.c:2045) at the backtracking points (:2086, :2199, :2265), and its lre_check_timeout (quickjs.c:45728) calls rt->interrupt_handler. The engineer's probe against 0.8.1 is consistent with this: `/(a+)+$/.test('a'.repeat(27)+'b')` ran 13.9 s past a 500 ms deadline, and the time doubles with each extra character. Deep links can import a usage script (deeplink/provider.rs:246-276).

**Problem**

DATA-09 limits JS run time with the QuickJS interrupt handler, but the QuickJS bundled in rquickjs 0.8.1 never checks that handler while it runs a regex. A usage script can be written by the user or imported with a provider through a deep link. If its config or extractor hits catastrophic backtracking (for example `/(a+)+$/` on 40 characters), it runs for hours. It holds a blocking-pool thread and a full CPU core until the app exits. The usage-query command never returns, so the provider footer or the script test button stays in the loading state. A manual refresh can start another stuck thread, because the frontend's refetch cannot cancel the backend task.

**Proposal**

1. Upgrade rquickjs to >=0.10 in both Cargo.toml entries (the generic one and the windows-aarch64 `bindgen` one). Its bundled QuickJS polls the interrupt handler inside lre_exec. 2. Adapt usage_script.rs to any API changes (Runtime::new, set_memory_limit, set_interrupt_handler, Context::full, ctx.eval, json_parse, json_stringify, Error::Exception). Also check the new crate's rust-version against MSRV 1.85. 3. Keep map_js_error's deadline-based mapping, so an interrupted regex reports usage_script.js_timeout. 4. Optional hardening: wrap run_js_blocking in tokio::time::timeout(JS_EXEC_TIMEOUT + 2s) that returns js_timeout. The command then always returns even if some other path cannot be interrupted. This does not free the thread, so step 1 is still required. 5. If the 'show the real JS exception text' item is done too, do it after or together with this upgrade: both edit the same error-mapping code.

**Acceptance criteria**

- New test: run_extractor with an extractor that evaluates `/(a+)+$/.test("a".repeat(40)+"b")` and a 300 ms deadline returns Err with key usage_script.js_timeout within 2 s.
- The same test passes for eval_request_config.
- All existing usage_script tests still pass (infinite loop, memory bomb, js_error_before_deadline_keeps_its_own_key, BOM/charset, body-size limits).
- Cargo.lock contains a single rquickjs version.
- The windows-aarch64 CI build succeeds.

**Source**

B10 review follow-up #1 (DATA-09)

<a id="fu-03"></a>

### FU-03 — Save the Claude common-config snippet once on Save; make Cancel discard (match the Codex/Gemini modals)

- **Area**: FRONTEND
- **Type**: fix · **Priority**: P2 · **Effort**: S
- **Related backlog ticket**: CONFIG-15 — CONFIG-15 serializes set_common_config_snippet under the per-app switch lock and backfills external live edits before it rewrites live. Its Risks name debouncing the Claude editor's per-keystroke saves as an out-of-lane frontend follow-up. This item is that frontend half (draft, then save once; Cancel discards). The two are complementary and independent, not duplicates.

**Evidence**

- src/components/providers/forms/CommonConfigEditor.tsx:333-335: the modal's JsonEditor uses onChange={onCommonConfigSnippetChange}.
- :295 (Cancel) and :298 (Save) both just call onModalClose.
- ProviderForm.tsx:2444-2454 wires these to handleCommonConfigSnippetChange and setIsCommonConfigModalOpen(false).
- useCommonConfigSnippet.ts:240-324: on every valid edit it calls configApi.setCommonConfigSnippet("claude", value) without await (:276-283, and :248 for ""). It also swaps the form config (:286-315).
- Backend src-tauri/src/commands/config.rs:306-353: each call runs migrate_legacy_common_config_usage, writes the DB snippet and runs sync_current_provider_for_app, which rewrites the live ~/.claude/settings.json.
- Contrast: CodexCommonConfigModal.tsx:33,50-64 keeps a draftValue, resets it on open and on close, and persists via an awaited onSave that returns a boolean. GeminiCommonConfigModal works the same way.
- The backlog.md 'Out-of-lane notes' entry (it cites old lines 231-275) is a note, not a ticket. Backlog CONFIG-15 only makes the backend tolerate snippet changes.

**Problem**

In the Claude common-config editor, every keystroke that happens to produce valid JSON (`{}`, `{"env":{}}`, …) is persisted to the DB and pushed into the current provider's live settings.json. Cancel does not cancel: the edits are already saved, and live has already been rewritten.

The IPC calls are fire-and-forget async Tauri commands with no sequence guard; the Codex hook has tomlOpSeqRef. Overlapping calls can therefore finish out of order and leave an intermediate snippet stored. The Codex and Gemini modals already use draft-then-save.

**Proposal**

Give the Claude modal a draft state the same way as CodexCommonConfigModal:
- Reset the draft from `value` when the modal opens.
- JsonEditor edits only the draft.
- Save validates the draft and calls the hook handler once. Make handleCommonConfigSnippetChange async and return a boolean like the Codex/Gemini handlers. Close only on success.
- Cancel, Escape and close reset the draft and make no IPC call.
- Optionally pass isDirty/onSave to FullScreenPanel so the FEUX-15 discard confirm applies.

**Acceptance criteria**

- Typing N characters into the Claude snippet modal makes 0 setCommonConfigSnippet calls.
- Save makes exactly 1 call, with the final text. The provider form's settingsConfig swaps the snippet once.
- Cancel and Escape make 0 calls, and reopening shows the last saved snippet.
- Invalid JSON shows the error, and Save neither closes the modal nor persists.
- Clearing the text and saving still persists "" and turns the toggle off.
- A Claude case is added to tests/components/CommonConfigModalBehavior.test.tsx (today it covers only Codex and Gemini) and fails on the current code.

**Source**

backlog.md 'Out-of-lane notes' (useCommonConfigSnippet saves on every valid keystroke) — CONFIG review; touches FEUX-03 component CommonConfigEditor

<a id="fu-04"></a>

### FU-04 — MCP form: unwrap a pasted {"mcpServers":{…}} wrapper into id + spec instead of using "mcpServers" as the server id

- **Area**: FRONTEND
- **Type**: fix · **Priority**: P2 · **Effort**: S

**Evidence**

- src/utils/formatters.ts:43-57: parseSmartMcpJson unwraps any single-key object whose value is a non-array object.
- McpFormModal.tsx:242-259 validates the unwrapped config and auto-fills formId/formName from result.id.
- McpFormModal.tsx:335-338 saves result.config as the spec.
- useMcpValidation.ts:69-73 returns singleServerObjectRequired only when the validated object itself has mcpServers, which the unwrap already removed.
- The inner {"fetch":{…}} has no type, so neither the inline check nor the pre-save checks (McpFormModal.tsx:348-358) fire.
- Backend validate_server_spec (src-tauri/src/mcp/validation.rs:14-32) treats a spec with no type as stdio and rejects it for missing command.
- errorUtils.ts:79-84 maps that message to mcp.error.commandRequired.
- No tests exist for formatters.ts.

**Problem**

Pasting the format most MCP READMEs show, {"mcpServers":{"fetch":{"command":"uvx",…}}}, goes wrong:
- ID and name auto-fill as "mcpServers".
- No inline error appears.
- Save sends the spec {"fetch":{…}}, and the backend rejects it. The user gets a "command is required" toast even though the pasted config has a command.

With several servers inside mcpServers, the result is the same, and the intended singleServerObjectRequired hint is never shown.

**Proposal**

In parseSmartMcpJson, detect a top-level `mcpServers` object before the generic single-key unwrap:
- Exactly one entry: return {id: thatKey, config: thatValue}.
- Zero, or more than one entry: return a structured flag (or throw a typed error) that the modal maps to mcp.error.singleServerObjectRequired, both inline and at submit.

Keep the existing single-key unwrap for `"fetch": {…}` fragments. Add pure-function tests.

**Acceptance criteria**

- parseSmartMcpJson('{"mcpServers":{"fetch":{"command":"uvx"}}}') returns id "fetch" and config {command:"uvx"}, and the modal auto-fills the ID "fetch".
- With two entries under mcpServers, the modal shows singleServerObjectRequired and upsert is never called.
- '"fetch": {"command":"uvx"}' and '{"fetch":{…}}' behave as before.
- New tests are in tests/utils/formatters.test.ts, plus a paste test in tests/components/McpFormModal.test.tsx.
- Unit tests and typecheck pass.

**Source**

B19 impl follow-up 2 / review (FEUX-03 Review notes); backlog.md 'Follow-ups surfaced by review' item 2 (not ticketed)

<a id="fu-05"></a>

### FU-05 — Bind IPv6 proxy listen addresses (parse an IpAddr, then build SocketAddr::new)

- **Area**: PROXYCORE
- **Type**: fix · **Priority**: P2 · **Effort**: S

**Evidence**

- src-tauri/src/proxy/server.rs:161-164 builds `format!("{}:{}", listen_address, listen_port).parse::<SocketAddr>()`. Rust's SocketAddr parser accepts IPv6 only in brackets (`[::1]:15721`), so `::1:15721`, `:::15721` and `fe80::1:15721` all fail with BindFailed("无效的地址: …"). No other bind site exists; this is the only place the listen address becomes a socket address.
- The UI accepts unbracketed IPv6 and saves it as typed: src/components/proxy/listenAddress.ts:67-71; ProxyPanel.tsx:169-170 (comment: IPv6 is not rewritten). The UI's invalid-address toast even suggests `::1` as an example (ProxyPanel.tsx:161-166).
- The backend update command applies no validation (commands/proxy.rs:106-111 → ProxyService::update_global_config).
- The takeover URL builders already add brackets for IPv6 (services/proxy.rs:1478-1487, claude_desktop_config.rs:1294-1306), so the bind is the only broken step.
- backlog.md:2323-2325 lists this as 'Follow-ups surfaced by review' item 1, with stale line numbers (server.rs:100-103). There is no ticket for it.

**Problem**

A user who saves `::1` or `::` as the listen address passes the UI's validation, which advertises `::1` as valid, but the proxy never starts and reports 'invalid address'. Every takeover that needs the proxy then fails until the user changes the address back to IPv4.

**Proposal**

In server.rs, add `fn listen_socket_addr(address: &str, port: u16) -> Result<SocketAddr, ProxyError>`:
- trim the input and strip at most one pair of surrounding brackets;
- parse `std::net::IpAddr` and return `SocketAddr::new(ip, port)`;
- on a parse failure, return the existing `BindFailed("无效的地址: …")`.
Use it in `ProxyServer::start` in place of the format/parse. Do not change the persisted value or the UI.

**Acceptance criteria**

- Unit tests for `listen_socket_addr`:
  - `("::1",15721)` gives `[::1]:15721`;
  - `"::"` gives `[::]:p`;
  - `"fe80::1"` and `"[::1]"` parse;
  - `"127.0.0.1"` and `"0.0.0.0"` are unchanged;
  - `"not-an-ip"` gives BindFailed.
- A `#[serial]` server test starts ProxyServer with listen_address `::1` and port 0, and `get_status().running` is true. The test returns early, without failing, when `std::net::TcpListener::bind("[::1]:0")` fails on the host.
- Existing server.rs tests pass.

**Source**

B19 impl followup 1 (FEUX-06 Review notes, PROXYCORE lane); backlog.md 'Follow-ups surfaced by review' item 1 (not a ticket)

<a id="fu-06"></a>

### FU-06 — Convert a 200 JSON body returned for a streaming Claude request into Anthropic SSE in the Chat→Anthropic and Gemini→Anthropic converters

- **Area**: PROXYXFORM / PROXYCORE (src-tauri/src/proxy/providers/streaming.rs, streaming_gemini.rs, streaming_responses.rs; the handlers.rs dispatch stays unchanged)
- **Type**: fix · **Priority**: P2 · **Effort**: M
- **Related backlog ticket**: PROXYXFORM-14 — PROXYXFORM-14 plans the same `message_json_to_events(&Value) -> Vec<Bytes>`, moved out of responses_json_to_anthropic_sse into a new anthropic_sse module, and its review notes name this JSON-body fallback as the follow-up it enables. Not a duplicate: 14 is a refactor with no behaviour change. This item extracts the helper under the same name first, so 14 can move it unchanged. If 14 lands first, call anthropic_sse::message_json_to_events instead. 14 must land after every change to these three converters, this one included.

**Evidence**

Checked at 83f6c07.
- handlers.rs:1825-1832 `should_use_claude_transform_streaming` returns `requested_streaming || upstream_is_sse || …`. handlers.rs:422-433 uses it and never checks the response Content-Type. So every request that asked for streaming goes to a converter at handlers.rs:436-451 (create_anthropic_sse_stream / create_anthropic_sse_stream_from_gemini), whatever the upstream sends.
- Chat: create_anthropic_sse_stream (streaming.rs:885ff) appends "\n\n" at EOF (:905-907). handle_sse_block (:185-210) acts only on `data:` lines, so a bare JSON body, single-line or pretty-printed, produces no chunk. handle_eof (:295-341) then finds no message_start, is_text_only_truncation (:349) is false, and it emits error{stream_truncated}.
- Gemini: the block loop skips blocks with no `data:` line (streaming_gemini.rs:355-372), and EOF emits stream_truncated (:541-547). The forwarder adds alt=sse (forwarder.rs:2994-3003), so the Gemini case needs a relay that drops or ignores that query.
- Only the Responses converter handles this case. streaming_responses.rs:395-425 holds a body whose first byte after whitespace/BOM is `{` or `[` until EOF, then replays it through responses_json_to_anthropic_sse (:66-201). Its tests are at :1990 and :2006. streaming.rs and streaming_gemini.rs have no JSON-body test.
- The forwarder validates 2xx JSON bodies only for the openai_responses and Codex paths (forwarder.rs:2119-2134), not for Chat or Gemini.
- The non-stream Chat transform transform::openai_to_anthropic (providers/transform.rs:848-852) fails with 'No choices in response' on `{"error":…}`. Only the Chat streaming converter recognises a reportable top-level error, through detect_chat_stream_error (streaming.rs:101-142) and codex_chat_common::chat_error_is_reportable (:210).
- The Anthropic→Codex gateway already keeps explicit JSON out of its streaming converter (handlers.rs:1266, `is_stream && !response.is_json()`). The Codex Chat→Responses handler (handlers.rs:1033, `if is_stream || response.is_sse()`) has the same gap as this item.
- PROXYXFORM-14's shared anthropic_sse module is still a backlog ticket. No `message_json_to_events` exists at 83f6c07.
- backlog.md 'Deferred items (not ticketed here)' (:3026-3029) lists this as the 'Chat JSON-body fallback'. It calls a Content-Type check in handlers.rs::should_use_claude_transform_streaming the preferred fix (PROXYCORE lane), and a converter-level call once PROXYXFORM-14 lands the alternative. It is a note, not a ticket. PROXYXFORM-14's review notes name the same fallback as its follow-up.

**Problem**

Some OpenAI-compatible relays ignore stream:true, and some Gemini relays drop alt=sse. Both answer a streaming Claude Code request (Claude Code always streams) with one complete `200 application/json` body. The upstream call succeeded and was billed, but the client gets only `error{type:"stream_truncated"}`. Before B03/B04 it got an empty stream. The status is 2xx, so no failover happens, and every request to that provider fails.

A 2xx JSON error envelope (`{"error":{...}}`) is also reported as stream_truncated instead of the upstream's own message. The Responses path already handles the same upstream behaviour.

**Proposal**

Fix this inside the converters, the way the Responses converter already does. This deliberately takes the backlog note's alternative rather than its preferred handlers.rs Content-Type check: sniffing the body also covers relays that send JSON with a missing or wrong Content-Type, which a Content-Type check would leave on the live streaming path (as the Codex gateway does, handlers.rs:1262-1266), and it does not have to wait for PROXYXFORM-14. Do not also add the handlers.rs check: there must be one implementation only.
- Detection: in create_anthropic_sse_stream and create_anthropic_sse_stream_from_gemini, copy the streaming_responses.rs:395-425 check. While no SSE block has been handled yet, if the first byte after whitespace/BOM is `{` or `[`, keep buffering until the EOF sentinel, then parse the whole body. SSE bodies, with or without a Content-Type, keep the existing path.
- Replay helper: move the message-to-events half of responses_json_to_anthropic_sse (streaming_responses.rs:66-201) into a pub(crate) `message_json_to_events(&Value) -> Vec<Bytes>`. That is the name backlog PROXYXFORM-14 plans, so that ticket can later move it into anthropic_sse unchanged. All three converters use the helper.
- Chat: if the body has a top-level `error` that chat_error_is_reportable accepts, emit exactly one Anthropic error event, taking its type and message from detect_chat_stream_error. Otherwise run transform::openai_to_anthropic(body) and replay the result with message_json_to_events.
- Gemini: re-frame the GenerateContentResponse object as `data: <compact json>\n\n` and run it through the existing block loop. For a JSON array (streamGenerateContent without alt=sse), do the same for each element in order. This keeps the error-chunk handling (extract_gemini_stream_error, gemini_error_type, gemini_error_message), shadow-store recording and tool-schema hints exactly as for an SSE stream.
- Unparseable JSON becomes one error event of type api_error.
- Usage logging needs no change: the existing usage collector reads the converted SSE.
- Out of scope: the Codex Chat→Responses handler (handlers.rs:1033) has the same gap.

**Acceptance criteria**

- A stream:true Claude request to an openai_chat MockUpstream that returns `200 application/json` with text 'hi' and usage gets a `text/event-stream` response that:
  - emits message_start, a text block with 'hi', message_delta with stop_reason end_turn and the mapped usage, then message_stop;
  - passes `assert_anthropic_sse_contract`;
  - has no error event.
  A usage row with the upstream token counts is written.
- The same Chat JSON, pretty-printed with blank lines and split across chunks, converts the same way.
- A Chat JSON with tool_calls gives a tool_use block whose input parses, and stop_reason tool_use.
- A 2xx JSON body `{"error":{"message":"quota","code":429}}` gives exactly one error event, of type rate_limit_error, that carries the upstream message, not stream_truncated.
- The Gemini converter fed a GenerateContentResponse object, or a JSON array of two chunks, emits the same blocks as the equivalent SSE stream and records exactly one shadow turn.
- Unparseable JSON gives one api_error event. An empty body still gives stream_truncated.
- An SSE body sent without a Content-Type behaves exactly as today.
- All existing handlers, streaming, streaming_gemini and streaming_responses tests pass unchanged.

**Source**

B03 impl followup 5 (deferred by the PROXYXFORM-01 review, note (e)); B04 impl followup 3 (gemini_native); backlog.md 'Deferred items (not ticketed here)' (Chat JSON-body fallback); backlog PROXYXFORM-14 follow-up note. Found by both the PROXYCORE triage (handlers.rs variant) and the PROXYXFORM triage (converter variant).

<a id="fu-07"></a>

### FU-07 — Codex Chat→Responses stream: ignore placeholder `error` fields, fail on finish_reason "error", parse a final event without its trailing blank line (same placeholder rule for Gemini)

- **Area**: PROXYXFORM (src-tauri/src/proxy/providers/streaming_codex_chat.rs, streaming_gemini.rs)
- **Type**: fix · **Priority**: P2 · **Effort**: S

**Evidence**

Checked at 83f6c07.
- streaming_codex_chat.rs:777 checks `event_name == "error" || chunk.get("error").is_some()`. That is true for `"error": null`, `{}` and `false`. extract_chat_sse_error (:824-843) then falls back to `error.to_string()`, which gives the message "null" or "{}".
- The Claude Chat stream (streaming.rs:101-142, detect_chat_stream_error) and the non-stream aggregator (handlers.rs:1994-1998, error_event_message) both use codex_chat_common::chat_error_is_reportable (:210-232). The comment at handlers.rs:2104-2108 explains why: some OpenAI-compatible gateways attach null/{}/false placeholders to every chunk.
- Audit fix 3fa40a5 explicitly left the Codex sibling unchanged (audits_raw: 'The optional Codex sibling ... was left unchanged because it predates this work').
- finish_reason is stored as-is (:168-170), and response_status_from_finish_reason (transform_codex_chat.rs:1757-1762) maps anything other than "length", including "error", to completed.
- The read loop (:739-802) has no EOF sentinel, so a final `data:` block without a trailing blank line stays in `buffer`. The EOF decision (:804-818) then ends as length/incomplete or as stream_truncated. streaming.rs:893-913, streaming_gemini.rs:340-357 and streaming_responses.rs:375-385 already chain a sentinel.
- After [DONE] the loop just `continue`s and keeps feeding later chunks to handle_chat_chunk.
- streaming_gemini.rs:96-98 (extract_gemini_stream_error) treats any non-null `error` as fatal.

**Problem**

Take a Codex openai_chat provider behind a gateway that attaches `"error": null` or `{}` to every chunk. Every streaming request fails at the first chunk with response.failed "null", while the same gateway works on the Claude Chat stream and on the non-stream path. Relaxing only the error check would be wrong on its own: OpenRouter's `finish_reason:"error"` with a placeholder error would then be reported as completed. A relay that closes without the final blank line loses the last delta and its finish_reason, so a complete answer is reported as incomplete (max_output_tokens). The Gemini→Anthropic stream also ends with api_error on a placeholder `error`. That part rests on the B04 review's observation, not on a reported gateway.

**Proposal**

(1) In create_responses_sse_stream_from_chat_with_context, fail the stream only on `event: error`, on `chunk.get("error").is_some_and(chat_error_is_reportable)`, or on `choices[0].finish_reason == "error"`. Take the message from chat_error_text. When there is none, use "Upstream stream finished with finish_reason \"error\"" or compact JSON, as detect_chat_stream_error does. Keep the existing type/code extraction.
(2) Chain the `(Ok(Bytes::new()), true)` sentinel as streaming.rs:893-913 does. At the sentinel, append "\n\n" to a non-empty buffer before draining it. After [DONE] or a failure, stop processing input.
(3) In streaming_gemini.rs extract_gemini_stream_error, treat an error as fatal only when it is a non-empty string, or an object with a non-empty message or status, or a non-zero code (a Gemini version of chat_error_is_reportable).

**Acceptance criteria**

- A Codex stream whose every chunk carries `"error":null`, `{}`, `false` or `{"message":""}` completes with its text and status completed.
- `{"error":{"code":429}}` and an `event: error` block still emit response.failed.
- `finish_reason:"error"` together with `"error":{}` emits response.failed and no response.completed.
- A final `data: {..."finish_reason":"stop"}` without a trailing blank line is processed: its text is included and the status is completed, not incomplete.
- Chunks after [DONE] produce no events.
- Gemini chunks carrying `"error":{}` give normal output, and `{"error":{"code":429,"message":"x","status":"RESOURCE_EXHAUSTED"}}` still emits rate_limit_error.
- Existing streaming_codex_chat and streaming_gemini tests pass unchanged.

**Source**

AUDIT XFORM fix note 3fa40a5 and verify:XFORM:1 item 5 (Codex sibling streaming_codex_chat.rs:777 left unchanged); B04 review summary ('non-null but empty error value ... would end the stream'); EOF parity with audit fix 056f54a

<a id="fu-08"></a>

### FU-08 — Unquote legacy Gemini env values in the proxy adapter, and make the Gemini .env editor parse and serialize like dotenv

- **Area**: PROXYXFORM + CONFIG/FRONTEND (src-tauri/src/proxy/providers/gemini.rs; src/components/providers/forms/hooks/useGeminiConfigState.ts, useGeminiCommonConfig.ts; new src/utils/dotenv.ts)
- **Type**: fix · **Priority**: P2 · **Effort**: M

**Evidence**

Checked at 83f6c07.
Backend (proxy):
- src-tauri/src/proxy/providers/gemini.rs:124-148 extract_key_raw only trims env.GEMINI_API_KEY and the top-level apiKey/api_key fallback.
- :165-170 extract_base_url uses env.GOOGLE_GEMINI_BASE_URL as stored and only trims a trailing '/'.
- provider_type (:49-60) checks the raw key from extract_key_raw for `ya29.` or `{`.
- No other proxy code normalizes these values.
- gemini_config.rs:42 unquote_legacy_env_value strips one pair of matching quotes. It is applied only in provider.rs:172-179, services/provider/mod.rs:3834-3852 and the .env parser/serializer (gemini_config.rs:72, :96-115). CONFIG-13 introduced it so that quoted DB values keep working, but its Files list did not include the proxy adapter.
- No DB migration unquotes old rows. sync_live_to_provider (services/proxy.rs:1134-1183) writes back only the current provider's GEMINI_API_KEY, not the base URL, and only when takeover starts.
Frontend (editor):
- useGeminiConfigState.ts:57-74 envStringToObj splits at the first '=' and trims. It keeps wrapping quotes, keeps `export ` in the key and keeps ` # comment` tails in the value.
- ProviderForm.tsx:992 uses envStringToObj on submit, and useGeminiCommonConfig.ts uses it too (:259, :313, :349, :390, :424).
- useGeminiConfigState.ts:26-55 envObjToString writes `${key}=${value}` raw, so a value that contains a newline does not round-trip.
- The backend parser follows dotenv since CONFIG-13: gemini_config.rs:60 parse_env_file, with table tests parse_env_file_dotenv_cases at :547.
- serialize_env_value (:96-115) single-quotes any value that contains '#'. So `GEMINI_API_KEY=sk-1 # prod` typed in the editor is stored as `sk-1 # prod` and written to live .env as `'sk-1 # prod'`, which dotenv reads verbatim. Before CONFIG-13, dotenv cut the raw value at '#'.
- getApiKeyFromConfig (providerConfigUtils.ts:176-179) shows the stored value in the API-key field.
- backlog.md:312-313 has only an out-of-lane note for the frontend parser. No ticket covers either part.

**Problem**

Quoted Gemini env values reach the DB in two ways:
- A key typed in the Gemini env editor as `GEMINI_API_KEY="AIza…"` is stored with its quotes.
- Rows imported before CONFIG-13 keep their quotes.

Live (.env) mode works because the .env writer unquotes, but the takeover proxy does not unquote:
- A quoted `"AIza…"` key is sent as `x-goog-api-key: "AIza…"`, and the upstream rejects it with 401.
- A quoted `"ya29.…"` token is not detected as OAuth and is sent as an API key.
- A quoted base URL builds `"https://…"/v1beta/...`, so the request fails.

This hits failover to a non-current Gemini provider, any base URL during takeover, and the current provider after an edit during takeover. CONFIG-13 promised that legacy quoted DB values keep working, but the proxy was left out.

The editor parser causes further errors:
- `export GEMINI_API_KEY=…` is stored under the key `export GEMINI_API_KEY`, so neither the proxy nor the API-key field finds a key.
- The API-key field shows the quotes.
- A value with an inline comment, such as `GEMINI_MODEL=x # note`, is stored with the comment and written to .env as `'x # note'`. Gemini CLI then reads the comment as part of the value, so even plain Gemini CLI auth fails when the comment is on the key.

**Proposal**

(1) Backend: in GeminiAdapter::extract_key_raw and extract_base_url, apply crate::gemini_config::unquote_legacy_env_value to env.GEMINI_API_KEY and env.GOOGLE_GEMINI_BASE_URL, then trim. Do this before the ya29./JSON detection and before the trailing-'/' trim. The top-level apiKey/api_key/base_url/baseURL fallbacks do not come from .env text, so unquoting them as well is optional. The same quoting issue in deeplink/provider.rs and in the terminal env (commands/misc) is out of scope.
(2) Frontend: add pure `parseDotenv` and `serializeDotenv` helpers in src/utils/dotenv.ts that mirror gemini_config.rs:
- an optional `export ` prefix;
- keys matching [A-Za-z0-9_.-]+;
- a leading BOM ignored;
- '…', "…" (expanding only \n and \r) and `…` values;
- unquoted values cut at the first # and trimmed.
The serializer quotes only when needed, with the same quote choice as serialize_env_value. Use the helpers in envStringToObj and envObjToString (useGeminiConfigState), so useGeminiCommonConfig gets them too. Reuse the Rust parse_env_file_dotenv_cases as table fixtures.

**Acceptance criteria**

Backend (gemini.rs tests):
- env GEMINI_API_KEY `"AIza-k"` gives x-goog-api-key `AIza-k`, and `"sk-1"` gives auth key `sk-1`.
- `'ya29.t'` gives AuthStrategy::GoogleOAuth with `Authorization: Bearer ya29.t`.
- GOOGLE_GEMINI_BASE_URL `"https://g.example/"` gives `https://g.example`, and `'https://x'` gives `https://x`.
- Unquoted values are unchanged, and the existing gemini.rs tests pass.
Frontend:
- envStringToObj returns:
  - sk-1 for 'GEMINI_API_KEY="sk-1"';
  - K=v for 'export K=v';
  - abc for 'K=abc # c';
  - a # b for "K='a # b'";
  - {GEMINI_API_KEY:"sk-1", K:"a b"} for 'export GEMINI_API_KEY="sk-1" # c\nK=\'a b\''.
  Dotted and dashed keys are kept.
- The TS parser matches every case of the Rust parse_env_file_dotenv_cases.
- parse(serialize(m)) == m for values with spaces, #, quotes and newlines.
- Submitting the Gemini form with a quoted key, or with `KEY=v # c`, stores the unquoted, comment-free value in settingsConfig.env.
- The API-key field shows sk-1 after the quoted line is pasted.
- The new tests are in tests/utils/dotenv.test.ts.

**Source**

B06 implementer follow-ups 2 and 3 and review summary (CONFIG-13 proxy lane; CONFIG-13 Proposed solution step 3); B05 impl follow-up 2 / review (CONFIG-13 frontend lane); B16 impl follow-up 7 (FEARCH-02 notes: envStringToObj left unchanged); CONFIG-13 Review notes; backlog.md:312 out-of-lane note (not a ticket). The terminal part was removed earlier (see dropped). Found by the PROXYXFORM, CONFIG and FRONTEND triage.

<a id="fu-09"></a>

### FU-09 — Restore the taskbar button (Windows) when the single-instance callback shows the main window, using one shared show_main_window helper

- **Area**: SHELL
- **Type**: fix · **Priority**: P2 · **Effort**: S

**Evidence**

At 83f6c07, src-tauri/src/lib.rs:254-263: the single-instance callback runs only unminimize/show/set_focus (plus the Linux nudge). It never calls set_skip_taskbar(false) on Windows or apply_tray_policy(app, true) on macOS. The window gets skip_taskbar(true) / Accessory policy from close-to-tray (lib.rs:285-295) and from silent startup (lib.rs:1206-1212). minimize_to_tray_on_close defaults to true (settings.rs:537-549), so this is the default Windows flow. The full restore sequence is already copied in four places: handle_deeplink_url (lib.rs:156-176, B11 review fix 0dc287f), tray ShowMain (tray.rs:896-913) and both window paths of lightweight::exit_lightweight_mode (lightweight.rs:36-55, 71-90). A fifth, partial copy is the macOS RunEvent::Reopen handler (lib.rs:1650-1656). Deep links that reach a running Windows/Linux instance arrive through this callback with focus_main_window=false (lib.rs:242-247), so the callback's show block is the only one that runs for them.

**Problem**

On Windows, with the default close-to-tray setting (or silent startup), a user who closed the window and then starts CC Switch again from the Start menu, a desktop shortcut or a ccswitch:// link gets the window back with no taskbar button. If they minimize it, the tray is the only way back. The deep-link import dialog opens in that same window. macOS is affected much less: a normal Finder/Dock relaunch of a running app sends Reopen, which already restores the Dock icon. The gap there shows up only when a second process starts directly (`open -n`, or the binary run from a terminal). The B11 reviewer fixed the same gap in handle_deeplink_url and left this one open.

**Proposal**

Add `pub(crate) fn show_main_window(app: &tauri::AppHandle) -> bool` in tray.rs, next to apply_tray_policy. It runs, in order: Windows set_skip_taskbar(false), unminimize, show, set_focus, Linux linux_fix::nudge_main_window, macOS apply_tray_policy(app, true). It returns whether the main window existed. Call it from the single-instance callback, from the focus block of handle_deeplink_url, from tray ShowMain (keep its lightweight fallback), from both window-present paths of exit_lightweight_mode, and from the macOS Reopen handler (keep its lightweight fallback). Keep the existing log lines.

**Acceptance criteria**

`grep -rn "set_skip_taskbar(false)" src-tauri/src` matches only show_main_window. The single-instance callback, handle_deeplink_url, tray ShowMain, exit_lightweight_mode and the macOS Reopen handler all call show_main_window. Manual check on Windows: close to tray, start the exe again, and the window has a taskbar button. `cargo clippy -- -D warnings` passes on Linux, and the macOS and Windows CI jobs are green.

**Source**

B11 review summary ('The single-instance callback's own show-window block has the same taskbar/Dock gap'), which SHELL-01's fix 0dc287f left out. Re-verified at 83f6c07.

<a id="fu-10"></a>

### FU-10 — Show one readable, localized toast per auto-sync failure episode instead of one per local change

- **Area**: SYNC / FRONTEND (src/App.tsx, new src/hooks/useAutoSyncStatusToasts.ts, src-tauri/src/services/{webdav,s3}_auto_sync.rs, services/sync_protocol.rs, error.rs, locales)
- **Type**: fix · **Priority**: P2 · **Effort**: S
- **Related backlog ticket**: FEARCH-18 — FEARCH-18 moves the webdav/s3 sync-status listeners from App.tsx, unchanged, into a new useAppEventBridges hook. Not a duplicate. If FEARCH-18 lands first, put the toast dedupe there instead of in a separate hook.

**Evidence**

Checked at 83f6c07.
- src/App.tsx:411-441: the `webdav-sync-status-updated` and `s3-sync-status-updated` listeners call toast.error(t("settings.*.autoSyncFailedToast", {error})) for every source:"auto", status:"error" event. There is no toast id and no dedupe. The Toaster's default duration is 2000 ms (src/components/ui/sonner.tsx:17).
- services/webdav_auto_sync.rs:106-147 and s3_auto_sync.rs:106-147 are identical apart from the module alias. Every change to a tracked table runs upload_auto after a 1 s debounce (AUTO_SYNC_DEBOUNCE_MS, :15) and emits "error" with err.to_string() (:144). The tracked tables (should_trigger_for_table, :43-56) are providers, provider_endpoints, mcp_servers, prompts, skills, skill_repos, settings and proxy_config.
- emit_auto_sync_status_updated (:88-104) sends only source, status and error, with no code.
- The sync status is saved to settings.json, not the DB, so there is no feedback loop. The toasts come from the user's own edits.
- sync_protocol.rs:259-278: decide_upload returns RemoteChanged whenever the remote manifest hash differs from status.last_remote_manifest_hash. Only a manual download or upload records a new hash (commands/webdav_sync.rs:125, commands/s3_sync.rs:117).
- sync_protocol.rs:305-315: remote_changed_error is an AppError::Localized with key sync.remote_changed. error.rs:49 displays it as "{zh} ({en})", so every toast carries both full paragraphs.

**Problem**

Take two devices with auto-sync on. Once device B uploads, device A's auto-upload is correctly blocked (SYNC-08). But on device A, every later provider switch, every provider, MCP, prompt or skill edit, and every settings change shows another red 'Auto sync failed: &lt;zh text> (&lt;en text>)' toast. This continues until the user runs a manual download or upload. Each toast lasts 2 s, too short to read the long bilingual message, so the user never gets a readable explanation of what to do.

A device that turns on auto-sync against an existing remote is in the same state (SYNC-08 Risks). Other repeating failures, such as the network being down, also add one toast per edit. For multi-device users this is the normal state, not an edge case.

**Proposal**

1. Backend: add `errorCode` to the auto status payload in both workers' emit_auto_sync_status_updated. Take it from a new `AppError::localized_key(&self) -> Option<&'static str>`. Build the payload in a pure function so it can be unit-tested. Make this change before or together with the auto-sync worker merge item, so the emit code changes only once.
2. Frontend: move the auto-error handling of the two listeners into a small hook, for example src/hooks/useAutoSyncStatusToasts.ts. If backlog FEARCH-18 lands first, put it in its useAppEventBridges instead.
- Use a stable toast id per transport (`webdav-auto-sync-error`, `s3-auto-sync-error`), so a repeat replaces the visible toast.
- Remember the last error shown per transport: the errorCode, or the error text when there is no code. Do not show the same error again until a status:"success" event, or a manual sync status update, resets it.
- Show the first toast of an episode with a longer duration and a close button.
3. For sync.remote_changed, show new locale keys settings.webdavSync.remoteChangedToast and settings.s3Sync.remoteChangedToast in en/zh/zh-TW/ja. The text tells the user to download first, or to upload manually to overwrite the remote. Add an action that opens the cloud-sync settings.

**Acceptance criteria**

- Hook test (or tests/integration/App.test.tsx): three consecutive auto error events with the same errorCode or message produce exactly one toast.error call, or each call uses the same id.
- An auto success event followed by the same error shows the toast again.
- A different error code or message while blocked is shown again under the same toast id.
- WebDAV and S3 both behave this way.
- The remote-changed text comes from the new locale key, which exists in en/zh/zh-TW/ja. The localeParity and usedKeys tests pass.
- Rust unit test: the payload built for remote_changed_error(..) contains "errorCode":"sync.remote_changed".
- pnpm typecheck, pnpm test:unit and cargo test --lib auto_sync pass.

**Source**

B14 impl follow-up 2 and B14 review summary (SYNC-08 UX); SYNC-08 Risks/compat ('blocked until the user runs a manual download or upload'). Found by both the SYNC and FRONTEND triage.

<a id="fu-11"></a>

### FU-11 — Re-check env conflicts after a failed delete, prune the selection, and localize the stale-line error

- **Area**: SYNC / FRONTEND (src/components/env/EnvWarningBanner.tsx, src/App.tsx, src-tauri/src/services/env_manager.rs, locales)
- **Type**: fix · **Priority**: P2 · **Effort**: S
- **Related backlog ticket**: FEARCH-18 — FEARCH-18 moves the startup and app-switch env-conflict checks from App.tsx into useStartupNotices. Not a duplicate. This item's refresh-after-failed-delete callback, and its optional replace-on-app-switch change, must follow those checks wherever they live.

**Evidence**

Checked at 83f6c07.
- src/components/env/EnvWarningBanner.tsx:85-93: onDeleted, which re-checks, runs only on success. The catch branch only toasts String(error) and keeps the same conflicts and selection. The banner has no re-check control.
- src/App.tsx:1151-1166: the re-check that replaces envConflicts exists only in onDeleted. The only other checkAllEnvConflicts call is the startup check (App.tsx:504).
- The app-switch check (App.tsx:571-599) only appends conflicts whose `varName:sourcePath` key is new. sourcePath includes the line number (env_checker.rs:198 `path:line`), so a moved entry is added again and the stale one is never dropped.
- src-tauri/src/services/env_manager.rs:97-133: plan_file_deletions validates every selected line before any write. Since AUDIT-SYNC f8bf4b1 the lines are grouped by canonical path.
- remove_lines (:169ff) fails the whole call with Chinese-only errors: "第 N 行不存在，文件已被修改" (:177) and "第 N 行已发生变化，不再是 X 的赋值" (:184). The wrapper at :128 appends "（path），请重新检测环境变量后再试".

**Problem**

A common reaction to the env-conflict banner is to edit ~/.zshrc by hand. If that shifts line numbers after detection, every delete that includes a stale entry fails, and no file is changed. The banner keeps the stale entry, with its old line number and raw_line, for the rest of the session, so every retry fails the same way until the app restarts.

The error is in Chinese only and tells the user to re-run the check, but nothing in the UI can re-run it. SYNC-06's Risks assume that 'the user re-runs the check', which the UI does not allow.

**Proposal**

1. Pass an onRefresh callback to EnvWarningBanner, or reuse onDeleted, and call it in the catch branch too, so App re-runs checkAllEnvConflicts() and replaces envConflicts. Prune selectedConflicts to the keys that still exist, or clear it.
2. Give the two stale-line errors in remove_lines a stable marker: either a JSON {code:"ENV_CONFLICT_STALE",context:{path,line}} (the same pattern as skill errors) or a recognisable prefix. The banner maps the marker to a new env.error.staleConflict key in all four locales ("The shell file changed since the last check; the list has been refreshed."). Other errors keep their text.
3. Optional: make the app-switch check replace the entries of the app it checked instead of appending. Coordinate with backlog FEARCH-18, which moves the env-conflict checks into useStartupNotices.

**Acceptance criteria**

- New tests/components/EnvWarningBanner.test.tsx. deleteEnvVars rejects once, and checkAllEnvConflicts then returns a changed list:
  - the refresh callback runs once;
  - the refreshed list is shown after the error toast;
  - the selection holds no keys that have disappeared;
  - a second delete that uses the refreshed entries succeeds.
  The success path is unchanged.
- For a stale-line error, the English toast description is the env.error.staleConflict text and contains no Chinese.
- Rust: the mismatch errors from remove_lines carry the marker. The existing remove_lines_rejects_changed_line test still passes, and the file stays byte-identical.
- Locale parity, pnpm typecheck and cargo test --lib env_ pass.

**Source**

B23 impl follow-up 2 and B23 review summary (Chinese-only env_manager errors; re-run the check after a failed delete; SYNC-06 env backups / env_manager error path); SYNC-06 Risks/compat. Found by both the SYNC and FRONTEND triage.

<a id="fu-12"></a>

### FU-12 — Accept JSONC/BOM ~/.gemini/settings.json in live read, default import and Gemini MCP sync

- **Area**: CONFIG (services/provider/live.rs, gemini_mcp.rs, gemini_config.rs)
- **Type**: fix · **Priority**: P3 · **Effort**: S
- **Related backlog ticket**: SYNC-13 — SYNC-13 replaces gemini_mcp's per-server read_mcp_servers_map/set_mcp_servers_map round trips with one apply_mcp_changes read-modify-write per file. Not a duplicate. Whichever lands second must keep the JSONC/BOM-tolerant read, and the backup before rewriting a commented settings.json, in the new path.

**Evidence**

Checked at 83f6c07:
- services/provider/live.rs:1553-1559 (read_live_settings, Gemini) and :1695-1701 (import_default_config) use the strict read_json_file (config.rs:246-254: plain serde_json, no BOM or JSON5 handling).
- gemini_mcp.rs:14-21: read_json_value is strict and serves both read_mcp_servers_map (:44) and the set_mcp_servers_map read-modify-write (:81).
- Effects:
  - services/provider/mod.rs:2780 skips the switch-away backfill without a word (`if let Ok(live_config) = read_live_settings(..)`).
  - lib.rs:592-595 logs a failed startup import only at debug level.
  - lib.rs:1812-1817 skips snippet auto-extract on Err.
  - write_gemini_env_atomic (gemini_config.rs:154-177) keeps no .env backup.
- For contrast, gemini_config.rs:285-330 read_gemini_settings_value already handles BOM, empty files and JSON5, and backs the file up. The switch writer uses it (live.rs:1823), so the strict-reader failures last until the first Gemini switch rewrites the file, and come back whenever the user adds comments again.
- CONFIG-01 Review notes put gemini_mcp out of scope. No backlog ticket covers this.

**Problem**

Gemini CLI accepts comments in settings.json. When the user's file has comments or a BOM:
- The startup import of the existing Gemini config fails, and the failure is logged only at debug level. No default provider captures the user's .env key, and the first switch overwrites .env with no backup.
- The manual import errors.
- The switch-away backfill and snippet auto-extract are skipped without notice.
- Every MCP sync to Gemini fails with a JSON error until a provider switch has rewritten the file.

**Proposal**

Give read_gemini_settings_value a read-only variant, e.g. a `backup: bool` parameter or `read_gemini_settings_value_readonly`. It does the same BOM strip, empty→None, strict→JSON5 fallback and non-object→Err, but writes no backup.
- Use the read-only variant in read_live_settings, import_default_config and gemini_mcp::read_mcp_servers_map.
- In gemini_mcp::set_mcp_servers_map (the read-modify-write path), use read_gemini_settings_value with its backup, because the rewrite drops comments.
- Keep the error-on-unparseable behaviour.

**Acceptance criteria**

With .env present and settings.json = `{ // c\n "mcpServers": {}, }`:
- import_default_config(Gemini) returns Ok(true) and the provider's config equals the parsed object.
- read_live_settings(Gemini) succeeds, and the read-only paths create no backup file.
- Syncing an MCP server to Gemini succeeds and leaves exactly one settings.json.cc-switch-bak-* holding the original bytes.
- An unparseable file still returns Err and stays byte-identical.

**Source**

B06 implementer follow-up 4 (CONFIG-01 leftovers) and B06 review summary; CONFIG-01 Review notes (gemini_mcp strict reader was out of scope). ConfigService part removed (see dropped).

<a id="fu-13"></a>

### FU-13 — Keep MCP headers stored under `http_headers` when exporting HTTP/SSE specs to Codex and Grok Build (fall back on export, normalize to `headers` on save)

- **Area**: CONFIG / SYNC (src-tauri/src/mcp/codex.rs, mcp/grokbuild.rs, services/mcp.rs)
- **Type**: fix · **Priority**: P3 · **Effort**: S

**Evidence**

Checked at 83f6c07.
- src-tauri/src/mcp/codex.rs:587-590: for http/sse, `core_fields` includes "http_headers", so the generic unknown-field pass (:674-690, skip at :677-681) never writes it. The typed http/sse branch (:655-668) reads only `spec.headers`.
- The gap predates this phase: core_fields already held "http_headers" before SYNC-12 (af1f4d5), which only added "headers".
- mcp/grokbuild.rs:26-35 (json_server_to_grokbuild_toml_table) reuses json_server_to_toml_table and only renames the `http_headers` table that it produces, so Grok Build loses the headers too.
- mcp/validation.rs:8-50 accepts unknown fields, and McpService::upsert_server (services/mcp.rs:22-33) validates and stores the spec unchanged. Some import paths bypass upsert_server (services/mcp.rs:87, :324-502).
- The Codex and Grok Build importers already map `http_headers` to `headers` (codex.rs:112-126; grokbuild.rs:57-60), so imported rows are not affected.
- The frontend TOML mode (tomlUtils.ts normalizeServerConfig) would keep `http_headers` as an unknown field, but UnifiedMcpPanel.tsx:194 always opens the form in JSON mode.
- So only JSON that the user types in the MCP editor, or that a `resource=mcp` deep link supplies, carries `http_headers`.

**Problem**

Some http/sse MCP servers store their headers under Codex's own key name, `http_headers`. Such a server is written to ~/.codex/config.toml, and to the Grok Build config, with no headers at all. Authorization tokens are dropped without any warning, and the server returns 401s. Claude, Gemini and OpenCode ignore the key as well, so the server gets no headers in any app. The trigger is narrow (user-typed JSON or a deep link), but the failure is silent.

**Proposal**

- In the typed http/sse branch of json_server_to_toml_table, read `headers` and fall back to `http_headers`. When both are present, merge them, with `headers` winning on duplicate keys, and write the `http_headers` table once. This covers rows already stored and rows saved by import paths that bypass upsert_server. Grok Build gets the fix through its reuse of this function.
- In McpService::upsert_server, before validation, move an http/sse spec's `http_headers` object into `headers`, merging with `headers` winning when both exist. Claude, Gemini and OpenCode targets then get the headers too.

**Acceptance criteria**

- Unit test in mcp/codex.rs: json_server_to_toml_table({type:"http",url:"https://x",http_headers:{A:"b"}}) gives a table with http_headers.A == "b", and the key is written once.
- When both keys are present, `headers` wins on duplicate keys, and only one table is written.
- Grok Build: the same spec exports `headers = {A="b"}`.
- Upserting that spec stores headers {A:"b"} and no `http_headers`.
- The existing mcp::codex and SYNC-12 tests (http_export_does_not_duplicate_headers etc.) and `cargo test --test mcp_commands` pass unchanged.

**Source**

B07 implementer follow-up 3 (existing gap noticed during CONFIG-11/SYNC-12). Found by both the CONFIG and SYNC triage.

<a id="fu-14"></a>

### FU-14 — Run the Codex bundled-template probe without a console window on Windows and kill its process group on timeout

- **Area**: CONFIG (codex_config.rs run_with_timeout)
- **Type**: fix · **Priority**: P3 · **Effort**: S

**Evidence**

Checked at 83f6c07, src-tauri/src/codex_config.rs:718-779 run_with_timeout:
- It sets no creation_flags(CREATE_NO_WINDOW). The constant exists only privately in commands/misc.rs:20 (used at :248, :1204, :1628, :1635, :1804) and is re-exported for commands/misc/terminal.rs:875.
- On timeout it kills only the direct child (:742, :750). The pipe-reader threads (:731-732) stay detached while a grandchild holds the pipes.

Other facts:
- On Windows the probe candidates include %APPDATA%\npm\codex.cmd / codex.exe (:916-922), probed at :944-975. A .cmd file runs through cmd.exe.
- The release build uses the GUI subsystem (main.rs:2).
- The probe runs only when models_cache.json lacks the template (:1008-1016). It is memoized once per process (:980-983) and bounded by a 5 s timeout (:674).
- `libc` is not a direct dependency in Cargo.toml.

**Problem**

On Windows, the first Codex catalog-template load in each app run spawns codex.cmd or codex.exe from a GUI process when models_cache.json lacks the template, and a console window flashes.

On unix, when `codex` is the npm wrapper, a timeout kills the node wrapper, but the native binary it started keeps running, and the reader threads stay alive with it. The impact is small: the probe runs once per process and only on a hang.

**Proposal**

In run_with_timeout:
- On cfg(windows), call `cmd.creation_flags(CREATE_NO_WINDOW)`. Move the constant to a shared module, e.g. crate::process_util, instead of duplicating it.
- On cfg(unix), call `std::os::unix::process::CommandExt::process_group(0)` before spawn. On timeout, kill the whole group before `child.wait()`, with `libc::kill(-(pid as i32), SIGKILL)` (add libc as a cfg(unix) dependency).
- Killing the tree on Windows, e.g. with a Job object, is optional and out of scope.

**Acceptance criteria**

- A new unix test runs `sh -c 'sleep 30 & echo $! > "$PIDFILE"; wait'` with a 500 ms timeout. It returns None in under 5 s, and afterwards the grandchild pid no longer exists.
- run_with_timeout_kills_hung_child (:3714) and run_with_timeout_drains_large_output (:3729) still pass.
- The Windows CI job compiles the cfg(windows) branch with the creation flag.

**Source**

B07 implementer follow-up 2 (CONFIG-14 leftover risk: grandchild survives a timeout; console window flash on Windows).

<a id="fu-15"></a>

### FU-15 — Do not re-import pruned history copied into branched/forked Claude sessions (forkedFrom entries)

- **Area**: DATA
- **Type**: fix · **Priority**: P3 · **Effort**: S
- **Related backlog ticket**: DATA-12 — DATA-12 also adds the is_pruned_reimport guard inside sync_single_file, but only for a truncated-file rescan of an already-synced file. Not a duplicate: this item covers new branch/fork files whose copied lines carry forkedFrom. Both edit the same function and can share the per-file cutoff computation.

**Evidence**

Re-checked at 83f6c07. src-tauri/src/services/session_usage.rs:261-434 (sync_single_file) imports every assistant line of a file that has no sync state. It never calls is_pruned_reimport (:443). Only Gemini (session_usage_gemini.rs:144, :194) and OpenCode (session_usage_opencode.rs:110, :226) use it. request_id is `session:` + message.id only (:411-415). insert_session_log_entry (:502-520) dedups only through write_session_row. Once rollup_and_prune has deleted the original detail row (USAGE_DETAIL_RETAIN_DAYS=30, dao/usage_rollup.rs:13), the copy is inserted again, and do_rollup_and_prune adds it onto the existing rollup (usage_rollup.rs:133-160, old + new). I checked the installed Claude CLI (2.1.337). It has a `/branch` command ("Create a branch of the current conversation at this point") and the `--fork-session` flag. Its branch code writes each copied entry as `{...n, sessionId:<new>, ..., forkedFrom:{sessionId, messageUuid}}` into a new session file, and throws "No messages to branch" when there is nothing to copy. The spread keeps message.id, usage and the original timestamp. This is not a duplicate: backlog DATA-12 only applies the guard to truncated-file rescans of an already-synced file, and DATA.md:848-850 lists this case as an unticketed follow-up.

**Problem**

Branching or forking a Claude conversation writes its history into a new JSONL file, with the original timestamps and message ids. That file has no session_log_sync row. The next session sync therefore re-inserts every copied assistant message whose detail row was already pruned (messages older than the local-midnight cutoff about 30 days back). The dashboard counts those days twice right away. The next rollup_and_prune then adds them to usage_daily_rollups again, which permanently inflates past usage and cost. Priority lowered from P2 to P3 because the trigger is narrow. By default the CLI removes transcripts after 30 days (cleanupPeriodDays), so the bug needs a long-running conversation that spans the cutoff, or a user who raised cleanupPeriodDays and branches an old conversation. The damage is permanent when it does happen.

**Proposal**

1. In sync_single_file, compute `session_reimport_cutoff(Local::now())` once per file. 2. For an assistant line whose top-level JSON has an object `forkedFrom` field, skip it and count it as skipped when `is_pruned_reimport(parse_session_timestamp(ts), true, cutoff)` is true. 3. Copies within the retention window still dedupe by request_id. Lines without forkedFrom, and first-time imports of ordinary files, keep their current behaviour. 4. Document the trade-off next to is_pruned_reimport: if a fork's original file was never synced, copied messages older than the cutoff are under-counted. Older CLI versions that copied history on plain --resume without forkedFrom are not covered.

**Acceptance criteria**

New tests in session_usage.rs:
- A new file with a forkedFrom assistant line dated before the cutoff, and no existing row, imports 0 rows.
- A forkedFrom line inside the window whose original row exists adds no row and leaves the totals unchanged.
- Lines without forkedFrom in the same fork file are imported.
- An ordinary new file (no forkedFrom) with lines older than the cutoff is still fully imported.
- After rollup_and_prune, usage_daily_rollups for the copied day is unchanged by the fork file.

**Source**

B09 implementer follow-up #4 and B09 review summary (DATA-04); also listed in DATA.md under 'Follow-up candidates found in review (not ticketed)'

<a id="fu-16"></a>

### FU-16 — Stop showing Simplified Chinese usage-query errors to Japanese users and to first-run users whose language is not set

- **Area**: DATA
- **Type**: i18n · **Priority**: P3 · **Effort**: S

**Evidence**

Re-checked at 83f6c07. src-tauri/src/services/provider/usage.rs:72-85 treats an unset settings.language as "zh". It then returns the `en` text only when lang == "en" and the `zh` text for everything else, including "ja" (settings.rs:690 allows en/zh/zh-TW/ja). Every usage_script.* error is AppError::localized with only zh and en text. That includes DATA-09's js_timeout, response_too_large and js_task_failed (usage_script.rs:73-85, :113-118). src/components/UsageFooter.tsx:121 shows the text verbatim. The frontend writes settings.language only when the user saves settings (src/hooks/useSettings.ts:189, :255, :308, :371). Until then the UI language comes from localStorage or navigator.language (src/i18n/index.ts:13-60). tray.rs:61-94 notes that settings.language is not yet written on first install, and maps the OS locale (sys_locale) the same way the frontend does, with unknown locales falling back to zh. commands/config.rs:20-43 already has a ja branch for its own errors. Not a duplicate: FEUX-16 in backlog.md covers date and number formatting only.

**Problem**

A user with language "ja" sees every usage-script or balance query error (timeouts, HTTP errors, parse failures) in Simplified Chinese. On a fresh install settings.language is unset. An English-OS user then sees an English UI (the frontend detects the language from navigator) but Chinese usage errors. zh-TW users get Simplified Chinese, which is acceptable.

**Proposal**

1. Add a small helper that resolves the error language. It uses settings.language when set, and otherwise the OS locale via the existing tray detection (detect_system_tray_language / map_locale_to_tray_language, made pub(crate)). Unknown locales then still resolve to zh, matching the frontend default. 2. The helper returns zh for anything that starts with "zh" and en for everything else. 3. Use it in services/provider/usage.rs in place of the inline `lang == "en"` check. 4. Optional: add the AppError key to UsageResult, so the frontend can translate known usage_script.* keys from the locale files and fall back to the backend text.

**Acceptance criteria**

Unit tests for the helper:
- "ja" -> en text.
- "en" -> en.
- "zh" and "zh-TW" -> zh.
- Unset language with OS locale en-US -> en.
- Unset language with OS locale zh-CN -> zh.
- Unset language with an unknown locale (for example fr-FR) -> zh, matching the frontend default.
The usage query with a failing script returns the en text when language is "ja".

**Source**

B10 implementer follow-up #1 and B10 review follow-up #2 (DATA-09)

<a id="fu-17"></a>

### FU-17 — Show the real JS exception text for usage-script errors instead of 'Exception generated by QuickJS'

- **Area**: DATA
- **Type**: fix · **Priority**: P3 · **Effort**: S

**Evidence**

Re-checked at 83f6c07. src-tauri/src/usage_script.rs formats the rquickjs::Error with `{e}` at four points: :139-145 (config_parse_failed), :204-210 (config_reparse_failed), :222-228 (response_parse_failed, json_parse) and :231-237 (extractor_exec_failed). For a thrown JS exception, including QuickJS's out-of-memory InternalError, that error is rquickjs::Error::Exception. Its Display is the fixed string "Exception generated by QuickJS" (rquickjs-core-0.8.1/src/result.rs:378). The same crate offers CaughtError::from_error (:541) and CatchResultExt::catch (:599-604) to read the pending exception. The existing test js_error_before_deadline_keeps_its_own_key (:879-891) throws `new Error("boom")` but checks only the key.

**Problem**

A usage script can have a syntax error, read a missing field (TypeError) or hit the 64 MiB heap limit. In each case the provider footer and the script editor's test result show only "Failed to execute extractor: Exception generated by QuickJS". The actual message that script authors need to fix the script is hidden, for example "boom", "cannot read property 'balance' of undefined" or "out of memory".

**Proposal**

1. In eval_request_config and run_extractor, convert JS errors with rquickjs::CatchResultExt::catch(&ctx) or CaughtError::from_error(&ctx, e). 2. Put the exception's message, capped at about 300 characters, into both the zh and the en text. 3. Keep the existing keys and map_js_error's deadline check, so timeouts still report usage_script.js_timeout. 4. Do this after or together with the rquickjs >=0.10 upgrade, which touches the same error-mapping code.

**Acceptance criteria**

- run_extractor with `throw new Error("boom")` returns usage_script.extractor_exec_failed, and its en text contains "boom".
- An extractor `function(r){ return r.a.b; }` returns text containing "TypeError".
- eval_request_config("this is not javascript (") returns text containing "SyntaxError".
- The infinite-loop and memory-bomb tests keep their current keys.

**Source**

B10 implementer follow-up #2 (DATA-09)

<a id="fu-18"></a>

### FU-18 — Make periodic_maintenance_runs_even_when_auto_backup_disabled restore global settings and use a private test home

- **Area**: DATA
- **Type**: test · **Priority**: P3 · **Effort**: S

**Evidence**

Re-checked at 83f6c07. src-tauri/src/database/backup.rs:2044-2118. At :2047-2053 the test points CC_SWITCH_TEST_HOME at the fixed path std::env::temp_dir()/cc-switch-periodic-maintenance-backup-disabled-test and runs remove_dir_all on it first. At :2054-2058 it calls update_settings(AppSettings { backup_interval_hours: Some(0), ..AppSettings::default() }) and never restores the settings. At :2111-2114 it restores only the env var, and only if no assertion panicked before that point. The BackupTestHome guard in the same module (:1015-1076) already uses a tempfile::TempDir and restores the old settings and the test home on drop. Its new() builds the test settings from `..old_settings.clone()`, so it would inherit a leaked backup_interval_hours=0. No other test calls periodic_backup_if_needed today, so nothing fails yet. Up to three cargo invocations can run in parallel worktrees (bin/cargo-slot), so the shared fixed-name directory can be deleted by another run.

**Problem**

The test resets the whole global settings store to its defaults with a 0 h backup interval, and never restores it. Later tests in the same process inherit those settings, including tests that use BackupTestHome. If an assertion fails, CC_SWITCH_TEST_HOME still points at the shared directory. Because that directory has a fixed name, two test processes running at the same time (for example `cargo test` in two worktrees) can delete each other's test home mid-run. It is harmless today, but it is a latent source of cross-test leakage and flakes.

**Proposal**

1. Start the test with `let _env = BackupTestHome::new();`. 2. Apply `update_settings(AppSettings { backup_interval_hours: Some(0), ..get_settings() })` on top of the current settings. 3. Drop the hand-made temp dir and the manual env restore.

**Acceptance criteria**

- The test still asserts that old request and stream logs are pruned and rolled up when the backup interval is 0.
- get_settings() is the same after the test as before it; check this in the test after the guard is dropped.
- No fixed-name directory is created under the system temp dir.
- `cargo test --lib database::backup` passes.

**Source**

B08 implementer follow-up (DATA-01/DATA-11 batch) and B08 review summary

<a id="fu-19"></a>

### FU-19 — Extend the usedKeys guard to i18n keys held in data (descKey/nameKey/tooltipKey, label/hint maps, error-code maps)

- **Area**: DEVEX (i18n guards)
- **Type**: test · **Priority**: P3 · **Effort**: S

**Evidence**

Checked at 83f6c07.
- tests/i18n/usedKeys.test.ts:23-26 scans only:
  - literal t()/i18n.t() calls (T_CALL_RE);
  - `labelKey:` (LABEL_KEY_RE);
  - `partnerPromotionKey:` in src/config.
- Dotted key literals held in data are not seen. Examples:
  - src/types/omo.ts:30-31 (descKey/tooltipKey, 52 literals);
  - src/components/settings/AppVisibilitySettings.tsx:21 (nameKey `apps.claudeCode`, used nowhere else);
  - the nameKey fields in src/config/*ProviderPresets.ts;
  - src/components/settings/WebdavSyncSection.tsx:57,59 (label/hint);
  - src/components/SubscriptionQuotaFooter.tsx:26-41 (TIER_I18N_KEYS);
  - src/components/workspace/WorkspaceFilesPanel.tsx:31-40;
  - src/components/UsageScriptModal.tsx;
  - src/lib/errors/skillErrorParser.ts (23 literals);
  - src/components/prompts/PromptPanel.tsx;
  - src/hooks/useProviderActions.ts.
- Re-running a namespace-anchored scan finds 2731 quoted dotted literals in non-test src whose first segment is a top-level en.json key. 0 of them fail to resolve. About 180 of them, in about 20 files, are outside t()/labelKey.
- Consumers call t() on these keys with no defaultValue:
  - OmoFormFields.tsx:916,921;
  - AppVisibilitySettings.tsx:91,93;
  - WorkspaceFilesPanel.tsx:122;
  - WebdavSyncSection.tsx:1015,1071,1249,1260;
  - SubscriptionQuotaFooter.tsx:313,348;
  - ProviderForm.tsx:1701 (and 1718, 1746, 1773, 1790, 1815): `name: preset.nameKey ? t(preset.nameKey) : preset.name`.
- No test covers these data maps against real locales. localeParity only catches a key missing from some locales, not a typo or a key missing from all four.

**Problem**

A typo in a data-held key passes the whole suite, and so does a key renamed or removed in all four locales. tests/setupTests.ts loads empty resources, usedKeys only sees t("…"), labelKey and partnerPromotionKey, and localeParity only compares locales with each other.

At runtime the UI then shows the raw key in places such as OMO agent descriptions and tooltips, app names in Settings > App visibility, WebDAV preset labels and hints, quota tier labels and workspace file descriptions. A preset nameKey typo also prefills the provider-name field with the raw key, and the user may save it.

**Proposal**

Add a third case to tests/i18n/usedKeys.test.ts.
- Collect every quoted literal matching /(["'])([a-zA-Z][\w-]*(?:\.[\w-]+)+)\1/ in non-test src/**/*.{ts,tsx} whose first segment is a top-level key of en.json.
- Assert each one is a string leaf, or has an `_other` plural, in flattened en.json. Reuse isStringLeaf.
- Report misses as `file:line key` in one assertion, with a sanity floor (for example, more than 2000 literals scanned).
- Add an explicit allowlist for non-key literals that happen to start with a namespace, such as a file name like "settings.json". The list is empty today; comment each entry.
- Keep the existing T_CALL_RE case, which also catches keys under a new namespace, and keep the flatten helper inline.
- Do not use a generic /\w+Key:/ pattern. It matches `apiKey`, `partnerPromotionKey` and the type `limitKey: "context" | "output"` at OpenCodeFormFields.tsx:318.

**Acceptance criteria**

- The new case passes at HEAD.
- Each of these temporary edits fails the case, naming that file:line:
  - `omo.agentDesc.sisyphus` → `omo.agentDesc.sisyphusX` at src/types/omo.ts:30;
  - a renamed `settings.webdavSync.presets.jianguoyun` at WebdavSyncSection.tsx:57;
  - a renamed `subscription.fiveHour` at SubscriptionQuotaFooter.tsx:26.
- Deleting `apps.claudeCode` from all four locales fails the new case, naming AppVisibilitySettings.tsx:21. Today no test fails on that edit.
- `pnpm test:unit`, `pnpm typecheck` and `pnpm format:check` pass.

**Source**

B20 review summary follow-up (2): DEVEX-03's usedKeys could also scan nameKey/descKey/tooltipKey/messageKey/titleKey literals.

<a id="fu-20"></a>

### FU-20 — Build only the .app bundle in the macOS release leg (stop building the discarded Tauri DMG)

- **Area**: DEVEX (release workflow)
- **Type**: perf · **Priority**: P3 · **Effort**: S
- **Related backlog ticket**: DEVEX-11 — DEVEX-11 edits the same macOS steps in release.yml: it makes the updater .sig copy mandatory and replaces the latest.json generator. Not a duplicate. Coordinate the two release.yml edits, and check that the .app.tar.gz and its .sig are still produced with `--bundles app`.

**Evidence**

Checked at 83f6c07.
- .github/workflows/release.yml:283 runs `pnpm tauri build --target universal-apple-darwin` with no --bundles, and src-tauri/tauri.conf.json:38 has `"targets": "all"`. Tauri therefore also builds bundle/dmg/*.dmg, and nothing reads it:
  - Prepare macOS Assets (release.yml:315-388) collects only *.tar.gz and *.app from bundle/macos.
  - The shipped DMG is built separately with create-dmg (:360-388), whose comment says Tauri's DMG styling doesn't work on CI.
  - Notarize macOS DMG (:390) and Verify macOS code signing (:432) read only release-assets/*.dmg and bundle/macos.
- Windows (:306, :308 `--bundles msi`) and Linux (:313 `--bundles appimage,deb,rpm`) already restrict bundles.
- The macOS build runs inside a 3-attempt retry loop (:280-296), so a failure in Tauri's DMG step re-runs the whole universal build and notarization.
- No backlog.md ticket covers this. Backlog DEVEX-11 (deferred) edits the same Prepare macOS Assets step: it makes the optional `.sig` copy at :352 mandatory.

**Problem**

Every macOS release builds a second DMG and then throws it away. This adds build time to the slowest release leg. The extra hdiutil/DMG step is also one more failure point that triggers a full rebuild-and-notarize retry.

**Proposal**

Change release.yml:283 to `pnpm tauri build --target universal-apple-darwin --bundles app`.
- createUpdaterArtifacts stays on, so the updater .app.tar.gz and its .sig still come from the app bundle.
- Leave the create-dmg, notarize and verify steps unchanged.
- If backlog DEVEX-11 is picked up, coordinate the two edits to release.yml.

**Acceptance criteria**

- `grep -n "universal-apple-darwin" .github/workflows/release.yml` shows the build line with `--bundles app`.
- release.yml parses as YAML.
- One macOS run proves the change, from a test tag on a fork or a workflow_dispatch copy of the job:
  - src-tauri/target/universal-apple-darwin/release/bundle/macos contains the .app, the .app.tar.gz and its .sig.
  - bundle/dmg does not exist.
  - Prepare macOS Assets, Notarize macOS DMG and Verify macOS code signing and notarization all pass.

**Source**

DEVEX-12 review notes (follow-up, not in scope); B20 impl follow-up 6; B20 review summary follow-up (3)

<a id="fu-21"></a>

### FU-21 — Translate the request log's Source column and guard every template-literal i18n key family

- **Area**: FRONTEND / DEVEX (src/components/usage/RequestLogTable.tsx, DataSourceBar.tsx, src/types/usage.ts, src/components/settings/LogConfigPanel.tsx, tests/i18n/dynamicKeys.test.ts)
- **Type**: i18n · **Priority**: P3 · **Effort**: S

**Evidence**

Checked at 83f6c07.
- src/components/usage/RequestLogTable.tsx:348-350 renders `{log.dataSource || "proxy"}`, a raw id such as session_log or codex_session, under the translated header at :209. This predates the roadmap.
- RequestDetailPanel.tsx:167-169 and DataSourceBar.tsx:87-89 already translate the same id with t(`usage.dataSource.${id}`, {defaultValue: id}). The keys exist in all four locales (en.json:1512-1519).
- The data-source ids appear only as DATA_SOURCE_ICONS keys (DataSourceBar.tsx:14-21): proxy, session_log, codex_db, codex_session, gemini_session, opencode_session. The backend produces proxy plus four of these ids (src-tauri/src/services/session_usage_store.rs:52-79). codex_db is a legacy frontend-only id.
- A scan of non-test src for ``t(`…${`` finds 7 prefix families:
  - apps.
  - usage.appFilter.
  - usage.dataSource.
  - profiles.switcherTooltip. (src/components/profiles/ProfileSwitcher.tsx:113)
  - profiles.createDescription. (:219)
  - settings.advanced.logConfig.levels. (src/components/settings/LogConfigPanel.tsx:82, with LOG_LEVELS at :15)
  - providerForm.partnerPromotion. (ApiKeySection.tsx:80)
- The profile and log-level calls pass no defaultValue. ProfileScope is defined at src/lib/api/profiles.ts:9.
- tests/i18n/dynamicKeys.test.ts:64-83 guards usage.appFilter.*, apps.&lt;AppId> and PROXY_REASON_MESSAGES. usedKeys.test.ts:115-140 guards partnerPromotion. Nothing guards usage.dataSource.*, the two profiles.* families or the log levels.
- All these keys exist in all four locales today. localeParity.test.ts fails when a key is missing from some locales but not others. It cannot see a key that is missing from every locale, and the test setup loads empty resources.

**Problem**

In every language, the Settings > Usage request-log Source column shows raw backend ids (session_log, codex_session, gemini_session). The data-source bar and the detail panel show translated labels for the same rows.

Template-literal key families are invisible to the static usedKeys scan, and localeParity only compares locales with each other. So all tests still pass in two cases:
- a new ProfileScope member, log level or data source is added with no locale entries;
- an existing key in one of these families is renamed or deleted in all four locales.

The UI then shows a raw key (profiles tooltip and create dialog, log-level select) or a raw id (data sources). FEUX-01 was meant to close this class of bug.

**Proposal**

1) Export the data-source id list once, for example `KNOWN_DATA_SOURCES = ["proxy","session_log","codex_db","codex_session","gemini_session","opencode_session"] as const` in src/types/usage.ts next to KNOWN_APP_TYPES, and derive DataSourceBar's icon map from it. In RequestLogTable, render t(`usage.dataSource.${ds}`, { defaultValue: ds }) with ds = log.dataSource || "proxy".
2) Export LOG_LEVELS from LogConfigPanel, or move it next to the LogConfig type.
3) In tests/i18n/dynamicKeys.test.ts, reuse missingKeys() to add cases that check every id is a string leaf in en, zh, zh-TW and ja:
- usage.dataSource.&lt;KNOWN_DATA_SOURCES>;
- profiles.switcherTooltip.&lt;scope> and profiles.createDescription.&lt;scope>, using a `{…} satisfies Record<ProfileScope, true>` map like APP_IDS;
- settings.advanced.logConfig.levels.&lt;LOG_LEVELS>.
Add a comment that the backend ids live in session_usage_store.rs, so a new backend source must also be added to KNOWN_DATA_SOURCES.
4) Add a meta case that scans non-test src files for `` (?<![\w.$])(?:t|i18n\.t|i18next\.t)\(\s*`([^`$]*)\$\{ ``. It fails if a captured prefix (including an empty one) is not in an explicit GUARDED_PREFIXES list: usage.appFilter., apps., usage.dataSource., profiles.switcherTooltip., profiles.createDescription., settings.advanced.logConfig.levels., providerForm.partnerPromotion.

**Acceptance criteria**

- RequestLogTable test: in en, a row with dataSource session_log shows "Session Log" in the Source column, not session_log. The existing mock in tests/components/RequestLogTable.test.tsx returns `defaultValue ?? key`, which would echo the raw id, so use a t stub that resolves usage.dataSource.* to a distinct label, or the real en resources.
- An unknown id still renders the raw id. tests/components/RequestLogTable.test.tsx passes.
- dynamicKeys.test.ts fails, naming each `<locale>: <key>`, when any of these keys is deleted:
  - usage.dataSource.codex_session, from ja alone or from all four locales;
  - profiles.switcherTooltip.codex, from all four locales;
  - settings.advanced.logConfig.levels.trace, from all four locales.
  localeParity cannot detect the all-four-locales case.
- Adding a member to ProfileScope without updating the test map fails pnpm typecheck.
- Temporarily adding t(`foo.bar.${x}`) to a component fails the meta case, naming the prefix and the file.
- pnpm test:unit, pnpm typecheck and pnpm format:check pass.

**Source**

B18 impl follow-up (FEUX-10 / FEUX-01 dynamic family: add usage.dataSource.* to the guarded families; the RequestLogTable Source column is still raw) and B18 review summary/notes. Extends FEUX-01 / DEVEX-03, which left template-literal keys out of scope. Found by both the FRONTEND and DEVEX triage.

<a id="fu-22"></a>

### FU-22 — Delete the dead is_proxy_running / is_live_takeover_active / get_request_detail IPC surface and its frontend wrappers

- **Area**: FRONTEND
- **Type**: refactor · **Priority**: P3 · **Effort**: S
- **Related backlog ticket**: PROXYCORE-09 — PROXYCORE-09 deletes another dead proxy IPC command, update_proxy_config, from the same files: commands/proxy.rs, the lib.rs command registration and src/lib/api/proxy.ts. Not a duplicate, because the commands differ. Doing both in one change avoids conflicting edits to the same lines.

**Evidence**

These have no production callers at 83f6c07:
- src/lib/api/proxy.ts:30-37 (proxyApi.isProxyRunning, isLiveTakeoverActive).
- src/hooks/useProxyStatus.ts:256-272 and :297-299 (checkRunning and checkTakeoverActive are returned, but nothing consumes them; the only reference is the mock in tests/components/SettingsDialog.test.tsx:32-33).
- src/lib/query/usage.ts:334-340 (useRequestDetail).
- src/lib/api/usage.ts:141-143 (getRequestDetail).

The commands are still registered at src-tauri/src/lib.rs:1447-1448 and :1470, defined in commands/proxy.rs:264-275 and commands/usage.rs:151-160.

services/usage_stats.rs:1566 get_request_detail has no caller other than that command. The DB-level is_live_takeover_active (database/dao/proxy.rs:498) is still used by services/proxy.rs:902.

The only other reference is tests/msw/handlers.ts:361. FEARCH.md:359 deliberately left the API layer for SHELL-15, which landed earlier and did not prune it. No backlog ticket covers these commands: PROXYCORE-09 and PROXYCORE-17 target other dead code.

**Problem**

FEARCH-04 and FEUX-10 removed the last consumers but deliberately left the API layer. The pruning they pointed to never happened. Three IPC commands and five TS helpers are now dead. They widen the webview command surface and mislead readers about how proxy status is polled.

**Proposal**

- Remove the TS wrappers, the hook helpers and their test mocks.
- Unregister and delete the three Tauri commands.
- Delete UsageStats get_request_detail in services/usage_stats.rs.
- Keep the DB-level is_live_takeover_active.
- Drop the MSW handler.

**Acceptance criteria**

- `grep -rn "is_proxy_running\|is_live_takeover_active\|get_request_detail\|checkRunning\|checkTakeoverActive\|useRequestDetail" src tests src-tauri/src/lib.rs src-tauri/src/commands` returns nothing.
- pnpm typecheck and pnpm test:unit pass.
- cargo-slot clippy -D warnings and the cargo tests pass.

**Source**

B17 impl follow-up 1 (FEARCH-04 / SHELL-15); B18 impl follow-up (useRequestDetail cleanup candidate)

<a id="fu-23"></a>

### FU-23 — Make the daily-memory delete control a real keyboard-reachable button outside the row button

- **Area**: FRONTEND
- **Type**: a11y · **Priority**: P3 · **Effort**: S

**Evidence**

- In src/components/workspace/DailyMemoryPanel.tsx, the delete affordance is a &lt;div onClick> nested inside the row &lt;button>. It has no role, no tabIndex and no accessible name.
  - Search results: :475-483.
  - File list: :524-532.
- It is revealed only by opacity on group-hover/group-focus-within (FEUX-13).
- setDeletingFile is called only from these two divs, so there is no other delete path, including from edit mode (:298-340).
- tests/components/a11yNamesPanels.test.tsx:202-215 only asserts the reveal class.

**Problem**

Keyboard and screen-reader users can focus a row but cannot reach or trigger delete. The only way to delete a daily-memory file is a mouse click. Interactive content nested inside a &lt;button> is also invalid HTML and is announced inconsistently. Both the B24 implementer and the reviewer left this open.

**Proposal**

Restructure each row as a container that holds two sibling buttons:
- the open button (date, size, preview);
- a separate &lt;Button variant="ghost" size="icon" aria-label={t("common.delete")}> that calls setDeletingFile.

Keep the hover/focus reveal through opacity only (not display:none or visibility:hidden), so the button stays in the tab order.

**Acceptance criteria**

- In both the file list and the search results, each row exposes a button named "Delete" (via getByRole) that is not a descendant of the open button.
- Tab reaches it. Enter or Space opens the delete ConfirmDialog without opening the file.
- The updated a11yNamesPanels test fails on the current markup.

**Source**

B24 impl follow-up 4 and review summary (FEUX-13 follow-up)

<a id="fu-24"></a>

### FU-24 — Deep-link confirm: show Claude config env keys and values in full instead of truncating them

- **Area**: FRONTEND
- **Type**: security · **Priority**: P3 · **Effort**: S

**Evidence**

- src/components/DeepLinkImportDialog.tsx:586-603: Claude config env rows put `truncate` on both the key cell and the value cell (grid-cols-2). There is no title or expand affordance.
- src/components/deeplink/display.ts:1-9 states that the dialog must show everything that will be written.
- The backend copies the link's entire inline config env block into the provider: src-tauri/src/deeplink/provider.rs:288-293 build_claude_settings, and extract_claude_config_env at :344-372. There is no key denylist.
- Gemini env rows (DeepLinkImportDialog.tsx:649-666) have the same CSS, but build_gemini_settings (provider.rs:432-446) writes only URL-param fields. Codex auth rows likewise come only from request.api_key (provider.rs:422-427). Those rows are display-only.

**Problem**

Any web page can trigger a ccswitch:// link. Such a link can write arbitrary env variables, such as NODE_OPTIONS or HTTPS_PROXY, into the imported Claude provider. The review dialog cuts long keys and values to one line with an ellipsis and offers no way to expand them, so the user approves values they cannot read. FEUX-05 fixed this 'written but unseen' problem for prompts and MCP, but not for these rows.

**Proposal**

- For the Claude env rows, replace `truncate` with `min-w-0 break-all whitespace-pre-wrap`, as McpConfirmation.tsx does. Apply the same to the Gemini rows for consistency.
- Keep the displayValue masking for sensitive keys.
- Leave the Codex TOML preview alone: that TOML is not written verbatim, because build_codex_settings rebuilds config from URL params.

**Acceptance criteria**

- In a DeepLinkImportDialog test, a 300-character NODE_OPTIONS value and a 120-character key appear complete in the DOM text.
- Neither cell has the truncate class.
- ANTHROPIC_AUTH_TOKEN stays masked.
- The existing deep-link dialog tests pass.

**Source**

B11 impl follow-up 2 and review summary (FEUX-05 'written but unseen' class)

<a id="fu-25"></a>

### FU-25 — Confirm before leaving the Hermes memory view with unsaved MEMORY.md/USER.md drafts

- **Area**: FRONTEND
- **Type**: fix · **Priority**: P3 · **Effort**: M

**Evidence**

- src/components/hermes/HermesMemoryPanel.tsx:219-247 keeps drafts and saved in component state. It computes memoryDirty/userDirty only for the tab marker.
- App.tsx:947-948 renders &lt;HermesMemoryPanel /> with no props or ref.
- Three paths call setCurrentView directly, which unmounts the panel and its drafts:
  - the header back button (App.tsx:1191-1199);
  - the Escape handler (App.tsx:608-627, which skips only while focus is in an editable target);
  - Cmd/Ctrl+, (:610-613).
- FEUX-04 Risks: "Leaving the Hermes memory view entirely still discards drafts. That is out of scope; a full-view guard is a separate feature."

**Problem**

A user edits the Hermes agent memory and then clicks Back, presses Escape after clicking outside the editor, or presses Cmd/Ctrl+,. The view unmounts and the typed text is lost with no prompt. FEUX-04 and FEUX-15 protect tab switches and the full-screen editors, but this in-page view has no leave guard.

**Proposal**

- Let HermesMemoryPanel report its dirty state upward, through an onDirtyChange prop or a ref handle like the existing panel refs.
- In App, route view changes (back button, Escape, Cmd/Ctrl+, and the header view buttons) through a `requestViewChange(next)`.
- While the Hermes panel is dirty, requestViewChange opens a ConfirmDialog using common.unsavedChangesTitle/Message. "Keep editing" stays; "Discard" navigates.
- Keep the guard generic so other in-page views can register later.

**Acceptance criteria**

- With a dirty memory or user draft, the back button, Escape and Cmd/Ctrl+, open the unsaved-changes confirm. "Keep editing" leaves the view and the draft intact; "Discard" navigates.
- With no unsaved changes, navigation is immediate with no dialog.
- After a successful save, Back navigates immediately.
- A component or integration test covers the back button and Escape.

**Source**

B19 impl follow-up 7 (FEUX-04 Risks / out of scope)

<a id="fu-26"></a>

### FU-26 — Cap raw non-streaming 2xx upstream body reads (ProxyResponse::bytes has no size limit)

- **Area**: PROXYCORE
- **Type**: security · **Priority**: P3 · **Effort**: S

**Evidence**

- response_processor.rs:82-100 (`read_decoded_body`) and forwarder.rs:2182-2207 (`prepare_success_response_for_failover`) both call `response.bytes()`.
- hyper_client.rs:240-262 `bytes()` collects the whole body with no size limit, for every variant.
- The only bound is time:
  - `non_streaming_timeout`, which applies only when failover is on;
  - reqwest's 600 s whole-request timeout (http_client.rs:218).
  The raw hyper path (native Claude) with failover off has no bound at all.
- Every non-streaming handler goes through `read_decoded_body` (response_processor.rs:224; handlers.rs:549, 1132, 1286, 1508).
- The 64 MiB validate cap (forwarder.rs:48, :2226) does not protect memory. With failover on, `prepare_success_response_for_failover` has already buffered the whole body before `validate_*_success_response` runs.
- Other body paths are already capped: error bodies at 1 MiB (forwarder.rs:46) and decompression at 256 MiB (content_encoding.rs:14). A capped streaming reader already exists: `read_body_bounded` (forwarder.rs:76-102).
- No backlog ticket covers this. PROXYCORE-14 bounds only the passthrough SSE inspector buffer.

**Problem**

A misbehaving relay can answer a non-streaming request with a very large or endless chunked 200 body. cc-switch then buffers all of it in memory until a timeout ends the read: 600 s by default, or never on the hyper path with failover off. The desktop app can run out of memory, and every taken-over CLI loses its proxy. This is the raw-read half of the bomb protection that PROXYCORE-07 added for decompression.

**Proposal**

- Add a capped read for success bodies. Either move `read_body_bounded` (forwarder.rs:76-102) to a shared spot such as hyper_client.rs and make it pub(crate), or add `ProxyResponse::bytes_limited(self, max) -> Result<Bytes, ProxyError>`.
- On overflow, return `ProxyError::ForwardFailed("上游响应体超过 N MiB 上限")`.
- Add `const UPSTREAM_SUCCESS_BODY_MAX_BYTES: usize = MAX_DECOMPRESSED_BYTES` (256 MiB).
- Use the capped read in `read_decoded_body` and `prepare_success_response_for_failover`. The latter runs inside the retry loop, so an oversized body fails over like any other provider failure.
- Keep `bytes()` for buffered and test uses.

**Acceptance criteria**

- A unit test on a `ProxyResponse::streamed` body larger than a small cap returns the error. A body at or under the cap returns every byte.
- `read_decoded_body` and the failover prepare path both use the limited reader. Test this through an inner function that takes the cap as a parameter, so the test does not allocate 256 MiB.
- Bodies under 256 MiB behave as before.
- The existing response_processor, forwarder and handlers tests pass.

**Source**

B02 impl followups ('Still unbounded (out of scope here): … ProxyResponse::bytes has no compressed-size cap')

<a id="fu-27"></a>

### FU-27 — Base the circuit-breaker-reset recovery switch on the effective current provider and pass it as expected_current

- **Area**: PROXYCORE
- **Type**: fix · **Priority**: P3 · **Effort**: S

**Evidence**

- In commands/proxy.rs, `reset_circuit_breaker`:
  - reads `db.get_current_provider(&app_type)`, the DB `is_current` flag (:356-359);
  - compares the queue `sort_index` against that provider (:367-379);
  - calls `try_switch(..., "")` (:393-403). failover_switch.rs:114 maps the empty string to None, which turns off the compare-and-swap.
- The router and the failover switch use the device-level current instead, through `get_effective_current_provider` (provider_router.rs:83-90; services/proxy.rs:2425-2426).
- settings.rs:1237-1262 documents the local value as device-level, not synced, and able to diverge from the DB after a multi-device cloud sync. The DB `is_current` is only the 'default for new devices' (services/provider/mod.rs:2820).
- The command is reachable from the UI (src/lib/query/failover.ts:46).

**Problem**

When the local current and the DB current differ, for example after a sync from another device, resetting a provider's breaker compares priority against the wrong provider.
- It can move the user from a higher-priority provider down to the restored one. `failover_switch_provider` skips only when target == current, and "" turns off the stale check.
- It can also skip a recovery that should happen.

Separately, a manual switch that lands between the read and the switch is overwritten.

**Proposal**

- Read the current provider with `crate::settings::get_effective_current_provider(db, &AppType)` and pass that id as `expected_current` to `try_switch`. `failover_switch_provider` then drops the switch if the current provider changed in the meantime.
- Move the decision (restored vs current `sort_index`) into a helper that can be tested without an AppHandle, for example `fn recovery_switch_target(db, app_type, restored_id) -> Result<Option<(String, String)>, String>`. It returns (expected_current_id, provider_name) when a switch is due.

**Acceptance criteria**

`#[serial]` + TempHome tests on the helper, with queue A(0), B(1), C(2):
- DB current C, local current A, reset B: no switch.
- DB current A, local current C, reset B: the helper returns a switch with expected_current C.

`reset_circuit_breaker` no longer passes "" to `try_switch`.

The stale-CAS no-op is already covered by `failover_switch_superseded_by_newer_switch_is_noop` (services/proxy.rs:5706). It and the other failover_switch tests still pass.

**Source**

B01 impl followup 7 (commands/proxy.rs breaker-reset switch passes an empty expected_current)

<a id="fu-28"></a>

### FU-28 — Stop a stale HalfOpen permit from releasing the next HalfOpen cycle's probe slot (generation-tag the counter)

- **Area**: PROXYCORE
- **Type**: fix · **Priority**: P3 · **Effort**: S

**Evidence**

- circuit_breaker.rs:422-432: `transition_to_half_open` runs `half_open_requests.store(0)` on every Open→HalfOpen transition.
- `HalfOpenPermit` (:106-136) holds only the shared `Arc<AtomicU32>`, and `release_counter` (:145-160) decrements whatever cycle is current.
- `allow_half_open_probe` (:398-412) admits a probe whenever the counter is below 1.
- A non-probe failure can move HalfOpen→Open while a probe is still in flight:
  - single-provider request lists bypass the breaker (`bypass_circuit_breaker = providers.len() == 1`, forwarder.rs:578, :604-606) but still record results with permit None;
  - requests admitted while Closed also record results when they finish.
- Probes can stay in flight longer than `timeout_seconds` (default 60, configurable), because non-streaming header waits run up to 600 s.

**Problem**

1. Probe P1 from cycle 1 is in flight.
2. A non-probe failure moves the breaker HalfOpen→Open.
3. After the timeout it goes Open→HalfOpen, and the counter is reset to 0.
4. Probe P2 takes the slot (counter 1).
5. P1 finishes, and its release brings the counter back to 0.
6. A third request P3 is admitted as a second concurrent probe.

This breaks the one-probe-at-a-time invariant that PROXYCORE-01 relies on, and sends extra load to a provider that is still recovering.

**Proposal**

- Pack a cycle generation (high 32 bits) and the probe count (low 32 bits) into one `AtomicU64`.
- `transition_to_half_open` bumps the generation and zeroes the count in one store.
- `allow_half_open_probe` takes a slot with a CAS loop on the packed value and stores the generation in the `HalfOpenPermit`.
- Release CASes only while the generation still matches, and is a no-op otherwise.
- The RAII and release-once semantics stay as they are.

**Acceptance criteria**

New test on `half_open_breaker()` (circuit_breaker.rs:534-543):
1. P1 = allow_request (has a permit).
2. `record_failure(None)` moves the breaker to Open.
3. allow_request moves it to HalfOpen (timeout 0) and returns P2 with a permit.
4. Drop P1.
5. The next allow_request is denied.
6. Drop P2.
7. The next allow_request is allowed.

The test fails on 83f6c07. All existing circuit_breaker tests pass unchanged (half_open_permit_released_on_drop, explicit_release_then_drop_releases_once, …).

**Source**

B01 impl followup 1 (existing issue, outside PROXYCORE-01's specified design)

<a id="fu-29"></a>

### FU-29 — Replace the proxy-area copies of test helpers with test_support (TempHome, MockUpstream, install_rustls_provider)

- **Area**: PROXYCORE
- **Type**: test · **Priority**: P3 · **Effort**: S

**Evidence**

Proxy-area test modules define their own copies of helpers that proxy/test_support.rs already provides:
- forwarder.rs:
  - TempHome (:3510-3545);
  - install_rustls_provider (:3561-3564);
  - spawn_silent_upstream / read_http_request / spawn_stalling_upstream (:3567-3633).
- services/proxy.rs: TempHome (:3253-3290).
- provider_router.rs: TempHome (:288-325).

test_support.rs provides:
- MockAction::Stall / CloseAfterRead (:157-163);
- MockResponse::chunk + hold_open (:229-244);
- install_rustls_provider (:433);
- TempHome (:442-481).

The services/proxy.rs copy omits `settings::reload_settings`. This is cosmetic today: all 42 `TempHome::new()` calls there reload settings explicitly on the next line.

TempHome copies in app_config.rs and services/provider/mod.rs belong to other areas and are out of scope.

**Problem**

Several HOME-isolation guards and two mock-upstream implementations in the proxy tests have to be kept in sync by hand. New proxy tests keep copying whichever helper is nearest instead of using the shared harness.

**Proposal**

- Move the forwarder tests onto `test_support::{TempHome, MockUpstream, MockAction, MockResponse, install_rustls_provider}`:
  - spawn_silent_upstream → `MockUpstream::start(vec![MockAction::Stall])`, using `request_count()` where the accepted-connection count was used;
  - spawn_stalling_upstream(raw head with `Content-Length: 100`) → `MockResponse::new(status).chunk(Duration::ZERO, partial_body).hold_open()`. An empty chunk writes no data, so a zero-byte stalled body still works.
- Replace the TempHome copies in services/proxy.rs and provider_router.rs with `test_support::TempHome`. The explicit `reload_settings()` calls can then be dropped.
- Keep every test's assertions unchanged.

**Acceptance criteria**

- `grep -rn "struct TempHome" src-tauri/src/proxy src-tauri/src/services/proxy.rs` matches only proxy/test_support.rs.
- forwarder.rs no longer defines spawn_silent_upstream, spawn_stalling_upstream, read_http_request or install_rustls_provider.
- `cargo test --lib -- proxy:: services::proxy` passes with the same set of test names.

**Source**

B21 impl followup 2 (forwarder and services/proxy.rs tests keep their own mock helpers and TempHome)

<a id="fu-30"></a>

### FU-30 — Use the forwarder's Codex base_url resolver for chat-vs-responses, prompt-cache and reasoning routing

- **Area**: PROXYXFORM (src-tauri/src/proxy/providers/codex.rs)
- **Type**: fix · **Priority**: P3 · **Effort**: S

**Evidence**

Checked at 83f6c07.
- Three routing sites call extract_codex_base_url_from_toml (:563-567 → codex_config::extract_codex_base_url), which checks only the active table and then a top-level key: codex_provider_uses_chat_completions (:67-73), should_send_codex_chat_prompt_cache_key (:103-115) and infer_codex_chat_reasoning_config (:347-361).
- The forwarder's URL comes from resolve_codex_toml_base_url (:589-617) via extract_base_url (:755-758). That resolver adds the single-table fallback (when model_provider is absent) and the line scanner for invalid TOML.
- The doc comment at :573-577 says routing uses 'the same resolver', but that is true for step 1 only.
- extract_codex_wire_api_from_toml (:534-551) has no single-table fallback either.
- Impact is narrow. meta.apiFormat is checked first for chat routing (:30-46), and the UI and presets set it (src/config/codexProviderPresets.ts). cc-switch templates always write model_provider. Only hand-written or imported configs reach the divergent steps, but the prompt-cache and reasoning decisions do not check apiFormat.

**Problem**

Take a config.toml with a single [model_providers.X] table and no model_provider key, or one that does not parse. The forwarder sends traffic and the API key to the URL found by step 2 or 3, but routing finds no URL. With no apiFormat meta, the request is treated as Responses even when the table has wire_api="chat" or the URL ends in /chat/completions. prompt_cache_key is never sent to api.openai.com or api.kimi.com, and the aggregator reasoning inference misses. Routing and the actual target host disagree, which PROXYXFORM-09 set out to prevent.

**Proposal**

Add one resolver that returns both base_url and wire_api, with the documented precedence: active table, then top-level, then the single table when model_provider is absent, then (base_url only, invalid TOML only) the line scanner. Use it in extract_base_url, in the three routing sites and in wire_api detection. Correct the doc comment.

**Acceptance criteria**

- One table, no model_provider, wire_api="chat", no apiFormat meta: codex_provider_uses_chat_completions is true, and extract_base_url returns that table's URL.
- One table at https://api.openai.com/v1, no model_provider: should_send_codex_chat_prompt_cache_key is true.
- Invalid TOML containing `base_url = "https://x/v1/chat/completions"`: routing reports chat, and the forwarder uses the same URL.
- model_provider naming a missing table: neither routing nor extract_base_url finds a URL, and the ConfigError is unchanged.
- Existing codex.rs tests pass.

**Source**

B04 impl followup 4; B04 review summary ('Codex routing decisions still use the step-1-only resolver')

<a id="fu-31"></a>

### FU-31 — Close blocks opened after the first finish_reason before emitting the deferred message_delta (Chat→Anthropic stream)

- **Area**: PROXYXFORM (src-tauri/src/proxy/providers/streaming.rs)
- **Type**: fix · **Priority**: P3 · **Effort**: S

**Evidence**

Checked at 83f6c07.
- handle_chunk keeps processing reasoning (streaming.rs:654), content (:664) and tool_calls (:672) after has_emitted_message_delta is set. Blocks are closed only once, at the first finish_reason (:707-710 → close_blocks_for_finish :483-490).
- handle_done (:261-271) and handle_eof (:301-314) then emit the pending message_delta and message_stop without closing blocks opened later.
- The cached stop_reason (:713-719) was promoted before any late tool block started.
- A further gap: close_tool_blocks (:442-457) drains open_tool_block_indices but leaves state.started/anthropic_index set. A late argument delta for an already-closed tool call therefore emits input_json_delta against a stopped index (:840-870).
- B22 left this unchanged (impl followup 4).

**Problem**

Some upstreams send non-empty content or tool-call deltas after a finish_reason chunk, for example repeated finish_reason chunks that also carry text. The output then has a content_block_start that is still open when message_delta arrives, or a delta for an already-stopped block. Both break the Anthropic SSE contract (rules 3 and 4). A tool_use block can also end under stop_reason end_turn. The trigger is an edge case: no specific upstream has been observed doing this.

**Proposal**

In handle_done and handle_eof, before emitting the pending message_delta, run flush_inline_think and close_blocks_for_finish again. If has_started_tool_block is set, re-promote the cached stop_reason with promote_end_turn_for_tool_use. For argument deltas aimed at a tool block that was already closed, do not emit a delta against the stopped index: drop it with a log::warn. Do not change what happens at the first finish_reason.

**Acceptance criteria**

- Text, finish_reason stop, a chunk with content "more", then [DONE]: "more" is delivered, every block is closed before message_delta, and assert_anthropic_sse_contract passes.
- Text, finish_reason stop, a tool_call delta with id, name and args, then [DONE]: the tool block is closed before message_delta, and stop_reason is tool_use.
- A tool call, finish_reason tool_calls, then another args delta for the same index: no delta is emitted after that block's content_block_stop, and the contract checker passes.
- The same sequences ending at EOF without [DONE] give the same result.
- test_duplicate_finish_reason_emits_only_one_message_delta and the usage-after-finish tests are unchanged.

**Source**

B22 impl followup 4; B22 review summary ('tool deltas after finish_reason' deferred)

<a id="fu-32"></a>

### FU-32 — Move the Codex Chat→Responses inline &lt;think> handling onto InlineThinkSplitter

- **Area**: PROXYXFORM (src-tauri/src/proxy/providers/streaming_codex_chat.rs)
- **Type**: fix · **Priority**: P3 · **Effort**: M

**Evidence**

Checked at 83f6c07.
- streaming_codex_chat.rs:40-53 defines InlineThinkMode/InlineThinkState. In Reasoning mode, push_content_delta (:175-204) only appends to the buffer, and drain_complete_inline_think (:206-224) emits nothing until split_leading_think_block finds the whole `</think>`. After that the mode is Text.
- The answer separator is stripped only inside that buffer. A `\n\n` that arrives in the next chunk goes through the Text arm (:177-181) as visible text.
- codex_chat_common.rs:328-376 InlineThinkSplitter (push/finish/disable_if_undecided) streams reasoning incrementally and holds back the separator. streaming.rs uses it, and PROXYXFORM-15 specified it as a drop-in for this path but deferred the migration.
- Codex non-stream (transform_codex_chat.rs:1404-1407) strips a leading &lt;think> block from the text even when a reasoning field is present.
- This is not a duplicate: backlog.md lists it under 'Deferred items (not ticketed here)'.

**Problem**

Codex users on R1-style openai_chat providers (NIM, self-hosted vLLM) see no reasoning progress until &lt;/think> arrives, because a long reasoning phase emits no Responses events. The visible answer can also start with "\n\n" when the separator arrives in a later chunk. split_leading_think_block strips it on the non-stream path, so streaming and non-streaming output differ.

**Proposal**

Replace InlineThinkState and leading_think_prefix_decision with InlineThinkSplitter. Send Reasoning segments to push_reasoning_delta. For Text segments, call finalize_reasoning and then push_text_delta. Call finish() at the existing boundaries (tool_calls, finalize). Unlike streaming.rs, do NOT call disable_if_undecided when a reasoning field is present. Codex today strips a leading &lt;think> in that case on both the streaming and non-stream paths (transform_codex_chat.rs:1404-1407), and disabling it would leak the tag into visible text. Remove the helpers that become dead.

**Acceptance criteria**

- converts_inline_think_chat_sse_to_reasoning_without_leaking_tags passes unchanged.
- `<think>a`, `b</think>` and `\n\nanswer` sent as three chunks: a reasoning delta is emitted before `</think>` arrives, and the output text is exactly "answer".
- For the PROXYXFORM-15 splitter table, the concatenated Codex reasoning and text equal split_leading_think_block's output.
- A chunk carrying reasoning_content followed by content starting with &lt;think>…&lt;/think> leaks no tag into output_text.
- Content without a leading &lt;think> is byte-identical, and the other Codex streaming tests pass.

**Source**

B22 impl followup 2; PROXYXFORM-15 review notes (Codex migration deferred); backlog.md 'Deferred items'

<a id="fu-33"></a>

### FU-33 — Flush held-back Read tool arguments when response.completed arrives before the tool's done events (Responses→Anthropic)

- **Area**: PROXYXFORM (src-tauri/src/proxy/providers/streaming_responses.rs)
- **Type**: fix · **Priority**: P3 · **Effort**: S

**Evidence**

Checked at 83f6c07.
- streaming_responses.rs:883-891 appends Read arguments to tool_args_by_index and skips the delta (`continue`). They are emitted only at response.function_call_arguments.done (:910-947) or response.output_item.done (:1323ff).
- The response.completed/incomplete arm (:1184-1280) closes dangling blocks at :1241-1255 without flushing tool_args_by_index, and never reads response.output[].arguments.
- This is not a duplicate: backlog.md 'Deferred items' lists it only as a 'minor observation' follow-up candidate.

**Problem**

Some Responses-compatible gateways skip the per-item done events and end with response.completed. The Read tool_use block then goes out with empty input ({}), and Claude Code's Read fails with a missing file_path. Other tools are not affected, because their deltas stream through. The trigger depends on nonconforming gateways.

**Proposal**

In the response.completed/incomplete arm, before closing dangling blocks, handle every open index whose tool name is Read. Take the buffered args from tool_args_by_index. If the buffer is empty, take `arguments` from the matching function_call item in response.output, matched by item id or call id. Pass them through sanitize_anthropic_tool_use_input_json("Read", ..), emit one input_json_delta, then close the block. Apply the same response.output fallback to open non-Read tool blocks that received no deltas (not in tool_had_delta).

**Acceptance criteria**

- Read deltas followed by response.completed, with no done events: one input_json_delta with the sanitized args appears before content_block_stop, and the contract checker passes.
- A Read call whose arguments exist only in response.output: the args are emitted.
- Existing Read sanitizing and Responses tests are unchanged.

**Source**

backlog.md 'Deferred items' (minor observation: Responses Read-tool arg flush on early response.completed)

<a id="fu-34"></a>

### FU-34 — Drop non-default temperature/top_p for OpenAI reasoning models on Chat Completions (and Responses) upstreams

- **Area**: PROXYXFORM (src-tauri/src/proxy/providers/transform.rs, transform_codex_chat.rs, transform_responses.rs)
- **Type**: fix · **Priority**: P3 · **Effort**: S

**Evidence**

Checked at 83f6c07.
- transform.rs:266-273 already switches to max_completion_tokens for the o-series and GPT-5 (uses_max_completion_tokens :160 = supports_reasoning_effort :140-147). But :276-281 copy temperature and top_p unconditionally, and transform_codex_chat.rs:303-307 does the same.
- The Anthropic→Responses transform also copies both (transform_responses.rs:223-228). Only the Codex OAuth branch strips them (:314-318).
- PROXYXFORM-11 Risks lists 'GPT-5 also rejects non-default temperature on Chat Completions' as out of scope.
- The Codex→Anthropic transform already drops sampling params its target cannot accept (transform_codex_anthropic.rs:364-371).
- No forwarder rectifier strips these params after a 400 (only thinking/budget rectifiers exist).

**Problem**

An Anthropic or Codex request with temperature or top_p other than 1 (for example 0, 0.2 or 0.7) is routed to a gpt-5* or o* model on an openai_chat or openai_responses upstream. OpenAI rejects it with HTTP 400 ('Only the default (1) value is supported' / 'Unsupported parameter'). Failover cannot help, because every attempt sends the same body. Codex CLI does not normally send temperature, so the exposure is mainly Anthropic clients that do.

**Proposal**

Add `pub(crate) fn rejects_sampling_params(model: &str) -> bool`, true when supports_reasoning_effort(model) holds and the lowercased model does not contain "-chat". In anthropic_to_openai, the Codex Responses→Chat transform and anthropic_to_responses (non-OAuth branch), when it returns true, omit temperature/top_p unless the value equals 1 or the outbound reasoning_effort is explicitly "none". GPT-5.1+ accepts sampling params at effort none. Log at debug level. gpt-5-chat-latest, gpt-4o and provider-prefixed names such as openai/gpt-5 keep today's behaviour.

**Acceptance criteria**

- gpt-5, gpt-5.1 and o3 with temperature 0.2 and no reasoning_effort "none": no temperature is sent. With temperature 1, it is kept.
- gpt-5-chat-latest, gpt-4o, deepseek-chat and openai/gpt-5 keep temperature and top_p.
- top_p behaves the same, on the Codex Responses→Chat and Anthropic→Responses paths too.
- Existing max_completion_tokens and Codex OAuth stripping tests pass unchanged.

**Source**

PROXYXFORM-11 Risks ('Out of scope: GPT-5 also rejects non-default temperature on Chat Completions')

<a id="fu-35"></a>

### FU-35 — Choose the native startup dialogs' language from settings.language or the system locale (as the tray does), and add zh-TW and ja texts

- **Area**: SHELL
- **Type**: i18n · **Priority**: P3 · **Effort**: S

**Evidence**

src-tauri/src/lib.rs:1911-1917: `is_chinese_locale()` checks `LANG`, then `LC_ALL`, then `LC_MESSAGES` for a `zh` prefix. It is the only language switch for show_migration_error_dialog (lib.rs:1921), show_database_init_error_dialog (lib.rs:1972) and SHELL-08's show_missing_config_dir_dialog (lib.rs:2070-2125). Each has zh and en text only. The tray already reads settings.language first and falls back to sys_locale (tray.rs:67-93 map_locale_to_tray_language / detect_system_tray_language, tray.rs:594-597). That order mirrors the frontend getInitialLanguage (src/i18n/index.ts:13-60). settings.json lives at the fixed path ~/.cc-switch/settings.json (settings.rs:627-633), independent of the app_config_dir override. Note: get_settings() lazily initialises the store through load_from_path (settings.rs:724ff). On a damaged file that writes `.invalid-`/`.corrupt-` backups into ~/.cc-switch.

**Problem**

GUI launches on Windows and macOS (Explorer, Start menu, Finder, login items) usually have no LANG, so Chinese-speaking users there always get English startup dialogs ('Data Directory Unavailable', DB init or migration failure), even when their UI language is Chinese. An explicit settings.language is ignored. zh_TW users get Simplified Chinese and ja users get English. The precedence is also wrong: LC_ALL should override LANG.

**Proposal**

Move the tray's locale mapping into a shared `pub(crate) fn resolve_ui_language(setting: Option<&str>, system_locale: Option<&str>) -> &'static str` and use it from both the tray and lib.rs, with sys_locale::get_locale(). The migration and DB-init dialogs run after session init and can use crate::settings::get_settings().language. The missing-config-dir dialog runs before the user may choose Exit, so it must not initialise the settings store. Its repair side effects would write into the default data dir that SHELL-08 promises not to touch. Instead it reads the `language` key read-only from ~/.cc-switch/settings.json (serde_json::Value, any error means None). Replace is_chinese_locale with a small per-language text table for the three dialogs (zh, zh-TW, ja, en), including the button labels passed to map_missing_dir_dialog_result. Delete is_chinese_locale.

**Acceptance criteria**

`grep -rn "is_chinese_locale\|var(\"LANG\")" src-tauri/src` returns nothing. Unit tests for resolve_ui_language: an explicit setting wins; zh-HK/zh-Hant map to zh-TW; ja-JP maps to ja; en-US maps to en; no locale gives the same fallback as the tray. Each dialog has text for all four languages. The missing-dir dialog path does not call get_settings(). The map_result_* tests pass with the localised Retry/Use-default labels. `cargo test --lib` and clippy are clean.

**Source**

B12 impl followups (SHELL-08: 'native-dialog strings are zh/en only ... zh-TW and ja would need a shared Rust-side locale helper'). Re-verified at 83f6c07, plus the pre-session side-effect constraint from the B12 review.

<a id="fu-36"></a>

### FU-36 — Queue deep-link parse errors like import requests so the error toast survives cold start and lightweight mode, and drop the raw URL from the deeplink-error payload

- **Area**: SHELL
- **Type**: fix · **Priority**: P3 · **Effort**: S

**Evidence**

src-tauri/src/lib.rs:137-151: on a parse error, handle_deeplink_url only emits `deeplink-error` with `{"url": url_str, "error": ...}`. Nothing is queued: deeplink/pending.rs:19-21 holds only DeepLinkImportRequest. Two paths emit before DeepLinkImportDialog has registered its listener (src/components/DeepLinkImportDialog.tsx:146-152): the cold-start pickup at the end of setup (lib.rs:1228-1252), and the lightweight-mode single-instance path and on_open_url (lib.rs:236-247, 896-906), which rebuild the webview and emit right away. The mount-time drain (DeepLinkImportDialog.tsx:155-159) pulls only import requests. The listener runs `console.error("Deep link error:", event.payload)`, which prints the raw URL, and the DeeplinkError type carries `url` (DeepLinkImportDialog.tsx:23-26). The parser's error strings (deeplink/parser.rs) do not embed the full URL, so they are safe to queue.

**Problem**

SHELL-01 made import requests survive cold start and lightweight mode, but parse errors still use the fire-and-forget event. A malformed or unsupported link that starts the app, or arrives while it is in lightweight mode, shows the window (focus_main_window=true) but never shows the 'deeplink.parseError' toast. The user clicks the link, the app opens, and nothing happens. Separately, the raw URL, which may contain an apiKey, is still sent to the webview and logged to its console, although SHELL-02 redacted every Rust log line.

**Proposal**

In deeplink/pending.rs, add a bounded (5) poison-tolerant FIFO of error strings with push_pending_error / drain_pending_errors. In the Err arm, push `e.to_string()` before emitting. Add the command `take_pending_deeplink_errors() -> Vec<String>`, register it, and wrap it as deeplinkApi.takePendingDeeplinkErrors(). In DeepLinkImportDialog, treat `deeplink-error` as a signal only: drain errors when it fires and once after both listen() calls resolve, with one toast per error. Remove `url` from the emitted payload and from the DeeplinkError type, and log only the error text.

**Acceptance criteria**

Rust: the error queue drains in FIFO order exactly once and holds at most 5 entries. Vitest: mounting with a queued error shows the parseError toast once; an event plus the mount-time drain for the same error shows exactly one toast. `grep -n '"url": url_str' src-tauri/src/lib.rs` returns nothing. `cargo test --lib deeplink`, `pnpm test:unit` and `pnpm typecheck` pass.

**Source**

B11 impl followup 1 and the B11 review's 'Follow-ups that still apply' (the deeplink-error payload carries the raw URL). Re-verified at 83f6c07: the same event is also lost at cold start and in lightweight mode (the SHELL-01 gap on the error path).

<a id="fu-37"></a>

### FU-37 — Route 'Restart now' through restart_process so the consumed cold-start deep link is not re-executed, and close the Windows-updater replay gap with a one-shot marker file

- **Area**: SHELL
- **Type**: fix · **Priority**: P3 · **Effort**: M

**Evidence**

src-tauri/src/commands/settings.rs:218-233: restart_app calls `app.restart()`. That re-executes with the original argv (tauri-2.10.3 src/process.rs:83 `Command::new(path).args(env.args_os.iter().skip(1))`). Only restart_process strips the link (lib.rs:2255-2261 `strip_deeplink_args`), so the two in-app restart paths differ. Windows update (settings.rs:276-293) uses `app.updater_builder()`, which copies env.args_os into the pub(crate) current_exe_args (tauri-plugin-updater-2.10.0 lib.rs:86-89; UpdaterBuilder::new and current_exe_args are pub(crate), so there is no public override). updater.rs:797-824 passes them as `LAUNCHAPPARGS` to msiexec, launched with ShellExecuteW. In src-tauri/wix/per-user-main.wxs:85,362, LaunchApplication is an impersonated EXE custom action scheduled After InstallFinalize in the execute sequence, so it most likely runs without the app's environment and the CC_SWITCH_COLD_DEEPLINK_DONE marker. deeplink/cold_start.rs:28-33 records this as a known gap.

**Problem**

(b) is the user-visible part. After a cold start from a deep link, an in-app update on Windows relaunches the app with the same ccswitch:// URL, probably without the marker. The import dialog for the already-imported link then reopens, even with silent startup, and confirming it creates a duplicate provider, MCP server, prompt or skill. (a) 'Restart now' after a data-dir change re-executes with `ccswitch://...apiKey=...` still in argv. The inherited marker blocks the replay, but the key stays in the new process's command line (/proc/&lt;pid>/cmdline on Linux). The original process already carried the same argv, so (a) is mainly a consistency and defense-in-depth fix: two restart paths with different argv hygiene.

**Proposal**

(1) In restart_app, after save_window_state_before_exit and cleanup_before_exit, call `crate::restart_process(&app)` instead of `app.restart()`, as install_update_and_restart already does on macOS/Linux. Update the comment: the RESTART_EXIT_CODE path is no longer used by the backend, and classify_exit_request can keep its arm. This step can land on its own. (2) Windows only, before `update.install`: if `argv_cold_start_deeplink(&std::env::args_os().collect::<Vec<_>>())` is Some, write the one-shot file `~/.cc-switch/.cold-deeplink-consumed` containing `<sha256>\n<unix_secs>` with private permissions. In the setup tail, read and then delete that file. If it is at most 15 minutes old, treat its hash as an extra inherited marker for should_handle_cold_start. Put the parse and age check in the pure function `persisted_cold_start_marker(content: &str, now_secs: u64) -> Option<String>`.

**Acceptance criteria**

`grep -rn "app.restart()" src-tauri/src` returns nothing, and restart_app goes through restart_process, so the restarted argv has no ccswitch:// argument. Unit tests for persisted_cold_start_marker: a valid recent file returns its hash; a stale, malformed, empty or future-dated file returns None. The setup tail deletes the marker file whether or not it applies. The existing cold_start tests and `restart_does_not_replay_the_consumed_cold_start_deeplink` still pass. The 'Known gaps' doc in cold_start.rs is updated. The Windows CI job is green.

**Source**

Post-merge audit SHELL:1, fix 2c3b17a/4142bb6 (residual risk recorded in the 'Known gaps' doc of deeplink/cold_start.rs), SHELL-01. Re-verified at 83f6c07 against the updater 2.10.0 and WiX template sources.

<a id="fu-38"></a>

### FU-38 — Skip the Linux autostart self-heal in debug builds so `tauri dev` cannot repoint the user's login entry to target/debug

- **Area**: SHELL
- **Type**: fix · **Priority**: P3 · **Effort**: S

**Evidence**

src-tauri/src/lib.rs:1176-1182 spawns `auto_launch::refresh_linux_autostart_if_stale()` under `#[cfg(target_os = "linux")]` only. auto_launch.rs:182-209 rewrites ~/.config/autostart/CC Switch.desktop to the current exe (enable_auto_launch) whenever the entry exists and its Exec differs. auto_launch.rs has no debug_assertions guard. The only debug guards in src-tauri/src are lib.rs:861/878, for Windows deep-link registration. Nothing else repoints the entry: the frontend calls set_auto_launch only when the setting changes (src/hooks/useSettings.ts:201-207, 321-327).

**Problem**

A contributor on Linux who enabled autostart in the installed release and runs `pnpm tauri dev` gets the login entry rewritten to `<repo>/src-tauri/target/debug/cc-switch`. At the next login the debug binary starts instead of the release app and loads the devUrl, which shows a dead localhost page. This lasts until the release app is launched again and repoints the entry. The B12 reviewer flagged it, and it is still unguarded.

**Proposal**

At the top of refresh_linux_autostart_if_stale, when `cfg!(debug_assertions)` is set, log a debug line and return `Ok(false)`. The cfg! macro keeps the function compiled, so no new dead_code warnings appear. Leave the explicit enable/disable commands unchanged, so developers can still toggle autostart on purpose.

**Acceptance criteria**

In a debug build, refresh_linux_autostart_if_stale returns Ok(false) without reading or writing the autostart file (code inspection: the early return comes before any fs access). Release behaviour and the existing auto_launch tests are unchanged. `cargo clippy -- -D warnings` is clean.

**Source**

B12 review summary follow-up 1 (SHELL-04). Re-verified at 83f6c07.

<a id="fu-39"></a>

### FU-39 — Fall back to the npm packument only after an HTTP or body failure, not after a transport timeout (a blackholed registry stalls each About-page tool card for 20-30 s)

- **Area**: SHELL
- **Type**: perf · **Priority**: P3 · **Effort**: S
- **Related backlog ticket**: SHELL-17 — SHELL-17 moves fetch_npm_dist_tags and the other registry-fetch helpers verbatim into commands/misc/tool_versions.rs. Not a duplicate. If SHELL-17 lands first, make this change in the new file.

**Evidence**

src-tauri/src/commands/misc.rs:949-966: fetch_npm_dist_tags always retries with the full packument when fetch_npm_dist_tags_endpoint returns None. That function (misc.rs:968-984) folds connect and timeout errors, non-2xx responses and bad bodies into the same None. Each request has REGISTRY_TIMEOUT = 10 s (misc.rs:923). For opencode a GitHub request follows (misc.rs:790-798). get_single_tool_version_impl returns the local version only together with the latest version (misc.rs:725-815). AboutSection loads each tool with its own get_tool_versions call in parallel (src/components/settings/AboutSection.tsx:330-364), so each card waits for its own chain. Backlog SHELL-17 will move these functions verbatim into commands/misc/tool_versions.rs; this change applies there if SHELL-17 lands first.

**Problem**

When registry.npmjs.org is blackholed or filtered, or a configured proxy accepts connections and then hangs, each npm tool card waits 10 s for dist-tags and then 10 s more for the packument, which fails the same way. opencode waits another 10 s for GitHub. Until then the About page cannot show even the installed local versions. A plain offline machine (DNS or connect refused) fails fast, so the stall needs a network that drops packets or a slow one. The packument fallback only helps when the dist-tags endpoint itself is unusable (non-2xx or an unexpected body).

**Proposal**

Make fetch_npm_dist_tags_endpoint return `Result<Map<..>, DistTagsFailure>` with two cases. `Transport` covers a send() error, or a body-read error where `is_timeout()` is true. `Unusable` covers a non-2xx status or a body that does not parse to the expected object. fetch_npm_dist_tags tries the packument only on Unusable. Put the decision in the pure function `fn should_try_packument(f: &DistTagsFailure) -> bool`. Keep the GitHub fallback for opencode, since a different host may still be reachable.

**Acceptance criteria**

Unit test: should_try_packument is false for Transport and true for Unusable. Code inspection: the packument request runs only on the Unusable branch. The ToolVersion payload and REGISTRY_TIMEOUT are unchanged. The existing npm_dist_tags_url / dist_tags_from_endpoint_body / pick_latest_version tests pass. `cargo test --lib commands::misc` and clippy are clean.

**Source**

B13 impl followup 4 and review summary (SHELL-09: 'npm checks can take up to 20s when the registry is unreachable'). Re-verified at 83f6c07; the 'offline' wording is narrowed to blackholed or filtered networks.

<a id="fu-40"></a>

### FU-40 — Add CHANGELOG entries for the auto-upload remote-changed guard and the S3 key and path-validation changes

- **Area**: SYNC: CHANGELOG.md (docs/release-notes when the version is cut)
- **Type**: docs · **Priority**: P3 · **Effort**: S

**Evidence**

CHANGELOG.md:8: the newest section is `[3.17.0] - 2026-07-13`. There is no Unreleased section and no entry for these changes; the only S3 entry is the original feature at :250. Code: services/webdav_sync.rs:87-119 and s3_sync.rs (`upload_auto` refuses with `sync.remote_changed`); src-tauri/src/services/s3.rs:61-92 (`encode_key`/`build_object_url` now percent-encode reserved characters); src-tauri/src/settings.rs:276-293 (`.`/`..` segments rejected with `s3.path.dot_segment`). Ticket text: SYNC.md:814-818 (SYNC-11 Risks: "mention this in the changelog") and SYNC.md:579-581 (SYNC-08 Risks). The commit messages already describe the compat effects (eba893f "Note: profiles/roots containing reserved characters ... must upload again"). This repo writes CHANGELOG at release time (c154d30 chore(release)), so this is a release-time reminder.

**Problem**

Users are not told about these behaviour changes.
- Auto-upload now stops with "remote changed" once another device has uploaded, and stays stopped until a manual download or upload. A device that enables auto-sync against an existing remote starts in that state. This affects every multi-device auto-sync user.
- Correction to the original claim about S3 keys: per eba893f, profiles or roots with `+ ! $ & ' ( ) * , ; = : @ [ ] |` used to get 403 SignatureDoesNotMatch, and `#`/`?` made db.sql, skills.zip and manifest.json collide in one object. Those setups never synced successfully, so nothing that worked is lost and working setups do not split silently. The affected users only need one fresh upload, and the old collided object is left orphaned.
- Configs with `.`/`..` segments in remote_root or profile used to work (they pointed at a different prefix or bucket) and now fail validation. Those users must change the setting.

**Proposal**

Add a `## [Unreleased]` section, or hand these notes to the release author, with these entries:
(a) Changed: auto-upload now pulls before it pushes. It skips when another device changed the remote, and the user resolves this with a manual download or upload.
(b) Fixed: S3 object keys are now encoded per SigV4. Profiles or roots with reserved characters, which previously failed with 403 or collided, now work after one fresh upload.
(c) Changed: `.`/`..` segments in S3 remote_root/profile are rejected; rename the setting.
(d) Optional: a sync download now keeps unmanaged and hidden skills (SYNC-09).
Copy the entries into docs/release-notes for the next version.

**Acceptance criteria**

CHANGELOG.md (or the next release notes) describes the remote-changed auto-upload behaviour and how to resolve it, the S3 reserved-character fix with the one-time re-upload, and the dot-segment validation error. Docs only; no code change.

**Source**

B14 impl follow-up 1 and B14 review summary; SYNC-11 Risks/compat; SYNC-08 Risks/compat

<a id="fu-41"></a>

### FU-41 — Serialize SkillService SSOT mutations with the shared sync lock

- **Area**: SYNC: src-tauri/src/commands/skill.rs, services/profile.rs, services/skill.rs, services/sync_protocol.rs
- **Type**: fix · **Priority**: P3 · **Effort**: M

**Evidence**

src-tauri/src/services/sync_protocol.rs:122-123: "The lock does not cover `SkillService` install/uninstall ... That gap is known and not handled here." SYNC.md:741-742 (SYNC-10 known gap, deferred). None of these SSOT-mutating entry points takes `sync_protocol::sync_mutex()`:
- commands/skill.rs: install_skill_unified :52, uninstall_skill_unified :69, restore_skill_backup :77, toggle_skill_app :89, import_skills_from_apps :110, update_skill :148, migrate_skill_storage :162, legacy install_skill_for_app :221, legacy uninstall_skill_for_app :275, install_skills_from_zip :328;
- services/profile.rs:428, where ProfileService::apply calls `SkillService::toggle_app`.
services/webdav_sync/archive.rs:233-258: the preserve loop reads the SSOT once, then runs `rename(ssot, bak)`. archive.rs:198-211: if both `rename(staging, ssot)` and the rollback `rename(bak, ssot)` fail, the staging and bak dirs are both kept and the call returns an error. services/skill.rs:802-813: `get_ssot_dir()` runs `create_dir_all` on the SSOT. `recover_interrupted_ssot_swap` skips backups whose nonce starts with this process's pid (:700, :713-715).

**Problem**

A skill install, import, restore or uninstall that runs during a sync download can do two kinds of damage.
(a) It copies a skill into the SSOT after the preserve loop has read it. The new dir is then renamed into `skills.bak-<nonce>`, which `commit()` deletes, so the install is lost.
(b) It recreates the SSOT through `get_ssot_dir()` between the two renames and copies a skill into it. Rust's `fs::rename` replaces an empty directory on unix, and on Windows 10 1607+ with NTFS, but it fails when the target is not empty. On older Windows or file systems without FileRenameInfoEx it fails even when the target is empty. So the final rename and the rollback both fail. The SSOT is left holding only the new skill, and every other skill sits in `.skills.incoming-*` / `skills.bak-*`. Nothing recovers them until restart, because own-pid backups are skipped. A later auto-upload would publish that nearly empty skills.zip, and SYNC-09 restore would then remove those managed skills on other devices.
The reverse also happens: an upload can zip a skill while it is still being copied. The window is narrow, but the damage spreads to other devices.

**Proposal**

1. Make the SSOT-mutating skill commands async and run their service call as `run_with_sync_lock(run_blocking(...))`. This covers install (unified and legacy), install_from_zip, uninstall (unified and legacy), update, restore_from_backup, import_from_apps, migrate_storage and toggle_skill_app. Lock the whole command; a sync may then wait for an in-flight install, which the 60 s download timeout bounds. As a side benefit, the sync commands stop running on the main thread.
2. Take the lock around the skills toggles in `ProfileService::apply`, at its command entry point, not inside the service.
3. Keep the rule that only entry points lock: services/skill.rs never takes the lock.
4. Remove the "known gap" paragraph from the `sync_mutex` doc comment.

**Acceptance criteria**

- `#[tokio::test]`: while a test holds `sync_mutex()`, the uninstall and install-from-zip command futures do not complete; they complete after the guard is dropped (same pattern as `shared_lock_serializes_webdav_and_s3_operations`).
- Every SSOT-mutating skill command, and the profile-apply entry point, goes through `run_with_sync_lock` (checked by grep), and no function in services/skill.rs locks.
- The sync_mutex doc no longer lists the gap.
- `cargo test --lib services::skill`, `--test skill_sync` and `--lib sync_protocol` pass, and clippy is clean.

**Source**

SYNC-10 Risks (known gap, deferred); B14 impl follow-up 3 and review summary; B15 impl follow-up 3 and review summary; AUDIT-SYNC fix c632531 (documents the gap as open)

<a id="fu-42"></a>

### FU-42 — Do not fail SQL export when the target file system rejects chmod

- **Area**: SYNC (SYNC-18): src-tauri/src/database/backup.rs, src-tauri/src/config.rs
- **Type**: fix · **Priority**: P3 · **Effort**: S

**Evidence**

src-tauri/src/database/backup.rs:134-149: `export_sql` writes the user-chosen target with `config::OWNER_ONLY_FILE`, which is `FileMode::Force(0o600)` (config.rs:324-327). config.rs:556-561: `chmod_failure_is_fatal` returns true for every `Force(_)`, and config.rs:667-676 then returns the chmod error, aborting the write. Before SYNC-18 (base 27ef8d7), the export used `config::atomic_write`: a new file got no chmod, and an existing file's chmod error was ignored. backup.rs:466-467: `backup_database_file_protecting` calls `config::create_private_dir_all(&backup_dir)?`, which passes any chmod error up (config.rs:361-364). Meanwhile `Database::init` restricts the dir and the DB only best-effort (`restrict_mode_best_effort`, database/mod.rs:86-90, :119, :127).

**Problem**

On Linux FUSE mounts that return ENOTSUP for chmod, chiefly GVFS (SMB/MTP/online-account mounts that the GTK file chooser offers), "Export SQL" now fails with an I/O error. The same export worked before SYNC-18. vfat/exfat, CIFS and ntfs-3g silently accept chmod and are not affected. AUDIT-CONFIG fix 2e4004c deliberately kept Force fatal for secret files that cc-switch owns; a user-chosen export path was not considered. Correction to the original claim: SYNC-18 explicitly requires `backups/` to be 0700, and its note "override directories are not chmod-ed" covers only the override dir itself. The fatal backups-dir chmod is therefore per ticket. It is only inconsistent with init's best-effort chmod, and it matters only if the DB itself sits on such a mount, which is unlikely.

**Proposal**

1. Add a best-effort private mode, e.g. `FileMode::PreferPrivate(0o600)`. The temp file is still created 0600 (`temp_create_mode`), and a failed final chmod only logs a warning; `chmod_failure_is_fatal` returns false for this mode.
2. Use it in `export_sql`. Keep `OWNER_ONLY_FILE` (fatal) for files inside the app config dir.
3. Optional, for consistency with `Database::init`: in `backup_database_file_protecting`, create the backups dir with a variant that warns when the 0700 chmod fails. Backup files keep `create_new` with mode 0600.

**Acceptance criteria**

- Using `config::with_failing_final_chmod`, `export_sql` succeeds and writes the full dump, both to a new path and over an existing 0644 file.
- The policy-table test `chmod_failure_is_fatal_only_for_requested_private_modes` gains a row for the new mode (not fatal).
- `export_sql_is_owner_only_even_when_overwriting` and `backup_file_and_dir_are_owner_only` still pass on a normal file system.
- `failed_chmod_still_fails_newfile_creation_and_force_writes` still passes.
- If step 3 is done: a failing backups-dir chmod (via a test hook or a pure policy function) no longer makes `backup_database_file` return Err.

**Source**

SYNC-18 (B23); B05 impl follow-up 4 and B05 review (1aa2032: explicit NewFile/Force still enforced); AUDIT-CONFIG fix 2e4004c (Force kept fatal)

<a id="fu-43"></a>

### FU-43 — Map INVALID_SKILL_DIRECTORY to a localized skills error and guard that every backend skill error code is mapped

- **Area**: SYNC / FRONTEND (src/lib/errors/skillErrorParser.ts, src/i18n/locales/*, src-tauri/src/services/skill.rs, tests/lib/skillErrorParser.test.ts)
- **Type**: i18n · **Priority**: P3 · **Effort**: S

**Evidence**

Checked at 83f6c07.
- src-tauri/src/services/skill.rs emits format_skill_error("INVALID_SKILL_DIRECTORY", …, Some("checkZipContent")) at four sites:
  - :905-911 and :916-921: an unsafe or invalid discovered skill directory (context key `directory`);
  - :1021-1027: a directory that canonicalizes outside the temp dir (context key `directory`);
  - :3092-3097: a ZIP install name that cannot be sanitized (context key `zip` instead).
- src/lib/errors/skillErrorParser.ts:31-46 (getErrorI18nKey) has no entry for this code, so it falls back to skills.error.unknownError ("Unknown error", en.json:2295).
- No invalid-directory key exists in any locale, and no locale string uses {{zip}}.
- Every other code passed to format_skill_error in services/skill.rs and commands/skill.rs:248-249 (SKILL_NOT_FOUND) is mapped.
- The error reaches users through:
  - SkillsPage discovery install (formatSkillError, SkillsPage.tsx:264);
  - UnifiedSkillsPanel install and ZIP install (describeSkillError, UnifiedSkillsPanel.tsx:139).
- tests/lib/skillErrorParser.test.ts covers ARCHIVE_TOO_LARGE and the unknown fallback, but has no completeness guard.

**Problem**

In three cases the user sees "Unknown error" plus the "check ZIP content" suggestion:
- installing a discovered skill whose directory is unsafe or invalid;
- a directory that canonicalizes outside the temp dir;
- a ZIP whose install name cannot be sanitized.

The user is not told which directory or ZIP was rejected. The ZIP case also uses a different context key from the other three call sites. Nothing stops a new backend code from silently ending up in the same state.

**Proposal**

- Use one context key, `directory`, at all four call sites. The ZIP case passes the zip path or stem.
- Add `INVALID_SKILL_DIRECTORY: "skills.error.invalidSkillDirectory"` to the mapping, and add the key in en/zh/zh-TW/ja ("Invalid skill directory: {{directory}}").
- Add a node-environment guard test, in tests/lib/skillErrorParser.test.ts or a sibling file. It reads src-tauri/src/services/skill.rs and src-tauri/src/commands/skill.rs, extracts every `format_skill_error(\s*"CODE"` literal, and asserts that each code has a mapping. For this, export the mapping or expose it through a helper.

**Acceptance criteria**

- formatSkillError on '{"code":"INVALID_SKILL_DIRECTORY","context":{"directory":"../x"},"suggestion":"checkZipContent"}' returns a description that contains "../x" and not "Unknown error".
- The ZIP call site's message shows the zip path.
- Every INVALID_SKILL_DIRECTORY call site uses the `directory` key (checked by grep).
- The guard test fails if any code is removed from the mapping.
- The localeParity and dynamic/used-key tests pass, as does pnpm typecheck.

**Source**

B15 impl follow-up 5 and B15 review summary (gap that predates this work, noted during SYNC-03). Found by both the SYNC and FRONTEND triage.

<a id="fu-44"></a>

### FU-44 — Fix the deep-link manual's MCP and prompt examples and document the SYNC-07 import rules

- **Area**: SYNC: docs/user-manual/{en,zh,ja}/5-faq/5.3-deeplink.md
- **Type**: docs · **Priority**: P3 · **Effort**: S

**Evidence**

5.3-deeplink.md:110 and :234 (all three locales) pass MCP `config` as URL-encoded raw JSON `{"command":"uvx",...}`, without the `mcpServers` wrapper and with a `name` that the parser ignores (parser.rs:295 sets `name: None` for mcp). src-tauri/src/deeplink/mcp.rs:99 base64-decodes `config` (deeplink/utils.rs:30-75 tries only base64 alphabets), and :107-114 require an `mcpServers` object. :116 passes the prompt `content` as URL-encoded text, while deeplink/prompt.rs:47 base64-decodes it. The parameter tables (:76 prompt `content`, :83 MCP `config` "JSON format", :84 `enabled` "Whether to enable") do not say base64. Since SYNC-07, `enabled=false` stores new MCP servers with every app off and leaves existing ones untouched, while a missing `enabled` enables them for the listed apps (deeplink/mcp.rs:60-66, :120-121). Invalid ids or specs are reported in `failed` (:37-58).

**Problem**

Links built from the manual's MCP and prompt examples fail with an invalid-base64 error. Link authors also cannot learn that `enabled=false` only stores MCP servers, or that a missing `enabled` enables them for the listed apps.

**Proposal**

Replace the examples with base64 of `{"mcpServers":{"fetch":{"command":"uvx","args":["mcp-server-fetch"]}}}` and base64-encoded prompt content, and drop `name` from the MCP examples. Document the `config` and `content` encoding (base64, then URL-escaped), the MCP `enabled` rules (false = store only; missing = enable for the listed apps), and the validation and `failed` reporting. Update en, zh and ja.

**Acceptance criteria**

- A test in src-tauri/src/deeplink/tests.rs parses and imports the exact MCP and prompt example URLs copied from the en manual and succeeds (test home with `~/.claude/` pre-created).
- The MCP and prompt parameter rows state the encoding and the `enabled` rules in all three languages.

**Source**

B11 impl follow-up 4 (SYNC-07)

<a id="fu-45"></a>

### FU-45 — Merge the WebDAV and S3 auto-sync workers into one generic worker

- **Area**: SYNC: src-tauri/src/services/{webdav,s3}_auto_sync.rs, commands/{webdav,s3}_sync.rs
- **Type**: refactor · **Priority**: P3 · **Effort**: M

**Evidence**

services/webdav_auto_sync.rs and s3_auto_sync.rs are both 286 lines. With webdav/s3 renamed, they differ in only 3 lines (the import alias at :12, and :120 and :127). Both define the same functions: should_trigger_for_table (:43), auto_sync_wait_duration (:65), persist_auto_sync_error (:82), emit_auto_sync_status_updated (:88), run_auto_sync_upload (:106) and run_worker_loop (:179). commands/webdav_sync.rs and commands/s3_sync.rs both define persist_sync_error (:14), the *_not_configured / *_disabled errors, require_enabled_* (:46 / :41), a per-transport mutex wrapper and map_sync_result (:80 / :75). The SYNC-08 review fix 7ba75af had to be applied to both workers. SYNC.md:753-756 deferred this refactor until SYNC-08 and SYNC-15 had landed, and both have now landed. It is not in backlog.md.

**Problem**

Every behaviour change has to be made twice and kept in step by hand: lock ordering, error persistence, and the payload change in the auto-sync toast ticket.

**Proposal**

Add services/auto_sync.rs with an `AutoSyncTransport` trait: event name, settings load, enabled check, status persistence and `upload_auto`. Add one generic worker loop, `start_worker::<T>`, and `notify_db_changed::<T>`. Keep the per-transport channels and suppression guards, so S3 still mirrors a WebDAV download. Keep the current public functions as thin wrappers, so the call sites in database/mod.rs and lib.rs do not change. Optionally move the shared command helpers into commands/sync_common.rs.

**Acceptance criteria**

- The existing auto-sync tests pass, run against both transports.
- Each transport worker file shrinks to under 60 lines.
- The per-transport suppression behaviour is unchanged (existing tests).
- `cargo test --lib auto_sync` and `cargo clippy -- -D warnings` pass.

**Source**

SYNC-10 Review notes (refactor deferred until after SYNC-08/15); B14 impl follow-up 3 and B14 review summary
