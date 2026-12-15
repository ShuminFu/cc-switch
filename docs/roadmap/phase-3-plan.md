# CC Switch — phase 3 plan

_Generated 2026-12-15 from commit `d19c02014` (v3.17.0). Companion files: [phase-3-tickets.md](./phase-3-tickets.md) (all 100 tickets in full) and [phase-3-tickets.json](./phase-3-tickets.json) (machine-readable, ready for bulk issue creation)._

## Harden the seams: fix what the phase-2 changes left between subsystems, finish the partial tickets, then clear the long tail.

Phases 1 and 2 landed CCS-001..CCS-200 (166 done, 34 partial). The 96 backlog items from phase 2 were re-verified at HEAD: 66 are still fully open, 30 are partly done (only their remaining scope is carried forward) and none were fixed or became obsolete. 72 new findings came from a cross-lane review of the phase-2 changes (including partial remainders worth finishing) and from fresh explorations of less-covered backend and frontend code.

This phase picks 100 tickets: every open P0-P2 item, then P3 fixes before improvements before refactors, smallest first. 62 verified items stay in the backlog listed at the end.

**100 tickets** — 84 fix · 2 refactor · 14 improve — 0 P0 · 1 P1 · 22 P2 · 77 P3 — roughly 88 engineer-days of effort (S≈0.5d, M≈1.5d, L≈4d, XL≈8d).

## Goals for the phase

- No open P0/P1 defects; P2 defects in the proxy, sync and config writers closed.
- Cross-subsystem interactions introduced in phase 2 covered by tests.
- Every live-config writer serialized per file and reversible.
- Panels handle errors and races; user-facing strings fully localized.

## Working principles

- Each ticket: one commit, one regression test.
- Partial carry-overs only do the listed remaining scope.
- Schema changes are coordinated in one lane (next free version: v18).
- Refactors last and behind characterization tests.

## Milestones

| Milestone | Window | Tickets | Effort | Goal |
|---|---|---|---|---|
| **M10 · Proxy, protocol and data safety** | Weeks 1-4 | 27 | ~28d | Close every P1 and the P2 defects in the proxy, protocol bridges, sync and persistence. |
| **M11 · Config writers, providers and integrations** | Weeks 3-7 | 33 | ~26d | Make every live-config and provider write serialized, validated and reversible. |
| **M12 · UI reliability, accessibility and i18n** | Weeks 5-9 | 35 | ~22d | Panels show errors, survive fast navigation, work with a keyboard and are fully localized. |
| **M13 · Tests, tooling and refactors III** | Weeks 8-14 | 5 | ~10d | Add the missing characterization tests and CI checks, then split the last monoliths. |

### M10 · Proxy, protocol and data safety (Weeks 1-4)

Close every P1 and the P2 defects in the proxy, protocol bridges, sync and persistence.

Exit criteria:

- [ ] No open P0/P1 tickets
- [ ] Cross-lane interactions from phase 2 covered by tests

| ID | Title | P | Bucket | Effort | Epic | Depends on |
|---|---|---|---|---|---|---|
| [CCS-201](./phase-3-tickets.md#ccs-201) | Deep-link Codex import keeps env_key/env_http_headers from the link, so a link can make Codex send local env secrets to its endpoint | P1 | Fix | M | E6 | — |
| [CCS-202](./phase-3-tickets.md#ccs-202) | Device-specific settings rows are synced: the CCS-141 migration marker and the Claude Desktop gateway token | P2 | Fix | S | E1 | — |
| [CCS-203](./phase-3-tickets.md#ccs-203) | Prefer a full message over an empty delta in the Chat-to-Anthropic stream converter | P2 | Fix | S | E5 | — |
| [CCS-204](./phase-3-tickets.md#ccs-204) | Honor the usage-logging opt-out when logging forward errors | P2 | Fix | S | E4 | — |
| [CCS-205](./phase-3-tickets.md#ccs-205) | CCS-146 removal of dropped MCP servers and additive providers runs only for .db restores, not for SQL import or WebDAV/S3 download | P2 | Fix | M | E1 | — |
| [CCS-206](./phase-3-tickets.md#ccs-206) | Text-only cumulative Gemini streams are treated as incremental and emit duplicated text (CCS-117 remainder) | P2 | Fix | M | E5 | — |
| [CCS-207](./phase-3-tickets.md#ccs-207) | Cloud download replaces the whole skills root non-atomically; with Unified storage it deletes other tools' skills in ~/.agents/skills | P2 | Fix | L | E1 | — |
| [CCS-208](./phase-3-tickets.md#ccs-208) | Proxy access guard reads the caller token (and allow flag) from SQLite on every request, on a tokio worker (CCS-125 remainder) | P2 | Improve | M | E4 | — |
| [CCS-209](./phase-3-tickets.md#ccs-209) | Proxy usage logger still does synchronous main-connection DB work on async workers (CCS-150 remainder) | P2 | Improve | M | E1 | — |
| [CCS-210](./phase-3-tickets.md#ccs-210) | Backup file-name checks are Unix-only: on Windows a name like `C:old` escapes the backups folder, and ':' or reserved names give invalid paths | P3 | Fix | S | E1 | — |
| [CCS-211](./phase-3-tickets.md#ccs-211) | Derive session ids once per protocol and reuse them for Copilot headers and cache keys | P3 | Fix | S | E4 | — |
| [CCS-212](./phase-3-tickets.md#ccs-212) | Skip redundant failover hot-switches and count failovers per switch, not per request | P3 | Fix | S | E4 | — |
| [CCS-213](./phase-3-tickets.md#ccs-213) | Keep Bedrock thinking optimizer within API limits and avoid the 32k/64k rectifier cascade | P3 | Fix | S | E4 | — |
| [CCS-214](./phase-3-tickets.md#ccs-214) | Stop billing Gemini toolUsePromptTokenCount as output tokens | P3 | Fix | S | E4 | — |
| [CCS-215](./phase-3-tickets.md#ccs-215) | Fix Claude live-token sync skipping a real key when an earlier token key is empty | P3 | Fix | S | E4 | — |
| [CCS-216](./phase-3-tickets.md#ccs-216) | Reject global outbound proxy URLs that point back at CC Switch's own listener | P3 | Fix | S | E4 | — |
| [CCS-217](./phase-3-tickets.md#ccs-217) | A failover switch that races with takeover teardown changes the current provider without writing live config | P3 | Fix | S | E4 | — |
| [CCS-218](./phase-3-tickets.md#ccs-218) | Honor disable_parallel_tool_use and map content_filter to refusal for Responses | P3 | Fix | S | E5 | — |
| [CCS-219](./phase-3-tickets.md#ccs-219) | Close unsigned Anthropic thinking as a summary-only reasoning item, not a dangling one | P3 | Fix | S | E5 | — |
| [CCS-220](./phase-3-tickets.md#ccs-220) | Emit message text from done events when a Responses stream sent no text deltas | P3 | Fix | S | E5 | — |
| [CCS-221](./phase-3-tickets.md#ccs-221) | CCS-044 remainder: Grok Build usage rows already over-billed for cached input are never re-priced | P3 | Fix | M | E1 | — |
| [CCS-222](./phase-3-tickets.md#ccs-222) | Back up Gemini .env verbatim so takeover restore keeps comments and export lines | P3 | Fix | M | E4 | — |
| [CCS-223](./phase-3-tickets.md#ccs-223) | Serialize proxy start/stop and surface startup re-takeover failures | P3 | Fix | M | E4 | — |
| [CCS-224](./phase-3-tickets.md#ccs-224) | A Copilot 401 only invalidates the cached token; the request is not retried with a fresh one (CCS-115 remainder) | P3 | Fix | M | E5 | — |
| [CCS-225](./phase-3-tickets.md#ccs-225) | Artifacts from failed or conflicting sync uploads are never removed, and there is no test against a real WebDAV/S3 server (CCS-151 remainder) | P3 | Fix | M | E1 | — |
| [CCS-226](./phase-3-tickets.md#ccs-226) | Replace the Anthropic SSE aggregator with the stream state machine to fix drift | P3 | Fix | M | E5 | — |
| [CCS-227](./phase-3-tickets.md#ccs-227) | Raw connection pool starts the idle clock at the response head, so connections that served streams longer than 20 s are never reused | P3 | Improve | S | E4 | — |

### M11 · Config writers, providers and integrations (Weeks 3-7)

Make every live-config and provider write serialized, validated and reversible.

Exit criteria:

- [ ] Per-file locks for every MCP target
- [ ] Codex multi-file writes roll back fully

| ID | Title | P | Bucket | Effort | Epic | Depends on |
|---|---|---|---|---|---|---|
| [CCS-228](./phase-3-tickets.md#ccs-228) | Enabling a prompt overwrites a live CLAUDE.md/AGENTS.md that is not valid UTF-8 (or unreadable) with no backfill and no backup | P2 | Fix | S | E2 | — |
| [CCS-229](./phase-3-tickets.md#ccs-229) | Hermes config.yaml, which holds provider api_key values, is written with umask permissions (gap in CCS-035/CCS-133) | P2 | Fix | S | E6 | — |
| [CCS-230](./phase-3-tickets.md#ccs-230) | Skill mutations now run concurrently after CCS-144 with no lock (lost toggle flags, stale apps saved by update, ops racing storage migration) | P2 | Fix | M | E2 | — |
| [CCS-231](./phase-3-tickets.md#ccs-231) | Universal providers come back as a HashMap: list order is random on every load, and saves are unlocked read-modify-writes that treat DB errors as an empty list | P3 | Fix | S | E3 | — |
| [CCS-232](./phase-3-tickets.md#ccs-232) | OpenClaw workspace editor ignores agents.defaults.workspace and always edits <openclaw dir>/workspace | P3 | Fix | S | E2 | — |
| [CCS-233](./phase-3-tickets.md#ccs-233) | Hermes sessions: the JSONL delete skips the session-id check, the SQLite delete ignores a failed messages delete, and the SQLite scan silently stops at 500 rows by rowid | P3 | Fix | S | E2 | — |
| [CCS-234](./phase-3-tickets.md#ccs-234) | Session message loaders spin forever on a persistent read error; the Grok Build loader stops at the first invalid line; payload size is unbounded | P3 | Fix | S | E2 | — |
| [CCS-235](./phase-3-tickets.md#ccs-235) | get_session_messages reads any path the frontend sends; delete validates provider roots and the SQLite DB path, load does not | P3 | Fix | S | E6 | — |
| [CCS-236](./phase-3-tickets.md#ccs-236) | Session browser ignores OPENCODE_DB (it has its own path helper) while usage sync honors it; the WAL path assumes a .db extension | P3 | Fix | S | E2 | — |
| [CCS-237](./phase-3-tickets.md#ccs-237) | Hard-coded English in duplicated provider names and in the universal form's Reasoning Effort label | P3 | Fix | S | E3 | — |
| [CCS-238](./phase-3-tickets.md#ccs-238) | Return typed switch warnings and localize usage-query errors for ja/zh-TW users | P3 | Fix | S | E3 | — |
| [CCS-239](./phase-3-tickets.md#ccs-239) | Bound speed-test wall time to one timeout and return typed model-fetch errors | P3 | Fix | S | E3 | — |
| [CCS-240](./phase-3-tickets.md#ccs-240) | Detect Gemini Google-OAuth mode from category/partner key instead of the display name | P3 | Fix | S | E3 | — |
| [CCS-241](./phase-3-tickets.md#ccs-241) | Replace direct crypto.randomUUID() calls with the generateUUID() fallback helper | P3 | Fix | S | E3 | — |
| [CCS-242](./phase-3-tickets.md#ccs-242) | Localize util error strings, Grok Build required-fields toast and universal preset names | P3 | Fix | S | E3 | — |
| [CCS-243](./phase-3-tickets.md#ccs-243) | Prevent duplicate or orphaned device-code login polls in useManagedAuth | P3 | Fix | S | E3 | — |
| [CCS-244](./phase-3-tickets.md#ccs-244) | Respect an explicit commonConfigEnabled=false when editing instead of re-inferring it | P3 | Fix | S | E3 | — |
| [CCS-245](./phase-3-tickets.md#ccs-245) | Discard stale model-fetch responses in Claude/Gemini forms via a shared useModelFetch | P3 | Fix | S | E3 | — |
| [CCS-246](./phase-3-tickets.md#ccs-246) | SSOT swap leftovers are swept only when a storage-migration marker exists; interrupted installs, updates and app-dir copies are never recovered | P3 | Fix | S | E2 | — |
| [CCS-247](./phase-3-tickets.md#ccs-247) | Derive Gemini session titles from array-shaped user message content | P3 | Fix | S | E2 | — |
| [CCS-248](./phase-3-tickets.md#ccs-248) | Stop skills.sh search from discarding GitHub repos whose names contain a dot | P3 | Fix | S | E2 | — |
| [CCS-249](./phase-3-tickets.md#ccs-249) | OMO .jsonc files are parsed with a hand-written comment stripper and rewritten with sorted keys and no comments, instead of the existing JsoncDocument | P3 | Fix | M | E2 | — |
| [CCS-250](./phase-3-tickets.md#ccs-250) | No locale has plural forms ('1 days ago', '3 day ago', '1 prompts'), and the Skills total badge passes count to a string with no {{count}} | P3 | Fix | M | E3 | — |
| [CCS-251](./phase-3-tickets.md#ccs-251) | Serialize MCP live-config read-modify-write per target file to prevent lost updates | P3 | Fix | M | E2 | — |
| [CCS-252](./phase-3-tickets.md#ccs-252) | Handle inline-table model_providers entries in Codex TOML field helpers | P3 | Fix | M | E2 | — |
| [CCS-253](./phase-3-tickets.md#ccs-253) | Hold the per-app switch lock for every live-config write, not only switch() | P3 | Fix | M | E3 | — |
| [CCS-254](./phase-3-tickets.md#ccs-254) | Stop universal providers saving empty model overrides; align edit preview with backend and await save | P3 | Fix | M | E3 | — |
| [CCS-255](./phase-3-tickets.md#ccs-255) | Recognise commented, spaced and quoted TOML headers in Codex config setters | P3 | Fix | M | E3 | — |
| [CCS-256](./phase-3-tickets.md#ccs-256) | Validate Hermes/OpenClaw model IDs and key expanded rows by stable id | P3 | Fix | M | E3 | — |
| [CCS-257](./phase-3-tickets.md#ccs-257) | Batch skill updates per repo and keep update backups from evicting uninstall backups | P3 | Fix | M | E2 | — |
| [CCS-258](./phase-3-tickets.md#ccs-258) | Discover Codex state_N.sqlite instead of hardcoding state_5 for migration and titles | P3 | Improve | S | E2 | — |
| [CCS-259](./phase-3-tickets.md#ccs-259) | launch_terminal_running (Hermes dashboard) still writes a predictable 0755 script to shared /tmp, missed by CCS-024's hardening | P3 | Improve | S | E6 | — |
| [CCS-260](./phase-3-tickets.md#ccs-260) | Codex history migration status is in-memory only, so 'incomplete' warnings are lost across restarts | P3 | Improve | S | E2 | — |

### M12 · UI reliability, accessibility and i18n (Weeks 5-9)

Panels show errors, survive fast navigation, work with a keyboard and are fully localized.

Exit criteria:

- [ ] No unhandled promise rejections in panels
- [ ] No hard-coded user-facing strings

| ID | Title | P | Bucket | Effort | Epic | Depends on |
|---|---|---|---|---|---|---|
| [CCS-261](./phase-3-tickets.md#ccs-261) | Install/update path has no subprocess timeouts (CCS-165 gap) and holds the global TOOL_LIFECYCLE_LOCK while it waits | P2 | Fix | S | E7 | — |
| [CCS-262](./phase-3-tickets.md#ccs-262) | Tray usage-label update holds TRAY_SECTION_SUBMENUS across main-thread round trips; a menu rebuild on the main thread can freeze the app | P2 | Fix | S | E7 | — |
| [CCS-263](./phase-3-tickets.md#ccs-263) | Workspace file editor can save the previously opened file's text into a different file | P2 | Fix | S | E7 | — |
| [CCS-264](./phase-3-tickets.md#ccs-264) | useProvidersQuery turns IPC failures into an empty provider list, so the main screen shows the empty/import state (and flickers while the proxy polls) | P2 | Fix | S | E7 | — |
| [CCS-265](./phase-3-tickets.md#ccs-265) | Daily memory: 'Today' can overwrite an existing note, and late reads or searches land in the wrong view | P2 | Fix | S | E7 | — |
| [CCS-266](./phase-3-tickets.md#ccs-266) | Hermes memory: switching between the Agent and User tabs discards unsaved edits | P2 | Fix | S | E7 | — |
| [CCS-267](./phase-3-tickets.md#ccs-267) | Cmd/Ctrl+, switches to Settings underneath open panels and dialogs, unmounting unsaved provider and prompt forms | P2 | Fix | S | E7 | — |
| [CCS-268](./phase-3-tickets.md#ccs-268) | Tool install/update runs in a non-login bash with the GUI PATH: bare `npm` installs fail and anchored npm commands cannot find `node` | P2 | Fix | M | E7 | — |
| [CCS-269](./phase-3-tickets.md#ccs-269) | Tray menu drops '&' from provider, project and plan names because muda treats it as a mnemonic marker | P3 | Fix | S | E7 | — |
| [CCS-270](./phase-3-tickets.md#ccs-270) | Tray project switches fail silently: errors and warnings are only logged, and 'no project' reports success even when clearing failed | P3 | Fix | S | E7 | — |
| [CCS-271](./phase-3-tickets.md#ccs-271) | Linux terminal launches never reap the spawned terminal process, leaving a zombie per launch | P3 | Fix | S | E7 | — |
| [CCS-272](./phase-3-tickets.md#ccs-272) | Japanese token totals use the Simplified Chinese unit 亿 | P3 | Fix | S | E7 | — |
| [CCS-273](./phase-3-tickets.md#ccs-273) | The Skills 'import from apps' dialog is a hand-rolled overlay with no dialog semantics, focus handling or Escape, and Escape leaves the Skills view | P3 | Fix | S | E7 | — |
| [CCS-274](./phase-3-tickets.md#ccs-274) | OpenClaw workspace panels hard-code ~/.openclaw paths, open the folder from a non-focusable <p onClick>, and leave openDirectory rejections unhandled | P3 | Fix | S | E7 | — |
| [CCS-275](./phase-3-tickets.md#ccs-275) | Prompts: failed toggles leave unhandled rejections, toggles can race, and reloads flash the list and can show the previous app's prompts | P3 | Fix | S | E7 | — |
| [CCS-276](./phase-3-tickets.md#ccs-276) | Profile manager: Escape while renaming closes the whole dialog, and Enter can create or rename twice | P3 | Fix | S | E7 | — |
| [CCS-277](./phase-3-tickets.md#ccs-277) | Enter-to-submit handlers fire while an IME candidate is being committed (CJK input) | P3 | Fix | S | E7 | — |
| [CCS-278](./phase-3-tickets.md#ccs-278) | Destructive confirm dialogs don't pass ConfirmDialog's `pending` prop, so a double click repeats delete, uninstall or sync | P3 | Fix | S | E7 | — |
| [CCS-279](./phase-3-tickets.md#ccs-279) | Skills panel reports 'nothing to import' or an empty backup list when the scan fails, and Update All retries uninstalled skills | P3 | Fix | S | E7 | — |
| [CCS-280](./phase-3-tickets.md#ccs-280) | Adding a skill repo: a failed add clears the inputs and never shows the inline error, and there is no pending state | P3 | Fix | S | E7 | — |
| [CCS-281](./phase-3-tickets.md#ccs-281) | Autostart vs settings load failure: toggle leaves OS and UI out of sync, and reset deletes the user's autostart entry | P3 | Fix | S | E7 | — |
| [CCS-282](./phase-3-tickets.md#ccs-282) | Clear the session highlight timer on unmount and handle a failed single session delete | P3 | Fix | S | E7 | — |
| [CCS-283](./phase-3-tickets.md#ccs-283) | Show the real sync protocol version in the incompatible-remote message | P3 | Fix | S | E7 | — |
| [CCS-284](./phase-3-tickets.md#ccs-284) | Enforce documented numeric ranges in connectivity-check and auto-failover settings | P3 | Fix | S | E7 | — |
| [CCS-285](./phase-3-tickets.md#ccs-285) | Windows env-conflict delete/restore: restore writes REG_SZ (losing REG_EXPAND_SZ), delete trusts names from the frontend, and HKLM entries are offered as deletable | P3 | Fix | M | E7 | — |
| [CCS-286](./phase-3-tickets.md#ccs-286) | Feature editors drop drafts without asking: no discard guard, and the prompt form re-hydrates on every reload | P3 | Fix | M | E7 | — |
| [CCS-287](./phase-3-tickets.md#ccs-287) | skills.sh search: a background refetch duplicates or drops loaded pages, and failed searches look like 'no results' | P3 | Fix | M | E7 | — |
| [CCS-288](./phase-3-tickets.md#ccs-288) | Render load errors in usage widgets and settings panels instead of empty or default data | P3 | Fix | M | E7 | — |
| [CCS-289](./phase-3-tickets.md#ccs-289) | Preserve the previous session log and apply a safe log level before setup runs | P3 | Improve | S | E7 | — |
| [CCS-290](./phase-3-tickets.md#ccs-290) | Env-conflict scan misses common rc files (~/.zshenv, ~/.zlogin, ~/.bash_login, /etc/zshenv...), only checks Claude/Codex/Gemini, and marks /etc entries deletable | P3 | Improve | S | E7 | — |
| [CCS-291](./phase-3-tickets.md#ccs-291) | The workspace panel reads all nine files in full just to show 'exists' dots, on mount and after every editor close | P3 | Improve | S | E7 | — |
| [CCS-292](./phase-3-tickets.md#ccs-292) | Gate provider-health polling and isolate usage-script query keys | P3 | Improve | S | E7 | — |
| [CCS-293](./phase-3-tickets.md#ccs-293) | CCS-030 remainder: the config-dir getter returns only the configured path, not {configured, effective, exists} | P3 | Improve | S | E7 | — |
| [CCS-294](./phase-3-tickets.md#ccs-294) | CCS-071 remainder: FullScreenPanel has no focus trap | P3 | Improve | S | E7 | — |
| [CCS-295](./phase-3-tickets.md#ccs-295) | The exposed-bind warning does not lead to the caller-token row (CCS-124 remainder) | P3 | Improve | S | E7 | — |

### M13 · Tests, tooling and refactors III (Weeks 8-14)

Add the missing characterization tests and CI checks, then split the last monoliths.

Exit criteria:

- [ ] Round-trip tests for every MCP target
- [ ] Largest modules reduced behind tests

| ID | Title | P | Bucket | Effort | Epic | Depends on |
|---|---|---|---|---|---|---|
| [CCS-296](./phase-3-tickets.md#ccs-296) | Add cargo-deny and cargo-machete gates and prune unused or duplicated Rust dependencies | P2 | Improve | M | E8 | — |
| [CCS-297](./phase-3-tickets.md#ccs-297) | Share one Chat chunk normalizer and SSE frame reader across converter and aggregator | P2 | Refactor | L | E9 | — |
| [CCS-298](./phase-3-tickets.md#ccs-298) | Split the 1,244-line Responses→Anthropic stream fn into a state struct + SSE builders | P2 | Refactor | L | E9 | — |
| [CCS-299](./phase-3-tickets.md#ccs-299) | process_util::output_with_deadline kills only the direct child on timeout; merge it with the process-group helper in misc.rs | P3 | Fix | S | E8 | — |
| [CCS-300](./phase-3-tickets.md#ccs-300) | Keep crash-log backtraces symbolized: stop stripping symbols or archive release symbols | P3 | Fix | S | E8 | — |

## Epics

| Epic | Goal | Tickets | Fix / Refactor / Improve |
|---|---|---|---|
| **E1 · Backup, sync and persistence integrity** | Restores, sync v3 and analytics stay consistent under concurrency and schema changes. | 7 | 6 / 0 / 1 |
| **E2 · Live config, MCP, skills and sessions** | Every live-config writer is serialized, reversible and keeps content it does not own. | 15 | 13 / 0 / 2 |
| **E3 · Provider domain, forms and presets** | Provider data round-trips losslessly; forms validate and keep input; presets agree across catalogs. | 15 | 15 / 0 / 0 |
| **E4 · Proxy runtime and failover** | The proxy's hot path is cheap, observable and consistent with takeover state. | 12 | 10 / 0 / 2 |
| **E5 · Protocol transforms** | Bridges keep ids, reasoning and tool semantics intact in both directions. | 7 | 7 / 0 / 0 |
| **E6 · Security and integrations** | Untrusted input is bounded; quota integrations report honestly. | 4 | 3 / 0 / 1 |
| **E7 · App shell and UI reliability** | Panels handle errors, races and keyboard use; strings are localized. | 35 | 28 / 0 / 7 |
| **E8 · Quality and release guardrails** | Lint, dependency and contract checks catch regressions in CI. | 3 | 2 / 0 / 1 |
| **E9 · Architecture refactors** | Finish splitting the remaining monoliths behind tests. | 2 | 0 / 2 / 0 |

## Baseline signals (measured at the start of the phase)

- cargo test: 15 binaries green, 2,870 passed
- vitest: 144 files, 4,029 passed
- eslint: 0 errors, 11 warnings

## Success metrics

| Metric | Today | Target at end of phase |
|---|---|---|
| Open verified P0-P2 items | 23 | 0 |
| ESLint warnings | 11 | 0 |

## Risks and mitigations

| Risk | Mitigation |
|---|---|
| Several tickets touch the same hot files (forwarder.rs, provider/mod.rs, ProviderForm). | Lanes are split by area; conflicts go back to the authoring agent; full gates before every merge. |
| Schema migrations from different tickets collide. | All migrations go to one lane, numbered from v18. |
| Windows/macOS paths cannot be compiled here. | Keep platform code thin, unit-test the shared logic, list platform checks as not verified. |

## Backlog (verified, not scheduled this phase)

| Candidate | Title | P | Bucket | Effort |
|---|---|---|---|---|
| `persistence-analytics#13` | Drop unused proxy_request_logs indexes and run PRAGMA optimize in maintenance | P3 | Improve | S |
| `presets-i18n-icons#14` | Lazy-load inactive locales and preset catalogs; downscale oversized raster icons | P3 | Improve | S |
| `security#14` | Tighten CSP connect-src/img-src and disable the unused asset protocol | P3 | Improve | S |
| `sync-backup-deeplink#13` | Reject or implement deep-link params that are shown but ignored (configUrl, directory) | P3 | Improve | S |
| `transforms-responses-anthropic#10` | Make Codex OAuth endpoints injectable and test refresh, rotation and single-flight | P3 | Improve | S |
| `transforms-responses-anthropic#12` | Remove per-delta full-string clone of thinking text in the Codex Anthropic stream | P3 | Improve | S |
| `x#13` | Add a network-mocked test for GitHub skill install | P3 | Improve | S |
| `x#7` | Disable Claude Desktop in the UI on platforms where it is unsupported | P3 | Improve | S |
| `eb#13` | Hermes memory and OpenClaw workspace editors overwrite agent-written files without detecting changes made since the editor opened them | P3 | Improve | M |
| `ef#12` | Numbers and dates ignore the chosen UI language (toLocaleString() with no locale) in usage, sessions, backups, sync and skills | P3 | Improve | M |
| `ef#15` | Form labels aren't tied to their inputs in WebDAV/S3 sync, the MCP form and wizard, the universal provider form and the OpenClaw panels | P3 | Improve | M |
| `ef#18` | The MCP, Skills, Hermes memory and OpenClaw panels show the empty state (or an editable '{}') when their query fails | P3 | Improve | M |
| `ef#24` | No tests for the risky editor and confirm flows: prompts, workspace, daily memory, Hermes memory, the MCP panel, profiles, universal providers, OpenClaw env/tools | P3 | Improve | M |
| `r#10` | Codex and Gemini session importers lock and commit per row and save the cursor separately (CCS-150 remainder) | P3 | Improve | M |
| `r#13` | Tray switch and Auto failures are reported only to the webview, which is hidden or destroyed when the tray is used (CCS-164 remainder) | P3 | Improve | M |
| `app-shell-commands#10` | Cut redundant provider loads in tray rebuilds and per-request current-provider checks | P3 | Improve | M |
| `feature-panels-ui#10` | Give icon-only controls accessible names/state and reveal row actions on keyboard focus | P3 | Improve | M |
| `feature-panels-ui#11` | Virtualize the session list and memoize rows in SessionManagerPage | P3 | Improve | M |
| `live-config-apps-mcp#10` | Add DB-to-live-to-import round-trip tests for every MCP target via McpService | P3 | Improve | M |
| `live-config-codex-gemini-grok#11` | Stage Codex auth.json, config.toml and catalog writes as one unit with full rollback | P3 | Improve | M |
| `live-config-codex-gemini-grok#12` | Bound Codex migration backups: retention, compact ledger and a non-restarting DB copy | P3 | Improve | M |
| `new#17` | CCS-023 remainder: Gemini ?key= callers are not recognised and there is no Origin allowlist | P3 | Improve | M |
| `presets-i18n-icons#10` | Test locale coverage against real locale files and prune ~260 unused translation keys | P3 | Improve | M |
| `provider-forms-apps-list#13` | Add unit tests for JSON provider-config utils and warn on common-config key conflicts | P3 | Improve | M |
| `proxy-resilience#13` | Price 1-hour cache writes and >200K long-context requests correctly | P3 | Improve | M |
| `proxy-resilience#8` | Add state-machine tests for circuit breaker, failover switch manager and switch lock | P3 | Improve | M |
| `settings-proxy-usage-ui#14` | Add characterization tests for S3 sync, SubscriptionQuotaView and ProxyPanel listen validation before refactoring | P3 | Improve | M |
| `skills-prompts-sessions#10` | Cache session-scan metadata by path+mtime+size and bound the Claude directory walk | P3 | Improve | M |
| `sync-backup-deeplink#12` | Stop copying the whole database into memory under the global lock on every sync export | P3 | Improve | M |
| `transforms-codex-chat#14` | Stop hoisting mid-conversation developer messages to the head for every provider | P3 | Improve | M |
| `transforms-responses-anthropic#14` | Add opt-in stateless reasoning replay (store:false + encrypted content) for Responses | P3 | Improve | M |
| `r#14` | Remaining blocking work on the main thread and tokio workers: switch() block_on, apply_profile, deep-link import, cloud download apply (CCS-185 remainder) | P3 | Improve | L |
| `r#17` | Move the Anthropic thinking envelope encode/decode into reasoning_bridge (CCS-123 remainder) | P3 | Refactor | S |
| `r#19` | Mount or delete the unused DataSourceBar and its session-usage commands (CCS-139 remainder) | P3 | Refactor | S |
| `feature-panels-ui#14` | Delete unreferenced panels and icons and the unreachable 'agents' view | P3 | Refactor | S |
| `new#12` | Additive-mode checks are still computed per component and disagree (ProviderCard vs ProviderActions vs APP_CAPABILITIES) | P3 | Refactor | S |
| `provider-domain#8` | Cover the real post-import sync path in tests and retire the test-only ConfigService | P3 | Refactor | S |
| `provider-forms-core#14` | Remove dead form code and replace 7 dark-mode MutationObserver copies with useDarkMode | P3 | Refactor | S |
| `settings-proxy-usage-ui#12` | Extract shared quota-footer primitives used by UsageFooter and SubscriptionQuotaView | P3 | Refactor | S |
| `frontend-shell-data#12` | Merge the duplicate proxy hook layers and delete unused data-layer exports | P3 | Refactor | M |
| `new#22` | Tighten ESLint: no-explicit-any is off and exhaustive-deps is only a warning | P3 | Refactor | M |
| `presets-i18n-icons#11` | Generate Claude Desktop presets from Claude Code presets instead of a hand-made copy | P3 | Refactor | M |
| `presets-i18n-icons#12` | Fix cross-catalog model metadata drift and share specs for vendor-official models | P3 | Refactor | M |
| `presets-i18n-icons#13` | Replace broken icon scripts with an ESM generator and fix icon search metadata gaps | P3 | Refactor | M |
| `provider-domain#12` | Split provider/mod.rs into common_config, universal and validation modules | P3 | Refactor | M |
| `proxy-pipeline#14` | Consolidate duplicated handler prologues and delete unreachable proxy code | P3 | Refactor | M |
| `transforms-anthropic-gemini-copilot#14` | Replace api_format strings and duplicated Copilot detection with typed helpers | P3 | Refactor | M |
| `r#20` | Split the remaining 4,444-line services/skill.rs into submodules (CCS-147 remainder) | P3 | Refactor | L |
| `r#24` | Split the 1,150-line forward() into stages and share one OAuth token source between Copilot and Codex (CCS-200 remainder) | P3 | Refactor | L |
| `app-shell-commands#13` | Break up commands/misc.rs and consolidate the three terminal launchers | P3 | Refactor | L |
| `feature-panels-ui#13` | Split SessionManagerPage into hooks and subcomponents | P3 | Refactor | L |
| `integrations-quota#8` | Extract one vendor HTTP fetch helper and a vendor table for quota/balance/subscription | P3 | Refactor | L |
| `live-config-codex-gemini-grok#13` | Split codex_config.rs into auth, catalog, CLI discovery, routing and TOML-edit submodules | P3 | Refactor | L |
| `persistence-analytics#11` | Extract a shared UsageScope query builder and split usage_stats.rs by concern | P3 | Refactor | L |
| `provider-forms-apps-list#11` | Extract a shared model-list editor and fetch-models hook for per-app provider forms | P3 | Refactor | L |
| `provider-forms-core#11` | Unify the three common-config hooks and modals behind one format-adapter implementation | P3 | Refactor | L |
| `proxy-service#9` | Replace per-app match arms in ProxyService with a LiveTakeoverAdapter trait | P3 | Refactor | L |
| `settings-proxy-usage-ui#9` | Split WebdavSyncSection into one shared sync-backend hook plus per-backend field forms | P3 | Refactor | L |
| `sync-backup-deeplink#11` | Unify WebDAV and S3 sync behind one engine, transport trait and lock, with E2E tests | P3 | Refactor | L |
| `transforms-codex-chat#12` | Extract a protocol-neutral Responses emitter shared by the Chat and Anthropic bridges | P3 | Refactor | L |
| `r#22` | Convert the remaining string-returning commands to CommandError (CCS-197 remainder) | P3 | Refactor | XL |
| `provider-domain#10` | Consolidate duplicated per-app live-config dispatch, then evaluate a LiveAdapter trait | P3 | Refactor | XL |

## How this plan was produced

- 4 verifier agents re-read every phase-2 backlog item at HEAD and marked it valid, partial, fixed or obsolete, refreshing file:line references.
- 1 reviewer looked for cross-lane defects in the phase-2 changes and turned worthwhile partial remainders into tickets.
- 2 explorers read less-covered backend and frontend code for new defects; duplicates of earlier tickets were removed.
- Selection: all P0-P2, then P3 fixes before improvements before refactors, small effort first.
