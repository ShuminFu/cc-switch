# CC Switch — phase 2 plan

_Generated 2026-12-14 from commit `a0bad7a` (v3.17.0). Companion files: [phase-2-tickets.md](./phase-2-tickets.md) (all 100 tickets in full) and [phase-2-tickets.json](./phase-2-tickets.json) (machine-readable, ready for bulk issue creation)._

## Finish the job: close the remaining protocol and sync gaps, take blocking work off the UI thread, then split the last monoliths.

Phase 1 landed CCS-001..CCS-100 (84 done, 16 partial). The 175 candidates not picked in phase 1 were re-verified against the new code: 173 are still open, 2 were fixed as a side effect, and 23 new issues were found by a review of the phase-1 changes.

This phase picks 100 tickets: every open P1/P2 item, the phase-1 partial remainders and follow-ups, the new review findings, and the cheapest P3 fixes. 96 lower-value P3 items stay in the backlog listed at the end.

**100 tickets** — 85 fix · 4 refactor · 11 improve — 0 P0 · 3 P1 · 79 P2 · 18 P3 — roughly 129 engineer-days of effort (S≈0.5d, M≈1.5d, L≈4d, XL≈8d).

## Goals for the phase

- No open P1/P2 protocol-transform or proxy correctness defects.
- Sync uploads are conditional and atomic; restore leaves live configs consistent.
- Command handlers do no blocking IO on async workers or the UI thread.
- All user-facing strings localized; panels show errors instead of defaults.
- forward() split into stages; skill writes staged atomically.

## Working principles

- Each ticket: one commit, one regression test.
- Partial carry-overs only do the listed remaining scope.
- Refactors last and behind characterization tests.

## Milestones

| Milestone | Window | Tickets | Effort | Goal |
|---|---|---|---|---|
| **M6 · Proxy and protocol correctness II** | Weeks 1-4 | 27 | ~34d | Close the remaining P1/P2 proxy, failover and protocol-transform defects. |
| **M7 · Data, sync and integration safety** | Weeks 3-7 | 36 | ~45d | Make sync atomic and conflict-aware, keep live configs consistent after restore, and move blocking IO off async workers. |
| **M8 · Forms, panels and i18n** | Weeks 5-9 | 28 | ~28d | Forms keep and validate input; panels surface errors; all user-facing strings are localized. |
| **M9 · Tests, tooling and refactors II** | Weeks 8-14 | 9 | ~22d | Add contract tests and CI gates, then split the remaining large modules. |

### M6 · Proxy and protocol correctness II (Weeks 1-4)

Close the remaining P1/P2 proxy, failover and protocol-transform defects.

Exit criteria:

- [ ] Codex base_url resolves from the active provider
- [ ] Chat bridge emits exactly one terminal event and unique ids
- [ ] Breaker uses a sliding window and is observable

| ID | Title | P | Bucket | Effort | Epic | Depends on |
|---|---|---|---|---|---|---|
| [CCS-101](./phase-2-tickets.md#ccs-101) | Resolve Codex base_url from the active model_provider, not the first text match | P1 | Fix | S | E5 | — |
| [CCS-102](./phase-2-tickets.md#ccs-102) | A corrupt settings.json (CCS-032 write block) makes every provider switch, hot switch and failover fail, and the only reset is a dismissible startup toast | P1 | Fix | M | E7 | — |
| [CCS-103](./phase-2-tickets.md#ccs-103) | Restoring a .db backup overwrites device-local proxy state; on the next launch stale proxy_live_backup rows are written over the live CLI configs | P1 | Fix | M | E1 | — |
| [CCS-104](./phase-2-tickets.md#ccs-104) | Do not re-send a request via the hyper-util fallback after the raw write succeeded | P2 | Fix | S | E4 | — |
| [CCS-105](./phase-2-tickets.md#ccs-105) | Classify rectifier-retry failures with categorize_proxy_error instead of a narrow match | P2 | Fix | S | E4 | — |
| [CCS-106](./phase-2-tickets.md#ccs-106) | Use cumulative message_delta input when Anthropic server tools enlarge the context | P2 | Fix | S | E4 | — |
| [CCS-107](./phase-2-tickets.md#ccs-107) | Send max_completion_tokens for GPT-5-family models in Chat transforms | P2 | Fix | S | E5 | — |
| [CCS-108](./phase-2-tickets.md#ccs-108) | Strip billing header and route non-string enums to parametersJsonSchema for Gemini | P2 | Fix | S | E5 | — |
| [CCS-109](./phase-2-tickets.md#ccs-109) | Emit exactly one terminal event and never stream deltas into a closed reasoning item | P2 | Fix | S | E5 | — |
| [CCS-110](./phase-2-tickets.md#ccs-110) | Normalize replayed tool call ids to Anthropic's id pattern in the Codex bridge | P2 | Fix | S | E5 | — |
| [CCS-111](./phase-2-tickets.md#ccs-111) | Route only real SSE responses through stream converters | P2 | Fix | S | E4 | — |
| [CCS-112](./phase-2-tickets.md#ccs-112) | Replace lifetime error-rate counters with a sliding window in one atomic breaker state | P2 | Fix | M | E4 | — |
| [CCS-113](./phase-2-tickets.md#ccs-113) | Tear down takeover per app under the switch lock and survive partial restore failures | P2 | Fix | M | E4 | — |
| [CCS-114](./phase-2-tickets.md#ccs-114) | Unify failover enablement and circuit-reset failback behind one FailoverService | P2 | Fix | M | E4 | — |
| [CCS-115](./phase-2-tickets.md#ccs-115) | Add TTLs, timeouts and 401 invalidation to Copilot model/endpoint/token caching | P2 | Fix | M | E5 | — |
| [CCS-116](./phase-2-tickets.md#ccs-116) | Parse OpenAI stream chunks leniently (function_call, refusal, reasoning variants) | P2 | Fix | M | E5 | — |
| [CCS-117](./phase-2-tickets.md#ccs-117) | Keep distinct id-less Gemini function calls that arrive in separate stream chunks | P2 | Fix | M | E5 | — |
| [CCS-118](./phase-2-tickets.md#ccs-118) | Fix Gemini thoughtSignature replay: Part-level placement, fallback and session scoping | P2 | Fix | M | E5 | — |
| [CCS-119](./phase-2-tickets.md#ccs-119) | Map Responses text.format (json_schema) to Chat response_format in the Codex bridge | P2 | Fix | M | E5 | — |
| [CCS-120](./phase-2-tickets.md#ccs-120) | Repair orphan tool outputs and unanswered tool calls before sending Chat requests | P2 | Fix | M | E5 | — |
| [CCS-121](./phase-2-tickets.md#ccs-121) | Pin unique response and tool-call ids instead of constant fallbacks in the Chat bridge | P2 | Fix | M | E5 | — |
| [CCS-122](./phase-2-tickets.md#ccs-122) | Keep the converted stream alive during inline <think> buffering and keep-alive comments | P2 | Fix | M | E5 | — |
| [CCS-123](./phase-2-tickets.md#ccs-123) | Strip bridge-owned reasoning envelopes before replaying history to native upstreams | P2 | Fix | M | E5 | — |
| [CCS-124](./phase-2-tickets.md#ccs-124) | The caller token cannot be viewed, copied or rotated, so LAN, Docker and hand-configured clients can only use the proxy by turning authentication off | P2 | Improve | M | E4 | — |
| [CCS-125](./phase-2-tickets.md#ccs-125) | Serve per-request proxy config from an in-memory snapshot instead of SQLite reads | P2 | Improve | M | E4 | — |
| [CCS-126](./phase-2-tickets.md#ccs-126) | Expose live circuit-breaker state instead of the stub command and DB-only health | P2 | Improve | M | E4 | — |
| [CCS-127](./phase-2-tickets.md#ccs-127) | Reuse upstream connections on the header-case-preserving raw transport | P2 | Improve | L | E4 | — |

### M7 · Data, sync and integration safety (Weeks 3-7)

Make sync atomic and conflict-aware, keep live configs consistent after restore, and move blocking IO off async workers.

Exit criteria:

- [ ] Conditional manifest upload with conflict reporting
- [ ] MCP specs validated before save
- [ ] No blocking file/network IO on the UI thread in command handlers

| ID | Title | P | Bucket | Effort | Epic | Depends on |
|---|---|---|---|---|---|---|
| [CCS-128](./phase-2-tickets.md#ccs-128) | Route coding-plan quota by the stored codingPlanProvider instead of re-sniffing base_url | P2 | Fix | S | E6 | — |
| [CCS-129](./phase-2-tickets.md#ccs-129) | Read macOS Keychain credentials off the async runtime with a kill-on-timeout | P2 | Fix | S | E6 | — |
| [CCS-130](./phase-2-tickets.md#ccs-130) | Make Codex catalog template lookup tolerant of bad caches and stop console flashes | P2 | Fix | S | E2 | — |
| [CCS-131](./phase-2-tickets.md#ccs-131) | Binary backup restore discards the per-install proxy caller token, so taken-over CLIs get 401 until takeover is re-run | P2 | Fix | S | E1 | — |
| [CCS-132](./phase-2-tickets.md#ccs-132) | After a sync conflict, auto-sync re-fetches the remote manifest and shows a warning toast on every later DB change | P2 | Fix | S | E1 | — |
| [CCS-133](./phase-2-tickets.md#ccs-133) | JSONC writers (OpenCode, OpenClaw, Gemini settings/MCP) use umask permissions for files that hold API keys, a gap in CCS-035 | P2 | Fix | S | E2 | — |
| [CCS-134](./phase-2-tickets.md#ccs-134) | Warn on and gate plaintext-http WebDAV/S3 endpoints, including the Synology preset | P2 | Fix | S | E6 | — |
| [CCS-135](./phase-2-tickets.md#ccs-135) | Make env deletion effective: flag Unix process env as non-deletable, broadcast on Windows | P2 | Fix | M | E6 | — |
| [CCS-136](./phase-2-tickets.md#ccs-136) | Validate and normalize MCP server specs in McpService before saving or syncing | P2 | Fix | M | E2 | — |
| [CCS-137](./phase-2-tickets.md#ccs-137) | CCS-012 remainder: auto-upload's check-then-upload is not atomic (no If-Match / conditional PUT) | P2 | Fix | M | E1 | — |
| [CCS-138](./phase-2-tickets.md#ccs-138) | CCS-061 remainder: switching Codex/Grok Build drops MCP servers that were never imported, with only a log warning | P2 | Fix | M | E2 | — |
| [CCS-139](./phase-2-tickets.md#ccs-139) | Run usage commands off the main thread and throttle dashboard refetch storms | P2 | Fix | M | E1 | — |
| [CCS-140](./phase-2-tickets.md#ccs-140) | Disclose and gate deep-link provider side effects: usage script, extra env, activation | P2 | Fix | M | E6 | — |
| [CCS-141](./phase-2-tickets.md#ccs-141) | Make skill storage migration two-phase and sync_to_app continue past failing skills | P2 | Fix | M | E2 | — |
| [CCS-142](./phase-2-tickets.md#ccs-142) | Let later reads upgrade session-usage rows (Claude in-flight snapshots, Gemini UPSERT) | P2 | Fix | M | E2 | — |
| [CCS-143](./phase-2-tickets.md#ccs-143) | Track session-usage sync by byte offset of complete lines, not line counts | P2 | Fix | M | E2 | — |
| [CCS-144](./phase-2-tickets.md#ccs-144) | Run skill file ops and session-usage sync off the UI thread with a single-flight guard | P2 | Fix | M | E2 | — |
| [CCS-145](./phase-2-tickets.md#ccs-145) | Use the active Codex model_provider and keep inline config when importing deep links | P2 | Fix | M | E1 | — |
| [CCS-146](./phase-2-tickets.md#ccs-146) | Remove providers deleted by a restore from additive-mode live files | P2 | Fix | M | E1 | — |
| [CCS-147](./phase-2-tickets.md#ccs-147) | Stage SSOT skill writes atomically and extract them from the 3,150-line skill.rs | P2 | Fix | L | E2 | — |
| [CCS-148](./phase-2-tickets.md#ccs-148) | Quote session-resume commands safely and reuse the cross-platform terminal launcher | P2 | Fix | L | E2 | — |
| [CCS-149](./phase-2-tickets.md#ccs-149) | Replace text-parsed usage error contract with structured errorKind/httpStatus fields | P2 | Improve | M | E6 | — |
| [CCS-150](./phase-2-tickets.md#ccs-150) | Enable WAL and shorten global DB lock hold time on the proxy logging path | P2 | Improve | L | E1 | — |
| [CCS-151](./phase-2-tickets.md#ccs-151) | Make sync uploads atomic via content-addressed artifacts committed by the manifest | P2 | Improve | L | E1 | — |
| [CCS-152](./phase-2-tickets.md#ccs-152) | Fix inverted transient/auth classification of Codex OAuth and Copilot quota failures | P3 | Fix | S | E6 | — |
| [CCS-153](./phase-2-tickets.md#ccs-153) | Stop fabricating 0 balance / 100% usage when vendor responses lack expected fields | P3 | Fix | S | E6 | — |
| [CCS-154](./phase-2-tickets.md#ccs-154) | Localize usage-script errors from the effective UI locale instead of a zh fallback | P3 | Fix | S | E6 | — |
| [CCS-155](./phase-2-tickets.md#ccs-155) | Clamp StreamCheckConfig server-side; remove unused batch check and write-only logs | P3 | Fix | S | E6 | — |
| [CCS-156](./phase-2-tickets.md#ccs-156) | Query StepFun international balance on api.stepfun.ai instead of the CN endpoint | P3 | Fix | S | E6 | — |
| [CCS-157](./phase-2-tickets.md#ccs-157) | Skip OpenClaw/Hermes section writes and backups when the section value is unchanged | P3 | Fix | S | E2 | — |
| [CCS-158](./phase-2-tickets.md#ccs-158) | Keep the next section's comment banner when replacing a Hermes YAML section | P3 | Fix | S | E2 | — |
| [CCS-159](./phase-2-tickets.md#ccs-159) | Unwrap Windows `cmd /c` on Claude MCP import so stored specs stay cross-platform | P3 | Fix | S | E2 | — |
| [CCS-160](./phase-2-tickets.md#ccs-160) | Route claude_plugin config.json writes through shared helpers and stop clobbering files | P3 | Fix | S | E2 | — |
| [CCS-161](./phase-2-tickets.md#ccs-161) | CCS-056 remainder: built-in prices deleted before the upgrade reappear once | P3 | Fix | S | E1 | — |
| [CCS-162](./phase-2-tickets.md#ccs-162) | webdav_sync_save_settings and s3_sync_save_settings still read-modify-write sync settings outside the settings lock | P3 | Fix | S | E1 | — |
| [CCS-163](./phase-2-tickets.md#ccs-163) | Show rollup data in single-day trends and use a DST-safe local-midnight helper | P3 | Fix | S | E1 | — |

### M8 · Forms, panels and i18n (Weeks 5-9)

Forms keep and validate input; panels surface errors; all user-facing strings are localized.

Exit criteria:

- [ ] No hard-coded Chinese strings in presets or utils
- [ ] Usage/quota widgets show load errors with retry

| ID | Title | P | Bucket | Effort | Epic | Depends on |
|---|---|---|---|---|---|---|
| [CCS-164](./phase-2-tickets.md#ccs-164) | Make tray switch/Auto clicks report failures, roll back flags and resync the menu | P2 | Fix | S | E7 | — |
| [CCS-165](./phase-2-tickets.md#ccs-165) | Run CLI version probes off async workers with timeouts; fetch only npm dist-tags | P2 | Fix | S | E7 | — |
| [CCS-166](./phase-2-tickets.md#ccs-166) | Persist 'Not set' for the OpenClaw default primary model instead of keeping the old one | P2 | Fix | S | E7 | — |
| [CCS-167](./phase-2-tickets.md#ccs-167) | Add Hermes to the session provider filter and derive options from one app registry | P2 | Fix | S | E7 | — |
| [CCS-168](./phase-2-tickets.md#ccs-168) | Run live-config sync when only the Hermes config directory changes | P2 | Fix | S | E7 | — |
| [CCS-169](./phase-2-tickets.md#ccs-169) | Handle failures of Remove-from-config and Delete in the provider confirm dialog | P2 | Fix | S | E7 | — |
| [CCS-170](./phase-2-tickets.md#ccs-170) | Localize hard-coded Chinese names in Gemini, universal and coding-plan presets | P2 | Fix | S | E3 | — |
| [CCS-171](./phase-2-tickets.md#ccs-171) | Restore direct model list when Claude Desktop model mapping is toggled back off | P2 | Fix | S | E3 | — |
| [CCS-172](./phase-2-tickets.md#ccs-172) | Reject duplicate OpenCode model IDs and option keys instead of silently overwriting | P2 | Fix | S | E3 | — |
| [CCS-173](./phase-2-tickets.md#ccs-173) | Allow saving model prices with more than 4 decimals in PricingEditModal | P2 | Fix | S | E7 | — |
| [CCS-174](./phase-2-tickets.md#ccs-174) | Show error and retry in CopilotQuotaFooter instead of hiding it on query failure | P2 | Fix | S | E7 | — |
| [CCS-175](./phase-2-tickets.md#ccs-175) | Fix AppImage autostart and deep-link handler paths; reconcile launch-on-startup | P2 | Fix | M | E7 | — |
| [CCS-176](./phase-2-tickets.md#ccs-176) | Call the latest onChange in JsonEditor/MarkdownEditor and reconfigure via compartments | P2 | Fix | M | E7 | — |
| [CCS-177](./phase-2-tickets.md#ccs-177) | Fix TS/Rust contract drift: unpersisted autoSyncConfirmed, missing update notes | P2 | Fix | M | E7 | — |
| [CCS-178](./phase-2-tickets.md#ccs-178) | CCS-019 remainder: editing the current provider during proxy takeover saves the DB row before the live backup and live write | P2 | Fix | M | E3 | — |
| [CCS-179](./phase-2-tickets.md#ccs-179) | Sync <html lang> with the UI language and unify language/locale mapping helpers | P2 | Fix | M | E3 | — |
| [CCS-180](./phase-2-tickets.md#ccs-180) | Route universal-provider sync and delete through ProviderService current-provider rules | P2 | Fix | M | E3 | — |
| [CCS-181](./phase-2-tickets.md#ccs-181) | Preserve unknown or unparseable provider meta instead of defaulting and re-saving it | P2 | Fix | M | E3 | — |
| [CCS-182](./phase-2-tickets.md#ccs-182) | Keep Add Provider form state across tab switches and confirm before discarding edits | P2 | Fix | M | E3 | — |
| [CCS-183](./phase-2-tickets.md#ccs-183) | Expose Grok Build failover settings and derive proxy app lists from one registry | P2 | Fix | M | E7 | — |
| [CCS-184](./phase-2-tickets.md#ccs-184) | Keep AboutSection install/update locks alive across remounts to block concurrent runs | P2 | Fix | M | E7 | — |
| [CCS-185](./phase-2-tickets.md#ccs-185) | Move blocking commands off the UI thread and periodic sync loops off async workers | P2 | Fix | L | E7 | — |
| [CCS-186](./phase-2-tickets.md#ccs-186) | Block deep-link import when config merge fails instead of offering a doomed Import | P3 | Fix | S | E7 | — |
| [CCS-187](./phase-2-tickets.md#ccs-187) | Silence cancelled-export toast and stop reusing selectFileFailed for unrelated errors | P3 | Fix | S | E7 | — |
| [CCS-188](./phase-2-tickets.md#ccs-188) | Startup sweep deletes any 24-hour-old claude_*.json in the shared system temp dir | P3 | Fix | S | E7 | — |
| [CCS-189](./phase-2-tickets.md#ccs-189) | Each reload of a corrupt settings.json writes another .corrupt-<ts> copy | P3 | Fix | S | E7 | — |
| [CCS-190](./phase-2-tickets.md#ccs-190) | Provider launcher script interpolates paths into double-quoted trap and echo lines instead of single-quoting them | P3 | Fix | S | E7 | — |
| [CCS-191](./phase-2-tickets.md#ccs-191) | Keep credentials out of Gemini/OpenCode/OpenClaw common-config snippets | P3 | Fix | S | E3 | — |

### M9 · Tests, tooling and refactors II (Weeks 8-14)

Add contract tests and CI gates, then split the remaining large modules.

Exit criteria:

- [ ] cargo-deny/machete and stream conformance checks in CI
- [ ] forward() and skill.rs split into stages/modules

| ID | Title | P | Bucket | Effort | Epic | Depends on |
|---|---|---|---|---|---|---|
| [CCS-192](./phase-2-tickets.md#ccs-192) | Align @tauri-apps npm packages with Tauri crates before CLI mismatch check fails builds | P2 | Fix | S | E8 | — |
| [CCS-193](./phase-2-tickets.md#ccs-193) | Test that rollup_and_prune preserves every dashboard aggregate across the cutoff | P2 | Improve | M | E1 | — |
| [CCS-194](./phase-2-tickets.md#ccs-194) | Add unit tests for config-transforming form hooks and an extracted submit/meta builder | P2 | Improve | M | E3 | — |
| [CCS-195](./phase-2-tickets.md#ccs-195) | Add a Responses stream conformance checker and history-store eviction tests | P2 | Improve | M | E5 | — |
| [CCS-196](./phase-2-tickets.md#ccs-196) | Add protocol-contract validators to all Responses/Anthropic stream converter tests | P2 | Improve | M | E5 | — |
| [CCS-197](./phase-2-tickets.md#ccs-197) | Return structured key-based command errors and resolve backend locale in one place | P2 | Refactor | L | E9 | — |
| [CCS-198](./phase-2-tickets.md#ccs-198) | Split UsageScriptModal into a template registry and drop stale credentials on switch | P2 | Refactor | L | E9 | — |
| [CCS-199](./phase-2-tickets.md#ccs-199) | Introduce a single vendor registry and stable preset ids shared by all 7 preset catalogs | P2 | Refactor | L | E9 | — |
| [CCS-200](./phase-2-tickets.md#ccs-200) | Split forward() into stages and a table-driven header policy that strips identity headers | P2 | Refactor | L | E9 | — |

## Epics

| Epic | Goal | Tickets | Fix / Refactor / Improve |
|---|---|---|---|
| **E1 · Backup, sync and persistence integrity** | Sync is atomic and conflict-aware, restores leave live configs consistent, and analytics queries stay cheap. | 13 | 10 / 0 / 3 |
| **E2 · Live config, MCP, skills and sessions** | Every writer validates before saving, serializes per file, and never blocks the UI thread. | 14 | 14 / 0 / 0 |
| **E3 · Provider domain, forms and presets** | Provider writes share one lock and one set of rules; forms keep input and reject invalid data. | 10 | 9 / 0 / 1 |
| **E4 · Proxy runtime and failover** | Breaker state is windowed and visible, per-request work avoids SQLite, and takeover teardown is consistent. | 11 | 7 / 0 / 4 |
| **E5 · Protocol transforms** | Chat/Responses/Anthropic/Gemini bridges keep ids, tool calls, reasoning and terminal events correct. | 16 | 14 / 0 / 2 |
| **E6 · Security and integrations** | Deep-link side effects are disclosed, plaintext endpoints are gated, and quota integrations report honestly. | 11 | 10 / 0 / 1 |
| **E7 · App shell and UI reliability** | Commands are off the UI thread, errors are structured and localized, panels show failures instead of defaults. | 20 | 20 / 0 / 0 |
| **E8 · Quality and release guardrails** | Dependency, lint and contract checks run in CI. | 1 | 1 / 0 / 0 |
| **E9 · Architecture refactors** | Split the remaining monoliths (forward(), skill.rs, provider/mod.rs, sync section) behind tests. | 4 | 0 / 4 / 0 |

## Baseline signals (measured at the start of the phase)

- cargo test: 15 binaries green, lib 2,402 passed
- vitest: 3,852 passed
- eslint: 0 errors, 13 warnings

## Success metrics

| Metric | Today | Target at end of phase |
|---|---|---|
| Open verified P1/P2 candidates | 82 | 0 |
| Largest Rust function | forward() ~1,140 lines | < 300 lines |
| skill.rs | 3,724 lines | < 1,500 lines |

## Risks and mitigations

| Risk | Mitigation |
|---|---|
| Converter changes regress clients that relied on old quirks. | Stream conformance checker (CCS ticket in M9) and fixture tests for each bridge. |
| Conditional WebDAV uploads fail on servers without ETag support. | Fallback to unconditional PUT once, remembered per session. |
| Moving commands to spawn_blocking changes ordering assumptions. | Keep per-file locks; test concurrent invocations. |

## Backlog (verified, not scheduled this phase)

| Candidate | Title | P | Bucket | Effort |
|---|---|---|---|---|
| `provider-domain#13` | Return typed switch warnings and localize usage-query errors for ja/zh-TW users | P3 | Fix | S |
| `provider-domain#14` | Bound speed-test wall time to one timeout and return typed model-fetch errors | P3 | Fix | S |
| `provider-domain#4` | Detect Gemini Google-OAuth mode from category/partner key instead of the display name | P3 | Fix | S |
| `provider-forms-apps-list#12` | Replace direct crypto.randomUUID() calls with the generateUUID() fallback helper | P3 | Fix | S |
| `provider-forms-apps-list#14` | Localize util error strings, Grok Build required-fields toast and universal preset names | P3 | Fix | S |
| `provider-forms-core#12` | Prevent duplicate or orphaned device-code login polls in useManagedAuth | P3 | Fix | S |
| `provider-forms-core#13` | Respect an explicit commonConfigEnabled=false when editing instead of re-inferring it | P3 | Fix | S |
| `provider-forms-core#8` | Discard stale model-fetch responses in Claude/Gemini forms via a shared useModelFetch | P3 | Fix | S |
| `proxy-resilience#11` | Derive session ids once per protocol and reuse them for Copilot headers and cache keys | P3 | Fix | S |
| `proxy-resilience#12` | Skip redundant failover hot-switches and count failovers per switch, not per request | P3 | Fix | S |
| `proxy-resilience#5` | Keep Bedrock thinking optimizer within API limits and avoid the 32k/64k rectifier cascade | P3 | Fix | S |
| `proxy-resilience#6` | Stop billing Gemini toolUsePromptTokenCount as output tokens | P3 | Fix | S |
| `proxy-service#13` | Fix Claude live-token sync skipping a real key when an earlier token key is empty | P3 | Fix | S |
| `proxy-service#14` | Reject global outbound proxy URLs that point back at CC Switch's own listener | P3 | Fix | S |
| `quality-infra#12` | Keep crash-log backtraces symbolized: stop stripping symbols or archive release symbols | P3 | Fix | S |
| `settings-proxy-usage-ui#5` | Enforce documented numeric ranges in connectivity-check and auto-failover settings | P3 | Fix | S |
| `skills-prompts-sessions#13` | Derive Gemini session titles from array-shaped user message content | P3 | Fix | S |
| `skills-prompts-sessions#14` | Stop skills.sh search from discarding GitHub repos whose names contain a dot | P3 | Fix | S |
| `transforms-responses-anthropic#13` | Honor disable_parallel_tool_use and map content_filter to refusal for Responses | P3 | Fix | S |
| `transforms-responses-anthropic#3` | Close unsigned Anthropic thinking as a summary-only reasoning item, not a dangling one | P3 | Fix | S |
| `transforms-responses-anthropic#6` | Emit message text from done events when a Responses stream sent no text deltas | P3 | Fix | S |
| `new#18` | CCS-044 remainder: Grok Build usage rows already over-billed for cached input are never re-priced | P3 | Fix | M |
| `live-config-apps-mcp#8` | Serialize MCP live-config read-modify-write per target file to prevent lost updates | P3 | Fix | M |
| `live-config-codex-gemini-grok#6` | Handle inline-table model_providers entries in Codex TOML field helpers | P3 | Fix | M |
| `provider-domain#6` | Hold the per-app switch lock for every live-config write, not only switch() | P3 | Fix | M |
| `provider-forms-apps-list#5` | Stop universal providers saving empty model overrides; align edit preview with backend and await save | P3 | Fix | M |
| `provider-forms-apps-list#8` | Recognise commented, spaced and quoted TOML headers in Codex config setters | P3 | Fix | M |
| `provider-forms-apps-list#9` | Validate Hermes/OpenClaw model IDs and key expanded rows by stable id | P3 | Fix | M |
| `proxy-service#11` | Back up Gemini .env verbatim so takeover restore keeps comments and export lines | P3 | Fix | M |
| `proxy-service#12` | Serialize proxy start/stop and surface startup re-takeover failures | P3 | Fix | M |
| `settings-proxy-usage-ui#11` | Render load errors in usage widgets and settings panels instead of empty or default data | P3 | Fix | M |
| `skills-prompts-sessions#12` | Batch skill updates per repo and keep update backups from evicting uninstall backups | P3 | Fix | M |
| `transforms-responses-anthropic#7` | Replace the Anthropic SSE aggregator with the stream state machine to fix drift | P3 | Fix | M |
| `new#11` | launch_terminal_running (Hermes dashboard) still writes a predictable 0755 script to shared /tmp, missed by CCS-024's hardening | P3 | Improve | S |
| `new#20` | CCS-030 remainder: the config-dir getter returns only the configured path, not {configured, effective, exists} | P3 | Improve | S |
| `new#21` | Codex history migration status is in-memory only, so 'incomplete' warnings are lost across restarts | P3 | Improve | S |
| `new#23` | CCS-071 remainder: FullScreenPanel has no focus trap | P3 | Improve | S |
| `new#5` | access_guard reads the caller token from SQLite on every request, and token creation is a non-atomic get-then-set | P3 | Improve | S |
| `x#13` | Add a network-mocked test for GitHub skill install | P3 | Improve | S |
| `x#7` | Disable Claude Desktop in the UI on platforms where it is unsupported | P3 | Improve | S |
| `app-shell-commands#14` | Preserve the previous session log and apply a safe log level before setup runs | P3 | Improve | S |
| `frontend-shell-data#14` | Gate provider-health polling and isolate usage-script query keys | P3 | Improve | S |
| `live-config-codex-gemini-grok#10` | Discover Codex state_N.sqlite instead of hardcoding state_5 for migration and titles | P3 | Improve | S |
| `persistence-analytics#13` | Drop unused proxy_request_logs indexes and run PRAGMA optimize in maintenance | P3 | Improve | S |
| `presets-i18n-icons#14` | Lazy-load inactive locales and preset catalogs; downscale oversized raster icons | P3 | Improve | S |
| `provider-domain#9` | Remove the N+1 endpoint query in get_all_providers and its per-request proxy use | P3 | Improve | S |
| `provider-forms-apps-list#10` | Poll provider health only for cards that display it | P3 | Improve | S |
| `security#14` | Tighten CSP connect-src/img-src and disable the unused asset protocol | P3 | Improve | S |
| `sync-backup-deeplink#13` | Reject or implement deep-link params that are shown but ignored (configUrl, directory) | P3 | Improve | S |
| `transforms-responses-anthropic#12` | Remove per-delta full-string clone of thinking text in the Codex Anthropic stream | P3 | Improve | S |
| `new#17` | CCS-023 remainder: Gemini ?key= callers are not recognised and there is no Origin allowlist | P3 | Improve | M |
| `app-shell-commands#10` | Cut redundant provider loads in tray rebuilds and per-request current-provider checks | P3 | Improve | M |
| `feature-panels-ui#10` | Give icon-only controls accessible names/state and reveal row actions on keyboard focus | P3 | Improve | M |
| `feature-panels-ui#11` | Virtualize the session list and memoize rows in SessionManagerPage | P3 | Improve | M |
| `live-config-apps-mcp#10` | Add DB-to-live-to-import round-trip tests for every MCP target via McpService | P3 | Improve | M |
| `live-config-codex-gemini-grok#11` | Stage Codex auth.json, config.toml and catalog writes as one unit with full rollback | P3 | Improve | M |
| `live-config-codex-gemini-grok#12` | Bound Codex migration backups: retention, compact ledger and a non-restarting DB copy | P3 | Improve | M |
| `presets-i18n-icons#10` | Test locale coverage against real locale files and prune ~260 unused translation keys | P3 | Improve | M |
| `provider-forms-apps-list#13` | Add unit tests for JSON provider-config utils and warn on common-config key conflicts | P3 | Improve | M |
| `proxy-resilience#13` | Price 1-hour cache writes and >200K long-context requests correctly | P3 | Improve | M |
| `proxy-resilience#8` | Add state-machine tests for circuit breaker, failover switch manager and switch lock | P3 | Improve | M |
| `quality-infra#10` | Add cargo-deny and cargo-machete gates and prune unused or duplicated Rust dependencies | P3 | Improve | M |
| `settings-proxy-usage-ui#14` | Add characterization tests for S3 sync, SubscriptionQuotaView and ProxyPanel listen validation before refactoring | P3 | Improve | M |
| `skills-prompts-sessions#10` | Cache session-scan metadata by path+mtime+size and bound the Claude directory walk | P3 | Improve | M |
| `sync-backup-deeplink#12` | Stop copying the whole database into memory under the global lock on every sync export | P3 | Improve | M |
| `transforms-codex-chat#14` | Stop hoisting mid-conversation developer messages to the head for every provider | P3 | Improve | M |
| `transforms-responses-anthropic#10` | Make Codex OAuth endpoints injectable and test refresh, rotation and single-flight | P3 | Improve | M |
| `transforms-responses-anthropic#14` | Add opt-in stateless reasoning replay (store:false + encrypted content) for Responses | P3 | Improve | M |
| `new#12` | Additive-mode checks are still computed per component and disagree (ProviderCard vs ProviderActions vs APP_CAPABILITIES) | P3 | Refactor | S |
| `feature-panels-ui#14` | Delete unreferenced panels and icons and the unreachable 'agents' view | P3 | Refactor | S |
| `persistence-analytics#14` | Remove dead provider spend-limit path, unused provider columns and deprecated DAOs | P3 | Refactor | S |
| `provider-domain#8` | Cover the real post-import sync path in tests and retire the test-only ConfigService | P3 | Refactor | S |
| `provider-forms-core#14` | Remove dead form code and replace 7 dark-mode MutationObserver copies with useDarkMode | P3 | Refactor | S |
| `frontend-shell-data#12` | Merge the duplicate proxy hook layers and delete unused data-layer exports | P3 | Refactor | M |
| `presets-i18n-icons#11` | Generate Claude Desktop presets from Claude Code presets instead of a hand-made copy | P3 | Refactor | M |
| `presets-i18n-icons#12` | Fix cross-catalog model metadata drift and share specs for vendor-official models | P3 | Refactor | M |
| `presets-i18n-icons#13` | Replace broken icon scripts with an ESM generator and fix icon search metadata gaps | P3 | Refactor | M |
| `provider-domain#12` | Split provider/mod.rs into common_config, universal and validation modules | P3 | Refactor | M |
| `proxy-pipeline#14` | Consolidate duplicated handler prologues and delete unreachable proxy code | P3 | Refactor | M |
| `settings-proxy-usage-ui#12` | Extract shared quota-footer primitives used by UsageFooter and SubscriptionQuotaView | P3 | Refactor | M |
| `transforms-anthropic-gemini-copilot#14` | Replace api_format strings and duplicated Copilot detection with typed helpers | P3 | Refactor | M |
| `transforms-codex-chat#11` | Share one Chat chunk normalizer and SSE frame reader across converter and aggregator | P3 | Refactor | M |
| `new#22` | Tighten ESLint: no-explicit-any is off and exhaustive-deps is only a warning | P3 | Refactor | L |
| `app-shell-commands#13` | Break up commands/misc.rs and consolidate the three terminal launchers | P3 | Refactor | L |
| `feature-panels-ui#13` | Split SessionManagerPage into hooks and subcomponents; fix its timer and delete rejection | P3 | Refactor | L |
| `integrations-quota#8` | Extract one vendor HTTP fetch helper and a vendor table for quota/balance/subscription | P3 | Refactor | L |
| `live-config-codex-gemini-grok#13` | Split codex_config.rs into auth, catalog, CLI discovery, routing and TOML-edit submodules | P3 | Refactor | L |
| `persistence-analytics#11` | Extract a shared UsageScope query builder and split usage_stats.rs by concern | P3 | Refactor | L |
| `provider-forms-apps-list#11` | Extract a shared model-list editor and fetch-models hook for per-app provider forms | P3 | Refactor | L |
| `provider-forms-core#11` | Unify the three common-config hooks and modals behind one format-adapter implementation | P3 | Refactor | L |
| `proxy-service#9` | Replace per-app match arms in ProxyService with a LiveTakeoverAdapter trait | P3 | Refactor | L |
| `settings-proxy-usage-ui#9` | Split WebdavSyncSection into one shared sync-backend hook plus per-backend field forms | P3 | Refactor | L |
| `sync-backup-deeplink#11` | Unify WebDAV and S3 sync behind one engine, transport trait and lock, with E2E tests | P3 | Refactor | L |
| `transforms-codex-chat#12` | Extract a protocol-neutral Responses emitter shared by the Chat and Anthropic bridges | P3 | Refactor | L |
| `transforms-responses-anthropic#2` | Split the 1,244-line Responses→Anthropic stream fn into a state struct + SSE builders | P3 | Refactor | L |
| `provider-domain#10` | Consolidate duplicated per-app live-config dispatch, then evaluate a LiveAdapter trait | P3 | Refactor | XL |

## How this plan was produced

- 7 verifier agents re-read every leftover phase-1 candidate at HEAD and marked it valid, partial, fixed or obsolete, refreshing file:line references.
- 1 reviewer read the phase-1 diff for new defects in high-risk code.
- Phase-1 partial remainders and implementation follow-ups were turned into tickets (deduplicated against the review findings).
- Selection: all P0-P2, then P3 fixes before improvements before refactors, small effort first.
