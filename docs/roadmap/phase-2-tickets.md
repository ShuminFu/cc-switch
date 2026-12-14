# CC Switch — next phase tickets

_100 tickets, generated 2026-12-14 from commit `a0bad7a`. See [next-phase-plan.md](./next-phase-plan.md) for goals, milestones and sequencing. Line numbers refer to that commit._

Legend: **P0** data loss / security / crash on a common path · **P1** user-visible bug or major maintainability blocker · **P2** medium · **P3** low. Effort: **S** ≤ ½ day · **M** 1–2 days · **L** 3–5 days · **XL** > 1 week.

## Index

| ID | Title | P | Bucket | Type | Effort | Milestone |
|---|---|---|---|---|---|---|
| [CCS-101](#ccs-101) | Resolve Codex base_url from the active model_provider, not the first text match | P1 | Fix | bug | S | M6 |
| [CCS-102](#ccs-102) | A corrupt settings.json (CCS-032 write block) makes every provider switch, hot switch and failover fail, and the only reset is a dismissible startup toast | P1 | Fix | bug | M | M6 |
| [CCS-103](#ccs-103) | Restoring a .db backup overwrites device-local proxy state; on the next launch stale proxy_live_backup rows are written over the live CLI configs | P1 | Fix | bug | M | M6 |
| [CCS-104](#ccs-104) | Do not re-send a request via the hyper-util fallback after the raw write succeeded | P2 | Fix | bug | S | M6 |
| [CCS-105](#ccs-105) | Classify rectifier-retry failures with categorize_proxy_error instead of a narrow match | P2 | Fix | bug | S | M6 |
| [CCS-106](#ccs-106) | Use cumulative message_delta input when Anthropic server tools enlarge the context | P2 | Fix | bug | S | M6 |
| [CCS-107](#ccs-107) | Send max_completion_tokens for GPT-5-family models in Chat transforms | P2 | Fix | bug | S | M6 |
| [CCS-108](#ccs-108) | Strip billing header and route non-string enums to parametersJsonSchema for Gemini | P2 | Fix | bug | S | M6 |
| [CCS-109](#ccs-109) | Emit exactly one terminal event and never stream deltas into a closed reasoning item | P2 | Fix | bug | S | M6 |
| [CCS-110](#ccs-110) | Normalize replayed tool call ids to Anthropic's id pattern in the Codex bridge | P2 | Fix | bug | S | M6 |
| [CCS-111](#ccs-111) | Route only real SSE responses through stream converters | P2 | Fix | bug | S | M6 |
| [CCS-112](#ccs-112) | Replace lifetime error-rate counters with a sliding window in one atomic breaker state | P2 | Fix | reliability | M | M6 |
| [CCS-113](#ccs-113) | Tear down takeover per app under the switch lock and survive partial restore failures | P2 | Fix | reliability | M | M6 |
| [CCS-114](#ccs-114) | Unify failover enablement and circuit-reset failback behind one FailoverService | P2 | Fix | bug | M | M6 |
| [CCS-115](#ccs-115) | Add TTLs, timeouts and 401 invalidation to Copilot model/endpoint/token caching | P2 | Fix | reliability | M | M6 |
| [CCS-116](#ccs-116) | Parse OpenAI stream chunks leniently (function_call, refusal, reasoning variants) | P2 | Fix | bug | M | M6 |
| [CCS-117](#ccs-117) | Keep distinct id-less Gemini function calls that arrive in separate stream chunks | P2 | Fix | bug | M | M6 |
| [CCS-118](#ccs-118) | Fix Gemini thoughtSignature replay: Part-level placement, fallback and session scoping | P2 | Fix | reliability | M | M6 |
| [CCS-119](#ccs-119) | Map Responses text.format (json_schema) to Chat response_format in the Codex bridge | P2 | Fix | bug | M | M6 |
| [CCS-120](#ccs-120) | Repair orphan tool outputs and unanswered tool calls before sending Chat requests | P2 | Fix | reliability | M | M6 |
| [CCS-121](#ccs-121) | Pin unique response and tool-call ids instead of constant fallbacks in the Chat bridge | P2 | Fix | bug | M | M6 |
| [CCS-122](#ccs-122) | Keep the converted stream alive during inline <think> buffering and keep-alive comments | P2 | Fix | reliability | M | M6 |
| [CCS-123](#ccs-123) | Strip bridge-owned reasoning envelopes before replaying history to native upstreams | P2 | Fix | bug | M | M6 |
| [CCS-124](#ccs-124) | The caller token cannot be viewed, copied or rotated, so LAN, Docker and hand-configured clients can only use the proxy by turning authentication off | P2 | Improve | ux | M | M6 |
| [CCS-125](#ccs-125) | Serve per-request proxy config from an in-memory snapshot instead of SQLite reads | P2 | Improve | performance | M | M6 |
| [CCS-126](#ccs-126) | Expose live circuit-breaker state instead of the stub command and DB-only health | P2 | Improve | improvement | M | M6 |
| [CCS-127](#ccs-127) | Reuse upstream connections on the header-case-preserving raw transport | P2 | Improve | performance | L | M6 |
| [CCS-128](#ccs-128) | Route coding-plan quota by the stored codingPlanProvider instead of re-sniffing base_url | P2 | Fix | bug | S | M7 |
| [CCS-129](#ccs-129) | Read macOS Keychain credentials off the async runtime with a kill-on-timeout | P2 | Fix | reliability | S | M7 |
| [CCS-130](#ccs-130) | Make Codex catalog template lookup tolerant of bad caches and stop console flashes | P2 | Fix | bug | S | M7 |
| [CCS-131](#ccs-131) | Binary backup restore discards the per-install proxy caller token, so taken-over CLIs get 401 until takeover is re-run | P2 | Fix | bug | S | M7 |
| [CCS-132](#ccs-132) | After a sync conflict, auto-sync re-fetches the remote manifest and shows a warning toast on every later DB change | P2 | Fix | bug | S | M7 |
| [CCS-133](#ccs-133) | JSONC writers (OpenCode, OpenClaw, Gemini settings/MCP) use umask permissions for files that hold API keys, a gap in CCS-035 | P2 | Fix | security | S | M7 |
| [CCS-134](#ccs-134) | Warn on and gate plaintext-http WebDAV/S3 endpoints, including the Synology preset | P2 | Fix | security | S | M7 |
| [CCS-135](#ccs-135) | Make env deletion effective: flag Unix process env as non-deletable, broadcast on Windows | P2 | Fix | bug | M | M7 |
| [CCS-136](#ccs-136) | Validate and normalize MCP server specs in McpService before saving or syncing | P2 | Fix | bug | M | M7 |
| [CCS-137](#ccs-137) | CCS-012 remainder: auto-upload's check-then-upload is not atomic (no If-Match / conditional PUT) | P2 | Fix | race | M | M7 |
| [CCS-138](#ccs-138) | CCS-061 remainder: switching Codex/Grok Build drops MCP servers that were never imported, with only a log warning | P2 | Fix | data-loss | M | M7 |
| [CCS-139](#ccs-139) | Run usage commands off the main thread and throttle dashboard refetch storms | P2 | Fix | reliability | M | M7 |
| [CCS-140](#ccs-140) | Disclose and gate deep-link provider side effects: usage script, extra env, activation | P2 | Fix | security | M | M7 |
| [CCS-141](#ccs-141) | Make skill storage migration two-phase and sync_to_app continue past failing skills | P2 | Fix | reliability | M | M7 |
| [CCS-142](#ccs-142) | Let later reads upgrade session-usage rows (Claude in-flight snapshots, Gemini UPSERT) | P2 | Fix | bug | M | M7 |
| [CCS-143](#ccs-143) | Track session-usage sync by byte offset of complete lines, not line counts | P2 | Fix | bug | M | M7 |
| [CCS-144](#ccs-144) | Run skill file ops and session-usage sync off the UI thread with a single-flight guard | P2 | Fix | reliability | M | M7 |
| [CCS-145](#ccs-145) | Use the active Codex model_provider and keep inline config when importing deep links | P2 | Fix | bug | M | M7 |
| [CCS-146](#ccs-146) | Remove providers deleted by a restore from additive-mode live files | P2 | Fix | bug | M | M7 |
| [CCS-147](#ccs-147) | Stage SSOT skill writes atomically and extract them from the 3,150-line skill.rs | P2 | Fix | reliability | L | M7 |
| [CCS-148](#ccs-148) | Quote session-resume commands safely and reuse the cross-platform terminal launcher | P2 | Fix | bug | L | M7 |
| [CCS-149](#ccs-149) | Replace text-parsed usage error contract with structured errorKind/httpStatus fields | P2 | Improve | reliability | M | M7 |
| [CCS-150](#ccs-150) | Enable WAL and shorten global DB lock hold time on the proxy logging path | P2 | Improve | performance | L | M7 |
| [CCS-151](#ccs-151) | Make sync uploads atomic via content-addressed artifacts committed by the manifest | P2 | Improve | reliability | L | M7 |
| [CCS-152](#ccs-152) | Fix inverted transient/auth classification of Codex OAuth and Copilot quota failures | P3 | Fix | bug | S | M7 |
| [CCS-153](#ccs-153) | Stop fabricating 0 balance / 100% usage when vendor responses lack expected fields | P3 | Fix | bug | S | M7 |
| [CCS-154](#ccs-154) | Localize usage-script errors from the effective UI locale instead of a zh fallback | P3 | Fix | i18n | S | M7 |
| [CCS-155](#ccs-155) | Clamp StreamCheckConfig server-side; remove unused batch check and write-only logs | P3 | Fix | reliability | S | M7 |
| [CCS-156](#ccs-156) | Query StepFun international balance on api.stepfun.ai instead of the CN endpoint | P3 | Fix | bug | S | M7 |
| [CCS-157](#ccs-157) | Skip OpenClaw/Hermes section writes and backups when the section value is unchanged | P3 | Fix | reliability | S | M7 |
| [CCS-158](#ccs-158) | Keep the next section's comment banner when replacing a Hermes YAML section | P3 | Fix | bug | S | M7 |
| [CCS-159](#ccs-159) | Unwrap Windows `cmd /c` on Claude MCP import so stored specs stay cross-platform | P3 | Fix | bug | S | M7 |
| [CCS-160](#ccs-160) | Route claude_plugin config.json writes through shared helpers and stop clobbering files | P3 | Fix | reliability | S | M7 |
| [CCS-161](#ccs-161) | CCS-056 remainder: built-in prices deleted before the upgrade reappear once | P3 | Fix | data | S | M7 |
| [CCS-162](#ccs-162) | webdav_sync_save_settings and s3_sync_save_settings still read-modify-write sync settings outside the settings lock | P3 | Fix | race | S | M7 |
| [CCS-163](#ccs-163) | Show rollup data in single-day trends and use a DST-safe local-midnight helper | P3 | Fix | bug | S | M7 |
| [CCS-164](#ccs-164) | Make tray switch/Auto clicks report failures, roll back flags and resync the menu | P2 | Fix | bug | S | M8 |
| [CCS-165](#ccs-165) | Run CLI version probes off async workers with timeouts; fetch only npm dist-tags | P2 | Fix | reliability | S | M8 |
| [CCS-166](#ccs-166) | Persist 'Not set' for the OpenClaw default primary model instead of keeping the old one | P2 | Fix | bug | S | M8 |
| [CCS-167](#ccs-167) | Add Hermes to the session provider filter and derive options from one app registry | P2 | Fix | bug | S | M8 |
| [CCS-168](#ccs-168) | Run live-config sync when only the Hermes config directory changes | P2 | Fix | bug | S | M8 |
| [CCS-169](#ccs-169) | Handle failures of Remove-from-config and Delete in the provider confirm dialog | P2 | Fix | bug | S | M8 |
| [CCS-170](#ccs-170) | Localize hard-coded Chinese names in Gemini, universal and coding-plan presets | P2 | Fix | i18n | S | M8 |
| [CCS-171](#ccs-171) | Restore direct model list when Claude Desktop model mapping is toggled back off | P2 | Fix | bug | S | M8 |
| [CCS-172](#ccs-172) | Reject duplicate OpenCode model IDs and option keys instead of silently overwriting | P2 | Fix | bug | S | M8 |
| [CCS-173](#ccs-173) | Allow saving model prices with more than 4 decimals in PricingEditModal | P2 | Fix | bug | S | M8 |
| [CCS-174](#ccs-174) | Show error and retry in CopilotQuotaFooter instead of hiding it on query failure | P2 | Fix | bug | S | M8 |
| [CCS-175](#ccs-175) | Fix AppImage autostart and deep-link handler paths; reconcile launch-on-startup | P2 | Fix | bug | M | M8 |
| [CCS-176](#ccs-176) | Call the latest onChange in JsonEditor/MarkdownEditor and reconfigure via compartments | P2 | Fix | bug | M | M8 |
| [CCS-177](#ccs-177) | Fix TS/Rust contract drift: unpersisted autoSyncConfirmed, missing update notes | P2 | Fix | bug | M | M8 |
| [CCS-178](#ccs-178) | CCS-019 remainder: editing the current provider during proxy takeover saves the DB row before the live backup and live write | P2 | Fix | bug | M | M8 |
| [CCS-179](#ccs-179) | Sync <html lang> with the UI language and unify language/locale mapping helpers | P2 | Fix | i18n | M | M8 |
| [CCS-180](#ccs-180) | Route universal-provider sync and delete through ProviderService current-provider rules | P2 | Fix | bug | M | M8 |
| [CCS-181](#ccs-181) | Preserve unknown or unparseable provider meta instead of defaulting and re-saving it | P2 | Fix | bug | M | M8 |
| [CCS-182](#ccs-182) | Keep Add Provider form state across tab switches and confirm before discarding edits | P2 | Fix | bug | M | M8 |
| [CCS-183](#ccs-183) | Expose Grok Build failover settings and derive proxy app lists from one registry | P2 | Fix | bug | M | M8 |
| [CCS-184](#ccs-184) | Keep AboutSection install/update locks alive across remounts to block concurrent runs | P2 | Fix | reliability | M | M8 |
| [CCS-185](#ccs-185) | Move blocking commands off the UI thread and periodic sync loops off async workers | P2 | Fix | reliability | L | M8 |
| [CCS-186](#ccs-186) | Block deep-link import when config merge fails instead of offering a doomed Import | P3 | Fix | bug | S | M8 |
| [CCS-187](#ccs-187) | Silence cancelled-export toast and stop reusing selectFileFailed for unrelated errors | P3 | Fix | ux | S | M8 |
| [CCS-188](#ccs-188) | Startup sweep deletes any 24-hour-old claude_*.json in the shared system temp dir | P3 | Fix | bug | S | M8 |
| [CCS-189](#ccs-189) | Each reload of a corrupt settings.json writes another .corrupt-<ts> copy | P3 | Fix | bug | S | M8 |
| [CCS-190](#ccs-190) | Provider launcher script interpolates paths into double-quoted trap and echo lines instead of single-quoting them | P3 | Fix | security | S | M8 |
| [CCS-191](#ccs-191) | Keep credentials out of Gemini/OpenCode/OpenClaw common-config snippets | P3 | Fix | security | S | M8 |
| [CCS-192](#ccs-192) | Align @tauri-apps npm packages with Tauri crates before CLI mismatch check fails builds | P2 | Fix | bug | S | M9 |
| [CCS-193](#ccs-193) | Test that rollup_and_prune preserves every dashboard aggregate across the cutoff | P2 | Improve | testing | M | M9 |
| [CCS-194](#ccs-194) | Add unit tests for config-transforming form hooks and an extracted submit/meta builder | P2 | Improve | testing | M | M9 |
| [CCS-195](#ccs-195) | Add a Responses stream conformance checker and history-store eviction tests | P2 | Improve | testing | M | M9 |
| [CCS-196](#ccs-196) | Add protocol-contract validators to all Responses/Anthropic stream converter tests | P2 | Improve | testing | M | M9 |
| [CCS-197](#ccs-197) | Return structured key-based command errors and resolve backend locale in one place | P2 | Refactor | i18n | L | M9 |
| [CCS-198](#ccs-198) | Split UsageScriptModal into a template registry and drop stale credentials on switch | P2 | Refactor | refactor | L | M9 |
| [CCS-199](#ccs-199) | Introduce a single vendor registry and stable preset ids shared by all 7 preset catalogs | P2 | Refactor | refactor | L | M9 |
| [CCS-200](#ccs-200) | Split forward() into stages and a table-driven header policy that strips identity headers | P2 | Refactor | refactor | L | M9 |

## M6 · Proxy and protocol correctness II

<a id="ccs-101"></a>

### CCS-101 — Resolve Codex base_url from the active model_provider, not the first text match

**P1** · Fix (bug) · effort **S** · area `transforms-codex-chat` (transforms-codex-chat) · epic E5 (Protocol transforms) · confidence high

**Where:** `src-tauri/src/proxy/providers/codex.rs:654-700`, `src-tauri/src/proxy/providers/codex.rs:566`, `src-tauri/src/codex_config.rs`, `src-tauri/src/proxy/forwarder.rs:856`, `src-tauri/src/grok_config.rs:199-201`

**Problem.** The first text match of `base_url = "` wins, which can be:
- a commented-out line (`# base_url = "https://old..."`);
- an inactive [model_providers.x] section listed earlier;
- a substring hit such as `chatgpt_base_url = "..."`.

The forwarder then sends every Codex request, with the active provider's API key, to that other host. This exposes the credential and can use the wrong model and billing. Stream checks also probe the wrong host.

The opposite case fails too. `base_url="..."` or an aligned `base_url  = "..."` is valid TOML but is not found, so every request fails with ConfigError.

Routing (codex_provider_uses_chat_completions) uses the canonical parser, so the protocol choice and the destination can disagree.

**Evidence.**

> CodexAdapter::extract_base_url still falls back to a substring scan: `if let Some(start) = config_str.find("base_url = \"") {` (codex.rs:688), and likewise for single quotes (:694). This runs after grok_config::extract_base_url, which needs a Grok models.default table (`Some(extract_model_config(config_toml)?.base_url)`). The canonical crate::codex_config::extract_codex_base_url is used at codex.rs:566, but not here. The forwarder still calls `adapter.extract_base_url(provider)?` (forwarder.rs:856).

**Proposal.** Replace both find() fallbacks with crate::codex_config::extract_codex_base_url(config_str). Keep the Grok parser only if a Grok-shaped config can legitimately reach CodexAdapter.

Add tests for:
- a commented base_url above the active one;
- an inactive provider section listed first;
- assignments with no spaces or with aligned spacing;
- single-quoted literal strings.

**Acceptance criteria**

- [ ] A config with `# base_url = "https://old"` before the active provider's base_url resolves to the active URL.
- [ ] With model_provider = "b" and [model_providers.a] listed before [model_providers.b], the result is b's base_url.
- [ ] `base_url="https://x/v1"` and `base_url   = "https://x/v1"` resolve instead of returning ConfigError.
- [ ] For every fixture, extract_base_url and codex_provider_uses_chat_completions read the same URL.

_Related:_ transforms-codex-chat#3

---

<a id="ccs-102"></a>

### CCS-102 — A corrupt settings.json (CCS-032 write block) makes every provider switch, hot switch and failover fail, and the only reset is a dismissible startup toast

**P1** · Fix (bug) · effort **M** · area `app-shell-commands` (app-shell-commands) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src-tauri/src/settings.rs:858`, `src-tauri/src/settings.rs:1170`, `src-tauri/src/services/provider/mod.rs:3027`, `src-tauri/src/services/proxy/hot_switch.rs:438`, `src-tauri/src/proxy/failover_switch.rs:104`, `src/hooks/useStartupChecks.ts:143`

**Problem.** One unparseable settings.json (e.g. a hand edit) silently disables provider switching from the main window and tray, proxy hot switching and automatic failover, for the whole session. If the user closes the toast there is no way to reset short of restarting the app. Earlier the app ran on defaults and could still switch.

**Evidence.**

> write_settings_to_path refuses every write while SETTINGS_LOAD_FAILURE is set (`if let Some(failure) = load_failure { return Err(AppError::localized("settings.load_failed_write_blocked", ...)) }`). set_current_provider goes through mutate_settings -> save_settings_file, and CCS-019's commit_current_provider calls `crate::settings::set_current_provider(app_type, Some(id))?` inside write_live_then_commit, so the live write is rolled back and the switch fails. hot_switch_provider_inner does the same (`if let Err(error) = crate::settings::set_current_provider(&app_type_enum, Some(provider_id))` -> rollback), and FailoverSwitchManager calls hot_switch_provider. The only UI that calls reset_settings_after_load_failure is a toast with `duration: Infinity, closeButton: true` in useStartupChecks; nothing else in src/ references it.

**Proposal.** Do not route current-provider persistence through the blocked settings.json path while a load failure is pending: keep current_provider_* in memory (or rely on the DB is_current) and skip the settings write instead of failing the commit. Also add a persistent banner or a Settings entry that shows the failure and offers Reset / Open backup, and expose get_settings_load_failure there.

**Acceptance criteria**

- [ ] With a corrupt settings.json, switching a Claude provider from the UI and from the tray succeeds and the DB is_current row changes; settings.json stays byte-identical.
- [ ] Proxy hot switch and failover still work with a pending load failure (Rust test).
- [ ] After the startup toast is dismissed, the failure and a Reset action are still reachable from the Settings page.
- [ ] A Vitest test covers the persistent banner.

_Related:_ new#1

---

<a id="ccs-103"></a>

### CCS-103 — Restoring a .db backup overwrites device-local proxy state; on the next launch stale proxy_live_backup rows are written over the live CLI configs

**P1** · Fix (bug) · effort **M** · area `sync-backup-deeplink` (sync-backup-deeplink) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Where:** `src-tauri/src/database/backup.rs:798`, `src-tauri/src/database/backup.rs:843`, `src-tauri/src/services/provider/live.rs:1259`, `src-tauri/src/bootstrap/background.rs:173`, `src-tauri/src/services/proxy/restore.rs:586`, `src-tauri/src/database/sync_policy.rs:35`

**Problem.** Restoring a backup made while the proxy was on (a) leaves the live configs out of sync with the restored current provider, which is the cross-provider backfill bug CCS-011 was meant to fix, and (b) on the next start replaces the user's current live CLI configs with the content from when the backup was taken. That can bring back old API keys and endpoints and lose edits made since.

**Evidence.**

> restore_from_backup copies the whole staged DB into main (`Backup::new(&staged_conn, &mut main_conn)` ... `step(-1)`) and never calls restore_tables / restore_proxy_config_local_columns / restore_device_local_settings, unlike import_sql_string_inner. So proxy_live_backup (LocalOnly{preserve:true}) and proxy_config.enabled come from the backup. Periodic backups are taken while takeover is active, so they often hold proxy_live_backup rows. After the restore, CCS-011's sync_current_provider_for_app_respecting_takeover sees `has_live_backup` and only rewrites the backup row instead of the live file. On the next launch spawn_startup_tasks runs `if has_backups || live_taken_over { recover_from_crash() }`, and restore_live_configs writes the old snapshots to ~/.claude/settings.json, Codex auth/config and the Gemini .env.

**Proposal.** Apply the same device-local preservation in restore_from_backup as in SQL import: before the swap, snapshot proxy_live_backup, proxy_config local columns and DeviceSecret settings from the current DB and write them back into the staged DB. Alternatively, drop proxy_live_backup rows whose app is not taken over in the live file. Add proxy_live_backup to an explicit restore policy in sync_policy.rs.

**Acceptance criteria**

- [ ] Restoring a backup that contains proxy_live_backup rows onto a device with no takeover leaves the live configs equal to the restored current provider; the next launch makes no crash-recovery write.
- [ ] Restoring onto a device with takeover active keeps that device's proxy_live_backup and proxy_config.enabled.
- [ ] Integration test in tests/import_export_sync.rs covers both cases.

_Related:_ new#2

---

<a id="ccs-104"></a>

### CCS-104 — Do not re-send a request via the hyper-util fallback after the raw write succeeded

**P2** · Fix (bug) · effort **S** · area `proxy-pipeline` (proxy-pipeline) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/proxy/hyper_client.rs:339-386`, `src-tauri/src/proxy/hyper_client.rs:538-557`, `src-tauri/src/proxy/hyper_client.rs:817-821`, `src-tauri/src/proxy/hyper_client.rs:59-76`, `src-tauri/src/proxy/hyper_client.rs:686-697`

**Problem.** Suppose an Anthropic-format relay receives the request, starts generating (billable), then resets the connection or returns an unparseable response. CC Switch silently POSTs the same prompt again to the same provider. The user is billed twice, latency can double (fresh timeout budget), and the forwarder's failover and circuit breaker never see the first failure. Behind a TLS-inspecting corporate CA installed in the OS store, the raw path passes TLS but the fallback fails certificate validation. A transient error then shows up as a confusing certificate error.

**Evidence.**

> Fallback still fires on any non-timeout raw error, including errors after write_all/flush succeeded ('Response parse failed' at 821). hyper_client.rs:369-380:
> if proxy_url.is_some() { return Err(e); }
> if matches!(e, ProxyError::Timeout(_)) { return Err(e); }
> log::warn!("[HyperClient] Raw write failed, falling back to hyper-util: {e}");
> Fallback connector still `.with_webpki_roots()` (66) while global_tls_connector loads native certs (693-694).

**Proposal.** Already done in phase 1: see note. Remaining scope: Phase-tag raw errors so only pre-write failures fall back (or drop the fallback); build the fallback connector from the same webpki+native root store.

Original proposal: Tag raw errors by phase (connect/TLS/write vs. after-write) and fall back only for pre-write failures. Alternatively, drop the fallback and let the forwarder's retry loop decide. Share a single deadline between attempts (timeout_at). Build the fallback connector from the same root store as global_tls_connector.

**Acceptance criteria**

- [ ] A mock upstream that reads the request and closes the socket without responding receives exactly one request. The forwarder reports a retryable ForwardFailed and moves to the next provider.
- [ ] Any fallback attempt is bounded by the remaining time of the original deadline.
- [ ] The fallback client trusts the same roots (webpki plus native) as the raw TLS connector.

_Related:_ proxy-pipeline#8

---

<a id="ccs-105"></a>

### CCS-105 — Classify rectifier-retry failures with categorize_proxy_error instead of a narrow match

**P2** · Fix (bug) · effort **S** · area `proxy-resilience` (proxy-resilience) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/proxy/forwarder.rs:320-328`, `src-tauri/src/proxy/forwarder.rs:785-800`, `src-tauri/src/proxy/forwarder.rs:220-317`, `src-tauri/src/proxy/forwarder.rs:2286-2345`, `src-tauri/src/proxy/thinking_rectifier.rs:100-103`

**Problem.** Typical case: a conversation moves to provider B and carries thinking signatures that B rejects with a 400. The signature rectifier strips them and retries B, and B answers 429 (rate limit) or 401/403 (expired key or quota). Without the rectifier, that error would fail over to C and count against B's breaker. On the rectifier path it goes straight back to the user, B is not charged, and the request fails even though C was healthy.

**Evidence.**

> After the CCS-092 state-machine refactor the narrow match moved into is_provider_side_error (forwarder.rs:322-328): `ProxyError::Timeout(_) | ProxyError::ForwardFailed(_) => true, ProxyError::UpstreamError { status, .. } => *status >= 500, ... _ => false`, used at 789; otherwise `return AttemptOutcome::Stop(error);` (799). categorize_proxy_error (2286) treats 401/403/404/408/409/429, AuthError, ConfigError, TransformError as Retryable. RectifierPipeline::plan still evaluates triggers for every error (no 400/422 gate), and 'invalid request' catch-all remains (thinking_rectifier.rs:103).

**Proposal.** Replace the local match in handle_rectifier_retry_failure with `self.categorize_proxy_error(&retry_err, provider) == ErrorCategory::Retryable` (this keeps the Codex-official 401/403 exception). Optionally only evaluate the rectifier triggers for UpstreamError 400/422, so 5xx bodies never cause the history to be rewritten. Leave the CCH-aligned 'invalid request' catch-all as is unless a separate decision is made.

**Acceptance criteria**

- [ ] Test: a rectifier retry that returns UpstreamError 429 moves on to the next provider and records a failure for the current one.
- [ ] Test: a rectifier retry that returns 400 is still returned to the client without failover.
- [ ] Test: a 502 whose body contains 'invalid request' does not trigger the signature rectifier.

_Related:_ proxy-resilience#4

---

<a id="ccs-106"></a>

### CCS-106 — Use cumulative message_delta input when Anthropic server tools enlarge the context

**P2** · Fix (bug) · effort **S** · area `proxy-resilience` (proxy-resilience) · epic E4 (Proxy runtime and failover) · confidence medium

**Where:** `src-tauri/src/proxy/usage/parser.rs:172-192`, `src-tauri/src/proxy/usage/parser.rs:837-870`

**Problem.** Claude Code requests that run server-side web search are logged with the input count from before the search. This under-reports input tokens, often by several thousand per search, along with the cost. Search request fees are not tracked at all.

**Evidence.**

> parser.rs:177-180: `let should_use_delta_input = input > 0 && (usage.input_tokens == 0 || input < usage.input_tokens || (input_from_delta && input <= usage.input_tokens));` and test test_claude_stream_keeps_start_when_delta_input_is_larger (838) still pins the larger delta being ignored. No server_tool_use handling in src-tauri/src/proxy.

**Proposal.** When the delta usage carries `server_tool_use` (or, more generally, when the provider is native Anthropic), treat the delta's input and cache fields as authoritative even if they are larger. Keep the current smaller-wins heuristic only for the compatible providers it was written for. Optionally record server_tool_use.web_search_requests in TokenUsage so it can be priced later.

**Acceptance criteria**

- [ ] Test: message_start input 2,679 plus message_delta {input_tokens: 10,682, server_tool_use: {web_search_requests: 1}} parses to input 10,682.
- [ ] The existing tests for smaller delta input (compatible providers) still pass.
- [ ] The test at parser.rs:1002 is limited to the case without server tools.

_Related:_ proxy-resilience#7

---

<a id="ccs-107"></a>

### CCS-107 — Send max_completion_tokens for GPT-5-family models in Chat transforms

**P2** · Fix (bug) · effort **S** · area `transforms-anthropic-gemini-copilot` (transforms-anthropic-gemini-copilot) · epic E5 (Protocol transforms) · confidence medium

**Where:** `src-tauri/src/proxy/providers/transform.rs:52-56`, `src-tauri/src/proxy/providers/transform.rs:63-70`, `src-tauri/src/proxy/providers/transform.rs:175-183`, `src-tauri/src/proxy/providers/transform_codex_chat.rs:289-296`, `src-tauri/src/proxy/providers/transform.rs:1960-1990`

**Problem.** If Claude Code is mapped to gpt-5, gpt-5.1 or gpt-5-codex on an openai_chat provider (OpenAI or Azure Chat Completions), every request sends `max_tokens`. OpenAI rejects that parameter for reasoning models and asks for max_completion_tokens, so the provider fails every request even though reasoning_effort is already mapped correctly.

**Evidence.**

> The rule is still o-series only: `if is_openai_o_series(model) { result["max_completion_tokens"] = v.clone(); } else { result["max_tokens"] = v.clone();` (transform.rs:178-182). supports_reasoning_effort covers gpt-5+. transform_codex_chat.rs:290 repeats the o-series-only check. Tests cover only o1, o3-mini and o4-mini.

**Proposal.** Add requires_max_completion_tokens(model), defined as supports_reasoning_effort(model) (o-series plus gpt-5 and later), and use it in both transform.rs and transform_codex_chat.rs. Add table tests for gpt-5, gpt-5.1, gpt-5-codex, gpt-4o and a non-OpenAI model.

**Acceptance criteria**

- [ ] anthropic_to_openai with model gpt-5, gpt-5.1 or gpt-5-codex emits max_completion_tokens and no max_tokens.
- [ ] gpt-4o and non-OpenAI model ids keep max_tokens.
- [ ] transform_codex_chat uses the same shared predicate, covered by a test.

_Related:_ transforms-anthropic-gemini-copilot#10

---

<a id="ccs-108"></a>

### CCS-108 — Strip billing header and route non-string enums to parametersJsonSchema for Gemini

**P2** · Fix (bug) · effort **S** · area `transforms-anthropic-gemini-copilot` (transforms-anthropic-gemini-copilot) · epic E5 (Protocol transforms) · confidence medium

**Where:** `src-tauri/src/proxy/providers/transform_gemini.rs:325-347`, `src-tauri/src/proxy/providers/transform.rs:14-19`, `src-tauri/src/proxy/providers/gemini_schema.rs:111`, `src-tauri/src/proxy/providers/gemini_schema.rs:174`

**Problem.** Claude Code's per-request billing line becomes the first tokens of Gemini's systemInstruction. Gemini's implicit prefix caching then never hits, which raises cost and latency for every long session, and the attribution metadata is sent upstream. Separately, an MCP tool that declares {"type":"integer","enum":[1,2,3]} is sent through `parameters`, whose Schema.enum accepts strings only. Every request fails with 400 while that tool is enabled.

**Evidence.**

> collect_system_texts still copies text unchanged (`texts.push(text.to_string());`, :328). There is no billing-header strip in transform_gemini.rs (no 'billing' match). gemini_schema.rs still allows `"enum"` in the restricted `parameters` channel without a type check (:111), and to_gemini_schema copies it as-is (:174).

**Proposal.** Apply strip_leading_anthropic_billing_header to the first system text in collect_system_texts, in both the string form and the first array block, as transform.rs:143-151 already does. In object_requires_parameters_json_schema, route to parametersJsonSchema when an enum has non-string values or when format is outside Gemini's Schema subset (enum, date-time, int32, int64, float, double). Add tests for both.

**Acceptance criteria**

- [ ] A system prompt whose first line is the billing header produces a systemInstruction without that line; later occurrences are kept.
- [ ] A tool with {"type":"integer","enum":[1,2]} is sent through parametersJsonSchema.
- [ ] Tools with string enums still use `parameters`, and existing tests pass.

_Related:_ transforms-anthropic-gemini-copilot#9

---

<a id="ccs-109"></a>

### CCS-109 — Emit exactly one terminal event and never stream deltas into a closed reasoning item

**P2** · Fix (bug) · effort **S** · area `transforms-codex-chat` (transforms-codex-chat) · epic E5 (Protocol transforms) · confidence medium

**Where:** `src-tauri/src/proxy/providers/streaming_codex_chat.rs:763-778`, `src-tauri/src/proxy/providers/streaming_codex_chat.rs:968-995`, `src-tauri/src/proxy/providers/streaming_codex_chat.rs:876-882`, `src-tauri/src/proxy/providers/streaming_codex_chat.rs:352-366`, `src-tauri/src/proxy/providers/streaming_codex_anthropic.rs:490-494`

**Problem.** Two terminal events for one response break the Responses stream contract. Depending on the Codex version, a turn that already completed, and whose tool calls may have run, is reported as failed and retried. CC Switch also logs it as a failure. The trigger (an error after [DONE]) is uncommon.

Reasoning that arrives after the reasoning item has closed is streamed into the closed item. It is missing from response.completed.output and from Codex's stored history. It is therefore never replayed to providers that need reasoning_content to stay continuous.

The Anthropic converter already guards the first case and tests it (test_error_after_message_stop_does_not_emit_second_terminal_event).

**Evidence.**

> failed_event_with_error still has no completed guard: `fn failed_event_with_error(&mut self, error: Value) -> Bytes { self.completed = true; ...` (:772-777). [DONE] returns `(state.finalize(), false)` (:980), so reading continues, and a later error chunk (:992-993) or a transport Err (:877) appends response.failed. push_reasoning_delta checks only `if !self.reasoning.added {` (:355) and not `reasoning.done`.

**Proposal.** - Make failed_event return Option and do nothing once the response is completed, as in the Anthropic converter.
- Stop reading, or ignore frames, after [DONE] has finalized the response.
- When reasoning arrives after reasoning.done, open a new reasoning item with a fresh output_index and id (for example rs_{resp}_{n}) instead of reusing the closed one.
- Port the Anthropic regression test.

**Acceptance criteria**

- [ ] [DONE] followed by an error frame or a transport error yields exactly one terminal event (response.completed).
- [ ] reasoning, then tool_call, then reasoning yields two reasoning items. Each has added, delta and done in order, with no delta after its done.
- [ ] response.completed.output contains all of the streamed reasoning text.

_Related:_ transforms-codex-chat#9

---

<a id="ccs-110"></a>

### CCS-110 — Normalize replayed tool call ids to Anthropic's id pattern in the Codex bridge

**P2** · Fix (bug) · effort **S** · area `transforms-responses-anthropic` (transforms-responses-anthropic) · epic E5 (Protocol transforms) · confidence medium

**Where:** `src-tauri/src/proxy/providers/transform_codex_anthropic.rs:515-611`, `src-tauri/src/proxy/providers/transform_codex_chat.rs:1608-1613`

**Problem.** Anthropic requires tool_use.id to match ^[a-zA-Z0-9_-]+$. If a session's tool calls came from a Chat provider whose ids contain '.' or ':', switching or failing over to an Anthropic-format provider makes every later request fail with a non-retryable 400 ("tool_use.id: String should match pattern"). The session cannot continue on that provider.

**Evidence.**

> Historical call_ids are still copied verbatim into `"id": call_id` (transform_codex_anthropic.rs:554, 576, 598) and `"tool_use_id": call_id` (:609). The Chat bridge still passes the upstream id through with `.filter(|v| !v.is_empty())...unwrap_or_else(|| format!("call_{index}"))` (transform_codex_chat.rs:1608-1613). Nothing under proxy/ sanitizes tool ids.

**Proposal.** 1. Add `fn anthropic_safe_tool_id(id: &str) -> Cow<str>`. Ids that already match the pattern are returned unchanged.
2. Otherwise replace invalid characters with '_' and append '_' plus 8 hex digits of a stable hash of the original id, so distinct ids cannot collide.
3. Apply it to tool_use.id for function_call, custom_tool_call and tool_search_call, and to tool_result.tool_use_id, before drop_incomplete_tool_turns pairs them.
4. No reverse mapping is needed: Codex keeps its original ids, and the new tool_use ids Anthropic returns are already valid.

**Acceptance criteria**

- [ ] History with call_id `functions.shell:0` converts to a tool_use/tool_result pair whose ids are identical and match ^[a-zA-Z0-9_-]+$.
- [ ] Two ids that differ only in invalid characters map to different Anthropic ids.
- [ ] Already-valid ids (call_…, toolu_…) are byte-identical after conversion, and the existing 67 transform tests pass.

_Related:_ transforms-responses-anthropic#5

---

<a id="ccs-111"></a>

### CCS-111 — Route only real SSE responses through stream converters

**P2** · Fix (bug) · effort **S** · area `proxy-pipeline` (proxy-pipeline) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/proxy/handlers.rs`

**Problem.** JSON answers to stream requests take the stream path and rely on converter fallbacks.

**Evidence.**

> CCS-047 partial: the handler sends every 2xx response to a stream:true request through the stream converter, even when upstream answered with application/json.

**Proposal.** Pick the converter by response content-type (text/event-stream vs JSON) and convert JSON answers with the non-stream path, re-emitting as SSE when the client asked for a stream.

**Acceptance criteria**

- [ ] Test: stream:true + JSON upstream response is converted correctly
- [ ] Test: stream:true + SSE upstream still streams

_Related:_ x#9

---

<a id="ccs-112"></a>

### CCS-112 — Replace lifetime error-rate counters with a sliding window in one atomic breaker state

**P2** · Fix (reliability) · effort **M** · area `proxy-resilience` (proxy-resilience) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/proxy/circuit_breaker.rs:95-112`, `src-tauri/src/proxy/circuit_breaker.rs:255-340`, `src-tauri/src/proxy/circuit_breaker.rs:472-479`, `src-tauri/src/proxy/provider_router.rs:248-256`

**Problem.** The error-rate trip rule loses effectiveness as lifetime successes accumulate: after 1,000 successes, an F,F,F,S failure pattern needs thousands of requests to trip. Rarely, a request admitted under an earlier state finishing late can free a probe slot or count toward closing in a later HalfOpen period.

**Evidence.**

> Error rate still uses lifetime counters reset only in transition_to_closed (477-478): `let total = self.total_requests.load(...); let failed = self.failed_requests.load(...); if total >= config.min_requests {` (320-323). State/last_opened_at/config are still separate tokio RwLocks (97-109), and record_success/record_failure snapshot `let state = *self.state.read().await;` (256, 283). provider_router.rs:248-256 still builds CircuitBreakerConfig by struct literal although `impl From<&AppProxyConfig>` exists (circuit_breaker.rs:58).

**Proposal.** Already done in phase 1: see note. Remaining scope: Sliding-window error rate, single-mutex state, and use CircuitBreakerConfig::from in provider_router.

Original proposal: Hold all breaker state in one `std::sync::Mutex<Inner>`; every operation is O(1) and never awaits. Inner holds:
- state, opened_at and an epoch: u64
- the consecutive counters and half_open_in_flight
- a fixed-size outcome ring (for example, the last 20 results) or a time-bucketed window, used for the error rate

allow_request returns a permit tagged with the epoch, and record or release calls ignore permits from older epochs. Build configs with `CircuitBreakerConfig::from(&app_config)` instead of the duplicated struct literal. Keep the public API so ProviderRouter callers do not change; this pairs naturally with the permit-guard ticket.

**Acceptance criteria**

- [ ] Test: after 1,000 recorded successes, a repeating F,F,F,S pattern opens the breaker within one window's worth of requests.
- [ ] Test: a probe from epoch 1 that completes after the breaker reopened and entered HalfOpen again (epoch 2) does not free a second concurrent probe slot.
- [ ] Test: a stale success does not close a breaker that is currently Open.
- [ ] CircuitBreaker no longer uses tokio RwLocks, and the 4 existing breaker tests pass.

_Related:_ proxy-resilience#3

---

<a id="ccs-113"></a>

### CCS-113 — Tear down takeover per app under the switch lock and survive partial restore failures

**P2** · Fix (reliability) · effort **M** · area `proxy-service` (proxy-service) · epic E4 (Proxy runtime and failover) · confidence medium

**Where:** `src-tauri/src/services/proxy/lifecycle.rs:165-200`, `src-tauri/src/services/proxy/lifecycle.rs:205-230`, `src-tauri/src/services/proxy/restore.rs:52-81`, `src-tauri/src/services/proxy/restore.rs:586-597`, `src-tauri/src/services/proxy/takeover.rs:183-203`, `src-tauri/src/services/proxy/hot_switch.rs:338-391`, `src-tauri/src/bootstrap/background.rs:175-187`

**Problem.** 1. Stop when one app fails to restore, for example because ~/.gemini/.env cannot be written. Claude and Codex are restored, but every app keeps enabled=1 and its backup. The UI shows all apps taken over while the server is stopped, and the next launch takes over again the apps the user just turned off.
2. A manual provider switch that lands between one app's restore and delete_all sees has_backup and rewrites the Claude live config to 127.0.0.1. The backup is then deleted, so Claude Code points at a stopped listener until the next launch.
3. A failover hot switch during profile apply can interleave the same way, because the profile path does not take the lock.

**Evidence.**

> restore_live_configs locks per app (restore.rs:80) and joins errors, but stop_with_restore does `self.restore_live_configs().await?;` (lifecycle.rs:172) before clearing flags, then `self.db.delete_all_live_backups()` unlocked (186-189); same in stop_with_restore_keep_state (212, 219-222) and recover_from_crash (restore.rs:588, 591-594). disable_takeover_for_app_sync still `futures::executor::block_on(self.restore_live_config_for_app_with_fallback_inner(app_type))` without the switch lock (takeover.rs:187). Startup only logs recover failure (background.rs:177-178) then restores takeover.

**Proposal.** Add teardown_app(app, mode). Under that app's switch lock it restores the live config, deletes that app's backup, and, depending on mode, clears that app's enabled flag through a column setter. It returns a result per app.

stop_with_restore, stop_with_restore_keep_state and recover_from_crash then loop over the supported apps, continue past errors, clear only what succeeded, and return an error naming the apps that failed. Remove delete_all_live_backups from production paths.

Make disable_takeover_for_app_sync take the same lock, either with blocking_lock from the sync path or by making apply_profile async.

**Acceptance criteria**

- [ ] Test with the Gemini restore forced to fail: stop_with_restore returns an error naming gemini. Claude and Codex end with enabled=0 and no backup; Gemini keeps enabled=1 and its backup.
- [ ] Test: while hot_switch_provider for claude holds the lock, teardown waits. The final state is either the proxy live config with a backup or the restored live config without one, never the proxy live config without a backup.
- [ ] delete_all_live_backups has no production callers.

_Related:_ proxy-service#5

---

<a id="ccs-114"></a>

### CCS-114 — Unify failover enablement and circuit-reset failback behind one FailoverService

**P2** · Fix (bug) · effort **M** · area `proxy-service` (proxy-service) · epic E4 (Proxy runtime and failover) · confidence medium

**Where:** `src-tauri/src/tray.rs:543-565`, `src-tauri/src/commands/failover.rs:163-178`, `src-tauri/src/commands/proxy.rs:271-345`, `src-tauri/src/database/dao/failover.rs:31`, `src-tauri/src/database/dao/providers.rs:28`

**Problem.** If Tray Auto cannot switch to P1 (for example, P1 is an official provider), auto_failover stays on: retries, timeouts and failover apply while the old provider is still in use, and a stray entry is left in the queue. Resetting the circuit of a recovered P1 never switches back to it for providers that were never reordered (sort_index missing or tied). When the DB and local current provider disagree (for example after a DB sync), the comparison uses the wrong provider. With ties, the main list and the queue can show different P1s.

**Evidence.**

> Tray Auto still writes `set_proxy_flags_sync(app_type_str, true, true)?` (tray.rs:555) before `switch_proxy_target` (559) with no rollback, while commands/failover.rs:163-178 switches first. reset_circuit_breaker uses `db.get_current_provider(&app_type)` (commands/proxy.rs ~301), compares raw sort_index `if let (Some(restored), Some(current)) = (restored_order, current_order) { if restored < current {` (~322-323), and builds a fresh `FailoverSwitchManager::new(db.clone())` (~338). Tie order: failover queue `ORDER BY COALESCE(sort_index, 999999), id ASC` vs providers `..., created_at ASC, id ASC`.

**Proposal.** Create a FailoverService in services/failover.rs with:
- enable(app) and disable(app)
- queue_position(app, id): the index in get_failover_queue order, not the raw sort_index
- on_circuit_reset(app, id): uses the effective current provider and the server's FailoverSwitchManager, exposed through ProxyService
Make the tray, commands/failover.rs and reset_circuit_breaker call it. Order queue ties by created_at, then id, to match the provider list.

**Acceptance criteria**

- [ ] Test: enabling through the tray path with a failing P1 switch leaves auto_failover_enabled=0 and removes the auto-added queue entry.
- [ ] Test: two queue providers with sort_index None. Resetting the breaker of queue[0] while the current provider is queue[1] switches to queue[0].
- [ ] Queue order matches provider-list order for providers whose sort_index is equal or missing.
- [ ] FailoverSwitchManager::new is called only where the server is constructed.

_Related:_ proxy-service#6

---

<a id="ccs-115"></a>

### CCS-115 — Add TTLs, timeouts and 401 invalidation to Copilot model/endpoint/token caching

**P2** · Fix (reliability) · effort **M** · area `transforms-anthropic-gemini-copilot` (transforms-anthropic-gemini-copilot) · epic E5 (Protocol transforms) · confidence medium

**Where:** `src-tauri/src/proxy/providers/copilot_auth.rs:800-819`, `src-tauri/src/proxy/providers/copilot_auth.rs:982-1014`, `src-tauri/src/proxy/providers/copilot_auth.rs:317-322`, `src-tauri/src/proxy/providers/copilot_auth.rs:675`, `src-tauri/src/proxy/forwarder.rs:2205`

**Problem.** - Copilot models that are added or renamed are not seen until restart, so requests silently fall back to another model in the family.
- If /copilot_internal/user fails (GHES, rate limits), every request repeats that HTTP call, one at a time.
- A single hung control-plane call can block that account's traffic for up to 10 minutes while it holds the refresh or endpoint lock.
- A token revoked early, or affected by clock skew, keeps producing 401s until it expires locally.
- Ignoring slow_down risks GitHub throttling the device flow.

**Evidence.**

> Timeouts are fixed: `const COPILOT_HTTP_TIMEOUT ... from_secs(30)` (copilot_auth.rs:92) is applied to every manager request. The model cache still has no TTL: `if let Some(cached) = models.get(account_id) { return Ok(cached.clone()); }` (:807-810), while forwarder.rs:2205 still promises a '5 min 缓存过期'. An endpoint lookup failure returns `copilot_api_base(&domain)` without caching it (:1011). `refresh_in` is still `#[allow(dead_code)]` (:320). `"slow_down" => Err(CopilotAuthError::AuthorizationPending)` (:675). No code invalidates the Copilot token after a 401.

**Proposal.** Already done in phase 1: see note. Remaining scope: Model-list TTL (or fix the misleading doc comment), negative caching for a failed endpoint lookup, use of refresh_in and server time, token invalidation on an upstream 401, and slow_down back-off.

Original proposal: - Add a 5-minute TTL to the models cache, matching the forwarder doc, and serve the stale list if a refresh fails.
- Cache endpoint-lookup failures for about 60 s.
- Set explicit 10-20 s timeouts on every copilot_auth HTTP call.
- Schedule token refresh from refresh_in and the server-provided expiry.
- Add invalidate_token(account) and call it from the forwarder on an upstream 401, then retry once.
- Return slow_down as its own error so the poller adds 5 s to its interval.

**Acceptance criteria**

- [ ] A model list older than the TTL is refetched, and a failed refetch returns the stale list.
- [ ] After an endpoint lookup fails, get_api_endpoint calls within the negative-cache window make no HTTP request.
- [ ] Every HTTP request in copilot_auth.rs has an explicit timeout of 30 s or less.
- [ ] A 401 from the Copilot API clears that account's cached token, and the next request fetches a new one.

_Related:_ transforms-anthropic-gemini-copilot#12

---

<a id="ccs-116"></a>

### CCS-116 — Parse OpenAI stream chunks leniently (function_call, refusal, reasoning variants)

**P2** · Fix (bug) · effort **M** · area `transforms-anthropic-gemini-copilot` (transforms-anthropic-gemini-copilot) · epic E5 (Protocol transforms) · confidence high

**Where:** `src-tauri/src/proxy/providers/streaming.rs:18-66`, `src-tauri/src/proxy/providers/streaming.rs:223-239`, `src-tauri/src/proxy/providers/streaming.rs:315-319`

**Problem.** 1. A relay that streams legacy delta.function_call ends with stop_reason tool_use and zero tool_use blocks, which stalls the Claude Code agent loop.
2. delta.refusal text is dropped, so the user gets an empty reply that looks successful.
3. Some chunks are discarded whole, with their text, tool arguments or finish_reason. This happens when a chunk has both reasoning keys (serde duplicate-field error), an object-valued reasoning, a tool_call without index, a choice without delta, or null numeric usage fields.
4. Empty reasoning strings open a new thinking block around every text delta.

**Evidence.**

> Delta is still a strict struct: `#[serde(default, alias = "reasoning_content")] reasoning: Option<String>`, `StreamChoice.delta: Delta` is required and `DeltaToolCall.index: usize` has no default. Parse failures still drop the chunk silently: `Err(_) => DataOutcome::Events(Vec::new())` (:238). There is no function_call or refusal handling in streaming.rs. The reasoning branch `if let Some(reasoning) = &choice.delta.reasoning {` (:316) still has no empty-string guard, while the text branch does (:322).

**Proposal.** Parse each chunk as serde_json::Value, or use lenient deserializers, and extract fields through shared helpers:
- extract_reasoning_field_text for reasoning;
- an array-position fallback like merge_tool_call_delta for tool calls;
- refusal mapped to text;
- delta.function_call mapped to a tool call at index 0.
Skip empty reasoning. Log unparseable chunks at warn with a counter instead of dropping them silently.

**Acceptance criteria**

- [ ] A streamed legacy delta.function_call produces a tool_use block with the function name and arguments, and stop_reason tool_use.
- [ ] A chunk with both `reasoning` and `reasoning_content` produces exactly one thinking delta and still emits its `content`; so does a chunk with only `reasoning_details`.
- [ ] tool_calls deltas without `index` are assembled by array position instead of being dropped.
- [ ] Chunks with `"reasoning": ""` create no thinking blocks, and delta.refusal text appears in a text block.

_Related:_ transforms-anthropic-gemini-copilot#4

---

<a id="ccs-117"></a>

### CCS-117 — Keep distinct id-less Gemini function calls that arrive in separate stream chunks

**P2** · Fix (bug) · effort **M** · area `transforms-anthropic-gemini-copilot` (transforms-anthropic-gemini-copilot) · epic E5 (Protocol transforms) · confidence medium

**Where:** `src-tauri/src/proxy/providers/streaming_gemini.rs:102-197`, `src-tauri/src/proxy/providers/streaming_gemini.rs:153-164`, `src-tauri/src/proxy/providers/streaming_gemini.rs:339-358`

**Problem.** Gemini API SSE chunks are normally incremental: each chunk carries only new parts. If a model emits two id-less functionCalls in consecutive chunks, the second (position 0 in its chunk) overwrites the first. Claude Code then receives one tool_use, the first call never runs, and the shadow turn records the wrong set of calls. Text has a related problem: an incremental chunk that happens to start with everything emitted so far (accumulated "**", next chunk "**Note**") is treated as cumulative and loses its prefix.

**Evidence.**

> merge_tool_call_snapshots still assumes cumulative chunks (comment at :106-107) and merges id-less calls by position: `None => tool_call_snapshots.get(position).filter(|existing| match existing.id.as_deref() { Some(id) => is_synthesized_tool_call_id(id), None => true })`. The text path still uses `let is_cumulative = visible_text.starts_with(&accumulated_text);` (:340).

**Proposal.** Decide the stream mode from structure instead of guessing. Treat a chunk as cumulative only when its parts extend the previous chunk's parts (same leading entries); otherwise append. Merge an id-less incoming call into an existing slot only when the names match and the args are equal or a prefix extension. Add regression tests for parallel calls split across incremental chunks and for repeated-prefix text.

**Acceptance criteria**

- [ ] Two consecutive chunks, each with one id-less functionCall with different args, produce two tool_use blocks with distinct ids, and both are recorded in the shadow turn.
- [ ] Existing cumulative-snapshot tests still pass.
- [ ] Incremental text chunks "**" then "**Note**" are emitted as "****Note**".

_Related:_ transforms-anthropic-gemini-copilot#7

---

<a id="ccs-118"></a>

### CCS-118 — Fix Gemini thoughtSignature replay: Part-level placement, fallback and session scoping

**P2** · Fix (reliability) · effort **M** · area `transforms-anthropic-gemini-copilot` (transforms-anthropic-gemini-copilot) · epic E5 (Protocol transforms) · confidence medium

**Where:** `src-tauri/src/proxy/providers/transform_gemini.rs:761-771`, `src-tauri/src/proxy/providers/streaming_gemini.rs:212`, `src-tauri/src/proxy/providers/streaming_gemini.rs:227`, `src-tauri/src/proxy/forwarder.rs:1235-1242`, `src-tauri/src/proxy/handlers.rs:409-415`, `src-tauri/src/proxy/handlers.rs:573-579`, `src-tauri/src/proxy/providers/gemini_shadow.rs:119`

**Problem.** 1. Tool turns converted from client content send functionCall.thoughtSignature. Gemini's FunctionCall has no such field, so the signature is ignored or the request is rejected.
2. After an app restart, LRU eviction, or a switch to a Gemini provider in the middle of a tool loop, the current turn's functionCalls carry no signature. Gemini 3 models reject the request for the missing thought_signature until the user starts a new turn.
3. Every request without a client session id creates a shadow session that is never read, and it evicts real sessions from the 200-entry LRU.

**Evidence.**

> The signature still goes inside functionCall: `if let Some(sig) = thought_signature_by_id.get(id) { function_call["thoughtSignature"] = json!(sig); } parts.push(json!({ "functionCall": function_call }));` (transform_gemini.rs:767-771). Shadow parts put it on the Part (`part["thoughtSignature"]`, streaming_gemini.rs:212/227). Requests read the shadow only when `self.session_client_provided.then_some(...)` (forwarder.rs:1240), but responses always record under `Some(ctx.session_id.clone())` (handlers.rs:414, 578). There is no fallback signature, and the LRU limit is `Self::with_limits(200, 64)`.

**Proposal.** - Put signatures on the Part, next to functionCall.
- On Gemini 3 models, if the first functionCall of the trailing tool turn has no known signature, send Google's documented validator-bypass placeholder (e.g. skip_thought_signature_validator; check the current docs) and make it configurable.
- Record shadow turns only when the session id is client-provided, using the same Option the forwarder already computes.

**Acceptance criteria**

- [ ] Converting a tool_use whose signature is known but not replayed from shadow puts the signature in parts[i].thoughtSignature and not in functionCall.thoughtSignature.
- [ ] With an empty shadow store and a gemini-3 model, the first functionCall of the trailing tool turn carries the fallback signature, and earlier turns are unchanged.
- [ ] A request without a client-provided session id leaves the number of sessions in the shadow store unchanged.

_Related:_ transforms-anthropic-gemini-copilot#8

---

<a id="ccs-119"></a>

### CCS-119 — Map Responses text.format (json_schema) to Chat response_format in the Codex bridge

**P2** · Fix (bug) · effort **M** · area `transforms-codex-chat` (transforms-codex-chat) · epic E5 (Protocol transforms) · confidence medium

**Where:** `src-tauri/src/proxy/providers/transform_codex_chat.rs:23-38`, `src-tauri/src/proxy/providers/transform_codex_chat.rs:320-324`

**Problem.** `codex exec --output-schema` sends the schema as text.format = {type: json_schema, name, schema, strict}. The chat bridge drops it silently. Automation that parses the final message as JSON then receives free-form text, with no warning or error.

**Evidence.**

> EXTRA_CHAT_PASSTHROUGH_FIELDS still lists only the Chat name `"response_format"` (:31). Non-test code never reads body["text"] or contains `json_schema`. Every `get("text")` hit reads a content part (531, 805, 1090, 1149, 1520).

**Proposal.** Translate text.format:
- json_schema becomes response_format {type: json_schema, json_schema: {name, schema, strict}}.
- json_object becomes {type: json_object}.
- text is omitted.

Only send json_schema when a provider capability allows it; define that capability next to the reasoning config in codex.rs. Otherwise downgrade to json_object and append the schema to the system message. When json_object is not supported either, put the schema in the prompt only. Log each downgrade.

**Acceptance criteria**

- [ ] For capable providers, text.format json_schema produces response_format.json_schema with the same name, schema and strict values.
- [ ] For providers without json_schema support, the schema text is added to the system message and no unsupported field is sent.
- [ ] Requests without text.format are unchanged.

_Related:_ transforms-codex-chat#10

---

<a id="ccs-120"></a>

### CCS-120 — Repair orphan tool outputs and unanswered tool calls before sending Chat requests

**P2** · Fix (reliability) · effort **M** · area `transforms-codex-chat` (transforms-codex-chat) · epic E5 (Protocol transforms) · confidence medium

**Where:** `src-tauri/src/proxy/providers/transform_codex_chat.rs:640-684`, `src-tauri/src/proxy/providers/transform_codex_chat.rs:282-285`, `src-tauri/src/proxy/providers/transform_codex_anthropic.rs:275`, `src-tauri/src/proxy/providers/transform_codex_anthropic.rs:808`

**Problem.** When a client sends previous_response_id with only tool outputs and the in-memory history cache misses (restart, 512-response eviction, ambiguous call id), or when a compacted/resumed history starts mid tool turn, the Chat request contains a role:tool message with no preceding tool_calls or an unanswered tool_calls. OpenAI-compatible providers reject this with 400, and because the same history is resent each turn the session stays broken until restarted. Full-history Codex sessions are not affected in the common case.

**Evidence.**

> function_call_output, custom_tool_call_output and tool_search_output each still push `{"role": "tool", "tool_call_id": call_id, ...}` unconditionally (transform_codex_chat.rs:648-652, 665-669, 680-684). No orphan or unanswered-tool repair runs in responses_to_chat_completions_with_reasoning. The Anthropic sibling still calls `drop_incomplete_tool_turns(&mut messages);` (transform_codex_anthropic.rs:275).

**Proposal.** Add a final repair_tool_pairing(&mut messages) pass in responses_to_chat_completions_with_reasoning:
- A tool message whose tool_call_id is not declared by the immediately preceding assistant tool_calls group is converted into a user message ('Tool result for call <id>: ...') or dropped.
- A tool_calls entry that gets no result before the next non-tool message is removed. If that leaves the assistant message empty, drop the message. Alternatively, append a synthetic 'aborted' tool result.
- Log the counts at debug level.

Model the tests on the Anthropic bridge's drop_incomplete_tool_turns.

**Acceptance criteria**

- [ ] Input [function_call_output(call_x)] with an empty cache produces no role:tool message without a matching preceding tool_calls id.
- [ ] function_call(call_a) with no output, followed by a user message, produces a request with no unanswered tool_calls.
- [ ] Correctly paired histories are byte-identical before and after the pass.

_Related:_ transforms-codex-chat#5

---

<a id="ccs-121"></a>

### CCS-121 — Pin unique response and tool-call ids instead of constant fallbacks in the Chat bridge

**P2** · Fix (bug) · effort **M** · area `transforms-codex-chat` (transforms-codex-chat) · epic E5 (Protocol transforms) · confidence medium

**Where:** `src-tauri/src/proxy/providers/streaming_codex_chat.rs:97`, `src-tauri/src/proxy/providers/streaming_codex_chat.rs:140-142`, `src-tauri/src/proxy/providers/streaming_codex_chat.rs:657`, `src-tauri/src/proxy/providers/transform_codex_chat.rs:1608-1613`, `src-tauri/src/proxy/providers/transform_codex_chat.rs:1639`, `src-tauri/src/proxy/providers/transform_codex_chat.rs:1848-1855`, `src-tauri/src/proxy/providers/codex_chat_history.rs:202-241`

**Problem.** (1) **Empty id in a prelude chunk.** Azure content-filter prelude chunks carry `"id": ""`. response.created then has id `resp_`, while response.completed has the real id. The history tee records each call twice: under `resp_` (shared by every such response) and under the real id. unique_call therefore treats every call as ambiguous, and the fallback for requests without previous_response_id (used by subagents) never restores anything.

(2) **No id at all.** Upstreams that omit id give every response the id resp_ccswitch. All sessions' calls merge into one cache entry. While all traffic shares that id, eviction never removes the entry, because prune counts response ids only. lookup deep-clones the entry on every request. Memory and per-request cost therefore grow for as long as the tray app runs.

(3) **No tool-call ids.** Id-less tool calls become call_0 and call_1 in every turn. Under a shared response id, the cache overwrites call_0 across sessions. enrich_call_item_from_cache can then attach another turn's reasoning_content, or restore another turn's call for an orphan output.

**Evidence.**

> There is still no empty-id guard: `if let Some(id) = chunk.get("id").and_then(|v| v.as_str()) { self.response_id = response_id_from_chat_id(Some(id)); }` (streaming_codex_chat.rs:140-142). The `model` field on the next line does have one. The constants remain: `response_id: "resp_ccswitch"` (:97), `let id = id.unwrap_or("ccswitch");` (transform_codex_chat.rs:1849), `format!("call_{key}")` (:657), `format!("call_{index}")` (1613) and `"call_0"` (1639).

**Proposal.** - Choose the response id once, before response.created: the first non-empty upstream id, or else resp_{uuid}. Never change it mid-stream, and ignore empty ids. Apply the same rule to model and created.
- Synthesize tool-call ids as call_{uuid simple}, following transform_gemini.rs synthesize_tool_call_id.
- In CodexChatHistoryStore, also bound the total number of cached calls (or bytes), not just the number of responses.
- Make lookup clone only the requested call ids rather than the whole previous entry.

**Acceptance criteria**

- [ ] A stream whose first chunk has `"id": ""` emits the same response id in response.created and response.completed.
- [ ] Two upstream streams without ids yield distinct response ids and distinct call ids.
- [ ] Inserting more than the configured call or byte limit under one response id evicts the oldest calls (new prune test).
- [ ] lookup copies only the requested call ids (covered by a unit test on CachedLookup contents).

_Related:_ transforms-codex-chat#7

---

<a id="ccs-122"></a>

### CCS-122 — Keep the converted stream alive during inline <think> buffering and keep-alive comments

**P2** · Fix (reliability) · effort **M** · area `transforms-codex-chat` (transforms-codex-chat) · epic E5 (Protocol transforms) · confidence medium

**Where:** `src-tauri/src/proxy/providers/streaming_codex_chat.rs:270-280`, `src-tauri/src/proxy/providers/streaming_codex_chat.rs:953-964`, `src-tauri/src/proxy/response_processor.rs:716-730`, `src-tauri/src/proxy/handlers.rs:992`

**Problem.** For upstreams that inline <think>...</think> in content, the converted stream is silent for the whole thinking phase. With auto-failover enabled, the 120s idle timeout then aborts a healthy stream with an error; this is not a failover, because headers are already sent. Keep-alive comments sent before the first data chunk are swallowed, so the 60s first-byte timeout can fire on queued or slow-prefill upstreams. Users see no reasoning progress, and the rescan cost is quadratic in the length of the thinking.

**Evidence.**

> Inline think content is still buffered with no output: `InlineThinkMode::Reasoning => { self.inline_think.buffer.push_str(delta); self.drain_complete_inline_think() }`, and the drain returns `Vec::new()` until split_leading_think_block matches, rescanning the whole buffer each time. Comment-only blocks still return `(Vec::new(), false)` (:953-964). The idle and first-byte timeouts still wrap the converted stream (`tokio::time::timeout(duration, stream.next())`, response_processor.rs:726).

**Proposal.** In Reasoning mode, stream the reasoning incrementally. Emit reasoning_summary_text deltas for the buffered text, except a tail that could be the start of </think> (at most len('</think>')-1 bytes). Remember a scan offset so the close tag is searched only in new bytes.

Forward upstream SSE comment frames, or emit `: keep-alive`, so that downstream timers and Codex see that the stream is alive.

Keep the existing split of reasoning and answer when </think> arrives.

**Acceptance criteria**

- [ ] A stream of `<think>`, then 10,000 small deltas, then `</think>answer` emits reasoning deltas progressively, and the final reasoning text equals the think body.
- [ ] A close tag split across deltas (`</thi` + `nk>`) is detected, and no tag fragment leaks into the reasoning or the text.
- [ ] An upstream `: keep-alive` frame produces a downstream frame in the same poll.
- [ ] Scanning cost is linear: the close-tag search starts at the previous offset.

_Related:_ transforms-codex-chat#8

---

<a id="ccs-123"></a>

### CCS-123 — Strip bridge-owned reasoning envelopes before replaying history to native upstreams

**P2** · Fix (bug) · effort **M** · area `transforms-responses-anthropic` (transforms-responses-anthropic) · epic E5 (Protocol transforms) · confidence medium

**Where:** `src-tauri/src/proxy/providers/transform_codex_anthropic.rs:25`, `src-tauri/src/proxy/providers/transform_codex_anthropic.rs:66-94`, `src-tauri/src/proxy/providers/reasoning_bridge.rs:11-46`, `src-tauri/src/proxy/providers/adapter.rs:43`, `src-tauri/src/proxy/forwarder.rs:2307`, `src-tauri/src/proxy/thinking_rectifier.rs:26`

**Problem.** A Codex session that ran on an Anthropic-format provider and later reaches an openai_responses provider or the official ChatGPT provider replays reasoning items whose encrypted_content OpenAI cannot verify. The move can come from a takeover hot-switch, a cross-format failover or `codex resume`. The resulting 400 is NonRetryable, so the session cannot continue on that provider until the user switches back or starts a new conversation. On the Claude side, every later request to native Anthropic costs one failed call plus a rectifier retry that also strips genuine thinking.

**Evidence.**

> The private prefixes still exist: `ANTHROPIC_THINKING_ENCRYPTED_PREFIX: &str = "ccswitch-anthropic-thinking-v1:"` and `OPENAI_REASONING_ITEM_PREFIX = "ccswitch-openai-reasoning-v1:"`. They are referenced only by the encoders and decoders. No passthrough path strips them, and the code never matches `invalid_encrypted_content`. A 400 is still categorized NonRetryable (forwarder.rs:2307). The Anthropic-side cleanup still relies on the signature rectifier after the failure.

**Proposal.** 1. Move both envelope codecs into reasoning_bridge.rs as their single owner, with `is_bridge_envelope(&str)`.
2. Add `strip_bridge_reasoning_items(&mut Value) -> usize`. It removes input[] reasoning items whose encrypted_content starts with the Anthropic bridge prefix. Once the unsigned-thinking ticket lands, it also removes items with bridge-generated ids such as `rs_ccsw_…`.
3. Call it in the forwarder for AppType::Codex requests that are neither codex_responses_to_anthropic nor codex_responses_to_chat, i.e. openai_responses providers and the official ChatGPT provider.
4. For Claude requests whose resolved api_format is native `anthropic`, drop thinking/redacted_thinking blocks whose signature or data carries `ccswitch-openai-reasoning-v1:`. If that leaves the last assistant tool_use turn without a leading thinking block while thinking is enabled, apply the same rule as thinking_rectifier::should_remove_top_level_thinking. Otherwise Anthropic still returns 'Expected thinking…' and the rectifier retries.
5. Log removed counts at debug level. Add unit tests for both strip helpers and a forwarder-level cross-format switch test.

**Acceptance criteria**

- [ ] A Codex request whose input contains a reasoning item with encrypted_content starting with `ccswitch-anthropic-thinking-v1:` reaches an openai_responses or Codex OAuth upstream without that item; the order of the remaining items is preserved.
- [ ] Genuine OpenAI reasoning items (no bridge prefix) are forwarded byte-identical.
- [ ] A Claude request routed to native Anthropic contains no thinking block whose signature starts with `ccswitch-openai-reasoning-v1:`, and no thinking-signature rectifier retry is triggered.
- [ ] Unit tests cover both strip helpers, and a forwarder-level test simulates an Anthropic-format → OpenAI-format provider switch.

_Related:_ transforms-responses-anthropic#1

---

<a id="ccs-124"></a>

### CCS-124 — The caller token cannot be viewed, copied or rotated, so LAN, Docker and hand-configured clients can only use the proxy by turning authentication off

**P2** · Improve (ux) · effort **M** · area `proxy-pipeline` (proxy-pipeline) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/proxy/caller_auth.rs:63`, `src/components/proxy/ProxyPanel.tsx:469`, `src/i18n/locales/en.json:2586`, `src-tauri/src/proxy/caller_auth.rs:161`

**Problem.** Users who point OpenCode, OpenClaw, Hermes, scripts or containers at the router by hand must either dig the token out of ~/.claude/settings.json or enable 'allow unauthenticated callers', which turns off CCS-023's protection for every caller. A leaked token cannot be revoked.

**Evidence.**

> host_allowed explicitly supports `host.docker.internal` and LAN binds, and the exposedWarning string says other devices 'can use your configured providers if they obtain the caller token'. But no Tauri command or UI returns the token (grep for caller_token in src/ finds only the allowUnauthenticatedCallers toggle). get_or_create_token has no rotate counterpart.

**Proposal.** Add get_proxy_caller_token and rotate_proxy_caller_token commands. Rotation regenerates the token and re-runs takeover for the active apps. In ProxyPanel, show a masked token with copy and rotate buttons next to the compatibility toggle, and link to it from the exposed-bind warning.

**Acceptance criteria**

- [ ] ProxyPanel shows a masked token with a working copy button.
- [ ] Rotate changes the token and rewrites every taken-over live file; the old token gets 401 and the new one 200 (Rust test).
- [ ] The invoke/generate_handler contract test lists the new commands.

_Related:_ new#4

---

<a id="ccs-125"></a>

### CCS-125 — Serve per-request proxy config from an in-memory snapshot instead of SQLite reads

**P2** · Improve (performance) · effort **M** · area `proxy-pipeline` (proxy-pipeline) · epic E4 (Proxy runtime and failover) · confidence medium

**Where:** `src-tauri/src/proxy/handler_context.rs:98-108`, `src-tauri/src/proxy/provider_router.rs:37-95`, `src-tauri/src/proxy/provider_router.rs:248-256`, `src-tauri/src/proxy/provider_router.rs:283-286`, `src-tauri/src/database/dao/providers.rs:20-108`, `src-tauri/src/proxy/handler_context.rs:99-108`, `src-tauri/src/proxy/provider_router.rs:43-95`, `src-tauri/src/proxy/provider_router.rs:283-300`, `src-tauri/src/database/dao/providers.rs:71-77`, `src-tauri/src/database/mod.rs:120-125`

**Problem.** With 30 providers configured, every request runs about 40 SQLite statements and 60 JSON parses while holding the app-wide DB mutex. Claude Code issues several requests per user turn, plus parallel sub-agent traffic. This blocks a tokio worker and serialises concurrent proxy requests against UI commands, usage queries and cloud-sync writes. It adds latency before the first upstream byte, and the cost scales with provider count.

**Evidence.**

> Per request: handler_context.rs:101-108 reads get_proxy_config_for_app plus rectifier/optimizer/copilot configs. select_providers reads proxy config again (provider_router.rs:43), then `let all_providers = self.db.get_all_providers(app_type)?;` (53) and get_failover_queue (58). record_outcome reads it a third time (283). get_all_providers holds lock_conn! (providers.rs:24) and runs the per-provider endpoints query (75-76). No snapshot/ArcSwap cache exists.

**Proposal.** Add a ProxyConfigSnapshot to ProxyState: per-app proxy config, rectifier/optimizer configs, ordered failover providers and the current provider. Hold it behind ArcSwap/RwLock and rebuild it lazily when a generation counter changes. Bump the counter from the existing SQLite update hook (database/mod.rs:83-91, which already receives table names) for the providers, provider_endpoints, proxy_config, failover_queue and settings tables. Pass the circuit threshold from the snapshot into record_result. Move health upserts and usage/error logging to spawn_blocking or a background writer channel.

Also covers: Cut per-request SQLite work in provider selection, health recording and usage logging (proxy-resilience#10)

**Acceptance criteria**

- [ ] Steady-state requests perform zero SQLite reads for configuration, verified by a counting test hook or trace logs.
- [ ] Editing a provider, the failover queue or the proxy config takes effect on the next proxied request (test: update via the DAO, then route a request).
- [ ] record_result no longer reads proxy_config, and usage/health writes do not run on the request's async task.
- [ ] With failover on, a request runs at most 3 SQLite statements before the upstream call (checked with a counting hook or the rusqlite trace).
- [ ] After the first success, further successful requests write nothing to provider_health.
- [ ] Config changes made through the existing commands take effect on the next request (test).

_Related:_ proxy-pipeline#12, proxy-resilience#10

---

<a id="ccs-126"></a>

### CCS-126 — Expose live circuit-breaker state instead of the stub command and DB-only health

**P2** · Improve (improvement) · effort **M** · area `proxy-resilience` (proxy-resilience) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/commands/proxy.rs:386-397`, `src-tauri/src/proxy/provider_router.rs:209-224`, `src-tauri/src/proxy/provider_router.rs:283-286`, `src-tauri/src/database/dao/proxy.rs:663`, `src/lib/query/failover.ts:89`

**Problem.** Error-rate trips, HalfOpen, success_threshold and leaked-permit states never appear in the UI. Users cannot tell why a provider is being skipped or when it will next be probed, and the DB health flag can disagree with actual routing. Diagnosing failover problems, including the stuck-permit bug, means reading logs.

**Evidence.**

> commands/proxy.rs:393-396: `// 目前先返回 None，后续可以通过 ProxyService 暴露接口来实现 let _ = (state, provider_id, app_type); Ok(None)`. Router method still `#[allow(dead_code)]` (210), used only by tests. useCircuitBreakerStats (failover.ts:89) unused. DB health `let healthy = if failures >= failure_threshold { 0 } else { 1 };` (dao/proxy.rs:663); record_outcome fallback `Err(_) => 5` (provider_router.rs:285) vs breaker default.

**Proposal.** Implement get_circuit_breaker_stats through ProxyService, ProxyServer and ProviderRouter, the same chain reset_provider_circuit_breaker already uses (server.rs:398-404). Add half_open_in_flight and seconds_until_half_open to CircuitBreakerStats, and show the state with a countdown in ProviderCard and ProxyPanel using the existing hook. Write the DB health flag on breaker transitions instead of running a separate consecutive-failure rule, and use CircuitBreakerConfig::default() as the only fallback.

**Acceptance criteria**

- [ ] get_circuit_breaker_stats returns Some(stats) for a provider that has served traffic while the proxy runs, and None when the proxy is stopped.
- [ ] The provider card shows Open or HalfOpen with the time until the next probe.
- [ ] A breaker opened by the error-rate rule shows as unhealthy in the UI.

_Related:_ proxy-resilience#9

---

<a id="ccs-127"></a>

### CCS-127 — Reuse upstream connections on the header-case-preserving raw transport

**P2** · Improve (performance) · effort **L** · area `proxy-pipeline` (proxy-pipeline) · epic E4 (Proxy runtime and failover) · confidence medium

**Where:** `src-tauri/src/proxy/hyper_client.rs:481-562`, `src-tauri/src/proxy/hyper_client.rs:788-823`, `src-tauri/src/proxy/forwarder.rs:1861-1866`

**Problem.** Each Claude Code request to an overseas relay pays 1 RTT for TCP and 1-2 RTT for TLS (plus 1 RTT for CONNECT) before the request is sent. That is typically 150-600 ms from mainland China or through a proxy. It repeats for every tool-loop step, title generation and sub-agent call, and costs extra TLS CPU on both ends. Relays with per-connection rate limits also see many short-lived connections.

**Evidence.**

> Raw path still dials a fresh connection every request: `tokio::net::TcpStream::connect((host, port))` (hyper_client.rs:517), then TLS handshake, then a throwaway `hyper::client::conn::http1::Builder::new().preserve_header_case(true).handshake(...)` (797-800) whose sender is dropped. No pool. forwarder.rs:1862-1863 still says reqwest is used for non-Anthropic formats to avoid 'raw TCP/TLS path 每次请求都重新握手'.

**Proposal.** Keep a small idle pool of raw connections per (scheme, host, port, proxy). After a keep-alive response body has been fully read, recover the IO via hyper's Connection::without_shutdown()/into_parts() and return it to the pool. Evict on error or idle timeout (e.g. 90s). Alternatively, evaluate sending through the pooled hyper-util client with the server-side HeaderCaseMap extension (already passed in extensions), and verify the wire bytes match the raw path. Gate either option with a wire-capture test.

**Acceptance criteria**

- [ ] Two sequential requests to the same mock upstream on the raw path result in exactly one accepted TCP connection.
- [ ] A wire-capture test shows pooled requests keep exactly the same header case and order as the current raw path.
- [ ] A connection whose response was not fully read or carried Connection: close is never reused.

_Related:_ proxy-pipeline#13

---

## M7 · Data, sync and integration safety

<a id="ccs-128"></a>

### CCS-128 — Route coding-plan quota by the stored codingPlanProvider instead of re-sniffing base_url

**P2** · Fix (bug) · effort **S** · area `integrations-quota` (integrations-quota) · epic E6 (Security and integrations) · confidence high

**Where:** `src-tauri/src/services/coding_plan.rs:25-46`, `src-tauri/src/services/coding_plan.rs:1271-1301`, `src-tauri/src/commands/provider.rs:529-538`, `src/components/UsageScriptModal.tsx:573-591`, `src/components/UsageScriptModal.tsx:771`, `src/components/UsageScriptModal.tsx:1048`

**Problem.** Take a Claude provider pointed at a local gateway (for example http://127.0.0.1:4000) or a relay, with a Kimi or MiniMax key. The user picks 'Kimi For Coding', or accepts the pre-selected 'kimi', and the button shows as selected, yet every query returns 'Unknown coding plan provider'. In the other direction, any base_url that merely contains 'zenmux' is routed to ZenMux and the inference URL is fetched with a GET, whatever vendor the user picked. The Rust substring table and the TypeScript regex table also have to be kept in sync by hand.

**Evidence.**

> get_coding_plan_quota only honors the explicit id for zhipu_team (`.map(|p| p.eq_ignore_ascii_case("zhipu_team"))`, coding_plan.rs:1283-1285), then `let provider = match detect_provider(base_url) { ... None => return Ok(coding_plan_not_found("Unknown coding plan provider"))` (1297-1300). Modal Test path still forwards `isZhipuTeam ? script.codingPlanProvider : undefined` (UsageScriptModal.tsx:588) while the saved path passes the id (provider.rs:529).

**Proposal.** Add CodingPlanProvider::resolve(explicit_id, base_url). A known id wins. For vendors with regional hosts (zhipu, minimax), base_url only picks the region, with a documented default (or a CN-then-EN retry on 401). detect_provider is used only when the id is None or unknown. Make UsageScriptModal pass codingPlanProvider for every vendor, so Test and the saved query take the same route.

**Acceptance criteria**

- [ ] get_coding_plan_quota with base_url "http://127.0.0.1:4000/anthropic" and coding_plan_provider Some("kimi") calls the Kimi endpoint, verified through an injectable URL, instead of returning 'Unknown coding plan provider'.
- [ ] With coding_plan_provider None, routing is identical to today's detect_provider (regression tests for every current host).
- [ ] A contract test enumerates all six frontend ids and asserts that each maps to a backend variant.

_Related:_ integrations-quota#5

---

<a id="ccs-129"></a>

### CCS-129 — Read macOS Keychain credentials off the async runtime with a kill-on-timeout

**P2** · Fix (reliability) · effort **S** · area `integrations-quota` (integrations-quota) · epic E6 (Security and integrations) · confidence medium

**Where:** `src-tauri/src/services/subscription.rs:116-160`, `src-tauri/src/services/subscription.rs:496-520`, `src-tauri/src/services/subscription.rs:825-850`, `src-tauri/src/services/subscription.rs:1282-1360`, `src/lib/query/subscription.ts:83-94`

**Problem.** On macOS, when a Codex or Gemini keychain item's ACL does not trust /usr/bin/security (keyring/keytar-written items), or when the keychain is locked, `security -w` blocks on a SecurityAgent prompt. The quota query then never resolves and a tokio worker stays blocked. With autoQuery enabled, each background poll can block another worker. Even without a prompt, a synchronous fork/exec runs on an async worker.

**Evidence.**

> All three keychain reads still use blocking `std::process::Command::new("security")...output()` (subscription.rs:133, 510, 839) called synchronously from `pub async fn get_subscription_quota` (1282; calls at 1285, 1315, 1357). No spawn_blocking/timeout/kill in the file (only reqwest .timeout). Frontend still polls with refetchIntervalInBackground (subscription.ts:93).

**Proposal.** Run the read_*_credentials calls inside tokio::task::spawn_blocking. Spawn `security` through tokio::process::Command with kill_on_drop, wrapped in tokio::time::timeout(5 s). On timeout, fall back to the file source if there is one; otherwise return a deterministic error such as 'Keychain access timed out – allow CC Switch in Keychain Access'. Optionally remember a denied or timed-out keychain read for the session so the user is not prompted again on every poll.

**Acceptance criteria**

- [ ] `rg` shows no std::process::Command::output() call on an async path in subscription.rs.
- [ ] With an injected slow keychain program (a test seam, for example `sleep 10`), get_subscription_quota returns within about 5 s with a deterministic keychain-timeout error, and the child process is killed.
- [ ] When the keychain read times out but ~/.codex/auth.json exists, the credentials from the file are used.

_Related:_ integrations-quota#6

---

<a id="ccs-130"></a>

### CCS-130 — Make Codex catalog template lookup tolerant of bad caches and stop console flashes

**P2** · Fix (bug) · effort **S** · area `live-config-codex-gemini-grok` (live-config-codex-gemini-grok) · epic E2 (Live config, MCP, skills and sessions) · confidence high

**Where:** `src-tauri/src/codex_config.rs:635-644`, `src-tauri/src/codex_config.rs:806-841`, `src-tauri/src/codex_config.rs:866-883`, `src-tauri/src/codex_config.rs:913-918`, `src-tauri/src/commands/misc.rs:19`

**Problem.** A truncated or reformatted ~/.codex/models_cache.json, for example after Codex is killed mid-write, makes every switch to a Codex chat-proxy provider with a modelCatalog fail, even though the CLI or the bundled static template would work. On Windows, where cc-switch is a GUI-subsystem app, each such switch without a cache starts codex.exe or its npm shim and flashes a console window. A CLI that hangs, for example on a first-run or update prompt, blocks the switch with no timeout.

**Evidence.**

> Cache parse error is still fatal and short-circuits fallbacks: `let catalog: Value = serde_json::from_str(&text).map_err(|e| AppError::json(&path, e))?;` (642) and `if let Some(template) = load_codex_model_template_from_cache()? {` (868). CLI spawn has no CREATE_NO_WINDOW, timeout or memo: `Command::new(&candidate).args(["debug", "models", "--bundled"]).output()` (809-811). Still used for every ProxyChat catalog write (`CodexCatalogToolProfile::ProxyChat => load_codex_model_catalog_template()?`, 917).

**Proposal.** - Treat cache read and parse errors as a miss: log a warning and fall through to the CLI and then the static template.
- Memoize the resolved template (OnceLock, or a Mutex keyed by the cache file's mtime) so the CLI runs at most once per process.
- Spawn the CLI with CREATE_NO_WINDOW on Windows (share the constant through a small process util) and a deadline, for example 5 s via wait-timeout or a watcher thread that kills the child.
- Stop probing candidates once one has run successfully, even if its output lacks the slug.

**Acceptance criteria**

- [ ] A corrupt models_cache.json in a temp Codex dir makes load_codex_model_catalog_template return the next fallback instead of Err.
- [ ] The Windows CLI spawn sets CREATE_NO_WINDOW.
- [ ] A second ProxyChat write in the same process doesn't spawn the CLI again (memoization test with an injectable runner or counter).
- [ ] A candidate that doesn't exit within the deadline is killed, and lookup falls back to the static template.

_Related:_ live-config-codex-gemini-grok#8

---

<a id="ccs-131"></a>

### CCS-131 — Binary backup restore discards the per-install proxy caller token, so taken-over CLIs get 401 until takeover is re-run

**P2** · Fix (bug) · effort **S** · area `sync-backup-deeplink` (sync-backup-deeplink) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Where:** `src-tauri/src/database/backup.rs:843`, `src-tauri/src/database/sync_policy.rs:89`, `src-tauri/src/proxy/caller_auth.rs:63`, `src-tauri/src/proxy/caller_auth.rs:292`

**Problem.** After a routine 'restore backup', every Claude/Codex/Gemini/Grok request through the proxy fails with 401 'missing or invalid caller token' until the app restarts and takeover rewrites the live files. The roadmap follow-up only mentions restores from another device; local restores hit it too.

**Evidence.**

> sync_policy documents DeviceSecret as `任何导入（同步或 SQL 手动导入）都保留本机值` for proxy_caller_token, but restore_from_backup replaces the settings table wholesale. A backup that predates the token (any pre-CCS-023 backup) has no proxy_caller_token, so the next access_guard call to get_or_create_token mints a new `PROXY_MANAGED_<uuid>` while the live files still hold the old one, and find_token returns None, giving 401. A backup from before a token change restores the wrong token.

**Proposal.** In restore_from_backup, carry over DeviceSecret (and DeviceLocal) settings keys from the current DB using restore_device_local_settings(local, staged, TransferKind::Backup) before the swap. Also re-stamp live takeover files if the token still changed.

**Acceptance criteria**

- [ ] Rust test: create token A, back up, delete the token row in the backup, restore, and get_setting('proxy_caller_token') is still A.
- [ ] Requests carrying token A still pass access_guard after the restore.

_Related:_ new#3

---

<a id="ccs-132"></a>

### CCS-132 — After a sync conflict, auto-sync re-fetches the remote manifest and shows a warning toast on every later DB change

**P2** · Fix (bug) · effort **S** · area `sync-backup-deeplink` (sync-backup-deeplink) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Where:** `src-tauri/src/services/webdav_auto_sync.rs:113`, `src-tauri/src/services/webdav_auto_sync.rs:135`, `src-tauri/src/services/s3_auto_sync.rs:135`, `src/hooks/useAppEventBridges.ts:71`

**Problem.** While a conflict is unresolved, every provider switch, usage-price edit or other synced-table write causes a network round-trip and another warning toast. Users get repeated toasts until they resolve the conflict.

**Evidence.**

> run_auto_sync_upload only checks `sync.enabled && sync.auto_sync` and never looks at `status.remote_conflict`, so every debounced DB change runs auto_upload again: it GETs the manifest, finds it still diverged and emits `"conflict"`. The frontend shows `toast.warning(t("settings.syncConflict.toast"), { duration: 8000 })` for each event. The UI copy says 'Auto upload was paused', but nothing is actually paused.

**Proposal.** Return early from run_auto_sync_upload (WebDAV and S3) while status.remote_conflict is true, and emit at most one conflict event per conflict. Clear the flag on manual upload or download (already done) and when the remote target changes.

**Acceptance criteria**

- [ ] With remote_conflict=true, a DB change does not call the manifest fetch (fake-transport test).
- [ ] Only one conflict event or toast per conflict episode (Vitest).
- [ ] WebDAV and S3 behave the same.

_Related:_ new#6

---

<a id="ccs-133"></a>

### CCS-133 — JSONC writers (OpenCode, OpenClaw, Gemini settings/MCP) use umask permissions for files that hold API keys, a gap in CCS-035

**P2** · Fix (security) · effort **S** · area `live-config-apps-mcp` (live-config-apps-mcp) · epic E2 (Live config, MCP, skills and sessions) · confidence high

**Where:** `src-tauri/src/jsonc_document.rs:123`, `src-tauri/src/jsonc_document.rs:17`, `src-tauri/src/openclaw_config.rs:296`, `src-tauri/src/opencode_config.rs:137`, `src-tauri/src/mcp/gemini.rs:162`

**Problem.** A first write (fresh install, or after the user deletes the file) creates world-readable files containing API keys. This is inconsistent with CCS-035's 0600 guarantee for secret-bearing live configs.

**Evidence.**

> JsoncDocument::save ends with `atomic_write(&self.path, self.source.as_bytes())?;`, which is FileAccess::Inherit (a new file gets the umask default, usually 0644). OpenClaw's own writer also calls `atomic_write(&self.path, next_source.as_bytes())`. These files hold provider apiKey values (opencode.json provider.*.options.apiKey, openclaw.json models.providers) and MCP env/headers tokens (Gemini settings.json). CCS-035 moved Claude/Codex/Gemini .env/Grok writes to atomic_write_private, but CCS-013's new editor did not follow.

**Proposal.** Add a FileAccess parameter (or a save_private method) to JsoncDocument and use atomic_write_private for OpenCode, OpenClaw and Gemini settings/MCP writes. Existing files then become min(current, 0600).

**Acceptance criteria**

- [ ] Unix test: JsoncDocument::save on a new path creates a 0600 file, and an existing 0644 file becomes 0600.
- [ ] OpenCode and OpenClaw provider writes produce 0600 files.

_Related:_ new#8

---

<a id="ccs-134"></a>

### CCS-134 — Warn on and gate plaintext-http WebDAV/S3 endpoints, including the Synology preset

**P2** · Fix (security) · effort **S** · area `security` (security) · epic E6 (Security and integrations) · confidence high

**Where:** `src/components/settings/WebdavSyncSection.tsx:70-72`, `src-tauri/src/services/webdav.rs:51`, `src-tauri/src/services/webdav.rs:100`, `src-tauri/src/services/s3.rs:93`, `src-tauri/src/database/sync_policy.rs:17`

**Problem.** Port 5005 is the Synology NAS's plain-HTTP WebDAV port. Users who pick the Synology preset send their Basic-auth password and a full dump of all provider API keys in cleartext on every sync, including auto-sync. Anyone on the same Wi-Fi/LAN can capture them. They can also serve a modified snapshot with a recomputed manifest hash, which the user later applies.

**Evidence.**

> Synology preset still `baseUrl: "http://your-nas-ip:5005/"` (WebdavSyncSection.tsx:72); webdav parse accepts `"http" | "https" => Ok(url)` (webdav.rs:51) and sends `builder.basic_auth(user, pass...)` (100); s3.rs keeps http (`endpoint.strip_prefix("http://")`, 93). No insecure flag or warning anywhere. The new sync policy table still syncs `("providers", TableSync::Synced)` (sync_policy.rs:17), i.e. API keys.

**Proposal.** Show a persistent warning in the WebDAV/S3 settings whenever the endpoint uses http on a non-loopback host. Add an explicit 'allow insecure HTTP' flag that the backend checks (webdav parse_base_url and the S3 endpoint), and set it automatically during migration for configs that already use http so current LAN setups keep syncing. Do not simply switch the Synology preset to https://your-nas-ip:5006/: DSM's default certificate is self-signed and does not cover an IP, and the client has no custom-CA or pinning option, so that preset would always fail TLS. Instead, point the preset and its hint at an https DDNS hostname with a valid certificate (e.g. <name>.synology.me:5006), or first add a per-endpoint pinned-certificate option. Follow-up: optional client-side encryption or HMAC of sync artifacts with a user passphrase.

**Acceptance criteria**

- [ ] The Synology preset uses https://your-nas-ip:5006/.
- [ ] The backend refuses non-loopback http endpoints unless the insecure flag is set (tests for webdav parse_base_url and the S3 endpoint).
- [ ] The settings UI shows a warning whenever an http endpoint is configured.

_Related:_ security#12

---

<a id="ccs-135"></a>

### CCS-135 — Make env deletion effective: flag Unix process env as non-deletable, broadcast on Windows

**P2** · Fix (bug) · effort **M** · area `integrations-quota` (integrations-quota) · epic E6 (Security and integrations) · confidence high

**Where:** `src-tauri/src/services/env_manager.rs:79-121`, `src-tauri/src/services/env_manager.rs:287-311`, `src-tauri/src/services/env_checker.rs:83-99`, `src-tauri/Cargo.toml:93`, `src/components/env/EnvWarningBanner.tsx:77`, `src/hooks/useStartupChecks.ts:210`

**Problem.** Linux: a GUI session that inherits ANTHROPIC_API_KEY from ~/.profile shows the variable twice. Deleting both entries reports 'deleted successfully', but the Process Environment entry reappears immediately and can never be removed. Windows: after the HKCU value is deleted the banner disappears, but terminals and IDEs launched from Explorer keep the old ANTHROPIC_* or OPENAI_* value until the user signs out. The conflict the user just 'fixed' quietly stays in effect.

**Evidence.**

> Unix delete_env_vars still silently ignores process-env entries: `// On Unix we can't delete the parent process environment` / `"system" => {}` (env_manager.rs:90-91), returns Ok and the banner toasts success (EnvWarningBanner.tsx:77); check_system_env re-reads std::env::vars() (env_checker.rs:87) so the entry reappears. Windows delete_single_env only calls hkcu/hklm.delete_value (297/307); no WM_SETTINGCHANGE/SendMessageTimeout anywhere and windows-sys features are still only Win32_Globalization + Win32_UI_Shell (Cargo.toml:93). No `deletable` flag exists.

**Proposal.** Unix: return process-env conflicts with a new `deletable: false` flag and a hint that they are inherited from the login session or launchd. Reject them in delete_env_vars, disable their checkbox, and after a file entry is deleted show 'restart your terminal/session' instead of a plain success. Windows: after a registry delete or restore, call SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, "Environment", SMTO_ABORTIFHUNG, 5000) (enable the Win32_UI_WindowsAndMessaging feature), and update the current process with std::env::remove_var/set_var.

**Acceptance criteria**

- [ ] delete_env_vars never returns Ok for an entry it did not change; Unix process-env entries come back as non-deletable and their checkbox is disabled.
- [ ] After deleting a file-based variable that is also in the process environment, the UI explains that a restart is needed instead of silently listing it again.
- [ ] On Windows, a registry deletion triggers the WM_SETTINGCHANGE broadcast. In a manual test, a terminal opened afterwards from Start no longer sees the variable.

_Related:_ integrations-quota#4

---

<a id="ccs-136"></a>

### CCS-136 — Validate and normalize MCP server specs in McpService before saving or syncing

**P2** · Fix (bug) · effort **M** · area `live-config-apps-mcp` (live-config-apps-mcp) · epic E2 (Live config, MCP, skills and sessions) · confidence high

**Where:** `src-tauri/src/services/mcp.rs:46-71`, `src-tauri/src/services/mcp.rs:316-340`, `src-tauri/src/mcp/validation.rs:8-50`, `src-tauri/src/deeplink/mcp.rs:206`, `src-tauri/src/deeplink/mcp.rs:246`, `src/components/mcp/McpFormModal.tsx:351-357`, `src-tauri/src/mcp/codex.rs:548`, `src-tauri/src/mcp/codex.rs:590-612`, `src-tauri/src/mcp/hermes.rs:68-80`, `src-tauri/src/mcp/opencode.rs:50-60`, `src-tauri/src/database/dao/mcp.rs:37`, `src-tauri/src/claude_mcp.rs:182-188`

**Problem.** Pasting a Cursor or VS Code-style `{"url": "https://example.com/mcp"}` passes both UI and backend checks. It then writes broken entries into every enabled app:
- Claude: an entry with no command.
- Codex: `command = ""`.
- Hermes: `{enabled: true}`, which later breaks re-import from Hermes.
- OpenCode: `command: [""]`.

`"args": ["--port", 8080]` silently loses 8080 in Codex. One corrupt DB row stops projection of all later servers to that app.

**Evidence.**

> validate_server_spec is still called only by the six importers (claude.rs:51, gemini.rs:48, codex.rs:211, grokbuild.rs:109, hermes.rs:369, opencode.rs:327). upsert_server goes straight to `state.db.save_mcp_server(&server)?;` (services/mcp.rs:55); deep links store `server: server_spec.clone(),` (deeplink/mcp.rs:206/246). UI still checks only when type is explicit (McpFormModal.tsx:351 `if (serverSpec?.type === "stdio" && !serverSpec?.command?.trim())`). Writers still default to stdio: codex.rs:548 `unwrap_or("stdio")`, 590 `unwrap_or("")`, 595 `filter_map(|x| x.as_str())`; hermes.rs:68 and opencode.rs:50 same default. DAO still `unwrap_or_default()` (dao/mcp.rs:37), and the per-app projection does `doc.upsert(&server.id, &server.server)?;` (services/mcp.rs:325), so one bad row aborts that app's whole projection (claude_mcp.rs:186 `不是对象`).

**Proposal.** Add `normalize_and_validate(spec) -> Result<Value, AppError>` in mcp/validation.rs. It should:
- infer `http` when `url` is present and `type` is absent;
- accept `streamable_http` and `streamable-http`;
- require a non-empty command for stdio, and an http(s) URL for http/sse;
- require args to be strings (or explicitly stringify numbers and bools), and env/headers to be string maps.

Call it in upsert_server, in toggle_app when enabling, and in the deep-link path, before any DB write.

In the DAO, skip and report rows whose JSON does not parse instead of returning null.

Optionally wire the currently unused zod `mcpServerSchema` (src/lib/schemas/mcp.ts) into the form so UI and backend checks match.

**Acceptance criteria**

- [ ] upsert_server with `{"url":"https://x/mcp"}` stores `type: http`, and no app receives an empty command.
- [ ] upsert_server with a stdio spec that has no command returns McpValidation and changes neither the DB nor any live file; non-string args/env values are either coerced or rejected, never silently dropped.
- [ ] A deep link containing an invalid spec is reported in `failed`.
- [ ] A corrupt `server_config` row is reported and skipped without blocking projection of other servers.

_Related:_ live-config-apps-mcp#6

---

<a id="ccs-137"></a>

### CCS-137 — CCS-012 remainder: auto-upload's check-then-upload is not atomic (no If-Match / conditional PUT)

**P2** · Fix (race) · effort **M** · area `sync-backup-deeplink` (sync-backup-deeplink) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Where:** `src-tauri/src/services/sync_protocol.rs:464`, `src-tauri/src/services/webdav_sync.rs:113`, `src-tauri/src/services/s3_sync.rs:98`

**Problem.** Two devices auto-uploading at about the same time can both pass the check and the later one silently overwrites the other, which is the data-loss case CCS-012 targets.

**Evidence.**

> upload_unless_remote_diverged does `let remote = fetch_remote_manifest().await?;` and then `upload().await?`, with no precondition on the PUT (grep -i 'if-match' finds nothing in src-tauri). This is listed as the CCS-012 partial.

**Proposal.** Send If-Match with the manifest ETag (WebDAV) and use S3 conditional writes (If-Match / If-None-Match) where supported. Treat 412 as Conflict, and fall back to the current behaviour only when the server rejects the conditional header.

**Acceptance criteria**

- [ ] Local HTTP test: the remote manifest changes between fetch and PUT, the server returns 412, and the outcome is Conflict with nothing overwritten.
- [ ] A server that does not support If-Match still uploads (feature-detected fallback).

_Related:_ new#15

---

<a id="ccs-138"></a>

### CCS-138 — CCS-061 remainder: switching Codex/Grok Build drops MCP servers that were never imported, with only a log warning

**P2** · Fix (data-loss) · effort **M** · area `live-config-apps-mcp` (live-config-apps-mcp) · epic E2 (Live config, MCP, skills and sessions) · confidence high

**Where:** `src-tauri/src/services/provider/mod.rs:2921`

**Problem.** Users who added MCP servers to Codex/Grok config.toml by hand lose them on the next provider switch, with no UI warning.

**Evidence.**

> `match McpService::unmanaged_live_server_ids(state, &app_type) { Ok(ids) if !ids.is_empty() => log::warn!("Switching {} drops MCP servers that were never imported into CC Switch: {ids:?}", ...)`. The switch then rewrites config.toml without them.

**Proposal.** Auto-import unmanaged live servers into the DB (enabled for that app) before the switch, or carry the unmanaged [mcp_servers] tables over into the new live config. Surface a warning in SwitchResult.warnings either way.

**Acceptance criteria**

- [ ] A hand-added [mcp_servers.x] in Codex config.toml survives a provider switch (Rust test).
- [ ] The UI shows a warning or an import notice when unmanaged servers were found.

_Related:_ new#16

---

<a id="ccs-139"></a>

### CCS-139 — Run usage commands off the main thread and throttle dashboard refetch storms

**P2** · Fix (reliability) · effort **M** · area `persistence-analytics` (persistence-analytics) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Where:** `src-tauri/src/commands/usage.rs:10-320`, `src-tauri/src/usage_events.rs:23`, `src/hooks/useUsageEventBridge.ts:26`, `src-tauri/src/services/usage_stats.rs:1552`, `src-tauri/src/services/usage_stats.rs:1589`

**Problem.** With the usage dashboard open while the proxy or the 60 s session importer is writing, each 200 ms window that contains a new log invalidates the whole usage namespace. The mounted queries then re-run back to back as synchronous commands on the main thread: summary-by-app, trends, provider and model stats (for the filter dropdowns and the active tab), the request-log page, and model pricing when its accordion is open. Each holds the global Mutex<Connection> while aggregating up to 30 days of rows, with a correlated dedup EXISTS for session rows. The webview's IPC handling can stall, and proxy log and health writes queue behind the dashboard, and vice versa. Saving a price runs a scoped zero-cost backfill on the main thread, and every get_model_pricing call runs about 200 seed/repair statements there. Database::init runs rollup_and_prune (with a full pre-prune backfill) and incremental_vacuum inside the setup hook before the window is shown, which duplicates the post-setup maintenance at lib.rs:1071. No measurements exist, so the size of the stalls is unknown. The DataSourceBar manual-sync button is not mounted anywhere, so sync_session_usage is currently unreachable from the UI.

**Evidence.**

> All usage commands are still synchronous `#[tauri::command] pub fn` (e.g. `pub fn get_usage_summary(` 11, `pub fn sync_session_usage(` 264, which scans session logs inline). Debounce still `const DEBOUNCE_WINDOW: Duration = Duration::from_millis(200);` and the bridge still `invalidateQueries({ queryKey: usageKeys.all })`. Paged reads still backfill per row: `Self::maybe_backfill_log_costs(&conn, &mut log, &mut pricing_cache)?;` (1552).

**Proposal.** Make the 13 usage commands async (or #[tauri::command(async)]) and run their DB work in tauri::async_runtime::spawn_blocking with a cloned Arc<Database>; 188 of the app's 285 commands are already async. Turn the usage-log-recorded debounce into a 1-2 s trailing throttle, and have the bridge invalidate only the dashboard query keys, not pricing or limits. In get_request_logs/get_request_detail, compute display costs in memory and leave persistence to the background backfill (or batch the writes in one transaction). Delete the rollup_and_prune and incremental_vacuum calls from Database::init: periodic_backup_if_needed (lib.rs:1071, backup.rs:279-290) already runs both after setup. Either mount DataSourceBar or delete it together with the unreachable sync_session_usage/get_usage_data_sources commands.

**Acceptance criteria**

- [ ] No command in src-tauri/src/commands/usage.rs is a non-async `pub fn`, and each runs its database work inside spawn_blocking.
- [ ] Under a sustained stream of notify_log_recorded calls, usage-log-recorded is emitted at most once per throttle window of at least 1 s (unit test with an injectable emitter).
- [ ] get_request_logs issues no per-row UPDATE: a zero-cost row read through it is unchanged in the table while the returned DTO carries the computed cost, or all writes happen in a single transaction.
- [ ] Database::init no longer calls rollup_and_prune or incremental_vacuum; the background maintenance task runs them after startup.

_Related:_ persistence-analytics#3

---

<a id="ccs-140"></a>

### CCS-140 — Disclose and gate deep-link provider side effects: usage script, extra env, activation

**P2** · Fix (security) · effort **M** · area `security` (security) · epic E6 (Security and integrations) · confidence medium

**Where:** `src-tauri/src/deeplink/provider.rs:131-132`, `src-tauri/src/deeplink/provider.rs:255`, `src-tauri/src/deeplink/provider.rs:293`, `src-tauri/src/deeplink/provider.rs:371`, `src/components/DeepLinkImportDialog.tsx:598-610`, `src/components/DeepLinkImportDialog.tsx:697-773`, `src-tauri/src/usage_script.rs:685-689`, `src-tauri/src/services/provider/usage.rs:104-113`

**Problem.** A confirmed provider link can do two things. (1) It can add arbitrary env vars from `config` (e.g. NODE_OPTIONS, CLAUDE_CODE_SHELL_PREFIX, HTTPS_PROXY, NODE_TLS_REJECT_UNAUTHORIZED) to ~/.claude/settings.json and, with enabled=true, make the provider active at once. The dialog lists these keys and values but gives no warning and never says the provider will be activated. (2) It can install a usage script that is enabled by default and whose code is never shown. The script can only send one same-origin request to its base URL, so realistic abuse is blind requests to a loopback service named in usageBaseUrl, or sending {{apiKey}} to a usage host that differs from the endpoint (the dialog does display that host). The link's endpoint is already attacker-chosen, so this escalates control of LLM traffic to local command execution rather than being a standalone compromise.

**Evidence.**

> Deep-link import still activates silently (`ProviderService::switch(state, app_type.clone(), &provider_id)?;`, provider.rs:132), enables scripts by default (`request.usage_enabled.unwrap_or(!code.is_empty())`, 255) and copies all env keys (293, 371). The dialog's usage section (DeepLinkImportDialog.tsx:698-773) shows only an enabled badge, masked key, base URL and interval, never the script code; the dialog never reads request.enabled. usage_script.rs still allows non-https to loopback (689) and usage.rs falls back to the provider's API key (107-113).

**Proposal.** In the dialog: show the usage script code (read-only, scrollable), add an explicit 'activate now' line when enabled=true, and list any non-standard env keys under a warning. In the backend: keep deep-link usage scripts disabled unless the user opts in from the dialog. Filter Claude env from `config` through an allowlist (known ANTHROPIC_* and CLAUDE_CODE_* keys, API_TIMEOUT_MS, DISABLE_*). Reject NODE_OPTIONS, LD_PRELOAD, DYLD_*, *_PROXY, NODE_TLS_REJECT_UNAUTHORIZED and CLAUDE_CODE_SHELL_PREFIX unless the user explicitly confirms them. Warn when the usageBaseUrl host differs from the endpoint host or is loopback/private.

**Acceptance criteria**

- [ ] Usage scripts imported by deep link are stored disabled unless the user enables them in the dialog, and the dialog shows the full script code.
- [ ] Env keys outside the allowlist are dropped or need explicit confirmation; a Rust test shows that NODE_OPTIONS and CLAUDE_CODE_SHELL_PREFIX from `config` are not written by default.
- [ ] The dialog states that the provider will become active when enabled=true.
- [ ] A warning appears when the usageBaseUrl host differs from the endpoint host or is loopback.

_Related:_ security#4

---

<a id="ccs-141"></a>

### CCS-141 — Make skill storage migration two-phase and sync_to_app continue past failing skills

**P2** · Fix (reliability) · effort **M** · area `skills-prompts-sessions` (skills-prompts-sessions) · epic E2 (Live config, MCP, skills and sessions) · confidence high

**Where:** `src-tauri/src/services/skill.rs:1896-1900`, `src-tauri/src/services/skill.rs:1232-1303`, `src-tauri/src/database/dao/skills.rs:27`

**Problem.** Suppose one skill fails to copy during a migration (leaving a partial copy) or is missing. The setting still switches to the new root:
- That skill resolves to the partial copy, while its intact original sits orphaned in the old root.
- Every skill that sorts after it alphabetically keeps a dangling symlink into the old root.
- The CLIs silently lose those skills while the UI reports a successful migration.

A crash mid-migration leaves the skills that were already moved unreachable, because the setting still points at the old root. Config import and cloud restore (live.rs:1297-1302) hit the same early abort in sync_to_app.

**Evidence.**

> sync_to_app still aborts on the first failing skill: `for skill in skills.values() { if skill.apps.is_enabled_for(app) { Self::sync_to_app_dir(&skill.directory, app)?; } }` (skill.rs:1896-1900). migrate_storage still moves one-by-one, counts existing dst as skipped (1268-1271), only records copy errors, then unconditionally `crate::settings::set_skill_storage_location(target)?;` and `let _ = Self::sync_to_app(db, &app);` (1298-1302).

**Proposal.** Make sync_to_app best-effort: attempt every skill, collect per-skill errors, and return an aggregated error or report at the end.

Make migrate_storage two-phase:
- Phase 1: copy every skill into the new root (staged) and verify SKILL.md and its hash. Any failure aborts the migration, cleans up, and leaves the setting unchanged.
- Phase 2: switch the setting.
- Phase 3: relink the apps, and only then delete the old copies.

Persist a migration marker so startup can resume or roll back an interrupted migration. Report a pre-existing destination whose hash differs as a conflict, and copy sync errors into MigrationResult.errors.

**Acceptance criteria**

- [ ] sync_to_app test with one enabled skill missing from the SSOT: every other enabled skill is still linked, and the returned error names the missing one.
- [ ] migrate_storage test with an injected copy failure: the storage setting is unchanged and every source directory is intact.
- [ ] Simulating a crash between the copy phase and the setting switch (marker present at startup) is recovered to a consistent state.
- [ ] A pre-existing destination directory with a different hash is reported as a conflict and not adopted.

_Related:_ skills-prompts-sessions#5

---

<a id="ccs-142"></a>

### CCS-142 — Let later reads upgrade session-usage rows (Claude in-flight snapshots, Gemini UPSERT)

**P2** · Fix (bug) · effort **M** · area `skills-prompts-sessions` (skills-prompts-sessions) · epic E2 (Live config, MCP, skills and sessions) · confidence medium

**Where:** `src-tauri/src/services/session_usage.rs:312-345`, `src-tauri/src/services/session_usage.rs:441`, `src-tauri/src/services/session_usage.rs:480`, `src-tauri/src/services/session_usage.rs:516-521`, `src-tauri/src/services/session_usage_gemini.rs:263-265`, `src-tauri/src/services/session_usage_gemini.rs:309`, `src-tauri/src/services/session_usage_codex.rs:627`, `src-tauri/src/services/session_usage_codex.rs:706`, `src-tauri/src/services/session_usage_opencode.rs:237`, `src-tauri/src/services/session_usage_opencode.rs:342-400`, `src-tauri/src/services/usage_stats.rs:351-360`

**Problem.** Usage numbers end up wrong in several ways:
- When the 60 s sync runs between a Claude message's first snapshot line (stop_reason null, output about 1) and its final line, the row keeps the snapshot's output tokens and cost forever, so output is undercounted.
- For users who also route through the CC Switch proxy it is worse: the snapshot row no longer matches the proxy row's output_tokens, so effective_usage_log_filter keeps both, and that request's input and cache-read tokens are counted twice.
- Gemini rows never pick up changed token values, despite the UPSERT.
- Import counters are inflated, and OpenCode imports do not refresh the dashboard.

**Evidence.**

> should_skip_session_insert still returns true when the request_id exists (`if proxy_request_id_exists(conn, request_id)? { return Ok(true); }`, usage_stats.rs:356-357). Gemini calls it before its UPSERT (`if should_skip_session_insert(...)? { return Ok(false); }`, session_usage_gemini.rs:263-265), so `ON CONFLICT(request_id) DO UPDATE SET` (309) is unreachable. Claude still `INSERT OR IGNORE` (session_usage.rs:480) and returns `Ok(true)` even with 0 rows (521; same in codex 706). OpenCode still never calls notify_log_recorded.

**Proposal.** Add one shared writer (for example services/session_usage/writer.rs) to replace the four insert functions:
- Build a SessionUsageRow and compute its cost once.
- Upsert with a per-source policy: update an existing session row when the new candidate is more complete (it has a stop_reason or more output tokens; for Gemini, any token or model change), and recompute costs.
- Apply proxy deduplication only to new rows.
- Return Inserted, Updated or Unchanged, and notify the frontend on Inserted or Updated.

Optionally, hold the Claude cursor at the first line of a recent message that has no stop_reason yet, so the final line is read in the same pass.

**Acceptance criteria**

- [ ] Test: sync a file holding only the first snapshot of message M, append M's final line (stop_reason set, larger output), and sync again. The row for M has the final output_tokens and a recomputed total_cost_usd.
- [ ] With a matching proxy row present, after the upgrade effective_usage_log_filter excludes the session row for M, so nothing is counted twice.
- [ ] Gemini: re-syncing after the tokens of an existing message id change updates the row; brand-new rows still go through has_matching_proxy_usage_log.
- [ ] SessionSyncResult.imported counts only rows that were actually inserted or updated, and OpenCode imports call notify_log_recorded.
- [ ] Only one INSERT statement for session-sourced proxy_request_logs rows remains in src-tauri/src/services.

_Related:_ skills-prompts-sessions#6

---

<a id="ccs-143"></a>

### CCS-143 — Track session-usage sync by byte offset of complete lines, not line counts

**P2** · Fix (bug) · effort **M** · area `skills-prompts-sessions` (skills-prompts-sessions) · epic E2 (Live config, MCP, skills and sessions) · confidence high

**Where:** `src-tauri/src/services/session_usage.rs:207-217`, `src-tauri/src/services/session_usage.rs:354`, `src-tauri/src/services/session_usage_codex.rs:422-428`, `src-tauri/src/services/session_usage_codex.rs:550-553`, `src-tauri/src/services/session_usage_codex.rs:589`, `src-tauri/src/database/schema/ddl.rs:303`

**Problem.** (1) Lost usage: if the 60 s sync runs while Claude Code or Codex is appending a line, that line (assistant usage or a token_count) is marked as consumed before it is complete and is never imported. In Codex the line is still folded into prev_total, so the next delta leaves it out as well.
(2) Cost: each active session file is re-read in full every minute. A 100 MB session means about 100 MB of I/O and string allocation per minute per active session, on the async runtime (see the blocking-I/O ticket).

**Evidence.**

> Cursor is still a line count (`last_line_offset INTEGER NOT NULL DEFAULT 0`, schema/ddl.rs:303). session_usage.rs: `for line_result in reader.lines() { line_offset += 1; ...` with `Err(_) => continue, // 容忍不完整的最后一行` (207-217) then `update_sync_state(db, &file_path_str, file_modified, line_offset)?` (354). Codex identical (422-428, 589) and still re-parses earlier lines (`// 跳过已处理的行（但仍需解析以恢复状态）`, 550).

**Proposal.** Add a `last_byte_offset` column to session_log_sync through a schema migration. For Codex, also add a `parser_state` JSON column (prev_total, event_index, current_model, thread_id and the replay boundary).
- Seek to the stored offset and read with read_until on the newline byte.
- Stop at the first line that has no trailing newline, and do not advance past it.
- Reset the cursor when the file is smaller than the offset.
- Convert legacy line offsets once by counting newlines.
- Delete rows whose files no longer exist.

**Acceptance criteria**

- [ ] Test: a trailing line without a newline is not consumed; after it is completed and synced again, its usage is imported (Claude and Codex).
- [ ] A second sync of a large fixture with 1 KB appended reads only the appended bytes (checked with a counting reader or the stored offset).
- [ ] Codex resuming from persisted parser state produces the same request_ids and deltas as a full replay on the existing fixtures; test_archived_log_inherits_cursor_and_only_imports_appended_usage still passes.
- [ ] Existing line-offset rows are migrated without re-importing or skipping lines, and truncated files reset their cursor.

_Related:_ skills-prompts-sessions#7

---

<a id="ccs-144"></a>

### CCS-144 — Run skill file ops and session-usage sync off the UI thread with a single-flight guard

**P2** · Fix (reliability) · effort **M** · area `skills-prompts-sessions` (skills-prompts-sessions) · epic E2 (Live config, MCP, skills and sessions) · confidence high

**Where:** `src-tauri/src/commands/skill.rs:69-115`, `src-tauri/src/commands/skill.rs:162-167`, `src-tauri/src/commands/skill.rs:329`, `src-tauri/src/services/skill.rs:1141-1149`, `src-tauri/src/bootstrap/background.rs:210-265`, `src-tauri/src/commands/usage.rs:264-268`

**Problem.** Installing a large ZIP, uninstalling (full backup copy), importing, migrating storage or pressing 'sync usage' freezes the window for seconds to minutes on large directories and histories. At startup, the first full usage import blocks a tokio worker that the local proxy also uses, which adds latency to proxied requests. Manual and periodic syncs can overlap and double the I/O.

**Evidence.**

> Skill file commands are still sync `pub fn` (uninstall_skill_unified 69, restore_skill_backup 77, toggle_skill_app 89, scan_unmanaged_skills 102, import_skills_from_apps 110, install_skills_from_zip 329); migrate_skill_storage is async but calls `SkillService::migrate_storage(&app_state.db, target)` inline (166). The session-usage loop moved to bootstrap/background.rs but still runs blocking parsers inside `tauri::async_runtime::spawn(async move {` (211-265); manual `pub fn sync_session_usage` (usage.rs:264) has no shared single-flight guard.

**Proposal.** Already done in phase 1: see note. Remaining scope: spawn_blocking for the sync skill commands, migrate_storage and update copy/hash steps; run the periodic session sync on a blocking thread with a single-flight mutex shared with sync_session_usage.

Original proposal: Make the listed skill commands async functions that run the service call inside tauri::async_runtime::spawn_blocking. Move the extraction, copy and hash steps inside the async service methods onto spawn_blocking as well.

Add session_usage::sync_all(db) -> SessionSyncResult, guarded by a static Mutex (try_lock returns 'already running'). Call it through spawn_blocking from lib.rs and from an async sync_session_usage command. This also removes the duplicated aggregation over the four parsers in usage.rs:280-326 and lib.rs:1104-1150.

**Acceptance criteria**

- [ ] Every skill command that touches the filesystem is async and runs its body via spawn_blocking, checked by code review plus a grep check in CI.
- [ ] The periodic usage sync and sync_session_usage both call session_usage::sync_all on a blocking thread; a concurrent second call returns immediately without parsing (unit test of the guard).
- [ ] No synchronous ZIP extraction or directory copy runs directly inside an async function in services/skill.rs.

_Related:_ skills-prompts-sessions#9

---

<a id="ccs-145"></a>

### CCS-145 — Use the active Codex model_provider and keep inline config when importing deep links

**P2** · Fix (bug) · effort **M** · area `sync-backup-deeplink` (sync-backup-deeplink) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Where:** `src-tauri/src/deeplink/provider.rs:901-911`, `src-tauri/src/deeplink/provider.rs:720-770`, `src-tauri/src/deeplink/provider.rs:375-425`, `src-tauri/src/codex_config.rs:341-358`

**Problem.** toml 0.8 is built without preserve_order (Cargo.toml:40; system-deps, the only other toml 0.8 user, does not enable it), so model_providers iterates alphabetically. A shared config with model_provider = "openrouter" and a leftover [model_providers.azure] imports azure's base_url as the endpoint, which sends the user's OpenRouter key to the wrong host. Even with the right endpoint, build_codex_settings discards the inline config.toml and forces wire_api = "responses", requires_openai_auth and model_reasoning_effort = "high". Providers that need wire_api = "chat" or custom env_key/query_params break after import.

**Evidence.**

> Local helper still returns the first provider's base_url: `for (_key, provider) in providers.iter() { if let Some(base_url) = provider.get("base_url")...{ return Some(base_url.to_string());` (903-906), used by merge_codex_config. build_codex_settings still emits a fixed `[model_providers.custom]` template with `wire_api = "responses"` (415-418) instead of the user's inline config.

**Proposal.** Delete the local extract_codex_base_url and call crate::codex_config::extract_codex_base_url(config_str). When the link carries a Codex config, persist the inline config.toml with base_url/model/model_provider edited via toml_edit, instead of the hardcoded template (or at minimum carry over the keys of the active provider section). Show the final config.toml in the confirmation dialog. Add tests with several [model_providers.*] sections and wire_api = "chat".

**Acceptance criteria**

- [ ] A config with model_provider = "b" and sections a and b imports b's base_url.
- [ ] The imported Codex provider keeps wire_api and the other keys from the inline config's active provider section.
- [ ] deeplink/provider.rs no longer contains its own Codex base_url extractor.

_Related:_ sync-backup-deeplink#9

---

<a id="ccs-146"></a>

### CCS-146 — Remove providers deleted by a restore from additive-mode live files

**P2** · Fix (bug) · effort **M** · area `sync-backup-deeplink` (sync-backup-deeplink) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Where:** `src-tauri/src/services/backup.rs`, `src-tauri/src/services/provider/mod.rs`

**Problem.** Restored state and live config disagree; deleted providers stay usable in the CLI.

**Evidence.**

> Review nit on CCS-011: additive-mode apps (OpenCode, OpenClaw, Hermes) keep providers in their live files after a restore deleted them from the DB.

**Proposal.** After restore, compute removed provider ids per additive app and remove them from live config (keeping user-owned entries).

**Acceptance criteria**

- [ ] Test: provider absent from backup is removed from OpenCode live config after restore
- [ ] Unmanaged entries are untouched

_Related:_ x#11

---

<a id="ccs-147"></a>

### CCS-147 — Stage SSOT skill writes atomically and extract them from the 3,150-line skill.rs

**P2** · Fix (reliability) · effort **L** · area `skills-prompts-sessions` (skills-prompts-sessions) · epic E2 (Live config, MCP, skills and sessions) · confidence high

**Where:** `src-tauri/src/services/skill.rs:1141-1149`, `src-tauri/src/services/skill.rs:2539-2595`, `src-tauri/src/services/skill.rs:1395-1411`, `src-tauri/src/services/skill.rs:1773-1800`, `src-tauri/src/services/skill.rs:508`

**Problem.** If a copy fails partway through an update (disk full, a permission error, or the Windows MAX_PATH limit on deep directory trees), the skill is left deleted or half-written. The database still lists it as enabled, so the CLIs load a broken skill. If the backup also failed, the previous version cannot be recovered. A failed install also breaks later installs of the same skill, because the partial directory is recorded without a fresh download. On these error paths the downloaded temp directory leaks too, because `?` returns before remove_dir_all runs (skill.rs:701, 1064).

**Evidence.**

> update_skill unchanged: `let _ = Self::create_uninstall_backup(&skill);` then `if dest.exists() { fs::remove_dir_all(&dest)?; } Self::copy_dir_recursive(&source, &dest)?;` (skill.rs:1142-1149). restore still copies straight into the final path (1411) after the 'Restore target already exists' check (1401). materialize_into_ssot still copies directly into dest (2541, and after remove_dir_all at 2594). skill.rs has grown to 3,724 lines; only replace_dest_with_copy (1773) stages via a temp sibling.

**Proposal.** Already done in phase 1: see note. Remaining scope: Atomic stage+rename for update_skill, restore_from_backup and install (materialize_into_ssot), stop discarding the update backup error, and the module extraction out of skill.rs.

Original proposal: Extract a new services/skill/ssot.rs module with two operations:
- stage(source) -> StagedDir copies into a temporary sibling under the SSOT root, which is removed on Drop.
- commit(staged, name) swaps it into place by rename and keeps the old directory until the swap succeeds, as replace_dest_with_copy already does.

Use these in install, update_skill, install_from_zip, import_from_apps, restore_from_backup and migrate_storage. Make update_skill abort when the backup cannot be created.

Treat this as the first step of splitting skill.rs into model, ssot, sync, archive, discovery and backup modules, so the other skill tickets land in small files.

**Acceptance criteria**

- [ ] A copy failure injected during update_skill leaves the previous SSOT directory and database row unchanged (test).
- [ ] update_skill returns an error and deletes nothing when create_uninstall_backup fails.
- [ ] A failed install leaves no directory under the SSOT, and a retry downloads fresh content.
- [ ] A failed restore_from_backup leaves no partial restore target, so the restore can be retried.
- [ ] Every SSOT write goes through the ssot module; nothing outside it calls copy_dir_recursive into ssot_dir directly.

_Related:_ skills-prompts-sessions#4

---

<a id="ccs-148"></a>

### CCS-148 — Quote session-resume commands safely and reuse the cross-platform terminal launcher

**P2** · Fix (bug) · effort **L** · area `skills-prompts-sessions` (skills-prompts-sessions) · epic E2 (Live config, MCP, skills and sessions) · confidence high

**Where:** `src-tauri/src/session_manager/terminal/mod.rs:13-14`, `src-tauri/src/session_manager/terminal/mod.rs:211-216`, `src-tauri/src/session_manager/terminal/mod.rs:291-293`, `src-tauri/src/session_manager/terminal/mod.rs:309-321`, `src-tauri/src/session_manager/providers/claude.rs:251`, `src-tauri/src/session_manager/providers/codex.rs:414`, `src-tauri/src/session_manager/providers/gemini.rs:172`, `src-tauri/src/session_manager/providers/opencode.rs:150`, `src-tauri/src/session_manager/providers/grokbuild.rs:192`, `src-tauri/src/commands/misc.rs:3258`, `src-tauri/src/commands/misc.rs:3372`, `src-tauri/src/commands/misc.rs:3428`, `src/components/sessions/SessionManagerPage.tsx:431-434`, `src-tauri/src/commands/session_manager.rs:28-32`

**Problem.** Resume breaks or becomes unsafe in several ways:
- Inside double quotes the shell still expands $ and backticks, and zsh's interactive history expansion also acts on !. Projects such as ~/work/$client or ~/wow!demo fail to resume.
- A crafted cwd or sessionId in a session file ($(...), ;, backticks) runs when the user clicks Resume.
- A failed Warp launch leaves a stray executable .tmpXXXX file in the user's repo.
- Linux and Windows users can only copy the command, even though the same binary ships working launchers for those platforms, and two launcher implementations have to be maintained.

**Evidence.**

> Same double-quote shell_escape (terminal/mod.rs:318-320) and raw custom-template substitution (292-293); resume_command built from unvalidated IDs in all five providers. Non-macOS still rejected: `if !cfg!(target_os = "macos") { return Err("Terminal resume is only supported on macOS"...` (13-14). Warp still `.disable_cleanup(true)` ... `.tempfile_in(cwd)` (214-216). misc.rs still has `fn shell_single_quote` (3428), launch_linux_terminal (3258) and launch_windows_terminal (3372) unused by the session manager. Frontend still sends only command/cwd (SessionManagerPage.tsx:431-434).

**Proposal.** Step 1 (S):
- Move shell_single_quote into a shared module and use it for cwd.
- Build resume commands from (program, args) and quote each argument.
- Drop resume_command for IDs that contain characters outside [A-Za-z0-9._:-].
- Write the Warp script under std::env::temp_dir().
- Delete the unreachable 'custom' target, or quote its substitutions.

Step 2 (M):
- Extract the launch_* functions from misc.rs into a terminal_launcher module used by both provider launch and session resume.
- Enable resume on Linux and Windows, and remove the isMac() gate in SessionManagerPage.

Also covers: Single-quote cwd and validate session IDs when building macOS resume commands (security#13)

**Acceptance criteria**

- [ ] Unit test: build_shell_command with cwd "/tmp/a$(touch x)`id`!b" produces a single-quoted cd argument that the shell does not expand.
- [ ] Sessions whose ID contains characters outside [A-Za-z0-9._:-] get no unquoted resume command.
- [ ] The Warp launcher never creates files in the session's project directory.
- [ ] On Linux and Windows, Resume opens the configured terminal through the shared launcher, and session_manager/terminal no longer duplicates the launch code in misc.rs.
- [ ] Unit test: build_shell_command with a cwd containing $(id), backticks, quotes and $VAR produces a string the shell treats literally.
- [ ] Sessions whose IDs contain characters outside the allowlist get no resume command.
- [ ] Custom template substitution quotes {cwd}, and the existing terminal tests still pass.

_Related:_ skills-prompts-sessions#8, security#13

---

<a id="ccs-149"></a>

### CCS-149 — Replace text-parsed usage error contract with structured errorKind/httpStatus fields

**P2** · Improve (reliability) · effort **M** · area `integrations-quota` (integrations-quota) · epic E6 (Security and integrations) · confidence high

**Where:** `src/lib/query/queries.ts:150-176`, `src-tauri/src/provider.rs:303-309`, `src-tauri/src/services/subscription.rs:57`, `src-tauri/src/services/coding_plan.rs:2053-2054`, `src-tauri/src/services/provider/usage.rs:59-91`

**Problem.** Any rewording in Rust, such as a vendor prefix before 'HTTP' or translated messages, silently flips transient/deterministic classification. Vendors that report throttling inside a 200 envelope (MiniMax base_resp, Zhipu success:false) are classified as deterministic, so every rate-limit blip wipes the last good quota and shows an error. An extractor exception whose text happens to contain 'HTTP 500' is classified as transient and hidden for 10 minutes.

**Evidence.**

> isTransientUsageError still classifies by text: `const httpMatch = e.match(/http\s+(\d{3})/);` (queries.ts:168) plus substring list (156-161). UsageResult is still {success, data, error: Option<String>} (provider.rs:303-309); no error_kind/http_status anywhere in src-tauri. Backend test still notes `// 文案格式是跨层契约，勿改。` (coding_plan.rs:2054).

**Proposal.** Add `error_kind: Option<UsageErrorKind>` (transient | rate_limited | auth | not_configured | upstream | parse | script) and `http_status: Option<u16>` to UsageResult and SubscriptionQuota. Skip them in serde when None, so old caches still deserialize. Populate them in the shared fetch helper, in the usage-script error mapping (services/provider/usage.rs:59-91) and in the vendor envelope handlers (MiniMax base_resp codes, Zhipu success:false, Volcengine ResponseMetadata.Error). isTransientUsageError should read errorKind first and fall back to the text heuristics only for legacy cached data.

**Acceptance criteria**

- [ ] Every backend error path in this scope sets errorKind, and httpStatus where one exists, with unit tests per producer family.
- [ ] keepLastGoodUsage.test.ts covers both the errorKind path and the legacy text fallback.
- [ ] A test proves that rewording a Rust error message does not change the classification.
- [ ] MiniMax and Zhipu business envelopes map to rate_limited, auth or upstream through a code table.

_Related:_ integrations-quota#9

---

<a id="ccs-150"></a>

### CCS-150 — Enable WAL and shorten global DB lock hold time on the proxy logging path

**P2** · Improve (performance) · effort **L** · area `persistence-analytics` (persistence-analytics) · epic E1 (Backup, sync and persistence integrity) · confidence medium

**Where:** `src-tauri/src/database/mod.rs:86-88`, `src-tauri/src/database/mod.rs:120-125`, `src-tauri/src/database/dao/proxy.rs:636-644`, `src-tauri/src/proxy/provider_router.rs:43`, `src-tauri/src/proxy/provider_router.rs:283`

**Problem.** Each proxied request takes the process-wide std::sync::Mutex several times from tokio tasks: the proxy config read and provider_health upsert in record_result, the multiplier and pricing lookups in resolve_pricing_config, and the proxy_request_logs INSERT. Each write is its own rollback-journal transaction at the default synchronous=FULL (a journal file plus two fsyncs). While a dashboard aggregation, a backfill or the session importer holds the mutex, these tasks block tokio worker threads and delay streaming responses; the importer does one autocommit INSERT and lock round-trip per session line (session_usage.rs:480). In the other direction, bursts of proxy writes delay dashboard reads. The repo has no measurements, so the size of the effect is unknown.

**Evidence.**

> `pub struct Database { pub(crate) conn: Mutex<Connection>, }` (mod.rs:86-88); only pragmas are foreign_keys and auto_vacuum (120, 125); no journal_mode/synchronous/busy_timeout for the main DB (busy_timeout only on Codex state DB connections). `pub async fn update_provider_health_with_threshold(` still takes `lock_conn!(self.conn)` (dao/proxy.rs:636-644), awaited from provider_router.rs (`self.db.get_proxy_config_for_app(app_type).await`, 43/248/283).

**Proposal.** 1) Set journal_mode=WAL and synchronous=NORMAL on the main DB, falling back where WAL is unavailable (e.g. network filesystems), and set busy_timeout on the extra connections opened by the backup and precheck code. 2) Give usage_stats queries a separate read-only connection so dashboard reads stop queuing behind proxy writes. 3) Call DB code from async paths through spawn_blocking, or a single writer task that batches request-log inserts; cache proxy config and pricing lookups in memory and invalidate them on update. 4) Import each session file in one transaction. Re-check Backup-API backup/restore and incremental_vacuum under WAL (checkpoint before backup).

**Acceptance criteria**

- [ ] PRAGMA journal_mode returns 'wal' after Database::init on a local filesystem, and the existing backup/restore and sync tests pass.
- [ ] A test shows a proxy log insert completing while a long get_usage_summary query is running on the read connection.
- [ ] No async fn in database/dao takes lock_conn! on a tokio worker without spawn_blocking (or those functions become sync and are called through spawn_blocking).
- [ ] Importing a session file with N new lines commits once instead of N times.

_Related:_ persistence-analytics#8

---

<a id="ccs-151"></a>

### CCS-151 — Make sync uploads atomic via content-addressed artifacts committed by the manifest

**P2** · Improve (reliability) · effort **L** · area `sync-backup-deeplink` (sync-backup-deeplink) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Where:** `src-tauri/src/services/webdav_sync.rs:64-107`, `src-tauri/src/services/s3_sync.rs:49-95`, `src-tauri/src/services/sync_protocol.rs`

**Problem.** Case 1, partial upload: if the skills.zip PUT (up to 512 MiB) fails after db.sql succeeded, the remote holds a new db.sql next to the old manifest. Every device's download then fails sha256 verification until someone uploads again. Case 2, concurrent uploads: the tokio mutex only serializes within one process, so two devices can interleave PUTs. The sequence A.db, B.db, B.zip, B.manifest, A.zip, A.manifest leaves manifest A pointing at B's db.sql, and the remote stays broken. Verification prevents silent corruption, but a transient failure turns into a stuck remote. Each auto-sync also re-uploads an unchanged skills.zip.

**Evidence.**

> Upload still PUTs fixed names in place, manifest last: `// Upload order: artifacts first, manifest last (best-effort consistency)` then put_bytes for db.sql, skills.zip, manifest (webdav_sync.rs:75-89). No content-addressed artifacts or If-Match.

**Proposal.** Protocol v3: upload artifacts under content-addressed names (artifacts/<sha256>.sql and artifacts/<sha256>.zip), and skip the PUT when a HEAD shows the object already exists. Write manifest.json last, with If-Match where supported, as the single commit point. After a successful commit, garbage-collect unreferenced artifacts, keeping the last N for rollback. Keep read support for v2 and the legacy layout, and migrate on the first v3 upload. Cover partial-failure and interleaving cases with a fake transport.

**Acceptance criteria**

- [ ] A failure after the first artifact PUT leaves the previous snapshot fully downloadable.
- [ ] Interleaved uploads from two clients always leave a manifest whose artifacts exist and verify.
- [ ] An unchanged skills.zip is not re-uploaded (test counts PUTs).
- [ ] Existing v2 remotes remain downloadable.

_Related:_ sync-backup-deeplink#10

---

<a id="ccs-152"></a>

### CCS-152 — Fix inverted transient/auth classification of Codex OAuth and Copilot quota failures

**P3** · Fix (bug) · effort **S** · area `integrations-quota` (integrations-quota) · epic E6 (Security and integrations) · confidence high

**Where:** `src-tauri/src/commands/codex_oauth.rs:27-61`, `src-tauri/src/proxy/providers/codex_oauth_auth.rs:83-84`, `src-tauri/src/commands/provider.rs:488-497`, `src-tauri/src/proxy/providers/copilot_auth.rs:793`, `src/lib/query/queries.ts:156-162`

**Problem.** When the ChatGPT access token is about to expire and the refresh hits a network blip, the card shows a deterministic 'expired' error and resolveDisplayUsage throws away the last good quota (queries.ts:223-227). Conversely, a revoked GitHub token or a lapsed Copilot subscription is retried as transient, and the stale premium-request quota stays on screen for up to the 10-minute keep window before any error appears.

**Evidence.**

> get_codex_oauth_quota still maps every token error to Expired: `Err(e) => { return Ok(SubscriptionQuota::error("codex_oauth", CredentialStatus::Expired, format!("Codex OAuth token unavailable: {e}")))` (codex_oauth.rs:44-49), including `#[error("网络错误: {0}")] NetworkError` (codex_oauth_auth.rs:83-84), which queries.ts does not match. Copilot still maps all errors to Err: `.map_err(|e| format!("Failed to fetch Copilot usage: {e}"))?` (provider.rs:493/497), including GitHubTokenInvalid. account_id is still not trimmed (codex_oauth.rs:34-37).

**Proposal.** Add one mapping function per manager error type. Codex: NetworkError → Err; RefreshTokenInvalid → Ok(Expired); AccountNotFound → Ok(NotFound); anything else → Ok(success:false). Copilot: NetworkError → Err; GitHubTokenInvalid, NoCopilotSubscription and AccountNotFound → Ok(UsageResult{success:false, data with isValid:false and invalidMessage}). Also trim and ignore an empty account_id in get_codex_oauth_quota, as get_codex_oauth_models already does.

**Acceptance criteria**

- [ ] Unit tests for both mapping functions cover every error variant.
- [ ] A NetworkError during Codex token refresh makes get_codex_oauth_quota return Err.
- [ ] A 401 from the Copilot usage endpoint makes queryProviderUsage return Ok(success:false) with isValid=false, not Err.

_Related:_ integrations-quota#11

---

<a id="ccs-153"></a>

### CCS-153 — Stop fabricating 0 balance / 100% usage when vendor responses lack expected fields

**P3** · Fix (bug) · effort **S** · area `integrations-quota` (integrations-quota) · epic E6 (Security and integrations) · confidence high

**Where:** `src-tauri/src/services/coding_plan.rs:154-158`, `src-tauri/src/services/coding_plan.rs:177-181`, `src-tauri/src/services/coding_plan.rs:555-585`, `src-tauri/src/services/balance.rs:203`, `src-tauri/src/services/balance.rs:229`, `src-tauri/src/services/balance.rs:258-270`, `src-tauri/src/services/balance.rs:287-297`, `src-tauri/src/services/coding_plan.rs:1647`

**Problem.** Vendors in this file have changed schemas before (see the MiniMax switch to remaining-percent noted at coding_plan.rs:478). If Kimi renames limit or remaining, every user is shown 100% used. If OpenRouter or Novita omit a field, the provider is flagged isValid:false with 'No credits remaining', and StepFun and SiliconFlow show a balance of 0. Users act on invented numbers instead of seeing a parse error.

**Evidence.**

> Kimi still fabricates: `let limit = detail.get("limit").and_then(parse_f64).unwrap_or(1.0); let remaining = ...unwrap_or(0.0);` (coding_plan.rs:154-155, weekly 177-178); ZenMux defaults to 0.0 (562, 583). Balance parsers (now pure fns from CCS-088) still default: `parse_f64_field(body, "balance").unwrap_or(0.0)` (balance.rs:203), totalBalance (229), total_credits/total_usage (258-259) with `is_valid: Some(remaining > 0.0)` (270), availableBalance (287) with `is_valid: Some(available > 0.0)` (297).

**Proposal.** Adopt one policy. A tier whose required fields are missing or non-numeric is skipped, as MiniMax already does. If no tier or balance remains, return Ok(success:false, 'Response missing <field>'). Extract parse_kimi_tiers, parse_zenmux_tiers and parse_<vendor>_balance as pure functions with fixtures. Decide explicitly whether Zhipu's documented zero fallback (zhipu_invalid_percentage_falls_back_to_zero) should stay.

**Acceptance criteria**

- [ ] A Kimi payload without limit or remaining produces no five_hour tier, not a 100% tier.
- [ ] OpenRouter, Novita, StepFun and SiliconFlow payloads that lack the balance field return success:false with a 'missing field' message, never isValid:false.
- [ ] Fixture tests cover complete, partial and empty payloads for Kimi, ZenMux and the five balance vendors.

_Related:_ integrations-quota#12

---

<a id="ccs-154"></a>

### CCS-154 — Localize usage-script errors from the effective UI locale instead of a zh fallback

**P3** · Fix (i18n) · effort **S** · area `integrations-quota` (integrations-quota) · epic E6 (Security and integrations) · confidence high

**Where:** `src-tauri/src/services/provider/usage.rs:71-84`, `src-tauri/src/tray.rs:89-95`, `src-tauri/src/error.rs:50-54`, `src/i18n/index.ts:9`

**Problem.** Japanese users always get Simplified Chinese error text for usage scripts (for example 请求失败 or 解析配置失败) in footers and toasts. English users see Chinese too until settings.language has been persisted.

**Evidence.**

> Still `let lang = settings::get_settings().language.unwrap_or_else(|| "zh".to_string());` then `if lang == "en" { en } else { zh }` (usage.rs:72-78), so unset language and ja users get Chinese. Locale fallback logic lives only in tray.rs `fn detect_system_tray_language()` (89); no shared effective_language helper.

**Proposal.** Extract the tray's locale logic into a shared settings::effective_language() helper: use the stored setting first, otherwise map sys_locale. Use English for anything that is not zh or zh-TW when rendering AppError::Localized. Longer term, return AppError::Localized.key so the frontend can translate into ja and zh-TW.

**Acceptance criteria**

- [ ] With language unset and an en-US or ja-JP system locale, a failing usage script returns the English message.
- [ ] language "ja" returns English and "zh"/"zh-TW" return Chinese.
- [ ] tray.rs and services/provider/usage.rs share the helper, and it has unit tests.

_Related:_ integrations-quota#13

---

<a id="ccs-155"></a>

### CCS-155 — Clamp StreamCheckConfig server-side; remove unused batch check and write-only logs

**P3** · Fix (reliability) · effort **S** · area `integrations-quota` (integrations-quota) · epic E6 (Security and integrations) · confidence high

**Where:** `src-tauri/src/services/stream_check.rs:39-48`, `src-tauri/src/services/stream_check.rs:96`, `src-tauri/src/commands/stream_check.rs:49-112`, `src-tauri/src/commands/stream_check.rs:122-127`, `src-tauri/src/commands/registry.rs:216`, `src-tauri/src/database/dao/stream_check.rs:9-30`, `src/components/usage/ConnectivityCheckConfigPanel.tsx:50-53`, `src/lib/api/connectivity-check.ts:43-48`

**Problem.** Saving a 0 s timeout, which the panel treats as valid, makes every probe fail immediately. A large retry count against a host that times out (for example a blackholed one) keeps the spinner running for (retries+1) × timeout. A stored config JSON missing any field makes every check fail with 解析配置失败. The unused batch command and the write-only log table (pruned after 7 days) are dead weight.

**Evidence.**

> StreamCheckConfig has no #[serde(default)] and no clamp (stream_check.rs:39-48); `for attempt in 0..=config.max_retries {` (96). Panel parseNum just `parseInt` with default (ConnectivityCheckConfigPanel.tsx:50-53). stream_check_all_providers is still registered (registry.rs:216) and its TS wrapper streamCheckAllProviders (connectivity-check.ts:43) has no callers. stream_check_logs is only INSERTed, DELETEd by cleanup and COUNTed in backup tests; nothing reads it.

**Proposal.** Add StreamCheckConfig::sanitized() and call it on both save and load: timeout 2-60 s, retries 0-5, threshold 1000-30000 ms. Add #[serde(default)] so partial or legacy JSON loads the defaults. Delete stream_check_all_providers and its TypeScript wrapper; if a 'check all' button is planned, run it with futures::stream::buffer_unordered(4) instead. Drop the stream_check_logs insert along with the always-empty model_used and error_category fields, unless a history view is added that reads them.

**Acceptance criteria**

- [ ] Unit tests show that save and load clamp or reject out-of-range values, and that a JSON missing a field loads the defaults.
- [ ] stream_check_all_providers is either removed or bounded-concurrent, with a test showing N slow hosts finish in about ceil(N/4) × timeout.
- [ ] stream_check_logs is either read somewhere or no longer written, and the constant DTO fields are removed.

_Related:_ integrations-quota#14

---

<a id="ccs-156"></a>

### CCS-156 — Query StepFun international balance on api.stepfun.ai instead of the CN endpoint

**P3** · Fix (bug) · effort **S** · area `integrations-quota` (integrations-quota) · epic E6 (Security and integrations) · confidence medium

**Where:** `src-tauri/src/services/balance.rs:30-31`, `src-tauri/src/services/balance.rs:77`, `src-tauri/src/services/balance.rs:200-215`, `src-tauri/src/services/balance.rs:367-372`, `src/components/UsageScriptModal.tsx:151`

**Problem.** Users of the 'StepFun en' preset who enable the balance query send their international API key to the China endpoint. They see either 'Authentication failed' (if the two platforms keep separate accounts) or a balance in the wrong currency.

**Evidence.**

> Detection still merges regions: `url.contains("api.stepfun.ai") || url.contains("api.stepfun.com")` (balance.rs:30) and the endpoint table hard-codes `BalanceProvider::StepFun => "https://api.stepfun.com/v1/accounts"` (77); parse_stepfun sets `unit: Some("CNY")` (212). The CCS-088 test detects_each_vendor_from_base_url now pins `https://API.StepFun.ai` -> `https://api.stepfun.com/v1/accounts` (367-372).

**Proposal.** First verify against the StepFun international docs or a real key whether https://api.stepfun.ai/v1/accounts exists and which currency it reports. If it does, split StepFun into CN and Intl variants following the SiliconFlow pattern (balance.rs:213-260), query the region-matching host, take the unit from the response or default to USD/CNY, and add fixture tests. If not, document that the .ai keys are queried on .com and label the currency correctly.

**Acceptance criteria**

- [ ] A base_url containing api.stepfun.ai queries https://api.stepfun.ai/v1/accounts, and api.stepfun.com keeps today's behavior.
- [ ] The unit label is region-correct and covered by fixture tests.
- [ ] The Rust detection and the TypeScript BALANCE_PROVIDERS entry agree on both hosts.

_Related:_ integrations-quota#7

---

<a id="ccs-157"></a>

### CCS-157 — Skip OpenClaw/Hermes section writes and backups when the section value is unchanged

**P3** · Fix (reliability) · effort **S** · area `live-config-apps-mcp` (live-config-apps-mcp) · epic E2 (Live config, MCP, skills and sessions) · confidence high

**Where:** `src-tauri/src/hermes_config.rs:432-459`, `src-tauri/src/hermes_config.rs:137`, `src-tauri/src/openclaw_config.rs:99-185`, `src-tauri/src/jsonc_document.rs:91-110`

**Problem.** Saving an unchanged OpenClaw env, tools or agents section reorders keys, rewrites openclaw.json and creates a backup. Repeated no-op saves evict meaningful backups (retention 10) and cause noisy diffs for users who keep dotfiles in git.

**Evidence.**

> OpenClaw: fixed. Sections are now written via JsoncDocument::replace_root, which skips entries whose Value is unchanged (jsonc_document.rs:106 `if self.root.get(key) == Some(value) { continue; }`), so an unchanged section yields identical text and save() returns without backup (openclaw_config.rs:275). Backup permissions fixed by CCS-035 (b744427): both helpers use `atomic_write_private` (hermes_config.rs:378, openclaw_config.rs:335). Hermes: still text-compares after re-serializing the section with serde_yaml (`if new_raw == raw`, hermes_config.rs:445), so any formatting/quoting/key-order difference in a semantically unchanged section causes a write + backup; HermesModelConfig.extra is still `HashMap<String, serde_json::Value>` (137). OpenClaw typed structs still use HashMap (99-185), so real edits reorder keys.

**Proposal.** Already done in phase 1: see note. Remaining scope: Hermes section writer: compare parsed existing section with new value and skip on equality. Switch HashMap extras (Hermes model extra, OpenClaw typed structs) to IndexMap. Optional: merge duplicated backup helpers.

Original proposal: In write_root_section (and the Hermes section writer), parse the existing section and compare it with the new Value; if they are equal, return without saving or creating a backup. Also switch the OpenClaw typed structs and HermesModelConfig.extra from HashMap to IndexMap so real edits keep key order. Optionally merge the two near-identical backup helpers (hermes_config.rs:363-413, openclaw_config.rs:385-435) and create backups as 0600 for hygiene.

**Acceptance criteria**

- [ ] On Unix, new Hermes and OpenClaw backups have mode 0600 inside a 0700 directory (a unit test checks this).
- [ ] get_env_config followed by set_env_config with no edits leaves openclaw.json byte-identical and creates no backup.
- [ ] Only one backup helper implementation remains.

_Related:_ live-config-apps-mcp#11

---

<a id="ccs-158"></a>

### CCS-158 — Keep the next section's comment banner when replacing a Hermes YAML section

**P3** · Fix (bug) · effort **S** · area `live-config-apps-mcp` (live-config-apps-mcp) · epic E2 (Live config, MCP, skills and sessions) · confidence high

**Where:** `src-tauri/src/hermes_config.rs:245-258`, `src-tauri/src/hermes_config.rs:266-291`, `src-tauri/src/hermes_config.rs:325-345`, `src-tauri/src/hermes_config.rs:1269-1287`

**Problem.** Suppose a Hermes config.yaml uses section banners, such as `# ===== Agent settings =====` above `agent:`. On the first switch or MCP toggle, the banner and separating blank line of whatever section follows `model:` or `mcp_servers:` are deleted. Repeated writes keep stripping notes the user wrote in their config.

**Evidence.**

> find_yaml_section_range still ends a section only at the next top-level key line (`} else if section_start.is_some() && is_top_level_key_line(line) {` ... `return Some((section_start.unwrap(), offset));`), and comment lines never count as keys, so the banner before the next key belongs to the replaced section. The test still pins it (1285-1286 `// Comments and blank lines between sections are included in the prior section` / `assert!(section.contains("# This is a comment"));`). replace_yaml_section writes raw[..start] + serialized + remainder.

**Proposal.** In find_yaml_section_range, when the next top-level key (or end of file) is reached, move the end back over trailing blank lines and column-0 `#` lines. They then stay with the following section, with one newline kept as separator.

Update find_section_with_comments_between to assert the comment falls outside the range. Add a replace_yaml_section test asserting the banner survives.

**Acceptance criteria**

- [ ] Replacing `model` in the test YAML keeps `# This is a comment` and the blank line directly before `agent:`.
- [ ] Comment lines after the last section at end of file survive replacing that section.
- [ ] The existing CRLF and duplicate-section tests still pass.

_Related:_ live-config-apps-mcp#12

---

<a id="ccs-159"></a>

### CCS-159 — Unwrap Windows `cmd /c` on Claude MCP import so stored specs stay cross-platform

**P3** · Fix (bug) · effort **S** · area `live-config-apps-mcp` (live-config-apps-mcp) · epic E2 (Live config, MCP, skills and sessions) · confidence medium

**Where:** `src-tauri/src/mcp/claude.rs:49-72`, `src-tauri/src/claude_mcp.rs:46-60`, `src-tauri/src/mcp/validation.rs:59-110`

**Problem.** Servers imported on Windows from an already-wrapped ~/.claude.json are stored as `command: "cmd"`. The file may have been wrapped by CC Switch itself or by following Claude Code's /doctor advice.

After syncing to macOS or Linux, those servers are written with `cmd` into Claude, Codex, Gemini, OpenCode and Hermes, and fail to start. On Windows itself, Codex, Gemini and OpenCode also receive a wrapper that only Claude needed.

**Evidence.**

> normalize_spec now unwraps the wrapper for equality checks (validation.rs:100-105 `let is_cmd = matches!(command.to_ascii_lowercase().as_str(), "cmd" | "cmd.exe"); ... if is_cmd && has_c && args.len() >= 2 {`), so conflict detection (CCS-072) treats wrapped/unwrapped as equal. Claude import still stores the live spec verbatim: `McpServer::imported(id, spec.clone(), &AppType::Claude)` (mcp/claude.rs:68).

**Proposal.** Already done in phase 1: see note. Remaining scope: Unwrap `cmd /c <wrapped>` in Claude import before storing, so DB specs synced to macOS/Linux don't carry `command: cmd`. Reuse the unwrap logic from normalize_spec.

Original proposal: Add a platform-independent `unwrap_windows_cmd(spec)`. When command is `cmd` or `cmd.exe` (case-insensitive), args[0] is `/c`, and the file stem of args[1] is in the wrap list, set command = args[1] and args = args[2..].

Apply it in Claude import and in the shared normalize_spec used for conflict detection. Keep wrapping only at write time on Windows.

**Acceptance criteria**

- [ ] Importing `{command: "cmd", args: ["/c", "npx", "-y", "foo"]}` stores `{command: "npx", args: ["-y", "foo"]}` on every OS.
- [ ] `cmd /c mytool.bat` (not in the wrap list) is left unchanged.
- [ ] The existing Windows wrap tests still pass, and Claude output on Windows is still wrapped.

_Related:_ live-config-apps-mcp#14

---

<a id="ccs-160"></a>

### CCS-160 — Route claude_plugin config.json writes through shared helpers and stop clobbering files

**P3** · Fix (reliability) · effort **S** · area `live-config-codex-gemini-grok` (live-config-codex-gemini-grok) · epic E2 (Live config, MCP, skills and sessions) · confidence high

**Where:** `src-tauri/src/claude_plugin.rs:10-16`, `src-tauri/src/claude_plugin.rs:40-77`, `src-tauri/src/claude_plugin.rs:80-108`, `src-tauri/src/config.rs:50-56`

**Problem.** A malformed ~/.claude/config.json loses all its other keys on the next Claude switch, and a crash mid-write leaves it truncated. A primaryApiKey set before the integration was enabled is lost once it is disabled. Tests that touch this module write into the developer's real home directory.

**Evidence.**

> Fixed: home dir now via `crate::config::get_home_dir()` (claude_plugin.rs:15, CCS-001 e10bc7f) and writes go through `atomic_write` (72, 106; CCS-036 2d18c83). Remaining: claude_dir() still duplicates config::get_claude_config_dir; unparsable/non-object config.json is still replaced (`_ => serde_json::json!({}),`, 49); primaryApiKey is overwritten with "any" and clear_claude_config just removes it (`obj.remove("primaryApiKey")`, 100) without restoring a prior value; module still has no tests.

**Proposal.** Already done in phase 1: see note. Remaining scope: Error (or back up) on parse failure instead of starting from {}; save/restore a pre-existing non-"any" primaryApiKey; reuse get_claude_config_dir; add tests.

Original proposal: - Resolve the directory with crate::config::get_claude_config_dir().
- On a parse failure, return an error (or write a .bak first) instead of starting from {}.
- Write through config::atomic_write, keeping key order with to_string_pretty.
- When overwriting a primaryApiKey other than "any", save it under a cc-switch-owned key and restore it in clear_claude_config.
- Delete the unreachable dirs::home_dir fallback in prompt_files.rs.
- Add tempdir tests using CC_SWITCH_TEST_HOME.

**Acceptance criteria**

- [ ] claude_plugin respects CC_SWITCH_TEST_HOME and the Claude override dir through config::get_claude_config_dir.
- [ ] With a malformed config.json, write_claude_config returns Err and leaves the file byte-identical.
- [ ] Enabling then disabling restores a pre-existing primaryApiKey, and writes go through atomic_write.
- [ ] Unit tests cover first write (returns true), repeated write (returns false), clear, and is_claude_config_applied.

_Related:_ live-config-codex-gemini-grok#9

---

<a id="ccs-161"></a>

### CCS-161 — CCS-056 remainder: built-in prices deleted before the upgrade reappear once

**P3** · Fix (data) · effort **S** · area `persistence-analytics` (persistence-analytics) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Where:** `src-tauri/src/database/schema/pricing_seed.rs:1283`, `src-tauri/src/database/sync_policy.rs:27`

**Problem.** Users see deleted built-in prices come back after upgrading, or after syncing with an older device.

**Evidence.**

> Seeding skips only model ids recorded in model_pricing_deleted_seeds, a table that did not exist before CCS-056, so earlier deletions have no record. Recorded as the CCS-056 partial. A sync import from a pre-CCS-056 client also brings an empty model_pricing_deleted_seeds table.

**Proposal.** On the first run of the new seed logic, record as deleted any seed id missing from a non-empty model_pricing table. When merging a sync import without the table, keep the local deleted-seed rows.

**Acceptance criteria**

- [ ] Upgrade test: a DB missing seed X before upgrade still lacks X after startup.

_Related:_ new#19

---

<a id="ccs-162"></a>

### CCS-162 — webdav_sync_save_settings and s3_sync_save_settings still read-modify-write sync settings outside the settings lock

**P3** · Fix (race) · effort **S** · area `sync-backup-deeplink` (sync-backup-deeplink) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Where:** `src-tauri/src/commands/webdav_sync.rs:142`, `src-tauri/src/commands/s3_sync.rs:149`, `src-tauri/src/settings.rs:1301`

**Problem.** An auto-sync that finishes between the read and the write has its status (last_remote_manifest_hash, remote_conflict, last_error) overwritten with the stale copy. That can cause a false conflict on the next auto upload or hide a real one.

**Evidence.**

> `let existing = settings::get_webdav_sync_settings();` ... `sync_settings.status = existing_settings.status.clone();` ... `settings::set_webdav_sync_settings(Some(sync_settings))`. The read and the mutate_settings write take the lock separately. CCS-031 moved save_settings to replace_settings_with for this reason, but these two commands were not changed.

**Proposal.** Do the merge inside a single locked closure (a new settings::update_webdav_sync_settings_with(|current| ...) built on replace_settings_with / mutate_settings).

**Acceptance criteria**

- [ ] Concurrency test: a save running in parallel with update_webdav_sync_status keeps the newest status.
- [ ] The same applies to S3.

_Related:_ new#7

---

<a id="ccs-163"></a>

### CCS-163 — Show rollup data in single-day trends and use a DST-safe local-midnight helper

**P3** · Fix (bug) · effort **S** · area `persistence-analytics` (persistence-analytics) · epic E1 (Backup, sync and persistence integrity) · confidence medium

**Where:** `src-tauri/src/services/usage_stats.rs:852-853`, `src-tauri/src/services/usage_stats.rs:895-905`, `src-tauri/src/services/usage_stats.rs:454`, `src-tauri/src/services/usage_stats.rs:495-505`

**Problem.** When the user selects a single day older than the 30-day retention (00:00-23:59 in the date-range picker, which allows any past date), the summary cards show that day's totals from rollups, but the hourly trend chart is all zeros because that path reads only detail rows. In time zones that skip local midnight on the DST start day (e.g. America/Santiago, America/Havana), local_day_start_rfc3339 labels that day's bucket with the current time, so the daily chart plots it at 'now' as a duplicated or misplaced x-axis point. compute_local_midnight_cutoff already handles this gap.

**Evidence.**

> Ranges <= 24 h still take the hourly path (`if duration <= 24 * 60 * 60 {`, 852) that reads only `FROM proxy_request_logs l {detail_join} WHERE l.created_at >= ?1 AND l.created_at <= ?2` (901-902). local_day_start_rfc3339 still falls back to now on a DST gap: `chrono::LocalResult::None => None, }) .unwrap_or_else(Local::now);` (501-503).

**Proposal.** In the hourly path, when the range covers whole local days that have rollups but no detail rows, either switch to daily granularity or add the rollup totals as one bucket, and return a flag so the chart can say hourly detail is no longer retained. Replace local_day_start_rfc3339's Local::now fallback with the gap handling compute_local_midnight_cutoff uses (first valid instant after midnight) through a shared helper, and make the timezone injectable so tests can use chrono-tz.

**Acceptance criteria**

- [ ] With a day older than retention rolled up, get_daily_trends for 00:00-23:59:59 of that day returns totals equal to get_usage_summary for the same range.
- [ ] In a test using America/Santiago on its DST start date, the bucket date is 01:00 local on that day, not the current time.
- [ ] local_day_start_rfc3339 and compute_local_midnight_cutoff share one helper.

_Related:_ persistence-analytics#12

---

## M8 · Forms, panels and i18n

<a id="ccs-164"></a>

### CCS-164 — Make tray switch/Auto clicks report failures, roll back flags and resync the menu

**P2** · Fix (bug) · effort **S** · area `app-shell-commands` (app-shell-commands) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src-tauri/src/tray.rs:470`, `src-tauri/src/tray.rs:504`, `src-tauri/src/tray.rs:593`, `src-tauri/src/tray.rs:711`, `src-tauri/src/tray.rs:908`, `src-tauri/src/bootstrap/tray.rs:16`, `src-tauri/src/commands/failover.rs:99`, `src-tauri/src/proxy/failover_switch.rs:113`, `src-tauri/src/services/provider/mod.rs:2793`

**Problem.** A failed tray switch leaves two providers checked (the real current one and the clicked one) and Auto failover silently turned off for that app. The user sees no error, so they believe the switch happened. A failed Auto click leaves takeover enabled and the flags set to true in the DB, while the main window and tray still show the previous state.

**Evidence.**

> handle_provider_click still writes flags before switching: `.set_proxy_flags_sync(app_type_str, proxy_enabled, false)?;` then `ProviderService::switch(...)?;` (tray.rs:603-609); errors only logged in the spawn_blocking wrapper (tray.rs:492-495). handle_auto_click returns after start/takeover/`set_proxy_flags_sync(app_type_str, true, true)?` when switch_proxy_target fails (tray.rs:553-565). Tray disables official providers only when `is_proxy_running && (...)` (tray.rs:711) while switch() blocks on backup/placeholder regardless of running state (services/provider/mod.rs:2790-2813). create_tray_menu+set_menu copies remain at tray.rs:568, 612, commands/failover.rs:99, proxy/failover_switch.rs:113, bootstrap/tray.rs:16.

**Proposal.** - Run the switch first and save flag changes only if it succeeds, or restore the previous flags on error. For Auto, undo takeover and flags when switch_proxy_target fails.
- In every outcome, call the existing tray::refresh_tray_menu (tray.rs:908) from a finally-style path. Replace the other five create_tray_menu+set_menu copies with it: tray.rs:568 and 612, lib.rs:197, commands/failover.rs:175 and proxy/failover_switch.rs:113.
- Emit `tray-action-failed {appType, message}` and show it as a frontend toast. An OS notification for a hidden window needs tauri-plugin-notification, which is not a dependency today; add it deliberately or skip it.
- Share one 'official provider blocked under takeover' check between the tray and switch().

**Acceptance criteria**

- [ ] When switch() fails from a tray click, auto_failover_enabled is unchanged and the rebuilt menu shows only the actual current provider checked.
- [ ] A tray-action-failed event carrying the localized error is emitted and shown as a toast.
- [ ] Tray item disabling and switch() blocking use the same check (unit test).
- [ ] create_tray_menu + set_menu appear in exactly one helper.

_Related:_ app-shell-commands#6

---

<a id="ccs-165"></a>

### CCS-165 — Run CLI version probes off async workers with timeouts; fetch only npm dist-tags

**P2** · Fix (reliability) · effort **S** · area `app-shell-commands` (app-shell-commands) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src-tauri/src/commands/misc.rs:736`, `src-tauri/src/commands/misc.rs:1020`, `src-tauri/src/commands/misc.rs:920`, `src/components/settings/AboutSection.tsx:350`, `src-tauri/src/proxy/http_client.rs:237`

**Problem.** On a 4-core machine, opening Settings → About can stall in-flight proxied Claude/Codex requests until the probes finish. A CLI whose --version waits on the network or on input, or an interactive shell rc, holds a worker indefinitely and the About spinner never stops. Each refresh downloads large uncompressed packuments for @anthropic-ai/claude-code, @openai/codex and @google/gemini-cli, which is slow on metered or proxied connections.

**Evidence.**

> async get_single_tool_version_impl calls blocking `try_get_version(tool)` / try_get_version_wsl / scan_cli_version directly (misc.rs:753-768). try_get_version: `Command::new(shell).arg(flag).arg(format!("{tool} --version")).output()` with no timeout (misc.rs:1029-1032). AboutSection still fires `Promise.all(TOOL_NAMES.map((toolName) => refreshToolVersions([toolName], ...)))` (AboutSection.tsx:350-354). fetch_npm_dist_tags still GETs `https://registry.npmjs.org/{package}` (full packument) via shared client with `.timeout(Duration::from_secs(600))` and `.no_gzip()` (http_client.rs:237-243).

**Proposal.** - Run local probes through spawn_blocking with a per-probe deadline: spawn, then wait with a timeout and kill the process after about 10 s, returning FoundButFailed("timeout").
- Fetch https://registry.npmjs.org/-/package/<pkg>/dist-tags (a few hundred bytes) with a per-request .timeout(10s).
- Evaluate all tools with join_all inside get_tool_versions so the frontend can make a single call.

**Acceptance criteria**

- [ ] A fake tool whose --version sleeps for 60 s returns a timeout result within about 10 s, and its process is killed.
- [ ] No std::process::Command runs directly on an async task in the tool-version path; all of them go through spawn_blocking.
- [ ] Latest-version requests use the dist-tags endpoint with an explicit timeout of 10 s or less.

_Related:_ app-shell-commands#9

---

<a id="ccs-166"></a>

### CCS-166 — Persist 'Not set' for the OpenClaw default primary model instead of keeping the old one

**P2** · Fix (bug) · effort **S** · area `feature-panels-ui` (feature-panels-ui) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/openclaw/AgentsDefaultsPanel.tsx:130`, `src-tauri/src/openclaw_config.rs:842`

**Problem.** Choosing 'Not set' sets primaryModel to ''. With no fallbacks, neither branch runs, so updated.model keeps the object copied from defaults. set_agents_defaults writes the object as-is and the success toast shows, but after refetch the old primary model is back. Users cannot clear the default model from the UI. With fallbacks but no primary, the panel writes primary: '', an empty model reference it never validates.

**Evidence.**

> handleSave still spreads `{ ...defaults }` and only sets model when primary or fallbacks exist: `if (primaryModel) {...} else if (fallbackList.length > 0) { updated.model = { primary: "", fallbacks: fallbackList }; }` with no else branch (AgentsDefaultsPanel.tsx:133-145), so choosing 'Not set' keeps the old model. No component test (only tests/.../openclaw.utils.test.ts).

**Proposal.** Add `else { delete updated.model; }` for the case with no primary and no fallbacks. Then either block saving fallbacks without a primary (inline validation), or document that an empty primary is valid for OpenClaw. Add component tests for the save payload; the panel has none today, and the existing OpenClaw tests cover only utils.

**Acceptance criteria**

- [ ] Given defaults.model = { primary: 'p/m' }, choosing 'Not set' with no fallbacks and saving calls the save mutation with an object that has no model key.
- [ ] Saving fallbacks without a primary either shows a validation message or follows behaviour that a test pins down.
- [ ] Unknown fields in defaults (for example models) are still present in the save payload.

_Related:_ feature-panels-ui#6

---

<a id="ccs-167"></a>

### CCS-167 — Add Hermes to the session provider filter and derive options from one app registry

**P2** · Fix (bug) · effort **S** · area `feature-panels-ui` (feature-panels-ui) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/sessions/SessionManagerPage.tsx:84`, `src/components/sessions/SessionManagerPage.tsx:1063`, `src-tauri/src/session_manager/mod.rs:65`

**Problem.** The backend scans Hermes sessions (session_manager/mod.rs:65 spawns hermes::scan_sessions), App.tsx (224-232) opens the sessions view for Hermes, and the filter starts at appId (lines 212-214), so it can be 'hermes'. But the SelectContent, which closes at line 1131 right after the gemini item, has no Hermes option. Once the user switches to another filter, there is no way back to a Hermes-only list; Hermes sessions are reachable only under 'All'. The trigger tooltip also shows the raw id (1053-1055). The root cause is that the provider list is maintained by hand in several places: here, in AppSwitcher (ALL_APPS/appDisplayName), in sessions/utils.ts and in config/appConfig.tsx.

**Evidence.**

> ProviderFilter type includes `| "hermes";` (SessionManagerPage.tsx:92) and the backend scans hermes (`s.spawn(hermes::scan_sessions)`, session_manager/mod.rs:65), but the hard-coded SelectItems (1063-1131) are all/codex/grokbuild/claude/opencode/openclaw/gemini with no hermes option.

**Proposal.** Define SESSION_PROVIDERS (id, label, icon) next to getProviderIconName in sessions/utils.ts, or derive it from config/appConfig.tsx. Type ProviderFilter as 'all' | SessionProviderId, render the SelectItems by mapping over the array, and use the same label in the tooltip. Add a test that the options match the providers the backend scans.

**Acceptance criteria**

- [ ] The provider filter lists Hermes, and selecting it shows only sessions whose providerId is 'hermes'.
- [ ] The SelectItems are generated from one array; adding an entry adds the option with no other JSX edits.
- [ ] The filter tooltip shows a readable label rather than the raw id.
- [ ] A unit test asserts that the option ids are exactly codex, claude, opencode, openclaw, gemini, hermes and grokbuild.

_Related:_ feature-panels-ui#7

---

<a id="ccs-168"></a>

### CCS-168 — Run live-config sync when only the Hermes config directory changes

**P2** · Fix (bug) · effort **S** · area `frontend-shell-data` (frontend-shell-data) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/hooks/useSettings.ts:345`, `src/hooks/useSettings.ts:365`, `src/hooks/useSettings.ts:454`, `src/hooks/useSettingsForm.ts:149`, `src/hooks/useSettingsForm.ts:223`

**Problem.** In Settings > Advanced the user points Hermes at a custom config directory, changes nothing else and clicks Save. All six *DirChanged flags (claude, codex, gemini, grok, opencode, openclaw) are false, so syncCurrentProvidersLiveSafe() is skipped. Hermes is an additive-mode app, and that sync would have written every Hermes provider into the new directory's config. Instead the new directory contains none of the CC Switch providers until the next add or switch. hermesConfigDir is also missing from all three sanitizers (form seed 122-127, reset 189-194, both save payloads), although resetSettings (useSettings.ts:116) handles it.

**Evidence.**

> saveSettings still computes changed flags only for claude/codex/gemini/grok/opencode/openclaw and gates syncCurrentProvidersLiveSafe on `(claudeDirChanged || codexDirChanged || geminiDirChanged || grokDirChanged || opencodeDirChanged || openclawDirChanged)` (useSettings.ts:454-467); no hermesDirChanged and the payload (365-373) does not sanitize hermesConfigDir. useSettingsForm seed/reset lists (149-154, 223-228) also omit hermesConfigDir.

**Proposal.** Define a single APP_CONFIG_DIR_FIELDS table (claudeConfigDir through hermesConfigDir) next to useDirectorySettings' app-to-field map. Derive the sanitization in the seed, reset, autosave and save paths, and the changed-directory check, from that table, so the next app cannot be missed.

**Acceptance criteria**

- [ ] Hook test: saveSettings after changing only hermesConfigDir calls sync_current_providers_live exactly once.
- [ ] A test asserts that every SettingsFormState key ending in 'ConfigDir' is listed in APP_CONFIG_DIR_FIELDS.
- [ ] A whitespace-only hermesConfigDir is saved as undefined.

_Related:_ frontend-shell-data#5

---

<a id="ccs-169"></a>

### CCS-169 — Handle failures of Remove-from-config and Delete in the provider confirm dialog

**P2** · Fix (bug) · effort **S** · area `frontend-shell-data` (frontend-shell-data) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/app/ProvidersView.tsx:152`, `src/components/app/ProvidersView.tsx:393`, `src/hooks/useProviderActions.ts:325`, `src/lib/query/mutations.ts:196`

**Problem.** The user picks 'Remove from config' on an OpenCode, OpenClaw or Hermes provider, but the live file can't be parsed or written (for example a hand-edited, malformed opencode.json, or a permission error). removeFromLiveConfig rejects with a string. No toast appears, setConfirmAction(null) is skipped so the dialog stays open, and the rejection is unhandled; each retry fails the same silent way. When the backend refuses a delete (for example because settings.json and the DB disagree on the current provider), the mutation shows its toast, but mutateAsync rethrows, so the dialog stays open and the rejection is unhandled. Confirm stays enabled while the request is in flight, so double clicks send duplicate requests.

**Evidence.**

> handleConfirmAction has no try/catch: `await providersApi.removeFromLiveConfig(provider.id, activeApp);` ... `await deleteProvider(provider.id); } setConfirmAction(null);` (ProvidersView.tsx:156-171), called as `onConfirm={() => void handleConfirmAction()}` (393). A remove failure shows no toast and leaves the dialog open with an unhandled rejection; a delete failure gets the mutation onError toast (mutations.ts:196-204) but still leaves the dialog open (mutateAsync rethrows).

**Proposal.** Wrap the handler in try/catch/finally. On a remove failure, show a localized toast with extractErrorMessage(error). Close the dialog in finally, or keep it open on purpose with an inline error. Track a pending flag and pass it to ConfirmDialog to disable Confirm. Move remove-from-live into useProviderActions as a mutation that reuses the shared provider-cache invalidation helper.

**Acceptance criteria**

- [ ] App test: when removeFromLiveConfig rejects with a string, an error toast containing that string appears and no unhandled rejection is reported.
- [ ] App test: when delete rejects, the dialog closes (or shows the error inline) and no unhandled rejection is reported.
- [ ] The Confirm button is disabled while the action is pending.

_Related:_ frontend-shell-data#6

---

<a id="ccs-170"></a>

### CCS-170 — Localize hard-coded Chinese names in Gemini, universal and coding-plan presets

**P2** · Fix (i18n) · effort **S** · area `presets-i18n-icons` (presets-i18n-icons) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src/config/geminiProviderPresets.ts:431-442`, `src/config/universalProviderPresets.ts:74-88`, `src/components/universal/UniversalProviderFormModal.tsx:105`, `src/components/universal/UniversalProviderFormModal.tsx:383`, `src/components/providers/forms/ProviderPresetSelector.tsx:459`, `src/config/codingPlanProviders.ts:25-53`, `src/components/UsageScriptModal.tsx:1071`, `src/config/claudeProviderPresets.ts:130`, `src/config/claudeDesktopProviderPresets.ts:255`, `src/config/codexProviderPresets.ts:157`, `src/config/hermesProviderPresets.ts:287`, `src/config/openclawProviderPresets.ts:149`, `src/config/opencodeProviderPresets.ts:510`

**Problem.** en and ja users see Chinese labels in the Gemini preset grid, on the "火山Agentplan" preset in six app grids, in both universal-provider pickers and on the Usage-script coding-plan buttons. A custom universal provider created in English is saved under the Chinese name "自定义网关". The Gemini grid also offers two different 'custom' entries.

**Evidence.**

> Gemini catalog still ends with `name: "自定义", ... description: "自定义 Gemini API 端点", category: "custom"` (gemini:431-442). Universal presets: `name: "自定义网关"`, Chinese NewAPI/custom descriptions, no nameKey; modal does `setName(preset.name)` (105) and renders `{preset.name}` (383). Coding-plan labels like "火山方舟 (Volcengine)" render via `{cp.label}` (UsageScriptModal.tsx:1071). "火山Agentplan" has no nameKey in any of the 6 catalogs.

**Proposal.** Give universal and Gemini presets nameKey/descriptionKey and render them through t(), including setName(t(nameKey)). Remove the Gemini "自定义" preset, since the Custom button already covers it, or filter category "custom" out of the grid. Add a nameKey for "火山Agentplan" in all six catalogs that carry it. Give coding-plan entries a labelKey or an English-first label. Delete or localize the unrendered Gemini description fields. Add the new keys to all 4 locales.

**Acceptance criteria**

- [ ] Every CJK-containing name, description or label field under src/config belongs to an entry that also has a nameKey, descriptionKey or labelKey.
- [ ] With language=en, the Gemini preset grid shows exactly one 'Custom' entry.
- [ ] With language=en, choosing the custom-gateway universal preset pre-fills an English name and shows an English description.

_Related:_ presets-i18n-icons#7

---

<a id="ccs-171"></a>

### CCS-171 — Restore direct model list when Claude Desktop model mapping is toggled back off

**P2** · Fix (bug) · effort **S** · area `provider-forms-apps-list` (provider-forms-apps-list) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src/components/providers/forms/ClaudeDesktopProviderForm.tsx:472-494`, `src/components/providers/forms/ClaudeDesktopProviderForm.tsx:205-216`, `src/components/providers/forms/ClaudeDesktopProviderForm.tsx:312`, `src/components/providers/forms/ClaudeDesktopProviderForm.tsx:658`, `tests/components/ClaudeDesktopProviderForm.test.tsx`

**Problem.** Toggling mapping on and off (for example just to look at it) and then saving replaces a deliberate direct list (e.g. claude-sonnet-4-6 or gateway-specific ids) with four pinned ids. It also turns an intentionally empty list, meaning 'use /v1/models discovery', into a fixed one. Claude Desktop then offers models the gateway may not serve, and those requests fail upstream.

**Evidence.**

> handleModelMappingChange only rewrites routes when checked: `setMode(checked ? "proxy" : "direct"); if (checked) { ... return normalizeProxyRows(...) }`; no off-branch. normalizeProxyRows replaces route ids with ROLE_ROUTE_IDS; on submit `model: mode === "direct" ? route.route : ...` (658) saves those role ids as the direct list. Tests still don't toggle on then off.

**Proposal.** Keep direct-mode rows and proxy-mode rows in separate state, or snapshot the direct rows in a ref when switching to proxy. Restore the direct rows when switching back, and pick the row set by mode at submit. If the direct list changed, expand the direct section so the user sees it.

**Acceptance criteria**

- [ ] Test: a provider with direct routes [claude-sonnet-4-6] → toggle on → toggle off → submit saves claudeDesktopModelRoutes containing only claude-sonnet-4-6.
- [ ] Test: a new provider in direct mode with no routes → toggle on → off → submit saves an empty route map.
- [ ] Proxy-mode behaviour (four normalized rows, default seeding) is unchanged, and the 7 existing tests still pass.

_Related:_ provider-forms-apps-list#3

---

<a id="ccs-172"></a>

### CCS-172 — Reject duplicate OpenCode model IDs and option keys instead of silently overwriting

**P2** · Fix (bug) · effort **S** · area `provider-forms-apps-list` (provider-forms-apps-list) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src/components/providers/forms/OpenCodeFormFields.tsx:286-300`, `src/components/providers/forms/OpenCodeFormFields.tsx:881`, `src/components/providers/forms/OpenCodeFormFields.tsx:413-429`, `src/components/providers/forms/OpenCodeFormFields.tsx:526-538`, `src/components/providers/forms/OpenCodeFormFields.tsx:361`, `src/components/providers/forms/hooks/useOpencodeFormState.ts:179-202`, `src/components/providers/forms/helpers/opencodeFormUtils.ts:48-52`

**Problem.** Picking a fetched model that is already in the list, or renaming a model to an existing ID, silently deletes a model together with its display name, options and limits. An extra option named apiKey or baseURL silently replaces the provider's API key or endpoint in the saved opencode config.

**Evidence.**

> `if (oldKey === newKey || !newKey.trim()) return; ... if (k === oldKey) { newModels[newKey] = v; }` with no collision check; same pattern in handleModelOptionKeyChange and handleExtraOptionKeyChange. Extra options are written via `config.options[trimmedKey] = JSON.parse(v)` after only deleting non-known keys, so an extra key 'baseURL'/'apiKey'/'headers' overwrites the structured value. Only handleHeaderKeyChange returns boolean and rejects duplicates.

**Proposal.** Make handleModelIdChange, handleModelOptionKeyChange and handleExtraOptionKeyChange return a boolean, like handleHeaderKeyChange. Reject duplicates, and for extra options also reject the OPENCODE_KNOWN_OPTION_KEYS. On rejection, revert the input and show an inline message. Mark or disable IDs that are already present in the fetched-model dropdown.

**Acceptance criteria**

- [ ] Test: with models {a, b}, renaming a→b keeps both models and shows a duplicate warning.
- [ ] Test: selecting an existing ID from the fetched-models dropdown does not reduce the model count.
- [ ] Test: an extra option key 'apiKey' is rejected and options.apiKey keeps the structured value.
- [ ] Test: renaming a per-model option key to an existing key is rejected.

_Related:_ provider-forms-apps-list#6

---

<a id="ccs-173"></a>

### CCS-173 — Allow saving model prices with more than 4 decimals in PricingEditModal

**P2** · Fix (bug) · effort **S** · area `settings-proxy-usage-ui` (settings-proxy-usage-ui) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/usage/PricingEditModal.tsx:20`, `src/components/usage/PricingEditModal.tsx:99`, `src/components/usage/PricingEditModal.tsx:185`, `src-tauri/src/database/schema/pricing_seed.rs:569`, `src-tauri/src/services/usage_stats.rs:2653`, `src/components/usage/PricingConfigPanel.tsx`

**Problem.** Two kinds of rows cannot be saved, even when the only change is the display name:
- the seeded DeepSeek V4 Pro row (cache read 0.003625);
- any row imported from models.dev with 5-6 decimals.

The webview shows a native 'enter a valid value' bubble (nearest 0.0036 / 0.0037) and handleSubmit never runs, so users have to round prices and usage is billed wrongly.

Separately, using Add with an ID that already exists silently replaces that model's pricing.

**Evidence.**

> `const PRICE_INPUT_STEP = "0.0001";` (PricingEditModal.tsx:20) is still applied to all four price inputs (185, 202, 222, 242) of a form submitted via `type="submit"` (99) with no noValidate, so native validation blocks values like the seeded "0.003625" (schema/pricing_seed.rs:569). Backend still upserts silently with `INSERT OR REPLACE INTO model_pricing` (usage_stats.rs:2653) and PricingConfigPanel has no existing-model check.

**Proposal.** 1. Use `step="any"` on the four price inputs, or add `noValidate` to the form. Keep isNonNegativeDecimalString and the backend Decimal parse as the source of truth.
2. In add mode, check the entered modelId against the useModelPricing() data. Require confirmation, or show an inline error, before overwriting.
3. Apply the same check to the models.dev import.
4. Update the existing test that pins step=0.0001.

**Acceptance criteria**

- [ ] Editing a row whose cache read price is 0.003625 and pressing Save persists the exact string 0.003625.
- [ ] Negative, empty or non-numeric prices are still rejected with the usage.invalidPrice toast.
- [ ] Adding a model whose ID already exists either asks before overwriting or is blocked with a message.
- [ ] PricingEditModal tests cover a 6-decimal value passing checkValidity() and being submitted.

_Related:_ settings-proxy-usage-ui#3

---

<a id="ccs-174"></a>

### CCS-174 — Show error and retry in CopilotQuotaFooter instead of hiding it on query failure

**P2** · Fix (bug) · effort **S** · area `settings-proxy-usage-ui` (settings-proxy-usage-ui) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/CopilotQuotaFooter.tsx:59`, `src/lib/query/copilot.ts:28`, `src/lib/query/copilot.ts:62`, `src/lib/query/subscription.ts:45`

**Problem.** If the Copilot token is expired or revoked, or the network is down when the card mounts, the query rejects and data stays undefined. The footer disappears with no error and no refresh button; the !quota.success branch (:61-82) is dead code. If an earlier fetch succeeded, react-query keeps that result indefinitely, so an expired token keeps showing an old quota with no sign of failure.

**Evidence.**

> CopilotQuotaFooter still returns nothing on query failure: `if (!quota) return null;` then `if (!quota.success) {` (CopilotQuotaFooter.tsx:59-62), but useCopilotQuota's queryFn only ever returns `success: true` or throws (copilot.ts:30-55), with `retry: 1` and no keep-last-good. useQuotaKeepLastGood/QUERY_REJECTED_PLACEHOLDER (subscription.ts:22, 45) is still module-private and unused for Copilot.

**Proposal.** 1. Export useQuotaKeepLastGood from lib/query/subscription.ts or a shared module.
2. Wrap useCopilotQuota with it, using accountId as the scope key, so that rejections produce the failure placeholder.
3. Make CopilotQuotaFooter a thin wrapper that renders SubscriptionQuotaView, as CodexOauthQuotaFooter does.
4. Delete the custom formatRelativeTime, 'now' ticker and progress-bar code in CopilotQuotaFooter.tsx.

**Acceptance criteria**

- [ ] When the first Copilot quota query rejects, the footer shows the failure state with the error text and a working refresh button.
- [ ] When a previously successful query starts failing, the old value is shown only within the keep-last-good window; after that, the failure state appears.
- [ ] CopilotQuotaFooter.tsx is a thin wrapper with no local formatRelativeTime and no tier-bar markup.
- [ ] Tests cover the first-failure, stale-success and success rendering paths.

_Related:_ settings-proxy-usage-ui#7

---

<a id="ccs-175"></a>

### CCS-175 — Fix AppImage autostart and deep-link handler paths; reconcile launch-on-startup

**P2** · Fix (bug) · effort **M** · area `app-shell-commands` (app-shell-commands) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src-tauri/src/auto_launch.rs:19`, `src-tauri/src/bootstrap/deeplink.rs:106`, `src/hooks/useSettings.ts:248`, `src/hooks/useSettings.ts:387`, `src-tauri/src/commands/settings.rs:868`

**Problem.** AppImage users (the universal Linux artifact built by release.yml) enable 'Launch on startup', and nothing starts at the next login because the Exec path no longer exists. Install paths containing spaces also break the entry. After the AppImage is moved or replaced by a file with a different name, ccswitch:// links stop opening the app. If enabling fails, launch_on_startup stays true while the OS has no entry, and the toggle never corrects itself.

**Evidence.**

> auto_launch.rs:20-29 still uses `std::env::current_exe()` with `let app_path = exe_path;` on non-macOS; no APPIMAGE handling anywhere in src-tauri. Linux deep-link registration still skipped when the handler file exists: `.map(|d| !d.join("applications/cc-switch-handler.desktop").exists())` (bootstrap/deeplink.rs:106-110). useSettings.ts saves settings via saveMutation first, then calls setAutoLaunch and only toasts on failure (useSettings.ts:248-266). get_auto_launch_status has no frontend caller and nothing reconciles launch_on_startup at startup.

**Proposal.** - On Linux use app.env().appimage (falling back to current_exe) and quote it in the autostart Exec; write the .desktop file ourselves if the crate cannot quote.
- Replace the 'handler file exists → skip' check (lib.rs:857-871) with a comparison of the file's Exec against the quoted current path, and call register_all() only when they differ. Calling it unconditionally would run update-desktop-database and `xdg-mime default` on every launch and override the user's chosen handler.
- Make set_auto_launch the source of truth: call the OS first, persist launch_on_startup only on success, and revert the toggle on failure.
- At startup, reconcile settings.launch_on_startup with is_auto_launch_enabled() and rewrite a stale entry.

**Acceptance criteria**

- [ ] Enabling autostart from an AppImage produces an autostart entry whose Exec is the quoted $APPIMAGE path.
- [ ] After the AppImage is moved and relaunched, Exec in ~/.local/share/applications/cc-switch-handler.desktop points to the new path.
- [ ] If enabling autostart fails, launch_on_startup stays false and the UI toggle reverts.
- [ ] At startup, a mismatch between launch_on_startup and the OS entry is reconciled and logged.

_Related:_ app-shell-commands#7

---

<a id="ccs-176"></a>

### CCS-176 — Call the latest onChange in JsonEditor/MarkdownEditor and reconfigure via compartments

**P2** · Fix (bug) · effort **M** · area `feature-panels-ui` (feature-panels-ui) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/JsonEditor.tsx:145`, `src/components/JsonEditor.tsx:211`, `src/components/MarkdownEditor.tsx:70`, `src/components/MarkdownEditor.tsx:133`, `src/components/mcp/McpFormModal.tsx:225`, `src/components/mcp/McpFormModal.tsx:715`

**Problem.** The EditorView is rebuilt only when darkMode, rows, height, language or the linter change, so its update listener keeps calling the onChange from the render that built it. McpFormModal.handleConfigChange reads formId and formName from that render, where both are '' for a new server.

Repro:
1. Add a server and paste a wrapped snippet such as "filesystem": {...}. The ID and name auto-fill.
2. Rename the ID and set a display name.
3. Edit any character of the config. On every keystroke the ID and name reset to 'filesystem' (or a uniquified variant), so the server can be saved under the wrong ID.

The TOML branch at :236 has the same stale read, but it cannot be reached: the only caller passes defaultFormat="json". Other editor consumers pass stable setters or functional updates, so no other concrete repro was found. The JsonEditor test mock always calls the current prop, so the test suite cannot catch this.

Rebuilding the view on a theme change discards undo history and the selection. The 13 copy-pasted dark-mode observers that start at false (instead of useDarkMode) make every editor opened in dark mode build twice.

**Evidence.**

> JsonEditor listener still calls the onChange captured at mount: `EditorView.updateListener.of((update) => { ... onChange(newValue);` with deps `[darkMode, rows, height, language, jsonLinter]); // 依赖项中不包含 onChange` (JsonEditor.tsx:145-148, 211). MarkdownEditor same pattern (70-72, deps at 133). McpFormModal passes a non-memoized handleConfigChange that reads `!formId.trim()` / formName state (McpFormModal.tsx:225-258, 717), so the stale closure persists. No Compartment/onChangeRef usage.

**Proposal.** In both wrappers:
- Hold onChangeRef = useRef(onChange), update it on every render, and call onChangeRef.current(...) from the listener.
- Build the view once per mount. Put theme, language, linter, placeholder and readOnly in Compartments, and dispatch compartment.reconfigure(...) from effects instead of destroying the view.
- Call useDarkMode() when darkMode is not passed, and delete the copy-pasted observers.
- Forward `id` to the content element via EditorView.contentAttributes so label htmlFor works, or drop the unused id and showMinimap props.

**Acceptance criteria**

- [ ] A test renders the real JsonEditor, re-renders it with a new onChange, dispatches a change through EditorView.findFromDOM(...), and asserts that only the new callback receives the text.
- [ ] In McpFormModal with the real editor, after the ID auto-fills from a wrapped config and the user edits the ID and name, further config edits leave the user's ID and name unchanged.
- [ ] Toggling the html 'dark' class while an editor is open keeps the same EditorView instance, and undo still restores the text from before the toggle.
- [ ] No file under src/components creates its own MutationObserver for dark mode, and an editor opened in dark mode constructs exactly one EditorView.

_Related:_ feature-panels-ui#3

---

<a id="ccs-177"></a>

### CCS-177 — Fix TS/Rust contract drift: unpersisted autoSyncConfirmed, missing update notes

**P2** · Fix (bug) · effort **M** · area `frontend-shell-data` (frontend-shell-data) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/types.ts:391`, `src/components/settings/WebdavSyncSection.tsx:487`, `src/components/settings/WebdavSyncSection.tsx:505`, `src-tauri/src/settings.rs:455`, `src/lib/updater.ts:34`, `src/lib/api/deeplink.ts:11`, `src-tauri/src/deeplink/parser.rs:84`

**Problem.** (1) A user turns on WebDAV auto-sync and accepts the traffic warning. onAutoSave({ autoSyncConfirmed: true }) is saved, but serde drops the unknown field. useSaveSettingsMutation then refetches ['settings'], and the form re-seeds without the flag, so every later attempt to enable auto-sync shows the warning again, even within the same session. (2) checkForUpdate reads `notes` through `as any`, but plugin-updater 2.9 exposes `body`. updateInfo.notes is therefore always undefined, and the release-notes block in AboutSection never renders. (3) The remaining drift is unchecked because there is no ts-rs/specta codegen: Settings declares only 4 of the 8 currentProvider* fields the backend returns, DeepLinkImportRequest.app allows 3 apps while the parser accepts 7, and config.ts declares its own narrow AppType.

**Evidence.**

> Frontend still writes `await onAutoSave?.({ autoSyncConfirmed: true });` (WebdavSyncSection.tsx:505) and gates on `!settings?.autoSyncConfirmed` (487, 524), but Rust AppSettings has failover_confirmed/first_run_notice_confirmed/common_config_confirmed and no auto_sync_confirmed or flatten (settings.rs:425-461), so the confirmation is dropped and re-asked. updater.ts still reads `notes: (update as any).notes,` (43) while the plugin exposes body. deeplink.ts:11 still types `app?: "claude" | "codex" | "gemini";` vs 7 apps in the Rust parser.

**Proposal.** Short term (S): add auto_sync_confirmed: Option<bool> to AppSettings next to failover_confirmed. Map update.body to notes and remove the `as any` casts; version, date and body are typed, and timeout is part of the plugin's CheckOptions. Remove the unused `channel` option. Complete the Settings, ProviderMeta and DeepLinkImportRequest types. Medium term: generate the TS types for AppSettings, Provider/ProviderMeta and DeepLinkImportRequest with ts-rs or tauri-specta, or add a contract test that compares the field names of the serialized Default structs against TS fixtures.

**Acceptance criteria**

- [ ] After the auto-sync warning is accepted, autoSyncConfirmed=true survives a settings refetch and an app restart, and the dialog does not reappear.
- [ ] checkForUpdate returns notes equal to the update body (unit test with a mocked plugin check).
- [ ] src/lib/updater.ts contains no `as any`.
- [ ] A contract test fails when a field is added to AppSettings without updating the TS Settings type.

_Related:_ frontend-shell-data#7

---

<a id="ccs-178"></a>

### CCS-178 — CCS-019 remainder: editing the current provider during proxy takeover saves the DB row before the live backup and live write

**P2** · Fix (bug) · effort **M** · area `provider-domain` (provider-domain) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src-tauri/src/services/provider/mod.rs:2553`, `src-tauri/src/services/provider/mod.rs:2559`

**Problem.** If the backup or live write fails, the command returns an error but the DB already holds the edit. The backup and live file keep the old config, and on proxy stop the stale backup is restored over the user's edit.

**Evidence.**

> In ProviderService::update, the `should_sync_via_proxy` branch runs `state.db.save_provider(app_type.as_str(), &provider)?;` first and then update_live_backup_from_provider and sync_*_live_from_provider_while_proxy_active with `?`. The non-takeover branch uses write_live_then_commit. This is listed as the CCS-019 partial.

**Proposal.** Build and write the backup and live first (capture the previous backup and a LiveSnapshot), then save the row, and roll the backup and live back if the save fails. This mirrors hot_switch_provider_inner's prepare/commit/rollback.

**Acceptance criteria**

- [ ] Injected failure in update_live_backup_from_provider leaves the DB row unchanged (Rust test).
- [ ] Injected DB failure restores the previous backup and live bytes.

_Related:_ new#14

---

<a id="ccs-179"></a>

### CCS-179 — Sync <html lang> with the UI language and unify language/locale mapping helpers

**P2** · Fix (i18n) · effort **M** · area `presets-i18n-icons` (presets-i18n-icons) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src/index.html:2`, `src/i18n/index.ts:9-11`, `src/hooks/useSettingsForm.ts:6-12`, `src/hooks/useDragSort.ts:22-27`, `src/components/usage/RequestDetailPanel.tsx:22-29`, `src/components/usage/format.ts:47-56`, `src/lib/query/queries.ts:43`, `src/components/openclaw/hooks/useOpenClawModelOptions.ts:58`, `src/components/providers/forms/hooks/useOmoModelSource.ts:228`, `src-tauri/src/tray.rs:67`, `tailwind.config.cjs:83-85`

**Problem.** For ja and en users the page is declared zh-CN. Kanji shared with Chinese can render with Chinese glyph forms, screen readers choose a Chinese voice, and spellcheck/hyphenation use the wrong language. With language=ja, provider drag-sort uses en-US collation while request details use ja-JP. New users whose system language is German, French or Korean start in Simplified Chinese.

**Evidence.**

> `<html lang="zh-CN">` and no documentElement.lang / languageChanged handler anywhere in src. `type Language = "zh" | "zh-TW" | "en" | "ja";` duplicated in i18n/index.ts:9 and useSettingsForm.ts:6; `DEFAULT_LANGUAGE: Language = "zh"`. localeCompare still hard-codes "zh-CN" in queries.ts:43, useOpenClawModelOptions.ts:58, useOmoModelSource.ts:228; four separate language-to-locale mappers remain.

**Proposal.** Export SUPPORTED_LANGUAGES, `type Language`, normalizeLanguage() and toBcp47() from src/i18n. Set document.documentElement.lang = toBcp47(lng) on init and on i18n.on('languageChanged'). Replace the duplicate type and the four mappers with these exports, and pass toBcp47(i18n.language) to every localeCompare. Make a product decision on whether unknown locales should default to en, and change getInitialLanguage and the tray map_locale_to_tray_language (and its test) together.

**Acceptance criteria**

- [ ] After switching the UI to ja, en, zh or zh-TW, document.documentElement.lang equals the matching BCP-47 tag (unit test).
- [ ] src contains one `type Language` declaration and one language-to-BCP-47 mapping function (rg check).
- [ ] With language=ja, provider drag-sort and request detail both use ja-JP.
- [ ] getInitialLanguage and map_locale_to_tray_language return the same language for unknown locales, and tests cover both.

_Related:_ presets-i18n-icons#8

---

<a id="ccs-180"></a>

### CCS-180 — Route universal-provider sync and delete through ProviderService current-provider rules

**P2** · Fix (bug) · effort **M** · area `provider-domain` (provider-domain) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src-tauri/src/services/provider/mod.rs:4200-4224`, `src-tauri/src/services/provider/mod.rs:4227-4276`, `src-tauri/src/services/provider/mod.rs:2667-2672`, `src-tauri/src/provider.rs:762`, `src-tauri/src/commands/provider.rs:844-855`, `src/hooks/useAppEventBridges.ts:43-50`

**Problem.** (a) Make universal-claude-X the current Claude provider, change the universal API key and click 'Save & Sync'. Only the DB row changes: ~/.claude/settings.json keeps the old key while the UI toasts 已保存并同步到所有应用 (UniversalProviderPanel.tsx:94-96). When the user later switches away, backfill copies the whole live file into the child (live.rs:830-835), reverting the synced key. (b) Deleting the universal provider, or unticking Claude and syncing, deletes the current child through the raw DAO and skips the delete guard. The DB is left with no current provider, the local current id points at nothing and is cleared, live still points at the deleted provider, and under proxy takeover the router finds no provider. (c) If apps.claude was turned off with upsert (no sync) before the delete, the child is never deleted and stays orphaned. (d) to_claude_provider copies meta: self.meta.clone() (provider.rs:762) and sync only merges settings_config, so every sync overwrites the child's own meta (usage script, test config, apiFormat).

**Evidence.**

> delete_universal and sync_universal_to_apps still use the raw DAO and discard errors (mod.rs:4210-4211): `let claude_id = format!("universal-claude-{id}"); let _ = state.db.delete_provider("claude", &claude_id);`. Sync only does `state.db.save_provider("claude", &claude_provider)?` (no live write / takeover backup update for a current child). to_claude_provider still copies `meta: self.meta.clone()` (provider.rs:762, also 827, 862). The synced event handler only invalidates queries and the tray.

**Proposal.** Rework sync_universal_to_apps for each app. Build the child; if it is the effective current provider, go through ProviderService::update (which writes live or the takeover backup); otherwise just save it. When an app is disabled or the universal provider is deleted and the child is current, refuse with a localized error (or switch away first if product prefers). Always try to remove all three child ids, whatever the stored apps flags say. Merge child meta, keeping child-only fields, instead of replacing it. Propagate DAO errors instead of discarding them with let _ =. Add integration tests for cases (a) to (d) in tests/provider_service.rs.

**Acceptance criteria**

- [ ] Syncing a universal provider whose Claude child is current updates the Claude live settings file, and a later switch away leaves the child's synced key intact.
- [ ] Deleting a universal provider whose child is current returns an error (or the documented fallback) and never leaves the DB and settings without a valid current provider while live still references the deleted id.
- [ ] delete_universal removes universal-{claude,codex,gemini}-{id} even if the apps flags were cleared earlier.
- [ ] A child meta field that the universal provider lacks (e.g. usage_script) survives a sync.

_Related:_ provider-domain#5

---

<a id="ccs-181"></a>

### CCS-181 — Preserve unknown or unparseable provider meta instead of defaulting and re-saving it

**P2** · Fix (bug) · effort **M** · area `provider-domain` (provider-domain) · epic E3 (Provider domain, forms and presets) · confidence medium

**Where:** `src-tauri/src/database/dao/providers.rs:46-48`, `src-tauri/src/database/dao/providers.rs:153-154`, `src-tauri/src/provider.rs:311-320`, `src-tauri/src/provider.rs:336-342`, `src-tauri/src/provider.rs:395`, `src-tauri/src/services/provider/mod.rs:3683-3698`, `src-tauri/src/services/provider/endpoints.rs:71-90`, `src-tauri/src/services/sync_protocol.rs:27`, `src/lib/api/vscode.ts:61`

**Problem.** WebDAV/S3 sync only checks DB_COMPAT_VERSION = 6 (sync_protocol.rs:27), so devices on different app versions exchange the same providers table, and new meta fields are added from release to release. On the older device, unknown meta keys are dropped at parse time because ProviderMeta has no #[serde(flatten)] catch-all. An unknown enum value, such as a new claudeDesktopMode variant (ClaudeDesktopMode has no #[serde(other)]), fails the whole parse and becomes ProviderMeta::default(). Any later re-save then makes the loss permanent: a drag-reorder (rewrites every row), switching away (backfill save at mod.rs:2656-2657) or an edit writes the truncated or empty meta (apiFormat, usage script, auth binding, Claude Desktop routes). The next upload then carries the loss back to the newer device. Separately, update_endpoint_last_used does a full-row save that changes nothing: provider_endpoints has no last_used column and the UPDATE path ignores endpoints.

**Evidence.**

> providers.rs:47-48: `serde_json::from_str(&settings_config_str).unwrap_or(serde_json::Value::Null); let meta: ProviderMeta = serde_json::from_str(&meta_str).unwrap_or_default();` (same at 153-154). ProviderMeta has no #[serde(flatten)] catch-all; ClaudeDesktopMode and AuthBindingSource have no #[serde(other)]. update_sort_order still loads all rows and calls save_provider for each (mod.rs:3688-3693). update_endpoint_last_used still does a full-row save (endpoints.rs:80-85).

**Proposal.** (1) Add #[serde(flatten)] extra: Map<String, Value> to ProviderMeta, and give ClaudeDesktopMode and AuthBindingSource #[serde(other)] Unknown variants (or back them with strings) so unknown data survives a round-trip. (2) When parsing fails in get_all_providers/get_provider_by_id, log the provider id and keep the raw string so save paths write it back unchanged instead of defaults; never turn settings_config into Null. (3) Replace update_sort_order with UPDATE providers SET sort_index=?1 WHERE id=?2 AND app_type=?3, batched in one transaction. (4) Either delete update_endpoint_last_used and its unused frontend wrapper (vscode.ts:61) or add a real column.

**Acceptance criteria**

- [ ] A DAO round-trip test: a row whose meta JSON contains an unknown key still has that key after get_all_providers followed by save_provider.
- [ ] A row with "claudeDesktopMode":"future" keeps all its other meta fields after update_sort_order.
- [ ] update_sort_order changes only sort_index (every other column byte-identical) and runs in a single transaction.
- [ ] A row with malformed settings_config is never written back as JSON null.

_Related:_ provider-domain#7

---

<a id="ccs-182"></a>

### CCS-182 — Keep Add Provider form state across tab switches and confirm before discarding edits

**P2** · Fix (bug) · effort **M** · area `provider-forms-apps-list` (provider-forms-apps-list) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src/components/providers/AddProviderDialog.tsx:377-390`, `src/components/ui/tabs.tsx:37-50`, `src/components/common/FullScreenPanel.tsx:118-127`, `src/components/providers/EditProviderDialog.tsx`

**Problem.** A half-filled provider (pasted API key, endpoint, model mappings) is lost if the user opens the Universal tab and comes back. It is also lost if they press Escape after clicking a preset card, checkbox, switch or the Fetch Models button. The Edit dialog throws away edits the same way.

**Evidence.**

> `<TabsContent value="app-specific" className="mt-0">` with no forceMount anywhere (tabs.tsx wrapper doesn't add it), so switching to Universal unmounts ProviderForm. FullScreenPanel still calls `onCloseRef.current()` on Escape outside text fields; no isDirty/confirmClose in providers dialogs or FullScreenPanel.

**Proposal.** Render the app-specific TabsContent with forceMount and hide it with data-[state=inactive]:hidden, or move the tab switch outside the form tree. Let ProviderForm report dirtiness through a callback, the way onSubmittingChange works today. Add an optional onRequestClose/confirmClose hook to FullScreenPanel so the Add and Edit dialogs ask before discarding a dirty form on Escape or close.

**Acceptance criteria**

- [ ] Test: fill in name and API key, switch to Universal and back; the values are still there.
- [ ] Test: with a dirty form, pressing Escape while a button has focus asks for confirmation instead of calling onOpenChange(false).
- [ ] Escape on a pristine form still closes the panel immediately.

_Related:_ provider-forms-apps-list#4

---

<a id="ccs-183"></a>

### CCS-183 — Expose Grok Build failover settings and derive proxy app lists from one registry

**P2** · Fix (bug) · effort **M** · area `settings-proxy-usage-ui` (settings-proxy-usage-ui) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/settings/ProxyTabContent.tsx:175`, `src/components/proxy/ProxyPanel.tsx:80`, `src/components/proxy/ProxyPanel.tsx:312`, `src/components/proxy/ProxyPanel.tsx:500`, `src/config/appConfig.tsx:85`

**Problem.** Grok Build users can turn on auto-failover from the header (App.tsx:1264-1267) and add or remove Grok Build providers from the queue through provider-card actions (ProviderList.tsx:149-188). However, Settings > Proxy > Failover has no Grok Build tab, so two things are unreachable:
- its AutoFailoverConfigPanel (max retries, first-byte/idle/non-streaming timeouts, circuit-breaker thresholds);
- the consolidated FailoverQueueManager view.
Grok Build failover therefore always runs on the seeded proxy_config defaults. Each new proxy-capable app needs about 8 hand edits, and this list has already drifted once.

**Evidence.**

> ProxyTabContent still hard-codes three apps: `<TabsList className="grid w-full grid-cols-3">` with Claude/Codex/Gemini triggers and `{(["claude", "codex", "gemini"] as const).map((appType) => {` (ProxyTabContent.tsx:175-180), so Grok Build failover settings stay hidden. ProxyPanel still has four useFailoverQueue calls (80-83), a 4-app literal (312) and four copy-pasted ProviderQueueGroup blocks (500-536).

**Proposal.** 1. In src/config/appConfig.tsx, add `PROXY_APP_IDS = ["claude", "codex", "gemini", "grokbuild"] as const`, typed as a subset of AppId.
2. Add a `getAppLabel(id)` helper backed by APP_ICON_MAP[id].label.
3. Render ProxyTabContent's TabsTrigger/TabsContent from PROXY_APP_IDS, with the grid column count taken from its length.
4. In ProxyPanel, replace the four useFailoverQueue calls and the four ProviderQueueGroup blocks with a map.
5. Replace the label ternaries and app lists in FailoverToggle, ProxyToggle, ClaudeDesktopRouteToggle (PROXY_APP_IDS.some), PricingConfigPanel and lib/query/failover.ts.

**Acceptance criteria**

- [ ] Settings > Proxy > Failover shows a Grok Build tab; its FailoverQueueManager and AutoFailoverConfigPanel use appType "grokbuild" and save to that app's proxy_config row.
- [ ] No file under src/components/proxy, nor ProxyTabContent.tsx or PricingConfigPanel.tsx, contains a literal claude/codex/gemini/grokbuild array or an app-label ternary.
- [ ] A unit test renders ProxyTabContent and asserts one failover tab per PROXY_APP_IDS entry.

_Related:_ settings-proxy-usage-ui#4

---

<a id="ccs-184"></a>

### CCS-184 — Keep AboutSection install/update locks alive across remounts to block concurrent runs

**P2** · Fix (reliability) · effort **M** · area `settings-proxy-usage-ui` (settings-proxy-usage-ui) · epic E7 (App shell and UI reliability) · confidence medium

**Where:** `src/components/settings/AboutSection.tsx:195`, `src/components/settings/AboutSection.tsx:233`, `src/components/settings/AboutSection.tsx:267`, `src-tauri/src/commands/misc.rs:252`

**Problem.** Reproduction:
1. Click 'Update all'. executeRun loops serially, and each global npm/pip install takes tens of seconds.
2. Switch to another settings tab or back to the provider list.
3. Return to About. The loop is still running, but the remounted section shows every card idle with Install/Update enabled.
4. A second click starts a concurrent run_tool_lifecycle_action.

Consequences:
- Two concurrent global npm/pip writes can corrupt the install.
- On Windows both runs write cc_switch_tool_update_<pid>.bat. cmd.exe reads batch files incrementally, so the first run can end up executing lines of the second script.

**Evidence.**

> Tool versions are cached at module level (`let toolVersionsCache`, AboutSection.tsx:195) but lifecycle locks remain component state: `const [toolActions, setToolActions] = useState<...>({});` / `const [batchAction, setBatchAction] = useState<ToolLifecycleAction | null>(` (233-236) and preflightTools (267), so a remount drops them. Windows still reuses one temp file per label+pid: `format!("cc_switch_{}_{}.bat", label, std::process::id())` (misc.rs:252-253); no backend lock.

**Proposal.** 1. Move the lifecycle lock state (the tool->action map, the batch action and the preflight set) into a module-level store next to toolVersionsCache. Expose it with useSyncExternalStore, or with a provider above SettingsPage.
2. Have executeRun and handleRunToolAction read and write the store. Remounted sections then show spinners and disabled buttons until the run completes, and the completion toasts still fire.
3. While touching this, extract a useToolLifecycle() hook and a ToolCard component from the 210-line TOOL_NAMES.map block (:1009-1217).
4. Backend follow-up: a unique temp .bat name per run, and a global lifecycle mutex.

**Acceptance criteria**

- [ ] After an update starts, unmounting and remounting AboutSection shows the affected cards as in progress, and all Install/Update buttons stay disabled until the run resolves.
- [ ] handleRunToolAction does nothing while any run is in flight, including runs started before a remount.
- [ ] A test using a deferred runToolLifecycleAction mock does: start, unmount, remount, assert buttons disabled, resolve, assert buttons enabled.

_Related:_ settings-proxy-usage-ui#6

---

<a id="ccs-185"></a>

### CCS-185 — Move blocking commands off the UI thread and periodic sync loops off async workers

**P2** · Fix (reliability) · effort **L** · area `app-shell-commands` (app-shell-commands) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src-tauri/src/commands/usage.rs:264`, `src-tauri/src/commands/provider.rs`, `src-tauri/src/commands/skill.rs`, `src-tauri/src/bootstrap/background.rs:190`, `src-tauri/src/bootstrap/background.rs:212`, `src-tauri/src/services/provider/mod.rs:2827`

**Problem.** Clicking 'sync usage', importing a large skills ZIP, scanning skills or opening heavy usage views freezes the whole window (no repaint, no input, no tray menu) while it runs. For users with large session histories that takes seconds. Every minute the session sync also ties up a proxy worker with file I/O and takes the global DB mutex for each file, adding latency to proxied requests running at the same time.

**Evidence.**

> 96 of 257 #[tauri::command] fns are still non-async (provider.rs 25, skill.rs 14, openclaw.rs 14, usage.rs 13, hermes.rs 7, profile.rs 6). `pub fn sync_session_usage(state: State<'_, AppState>) -> ... { let mut result = sync_claude_session_logs(&state.db)?;` (usage.rs:264-268). The 60 s session-sync loop and periodic_backup_if_needed still run synchronously inside `tauri::async_runtime::spawn(async move {` (bootstrap/background.rs:190, 196-206, 212-268). switch() still uses futures::executor::block_on for hot_switch_provider_inner (services/provider/mod.rs:2827).

**Proposal.** - Wrap filesystem- or DB-heavy commands as async + tokio::task::spawn_blocking. Start with usage.rs, skill.rs, provider.rs (switch/import) and import_export.rs. `#[tauri::command(async)]` on a sync fn only moves the body onto the shared tokio runtime that also serves the proxy, so use it only for cheap commands.
- Run each tick of the session-sync and maintenance loops inside spawn_blocking, or on a dedicated std::thread with a sleep loop.
- Keep commands that must stay on the main thread (lightweight-mode window create/destroy) in an allowlist.
- Add a CI check (a test that parses commands/*.rs) that fails when a new non-async command is added outside the allowlist.

**Acceptance criteria**

- [ ] sync_session_usage, install_skills_from_zip, scan_unmanaged_skills, import_skills_from_apps, switch_provider and the usage query commands no longer run on the main thread.
- [ ] Session sync and periodic backup run inside spawn_blocking; lib.rs has no synchronous filesystem scan directly inside an async task.
- [ ] A CI check fails when a new non-async #[tauri::command] is added outside the allowlist.
- [ ] Manual check: syncing a large ~/.claude/projects keeps the window responsive.

_Related:_ app-shell-commands#8

---

<a id="ccs-186"></a>

### CCS-186 — Block deep-link import when config merge fails instead of offering a doomed Import

**P3** · Fix (bug) · effort **S** · area `feature-panels-ui` (feature-panels-ui) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/DeepLinkImportDialog.tsx:85`, `src/components/DeepLinkImportDialog.tsx:792`, `src-tauri/src/deeplink/provider.rs:594`, `src-tauri/src/deeplink/parser.rs:170`, `docs/user-manual/en/5-faq/5.3-deeplink.md:60`

**Problem.** parser.rs:129 accepts configUrl, but parse_and_merge_config always rejects it, and import_provider_from_deeplink calls it again. For such a link, or one whose inline config is bad base64/JSON/TOML, the user first gets an error toast. Then a dialog opens that advertises a 'Remote' config source and shows the URL, with an enabled Import button that always fails with a second error. The preview is built from the unmerged request, so fields that should come from the config appear empty.

**Evidence.**

> On merge failure the dialog still toasts and falls back: `toast.error(tRef.current("deeplink.configMergeError"), ...); // Fall back to original request  resolve(raw);` (DeepLinkImportDialog.tsx:85-92). Import is disabled only for `request.resource === "mcp" && !mcpPreviewValid` (792-796), so a provider link with a failed merge still offers Import. Backend still rejects config_url: "Remote config URL is not yet supported" (provider.rs:594-597) while parser.rs:170 accepts configUrl and the en/zh/ja manuals still list it.

**Proposal.** - Keep a mergeError state next to request.
- When the merge fails, open the dialog in an error state: show deeplink.configMergeError and the detail inline, hide the config preview, and disable Import while leaving Cancel available.
- Until remote fetch exists, reject configUrl in the parser with a deeplink-error (or replace the 'Remote' badge with a 'not supported' notice), and remove configUrl from the parameter table in the en/zh/ja user manuals.
- Add DeepLinkImportDialog tests with mocked listen and deeplinkApi.

**Acceptance criteria**

- [ ] When mergeDeeplinkConfig rejects, the dialog shows the error and the Import button is disabled; importFromDeeplink is never called.
- [ ] A provider link that has only configUrl never shows an enabled Import button.
- [ ] A successful merge still opens the dialog with Import enabled (regression test).

_Related:_ feature-panels-ui#5

---

<a id="ccs-187"></a>

### CCS-187 — Silence cancelled-export toast and stop reusing selectFileFailed for unrelated errors

**P3** · Fix (ux) · effort **S** · area `frontend-shell-data` (frontend-shell-data) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/hooks/useImportExport.ts:148`, `src/hooks/useImportExport.ts:61`, `src/hooks/useImportExport.ts:71`, `src/hooks/useDirectorySettings.ts:296`, `src/hooks/useDirectorySettings.ts:318`, `src/i18n/locales/en.json:447`

**Problem.** Clicking Export and then Cancel in the save dialog shows a red error toast saying 'Please choose a valid SQL backup file'. A directory-picker failure in Settings > Advanced reports the same SQL-backup message. Five different situations share one key, so none of their individual defaultValue texts ever appear.

**Evidence.**

> Cancelling the export save dialog still toasts an error: `const destination = await settingsApi.saveFileDialog(defaultName); if (!destination) { toast.error(t("settings.selectFileFailed", ...` (useImportExport.ts:148-151). The same key (en: "Please choose a valid SQL backup file") is still reused at useImportExport.ts:61/71 and useDirectorySettings.ts:296/318 for dialog and directory-picker failures.

**Proposal.** Treat a null save destination as a silent cancel and return without a toast. Add distinct keys to all locales (settings.openFileDialogFailed, settings.selectDirectoryFailed), and keep selectFileFailed only for the import-without-a-file case.

**Acceptance criteria**

- [ ] Cancelling the export save dialog shows no toast (hook test with saveFileDialog resolving to null).
- [ ] A directory-picker failure shows a directory-specific message in en.
- [ ] settings.selectFileFailed is referenced only by the import file-selection path.

_Related:_ frontend-shell-data#13

---

<a id="ccs-188"></a>

### CCS-188 — Startup sweep deletes any 24-hour-old claude_*.json in the shared system temp dir

**P3** · Fix (bug) · effort **S** · area `app-shell-commands` (app-shell-commands) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src-tauri/src/commands/misc.rs:2887`, `src-tauri/src/commands/misc.rs:2902`

**Problem.** On every launch CC Switch can delete unrelated user files in /tmp (or %TEMP%) that happen to match claude_*.json.

**Evidence.**

> cleanup_stale_provider_launch_files always scans `std::env::temp_dir()` and is_provider_launch_file_name matches `name.starts_with("claude_") && name.ends_with(".json")`. On Unix CC Switch no longer writes there (provider_launch_dir uses `<app_config_dir>/run`), so the temp-dir pass is only legacy cleanup, and the pattern also matches files created by other tools.

**Proposal.** Limit the temp-dir pass to the exact legacy name shape (claude_<sanitized id>_<random>.json, with the same random-suffix length create_launch_file uses), or only remove files whose content has the CC Switch launch config shape. Drop the legacy pass after a few releases.

**Acceptance criteria**

- [ ] Test: /tmp/claude_notes.json older than 24 h is kept; a file named like a legacy launch file is removed.

_Related:_ new#10

---

<a id="ccs-189"></a>

### CCS-189 — Each reload of a corrupt settings.json writes another .corrupt-<ts> copy

**P3** · Fix (bug) · effort **S** · area `app-shell-commands` (app-shell-commands) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src-tauri/src/settings.rs:1059`, `src-tauri/src/settings.rs:771`, `src-tauri/src/commands/sync_support.rs:14`

**Problem.** While settings.json stays broken, every import/sync/restore leaves another copy (which may contain sync credentials) next to settings.json, and the original failure message is replaced by the newest backup path.

**Evidence.**

> reload_settings calls AppSettings::load_from_file(), and load_settings_from_path calls backup_corrupt_settings(path) on every parse failure. run_post_import_sync calls settings::reload_settings() after every SQL import, WebDAV/S3 download and backup restore.

**Proposal.** Skip the copy when the current failure already refers to the same file content (compare a hash), or only copy on the first load of the session.

**Acceptance criteria**

- [ ] Calling reload_settings twice on the same corrupt file produces one .corrupt-* file (Rust test).

_Related:_ new#24

---

<a id="ccs-190"></a>

### CCS-190 — Provider launcher script interpolates paths into double-quoted trap and echo lines instead of single-quoting them

**P3** · Fix (security) · effort **S** · area `app-shell-commands` (app-shell-commands) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src-tauri/src/commands/misc.rs:2872`, `src-tauri/src/commands/misc.rs:2874`, `src-tauri/src/commands/misc.rs:2876`

**Problem.** An app config dir containing `"`, `$`, a backtick or `'` breaks the trap, so the API-key JSON is not removed on early exit, or expands or executes shell syntax when the trap runs.

**Evidence.**

> render_provider_launcher_script emits `trap 'rm -f "{config_path}" "{script_path}"' EXIT` and `echo "{config_path}"` with raw paths, while the explicit cleanup line uses `shell_single_quote(config_path)`. The paths now live under the user-configurable app config dir (`<app_config_dir>/run`, CCS-024).

**Proposal.** Use the shell_single_quote helper for every path in the script, including inside the trap (build the trap body from quoted values).

**Acceptance criteria**

- [ ] Unit test with a config dir containing `$HOME` and `'`: the generated script is syntactically valid (sh -n) and the trap removes the exact files.

_Related:_ new#9

---

<a id="ccs-191"></a>

### CCS-191 — Keep credentials out of Gemini/OpenCode/OpenClaw common-config snippets

**P3** · Fix (security) · effort **S** · area `provider-domain` (provider-domain) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src-tauri/src/services/provider/mod.rs:3346`, `src-tauri/src/services/provider/mod.rs:3425`, `src-tauri/src/services/provider/mod.rs:3445`, `src-tauri/src/services/provider/mod.rs:3550-3578`, `src-tauri/src/services/provider/mod.rs:3581-3601`, `src-tauri/src/bootstrap/background.rs:328-375`, `src-tauri/src/services/provider/live.rs:1419-1432`, `src-tauri/src/services/provider/live.rs:655-659`

**Problem.** (1) Startup auto-extract (lib.rs:1806-1832) runs for every app that has no snippet. For OpenCode and OpenClaw it passes the whole opencode.json/openclaw.json (read_live_settings returns the full file) to extractors written for a single provider fragment. The entire file, including every provider's apiKey, is therefore stored as common_config_opencode / common_config_openclaw in the settings table. These snippets are never applied (live.rs:659-663 returns the settings unchanged), and the UI only reads and edits the claude, codex and gemini snippets. Yet they persist after providers are deleted and travel with SQL exports and WebDAV/S3 uploads. (2) For Gemini, any GOOGLE_API_KEY, GOOGLE_APPLICATION_CREDENTIALS or *_TOKEN in the live .env is copied into the shared snippet, then merged into the .env of every provider that enables common config.

**Evidence.**

> is_sensitive_config_key is used only by the Claude extractor (mod.rs:3425, 3445). Gemini still skips only two keys (mod.rs:3559): `if key == "GOOGLE_GEMINI_BASE_URL" || key == "GEMINI_API_KEY" {`. OpenCode extractor removes only top-level options.apiKey/baseURL (3587-3591). Startup auto-extract (now bootstrap/background.rs:328-375) loops over AppType::all() and feeds read_live_settings (full opencode.json/openclaw.json, live.rs:1419-1432) to the extractor, storing the result via set_config_snippet; OpenCode/OpenClaw snippets are never applied (live.rs:655-659 returns settings.clone()).

**Proposal.** Filter Gemini env keys with is_sensitive_config_key, keeping the two explicit exclusions. Skip auto-extraction for apps whose snippets are never applied (OpenCode, OpenClaw, Hermes, GrokBuild, ClaudeDesktop), and add a one-time migration that clears existing opencode/openclaw snippets; they can only have come from auto-extraction, since the UI never sets them. In the editor-triggered OpenCode/OpenClaw extraction, recursively drop sensitive keys (apiKey, *_API_KEY, header tokens).

**Acceptance criteria**

- [ ] extract_gemini_common_config on env {GOOGLE_API_KEY, GEMINI_MODEL} returns a snippet that contains GEMINI_MODEL and not GOOGLE_API_KEY.
- [ ] initialize_common_config_snippets no longer writes a snippet for opencode or openclaw, and the migration removes any existing ones.
- [ ] No snippet produced by any extractor in the test fixtures contains a key for which is_sensitive_config_key returns true.

_Related:_ provider-domain#11

---

## M9 · Tests, tooling and refactors II

<a id="ccs-192"></a>

### CCS-192 — Align @tauri-apps npm packages with Tauri crates before CLI mismatch check fails builds

**P2** · Fix (bug) · effort **S** · area `quality-infra` (quality-infra) · epic E8 (Quality and release guardrails) · confidence high

**Where:** `package.json:30`, `package.json:82-85`, `pnpm-lock.yaml:89-100`, `pnpm-lock.yaml:159-161`, `src-tauri/Cargo.lock:5556-5557`, `src-tauri/Cargo.lock:5710-5711`, `src-tauri/Cargo.lock:5835-5836`, `.github/dependabot.yml:12-15`, `.github/dependabot.yml:26-29`

**Problem.** The first lockfile refresh that moves @tauri-apps/cli to 2.9.5 or later will make every `pnpm tauri build` in release.yml abort with a version-mismatch error. That refresh could be the catch-all frontend-deps Dependabot PR or a contributor's `pnpm update`. Because CI never runs `tauri build`, the PR merges with green CI and the failure only shows up after a release tag is pushed. Until then, the dialog, updater and process JS bindings run against Rust plugins two minor versions newer.

**Evidence.**

> Still mismatched: pnpm-lock `'@tauri-apps/api': specifier: ^2.8.0 version: 2.8.0` (89-91) vs tauri 2.10.3 (Cargo.lock:5557); plugin-dialog 2.4.0 vs 2.6.0; plugin-updater 2.9.0 vs 2.10.0; @tauri-apps/cli locked 2.8.1 (159-161). Dependabot still uses catch-all frontend-deps/cargo-deps groups; no mismatch check in CI.

**Proposal.** Already done in phase 1: see note. Remaining scope: Bump @tauri-apps/api/plugin-dialog/plugin-updater/cli to match crates, add a CI mismatch check, and group tauri pairs in dependabot.

Original proposal: - Bump @tauri-apps/api to ~2.10, plugin-dialog to ~2.6 and plugin-updater to ~2.10 to match Cargo.lock, and @tauri-apps/cli to 2.9.5 or later.
- Drop the unused @tauri-apps/plugin-store JS package. Nothing in the frontend imports it; the Rust plugin is used by app_store.rs.
- Add a CI step that fails on any mismatch: `pnpm tauri info` plus grep, or a small script comparing major.minor in pnpm-lock.yaml and Cargo.lock.
- Add dedicated Dependabot `tauri` groups in both ecosystems (`@tauri-apps/*` and `tauri*`), or one multi-ecosystem group, so both sides move together.

**Acceptance criteria**

- [ ] Locked major.minor matches for tauri/@tauri-apps/api, tauri-plugin-dialog/@tauri-apps/plugin-dialog, tauri-plugin-updater/@tauri-apps/plugin-updater and tauri-plugin-process/@tauri-apps/plugin-process.
- [ ] Locked @tauri-apps/cli is >=2.9.5 and `pnpm tauri build` succeeds without --ignore-version-mismatches.
- [ ] A PR that bumps only one side of a pair fails CI.

_Related:_ quality-infra#3

---

<a id="ccs-193"></a>

### CCS-193 — Test that rollup_and_prune preserves every dashboard aggregate across the cutoff

**P2** · Improve (testing) · effort **M** · area `persistence-analytics` (persistence-analytics) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Where:** `src-tauri/src/database/dao/usage_rollup.rs:62-63`, `src-tauri/src/database/dao/usage_rollup.rs:161`, `src-tauri/src/database/dao/usage_rollup.rs:177`, `src-tauri/src/services/usage_stats.rs:320-321`

**Problem.** Dashboard numbers can change when detail rows age into rollups, and no test would notice. Concrete case: a proxy row at 23:59:50 on the oldest retained day, and its session duplicate at 00:00:05 the next day (a pair that slipped past insert-time dedup, e.g. because the session line was imported before the proxy row was written). rollup_and_prune counts and deletes the proxy row. The session row's EXISTS check then finds nothing, so the row becomes effective, is counted for the next day, and is rolled up a day later: a permanent double count. Differences between the detail and rollup handling of fresh-input normalization, claude-desktop folding or pricing_model grouping would go unnoticed the same way.

**Evidence.**

> Clock still not injectable: `let cutoff = compute_local_midnight_cutoff(Local::now(), retain_days)?;` (63). Rollup still `WHERE l.created_at < ?1 AND {effective_filter}` then `DELETE FROM proxy_request_logs WHERE created_at < ?1` (177). Tests in usage_rollup.rs assert rollup rows only; the only other rollup_and_prune test use (session_usage.rs) checks import counts, not dashboard aggregates.

**Proposal.** Make the clock injectable (rollup_and_prune_at(now, retain_days)). Add a test module with a fixture spanning cutoff +/-1 day that includes claude, claude-desktop, codex, gemini and grokbuild rows, all input_token_semantics values, session duplicates on both sides of the cutoff, request_model/pricing_model variants and error rows. Snapshot get_usage_summary, get_usage_summary_by_app, get_daily_trends (daily path), get_provider_stats and get_model_stats over the full range, run the rollup, and assert equal results (tokens exact, cost within 1e-6). Fix the straddle case inside the same savepoint: before the DELETE, also delete retained session rows that duplicate proxy rows about to be pruned, using the same EXISTS predicate.

**Acceptance criteria**

- [ ] The five dashboard queries return identical results before and after rollup_and_prune for the mixed fixture.
- [ ] A proxy row 10 s before the cutoff plus its session duplicate 5 s after it produce the same totals before the rollup, after it, and after a second rollup one day later.
- [ ] Rollup tests no longer depend on Local::now() or the host timezone.

_Related:_ persistence-analytics#7

---

<a id="ccs-194"></a>

### CCS-194 — Add unit tests for config-transforming form hooks and an extracted submit/meta builder

**P2** · Improve (testing) · effort **M** · area `provider-forms-core` (provider-forms-core) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src/components/providers/forms/ProviderForm.tsx:120-143`, `src/components/providers/forms/hooks/useProviderCategory.ts:48-66`, `src/components/providers/forms/hooks/useGeminiConfigState.ts`, `src/components/providers/forms/hooks/useTemplateValues.ts`, `src/components/providers/forms/hooks/useBaseUrlState.ts`, `src/components/providers/forms/hooks/useSpeedTestEndpoints.ts`

**Problem.** The fallback, stale-snapshot, partner-metadata and preset-state bugs in this scope all live in these transforms and in the payload assembly, with no regression net, which makes the decomposition and common-config unification unsafe. The preset-ID mismatch would silently assign the wrong category the first time a Claude preset is hidden. Category drives API-key and endpoint requirements, apiFormat persistence and the speed test.

**Evidence.**

> Preset IDs are still built from the filtered list (ProviderForm.tsx:139-142: `toPresetEntries("claude", providerPresets.filter((p) => !p.hidden))`) but decoded against the unfiltered array (useProviderCategory.ts:64: `const preset = providerPresets[index];`). No test references useGeminiConfigState, useTemplateValues/applyTemplateValuesToConfigString, useBaseUrlState, useProviderCategory or useSpeedTestEndpoints.

**Proposal.** Already done in phase 1: see note. Remaining scope: Hook-level tests (Gemini env round trip, template value application, category decoding) and the hidden-preset index mismatch. Fixed part: CCS-098 (ce8c6a9/80c375d) extracted pure builders into forms/helpers/buildProviderMeta.ts (+ buildAppSettings.ts), exported normalizeCodexChatReasoningForSave, and added tests/components/buildProviderMeta.test.ts, buildAppSettings.test.ts, ProviderForm.submitSnapshots/partnerMeta/presetSwitch tests; normalizeTomlText covered by tests/utils/textNormalization.test.ts.

Original proposal: Extract `buildProviderSettings()` and `buildProviderMeta()` from performSubmit into forms/helpers/ as pure functions with explicit inputs (appId, category, activePreset, initialData, per-app state), and export normalizeCodexChatReasoningForSave. Add vitest suites for: (1) the builders: commonConfigEnabled per app, apiFormat/apiKeyField omission rules, partner fields, codexChatReasoning normalization, isFullUrl only for non-official claude/codex, codexFastMode removal; (2) useGeminiConfigState: env round trip with priority ordering, '=' in values, comment lines and empty priority keys; (3) applyTemplateValuesToConfigString: only placeholder paths change and user keys survive; (4) useCommonConfigSnippet: toggle merge/remove symmetry, clearing on an empty snippet, extract; (5) useProviderCategory: resolve via presetEntries.find(id) so ids and categories agree; (6) normalizeTomlText/setCodexWireApi with curly quotes.

**Acceptance criteria**

- [ ] New suites cover the six targets and pass in pnpm test:unit without adding MSW warnings.
- [ ] performSubmit delegates to exported pure builders. Tests assert the exact meta for Claude official, Claude third-party with openai_chat, Codex with anthropic format, Gemini Google Official, and edit-mode preservation of unknown meta fields.
- [ ] A test with a hidden Claude preset shows useProviderCategory and presetEntries agree on the category.

_Related:_ provider-forms-core#5

---

<a id="ccs-195"></a>

### CCS-195 — Add a Responses stream conformance checker and history-store eviction tests

**P2** · Improve (testing) · effort **M** · area `transforms-codex-chat` (transforms-codex-chat) · epic E5 (Protocol transforms) · confidence high

**Where:** `src-tauri/src/proxy/providers/streaming_codex_chat.rs`, `src-tauri/src/proxy/providers/codex_chat_history.rs:10`, `src-tauri/src/proxy/providers/codex_chat_history.rs:229-241`, `src-tauri/src/proxy/providers/codex_chat_common.rs`

**Problem.** Most bugs in this area are violations of event order and item lifecycle, which substring assertions cannot see. Cache eviction and id keying have no coverage at all. Regressions in the most stateful code therefore ship silently.

**Evidence.**

> streaming_codex_chat.rs now has 36 tests, but there is still no event-order or lifecycle checker anywhere in proxy/ (no contract or lifecycle helper). codex_chat_history.rs still has 8 tests, and none of them exceeds `MAX_CACHED_RESPONSES: usize = 512` to reach prune(). codex_chat_common.rs still has 0 #[test] functions.

**Proposal.** Add assert_responses_stream_conformant(events). It checks that:
- response.created comes first;
- there is exactly one terminal event (completed or failed);
- every delta refers to an item that was added and is not yet done;
- item ids and output_index values are unique;
- created.id equals the terminal event's id;
- the terminal output equals the set of done items.

Call it from the shared run/collect helpers of both converters.

Add history tests for eviction at 513 responses, for many calls under one id, and for a stream whose created and completed ids differ.

Add a round-trip test: Chat SSE, then Responses, then history stripped the way Codex does (dropping reasoning_content), then enrich_request, then a Chat request. The result must equal the original assistant and tool messages.

Add direct unit tests for codex_chat_common.

**Acceptance criteria**

- [ ] The conformance helper runs inside every streaming_codex_chat and streaming_codex_anthropic test.
- [ ] New history tests cover eviction, the growth limit for a shared id, and a created/completed id mismatch.
- [ ] A round-trip test rebuilds assistant tool_calls with reasoning_content after Codex-style stripping.
- [ ] codex_chat_common.rs has unit tests for reasoning precedence and for think-block edge cases (leading whitespace, missing close tag).

_Related:_ transforms-codex-chat#13

---

<a id="ccs-196"></a>

### CCS-196 — Add protocol-contract validators to all Responses/Anthropic stream converter tests

**P2** · Improve (testing) · effort **M** · area `transforms-responses-anthropic` (transforms-responses-anthropic) · epic E5 (Protocol transforms) · confidence high

**Where:** `src-tauri/src/proxy/providers/streaming_codex_anthropic.rs`, `src-tauri/src/proxy/providers/streaming_responses.rs:1521-`, `src-tauri/src/proxy/providers/codex_responses_sse.rs`

**Problem.** Lifecycle regressions in the two most frequently changed converters only show up in real clients. Each new gateway-quirk fixture tests only what its author thought to search for.

**Evidence.**

> There are 20 tests in streaming_codex_anthropic.rs and 22 in streaming_responses.rs. Nothing under proxy/ validates protocol contracts or lifecycles, and the tests still assert with `merged.contains(...)` substrings.

**Proposal.** Add a cfg(test) module `sse_contract` with two validators and call them from every existing stream test.

`assert_responses_stream_contract(&str)` checks that:
- `response.created` comes first;
- there is exactly one terminal event, and it is last;
- every output_item.added has exactly one matching done with the same id;
- deltas only appear between an item's added and done;
- completed.output equals the done items in output_index order.

`assert_anthropic_stream_contract(&str)` checks that:
- message_start comes first;
- each block index starts and stops exactly once;
- delta types match block types;
- the stream ends with message_delta + message_stop, or with a single error and nothing after it.

Then add fixtures for the missing scenarios listed above.

**Acceptance criteria**

- [ ] Both validators exist and run on all 41 existing stream tests.
- [ ] New fixtures cover unsigned thinking, truncation mid-thinking, parallel tools, custom tool, tool_search, redacted thinking, cache-token usage and transport error.
- [ ] The fixtures for the unsigned-thinking and done-only-text bugs fail the validators before those fixes and pass after them.

_Related:_ transforms-responses-anthropic#9

---

<a id="ccs-197"></a>

### CCS-197 — Return structured key-based command errors and resolve backend locale in one place

**P2** · Refactor (i18n) · effort **L** · area `app-shell-commands` (app-shell-commands) · epic E9 (Architecture refactors) · confidence high

**Where:** `src-tauri/src/error.rs:114`, `src/utils/errorUtils.ts:45`, `src/lib/api/model-fetch.ts:70`, `src-tauri/src/commands/config.rs:16`, `src-tauri/src/services/provider/usage.rs:73`, `src-tauri/src/bootstrap/dialogs.rs:8`, `src-tauri/src/tray.rs:90`

**Problem.** Japanese users see Chinese usage-query errors. English-locale users who never saved a language get Chinese JSON/TOML validation errors. Startup error dialogs on macOS and Windows, where LANG is usually unset for GUI apps, appear in English even for users who chose Chinese in the app. Any rewording of a backend message silently breaks the frontend's error translation, because nothing links the two at compile time.

**Evidence.**

> AppError still serializes as a flat string: `serializer.serialize_str(&self.to_string())` (error.rs:114-120). ~206 command signatures return Result<_, String>; 188 AppError::localized call sites. Frontend still matches Chinese literals: `if (msg.includes("MCP 服务器 ID 不能为空"))` (errorUtils.ts:53) and `msg.includes("HTTP 401")`, `"All candidates failed"`, `"timeout"` (model-fetch.ts:70-87). Locale still resolved in several ways: config.rs:16-29 and usage.rs:73-74 `.unwrap_or_else(|| "zh".to_string())`, bootstrap/dialogs.rs:8 env LANG/LC_ALL, tray.rs:90 sys_locale.

**Proposal.** - Introduce CommandError {code, key?, params, message}, serialized as an object (Display unchanged for logs), with From<AppError>.
- Migrate modules one at a time, starting with the MCP, config and model-fetch paths whose messages the frontend parses.
- In the frontend, translate by key and fall back to the message.
- Add settings::resolve_locale() (settings.language → sys_locale → en), used by the tray, startup dialogs, config.rs and usage.rs, and handling zh-TW and ja.

**Acceptance criteria**

- [ ] AppError::Localized reaches the frontend as an object containing its key; errorUtils and model-fetch translate by key and use string matching only as a fallback.
- [ ] A single resolve_locale() is used by the tray, startup dialogs, config.rs and usage.rs, and grep finds no other LANG or default-zh logic.
- [ ] With settings.language = 'ja', a Localized usage error is never shown in Chinese.

_Related:_ app-shell-commands#11

---

<a id="ccs-198"></a>

### CCS-198 — Split UsageScriptModal into a template registry and drop stale credentials on switch

**P2** · Refactor (refactor) · effort **L** · area `feature-panels-ui` (feature-panels-ui) · epic E9 (Architecture refactors) · confidence high

**Where:** `src/components/UsageScriptModal.tsx:728`, `src/components/UsageScriptModal.tsx:494`, `src/components/UsageScriptModal.tsx:783`

**Problem.** The file is 1,621 lines, with 18 `selectedTemplate ===` comparisons, 26 `setScript({` calls and 13 uses of `any`. It has no tests and is mocked with vi.mock in App.test.tsx. Each template's behaviour is spread across the preset-switching, test, save and render branches. getProviderCredentials (218-305) re-implements Provider::resolve_usage_credentials from Rust by hand.

Concrete defect: switching from Token Plan (Volcengine) to General, New API, Custom, Balance or Official keeps accessKeyId and secretAccessKey (and the Zhipu team ids) through ...script. handleSave then persists ...script, so a Volcengine secret key stays stored in the provider meta with no visible field to clear it.

**Evidence.**

> handleUsePreset still builds each template from `...script` and clears only some fields; e.g. CUSTOM/GENERAL/BALANCE/OFFICIAL_SUBSCRIPTION never clear accessKeyId/secretAccessKey/teamOrganizationId/teamProjectId/codingPlanProvider, which are only gated in TOKEN_PLAN: `accessKeyId: isVolcengine ? script.accessKeyId : undefined,` (UsageScriptModal.tsx:731-812). Save still persists `{ ...script, templateType: selectedTemplate }` (494-507). File is 1628 lines with no template registry and no unit tests.

**Proposal.** Introduce a map with one descriptor per template: { fields, needsScript, buildScript(prev, providerCreds), runTest }. On template switch, build the script from that template's allowed fields only, so stale secrets are dropped. Split the UI into TemplatePicker, CredentialFields, ScriptEditorSection and TestResultPanel. Get effective credentials from a backend command instead of copying resolve_usage_credentials into TypeScript. Add unit tests for template inference, template switching and the save payload.

**Acceptance criteria**

- [ ] Switching from Token Plan (volcengine) to any other template and saving produces a payload without accessKeyId, secretAccessKey, teamOrganizationId or teamProjectId.
- [ ] Each template's save payload is covered by a test that renders the real modal.
- [ ] The main modal file is under 500 lines, and the template handling uses no `any`.
- [ ] The TypeScript copy of the credential-resolution logic is removed in favour of a value provided by the backend.

_Related:_ feature-panels-ui#12

---

<a id="ccs-199"></a>

### CCS-199 — Introduce a single vendor registry and stable preset ids shared by all 7 preset catalogs

**P2** · Refactor (refactor) · effort **L** · area `presets-i18n-icons` (presets-i18n-icons) · epic E9 (Architecture refactors) · confidence high

**Where:** `src/config/claudeProviderPresets.ts:69`, `src/components/providers/forms/ProviderForm.tsx:120-142`, `src/components/providers/AddProviderDialog.tsx:174-190`, `src/components/providers/forms/hooks/useProviderCategory.ts:64`, `src/config/geminiProviderPresets.ts:445-458`, `src/config/universalProviderPresets.ts:121-132`, `src/config/iconInference.ts:17`, `src/config/codexProviderPresets.ts:601-602`, `src/config/opencodeProviderPresets.ts:853-854`

**Problem.** Changing one vendor's referral code, URL, partner status, category or icon means editing up to 7 files by hand. The drift has already caused user-visible bugs: missing API-key and partner UI, a broken icon, and inconsistent links. Catalogs grow by about 60 entries per app. With index-based ids, the first preset marked hidden would silently give every later Claude preset the wrong vendor's URL, category and partner data.

**Evidence.**

> No vendor registry exists (no src/config/vendors.ts); 7 catalogs still total ~10.7k lines with copied vendor metadata (CH_4HHXMRYF referral in all 7 files). Preset ids are still array indexes over a filtered Claude list: `presets.map((preset, index) => ({ id: `${appId}-${index}`, preset }))` with `providerPresets.filter((p) => !p.hidden)` (ProviderForm.tsx:124,141), while AddProviderDialog.tsx:178 and useProviderCategory.ts:64 index the unfiltered `providerPresets`. No preset currently sets hidden:true, so the mismatch is latent. Dead helpers getGeminiPresetByName/ByUrl, universal getPresetDisplayName/findPresetByType and iconInference.ts (maps to non-existent 'moonshot' icon) still have no callers. Kimi For Coding apiKeyUrl still differs: kimi.com/code in Codex/OpenClaw vs platform.kimi.com in OpenCode (opencode:854).

**Proposal.** Already done in phase 1: see note. Remaining scope: Vendor registry + stable `${appId}:${vendorId}` preset ids, removal of index-based lookups (ProviderForm/AddProviderDialog/useProviderCategory), deletion of dead helpers and iconInference.ts, Kimi For Coding apiKeyUrl drift in OpenCode.

Original proposal: Add src/config/vendors.ts with `VendorMeta { id, name, nameKey?, websiteUrl, apiKeyUrl?, category, isPartner?, partnerPromotionKey?, icon?, iconColor? }`, keyed by a stable vendor id, plus a shared `BasePresetMeta` type. Each app catalog then holds only `{ vendorId, settingsConfig, endpointCandidates?, overrides? }`, and a single `resolvePreset()` merges the two. Make PresetEntry ids `${appId}:${vendorId}` and look them up through a `PRESET_CATALOGS: Record<AppId, ...>` map. That replaces the per-app if/else chains in ProviderForm, AddProviderDialog and useProviderCategory, and the AnyPreset union. Delete the dead helpers. Migrate one app at a time, guarded by a snapshot test of the resolved catalogs.

**Acceptance criteria**

- [ ] Each vendor's websiteUrl, apiKeyUrl, category, partner flags, icon and iconColor are declared exactly once; `rg -c CH_4HHXMRYF src/config` reports one occurrence.
- [ ] A snapshot test of every resolved catalog shows no change apart from the intentional drift fixes.
- [ ] Preset ids are stable strings: a unit test that hides or reorders one preset shows every other id still resolves to the same vendor data.
- [ ] ProviderForm, AddProviderDialog and useProviderCategory no longer contain per-app if/else chains over preset arrays.

_Related:_ presets-i18n-icons#3

---

<a id="ccs-200"></a>

### CCS-200 — Split forward() into stages and a table-driven header policy that strips identity headers

**P2** · Refactor (refactor) · effort **L** · area `proxy-pipeline` (proxy-pipeline) · epic E9 (Architecture refactors) · confidence high

**Where:** `src-tauri/src/proxy/forwarder.rs:843-1983`, `src-tauri/src/proxy/forwarder.rs:1293-1412`, `src-tauri/src/proxy/forwarder.rs:1558-1580`, `src-tauri/src/proxy/forwarder.rs:1620-1630`, `src-tauri/src/proxy/forwarder.rs:1707-1708`, `src-tauri/src/proxy/forwarder.rs:2580-2595`, `src-tauri/src/proxy/forwarder.rs:3086-3125`

**Problem.** Under takeover with the Codex official provider, requires_openai_auth makes the CLI send ChatGPT auth plus chatgpt-account-id/session_id/originator/x-codex-*. When that provider fails over to a third-party Responses or Chat relay, Authorization is replaced, but the ChatGPT account id and session identifiers still reach the third party. The comment on the Anthropic path warns about exactly this identity leak. Hop-by-hop request headers from clients (connection, te, upgrade) are forwarded upstream. Any change to the header rules has to be made in two lists and a 170-line loop.

**Evidence.**

> forward() still spans 844-1983 (~1140 lines) with #[allow(clippy::too_many_arguments)] (843). Copilot and Codex OAuth token blocks are still inline (1293-1412). The tracing/CDN skip list (1558-1580) is still duplicated in is_protected_local_proxy_override_header (3086-3125). Identity headers are stripped only on one route: `if codex_responses_to_anthropic && is_codex_client_fingerprint_header(key_str) { continue; }` (1628); otherwise `// --- 默认：透传 --- ordered_headers.append(key.clone(), value.clone());` (1707-1708).

**Proposal.** Already done in phase 1: see note. Remaining scope: Stage extraction, ManagedAccountTokenSource, single shared skip list/HeaderPolicy, and stripping chatgpt-account-id/openai-* identity headers for non-OpenAI upstreams on all routes.

Original proposal: Extract five stages. (1) resolve_route(): endpoint rewrite, api_format and conversion mode, returned to handlers as an explicit ResponseTranslation enum. (2) build_body(): mapping, rectifier/optimizer, conversion, private-param filter, overrides. (3) A ManagedAccountTokenSource trait implemented by the Copilot and Codex OAuth managers. (4) A table-driven HeaderPolicy with one shared skip list (RFC 9110 hop-by-hop plus tracing/CDN) and per-route rules. It includes a rule that strips OpenAI/ChatGPT identity headers (chatgpt-account-id, openai-organization, openai-project, session ids, x-codex-*) for any upstream that is not the official ChatGPT/OpenAI backend. (5) send() for transport selection. Unit-test HeaderPolicy as a pure function.

**Acceptance criteria**

- [ ] forward() is under 200 lines, and Copilot and Codex OAuth token retrieval share one code path.
- [ ] A single constant list defines skipped tracing and hop-by-hop headers, used by both the request loop and the local-proxy override protection.
- [ ] HeaderPolicy unit tests show chatgpt-account-id and x-codex-* are not forwarded to a third-party Responses relay but are forwarded to the official Codex backend.
- [ ] Requests never forward connection, keep-alive, te, trailer, upgrade or proxy-authorization headers upstream.

_Related:_ proxy-pipeline#11

---
