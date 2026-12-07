# SHELL — App startup, tray, deep-link plumbing, autostart, terminal launch, updater, misc commands

Reviewed tickets selected for the v3.19 development phase. Each ticket was drafted by an area auditor (carried backlog items were re-validated against the code at commit `8e8ebd9`), checked by two independent adversarial skeptics, then ruled on and amended by a design reviewer. The **Review notes** of a ticket override its proposal where they differ. Line numbers refer to `8e8ebd9`.

| Ticket | Batch | Type | Priority | Effort | Title |
|---|---|---|---|---|---|
| [SHELL-06](#shell-06) | C06 (wave 2) | perf | P2 | S | Take only a shared lock in the Copilot/Codex device-flow poll commands so logins don't stall proxied traffic |
| [SHELL-29](#shell-29) | C06 (wave 2) | fix | P2 | S | Keep launchOnStartup in sync with the OS when enabling or disabling autostart fails |
| [SHELL-13](#shell-13) | C14 (wave 1) | fix | P2 | S | Clamp and leniently load the connectivity-check config (timeout 0, unbounded retries, corrupt JSON) |
| [SHELL-27](#shell-27) | C19 (wave 1) | refactor | P3 | S | Share one Linux terminal candidate table and spawn loop, and resolve terminal executables in-process instead of spawning which |
| [FU-35](#fu-35) | C20 (wave 1) | i18n | P3 | S | Choose the native startup dialogs' language from settings.language or the system locale, and add zh-TW and ja texts |
| [FU-09](#fu-09) | C20 (wave 1) | fix | P2 | S | Restore the taskbar button when the single-instance callback shows the main window, using one shared show_main_window helper |
| [SHELL-14](#shell-14) | C21 (wave 1) | devex | P2 | S | Keep the previous session's log, bound log and crash.log size, and stop setting RUST_BACKTRACE process-wide |

---

<a id="shell-06"></a>

### SHELL-06: Take only a shared lock in the Copilot/Codex device-flow poll commands so logins don't stall proxied traffic
- **Origin**: backlog SHELL-06
- **Type**: perf
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/commands/copilot.rs, src-tauri/src/commands/auth.rs, src-tauri/src/commands/codex_oauth.rs (doc comment only)
- **Problem**:
  - `CopilotAuthState(pub Arc<RwLock<CopilotAuthManager>>)` (`commands/copilot.rs:14`) and `CodexOAuthState(...)` (`commands/codex_oauth.rs:16`) wrap managers that already synchronise internally. Every field is its own `Arc<RwLock<..>>` (`proxy/providers/copilot_auth.rs:411-432`, `proxy/providers/codex_oauth_auth.rs:223-234`).
  - The four device-flow **poll** sites still take the exclusive outer lock and hold it across the GitHub/OpenAI round trips of `poll_for_token` (`copilot_auth.rs:634-708`; up to three requests). The shared client timeout is 600 s (`proxy/http_client.rs:218`):
    ```rust
    let auth_manager = state.0.write().await;          // commands/copilot.rs:43
    match auth_manager.poll_for_token(&device_code, github_domain.as_deref()).await
    ```
    The four sites: `copilot.rs:43` (`copilot_poll_for_auth`), `copilot.rs:72` (`copilot_poll_for_account`), `auth.rs:121` (Copilot branch of `auth_poll_for_account`, which also calls `get_status()` on the same guard) and `auth.rs:137` (Codex branch). `codex_oauth.rs` has no poll site; it only takes reads, at `:29` and `:72`.
  - Every proxied Copilot / Codex-OAuth request takes `read()` on the same lock (`proxy/forwarder.rs:1236, 1510, 1561, 2451, 2485`). Proxied traffic therefore queues behind each poll. A poll runs at least every 8 s while a login dialog is open (`useManagedAuth.ts:78`, `setInterval` at `:117`).
- **Proposed solution**:
  1. Change exactly the four poll sites to `.0.read().await`.
  2. Keep `.write()` for remove-account, set-default and logout (`auth.rs:243,250,270,277,296,300`; `copilot.rs:105,118,146`). Their exclusivity is load-bearing: `get_valid_token_for_account` checks the token cache before it checks that the account exists (`copilot_auth.rs:714-745`), and a refresh inserts the token after its network call. The outer write lock makes remove and logout wait for in-flight refreshes.
  3. Add doc comments to both state structs. The managers synchronise internally, and the outer write lock is only a barrier against in-flight token refreshes for remove, logout and set-default. Never hold it across network I/O.
  4. Extract `pub(crate) async fn copilot_poll_inner(state: &CopilotAuthState, device_code: &str, domain: Option<&str>) -> Result<Option<GitHubAccount>, CopilotAuthError>` in `copilot.rs` and `pub(crate) async fn codex_poll_inner(state: &CodexOAuthState, device_code: &str)` in `auth.rs`. Each takes a read guard and returns `poll_for_token` unchanged. The three Copilot sites and the Codex site call them. `auth.rs:121` then takes a fresh read guard for `get_status()`. Command names and signatures are unchanged.
- **Acceptance criteria**:
  - The four poll sites use `read()` (directly or via the inner fns).
  - `grep -c "\.0\.write()" src-tauri/src/commands/auth.rs` is 6 (was 8) and `grep -c "\.0\.write()" src-tauri/src/commands/copilot.rs` is 3 (was 5).
  - A poll completes while another task holds a read guard on the same state.
- **Test plan**:
  - `commands/copilot.rs` tests: `#[tokio::test] copilot_poll_does_not_need_exclusive_lock`. Build `CopilotAuthState(Arc::new(RwLock::new(CopilotAuthManager::new(tempdir.path().into()))))` and hold `state.0.read().await`. `tokio::time::timeout(Duration::from_secs(1), copilot_poll_inner(&state, "x", Some("user@host")))` must complete with `InvalidDomain`, because `normalize_github_domain` rejects userinfo before any I/O (`copilot_auth.rs:115-117`).
  - `commands/auth.rs` tests: `codex_poll_does_not_need_exclusive_lock`, the same with `CodexOAuthManager::new(tempdir)` and an unknown device code. That path fails before any I/O (`codex_oauth_auth.rs:324-337`).
  - `cargo test --lib commands::`, `cargo clippy --all-targets -- -D warnings`.
- **Risks / compat**: tokio's `RwLock` is write-preferring. A remove or logout queued behind an in-flight poll still blocks new forwarder readers until the poll ends, as today. Overlapping polls were already possible, and account inserts are keyed by user id. No data change; command names are unchanged.
- **Depends on**: none
- **Prior review notes**: The ticket was narrowed from a blanket `write`→`read` change, which introduced a token-resurrection race. Only the network-bound poll sites change. Tests must not use `remove_account`; use the network-free error paths above.
- **Review notes**: Both skeptics confirmed the problem and the counts (8→6, 5→3). Editor clarifications: the Codex poll lives in `auth.rs`, not `codex_oauth.rs`, which gets only the doc comment. Put `codex_poll_inner` in `auth.rs`. In the `auth.rs` Copilot branch, re-take a read guard for `get_status()` after the poll; do not keep a write guard. Before the fix, holding a read guard makes the test time out; after it, the test passes. Keep it that way, and do not shorten the timeout below 1 s.
- **Verdict**: ACCEPT

---

<a id="shell-29"></a>

### SHELL-29: Keep launchOnStartup in sync with the OS when enabling or disabling autostart fails
- **Origin**: new
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/commands/settings.rs, src/hooks/useSettings.ts, tests/hooks/useSettings.test.tsx
- **Problem**:
  - The frontend saves `launchOnStartup` first and only then asks the OS: `src/hooks/useSettings.ts:198-215` (auto-save) and `:321-335` (full save):
    ```ts
    await saveMutation.mutateAsync(payload);
    if (payload.launchOnStartup !== undefined && payload.launchOnStartup !== data?.launchOnStartup) {
      try { await settingsApi.setAutoLaunch(payload.launchOnStartup); }
      catch (error) { toast.error(t("settings.autoLaunchFailed", ...)); }
    }
    ```
  - The OS call can fail: on macOS the user denies the "System Events" automation prompt for osascript; on Linux `~/.config/autostart` is not writable; on Windows a registry policy blocks it. The persisted flag then stays flipped, so the toggle shows "on" while nothing is registered. `setAutoLaunch` is only called when the value differs from the stored one, so it is never retried. Worse, the form state keeps the new value, so every later auto-save re-sends it.
  - `set_auto_launch` (`commands/settings.rs:349-358`) is `async` but calls the blocking OS work directly on a tokio worker shared with the local proxy. On macOS that is osascript, which can block on the permission prompt. `get_auto_launch_status` (`:783-787`) has no frontend caller.
- **Proposed solution**:
  1. Backend:
     - Add `fn apply_auto_launch(enabled: bool) -> Result<(), AppError>`, which dispatches to `enable_auto_launch`/`disable_auto_launch`.
     - `set_auto_launch` runs it in `tauri::async_runtime::spawn_blocking` and maps a join error to an error string.
     - On failure it persists the **previous** value, `launch_on_startup = !enabled`, via `crate::settings::update_settings_with(|cur| AppSettings { launch_on_startup: !enabled, ..cur.clone() })`. A persist failure is logged, not returned.
     - It then returns the original error string, unchanged in format (`启用开机自启失败: …` / `禁用开机自启失败: …`).
     - Do **not** read the OS state after a failure.
  2. Frontend: in both catch blocks, after the toast:
     - revert the form field with the form setter, `updateSettings({ launchOnStartup: !payload.launchOnStartup })`, not `autoSaveSettings`
     - call `queryClient.invalidateQueries({ queryKey: ["settings"] })` so `data` re-reads the corrected value
- **Acceptance criteria**:
  - A failed enable leaves `launch_on_startup = false` on disk and the toggle shows off. A failed disable leaves `true` and the toggle shows on.
  - Successful calls behave exactly as today.
  - The OS call no longer runs on an async worker.
  - The next unrelated auto-save after a failure does not call `setAutoLaunch` again.
- **Test plan**:
  - Vitest `tests/hooks/useSettings.test.tsx`:
    - Add `setAutoLaunch` to the `@/lib/api` mock, and `invalidateQueries` to the `useQueryClient` mock (`:52-61`).
    - `reverts launchOnStartup and refetches settings when setAutoLaunch fails` (auto-save path). Assert the toast `settings.autoLaunchFailed`, `updateSettings({ launchOnStartup: false })` and `invalidateQueries({ queryKey: ["settings"] })`.
    - The same for the full-save path.
    - `does not revert on success`.
  - Rust: `cargo test --lib commands::settings` (existing tests). A unit test of the failure persist would mutate global settings, so the backend persist is verified by code inspection.
  - `pnpm test:unit`, `pnpm typecheck`, `cargo clippy --all-targets -- -D warnings`.
- **Risks / compat**:
  - The settings file format and the command name and signature are unchanged.
  - An auto-save of another field already in flight when the failure arrives could re-persist the requested value. The frontend revert covers every later save. The race is accepted.
  - No new i18n keys.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 refuted the original "persist the actual OS state" rule. auto-launch 0.5's macOS AppleScript `is_enabled()` returns `Ok(false)` when osascript fails (`macos.rs:162-176`), and calling it runs osascript again. On Linux, a partial enable leaves an empty `.desktop` file that reads as enabled. The editor therefore switched to "persist the previous value (`!requested`)" and dropped the `launch_flag_after_failure(requested, actual)` helper.
  - Skeptic 1: the frontend revert is the essential part; the backend persist keeps disk consistent so `data` matches after the refetch.
  - Do not add a startup reconciliation with the OS (out of scope).
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="shell-13"></a>

### SHELL-13: Clamp and leniently load the connectivity-check config (timeout 0, unbounded retries, corrupt JSON)
- **Origin**: backlog SHELL-13
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/services/stream_check.rs, src-tauri/src/database/dao/stream_check.rs, src/components/usage/ConnectivityCheckConfigPanel.tsx, tests/components/ConnectivityCheckConfigPanel.test.tsx (new)
- **Problem**:
  - `StreamCheckConfig` (`services/stream_check.rs:38-61`) has no `#[serde(default)]`; its defaults are 8 s, 1 retry and 6000 ms. It is saved and used unchecked:
    - `parseNum` accepts any integer (`ConnectivityCheckConfigPanel.tsx:50-53`).
    - The HTML `min`/`max` attributes do not constrain typed input, because `handleSave` posts directly.
    - The command saves the value as-is (`commands/stream_check.rs:116-127`), and the DAO getter returns stored values unvalidated (`database/dao/stream_check.rs:43-49`, save at `:68-72`).
  - The service uses the values directly: `for attempt in 0..=config.max_retries` (`:96`) and `Duration::from_secs(config.timeout_secs)` (`:147`). The effects:
    - `timeoutSecs: 0` fails every request at once, and `should_retry` (`:266`) retries it because the failure is a timeout.
    - `maxRetries: 1000` can make one check run for hours on timeouts.
    - `degradedThresholdMs: 0` marks every provider Degraded (`:155`, `:258-264`).
  - Corrupt or partial stored JSON makes the getter return `Err`. That breaks both check commands, which read the config first (`commands/stream_check.rs:24`, `:55`).
- **Proposed solution**:
  1. `services/stream_check.rs`:
     - Add `pub const TIMEOUT_SECS_RANGE: RangeInclusive<u64> = 2..=60`, `MAX_RETRIES_RANGE = 0..=5` and `DEGRADED_THRESHOLD_MS_RANGE = 1000..=30000`, matching the UI bounds.
     - Add `pub fn sanitized(self) -> Self`, which clamps each field.
     - Add a struct-level `#[serde(default)]`, which uses the existing `Default`.
  2. DAO (single choke point): `get_stream_check_config` returns `.sanitized()`. On a JSON parse error it logs `warn` and returns `StreamCheckConfig::default()`. `save_stream_check_config` sanitises before it persists.
  3. Frontend: export the same bounds as consts from the panel module. `parseNum` clamps to them. After a successful save, call `setConfig` with the clamped values (as strings) so the inputs show what was stored.
- **Acceptance criteria**:
  - Saving `{timeoutSecs: 0, maxRetries: 1000, degradedThresholdMs: 0}` persists `{2, 5, 1000}`.
  - The getter command returns an out-of-range legacy stored value clamped.
  - Corrupt stored JSON yields the defaults plus a warning instead of an error.
  - In-range values are unchanged, and the panel shows the clamped values after a save.
- **Test plan**:
  - Rust tests in `services/stream_check.rs` and `database/dao/stream_check.rs`:
    - `sanitized_clamps_out_of_range_values`, `sanitized_keeps_in_range_values`, `default_is_already_sanitized`
    - `deserializes_partial_legacy_json`
    - `dao_get_returns_default_on_corrupt_json` (`Database::memory()`, `set_setting("stream_check_config", "{")`)
    - `dao_get_sanitizes_stored_values`
  - Vitest `tests/components/ConnectivityCheckConfigPanel.test.tsx`: mock the stream-check API, type `0` into the timeout field and save. Assert that the payload has `timeoutSecs: 2` and the input shows `2`.
  - `cargo test --lib stream_check`, `pnpm test:unit`, `pnpm typecheck`.
- **Risks / compat**: The stored JSON shape is unchanged, and unknown legacy fields are ignored. Users who typed a threshold below 1000 ms get 1000. No new i18n strings.
- **Depends on**: none
- **Prior review notes**: The threshold range was corrected to the real UI bounds (1000..=30000). The clamp lives in the DAO getter and the save path, so the getter command is covered too. The frontend must call `setConfig` after a save; changing `parseNum` alone does not update the inputs.
- **Review notes**: Skeptic 1 confirmed every cited line and that the struct shape has not changed since 27ef8d7, so the stored JSON is compatible. No changes beyond wording. Pitfall: `max_retries` is `u32` while the other two fields are `u64`; type the ranges to match each field and do not cast through `i64`. Do not add `deny_unknown_fields`.
- **Verdict**: ACCEPT

---

<a id="shell-27"></a>

### SHELL-27: Share one Linux terminal candidate table and spawn loop, and resolve terminal executables in-process instead of spawning which
- **Origin**: new
- **Type**: refactor
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/commands/misc/terminal.rs
- **Problem**:
  - The Linux terminal selection exists twice: in `launch_linux_terminal` (`terminal.rs:664-756`) and in the Linux block of `launch_terminal_running` (`:955-1015`). Both hold the same 8-entry table, the same "preferred first, unknown preferred gets `-e`" ordering and the same spawn loop. Their existence checks are the same OR of `/usr/bin`, `/bin`, `/usr/local/bin` and `which_command`, in a different evaluation order. A fix to one copy (a new terminal, a corrected argument) silently misses the other; SHELL-23 and FEAT-12 would both have to edit both.
  - Real mismatch: a terminal that exists only in `/usr/local/bin` (or `/bin`) but not on `PATH` passes the existence check and is then spawned by bare name, which fails.
  - `which_command` (`:757-767`) forks a `which` process per candidate (up to 8 per launch when nothing is found). Where `which` is missing, terminals outside the three fixed dirs (`/snap/bin`, `~/.local/bin`, nix profiles) are not found.
  - None of this has tests; the tests module from `:1071` covers no Linux launcher.
- **Proposed solution**:
  1. Add `const LINUX_TERMINALS: &[(&str, &[&str])]`: the current 8, in the same order and with the same args.
  2. Add a pure `pub(crate) fn linux_terminal_candidates(preferred: Option<&str>) -> Vec<(String, Vec<&'static str>)>` implementing today's ordering: the preferred terminal first with its known args (or `["-e"]` when unknown), then the rest without duplicates. This is the function FEAT-12 needs; keep that exact signature.
  3. Add a pure `fn find_executable(name: &str, path_var: Option<&OsStr>, extra_dirs: &[&Path]) -> Option<PathBuf>`:
     - A name containing `/` is checked directly (today `which /abs/path` succeeds and `Command::new("/abs/path")` runs it).
     - Otherwise, search the `std::env::split_paths(path_var)` entries, then `/usr/bin`, `/bin` and `/usr/local/bin`.
     - Accept a path when `metadata()` (follows symlinks) is a regular file and the existing `is_executable_file` (`terminal.rs:34-47`) is true.
     - Return the found path itself, **not** canonicalized, so alternatives symlinks such as `/usr/bin/x-terminal-emulator` keep their argv[0].
  4. Add `pub(crate) fn spawn_first_linux_terminal(script: &Path) -> Result<(), String>` and use it at both call sites. It resolves each candidate with `find_executable(name, std::env::var_os("PATH").as_deref(), ...)`, spawns the resolved path with `args` + `sh <script>`, and keeps today's error text (`未找到可用的终端` / `执行 {} 失败: {}`). Delete `which_command`.
- **Acceptance criteria**:
  - One table and one spawn loop. `grep -n "which_command" terminal.rs` returns nothing, and `"gnome-terminal"` appears only in the table.
  - The ordering is identical to today for no preference, a known preference and an unknown preference.
  - Candidates are spawned by their resolved path.
- **Test plan**: `#[cfg(target_os = "linux")]` tests in `terminal.rs`, using a tempdir and an explicit `path_var` (no global env mutation):
  - `candidates_default_order`, `candidates_known_preferred_first_with_own_args`, `candidates_unknown_preferred_gets_dash_e`, `candidates_have_no_duplicates`
  - `find_executable_finds_exec_file_in_path`, `find_executable_skips_non_executable`, `find_executable_skips_directories`, `find_executable_follows_symlink_and_returns_link_path`, `find_executable_checks_absolute_name_directly`, `find_executable_returns_none_when_missing`

  Run `cargo test --lib commands::misc::terminal` and clippy.
- **Risks / compat**: Behaviour is unchanged except that `which` is no longer required, and that `/usr/local/bin`-only terminals now actually start. No settings change.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the duplication and the missing tests. They found "already diverged" overstated: the checks are the same boolean in a different order. The editor corrected the problem statement and named the real `/usr/local/bin` mismatch.
  - The editor's amendments: reuse `is_executable_file`, define absolute-path preferences, follow symlinks without canonicalizing, and export `linux_terminal_candidates` + `spawn_first_linux_terminal` as `pub(crate)` for reuse.
  - **FEAT-12 (owner SHELL) must depend on SHELL-27** and must not re-extract the candidate function. SHELL-23 builds on this table.
  - The CONFIG ticket that moves `CREATE_NO_WINDOW` touches the Windows part of this file; it is unrelated, but rebase if needed.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-35"></a>

### FU-35: Choose the native startup dialogs' language from settings.language or the system locale, and add zh-TW and ja texts
- **Origin**: follow-up FU-35
- **Type**: i18n
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/lib.rs, src-tauri/src/tray.rs, src-tauri/src/ui_language.rs (new)
- **Problem**:
  - `is_chinese_locale()` (`lib.rs:1911-1917`) checks `LANG`, then `LC_ALL`, then `LC_MESSAGES` for a `zh` prefix. That precedence is wrong: `LC_ALL` should win. It is the only language switch for `show_migration_error_dialog` (`:1921`), `show_database_init_error_dialog` (`:1972`) and `show_missing_config_dir_dialog` (`:2070`, `let zh = is_chinese_locale();` at `:2074`, with button labels mapped by `map_missing_dir_dialog_result` at `:2055`). Each dialog has zh and en text only.
  - GUI launches on Windows and macOS usually have no `LANG`, so Chinese users get English dialogs even when their UI language is Chinese. `settings.language` is ignored, zh-TW users get Simplified Chinese, and ja users get English.
  - The tray already does this right: `settings.language` first, then `sys_locale` via `map_locale_to_tray_language` / `detect_system_tray_language` (`tray.rs:67-94`, used at `:590-597`), mirroring `getInitialLanguage` (`src/i18n/index.ts:13-60`).
- **Proposed solution**:
  1. New `ui_language.rs`:
     - `pub(crate) fn map_locale_to_ui_language(locale: &str) -> Option<&'static str>`. It recognises zh, zh-TW (TW/HK/MO/Hant), ja and en, after normalising `_`→`-` and dropping `.charset`/`@modifier`.
     - `pub(crate) fn resolve_ui_language(setting: Option<&str>, system_locale: Option<&str>, fallback: &'static str) -> &'static str`. An explicit, recognised setting wins.
     - The tray keeps `.unwrap_or("zh")`, and the dialogs use `"en"` as the fallback. Both behaviours are unchanged.
  2. The migration and DB-init dialogs run after settings are available. They use `crate::settings::get_settings().language` plus `sys_locale::get_locale()`.
  3. The missing-config-dir dialog runs before the user may choose Exit, so it must not initialise the settings store. It reads the `language` key read-only from `crate::config::get_home_dir().join(".cc-switch").join("settings.json")` via `pub(crate) fn read_language_from_settings_file(path: &Path) -> Option<String>` (`serde_json::Value`; any error → None).
  4. Replace `is_chinese_locale` with a per-language text table for the three dialogs (zh, zh-TW, ja, en), including the Retry/Use-default/Exit labels passed to `map_missing_dir_dialog_result`. Delete `is_chinese_locale`.
- **Acceptance criteria**:
  - `grep -rn "is_chinese_locale\|var(\"LANG\")" src-tauri/src` returns nothing.
  - `resolve_ui_language` tests:
    - an explicit setting wins
    - `zh-HK`, `zh-Hant` and `zh_TW.UTF-8` map to zh-TW
    - `ja-JP` maps to ja, and `en-US` to en
    - `de-DE` and `None` both map to the given fallback
  - The tray mapping tests still pass unchanged.
  - Each dialog has text for all four languages, and the missing-dir path does not call `get_settings()`.
  - The `map_result_*` tests in `lib.rs` pass with localised labels; `cargo test --lib` and clippy are clean.
- **Test plan**:
  - Unit tests in `ui_language.rs`: `resolve_ui_language_*`, plus `read_language_from_settings_file_*` on a tempdir file (valid, missing key, corrupt JSON, missing file).
  - Extend `map_result_custom_labels` in the `lib.rs` tests with a ja label set.
  - Run `cargo test --lib` and clippy.
- **Risks / compat**: The `settings.json` access is read-only, with no writes. Native dialog strings live in Rust, not in the frontend locale JSONs, so the i18n JSON files are unaffected; note this in the PR.
- **Depends on**: none
- **Prior review notes**: The pre-session constraint comes from the B12 review. The missing-dir dialog must not trigger `get_settings()`, because lazy init writes `.invalid-`/`.corrupt-` backups into `~/.cc-switch` when the file is damaged.
- **Review notes**: Skeptic 2 confirmed the constraint and the ordering. The dialog runs inside `resolve_startup_app_config_dir` (`lib.rs:318`), before logging and the DB. The editor added two changes. First, test the file reader by path, so tests never mutate `HOME`; in production, use `config::get_home_dir()`, which honours `CC_SWITCH_TEST_HOME`. Second, sys-locale 0.3.2 already applies LANGUAGE > LC_ALL > LC_MESSAGES > LANG and converts POSIX to BCP-47. Keep the normalisation in the pure fn anyway, because the settings value and the tests use raw strings. Do not read env vars directly. Keep the tray's unknown→`zh` default and the dialogs' unknown→`en` default.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-09"></a>

### FU-09: Restore the taskbar button when the single-instance callback shows the main window, using one shared show_main_window helper
- **Origin**: follow-up FU-09
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/tray.rs, src-tauri/src/lib.rs, src-tauri/src/lightweight.rs
- **Problem**:
  - The single-instance callback's show block (`lib.rs:254-263`) runs only `unminimize`/`show`/`set_focus` plus the Linux nudge. It never calls `set_skip_taskbar(false)` (Windows) or `apply_tray_policy(app, true)` (macOS).
  - Three paths remove the taskbar button or Dock icon: close-to-tray (`lib.rs:285-296`), silent startup (`lib.rs:1206-1213`) and entering lightweight mode (`lightweight.rs:8-17`). `minimize_to_tray_on_close` defaults to true (`settings.rs:537, 549`), so this is the default Windows flow. When the app is in lightweight mode, the callback calls `exit_lightweight_mode` first, which does restore the button. The gap is therefore the "hidden, not lightweight" state.
  - The full restore sequence is copied in four places: `handle_deeplink_url` (`lib.rs:156-176`), tray ShowMain (`tray.rs:895-917`) and both window paths of `exit_lightweight_mode` (`lightweight.rs:36-55`, `:71-90`). The macOS `RunEvent::Reopen` handler has a partial copy (`lib.rs:1652-1663`). Deep links that reach a running instance pass `focus=false` (`lib.rs:242-245`), so the callback's own block is the only one that runs for them.
  - Effect: on Windows, after closing to tray, starting CC Switch again (Start menu, shortcut or a `ccswitch://` link) shows a window without a taskbar button. Once it is minimised, only the tray brings it back.
- **Proposed solution**: Add `pub(crate) fn show_main_window(app: &tauri::AppHandle) -> bool` in `tray.rs`, next to `apply_tray_policy`. It runs, in order:
  1. Windows: `set_skip_taskbar(false)`
  2. `unminimize`, `show`, `set_focus`
  3. Linux: `linux_fix::nudge_main_window`
  4. macOS: `apply_tray_policy(app, true)`

  It returns whether the main window existed. Call it from:
  - the single-instance callback
  - the focus block of `handle_deeplink_url`
  - tray ShowMain (keep its lightweight fallback)
  - both window-present paths of `exit_lightweight_mode`
  - the macOS Reopen handler (keep its lightweight fallback)

  Keep the existing log lines.
- **Acceptance criteria**:
  - `grep -rn "set_skip_taskbar(false)" src-tauri/src` matches only `show_main_window`.
  - The call sites above call `show_main_window`, and no other `unminimize()`+`show()`+`set_focus()` sequence remains for the main window.
  - `cargo clippy --all-targets -- -D warnings` passes on Linux, and the macOS/Windows CI jobs are green.
- **Test plan**: Code inspection and the `grep` checks above; `cargo test --lib` and clippy. A manual Windows check is optional: close to tray, start the exe again, and confirm the taskbar button is back.
- **Risks / compat**: Platform-gated code. Keep the `#[cfg]` blocks inside the helper so callers stay cfg-free (`apply_tray_policy` is macOS-only, `tray.rs:872`). No persisted data.
- **Depends on**: none
- **Prior review notes**: macOS is much less affected: a Finder/Dock relaunch sends Reopen, which already restores the Dock icon. The gap there appears only with `open -n` or a second binary started from a terminal.
- **Review notes**: Skeptic 2 confirmed the gap and narrowed it to "hidden, not lightweight". The helper puts `set_skip_taskbar(false)` before `show()`; `exit_lightweight_mode` does it after today. The new order matches `handle_deeplink_url` and is fine. In the second `exit_lightweight_mode` path (after `WebviewWindowBuilder::build`), call the helper once and drop the separate Windows/macOS blocks. Do not touch the hide paths. Grep and clippy are the only regression guard, which is acceptable for platform glue.
- **Verdict**: ACCEPT

---

<a id="shell-14"></a>

### SHELL-14: Keep the previous session's log, bound log and crash.log size, and stop setting RUST_BACKTRACE process-wide
- **Origin**: backlog SHELL-14
- **Type**: devex
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/lib.rs, src-tauri/src/panic_hook.rs
- **Problem**:
  - **Previous log deleted.** Every startup deletes the last session's log (`lib.rs:346-348`: `let _ = std::fs::remove_file(&log_file_path);`). After a crash or a freeze, the log needed for diagnosis is gone.
  - **Oversized cap and a wrong comment.** `lib.rs:361-366` uses `RotationStrategy::KeepSome(2)` with `.max_file_size(1024 * 1024 * 1024)`. Its comment says "KeepSome(n) 内部会做 n-2 运算 … KeepSome(2) 是最小安全值". In tauri-plugin-log 2.8.0, `rotate` runs `remove_old_files(keep_count - 1)` and then archives the active file (`src/lib.rs:215-219`); at open it prunes to `keep_count` (`:186-191`). The worst case is therefore two 1 GB archives plus the active file, about 3 GB, in a folder users often sync.
  - **Unbounded crash.log.** The panic hook appends a full report on every panic (`panic_hook.rs:171`), and nothing truncates the file. With `panic = "unwind"` (`Cargo.toml:113`), recurring task panics grow it without bound.
  - **Global RUST_BACKTRACE.** `setup_panic_hook` sets `RUST_BACKTRACE=1` process-wide (`panic_hook.rs:80-84`), although it already uses `Backtrace::force_capture()` (`:136-137`). Child processes (terminals, CLI probes) inherit it, and every `anyhow::Error` captures a backtrace.
- **Proposed solution**:
  1. `panic_hook.rs`:
     - Add `pub fn rotate_previous_log(dir: &Path)`. It renames `cc-switch.log` → `cc-switch.prev.log` and ignores errors (`fs::rename` replaces the destination on Unix and Windows). Comment that the name must not start with `cc-switch_`, because the plugin prunes only `cc-switch_<date>.log`.
     - Add `pub(crate) fn rotate_if_oversized(path: &Path, max_bytes: u64)`. It renames the file to `<name>.old` when `metadata.len() > max_bytes`. It runs inside the panic hook, so it ignores all errors, has no `unwrap` and makes no large allocation.
     - Call it before opening `crash.log`, with `const CRASH_LOG_MAX_BYTES: u64 = 2 * 1024 * 1024`.
  2. `lib.rs`:
     - Replace the `remove_file` with `panic_hook::rotate_previous_log(&log_dir)`.
     - Add `const LOG_MAX_FILE_SIZE: u128 = 64 * 1024 * 1024` and use `RotationStrategy::KeepSome(1)`; 2.8.0 computes `1 - 1 = 0` with no underflow.
     - Rewrite the comment: the worst case is a 64 MB active file, one 64 MB archive and the prev log. Re-check on plugin upgrades.
  3. Delete the `set_var("RUST_BACKTRACE", "1")` block.
- **Acceptance criteria**:
  - After startup, `logs/cc-switch.prev.log` holds the previous session's log.
  - `crash.log` never exceeds the cap plus one entry.
  - `grep -rn RUST_BACKTRACE src-tauri/src` returns nothing, and crash entries still contain a backtrace.
  - The log size uses the named const, and the rotation comment is correct.
- **Test plan**: tempdir tests in `panic_hook.rs`:
  - `rotate_previous_log_moves_existing_file`, `rotate_previous_log_replaces_older_prev`, `rotate_previous_log_noop_when_missing`
  - `rotate_if_oversized_moves_large_file`, `rotate_if_oversized_keeps_small_file`, `rotate_if_oversized_ignores_missing_file`

  Run `cargo test --lib panic_hook` and clippy.
- **Risks / compat**:
  - One extra file in `logs/`. On the first start the plugin prunes extra archived `cc-switch_<date>.log` files down to 1.
  - Release builds strip symbols, so backtraces stay address-only, as today.
  - If the rename fails on Windows (for example, antivirus holds the file), the active log is appended to instead of recreated. That is acceptable.
- **Depends on**: none (SHELL-21 opens this folder; no conflict)
- **Prior review notes**: The worst case was corrected to about 3 GB after reading the 2.8.0 `rotate` code, and `KeepSome(1)` is safe there. The helpers live in `panic_hook.rs`, so the `panic_hook` test filter finds them. Pitfall: `rotate_if_oversized` runs inside a panic and must not panic itself.
- **Review notes**: The editor re-read tauri-plugin-log 2.8.0 `RotatingFile` (`open_file`/`rotate`/`remove_old_files`). `KeepSome(1)` keeps at most one archive. `remove_old_files` matches only `cc-switch_<date>.log` (`strip_prefix("_")`), so `cc-switch.prev.log` is never counted or pruned. Do not use `RotationStrategy::KeepOne`: it deletes the active file on rotation and loses the tail of a long session. Use `crate::panic_hook::get_log_dir()` as today. Do not compute the path from `dirs`.
- **Verdict**: ACCEPT

---
