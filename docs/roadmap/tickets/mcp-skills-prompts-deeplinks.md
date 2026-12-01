# MCP, Skills, Prompts and Deep Links (MCP-xx, SKILL-xx, PROMPT-xx, DL-xx)

Out of scope here, because the main roadmap already covers them: skill zip-slip (SEC-01, ✅ done), splitting `skill.rs` (REF-25), deep-link stdio confirmation (SEC-07), remote `config_url` (FEAT-05), OpenClaw MCP (FEAT-10, ✅ done: `mcp.servers` in `openclaw.json`, OpenClaw 2026.11+), and the usage-script sandbox (SEC-03, ✅ done).
Line references are against `613fef7`.

**Common test gap.** Add MCP round-trip property tests for every app (unified → live → unified must be identical) to `src-tauri/tests/mcp_commands.rs`.

---

## MCP

### MCP-01 · ✅ Done · Codex import drops url-only remote servers that have no `type`
**Type** fix · **P1** · **S** · `mcp/codex.rs:~75–78, 255`
- **Problem:** a missing `type` defaults to `"stdio"`. An entry like `[mcp_servers.figma] url="…"` then fails validation because it has no `command`, and is skipped.
- **Steps:**
  1. Infer the type: `url` → `http`, `command` → `stdio`.
  2. Map `bearer_token_env_var` and `http_headers`.
- **AC:** a url-only Codex entry imports as `type:"http"` with its headers kept.

### MCP-02 · ✅ Done · An unknown Codex type aborts the rest of the import
**Type** fix · **P1** · **S** · `mcp/codex.rs:~146`
- **Problem:** the `_ =>` arm calls `return changed;`, which drops every entry after the bad one.
- **Steps:** use `continue` and collect `errors[]`.
- **AC:** importing `[valid, type="grpc", valid]` yields 2 servers and 1 error.

### MCP-03 · ✅ Done · The Codex writer emits headers twice and logs secrets at INFO
**Type** security/fix · **P1** · **S** · `mcp/codex.rs:~570, 640–668`
- **Problem:** `headers` (and `env`) are missing from `core_fields`, so they are written a second time by the generic loop. That loop also runs `log::info!("… '{key}' = {value:?}")`, which puts Authorization headers into the log file. The import path logs values at debug.
- **Steps:**
  1. Add `headers` and `env` to `core_fields`.
  2. Log key names only.
  3. Add a shared `redact()` helper.
- **AC:** the TOML for an HTTP server contains only `http_headers`, and the log contains no header or env values. Test this with a log-capture assertion.

### MCP-04 · ✅ Done · Gemini sync overwrites every server's `timeout` with 60000
**Type** fix · **P1** · **S** · `gemini_mcp.rs:~143–153`; `mcp/gemini.rs:~120`
- **Steps:** keep an existing `timeout` unless `*_timeout_*` keys are present, and add `timeout` only when it was derived.
- **AC:** `timeout:300000` survives syncing a different server.

### MCP-05 · ✅ Done · Remote servers imported from OpenCode or Hermes become `sse`, which breaks Streamable-HTTP endpoints
**Type** fix · **P1** · **M** · `mcp/opencode.rs:~152`; `mcp/hermes.rs:~143`; `mcp/validation.rs:~15–23`
- **Steps:**
  1. Default remote servers to `http`, and use `sse` only when the URL ends in `/sse`.
  2. Accept the aliases `streamable-http`, `streamableHttp` and `streamable_http` as `http` in both the backend and frontend validators.
- **AC:** the importers produce `http`, and the alias tests pass.

### MCP-06 · OpenCode sync replaces the whole entry and drops OpenCode-only fields · ✅ Done
**Type** fix · **P2** · **S** · `opencode_config.rs:~182–191`; `mcp/opencode.rs:~43–100`
- **Steps:** add `merge_opencode_spec`, which keeps non-core keys such as `timeout`, `oauth` and a user's `enabled:false`. It mirrors `merge_hermes_spec` (`hermes.rs:~209`).
- **AC:** those fields survive a sync.

### MCP-07 · ✅ Done · The backend never validates MCP specs on upsert or deep-link import
**Type** fix/security · **P1** · **M** · `commands/mcp.rs:~172`; `services/mcp.rs:~19–28`; `deeplink/mcp.rs:~119`
- **Steps:**
  1. Call `validate_server_spec` before `save_mcp_server`.
  2. Extend it to check the URL scheme, that `args` is a string array, and that `env` and `headers` are string→string maps.
  3. Reject empty ids and ids that contain control characters.
- **AC:** an invalid spec returns `McpValidation` and no row is written.

### MCP-08 · Upsert and toggle save to the DB first, so a failed sync leaves the DB and live files out of step · ✅ Done
> `upsert_server` now projects `prev → next` to every app through `project_change`, which keeps going after an error and collects per-app failures. If any app fails, it restores the previous DB row (or deletes a new one), re-projects the previous state to the live files, and returns an error naming each failed app. `toggle_app` rolls the DB back when its single live write fails. Integration test: a corrupt `~/.claude.json` leaves the DB unchanged for both upsert and toggle. Step 3 is covered too: deep-link MCP imports go through `upsert_server`, so an entry reported as failed is rolled back and not persisted.

**Type** refactor · **P2** · **M** · `services/mcp.rs:~28–51`; `deeplink/mcp.rs:~131`
- **Steps:**
  1. Return per-app sync results instead of aborting at the first `?`.
  2. Either project to live files first, or roll back the DB row with a compensating write.
  3. A deep-link import reported as "failed" must not be persisted.
- **AC:** when the Codex sync fails, the result lists the failure per app and the DB stays consistent.

### MCP-09 · `sync_all_enabled` rewrites each config once per server · ✅ Done
> `project_servers_to_claude` and `project_servers_to_gemini` now do one read and one write per sync, leave unmanaged entries alone, and skip the write when nothing changed. A test checks that a no-op run leaves the file's mtime and bytes unchanged. `project_servers_to_codex` does the same for `config.toml` (one parse, one write, unmanaged `[mcp_servers.*]` and other sections kept, no write when unchanged). Grok, OpenCode and Hermes now do the same: `project_servers_to_grokbuild` (one CAS read/write of `~/.grok/config.toml`), `project_servers_to_opencode` (one read of the JSONC file, one comment-preserving write through `opencode_config::update_mcp_servers`, OpenCode-only fields such as `timeout` kept) and `project_servers_to_hermes` (one `update_mcp_servers_yaml` call, Hermes-only fields kept; that helper now skips the write when the `mcp_servers` mapping is unchanged). All six MCP apps are now batched through `McpTarget::project`. Test `batch_projection_writes_once_and_keeps_unmanaged_entries` checks unmanaged entries survive, stale ones are removed, and a no-op run leaves bytes and mtime of all three files unchanged.

**Type** perf/robustness · **P2** · **M** · `services/mcp.rs:~225–243`
- **Problem:** N servers mean N read→parse→write cycles of `~/.claude.json`, and each cycle races with Claude Code writing the same file.
- **Steps:** build one map per app and write it once. Use the batch functions that already exist (`sync_enabled_to_claude/codex/gemini`).
- **AC:** exactly one write per app per sync, verified with a counter.

### MCP-10 · Six near-identical `import_from_*` wrappers and duplicated validators · ✅ Done
> The six service-level `import_from_*` functions now delegate to a single `import_via(state, app, importer)`, which also does the conflict detection for MCP-11. Net change in `services/mcp.rs` is -105 lines, and the existing tests pass. `claude_mcp::upsert_mcp_server` now calls the shared `mcp::validate_server_spec` instead of its own copy (which also tightens it to http(s) URLs and string args).

**Type** refactor · **P3** · **M** · `services/mcp.rs:~294–507`; `claude_mcp.rs:~197–237`
- **Steps:** add a generic `import_via(app, fn)`, and make `upsert_mcp_server` call `validation::validate_server_spec`.
- **AC:** roughly 200 fewer lines, with the existing tests still passing.

### MCP-11 · Import silently ignores spec conflicts · ✅ Done (Keep / Take live)
> On import, an id that already exists with a different normalized spec is recorded as an `McpImportConflict`. The stored spec is kept and the app is still enabled. The conflicts are returned by the new `get_mcp_import_conflicts` command. After an import, UnifiedMcpPanel opens a dialog showing the stored and live definitions side by side, with a "Use app definition" button for each. Covered by an integration test (`import_reports_spec_conflicts_for_existing_ids`) and a component test. "Rename" isn't offered.

**Type** ux · **P2** · **S** · `mcp/claude.rs:~184–190`; `services/mcp.rs:~309`
- **Problem:** when an id already exists, the importer only flips the app flag, even if the live spec differs.
- **Steps:**
  1. Diff the two specs and return `conflicts[]`.
  2. Show a dialog with Keep, Take live and Rename.
- **AC:** the conflict list appears in the import result and the dialog renders.

### MCP-12 · ✅ Done · Pasting `{"mcpServers":{…}}` into the MCP form saves a garbage spec
**Type** fix · **P1** · **S** · `src/utils/formatters.ts:~44–57`; `src/components/mcp/useMcpValidation.ts:~75–81`; `McpFormModal.tsx:~336–357, 431`
- **Steps:**
  1. Detect `mcpServers` before unwrapping and offer to import multiple servers.
  2. Treat a missing `type` as stdio during validation.
  3. Disable submit while `configError` is set, and re-run validation in `handleSubmit`.
- **AC:** a multi-server paste either imports N servers or shows an error, and a spec without `command` is rejected.

---

## Skills

### SKILL-01 · ✅ Done · Skill update matches by folder name and is not atomic
**Type** fix · **P1** · **M** · `services/skill.rs:~1029–1062`
- **Problems:**
  - Matching on the leaf directory name (case-insensitive) can update a different skill that has the same name.
  - A backup failure is ignored (`let _ =`).
  - `remove_dir_all(dest)` runs before the copy, so a failed copy loses the skill.
- **Steps:**
  1. Match on the stored source path.
  2. Copy to a temp sibling directory, then rename.
  3. Abort if the backup fails.
- **AC:** with duplicate leaf names, the correct skill is updated. An injected copy failure leaves the old skill intact.

### SKILL-02 · Skill update overwrites local edits without warning · ✅ Done
> `check_updates` re-hashes the files on disk and compares the result with the stored `content_hash`, returning `locallyModified`. The skills list shows a "Modified locally" badge. Updating one skill, or using Update all, asks for confirmation before overwriting (the existing pre-update backup is still made). No automated test covers this, because `check_updates` needs the network.

**Type** ux/fix · **P2** · **S** · `skill.rs:~950–966`
- **Steps:**
  1. Hash the files on disk. If the hash differs from the stored `content_hash`, return `locally_modified`.
  2. Show a confirm dialog and a "modified locally" badge.
- **AC:** a locally edited skill shows the badge and prompts before it is replaced.

### SKILL-03 · Repo downloads leak temp dirs and silently fall back to another branch · ✅ Done
> `download_repo` and `extract_local_zip` hold a `TempDir` guard until they succeed, so a failure or an outer timeout removes the directory. `candidate_branches` falls back between main and master only when no branch was set (empty, `HEAD`, or the `main`/`master` default); a custom pinned branch never falls back. The archive is now streamed chunk by chunk into an anonymous temp file (the 100 MB cap is enforced while downloading, even without Content-Length) and extracted from that file.

**Type** fix · **P2** · **M** · `skill.rs:~2201–2233, 653–665, 1012–1023`
- **Problems:**
  - `tempdir().keep()` is never cleaned up on timeout or failure.
  - The download size cap was added in `e5a0977`, but the archive is still buffered in memory rather than streamed.
  - Falling back to `main`/`master` can install a branch other than the one the user pinned.
- **Steps:**
  1. Use a `TempDir` guard that cleans up on drop.
  2. Fall back to another branch only when none was specified.
  3. Support tags and SHAs (`refs/tags`, `/archive/<sha>.zip`).
  4. Stream the download to disk.
- **AC:** no `/tmp` residue after a timeout test, and a pinned branch never falls back.

### SKILL-04 · Install adopts any same-named folder already in the store · ✅ Done
**Type** fix · **P2** · **S** · `skill.rs:~645–647`
- **Steps:** if `dest` exists but is not in the DB, return a conflict error, or offer Adopt / Overwrite after verifying that `SKILL.md` matches.
- **AC:** a pre-existing foreign directory produces a conflict error.

### SKILL-05 · ✅ Done · Skill sync can delete user folders and the skills store itself
**Type** fix/security · **P1** · **M** · `skill.rs:~1626–1630, 1790–1794, 478–532`
- **Problems:**
  - `sync_to_app` deletes any entry in the app's directory whose name matches a DB skill that is disabled for that app, including the user's own real folder.
  - Symlink mode removes `dest` unconditionally.
  - If the app's skills directory canonicalizes to the store directory (`~/.agents/skills`), the source itself is deleted.
- **Steps:**
  1. Remove only entries that `is_symlink_to_ssot` or that carry a `.cc-switch-managed` marker file.
  2. Back up real folders before replacing them.
  3. Refuse to sync when the app directory equals the store directory.
- **AC:** tests cover both scenarios.

### SKILL-06 · skills.sh search drops repos with dots in their names and hard-codes `main` · ✅ Done
**Type** fix · **P3** · **S** · `skill.rs:~2827–2836`
- **Steps:** filter by owner and host pattern instead of the repo name, and resolve the default branch (or leave it empty).
- **AC:** `owner/name.js` appears in search results.

### SKILL-07 · ✅ Done · Repo, owner and branch identifiers are not validated
**Type** security · **P2** · **S** · `commands/skill.rs:~303–308`; `deeplink/skill.rs:~28–35`; `skill.rs:~2218`; `RepoManagerPanel.tsx:~39–52`
- **Steps:**
  1. Owner and name must match `^[A-Za-z0-9_.-]+$` and must not be `..`.
  2. The branch must follow git ref-name rules.
  3. Enforce this in both the backend and the frontend.
  4. The panel accepts `/tree/<branch>` URLs and trailing slashes.
- **AC:** invalid values are rejected on both sides.

### SKILL-08 · ✅ Done · Delete the dead duplicate `RepoManager.tsx`
**Type** refactor · **P3** · **S** · `src/components/skills/RepoManager.tsx` has no importers and duplicates `RepoManagerPanel`.

---

## Prompts and the Claude plugin

### PROMPT-01 · ✅ Done · Turning off the last prompt empties CLAUDE.md/AGENTS.md; saving an enabled prompt overwrites external edits
**Type** fix · **P1** · **S** · `services/prompt.rs:~113–127, 149–215`; `src/hooks/usePromptActions.ts:~110–113`
This is the same root cause as LIVE-21; the two tickets should be fixed together.
- **Steps:**
  1. Back up the live file first. If it differs from the last content CC Switch wrote (stored hash), keep the external version as a backup prompt.
  2. Route `upsert(enabled=true)` through `enable_prompt`, so at most one prompt per app is enabled.
- **AC:** external edits are preserved, and only one prompt per app is enabled.

### PROMPT-02 · ✅ Done · Prompt ids collide within the same second; multi-row writes are not transactional
**Type** fix · **P3** · **S** · `services/prompt.rs:~176, 231, 296, 204–215`
- **Steps:** use uuid or millisecond ids, and do the writes in one DB transaction.
- **AC:** two imports in the same second both persist.

### PROMPT-03 · ✅ Done · `claude_plugin.rs` can wipe `config.json` and removes the user's own key
**Type** fix · **P2** · **S** · `claude_plugin.rs:~14, 57–62, 83, 111, 117`
- **Steps:**
  1. Return an error on unparseable JSON instead of resetting to `{}`.
  2. Write with `atomic_write_secret`.
  3. Clear `primaryApiKey` only when its value is `"any"`.
  4. Use `get_home_dir()`, both here and in `prompt_files.rs:~66`.
- **AC:** unit tests for each of the four cases.

---

## Deep links

### DL-01 · Prompt deep-link preview can differ from what is imported · ✅ Done
> The frontend `tryDecodeBase64Utf8` now follows the backend's `decode_base64_param` rules: spaces become `+`, padding is added, the standard and URL-safe alphabets are both accepted, and UTF-8 is decoded strictly. This was done in place of sending the decoded content back from the backend. The preview shows the full content in a scrollable `<pre>` with a character count. A payload that cannot be decoded shows an error and disables Import. Covered by `tests/lib/base64.test.ts`.

**Type** security/ux · **P2** · **S** · `src/lib/utils/base64.ts:~13–40`; `deeplink/utils.rs:~200–205`; `PromptConfirmation.tsx:~50`
- **Problem:** the frontend decodes only standard base64, while the backend also accepts URL-safe base64. A URL-safe payload therefore previews as gibberish but imports as text. The preview is also cut at 500 characters.
- **Steps:**
  1. The backend returns the decoded content for the preview.
  2. Add a scrollable view of the full content.
  3. Decoding errors block the Confirm button.
- **AC:** URL-safe content previews correctly, and an undecodable payload cannot be confirmed.

### DL-02 · ✅ Done · Skill deep link shows `directory` but ignores it; `deplink.html` documents an unsupported `skills_path` and contains a key-like token
**Type** fix/security · **P1** · **S** · `SkillConfirmation.tsx:~24–31`; `deeplink/skill.rs:~39–50`; `deeplink/parser.rs:~328–340`; `deplink.html:~512–533, 600–603`
- **Steps:**
  1. Replace the token in `deplink.html` with an obvious placeholder (`YOUR_API_KEY`), and rotate the key if it was ever real.
  2. Either implement installing a single skill by directory or path, or remove those fields from the dialog and the docs.
- **AC:** no key-like strings are left in the repo (add a gitleaks CI step under INFRA-04), and the docs match the parser.

---

## Feature tickets from this area

### MCP-F1 · MCP health check and ping · ✅ Done
> `services/mcp_health.rs` runs `initialize` → `notifications/initialized` → `tools/list` and returns status (ok / error / timeout), latency to the `initialize` answer, server name/version, protocol version and the tool list (capped at 200). stdio servers start in their own process group (Windows: `cmd /C` + `taskkill /T`) with a 20 s default timeout and are always killed with their children afterwards; tests check that neither the server nor a grandchild survives, after success or after a timeout. Streamable HTTP POSTs `initialize` (JSON or SSE answer), reuses `Mcp-Session-Id` and closes it with `DELETE`; legacy SSE reads the `endpoint` event and refuses endpoints on another origin. Env and header values are replaced by `***` in errors and the stderr excerpt, URLs are stripped from transport errors, and the log line has no spec data. UI: an activity button per row in the MCP panel shows a badge (`OK · 42 ms · 5 tools`) with details and tools in its tooltip. Command `check_mcp_server_health(id, timeoutSecs?)`.

**P2 · M.** For stdio servers, spawn the process with a timeout; for HTTP servers, POST `initialize`. Show status, latency and the tool list per server. Builds on `validate_command_in_path` (`claude_mcp.rs:~289`).

### MCP-F2 · Secrets vault for MCP env and headers · ✅ Done (FEAT-12 per-field refs + user-named shared secrets)
> Covered by FEAT-12: with "Store API keys and tokens in the system keychain" on (Settings → Cloud sync), secret-looking MCP env values and headers are moved to the OS keychain and the DB keeps `secret://mcp/<server id>/<json path>` references (`services/secret_store.rs`, `database/dao/provider_secrets.rs`); deleting a server removes its entries. References are resolved at the DAO read boundary (so live-config writers get real values byte for byte); unencrypted sync uploads replace the values with a placeholder (`services/sync_secrets.rs`), local SQL exports keep the references. The references are per field, not user-named `${secret:NAME}` tokens, so one secret cannot yet be shared by several servers. The remaining gap was the editor: the MCP form now shows secret env values and headers as `••••••••` when editing a saved server, with a "Show secrets" / "Hide secrets" toggle; masks are swapped back for the real values on save, and a mask with no original (renamed key) blocks the save with a message (`src/utils/mcpSecretMask.ts`, uses the same key rule as the backend). User-named shared secrets (2026-12-01): any string in an MCP spec (env value, header, argument, URL) may contain `${secret:NAME}` tokens (`NAME` = `[A-Za-z0-9_][A-Za-z0-9_.-]{0,63}`, several per string, e.g. `Bearer ${secret:GH}`). Values live in the OS keychain under `cc-switch-shared/<NAME>` (`services/mcp_shared_secrets.rs`, via new raw `SecretVault` accessors); the settings row `mcp_shared_secret_names` keeps only the names. The DB, SQL exports and sync snapshots keep the tokens: FEAT-12 keychain externalisation and unencrypted-sync stripping both skip strings that contain a token. `McpService` substitutes them only when writing live configs (single upsert, toggle, batch projection) and for the health check; a server whose secret is not set on this device fails its save (rolled back as in MCP-08) and is skipped, with an error naming the secret, by batch projection, so a literal token never reaches a live file. Import conflict detection compares against the resolved spec. Commands `list_mcp_shared_secrets` (name, `hasValue`, `usedBy`), `set_mcp_shared_secret` (then re-projects every app) and `delete_mcp_shared_secret` (refused while referenced). UI: MCP toolbar → "Shared secrets" dialog; the editor does not mask token values. Tests: `mcp_shared_secrets` unit tests (parsing, listing, delete guard, keychain mode and sync stripping keep tokens) and `mcp_shared_secret_is_resolved_only_in_live_configs` (two servers share one secret, rotation updates both, missing secret rolls back the save, re-import is not a conflict).

**P1 · L · part of FEAT-12.** Store values in the OS keychain, keep `${secret:NAME}` references in the DB and in exports, and resolve them only when writing the live configs.

### MCP-F3 · MCP marketplace and registry search · ✅ Done
> `services/mcp_registry.rs` searches the official registry (`registry.modelcontextprotocol.io/v0/servers`, `version=latest`, cursor paging) behind a `McpRegistrySource` trait (tests use fixtures and a local mock server). Entries are deduplicated by name (latest wins), non-active ones dropped, and each package / remote becomes an install option with transport, required/secret env vars and headers, and a prefilled spec: `npx -y pkg@ver`, `uvx pkg==ver`, `docker run -i --rm -e VAR… image:ver`, or a remote `http`/`sse` URL (http(s) only). Other package types (mcpb, nuget, packages serving HTTP) are listed as "Manual setup". Both the 2025-09 schema and older flat snake_case entries are parsed. "Browse registry" in the MCP toolbar opens the search dialog; "Install" opens the regular add form prefilled (unique id, name, description, homepage, repo as docs), so the user reviews the command and fills in required values before anything is saved — the same path as the built-in presets. Offline or failing requests show a message pointing to the built-in presets instead of failing. Command `search_mcp_registry(query, cursor?, limit?)`.

**P3 · L.** Search the official MCP registry, show the transport and required env, and install in one click through the existing presets (`src/config/mcpPresets`).

### SKILL-F1 · Skill version pinning and auto-update · ✅ Done
> Schema v21 (`migrate_v20_to_v21_skill_pinning`) adds `skills.pinned_ref` and `skills.commit_sha`. Every download records the commit from the GitHub archive comment (`git archive` writes the SHA there), so installs and updates store the exact commit without an API call. `set_skill_pin(id, ref)` validates the tag / SHA, backs up the current files and replaces them with that version (`/archive/<ref>.zip`); pinned skills are skipped by `check_updates`, and `update_skill` on a pinned skill re-downloads the pinned ref; `set_skill_pin(id, null)` only clears the pin. `SkillUpdateInfo` now carries `currentCommit`, `remoteCommit` and `changedFiles` (added / removed / modified, computed from the downloaded archive). `get_skill_changelog(id)` lists the commits touching the skill folder since the installed commit (GitHub commits API, path-filtered, max 30) with the remaining API quota. The scheduled check (`skill_auto_check_updates` setting, off by default; first run 5 min after start, then every 6 h) emits `skill-updates-available`; the UI fills the update list and shows a toast, so "Update all" (already present) picks them up. UI: auto-check switch in the Skills header, pinned badge per row, and a version dialog (installed commit, pin/unpin, changed files, commit log).

**P2 · M · depends on SKILL-02/03.** Pin a skill to a tag or SHA and store the commit. Add an optional scheduled `check_updates` with a changelog diff, and "Update all".

### SKILL-F2 · Private GitHub skill repos · ✅ Done
> One GitHub token for all skill repos, set in the repository manager (write-only: the UI only reads whether one is configured and where). It is stored in `settings['skill_github_auth']` as `{"githubToken": …}` through the FEAT-12 vault: a `secret://skill-auth/githubToken` keychain reference when keychain storage is on (new `SecretKind::SkillAuth`, so the Settings → Cloud sync switch moves it both ways), plaintext in the local DB otherwise. The row is device-local on sync import and stripped from unencrypted uploads; removing the token deletes the keychain entry; tokens are validated to `[A-Za-z0-9_.-]` and never logged. With a token, archive downloads use `api.github.com/repos/{o}/{r}/zipball/{ref}` with `Authorization: Bearer` (only ever attached to api.github.com; reqwest drops it on the redirect to codeload, and download errors are reported without URLs because the redirect carries a temporary token); the changelog API uses it too. Failed downloads and API calls now report `x-ratelimit-remaining` / reset time on 403 / 429 (`rateLimited` suggestion) and a `checkToken` hint on 401.

**P3 · M.** Use a token kept in the vault (MCP-F2) to call codeload with an Authorization header. Show the remaining rate limit on 403/429 (`skill.rs:~2246`).

### PROMPT-F1 · Prompt templates per profile or project · ✅ Done
> `services/prompt_template.rs` renders `{{project}}` (name of the app's current project / profile), `{{app}}`, `{{date}}` and `{{include:<id or name>}}` (another prompt of the same app, nested up to 5 levels, cycles left as written); unknown `{{…}}` stay as written and content without `{{` is byte-for-byte unchanged. Rendering happens whenever a prompt is written to the live file (enable / upsert); external-edit detection compares against the rendered text, and enabling no longer backfills a rendered file over a template (a real external edit of a template prompt is saved as a backup prompt instead). Applying a project re-renders the active template after the project is marked current, so `{{project}}` follows the switch. Project-level files: "Write to a project folder…" on a prompt writes the rendered prompt as `<folder>/CLAUDE.md` / `AGENTS.md` / `GEMINI.md`; a different existing file is only replaced after confirmation and is backed up next to it first (`export_prompt_to_project`). The prompt editor lists the variables and has a rendered preview (`render_prompt_preview`). Projects have no folder of their own, so the project file is written on demand rather than kept in sync automatically.

**P3 · M.** Support variables (`{{project}}`), compose several snippets into one CLAUDE.md, and add project-level files (`./CLAUDE.md`) alongside the global ones.
