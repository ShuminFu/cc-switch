# cc-switch — development phase v3.19

This folder is the reviewed plan for the v3.19 development phase: **80 tickets** covering new features,
performance, fixes, refactors, tests, security hardening, i18n/a11y and tooling, plus a reviewed backlog.
It follows the v3.18 phase ([../next-phase/](../next-phase/README.md)), whose open items were carried in and
re-validated.

**Status:** all 80 tickets are implemented, reviewed and merged, and the post-merge integration audits are
done. See [STATUS.md](STATUS.md) for the per-ticket record, gate results and audit findings. Follow-ups found
along the way are at the end of [backlog.md](backlog.md#follow-ups-found-during-implementation).

## How this plan was produced

1. **Carry-over and discovery** — ten auditors each took one area (proxy core, protocol translation, config
   writers, data/usage, sync/MCP/skills, app shell, frontend architecture, frontend UX/i18n/a11y, tooling/CI,
   and cross-area product features). They re-validated all 102 open items of the previous backlog against
   the code at commit `8e8ebd9` (every one was still open) and proposed 128 new tickets with `file:line`
   evidence, a proposed solution, acceptance criteria and a test plan, with a required mix of features,
   performance items, refactors/tests and bug fixes.
2. **Cross-review** — for every area, two independent adversarial skeptics tried to refute each ticket
   against the code, then a design reviewer ruled on every ticket, corrected facts, tightened the design
   (backward compatibility, cross-platform behaviour, testability, scope) and wrote implementer instructions
   (**Review notes**, which override the proposal). Outcome: 219 of 230 accepted (most with
   changes), 11 rejected.
3. **Cross-area dedupe** — one reviewer looked for duplicates and must-land-together pairs across areas, a
   second checked that analysis. Every cross-area duplicate had already been resolved by the area editors
   (their review notes were appended to the surviving ticket as "Notes from merged duplicates"); the check
   added five must-land-together pairs (below).
4. **Selection** — tickets were scored by reviewed value, priority and effort. The 80 selected include every
   P1 and type quotas for features, performance, refactors, tests and security; dependencies (two or fewer)
   and must-pair partners were pulled in. The other 139 accepted tickets are kept in full in
   [backlog.md](backlog.md).
5. **Batching** — tickets are grouped into 22 implementation batches that own a coherent set of files and
   keep dependency chains inside one batch or in an earlier wave. A second planner checked the plan.

Ground rules for every ticket: verifiable in a Linux container with `cargo test`/`clippy`, `vitest` and
`tsc`; size S (≤ ~2h) or M (≤ ~1 day); persisted data stays backward compatible (additive, versioned
migrations); user-facing strings in all four locales (en, zh, zh-TW, ja).

**Mix** — types: fix 30, feature 18, perf 10, security 6, test 6, refactor 6, devex 2, i18n 2; priorities: P1 7, P2 61, P3 12; effort: M 32, S 48.

Area documents (full ticket text): [PROXYCORE](PROXYCORE.md), [PROXYXFORM](PROXYXFORM.md), [CONFIG](CONFIG.md), [DATA](DATA.md), [SYNC](SYNC.md), [SHELL](SHELL.md), [FEARCH](FEARCH.md), [FEUX](FEUX.md), [DEVEX](DEVEX.md), [FEAT](FEAT.md), [backlog](backlog.md).

## The 80 tickets

| # | Ticket | Area | Type | Priority | Effort | Batch | Title |
|---|---|---|---|---|---|---|---|
| 1 | [PROXYXFORM-21](PROXYXFORM.md#proxyxform-21) | PROXYXFORM | fix | P1 | M | C09 | Validate Gemini shadow-turn matches before replacing assistant history, and stop recording shadow turns for generated session ids |
| 2 | [CONFIG-21](CONFIG.md#config-21) | CONFIG | fix | P1 | M | C01 | Refresh live when a universal-provider sync changes the current child, keep child-owned state, and never delete a current child |
| 3 | [CONFIG-22](CONFIG.md#config-22) | CONFIG | security | P1 | S | C02 | Strip credentials and model/endpoint keys from the Gemini common config extractor |
| 4 | [DATA-21](DATA.md#data-21) | DATA | fix | P1 | S | C01 | Re-sync live configs after restoring a database backup and report partial failures |
| 5 | [SYNC-21](SYNC.md#sync-21) | SYNC | fix | P1 | M | C05 | Never delete or overwrite a user-modified or foreign skill directory in app skill folders |
| 6 | [FEARCH-21](FEARCH.md#fearch-21) | FEARCH | fix | P1 | M | C15 | Save usage-script settings through a meta-only command instead of a full provider update that rewrites live |
| 7 | [FU-01](FEARCH.md#fu-01) | FEARCH | fix | P1 | M | C02 | Make the frontend common-config merge, subset check and strip treat arrays like the backend |
| 8 | [PROXYCORE-22](PROXYCORE.md#proxycore-22) | PROXYCORE | fix | P2 | M | C11 | Fix the raw CONNECT tunnel: decode proxy credentials, handle IPv6 hosts, parse the status code, never bypass the proxy |
| 9 | [PROXYCORE-32](PROXYCORE.md#proxycore-32) | PROXYCORE | test | P2 | M | C11 | Cover the same-provider rectifier and media retry flows in forward_with_retry_inner with scripted-upstream tests |
| 10 | [FU-06](PROXYXFORM.md#fu-06) | PROXYXFORM | fix | P2 | M | C10 | Convert a 200 JSON body returned for a streaming Claude request into Anthropic SSE (Chat and Gemini converters) |
| 11 | [FU-07](PROXYXFORM.md#fu-07) | PROXYXFORM | fix | P2 | S | C10 | Codex Chat→Responses stream: ignore placeholder error fields, fail on finish_reason "error", parse a final unterminated event (same placeholder rule for Gemini) |
| 12 | [PROXYXFORM-12](PROXYXFORM.md#proxyxform-12) | PROXYXFORM | fix | P2 | S | C09 | Unify Gemini finish-reason mapping and surface tool-call failure reasons (MALFORMED_FUNCTION_CALL) |
| 13 | [PROXYXFORM-22](PROXYXFORM.md#proxyxform-22) | PROXYXFORM | fix | P2 | S | C10 | Stop later no-id Gemini function calls from overwriting earlier ones in the stream merger |
| 14 | [PROXYXFORM-23](PROXYXFORM.md#proxyxform-23) | PROXYXFORM | fix | P2 | S | C09 | Route Gemini tool schemas with non-string enums, uncommon formats or boolean subschemas to parametersJsonSchema |
| 15 | [PROXYXFORM-26](PROXYXFORM.md#proxyxform-26) | PROXYXFORM | feature | P2 | M | C09 | Map Anthropic thinking / effort to Gemini thinkingConfig |
| 16 | [PROXYXFORM-29](PROXYXFORM.md#proxyxform-29) | PROXYXFORM | feature | P2 | S | C10 | Request reasoning summaries on Codex OAuth so Claude Code shows thinking |
| 17 | [CONFIG-15](CONFIG.md#config-15) | CONFIG | fix | P2 | M | C03 | Backfill external live edits before rewriting live when the common config snippet changes |
| 18 | [CONFIG-17](CONFIG.md#config-17) | CONFIG | fix | P2 | M | C01 | Serialize update/sync live writes with the per-app switch lock, share the lock across AppState instances and dedupe takeover checks |
| 19 | [CONFIG-23](CONFIG.md#config-23) | CONFIG | fix | P2 | S | C22 | Keep comments and blank lines that precede the next Hermes top-level section when replacing a section |
| 20 | [CONFIG-33](CONFIG.md#config-33) | CONFIG | test | P2 | M | C03 | Cover additive-app delete and remove-from-live paths (OpenCode, OpenClaw, Hermes, OMO) with service tests |
| 21 | [DATA-06](DATA.md#data-06) | DATA | perf | P2 | M | C04 | Write each file's session-usage rows in chunked transactions and keep the sync state on transient DB errors |
| 22 | [DATA-08](DATA.md#data-08) | DATA | perf | P2 | S | C22 | Restore preserved local tables in one transaction with a reused statement during sync import |
| 23 | [DATA-16](DATA.md#data-16) | DATA | test | P2 | S | C04 | Add unit tests for subscription credential parsing and expiry logic |
| 24 | [DATA-17](DATA.md#data-17) | DATA | test | P2 | S | C04 | Add schema parity and idempotency tests for the migration chain |
| 25 | [DATA-27](DATA.md#data-27) | DATA | perf | P2 | S | C17 | Cache pricing misses and reuse prepared statements in the usage-cost backfill |
| 26 | [DATA-29](DATA.md#data-29) | DATA | feature | P2 | M | C18 | Show per-session token usage and cost for Claude Code and Codex sessions in the session manager |
| 27 | [DATA-30](DATA.md#data-30) | DATA | feature | P2 | M | C17 | Export the filtered request log to CSV (paged backend export plus an "Export CSV" button) |
| 28 | [FU-02](DATA.md#fu-02) | DATA | security | P2 | M | C12 | Make the usage-script time limit cover regex backtracking by upgrading rquickjs to 0.11 |
| 29 | [FU-10](SYNC.md#fu-10) | SYNC | fix | P2 | S | C07 | Show one readable, localized toast per auto-sync failure episode instead of one per local change |
| 30 | [FU-11](SYNC.md#fu-11) | SYNC | fix | P2 | S | C08 | Re-check env conflicts after a failed delete, prune the selection, and localize the stale-line error |
| 31 | [FU-42](SYNC.md#fu-42) | SYNC | fix | P2 | S | C22 | Do not fail SQL export, SQL import or sync download when the file system rejects chmod |
| 32 | [SYNC-13](SYNC.md#sync-13) | SYNC | perf | P2 | M | C22 | Batch Claude/Gemini MCP projection into one read-modify-write per file, preserving order and unmanaged entries |
| 33 | [SYNC-14](SYNC.md#sync-14) | SYNC | fix | P2 | S | C05 | Make skills.zip building tolerant of symlinks (logical entry names, ancestor-chain cycle detection) |
| 34 | [SYNC-16](SYNC.md#sync-16) | SYNC | fix | P2 | M | C05 | Fix leaked temp dirs and partial skill install/update copies |
| 35 | [SYNC-26](SYNC.md#sync-26) | SYNC | perf | P2 | M | C07 | Cut auto-sync upload round trips: skip WebDAV directory checks when the manifest is reachable, and skip an unchanged skills.zip only after a remote ETag check |
| 36 | [SYNC-28](SYNC.md#sync-28) | SYNC | perf | P2 | M | C06 | Move skill archive extraction, copying and hashing off the async workers and the main thread |
| 37 | [SYNC-29](SYNC.md#sync-29) | SYNC | feature | P2 | S | C08 | Offer Undo after deleting conflicting environment variables |
| 38 | [FU-09](SHELL.md#fu-09) | SHELL | fix | P2 | S | C20 | Restore the taskbar button when the single-instance callback shows the main window, using one shared show_main_window helper |
| 39 | [SHELL-06](SHELL.md#shell-06) | SHELL | perf | P2 | S | C06 | Take only a shared lock in the Copilot/Codex device-flow poll commands so logins don't stall proxied traffic |
| 40 | [SHELL-13](SHELL.md#shell-13) | SHELL | fix | P2 | S | C14 | Clamp and leniently load the connectivity-check config (timeout 0, unbounded retries, corrupt JSON) |
| 41 | [SHELL-14](SHELL.md#shell-14) | SHELL | devex | P2 | S | C21 | Keep the previous session's log, bound log and crash.log size, and stop setting RUST_BACKTRACE process-wide |
| 42 | [SHELL-29](SHELL.md#shell-29) | SHELL | fix | P2 | S | C06 | Keep launchOnStartup in sync with the OS when enabling or disabling autostart fails |
| 43 | [FEARCH-13](FEARCH.md#fearch-13) | FEARCH | test | P2 | S | C02 | Add direct unit tests for the API-key, template and Codex wire_api config helpers |
| 44 | [FEARCH-22](FEARCH.md#fearch-22) | FEARCH | fix | P2 | S | C13 | Mount the Edit provider form only after the live config is resolved, and handle live-load failures |
| 45 | [FEARCH-24](FEARCH.md#fearch-24) | FEARCH | feature | P2 | S | C13 | Suggest a provider key from the chosen preset for OpenCode, OpenClaw and Hermes |
| 46 | [FEARCH-27](FEARCH.md#fearch-27) | FEARCH | feature | P2 | M | C13 | Guard unsaved edits in the Add/Edit provider panels and support Mod+S to save |
| 47 | [FEARCH-28](FEARCH.md#fearch-28) | FEARCH | fix | P2 | S | C15 | Refresh failover/proxy flags and the switched app's provider list on tray and backend switch events |
| 48 | [FU-03](FEARCH.md#fu-03) | FEARCH | fix | P2 | S | C02 | Save the Claude common-config snippet once on Save and make Cancel discard |
| 49 | [FEUX-17](FEUX.md#feux-17) | FEUX | fix | P2 | S | C15 | Validate auto-failover settings with a tested pure validator (idle timeout 0 or 60–600 s) and delete the dead CircuitBreakerConfigPanel |
| 50 | [FEUX-21](FEUX.md#feux-21) | FEUX | perf | P2 | S | C18 | Narrow and throttle the usage dashboard's live invalidation, and move usage-script queries out of the "usage" key namespace |
| 51 | [FEUX-25](FEUX.md#feux-25) | FEUX | fix | P2 | S | C08 | Keep unsaved WebDAV/S3 settings edits when the Cloud Sync section is collapsed or the Settings tab changes |
| 52 | [FEUX-28](FEUX.md#feux-28) | FEUX | feature | P2 | M | C17 | Filter the request log by status class (errors, 4xx, 5xx) and keep the previous page visible while the next one loads |
| 53 | [FEUX-30](FEUX.md#feux-30) | FEUX | feature | P2 | M | C16 | Guard unsaved edits and add Mod+S in the MCP server form, the usage-script editor and the pricing editor |
| 54 | [FU-04](FEUX.md#fu-04) | FEUX | fix | P2 | S | C16 | Unwrap a pasted {"mcpServers":{…}} wrapper in the MCP form into id + spec instead of using "mcpServers" as the server id |
| 55 | [DEVEX-05](DEVEX.md#devex-05) | DEVEX | refactor | P2 | S | C12 | Remove unused Rust crates and deduplicate the major versions our manifest causes |
| 56 | [DEVEX-06](DEVEX.md#devex-06) | DEVEX | devex | P2 | S | C12 | Make the declared MSRV true and run CI on the pinned toolchain with --locked and --all-targets |
| 57 | [DEVEX-13](DEVEX.md#devex-13) | DEVEX | security | P2 | S | C12 | Close secret-exposure gaps in the Vite config, the workflows' tokens and secrets, and the unused asset protocol |
| 58 | [DEVEX-21](DEVEX.md#devex-21) | DEVEX | test | P2 | M | C21 | Add an IPC contract test between invoke() calls, Rust command signatures and MSW handlers |
| 59 | [DEVEX-31](DEVEX.md#devex-31) | DEVEX | security | P2 | S | C12 | Pin third-party GitHub Actions to commit SHAs |
| 60 | [FEAT-01](FEAT.md#feat-01) | FEAT | feature | P2 | M | C14 | Add a "Check all" connectivity action and show each provider's last check result on its card |
| 61 | [FEAT-02](FEAT.md#feat-02) | FEAT | feature | P2 | M | C14 | Let users set per-provider daily/monthly spend limits and show spend against them on the provider card |
| 62 | [FEAT-06](FEAT.md#feat-06) | FEAT | feature | P2 | S | C20 | Add the promised "Import existing" action to the Prompts panel and stop naming imported/backup prompts in Chinese only |
| 63 | [FEAT-08](FEAT.md#feat-08) | FEAT | feature | P2 | M | C21 | Add a "Copy diagnostics" button that copies a redacted environment report for bug reports |
| 64 | [FEAT-09](FEAT.md#feat-09) | FEAT | feature | P2 | S | C14 | Make provider search match the endpoint URL and model ids shown or configured for each app |
| 65 | [FEAT-11](FEAT.md#feat-11) | FEAT | feature | P2 | M | C20 | Extend project profiles to Gemini CLI |
| 66 | [FEAT-12](FEAT.md#feat-12) | FEAT | feature | P2 | M | C19 | Resume sessions in a terminal on Linux through the user's shell, and validate the resume command |
| 67 | [FEAT-13](FEAT.md#feat-13) | FEAT | feature | P2 | S | C15 | Tell the user when auto-failover switches provider |
| 68 | [FEAT-14](FEAT.md#feat-14) | FEAT | feature | P2 | M | C16 | Import several MCP servers at once from a pasted mcpServers/servers JSON, reusing the deep-link batch import |
| 69 | [PROXYCORE-17](PROXYCORE.md#proxycore-17) | PROXYCORE | refactor | P3 | S | C11 | Remove dead proxy modules and re-exports |
| 70 | [CONFIG-12](CONFIG.md#config-12) | CONFIG | fix | P3 | S | C03 | Take at most one OpenClaw/Hermes backup per file during a bulk live sync, so the pre-sync snapshot survives |
| 71 | [DATA-14](DATA.md#data-14) | DATA | security | P3 | S | C18 | Detect balance / coding-plan providers by URL host, not substring |
| 72 | [DATA-23](DATA.md#data-23) | DATA | security | P3 | S | C01 | Validate backup filenames with one helper that rejects drive prefixes and Windows-invalid new names |
| 73 | [FU-16](DATA.md#fu-16) | DATA | i18n | P3 | S | C20 | Stop showing Simplified Chinese usage-script errors to Japanese users and to first-run users whose language is not set |
| 74 | [SYNC-33](SYNC.md#sync-33) | SYNC | refactor | P3 | M | C07 | Share the upload orchestration between WebDAV and S3 behind a remote-store trait, with fake-remote tests |
| 75 | [FU-35](SHELL.md#fu-35) | SHELL | i18n | P3 | S | C20 | Choose the native startup dialogs' language from settings.language or the system locale, and add zh-TW and ja texts |
| 76 | [SHELL-27](SHELL.md#shell-27) | SHELL | refactor | P3 | S | C19 | Share one Linux terminal candidate table and spawn loop, and resolve terminal executables in-process instead of spawning which |
| 77 | [FEARCH-15](FEARCH.md#fearch-15) | FEARCH | refactor | P3 | S | C13 | Deduplicate provider-key field UI and validation for OpenCode/OpenClaw/Hermes |
| 78 | [FEARCH-29](FEARCH.md#fearch-29) | FEARCH | perf | P3 | S | C15 | Stop polling the full provider list every 10 s while the proxy runs |
| 79 | [FEUX-22](FEUX.md#feux-22) | FEUX | perf | P3 | S | C19 | Build the session search index lazily once per session list, and highlight messages with the deferred, trimmed query |
| 80 | [FEUX-33](FEUX.md#feux-33) | FEUX | refactor | P3 | M | C08 | Share one upload/download flow between WebDAV and S3 sync settings (and fix the S3 incompatible-version message) |

## Implementation batches

Tickets inside a batch land in the listed order (later tickets may depend on earlier ones). Batches in the
same wave touch largely disjoint files; a later wave starts from the merged result of the earlier waves.

| Batch | Wave | Theme | Tickets (in order) |
|---|---|---|---|
| C01 | 1 | provider-live-lock-restore | CONFIG-21 → CONFIG-17 → DATA-23 → DATA-21 |
| C02 | 1 | common-config | CONFIG-22 → FU-01 → FU-03 → FEARCH-13 |
| C03 | 2 | provider-live-followups | CONFIG-15 → CONFIG-12 → CONFIG-33 |
| C04 | 1 | data-session-usage-and-tests | DATA-06 → DATA-17 → DATA-16 |
| C05 | 1 | skills-safety | SYNC-16 → SYNC-21 → SYNC-14 |
| C06 | 2 | async-command-hygiene | SYNC-28 → SHELL-06 → SHELL-29 |
| C07 | 1 | sync-upload | SYNC-33 → SYNC-26 → FU-10 |
| C08 | 1 | settings-sync-env-ui | FEUX-25 → FEUX-33 → FU-11 → SYNC-29 |
| C09 | 1 | proxy-gemini | PROXYXFORM-12 → PROXYXFORM-21 → PROXYXFORM-23 → PROXYXFORM-26 |
| C10 | 1 | proxy-streaming | FU-06 → FU-07 → PROXYXFORM-22 → PROXYXFORM-29 |
| C11 | 1 | proxy-core | PROXYCORE-17 → PROXYCORE-22 → PROXYCORE-32 |
| C12 | 1 | deps-and-ci | DEVEX-13 → DEVEX-06 → DEVEX-05 → FU-02 → DEVEX-31 |
| C13 | 1 | provider-form | FEARCH-15 → FEARCH-24 → FEARCH-22 → FEARCH-27 |
| C14 | 1 | provider-card | SHELL-13 → FEAT-09 → FEAT-01 → FEAT-02 |
| C15 | 1 | provider-events-failover | FEARCH-21 → FEARCH-28 → FEAT-13 → FEARCH-29 → FEUX-17 |
| C16 | 1 | mcp-import-and-editor-guards | FU-04 → FEUX-30 → FEAT-14 |
| C17 | 1 | request-log | DATA-27 → FEUX-28 → DATA-30 |
| C18 | 1 | usage-queries | DATA-14 → FEUX-21 → DATA-29 |
| C19 | 1 | sessions-terminal | SHELL-27 → FEAT-12 → FEUX-22 |
| C20 | 1 | tray-and-ui-language | FU-35 → FU-16 → FEAT-06 → FU-09 → FEAT-11 |
| C21 | 1 | diagnostics-and-ipc-contract | SHELL-14 → FEAT-08 → DEVEX-21 |
| C22 | 1 | file-writers-and-sync-import | FU-42 → DATA-08 → CONFIG-23 → SYNC-13 |

### Ordering constraints (must land together or in this order)

- **FU-16 + FU-35**: Kept from the first pass. Both tickets create the same new module, src-tauri/src/ui_language.rs, with the same map_locale_to_ui_language and resolve_ui_language(setting, system_locale, fallback) helpers. Both also turn tray.rs map_locale_to_tray_language into a thin wrapper, and both texts say 'whichever lands first creates it'. Put them in one batch or land them strictly in sequence, so the second ticket extends the module instead of adding a conflicting copy. FU-16 adds pick_localized and passes the fallback "zh". FU-35 adds read_language_from_settings_file and passes "en". Use FU-35's version of map_locale_to_ui_language, which normalizes '_' to '-' and drops .charset/@modifier. FU-16 describes only 'the tray mapping without the fallback'.
- **FU-03 + CONFIG-15**: Kept from the first pass. Fixed order: FU-03 before or together with CONFIG-15. I checked the code at 8e8ebd9: the Claude snippet editor calls configApi.setCommonConfigSnippet, without awaiting it, on every valid keystroke (useCommonConfigSnippet.ts:270-284). CONFIG-15 makes every such call take the per-app switch lock, backfill live and rewrite live. Without FU-03, every keystroke would do that. FU-03 (save once on Save, Cancel discards) works on its own. CONFIG-15 should not ship without it. Both lanes state this order (the FEARCH cross-ticket ordering, FU-03's Depends on and review notes, and the CONFIG out-of-lane note).
- **SYNC-33 + SYNC-26**: Kept from the first pass. Fixed order: SYNC-33 first. Both rewrite the upload_auto / put_snapshot path in services/webdav_sync.rs and s3_sync.rs. SYNC-33 moves that path into the shared upload orchestration behind a remote-store trait, with a MemoryStore for tests. SYNC-26's WebDAV directory-check skip and its ETag-guarded skills.zip skip are meant to be written once in that shared code and tested with MemoryStore. Both texts say this ('land before SYNC-26' / 'land it first and implement this once'). Done separately or in reverse order, the skip logic is written twice, once per transport, and then rewritten.
- **CONFIG-17 + DATA-21**: NEW. Neither ticket mentions the other. Fixed order: CONFIG-17 first, or both in one batch. CONFIG-17 step 5 changes run_post_import_sync(db) to run_post_import_sync(db, locks), passing state.proxy_service.switch_locks(), and updates 'the 3 callers' (import_export.rs:51, s3_sync.rs:130, webdav_sync.rs:138). Its acceptance criterion requires the post-restore sync to run under the switch lock. DATA-21 adds a fourth caller: restore_db_backup becomes restore_and_sync(db, &filename, run_post_import_sync), with a `sync: impl FnOnce(Arc<Database>)` parameter. Today run_post_import_sync builds a fresh AppState::new(db) with its own lock manager (sync_support.rs:10-18), and restore_db_backup does no sync at all (import_export.rs:150-161). Whichever ticket lands second must route the restore sync through the main state's switch locks, for example `move |db| run_post_import_sync(db, locks)`. Otherwise the new post-restore live write races set_takeover_for_app, which is the race CONFIG-17 closes. Both tickets also edit sync_support.rs: DATA-21 adds restore_payload_with_warning next to success_payload_with_warning. DATA-33 depends on DATA-21 and edits import_export.rs too.
- **FU-16 + FEAT-06**: NEW; the first pass listed this as soft ordering only. If both are selected, land FU-16 (or FU-35) first, or put them in the same batch. FEAT-06 needs the same 'settings.language, else system locale' resolution for its backend prompt labels (services/prompt.rs). Its text says to expose tray::detect_system_tray_language as pub(crate) 'or move it to a shared helper'. It never mentions FU-16/FU-35, which create ui_language.rs and rewrite the same tray.rs:67-94 functions (map_locale_to_tray_language and detect_system_tray_language, checked at 8e8ebd9). Done in parallel, that gives conflicting edits to the same tray.rs lines and a second or third language-resolution helper. FEAT-06 should call ui_language::resolve_ui_language(settings.language.as_deref(), sys_locale::get_locale().as_deref(), "zh"). That is the fallback FU-16 uses: it matches the frontend default and today's detect_system_tray_language. FEAT-06 should not expose or move the tray functions itself.

### Suggested merge order

1. C12 first (Cargo.toml/Cargo.lock; the declared MSRV turns on MSRV-gated clippy lints), then C11, regenerating
   Cargo.lock offline on the merged Cargo.toml (never hand-merge the lockfile).
2. Early, to unblock wave 2: C01, C02 and C05; C22 before C03 starts (shared config.rs / hermes_config.rs).
3. Same-file chains: C09 before C10 (streaming_gemini.rs); C17 → C18 → C14 (usage stack); C02 → C13 → C14
   (ProviderForm.tsx); C18 before C16 (UsageScriptModal.tsx).
4. C21 after the command-adding batches (C14–C18), so the IPC contract test is validated against their new
   commands; every batch merged after C21 keeps it green.
5. Wave 2 (C03, C06) last.

### Notes for implementers

- PROXYCORE-22's path `src-tauri/src/Cargo.toml` means `src-tauri/Cargo.toml`.
- FEAT-12 and SHELL-27 share `commands/misc/terminal.rs`; SHELL-27 lands first and FEAT-12 reuses its table.
- FEARCH-27's dirty snapshot need not include FEAT-02's spend-limit inputs (meta-only state built at submit).
- No selected ticket adds a schema migration, so DATA-17's allowlists are not disturbed.

### Shared hot spots

Files edited by more than one batch. Unless noted, the hunks are separate, so a rebase or a union merge is enough.
- src-tauri/src/lib.rs (8 batches). generate_handler! registrations: C14 (FEAT-01), C15 (FEARCH-21, next to update_provider), C16 (FEAT-14), C17 (DATA-30), C18 (DATA-29), C21 (FEAT-08). Other edits: C20 (FU-35's native dialogs and resolve_startup_app_config_dir, FU-16's mod declaration, FU-09's single-instance/deeplink/Reopen blocks), C21 (SHELL-14 log setup :346-366) and C02 (CONFIG-22, optional warn in initialize_common_config_snippets). Resolve the handler list as a union.
- src/App.tsx (5 batches):
  - C15: FEARCH-28 replaces the provider-switched listener (:359-388); FEARCH-29 removes the polling.
  - C07: FU-10 moves the sync-status listeners (:411-441) into a hook.
  - C08: FU-11 adds useEnvConflicts (:501-522, :570-600, :1144-1166).
  - C16: FEUX-30's usage-modal re-key (:251, :1051, :1642-1648) and FEAT-14's MCP 'Import JSON' header button (near :1338-1347).
  - C20: FEAT-06's prompts 'Import' header button (near :1326). It is about 10 lines from FEAT-14's button, so expect an adjacent-hunk conflict between C16 and C20; keep both buttons.
- src-tauri/src/services/provider/mod.rs: C01 (CONFIG-21 update/sync_universal/delete; CONFIG-17 locks), C02 (CONFIG-22 extractor :3384 + tests), C15 (FEARCH-21's new self-contained method), then wave-2 C03 (CONFIG-15 service fn + backfill helper extracted from switch; CONFIG-12/CONFIG-33 tests). The test-module appends conflict trivially.
- src-tauri/tests/provider_service.rs: C01, C15, C03 (appends).
- src-tauri/src/services/provider/live.rs: C01, then C03.
- src-tauri/src/database/backup.rs (now 2 batches): C01 (DATA-23 name validation in restore/rename/delete; DATA-21 restore_and_sync tests) and C22 (FU-42 export_sql + ensure_backup_dir; DATA-08 import pragmas + restore_tables). The test-module appends conflict.
- src-tauri/src/config.rs: C22 (FU-42), then C03 (CONFIG-12). src-tauri/src/hermes_config.rs: C22 (CONFIG-23, find_yaml_section_range/dedupe), then C03 (CONFIG-12, write_yaml_section_to_config_locked). Cut C03 after C22 merges if possible.
- src-tauri/src/commands/webdav_sync.rs and s3_sync.rs: C01 (CONFIG-17 run_post_import_sync callers :138/:130) and C07 (SYNC-26 status literals). commands/sync_support.rs and import_export.rs: C01 only (the CONFIG-17 + DATA-21 must-pair is kept together).
- Usage stack. Merge order: C17, then C18, then C14.
  - services/usage_stats.rs: C17 (DATA-27, FEUX-28, DATA-30), C18 (DATA-29, new fn), C14 (FEAT-02 check_provider_limits).
  - src/lib/query/usage.ts: C17 (FEUX-28 useRequestLogs), C18 (FEUX-21 key roots + invalidateUsageStats; DATA-29 useSessionUsageQuery), C14 (FEAT-02 useProviderLimits options).
  - src/types/usage.ts, src/lib/api/usage.ts and commands/usage.rs: C17 and C18 (appends).
- src/components/providers/forms/ProviderForm.tsx: C02 (FU-03 snippet modal wiring about :2444-2454), C13 (FEARCH-15 key fields and submit validation, FEARCH-24 preset branches, FEARCH-27 dirty reporter), C14 (FEAT-02 nextMeta literal :1439-1537, reset effect :308-330, ProviderAdvancedConfig props about :2462-2470, close to FU-03's hunk). Merge order: C02 (early, it gates C03), then C13, then C14.
- src/components/UsageScriptModal.tsx: C18 (DATA-14, FEUX-21), then C16 (FEUX-30).
- src/components/sessions/SessionManagerPage.tsx: C19 (FEAT-12, FEUX-22) and C18 (DATA-29, one line).
- src-tauri/src/proxy/providers/streaming_gemini.rs: C09 (PROXYXFORM-12 mapper :18-41, notice :564-697), then C10 (FU-06 :362-372 and EOF, FU-07 :96-99, PROXYXFORM-22 :159-252). transform_gemini.rs is now C09 only.
- src-tauri/Cargo.toml and Cargo.lock: C12 (DEVEX-13, DEVEX-06, DEVEX-05, FU-02), then C11 (PROXYCORE-22). Both change the cc-switch dependency list in the lockfile. Regenerate Cargo.lock with an offline resolve on the merged Cargo.toml; never hand-merge it.
- tests/msw/handlers.ts: C15 (FEARCH-21 adds a handler) and C21 (FEAT-08 adds one; DEVEX-21 deletes 5 stale ones).
- src/types.ts: C07 (SYNC-26 WebDavSyncStatus) and C14 (FEAT-02 ProviderMeta). src/lib/api/settings.ts: C01 (DATA-21 restoreDbBackup) and C21 (FEAT-08). src-tauri/src/database/tests.rs: C04 (DATA-17) and C15 (FEARCH-21).
- src/i18n/locales/{en,zh,zh-TW,ja}.json: C01, C07, C08, C14, C15, C16, C17, C18, C20 and C21 add keys next to related keys. Expect adjacent-line conflicts and resolve them as a union in all four files.
- Gates that change for everyone:
  - After C12 merges, rust-version is 1.95 and the MSRV-gated clippy lints are on. Every later batch re-runs clippy -D warnings after rebasing.
  - After C21 merges, tests/config/ipcContract.test.ts runs in pnpm test:unit. Every later batch keeps it green and adds any backend-only command to BACKEND_ONLY_OR_UNUSED.
- Files edited by one batch only: tray.rs and ui_language.rs (C20); panic_hook.rs (C21); services/skill.rs (C05, then C06); sync_protocol.rs and services/webdav_sync.rs and s3_sync.rs (C07); transform_gemini.rs (C09); ProviderCard.tsx and ProviderList.tsx (C14); src/lib/api/providers.ts (C15); McpFormModal.tsx (C16); RequestLogTable.tsx (C17); .github/workflows/* (C12); EnvWarningBanner.tsx and WebdavSyncSection.tsx (C08); commands/misc/terminal.rs (C19); EditProviderDialog.tsx (C13).

## Definition of done (per ticket)

- Acceptance criteria and test plan of the ticket (as amended by its Review notes) are met.
- `pnpm typecheck`, `pnpm format:check`, `pnpm test:unit` pass; `cargo fmt --check`,
  `cargo clippy --all-targets -- -D warnings`, `cargo test` pass.
- New user-facing strings exist in all four locales.
- One Conventional Commit per ticket, tagged with the ticket ID.
- Each batch is reviewed by an independent reviewer who did not write it; after all batches merge, an
  integration audit per area checks the combined result.
