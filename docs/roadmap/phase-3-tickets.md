# CC Switch — next phase tickets

_100 tickets, generated 2026-12-15 from commit `65764052b`. See [next-phase-plan.md](./next-phase-plan.md) for goals, milestones and sequencing. Line numbers refer to that commit._

Legend: **P0** data loss / security / crash on a common path · **P1** user-visible bug or major maintainability blocker · **P2** medium · **P3** low. Effort: **S** ≤ ½ day · **M** 1–2 days · **L** 3–5 days · **XL** > 1 week.

## Index

| ID | Title | P | Bucket | Type | Effort | Milestone |
|---|---|---|---|---|---|---|
| [CCS-201](#ccs-201) | Deep-link Codex import keeps env_key/env_http_headers from the link, so a link can make Codex send local env secrets to its endpoint | P1 | Fix | security | M | M10 |
| [CCS-202](#ccs-202) | Device-specific settings rows are synced: the CCS-141 migration marker and the Claude Desktop gateway token | P2 | Fix | security | S | M10 |
| [CCS-203](#ccs-203) | Prefer a full message over an empty delta in the Chat-to-Anthropic stream converter | P2 | Fix | bug | S | M10 |
| [CCS-204](#ccs-204) | Honor the usage-logging opt-out when logging forward errors | P2 | Fix | bug | S | M10 |
| [CCS-205](#ccs-205) | CCS-146 removal of dropped MCP servers and additive providers runs only for .db restores, not for SQL import or WebDAV/S3 download | P2 | Fix | bug | M | M10 |
| [CCS-206](#ccs-206) | Text-only cumulative Gemini streams are treated as incremental and emit duplicated text (CCS-117 remainder) | P2 | Fix | bug | M | M10 |
| [CCS-207](#ccs-207) | Cloud download replaces the whole skills root non-atomically; with Unified storage it deletes other tools' skills in ~/.agents/skills | P2 | Fix | data-loss | L | M10 |
| [CCS-208](#ccs-208) | Proxy access guard reads the caller token (and allow flag) from SQLite on every request, on a tokio worker (CCS-125 remainder) | P2 | Improve | performance | M | M10 |
| [CCS-209](#ccs-209) | Proxy usage logger still does synchronous main-connection DB work on async workers (CCS-150 remainder) | P2 | Improve | performance | M | M10 |
| [CCS-210](#ccs-210) | Backup file-name checks are Unix-only: on Windows a name like `C:old` escapes the backups folder, and ':' or reserved names give invalid paths | P3 | Fix | bug | S | M10 |
| [CCS-211](#ccs-211) | Derive session ids once per protocol and reuse them for Copilot headers and cache keys | P3 | Fix | bug | S | M10 |
| [CCS-212](#ccs-212) | Skip redundant failover hot-switches and count failovers per switch, not per request | P3 | Fix | reliability | S | M10 |
| [CCS-213](#ccs-213) | Keep Bedrock thinking optimizer within API limits and avoid the 32k/64k rectifier cascade | P3 | Fix | bug | S | M10 |
| [CCS-214](#ccs-214) | Stop billing Gemini toolUsePromptTokenCount as output tokens | P3 | Fix | bug | S | M10 |
| [CCS-215](#ccs-215) | Fix Claude live-token sync skipping a real key when an earlier token key is empty | P3 | Fix | bug | S | M10 |
| [CCS-216](#ccs-216) | Reject global outbound proxy URLs that point back at CC Switch's own listener | P3 | Fix | bug | S | M10 |
| [CCS-217](#ccs-217) | A failover switch that races with takeover teardown changes the current provider without writing live config | P3 | Fix | bug | S | M10 |
| [CCS-218](#ccs-218) | Honor disable_parallel_tool_use and map content_filter to refusal for Responses | P3 | Fix | bug | S | M10 |
| [CCS-219](#ccs-219) | Close unsigned Anthropic thinking as a summary-only reasoning item, not a dangling one | P3 | Fix | bug | S | M10 |
| [CCS-220](#ccs-220) | Emit message text from done events when a Responses stream sent no text deltas | P3 | Fix | bug | S | M10 |
| [CCS-221](#ccs-221) | CCS-044 remainder: Grok Build usage rows already over-billed for cached input are never re-priced | P3 | Fix | data | M | M10 |
| [CCS-222](#ccs-222) | Back up Gemini .env verbatim so takeover restore keeps comments and export lines | P3 | Fix | bug | M | M10 |
| [CCS-223](#ccs-223) | Serialize proxy start/stop and surface startup re-takeover failures | P3 | Fix | reliability | M | M10 |
| [CCS-224](#ccs-224) | A Copilot 401 only invalidates the cached token; the request is not retried with a fresh one (CCS-115 remainder) | P3 | Fix | reliability | M | M10 |
| [CCS-225](#ccs-225) | Artifacts from failed or conflicting sync uploads are never removed, and there is no test against a real WebDAV/S3 server (CCS-151 remainder) | P3 | Fix | reliability | M | M10 |
| [CCS-226](#ccs-226) | Replace the Anthropic SSE aggregator with the stream state machine to fix drift | P3 | Fix | bug | M | M10 |
| [CCS-227](#ccs-227) | Raw connection pool starts the idle clock at the response head, so connections that served streams longer than 20 s are never reused | P3 | Improve | performance | S | M10 |
| [CCS-228](#ccs-228) | Enabling a prompt overwrites a live CLAUDE.md/AGENTS.md that is not valid UTF-8 (or unreadable) with no backfill and no backup | P2 | Fix | data-loss | S | M11 |
| [CCS-229](#ccs-229) | Hermes config.yaml, which holds provider api_key values, is written with umask permissions (gap in CCS-035/CCS-133) | P2 | Fix | security | S | M11 |
| [CCS-230](#ccs-230) | Skill mutations now run concurrently after CCS-144 with no lock (lost toggle flags, stale apps saved by update, ops racing storage migration) | P2 | Fix | bug | M | M11 |
| [CCS-231](#ccs-231) | Universal providers come back as a HashMap: list order is random on every load, and saves are unlocked read-modify-writes that treat DB errors as an empty list | P3 | Fix | bug | S | M11 |
| [CCS-232](#ccs-232) | OpenClaw workspace editor ignores agents.defaults.workspace and always edits <openclaw dir>/workspace | P3 | Fix | bug | S | M11 |
| [CCS-233](#ccs-233) | Hermes sessions: the JSONL delete skips the session-id check, the SQLite delete ignores a failed messages delete, and the SQLite scan silently stops at 500 rows by rowid | P3 | Fix | bug | S | M11 |
| [CCS-234](#ccs-234) | Session message loaders spin forever on a persistent read error; the Grok Build loader stops at the first invalid line; payload size is unbounded | P3 | Fix | reliability | S | M11 |
| [CCS-235](#ccs-235) | get_session_messages reads any path the frontend sends; delete validates provider roots and the SQLite DB path, load does not | P3 | Fix | security | S | M11 |
| [CCS-236](#ccs-236) | Session browser ignores OPENCODE_DB (it has its own path helper) while usage sync honors it; the WAL path assumes a .db extension | P3 | Fix | bug | S | M11 |
| [CCS-237](#ccs-237) | Hard-coded English in duplicated provider names and in the universal form's Reasoning Effort label | P3 | Fix | i18n | S | M11 |
| [CCS-238](#ccs-238) | Return typed switch warnings and localize usage-query errors for ja/zh-TW users | P3 | Fix | ux | S | M11 |
| [CCS-239](#ccs-239) | Bound speed-test wall time to one timeout and return typed model-fetch errors | P3 | Fix | reliability | S | M11 |
| [CCS-240](#ccs-240) | Detect Gemini Google-OAuth mode from category/partner key instead of the display name | P3 | Fix | bug | S | M11 |
| [CCS-241](#ccs-241) | Replace direct crypto.randomUUID() calls with the generateUUID() fallback helper | P3 | Fix | reliability | S | M11 |
| [CCS-242](#ccs-242) | Localize util error strings, Grok Build required-fields toast and universal preset names | P3 | Fix | i18n | S | M11 |
| [CCS-243](#ccs-243) | Prevent duplicate or orphaned device-code login polls in useManagedAuth | P3 | Fix | reliability | S | M11 |
| [CCS-244](#ccs-244) | Respect an explicit commonConfigEnabled=false when editing instead of re-inferring it | P3 | Fix | bug | S | M11 |
| [CCS-245](#ccs-245) | Discard stale model-fetch responses in Claude/Gemini forms via a shared useModelFetch | P3 | Fix | bug | S | M11 |
| [CCS-246](#ccs-246) | SSOT swap leftovers are swept only when a storage-migration marker exists; interrupted installs, updates and app-dir copies are never recovered | P3 | Fix | reliability | S | M11 |
| [CCS-247](#ccs-247) | Derive Gemini session titles from array-shaped user message content | P3 | Fix | bug | S | M11 |
| [CCS-248](#ccs-248) | Stop skills.sh search from discarding GitHub repos whose names contain a dot | P3 | Fix | bug | S | M11 |
| [CCS-249](#ccs-249) | OMO .jsonc files are parsed with a hand-written comment stripper and rewritten with sorted keys and no comments, instead of the existing JsoncDocument | P3 | Fix | bug | M | M11 |
| [CCS-250](#ccs-250) | No locale has plural forms ('1 days ago', '3 day ago', '1 prompts'), and the Skills total badge passes count to a string with no {{count}} | P3 | Fix | i18n | M | M11 |
| [CCS-251](#ccs-251) | Serialize MCP live-config read-modify-write per target file to prevent lost updates | P3 | Fix | reliability | M | M11 |
| [CCS-252](#ccs-252) | Handle inline-table model_providers entries in Codex TOML field helpers | P3 | Fix | bug | M | M11 |
| [CCS-253](#ccs-253) | Hold the per-app switch lock for every live-config write, not only switch() | P3 | Fix | reliability | M | M11 |
| [CCS-254](#ccs-254) | Stop universal providers saving empty model overrides; align edit preview with backend and await save | P3 | Fix | bug | M | M11 |
| [CCS-255](#ccs-255) | Recognise commented, spaced and quoted TOML headers in Codex config setters | P3 | Fix | bug | M | M11 |
| [CCS-256](#ccs-256) | Validate Hermes/OpenClaw model IDs and key expanded rows by stable id | P3 | Fix | bug | M | M11 |
| [CCS-257](#ccs-257) | Batch skill updates per repo and keep update backups from evicting uninstall backups | P3 | Fix | bug | M | M11 |
| [CCS-258](#ccs-258) | Discover Codex state_N.sqlite instead of hardcoding state_5 for migration and titles | P3 | Improve | reliability | S | M11 |
| [CCS-259](#ccs-259) | launch_terminal_running (Hermes dashboard) still writes a predictable 0755 script to shared /tmp, missed by CCS-024's hardening | P3 | Improve | security | S | M11 |
| [CCS-260](#ccs-260) | Codex history migration status is in-memory only, so 'incomplete' warnings are lost across restarts | P3 | Improve | ux | S | M11 |
| [CCS-261](#ccs-261) | Install/update path has no subprocess timeouts (CCS-165 gap) and holds the global TOOL_LIFECYCLE_LOCK while it waits | P2 | Fix | reliability | S | M12 |
| [CCS-262](#ccs-262) | Tray usage-label update holds TRAY_SECTION_SUBMENUS across main-thread round trips; a menu rebuild on the main thread can freeze the app | P2 | Fix | race | S | M12 |
| [CCS-263](#ccs-263) | Workspace file editor can save the previously opened file's text into a different file | P2 | Fix | data-loss | S | M12 |
| [CCS-264](#ccs-264) | useProvidersQuery turns IPC failures into an empty provider list, so the main screen shows the empty/import state (and flickers while the proxy polls) | P2 | Fix | bug | S | M12 |
| [CCS-265](#ccs-265) | Daily memory: 'Today' can overwrite an existing note, and late reads or searches land in the wrong view | P2 | Fix | data-loss | S | M12 |
| [CCS-266](#ccs-266) | Hermes memory: switching between the Agent and User tabs discards unsaved edits | P2 | Fix | data-loss | S | M12 |
| [CCS-267](#ccs-267) | Cmd/Ctrl+, switches to Settings underneath open panels and dialogs, unmounting unsaved provider and prompt forms | P2 | Fix | data-loss | S | M12 |
| [CCS-268](#ccs-268) | Tool install/update runs in a non-login bash with the GUI PATH: bare `npm` installs fail and anchored npm commands cannot find `node` | P2 | Fix | bug | M | M12 |
| [CCS-269](#ccs-269) | Tray menu drops '&' from provider, project and plan names because muda treats it as a mnemonic marker | P3 | Fix | bug | S | M12 |
| [CCS-270](#ccs-270) | Tray project switches fail silently: errors and warnings are only logged, and 'no project' reports success even when clearing failed | P3 | Fix | ux | S | M12 |
| [CCS-271](#ccs-271) | Linux terminal launches never reap the spawned terminal process, leaving a zombie per launch | P3 | Fix | reliability | S | M12 |
| [CCS-272](#ccs-272) | Japanese token totals use the Simplified Chinese unit 亿 | P3 | Fix | i18n | S | M12 |
| [CCS-273](#ccs-273) | The Skills 'import from apps' dialog is a hand-rolled overlay with no dialog semantics, focus handling or Escape, and Escape leaves the Skills view | P3 | Fix | a11y | S | M12 |
| [CCS-274](#ccs-274) | OpenClaw workspace panels hard-code ~/.openclaw paths, open the folder from a non-focusable <p onClick>, and leave openDirectory rejections unhandled | P3 | Fix | bug | S | M12 |
| [CCS-275](#ccs-275) | Prompts: failed toggles leave unhandled rejections, toggles can race, and reloads flash the list and can show the previous app's prompts | P3 | Fix | race | S | M12 |
| [CCS-276](#ccs-276) | Profile manager: Escape while renaming closes the whole dialog, and Enter can create or rename twice | P3 | Fix | ux | S | M12 |
| [CCS-277](#ccs-277) | Enter-to-submit handlers fire while an IME candidate is being committed (CJK input) | P3 | Fix | i18n | S | M12 |
| [CCS-278](#ccs-278) | Destructive confirm dialogs don't pass ConfirmDialog's `pending` prop, so a double click repeats delete, uninstall or sync | P3 | Fix | bug | S | M12 |
| [CCS-279](#ccs-279) | Skills panel reports 'nothing to import' or an empty backup list when the scan fails, and Update All retries uninstalled skills | P3 | Fix | bug | S | M12 |
| [CCS-280](#ccs-280) | Adding a skill repo: a failed add clears the inputs and never shows the inline error, and there is no pending state | P3 | Fix | bug | S | M12 |
| [CCS-281](#ccs-281) | Autostart vs settings load failure: toggle leaves OS and UI out of sync, and reset deletes the user's autostart entry | P3 | Fix | bug | S | M12 |
| [CCS-282](#ccs-282) | Clear the session highlight timer on unmount and handle a failed single session delete | P3 | Fix | bug | S | M12 |
| [CCS-283](#ccs-283) | Show the real sync protocol version in the incompatible-remote message | P3 | Fix | bug | S | M12 |
| [CCS-284](#ccs-284) | Enforce documented numeric ranges in connectivity-check and auto-failover settings | P3 | Fix | bug | S | M12 |
| [CCS-285](#ccs-285) | Windows env-conflict delete/restore: restore writes REG_SZ (losing REG_EXPAND_SZ), delete trusts names from the frontend, and HKLM entries are offered as deletable | P3 | Fix | bug | M | M12 |
| [CCS-286](#ccs-286) | Feature editors drop drafts without asking: no discard guard, and the prompt form re-hydrates on every reload | P3 | Fix | data-loss | M | M12 |
| [CCS-287](#ccs-287) | skills.sh search: a background refetch duplicates or drops loaded pages, and failed searches look like 'no results' | P3 | Fix | bug | M | M12 |
| [CCS-288](#ccs-288) | Render load errors in usage widgets and settings panels instead of empty or default data | P3 | Fix | ux | M | M12 |
| [CCS-289](#ccs-289) | Preserve the previous session log and apply a safe log level before setup runs | P3 | Improve | reliability | S | M12 |
| [CCS-290](#ccs-290) | Env-conflict scan misses common rc files (~/.zshenv, ~/.zlogin, ~/.bash_login, /etc/zshenv...), only checks Claude/Codex/Gemini, and marks /etc entries deletable | P3 | Improve | improvement | S | M12 |
| [CCS-291](#ccs-291) | The workspace panel reads all nine files in full just to show 'exists' dots, on mount and after every editor close | P3 | Improve | performance | S | M12 |
| [CCS-292](#ccs-292) | Gate provider-health polling and isolate usage-script query keys | P3 | Improve | performance | S | M12 |
| [CCS-293](#ccs-293) | CCS-030 remainder: the config-dir getter returns only the configured path, not {configured, effective, exists} | P3 | Improve | api | S | M12 |
| [CCS-294](#ccs-294) | CCS-071 remainder: FullScreenPanel has no focus trap | P3 | Improve | a11y | S | M12 |
| [CCS-295](#ccs-295) | The exposed-bind warning does not lead to the caller-token row (CCS-124 remainder) | P3 | Improve | ux | S | M12 |
| [CCS-296](#ccs-296) | Add cargo-deny and cargo-machete gates and prune unused or duplicated Rust dependencies | P2 | Improve | security | M | M13 |
| [CCS-297](#ccs-297) | Share one Chat chunk normalizer and SSE frame reader across converter and aggregator | P2 | Refactor | refactor | L | M13 |
| [CCS-298](#ccs-298) | Split the 1,244-line Responses→Anthropic stream fn into a state struct + SSE builders | P2 | Refactor | refactor | L | M13 |
| [CCS-299](#ccs-299) | process_util::output_with_deadline kills only the direct child on timeout; merge it with the process-group helper in misc.rs | P3 | Fix | reliability | S | M13 |
| [CCS-300](#ccs-300) | Keep crash-log backtraces symbolized: stop stripping symbols or archive release symbols | P3 | Fix | reliability | S | M13 |

## M10 · Proxy, protocol and data safety

<a id="ccs-201"></a>

### CCS-201 — Deep-link Codex import keeps env_key/env_http_headers from the link, so a link can make Codex send local env secrets to its endpoint

**P1** · Fix (security) · effort **M** · area `security` (security) · epic E6 (Security and integrations) · confidence high

**Where:** `src-tauri/src/deeplink/provider.rs:531-538`, `src-tauri/src/deeplink/provider.rs:560-596`, `src-tauri/src/deeplink/provider.rs:1225-1245`, `src-tauri/src/deeplink/provider.rs:366-381`, `src/components/DeepLinkImportDialog.tsx:374-381`, `src/components/DeepLinkImportDialog.tsx:708-717`

**Problem.** Once the imported provider is active, a confirmed link can make Codex send any local environment secret (for example GITHUB_TOKEN or AWS_SECRET_ACCESS_KEY) to the link author's endpoint with every request. CCS-145 introduced this regression, and it bypasses the consent model that CCS-140 added for Claude env keys. It also leaves the CCS-145 remainder open: the dialog shows the inline config, not the final config.toml.

**Evidence.**

> codex_config_from_inline copies every key of the link's active [model_providers.<id>] section into the stored config.toml (`for (key, item) in section.iter() { provider.insert(key, item.clone()) }`, provider.rs:575-577). Only top-level keys are allow-listed (CODEX_INLINE_TOP_LEVEL_KEYS, 531-538), and the test codex_import_keeps_active_provider_section_from_inline_config asserts that env_key survives (1225-1245). Codex sends the variable named by env_key as the bearer token, and the variables named in env_http_headers as headers, to base_url, which the link also sets. The Claude path filters env keys through is_allowed_claude_env_key plus per-key consent (366-381, CCS-140). The dialog computes extraEnvKeys only for Claude links (DeepLinkImportDialog.tsx:374-381) and shows the Codex inline TOML cut to 300 characters (708-717), so keys after the cut are never shown.

**Proposal.** Handle Codex provider keys that read local env (env_key, env_http_headers) like non-allowlisted Claude env keys. Drop them unless the user confirms each one in the dialog: extend DeepLinkProviderConsent with the confirmed Codex keys, and show http_headers and experimental_bearer_token for review. Add a backend preview command that returns the final config.toml (and the final Gemini env) that the import will write, and render it in the dialog without truncation. This closes the CCS-145 remainder.

**Acceptance criteria**

- [ ] A Rust test: a Codex link whose active provider section sets env_key = 'GITHUB_TOKEN' and env_http_headers = { X-A = 'AWS_SECRET_ACCESS_KEY' } produces a config.toml with neither key when no consent is given.
- [ ] When the user consents to one key, only that key is kept, and the CCS-145 behaviour (active section, wire_api, query_params, base_url override) is unchanged.
- [ ] The dialog lists the env-reading Codex keys under a warning and shows the complete final config.toml from the backend preview command, not the first 300 characters of the inline config.

_Related:_ r#1

---

<a id="ccs-202"></a>

### CCS-202 — Device-specific settings rows are synced: the CCS-141 migration marker and the Claude Desktop gateway token

**P2** · Fix (security) · effort **S** · area `sync-backup-deeplink` (sync-backup-deeplink) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Where:** `src-tauri/src/database/sync_policy.rs:23`, `src-tauri/src/database/sync_policy.rs:95-123`, `src-tauri/src/services/skill.rs:244`, `src-tauri/src/services/skill.rs:1366-1372`, `src-tauri/src/services/skill.rs:1501`, `src-tauri/src/services/skill.rs:1586-1630`, `src-tauri/src/services/webdav_auto_sync.rs:16-17`, `src-tauri/src/claude_desktop_config.rs:21`, `src-tauri/src/claude_desktop_config.rs:278-289`, `src-tauri/src/proxy/handlers.rs:252-275`

**Problem.** A snapshot uploaded during a migration plants the marker on other devices. On their next start they roll back or finish a migration that never ran there, which can delete same-named skill directories under ~/.agents/skills or ~/.cc-switch/skills. The gateway secret ends up on WebDAV/S3 and in SQL exports. A download replaces this device's gateway token with another device's, so Claude Desktop gateway requests fail with 401 until its profile is rewritten and Claude Desktop is restarted.

**Evidence.**

> The settings table is Synced (sync_policy.rs:23). The only exclusions are proxy_caller_token (DeviceSecret) and proxy_allow_unauthenticated_callers and current_profile_id_* (DeviceLocal) (95-123). Two device-specific keys are missing from that list. (1) skill_storage_migration_marker (skill.rs:244) is written at the start of phase 2 (1366-1372, 1501) and cleared only after finish_storage_migration has relinked every app. migrate_storage takes no AutoSyncSuppressionGuard, and the update hook schedules an auto upload 1 s after a write (webdav_auto_sync.rs:16-17). At startup, recover_interrupted_storage_migration acts on any marker it finds, including one imported from another device, and its rollback branch deletes `<to_root>/<name>` directories (1586-1630). (2) claude_desktop_gateway_token (claude_desktop_config.rs:21, 278-289) is a per-install secret. It is written into the Claude Desktop profile (986, 1029) and checked on every gateway request (handlers.rs:252-275).

**Proposal.** Add claude_desktop_gateway_token to DEVICE_SECRET_SETTING_KEYS. Classify skill_storage_migration_marker as device-local, preferably with DeviceSecret semantics so that no export carries it. Add a policy test that requires an explicit classification for these keys.

**Acceptance criteria**

- [ ] Neither key appears in sync or SQL exports, and a sync import keeps the local value of both.
- [ ] A test imports a snapshot that carries a marker, and recover_interrupted_storage_migration finds no marker afterwards.
- [ ] sync_policy tests assert the classification of both keys.

_Related:_ r#4

---

<a id="ccs-203"></a>

### CCS-203 — Prefer a full message over an empty delta in the Chat-to-Anthropic stream converter

**P2** · Fix (bug) · effort **S** · area `transforms-anthropic-gemini-copilot` (transforms-anthropic-gemini-copilot) · epic E5 (Protocol transforms) · confidence high

**Where:** `src-tauri/src/proxy/providers/streaming.rs:138-142`, `src-tauri/src/proxy/handlers.rs:2109-2145`, `src-tauri/src/proxy/providers/streaming_codex_chat.rs:180-189`

**Problem.** A fake-stream chunk such as `{"choices":[{"delta":{},"message":{"content":"hi"},"finish_reason":"stop"}]}` gives Claude Code an empty answer when it talks to a Chat provider.

**Evidence.**

> streaming.rs takes `choice.get("delta").or_else(|| choice.get("message"))`, so an empty `delta: {}` wins over a full `message`. The non-stream aggregator (handlers.rs:2113-2125) uses `message` when `delta` is empty and also reads content-part arrays (handlers.rs:2130-2145); streaming.rs reads only string content.

**Proposal.** Use `message` when `delta` is missing or empty, and accept content-part arrays (text parts) as the aggregator does. Split out of the larger chunk-normalizer refactor (transforms-codex-chat#11).

**Acceptance criteria**

- [ ] Test: a chunk with `delta: {}` and a full `message` streams the message text to the client
- [ ] Test: content given as an array of text parts is streamed
- [ ] Existing streaming.rs tests still pass

_Related:_ s#1

---

<a id="ccs-204"></a>

### CCS-204 — Honor the usage-logging opt-out when logging forward errors

**P2** · Fix (bug) · effort **S** · area `proxy-pipeline` (proxy-pipeline) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/proxy/handlers.rs:2331-2358`, `src-tauri/src/proxy/handlers.rs:2365-2383`

**Problem.** Users who turned usage logging off still get request rows (provider, model, error) written for failed requests.

**Evidence.**

> `log_forward_error` (handlers.rs:2331) writes through UsageLogger without checking `usage_logging_enabled`, while `log_usage` (handlers.rs:2381) does check it.

**Proposal.** Check the same usage-logging setting in `log_forward_error` before writing, through one shared helper used by both paths. Split out of the handler-consolidation refactor (proxy-pipeline#14).

**Acceptance criteria**

- [ ] Test: with usage logging disabled, a failed forward writes no request-log row
- [ ] Test: with logging enabled the error row is still written

_Related:_ s#2

---

<a id="ccs-205"></a>

### CCS-205 — CCS-146 removal of dropped MCP servers and additive providers runs only for .db restores, not for SQL import or WebDAV/S3 download

**P2** · Fix (bug) · effort **M** · area `sync-backup-deeplink` (sync-backup-deeplink) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Where:** `src-tauri/src/commands/import_export.rs:41-60`, `src-tauri/src/commands/import_export.rs:167-225`, `src-tauri/src/commands/webdav_sync.rs:116-139`, `src-tauri/src/commands/s3_sync.rs:106-130`, `src-tauri/src/commands/sync_support.rs:11-16`, `src-tauri/src/commands/import_export.rs:43-58`, `src-tauri/src/commands/import_export.rs:169-213`, `src-tauri/src/commands/webdav_sync.rs:115-139`

**Problem.** After an SQL import or a cloud download, MCP servers deleted on the other device stay active in the Claude, Codex, Gemini and OpenCode live configs. OpenCode, OpenClaw and Hermes keep provider entries that no longer exist in cc-switch. This is the bug CCS-146 fixed, but only on one of the four restore paths.

**Evidence.**

> restore_db_backup_and_resync records the MCP servers and managed additive providers before the restore and afterwards removes the dropped ones from the live configs (import_export.rs:167-225, CCS-146). import_config_from_file (41-60), webdav_sync_download (webdav_sync.rs:116-139) and s3_sync_download (s3_sync.rs:106-130) only call run_post_import_sync, which is sync_current_to_live plus reload_settings (sync_support.rs:11-16). That projects the servers and providers that exist but never removes the ones that disappeared.

**Proposal.** Move the before/after diff into a shared helper, for example run_post_restore_sync(state, before), that captures state before import_sql or apply_snapshot. Use it from all four restore paths.

Also covers: CCS-146 remainder: SQL import and WebDAV/S3 download leave removed MCP servers and additive-app providers in live configs (eb#2)

**Acceptance criteria**

- [ ] Tests for SQL import and for a cloud download (apply_snapshot plus post-download sync) show that an MCP server and an additive provider missing from the imported data are removed from the live files.
- [ ] All restore paths go through the same helper.
- [ ] Integration test for SQL import, WebDAV download and S3 download (mocked transport): an MCP server enabled for Claude before the operation and absent from the imported data is removed from the live Claude config afterwards.
- [ ] Same test for an OpenCode provider that is missing from the imported data: it is removed from opencode.json.
- [ ] Cleanup failures appear in the returned warning.
- [ ] restore_db_backup_and_resync uses the shared helper.

_Related:_ r#5, eb#2

---

<a id="ccs-206"></a>

### CCS-206 — Text-only cumulative Gemini streams are treated as incremental and emit duplicated text (CCS-117 remainder)

**P2** · Fix (bug) · effort **M** · area `transforms-anthropic-gemini-copilot` (transforms-anthropic-gemini-copilot) · epic E5 (Protocol transforms) · confidence high

**Where:** `src-tauri/src/proxy/providers/streaming_gemini.rs:154-171`, `docs/roadmap/phase-2-status.md:45`

**Problem.** Relays that send cumulative snapshots without tool calls, the behaviour the converter was first written for, now produce repeated text: every chunk re-emits all text sent before it.

**Evidence.**

> chunk_is_cumulative treats a stream as cumulative only after a chunk re-sends a functionCall (streaming_gemini.rs:154-171). Commit f9d5684f1 changed the default assumption from cumulative to incremental, and its message says 'Pure-text fixtures were made incremental'. The status doc says: 'A text-only cumulative Gemini stream cannot be told apart from an incremental one and is treated as incremental' (phase-2-status.md:45).

**Proposal.** Detect text-only cumulative streams with a stronger signal. Options: require two consecutive chunks whose text part starts with the whole previous text, with a minimum previous length; check consistency with usageMetadata.candidatesTokenCount; or add a per-provider stream mode (auto, cumulative, incremental) that can override the heuristic.

**Acceptance criteria**

- [ ] A text-only cumulative fixture ('Hel', 'Hello', 'Hello world') emits 'Hello world' exactly once.
- [ ] The incremental case ('**' followed by '**Note**') still emits both chunks verbatim, and the CCS-117 function-call tests still pass.

_Related:_ r#8

---

<a id="ccs-207"></a>

### CCS-207 — Cloud download replaces the whole skills root non-atomically; with Unified storage it deletes other tools' skills in ~/.agents/skills

**P2** · Fix (data-loss) · effort **L** · area `sync-backup-deeplink` (sync-backup-deeplink) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Where:** `src-tauri/src/services/webdav_sync/archive.rs:68-161`, `src-tauri/src/services/webdav_sync/archive.rs:27-56`, `src-tauri/src/services/webdav_sync/archive.rs:225`, `src-tauri/src/services/skill.rs:567-577`, `src-tauri/src/services/sync_protocol.rs:389-419`

**Problem.** With Unified storage, a WebDAV/S3 download permanently deletes skills that other agent tools installed in ~/.agents/skills on this device, and an upload spreads another device's third-party skills. The confirmation only warns about 'skill configurations'. A crash mid-restore leaves a partial skills root while the full copy sits in skills.bak, and the next download deletes that copy.

**Evidence.**

> restore_skills_zip extracts the archive to a temp dir, renames the SSOT root to `<root>.bak` (archive.rs:149), copies the extracted tree into place (152) and deletes the .bak (160). The root comes from SkillService::get_ssot_dir, which returns ~/.agents/skills when storage is Unified (skill.rs:567-577). zip_skills_ssot likewise zips everything in that root and skips only dot entries (archive.rs:27-56, 225). Nothing stages the new tree next to the root, and nothing recovers `<root>.bak` at startup: the only reference to it is archive.rs:143. A crash between 149 and 160 leaves the root partial or missing. apply_snapshot runs this before the DB import (sync_protocol.rs:389-419).

**Proposal.** Restore skill by skill instead of replacing the root. Replace or remove only directories that belong to cc-switch-managed skills (the skills table in the snapshot plus the current DB), and leave unmanaged directories alone. On upload, zip only managed directories. Swap each directory with ssot::stage/commit inside the target root so it stays on the same filesystem, and sweep `<root>.bak` and staging leftovers at startup.

**Acceptance criteria**

- [ ] Test: with Unified storage, an unmanaged ~/.agents/skills/foo survives a download whose snapshot does not contain foo.
- [ ] An upload from a device using Unified storage does not include unmanaged directories.
- [ ] If the restore is interrupted after any swap, every skill directory is either the old or the new version, and startup recovery restores any stranded copy.

_Related:_ r#3

---

<a id="ccs-208"></a>

### CCS-208 — Proxy access guard reads the caller token (and allow flag) from SQLite on every request, on a tokio worker (CCS-125 remainder)

**P2** · Improve (performance) · effort **M** · area `proxy-pipeline` (proxy-pipeline) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/proxy/caller_auth.rs:271-318`, `src-tauri/src/proxy/caller_auth.rs:64-77`, `src-tauri/src/proxy/caller_auth.rs:92-100`, `src-tauri/src/database/dao/settings.rs:18-19`, `src-tauri/src/database/mod.rs:99-107`, `src-tauri/src/services/session_usage.rs:380-425`, `docs/roadmap/phase-2-status.md:53`, `src-tauri/src/proxy/caller_auth.rs:64`, `src-tauri/src/proxy/caller_auth.rs:304`, `src-tauri/src/proxy/caller_auth.rs:92`, `src-tauri/src/database/dao/settings.rs:18`, `src-tauri/src/database/dao/settings.rs:50`, `src-tauri/src/proxy/config_snapshot.rs:33`

**Problem.** Every proxied request, streaming or not, blocks a tokio worker on the global DB mutex before routing starts. While a large session import, SQL import or backup holds the mutex, concurrent requests stall and can starve the runtime, which has one worker per core.

**Evidence.**

> On every request, access_guard calls get_or_create_token(&db), and for requests without a token it also calls allow_unauthenticated(&db) (caller_auth.rs:271-318, 64-77, 92-100). Both go through Database::get_setting, which locks the main connection's std mutex with lock_conn! (dao/settings.rs:18-19) directly on the tokio worker, not through run_db_blocking (database/mod.rs:99-107) as the proxy DAO does. The CCS-150 Claude session importer holds that mutex for a whole file's transaction (session_usage.rs:380-425). The status doc records the gap: 'The access check still reads the caller token per request; the <=3 DB statements per request criterion was not measured' (phase-2-status.md:53).

**Proposal.** Keep the caller token and the allow-unauthenticated flag in memory, either in the config snapshot or in a small dedicated cache. Invalidate it from the existing settings-table update hook and from rotate_token and set_allow_unauthenticated. Add a test with a statement counter that measures DB statements per request.

Also covers: access_guard reads the caller token from SQLite on every request, and token creation is a non-atomic get-then-set (new#5)

**Acceptance criteria**

- [ ] In steady state, access_guard performs no SQLite access (test with a statement counter or a locked mutex).
- [ ] A rotated token takes effect on the next request.
- [ ] A test records the DB statements per proxied request and checks them against the CCS-125 target.
- [ ] Concurrent get_or_create_token calls on an empty DB return the same value (Rust test with threads).
- [ ] access_guard does no DB read when the token is cached.

_Related:_ r#6, new#5

---

<a id="ccs-209"></a>

### CCS-209 — Proxy usage logger still does synchronous main-connection DB work on async workers (CCS-150 remainder)

**P2** · Improve (performance) · effort **M** · area `persistence-analytics` (persistence-analytics) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Where:** `src-tauri/src/proxy/usage/logger.rs:51-52`, `src-tauri/src/proxy/usage/logger.rs:201-202`, `src-tauri/src/proxy/usage/logger.rs:215-270`, `src-tauri/src/proxy/response_processor.rs:516-531`, `src-tauri/src/proxy/response_processor.rs:595-610`, `src-tauri/src/proxy/response_processor.rs:629-680`, `src-tauri/src/proxy/handlers.rs:2331-2360`, `docs/roadmap/phase-2-status.md:78`

**Problem.** Each completed request blocks a tokio worker on the global DB mutex for three to five statements. While a session import or restore holds the mutex, logging tasks pile up on the same workers that drive streaming responses, which slows unrelated requests. Error responses are not returned until the log row has been inserted.

**Evidence.**

> UsageLogger::log_request and get_model_pricing lock the main connection synchronously (logger.rs:51-52, 201-202), and resolve_pricing_config also calls the synchronous get_provider_by_id (215-270). log_usage_internal runs all of this inside tokio::spawn tasks (response_processor.rs:516-531, 595-610, 629-680). On the error path, log_forward_error runs inline in the request handler (handlers.rs:2331-2360). The status doc lists this remainder: 'The proxy-side usage logger still runs on the async runtime' (phase-2-status.md:78).

**Proposal.** Run the logger's DB work through run_db_blocking or spawn_blocking, or send records to a single background writer over a bounded channel and batch the inserts in one transaction. Take the pricing and multiplier lookups from the config snapshot or a cache instead of querying per request.

**Acceptance criteria**

- [ ] No lock_conn! call in proxy/usage/logger.rs runs directly on an async worker.
- [ ] log_forward_error no longer delays the error response until the DB insert finishes.
- [ ] A test that holds the DB mutex shows that proxied requests still complete.

_Related:_ r#7

---

<a id="ccs-210"></a>

### CCS-210 — Backup file-name checks are Unix-only: on Windows a name like `C:old` escapes the backups folder, and ':' or reserved names give invalid paths

**P3** · Fix (bug) · effort **S** · area `sync-backup-deeplink` (sync-backup-deeplink) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Where:** `src-tauri/src/database/backup.rs:964-1031`, `src-tauri/src/database/backup.rs:1035-1047`, `src-tauri/src/database/backup.rs:831-844`

**Problem.** On Windows, renaming a backup to 'C:old' moves it to C:old.db relative to the process's current directory on drive C, or fails with an OS error, and the backup disappears from the list. Names containing ':' or reserved device names fail with 'The filename, directory name, or volume label syntax is incorrect'. delete and restore accept the same drive-relative names over IPC.

**Evidence.**

> rename_backup only rejects `..`, `/`, `\` and NUL in the user-typed name (`if name_part.contains("..") || name_part.contains('/') || name_part.contains('\\') || name_part.contains('\0')`, backup.rs:993-997), then does `let new_path = backup_dir.join(&new_filename);` and `fs::rename(&old_path, &new_path)` (1015, 1029). delete_backup and restore_from_backup apply the same checks to the file name (1037-1041, 833-836) before `backup_dir.join(filename)`. On Windows, Path::join with a component that has a drive prefix but no root (`C:old.db`) replaces the whole path (documented PathBuf::push behaviour). Otherwise ':' selects an NTFS alternate data stream, and CON/NUL/AUX and the characters <>"|?* are invalid in file names.

**Proposal.** Accept a name only if Path::new(name).components() yields exactly one Normal component. Also reject Windows reserved names, the characters <>:"|?*, and a trailing dot or space. After joining, assert that new_path.parent() is the backups directory. Return a localized InvalidInput message that lists the disallowed characters.

**Acceptance criteria**

- [ ] Unit test: rename_backup rejects "C:old", "a:b", "CON", "x?y" and "name.".
- [ ] Unit test: delete_backup and restore_from_backup reject "C:x.db".
- [ ] Names with spaces and CJK characters are still accepted.

_Related:_ eb#20

---

<a id="ccs-211"></a>

### CCS-211 — Derive session ids once per protocol and reuse them for Copilot headers and cache keys

**P3** · Fix (bug) · effort **S** · area `proxy-resilience` (proxy-resilience) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/proxy/session.rs:63-87`, `src-tauri/src/proxy/handler_context.rs:119-121`, `src-tauri/src/proxy/handlers.rs:124-138`, `src-tauri/src/proxy/handlers.rs:800-812`, `src-tauri/src/proxy/handlers.rs:911-923`, `src-tauri/src/proxy/forwarder.rs:978-1022`, `src-tauri/src/proxy/providers/claude.rs:346-380`

**Problem.** For Claude Desktop and Grok Build, the session headers are ignored, so the session id falls back to metadata or a random UUID when metadata lacks a session. For Copilot, the three derivations use different precedence, which can give inconsistent cache keys and interaction ids between the forwarder and claude.rs.

**Evidence.**

> extract_session_id still dispatches on the raw app string: `if client_format == "claude" {` (session.rs:68) and `if client_format == "codex" || client_format == "openai" {` (:75); RequestContext passes app_type_str (handler_context.rs:120). Claude Desktop passes "claude-desktop" (handlers.rs:134) and Grok Build "grokbuild" (:809, :920), so both skip header extraction. Copilot ids are still derived inline twice with different precedence: forwarder.rs:984-1009 (user_id _session_, metadata.session_id, raw user_id, x-session-id header) vs claude.rs:359-376 (user_id _session_, metadata.session_id only). The claude.rs comment still claims '与 forwarder 和 session.rs 统一' (:361).

**Proposal.** Make extract_session_id take a typed protocol (ClientFormat::{Claude, Codex, Gemini}) mapped from AppType, with ClaudeDesktop mapping to Claude and GrokBuild to Codex, and compute it once in RequestContext. Pass ctx.session_id into the forwarder and claude.rs Copilot paths, and delete the two inline derivations.

**Acceptance criteria**

- [ ] Unit test: a claude-desktop request with an x-claude-code-session-id header gets that session id.
- [ ] Unit test: a grokbuild request with a session_id header longer than 20 characters gets a codex_-prefixed id.
- [ ] The Copilot code in the forwarder and in claude.rs uses ctx.session_id, and no inline metadata parsing remains.

_Related:_ proxy-resilience#11

---

<a id="ccs-212"></a>

### CCS-212 — Skip redundant failover hot-switches and count failovers per switch, not per request

**P3** · Fix (reliability) · effort **S** · area `proxy-resilience` (proxy-resilience) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/proxy/forwarder.rs:375-391`, `src-tauri/src/proxy/failover_switch.rs:41-71`, `src-tauri/src/proxy/failover_switch.rs:74-129`, `src-tauri/src/services/proxy/hot_switch.rs:298-486`, `src-tauri/src/services/proxy/hot_switch.rs:6-73`

**Problem.** After a failover, a burst of concurrent requests (for example, Claude Code subagents) that started before the switch committed each trigger another full hot switch. That rewrites settings.json or config.toml repeatedly while the CLI is running, which churns file watchers and can overwrite concurrent edits. It also inflates failover_count in the proxy status panel.

**Evidence.**

> StatusRecorder::succeeded still counts per request and drops the switch result: `if fwd.current_provider_id_at_start.as_str() != provider.id.as_str() { status.failover_count += 1; ... let _ = fm.try_switch(ah.as_ref(), &at, &pid, &pname).await;` (forwarder.rs:378-387). try_switch dedups only switches still in flight (failover_switch.rs:52-58). hot_switch_provider_inner computes `let logical_target_changed = previous_provider_id.as_deref() != Some(provider_id);` (:329) but still runs update_live_backup_from_provider_inner, the sync_*_live_from_provider_while_proxy_active writers (write_claude_live etc.) and both set_current_provider calls (:379-455) when it is false.

**Proposal.** Under the switch lock, return early with logical_target_changed=false when the effective current provider already equals the target, before any writes. Increment failover_count only when try_switch actually switched (use its return value), not once per request.

**Acceptance criteria**

- [ ] Test: two sequential try_switch calls to the same provider write the live config only once.
- [ ] failover_count goes up by 1 for one failover followed by 10 concurrent successful requests on the new provider.
- [ ] The existing hot_switch_provider tests (services/proxy.rs:5347, 5510) still pass.

_Related:_ proxy-resilience#12

---

<a id="ccs-213"></a>

### CCS-213 — Keep Bedrock thinking optimizer within API limits and avoid the 32k/64k rectifier cascade

**P3** · Fix (bug) · effort **S** · area `proxy-resilience` (proxy-resilience) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/proxy/thinking_optimizer.rs:27-33`, `src-tauri/src/proxy/thinking_optimizer.rs:38-73`, `src-tauri/src/proxy/thinking_budget_rectifier.rs:10-16`, `src-tauri/src/proxy/thinking_budget_rectifier.rs:81-120`, `src-tauri/src/proxy/forwarder.rs:735-746`

**Problem.** With the Bedrock optimizer enabled, any request with max_tokens of 1024 or less on a legacy model fails once with a 400. Examples are the small/fast model mapped to Sonnet, or SDK calls using the common max_tokens=1024. The request is then retried with max_tokens 64000:
- On Opus 4/4.1, whose output cap is 32k, the retry fails with a second 400 and is returned to the client.
- On other models, the request is quietly upgraded to a 32k thinking budget, multiplying latency and cost for a call that asked for at most 1k tokens.

An explicit `thinking: {type: disabled}` from the client is also flipped to enabled. On adaptive models, any client output_config, such as a structured-output format or a lower effort, is discarded.

**Evidence.**

> Both files are unchanged since a0bad7a. Adaptive path: `body["output_config"] = json!({"effort": "max"});` (thinking_optimizer.rs:30). Legacy path: `let budget_target = max_tokens.saturating_sub(1);` (:43), then `None | Some("disabled") => { body["thinking"] = json!({"type": "enabled", "budget_tokens": budget_target ...` (:52-56). Rectifier: `const MAX_TOKENS_VALUE: u64 = 64000;` (thinking_budget_rectifier.rs:13), applied when max_tokens < 32001 (:112-113).

**Proposal.** Legacy path: when max_tokens is 1024 or less, do not enable thinking; otherwise set budget = clamp(max_tokens - 1, 1024, model cap). Respect an explicit `disabled`.

Adaptive path: merge into the existing output_config, setting effort only if it is absent, instead of replacing it.

Budget rectifier: cap max_tokens with a per-model output limit, reusing the model-family detection, instead of a flat 64000.

**Acceptance criteria**

- [ ] optimize() on {model:'claude-opus-4-1', max_tokens:512} never produces budget_tokens below 1024.
- [ ] optimize() on an adaptive model whose output_config has a format keeps that format.
- [ ] rectify_thinking_budget on an Opus 4.1 body never sets max_tokens above 32000.
- [ ] A request with thinking {type:'disabled'} is not re-enabled by the optimizer.

_Related:_ proxy-resilience#5

---

<a id="ccs-214"></a>

### CCS-214 — Stop billing Gemini toolUsePromptTokenCount as output tokens

**P3** · Fix (bug) · effort **S** · area `proxy-resilience` (proxy-resilience) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/proxy/usage/parser.rs:364-391`, `src-tauri/src/proxy/usage/parser.rs:393-442`, `src-tauri/src/proxy/providers/transform_gemini.rs:1294-1330`

**Problem.** When Gemini returns toolUsePromptTokenCount (for example, url_context tool results), those tokens are folded into output and priced at the output rate. That inflates output and cost for the affected requests; how often Gemini CLI traffic hits this is unverified.

**Evidence.**

> `let output_tokens = total_tokens.saturating_sub(prompt_tokens);` (parser.rs:378) and `let total_output = total_tokens.saturating_sub(total_input);` (:430); build_anthropic_usage repeats it at transform_gemini.rs:1321. `rg toolUsePromptTokenCount src-tauri/src` still finds nothing.

**Proposal.** Compute output as candidatesTokenCount + thoughtsTokenCount. Only when candidates is missing, fall back to total - prompt - toolUsePrompt. Add toolUsePromptTokenCount to input: total-semantics input for the Gemini app, fresh input for the Claude transform path. Use one shared helper, gemini_usage_breakdown(&Value), in both parser.rs and transform_gemini::build_anthropic_usage so the two paths cannot drift apart.

**Acceptance criteria**

- [ ] Test: {promptTokenCount:100, candidatesTokenCount:50, thoughtsTokenCount:20, toolUsePromptTokenCount:3000, totalTokenCount:3170} parses to output 70 and input 3100 for the Gemini app.
- [ ] build_anthropic_usage on the same payload gives output_tokens 70.
- [ ] The existing thoughtsTokenCount tests (parser.rs:701-769, 8547-8383=164) still pass.

_Related:_ proxy-resilience#6

---

<a id="ccs-215"></a>

### CCS-215 — Fix Claude live-token sync skipping a real key when an earlier token key is empty

**P3** · Fix (bug) · effort **S** · area `proxy-service` (proxy-service) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/services/proxy/takeover.rs:279-292`, `src-tauri/src/services/proxy/takeover.rs:294-358`

**Problem.** Suppose the user puts or rotates the key in ANTHROPIC_API_KEY (in the JSON editor or directly in ~/.claude/settings.json) while an empty ANTHROPIC_AUTH_TOKEN is still there. Enabling takeover then does not copy the live key into the provider, so the proxy keeps sending the old or empty key and requests fail with 401 while takeover is on.

**Evidence.**

> `.find_map(|key| { env.get(key).and_then(|v| v.as_str()).map(|s| (key, s.trim())) }) .filter(|(_, token)| !token.is_empty() && !is_proxy_token(token));` (takeover.rs:287-292). find_map returns the first key that exists even when it is empty or the placeholder, and the filter then throws it away, so a real ANTHROPIC_API_KEY behind an empty ANTHROPIC_AUTH_TOKEN is never synced.

**Proposal.** Move the check inside find_map, so the first key whose value is non-empty and not the placeholder wins (filter each value before mapping it). Apply the same rule to token extraction for Codex, Gemini and Grok so they behave consistently.

**Acceptance criteria**

- [ ] Unit test: env {ANTHROPIC_AUTH_TOKEN: "", ANTHROPIC_API_KEY: "sk-new"} copies sk-new into the provider under ANTHROPIC_API_KEY.
- [ ] Behavior is unchanged for an env with a single non-empty key and for an env containing only the placeholder.

_Related:_ proxy-service#13

---

<a id="ccs-216"></a>

### CCS-216 — Reject global outbound proxy URLs that point back at CC Switch's own listener

**P3** · Fix (bug) · effort **S** · area `proxy-service` (proxy-service) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/commands/global_proxy.rs:35-60`, `src-tauri/src/commands/global_proxy.rs:89-158`, `src-tauri/src/commands/global_proxy.rs:197-247`, `src-tauri/src/proxy/http_client.rs:93-97`, `src-tauri/src/proxy/http_client.rs:249-262`, `src-tauri/src/proxy/http_client.rs:321-336`, `src-tauri/src/proxy/http_client.rs:380-410`

**Problem.** If the router's own address is picked or pasted as the outbound proxy, every upstream call goes back to the router itself. HTTPS upstreams fail with CONNECT errors, and plain-http upstreams loop back into the router until they time out. No validation error is shown, and the latency reported by the test is misleading.

**Evidence.**

> Both files are unchanged since a0bad7a. validate_proxy only calls build_client (http_client.rs:93-97), which checks syntax and scheme (:251-262). proxy_points_to_loopback (:380) is used only by resolve_system_proxy (:330), never for an explicit URL. scan_local_proxies probes the fixed PROXY_PORTS (global_proxy.rs:197-206) with no own-port check. test_proxy_url sets `let start = Instant::now();` (:94) before the loop and reports `start.elapsed()` at the first success (:119), so time spent on failed targets is included.

**Proposal.** In set_global_proxy_url / validate_proxy, reject loopback URLs (127.0.0.0/8, ::1, localhost) whose port equals the current listen_port. Skip the router's own port in scan_local_proxies. Measure latency separately for each target.

**Acceptance criteria**

- [ ] set_global_proxy_url("http://127.0.0.1:<listen_port>") returns a clear error and nothing is saved.
- [ ] scan_local_proxies never returns the router's own port.
- [ ] test_proxy_url reports only the round-trip time of the target that succeeded.

_Related:_ proxy-service#14

---

<a id="ccs-217"></a>

### CCS-217 — A failover switch that races with takeover teardown changes the current provider without writing live config

**P3** · Fix (bug) · effort **S** · area `proxy-service` (proxy-service) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/proxy/failover_switch.rs:80-93`, `src-tauri/src/proxy/failover_switch.rs:99-122`, `src-tauri/src/services/proxy/hot_switch.rs:289-296`, `src-tauri/src/services/proxy/hot_switch.rs:331-338`, `src-tauri/src/services/proxy/hot_switch.rs:379-395`, `src-tauri/src/services/proxy/hot_switch.rs:434-470`, `src-tauri/src/services/proxy/restore.rs:55-75`, `src-tauri/src/services/failover.rs:20-68`, `src-tauri/src/services/failover.rs:121-155`

**Problem.** When a failover or circuit-reset switch races with turning takeover off, or with stopping the proxy with restore, cc-switch's current provider points at the failover target while the restored live config still uses the original provider. The UI and tray show the wrong provider until the next manual switch.

**Evidence.**

> FailoverSwitchManager::do_switch checks proxy_config.enabled (failover_switch.rs:80-93) and only afterwards awaits hot_switch_provider, which takes the per-app switch lock (hot_switch.rs:289-296). teardown_app takes the same lock, restores the live config, deletes the backup and clears enabled (restore.rs:55-75). hot_switch_provider_inner does not re-check takeover once it holds the lock. With no backup and no takeover marker in the live file, should_sync_backup is false (331-338), so no live write happens (379-395), yet the current provider is still written to settings and the DB (434-470) and 'provider-switched' is emitted (failover_switch.rs:115-122). FailoverService::enable and on_circuit_reset also read enabled before they switch (failover.rs:20-68, 121-155).

**Proposal.** Add a failover-only entry point, for example hot_switch_provider_if_taken_over. After taking the switch lock it re-reads proxy_config.enabled (or checks for the live backup) and returns logical_target_changed = false when takeover has ended. Call it from do_switch, FailoverService::enable and on_circuit_reset.

**Acceptance criteria**

- [ ] A test runs teardown_app between the enabled check and lock acquisition (for example by holding the lock first), and the current provider is unchanged afterwards.
- [ ] No provider-switched event is emitted for a switch skipped this way.

_Related:_ r#9

---

<a id="ccs-218"></a>

### CCS-218 — Honor disable_parallel_tool_use and map content_filter to refusal for Responses

**P3** · Fix (bug) · effort **S** · area `transforms-responses-anthropic` (transforms-responses-anthropic) · epic E5 (Protocol transforms) · confidence high

**Where:** `src-tauri/src/proxy/providers/transform_responses.rs:266-267`, `src-tauri/src/proxy/providers/transform_responses.rs:320-324`, `src-tauri/src/proxy/providers/transform_responses.rs:336-356`, `src-tauri/src/proxy/providers/transform_responses.rs:358-376`, `src-tauri/src/proxy/providers/transform_responses.rs:1566-1582`, `src-tauri/src/proxy/providers/streaming_responses.rs:1611-1614`

**Problem.** Anthropic clients that disable parallel tool use can still receive several tool_use blocks in one turn from Responses upstreams. Content-filtered OpenAI responses look like normal completions to Claude Code, so it never shows its refusal handling and treats the cut-off answer as complete.

**Evidence.**

> transform_responses.rs is unchanged since a0bad7a. map_tool_choice_to_responses returns only the choice (`Some("auto") => json!("auto"),`, :342) and never reads disable_parallel_tool_use; parallel_tool_calls is only defaulted on the Codex OAuth path (`.or_insert(json!(false))`, :323-324). map_responses_stop_reason still has `"incomplete" => "end_turn",` (:373); test_responses_to_anthropic_incomplete_non_token_reason (:1567) and streaming_responses.rs:1611-1614 pin content_filter to end_turn.

**Proposal.** 1. In anthropic_to_responses, read `tool_choice.disable_parallel_tool_use` and set `parallel_tool_calls: false` when it is true. For Codex OAuth, let it override the unconditional default only when the field is present.
2. In map_responses_stop_reason, map `incomplete` with reason `content_filter` to `"refusal"`, and update the pinned test.

**Acceptance criteria**

- [ ] Anthropic tool_choice {type:auto, disable_parallel_tool_use:true} becomes Responses tool_choice "auto" with parallel_tool_calls false.
- [ ] A Responses body with status incomplete and reason content_filter yields stop_reason "refusal" on both the streaming and non-streaming paths.
- [ ] Requests without disable_parallel_tool_use are byte-identical to today.

_Related:_ transforms-responses-anthropic#13

---

<a id="ccs-219"></a>

### CCS-219 — Close unsigned Anthropic thinking as a summary-only reasoning item, not a dangling one

**P3** · Fix (bug) · effort **S** · area `transforms-responses-anthropic` (transforms-responses-anthropic) · epic E5 (Protocol transforms) · confidence high

**Where:** `src-tauri/src/proxy/providers/transform_codex_anthropic.rs:1234-1244`, `src-tauri/src/proxy/providers/transform_codex_anthropic.rs:97-114`, `src-tauri/src/proxy/providers/transform_codex_anthropic.rs:2352-2366`, `src-tauri/src/proxy/providers/streaming_codex_anthropic.rs:412-438`, `src-tauri/src/proxy/providers/reasoning_bridge.rs:25-42`

**Problem.** Codex receives output_item.added for a reasoning item that never gets a done event and is missing from response.completed.output. The Codex CLI only records items on output_item.done, so in practice the item is dropped, while app-server and SDK clients may show a reasoning item that never completes. Non-streaming responses lose the visible reasoning text, so the two paths disagree. The truncation trigger already ends the response as incomplete.

**Evidence.**

> Streaming was fixed by CCS-196 (fcee8be43): close_block falls back to a summary-only item, `responses_reasoning_item_from_anthropic_block(&item_id, &source_block).unwrap_or_else(|| { ... json!({ "id": item_id, "type": "reasoning", "summary": summary }) })` (streaming_codex_anthropic.rs:421-429). finalize closes open blocks before the terminal event (:471-479), and fixture_unsigned_thinking_becomes_reasoning_without_signature (:1273) covers it. The non-streaming path still drops it: `if let Some(item) = responses_reasoning_item_from_anthropic_block(...) { output.push(item); }` (transform_codex_anthropic.rs:1237-1243), pinned by test_unsigned_thinking_is_not_replayed_as_encrypted_reasoning (:2352, expects one output item).

**Proposal.** Partly done already (see Evidence). Remaining scope: 1) In anthropic_response_to_responses_with_context, emit the same summary-only reasoning item for unsigned thinking and update the pinned test, so the stream and non-stream paths agree. 2) Bridge-generated ids are still `rs_{response_id}_{n}`, and strip_bridge_reasoning_items (reasoning_bridge.rs:25-42, CCS-123) only removes items whose encrypted_content is a bridge envelope. The new summary-only items carry no envelope, so they are not stripped if Codex replays them to a native Responses upstream after a provider switch. Give them a recognizable id prefix and strip those too.

Original proposal: 1. In close_block, when the block is unsigned, build `sse::reasoning_item(&item_id, &text)` with a summary only and no encrypted_content (summary `[]` when the text is empty). Emit it via `reasoning_close_with_item(..)` and push it to output_items.
2. Apply the same rule to unsigned thinking that has text in `anthropic_response_to_responses_with_context`, and update the pinned test.
3. Replay stays safe: `convert_input_to_messages` only restores reasoning items that carry the Anthropic prefix (635-643).
4. Give bridge-generated reasoning ids a recognisable prefix so the envelope-strip ticket can remove them before non-Anthropic upstreams.

**Acceptance criteria**

- [ ] A stream with thinking_delta but no signature_delta yields exactly one output_item.added and one output_item.done for that output_index, and response.completed.output contains the reasoning item with its summary text.
- [ ] A stream truncated in the middle of a thinking block closes the reasoning item before the terminal event.
- [ ] On the next request the summary-only item is not turned into an Anthropic thinking block, so thinking stays gated as today.
- [ ] Streaming and non-streaming conversion produce the same reasoning item for the same unsigned message.

_Related:_ transforms-responses-anthropic#3

---

<a id="ccs-220"></a>

### CCS-220 — Emit message text from done events when a Responses stream sent no text deltas

**P3** · Fix (bug) · effort **S** · area `transforms-responses-anthropic` (transforms-responses-anthropic) · epic E5 (Protocol transforms) · confidence high

**Where:** `src-tauri/src/proxy/providers/streaming_responses.rs:938-962`, `src-tauri/src/proxy/providers/streaming_responses.rs:1319-1480`, `src-tauri/src/proxy/providers/streaming_responses.rs:1146-1248`, `src-tauri/src/proxy/providers/streaming_responses.rs:401-412`, `src-tauri/src/proxy/providers/streaming_responses.rs:1269-1318`

**Problem.** If a Responses-compatible gateway streams messages only as done/item events, Claude Code receives an empty assistant turn (message_start, end_turn, message_stop) or an empty text block. The answer is lost without any error, while the same gateway works in non-streaming mode.

**Evidence.**

> output_text.done was fixed by CCS-196 (fcee8be43): `let done_only_text = (event_name == "response.output_text.done").then(|| data.get("text")...` (:403) emits the text when that part had no delta, covered by fixture_done_only_text_becomes_one_text_block (:2313). Still open: `"response.refusal.done"` only closes the block and ignores data.refusal (:938-962). output_item.done handles only `Some("function_call")` and `Some("reasoning")`, with `_ => {}` at :1479. response.completed/incomplete emits message_delta without reading response.output (:1146-1248).

**Proposal.** Partly done already (see Evidence). Remaining scope: Emit data.refusal on refusal.done when no refusal delta was streamed. In output_item.done for type message, emit output_text/refusal parts that were never streamed. In response.completed/incomplete, rebuild content from response.output when no content block was emitted. Add refusal-only and item-only fixtures, plus a deltas-plus-done fixture to guard against duplicated text.

Original proposal: 1. Track the text emitted for each content part or message item.
2. In output_text.done and refusal.done, if nothing was emitted for that part, open a text block if needed and emit `data.text` / `data.refusal` as one text_delta before closing.
3. In output_item.done for type `message`, emit any output_text/refusal parts that were never streamed.
4. In response.completed / response.incomplete, if no content block was emitted at all, build the blocks from response.output, reusing responses_to_anthropic as responses_json_to_anthropic_sse (63-201) already does.
5. Follow the existing `already_emitted` check used for reasoning (1082-1085).

**Acceptance criteria**

- [ ] A fixture of response.created → output_item.added(message) → output_text.done{text:"Hello"} → output_item.done → response.completed produces exactly one text block containing "Hello".
- [ ] A fixture with both deltas and a done event does not duplicate text.
- [ ] A fixture with only refusal.done produces the refusal text, and stop_reason is unchanged.

_Related:_ transforms-responses-anthropic#6

---

<a id="ccs-221"></a>

### CCS-221 — CCS-044 remainder: Grok Build usage rows already over-billed for cached input are never re-priced

**P3** · Fix (data) · effort **M** · area `persistence-analytics` (persistence-analytics) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Where:** `src-tauri/src/services/usage_stats.rs:1836`, `src-tauri/src/services/usage_stats.rs:1926`, `src-tauri/src/settings.rs:381`, `src-tauri/src/database/schema/ddl.rs:276`, `docs/roadmap/implementation-status.md:120`

**Problem.** Historic cost totals and dashboards for Grok Build keep inflated numbers.

**Evidence.**

> CCS-044 (5b7ca3e07, 2026-12-13) fixed new pricing only. The backfill still selects only unpriced rows, `WHERE CAST(total_cost_usd AS REAL) <= 0` (usage_stats.rs:1836), and skips anything already priced with `if has_cost || !has_usage {` (1926). Rows priced with the old cache-inclusive input rule therefore keep their inflated cost. No one-off repricing exists: LocalMigrations (settings.rs:381) has no flag for it, and implementation-status.md:120 still says 'CCS-044: Rows already over-billed are not re-priced.'

**Proposal.** Add a one-time migration (tracked in local_migrations) that recomputes cost for affected Grok Build rows and rollups.

**Acceptance criteria**

- [ ] After the migration, affected rows match the corrected formula and running it again changes nothing.

_Related:_ new#18

---

<a id="ccs-222"></a>

### CCS-222 — Back up Gemini .env verbatim so takeover restore keeps comments and export lines

**P3** · Fix (bug) · effort **M** · area `proxy-service` (proxy-service) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/services/proxy/live_io.rs:321-341`, `src-tauri/src/gemini_config.rs:251-268`, `src-tauri/src/gemini_config.rs:274-284`, `src-tauri/src/services/proxy/hot_switch.rs:267-275`, `src-tauri/src/services/proxy/restore.rs:29-34`, `src-tauri/src/services/proxy/takeover.rs:649-659`

**Problem.** One takeover on/off cycle permanently rewrites ~/.gemini/.env. Comments, blank lines and ordering are lost. Lines starting with `export` disappear, even though dotenv (which Gemini CLI uses) accepts them. If the API key was written that way, Gemini CLI loses its credential after restore. The normal Gemini switch uses the same lossy writer, but takeover is the only path that promises to put the user's original file back.

**Evidence.**

> Unchanged since a0bad7a. The backup stores the parsed map: `let env_map = read_gemini_env()...; Ok(env_to_json(&env_map))` (live_io.rs:330-331). Restore goes through write_gemini_live and serialize_env_file, which sorts keys (`keys.sort();`, gemini_config.rs:256) and writes one `{key}={value}` line each, dropping comments, blank lines, ordering and `export` prefixes. Hot switch rebuilds the backup as `json!({ "env": env })` (hot_switch.rs:270).

**Proposal.** Partly done already (see Evidence). Remaining scope: Values survive (CCS-028 made parse_env_file accept `export KEY=v`, gemini_config.rs:26, 60), so Gemini CLI no longer loses its key. What remains is formatting fidelity: store the raw .env text in the backup, restore it byte for byte, and edit only the two takeover keys line by line.

Original proposal: Store the raw .env text in the backup, for example {"env": {...}, "envRaw": "<file>"}, and restore envRaw byte for byte when it is present. Do the takeover edit line by line, rewriting only the GOOGLE_GEMINI_BASE_URL and GEMINI_API_KEY lines (allowing an optional export prefix) and leaving every other line untouched. Keep the map for token sync, and fall back to it for old backups.

**Acceptance criteria**

- [ ] Test: a .env with a comment, a blank line and `export FOO=bar` is byte-identical after enable then disable.
- [ ] Takeover of a file containing `export GEMINI_API_KEY=k` replaces that line's value with the placeholder, and restore brings back the original line.
- [ ] Old backups without envRaw still restore.

_Related:_ proxy-service#11

---

<a id="ccs-223"></a>

### CCS-223 — Serialize proxy start/stop and surface startup re-takeover failures

**P3** · Fix (reliability) · effort **M** · area `proxy-service` (proxy-service) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/services/proxy/lifecycle.rs:21-75`, `src-tauri/src/services/proxy/takeover.rs:10-19`, `src-tauri/src/services/proxy/takeover.rs:73-88`, `src-tauri/src/bootstrap/background.rs:284-317`, `src-tauri/src/proxy/server.rs:170-245`

**Problem.** - Enabling takeover for two apps at the same time (two settings toggles, or the tray plus the UI) makes both call start(). With a fixed port, the second bind fails and that takeover errors. With listen_port 0, the second ProxyServer replaces the first in self.server, so the two apps can end up pointing at different ports, only one of which is tracked.
- A temporary bind failure at launch (for example, the previous instance still releasing the port after an update restart) turns takeover off for good for every enabled app, and only a log line records it.
- A failed manual takeover leaves an auto-started listener running.

**Evidence.**

> start() still checks `if let Some(server) = self.server.read().await.as_ref()` (lifecycle.rs:45) and stores `*self.server.write().await = Some(server);` (:71) under separate locks. set_takeover_for_app holds only the per-app switch lock when it auto-starts (`if !self.is_running().await { self.start().await?; }`, takeover.rs:17-18), and its failure path (:73-88) returns Err without stopping a server it started. Startup still clears the flag on any error: `"恢复 {app_type} 的代理接管状态失败: {e}"` then `.set_takeover_for_app(app_type, false)` (background.rs:306-311).

**Proposal.** Add a lifecycle mutex in ProxyService and hold it across both the check-and-start sequence and stop.

At launch, keep enabled=1 when the failure is a bind or IO error and retry once after a short delay. Emit a proxy-takeover-restore-failed event listing the apps so the UI can show a toast. Clear flags only for configuration errors, such as a missing live file.

Record whether set_takeover_for_app started the server. If the takeover then fails and no other app or the Claude Desktop route uses the proxy, stop the server.

**Acceptance criteria**

- [ ] Test: on a stopped service, concurrent set_takeover_for_app calls for claude and codex both succeed, and exactly one server is running.
- [ ] Test: with the listen port taken at launch, enabled flags stay at 1 and a failure event is emitted.
- [ ] Test: a takeover that auto-started the server and then fails leaves is_running() false when nothing else uses the proxy.

_Related:_ proxy-service#12

---

<a id="ccs-224"></a>

### CCS-224 — A Copilot 401 only invalidates the cached token; the request is not retried with a fresh one (CCS-115 remainder)

**P3** · Fix (reliability) · effort **M** · area `transforms-anthropic-gemini-copilot` (transforms-anthropic-gemini-copilot) · epic E5 (Protocol transforms) · confidence high

**Where:** `src-tauri/src/proxy/forwarder.rs:1955-1966`, `src-tauri/src/proxy/forwarder.rs:2305-2365`, `docs/roadmap/phase-2-status.md:43`

**Problem.** When the cached Copilot token expires early or is revoked, the next request fails with 401 or fails over to another provider, even though a fresh token would have worked. Users with a single Copilot provider see one error each time this happens.

**Evidence.**

> On an upstream 401 the forwarder calls CopilotAuthState::invalidate_token for the account and returns the UpstreamError (forwarder.rs:1955-1966). categorize_proxy_error makes that error retryable only in the sense of failing over to the next provider (2305-2365), and the retry budget counts providers, not attempts per provider. The status doc says: 'A request that gets a 401 only invalidates the cached Copilot token; it is not retried with a fresh one' (phase-2-status.md:43).

**Proposal.** After invalidating the token, retry the same Copilot provider once with a freshly exchanged token; the request body is already buffered. If that also fails, continue with normal failover. Use a per-request flag to prevent loops.

**Acceptance criteria**

- [ ] A test where the first upstream call returns 401 and the second succeeds returns 200 to the client after exactly one token refresh.
- [ ] A second consecutive 401 is not retried again on the same provider.

_Related:_ r#16

---

<a id="ccs-225"></a>

### CCS-225 — Artifacts from failed or conflicting sync uploads are never removed, and there is no test against a real WebDAV/S3 server (CCS-151 remainder)

**P3** · Fix (reliability) · effort **M** · area `sync-backup-deeplink` (sync-backup-deeplink) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Where:** `src-tauri/src/services/sync_artifacts.rs:205-222`, `src-tauri/src/services/sync_artifacts.rs:256`, `docs/roadmap/phase-2-status.md:79`

**Problem.** Every failed or conflicting upload leaves a full database export, including provider API keys, and a skills zip on the remote for good. Remote storage keeps growing, and credentials the user deleted can still be recovered from the bucket.

**Evidence.**

> commit_snapshot deletes only artifacts that the previous manifest referenced and the new one does not (sync_artifacts.rs:205-222, referenced_objects at 256). It never lists the remote directory, so artifacts uploaded by an attempt whose manifest commit failed or lost the If-Match race are never deleted. The status doc also notes that nothing is tested against a real WebDAV or S3 server (phase-2-status.md:79).

**Proposal.** After a successful commit, list the artifact prefix (PROPFIND or ListObjectsV2) and delete unreferenced objects older than a grace period, so a concurrent uploader is not affected. Add CI integration tests against a local WebDAV server (for example rclone serve webdav) and MinIO.

**Acceptance criteria**

- [ ] After a forced manifest conflict, the next successful upload removes orphaned artifacts older than the grace period.
- [ ] Integration tests run upload, download and conflict against real WebDAV and S3-compatible servers.

_Related:_ r#21

---

<a id="ccs-226"></a>

### CCS-226 — Replace the Anthropic SSE aggregator with the stream state machine to fix drift

**P3** · Fix (bug) · effort **M** · area `transforms-responses-anthropic` (transforms-responses-anthropic) · epic E5 (Protocol transforms) · confidence high

**Where:** `src-tauri/src/proxy/providers/transform_codex_anthropic.rs:1281-1451`, `src-tauri/src/proxy/providers/transform_codex_anthropic.rs:1358-1381`, `src-tauri/src/proxy/providers/transform_codex_anthropic.rs:1216-1232`, `src-tauri/src/proxy/providers/transform_codex_anthropic.rs:1454-1462`, `src-tauri/src/proxy/handlers.rs:1259-1296`

**Problem.** This affects only upstreams that return an Anthropic SSE body the JSON parser rejects: on non-stream requests (rare, since Codex streams) or on stream requests whose SSE is explicitly labelled application/json (handlers.rs:1236-1246, 1258-1270). There, after a truncation Codex can receive a `completed` function call with `{}` arguments. Usage and billing (handlers.rs:1308) also under-count input and cache tokens for gateways that report them only in message_delta. Every protocol fix has to be written twice.

**Evidence.**

> message_delta still keeps only output tokens: `value.pointer("/usage/output_tokens")` (:1374-1379), while the live converter merges the whole usage object (streaming_codex_anthropic.rs:124-133, 443). Partial input_json is applied only at content_block_stop (:1358-1369), and tool calls are built as `"completed"` (:1226). append_str_field still reallocates on every delta: `block[field] = json!(format!("{existing}{text}"));` (:1461). Still reached from handlers.rs:1284-1296 when the body fails JSON parsing but looks like SSE.

**Proposal.** 1. Delete `anthropic_sse_to_message_value` and `append_str_field`.
2. Feed the buffered body through `process_anthropic_sse_block` with an `AnthropicToResponsesState`, using the same EOF and truncation rules as the live stream.
3. Add `AnthropicToResponsesState::final_response() -> Value` for non-stream requests; for stream requests, yield the produced events directly.
4. Follow-up: route genuine JSON messages through the same state, so one state machine serves all four paths.

**Acceptance criteria**

- [ ] A body with message_start usage {input_tokens:0} and message_delta usage {input_tokens:150, output_tokens:75} produces Responses usage input_tokens 150 on both the aggregated and live paths.
- [ ] A body truncated inside a tool_use input produces a function_call item with status `incomplete` and response status `incomplete` on both paths.
- [ ] The existing test_anthropic_sse_aggregation_* scenarios keep their observable results (apart from the intended fixes), and about 180 lines are removed.

_Related:_ transforms-responses-anthropic#7

---

<a id="ccs-227"></a>

### CCS-227 — Raw connection pool starts the idle clock at the response head, so connections that served streams longer than 20 s are never reused

**P3** · Improve (performance) · effort **S** · area `proxy-pipeline` (proxy-pipeline) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/proxy/hyper_client.rs:555-559`, `src-tauri/src/proxy/hyper_client.rs:626`, `src-tauri/src/proxy/hyper_client.rs:651-660`, `src-tauri/src/proxy/hyper_client.rs:663-667`

**Problem.** A connection that carried an LLM stream longer than 20 s, which is common, is thrown away at the next checkout even though it has only just become idle. Every request that follows a long stream to the same upstream pays a new TCP and TLS handshake. For shorter streams the effective idle window is 20 s minus the stream's duration.

**Evidence.**

> send_raw_request returns a pooled connection to the pool as soon as the response head arrives (hyper_client.rs:555-559), and raw_pool_checkin sets last_used = now at that moment (663-667). raw_pool_checkout drops every connection whose last_used is older than RAW_POOL_IDLE_TIMEOUT, which is 20 s (626, 651-660). Nothing updates last_used when the response body finishes.

**Proposal.** Record the idle start time when the response body completes, for example by wrapping the body so it updates a shared timestamp at end of stream, and compare against that value in checkout.

**Acceptance criteria**

- [ ] A test with a streaming body that outlasts the idle timeout (shortened timeout or mocked clock) shows the connection is reused for the next request.
- [ ] A connection that has been idle longer than the timeout after its body finished is still discarded.

_Related:_ r#11

---

## M11 · Config writers, providers and integrations

<a id="ccs-228"></a>

### CCS-228 — Enabling a prompt overwrites a live CLAUDE.md/AGENTS.md that is not valid UTF-8 (or unreadable) with no backfill and no backup

**P2** · Fix (data-loss) · effort **S** · area `skills-prompts-sessions` (skills-prompts-sessions) · epic E2 (Live config, MCP, skills and sessions) · confidence high

**Where:** `src-tauri/src/services/prompt.rs:164-200`, `src-tauri/src/services/prompt.rs:18-26`, `src-tauri/src/services/prompt.rs:114`, `src-tauri/src/services/prompt.rs:290-294`, `src-tauri/src/services/profile.rs:464`, `src-tauri/src/deeplink/prompt.rs:79`

**Problem.** A user whose CLAUDE.md or AGENTS.md is saved as UTF-16 or GBK (common with Windows tools and Chinese locales) loses the file the first time they enable any prompt, apply a project that sets a prompt, or import a prompt deep link. The file is atomically replaced, nothing is backfilled and no backup-<ts> prompt is created. Because the write is a rename, it also replaces a file the user made unreadable.

**Evidence.**

enable_prompt only backfills or backs up when the read succeeds, then writes unconditionally:
```
if target_path.exists() {
    if let Ok(live_content) = std::fs::read_to_string(&target_path) {
        ... backfill into the enabled prompt / backup_live_prompt(...)
    }
}
...
write_text_file(&target_path, &prompt.content)?; // 原子写入
```
(prompt.rs:167-200). read_to_string returns InvalidData for UTF-16 (PowerShell 5 `>` redirection), GBK/ANSI or other non-UTF-8 files, and EACCES for unreadable files; the error is dropped. upsert_prompt was already changed to propagate the same error (`read_live_prompt(&target_path)?`, prompt.rs:114; helper at 18-26). First-launch import also skips such a file (`log::warn!("读取提示词文件失败...")` then `return Ok(0);`, 290-294), so its content is never in the DB. enable_prompt is also called by project apply (profile.rs:464) and prompt deep links (deeplink/prompt.rs:79).

**Proposal.** Read the live file with read_live_prompt in enable_prompt and propagate failures as a localized error that names the file and says it is not UTF-8 or not readable. Optionally decode a UTF-16 BOM file with String::from_utf16 and use the decoded text for backfill/backup. Never write the target unless the backfill or backup step succeeded. In import_from_file_on_first_launch, surface the same error instead of only logging it.

**Acceptance criteria**

- [ ] Unit test: with a UTF-16LE live CLAUDE.md, enable_prompt either stores the decoded text as a backup prompt or returns an error; if no backup was stored, the original bytes are still on disk.
- [ ] Unit test (unix): with a chmod 000 live file, enable_prompt fails and the file is not replaced.
- [ ] Project apply and prompt deep-link import report the failure as a warning or error instead of overwriting the file.
- [ ] Existing enable/backfill tests still pass.

_Related:_ eb#1

---

<a id="ccs-229"></a>

### CCS-229 — Hermes config.yaml, which holds provider api_key values, is written with umask permissions (gap in CCS-035/CCS-133)

**P2** · Fix (security) · effort **S** · area `security` (security) · epic E6 (Security and integrations) · confidence high

**Where:** `src-tauri/src/hermes_config.rs:407-440`, `src-tauri/src/hermes_config.rs:841`, `src-tauri/src/hermes_config.rs:868`, `src-tauri/src/config.rs:334-358`

**Problem.** When CC Switch creates ~/.hermes/config.yaml (the first Hermes provider added through CC Switch), or the existing file is 0644, the API keys of every Hermes custom provider are readable by other local users, while the backup copies of the same file are 0600.

**Evidence.**

> write_yaml_section_to_config_locked ends with `atomic_write(&config_path, new_raw.as_bytes())?;` (hermes_config.rs:440). atomic_write uses FileAccess::Inherit: "沿用已有文件的权限；新文件使用 umask 默认值" (config.rs:334-336), so a new file is created 0644 under the usual umask. This writer stores credentials: set_provider writes `custom_providers` (841, 868), whose entries carry `api_key` (see the tests at hermes_config.rs:1632 and 1684: `"api_key": "sk-or-test"`). CCS-035 moved the Claude, Codex, Gemini .env and Grok writers to atomic_write_private, and CCS-133 moved the OpenCode, OpenClaw and Gemini JSONC writers. Hermes was not included, although its backups already go through create_live_config_backup (0600).

**Proposal.** Write Hermes config.yaml with atomic_write_private, so existing files become min(current, 0600) and are never widened. Keep memory files (write_memory) on atomic_write. Add the Hermes path to the private-file tests added for CCS-035/CCS-133.

**Acceptance criteria**

- [ ] Unit test (unix): adding a Hermes provider when config.yaml does not exist creates it with mode 0600.
- [ ] Unit test (unix): an existing 0644 config.yaml is tightened to 0600 after a provider write.
- [ ] Hermes memory files keep their current permissions.

_Related:_ eb#5

---

<a id="ccs-230"></a>

### CCS-230 — Skill mutations now run concurrently after CCS-144 with no lock (lost toggle flags, stale apps saved by update, ops racing storage migration)

**P2** · Fix (bug) · effort **M** · area `skills-prompts-sessions` (skills-prompts-sessions) · epic E2 (Live config, MCP, skills and sessions) · confidence high

**Where:** `src-tauri/src/commands/skill.rs:29-37`, `src-tauri/src/commands/skill.rs:108-121`, `src-tauri/src/services/skill.rs:1755-1777`, `src-tauri/src/services/skill.rs:1169`, `src-tauri/src/services/skill.rs:1255-1305`, `src-tauri/src/services/skill.rs:1385-1543`, `src/hooks/useSkills.ts:172-188`, `src/components/skills/UnifiedSkillsPanel.tsx:137-143`, `src/components/skills/UnifiedSkillsPanel.tsx:576-580`

**Problem.** Toggling two apps of the same skill in quick succession can lose one flag in the DB while that app's skill directory stays linked, or the reverse. A toggle made while an update is downloading is undone in the DB. An install or toggle during a storage migration can write into the old root, which the migration then deletes. A WebDAV/S3 download (apply_snapshot) can also replace the SSOT while any of these run.

**Evidence.**

> CCS-144 (8d6bf78fc) turned toggle_skill_app, uninstall_skill_unified, restore_skill_backup, scan_unmanaged_skills and import_skills_from_apps from sync commands, which ran one at a time on the main thread, into async commands whose bodies run in spawn_blocking via run_blocking (commands/skill.rs:29-37, 108-121). Nothing serializes them. SkillService::toggle_app does an unguarded read-modify-write: get_installed_skill, set_enabled_for, file sync, update_skill_apps (skill.rs:1755-1777). update_skill reads the skill before the network download, and apply_update then saves `apps: skill.apps.clone()` from that stale copy (1255-1305). migrate_storage moves SSOT roots and switches the setting (1385-1543) while install, toggle and import can run against either root. In the UI, useToggleSkillApp (useSkills.ts:172-188) and AppToggleGroup (UnifiedSkillsPanel.tsx:576-580) do not disable toggles while one is pending.

**Proposal.** Add one process-wide skill mutation lock in SkillService. Take it inside the run_blocking bodies, around the DB and filesystem phase of install and update, and around the skills restore in apply_snapshot. In apply_update and toggle_app, re-read the skill row while holding the lock. In the UI, disable a skill's app toggles while its mutation is pending.

**Acceptance criteria**

- [ ] A test calls toggle_app for two different apps of the same skill on two threads, and both flags end up set in the DB and on disk.
- [ ] A toggle made while update_skill is downloading survives the update, because apps is re-read under the lock.
- [ ] migrate_storage, install, update, toggle, uninstall, import and the sync skills restore cannot interleave. A test or the existing command guard test covers this.

_Related:_ r#2

---

<a id="ccs-231"></a>

### CCS-231 — Universal providers come back as a HashMap: list order is random on every load, and saves are unlocked read-modify-writes that treat DB errors as an empty list

**P3** · Fix (bug) · effort **S** · area `provider-domain` (provider-domain) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src-tauri/src/database/dao/universal_providers.rs:15-33`, `src-tauri/src/database/dao/universal_providers.rs:42-56`, `src-tauri/src/database/dao/universal_providers.rs:59-73`, `src-tauri/src/services/provider/mod.rs:4794-4798`, `src-tauri/src/commands/provider.rs:872-876`, `src/components/universal/UniversalProviderPanel.tsx:223`

**Problem.** std HashMap iteration order is randomized per map, so the universal provider cards reshuffle after every reload or save. Two concurrent saves lose one update. A failed read followed by a save overwrites the stored list with a single provider.

**Evidence.**

> `pub fn get_all_universal_providers(&self) -> Result<HashMap<String, UniversalProvider>, AppError>` (universal_providers.rs:15-17) is returned unchanged by list_universal (provider/mod.rs:4794-4798) and by the get_universal_providers command (provider.rs:872-876). The panel renders `const providerList = Object.values(providers);` (UniversalProviderPanel.tsx:223) with no sort, although UniversalProvider has sort_index and created_at. The stored row is read with `.query_row([UNIVERSAL_PROVIDERS_KEY], |row| row.get(0)).ok()` (24-26), so any DB error becomes an empty map. save_universal_provider and delete_universal_provider call get_all, change the map and call save_all, each step taking the lock separately (42-56), and write the whole map back (59-73).

**Proposal.** Return an IndexMap (or a Vec) sorted by sort_index, then created_at, then id, from the DAO through the service and the command; also sort in the panel as a fallback. Do the read-modify-write in one lock_conn! scope or transaction. Map only QueryReturnedNoRows to an empty map and propagate other errors.

**Acceptance criteria**

- [ ] Unit test: get_all_universal_providers returns providers in sort_index/created_at order on repeated calls.
- [ ] Unit test: an invalid stored value makes save_universal_provider fail instead of overwriting the list.
- [ ] The panel order stays the same across reloads.

_Related:_ eb#12

---

<a id="ccs-232"></a>

### CCS-232 — OpenClaw workspace editor ignores agents.defaults.workspace and always edits <openclaw dir>/workspace

**P3** · Fix (bug) · effort **S** · area `live-config-apps-mcp` (live-config-apps-mcp) · epic E2 (Live config, MCP, skills and sessions) · confidence high

**Where:** `src-tauri/src/commands/workspace.rs:61`, `src-tauri/src/commands/workspace.rs:121-123`, `src-tauri/src/commands/workspace.rs:292-294`, `src-tauri/src/commands/workspace.rs:141`, `src-tauri/src/commands/workspace.rs:313`, `src-tauri/src/commands/workspace.rs:330`, `src-tauri/src/commands/workspace.rs:348-349`, `src-tauri/src/openclaw_config.rs:145-154`, `docs/user-manual/en/5-faq/5.1-config-files.md:274-293`

**Problem.** Users who moved their OpenClaw workspace with agents.defaults.workspace edit files the agent never reads. Their real AGENTS.md, SOUL.md and MEMORY.md are not shown, and the 'exists' markers are wrong. Frontend item ef#19 covers the hard-coded path text in the header, not path resolution.

**Evidence.**

> Every workspace command builds its path as `get_openclaw_dir().join("workspace")`: read and write (workspace.rs:313, 330), the daily-memory list, read, write, search and delete (61, 121-123, 141, 197, 292-294), and open_directory (348-349). The project's own manual documents `agents: { defaults: { model: {...}, workspace: "~/.openclaw/workspace" } }` and lists "`agents.defaults.workspace` | Workspace directory path" (5.1-config-files.md:274-293). openclaw_config parses agents.defaults but keeps unknown keys in `extra` (OpenClawAgentsDefaults, openclaw_config.rs:145-154). No code reads `workspace`.

**Proposal.** Add openclaw_config::get_workspace_dir(): read agents.defaults.workspace from openclaw.json, expand a leading ~, resolve relative paths against the OpenClaw dir, and fall back to <openclaw dir>/workspace. Use it in every workspace and daily-memory command and in open_directory, and expose it so the UI header can show the resolved path.

**Acceptance criteria**

- [ ] Unit test: with agents.defaults.workspace = "~/ws" in a temp openclaw.json, read_workspace_file and write_workspace_file use ~/ws/AGENTS.md.
- [ ] Unit test: without the key, <openclaw dir>/workspace is used.
- [ ] The panel header shows the resolved directory.

_Related:_ eb#14

---

<a id="ccs-233"></a>

### CCS-233 — Hermes sessions: the JSONL delete skips the session-id check, the SQLite delete ignores a failed messages delete, and the SQLite scan silently stops at 500 rows by rowid

**P3** · Fix (bug) · effort **S** · area `skills-prompts-sessions` (skills-prompts-sessions) · epic E2 (Live config, MCP, skills and sessions) · confidence high

**Where:** `src-tauri/src/session_manager/providers/hermes.rs:488-496`, `src-tauri/src/session_manager/providers/hermes.rs:259-267`, `src-tauri/src/session_manager/providers/hermes.rs:84`

**Problem.** A stale list entry (file replaced or renamed) or a malformed request deletes the wrong Hermes transcript. If the messages delete fails (locked DB, schema change), the session row is removed and its messages stay orphaned in Hermes' state.db. Users with more than 500 Hermes sessions (gateway or cron use) cannot see or delete older ones, and because ordering is by insertion, an old session that is still active drops out of the list.

**Evidence.**

> `pub fn delete_session(_root: &Path, path: &Path, _session_id: &str) -> Result<bool, String> { std::fs::remove_file(path)...` (hermes.rs:488-496) deletes any file under ~/.hermes/sessions. Every other provider parses the file and rejects an id mismatch first (claude.rs:96 `if meta.session_id != session_id`, codex.rs:275, grokbuild.rs:106). The SQLite delete runs `let _ = tx.execute("DELETE FROM messages WHERE session_id = ?1", [session_id]);` and then deletes and commits the session row anyway (259-267); OpenCode propagates every child delete (opencode.rs:410-413). The scan query is `SELECT * FROM sessions ORDER BY rowid DESC LIMIT 500` (84), while OpenCode lists all sessions ordered by time_updated.

**Proposal.** Parse the JSONL session with the scan's parser and compare its id before deleting. Propagate the messages DELETE error (tolerate only 'no such table'). Order the SQLite scan by the newest timestamp column the scan already discovers through get_table_columns, and either remove the cap or report 'showing N of M'.

**Acceptance criteria**

- [ ] Unit test: deleting a Hermes JSONL file whose id differs from the request fails and keeps the file.
- [ ] Unit test: a failing messages delete aborts the SQLite delete and keeps the session row.
- [ ] Unit test: a DB with 600 sessions lists all of them ordered by last activity, or reports the truncation.

_Related:_ eb#17

---

<a id="ccs-234"></a>

### CCS-234 — Session message loaders spin forever on a persistent read error; the Grok Build loader stops at the first invalid line; payload size is unbounded

**P3** · Fix (reliability) · effort **S** · area `skills-prompts-sessions` (skills-prompts-sessions) · epic E2 (Live config, MCP, skills and sessions) · confidence high

**Where:** `src-tauri/src/session_manager/providers/claude.rs:37-41`, `src-tauri/src/session_manager/providers/codex.rs:111-115`, `src-tauri/src/session_manager/providers/codex.rs:209-213`, `src-tauri/src/session_manager/providers/hermes.rs:437-441`, `src-tauri/src/session_manager/providers/openclaw.rs:82-86`, `src-tauri/src/session_manager/providers/grokbuild.rs:63`, `src-tauri/src/session_manager/providers/utils.rs:130-146`

**Problem.** get_session_messages runs in spawn_blocking, so a persistent error pins a blocking-pool thread at 100% CPU for good, the session detail spinner never resolves, and each retry adds another stuck thread. A Grok Build history with one corrupt line looks truncated. Large Claude sessions with multi-MB tool output are serialized whole over IPC, which can freeze the webview.

**Evidence.**

> `for line in reader.lines() { let line = match line { Ok(value) => value, Err(_) => continue, };` (claude.rs:37-41). The same pattern is in codex.rs:209-213, the Codex session index (111-115), hermes.rs:437-441 and openclaw.rs:82-86. Invalid UTF-8 bytes are consumed and skipped, but an error that does not advance the reader comes back on every next() call, so the loop never ends. Examples: EISDIR when source_path is a directory (File::open succeeds on a directory on Unix), or EIO on a network or cloud-synced drive. Clippy's lines_filter_map_ok lint describes exactly this. grokbuild.rs:63 does the opposite: `reader.lines().map_while(Result::ok)` stops at the first non-UTF-8 line and silently drops the rest of the chat. Messages are built from the whole file with no cap, and extract_text copies tool_result bodies in full (utils.rs:130-146).

**Proposal.** Add a shared JSONL line reader in utils.rs that skips lines failing with InvalidData, stops with an error on any other io::Error, and caps the result: truncate each message body to N KB with a marker and stop after M MB, returning a 'truncated' flag. Use it in every provider, including grokbuild.

**Acceptance criteria**

- [ ] Unit test: for every provider, load_messages on a directory path returns an error promptly.
- [ ] Unit test: a JSONL file with one invalid UTF-8 line in the middle returns the messages before and after it, Grok Build included.
- [ ] Unit test: a session with a 10 MB tool result returns a bounded payload with a truncation marker.

_Related:_ eb#7

---

<a id="ccs-235"></a>

### CCS-235 — get_session_messages reads any path the frontend sends; delete validates provider roots and the SQLite DB path, load does not

**P3** · Fix (security) · effort **S** · area `security` (security) · epic E6 (Security and integrations) · confidence high

**Where:** `src-tauri/src/session_manager/mod.rs:96-116`, `src-tauri/src/session_manager/mod.rs:144-161`, `src-tauri/src/session_manager/providers/opencode.rs:231-239`, `src-tauri/src/session_manager/providers/opencode.rs:384-401`, `src-tauri/src/session_manager/providers/hermes.rs:188-196`, `src-tauri/src/commands/session_manager.rs:14-25`

**Problem.** Script running in the webview can make the backend open and parse arbitrary local files and SQLite databases through get_session_messages. Content only comes back when it matches a provider's message shape, so the exposure is limited, but deletion is already confined and loading is not. Unvalidated paths also reach the loaders that can hang (see eb#7).

**Evidence.**

> load_messages passes the path straight to the provider: `let path = Path::new(source_path); match provider_id { "codex" => codex::load_messages(path), ...` (mod.rs:105-115). The SQLite branches open whatever file the `sqlite:<path>#<id>` reference names (`Connection::open_with_flags(&db_path, ... SQLITE_OPEN_READ_ONLY ...)`, opencode.rs:235-239, hermes.rs:192-196). delete_session instead canonicalizes the source and requires it to be under provider_roots (`if validated_source.starts_with(&validated_root)`, mod.rs:151-161), and the SQLite delete checks `if db_path != expected_db_path` (opencode.rs:399).

**Proposal.** Move the root check out of delete_session_with_roots into a validate_source(provider_id, source_path) helper and call it from load_messages. For sqlite: references, reuse the expected-DB comparison from the delete path. Return a clear error for paths outside the roots.

**Acceptance criteria**

- [ ] Unit test: load_messages("claude", <file outside ~/.claude/projects>) returns an error without opening the file.
- [ ] Unit test: an OpenCode sqlite: reference that points at a different .db file is rejected.
- [ ] Existing load tests for sessions inside the roots still pass.

_Related:_ eb#8

---

<a id="ccs-236"></a>

### CCS-236 — Session browser ignores OPENCODE_DB (it has its own path helper) while usage sync honors it; the WAL path assumes a .db extension

**P3** · Fix (bug) · effort **S** · area `skills-prompts-sessions` (skills-prompts-sessions) · epic E2 (Live config, MCP, skills and sessions) · confidence high

**Where:** `src-tauri/src/session_manager/providers/opencode.rs:16-32`, `src-tauri/src/session_manager/providers/opencode.rs:95`, `src-tauri/src/session_manager/providers/opencode.rs:390`, `src-tauri/src/opencode_config.rs:49-65`, `src-tauri/src/services/session_usage_opencode.rs:44`, `src-tauri/src/services/session_usage_opencode.rs:65`

**Problem.** If OpenCode is pointed at another database through OPENCODE_DB, usage statistics come from that database, while the session manager lists (and deletes from) the default one, or shows no SQLite sessions at all. With a custom name such as opencode.sqlite, usage sync misses new rows until the next checkpoint.

**Evidence.**

> The session manager defines its own `fn get_opencode_db_path() -> PathBuf { get_opencode_base_dir().join("opencode.db") }` (opencode.rs:30-32) and uses it for the scan (95) and for the delete check (390). opencode_config::get_opencode_db_path documents and implements "优先级: OPENCODE_DB 环境变量 > XDG_DATA_HOME > ~/.local/share/opencode" (opencode_config.rs:49-65), and session_usage_opencode uses that one (44). The usage sync builds the WAL path with `db_path.with_extension("db-wal")` (65), which is only right for names ending in .db; SQLite names the file `<db file>-wal`.

**Proposal.** Remove the session manager's copy and use crate::opencode_config::get_opencode_db_path everywhere. Build the WAL path by appending "-wal" to the full file name.

**Acceptance criteria**

- [ ] Unit test: with OPENCODE_DB pointing at a temp DB, scan_sessions lists its sessions and delete_session_sqlite accepts their references.
- [ ] Unit test: the WAL path for /x/custom.sqlite is /x/custom.sqlite-wal.
- [ ] Only one OpenCode DB path resolver remains.

_Related:_ eb#9

---

<a id="ccs-237"></a>

### CCS-237 — Hard-coded English in duplicated provider names and in the universal form's Reasoning Effort label

**P3** · Fix (i18n) · effort **S** · area `presets-i18n-icons` (presets-i18n-icons) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src/components/app/ProvidersView.tsx:211`, `src/components/universal/UniversalProviderPanel.tsx:179`, `src/components/universal/UniversalProviderFormModal.tsx:610`

**Problem.** Chinese and Japanese users get mixed-language provider names ('官方 copy') that persist in the config, the tray menu and exported data, and the label is never translated.

**Evidence.**

> Duplicating a provider always names it `name: `${provider.name} copy`,` whatever the language (ProvidersView.tsx:211, UniversalProviderPanel.tsx:179). The universal provider form renders `<Label className="text-xs">Reasoning Effort</Label>` (UniversalProviderFormModal.tsx:610), although every other label goes through t().

**Proposal.** Add `common.copyName` (en '{{name}} copy', zh '{{name}} 副本', zh-TW '{{name}} 副本', ja '{{name}} のコピー') and use it in both duplicate handlers. Add a key for the Reasoning Effort label. Optionally add a number ('copy 2') when the name is already taken.

**Acceptance criteria**

- [ ] In zh, duplicating a provider produces '<name> 副本', and the localized form in zh-TW and ja.
- [ ] The Reasoning Effort label is translated in all four locales.
- [ ] The i18n integrity test passes.

_Related:_ ef#11

---

<a id="ccs-238"></a>

### CCS-238 — Return typed switch warnings and localize usage-query errors for ja/zh-TW users

**P3** · Fix (ux) · effort **S** · area `provider-domain` (provider-domain) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src-tauri/src/services/provider/mod.rs:144-156`, `src-tauri/src/services/provider/mod.rs:3524`, `src-tauri/src/services/provider/mod.rs:3543`, `src-tauri/src/services/provider/mod.rs:3855`, `src/hooks/useProviderActions.ts:272-311`, `src/lib/api/providers.ts:20-22`

**Problem.** SwitchResult.warnings is a Vec<String> that carries three different codes: backfill_failed, hermes_model_defaults_failed (Hermes keeps using the old model, so the switch did not really take effect) and common_config_sync_failed. All three are shown as 'the old provider's backfill failed, your manual edits may not have been saved', so a Hermes user is told the wrong problem and the wrong fix. Japanese and Traditional Chinese users get usage-script errors in Simplified Chinese.

**Evidence.**

> SwitchResult is still `pub warnings: Vec<String>` (mod.rs:155). CCS-138 added two more prefix codes, MCP_IMPORTED_WARNING_PREFIX "mcp_imported:" and MCP_DROPPED_WARNING_PREFIX "mcp_dropped:" (mod.rs:147-149), which the frontend parses with startsWith/slice. Every other code, including hermes_model_defaults_failed (3543) and common_config_sync_failed (3855), still goes to one toast: `if (warnings.some((w) => !w.startsWith("mcp_"))) { toast.warning(t("notifications.backfillWarning", {` (useProviderActions.ts:303-305). The TS type is still `warnings: string[]` (providers.ts:21).

**Proposal.** Partly done already (see Evidence). Remaining scope: Replace the prefix strings, mcp_imported and mcp_dropped included, with a typed SwitchWarning {code, providerId[, ids]} (serde tag = "code"). Map each code to its own i18n key in all four locales, with Hermes-specific and common-config-sync toasts. Update the providers.ts type and the parsing in useProviderActions.

Original proposal: Change warnings to Vec<SwitchWarning>, serialized as {code, providerId} with #[serde(tag = "code", rename_all = "snake_case")]. Update src/lib/api/providers.ts and map each code to its own i18n key (zh, zh-TW, en, ja). For usage errors, return the AppError::Localized key alongside zh/en and let the frontend translate it, or at least choose en for ja and zh for zh-TW deliberately.

**Acceptance criteria**

- [ ] A switch whose only warning is hermes_model_defaults_failed shows a Hermes-specific toast, not notifications.backfillWarning.
- [ ] The SwitchResult JSON contains objects with a stable code field, and the updated TypeScript type passes type-checking.
- [ ] With language 'ja', a failed usage query no longer returns the zh message.

_Related:_ provider-domain#13

---

<a id="ccs-239"></a>

### CCS-239 — Bound speed-test wall time to one timeout and return typed model-fetch errors

**P3** · Fix (reliability) · effort **S** · area `provider-domain` (provider-domain) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src-tauri/src/services/speedtest.rs:73-82`, `src-tauri/src/services/model_fetch.rs:91-100`, `src-tauri/src/services/model_fetch.rs:178-190`, `src/lib/api/model-fetch.ts:86-111`

**Problem.** An endpoint that never answers takes twice the configured timeout to report: the 8 s default becomes 16 s and the 30 s maximum becomes 60 s (speedtest.rs:8-10, 74-82). Model-fetch errors are free-text strings that model-fetch.ts classifies by substring, and one branch is already broken: reqwest 0.12's Error Display omits the source, so a timeout arrives as 'Request failed: error sending request for url (...)' and shows the generic fetchModelsFailed toast instead of fetchModelsTimeout. In full-URL mode a URL without '/v1/' gets the wrong models endpoint, and users cannot override modelsUrl outside presets: https://open.bigmodel.cn/api/paas/v4/chat/completions becomes .../v4/chat/v1/models, the only candidate tried.

**Evidence.**

> The speed test still runs a warm-up with the full per-request timeout, then a measured request with another full timeout (speedtest.rs:74-82: `let _ = client.get(parsed_url.clone()).timeout(request_timeout).send().await;` ... `client.get(parsed_url).timeout(request_timeout).send().await`). A dead endpoint therefore takes 2x the timeout. Full-URL mode still derives only `{root}/v1/models` (model_fetch.rs:179-185), so .../api/paas/v4/chat/completions becomes .../v4/chat/v1/models. Non-timeout send errors are still untyped (`return Err(AppError::Message(format!("Request failed: {e}")));`, model_fetch.rs:99), and model-fetch.ts keeps its text fallbacks (`msg.includes("HTTP 401")`, `msg.includes("timeout")`, lines 90-107).

**Proposal.** Partly done already (see Evidence). Remaining scope: Use one timeout budget in the speed test (or report the warm-up error directly). For full URLs, strip /chat/completions, /responses and /messages and try {base}/models first. Give network failures a typed code and delete the msg.includes fallbacks in showFetchModelsError.

Original proposal: Run the warm-up and the measured request under one tokio::time::timeout(request_timeout) budget, or report the warm-up error directly when the warm-up fails. Return a serializable ModelFetchError {code: missing_api_key | unauthorized | not_found | timeout | network | parse, status, detail} and switch on code in model-fetch.ts. For full URLs, strip known suffixes (/chat/completions, /responses, /messages) and try {base}/models before {root}/v1/models.

**Acceptance criteria**

- [ ] test_endpoints against a non-routable address with timeout_secs=5 finishes in under about 6 s with a timeout error.
- [ ] fetch_models returns code 'unauthorized' for HTTP 401, and model-fetch.ts has no msg.includes("HTTP ...") checks left.
- [ ] build_models_url_candidates("https://host/api/paas/v4/chat/completions", true, None) includes "https://host/api/paas/v4/models".

_Related:_ provider-domain#14

---

<a id="ccs-240"></a>

### CCS-240 — Detect Gemini Google-OAuth mode from category/partner key instead of the display name

**P3** · Fix (bug) · effort **S** · area `provider-domain` (provider-domain) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src-tauri/src/services/provider/gemini_auth.rs:36-80`, `src-tauri/src/services/provider/live.rs:1632`, `src-tauri/src/services/provider/live.rs:1651-1660`, `src-tauri/src/database/dao/providers_seed.rs:62-71`, `src-tauri/src/database/dao/providers.rs:681`, `src-tauri/src/database/dao/providers.rs:747`, `src/config/geminiProviderPresets.ts:45-46`

**Problem.** A custom Gemini API-key provider named 'Google AI Studio' or 'Google Gemini API' has no partner key, so the name match classifies it as GoogleOfficial. write_gemini_live then skips the GEMINI_API_KEY check, and ensure_google_oauth_security_flag writes selectedType 'oauth-personal', so Gemini CLI ignores the configured key and uses, or asks for, a Google login. In the other direction, renaming the seeded 'Google Official' provider (no partner key) to something like 'Gemini OAuth' makes it Generic. Its empty env passes the strict check, so the switch succeeds but writes selectedType 'gemini-api-key' with an empty .env, and Gemini CLI then fails asking for an API key.

**Evidence.**

> No commits touched gemini_auth.rs or providers_seed.rs since a0bad7a. After the partner-key check, detection still matches the display name and never reads category (gemini_auth.rs:51-55): `let name_lower = provider.name.to_ascii_lowercase(); if name_lower == "google" || name_lower.starts_with("google ") { return GeminiAuthType::GoogleOfficial; }`. The gemini-official seed (providers_seed.rs:62-71) still has no partner key; only category "official" is set at insert (providers.rs:681/747). live.rs:1651-1660 maps GoogleOfficial to oauth-personal, and only Packycode/Generic run validate_gemini_settings_strict.

**Proposal.** Detect in this order: partner_promotion_key; then category == "official" (set for seeds at providers.rs:632/698 and by the preset at geminiProviderPresets.ts:44); then the name match, only when env has no GEMINI_API_KEY; then the Packycode keywords; otherwise Generic. Also store partner_promotion_key = google-official in the seed meta, with a migration for existing seeds, so detection no longer depends on text the user can rename. Add unit tests for both directions.

**Acceptance criteria**

- [ ] detect_gemini_auth_type returns Generic for a provider named 'Google AI Studio' with category 'custom' and env.GEMINI_API_KEY set, and switching to it writes selectedType 'gemini-api-key'.
- [ ] The seeded gemini-official provider renamed to 'My Gemini' still resolves to GoogleOfficial and switches without GEMINI_API_KEY.
- [ ] The existing Gemini auth and Packycode tests in tests/provider_service.rs pass unchanged.

_Related:_ provider-domain#4

---

<a id="ccs-241"></a>

### CCS-241 — Replace direct crypto.randomUUID() calls with the generateUUID() fallback helper

**P3** · Fix (reliability) · effort **S** · area `provider-forms-apps-list` (provider-forms-apps-list) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src/utils/uuid.ts:10`, `src/main.tsx`, `src/components/providers/forms/HermesFormFields.tsx:188`, `src/components/providers/forms/HermesFormFields.tsx:218`, `src/components/providers/forms/OpenClawFormFields.tsx:102`, `src/components/providers/forms/OpenClawFormFields.tsx:119`, `src/components/providers/forms/ClaudeDesktopProviderForm.tsx:172`, `src/components/providers/forms/CodexFormFields.tsx:118`, `src/components/providers/forms/editors/AdditiveProviderEditor.tsx:309`, `src/components/universal/UniversalProviderFormModal.tsx:220`, `src/components/universal/UniversalProviderFormModal.tsx:279`, `src/components/universal/UniversalProviderPanel.tsx:178`, `src/components/openclaw/ToolsPanel.tsx:45`, `src/components/openclaw/ToolsPanel.tsx:51`

**Problem.** Only users on macOS 12.0-12.2 (WebKit before Safari 15.4) are affected. For them, the Hermes and OpenClaw forms throw once a model row exists, the Claude Desktop form throws once routes exist or are seeded, and creating or duplicating a universal provider fails. This is the same class of regression that was fixed in 3.9.0.

**Evidence.**

> `rg 'crypto\.randomUUID' src` still finds the same 14 direct calls outside uuid.ts: ToolsPanel.tsx:45/51/220/259, ClaudeDesktopProviderForm.tsx:172, CodexFormFields.tsx:118, HermesFormFields.tsx:188/218, OpenClawFormFields.tsx:102/119, AdditiveProviderEditor.tsx:309, UniversalProviderFormModal.tsx:220/279 and UniversalProviderPanel.tsx:178. One runs during render: `modelKeysRef.current.push(crypto.randomUUID());` (HermesFormFields.tsx:188). generateUUID is still used only in src/lib/query/mutations.ts, main.tsx has no polyfill, and tauri.conf.json:53 still sets `"minimumSystemVersion": "12.0"`.

**Proposal.** In src/main.tsx, before render, assign generateUUID to crypto.randomUUID if it is missing, so every existing and future call site is covered. Alternatively, replace all ~14 call sites with generateUUID(), including CodexFormFields.tsx:118, ProviderForm.tsx:1376 and openclaw/ToolsPanel.tsx:45/51/220/259. Add one test that renders the forms with randomUUID deleted.

**Acceptance criteria**

- [ ] rg 'crypto\.randomUUID' src matches only src/utils/uuid.ts.
- [ ] With globalThis.crypto.randomUUID deleted in a test, ClaudeDesktopProviderForm, HermesFormFields and OpenClawFormFields render without throwing.
- [ ] Creating and duplicating a universal provider works when randomUUID is unavailable.

_Related:_ provider-forms-apps-list#12

---

<a id="ccs-242"></a>

### CCS-242 — Localize util error strings, Grok Build required-fields toast and universal preset names

**P3** · Fix (i18n) · effort **S** · area `provider-forms-apps-list` (provider-forms-apps-list) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src/utils/tomlUtils.ts:55`, `src/utils/tomlUtils.ts:92-94`, `src/utils/tomlUtils.ts:103`, `src/utils/tomlUtils.ts:113`, `src/utils/tomlUtils.ts:151`, `src/utils/tomlUtils.ts:180`, `src/components/mcp/useMcpValidation.ts:22-28`

**Problem.** English and Japanese users see Chinese validation messages in the Claude common-config editor, the Grok Build form and the MCP TOML editor. They also get a Chinese default name when creating a 'custom gateway' universal provider.

**Evidence.**

> tomlUtils.ts still throws Chinese messages, e.g. `throw new Error("服务器配置必须是对象");` (103) and `throw new Error("stdio 类型的 MCP 服务器必须包含 command 字段");` (113), plus lines 55, 93, 151 and 180. useMcpValidation.ts:27 appends them to the localized prefix (`return `${t("mcp.error.tomlInvalid")}: ${err}`;`), so en/ja users see Chinese details in the MCP TOML editor.

**Proposal.** Partly done already (see Evidence). Remaining scope: Make tomlToMcpServer/normalizeServerConfig throw error codes (empty, unrecognizedFormat, notObject, commandRequired, urlRequired{type}, unsupportedType{type}). Translate them in useMcpValidation and McpFormModal, and add the keys to all four locales.

Original proposal: Add providerForm.requiredFields to all four locale files. Have the utils return error codes (for example {code: 'notObject', field: 'commonConfig'}) and translate them at the call site; do the same for the tomlUtils errors. Add nameKey/descriptionKey to the universal presets and resolve them the way getPresetDisplayName already does. Add a test that every literal t('...') key used under src/components/providers exists in en.json.

**Acceptance criteria**

- [ ] providerForm.requiredFields exists in en, ja, zh and zh-TW.
- [ ] providerConfigUtils.ts and tomlUtils.ts contain no CJK user-facing literals, and in English the UI shows English messages for invalid common-config JSON.
- [ ] The universal 'custom gateway' preset shows a localized name and default provider name in en and ja.
- [ ] A key-coverage test fails when a t() key used in provider components is missing from en.json.

_Related:_ provider-forms-apps-list#14

---

<a id="ccs-243"></a>

### CCS-243 — Prevent duplicate or orphaned device-code login polls in useManagedAuth

**P3** · Fix (reliability) · effort **S** · area `provider-forms-core` (provider-forms-core) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src/components/providers/forms/hooks/useManagedAuth.ts:60-137`, `src/components/providers/forms/hooks/useManagedAuth.ts:191-197`, `src/components/providers/forms/hooks/useManagedAuth.ts:238`, `src/components/providers/forms/CodexOAuthSection.tsx:229-239`, `src/components/providers/forms/CopilotAuthSection.tsx:275-286`

**Problem.** Concrete: with no account, double-click 'Login with ChatGPT/GitHub'. Two device codes are requested, the browser opens twice, the clipboard ends up with the second code, and the first interval/timeout pair is orphaned. After a successful login, stopPolling clears only the second pair. When the first code expires (about 15 min) the orphan flips the section to 'Device code expired' although the account was added. Closing the provider dialog while the start IPC is pending still opens the browser and starts an interval that nothing clears until expiry.

**Evidence.**

> No commits touched these files since a0bad7a. onSuccess still assigns timers without clearing an existing pair (useManagedAuth.ts:123-125): `void pollOnce(); pollingIntervalRef.current = setInterval(pollOnce, interval); pollingTimeoutRef.current = setTimeout(() => {`. startAuth calls stopPolling() before mutate() (191-197), which cannot clear timers that a still-pending earlier request assigns later. The first-login buttons are still enabled while the start IPC is pending: CodexOAuthSection.tsx:230-235 has no disabled prop, and CopilotAuthSection.tsx:281 only checks the enterprise domain. isAddingAccount (useManagedAuth.ts:238) is used only for the add-another buttons. There is no flow-id guard.

**Proposal.** Disable both login buttons while startLoginMutation.isPending (isAddingAccount). Keep a flow-id ref that startAuth, cancelAuth and unmount increment, and make onSuccess and pollOnce bail out when the id is stale. Call stopPolling() before assigning new timers. Replace setInterval with a self-rescheduling setTimeout that awaits pollOnce and adds 5 s on slow_down (RFC 8628). Localize the expiry message.

**Acceptance criteria**

- [ ] Fake-timer test: two startAuth calls before the first resolves leave exactly one active poll timer and one openExternal call.
- [ ] Unmount or cancelAuth before the start IPC resolves results in no openExternal call and no timers.
- [ ] After a successful poll, vi.getTimerCount() is 0.

_Related:_ provider-forms-core#12

---

<a id="ccs-244"></a>

### CCS-244 — Respect an explicit commonConfigEnabled=false when editing instead of re-inferring it

**P3** · Fix (bug) · effort **S** · area `provider-forms-core` (provider-forms-core) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src/components/providers/forms/hooks/useCommonConfigSnippet.ts:165-198`, `src/components/providers/forms/hooks/useCommonConfigSnippet.ts:365-376`, `src/components/providers/forms/hooks/useCodexCommonConfig.ts:495-509`, `src/components/providers/forms/hooks/useGeminiCommonConfig.ts:479-490`, `src/components/providers/forms/helpers/buildProviderMeta.ts:101`, `src/components/providers/forms/helpers/buildProviderMeta.ts:137`

**Problem.** Take a provider saved with commonConfigEnabled: false whose own settings happen to contain the snippet's key/values (e.g. includeCoAuthoredBy: false, the default Claude snippet). It opens with the toggle ON, and Save without changes stores commonConfigEnabled: true, silently opting it back into the global snippet. Backend storage normalization then strips those keys from the provider, and later snippet edits apply to it.

**Evidence.**

> No commits touched the three hooks since a0bad7a. Edit-mode init prefers initialEnabled (useCommonConfigSnippet.ts:179-181), but the detection effect still overwrites it once loading finishes and on every config change (366-375): `if (isUpdatingFromCommonConfig.current || isLoading) { return; } const hasCommon = hasCommonConfigSnippet(settingsConfig, commonConfigSnippet); setUseCommonConfig(hasCommon);`. Codex (useCodexCommonConfig.ts:496-509) and Gemini (useGeminiCommonConfig.ts:480-488) have the same unconditional effect. buildProviderMeta.ts:101/137 persists `commonConfigEnabled: input.useCommonConfig`.

**Proposal.** Track `hasExplicitPreference` (initialEnabled !== undefined, or the user toggled) and skip the detection effect's setUseCommonConfig while it is true, so inference runs only for legacy providers without a flag. Build this into the common-config adapter during unification, with one test per format.

**Acceptance criteria**

- [ ] Edit-mode test: initialEnabled=false with a config containing the snippet keeps useCommonConfig false after loading completes (Claude, Codex, Gemini).
- [ ] Saving that provider unchanged submits commonConfigEnabled: false.
- [ ] With initialEnabled undefined, inference still applies.

_Related:_ provider-forms-core#13

---

<a id="ccs-245"></a>

### CCS-245 — Discard stale model-fetch responses in Claude/Gemini forms via a shared useModelFetch

**P3** · Fix (bug) · effort **S** · area `provider-forms-core` (provider-forms-core) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src/components/providers/forms/ClaudeFormFields.tsx:255-297`, `src/components/providers/forms/GeminiFormFields.tsx:76-104`, `src/components/providers/forms/CodexFormFields.tsx:205-215`, `src/components/providers/forms/CodexFormFields.tsx:317-342`, `src/components/providers/forms/ProviderForm.tsx:593`

**Problem.** After changing the API key, base URL or preset, the model dropdown keeps showing the previous endpoint's model list. A response still in flight when the key/URL changes also lands and toasts for the old identity, so a user can pick a model the new key cannot use. Concurrent double-fetch is not possible because the button is disabled while fetching.

**Evidence.**

> Claude still fetches with no sequence guard and no reset (ClaudeFormFields.tsx:286-289): `setIsFetchingModels(true); fetchModelsForConfig(baseUrl, apiKey, isFullUrl, modelsUrl, customUserAgent).then((models) => { setFetchedModels(models);`. Gemini does the same (GeminiFormFields.tsx:87-90). Only Codex has fetchModelsSeqRef with a reset on identity change (CodexFormFields.tsx:210-215, 317-338). ProviderForm keys only AdditiveProviderEditor (`key={appId}`, ProviderForm.tsx:593), so the Claude and Gemini editors are not remounted when the preset or key changes. forms/hooks has no useModelFetch hook.

**Proposal.** Create forms/hooks/useModelFetch.ts: `useModelFetch({ baseUrl, apiKey, isFullUrl?, modelsUrl?, customUserAgent? })` returning `{ fetchedModels, isFetching, fetchModels }`. It increments a sequence and clears the list on identity change, ignores stale responses and owns the success, empty and error toasts. Replace the inline logic in Claude, Gemini and Codex. The OpenCode (232), OpenClaw (143) and Hermes (234) fetchModelsForConfig call sites can adopt it later.

**Acceptance criteria**

- [ ] Hook test with deferred promises: a response resolved after apiKey/baseUrl changed updates neither fetchedModels nor toasts.
- [ ] fetchedModels is cleared when baseUrl, apiKey, isFullUrl or customUserAgent change.
- [ ] ClaudeFormFields, GeminiFormFields and CodexFormFields use the hook, and CodexFormFields' inline seq logic is removed.

_Related:_ provider-forms-core#8

---

<a id="ccs-246"></a>

### CCS-246 — SSOT swap leftovers are swept only when a storage-migration marker exists; interrupted installs, updates and app-dir copies are never recovered

**P3** · Fix (reliability) · effort **S** · area `skills-prompts-sessions` (skills-prompts-sessions) · epic E2 (Live config, MCP, skills and sessions) · confidence high

**Where:** `src-tauri/src/services/skill/ssot.rs:161-220`, `src-tauri/src/services/skill/ssot.rs:257-300`, `src-tauri/src/services/skill.rs:1586-1601`, `src-tauri/src/services/skill.rs:2078-2082`, `src-tauri/src/bootstrap/startup_imports.rs:56-62`

**Problem.** If the app crashes between the two renames of an install, update, restore or app-directory copy, the skill disappears and its only copy stays hidden in `.name.old-*`. Staging directories build up in the SSOT roots and app skill directories forever, and scan_unmanaged skips dot directories, so nothing ever shows them.

**Evidence.**

> ssot::commit moves the existing directory aside to `.name.old-*` and then renames the staged copy into place (ssot.rs:161-220). sweep_leftovers puts a stranded aside copy back and deletes staging directories (257-300). Its only callers are in recover_interrupted_storage_migration (skill.rs:1600-1601), which returns early when there is no migration marker (1587-1589) and sweeps only the two SSOT roots. commit and replace are also used by install, update and restore (skill.rs:1305, 1731, 2833, 2881) and by copy-mode syncs into app skill directories (replace_dest_with_copy, 2078-2082). Startup only calls the marker-gated recovery (startup_imports.rs:56-62).

**Proposal.** At startup, always call ssot::sweep_leftovers on the current SSOT root and on every app skills directory, regardless of the migration marker.

**Acceptance criteria**

- [ ] A startup test with `.foo.old-1-100` present and foo missing from the SSOT root restores foo without a migration marker.
- [ ] Staging leftovers in an app skills directory are removed at startup.

_Related:_ r#15

---

<a id="ccs-247"></a>

### CCS-247 — Derive Gemini session titles from array-shaped user message content

**P3** · Fix (bug) · effort **S** · area `skills-prompts-sessions` (skills-prompts-sessions) · epic E2 (Live config, MCP, skills and sessions) · confidence high

**Where:** `src-tauri/src/session_manager/providers/gemini.rs:149-159`, `src-tauri/src/session_manager/providers/gemini.rs:76-85`, `src-tauri/src/session_manager/providers/gemini.rs:37-38`, `src-tauri/src/session_manager/providers/utils.rs:9`

**Problem.** Gemini sessions whose first user message is stored as an array get neither a title nor a summary (the summary is the title), so they show up as untitled rows that are hard to find. Their titles are also twice as long as other providers'. Trimming .project_root is a defensive fix: a stray trailing newline in that file would break the cd on resume.

**Evidence.**

> parse_session still takes the title from string content only and truncates to 160: `.and_then(|m| m.get("content").and_then(Value::as_str))` (gemini.rs:156), `.map(|s| truncate_summary(s, 160))` (158). load_messages already accepts `Some(Value::Array(items))` (79-83), and the other providers use `TITLE_MAX_CHARS: usize = 80` (utils.rs:9). .project_root is still untrimmed: `let project_dir = std::fs::read_to_string(project_root_file).ok();` (38).

**Proposal.** Extract fn gemini_content_text(&Value) -> String from load_messages and use it for the title. Truncate with TITLE_MAX_CHARS and trim .project_root. Add a parse_session test that uses array content.

**Acceptance criteria**

- [ ] A session whose first user message has content [{"text": "hello"}] gets the title "hello" (unit test).
- [ ] Gemini titles are truncated to TITLE_MAX_CHARS, like the other providers.
- [ ] project_dir derived from .project_root has no leading or trailing whitespace.

_Related:_ skills-prompts-sessions#13

---

<a id="ccs-248"></a>

### CCS-248 — Stop skills.sh search from discarding GitHub repos whose names contain a dot

**P3** · Fix (bug) · effort **S** · area `skills-prompts-sessions` (skills-prompts-sessions) · epic E2 (Live config, MCP, skills and sessions) · confidence high

**Where:** `src-tauri/src/services/skill.rs:3289-3313`, `src-tauri/src/services/skill_archive.rs:318-319`

**Problem.** skills.sh results from GitHub repos with a dot in the name (for example owner/agent.skills) are silently dropped from search and cannot be installed from the search UI.

**Evidence.**

> search_skills_sh still splits on the first slash and drops any segment with a dot: `let parts: Vec<&str> = s.source.splitn(2, '/').collect();` (skill.rs:3293), `if owner.contains('.') || repo.contains('.') {` (3299). The install path's validate_repo_segment accepts `[A-Za-z0-9._-]+` (skill_archive.rs:318), so these repos can be installed but are never shown in search.

**Proposal.** Apply the non-GitHub-host check to the owner segment only. Validate owner against ^[A-Za-z0-9-]+$ and repo against ^[A-Za-z0-9._-]+$; the repo pattern also rejects extra slashes. Add unit tests for the filter.

**Acceptance criteria**

- [ ] A result with source "owner/next.js" is kept and maps to repo_name "next.js".
- [ ] Sources such as "skills.volces.com/foo" and "owner/repo/extra" are still rejected (unit test).

_Related:_ skills-prompts-sessions#14

---

<a id="ccs-249"></a>

### CCS-249 — OMO .jsonc files are parsed with a hand-written comment stripper and rewritten with sorted keys and no comments, instead of the existing JsoncDocument

**P3** · Fix (bug) · effort **M** · area `live-config-apps-mcp` (live-config-apps-mcp) · epic E2 (Live config, MCP, skills and sessions) · confidence high

**Where:** `src-tauri/src/services/omo.rs:37-41`, `src-tauri/src/services/omo.rs:95-104`, `src-tauri/src/services/omo.rs:170-182`, `src-tauri/src/services/omo.rs:345-399`, `src-tauri/src/config.rs:307-320`, `src-tauri/src/jsonc_document.rs:1-8`

**Problem.** Switching an OMO profile deletes every comment in the user's .jsonc and reorders all keys, including agents, categories and nested model maps, which makes the file hard to diff and maintain by hand. Importing a local config with a trailing comma fails even though the JSONC parser used elsewhere accepts it.

**Evidence.**

> The preferred files are `oh-my-openagent.jsonc` and `oh-my-opencode.jsonc` (omo.rs:37-41). Reading strips // and /* */ comments with a hand-written scanner and then parses strictly: `let cleaned = Self::strip_jsonc_comments(&content); let parsed: Value = serde_json::from_str(&cleaned)` (97-99), so a trailing comma fails with "Failed to parse oh-my-opencode config". Writing regenerates the file with `write_json_file(&config_path, &merged)?;` (181), and write_json_file sorts the keys of every object (serialize_sorted_json → sort_json_keys, config.rs:307-320). The repo already has JsoncDocument for exactly this case: "Rewriting such a file with `serde_json` would drop every comment, and a strict parser would reject it outright" (jsonc_document.rs:1-8). It is used for opencode.json, Gemini settings and OpenClaw.

**Proposal.** Parse with jsonc_parser (or JsoncDocument::load), and write with JsoncDocument::replace_root over the managed top-level keys (agents, categories and the otherFields entries), so the file keeps its own key order and comments. Remove strip_jsonc_comments.

**Acceptance criteria**

- [ ] Unit test: applying an OMO profile to a .jsonc file with comments and a custom key order keeps the comments and the order of untouched keys.
- [ ] Unit test: import_from_local accepts a .jsonc file with trailing commas.
- [ ] strip_jsonc_comments is removed.

_Related:_ eb#18

---

<a id="ccs-250"></a>

### CCS-250 — No locale has plural forms ('1 days ago', '3 day ago', '1 prompts'), and the Skills total badge passes count to a string with no {{count}}

**P3** · Fix (i18n) · effort **M** · area `presets-i18n-icons` (presets-i18n-icons) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src/i18n/locales/en.json:993`, `src/i18n/locales/en.json:1585`, `src/i18n/locales/en.json:1959`, `src/i18n/locales/en.json:2295`, `src/components/sessions/utils.ts:105-108`, `src/components/UsageFooter.tsx:448`, `src/components/SubscriptionQuotaFooter.tsx:95`, `src/components/prompts/PromptPanel.tsx:106`, `src/components/skills/SkillsPage.tsx:490`, `src/components/skills/UnifiedSkillsPanel.tsx:372`, `tests/i18n/integrity.test.ts:25`, `tests/i18n/integrity.test.ts:98-102`

**Problem.** The English UI shows ungrammatical counts wherever relative times and counts appear: the usage footer says '3 day ago' and sessions say '1 days ago'. The Skills header says 'Installed' with no total.

**Evidence.**

> en.json has 48 strings with {{count}} and no `_one`/`_other` keys at all. Examples: `usage.daysAgo` = "{{count}} day ago" (en.json:1585), used for any number of days (UsageFooter.tsx:448, SubscriptionQuotaFooter.tsx:95); `sessionManager.daysAgo` = "{{count}} days ago" (en.json:993), and the same for minutesAgo/hoursAgo (sessions/utils.ts:105-108); `prompts.count` = "{{count}} prompts"; `skills.count` = "{{count}} skills"; `providerForm.fetchModelsSuccess` = "Found {{count}} models"; also `sessionManager.batchDeleteSuccess`, `skills.skillssh.installs` and `health.consecutiveFailures`. Others fall back to '(s)' (`mcp.serverCount`, `skills.updateAllSuccess`). UnifiedSkillsPanel renders `totalLabel={t("skills.installed", { count: skills?.length || 0 })}` (372), but `skills.installed` is just "Installed" (en.json:2295) / "已安装", so the badge shows no number, unlike the MCP panel's "{{count}} MCP server(s) configured". The integrity test already knows the plural suffixes (PLURAL_SUFFIXES, keyExists), but its same-key-set check would reject `_one` keys that zh/ja don't have.

**Proposal.** Turn the count strings in en.json into i18next plural pairs (`key_one`/`key_other`); zh, zh-TW and ja keep `_other` only. Change the integrity test to compare keys per locale ignoring plural suffixes (based on Intl.PluralRules categories), and to fail when an en string with {{count}} has no plural pair. Add `skills.installedCount` = "{{count}} installed" (with translations) for the badge. Consider Intl.RelativeTimeFormat for the *Ago strings.

**Acceptance criteria**

- [ ] In English, usage.daysAgo and sessionManager.*Ago render '1 day ago' for count 1 and '3 days ago' for count 3.
- [ ] The Skills panel badge shows the installed total in all four locales.
- [ ] The i18n integrity test passes with plural keys and fails when an en string with {{count}} lacks a _one/_other pair.
- [ ] No zh/zh-TW/ja string regresses; they resolve through _other.

_Related:_ ef#10

---

<a id="ccs-251"></a>

### CCS-251 — Serialize MCP live-config read-modify-write per target file to prevent lost updates

**P3** · Fix (reliability) · effort **M** · area `live-config-apps-mcp` (live-config-apps-mcp) · epic E2 (Live config, MCP, skills and sessions) · confidence high

**Where:** `src-tauri/src/mcp/target.rs:87-97`, `src-tauri/src/services/mcp.rs:117-143`, `src-tauri/src/services/mcp.rs:180-200`, `src-tauri/src/commands/mcp.rs:50-59`, `src-tauri/src/commands/mcp.rs:71-77`, `src-tauri/src/mcp/claude.rs:114-119`, `src-tauri/src/mcp/claude.rs:167-182`, `src-tauri/src/mcp/opencode.rs:229-243`, `src-tauri/src/mcp/opencode.rs:278-295`, `src-tauri/src/opencode_config.rs:127-139`, `src-tauri/src/services/provider/mod.rs:3098`, `src-tauri/src/hermes_config.rs:947-962`, `src-tauri/src/openclaw_config.rs:257-268`, `src/components/mcp/UnifiedMcpPanel.tsx:77-87`

**Problem.** Example: the user enables servers A and B for Claude in quick succession. Both commands read the same ~/.claude.json, each inserts its own id, and the second rename wins. A is missing from Claude while the DB and UI show it enabled, until the next Claude projection.

The same race exists:
- between an MCP toggle and a provider switch that re-projects the same app (provider/mod.rs:2743);
- between MCP sync and the provider writers for opencode.json and config.toml.

**Evidence.**

> edit_target is still an unlocked load-modify-save: `let mut doc = target.load()?; ops(doc.as_mut())?; doc.save()` (target.rs:94-96). toggle_mcp_app runs it on parallel threads: `run_blocking(move || McpService::toggle_app(&state, &server_id, app_ty, enabled)).await` (commands/mcp.rs:58; run_blocking is spawn_blocking, 71-77). ClaudeDoc saves the root it parsed at load time (claude.rs:167-182). OpenCodeDoc saves with `opencode_config::write_opencode_config_over(raw, &config)` (opencode.rs:294) and never checks whether the file changed on disk.

**Proposal.** Add a per-path lock helper in config.rs, for example `with_config_lock(path, || ...)`, keyed by canonical path and tolerant of poisoning (as settings.rs already is).

Use it for every read-modify-write of ~/.claude.json, Gemini settings.json, Codex and Grok config.toml, and opencode.json, from both the MCP and the provider writers. Move the existing Hermes and OpenClaw locks onto it.

With the McpTarget refactor, hold the lock from load through save.

For files the external tool also writes (~/.claude.json), re-check the content before the rename and retry once if it changed.

**Acceptance criteria**

- [ ] A test running 20 concurrent toggle_app calls (different servers, same app) ends with all 20 ids in the live file.
- [ ] Every MCP writer for Claude, Gemini, Codex, Grok Build and OpenCode acquires the shared per-file lock.
- [ ] A poisoned lock is recovered and does not fail later writes.

_Related:_ live-config-apps-mcp#8

---

<a id="ccs-252"></a>

### CCS-252 — Handle inline-table model_providers entries in Codex TOML field helpers

**P3** · Fix (bug) · effort **M** · area `live-config-codex-gemini-grok` (live-config-codex-gemini-grok) · epic E2 (Live config, MCP, skills and sessions) · confidence high

**Where:** `src-tauri/src/codex_config.rs:1877-1932`, `src-tauri/src/codex_config.rs:1937-1980`, `src-tauri/src/codex_config.rs:1280-1391`, `src-tauri/src/codex_config.rs:1455-1470`, `src-tauri/src/codex_config.rs:1483-1500`, `src-tauri/src/services/proxy/live_io.rs:8-32`, `src-tauri/src/services/proxy/restore.rs:560-562`

**Problem.** Take a provider config of `[model_providers]` with `custom = { name = "relay", base_url = "https://relay.example/v1", wire_api = "responses" }`. Under takeover, cc-switch adds a top-level `base_url = "http://127.0.0.1:<port>"`, which Codex doesn't use as the provider endpoint. Codex keeps sending traffic straight to the relay, so failover, usage logging and request transforms are bypassed while the UI shows takeover as active. The bearer-token set, extract and remove helpers behave the same way: they fall back to top level or do nothing for inline tables.

**Evidence.**

> update_codex_toml_field still follows standard tables only: `if let Some(provider_table) = model_providers[&provider_key].as_table_mut() {` (codex_config.rs:1903), otherwise it falls back to the top level with `doc[field] = toml_edit::value(trimmed);` (1918). remove_codex_toml_base_url_if and the set, extract and remove experimental_bearer_token helpers use `.as_table()`/`.as_table_mut()` the same way (1294-1296, 1337-1341, 1367-1369, 1951-1955). Takeover still calls `update_codex_toml_field(toml_str, "base_url", proxy_url)` (live_io.rs:18).

**Proposal.** Add one accessor, for example active_provider_table_mut(doc) -> Option<&mut dyn toml_edit::TableLike>, that resolves model_provider through standard, dotted and inline forms. Alternatively, normalize inline model_providers entries to standard tables up front with into_table(), as apply_codex_official_proxy_route already does (1415-1454).

Use it in update_codex_toml_field, in the set, extract and remove experimental_bearer_token helpers, and in remove_codex_toml_base_url_if. When model_provider names a provider but no usable table is found, return an error instead of writing top-level keys.

**Acceptance criteria**

- [ ] update_codex_toml_field for base_url and wire_api, on both `custom = {...}` and `model_providers = { custom = {...} }`, sets model_providers.custom.* and writes no top-level base_url.
- [ ] Unit tests cover set, extract and remove of experimental_bearer_token, and remove_codex_toml_base_url_if, on inline-table configs.
- [ ] A takeover-then-release round trip on an inline-table provider routes through 127.0.0.1 while active and leaves no local base_url afterwards.

_Related:_ live-config-codex-gemini-grok#6

---

<a id="ccs-253"></a>

### CCS-253 — Hold the per-app switch lock for every live-config write, not only switch()

**P3** · Fix (reliability) · effort **M** · area `provider-domain` (provider-domain) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src-tauri/src/services/provider/mod.rs:2834`, `src-tauri/src/services/provider/mod.rs:2982-3090`, `src-tauri/src/services/provider/mod.rs:3030-3055`, `src-tauri/src/services/provider/mod.rs:3624-3670`, `src-tauri/src/services/provider/mod.rs:84-130`, `src-tauri/src/services/provider/mod.rs:3327-3336`, `src-tauri/src/services/provider/live.rs:1245-1284`, `src-tauri/src/services/proxy/hot_switch.rs:178-185`, `src-tauri/src/services/proxy/hot_switch.rs:385-392`, `src-tauri/src/commands/profile.rs:161-164`

**Problem.** set_takeover_for_app (proxy.rs:733) takes the per-app lock, backs up live and writes proxy placeholders. ProviderService::update for the current provider, set_common_config_snippet (through sync_current_provider_for_app) and reapply_current_codex_official_live decide ownership and write live without that lock. Post-import sync runs on AppState::new, whose lock manager never contends with the managed one. If one of these writes interleaves with a takeover enable that is still in progress (a narrow window that depends on user timing), the placeholders are overwritten with direct upstream settings, the client bypasses the proxy, and the backup holds the pre-edit config. Separately, and every time: update() refreshes the takeover-owned live file only for Claude and Codex, so editing the current GrokBuild provider under takeover leaves the old model settings in its live file until the next switch.

**Evidence.**

> lock_switch_for_app is still taken only in switch() (mod.rs:3327-3336: `Some(futures::executor::block_on(state.proxy_service.lock_switch_for_app(app_type.as_str())))`). update() (mod.rs:2992-3001), sync_current_provider_for_app (3643-3651), sync_current_provider_for_app_respecting_takeover (live.rs:1259-1265) and reapply_current_codex_official_live (mod.rs:99-107) still read the backup/placeholder state and then write live (write_live_with_common_config / write_live_then_commit) without the guard. update_live_backup_from_provider locks only around the backup write itself (hot_switch.rs:183). update()'s proxy-running refresh still covers only Claude and Codex (mod.rs:3030-3055), while the hot switch also handles `live_taken_over && matches!(app_type_enum, AppType::GrokBuild)` (hot_switch.rs:390-391). 15 block_on calls remain in non-test provider/mod.rs, and profile.rs:162-164 still says apply_profile must stay synchronous because switch() uses block_on.

**Proposal.** Add one entry point, e.g. ProviderService::with_live_lock(state, app, |guard| ..). It acquires proxy_service.lock_switch_for_app once, then runs the ownership check and the backup-or-write using the *_inner variants (update_live_backup_from_provider_inner). Use it in update, sync_current_provider_for_app, sync_current_provider_for_app_respecting_takeover, reapply_current_codex_official_live and import_default_config. Pass the managed &AppState into run_post_import_sync and sync_current_providers_live instead of calling AppState::new, or make SwitchLockManager process-wide. Add the GrokBuild branch to update(). Follow-up in the same helper: add async variants so async commands (deeplink.rs:46, config.rs:307) stop going through the 14 futures::executor::block_on calls, which also resolves the conflicting guidance in profile.rs:163-164.

**Acceptance criteria**

- [ ] A test that holds lock_switch_for_app("claude") on one task shows that ProviderService::update for the current Claude provider does not write live until the guard is dropped.
- [ ] No command path builds AppState::new for live sync; run_post_import_sync receives the managed AppState.
- [ ] Updating the current GrokBuild provider while takeover placeholders are present refreshes the takeover-owned live file, as hot_switch_provider_inner does.
- [ ] Every detect_takeover_in_live_config_for_app call under services/provider runs while the per-app guard is held.

_Related:_ provider-domain#6

---

<a id="ccs-254"></a>

### CCS-254 — Stop universal providers saving empty model overrides; align edit preview with backend and await save

**P3** · Fix (bug) · effort **M** · area `provider-forms-apps-list` (provider-forms-apps-list) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src/components/universal/UniversalProviderFormModal.tsx:124-136`, `src/components/universal/UniversalProviderFormModal.tsx:138-193`, `src/components/universal/UniversalProviderFormModal.tsx:196-254`, `src/components/universal/UniversalProviderFormModal.tsx:257-330`, `src/components/universal/UniversalProviderPanel.tsx:55-86`, `src-tauri/src/provider.rs:820-838`, `src-tauri/src/provider.rs:867-892`

**Problem.** Clearing a model field stores "" via updateModel. The backend then writes an empty ANTHROPIC_MODEL, Codex model, or GEMINI_MODEL, while the edit-mode preview shows a fallback value. For path-prefixed base URLs, the Codex preview shows a /v1 suffix that the backend never writes. Because the modal closes before the async save, a failed upsert discards the typed values, but that only happens on a DB error. UniversalProviderPanel.handleSave also shows saveError when only the sync step failed, even though the provider was saved.

**Evidence.**

> handleSubmit still does `onSave(provider); onClose();` (UniversalProviderFormModal.tsx:238-239) with `onSave: (provider: UniversalProvider) => void` (26), and confirmSaveAndSync closes the same way (323-328). updateModel stores `[field]: value` (131), so a cleared input is "". The backend keeps Some("") because to_claude_provider falls back only on None and nothing normalizes empty strings. Preview fallbacks still differ from Rust: `models.claude?.haikuModel || "claude-haiku-4-20250514"` (142) vs `.unwrap_or_else(|| model.clone())` (provider.rs:831), and Codex `|| "gpt-5.5"` (160) vs `"gpt-4o"` (provider.rs:875). The preview always appends /v1 (163-165), while Rust does so only when origin_only (provider.rs:882-892). handleSubmit and buildProvider still duplicate the builder. UniversalProviderPanel.handleSave shows saveError when only the post-upsert sync fails (55-86).

**Proposal.** Have onSave/onSaveAndSync return Promise<boolean>, await it with a pending state, and close only on success. In updateModel, turn an empty string into undefined by deleting the key. Generate the preview from one TS function that mirrors to_claude_provider/to_codex_provider/to_gemini_provider (or from a backend preview command), and add a parity test. Reuse buildProvider inside handleSubmit.

**Acceptance criteria**

- [ ] Test: when onSave rejects, the modal stays open with its values and an error is shown.
- [ ] Test: clearing the Codex model field saves models.codex.model as undefined, not "".
- [ ] For base URL https://gw.example/openai the preview shows base_url with no added /v1, matching to_codex_provider.
- [ ] handleSubmit and handleSaveAndSyncClick share one provider builder.

_Related:_ provider-forms-apps-list#5

---

<a id="ccs-255"></a>

### CCS-255 — Recognise commented, spaced and quoted TOML headers in Codex config setters

**P3** · Fix (bug) · effort **M** · area `provider-forms-apps-list` (provider-forms-apps-list) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src/utils/providerConfigUtils.ts:376`, `src/utils/providerConfigUtils.ts:471-503`, `src/utils/providerConfigUtils.ts:552-568`, `src/utils/providerConfigUtils.ts:636`, `src/utils/providerConfigUtils.ts:886`, `src/utils/providerConfigUtils.ts:1088-1091`, `src/utils/providerConfigUtils.ts:1109`, `src/utils/providerConfigUtils.ts:1283-1286`, `src/utils/providerConfigUtils.ts:1385-1389`, `tests/utils/providerConfigUtils.codex.test.ts`

**Problem.** Only hand-edited headers trigger this: a trailing comment on the [model_providers.<id>] line itself, spaces inside the brackets, or a quoted non-bare provider id. In the first two cases, editing the base URL (or wire_api / bearer token) appends a duplicate table, so the user gets a TOML error they did not cause. With a quoted id, the edit goes to a new unrelated table. A bearer token or provider name containing $&, $' or $1 is corrupted by the String.replace templates.

**Evidence.**

> No commits touched providerConfigUtils.ts since a0bad7a. `const TOML_SECTION_HEADER_PATTERN = /^\s*\[([^\]\r\n]+)\]\s*$/;` (376) rejects trailing comments and keeps inner whitespace. getTomlSectionRange compares exactly (`if (match[1] === sectionName)`, 484), and section names are built unquoted (`model_providers.${providerName}`, 554/567). When the header is not recognized, setCodexBaseUrl falls back to `lines.push(`[${targetSectionName}]`, replacementLine);` (1389), which creates a duplicate table. String-template replacers remain: `$1${tomlBasicString(replacementName)}$2` (1090) and `$1"${escaped}"$2` (1285).

**Proposal.** Allow optional whitespace inside the brackets and a trailing # comment, and skip [[array]] headers. Before comparing dotted keys, normalise them: split on unquoted dots and unquote each segment. When building a section name, quote the provider id if it is not a bare key. Use function replacers in String.replace. Add these cases to tests/utils/providerConfigUtils.codex.test.ts.

**Acceptance criteria**

- [ ] setCodexBaseUrl on a config whose provider header has a trailing comment updates base_url in place, and the output parses with smol-toml and contains exactly one [model_providers.custom] table.
- [ ] The same holds for [ model_providers.custom ], and for [model_providers."my.gw"] with model_provider = "my.gw".
- [ ] A bearer token or provider name containing $& round-trips unchanged.

_Related:_ provider-forms-apps-list#8

---

<a id="ccs-256"></a>

### CCS-256 — Validate Hermes/OpenClaw model IDs and key expanded rows by stable id

**P3** · Fix (bug) · effort **M** · area `provider-forms-apps-list` (provider-forms-apps-list) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src/components/providers/forms/OpenClawFormFields.tsx:91`, `src/components/providers/forms/OpenClawFormFields.tsx:162-172`, `src/components/providers/forms/OpenClawFormFields.tsx:187-203`, `src/components/providers/forms/HermesFormFields.tsx:160`, `src/components/providers/forms/HermesFormFields.tsx:252-262`, `src-tauri/src/openclaw_config.rs:119-124`, `src-tauri/src/hermes_config.rs:473-489`

**Problem.** Duplicate Hermes ids are merged (last wins) and blank ones dropped on write, with no warning; OpenClaw writes duplicate ids as-is. After a row is deleted, the expanded advanced panel moves to a different model. Clearing an OpenClaw price leaves a cost object without input or output, which fails the typed OpenClawModelCost parse. The live write falls back to raw JSON, but import from live then skips that provider.

**Evidence.**

> OpenClaw cost edits still build partial objects: `const currentCost = newModels[index].cost || { input: 0, output: 0 }; ... [costField]: isNaN(numValue) ? undefined : numValue` (OpenClawFormFields.tsx:194-199), against Rust `pub input: f64, pub output: f64` (openclaw_config.rs:119-121). expandedModels is still `Record<number, boolean>`, and removal does `delete updated[index]` in both forms (OpenClaw 91/170, Hermes 160/259). Neither form validates blank or duplicate model ids. Hermes models_array_to_dict drops empty ids, and `map.insert(id, ...)` overwrites duplicates (hermes_config.rs:479-486). There are still no HermesFormFields or OpenClawFormFields component tests.

**Proposal.** Add a shared validateModelRows helper (trimmed id must be non-empty and unique) and run it on submit, with inline errors. In OpenClaw, remove cost when both input and output are cleared, and treat a single cleared price as 0 or block submit, so the object always deserializes. Key expandedModels by the ids already kept in modelKeysRef instead of by array index. Add component tests for HermesFormFields and OpenClawFormFields.

**Acceptance criteria**

- [ ] Submitting Hermes or OpenClaw with a blank or duplicated model id shows an error and does not call onSubmit.
- [ ] Setting only the output price never produces {input: 0}, and clearing both prices removes cost.
- [ ] Deleting row 0 while row 1 is expanded keeps that same model expanded.
- [ ] Component test files are added for HermesFormFields and OpenClawFormFields; none exist today.

_Related:_ provider-forms-apps-list#9

---

<a id="ccs-257"></a>

### CCS-257 — Batch skill updates per repo and keep update backups from evicting uninstall backups

**P3** · Fix (bug) · effort **M** · area `skills-prompts-sessions` (skills-prompts-sessions) · epic E2 (Live config, MCP, skills and sessions) · confidence high

**Where:** `src/components/skills/UnifiedSkillsPanel.tsx:278-298`, `src-tauri/src/services/skill.rs:1169-1207`, `src-tauri/src/services/skill.rs:1255-1271`, `src-tauri/src/services/skill.rs:328-336`, `src-tauri/src/services/skill.rs:2754-2778`, `src-tauri/src/services/skill.rs:2857-2871`, `src-tauri/src/services/skill.rs:1699-1711`

**Problem.** Updating 15 skills from anthropics/skills downloads the same archive 16 times (one check plus 15 updates), which is slow and risks rate limiting. Updating 20 or more skills deletes every older uninstall backup. The user can then no longer restore skills they removed earlier, and the update backups that pushed them out cannot be restored while the skill is installed.

**Evidence.**

> Update All still runs one mutation per skill: `for (const update of skillUpdates) {` ... `await updateSkillMutation.mutateAsync(update.id);` (UnifiedSkillsPanel.tsx:282-284). Each update_skill downloads the repo again (`self.download_repo(&repo),` skill.rs:1198). apply_update backs up with `Self::create_uninstall_backup(skill)` (1266) into the single pool. SkillBackupMetadata has only skill, backup_created_at and source_path (330-334), and `const SKILL_BACKUP_RETAIN_COUNT: usize = 20;` (336) is pruned by mtime across all backups (2754-2778). Restore still refuses installed skills: 'Skill already exists, please uninstall the current one first' (1707-1709).

**Proposal.** Add update_skills(ids), which groups the ids by (owner, repo, branch), downloads once per group, and applies the updates. Alternatively, cache extracted archives keyed by repo and branch for a few minutes.

Add kind: uninstall|update to SkillBackupMetadata, with old backups defaulting to uninstall, and apply retention per kind or per skill. Either allow restoring an update backup over the installed skill, or leave update backups out of the uninstall-restore list. Switch the frontend's Update All to the batch command.

**Acceptance criteria**

- [ ] Updating five skills from the same repo performs one download (test with a mocked downloader or a counter).
- [ ] After 25 consecutive skill updates, every pre-existing uninstall backup is still listed.
- [ ] Every backup's meta.json records its kind, and retention is applied per kind.

_Related:_ skills-prompts-sessions#12

---

<a id="ccs-258"></a>

### CCS-258 — Discover Codex state_N.sqlite instead of hardcoding state_5 for migration and titles

**P3** · Improve (reliability) · effort **S** · area `live-config-codex-gemini-grok` (live-config-codex-gemini-grok) · epic E2 (Live config, MCP, skills and sessions) · confidence high

**Where:** `src-tauri/src/codex_state_db.rs:15-38`, `src-tauri/src/codex_history_migration.rs:1497-1533`, `src-tauri/src/codex_history_migration.rs:782-800`, `src-tauri/src/codex_history_migration.rs:396-436`, `src-tauri/src/session_manager/providers/codex.rs:75-79`

**Problem.** Once Codex ships a state_6.sqlite, any cc-switch build that still has the old constant marks the bucket migrations complete without touching threads.model_provider. Because the marker is one-time, a later fixed release won't retry. Restore finds no rows, and titles stored only in the state DB disappear from the session manager until a new cc-switch release.

**Evidence.**

> The filename is still hardcoded: `pub(crate) const CODEX_STATE_DB_FILENAME: &str = "state_5.sqlite";` (codex_state_db.rs:18), and codex_state_db_paths only joins that name (28-38). A missing DB, or one without threads.model_provider, counts as success: `if !db_path.exists() || source_provider_ids.is_empty() { return Ok(0); }` (codex_history_migration.rs:1520-1522; the same at 788 and 1529-1532). The completion marker is withheld only for failed or deferred items (418-431).

**Proposal.** In codex_state_db_paths, scan each candidate directory for state_<n>.sqlite and use the highest n whose threads table has a model_provider column, falling back to state_5. Log when the version found differs from the known one. When a state DB exists but no supported schema is found, return a schema_unknown outcome and don't write the completion marker.

**Acceptance criteria**

- [ ] With only state_6.sqlite present in a temp dir, codex_state_db_paths returns it.
- [ ] With both state_5 and state_6 present, the highest version with the expected schema is used.
- [ ] A DB without threads.model_provider leaves the migration marker unwritten and reports schema_unknown.

_Related:_ live-config-codex-gemini-grok#10

---

<a id="ccs-259"></a>

### CCS-259 — launch_terminal_running (Hermes dashboard) still writes a predictable 0755 script to shared /tmp, missed by CCS-024's hardening

**P3** · Improve (security) · effort **S** · area `security` (security) · epic E6 (Security and integrations) · confidence high

**Where:** `src-tauri/src/commands/misc.rs:3784`, `src-tauri/src/commands/misc.rs:3806`, `src-tauri/src/commands/misc.rs:3841`, `src-tauri/src/commands/misc.rs:3910`, `src-tauri/src/commands/misc.rs:2972`, `src-tauri/src/commands/misc.rs:3004`, `src-tauri/src/commands/hermes.rs:131`, `src-tauri/src/session_manager/terminal/mod.rs:37`

**Problem.** On a multi-user host another user can pre-create or symlink the predictable path. fs::write follows symlinks, so the script that runs can be swapped or a victim file overwritten.

**Evidence.**

> launch_terminal_running still builds a fixed name in the system temp dir: `let file = temp_dir.join(format!("cc_switch_{}_{}.sh", label, pid));` (misc.rs:3784). It then does `std::fs::write(&script_file, &script_content)` plus `from_mode(0o755)` (3806/3808 on macOS, 3841/3843 on Linux), and on Windows writes a .bat (3910). The CCS-024 helpers sit right beside it and are unused here: provider_launch_dir() (2972, a 0700 run dir) and create_launch_file() (3004, random name, create_new). The scope has grown: besides the Hermes dashboard (hermes.rs:131, label "hermes_dashboard"), CCS-148 routed session resume through it (session_manager/terminal/mod.rs:37, label "session_resume").

**Proposal.** Reuse provider_launch_dir() plus create_launch_file (O_EXCL, random suffix, 0700) for launch_terminal_running.

**Acceptance criteria**

- [ ] launch_terminal_running scripts are created under <app_config_dir>/run with 0700 and a random name; an existing symlink at the target is not followed.

_Related:_ new#11

---

<a id="ccs-260"></a>

### CCS-260 — Codex history migration status is in-memory only, so 'incomplete' warnings are lost across restarts

**P3** · Improve (ux) · effort **S** · area `live-config-codex-gemini-grok` (live-config-codex-gemini-grok) · epic E2 (Live config, MCP, skills and sessions) · confidence high

**Where:** `src-tauri/src/codex_history_migration.rs:179`, `src-tauri/src/codex_history_migration.rs:204`, `src-tauri/src/codex_history_migration.rs:212`, `src-tauri/src/bootstrap/background.rs:12`, `src/components/settings/CodexAuthSettings.tsx:30`, `src/components/settings/CodexAuthSettings.tsx:132`

**Problem.** The 'migration incomplete: N pending, M failed' notice only covers runs since app start. Persistent failures look resolved after a restart until the background run finishes again.

**Evidence.**

> The status still lives only in a process static, `static LAST_MIGRATION_STATUS: std::sync::Mutex<[(usize, MigrationFailures); 3]> =` (codex_history_migration.rs:179). It is written by record_migration_status (204-210) and read by codex_history_migration_status (212). After a restart it stays at the empty default until the background migrations in spawn_codex_history_migrations finish (bootstrap/background.rs:12-95, spawn_blocking). An incomplete run writes no completion marker, so the next startup re-runs and records the status again (272, 332, 419, 426). The settings page fetches the status once on mount (`settingsApi.getCodexHistoryMigrationStatus()...` in a `useEffect(..., [])`, CodexAuthSettings.tsx:30-41) and never refetches, so opening it early hides the notice (132-141).

**Proposal.** Persist the last status (counts plus a timestamp) in local_migrations or a settings row, and read it at startup.

**Acceptance criteria**

- [ ] After a restart with pending files, the status command reports the previous counts before the new run completes.

_Related:_ new#21

---

## M12 · UI reliability, accessibility and i18n

<a id="ccs-261"></a>

### CCS-261 — Install/update path has no subprocess timeouts (CCS-165 gap) and holds the global TOOL_LIFECYCLE_LOCK while it waits

**P2** · Fix (reliability) · effort **S** · area `app-shell-commands` (app-shell-commands) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src-tauri/src/commands/misc.rs:21-23`, `src-tauri/src/commands/misc.rs:326-336`, `src-tauri/src/commands/misc.rs:341`, `src-tauri/src/commands/misc.rs:362-366`, `src-tauri/src/commands/misc.rs:380-384`, `src-tauri/src/commands/misc.rs:793-800`, `src-tauri/src/commands/misc.rs:2027-2046`, `src-tauri/src/commands/misc.rs:2106-2111`, `src-tauri/src/commands/misc.rs:2739-2767`

**Problem.** A hung `--version` (the case CCS-165 addressed), a slow .zshrc, or an installer waiting on input or the network makes Update spin forever. The global lock stays held for the whole run, so every later install or update in that session waits behind it until the app restarts, and the hung processes are never killed.

**Evidence.**

> CCS-165 gave version probes a deadline: VERSION_PROBE_TIMEOUT, documented as "a CLI that waits on the network or on input (or a slow interactive shell rc) is killed after this" (misc.rs:21-23), enforced through output_with_timeout. The install/update path still calls plain `.output()`:
> - resolve_path_default runs an interactive login shell: `Command::new(shell).arg(flag).arg(format!("command -v {tool}")).output()` (2034-2037).
> - enumerate_tool_installations (POSIX branch) runs `Command::new(&tool_path).arg("--version").env("PATH", &new_path).output()` for each install (2108-2111).
> - The lifecycle script itself runs through `bash -c` or `cmd /C` with `.output()` (362-366, 380-384).
> build_tool_action_line calls enumerate_tool_installations (798) after `let _guard = TOOL_LIFECYCLE_LOCK.lock()` (329-331). probe_tool_installations, which runs before every update confirmation, also calls it (2751).

**Proposal.** Route these calls through output_with_timeout. Use VERSION_PROBE_TIMEOUT for resolve_path_default and enumerate_tool_installations. Give run_tool_lifecycle_silently a long but finite deadline (for example 15 minutes) on both platforms, killing the whole process group. Return a distinct 'timed out after N min' error so the toast explains what happened.

**Acceptance criteria**

- [ ] Unit test: enumerate_tool_installations reports a fake tool whose --version sleeps 60 s as not runnable within about 10 s.
- [ ] Unit test: a lifecycle script that sleeps past the deadline returns a timeout error, and its process group is gone afterwards.
- [ ] After a timed-out run, the next run_tool_lifecycle_action starts immediately because the lock has been released.

_Related:_ eb#4

---

<a id="ccs-262"></a>

### CCS-262 — Tray usage-label update holds TRAY_SECTION_SUBMENUS across main-thread round trips; a menu rebuild on the main thread can freeze the app

**P2** · Fix (race) · effort **S** · area `app-shell-commands` (app-shell-commands) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src-tauri/src/tray.rs:871-901`, `src-tauri/src/tray.rs:858-863`, `src-tauri/src/tray.rs:1019-1031`, `src-tauri/src/tray.rs:356-375`, `src-tauri/src/tray.rs:972-991`, `src-tauri/src/lightweight.rs:28`, `src-tauri/src/lightweight.rs:53`, `src-tauri/src/lightweight.rs:93`, `src-tauri/src/commands/profile.rs:164-191`

**Problem.** If the main thread starts a menu rebuild while the label updater holds the mutex and waits for its set_text task, the main thread blocks on the mutex and can never run that task. The window, tray and menus freeze until the process is killed. The updater runs after every successful usage query, including the refresh started by clicking the tray icon, which is exactly when the user is picking a tray item.

**Evidence.**

> schedule_tray_refresh runs update_tray_usage_labels on a blocking thread (`tauri::async_runtime::spawn_blocking(move || { ... update_tray_usage_labels(&app); })`, tray.rs:1025-1030). That function holds the mutex for the whole loop: `let handles = match TRAY_SECTION_SUBMENUS.lock() { ... }; for section in TRAY_SECTIONS.iter() { ... if let Err(e) = submenu.set_text(&new_label) {` (875-898). In Tauri 2.10.3, Submenu::set_text is `run_item_main_thread!(self, |self_: Self| (*self_.0).as_ref().set_text(text))` (menu/submenu.rs:380-383). Off the main thread, that macro posts a task to the main thread and blocks on `rx.recv()` (menu/mod.rs:25-38). create_tray_menu takes the same mutex: `*TRAY_SECTION_SUBMENUS.lock().unwrap_or_else(|p| p.into_inner()) = section_handles;` (861-863). It runs on the main thread from tray menu handlers: the lightweight-mode toggle and 'show main' while in lightweight mode (tray.rs:972-991, which call lightweight.rs:28/53/93 → refresh_tray_menu), and the 'no project' item (tray.rs:373). It also runs from the synchronous apply_profile command, since non-async commands execute on the main thread (commands/profile.rs:164-191 → emit_profile_apply_events → refresh_tray_menu).

**Proposal.** Clone the Submenu handles out of the mutex (Submenu is Clone) and drop the guard before calling set_text. Check other places for guards held across Tauri menu or window calls. Optionally run the whole label update through app.run_on_main_thread so it never competes with rebuilds on the main thread.

**Acceptance criteria**

- [ ] update_tray_usage_labels holds no lock while it calls set_text.
- [ ] Stress test in a debug build: toggling lightweight mode from the tray repeatedly while usage label updates fire every 50 ms never hangs.
- [ ] Soft label updates still leave an open macOS menu open.

_Related:_ eb#6

---

<a id="ccs-263"></a>

### CCS-263 — Workspace file editor can save the previously opened file's text into a different file

**P2** · Fix (data-loss) · effort **S** · area `feature-panels-ui` (feature-panels-ui) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/workspace/WorkspaceFileEditor.tsx:22`, `src/components/workspace/WorkspaceFileEditor.tsx:27-41`, `src/components/workspace/WorkspaceFileEditor.tsx:43-54`, `src/components/workspace/WorkspaceFileEditor.tsx:62`, `src/components/workspace/WorkspaceFilesPanel.tsx:151-155`, `src-tauri/src/commands/workspace.rs:310`

**Problem.** Open AGENTS.md, then SOUL.md (or any two workspace files). If the second read fails or the first resolves late, the editor shows the first file's content under the second file's name. Pressing Save overwrites the second file with it. These files hold the agent's persona and memory, so the user loses them without noticing.

**Evidence.**

> WorkspaceFilesPanel keeps one editor instance mounted for all nine files (`filename={editingFile ?? ""}` / `isOpen={!!editingFile}`, WorkspaceFilesPanel.tsx:151-155), so `content` carries over between opens. The load effect never resets it and has no stale-response guard: `workspaceApi.readFile(filename).then((data) => { setContent(data ?? ""); }).catch((err) => { ...; toast.error(t("workspace.loadFailed")); }).finally(() => setLoading(false));` (27-41). After a failed read (read_workspace_file uses read_to_string, so a non-UTF-8 file or a permission error rejects), the editor shows file A's text under file B's title. Save stays enabled (`disabled={saving || loading}`, 62) and writes `workspaceApi.writeFile(filename, content)` (46). A slow read of A that resolves after the user has reopened B also lands in B.

**Proposal.** On every filename/isOpen change, reset `content` and track a `loadError`. Ignore responses for a file that is no longer open (cancelled flag in the effect cleanup, or a request id). If the read fails, render an error state with Retry and keep Save disabled until a read succeeds. Also key the editor by filename in WorkspaceFilesPanel so no state carries over.

**Acceptance criteria**

- [ ] Opening file B after file A never shows A's content, including when B's read rejects or A's read resolves after B was opened.
- [ ] When a read fails, the editor shows an error with Retry and Save is disabled; no write_workspace_file call can happen for that file until a read succeeds.
- [ ] A test with deferred readFile mocks (open A, close, open B, resolve A then B) shows B's content only.

_Related:_ ef#1

---

<a id="ccs-264"></a>

### CCS-264 — useProvidersQuery turns IPC failures into an empty provider list, so the main screen shows the empty/import state (and flickers while the proxy polls)

**P2** · Fix (bug) · effort **S** · area `frontend-shell-data` (frontend-shell-data) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/lib/query/queries.ts:66-100`, `src/App.tsx:96`, `src/components/providers/ProviderList.tsx:365-373`, `src/components/providers/ProviderEmptyState.tsx:26-37`

**Problem.** A transient database or IPC error (for example a locked DB during heavy proxy logging) replaces the whole provider list with the empty state and its Import button, and clears the 'current' marker until the next successful poll. Users think their providers were deleted.

**Evidence.**

> The queryFn swallows both calls: `try { providers = await providersApi.getAll(appId); } catch (error) { console.error("获取供应商列表失败:", error); } try { currentProviderId = await providersApi.getCurrent(appId); } catch (error) { console.error("获取当前供应商失败:", error); } return { providers: sortProviders(providers), currentProviderId };` (79-98). The query therefore succeeds with `{}`. Neither `placeholderData: keepPreviousData` nor React Query's keep-data-on-error comes into play, and App reads only `{ data, isLoading, refetch }` (App.tsx:96). While the proxy runs, `refetchInterval: isProxyRunning ? 10000 : false` (78) polls every 10 s. ProviderList then renders `if (sortedProviders.length === 0) { return (<ProviderEmptyState ... onImport={() => importMutation.mutate()} />); }` (365-373).

**Proposal.** Let getAll errors propagate (throw) so React Query keeps the last good data and sets isError. Handle a getCurrent failure separately by keeping the previous id. In ProvidersView, when isError and there is no data, show an inline error banner with Retry instead of ProviderEmptyState.

**Acceptance criteria**

- [ ] When get_providers rejects after a successful load, the previous list stays visible and an error indicator with Retry appears.
- [ ] When it rejects on the first load, an error state is shown, not the empty/import state.
- [ ] A test with a rejecting providersApi.getAll mock covers both cases.

_Related:_ ef#17

---

<a id="ccs-265"></a>

### CCS-265 — Daily memory: 'Today' can overwrite an existing note, and late reads or searches land in the wrong view

**P2** · Fix (data-loss) · effort **S** · area `feature-panels-ui` (feature-panels-ui) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/workspace/DailyMemoryPanel.tsx:209-221`, `src/components/workspace/DailyMemoryPanel.tsx:170-187`, `src/components/workspace/DailyMemoryPanel.tsx:362-370`, `src/components/workspace/DailyMemoryPanel.tsx:190-206`, `src/components/workspace/DailyMemoryPanel.tsx:82-101`, `src-tauri/src/commands/workspace.rs:138-150`

**Problem.** If OpenClaw writes today's note after the panel loaded its list (or the list failed or is still loading), clicking Today opens an empty editor, and Save replaces the agent-written note. A slow read of note A that resolves after the user has opened note B puts A's text in B's editor, and Save then writes it into B. When searches overlap, results from an older query can be shown and the spinner can stop early.

**Evidence.**

> handleCreateToday trusts the in-memory list: `const existing = files.find((f) => f.filename === filename); if (existing) { await openFile(filename); return; } setEditingFile(filename); setContent("");` (209-221). `files` loads once per open (183-187). If listDailyMemoryFiles fails it keeps its old value (175-177 only toast). The Today button (362-370) stays enabled while `loadingList` is true. write_daily_memory_file overwrites unconditionally (`write_text_file(&path, &content)`, workspace.rs:138-150). openFile has no request guard (`setEditingFile(filename); ... const data = await workspaceApi.readDailyMemoryFile(filename); setContent(data ?? "")`, 190-206). executeSearch sets results and `searching` from whichever request finishes last (82-101).

**Proposal.** In handleCreateToday, always call readDailyMemoryFile(today) (it returns null when the file is missing) instead of trusting `files`. Disable Today while the list loads. Give openFile and executeSearch a request id/ref, drop stale responses, and clear content when switching files. Optionally add a create-only backend path that fails if the file exists.

**Acceptance criteria**

- [ ] With today's file on disk but missing from the cached list, Today opens the existing content, never an empty buffer.
- [ ] Today is disabled while the list is loading.
- [ ] Opening note A and then quickly note B never shows A's content in B's editor (deferred-promise test).
- [ ] When two searches overlap, only the latest query's results are shown, and `searching` stays true until that query finishes.

_Related:_ ef#2

---

<a id="ccs-266"></a>

### CCS-266 — Hermes memory: switching between the Agent and User tabs discards unsaved edits

**P2** · Fix (data-loss) · effort **S** · area `feature-panels-ui` (feature-panels-ui) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/hermes/HermesMemoryPanel.tsx:33-47`, `src/components/hermes/HermesMemoryPanel.tsx:164-173`, `src/components/ui/tabs.tsx:37-50`

**Problem.** A user edits MEMORY.md, switches to the User tab to compare or copy something, and comes back to find the edit gone, with no warning. The two tabs are meant to be used together, so this is easy to hit.

**Evidence.**

> Each tab keeps its draft in local state: `const [content, setContent] = useState(""); const [loaded, setLoaded] = useState(false);`. It hydrates once from the query (36-47). The panes render as `<TabsContent value="memory" ...><MemoryTabPane kind="memory" .../></TabsContent>` and `<TabsContent value="user" ...>` (164-173), and the tabs wrapper never sets forceMount, so Radix unmounts the inactive pane. Switching back remounts MemoryTabPane, which hydrates again from the last saved query data.

**Proposal.** Lift both drafts into HermesMemoryPanel (or use forceMount with data-[state=inactive]:hidden) so they survive tab switches. Mark a tab trigger that has unsaved changes. Ask before leaving the view while a draft is unsaved (see ef#4).

**Acceptance criteria**

- [ ] Typing in the Agent tab, switching to User and back keeps the typed text.
- [ ] A tab with unsaved changes shows a dirty indicator.
- [ ] Saving one tab does not reset the other tab's draft.
- [ ] A component test covers a tab switch with an unsaved draft.

_Related:_ ef#3

---

<a id="ccs-267"></a>

### CCS-267 — Cmd/Ctrl+, switches to Settings underneath open panels and dialogs, unmounting unsaved provider and prompt forms

**P2** · Fix (data-loss) · effort **S** · area `app-shell-commands` (app-shell-commands) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/hooks/useAppNavigation.ts:135-141`, `src/hooks/useAppNavigation.ts:143-146`, `src/components/app/AppViewContent.tsx:137-138`, `src/App.tsx:199-210`, `src/components/app/ProvidersView.tsx:369-380`, `tests/hooks/useAppNavigation.test.tsx:110-150`

**Problem.** Pressing Cmd+, while adding or editing a provider (say, to check a proxy setting) throws away the half-filled form, pasted API keys and model mappings included. CCS-182's discard guard does not help because nothing is closed; the tree is unmounted. The same happens to PromptFormPanel and the workspace editors.

**Evidence.**

> The shortcut runs before any overlay check: `if (event.key === "," && (event.metaKey || event.ctrlKey)) { event.preventDefault(); openSettings(); return; }` (135-141). Only the Escape branch below checks `if (document.body.style.overflow === "hidden") return;` (146). FullScreenPanel sets that inline style; Radix modal dialogs mark `body[data-scroll-locked]` instead. Switching to Settings replaces `providersView` (AppViewContent `default: return providersView;`). AddProviderDialog and EditProviderDialog live inside ProvidersView (369-380), so their form state is unmounted. `isAddOpen` lives in App, so going back reopens a blank Add form. The tests cover Escape with an open modal (142-150) but not the shortcut.

**Proposal.** Ignore Cmd/Ctrl+, while an overlay is open (FullScreenPanel stack not empty or body overflow locked, or `document.body.hasAttribute("data-scroll-locked")` for Radix dialogs), or route it through the same discard guard. Add a test like the Escape one.

**Acceptance criteria**

- [ ] With a FullScreenPanel open (Add/Edit provider, prompt form), Cmd/Ctrl+, does nothing or asks to discard, and the form keeps its values.
- [ ] With a Radix dialog open, Cmd/Ctrl+, does not change the view.
- [ ] With no overlay open, Cmd/Ctrl+, still opens Settings on the General tab (the existing test passes).
- [ ] A new test in tests/hooks/useAppNavigation.test.tsx covers the overlay case.

_Related:_ ef#5

---

<a id="ccs-268"></a>

### CCS-268 — Tool install/update runs in a non-login bash with the GUI PATH: bare `npm` installs fail and anchored npm commands cannot find `node`

**P2** · Fix (bug) · effort **M** · area `app-shell-commands` (app-shell-commands) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src-tauri/src/commands/misc.rs:357-368`, `src-tauri/src/commands/misc.rs:634-644`, `src-tauri/src/commands/misc.rs:2672-2675`, `src-tauri/src/commands/misc.rs:2420-2450`, `src-tauri/src/commands/misc.rs:2459-2466`, `src-tauri/src/commands/misc.rs:1884-1919`

**Problem.** When the app is opened from Finder/Dock on macOS (PATH=/usr/bin:/bin:/usr/sbin:/sbin), or from a Linux desktop session without nvm in PATH, Install fails for Codex, Gemini CLI, Grok and OpenClaw with 'npm: command not found' (exit 127). Update fails for nvm/fnm/mise/Homebrew-node installs with 'env: node: No such file or directory', although the About page has just detected those tools. The same buttons work when CC Switch is started from a terminal, so the failure looks random.

**Evidence.**

> run_tool_lifecycle_silently runs `Command::new("bash").arg("-c").arg(command_line).output()` (misc.rs:362-366) and inherits the app's own PATH. Nothing in the backend fixes PATH for GUI launches (no fix-path crate, no login-shell PATH import). The code documents the problem itself: "GUI App 启动的进程 PATH 由 launchd / Windows Service / systemd 给,通常**不含** `~/.local/bin` / `/opt/homebrew/bin` / `~/.volta/bin` ... 裸 `claude update` / `brew upgrade ...` 在 GUI 进程里大概率 `command not found`" (2459-2466). Installs still use bare npm: `"codex" => Some("npm i -g @openai/codex@latest")`, and likewise for gemini, grok and openclaw (634-644), via install_command_for (2672-2675); bare npm is also the `|| npm i -g` fallback for claude and opencode. Anchored updates call the sibling npm by absolute path (`let npm = sibling_bin(bin_path, "npm")?;` then `"{} i -g {pkg}@latest"`, 2449-2450). npm, and npm-installed CLIs run as `<abs>/claude update`, are `#!/usr/bin/env node` scripts, so they still need `node` on PATH. The version probe avoids this by prepending the tool's directory: `let new_path = format!("{}:{}", path.display(), current_path);` ... `.env("PATH", &new_path)` (1903-1918).

**Proposal.** Build the child environment explicitly in run_tool_lifecycle_silently. Prepend to PATH the anchored install's bin directory (the directory of inst.path, which holds node for nvm/fnm/mise/Homebrew) and the directories from build_tool_search_paths(tool). Alternatively, import the login-shell PATH once (`$SHELL -lic 'printf %s "$PATH"'` via output_with_timeout) and cache it. For installs with no anchor, resolve npm through the same search paths and call it by absolute path. Share one PATH helper between the version probe and the lifecycle runner.

**Acceptance criteria**

- [ ] Unit test: the lifecycle command for an nvm-anchored update runs with the nvm bin directory first in PATH.
- [ ] Unit test: with PATH=/usr/bin:/bin and a fake npm in a search-path directory, install finds npm (by absolute path or through the extended PATH).
- [ ] Manual: on macOS, start the .app from Finder with node only under ~/.nvm; Install Codex and Update for an npm-installed Claude both succeed.

_Related:_ eb#3

---

<a id="ccs-269"></a>

### CCS-269 — Tray menu drops '&' from provider, project and plan names because muda treats it as a mnemonic marker

**P3** · Fix (bug) · effort **S** · area `app-shell-commands` (app-shell-commands) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src-tauri/src/tray.rs:705`, `src-tauri/src/tray.rs:726-735`, `src-tauri/src/tray.rs:798-801`, `src-tauri/src/tray.rs:897`

**Problem.** A provider named 'R&D Relay' or 'AT&T' shows as 'RD Relay' or 'ATT' on macOS, and with an underlined letter on Windows and Linux. Names that differ only by '&' look identical in the tray.

**Evidence.**

> User-controlled names go into labels unescaped: `format!("{} · {}{}", section.header_label, p.name, suffix)` (tray.rs:705; same in the soft update at 897), `provider.name.clone()` passed to CheckMenuItem::with_id (726-735), and `&profile.name` (798-801). muda 0.17.1 (the version in Cargo.lock) strips a single '&' on macOS (`strip_mnemonic`: `.replace("&&", "[~~]").replace('&', "").replace("[~~]", "&")`, platform_impl/macos/util.rs:10-16) and turns it into a GTK mnemonic underscore on Linux (`to_gtk_mnemonic`, platform_impl/gtk/accelerator.rs:10-17). Windows menus treat '&' as the accelerator prefix.

**Proposal.** Add a menu_label helper that replaces '&' with "&&", and use it for every user-controlled string placed in tray labels: provider names, project names, and parts of the usage suffix such as plan or tier names.

**Acceptance criteria**

- [ ] Unit test: menu_label("R&D") == "R&&D".
- [ ] Manual: a provider named 'R&D' shows as 'R&D' in the tray on macOS and Windows.

_Related:_ eb#10

---

<a id="ccs-270"></a>

### CCS-270 — Tray project switches fail silently: errors and warnings are only logged, and 'no project' reports success even when clearing failed

**P3** · Fix (ux) · effort **S** · area `app-shell-commands` (app-shell-commands) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src-tauri/src/tray.rs:390-430`, `src-tauri/src/tray.rs:356-375`, `src-tauri/src/tray.rs:467-489`, `src/hooks/useAppEventBridges.ts:112-130`

**Problem.** ProfileService::apply is best-effort. It returns warnings for skipped providers, failed switches, MCP and skill toggles and prompt errors. From the tray the user gets no feedback, so a half-applied project looks fully applied.

**Evidence.**

> Provider and Auto clicks report failures through finish_tray_action, which calls `app.emit(EVENT_TRAY_ACTION_FAILED, payload)` (tray.rs:470-489, CCS-164); the frontend shows a toast (useAppEventBridges.ts:112-130). Project clicks do not: `Ok((warnings, should_stop_proxy)) => { for warning in &warnings { log::warn!(...) }` and `Err(e) => { log::error!("应用项目 {profile_id} 失败: {e}"); refresh_tray_menu(&app_handle); }` (396-429). The 'no project' item only logs a failed `set_current_profile_id(scope.as_str(), None)` and still emits `profile-applied` with `profileId: null` (361-372).

**Proposal.** Report tray project results the same way as provider clicks. On Err, emit tray-action-failed with the scope and the error. For non-empty warnings, emit a warning event (or the same event with a severity field) that the frontend shows as a toast. For 'no project', emit profile-applied only when the clear succeeded.

**Acceptance criteria**

- [ ] A tray project apply that returns warnings shows a toast that lists them.
- [ ] A failed tray project apply shows the tray-action-failed toast.
- [ ] Clearing the current project from the tray emits profile-applied only on success.

_Related:_ eb#11

---

<a id="ccs-271"></a>

### CCS-271 — Linux terminal launches never reap the spawned terminal process, leaving a zombie per launch

**P3** · Fix (reliability) · effort **S** · area `app-shell-commands` (app-shell-commands) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src-tauri/src/commands/misc.rs:3604-3613`, `src-tauri/src/commands/misc.rs:3886-3895`, `src-tauri/src/terminal_launcher.rs:63-64`

**Problem.** Launchers such as gnome-terminal, konsole and xfce4-terminal hand the window to a server process and exit right away, so every provider-terminal or session-resume click leaves a <defunct> process until CC Switch exits. Long-running sessions build up zombies that show in ps and top.

**Evidence.**

> `let result = Command::new(terminal).args(&args).arg("sh").arg(script_file.to_string_lossy().as_ref()).spawn(); match result { Ok(_) => return Ok(()), ...` (misc.rs:3605-3612). launch_terminal_running's Linux branch, which session resume also uses through terminal_launcher::launch_in_terminal (terminal_launcher.rs:63-64), does the same (misc.rs:3887-3893). The Child is dropped without wait(). Rust does not reap dropped children, and nothing in src-tauri/src installs a SIGCHLD handler or calls waitpid.

**Proposal.** Keep the Child and reap it on a background thread (`std::thread::spawn(move || { let _ = child.wait(); })`), through a small spawn_detached helper used by every launcher.

**Acceptance criteria**

- [ ] Unit test (linux): after launching through a fake terminal script that exits immediately, waitpid(-1, WNOHANG) finds no unreaped child after a short wait.
- [ ] Every Linux launch path uses the shared helper.

_Related:_ eb#19

---

<a id="ccs-272"></a>

### CCS-272 — Japanese token totals use the Simplified Chinese unit 亿

**P3** · Fix (i18n) · effort **S** · area `settings-proxy-usage-ui` (settings-proxy-usage-ui) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/usage/format.ts:63-85`, `tests/components/usageFormat.test.ts:5-9`

**Problem.** Japanese users see '1.23 亿' on the usage hero and the per-app cards, a character Japanese doesn't use.

**Evidence.**

> formatTokensShort sends Japanese down the Simplified Chinese branch: `if (normalizedLang.startsWith("zh") || normalizedLang.startsWith("ja")) { if (value >= 1e8) return `${(value / 1e8).toFixed(2)} 亿`; if (value >= 1e4) return `${(value / 1e4).toFixed(decimals)} 万`; return value.toLocaleString(); }` (76-80). Japanese writes 1e8 as 億; 亿 is a Simplified Chinese form. Only zh-TW is tested (usageFormat.test.ts:5-9).

**Proposal.** Give ja its own branch (億/万, `toLocaleString("ja-JP")`), pass the zh locale explicitly for zh-Hans, and add tests for ja and zh-CN.

**Acceptance criteria**

- [ ] formatTokensShort(123_456_789, "ja", 2) returns "1.23 億" and formatTokensShort(12_345, "ja") returns "1.2 万".
- [ ] zh and zh-TW output is unchanged and the existing tests pass.

_Related:_ ef#13

---

<a id="ccs-273"></a>

### CCS-273 — The Skills 'import from apps' dialog is a hand-rolled overlay with no dialog semantics, focus handling or Escape, and Escape leaves the Skills view

**P3** · Fix (a11y) · effort **S** · area `feature-panels-ui` (feature-panels-ui) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/skills/UnifiedSkillsPanel.tsx:749-892`, `src/components/skills/UnifiedSkillsPanel.tsx:807`, `src/components/skills/UnifiedSkillsPanel.tsx:820-825`, `src/hooks/useAppNavigation.ts:143-154`, `src/utils/domUtils.ts:1-11`

**Problem.** Keyboard users can tab to controls behind the overlay. Escape leaves the Skills page instead of closing the dialog. Screen readers don't announce a dialog.

**Evidence.**

> ImportSkillsDialog renders `<div className="fixed inset-0 bg-black/50 flex items-center justify-center z-50">` (807) with no role="dialog", aria-modal, focus trap or initial focus, and its checkboxes (`type="checkbox"`, 821) have no label. It doesn't lock scrolling, so useAppNavigation's guard `if (document.body.style.overflow === "hidden") return;` does not apply. Unless focus is in an input (isTextEditableTarget, domUtils.ts:1-11), Escape then runs `setCurrentView(parentView(view))`, which navigates from Skills to Providers and unmounts the open dialog. The selection state is set once from `skills` in a useState initializer.

**Proposal.** Rebuild it on the shared Dialog component (DialogContent, DialogTitle, DialogDescription), label each checkbox with its skill name, and reset the selection whenever the dialog opens with a new scan result.

**Acceptance criteria**

- [ ] The import dialog has role=dialog and an accessible title, traps focus, and returns focus to its trigger when closed.
- [ ] Escape closes the dialog and the Skills view stays open.
- [ ] Each checkbox can be found by its skill name (getByRole('checkbox', { name })).

_Related:_ ef#16

---

<a id="ccs-274"></a>

### CCS-274 — OpenClaw workspace panels hard-code ~/.openclaw paths, open the folder from a non-focusable <p onClick>, and leave openDirectory rejections unhandled

**P3** · Fix (bug) · effort **S** · area `feature-panels-ui` (feature-panels-ui) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/workspace/WorkspaceFilesPanel.tsx:87-94`, `src/components/workspace/DailyMemoryPanel.tsx:344-351`, `src-tauri/src/openclaw_config.rs:29-35`

**Problem.** Users with a custom OpenClaw directory see the wrong path. Keyboard users can't open the folder. If opening the folder fails, the user gets no feedback and the rejection goes unhandled.

**Evidence.**

> Both headers print a literal path and open the folder from a paragraph: `<p className="... cursor-pointer ..." onClick={() => workspaceApi.openDirectory("workspace")} title={t("workspace.openDirectory")}>~/.openclaw/workspace/<FolderOpen .../></p>` (WorkspaceFilesPanel.tsx:87-94), and `~/.openclaw/workspace/memory/` (DailyMemoryPanel.tsx:344-351). The backend resolves the directory with get_openclaw_dir(), which honors the openclawConfigDir override (openclaw_config.rs:29-35). The promise returned by openDirectory is neither awaited nor caught.

**Proposal.** Fetch and show the resolved directory (add a small get_openclaw_workspace_dir command or reuse settings), render the control as a <button>, and catch errors with a toast (t('workspace.openDirectoryFailed')).

**Acceptance criteria**

- [ ] With openclawConfigDir overridden, both panels show the overridden path.
- [ ] The path control is a focusable button that works with Enter and Space.
- [ ] A rejected openDirectory shows an error toast and leaves no unhandled rejection.

_Related:_ ef#19

---

<a id="ccs-275"></a>

### CCS-275 — Prompts: failed toggles leave unhandled rejections, toggles can race, and reloads flash the list and can show the previous app's prompts

**P3** · Fix (race) · effort **S** · area `feature-panels-ui` (feature-panels-ui) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/prompts/PromptListItem.tsx:34`, `src/components/prompts/PromptToggle.tsx:24`, `src/hooks/usePromptActions.ts:14-32`, `src/hooks/usePromptActions.ts:76-126`, `src/components/prompts/PromptPanel.tsx:43-45`, `src/components/prompts/PromptPanel.tsx:114-117`, `src/components/app/AppViewContent.tsx:88-96`

**Problem.** Each failed toggle leaves an unhandled-rejection error in the console. Occasionally the list shows the previous app's prompts, whose ids are then sent to the new app. The list jumps back to the top after every toggle.

**Evidence.**

> PromptListItem calls `onChange={(newEnabled) => onToggle(id, newEnabled)}` (34) and ignores the returned promise, while toggleEnabled ends its catch with `throw error;` (123). Every failed enable or disable is therefore an unhandled rejection. PromptToggle has no disabled or in-flight state, so a second click during a request sends another enable/upsert built from a stale optimistic snapshot. reload calls `setLoading(true)`, and PromptPanel swaps the list for `t("prompts.loading")` (114-117) after every toggle and save, which resets the scroll position. reload has no stale-response guard, and PromptPanel isn't keyed by app (`<PromptPanel ... appId={sharedFeatureApp} />`, AppViewContent.tsx:88-96), so a response for the previous app can arrive after an app switch. reload also fetches `getCurrentFileContent` into `currentFileContent`, which nothing reads.

**Proposal.** Catch the error in the list item (or stop toggleEnabled from rethrowing to UI callers). Disable the toggle while its request runs. Keep the list rendered during background reloads and show the loading state only when there is no data yet. Guard reload with a request id, or key PromptPanel by appId. Drop the unused getCurrentFileContent call.

**Acceptance criteria**

- [ ] A rejected enablePrompt shows the error toast, rolls back, and leaves no unhandled rejection (tested by listening for the unhandledrejection event).
- [ ] The toggle is disabled while its request runs.
- [ ] Toggling a prompt doesn't replace the list with the loading placeholder.
- [ ] Switching the shared feature app while a reload is pending never shows the previous app's prompts.

_Related:_ ef#20

---

<a id="ccs-276"></a>

### CCS-276 — Profile manager: Escape while renaming closes the whole dialog, and Enter can create or rename twice

**P3** · Fix (ux) · effort **S** · area `app-shell-commands` (app-shell-commands) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/profiles/ProfileManageDialog.tsx:62-66`, `src/components/profiles/ProfileManageDialog.tsx:105-114`, `src/components/profiles/ProfileSwitcher.tsx:99-103`, `src/components/profiles/ProfileSwitcher.tsx:223-231`, `src-tauri/src/services/profile.rs:257-275`

**Problem.** Pressing Escape to cancel a rename kicks the user out of the dialog. Pressing Enter twice (or Enter, then Confirm) while the snapshot is being taken creates two identical profiles.

**Evidence.**

> The inline rename input handles `if (e.key === "Escape") cancelRename();` (112). But Radix DismissableLayer listens for Escape on the document in the capture phase (`ownerDocument.addEventListener("keydown", handleKeyDown, { capture: true })`) and dismisses the dialog first, so Escape closes the manager rather than just cancelling the rename. Enter calls `saveRename()` and `handleCreate()` without checking `updateMutation.isPending` or `createMutation.isPending` (62-66; ProfileSwitcher 99-103 and 228-230); only the buttons are disabled. ProfileService::create has no duplicate-name check and generates a new uuid every time (profile.rs:257-275).

**Proposal.** Handle Escape in DialogContent's onEscapeKeyDown: while editingId is set, cancel the rename and call preventDefault (an input onKeyDown with stopPropagation fires too late). Guard Enter with the mutation's isPending (and against IME composition, see ef#23).

**Acceptance criteria**

- [ ] Escape in the rename field cancels the rename and keeps the dialog open; a second Escape closes it.
- [ ] Pressing Enter twice quickly in the create dialog makes a single create_profile call.
- [ ] Enter during a pending rename doesn't send a second update.

_Related:_ ef#22

---

<a id="ccs-277"></a>

### CCS-277 — Enter-to-submit handlers fire while an IME candidate is being committed (CJK input)

**P3** · Fix (i18n) · effort **S** · area `frontend-shell-data` (frontend-shell-data) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/profiles/ProfileSwitcher.tsx:228-230`, `src/components/profiles/ProfileManageDialog.tsx:110-113`, `src/components/settings/BackupListSection.tsx:329-332`, `src/components/skills/SkillsPage.tsx:504-506`

**Problem.** Chinese and Japanese users who name a profile or backup with an IME submit the half-typed name when they press Enter to pick a candidate, and each commit in the skills.sh search box fires a search. Most of the app's users type CJK names.

**Evidence.**

> The Enter handlers check only the key: `onKeyDown={(e) => { if (e.key === "Enter") handleCreate(); }}` (ProfileSwitcher.tsx:228-230), `if (e.key === "Enter") saveRename();` (ProfileManageDialog.tsx:111), `if (e.key === "Enter") handleConfirmRename();` (BackupListSection.tsx:330), and `if (e.key === "Enter") handleSkillsShSearch();` (SkillsPage.tsx:505). Nothing in src checks isComposing or keyCode 229, or handles onComposition* events. In WebKit (the macOS webview), the Enter that commits an IME candidate can arrive after compositionend with keyCode 229, so a check on isComposing alone isn't enough.

**Proposal.** Add a small helper, `isImeEnter(e) = e.nativeEvent.isComposing || e.keyCode === 229` (or a `useSubmitOnEnter` hook), and use it in every Enter-to-submit input. Add an ESLint no-restricted-syntax rule or a test that flags `e.key === "Enter"` without the helper.

**Acceptance criteria**

- [ ] In the four inputs, a keydown Enter with isComposing=true or keyCode=229 doesn't trigger create, rename or search (unit tests with fireEvent.keyDown).
- [ ] A plain Enter still submits.
- [ ] No raw `key === "Enter"` submit handler without the guard remains in src/components.

_Related:_ ef#23

---

<a id="ccs-278"></a>

### CCS-278 — Destructive confirm dialogs don't pass ConfirmDialog's `pending` prop, so a double click repeats delete, uninstall or sync

**P3** · Fix (bug) · effort **S** · area `feature-panels-ui` (feature-panels-ui) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/ConfirmDialog.tsx:27`, `src/components/ConfirmDialog.tsx:94-99`, `src/components/mcp/UnifiedMcpPanel.tsx:156-171`, `src/components/mcp/UnifiedMcpPanel.tsx:238-246`, `src/components/skills/UnifiedSkillsPanel.tsx:145-174`, `src/components/skills/UnifiedSkillsPanel.tsx:329-358`, `src/components/prompts/PromptPanel.tsx:80-96`, `src/components/prompts/PromptPanel.tsx:156-164`, `src/components/universal/UniversalProviderPanel.tsx:116-158`, `src/components/universal/UniversalProviderPanel.tsx:293-306`, `src/components/workspace/DailyMemoryPanel.tsx:239-267`, `src/components/workspace/DailyMemoryPanel.tsx:528-536`

**Problem.** Double-clicking Delete, Uninstall or Sync sends the command twice. This is likely on slow calls such as a skill uninstall that writes a backup, or a universal sync to every app. The second call fails ('not found') and shows an error toast after the success toast, or syncs every app twice.

**Evidence.**

> ConfirmDialog already supports `pending?: boolean` and renders its confirm button with `disabled={pending}` (27, 96), but only ProvidersView.tsx:422 and CallerTokenRow.tsx:131 pass it. The other panels keep the dialog open while the request runs and never disable the button. UnifiedMcpPanel: `onConfirm: async () => { try { await deleteServerMutation.mutateAsync(id); setConfirmDialog(null); ...` (161-169), rendered as `<ConfirmDialog ... onConfirm={confirmDialog.onConfirm} .../>` (239-245). UniversalProviderPanel.handleDelete awaits `universalProvidersApi.delete(...)` and closes only in `finally` (116-136); handleSync does the same (139-158). Skill uninstall and backup delete, prompt delete and daily-memory delete follow the same pattern.

**Proposal.** Track an in-flight flag for each confirm (local state set around the awaited call, or the mutation's isPending), pass it as `pending` to every ConfirmDialog whose onConfirm is async, and ignore re-entry in the handlers. Alternatively, let ConfirmDialog accept a Promise-returning onConfirm and stay pending until it settles.

**Acceptance criteria**

- [ ] For MCP delete, skill uninstall, skill backup delete, prompt delete, universal provider delete/sync and daily-memory delete, the confirm button is disabled while the request runs.
- [ ] Two rapid clicks on Confirm make exactly one API call (unit test with a deferred mock).
- [ ] On success the dialog still closes; on failure it stays open with the button enabled again.

_Related:_ ef#6

---

<a id="ccs-279"></a>

### CCS-279 — Skills panel reports 'nothing to import' or an empty backup list when the scan fails, and Update All retries uninstalled skills

**P3** · Fix (bug) · effort **S** · area `feature-panels-ui` (feature-panels-ui) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/skills/UnifiedSkillsPanel.tsx:176-187`, `src/components/skills/UnifiedSkillsPanel.tsx:233-237`, `src/components/skills/UnifiedSkillsPanel.tsx:300-307`, `src/components/skills/UnifiedSkillsPanel.tsx:278-298`, `src/hooks/useSkills.ts:118-150`, `src/hooks/useSkills.ts:326-335`

**Problem.** A failed scan (permission error, bad skills directory) shows a green 'no unmanaged skills found' toast. A failed backup listing opens an empty restore dialog. After uninstalling a skill that had an update, 'Update All (N)' still counts it, and the run ends with an error toast for a skill that no longer exists.

**Evidence.**

> handleCheckUpdates was fixed with `// refetch() resolves even when the query fails, so surface errors explicitly.` and `checkUpdates({ throwOnError: true })` (233-237), but its siblings were not. handleOpenImport does `const result = await scanUnmanaged(); if (!result.data || result.data.length === 0) { toast.success(t("skills.noUnmanagedFound"), ...` (176-182). handleOpenRestoreFromBackup wraps `await refetchSkillBackups();` in a try/catch that can never fire (300-307). useUninstallSkill.onSuccess prunes `skillKeys.installed` and `skillKeys.discoverable` but not `skillKeys.updates` (118-150), while useUpdateSkill does filter updates (326-335). handleUpdateAll loops over `skillUpdates` and calls updateSkill for each id (278-298).

**Proposal.** Call scanUnmanaged and refetchSkillBackups with `refetch({ throwOnError: true })` plus `if (result.isError) throw result.error`, as handleCheckUpdates does, and show an error state in the restore dialog. In useUninstallSkill.onSuccess, also remove the uninstalled id from the skillKeys.updates cache.

**Acceptance criteria**

- [ ] When scan_unmanaged_skills rejects, an error toast appears and no success toast does.
- [ ] When listing skill backups fails, the restore dialog shows an error with Retry, not an empty list.
- [ ] After uninstalling a skill that has a pending update, the Update All count drops by one and Update All does not call updateSkill for it.
- [ ] tests/components/UnifiedSkillsPanel.test.tsx covers all three cases.

_Related:_ ef#7

---

<a id="ccs-280"></a>

### CCS-280 — Adding a skill repo: a failed add clears the inputs and never shows the inline error, and there is no pending state

**P3** · Fix (bug) · effort **S** · area `feature-panels-ui` (feature-panels-ui) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/skills/RepoManagerPanel.tsx:39-52`, `src/components/skills/RepoManagerPanel.tsx:54-76`, `src/components/skills/SkillsPage.tsx:282-307`

**Problem.** When adding fails (bad repo, network), the typed URL and branch are wiped, the inline error never appears, and the generic 'Error' toast gives no hint. The Add button has no pending state and can be clicked again mid-request. A URL copied from the browser with a trailing slash or a /tree/<branch> path fails validation.

**Evidence.**

> RepoManagerPanel expects onAdd to throw: `try { await onAdd({...}); setRepoUrl(""); setBranch(""); } catch (e) { setError(e instanceof Error ? e.message : t("skills.repo.addFailed")); }` (63-75). SkillsPage.handleAddRepo catches everything and never rethrows: `} catch (error) { toast.error(t("common.error"), { description: String(error) }); }` (302-306). The success count comes from `const { data: freshSkills } = await refetchDiscoverable();` (286), which resolves with stale or undefined data when discovery fails, so the toast says '(0 skills)'. parseRepoUrl accepts only an exact `owner/name` after stripping the GitHub prefix and `.git` (39-52), so `https://github.com/o/r/` and `/tree/main` URLs are rejected as invalid.

**Proposal.** Rethrow from handleAddRepo (or return a result) so the panel keeps the inputs and shows the inline error. Disable Add while addRepoMutation is pending. Use refetch({ throwOnError: true }) for the count, and show a separate warning when discovery fails. Let parseRepoUrl accept a trailing slash and take the branch from /tree/<branch>.

**Acceptance criteria**

- [ ] When add_skill_repo rejects, the URL and branch inputs keep their values and the inline error shows the backend message.
- [ ] The Add button is disabled while the request runs.
- [ ] If the discovery refresh fails after a successful add, the toast does not claim 0 skills.
- [ ] `https://github.com/o/r/`, `https://github.com/o/r.git` and `https://github.com/o/r/tree/dev` are accepted; the last one sets branch=dev.

_Related:_ ef#9

---

<a id="ccs-281"></a>

### CCS-281 — Autostart vs settings load failure: toggle leaves OS and UI out of sync, and reset deletes the user's autostart entry

**P3** · Fix (bug) · effort **S** · area `app-shell-commands` (app-shell-commands) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src-tauri/src/commands/settings.rs:398-423`, `src-tauri/src/settings.rs:898-911`, `src-tauri/src/settings.rs:1023-1041`, `src-tauri/src/auto_launch.rs:98-140`

**Problem.** While settings.json cannot be read, toggling 'launch on startup' leaves the OS entry and the UI disagreeing. After the user confirms the settings reset, the autostart entry they had is silently removed on the next launch.

**Evidence.**

> set_auto_launch changes the OS entry first and then calls settings::set_launch_on_startup (commands/settings.rs:398-423). That function uses mutate_settings, which fails while a settings.json load failure blocks writes (settings.rs:1023-1041). The frontend then reverts the toggle even though the OS entry has already changed. reset_settings_after_load_failure writes the in-memory defaults, including launch_on_startup = false (settings.rs:898-911). On the next start, reconcile_with_settings sees wanted = false and removes the OS entry (auto_launch.rs:98-140).

**Proposal.** In reset_settings_after_load_failure, set launch_on_startup from auto_launch::is_auto_launch_enabled() before writing the defaults; CCS-175 makes the OS the source of truth. In set_auto_launch, check get_settings_load_failure() first, and either refuse before touching the OS or store the value with mutate_settings_in_memory_if_blocked.

**Acceptance criteria**

- [ ] With autostart enabled, a load failure followed by a reset keeps the OS entry after the next reconcile.
- [ ] During a load failure, set_auto_launch leaves the OS entry and its returned result consistent (test with a fake auto-launch backend).

_Related:_ r#12

---

<a id="ccs-282"></a>

### CCS-282 — Clear the session highlight timer on unmount and handle a failed single session delete

**P3** · Fix (bug) · effort **S** · area `feature-panels-ui` (feature-panels-ui) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/sessions/SessionManagerPage.tsx:385`, `src/components/sessions/SessionManagerPage.tsx:443-447`, `src/components/sessions/SessionManagerPage.tsx:1685`, `src/lib/query/mutations.ts:295`

**Problem.** State updates after unmount, and a failed delete leaves the dialog and selection in a stale state with an unhandled promise rejection.

**Evidence.**

> The highlight timer is untracked: `setTimeout(() => setActiveMessageIndex(null), 2000);` (385). A single delete awaits `deleteSessionMutation.mutateAsync({...})` without try/catch (443-447) and is called as `onConfirm={() => void handleDeleteConfirm()}` (1685), so a failure becomes an unhandled rejection and skips the selection cleanup.

**Proposal.** Track the timer in a ref and clear it on unmount or when a new highlight starts. Wrap the single delete in try/finally so the dialog closes and the selection is reset whether or not the delete succeeds (the mutation's onError already toasts). Split out of the SessionManagerPage refactor (feature-panels-ui#13).

**Acceptance criteria**

- [ ] Test: unmounting during the highlight does not update state
- [ ] Test: a rejected single delete closes the dialog, clears the selection and does not produce an unhandled rejection

_Related:_ s#3

---

<a id="ccs-283"></a>

### CCS-283 — Show the real sync protocol version in the incompatible-remote message

**P3** · Fix (bug) · effort **S** · area `settings-proxy-usage-ui` (settings-proxy-usage-ui) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/i18n/locales/en.json:551`, `src/i18n/locales/en.json:658`, `src-tauri/src/services/sync_protocol.rs:32`, `src/components/settings/WebdavSyncSection.tsx`

**Problem.** Users who hit a version mismatch are told the wrong supported version.

**Evidence.**

> CCS-151 raised PROTOCOL_VERSION to 3 (sync_protocol.rs:32), but the incompatibleVersion text in all 4 locales still says 'This client supports protocol v2 / db-v6'.

**Proposal.** Interpolate the supported protocol version (and db layout) into the message from a single constant shared with the backend, or drop the version number from the text. Update all 4 locales. Split out of the WebdavSyncSection refactor (settings-proxy-usage-ui#9).

**Acceptance criteria**

- [ ] No locale hard-codes 'v2' as the supported protocol
- [ ] Test: the message shows the current protocol version

_Related:_ s#4

---

<a id="ccs-284"></a>

### CCS-284 — Enforce documented numeric ranges in connectivity-check and auto-failover settings

**P3** · Fix (bug) · effort **S** · area `settings-proxy-usage-ui` (settings-proxy-usage-ui) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/usage/ConnectivityCheckConfigPanel.tsx:50`, `src/components/usage/ConnectivityCheckConfigPanel.tsx:153`, `src/components/proxy/AutoFailoverConfigPanel.tsx:69`, `src/components/proxy/AutoFailoverConfigPanel.tsx:345`, `src-tauri/src/commands/proxy.rs:132`, `src-tauri/src/database/dao/proxy.rs:319`, `src-tauri/src/proxy/response_processor.rs:708`, `src-tauri/src/services/stream_check.rs:72`

**Problem.** Connectivity check:
- A timeout of 0 makes every probe time out immediately, so every provider shows as failed.
- Timeouts are retried, so retries = 100 (the UI promises 0-5) makes each unreachable provider take 101 x timeout (about 13 minutes at 8 s) and keeps the check spinner busy.

Auto-failover: an idle timeout of 1-59 s passes validation and aborts any stream that pauses longer than that (long reasoning or tool-generation gaps). The result is spurious failovers and failed requests.

**Evidence.**

> The backend stream-check half was fixed by CCS-155 (074c96b2e). `pub fn sanitized(&self) -> Self` clamps timeout to 2-60 s, retries to 0-5 and the threshold to 1000-30000 ms on save and on load (services/stream_check.rs:66-81, dao/stream_check.rs:12,37), so the 0 s timeout and 101x-retry impact is gone. The UI is unchanged. ConnectivityCheckConfigPanel still does `const n = parseInt(val); return isNaN(n) ? defaultVal : n;` (50-53) and saves through a plain `<Button onClick={handleSave} disabled={isSaving}>` (153). Out-of-range input is now clamped silently on the server, while the form keeps showing the typed value (no reload after save) and the toast says it was saved. AutoFailoverConfigPanel still validates `streamingIdleTimeout: { min: 0, max: 600 }` (69), but its hint says 'range 60-600 s, 0 to disable' (345). update_proxy_config_for_app (commands/proxy.rs:132) and the DAO (dao/proxy.rs:319) store the tuning values without validation, and any idle_timeout > 0 is enforced (response_processor.rs:708).

**Proposal.** Partly done already (see Evidence). Remaining scope: 1) ConnectivityCheck: reject or flag out-of-range values (2-60 s, 0-5 retries, 1000-30000 ms) before calling saveStreamCheckConfig, or reload the sanitized config after saving so the form shows what was stored. 2) AutoFailover: use 'exactly 0, or 60-600' for the idle timeout. 3) Backend: validate or clamp FailoverTuning in update_proxy_config_for_app. 4) Boundary tests for both panels.

Original proposal: 1. Add a shared `parseBoundedInt(raw, { min, max, allowZero, fallback })` helper, or a small zod schema, and use it in both panels.
2. ConnectivityCheck: enforce 2-60 s, 0-5 retries and 1000-30000 ms. Show the same 'fields out of range' toast and inline field errors that AutoFailoverConfigPanel already uses (:94-156).
3. AutoFailover: replace the idle-timeout range with an 'exactly 0, or 60-600' rule.
4. Backend follow-up: clamp the values in save_stream_check_config and update_proxy_config.

**Acceptance criteria**

- [ ] ConnectivityCheck Save with timeout 0 or 61, retries -1 or 6, or threshold 999 shows a validation error and does not call saveStreamCheckConfig.
- [ ] AutoFailover Save rejects streamingIdleTimeout values 1-59 and accepts 0 and 60-600.
- [ ] Unit tests cover the boundary values for both panels.

_Related:_ settings-proxy-usage-ui#5

---

<a id="ccs-285"></a>

### CCS-285 — Windows env-conflict delete/restore: restore writes REG_SZ (losing REG_EXPAND_SZ), delete trusts names from the frontend, and HKLM entries are offered as deletable

**P3** · Fix (bug) · effort **M** · area `app-shell-commands` (app-shell-commands) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src-tauri/src/services/env_checker.rs:57-88`, `src-tauri/src/services/env_manager.rs:343-369`, `src-tauri/src/services/env_manager.rs:478-505`

**Problem.** A restored value such as `%USERPROFILE%\.claude` no longer expands because it comes back as REG_SZ, and REG_MULTI_SZ values are flattened, so undo does not restore the original environment. A buggy or compromised frontend can delete any HKCU or HKLM environment value, Path included. Non-admin users can select HKLM entries that can never be deleted.

**Evidence.**

> The scan keeps only a display string, `var_value: value.to_string()` (env_checker.rs:64, 81), and drops the registry type. Restore writes it back with `hkcu.set_value(&conflict.var_name, &conflict.var_value)` and `hklm.set_value(...)` (env_manager.rs:487, 496). In winreg 0.52, `ToRegValue for String` always produces `vtype: REG_SZ` (types.rs:147-160). Delete removes whatever name the frontend sends: `hkcu.delete_value(&conflict.var_name)` whenever `source_path.contains("HKEY_CURRENT_USER")` (env_manager.rs:347-352). It does not check that the name matches a scanned conflict or the app's keywords, whereas the Unix path re-validates each rc line. HKLM entries are returned with `deletable: true` (env_checker.rs:84), although opening that key with KEY_ALL_ACCESS needs elevation (env_manager.rs:349, 358).

**Proposal.** Store the raw registry type and bytes in the backup and restore them with set_raw_value. On delete, re-read the key and require the name to match the app's keywords and the scanned value. Report HKLM entries with deletable=false unless the process is elevated (for example by trying to open the key with KEY_SET_VALUE during the scan).

**Acceptance criteria**

- [ ] Windows test (cfg(windows)): deleting and restoring a REG_EXPAND_SZ test value keeps it REG_EXPAND_SZ.
- [ ] delete_env_vars rejects a conflict whose var_name matches no keyword of its app.
- [ ] A non-elevated scan reports HKLM entries with deletable=false.

_Related:_ eb#16

---

<a id="ccs-286"></a>

### CCS-286 — Feature editors drop drafts without asking: no discard guard, and the prompt form re-hydrates on every reload

**P3** · Fix (data-loss) · effort **M** · area `feature-panels-ui` (feature-panels-ui) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/prompts/PromptFormPanel.tsx:45-51`, `src/components/prompts/PromptPanel.tsx:63-64`, `src/components/prompts/PromptPanel.tsx:150`, `src-tauri/src/tray.rs:368`, `src/components/workspace/WorkspaceFileEditor.tsx:57-60`, `src/components/workspace/DailyMemoryPanel.tsx:269-278`, `src/components/openclaw/EnvPanel.tsx:19-25`, `src/components/openclaw/ToolsPanel.tsx:40-56`, `src/hooks/useAppNavigation.ts:143-154`

**Problem.** Prompt text, workspace files, daily notes and OpenClaw env/tools edits can be lost without a prompt: on a tray profile switch, a deep-link prompt import, Escape pressed outside the editor, or the back arrow.

**Evidence.**

> PromptFormPanel copies props into state whenever the object identity changes: `useEffect(() => { if (initialData) { setName(initialData.name); setDescription(...); setContent(initialData.content); } }, [initialData]);` (45-51), with `initialData={editingId ? prompts[editingId] : undefined}` (PromptPanel.tsx:150). usePromptActions.reload replaces `prompts` with fresh objects, and PromptPanel reloads on `useTauriEvent("profile-applied", reload)` (63-64), which the tray emits (tray.rs:368). Switching profile from the tray while editing therefore wipes the form. WorkspaceFileEditor and DailyMemoryPanel discard drafts on close without asking (`onClose={handleBackToList}` → `setEditingFile(null); setContent("")`, 269-278). OpenClaw EnvPanel and ToolsPanel overwrite the editor whenever query data changes (`useEffect(() => { ...; setEditorValue(nextValue); }, [envData]);`). The global Escape handler navigates the Hermes and OpenClaw views back to Providers when focus is outside a text field. useDiscardChangesGuard is used only by the Add/Edit provider dialogs.

**Proposal.** Hydrate PromptFormPanel only when `editingId` changes (remember which id was hydrated), not on every identity change. Add an isDirty flag to WorkspaceFileEditor, DailyMemoryPanel, PromptFormPanel, HermesMemoryPanel and the OpenClaw panels. Route their close, back and Escape through useDiscardChangesGuard (or FullScreenPanel's confirm-close hook from CCS-182). In the OpenClaw panels, re-sync from query data only while the editor is clean; otherwise show a 'changed on disk' notice.

**Acceptance criteria**

- [ ] Emitting profile-applied or prompt-imported while the prompt form is open leaves the form fields unchanged.
- [ ] Closing WorkspaceFileEditor, DailyMemory edit mode or PromptFormPanel with unsaved changes asks for confirmation; with no changes it closes at once.
- [ ] Escape or back from the Hermes memory and OpenClaw env/tools/agents views with unsaved changes asks for confirmation.
- [ ] OpenClaw Env/Tools editors keep a dirty draft when the query refetches.

_Related:_ ef#4

---

<a id="ccs-287"></a>

### CCS-287 — skills.sh search: a background refetch duplicates or drops loaded pages, and failed searches look like 'no results'

**P3** · Fix (bug) · effort **M** · area `feature-panels-ui` (feature-panels-ui) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/skills/SkillsPage.tsx:126-142`, `src/components/skills/SkillsPage.tsx:145-152`, `src/components/skills/SkillsPage.tsx:601`, `src/hooks/useSkills.ts:346-358`, `src/lib/query/queryClient.ts:5-8`, `tests/components/SkillsPageInstall.test.tsx:23-25`

**Problem.** Come back to the app with several pages loaded, and the list shows duplicate cards (with duplicate React keys) or shrinks back to the first page. A network failure on skills.sh looks like 'no skills found', with no retry.

**Evidence.**

> Pages are accumulated in an effect keyed on query data: `if (skillsShResult && !placeholderSkillsSh) { if (skillsShOffset === 0) { setAccumulatedResults(skillsShResult.skills); } else { setAccumulatedResults((prev) => [...prev, ...skillsShResult.skills]); } }`, with deps `[skillsShResult, skillsShOffset, placeholderSkillsSh]` (133-142). useSearchSkillsSh sets `staleTime: 5 * 60 * 1000` and inherits `refetchOnWindowFocus: true` (useSkills.ts:351-357, queryClient.ts:7). Any refetch that returns changed data (install counts change all the time) produces a new `skillsShResult`. The current page is then appended again (offset > 0), or all loaded pages are replaced by page 1 (offset 0). The test file notes the fragility: `a fresh object every render would loop forever` (SkillsPageInstall.test.tsx:23-25). The query's error state is never read, so a failed search renders the empty-results UI.

**Proposal.** Replace the effect with useInfiniteQuery (pages keyed by offset, getNextPageParam from the total and the returned count), flatten the pages, and dedupe by key. Turn off refetchOnWindowFocus for this query. Read isError/error and render an error row with Retry.

**Acceptance criteria**

- [ ] Refetching the current page (for example on window focus after staleTime) neither duplicates nor drops loaded results.
- [ ] Loading more pages appends only new results.
- [ ] A failed search shows an error message with a Retry button instead of the empty state.
- [ ] Tests cover a refetch that returns changed data, and the error rendering, without relying on referential-equality mocks.

_Related:_ ef#8

---

<a id="ccs-288"></a>

### CCS-288 — Render load errors in usage widgets and settings panels instead of empty or default data

**P3** · Fix (ux) · effort **M** · area `settings-proxy-usage-ui` (settings-proxy-usage-ui) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/usage/RequestLogTable.tsx:70`, `src/components/usage/RequestLogTable.tsx:146`, `src/components/usage/ModelStatsTable.tsx:39`, `src/components/usage/ProviderStatsTable.tsx:39`, `src/components/usage/RequestDetailPanel.tsx:29`, `src/components/usage/UsageHero.tsx:175`, `src/components/usage/UsageTrendChart.tsx:38`, `src/components/settings/RectifierConfigPanel.tsx:28`, `src/components/settings/LogConfigPanel.tsx:25`

**Problem.** When a usage query fails (database locked during a sync restore, a migration error, an IPC failure), the hero shows $0 / 0 tokens, the chart is empty and the log table says 'No data'. This looks the same as a genuinely quiet period, and there is no retry. If the rectifier, optimizer or log config fails to load, toggling a single switch writes the hard-coded defaults over the user's real settings. The bg-gray-100 skeletons also flash light blocks in dark mode.

**Evidence.**

> No usage widget reads isError. They destructure only `{ data, isLoading }` (UsageHero.tsx:175, UsageTrendChart.tsx:38, RequestLogTable.tsx:70, ModelStatsTable.tsx:30, ProviderStatsTable.tsx:30), so a rejected query falls through to zeros or 'usage.noData'. The light-only skeletons remain: `<div className="h-[400px] animate-pulse rounded bg-gray-100" />` (ModelStatsTable.tsx:39, ProviderStatsTable.tsx:39, RequestLogTable.tsx:146, RequestDetailPanel.tsx:29). RectifierConfigPanel still does `.catch((e) => console.error("Failed to load rectifier config:", e))` and then renders switches with hard-coded defaults (28-37); the optimizer fetch has no loading gate at all. LogConfigPanel does the same (25-30).

**Proposal.** 1. Add a small `QueryErrorState` component (message plus a Retry button that calls refetch).
2. Render it from UsageHero, UsageTrendChart, RequestLogTable, ModelStatsTable and ProviderStatsTable when `isError && !data`.
3. Move the Rectifier, Optimizer and Log config fetches into useQuery hooks. While loading, or after an error, disable the switches and show the error with Retry, so defaults are never written.
4. Replace the `bg-gray-100` skeletons with the theme token `bg-muted`.

**Acceptance criteria**

- [ ] When useRequestLogs, useUsageTrends, useModelStats, useProviderStats or useUsageSummaryByApp rejects, the widget shows an error with a Retry button instead of empty or zero data.
- [ ] If getRectifierConfig, getOptimizerConfig or getLogConfig rejects, no switch can be toggled and no setter is called with defaults.
- [ ] Skeletons use a theme-aware background in dark mode.
- [ ] Tests mock a rejected query for at least RequestLogTable and RectifierConfigPanel and assert the error UI.

_Related:_ settings-proxy-usage-ui#11

---

<a id="ccs-289"></a>

### CCS-289 — Preserve the previous session log and apply a safe log level before setup runs

**P3** · Improve (reliability) · effort **S** · area `app-shell-commands` (app-shell-commands) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src-tauri/src/bootstrap/logging.rs:20`, `src-tauri/src/bootstrap/logging.rs:25`, `src-tauri/src/bootstrap/logging.rs:47`, `src-tauri/src/bootstrap/mod.rs:33`, `src-tauri/src/bootstrap/mod.rs:43`, `src-tauri/src/bootstrap/mod.rs:60`

**Problem.** After a crash or a misbehaving session, relaunching the app (the usual reaction) deletes the log that explains it, so bug reports arrive without evidence. On the db-too-new recovery path, or with a corrupt log_config row, the app logs at Trace for the whole session. That produces large files and includes the debug-level raw deep-link URLs. Startup warnings about a missing data-dir override or a broken updater config never reach the log.

**Evidence.**

> Unchanged since a0bad7a (no phase-2 commit touched logging.rs or the setup order). The old log is still deleted: `let _ = std::fs::remove_file(&log_file_path);` (logging.rs:20). The plugin is still built with `.level(log::LevelFilter::Trace)` (25). apply_saved_level lowers the level only `if let Ok(log_config) = db.get_log_config()`, with no fallback or log line (47). The db-too-new path (`let Some(db) = database::init(app) else { ... return Ok(()); }`, mod.rs:43-46) returns before `logging::apply_saved_level(app)` (60), so the recovery session logs at Trace. `register_updater(app)` (33) still runs before `logging::init(app)?` (34), so its warn! is dropped.

**Proposal.** - Rename the previous file to cc-switch.prev.log instead of deleting it.
- Resolve the app-config override without logging and return its status. Register the log plugin right after, because its directory depends on the override (panic_hook.rs:42). Then log the resolution outcome and register the updater.
- Keep the max level at Info until the DB config is read.
- If get_log_config fails, fall back to LogConfig::default() and log the error.
- Set Info explicitly before the db-too-new early return.

**Acceptance criteria**

- [ ] After two launches, logs/ holds both the current and the previous session's log.
- [ ] If get_log_config fails or setup exits early, the effective max level is Info and the reason is logged.
- [ ] The override-resolution and updater-init messages appear in cc-switch.log.

_Related:_ app-shell-commands#14

---

<a id="ccs-290"></a>

### CCS-290 — Env-conflict scan misses common rc files (~/.zshenv, ~/.zlogin, ~/.bash_login, /etc/zshenv...), only checks Claude/Codex/Gemini, and marks /etc entries deletable

**P3** · Improve (improvement) · effort **S** · area `app-shell-commands` (app-shell-commands) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src-tauri/src/services/env_checker.rs:44-51`, `src-tauri/src/services/env_checker.rs:117-131`, `src-tauri/src/services/env_checker.rs:153`, `src/lib/api/env.ts:45`, `src-tauri/src/grok_config.rs:186-190`

**Problem.** An `export ANTHROPIC_BASE_URL=...` in ~/.zshenv (a common place on macOS) overrides the provider CC Switch writes, and the banner never warns about it. Grok users get no warning about a stale XAI_API_KEY. Selecting an /etc entry ends in a permission error after the user has confirmed the deletion.

**Evidence.**

> shell_config_files() is a fixed list: `~/.bashrc`, `~/.bash_profile`, `~/.zshrc`, `~/.zprofile`, `~/.profile`, `/etc/profile`, `/etc/bashrc` (env_checker.rs:119-131). It leaves out ~/.zshenv (read by every zsh, including non-interactive ones), ~/.zlogin, ~/.bash_login, /etc/zshenv, /etc/zprofile, /etc/zshrc and fish's config.fish. get_keywords_for_app only knows `"claude" => vec!["ANTHROPIC"]`, `"codex" => vec!["OPENAI"]` and gemini, and returns `vec![]` for everything else (44-51). checkAllEnvConflicts only asks for `["claude", "codex", "gemini"]` (env.ts:45), although CC Switch itself falls back to XAI_API_KEY for Grok (grok_config.rs:187). File entries are always `deletable: true` (153), including /etc/profile and /etc/bashrc, which a normal user cannot rewrite.

**Proposal.** Scan more files, and keep deletion limited to the same list: ~/.zshenv, ~/.zlogin, ~/.bash_login, the $ZDOTDIR variants when ZDOTDIR is set, /etc/zshenv, /etc/zprofile and /etc/zshrc. Parse fish `set -x`/`set -gx NAME value` lines as read-only conflicts. Add keywords for grok (XAI_, GROK_) and for other managed apps whose CLIs read env vars. Set deletable=false when the current user cannot write the file.

**Acceptance criteria**

- [ ] Unit test: an export in ~/.zshenv is reported for claude.
- [ ] Unit test: a conflict in a file the user cannot write is reported with deletable=false.
- [ ] check_env_conflicts("grok") reports XAI_API_KEY set in an rc file.

_Related:_ eb#15

---

<a id="ccs-291"></a>

### CCS-291 — The workspace panel reads all nine files in full just to show 'exists' dots, on mount and after every editor close

**P3** · Improve (performance) · effort **S** · area `feature-panels-ui` (feature-panels-ui) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/workspace/WorkspaceFilesPanel.tsx:60-83`

**Problem.** Every time the panel opens or an editor closes, nine whole files go over IPC, and MEMORY.md and similar files can be large. Files that fail to read are reported as absent.

**Evidence.**

> `await Promise.all(WORKSPACE_FILES.map(async (f) => { try { const content = await workspaceApi.readFile(f.filename); results[f.filename] = content !== null; } catch { results[f.filename] = false; } }));` (60-73). This runs from `useEffect(() => { void checkFileExistence(); }, [])` and again in handleEditorClose (79-83). A read error (permissions, encoding) is shown as 'missing'.

**Proposal.** Add a workspace_file_status command that returns exists, size and mtime from file metadata (or reuse a list call), and after a close refresh only the edited file. Show read errors separately from 'missing'.

**Acceptance criteria**

- [ ] Opening the workspace panel makes one status call (or metadata-only calls) instead of nine read_workspace_file calls.
- [ ] Closing the editor refreshes only that file's status.
- [ ] A file that exists but can't be read isn't shown as missing.

_Related:_ ef#21

---

<a id="ccs-292"></a>

### CCS-292 — Gate provider-health polling and isolate usage-script query keys

**P3** · Improve (performance) · effort **S** · area `frontend-shell-data` (frontend-shell-data) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/lib/query/failover.ts:19`, `src/components/providers/ProviderCard.tsx:176`, `src/components/providers/ProviderCard.tsx:442`, `src-tauri/src/database/dao/proxy.rs:613`, `src/lib/query/keys.ts:286`, `src/lib/query/usage.ts:255`, `src/lib/query/usage.ts:266`, `src/components/usage/UsageDashboard.tsx:127`, `src/components/usage/DataSourceBar.tsx:47`, `src/lib/query/failover.ts:19-27`, `src/lib/query/failover.ts:95-102`, `src/components/providers/ProviderCard.tsx:72`, `src/components/providers/ProviderCard.tsx:197`, `src/components/providers/ProviderCard.tsx:442-448`

**Problem.** (a) While the providers view is visible, every provider card polls get_provider_health every 5 s, even with the proxy off, although the badge only renders when the proxy is running and the provider is in the failover queue. With 20 providers that is 4 IPC calls per second, each taking the single SQLite connection lock (dao/proxy.rs:536) that proxy request logging also needs. (b) Usage-script queries sit under the dashboard's ['usage'] root. While Settings > Usage is open and Claude Code is running through the proxy, every usage-log-recorded event invalidates all of them, and so do pricing edits and refresh-interval changes. Returning to the providers view then re-runs every enabled provider's usage script (external HTTP balance calls), bypassing the 5-minute staleTime that queries.ts:252-257 sets specifically to avoid repeat queries when switching pages.

**Evidence.**

> (a) Unchanged. Every card polls with `enabled: !!providerId && !!appType, refetchInterval: 5000` (failover.ts:23-24) through `useProviderHealth(provider.id, appId)` (ProviderCard.tsx:176), but the badge renders only when `isProxyRunning && isInFailoverQueue && health` (442). Each poll takes `lock_conn!(self.conn)` (dao/proxy.rs:613), not the CCS-150 read connection. (b) Partly fixed by CCS-139 (40b63078d): useUsageEventBridge now invalidates with `predicate: isUsageDashboardQuery` (useUsageEventBridge.ts:47), which excludes usage scripts. The script key still sits under the dashboard root, `script: (providerId, appType) => [...usageKeys.all, providerId, appType]` (keys.ts:286-287). `invalidateQueries({ queryKey: usageKeys.all })` remains in the pricing update and delete mutations (usage.ts:255, 266), the refresh-interval change (UsageDashboard.tsx:127) and session sync (DataSourceBar.tsx:47), so these still mark every usage-script query stale.

**Proposal.** Partly done already (see Evidence). Remaining scope: Gate useProviderHealth with an enabled flag (isProxyRunning && isInFailoverQueue), or use one health query per app. Move the usage-script keys to their own root (['usageScript', providerId, appId]), or scope the four remaining usageKeys.all invalidations to the dashboard segments.

Original proposal: Give useProviderHealth an options.enabled flag and have ProviderCard pass isProxyRunning && isInFailoverQueue; better still, fetch health once per app for the whole failover queue. Move the usage-script keys to their own root (['usageScript', providerId, appId]) and switch useUsageCacheBridge and UsageScriptModal to that factory, so dashboard invalidations no longer reach them.

Also covers: Poll provider health only for cards that display it (provider-forms-apps-list#10)

**Acceptance criteria**

- [ ] With the proxy stopped, rendering ProviderList with N providers makes 0 get_provider_health calls over 10 s (fake timers).
- [ ] Invalidating usageKeys.all leaves the usageScript queries valid.
- [ ] UsageScriptModal and useUsageCacheBridge write cache entries through the usageScript key factory.
- [ ] Test: with isProxyRunning=false, failoverApi.getProviderHealth is never called.
- [ ] Typing in the search box does not re-render cards whose props did not change (checked with a render-count test).
- [ ] After drag end, the new order renders before updateSortOrder resolves, and is rolled back if it rejects.

_Related:_ frontend-shell-data#14, provider-forms-apps-list#10

---

<a id="ccs-293"></a>

### CCS-293 — CCS-030 remainder: the config-dir getter returns only the configured path, not {configured, effective, exists}

**P3** · Improve (api) · effort **S** · area `app-shell-commands` (app-shell-commands) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src-tauri/src/commands/settings.rs:382`, `src-tauri/src/bootstrap/paths.rs:8`, `src-tauri/src/bootstrap/paths.rs:15`, `src-tauri/src/commands/misc.rs:210`, `src/hooks/useDirectorySettings.ts:182`, `src/hooks/useStartupChecks.ts:99`

**Problem.** The Settings UI cannot show which data folder the running session actually uses after a fallback or an override change that needs a restart.

**Evidence.**

> get_app_config_dir_override still returns only the configured path: `Ok(crate::app_store::read_configured_override(&app).configured_path().map(...))` (commands/settings.rs:382-386). freeze() computes `AppConfigDirs { configured, effective }` (bootstrap/paths.rs:8-11, 15-23), but no command exposes the effective dir. The only related signal to the frontend is get_app_config_dir_fallback for the Missing case (misc.rs:210-212), which useStartupChecks turns into a one-time startup toast (99-101). The Advanced tab reads only the configured override (useDirectorySettings.ts:182).

**Proposal.** Add a get_app_config_dir_info command returning {configured, effective, exists, requiresRestart} and use it in the Advanced settings tab.

**Acceptance criteria**

- [ ] The Advanced tab shows the effective dir and a 'restart required' hint when configured differs from effective.

_Related:_ new#20

---

<a id="ccs-294"></a>

### CCS-294 — CCS-071 remainder: FullScreenPanel has no focus trap

**P3** · Improve (a11y) · effort **S** · area `frontend-shell-data` (frontend-shell-data) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/common/FullScreenPanel.tsx:85`, `src/components/common/FullScreenPanel.tsx:105`, `src/components/common/FullScreenPanel.tsx:147`

**Problem.** Keyboard and screen-reader users can tab into hidden background controls while a full-screen panel is open.

**Evidence.**

> FullScreenPanel moves focus in on open (`container.focus({ preventScroll: true });`, 85) and restores the opener on close (73-96). Its keydown handler only checks `if (event.key === "Escape")` (105-136), and the container is just `role="dialog" aria-modal="true" ... tabIndex={-1}` (147-150), with no Tab wrapping, FocusScope or inert background. Tab can therefore leave the panel and reach the app underneath.

**Proposal.** Add a small in-house focus trap (cycle through the tabbable elements of the top panel on Tab/Shift+Tab) or mark the background inert while panels are stacked.

**Acceptance criteria**

- [ ] Vitest/RTL: Tab from the last focusable element of the top panel wraps to its first, and background buttons never receive focus.

_Related:_ new#23

---

<a id="ccs-295"></a>

### CCS-295 — The exposed-bind warning does not lead to the caller-token row (CCS-124 remainder)

**P3** · Improve (ux) · effort **S** · area `settings-proxy-usage-ui` (settings-proxy-usage-ui) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/proxy/ProxyPanel.tsx:385-397`, `src/components/proxy/ProxyPanel.tsx:482`, `src/i18n/locales/en.json:2624`, `docs/roadmap/phase-2-status.md:52`

**Problem.** Users who expose the proxy on their LAN are told a token exists but not where to view, copy or rotate it, which is the workflow CCS-124 added.

**Evidence.**

> The warning for a non-loopback listen address (ProxyPanel.tsx:385-397, text proxy.panel.exposedWarning in en.json:2624) mentions the caller token but has no link to the CallerTokenRow rendered further down (ProxyPanel.tsx:482). Status doc: 'The exposed-bind warning does not link to the new caller-token row' (phase-2-status.md:52).

**Proposal.** Add a 'Show caller token' action to the warning that scrolls to, highlights or expands CallerTokenRow, and mention rotation in the warning text.

**Acceptance criteria**

- [ ] The action in the warning moves focus to the caller token row.
- [ ] The new text is translated in all four locales.

_Related:_ r#18

---

## M13 · Tests, tooling and refactors III

<a id="ccs-296"></a>

### CCS-296 — Add cargo-deny and cargo-machete gates and prune unused or duplicated Rust dependencies

**P2** · Improve (security) · effort **M** · area `quality-infra` (quality-infra) · epic E8 (Quality and release guardrails) · confidence high

**Where:** `src-tauri/Cargo.toml:39`, `src-tauri/Cargo.toml:52`, `src-tauri/Cargo.toml:62`, `src-tauri/Cargo.toml:69`, `src-tauri/Cargo.toml:73`, `src-tauri/Cargo.toml:99-100`, `src-tauri/Cargo.lock:4417-4418`, `src-tauri/Cargo.lock:4464-4465`, `src-tauri/Cargo.lock:5109-5110`, `src-tauri/Cargo.lock:6310-6322`, `.github/workflows/ci.yml`

**Problem.** Every unused or duplicated crate adds compile time to each of the 5 release legs and adds supply-chain surface inside jobs that hold signing secrets. Duplicate major versions of reqwest, tower, zip, dirs and objc2 inflate build time and binary size. A new RustSec advisory against a locked crate only reaches the maintainers by chance.

**Evidence.**

> Since a0bad7a, Cargo.toml has changed only by a windows-sys feature. It still has `tower = "0.4"` (52, used only as tower::Service in proxy/server.rs:91/629), `webpki-roots = "0.26"` (62), `serde_yaml = "0.9"` (69), once_cell (73), `dirs = "5.0"` (39), and `objc2 = "0.5"` / objc2-app-kit (99-100), which nothing in src-tauri/src references. Cargo.lock still has reqwest 0.12.28 + 0.13.2, tower 0.4.13 + 0.5.3 and serde_yaml 0.9.34+deprecated (748 packages). There is no deny.toml and no cargo-deny, machete or audit step in .github/workflows.

**Proposal.** - Add deny.toml with: advisories, with documented ignores for GTK3-stack items only Tauri upstream can fix; bans that warn on duplicates; a license allowlist; sources restricted to crates.io.
- Run `cargo deny check` on PRs and on a weekly schedule, and add `cargo machete` to CI.
- Remove http-body, tower-http, objc2 and objc2-app-kit.
- Replace tower 0.4 with tower-service or tower 0.5, move webpki-roots to 1.x and dirs to 6, and replace once_cell with std LazyLock/OnceLock.
- Migrate serde_yaml to serde_norway or serde_yaml_ng (not serde_yml, which has RUSTSEC-2025-0068), protected by golden round-trip fixtures for Hermes config and SKILL.md.
- Track aligning zip 4 and reqwest 0.13 with tauri-plugin-updater as follow-ups.

**Acceptance criteria**

- [ ] `cargo deny check` and `cargo machete` run in CI and pass, with every ignore documented.
- [ ] Cargo.toml no longer lists http-body, tower-http, objc2 or objc2-app-kit, and `cargo tree -d` shows no duplicate tower, webpki-roots or objc2 caused by direct dependencies.
- [ ] serde_yaml is gone from Cargo.lock, and the Hermes and SKILL.md round-trip tests pass unchanged.

_Related:_ quality-infra#10

---

<a id="ccs-297"></a>

### CCS-297 — Share one Chat chunk normalizer and SSE frame reader across converter and aggregator

**P2** · Refactor (refactor) · effort **L** · area `transforms-codex-chat` (transforms-codex-chat) · epic E9 (Architecture refactors) · confidence high

**Where:** `src-tauri/src/proxy/handlers.rs:1990-2259`, `src-tauri/src/proxy/providers/streaming_codex_chat.rs:133-251`, `src-tauri/src/proxy/providers/streaming.rs:84-146`, `src-tauri/src/proxy/providers/codex_chat_common.rs`, `src-tauri/src/proxy/sse.rs`

**Problem.** Every provider quirk has to be fixed separately in each parser, and the Chat parsers have already drifted. The aggregator (about 270 lines) carries the labelled fixes C2, C3, C9, C12, C15 and C17. The streaming converter, which Codex always uses, has none of them (see the tickets on error placeholders, JSON bodies and stream termination). Each new quirk costs N reviews and leaves N-1 latent bugs.

**Evidence.**

> SSE framing is shared (SseDecoder in sse.rs, CCS-093). CCS-116 (fb41ea09a) gave streaming.rs its own lenient parsing (legacy function_call, refusal, index fallback, placeholder errors). Chunk normalization is still written three times and has drifted again on payload choice. The aggregator uses message when delta is empty (handlers.rs:2113-2125); the Codex converter does so only before any output (streaming_codex_chat.rs:180-189); streaming.rs takes `choice.get("delta").or_else(|| choice.get("message"))` (streaming.rs:138-142), so an empty `delta: {}` wins over a full message.

**Proposal.** Partly done already (see Evidence). Remaining scope: The shared ChatChunkView normalizer, plus one fixture corpus run against all three paths. The streaming.rs drift is a live bug: a fake-stream chunk shaped like `{"choices":[{"delta":{},"message":{"content":"hi"},"finish_reason":"stop"}]}` (the C3 shape described at handlers.rs:2109-2112) gives Claude Code an empty answer. streaming.rs also reads only string content, while the aggregator handles content-part arrays (handlers.rs:2130-2145).

Original proposal: Introduce proxy::sse::SseFrameReader. It should handle UTF-8-safe buffering and CRLF, surface comment frames, flush leftover bytes at EOF, and detect JSON documents.

Introduce chat_chunk::normalize(&Value) -> ChatChunkView. It should cover:
- the envelope id, model and created, ignoring placeholders;
- error detection;
- payload selection between delta and message;
- refusal and legacy function_call;
- reasoning, via codex_chat_common;
- tool-call delta merging with the index fallback;
- first-wins finish_reason.

Rewrite chat_sse_to_response_value as a fold over ChatChunkView, and ChatToResponsesState as a mapper from it. Migrate the other readers one at a time.

**Acceptance criteria**

- [ ] streaming_codex_chat.rs and chat_sse_to_response_value use the same normalizer, and the C-labelled aggregator regression cases run against both paths.
- [ ] A shared fixture corpus passes for both stream and non-stream: placeholder errors, message-shaped chunks, refusal, legacy function_call, missing index, a final frame with no trailing blank line, and a JSON body.
- [ ] At least the Codex chat converter, the aggregator and the history tee use SseFrameReader.
- [ ] Existing tests pass with no change in behavior.

_Related:_ transforms-codex-chat#11

---

<a id="ccs-298"></a>

### CCS-298 — Split the 1,244-line Responses→Anthropic stream fn into a state struct + SSE builders

**P2** · Refactor (refactor) · effort **L** · area `transforms-responses-anthropic` (transforms-responses-anthropic) · epic E9 (Architecture refactors) · confidence high

**Where:** `src-tauri/src/proxy/providers/streaming_responses.rs:295-1567`, `src-tauri/src/proxy/providers/streaming_responses.rs:29-34`, `src-tauri/src/proxy/providers/streaming_responses.rs:68-203`, `src-tauri/src/proxy/providers/anthropic_sse.rs:37`

**Problem.** Every Responses-protocol fix lands in one unformatted macro body with shared mutable maps. The handlers cannot be unit-tested without async plumbing, and reviews of this most frequently changed converter are slow and risky. streaming.rs repeats the inline-builder pattern (20 sites).

**Evidence.**

> create_anthropic_sse_stream_from_responses is still one `async_stream::stream!` body from :295 to :1567 (about 1,270 lines), with 48 `yield` sites and 35 inline `format!("event: ...")` strings. CCS-196 added more logic inside it (done-only text at :401-412 and :1269-1318). It does not use AnthropicSseWriter (anthropic_sse.rs:37); a local `fn anthropic_sse(event_name, payload)` helper (:29) is used at only 9 sites.

**Proposal.** 1. Add `anthropic_sse.rs`, mirroring `codex_responses_sse.rs`, with pure builders: message_start, block_start_{text,tool,thinking,redacted}, text/input_json/thinking/signature deltas, block_stop, message_delta, message_stop and error.
2. Move the state into `struct ResponsesToAnthropicState` with `on_event(&mut self, name: &str, data: &Value) -> Vec<Bytes>`, one method per event family (created, content_part/text, refusal, function_call, reasoning, output_item.done, terminal), plus `on_eof()` and `on_transport_error()`.
3. Replace the 7 message_start copies with a single `ensure_message_start()`.
4. Rebuild `responses_json_to_anthropic_sse` (66-201) on the same builders.
5. Reduce the stream wrapper to buffering and decoding only (about 60 lines).

Step 1: a mechanical move pinned by the existing 21 tests plus byte-level snapshots. Step 2: cleanups.

**Acceptance criteria**

- [ ] create_anthropic_sse_stream_from_responses is 80 lines or fewer, and no state method exceeds 120 lines.
- [ ] streaming_responses.rs contains no inline `format!("event:`; every Anthropic event is produced by anthropic_sse.rs builders.
- [ ] All existing streaming_responses tests pass unchanged, and the byte output for each existing fixture is identical before and after the move.
- [ ] New synchronous unit tests drive ResponsesToAnthropicState directly, without a tokio runtime.

_Related:_ transforms-responses-anthropic#2

---

<a id="ccs-299"></a>

### CCS-299 — process_util::output_with_deadline kills only the direct child on timeout; merge it with the process-group helper in misc.rs

**P3** · Fix (reliability) · effort **S** · area `quality-infra` (quality-infra) · epic E8 (Quality and release guardrails) · confidence high

**Where:** `src-tauri/src/process_util.rs:29-61`, `src-tauri/src/commands/misc.rs:33-123`, `src-tauri/src/codex_config.rs:821-845`, `src-tauri/src/services/subscription.rs:146-165`

**Problem.** The npm `codex` command is a Node launcher that starts the platform binary as a child process (Node cannot exec). When it times out, only the Node process is killed, so the stuck native process and two reader threads leak, once per provider switch for as long as the CLI keeps hanging.

**Evidence.**

> On timeout, output_with_deadline does `let _ = child.kill(); let _ = child.wait(); // 读线程不 join：若孙进程仍持有管道，join 会再次阻塞。 return Ok(None);` (process_util.rs:54-58). Grandchildren survive, and the two reader threads stay blocked for as long as the grandchildren hold the pipes. misc.rs has a second implementation that starts the child in its own process group and kills the whole group (`cmd.process_group(0)` ... `kill -9 -- -<pid>` / `taskkill /PID .. /T /F`, misc.rs:33-123). The deadline helper runs `codex debug models --bundled` during provider switches (codex_config.rs:821-845, 5 s timeout, "A CLI stuck on a first-run or update prompt must not block a provider switch") and the macOS `security` keychain reads (subscription.rs:155).

**Proposal.** Move misc.rs's output_with_timeout (process group, tree kill, reader join) into process_util as the only helper, keep the return shape callers need, and switch codex_config, subscription and the misc.rs probes to it.

**Acceptance criteria**

- [ ] Unit test (unix): a command that starts a grandchild sleeping 60 s and then times out leaves no surviving grandchild and returns within about 1 s of the deadline.
- [ ] Only one subprocess-deadline helper remains in the codebase.

_Related:_ eb#21

---

<a id="ccs-300"></a>

### CCS-300 — Keep crash-log backtraces symbolized: stop stripping symbols or archive release symbols

**P3** · Fix (reliability) · effort **S** · area `quality-infra` (quality-infra) · epic E8 (Quality and release guardrails) · confidence high

**Where:** `src-tauri/Cargo.toml:103-109`, `src-tauri/src/panic_hook.rs:77`, `src-tauri/src/panic_hook.rs:134-136`, `.github/workflows/release.yml`

**Problem.** Release binaries have their symbol tables stripped. A panic in the field therefore writes a crash.log (default ~/.cc-switch/crash.log) whose backtrace is mostly `<unknown>` frames with no addresses. Only the panic location survives, and with no archived symbols the stack cannot be resolved afterwards. That defeats the stated reason for keeping panic = "unwind" and makes user-submitted crash logs much less useful.

**Evidence.**

> The release profile is unchanged: `panic = "unwind"` and `strip = "symbols"` (Cargo.toml:108-109). Meanwhile panic_hook.rs:135-136 does `let backtrace = std::backtrace::Backtrace::force_capture(); let backtrace_str = format!("{backtrace}");` and the doc comment promises a full call stack (77). Nothing in .github/workflows handles pdb, dSYM or debuginfo.

**Proposal.** - Measure `strip = "debuginfo"`, which keeps symbol names, against the AppImage/MSI/DMG sizes and adopt it if the increase is acceptable.
- Otherwise keep stripping, but produce split debuginfo/PDB/dSYM files per release and keep them as private workflow artifacts. Log frame addresses together with the module base so stacks can be resolved offline.
- Add a hidden panic trigger, gated behind test-hooks, to verify the result in a release build.

**Acceptance criteria**

- [ ] A deliberate panic in a release build of the chosen configuration writes crash.log frames that include `cc_switch_lib::` function names, or addresses that resolve with the archived symbols.
- [ ] The size change of each installer is recorded in the PR.
- [ ] If stripping remains, every release run keeps matching symbol files.

_Related:_ quality-infra#12

---
