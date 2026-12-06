# SHELL — App shell, startup, tray, commands, capabilities

Reviewed tickets selected for the next phase. Each ticket was drafted by an area auditor, then checked by two independent adversarial skeptics against the code at commit `c06bf59`, then ruled on and amended by a design reviewer. **Review notes** override the original proposal wherever they disagree.

| Ticket | Batch | Type | Priority | Effort | Title |
|---|---|---|---|---|---|
| [SHELL-01](#shell-01) | B11 (wave 1) | fix | P1 | M | Queue deep-link imports in the backend so links that arrive before the webview listens are delivered (cold start, lightweight mode) |
| [SHELL-02](#shell-02) | B11 (wave 1) | security | P1 | S | Remove the duplicate macOS deep-link dispatch and stop logging raw deep-link URLs (API keys) |
| [SHELL-03](#shell-03) | B11 (wave 1) | fix | P1 | S | Re-register the Linux deep-link handler when its Exec/MimeType is stale, off the main thread |
| [SHELL-04](#shell-04) | B12 (wave 1) | fix | P1 | S | Fix the Linux autostart entry for AppImage (stable $APPIMAGE path, Desktop-Entry quoting) and self-heal stale entries |
| [SHELL-05](#shell-05) | B13 (wave 1) | security | P1 | M | Write provider-terminal temp files privately with unique names and delete the API-key config before exec |
| [SHELL-07](#shell-07) | B12 (wave 1) | fix | P1 | S | Freeze the effective app config dir for the session and make the settings getter return the stored value |
| [SHELL-08](#shell-08) | B12 (wave 1) | feature | P2 | S | Ask the user (Retry / Use default this session / Exit) when the configured data directory is missing at startup |
| [SHELL-09](#shell-09) | B13 (wave 1) | perf | P2 | S | Run tool-version probes off the async workers and fetch npm dist-tags cheaply with a short timeout |
| [SHELL-10](#shell-10) | B12 (wave 1) | perf | P2 | S | Run background session-usage syncs, cost backfill and periodic backups on the blocking pool |
| [SHELL-12](#shell-12) | B12 (wave 1) | test | P2 | S | Parse tray menu event ids into a typed action (with tests) and delete the unreachable Auto path |
| [SHELL-15](#shell-15) | B12 (wave 1) | security | P2 | S | Remove the unused token-returning Copilot IPC commands and the unused window permission, and narrow CSP connect-src |
| [SHELL-16](#shell-16) | B13 (wave 1) | refactor | P3 | M | Move provider-terminal launching out of commands/misc.rs into the child module commands/misc/terminal.rs |

---

<a id="shell-01"></a>

### SHELL-01: Queue deep-link imports in the backend so links that arrive before the webview listens are delivered (cold start, lightweight mode)
- **Type**: fix
- **Priority**: P1
- **Effort**: M
- **Files**: src-tauri/src/deeplink/pending.rs (new), src-tauri/src/deeplink/mod.rs, src-tauri/src/lib.rs, src-tauri/src/commands/deeplink.rs, src/lib/api/deeplink.ts, src/components/DeepLinkImportDialog.tsx, tests/components/DeepLinkImportDialog.test.tsx (new, or extended if FEUX-05 landed first)
- **Problem**: A deep-link import reaches the frontend only through a fire-and-forget `deeplink-import` event that nothing stores, so a request is lost whenever no listener exists yet.
  1. **Cold start (Windows/Linux)**:
     - Tauri initializes plugins in `Builder::build()` (`tauri-2.10.3/src/app.rs:2289`). The user `setup` closure runs later, on `Ready` (`app.rs:1297`).
     - The deep-link plugin's init calls `handle_cli_arguments` (`tauri-plugin-deep-link-2.4.7/src/lib.rs:73-83, 197-222`). That call emits `deep-link://new-url` and stores the URL in `current`.
     - cc-switch registers its Rust `on_open_url` listener only later, in setup (`lib.rs:885`), so the URL is never handled. Nothing calls `get_current()` (grep: no caller).
  2. **Lightweight mode**: the single-instance callback (`lib.rs:236-255`) and `on_open_url` (`lib.rs:893-897`) rebuild the destroyed window and then emit immediately. The new webview has not mounted `DeepLinkImportDialog` (`DeepLinkImportDialog.tsx:52-84`) yet:
     ```rust
     if crate::lightweight::is_lightweight_mode() {
         if let Err(e) = crate::lightweight::exit_lightweight_mode(app) { ... }   // builds a fresh webview
     }
     for arg in &args {
         if handle_deeplink_url(app, arg, false, "single_instance args") { ... }  // emits immediately
     ```
  3. **macOS**: an `Opened` event that arrives before `Ready`, or before React mounts, is lost the same way. The plugin still records it in `current` (`deep-link/src/lib.rs:542-552`).

  The user clicks "Import to CC Switch", the app opens, and nothing happens.
- **Proposed solution** (pull-on-signal, exactly-once by construction):
  1. `deeplink/pending.rs`: a `PendingQueue` type wrapping `Mutex<VecDeque<DeepLinkImportRequest>>`, with `push(req)` (cap `MAX_PENDING = 5`; drop the oldest with a `log::warn`) and `drain() -> Vec<DeepLinkImportRequest>`. Both are poison-tolerant (`unwrap_or_else(|p| p.into_inner())`). Add one global instance plus `pub(crate) fn push_pending(req)` and `pub(crate) fn drain_pending()`, re-exported from `deeplink/mod.rs`.
  2. In `handle_deeplink_url` (`lib.rs:131`), on `Ok(request)` call `push_pending(request.clone())` **before** `app.emit("deeplink-import", &request)`. Keep the event payload unchanged. Parse errors are not queued.
  3. Make cold-start pickup the **last statement of `setup` before `Ok(())`**, after the silent-startup show/hide block (`lib.rs:1167-1196`). Otherwise silent startup re-hides the window. Use `if let Ok(Some(urls)) = app.deep_link().get_current()`, then loop the URLs through `handle_deeplink_url(app.handle(), url.as_str(), true, "cold_start")` and stop at the first `true`.
  4. Add the command `take_pending_deeplinks() -> Vec<DeepLinkImportRequest>` in `commands/deeplink.rs` (returns `drain_pending()`) and register it in `generate_handler!`. Add the wrapper `deeplinkApi.takePendingDeeplinks()` in `src/lib/api/deeplink.ts`.
  5. In `DeepLinkImportDialog.tsx`:
     - Extract `processRequest(req)`, the current handler body: merge config when `config`/`configUrl` is present, then `setRequest`, then `setIsOpen(true)`.
     - Add `drainPending = async () => { for (const r of await deeplinkApi.takePendingDeeplinks()) await processRequest(r); }`.
     - The `deeplink-import` listener **ignores its payload** and calls `drainPending()`.
     - After both `listen()` promises resolve inside the effect, call `drainPending()` once.
     - Keep the effect's `[t]` dependency. Re-running is harmless because `drain` empties the queue.
- **Acceptance criteria**:
  - `PendingQueue::drain()` returns pushed requests in FIFO order exactly once, and the queue never holds more than 5.
  - Setup calls `get_current()` after the silent-startup block and routes the first `ccswitch://` URL through `handle_deeplink_url(.., true, "cold_start")`.
  - Mounting the dialog with a non-empty backend queue opens the dialog without any event.
  - An event plus a mount-time drain for the same request opens the dialog once and calls `mergeDeeplinkConfig` at most once.
  - The new command is snake_case, registered, and wrapped in `src/lib/api/deeplink.ts`.
- **Test plan**:
  - Rust, in `deeplink/pending.rs`, on local `PendingQueue` instances (no global): `drain_returns_pushed_in_order_once`, `drain_on_empty_returns_empty`, `push_caps_queue_and_drops_oldest`.
  - Vitest `tests/components/DeepLinkImportDialog.test.tsx`: `vi.mock("@tauri-apps/api/event")` to capture the `listen` handlers, and mock `@/lib/api/deeplink`.
    - (a) "opens a request queued before mount": `takePendingDeeplinks` resolves `[providerReq]` on mount, and the provider name renders.
    - (b) "event and mount drain do not double-open": the first take returns `[req]`, later takes return `[]`. Fire the event, then assert one dialog and one merge call.
  - Run `cargo test --lib deeplink`, `pnpm test:unit`, `pnpm typecheck`.
- **Risks / compat**: The command is additive and no persisted data changes. With silent startup on, a cold-start link now shows the window; that is intended, because the user clicked a link. If the dialog never mounts (for example, the DatabaseUpgrade screen is shown), requests wait in the bounded queue.
- **Depends on**: SHELL-02 (recommended ordering, so no raw-URL logging is added at startup)
- **Review notes**:
  - Both skeptics confirmed the bug (0.9). The vendored plugin shows `get_current()` returns the stored `current` (`deep-link/src/lib.rs:231-233`), so a single call at the end of setup covers Windows/Linux argv and a macOS `Opened` before `Ready`.
  - **Changed the design** from "stash latest + dedupe by deep-equality" to "backend FIFO queue + the frontend always pulls". The event becomes a signal only. Exactly-once then holds without dedupe heuristics, and the skeptic's "clear on dismiss" amendment is unnecessary, because nothing stays queued after a drain.
  - **Added the placement requirement**: the cold-start pickup must run after the silent-startup block. I verified at `lib.rs:1167-1196` that the block calls `window.hide()` when `silent_startup` is on.
  - Pitfalls:
    - Do not drop the `deeplink-import` emit; other code and tests may still listen for it.
    - Do not move the drain into a separate effect, because it must run after `listen()` resolves.
    - Coordinate with FEUX-05 (same component and test file): FEUX-05's queueing belongs inside `processRequest`.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B11 `deeplink` (wave 1)

<a id="shell-02"></a>

### SHELL-02: Remove the duplicate macOS deep-link dispatch and stop logging raw deep-link URLs (API keys)
- **Type**: security
- **Priority**: P1
- **Effort**: S
- **Files**: src-tauri/src/lib.rs, src-tauri/src/deeplink/utils.rs, src-tauri/src/deeplink/mod.rs, src-tauri/src/commands/deeplink.rs
- **Problem**:
  - **Secret logging.**
    - The macOS `RunEvent::Opened` arm logs the raw URL at **info** (`lib.rs:1614`). Info is the default level, and deep links carry `apiKey` / `usageApiKey` (`deeplink/parser.rs:99,137`):
      ```rust
      RunEvent::Opened { urls } => {
          if let Some(url) = urls.first() {
              let url_str = url.to_string();
              log::info!("RunEvent::Opened with URL: {url_str}");
      ```
    - The registered command `parse_deeplink` also logs the raw URL at info: `commands/deeplink.rs:11` `log::info!("Parsing deep link URL: {url}")`. It is registered at `lib.rs:1334` and has no frontend caller, but it is reachable over IPC.
    - `handle_deeplink_url` logs the raw URL at debug (`lib.rs:143`).
    - `redact_url_for_log` (`lib.rs:95-124`) is security-relevant and untested.
  - **Duplicate dispatch on macOS.** The plugin turns `RunEvent::Opened` into `deep-link://new-url` (`deep-link/src/lib.rs:542-552`). The Rust `on_open_url` listener (`lib.rs:885-907`) runs synchronously inside that emit and emits `deeplink-import`. Tauri then calls the `app.run` callback, whose `Opened` arm (`lib.rs:1611-1667`) parses and emits `deeplink-import` a second time. Remote `configUrl` fetching is not implemented (`deeplink/provider.rs:594-598` returns an error), so the visible effect is a duplicate decode/merge, or a duplicate `deeplink.configMergeError` toast.
  - Dead code: there is a `#[cfg(target_os = "windows")]` block inside the macOS-only `Reopen` arm (`lib.rs:1596-1599`).
- **Proposed solution**:
  1. Delete the `RunEvent::Opened` arm and keep `Reopen`. Remove the dead Windows `cfg` block inside `Reopen`.
  2. In `handle_deeplink_url`, move the "unminimize/show/set_focus (+ Linux nudge)" block out of the `Ok` arm, so that with `focus_main_window == true` the window is shown on a parse error too. The deleted macOS arm showed it in both cases; otherwise the error toast lands in a hidden window.
  3. Move `redact_url_for_log` to `deeplink/utils.rs` as `pub(crate)`, re-export it from `deeplink/mod.rs`, and update the `lib.rs` callers (single-instance arg logging, `on_open_url` URL logging, `handle_deeplink_url`).
  4. Delete the raw debug log in `handle_deeplink_url`. Change `commands/deeplink.rs:11` to log `redact_url_for_log(&url)`.
- **Acceptance criteria**:
  - `grep -n "RunEvent::Opened" src-tauri/src/lib.rs` returns nothing.
  - `grep -rnE 'log::[a-z]+!\(.*\{(url|url_str)\}' src-tauri/src/lib.rs src-tauri/src/deeplink src-tauri/src/commands/deeplink.rs` returns nothing. Every deep-link URL in a log line goes through `redact_url_for_log`.
  - `redact_url_for_log` has at least 4 unit tests.
  - `cargo clippy -- -D warnings` is clean on Linux, and the macOS CI job (`ci.yml:62` matrix) is green.
- **Test plan**: In `deeplink/utils.rs` tests:
  - `redact_keeps_scheme_host_path_and_query_keys_only`: `ccswitch://v1/import?resource=provider&apiKey=sk-secret` contains `apiKey` and `resource` but not `sk-secret`.
  - `redact_dedups_and_sorts_keys`
  - `redact_unparseable_url_strips_query_and_fragment`
  - `redact_url_without_query_is_unchanged`

  Run `cargo test --lib redact`.
- **Risks / compat**: The macOS-only deletion cannot be compiled here; CI covers it. After the change macOS dispatches once via `on_open_url`, which already exits lightweight mode and focuses the window. No data impact.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 confirmed the duplicate dispatch and the info-level secret logging.
  - **Corrected** the "two remote fetches" claim: `configUrl` is unimplemented. P1 rests on the secret logging.
  - **Added** `commands/deeplink.rs:11`, which the original missed, and widened the grep acceptance to cover it.
  - **Added** step 2 so deleting the macOS arm does not regress showing the window on a parse error.
  - **Ownership**: SYNC-07 step 4 duplicates steps 3-4 here. This ticket owns that work, and SYNC-07 must drop or rebase it.
  - Pitfall: `redact_url_for_log` must keep its exact output format, because the existing log lines rely on it. Only move it and add tests.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B11 `deeplink` (wave 1)

<a id="shell-03"></a>

### SHELL-03: Re-register the Linux deep-link handler when its Exec/MimeType is stale, off the main thread
- **Type**: fix
- **Priority**: P1
- **Effort**: S
- **Files**: src-tauri/src/lib.rs, src-tauri/src/deeplink/linux_handler.rs (new, `#[cfg(target_os = "linux")]` module in `deeplink/mod.rs`)
- **Problem**: On Linux, setup registers the `ccswitch://` handler only when `data_dir()/applications/cc-switch-handler.desktop` does not exist (`lib.rs:857-871`):
  ```rust
  let should_register = app.path().data_dir()
      .map(|d| !d.join("applications/cc-switch-handler.desktop").exists())
      .unwrap_or(true);
  if should_register { if let Err(e) = app.deep_link().register_all() { ... } }
  ```
  - The plugin writes `Exec="<$APPIMAGE or tauri current_exe>" %u` (`deep-link/src/lib.rs:285-296`), and release AppImage names are versioned (`release.yml:526`: `CC-Switch-${VERSION}-Linux-${ARCH}.AppImage`). After a manual download of a new version, or a move or delete of the old file, the handler points at a missing file and deep links stop working permanently. In-app updates replace `$APPIMAGE` in place and are not affected.
  - The comment at `lib.rs:854-855` names the wrong directory (`com.ccswitch.desktop`); the plugin uses `data_dir()` without the identifier.
  - `register_all()` runs synchronously on the main thread and always spawns `update-desktop-database` and `xdg-mime` (`deep-link/src/lib.rs:350-361`).
- **Proposed solution**:
  1. Add a pure `pub(crate) fn linux_handler_needs_registration(existing: Option<&str>, expected_exec: &str, mime_type: &str) -> bool`. It returns `true` when `existing` is `None`. Otherwise it scans the raw text line by line inside the `[Desktop Entry]` group: it takes the first `Exec=` value, trimmed, and the `MimeType=` list split on `;`. It returns `true` if Exec is missing or `!= expected_exec`, or if `mime_type` is not in the list. **Do not parse with `ini`/rust-ini**: it strips double quotes (`rust-ini-0.21.3/src/lib.rs:1687-1700`), so the plugin's own file would never match. rust-ini is also not a direct dependency.
  2. In the Linux setup block, build exactly what the plugin builds:
     - `let bin = tauri::utils::platform::current_exe()?;`
     - `let exec = app.env().appimage.clone().unwrap_or_else(|| bin.clone().into_os_string());`
     - `expected = format!("\"{}\" %u", exec.to_string_lossy())`
     - file `app.path().data_dir()?.join("applications").join(format!("{}-handler.desktop", bin.file_name()...))`
     - mime `x-scheme-handler/ccswitch`

     Do **not** validate `APPIMAGE` here, unlike SHELL-04. The value must mirror the plugin, or every launch re-registers.
  3. Run the file read, the check and `register_all()` inside `std::thread::spawn` with a cloned `AppHandle`, logging the outcome.
  4. Fix the comment at `lib.rs:854-855`.
- **Acceptance criteria**:
  - Registration runs when the file is missing, when Exec differs (for example an old AppImage path), when the Exec line is missing, or when the MimeType lacks `x-scheme-handler/ccswitch`.
  - Registration is skipped for a file byte-identical to the plugin template output for the current exec.
  - `register_all` is no longer executed synchronously in `setup`.
- **Test plan**: In `deeplink/linux_handler.rs` (compiled on Linux, so it runs in this container):
  - `needs_registration_when_file_missing`
  - `needs_registration_when_exec_points_to_old_appimage`
  - `no_registration_for_plugin_template_output`: render the plugin template (`deep-link/src/template.desktop`) with `Exec="/opt/My Apps/CC-Switch.AppImage" %u` and assert `false`.
  - `needs_registration_when_exec_line_missing`
  - `needs_registration_when_mime_missing`
  - `tolerates_crlf_and_surrounding_whitespace`

  Run `cargo test --lib linux_handler`.
- **Risks / compat**: A hand-edited Exec is overwritten only when it differs from the current binary, in which case it is already broken. The plugin keeps the other keys.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 confirmed the bug.
  - **Corrected** the AppImage naming source (release.yml, not the README) and narrowed the blast radius to manual downloads and moves.
  - **Added** the rust-ini quote-stripping pitfall, the requirement to mirror the plugin's `current_exe()`/`appimage` choice, the MimeType check, and the comment fix.
  - Placed the helper in a new deeplink submodule rather than `linux_fix.rs`, which is about window focus.
  - Pitfall: the plugin also rewrites the file on every `register()`, because its own comparison always fails after quote stripping. That is harmless, and the point of this guard is to avoid calling `register()` at all when nothing changed.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B11 `deeplink` (wave 1)

<a id="shell-04"></a>

### SHELL-04: Fix the Linux autostart entry for AppImage (stable $APPIMAGE path, Desktop-Entry quoting) and self-heal stale entries
- **Type**: fix
- **Priority**: P1
- **Effort**: S
- **Files**: src-tauri/src/auto_launch.rs, src-tauri/src/lib.rs (one startup call)
- **Problem**: On Linux, `get_auto_launch` registers `std::env::current_exe()` (`auto_launch.rs:20-37`):
  ```rust
  let exe_path = std::env::current_exe()...;
  #[cfg(not(target_os = "macos"))]
  let app_path = exe_path;
  let auto_launch = AutoLaunchBuilder::new().set_app_name(app_name)
      .set_app_path(&app_path.to_string_lossy()).build()...;
  ```
  - For an AppImage this is the per-launch squashfs mount `/tmp/.mount_XXXX/...`, so the entry breaks on the next boot. `APPIMAGE` is never consulted (grep: no hit in `src-tauri/src`).
  - `auto-launch-0.5.0/src/linux.rs:33-45` writes `Exec={} {}` unquoted. With empty args that leaves a trailing space. A path with spaces or `%` breaks under the Desktop Entry spec.
  - `is_enabled()` only checks that the file exists (`linux.rs:69-71`), and nothing reconciles the entry at startup. Users who already enabled autostart from an AppImage keep a broken entry.
- **Proposed solution**:
  1. Add a pure `fn select_linux_launch_target(current_exe: &Path, appimage: Option<&Path>, temp_dir: &Path) -> PathBuf`. It returns `appimage` only when it is `Some`, non-empty, and `current_exe` starts with `{temp_dir}/.mount_`; otherwise it returns `current_exe`. The caller passes `appimage` only if `Path::new(&v).is_file()`. `APPIMAGE` is inherited by child processes, and tauri-utils itself warns about that (`tauri-utils-2.8.3/src/lib.rs:290-305`).
  2. Add a pure `fn desktop_exec_quote(path: &str) -> String`. If the path contains any Desktop Entry reserved character (space, tab, newline, `"`, `'`, `\`, `>`, `<`, `~`, `|`, `&`, `;`, `$`, `*`, `?`, `#`, `(`, `)`, `` ` ``), wrap it in `"…"`; inside the quotes, escape `"`, `` ` `` and `$` with one backslash and write each `\` as `\\\\` (per spec). In all cases, write `%` as `%%`.
  3. Under `cfg(target_os = "linux")` in `get_auto_launch`, pass `desktop_exec_quote(target)` as `app_path`. The crate writes `Exec={app_path} {args}` verbatim. macOS and Windows are unchanged.
  4. Add a pure `fn autostart_exec_matches(desktop_file: &str, expected_app_path: &str) -> bool`. It takes the first `Exec=` value and compares after `trim()` on both sides.
  5. Add `pub fn refresh_linux_autostart_if_stale() -> Result<bool, AppError>` (Linux only). It reads `dirs::home_dir()/.config/autostart/CC Switch.desktop`, the path hardcoded by `auto-launch-0.5.0/src/linux.rs:76-83`, not `$XDG_CONFIG_HOME`. If the file exists and does not match, it calls `enable_auto_launch()`. It never creates the entry when absent.
  6. Call it once from setup inside `std::thread::spawn` under `#[cfg(target_os = "linux")]`, logging the result.
- **Acceptance criteria**:
  - With `current_exe=/tmp/.mount_ab12/usr/bin/cc-switch` and `APPIMAGE=/home/u/My Apps/CC Switch.AppImage` (an existing file), the Exec value is `"/home/u/My Apps/CC Switch.AppImage"`.
  - With `APPIMAGE` set but `current_exe` outside `{temp}/.mount_`, `current_exe` is used.
  - Paths are quoted only when needed, and `%` becomes `%%`.
  - An entry whose Exec differs is rewritten at startup. A trailing-space-only difference is not "stale". An absent entry is not created.
- **Test plan**: Pure unit tests in `auto_launch.rs`:
  - `exec_prefers_appimage_when_running_from_mount`
  - `exec_ignores_appimage_when_not_running_from_mount`
  - `exec_ignores_empty_appimage`
  - `exec_quotes_paths_with_spaces`
  - `exec_unquoted_simple_path`
  - `exec_escapes_percent`
  - `exec_escapes_quote_and_dollar`
  - `matches_ignores_trailing_space`
  - `refresh_needed_when_exec_differs`

  Run `cargo test --lib auto_launch`.
- **Risks / compat**: macOS and Windows are untouched (cfg-gated). The rewrite only happens when the entry already exists. If the AppImage is moved later, the next launch self-heals.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 confirmed the bug.
  - **Added** trimming of the crate's trailing space, `%`→`%%` and backslash escaping, `APPIMAGE` validation against the mount prefix, and the hardcoded autostart path.
  - Pitfall: SHELL-03 must **not** apply this `APPIMAGE` validation, because it has to mirror the deep-link plugin. Keep the two helpers separate.
  - Pitfall: `auto-launch` calls `dirs::home_dir().unwrap()` internally. Guard the refresh with `dirs::home_dir().is_some()` so a headless edge case cannot panic the spawned thread.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B12 `shell-startup` (wave 1)

<a id="shell-05"></a>

### SHELL-05: Write provider-terminal temp files privately with unique names and delete the API-key config before `exec`
- **Type**: security
- **Priority**: P1
- **Effort**: M
- **Files**: src-tauri/src/commands/misc.rs
- **Problem**: `open_provider_terminal` writes the provider env, including `ANTHROPIC_AUTH_TOKEN` and API keys, to a predictable temp file using default permissions (`misc.rs:2724-2732`, `:2773`):
  ```rust
  let config_file = temp_dir.join(format!("claude_{}_{}.json", provider_id, std::process::id()));
  ...
  std::fs::write(config_file, config_json).map_err(|e| format!("写入配置文件失败: {e}"))
  ```
  - **The file is never deleted on Linux/macOS.** The launcher script ends with an `exec <shell>` line (`build_exec_line`, `misc.rs:1125-1141`), and POSIX shells do not run `trap … EXIT` when `exec` replaces the process. The config and the script therefore stay in the temp dir until reboot or tmp cleanup. Only early `cd … || exit 1` paths run the trap.
  - **Launch race**: there is one launcher name per process: `cc_switch_launcher_{pid}.sh` (macOS `:2789`, Linux `:3122`), `cc_switch_claude_{pid}.bat` (`:3223`), `cc_switch_{label}_{pid}.sh/.bat` in `launch_terminal_running` (`:3345-3349`, `:3475`), and Windows `run_tool_lifecycle_silently` (`:233`). Two quick clicks for different providers overwrite the shared script.
  - On Linux, `/tmp` is shared, so other local users can read the 0644 file. On macOS and Windows the temp dir is per-user. `std::fs::write` follows a pre-planted symlink, which `fs.protected_symlinks` largely mitigates.
  - `provider_id` is interpolated into a single-quoted `trap '…'` string. Imported or synced ids are not guaranteed to be sanitized.
  - The async command does all of this blocking I/O inline, including macOS `osascript … .output()`.
- **Proposed solution**:
  1. Add `fn write_private_temp_file(prefix: &str, suffix: &str, contents: &str, executable: bool) -> Result<PathBuf, String>`:
     - Build with `tempfile::Builder::new().prefix(&sanitized).suffix(suffix).rand_bytes(8)`.
     - On unix, add `.permissions(Permissions::from_mode(if executable { 0o700 } else { 0o600 }))`.
     - Create with `.tempfile_in(std::env::temp_dir())`, write and flush, then persist with `.keep()` (or `disable_cleanup(true)` as the existing Warp code at `misc.rs:3058` does).
     - **Drop the file handle before returning.**
     - Sanitize the prefix to `[A-Za-z0-9_-]` (anything else becomes `_`, max 32 chars).
  2. Use it for the config JSON and for every launcher site listed above (6 sites).
  3. Replace the duplicated macOS/Linux launcher template with one builder, `fn build_provider_launcher_script(config_path: &str, script_path: &str, provider_command: &str, final_cd_command: &str, exec_line: &str) -> String`. Compile it on all platforms with `#[cfg_attr(windows, allow(dead_code))]` so Linux tests cover it. Its contents, in order:
     - shebang
     - `trap 'rm -f -- <q(config)> <q(script)>' EXIT` (still needed for early exits)
     - the echo lines
     - `provider_command`
     - **a new plain line `rm -f -- <q(config)> <q(script)>`**
     - `final_cd_command`
     - `exec_line`

     `<q(..)>` means `shell_single_quote`.
  4. If every terminal candidate fails, remove the files before returning `Err`.
  5. In `open_provider_terminal`, keep the provider lookup (which needs `State`) on the async side. Then run `launch_terminal_with_env(env_vars, provider_id, cwd)` with owned arguments inside `tokio::task::spawn_blocking`, mapping a `JoinError` to `Err(String)`.
- **Acceptance criteria**:
  - On Unix, the config file mode is `0o600` and scripts are `0o700`.
  - Two consecutive calls produce different paths.
  - A prefix containing `/` or `..` stays inside `temp_dir`.
  - `grep -n "process::id()" src-tauri/src/commands/misc.rs` returns nothing (this also covers `let pid = std::process::id()`).
  - The generated Unix launcher contains an `rm -f` line for the config after the provider command and before the `exec` line.
- **Test plan**: In `misc.rs` tests:
  - `private_temp_file_is_owner_only` (`#[cfg(unix)]`, `mode() & 0o777 == 0o600`)
  - `private_temp_script_is_owner_executable` (`#[cfg(unix)]`, `0o700`)
  - `private_temp_files_are_unique`
  - `private_temp_file_sanitizes_prefix` (prefix `"../evil/x"`: parent equals `temp_dir`)
  - `launcher_script_removes_config_before_exec`
  - `launcher_script_quotes_paths`
  - `write_claude_config_roundtrip`

  Run `cargo test --lib commands::misc`.
- **Risks / compat**: The Windows and macOS branches cannot be compiled here; keep those edits mechanical, and CI covers them. Claude reads `--settings` at startup, and the new `rm` runs only after the `claude` process exits. Windows `.bat` files already `del` themselves after `claude` returns.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 found the most important fact: the EXIT trap never fires because the script `exec`s. The key file therefore persists indefinitely, which is worse than the original claim. I **added** the explicit `rm` line and a pure script builder so it is testable on Linux.
  - **Corrected** the scope: the other-user exposure is Linux-only.
  - **Broadened** the grep criterion to catch `let pid = std::process::id()`.
  - Raised Effort to M: six sites across three platforms plus a builder and `spawn_blocking`.
  - Pitfall: `tempfile::Builder::permissions` must be `#[cfg(unix)]`.
  - Pitfall: do not keep the `NamedTempFile` alive across the terminal spawn on Windows; drop it.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B13 `shell-misc` (wave 1)

<a id="shell-07"></a>

### SHELL-07: Freeze the effective app config dir for the session and make the settings getter return the stored value (stop mid-session re-pointing and accidental override deletion)
- **Type**: fix
- **Priority**: P1
- **Effort**: S
- **Files**: src-tauri/src/app_store.rs, src-tauri/src/commands/settings.rs, src-tauri/src/lib.rs
- **Problem**:
  - **Mid-session re-pointing.**
    - `get_app_config_dir()` (`config.rs:183-186`) reads a global cache. `refresh_app_config_dir_override` rewrites that cache at runtime, and both the getter command (`commands/settings.rs:289-291`) and `set_app_config_dir_to_store` (`app_store.rs:113`) call it.
    - The frontend calls `setAppConfigDirOverride` on every settings save (`src/hooks/useSettings.ts:363`), and "Restart later" exists (`SettingsPage.tsx:155-158`).
    - After a directory change, the open SQLite connection stays on the old dir while later `get_app_config_dir()` calls return the new one. Affected consumers: backups (`database/backup.rs:239,299,517,564,643,677`; `backup_database_file` snapshots `get_app_config_dir()/cc-switch.db`, not the open DB), skills (`services/skill.rs:478,489,1162`), `openclaw_config.rs:386,1020`, `hermes_config.rs:364`, and `codex_history_migration.rs:319,750`.
  - **Accidental deletion of the override.** If the stored dir does not exist, for example an unmounted drive:
    1. The getter returns `None` (`app_store.rs:44-51`).
    2. The UI sets `appConfigDir` to `undefined` (`useDirectorySettings.ts:181-214`).
    3. The next unrelated settings save sends `setAppConfigDirOverride(null)` (`useSettings.ts:320,363`).
    4. That deletes the stored key (`app_store.rs:90,95`).
  - `migrate_app_config_dir_from_settings` (`app_store.rs:128-135`) is a no-op that logs a misleading "migration removed, please reconfigure" at info on every launch, and re-reads the store mid-setup (`lib.rs:840`).
- **Proposed solution**:
  - **Session value**:
    - Add `static SESSION_APP_CONFIG_DIR: OnceLock<Option<PathBuf>>` behind a small `SessionDir` wrapper type, so tests can use local instances.
    - `pub fn init_session_app_config_dir(value: Option<PathBuf>)`: the first call wins; later calls log a warning and are ignored.
    - `get_app_config_dir_override()` returns `SESSION.get().cloned().flatten()`.
    - Delete `override_cache`, `update_cached_override` and `refresh_app_config_dir_override`.
  - **Stored value**:
    - pure `fn stored_dir_string(value: Option<&serde_json::Value>) -> Option<String>`: trimmed and non-empty; a non-string logs a warning and returns `None`.
    - `pub fn read_stored_app_config_dir(app) -> Option<String>`: raw, with no existence check.
    - `pub fn resolve_stored_app_config_dir(app) -> Option<PathBuf>`: stored string → `resolve_path` → exists check, keeping today's startup warning. SHELL-08 replaces this with a tri-state.
  - Setup (`lib.rs:322`): `app_store::init_session_app_config_dir(app_store::resolve_stored_app_config_dir(app.handle()));`, still before `panic_hook::init_app_config_dir`.
  - `set_app_config_dir_to_store` only saves and no longer touches the session value.
  - The `get_app_config_dir_override` command returns `Ok(read_stored_app_config_dir(&app))`.
  - Delete `migrate_app_config_dir_from_settings` and its call (`lib.rs:838-841`).
- **Acceptance criteria**:
  - `grep -rn "init_session_app_config_dir" src-tauri/src` shows only the definition, the single setup call, and tests. Neither the setter nor the getter command can change `get_app_config_dir()` mid-session.
  - The getter command returns the stored string even if the path does not exist. Saving unrelated settings while the dir is missing therefore no longer deletes the override, because the frontend sends back the same string.
  - The startup info line "app_config_dir 迁移功能已移除" is gone.
- **Test plan**: In `app_store.rs` tests:
  - `session_dir_first_set_wins` (local `SessionDir`, no globals)
  - `stored_dir_string_trims_and_rejects_empty`
  - `stored_dir_string_rejects_non_string`
  - `stored_dir_string_keeps_tilde_and_missing_paths`
  - `resolve_path_cases` (`~`, `~/x`, `~\x`, absolute)

  Run `cargo test --lib app_store` and `pnpm test:unit` (the SettingsDialog suites must still pass).
- **Risks / compat**: `app_paths.json` keeps the same key and format. The UI now shows the raw stored string (for example `~/data`) instead of the expanded path, and `sanitizeDir` compares strings consistently. A new dir takes effect only after restart, as the UI already says. Integration tests never touch `app_store`; a `None` session value keeps the `$HOME/.cc-switch` / `CC_SWITCH_TEST_HOME` fallback.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 confirmed this and found the stronger consequence: an unrelated save while the dir is missing permanently deletes the override. I re-verified the frontend path, added it to the Problem, and made it an acceptance criterion.
  - **Replaced** acceptance criterion 1, which was untestable without an `AppHandle`, with a structural check: a single writer, verified by grep. Pure helpers are unit-tested.
  - Pitfall: `get_app_config_dir()` is also called before setup (panic hook default) and by integration tests. An uninitialized session must behave exactly like "no override".
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B12 `shell-startup` (wave 1)

<a id="shell-08"></a>

### SHELL-08: Ask the user (Retry / Use default this session / Exit) when the configured data directory is missing at startup
- **Type**: feature
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/app_store.rs, src-tauri/src/lib.rs
- **Problem**: When the stored override path does not exist, `read_override_from_store` falls back silently (`app_store.rs:44-51`). This happens, for example, when an external or network drive is not mounted yet as autostart fires at login:
  ```rust
  if !path.exists() {
      log::warn!("Store 中配置的 app_config_dir 不存在: {path:?}\n 将使用默认路径。");
      return None;
  }
  ```
  Setup then opens or creates `~/.cc-switch/cc-switch.db` (`lib.rs:453`) and runs every live-config import into it. The user sees their providers "vanish", and edits made in that session go to a different DB.
- **Proposed solution**:
  1. In `app_store.rs`:
     - `pub enum OverrideLookup { NotConfigured, Available(PathBuf), Missing(PathBuf) }`
     - pure `fn classify_override(stored: Option<&str>, exists: impl Fn(&Path) -> bool) -> OverrideLookup` (uses `resolve_path`)
     - `pub fn lookup_stored_app_config_dir(app) -> OverrideLookup`, which replaces SHELL-07's `resolve_stored_app_config_dir`.
  2. In `lib.rs`, next to `show_database_init_error_dialog`:
     - `enum MissingDirChoice { Retry, UseDefault, Exit }`.
     - pure `fn map_missing_dir_dialog_result(res: &MessageDialogResult, retry: &str, use_default: &str) -> MissingDirChoice`:
       - `Yes | Ok | Custom(retry)` → Retry
       - `No | Custom(use_default)` → UseDefault
       - anything else (`Cancel`, `Custom(exit)`, closed) → Exit
     - `fn show_missing_config_dir_dialog(app, path) -> MissingDirChoice` uses `MessageDialogButtons::YesNoCancelCustom(retry, use_default, exit)` with `blocking_show_with_result()` (tauri-plugin-dialog 2.6.0, `lib.rs:267,366`). It picks zh/en text via `is_chinese_locale()`. The existing helper (`lib.rs:1951-2014`) is 2-button/bool, so it cannot be reused as-is.
  3. At the **very start of setup**, replacing `lib.rs:322`, **before** `panic_hook::init_app_config_dir` (`:323`) and the log plugin init (`:338-372`), resolve the value with a loop:
     - `NotConfigured` → `None`
     - `Available(p)` → `Some(p)`
     - `Missing(p)` → show the dialog: `Retry` → loop again; `UseDefault` → `None`; `Exit` → `std::process::exit(1)`

     Then call `init_session_app_config_dir(value)`. Keep the outcome in a variable and log it right after the logger is initialized, because logging is not up yet.
  4. "Use default" does not touch `app_paths.json`. Thanks to SHELL-07 the user can see and clear the stale path in Settings.
- **Acceptance criteria**:
  - The dialog is shown only for `Missing`.
  - Retry re-evaluates the path.
  - "Use default" runs the session with `None` and leaves the stored override intact.
  - Exit terminates before the DB, logs or crash-log dir are created in the default location.
  - The check runs before `panic_hook::init_app_config_dir` and the log plugin init.
- **Test plan**:
  - In `app_store.rs`: `classify_not_configured_for_none_or_blank`, `classify_missing_for_nonexistent_path` (tempdir created then removed), `classify_available_for_existing_dir`, `classify_expands_tilde` (the `exists` closure records the path it was asked about).
  - In `lib.rs` tests: `map_result_yes_is_retry`, `map_result_no_is_use_default`, `map_result_cancel_is_exit`, `map_result_custom_labels`.
  - Run `cargo test --lib app_store` and `cargo test --lib map_result`.
- **Risks / compat**: Users whose dir is unavailable get a blocking dialog at login; that is intended. Showing a blocking dialog from `setup` on the main thread is already done by `show_database_init_error_dialog`. The dialog itself is not unit-testable; the mapping and classification are. The stored format is unchanged.
- **Depends on**: SHELL-07
- **Review notes**:
  - Skeptic 1 confirmed this ticket.
  - **Fixed** the placement: it must precede the panic-hook and logger init, because both derive their dirs from `get_app_config_dir()`.
  - **Specified** the 3-button API and the result mapping, including Escape/close → Exit.
  - Did not add a "clear setting" button; SHELL-07's raw getter makes clearing possible in Settings.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B12 `shell-startup` (wave 1)

<a id="shell-09"></a>

### SHELL-09: Run tool-version probes off the async workers and fetch npm dist-tags cheaply with a short timeout
- **Type**: perf
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/commands/misc.rs
- **Problem**:
  - **Blocking probes on tokio workers.** The About page fans out one `get_tool_versions` invoke per tool, concurrently (`AboutSection.tsx:351-355`, `Promise.all`), so opening it starts 7 async commands. Each runs a blocking probe directly on a tokio worker (`misc.rs:733-751`):
    - `try_get_version` spawns `$SHELL -lic "<tool> --version"` with `.output()` (`misc.rs:1000-1012`), an interactive login shell that loads rc files and nvm.
    - `scan_cli_version` walks directories and spawns more processes.
    - The WSL path does the same through `try_get_version_wsl`.

    The local proxy runs on the same runtime (`proxy/server.rs:141,156`). On machines with ≤7 cores this can occupy every worker for the duration of the slowest login shell and stall proxied requests.
  - **Full packument download.** The latest version comes from the full npm packument (`misc.rs:900-907`), which is large for `@anthropic-ai/claude-code`:
    ```rust
    let url = format!("https://registry.npmjs.org/{package}");
    let json = resp.json::<serde_json::Value>().await.ok()?;
    json.get("dist-tags")?.as_object().cloned()
    ```
  - **No per-request timeout.** The global client's 600 s applies (`proxy/http_client.rs:217`). The frontend caches results for 10 minutes (`AboutSection.tsx:194`).
- **Proposed solution**:
  1. In `get_single_tool_version_impl` (`misc.rs:716-800`), run the whole local probe inside `tokio::task::spawn_blocking`. That covers the WSL branch, Windows `scan_cli_version`, and Unix `try_get_version` with its `scan_cli_version` fallback. Use owned args: `tool` is `&'static str` from `VALID_TOOLS`, and the WSL shell/flag become `Option<String>`. Map a `JoinError` to `ShellProbe::FoundButFailed(format!(...))`.
  2. Add `fn npm_dist_tags_url(pkg: &str) -> String` returning `https://registry.npmjs.org/-/package/{pkg with '/' → "%2f"}/dist-tags`.
     - `fetch_npm_dist_tags` tries that URL first. If the response is 2xx and its body is a JSON object, use it as the dist-tags map (the shape `pick_latest_version` already consumes).
     - Otherwise fall back to today's packument request and `.get("dist-tags")`.
  3. Add `const REGISTRY_TIMEOUT: Duration = Duration::from_secs(10)` and apply `.timeout(REGISTRY_TIMEOUT)` to every npm, GitHub and PyPI request.
  4. Keep the sequential loop in `get_tool_versions`; no `join_all`.
- **Acceptance criteria**:
  - In this command path, `try_get_version*` and `scan_cli_version` are called only inside the `spawn_blocking` closure (code inspection plus grep).
  - The dist-tags endpoint is tried first, with the packument as fallback.
  - Every registry request carries `.timeout(REGISTRY_TIMEOUT)` (≤10 s).
  - The `ToolVersion` payload is unchanged.
- **Test plan**: Add `npm_dist_tags_url_encodes_scoped_packages` (`@anthropic-ai/claude-code` → `…/-/package/@anthropic-ai%2fclaude-code/dist-tags`) and `npm_dist_tags_url_unscoped`. The existing `pick_latest_version` / `compare_semver` tests stay unchanged. Run `cargo test --lib commands::misc` and `cargo clippy -- -D warnings`.
- **Risks / compat**: The dist-tags endpoint matches npm CLI behavior but cannot be exercised offline; the fallback covers it. The WSL and Windows branches compile only in CI. The payload shape is unchanged.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 rated this PARTIALLY_CONFIRMED: the "sequential" premise is moot, because the only caller already parallelizes per tool. **Dropped** `join_all` and `collect_tool_versions`.
  - The blocking problem is worse than stated (7 concurrent blocked workers), so `spawn_blocking` is the core of the ticket.
  - **Lowered** to P2/S.
  - Pitfall: `get_single_tool_version_impl` carries a stray `#[tauri::command]` attribute (`misc.rs:715`). Leave it as is; SHELL-17 moves it verbatim.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B13 `shell-misc` (wave 1)

<a id="shell-10"></a>

### SHELL-10: Run background session-usage syncs, cost backfill and periodic backups on the blocking pool
- **Type**: perf
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/lib.rs
- **Problem**: The startup task and background timers call synchronous, I/O-heavy functions directly inside `tauri::async_runtime::spawn(async move { ... })`, on the runtime shared with the local proxy:
  - `periodic_backup_if_needed` at startup (`lib.rs:1071`) and in the daily timer (`:1085`). It does a DB file backup, cleanup, `rollup_and_prune` and `PRAGMA incremental_vacuum` (`database/backup.rs:236`).
  - `backfill_missing_usage_costs` (`services/usage_stats.rs:1711`).
  - The four session-log syncs at startup and every 60 s (`lib.rs:1097-1150`): `sync_claude_session_logs` (`services/session_usage.rs:61`), `sync_codex_usage`, `sync_gemini_usage`, `sync_opencode_usage`.

  Evidence (`lib.rs:1127-1135`):
  ```rust
  loop {
      interval.tick().await;
      run_step("Session usage periodic sync",
          crate::services::session_usage::sync_claude_session_logs(db));
  ```
  `sync_single_file` also re-reads every changed transcript from line 1 (`session_usage.rs:182-213`). Tokio work-stealing keeps other tasks moving, but on 2-4 core machines proxied streams see latency spikes while a scan occupies a worker.
- **Proposed solution**:
  - Add `async fn run_blocking<T, F>(name: &'static str, db: Arc<Database>, f: F)` where `F: FnOnce(&Database) -> Result<T, AppError> + Send + 'static` and `T: Send + 'static`.
    - It awaits `tauri::async_runtime::spawn_blocking(move || f(&db))`.
    - On `Err(e)` it logs `"{name} failed: {e}"` at warn.
    - On a `JoinError` (panic) it logs `"{name} panicked: {e}"` at error and returns normally.
  - Startup backup: `run_blocking("Periodic backup on startup", …)`. Keep the existing message text inside the closure if it differs.
  - Daily timer: same pattern, keeping `"Periodic maintenance timer failed: {e}"`.
  - Session syncs: one `spawn_blocking` per batch (startup batch, then each 60-s tick). The closure calls the existing `run_step(...)` for each step, so every log message stays byte-identical.
  - No new startup delay.
- **Acceptance criteria**:
  - No sync scan, backfill or backup function is called directly inside an `async` block in `lib.rs`.
  - Log messages and schedules are unchanged.
- **Test plan**: In `lib.rs` tests (`#[tokio::test]`, current_thread):
  - `run_blocking_runs_off_the_calling_thread`: record `std::thread::current().id()` in the test. The closure stores its own `ThreadId` in an `Arc<Mutex<Option<ThreadId>>>`. Assert the IDs differ. Do **not** compare thread names: tokio 1.50 names both worker and blocking threads `tokio-rt-worker`.
  - `run_blocking_swallows_errors`: the closure returns `Err`, and the call returns normally.
  - `run_blocking_survives_panic`: the closure panics, and the call returns normally.

  Use `Database::memory()`. Run `cargo test --lib run_blocking` and `cargo clippy -- -D warnings`.
- **Risks / compat**: This is a pure scheduling change. DB mutex contention is unchanged, because the lock is taken per query.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed the problem but called the impact "latency spikes, not a stall", so I reworded the Problem.
  - **Replaced** the thread-name test, which cannot work, with a ThreadId test.
  - **Dropped** the 10 s first-sync delay; it contradicted "behavior unchanged" and only moves the contention.
  - Switched to a closure-based helper.
  - **Overlap**: DATA-07's `lib.rs` half is the same change. This ticket owns `lib.rs`, and DATA-07 should be narrowed to `commands/usage.rs`.
  - Out of scope: making `sync_single_file` incremental (DATA-12).
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B12 `shell-startup` (wave 1)

<a id="shell-12"></a>

### SHELL-12: Parse tray menu event ids into a typed action (with tests) and delete the unreachable Auto path
- **Type**: test
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/tray.rs
- **Problem**:
  - **Untested parsing.** Tray event routing is string-prefix parsing spread across three functions, and none of it is tested. It also mixes parsing with side effects:
    - `handle_tray_menu_event` (`tray.rs:942-997`)
    - `handle_profile_tray_event` (`:386-468`; parses `profile_<scope>_<uuid>` and `profile_none_<scope>`)
    - `handle_provider_tray_event` (`:471-501`)
  - **Dead Auto path.** `create_tray_menu` only builds provider item ids as `prefix + provider id` (`tray.rs:737-741`), so no `*_auto` item exists. Yet `"<prefix>auto"` routes to about 90 lines of `handle_auto_click` (`:504-590`, four `block_on`).
    - `AUTO_SUFFIX` is used only at `:475`, and `TrayTexts::_auto_label` (`:56`) is never read.
    - A provider whose id is literally `auto`, possible via imported or synced data, would enable proxy takeover and failover instead of switching:
    ```rust
    if let Some(suffix) = event_id.strip_prefix(section.prefix) {
        if suffix == AUTO_SUFFIX {
            ... handle_auto_click(&app_handle, &app_type) ...
    ```
- **Proposed solution**:
  - Add `enum TrayMenuAction { ShowMain, OpenWebsite, ToggleLightweight, Quit, ClearProfile(ProfileScope), ApplyProfile(ProfileScope, String), SwitchProvider(AppType, String), Ignored(String) }` and a pure `fn parse_tray_menu_event(id: &str) -> TrayMenuAction`.
  - Parse in this order: static ids, then `profile_`, then section prefixes. No prefix is a prefix of another.
  - Malformed `profile_*` ids (an unknown scope, or no `_` after the scope) become `Ignored` and are logged at error, exactly as today. They must **not** fall through to provider parsing.
  - `handle_tray_menu_event` becomes a `match` on the action, with side effects unchanged.
  - Delete `AUTO_SUFFIX`, `handle_auto_click`, and `TrayTexts::_auto_label` together with its initializers (`:105,115,125,135`).
- **Acceptance criteria**:
  - All existing ids route exactly as before.
  - `claude_auto` parses to `SwitchProvider(Claude, "auto")`.
  - Malformed profile ids parse to `Ignored`.
  - `grep -rn "handle_auto_click\|AUTO_SUFFIX\|_auto_label" src-tauri/src` returns nothing.
- **Test plan**:
  - `parses_static_items` (`show_main`, `open_website`, `lightweight_mode`, `quit`)
  - `parses_provider_ids_with_underscores` (`claude_my_id_1` → Claude, `my_id_1`)
  - `parses_each_section_prefix` (`claude_`, `codex_`, `gemini_`, `grokbuild_`)
  - `parses_profile_apply_and_none` (`profile_<scope>_<uuid>`, `profile_none_codex`)
  - `malformed_profile_ids_are_ignored_not_providers` (`profile_bogus_x`, `profile_claude`)
  - `auto_suffix_is_a_regular_provider`
  - `empty_placeholder_parses_as_provider` (`claude_empty`; disabled items emit no events)

  Run `cargo test --lib tray`.
- **Risks / compat**: This removes an unreachable feature path. Tray ids are unchanged. `set_proxy_flags_sync` and the failover helpers still have other callers, so no new dead code appears.
- **Depends on**: none (SHELL-11 builds on it)
- **Review notes**:
  - Skeptic 2 confirmed this at 0.9.
  - **Added** the malformed-profile semantics, which must not fall through, plus the parse order and two extra tests.
  - Land this before SHELL-11.
- **Verdict**: ACCEPT
- **Batch**: B12 `shell-startup` (wave 1)

<a id="shell-15"></a>

### SHELL-15: Remove the unused token-returning Copilot IPC commands and the unused window permission, and narrow CSP connect-src
- **Type**: security
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/commands/copilot.rs, src-tauri/src/lib.rs, src/lib/api/copilot.ts, src-tauri/tauri.conf.json, src-tauri/capabilities/default.json, tests/config/tauriCsp.test.ts (new)
- **Problem**:
  - **Token-returning commands.** `copilot_get_token` and `copilot_get_token_for_account` (`commands/copilot.rs:153-175`, registered at `lib.rs:1498-1499`) return a live Copilot bearer token to the webview. Their only references are the unused wrappers `copilotGetToken` / `copilotGetTokenForAccount` (`src/lib/api/copilot.ts:120,226`); grep over `src` and `tests` finds no callers. The manager methods stay in use by the proxy (`forwarder.rs:1585,1589`).
  - **Unused permission.** `core:window:allow-set-skip-taskbar` (`capabilities/default.json:12`) is unused by the frontend; skip-taskbar is only called from Rust.
  - **Broad CSP.** `connect-src 'self' ipc: http://ipc.localhost https: http:` (`tauri.conf.json:29`) allows any host. The only direct frontend network call is `fetch("https://models.dev/api.json")` (`ModelsDevPickerDialog.tsx:27,164`). The updater goes through IPC, and there is no EventSource, WebSocket, XHR or `plugin-http` usage.
- **Proposed solution**:
  1. Remove the two commands, their `generate_handler!` entries, and the two TS wrappers.
  2. Remove `core:window:allow-set-skip-taskbar` from `default.json`.
  3. Set `connect-src` to `'self' ipc: http://ipc.localhost https://models.dev`. Leave `img-src` unchanged: GitHub avatars and URL provider icons need it.
  4. Do **not** add `devCsp` (it is moot: `tauri dev` loads `devUrl` directly), and do **not** touch `assetProtocol` / `protocol-asset` (DEVEX-13 owns those).
- **Acceptance criteria**:
  - No IPC command returns a raw Copilot token (grep `get_valid_token` in `commands/`).
  - `connect-src` contains no bare `https:` / `http:` source.
  - The capability no longer grants set-skip-taskbar.
  - `grep -rnE "fetch\(|EventSource|WebSocket|XMLHttpRequest|sendBeacon" src` shows only the models.dev fetch, and each allowed host is documented in the test file.
  - `cargo clippy -- -D warnings`, `pnpm typecheck` and `pnpm test:unit` pass.
- **Test plan**: Vitest `tests/config/tauriCsp.test.ts`, reading `src-tauri/tauri.conf.json` and `src-tauri/capabilities/default.json` with `fs`:
  - "connect-src has no scheme-wide sources"
  - "connect-src allows IPC and models.dev"
  - "capability does not grant set-skip-taskbar"

  Run `pnpm test:unit`, `pnpm typecheck`, `cargo clippy -- -D warnings`.
- **Risks / compat**:
  - The CSP is enforced only in packaged builds, not in `tauri dev` or jsdom, so a missed runtime fetch would fail only in release. That is why the grep is mandatory.
  - If models.dev redirects to another host, the picker shows its existing error state (`ModelsDevPickerDialog.tsx:290-295`) instead of crashing.
  - Narrowing `connect-src` does not stop GET exfiltration through `img-src`; the real gain is removing the token commands.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed the facts.
  - **Removed** the asset-protocol part, because DEVEX-13 already owns it (same files and same tauri-build pairing).
  - **Dropped** `devCsp` as moot.
  - **Reframed** the CSP as defense in depth.
  - **Moved** the config assertions to a vitest file, so the heavily edited `lib.rs` gets no `include_str!` test.
  - Coordinate with DEVEX-01 (same `default.json`) and DEVEX-13 (same `security` block); conflicts are trivial.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B12 `shell-startup` (wave 1)

<a id="shell-16"></a>

### SHELL-16: Move provider-terminal launching out of `commands/misc.rs` into the child module `commands/misc/terminal.rs`
- **Type**: refactor
- **Priority**: P3
- **Effort**: M
- **Files**: src-tauri/src/commands/misc.rs, src-tauri/src/commands/misc/terminal.rs (new)
- **Problem**: `commands/misc.rs` is 5,414 lines covering unrelated concerns. Provider-terminal launching takes about 930 lines at `:2596-3523`, plus terminal-only shell helpers at about `:1076-1188` and tests at about `:3543-3662` and `:5200-5414`. Other modules reach in by path: `commands/hermes.rs:139` calls `crate::commands::misc::launch_terminal_running`.
- **Proposed solution**:
  - In `misc.rs`, declare `mod terminal;`. In Rust 2018+, a non-`mod.rs` file resolves this to `commands/misc/terminal.rs`, so do **not** rename `misc.rs`. Start `terminal.rs` with `use super::*;` so private and cfg-gated helpers resolve without per-platform import lists.
  - Move these items **verbatim**:
    - `open_provider_terminal`, `extract_env_vars_from_config`, `resolve_launch_cwd`, `launch_terminal_with_env`, `write_claude_config`
    - SHELL-05's `write_private_temp_file` and `build_provider_launcher_script`
    - all `launch_macos_*`, `launch_linux_terminal`, `which_command`, `launch_windows_terminal`, `run_windows_start_command`, `launch_terminal_running`
    - `escape_windows_batch_value`, `build_windows_cwd_command*`, `applescript_*`
    - `build_exec_line`, `build_provider_command_line`, `provider_command_flag_for_shell`, `build_final_shell_cd_command`, `get_user_shell`, `fallback_user_shell`
    - their tests, into `#[cfg(test)] mod tests { use super::*; }`

    **Rule**: an item moves only if every reference to it, under every cfg, is in moved code. Grep the whole file, not just the Linux build.
  - Items that stay in `misc.rs` because tool management also uses them: `shell_single_quote`, `is_valid_shell`, `is_valid_shell_flag`, `default_flag_for_shell`, `decode_command_output`, `CREATE_NO_WINDOW`.
  - Re-exports in `misc.rs`:
    - `pub use terminal::*;`, which carries the `#[tauri::command]` hidden macro for `open_provider_terminal`, so `generate_handler!` paths are unchanged.
    - `pub(crate) use terminal::launch_terminal_running;`, used by `run_tool_lifecycle_action` (`misc.rs:209`) and `hermes.rs:139`. That path stays valid.

    Items the parent calls need `pub(super)`.
- **Acceptance criteria**:
  - The move is verbatim: `git diff --color-moved=zebra` shows no edited lines inside moved blocks other than visibility.
  - The per-platform attribute counts (`cfg(target_os = "windows")`, `"macos"`, `"linux"`) and the `#[test]` count, summed over `misc.rs` + `terminal.rs`, equal the pre-change counts. Record both in the PR description.
  - `misc.rs` shrinks by ≥1,200 lines.
  - IPC command names are unchanged.
  - `cargo test`, `cargo clippy -- -D warnings` and `cargo fmt --check` are clean on Linux.
  - The PR states that Windows and macOS compilation is verified only by the CI matrix.
- **Test plan**: Run `cargo test --lib commands::misc`; the moved tests run under `commands::misc::terminal::tests`. Then run `cargo clippy -- -D warnings`, `cargo fmt --check`, and the cfg/test count script.
- **Risks / compat**: The `cfg(windows)` / `cfg(macos)` code cannot be compiled in this container. The child-module + `use super::*` layout minimizes name-resolution breakage. Move each item's `#[cfg_attr(windows, allow(dead_code))]` with it.
- **Depends on**: SHELL-05
- **Review notes**:
  - Skeptic 2 rated this PARTIALLY_CONFIRMED.
  - **Lowered** the line target: about 1,350 lines move, so ≥1,500 was unreachable.
  - **Completed** the shared-helper inventory.
  - **Switched** to a child module with `use super::*` instead of a sibling `terminal.rs` + `shell_util.rs`, to reduce the unverifiable cfg risk.
  - **Added** mechanical move and count checks.
  - Value is maintainability only (P3).
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B13 `shell-misc` (wave 1)

