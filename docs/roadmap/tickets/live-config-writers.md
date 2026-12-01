# Live-config writers (LIVE-xx)

Scope: every code path that writes a CLI's own config: Claude `settings.json` / `~/.claude.json`, Codex `auth.json` / `config.toml`, Gemini `.env` / `settings.json`, Grok `config.toml`, OpenCode, OpenClaw (JSON5), Hermes (YAML), Claude Desktop, and the prompt files (CLAUDE.md, AGENTS.md, GEMINI.md).
Line references are against `613fef7`. Size: S < 1 day · M 1–3 days · L 3–8 days.

**Common test gap.** No test covers any writer for atomicity, permissions, symlinks, BOM/CRLF, malformed input or comment preservation. Add `src-tauri/tests/live_writer_robustness.rs`: a table of *writer × hazard* run on all three OS CI jobs. Every ticket below adds its rows there.

---

### LIVE-01 · Windows `atomic_write` deleted the target before renaming · ✅ Done (`e5a0977`)
**Type** fix · **P0** · **S** · `src-tauri/src/config.rs:~332–342`
- **Problem:** `fs::remove_file(path)` then `fs::rename(tmp, path)`. Rust's `rename` already replaces the target on Windows. If the rename failed (antivirus, an editor lock, a sharing violation), the live config was gone.
- **Fix:** a single `rename` path, with up to 4 retries and backoff on `PermissionDenied`.
- **AC:** the target is never deleted before a successful rename. A unit test checks that a failed rename leaves no temp file and the target unchanged.

### LIVE-02 · `atomic_write` never fsynced · ✅ Done (`e5a0977`)
**Type** robustness · **P1** · **S**
- **Problem:** only `flush()` was called (a no-op for `File`). After power loss on ext4, xfs or APFS, configs could be zero-length.
- **Fix:** `sync_all()` on the temp file before the rename, then fsync the parent directory on Unix. The guarantee is documented in the doc comment.

### LIVE-03 · Key-bearing files were created world-readable · ✅ Done (`e5a0977`)
**Type** security · **P1** · **S**
- **Problem:** `File::create` follows the umask (usually 0644) for new `settings.json`, `auth.json`, `config.toml`, the Claude Desktop profile and the Hermes/OpenClaw backups. The Gemini `.env` was chmodded only after the rename.
- **Fix:** add `atomic_write_secret`, which creates new files with mode 0600 and keeps the mode of existing files. `write_json_file` and `write_text_file`, and the Codex, Claude Desktop, Hermes, OpenClaw, Claude MCP and Gemini MCP writers, now use it.
- **AC:** Unix test: a newly created file is 0600 and an existing 0640 file stays 0640.
- **Follow-up:** the Gemini `.env` writer still writes and then chmods; switch it to `atomic_write_secret` (tracked in LIVE-16).

### LIVE-04 · Writes replaced symlinked configs with regular files · ✅ Done (`e5a0977`)
**Type** fix · **P1** · **M**
- **Problem:** the temp file was created next to the link and renamed over it, which detached stow, chezmoi and home-manager dotfiles.
- **Fix:** resolve the link (`canonicalize`, or `read_link` for dangling links), then write the temp file next to the real target and rename onto it.
- **AC:** Unix test: the path is still a symlink after the write and the target has the new content.
- **Follow-up:** a read-only target (Nix store) should fail with a dedicated "managed by Nix/home-manager" message.

### LIVE-05 · Failed writes left `*.tmp.*` files containing API keys · ✅ Done (`e5a0977`)
**Type** security · **P2** · **S**
- **Fix:** an RAII guard removes the temp file on every error path. Temp names are now hidden and random (`.<name>.tmp.<uuid>`).

### LIVE-06 · ✅ Done · Gemini `settings.json` is reset to `{}` when it fails to parse
**Type** fix (data loss) · **P0** · **S**
- **Evidence:** `services/provider/live.rs:~1605` (`read_json_file(..).unwrap_or_else(|_| json!({}))`) and `gemini_config.rs:~306`.
- **Problem:** a comment, trailing comma or BOM in `~/.gemini/settings.json` wipes `mcpServers`, `theme`, `tools` and everything else on the next switch.
- **Steps:**
  1. Parse with a JSONC-tolerant reader: strip comments and trailing commas, the same approach as `services/omo.rs:~95`.
  2. If the file still fails to parse, return `AppError::LiveConfigUnreadable { app, path }` and do not write.
  3. Show the error in the UI with an "Open file" button.
- **AC:** tests with a commented, a BOM-prefixed and an invalid `settings.json`. The content is either preserved or the switch errors. The file is never reset to `{}`.

### LIVE-07 · ✅ Done · A broken live file silently skips backfill and is then overwritten
**Type** fix (data loss) · **P1** · **M**
- **Evidence:** `services/provider/mod.rs:~2636`, `if let Ok(live_config) = read_live_settings(..)`. A parse error skips the backfill and the switch still writes.
- **Steps:** on a read or parse error, copy the raw bytes to `~/.cc-switch/backups/<app>/<ts>-<file>` (0600) and push `warnings: ["live_config_unreadable"]` into the switch result, or abort if the user setting "strict" is on.
- **AC:** integration test: with a malformed `~/.claude/settings.json`, after a switch the raw original exists in backups and the warning is returned.

### LIVE-08 · ✅ Done · Shared backup-before-overwrite for every live writer
**Type** feature/robustness · **P1** · **M**
- **Evidence:** only Hermes and OpenClaw back up and rotate (`hermes_config.rs:~363–412`, `openclaw_config.rs:~385–433`). `app_config.rs:~664` keeps a single `.bak`. Claude, Codex, Gemini, Grok, OpenCode, Claude Desktop and the prompt files have no backup.
- **Steps:**
  1. Add `live_backup::snapshot(app, path, current_bytes)`. It skips the copy when the bytes match the newest snapshot, writes with mode 0600, and rotates to `effective_backup_retain_count()`.
  2. Move the Hermes and OpenClaw code onto it.
  3. Call it from every writer before replacing a file.
- **AC:** each switch creates at most one backup per changed file, rotation keeps the newest N, and identical rewrites create none. This also unblocks FEAT "Live config backups view" (see the features file).

### LIVE-09 · `write_json_file` re-sorts the keys of user-owned files · ✅ Done
> `write_json_file`, used for all live files, now keeps key order thanks to serde_json's `preserve_order`. The new `write_json_file_sorted` is used only for CC Switch's own `config.json`. Unit test `live_json_writes_keep_key_order`: `{\"z\":1,\"a\":2}` still has `z` before `a` after an `env` edit.

**Type** fix/ux · **P2** · **S**
- **Evidence:** `config.rs:~274–286` calls `sort_json_keys`, although serde_json already runs with `preserve_order` (`Cargo.toml:26`).
- **Problem:** every switch reorders `~/.claude/settings.json`, `auth.json`, `opencode.json` and the Gemini `settings.json`. `$schema` moves away from the top and dotfile diffs get noisy.
- **Steps:** add `write_json_file_preserving` for live files; keep sorted output only for files CC Switch owns.
- **AC:** `{"z":1,"a":2}`, after an `env` edit, still has `z` before `a`.

### LIVE-10 · OpenCode rewrite drops JSONC comments and ignores `opencode.jsonc` · ✅ Done
> `write_opencode_config` now replaces only the root keys that changed, through the new `rewrite_json5_root_sections` helper, which reuses OpenClaw's CST editor and verifies the result parses to the intended value before writing; anything else falls back to a whole-file write. `get_opencode_config_path` prefers `opencode.jsonc` when it exists. This turned up a json-five 0.3.1 bug: its round-trip serializer emits block comments as `/* … *`, which also stopped OpenClaw configs containing block comments from being saved (LIVE-11 rejected the broken output). `repair_block_comments` restores them in both paths. Tests cover the AC (comments survive a provider add and remove, and no stray `opencode.json`) and block comments next to look-alike strings.

**Type** fix · **P1** · **M** · `opencode_config.rs:~46, 97, 106`
- **Steps:**
  1. Reuse OpenClaw's CST-preserving document editor (`OpenClawConfigDocument`, `openclaw_config.rs:~240–380`) to edit only the `provider` and `mcp` keys.
  2. Detect `opencode.jsonc` and prefer it when it exists.
- **AC:** a commented `opencode.jsonc` keeps its comments after a provider add or remove, and no stray `opencode.json` is created.

### LIVE-11 · OpenClaw validates the new JSON5 only after writing it · ✅ Done
> `next_source` is parsed as JSON5 before `atomic_write_secret`. If it is invalid, the write is refused and the file stays byte-identical.

**Type** fix · **P2** · **S** · `openclaw_config.rs:~361–369`
- **Steps:** parse `next_source` first; if it is invalid, return an error and write nothing.
- **AC:** a mutation that breaks serialization leaves the original file byte-identical.

### LIVE-12 · Hermes YAML splice deletes comments and never re-parses · ✅ Done (top-level comments)
> `find_yaml_section_range` now ends a section before the block of blank lines and column-0 comments that sits directly above the next top-level key, so a `# header` stays attached to its key. The spliced text is converted to CRLF when the file uses CRLF, and is re-parsed with `serde_yaml` before writing; if that fails, the write is refused. Tests cover the header and CRLF cases. Comments indented inside the rewritten section are still lost to `serde_yaml` re-serialization.

**Type** fix · **P2** · **M** · `hermes_config.rs:~245–470`
- **Problems:**
  - A column-0 comment above the next section falls inside the previous section's range (`find_yaml_section_range`) and gets deleted.
  - Comments inside a section are lost through the `serde_yaml` re-serialization.
  - `new_raw` is never re-parsed.
  - A CRLF file gets LF-only fragments spliced in.
- **Steps:**
  1. End a section at its trailing comment/blank block, so comments directly above the next key stay attached to that key.
  2. Run `serde_yaml::from_str(&new_raw)` before writing and abort on error.
  3. Keep the file's line-ending style.
- **AC:** a `# header` above `custom_providers:` survives a `model:` rewrite, CRLF is preserved, and an invalid splice errors.

### LIVE-13 · No detection of external changes for `~/.claude.json`, `settings.json` and `config.toml` · ✅ Done (proxy takeover snapshot writes excepted, see note)
> New `config::update_json_file_cas(path, mutate)`: a per-path lock, then read, mutate, and re-read just before the atomic rename. If the file changed in between, the mutation is re-applied once on the latest content; if it changed again, the call fails with `config_changed_on_disk` and nothing is written. `~/.claude.json` MCP writes (`set_mcp_servers_map`) now use it, so Claude Code's concurrent project and session updates are no longer overwritten. Tests cover both the merge and the error path. A text variant, `config::update_text_file_cas`, now covers the Codex `config.toml` MCP edits (`sync_single_server_to_codex`, `project_servers_to_codex`, `remove_server_from_codex`), and the proxy's Claude `settings.json` placeholder cleanup goes through the JSON helper. Provider switches now use it too (2026-12-01): with LIVE-20's provider-owned-keys merge in place, Codex `config.toml` (`write_codex_live_config_atomic`, the config step of `write_codex_live_atomic`) and Grok `config.toml` go through `update_text_file_cas` (merge on the latest content, retry once, `config_changed_on_disk` otherwise; identical content is not rewritten), and Claude `settings.json` provider switches go through `update_json_file_cas` with the same "keep keys added since the last write" rule (owned: `env`, `model`, `apiKeyHelper`; a non-JSON file falls back to the old whole-file write). Test `claude_switch_keeps_keys_added_by_claude_code_between_switches`. Not changed: the verbatim backup-restore branches inside `services/proxy/live_io.rs` (proxy internals, owned by another workstream) still write the stored text directly.

**Type** robustness · **P1** · **M**
- **Evidence:** `claude_mcp.rs:~104–119` does a plain read-modify-write of `~/.claude.json`, a file Claude Code rewrites constantly while it runs. There is no mtime or hash check outside OpenClaw (`openclaw_config.rs:~328`).
- **Steps:**
  1. Add a shared `LiveDoc { path, original_hash, mtime }` with compare-and-swap: re-read just before the rename. On mismatch, re-apply the merge once, then fail with `config_changed_on_disk`.
  2. Hold a process-wide lock per path.
- **AC:** a test that mutates the file between load and save gets either a merged result or an error, never a silently lost update.

### LIVE-14 · ✅ Done · CLI config-dir environment variables are ignored
**Type** fix · **P1** · **M**
- **Evidence:**
  - Claude (`config.rs:~37`) ignores `CLAUDE_CONFIG_DIR`.
  - Codex (`codex_config.rs:~158`) ignores `CODEX_HOME`.
  - Gemini (`gemini_config.rs:~9`) honors no environment variable.
  - OpenCode (`opencode_config.rs:~35`) ignores `XDG_CONFIG_HOME` and `OPENCODE_CONFIG`.
  - Hermes already honors `HERMES_HOME`, so behavior is inconsistent.
- **Steps:**
  1. Resolve in this order: the CC Switch settings override, then the CLI's environment variable, then the platform default.
  2. Expose the source that was used through `get_config_locations`.
  3. On macOS, also read login-shell environment variables (GUI apps don't inherit them) and warn when a shell profile sets a variable the app process doesn't see.
- **AC:** per-app unit tests with the variable set and unset, following the existing Hermes test pattern (`hermes_config.rs:~2392`).

### LIVE-15 · JSON readers fail on a UTF-8 BOM and don't keep CRLF · ✅ Done
> Readers strip a leading BOM. `write_json_file` and `write_text_file` now apply the existing file's text style through `apply_existing_text_style`: CRLF line endings and a UTF-8 BOM are kept when the file already had them, and LF files stay LF. Unit test `writes_keep_crlf_and_bom_of_the_existing_file`.

**Type** fix · **P2** · **S** · `config.rs:~251`, `claude_mcp.rs:~108`
- **Steps:** add a shared `read_text_lenient(path) -> (String, TextStyle { bom, crlf })` and have writers re-apply the same `TextStyle`.
- **AC:** BOM and CRLF fixtures for the Claude, Gemini and MCP files parse and round-trip byte-identically, apart from the edited keys.

### LIVE-16 · Gemini `.env` parser and serializer lose or corrupt lines · ✅ Done
> I wrote a dotenv-compatible parser in place of adding `dotenvy`. It handles `export` prefixes, single and double quotes, escapes inside double quotes, and inline ` #` comments. `write_gemini_env_atomic` now merges into the existing file: it rewrites only the keys in the new map plus the managed Gemini keys (removing managed keys the new config no longer has), and keeps comments, `export` lines and unknown variables such as `GOOGLE_CLOUD_PROJECT` verbatim. Values containing spaces, `#`, quotes or newlines are quoted, and the file ends with a newline. It is written via `write_text_file` (0600 from creation). Unit tests cover the AC.

**Type** fix · **P2** · **S** · `gemini_config.rs:~26–50, 126–140, 178–187`
- **Problems:**
  - Quotes are kept as part of the value.
  - `export KEY=` lines and comments are dropped.
  - Values containing a space, `#` or newline are written unquoted.
  - User-only variables such as `GOOGLE_CLOUD_PROJECT` vanish.
  - The file is chmodded only after the rename.
- **Steps:**
  1. Use a dotenv-compatible parser (`dotenvy`).
  2. Edit only the keys CC Switch manages; keep every other line verbatim.
  3. Quote values when needed and end the file with a trailing newline.
  4. Write with `atomic_write_secret`.
- **AC:** comments, `export` lines and unmanaged variables survive, and a value containing spaces round-trips.

### LIVE-17 · Gemini directory permissions are forced to 0700 on every write · ✅ Done
> Only directories that CC Switch creates get 0700, and a chmod failure is logged as a warning. Existing directories keep their mode.

**Type** robustness · **P3** · **S** · `gemini_config.rs:~163–172`
- **Steps:** chmod only directories CC Switch created; downgrade a chmod failure to a warning.
- **AC:** a pre-existing 0750 directory stays 0750.

### LIVE-18 · ✅ Done · Gemini two-file write is not transactional
> The new `config::with_file_rollback(paths, f)` snapshots each file's bytes and, if `f` fails, restores them (or removes files that didn't exist before). The Gemini `.env` + `settings.json` + `selectedType` writes are wrapped in it, and a fault-injection unit test checks that `.env` is restored and a newly created `settings.json` is removed. `settings.json` is now built once with `selectedType` merged in (`gemini_config::set_selected_type_in_value`) and written in a single pass. Claude Desktop's own snapshot helper was replaced by the shared `config::with_secret_file_rollback`, which restores with 0600 permissions and reports rollback failures in the returned error.

**Type** fix · **P2** · **M** · `live.rs:~1638–1657`
- **Problem:** `.env` is written, then `settings.json`, then `settings.json` again. There is no rollback, unlike Codex (`codex_config.rs:~246`) and Claude Desktop (`claude_desktop_config.rs:~950`).
- **Steps:**
  1. Build the final `settings.json` (including `selectedType`) once.
  2. Move the snapshot/rollback helper from `claude_desktop_config.rs` into `config.rs` and wrap both files in it.
- **AC:** an injected failure on the `settings.json` write restores `.env`.

### LIVE-19 · ✅ Done · Codex may truncate `config.toml` when the provider has no config text
**Type** fix · **P1** · **S** (verify the call path first)
- **Evidence:** `codex_config.rs:~235–238, 247, 310–319` map `None` to `""`. The `None` comes from `write_codex_provider_live_with_catalog` (`~1208`) and `write_codex_live_for_provider` (`~1713`).
- **Steps:**
  1. Treat `None` as "leave `config.toml` untouched", or merge only the routing keys with `toml_edit`.
  2. Only an explicit empty string empties the file.
- **AC:** switching to an auth-only Codex provider leaves the existing `config.toml` byte-identical.

### LIVE-20 · Grok and Codex `config.toml` are replaced wholesale from the DB snapshot · ✅ Done
> The new `merge_cli_owned_codex_tables`, built on toml_edit, carries over `[projects.\"…\"]` entries (trust levels) that are in the live `config.toml` but not in the provider snapshot, without overwriting entries the snapshot does define. It is applied to both Codex write paths and to Grok. Unit test covers the AC (a trust entry added between two switches survives). Provider-owned keys only (2026-12-01): `merge_live_into_provider_snapshot` starts from the snapshot text (so its formatting wins) and carries over every live entry that is neither in the snapshot, nor in a fixed provider-owned list (Codex: `model_provider`, `model`, `model_catalog_json`, `model_reasoning_*`, `review_model`, `disable_response_storage`, …; Grok: `models`, `model`, …), nor among the keys CC Switch itself wrote last time. That last set is recorded per file in `<app config dir>/live-written-keys.json` on each write (top-level keys plus `model_providers.<id>`; not during dry runs), so a previous provider's top-level `experimental_bearer_token` or `[model_providers.<old>]` is dropped while `[tui]`, `[notice]`, `mcp_servers`, user `[model_providers.ollama]` etc. added by the CLI or the user between switches survive. `[projects."…"]` entries are always merged as before. Without a record (first switch after upgrading, or a file written by something else) only trust entries are carried, because a previous provider's keys can't be told apart from CLI keys; when nothing needs carrying the snapshot is written byte for byte (takeover / restore unchanged), and an empty snapshot still empties the file (LIVE-19). Applied to both Codex write paths and Grok. Limitation: switch-away backfill can copy a CLI key into the outgoing provider's snapshot, after which it counts as that provider's key. Tests: `switch_replaces_only_provider_owned_codex_keys`, `…_grok_keys`, `codex_config_write_keeps_cli_keys_and_skips_identical_content`.

**Type** robustness · **P2** · **M** · `grok_config.rs:~345–358`, `write_codex_live_config_atomic`
- **Problem:** anything the CLI added since the last backfill, such as `[projects."…"] trust_level`, is lost.
- **Steps:** with `toml_edit`, edit only the provider-owned keys (`model_provider`, `model`, `model_providers.<id>`, `model_catalog_json`) in the live document.
- **AC:** a trust entry added between two switches survives.

### LIVE-21 · ✅ Done · Prompt writes can wipe CLAUDE.md or AGENTS.md without a backup
**Type** fix · **P1** · **S** · `services/prompt.rs:~39–53, 75–127`
- **Problem:** disabling the last prompt writes `""`. `upsert_prompt` on an enabled prompt overwrites without the live backfill that `enable_prompt` does, and can leave several prompts enabled.
- **Steps:**
  1. Snapshot the live file through LIVE-08 before any overwrite.
  2. When everything is disabled, restore the original content from before CC Switch (the `backup-*` prompt) instead of writing an empty file.
  3. Route `upsert(enabled=true)` through `enable_prompt`.
- **AC:** a manual edit made before an upsert or disable can be recovered, and at most one prompt per app is enabled.

### LIVE-22 · Claude Desktop path resolution on Windows · 🟡 Done; Windows tests pass under wine, real installs still unchecked
> `pick_claude_dir` matches exact directory names only and checks, in order: `%LOCALAPPDATA%\\Claude[-3p]`, then `%APPDATA%\\Claude[-3p]`, then the MSIX `Packages\\Claude_*\\LocalCache\\Roaming\\Claude[-3p]`. Decoys such as `ClaudeX` or `Claude Code` are ignored. A user config file that is not a JSON object now raises an error instead of being reset to `{}`; CC Switch's own `_meta.json` still recovers automatically. Unit tests cover the decoys and the priority order; Linux and Windows clippy are clean. Step 1 (2026-12-01), from documentation rather than a real machine: Anthropic's MCP quickstart documents `%APPDATA%\\Claude\\claude_desktop_config.json` (Squirrel install; the app binaries live in `%LOCALAPPDATA%\\AnthropicClaude`), and MSIX installs redirect Roaming writes to `%LOCALAPPDATA%\\Packages\\Claude_pzs8sxrjxfjjc\\LocalCache\\Roaming\\Claude`. `pick_claude_dir` now prefers Roaming, then LOCALAPPDATA, then MSIX, and first picks whichever candidate already holds a `claude_desktop_config.json` or `configLibrary`, so an existing install is found wherever it is; with nothing present the default is now `%APPDATA%\\Claude[-3p]` instead of LOCALAPPDATA. Tests: `windows_paths_default_to_roaming_and_skip_decoys` (temp LOCALAPPDATA / APPDATA with `ClaudeX`, `Claude Code`, `Claude-3pX` decoys), the updated priority test, and a `#[cfg(windows)]` `windows_env_dirs_are_used` that goes through the real env lookup (compiles only on Windows, so it has not been run here). Still open: confirming on real Windows installs (regular, MSIX, and where `Claude-3p` lives), which needs a Windows machine.
>
> **Windows tests run (2026-12-01)**: `cargo test --target x86_64-pc-windows-gnu --no-run` did not compile (a macOS/Windows-only provider test and `tests/profile_roundtrip.rs` still used the pre-REF-17 sync API); fixed. Wine 9.0 was installed (`apt-get install wine64` from the Azure Ubuntu mirror; `/run/user/0` had to exist) and the test binaries were run under it, with `WebView2Loader.dll` from webview2-com-sys next to them. Lib: **2,594 passed, 0 failed**, including `windows_env_dirs_are_used`, `windows_paths_default_to_roaming_and_skip_decoys` and the Claude Desktop snapshot. Integration: all binaries pass except one skill test (`restore_skill_backup_restores_files_to_ssot_and_current_app`), which fails only because wine's `CreateSymbolicLinkW` is a stub that returns success without creating the link. Bugs found and fixed on the way: (1) tests wrote the developer's real `%LOCALAPPDATA%\hermes` and `%APPDATA%\Claude[-3p]` because those lookups ignored test isolation; `config::user_folder_from_env` now ignores them when `CC_SWITCH_TEST_HOME` is set (as `cli_dir_from_env` already did); (2) on Windows every no-op Claude MCP projection rewrote `~/.claude.json`, because the on-disk servers are wrapped in `cmd /c` and never compared equal to the unwrapped request; the no-op check now compares the normalized map (`claude_mcp::normalized_mcp_servers_map`); (3) Windows-only test fixes: the Claude Desktop takeover test expected the old LOCALAPPDATA default, `/opt/custom` is not absolute on Windows, the ACL runtime test used the non-Windows origin, the Hermes smoke relied on `~/.hermes`, and the profile-bundle test deleted a still-open database (Windows cannot). Still open: real installs (regular, MSIX, `Claude-3p`), which need a Windows machine; wine does not reproduce Claude Desktop itself.

**Type** investigation/fix · **P2** · **S** · `claude_desktop_config.rs:~1238–1276, 1050`
- **Problems:**
  - It uses `%LOCALAPPDATA%\Claude`, but `claude_desktop_config.json` may live in `%APPDATA%` (Roaming), and in a virtualized path for MSIX installs. Needs checking on real installs.
  - `pick_windows_claude_dir` takes the first directory whose name starts with `Claude`.
  - `read_json_or_empty` turns a non-object file into `{}`.
- **Steps:**
  1. Confirm the paths for each install type.
  2. Match exact known directory names.
  3. Treat a non-object file as an error.
- **AC:** a Windows CI test with a temp `LOCALAPPDATA` and `APPDATA` containing decoy `ClaudeX` directories.

---

## Feature tickets from this area

### LIVE-F1 · Diff preview before switching · ✅ Done
**P2 · M.** The `prepare_*` functions already compute the full next text. Add a dry-run command that returns a per-file unified diff, with key values masked, and show it in a confirm dialog behind the setting "Preview changes before switching".
> status: `live_write::dry_run` captures every file write (and delete) on the current thread instead of performing it, and capture-aware reads (`live_write::read*`, used by the CAS helpers, Codex `config.toml` merge, Grok MCP and Hermes) see the captured content, so multi-step writers preview what they would really produce. `preview_provider_switch` runs `write_live_with_common_config` + Hermes model defaults + the MCP re-projection inside a dry run and returns per-file unified diffs (`services::live_diff`, own LCS diff) of the redacted texts: values of key/token/secret/password/auth-like keys, `sk-`/`ghp_`/`AIza`/JWT-shaped strings, Bearer/Basic credentials, URL user:pass and key-like query parameters are masked with a 4-hex fingerprint so a changed key still shows as a changed line. Takeover mode and OMO providers report `takeover` / `unsupported` instead of a diff. UI: setting "Preview changes before switching" (Settings → Advanced → Live config safety, default off) opens a confirm dialog with the diffs, the dry-run error if any, and the files edited outside CC Switch. Claude Desktop switches are not previewed.

### LIVE-F2 · External-edit detection · ✅ Done
**P2 · M · depends on LIVE-13.** Store each live file's hash and mtime after every write. When the app gains focus, or before a switch, compare them. If they differ, show the banner "Modified outside CC Switch" with Backfill / Discard / View diff.
> status: after every live write CC Switch keeps a 0600 copy of the bytes it wrote (`<app config dir>/live-state/<path key>/last`); comparing it with the file is stricter than hash + mtime and gives the exact diff. `check_live_external_edits` reports modified/deleted files per app (`~/.claude.json` is excluded because Claude Code rewrites it constantly). The providers page shows a "Modified outside CC Switch" banner, rechecked whenever the window regains focus, with View diff (redacted), Import (backfills the live config into the current provider, refused during proxy takeover; additive apps re-import from live), Keep (accept the file as is) and Discard (confirmed; rewrites from the current provider, respecting takeover, with a snapshot first). The switch preview lists the same files before a switch. Apps without a write since this version report nothing until CC Switch writes them once.

### LIVE-F3 · Live-config backup browser · ✅ Done
**P2 · M · depends on LIVE-08.** For each app and file, list backups with timestamp and size, a diff against the current file, and one-click restore (atomic, 0600).
> status: Settings → Advanced → Live config safety lists, per app and live file, the LIVE-08 snapshots (time, size), shows a redacted diff of what restoring would change, and restores after confirmation through `write_live_file` (current content snapshotted first, atomic, 0600 for new files, verified, recorded so it is not reported as an external edit). The backend only accepts paths that are live files of the given app and snapshot names inside that file's backup dir. Claude Desktop is not listed.

### LIVE-F4 · Config-location doctor · ✅ Done
> status: `services/doctor/locations.rs` resolves each app's directory with its source (CC Switch override, CLI env var such as `CLAUDE_CONFIG_DIR` / `CODEX_HOME` / `XDG_CONFIG_HOME` / `HERMES_HOME`, or default), symlink target, and for each live file the mode (Unix), group/other access, BOM, CRLF and whether it parses (JSON, JSONC/JSON5, TOML, YAML, dotenv; errors redacted). Shown as "Config locations" in the Doctor panel; problems become checks with fixes: chmod 600, convert (strip BOM + CRLF→LF, original kept as `<file>.doctor-backup`, confirmed first), open in editor / open folder. Not done: the macOS login-shell env comparison from LIVE-14 step 3.
**P2 · M · depends on LIVE-14.** One page that shows, for each app, the resolved directory and why (override, environment variable or default), whether it is a symlink and where it points, permissions, BOM/CRLF, and whether the file parses. Each problem gets a fix button: chmod 600, convert, or open in editor.

### LIVE-F5 · Verify after write · ✅ Done
**P3 · S.** Re-read and re-parse every file after writing it, check that the managed keys equal what was intended, and roll back on a mismatch. This catches serializer bugs such as LIVE-11 in every app.
> status: every live write now goes through `config::write_live_file` (used by `write_json_file`, `write_text_file`, both CAS helpers, and the direct Hermes / OpenClaw / OpenCode / `~/.claude.json` / Gemini MCP writers). Before writing it refuses content that no longer parses (JSON/JSONC, JSON5, TOML, YAML by extension) when the current file does; `write_json_file` also checks that the serialized text parses back to the intended value. After the atomic rename the file is read back and must equal the intended bytes byte for byte (so every managed key is what was intended); on a mismatch the previous content is restored (or the new file removed) and `live.verify_failed` is returned. Snapshot retention per file went from 5 to 10. Tests: `live_write::tests::precheck_*`, `services::live_config::tests::verify_after_write_refuses_broken_serialization`.
