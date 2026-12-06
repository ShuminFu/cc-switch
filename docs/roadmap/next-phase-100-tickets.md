# CC Switch — next development phase plan (100 tickets)

This document is the cross-reviewed plan for the next development phase. It was produced by a multi-agent process and every ticket below was implemented on this branch (see the Status column).

## How the plan was built

1. **Discovery** — 10 analyst agents each read one subsystem in depth and proposed 197 evidence-backed candidate tickets (every bug/perf/refactor claim cites `path:line`).
2. **Cross-review** — for every area, two independent reviewers re-checked each candidate: an *evidence lens* (tries to refute the claim against the code) and a *design & value lens* (checks the fix is correct, minimal, backward compatible and testable in Linux CI). A reconciler resolved disagreements by re-reading the code. Result: 190 accepted, 12 rejected (reviewers also filed 5 new tickets they found while verifying).
3. **Selection** — a 3-member panel (user-impact, engineering-health and delivery-risk lenses) each picked 100; a chair merged the votes, resolved 8 duplicates into owner tickets (with scope amendments) and enforced dependency closure.
4. **Implementation** — tickets were grouped into 43 batches by file affinity and dependency chains and fanned out over 7 parallel lanes; each batch was implemented by one agent in an isolated git worktree and then adversarially reviewed (and fixed) by a second agent before integration.

## Portfolio

| Type | Count |
|---|---|
| fix | 61 |
| perf | 9 |
| security | 9 |
| refactor | 7 |
| test | 7 |
| feature | 6 |
| dx | 1 |

| Priority | Count |
|---|---|
| P0 | 1 |
| P1 | 54 |
| P2 | 41 |
| P3 | 4 |

| Area | Count |
|---|---|
| PXC — Proxy core | 9 |
| PXT — Proxy protocol transforms & streaming | 13 |
| SVP — Proxy service & provider service | 11 |
| DB — Database & usage statistics | 11 |
| CFG — Client config writers, MCP & prompts | 12 |
| APP — App shell, commands, deep links, sessions | 8 |
| SYN — Skills, cloud sync & auxiliary services | 9 |
| FEP — Frontend: provider management | 9 |
| FEA — Frontend: app shell & feature pages | 9 |
| QA — Tooling, CI, i18n hygiene & build | 9 |

## Ticket index

| ID | Type | Pri | Effort | Title | Batch | Status |
|---|---|---|---|---|---|---|
| [PXC-01](#pxc-01) | fix | P1 | S | Apply the streaming first-byte timeout to the response-header wait on the hyper (native Claude) upstream path | B08 | planned |
| [PXC-02](#pxc-02) | fix | P1 | M | Never fall back to hyper-util after the raw request bytes were already written upstream (prevents duplicate POSTs) | B09 | planned |
| [PXC-05](#pxc-05) | fix | P1 | S | Fix mask_url panic on non-ASCII proxy URLs and stop it from logging proxy credentials | B27 | planned |
| [PXC-06](#pxc-06) | fix | P1 | M | Stop thinking-rectifier text matches from turning 5xx/429/401 upstream errors into non-retryable client errors | B07 | planned |
| [PXC-07](#pxc-07) | fix | P2 | S | Record Codex usage from response.incomplete / response.failed terminal events | B09 | planned |
| [PXC-10](#pxc-10) | refactor | P2 | M | Deduplicate attempt success/failure bookkeeping in forward_with_retry_inner and remove dead retry flags | B07 | planned |
| [PXC-11](#pxc-11) | refactor | P2 | M | Extract RequestForwarder::forward's upstream header construction into a pure, unit-tested function | B08 | planned |
| [PXC-17](#pxc-17) | test | P2 | M | Add loopback end-to-end tests for RequestForwarder failover, non-retryable errors and breaker accounting | B07 | planned |
| [PXC-18](#pxc-18) | fix | P2 | M | Bound upstream error-body reads (timeout + size cap), keep non-UTF-8 error bodies, and truncate error text in status/logs | B08 | planned |
| [PXT-R1](#pxt-r1) | fix | P1 | S | Ignore null/empty `error` placeholders in the Chat→Responses stream converter and share one placeholder-tolerant Chat SSE error detector | B01 | planned |
| [PXT-R2](#pxt-r2) | fix | P2 | S | Handle message-shaped (fake-stream) chunks in the Chat→Responses stream converter instead of completing with empty output | B01 | planned |
| [PXT-01](#pxt-01) | fix | P1 | M | Surface mid-stream upstream errors and finalize [DONE]-without-finish_reason in the Chat→Anthropic stream converter | B02 | planned |
| [PXT-02](#pxt-02) | fix | P1 | M | Decode OpenAI Chat stream chunks tolerantly (missing index/delta, message-shaped chunks, reasoning variants, null usage) in the Chat→Anthropic bridge | B02 | planned |
| [PXT-03](#pxt-03) | fix | P1 | S | Make the Copilot infinite-whitespace guard actually terminate the stream and stop false positives inside JSON strings | B02 | planned |
| [PXT-05](#pxt-05) | fix | P1 | M | Convert multimodal tool_result, URL images and document blocks correctly in the Anthropic→OpenAI Chat request transform | B03 | planned |
| [PXT-06](#pxt-06) | fix | P2 | M | Flatten array-valued function_call_output into Chat tool text and forward its images as a user message (Codex→Chat) | B05 | planned |
| [PXT-07](#pxt-07) | fix | P1 | M | Fail closed in the Gemini→Anthropic stream: error events, truncation detection, usage-only chunks and one shared finishReason mapper | B04 | planned |
| [PXT-08](#pxt-08) | fix | P2 | S | Forward images, documents and is_error from Anthropic tool_result to Gemini as inlineData parts and an error response | B04 | planned |
| [PXT-10](#pxt-10) | test | P2 | M | Add a cross-converter streaming conformance test harness (protocol invariants and rechunking invariance) | B06 | planned |
| [PXT-11](#pxt-11) | perf | P2 | S | Remove quadratic copying of thinking text in the Anthropic→Responses stream converter | B05 | planned |
| [PXT-13](#pxt-13) | fix | P2 | M | Stream inline <think> reasoning incrementally in the Chat→Responses converter instead of buffering until </think> | B01 | planned |
| [PXT-19](#pxt-19) | refactor | P3 | S | Remove the dead providers/models module and unused ProviderType helpers, and deduplicate Claude provider-type detection | B06 | planned |
| [SVP-R1](#svp-r1) | fix | P1 | S | Stop app exit (and ephemeral-port start) from overwriting Codex/Gemini/Grok per-app retry and timeout settings with Claude's values | B10 | planned |
| [SVP-01](#svp-01) | fix | P1 | M | Roll back current-provider pointers when a normal switch (or add) fails to write live config, so the next switch cannot backfill the wrong provider | B13 | planned |
| [SVP-02](#svp-02) | fix | P1 | M | Release proxy takeover per app atomically: restore + delete backup under the app's switch lock, and fall back to SSOT when a backup is unparsable | B10 | planned |
| [SVP-04](#svp-04) | fix | P1 | M | Route update_global_proxy_config through ProxyService so the logging toggle applies to the running proxy and the UI cannot overwrite runtime-owned proxy_enabled | B11 | planned |
| [SVP-05](#svp-05) | fix | P1 | M | Stop per-app proxy config saves and the failover toggle from clobbering takeover/failover flags with stale values | B11 | planned |
| [SVP-06](#svp-06) | fix | P1 | M | Serialize ProviderService::update and the sync-to-live paths with the per-app switch lock and dedupe the takeover-ownership check | B12 | planned |
| [SVP-07](#svp-07) | fix | P1 | M | Refresh Gemini (hot switch + edit) and Grok Build (edit) takeover live config so the client uses the selected provider's model | B12 | planned |
| [SVP-08](#svp-08) | fix | P2 | M | Universal provider sync/delete: refresh live config for in-use child providers and refuse deleting a child that is current | B13 | planned |
| [SVP-13](#svp-13) | perf | P1 | S | Stop loading every provider (plus N+1 endpoint queries) to validate the current provider id on each proxied request | B13 | planned |
| [SVP-19](#svp-19) | feature | P2 | M | Implement get_circuit_breaker_stats and show live breaker state in the provider health badge tooltip | B14 | planned |
| [SVP-20](#svp-20) | test | P2 | M | Add takeover lifecycle round-trip tests for Claude, Gemini and Grok Build plus disable_takeover_for_app_sync | B14 | planned |
| [DB-01](#db-01) | fix | P1 | S | Fix hourly usage trend overwriting the last bucket when a log lands exactly on the range end | B17 | planned |
| [DB-02](#db-02) | fix | P1 | S | Make cost backfill honour Grok Build's cache-inclusive input semantics and centralise the cache-inclusive app list | B17 | planned |
| [DB-03](#db-03) | fix | P1 | M | Keep device-local session-sync cursors and concurrently written logs when applying a WebDAV/S3 snapshot | B16 | planned |
| [DB-04](#db-04) | fix | P0 | M | Stage and validate a backup before restoring it (restoring the oldest backup currently wipes the database) | B15 | planned |
| [DB-05](#db-05) | security | P2 | M | Sandbox execution of imported/synced SQL dumps (deny ATTACH, VACUUM INTO, triggers and unlisted PRAGMAs) | B16 | planned |
| [DB-06](#db-06) | fix | P1 | M | Never advance session-log cursors past a partially written trailing JSONL line (Claude & Codex) | B18 | planned |
| [DB-08](#db-08) | fix | P2 | M | Update existing session rows when a later transcript snapshot carries more tokens (Claude cross-sync splits, Gemini dead UPSERT) | B18 | planned |
| [DB-09](#db-09) | perf | P1 | M | Run usage-dashboard and session-sync commands on the blocking pool instead of the UI thread | B18 | planned |
| [DB-10](#db-10) | fix | P2 | S | Stop re-seeding built-in model prices that the user deleted | B17 | planned |
| [DB-13](#db-13) | feature | P2 | M | Add a 'detailed request log retention' setting instead of the hard-coded 30 days | B19 | planned |
| [DB-16](#db-16) | fix | P2 | S | Exempt user-renamed DB backups from auto-retention and cover backup management with tests | B15 | planned |
| [CFG-R1](#cfg-r1) | security | P1 | S | Restrict ~/.cc-switch data directory and cc-switch.db to owner-only permissions on unix | B20 | planned |
| [CFG-01](#cfg-01) | security | P1 | M | Harden config::atomic_write: private perms from creation, fsync, temp cleanup, symlink-preserving rename | B20 | planned |
| [CFG-02](#cfg-02) | fix | P1 | M | settings.json: atomic 0600 writes, per-field lenient load and quarantine instead of silent reset to defaults | B21 | planned |
| [CFG-03](#cfg-03) | fix | P1 | M | Fix settings lost updates: lock across read-merge-save and keep backend-owned fields out of frontend saves | B21 | planned |
| [CFG-04](#cfg-04) | fix | P1 | S | Gemini MCP sync overwrites user timeout and injects 60000ms into every server | B24 | planned |
| [CFG-07](#cfg-07) | fix | P1 | M | Codex/Grok MCP TOML import/export correctness (url-only servers, unknown type aborts import, duplicated headers, swallowed parse errors) | B25 | planned |
| [CFG-08](#cfg-08) | fix | P2 | M | OpenCode MCP sync: merge-on-write to preserve user-owned enabled/timeout/oauth (mirror Hermes) | B24 | planned |
| [CFG-10](#cfg-10) | refactor | P2 | M | Remove the dead legacy MCP command surface (9 Tauri commands, claude_mcp single-file APIs, frontend stubs, MSW handlers) | B25 | planned |
| [CFG-12](#cfg-12) | fix | P1 | M | Prompts: never clear CLAUDE.md/AGENTS.md when saving a non-enabled prompt; backfill live edits before disabling; single enabled prompt in upsert | B26 | planned |
| [CFG-13](#cfg-13) | fix | P1 | S | Never replace unparseable user JSON with {}: Gemini settings.json selectedType and Claude plugin config.json | B22 | planned |
| [CFG-14](#cfg-14) | security | P1 | L | Env-conflict deletion: strict assignment parsing, line-targeted removal, rc-file allowlist, atomic writes, safe restore | B23 | planned |
| [CFG-19](#cfg-19) | fix | P2 | S | Gemini .env parser/serializer: dotenv compatibility (export prefix, quotes, inline comments) and safe quoting on write | B22 | planned |
| [APP-01](#app-01) | perf | P1 | M | Move CLI version probes off the async runtime and bound them with a timeout | B27 | planned |
| [APP-02](#app-02) | security | P1 | M | Stop leaking provider API keys via world-readable, never-deleted temp files when opening a provider terminal | B27 | planned |
| [APP-05](#app-05) | perf | P1 | S | Run startup/periodic backup, maintenance and session-usage sync on the blocking pool instead of tokio workers | B29 | planned |
| [APP-06](#app-06) | security | P1 | M | Enforce execution limits in the usage-script QuickJS sandbox (deadline, memory, response size; run off the async runtime) | B28 | planned |
| [APP-07](#app-07) | test | P2 | M | Add end-to-end tests for execute_usage_script against a loopback HTTP server | B28 | planned |
| [APP-08](#app-08) | security | P1 | S | Never write raw deep-link URLs (which carry API keys) to the log file; apply the persisted log level before startup imports | B29 | planned |
| [APP-09](#app-09) | fix | P1 | M | Deliver deep links that cold-start the app (pending-request buffer + get_current + frontend pull) | B29 | planned |
| [APP-13](#app-13) | fix | P1 | S | Fix session head/tail reader dropping the tail when the 16 KB window starts mid-UTF-8 character or the last line is longer than 16 KB | B30 | planned |
| [SYN-02](#syn-02) | fix | P2 | M | Make skill install/update/ZIP-install replacement atomic and stop leaking temp download directories | B33 | planned |
| [SYN-04](#syn-04) | fix | P2 | S | sync_to_app: keep other tools' skill symlinks in Unified mode and continue past a broken skill | B33 | planned |
| [SYN-05](#syn-05) | fix | P1 | M | Preserve unmanaged skill folders when applying a WebDAV/S3 snapshot | B32 | planned |
| [SYN-06](#syn-06) | fix | P2 | M | Name symlinked entries by their own path in skills.zip and skip dangling links (fixes sync upload failures) | B32 | planned |
| [SYN-07](#syn-07) | feature | P1 | M | Auto-sync: refuse to overwrite a remote snapshot written by another device since the last sync | B31 | planned |
| [SYN-08](#syn-08) | refactor | P3 | M | Merge the duplicated WebDAV/S3 auto-sync workers into one generic module and share a single sync lock | B31 | planned |
| [SYN-10](#syn-10) | security | P2 | S | WebDAV: only reuse the stored password when the server origin and username are unchanged | B31 | planned |
| [SYN-18](#syn-18) | perf | P2 | S | Run blocking skill commands off the UI thread (with a skill-filesystem lock) | B33 | planned |
| [SYN-19](#syn-19) | fix | P2 | S | Show localized messages for structured skill errors in ZIP install / update toasts | B33 | planned |
| [FEP-01](#fep-01) | fix | P1 | S | Persist preset partner metadata (isPartner / partnerPromotionKey) for every new provider, not only when custom endpoints were added | B35 | planned |
| [FEP-02](#fep-02) | fix | P1 | M | Block Codex/Gemini saves when auth/config editors contain invalid JSON instead of silently saving the stale initial settingsConfig | B36 | planned |
| [FEP-03](#fep-03) | fix | P1 | S | Apply Hermes provider-key renames in EditProviderDialog (currently silently dropped) | B37 | planned |
| [FEP-04](#fep-04) | fix | P1 | M | Subscribe ProviderForm to settingsConfig with useWatch so field hooks stop overwriting JSON-editor edits with a stale snapshot | B36 | planned |
| [FEP-05](#fep-05) | fix | P2 | M | Make EditProviderDialog's live-config load total and mount ProviderForm only after it settles | B37 | planned |
| [FEP-08](#fep-08) | fix | P2 | M | Localize provider validation messages (zod schema, validateJsonConfig, Codex auth validation) | B36 | planned |
| [FEP-12](#fep-12) | test | P1 | M | Add a ProviderForm submit characterization test harness covering all six apps | B35 | planned |
| [FEP-15](#fep-15) | fix | P2 | S | Fix ProviderList search: clear filter on close, disable drag-reorder while filtered, match endpoint URLs | B37 | planned |
| [FEP-17](#fep-17) | fix | P2 | M | Fix universal provider form: drop empty model overrides (FE+BE), make preview mirror backend conversion, dedupe build logic, handle sync failure after save | B37 | planned |
| [FEA-01](#fea-01) | fix | P1 | S | Handle failures in the provider remove/delete confirm flow so the dialog closes and the user sees an error | B38 | planned |
| [FEA-02](#fea-02) | fix | P1 | M | Stop masking provider-list load failures as an empty list; show an error state with retry | B38 | planned |
| [FEA-03](#fea-03) | fix | P1 | S | Prevent WorkspaceFileEditor from saving stale or empty content after a failed or racing file load | B38 | planned |
| [FEA-04](#fea-04) | fix | P1 | S | Listen for the tray's proxy-flags-changed event so proxy/failover toggles in the UI stay in sync | B38 | planned |
| [FEA-09](#fea-09) | perf | P1 | S | Only poll provider health when the proxy is running and the provider is in the failover queue | B14 | planned |
| [FEA-13](#fea-13) | fix | P1 | M | Restore i18n key parity (30 missing zh-TW keys, 10 keys missing everywhere) and add a locale parity test | B34 | planned |
| [FEA-17](#fea-17) | feature | P2 | M | Open request details from the usage log table (wire up the unused RequestDetailPanel) | B40 | planned |
| [FEA-18](#fea-18) | feature | P3 | M | Export filtered request logs to CSV via a native save dialog | B40 | planned |
| [FEA-19](#fea-19) | feature | P3 | S | Add keyboard shortcuts for switching apps and adding a provider, extracted into a testable hook | B41 | planned |
| [QA-01](#qa-01) | fix | P1 | S | Grant process:allow-exit so the DB-upgrade 'Quit' button works, and add a Tauri capability guard test | B43 | planned |
| [QA-02](#qa-02) | security | P2 | S | Narrow Vite envPrefix from TAURI_ to TAURI_ENV_ so the updater signing key can never be inlined into the bundle | B43 | planned |
| [QA-08](#qa-08) | test | P2 | M | Add a frontend<->backend IPC contract test and make the MSW Tauri mock fail on unhandled or stale commands | B45 | planned |
| [QA-09](#qa-09) | perf | P2 | S | Load Prettier lazily in the usage-script editor instead of bundling ~600 KB into the startup chunk | B41 | planned |
| [QA-10](#qa-10) | perf | P2 | M | Code-split the app: lazy-load non-default views, the usage dashboard (recharts) and CodeMirror editors | B41 | planned |
| [QA-11](#qa-11) | refactor | P2 | M | Delete 15 unreferenced frontend modules (~1.9k LOC) and add a module-reachability guard test | B46 | planned |
| [QA-12](#qa-12) | refactor | P2 | S | Remove unused Rust dependencies (tower-http 0.5, http-body, objc2 0.5, objc2-app-kit 0.2) and replace once_cell with std | B27 | planned |
| [QA-14](#qa-14) | dx | P2 | M | Harden CI: build the renderer, run clippy on all targets, enforce --locked, and use .node-version | B30 | planned |
| [QA-18](#qa-18) | test | P1 | S | Make Rust integration-test HOME isolation per-process and neutralize env vars that redirect app dirs | B30 | planned |

## Execution plan (lanes, batches, chains)

Batches in the same lane ran two at a time; `after` means the batch started from the previous batch's reviewed result (shared files / hard dependencies).

- **L1_pxt**
  - B01: PXT-R1, PXT-R2, PXT-13
  - B02: PXT-01, PXT-02, PXT-03 (after B01)
  - B03: PXT-05 (after B02)
  - B04: PXT-07, PXT-08
  - B05: PXT-06, PXT-11
  - B06: PXT-10, PXT-19
- **L2_pxc_app**
  - B07: PXC-17, PXC-06, PXC-10
  - B08: PXC-01, PXC-11, PXC-18 (after B07)
  - B09: PXC-02, PXC-07
  - B27: PXC-05, QA-12, APP-01, APP-02
  - B29: APP-08, APP-09, APP-05
- **L3_svp**
  - B10: SVP-R1, SVP-02
  - B11: SVP-04, SVP-05 (after B10)
  - B14: FEA-09, SVP-19, SVP-20 (after B11)
  - B12: SVP-06, SVP-07
  - B13: SVP-01, SVP-08, SVP-13 (after B12)
- **L4_db**
  - B15: DB-04, DB-16
  - B16: DB-03, DB-05 (after B15)
  - B19: DB-13 (after B16)
  - B17: DB-01, DB-02, DB-10
  - B18: DB-06, DB-08, DB-09 (after B17)
  - B43: QA-01, QA-02
- **L5_cfg**
  - B20: CFG-01, CFG-R1
  - B21: CFG-02, CFG-03 (after B20)
  - B22: CFG-13, CFG-19 (after B20)
  - B23: CFG-14 (after B20)
  - B24: CFG-04, CFG-08
  - B25: CFG-07, CFG-10
  - B26: CFG-12
- **L6_syn_app**
  - B31: SYN-08, SYN-07, SYN-10
  - B32: SYN-06, SYN-05 (after B31)
  - B33: SYN-02, SYN-04, SYN-18, SYN-19
  - B28: APP-06, APP-07
  - B30: APP-13, QA-14, QA-18
- **L7_fe**
  - B34: FEA-13
  - B40: FEA-17, FEA-18 (after B34)
  - B35: FEP-12, FEP-01
  - B36: FEP-02, FEP-04, FEP-08 (after B35, B34)
  - B37: FEP-03, FEP-05, FEP-15, FEP-17
  - B38: FEA-01, FEA-02, FEA-04, FEA-03
  - B41: QA-10, QA-09, FEA-19 (after B38)
- **final (after integration)**
  - B45: QA-08 — needs the fully integrated command list / module graph
  - B46: QA-11 — needs the fully integrated command list / module graph

## Absorbed duplicates

| Absorbed | Into |
|---|---|
| QA-04 — Add the 30 missing zh-TW translations for the tool install/upgrade UI, update the stale oneClickInstallHint and drop settings.oneClickInstall | FEA-13 |
| QA-05 — Define the 10 i18n keys that code references but no locale contains (en/ja/zh-TW users currently see Chinese) | FEA-13 |
| QA-07 — Add an i18n guard-rail test: locale key parity, placeholder parity, and every literal t() key must exist | FEA-13 |
| FEP-07 — Add the four missing provider-UI i18n keys to all locales and add a key-existence guard test | FEA-13 |
| QA-06 — Localize provider-form validation messages (zod schema and validateJsonConfig) that are always shown in Chinese | FEP-08 |
| FEA-10 — Lazy-load secondary views and the recharts usage dashboard to cut startup bundle cost | QA-10 |
| FEA-14 — Remove dead frontend components and hooks (~1,300 lines) and the redundant 2 s takeover polling | QA-11 |
| FEP-19 — Remove dead provider-area modules (unused schemas, iconInference, HealthStatusIndicator, useCustomEndpoints) | QA-11 |

## Ticket details

### PXC — Proxy core

#### PXC-01

**Apply the streaming first-byte timeout to the response-header wait on the hyper (native Claude) upstream path**

- Type: fix · Priority: P1 · Effort: S · Review value 4/5, confidence 5/5 (evidence lens: accept, design lens: accept)
- Batch: B08 (L2_pxc_app) · Status: planned
- Files: `src-tauri/src/proxy/forwarder.rs`

**Problem.** RequestForwarder::forward computes one `timeout` at src-tauri/src/proxy/forwarder.rs:2094-2098 (`let timeout = if self.non_streaming_timeout.is_zero() { Duration::from_secs(600) } else { self.non_streaming_timeout };`). The pooled reqwest branch (forwarder.rs:2124-2150) correctly waits for response headers with `header_timeout = self.streaming_first_byte_timeout` when `request_is_streaming`. The hyper branch at forwarder.rs:2162-2171 (`super::hyper_client::send_request(uri, method.clone(), ordered_headers, extensions.clone(), body_bytes, timeout, ...)`) always passes the non-streaming `timeout`. hyper_client.rs:273-279 wraps the whole raw send in `tokio::time::timeout(timeout, send_raw_request(...))`. The hyper branch is the default for native Anthropic providers (`should_preserve_exact_header_case`, forwarder.rs:2109). So for streaming Claude Code requests the configured 'first byte timeout' does not cover the header wait. A stalled upstream holds the request for the non-streaming timeout (or 600s), which delays failover by minutes. In the other direction, a short non-streaming timeout kills streaming requests that the user allowed more time for. response_processor's first-byte timer (response_processor.rs:695) only starts after headers arrive, so nothing else covers this gap.

**Proposal.** 1) Add a pure helper in forwarder.rs: `fn upstream_header_timeout(request_is_streaming: bool, non_streaming: Duration, first_byte: Duration) -> Duration` returning `first_byte` when `request_is_streaming && !first_byte.is_zero()`, else `non_streaming` when non-zero, else `Duration::from_secs(600)`. 2) In RequestForwarder::forward replace the local `timeout` (forwarder.rs:2094-2098) with `let header_timeout = upstream_header_timeout(request_is_streaming, self.non_streaming_timeout, self.streaming_first_byte_timeout);` and use it in BOTH branches: the reqwest branch's `tokio::time::timeout(header_timeout, send)` (drop its inline computation) and the hyper branch's `hyper_client::send_request(..., header_timeout, ...)`. Leave the reqwest per-request `.timeout(...)` lines (24h for streaming, non_streaming_timeout otherwise) unchanged. 3) For streaming requests on the hyper branch, map `ProxyError::Timeout(_)` returned by send_request to `ProxyError::Timeout(format!("流式响应首包超时: {}s（上游未返回响应头）", header_timeout.as_secs()))` so both branches log the same text. 4) No change in hyper_client.rs; it already applies the passed timeout to both the raw path and the hyper-util fallback.

**Acceptance criteria.**
- upstream_header_timeout(true, 30s, 1s) == 1s; (true, 30s, 0) == 30s; (false, 30s, 1s) == 30s; (true, 0, 0) == 600s; (false, 0, 0) == 600s.
- With non_streaming_timeout=30s and streaming_first_byte_timeout=1s, forward_with_retry for a native Claude provider (no OriginalHeaderCases, so the hyper-util fallback inside send_request is used) with body {"stream":true} against a listener that accepts and never responds returns ForwardError with ProxyError::Timeout in < 5s.
- The same request with {"stream":false} is still governed by non_streaming_timeout (not by the 1s first-byte value).
- cargo test -p cc-switch proxy::forwarder and cargo clippy pass.

**Test plan.** In src-tauri/src/proxy/forwarder.rs tests: (a) `upstream_header_timeout_table` unit test for the 5 cases above. (b) `#[tokio::test] streaming_header_wait_uses_first_byte_timeout_on_hyper_path`: bind `tokio::net::TcpListener` on 127.0.0.1:0, spawn a task that loops `accept()` and pushes each TcpStream into a Vec it keeps alive (never writes, never drops); build `test_forwarder(Duration::from_secs(30), Duration::from_secs(1))`; provider = test provider with settings_config {"env":{"ANTHROPIC_BASE_URL":"http://127.0.0.1:<port>","ANTHROPIC_AUTH_TOKEN":"sk-test"}}; call `forward_with_retry(&AppType::Claude, Method::POST, "/v1/messages", json!({"model":"claude-x","stream":true,"messages":[]}), HeaderMap::new(), Extensions::new(), vec![provider])` wrapped in `tokio::time::timeout(Duration::from_secs(5), ..)`; assert the outer timeout did not fire and the error is ProxyError::Timeout. Run `cargo test -p cc-switch proxy::forwarder` and `cargo clippy --all-targets`.

**Risks.** Users with a very small first-byte timeout now also get header-wait timeouts on the native path; that is the documented meaning of the setting and matches the reqwest path. Overlaps forward() send section only; PXC-11 (header extraction) and PXC-18/PXC-19 (error branch) touch nearby code, so land PXC-01 first.

**Review notes.** Both lenses accept; evidence verified forwarder.rs:2094-2098/2162-2171 and hyper_client.rs:273-279/304-307. Took the design lens's explicit helper signature, error-text mapping and keep-sockets-alive test (an EOF would yield ForwardFailed, not Timeout). Highest-value fix in the area: stalled native Claude upstreams delay failover by up to 600s instead of the first-byte timeout.

#### PXC-02

**Never fall back to hyper-util after the raw request bytes were already written upstream (prevents duplicate POSTs)**

- Type: fix · Priority: P1 · Effort: M · Review value 3/5, confidence 4/5 (evidence lens: accept, design lens: revise)
- Batch: B09 (L2_pxc_app) · Status: planned
- Files: `src-tauri/src/proxy/hyper_client.rs`

**Problem.** hyper_client::send_request (src-tauri/src/proxy/hyper_client.rs:273-291) tries the raw write path first and, on ANY error without a configured proxy, retries the whole request through hyper-util: `Err(e) => { if proxy_url.is_some() { return Err(e); } log::warn!("[HyperClient] Raw write failed, falling back to hyper-util: {e}"); }`. send_raw_request can fail after the full request (headers + body) was written and flushed to the upstream. For example, do_hyper_response maps a response read failure to `ProxyError::ForwardFailed(format!("Response parse failed: {e}"))` at hyper_client.rs:696-699. In that case the upstream may already be processing the request (an Anthropic /v1/messages POST that is billed), and the fallback sends it a second time. Users pay for duplicate generations, and the duplicate can also conflict with idempotency on stateful endpoints. Separately, connect_via_proxy checks `if !status_line.contains(" 200 ")` (hyper_client.rs:523). A valid CONNECT reply without a reason phrase (`HTTP/1.1 200\r\n`) is rejected because nothing follows the status code.

**Proposal.** 1) Introduce a private `enum RawSendError { BeforeWrite(ProxyError), AfterWrite(ProxyError) }` (or return `(ProxyError, bool /*request_written*/)`) from `send_raw_request`. Errors from connect_via_proxy, TcpStream::connect, ServerName::try_from, the TLS handshake, and the request `write_all`/`flush` calls (hyper_client.rs:415-436) are BeforeWrite: a failed write or flush cannot have delivered a complete Content-Length body, so the upstream cannot process the request. Only errors that occur after BOTH `write_all` and `flush` returned Ok (the do_hyper_response handshake and response parse, e.g. `ForwardFailed("Response parse failed: ..")` at hyper_client.rs:696-699) are AfterWrite. 2) In `send_request` (hyper_client.rs:267-291): BeforeWrite + no proxy_url -> keep the existing warn + hyper-util fallback; AfterWrite -> `log::warn!("[HyperClient] Raw request already written, not retrying via hyper-util: {e}")` and return the error unchanged (ForwardFailed), letting forwarder failover/breaker handle it. With proxy_url set, behavior is unchanged (return the error). 3) Extract `fn parse_connect_status(status_line: &str) -> Option<u16>` (split_whitespace, require the first token to start with "HTTP/", parse the second token as u16) and use it in connect_via_proxy instead of `!status_line.contains(" 200 ")` (hyper_client.rs:523): Some(200) -> ok; Some(407) -> AuthError as today; anything else -> ForwardFailed("Proxy CONNECT rejected: ...").

**Acceptance criteria.**
- An upstream that reads the full request (headers + Content-Length body) and then closes the socket without responding is contacted exactly once; send_request returns Err(ProxyError::ForwardFailed(_)).
- When the raw path fails before writing (connection refused on a closed port), the hyper-util fallback still runs: the returned error is ForwardFailed whose message contains "上游请求失败" (the fallback's text), not "TCP connect failed".
- parse_connect_status("HTTP/1.1 200\r\n") == Some(200); ("HTTP/1.0 200 Connection established\r\n") == Some(200); ("HTTP/1.1 407 Proxy Authentication Required\r\n") == Some(407); ("garbage") == None.
- Existing hyper_client tests pass; cargo clippy clean.

**Test plan.** In src-tauri/src/proxy/hyper_client.rs tests (tokio::test): (a) `post_write_failure_is_not_retried`: TcpListener on 127.0.0.1:0, an `Arc<AtomicUsize>` hit counter; accept loop increments the counter, reads until it has the header block ("\r\n\r\n") plus Content-Length bytes, then drops the socket. Build headers {content-type: application/json}, `Extensions` containing `OriginalHeaderCases { cases: vec![("content-type".into(), b"Content-Type".to_vec())] }`, uri `http://127.0.0.1:<port>/v1/messages`, body b"{}", timeout 5s, proxy None. Assert Err and, after a short yield, hits == 1 (today it is 2). (b) `pre_write_failure_still_falls_back`: bind a listener, take its port, drop it; call send_request with the same OriginalHeaderCases; assert `matches!(err, ProxyError::ForwardFailed(ref m) if m.contains("上游请求失败"))`. (c) `parse_connect_status_*` unit tests for the 4 cases above. Run `cargo test -p cc-switch proxy::hyper_client`.

**Risks.** Post-write failures that previously 'healed' through a second send now surface as ForwardFailed; the forwarder still fails over to the next provider and records a breaker failure. The raw path is only taken when OriginalHeaderCases is present, so the tests must insert that extension and use an http:// URI (send_raw_request supports plain http). Only hyper_client.rs is touched; no overlap with other PXC tickets.

**Review notes.** Both lenses agree on the defect (hyper_client.rs:282-290 falls back on ANY raw-path error, causing a second billable POST). Merged the design lens's precise tests and parse_connect_status API with the evidence lens's write boundary: write_all/flush failures stay BeforeWrite (incomplete request), only failures after a successful flush are AfterWrite. Fallback detectable by its '上游请求失败' error text (hyper_client.rs:307).

#### PXC-05

**Fix mask_url panic on non-ASCII proxy URLs and stop it from logging proxy credentials**

- Type: fix · Priority: P1 · Effort: S · Review value 3/5, confidence 5/5 (evidence lens: revise, design lens: accept)
- Batch: B27 (L2_pxc_app) · Status: planned
- Files: `src-tauri/src/proxy/http_client.rs`

**Problem.** http_client::mask_url (src-tauri/src/proxy/http_client.rs:319-334) falls back to byte slicing when url::Url::parse fails: `if url.len() > 20 { format!("{}...", &url[..20]) }` (line 330). If byte 20 falls inside a multi-byte character the slice panics. Example: a user typing full-width colons, `http：//127.0.0.1：7890` (25 bytes; byte 20 is inside the second '：'). Url::parse rejects it, and the crash path is the sync Tauri command set_global_proxy_url (commands/global_proxy.rs:35) -> http_client::validate_proxy -> build_client -> `url::Url::parse(url).map_err(|e| format!("Invalid proxy URL '{}': {}", mask_url(url), e))` (http_client.rs:232-233). The frontend (src/components/settings/GlobalProxySettings.tsx handleSave) sends the text without validation, so a typo crashes the command instead of showing 'Invalid proxy URL'. In addition, the fallback prints the first 20 bytes verbatim; for an unparsable URL such as `http//user:secretpw@proxy.local:8080` that is exactly 'http//user:secretpw@', leaking the password into logs and error messages.

**Proposal.** Rewrite the fallback branch: (1) if the string contains '@', drop everything before the last '@' and prefix '***@'; (2) truncate by characters, not bytes: `s.chars().take(20).collect::<String>()` plus '...' when longer. Keep the successful-parse branch unchanged. Add a doc comment stating that the function must never panic on user input.

**Acceptance criteria.**
- mask_url("http：//127.0.0.1：7890") does not panic and returns a string ending in "..." (21 chars input).
- mask_url("http//user:secretpw@proxy.local:8080") contains neither "secretpw" nor "user:" and starts with "***@".
- A >20-char unparsable string containing 4-byte emoji at the cut point does not panic.
- Existing test_mask_url assertions for parsable URLs (http_client.rs:348-366) are unchanged.

**Test plan.** Add #[test] cases in http_client.rs tests (or extend test_mask_url): `mask_url_never_panics_on_non_ascii` (the full-width-colon URL: no panic, ends with '...'; a >20-char string with a 4-byte emoji straddling byte 20), `mask_url_hides_credentials_when_unparsable` (asserts `!out.contains("secretpw")`, `!out.contains("user:")`, starts with "***@"), and a regression check that 'http://user:pw@127.0.0.1:7890' keeps the current masked format. Run `cargo test -p cc-switch proxy::http_client`.

**Risks.** Log format for unparsable URLs changes slightly. No functional impact.

**Review notes.** Both lenses verified `&url[..20]` (http_client.rs:330) panics on 'http：//127.0.0.1：7890' and leaks 'http//user:secretpw@'. Evidence lens corrected reachability: the crash path is the sync set_global_proxy_url -> validate_proxy -> build_client (http_client.rs:232-233); test_proxy_url is not a panic path. Kept the evidence problem text and the design lens's precise acceptance criteria.

#### PXC-06

**Stop thinking-rectifier text matches from turning 5xx/429/401 upstream errors into non-retryable client errors**

- Type: fix · Priority: P1 · Effort: M · Review value 3/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B07 (L2_pxc_app) · Status: planned
- Files: `src-tauri/src/proxy/forwarder.rs`
- Depends on: PXC-17

**Problem.** In forward_with_retry_inner the signature rectifier is triggered purely by error text: `let error_message = extract_error_message(&e); if should_rectify_thinking_signature(error_message.as_deref(), &self.rectifier_config) {` (forwarder.rs:670-675), where extract_error_message returns the raw upstream body (forwarder.rs:2589-2594). Scenario 7 of the trigger (thinking_rectifier.rs:100-105: `lower.contains("非法请求") || lower.contains("illegal request") || lower.contains("invalid request")`) matches regardless of HTTP status, and the rectifier is enabled by default. When the body has nothing to rectify, RECT-006 sets `signature_rectifier_non_retryable_client_error = true` (forwarder.rs:705-710) and, unless the budget rectifier applies, the block at forwarder.rs:979-999 releases the permit as neutral and returns the error immediately: no failover to the next queued provider and no breaker failure. The budget path has the same short-circuit at RECT-014 (forwarder.rs:854-875). So a 503/429/401/403 from a relay whose message says e.g. 'Invalid request: upstream overloaded' or '非法请求' (common on Chinese relays for auth/quota errors) is returned to the client as final even though healthy providers are queued and categorize_proxy_error (forwarder.rs:2537-2585) would classify the status as Retryable. Relatedly, after a rectified same-provider retry fails, handle_rectifier_retry_failure (forwarder.rs:281-330) decides failover with its own `is_provider_error` (Timeout/ForwardFailed/status >= 500 only), so a 429/401/403 on the retry is also returned to the client instead of failing over. Note: Anthropic's JSON `invalid_request_error` type string does NOT match (underscore); the trigger needs message text such as 'Invalid request: ...' or '非法请求', which relays do return on 403/429/5xx.

**Proposal.** 1) Delete the `signature_rectifier_non_retryable_client_error` flag and its force-return block (forwarder.rs:979-1000). When the signature rectifier matches but `rectified.applied == false`, keep the RECT-006 warn log and fall through. 2) In the budget branch, when `budget_rectified.applied == false`, keep the RECT-014 warn log but remove the early return (forwarder.rs:858-873) and fall through. 3) Fall-through reaches the existing `let category = self.categorize_proxy_error(&e, provider)` match: 400/405/406/413/414/415/422/501 stay NonRetryable (neutral permit release, failed_requests += 1, return — byte-for-byte the current behavior), every other status/Timeout/ForwardFailed becomes Retryable (record_result(false) + failover). 4) In handle_rectifier_retry_failure replace the ad-hoc `is_provider_error` match with `let is_provider_error = matches!(self.categorize_proxy_error(&retry_err, provider), ErrorCategory::Retryable);`. 5) Do not change thinking_rectifier.rs trigger text or the RECT log codes. Do not touch the `rectifier_retried`/`budget_rectifier_retried` dead checks (PXC-10 removes them).

**Acceptance criteria.**
- Loopback test: providers [A, B]; A returns 503 with body {"error":{"message":"Invalid request: upstream overloaded"}}, B returns 200 JSON; request without thinking blocks -> Ok from B; A hit once; router.get_circuit_breaker_stats(A,"claude").failed_requests == 1.
- Same with A returning 429 and body {"error":{"message":"非法请求"}} -> fails over to B.
- A returns 400 with the same body -> Err with UpstreamError status 400, B never hit, A breaker has 0 failed_requests (neutral), ProxyStatus.failed_requests == 1 (unchanged behavior).
- A returns 400 'Invalid `signature` in `thinking` block' for a body containing a thinking block, then 200 on the second hit -> Ok from A after exactly 2 hits (rectifier retry unchanged).
- Rectified retry that gets 429 now fails over to B (previously returned to client).
- Existing forwarder and thinking_rectifier tests pass.

**Test plan.** Add to the PXC-17 `loopback_tests` module in src-tauri/src/proxy/forwarder.rs, reusing `spawn_mock_upstream` and the multi-provider forwarder helper: `rectifier_text_on_503_fails_over`, `rectifier_text_on_429_fails_over`, `rectifier_text_on_400_without_thinking_is_returned_neutrally`, `signature_error_with_thinking_is_rectified_on_same_provider` (mock returns 400 then 200 by hit count), `rectified_retry_429_fails_over`. Run `cargo test -p cc-switch proxy::forwarder proxy::thinking_rectifier` and `cargo clippy --all-targets`. Use a forwarder with max_attempts = providers.len() (test_forwarder hardcodes max_attempts: 1) and current_provider_id_at_start = A, via the PXC-17 helper.

**Risks.** Errors whose text matches a rectifier and whose status is retryable (5xx/429/401/403) now fail over and count against the first provider's breaker; that is the intended categorize_proxy_error policy. A 5xx whose text matches scenario 7 on a body WITH thinking blocks still triggers one same-provider rectified retry before failover (unchanged). forward_with_retry_inner is also edited by PXC-10, PXC-09 and PXC-16 — land PXC-06 right after PXC-17. Minor nearby overlap with PXT-19 (ProviderType::from_app_type_and_config at forwarder.rs:546).

**Review notes.** Both lenses verified text-only triggers (forwarder.rs:670-675, 822-826; thinking_rectifier.rs:100-105) and the forced returns at forwarder.rs:705-710/979-1000 (RECT-006) and 854-875 (RECT-014) that bypass categorize_proxy_error; both folded in handle_rectifier_retry_failure's ad-hoc is_provider_error (forwarder.rs:294-298). Both rejected status-gating the rectifier itself. Took the design lens's narrower proposal (leave the unreachable RECT-005/RECT-013 checks to PXC-10) and its PXC-17-based tests; evidence lens's facts (underscore type string does not match; forward() does real HTTP) kept. I re-read forwarder.rs:960-1065: the NonRetryable branch is the same neutral-release-and-return as the forced block, so 400/422 behavior is unchanged.

#### PXC-07

**Record Codex usage from response.incomplete / response.failed terminal events**

- Type: fix · Priority: P2 · Effort: S · Review value 3/5, confidence 5/5 (evidence lens: accept, design lens: accept)
- Batch: B09 (L2_pxc_app) · Status: planned
- Files: `src-tauri/src/proxy/usage/parser.rs`, `src-tauri/src/proxy/handler_config.rs`

**Problem.** TokenUsage::from_codex_stream_events_auto (src-tauri/src/proxy/usage/parser.rs:363-372) only looks for `if event_type == "response.completed"` and then falls back to the OpenAI chat parser. The Responses API also ends streams with `response.incomplete` (for example max_output_tokens reached or content filter) and `response.failed`, which carry billed `response.usage`. The provider-side stream converter already treats `response.incomplete` as a usage-bearing terminal (providers/streaming_responses.rs:~1152). As a result, every truncated Codex request is logged with zero tokens or no usage row, and cost statistics undercount exactly the long, expensive requests. The SSE collector filter `codex_stream_usage_event_filter` (handler_config.rs:50-51: `data.contains("\"response.completed\"") || data.contains("\"usage\"")`) only catches these through the generic "usage" substring, and the model extractor in handler_config.rs has the same response.completed-only assumption. from_codex_stream_events_auto is also called directly at handlers.rs:1027 and 1398, which benefit automatically; CODEX_PARSER_CONFIG serves both Responses handlers.

**Proposal.** 1) usage/parser.rs from_codex_stream_events_auto: iterate `events.iter().rev()` and return `Self::from_codex_response_auto(response)` for the first event whose `type` is one of `CODEX_TERMINAL_EVENTS = ["response.completed", "response.incomplete", "response.failed"]` and whose `response.usage` is a JSON object; if such terminal events exist but none has an object usage, return None (do not fall back to the OpenAI chat parser for Responses streams). Only when no terminal Responses event exists, fall back to from_openai_stream_events as today. 2) handler_config.rs: codex_stream_usage_event_filter also matches `"response.incomplete"` and `"response.failed"` explicitly; codex_auto_model_extractor's fallback reads `response.model` from any of the three terminal event types. 3) Keep from_codex_response_auto unchanged.

**Acceptance criteria.**
- A stream ending with {"type":"response.incomplete","response":{"model":"gpt-5","usage":{"input_tokens":100,"output_tokens":50,"input_tokens_details":{"cached_tokens":20}}}} parses to the same TokenUsage as the equivalent response.completed event (input 100, output 50, cache_read 20, model gpt-5).
- response.failed with an object usage is parsed; response.failed with `"usage": null` returns None.
- A mixed stream (response.created with usage null, deltas, response.incomplete) returns the incomplete event's usage.
- codex_stream_usage_event_filter returns true for both terminal event lines; codex_auto_model_extractor returns the model from a response.incomplete event when usage lacks a model.
- Existing response.completed and OpenAI-chat fallback tests pass.

**Test plan.** Add tests in usage/parser.rs tests: incomplete-with-usage, failed-with-usage, failed-with-null-usage, and a mixed stream (response.created, then deltas, then response.incomplete). Add handler_config.rs tests asserting that the filter accepts both event JSON lines and that the model extractor returns the model for response.incomplete. Run `cargo test -p cc-switch proxy::usage proxy::handler_config`.

**Risks.** Low. It only adds usage that was previously dropped. Overlaps handler_config.rs with PXC-08 (same filter functions); land PXC-07 first.

**Review notes.** Both lenses accept: parser.rs:363-376 only recognises response.completed and the OpenAI fallback reads a top-level `usage`, so response.incomplete/failed usage is dropped and a zero row is logged. Took the design lens's explicit terminal-event set and 'no OpenAI fallback once a Responses terminal event exists' rule (equivalent result, clearer). Small, well-tested accounting fix.

#### PXC-10

**Deduplicate attempt success/failure bookkeeping in forward_with_retry_inner and remove dead retry flags**

- Type: refactor · Priority: P2 · Effort: M · Review value 2/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B07 (L2_pxc_app) · Status: planned
- Files: `src-tauri/src/proxy/forwarder.rs`
- Depends on: PXC-17, PXC-06

**Problem.** forward_with_retry_inner (src-tauri/src/proxy/forwarder.rs:386-1112) is about 730 lines. The success epilogue (record_success_result, inserting into current_providers, `success_requests += 1`, failover_count + failover_manager.try_switch spawn, success_rate recompute) is copy-pasted 4 times: the normal success path (~490-544) plus the media (~600-646), signature (~726-781) and budget (~880-930) rectifier retry paths. The neutral failure epilogue (`release_permit_neutral`, `failed_requests += 1`, `last_error = Some(e.to_string())`, success_rate recompute) appears 5-6 times (e.g. forwarder.rs:979-999, 1040-1061, 854-875). The flags `rectifier_retried`, `budget_rectifier_retried` and `media_rectifier_retried` (declared at forwarder.rs:418-420) are reset per provider and every retry branch returns or continues, so `if rectifier_retried` (forwarder.rs:676) and `if budget_rectifier_retried` (~827) are unreachable. The duplication makes correctness fixes such as PXC-06 and PXC-15 error-prone.

**Proposal.** Extract private async helpers on RequestForwarder: `finish_attempt_success(&self, provider, app_type_str, used_half_open_permit, attempt_index, start) -> ()`, `finish_attempt_failure(&self, provider, app_type_str, used_half_open_permit, err: &ProxyError, neutral: bool)` and `fn recompute_success_rate(status: &mut ProxyStatus)`. Replace every duplicated block with these helpers. Delete the unreachable flag checks and the flags themselves, keeping RECT log codes. Optionally extract each rectifier branch into `async fn try_rectified_retry(...) -> Option<Result<...>>` so the main loop reads: attempt, classify, rectify-or-failover. Do not change behavior. If PXC-06 has landed, RECT-006/RECT-014 already fall through; this ticket then deletes the unreachable `if rectifier_retried` (RECT-005) and `if budget_rectifier_retried` (RECT-013) blocks and all three flags.

**Acceptance criteria.**
- forward_with_retry_inner shrinks by at least 200 lines and no success/failure bookkeeping block appears more than once.
- rectifier_retried, budget_rectifier_retried and media_rectifier_retried no longer exist.
- ProxyStatus counters (success_requests, failed_requests, failover_count, success_rate, last_error) and current_providers, plus per-provider breaker stats, evolve identically in the characterization tests before and after the refactor.
- cargo clippy --all-targets -- -D warnings reports no new warnings.

**Test plan.** Before refactoring, add characterization tests to PXC-17's `loopback_tests` module (forwarder.rs): drive sequences against mock upstreams — (1) A=200; (2) A=503,B=200; (3) A=400 signature error with thinking body then 200 (rectifier retry); (4) A=400 (non-retryable); (5) all 503 — and after each assert ProxyStatus {success_requests, failed_requests, failover_count, success_rate, last_error.is_some(), current_providers["claude"]} and breaker stats for each provider. Then refactor and require identical results. Run `cargo test -p cc-switch proxy::forwarder` and `cargo clippy --all-targets -- -D warnings`.

**Risks.** Subtle ordering of permit release vs. record_result vs. status updates; the helpers must preserve current order, guarded by the characterization tests. Same function as PXC-06/PXC-09/PXC-16: order PXC-17 -> PXC-06 -> PXC-10 -> PXC-09 -> PXC-16.

**Review notes.** Both lenses verified 4 copies of the success epilogue and ~6 failure epilogues in forward_with_retry_inner (forwarder.rs:386-1112) and the unreachable flag checks. Evidence lens's problem text kept because it correctly drops the unconfirmed 'success_rate drift' claim (the design copy still asserted it). Characterization tests rely on PXC-17's loopback harness (test_forwarder cannot simulate upstreams). Ordering per design lens: PXC-17 -> PXC-06 -> PXC-10 -> PXC-09 -> PXC-16.

#### PXC-11

**Extract RequestForwarder::forward's upstream header construction into a pure, unit-tested function**

- Type: refactor · Priority: P2 · Effort: M · Review value 2/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B08 (L2_pxc_app) · Status: planned
- Files: `src-tauri/src/proxy/forwarder.rs`
- Depends on: PXC-01

**Problem.** RequestForwarder::forward (src-tauri/src/proxy/forwarder.rs:1114-~2234) is about 1120 lines. Its header-building section (forwarder.rs:1808-~2042) builds `ordered_headers` from the inbound HeaderMap in client order: replaces Host with the upstream host in place, drops content-length/transfer-encoding and ~25 CDN/trace headers (x-forwarded-*, cf-*, x-request-id, traceparent, ...), replaces authorization/x-api-key/x-goog-api-key with the adapter's auth headers (except the Codex official passthrough), forces/keeps accept-encoding, merges anthropic-beta, overrides user-agent, drops Codex fingerprint headers for Anthropic upstreams, adds a default anthropic-version, and appends Codex OAuth session headers. These rules are security-relevant (credential replacement, host rewrite) but today they can only be exercised end-to-end through forward(), which needs a live upstream, so none of them have direct tests.

**Proposal.** 1) Add `struct UpstreamHeaderPlan<'a> { upstream_host: Option<String>, auth_headers: &'a [(HeaderName, HeaderValue)], codex_official_auth_passthrough: bool, codex_impersonate_claude_code: bool, codex_responses_to_anthropic: bool, force_identity_encoding: bool, is_copilot: bool, custom_user_agent: Option<HeaderValue>, anthropic_beta_value: Option<String>, should_send_anthropic_headers: bool, copilot_fingerprint_headers: &'a [&'a str], codex_oauth_session_headers: Vec<(HeaderName, HeaderValue)> }`. 2) Move the loop and the post-loop appends (forwarder.rs:1808-~2042) verbatim into `fn build_upstream_headers(inbound: &HeaderMap, plan: UpstreamHeaderPlan<'_>) -> HeaderMap`; forward() computes the plan exactly as today and calls it. Content-type defaulting, apply_local_proxy_header_overrides and reject_proxy_placeholder_for_managed_account_upstream stay in forward(). 3) Move-only: no rule, order or casing changes (order matters for OriginalHeaderCases in the raw path). The struct field list above is a starting point: derive the exact set from the locals referenced in that region (e.g. codex_anthropic_one_m feeds anthropic_beta_value before the loop and stays in forward()). Managed-auth (Copilot/Codex OAuth) unification and body-transform extraction are out of scope (they depend on Tauri managed state).

**Acceptance criteria.**
- build_upstream_headers is a pure fn (no async, no self) and forward() calls it once; all existing forwarder tests pass unchanged.
- Unit tests cover: inbound Authorization and x-api-key replaced by plan.auth_headers exactly once and at the position of the first inbound auth header; auth appended at the end when no inbound auth header; official Codex passthrough keeps inbound Authorization; Host rewritten to plan.upstream_host; content-length/transfer-encoding/x-forwarded-*/cf-*/traceparent dropped; accept-encoding forced to identity when force_identity_encoding and preserved otherwise; anthropic-beta replaced by plan value and appended when missing; anthropic-version added (2023-06-01) only when should_send_anthropic_headers or codex_responses_to_anthropic and missing; Codex fingerprint headers dropped only when codex_responses_to_anthropic; Copilot fingerprint headers from the client dropped when is_copilot; x-app: cli injected only when impersonating.
- Relative header order of passthrough headers is preserved (test with 3 custom headers).

**Test plan.** Add ~12 #[test] cases `upstream_headers_*` in forwarder.rs tests building inbound HeaderMaps and plans directly. Run `cargo test -p cc-switch proxy::forwarder` and `cargo clippy --all-targets -- -D warnings`.

**Risks.** Mechanical move in a critical function; keep the commit move-only plus tests. Header order must not change. Lands after PXC-01 (same function, different region); independent of the retry-loop tickets. PXC-18/PXC-19 edit the error branch of the same function; if they are in flight, land them first to keep this a clean move.

**Review notes.** Both lenses re-scoped the original 3-way split of forward() (~900 moved lines, over budget) to the pure header-building loop only (forwarder.rs:1808-~2042, verified). Design lens's concrete plan struct and test list adopted, with a note to derive fields from the actual locals. Dependency kept to PXC-01 (ordering); PXC-18/19 noted as same-function overlaps.

#### PXC-17

**Add loopback end-to-end tests for RequestForwarder failover, non-retryable errors and breaker accounting**

- Type: test · Priority: P2 · Effort: M · Review value 4/5, confidence 5/5 (evidence lens: revise, design lens: revise)
- Batch: B07 (L2_pxc_app) · Status: planned
- Files: `src-tauri/src/proxy/forwarder.rs`

**Problem.** The failover loop (forward_with_retry_inner, forwarder.rs:386-~1114) and forward() are tested only with fake `ProxyResponse::streamed` values in the in-memory harness (test_forwarder, ~forwarder.rs:3492). No test drives a real HTTP exchange through hyper_client/http_client, so the classification of real upstream statuses (categorize_proxy_error, forwarder.rs:~2537: 400/405/406/413/414/415/422/501 NonRetryable, others Retryable), error-body extraction (forwarder.rs:2206-2230), provider ordering and breaker accounting are not verified together. That is risky given the planned refactors (PXC-06, PXC-09, PXC-10, PXC-11, PXC-15).

**Proposal.** Add `#[cfg(test)] mod loopback_tests` inside forwarder.rs tests with: (1) `async fn spawn_mock_upstream(routes: Vec<MockRoute>) -> (SocketAddr, Arc<Mutex<HashMap<String, usize>>>)` where `MockRoute { prefix: &'static str, responses: Vec<(StatusCode, Vec<(&'static str, &'static str)> /*headers*/, Vec<u8> /*body*/)> }` (response chosen by per-prefix hit count, last one repeats), built on an axum Router with a fallback handler + `axum::serve(tokio::net::TcpListener::bind("127.0.0.1:0"), ..)` in a spawned task. (2) `fn claude_provider(id: &str, base: &str) -> Provider` with settings_config {"env":{"ANTHROPIC_BASE_URL":base,"ANTHROPIC_AUTH_TOKEN":"sk-test"}}. (3) `fn failover_forwarder(n: usize, first_id: &str) -> RequestForwarder` = test_forwarder(5s, 5s) with `max_attempts = n` and `current_provider_id_at_start = first_id.into()`. Use only native Claude providers so the request goes through hyper_client's hyper-util path (no TLS, no reqwest system proxy). Assert breaker accounting with `forwarder.router.get_circuit_breaker_stats(id, "claude")`. Ensure `http_client::get_current_proxy_url()` is None at test start. Notes: forward_with_retry takes the provider Vec directly (no DB failover queue needed); test_forwarder hardcodes max_attempts: 1 and current_provider_id_at_start "", hence the configurable helper; try_switch with app_handle=None only touches the in-memory DB.

**Acceptance criteria.**
- Test: A=503, B=200 -> Ok from B; A hit once; A breaker failed_requests == 1; ProxyStatus.failover_count == 1 (current_provider_id_at_start = A).
- Test: A=400 -> Err with UpstreamError status 400; B never hit; A breaker failed_requests == 0.
- Test: A=429, B=500, C=200 -> C answers; hit order A, B, C.
- Test: all providers 503 -> Err carries the last provider's status and body; ProxyStatus.failed_requests == 1.
- Test: gzip-compressed JSON error body with content-encoding: gzip -> UpstreamError body is the decoded JSON text.
- Whole module runs in < 5 s with no external network.

**Test plan.** Implement the 5 tests above in forwarder.rs `loopback_tests` (helpers are reused by PXC-06/PXC-10/PXC-16, so keep them `pub(super)` within the test module). Run `cargo test -p cc-switch proxy::forwarder::tests::loopback_tests` and `cargo clippy --all-targets`.

**Risks.** Global proxy URL state (http_client::CURRENT_PROXY_URL) is process-wide; if another test sets it, these tests could route through it — assert None at start. Test-only; appends a module to forwarder.rs (no production code change).

**Review notes.** Both lenses verified no test drives forward_with_retry over real HTTP (only fake ProxyResponse::streamed tests at forwarder.rs:3773-3860) and the same harness corrections (max_attempts=n, current_provider_id_at_start=A, native Claude providers on the hyper-util path that ignores env proxies). Design lens's per-hit-count MockRoute adopted. Enabling harness for PXC-06/PXC-10/PXC-16, so value raised to 4.

#### PXC-18

**Bound upstream error-body reads (timeout + size cap), keep non-UTF-8 error bodies, and truncate error text in status/logs**

- Type: fix · Priority: P2 · Effort: M · Review value 3/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B08 (L2_pxc_app) · Status: planned
- Files: `src-tauri/src/proxy/forwarder.rs`, `src-tauri/src/proxy/error.rs`

**Problem.** When the upstream returns a non-2xx status, forward() reads the entire error body with no time or size bound: `let raw = response.bytes().await?;` (forwarder.rs:2212). The hyper send timeout only covers the wait for headers, and the reqwest streaming request timeout is 24h (forwarder.rs:2128), so a gateway that sends error headers and then trickles or hangs the body blocks this attempt and the whole failover loop. A huge HTML error page is fully buffered, then copied into `status.last_error` and the error log. The decoded body is converted with `String::from_utf8(decoded).ok()` (forwarder.rs:2221), so a GBK/Latin-1 error page or a truncated multibyte sequence discards the whole message and the user sees `上游错误 (状态码 502): None`. The UpstreamError Display (`#[error("上游错误 (状态码 {status}): {body:?}")]`, error.rs) prints the full body into every log line and into ProviderRouter health error_msg.

**Proposal.** 1) forwarder.rs: add `async fn read_body_bounded(response: ProxyResponse, max: usize, timeout: Duration) -> Result<(Bytes, bool /*truncated*/), ProxyError>` that consumes `response.bytes_stream()` chunk by chunk under `tokio::time::timeout`, stops (and drops the stream) once `max` bytes are collected. 2) Error branch of forward(): `const MAX_ERROR_BODY_BYTES: usize = 64 * 1024;` and timeout = `min(non-streaming timeout or 600s, 30s)`. On timeout or read error return `ProxyError::UpstreamError { status, body: None }` so failover proceeds with the real status. 3) Replace `String::from_utf8(decoded).ok()` with `Some(String::from_utf8_lossy(&decoded).into_owned())` (an empty body stays Some("") as today). 4) error.rs: change the UpstreamError attribute to `#[error("上游错误 (状态码 {status}): {}", upstream_body_for_display(.body))]` with `fn upstream_body_for_display(body: &Option<String>) -> String` truncating to 1024 bytes at a char boundary ("…" suffix, "<empty>" for None). 5) In forward_with_retry_inner, the `status.last_error = Some(format!("Provider {} 失败: {}", ..))` line already uses Display, so it is bounded automatically; no other change. IntoResponse still forwards the (<= 64 KiB) body unchanged. 6) validate_codex_anthropic_success_response / validate_responses_success_response (forwarder.rs:2265-2310): for non-streaming requests with failover on, prepare_success_response_for_failover already buffered the body under non_streaming_timeout, but for a STREAMING request whose gateway answers with JSON (forwarder.rs:2185-2197) only the first chunk was primed and the rest is read with no timeout. When self.non_streaming_timeout is non-zero, wrap these `response.bytes()` calls in tokio::time::timeout(self.non_streaming_timeout) mapped to ProxyError::Timeout; when it is zero (failover off) keep today's unbounded behavior. No size cap change there beyond PXC-04's decompression cap.

**Acceptance criteria.**
- read_body_bounded on a stream that yields one chunk and then stays pending returns within the timeout (real 200 ms timeout), and the error branch yields UpstreamError with the original status and body None.
- read_body_bounded on a 200 KiB stream with max 64 KiB returns exactly 64 KiB and truncated=true.
- An error body [0xff, b'a'] produces body Some("\u{fffd}a") instead of None.
- ProxyError::UpstreamError { status: 502, body: Some("x".repeat(10_000)) }.to_string().len() < 1100; multibyte (CJK) bodies are cut at a char boundary; None displays as "<empty>".
- With non_streaming_timeout > 0, a JSON 2xx response to a streaming Codex->Anthropic request whose body stalls after the first chunk fails with ProxyError::Timeout instead of hanging.
- Existing tests for summarize_upstream_body and error extraction pass.

**Test plan.** forwarder.rs tests: `read_body_bounded_times_out` (ProxyResponse::streamed with `futures::stream::once(..).chain(futures::stream::pending())`, timeout 200 ms, the call wrapped in tokio::time::timeout(2s) so a regression fails instead of hanging; tokio test-util is not enabled, so use real short durations), `read_body_bounded_truncates`, `error_body_lossy_utf8` (gzip-encoded body with an invalid UTF-8 byte, or via the PXC-17 loopback harness with a 503 + invalid UTF-8 body), `validate_success_body_read_is_bounded` (streamed JSON response that stalls, forwarder with non_streaming_timeout = 1s). error.rs tests: display truncation (ASCII and CJK, None). Run `cargo test -p cc-switch proxy::forwarder proxy::error`.

**Risks.** Error bodies above 64 KiB are truncated (far beyond any JSON error envelope; truncated non-JSON is wrapped as a message by IntoResponse). Same code region as PXC-19 (land PXC-18 first) and near PXC-01. Error-body reads now time out after <= 30 s even when failover is off (deliberate exception to 'timeouts are 0 when failover is off'; error bodies are small).

**Review notes.** Both lenses verified forwarder.rs:2212 `response.bytes().await?` with no bound and `String::from_utf8(..).ok()` at 2221 dropping non-UTF-8 bodies. They disagreed on the validate_* reads: I read forwarder.rs:2172-2310 — non-streaming bodies are pre-buffered under non_streaming_timeout, but the streaming-request-with-JSON-response path only primes the first chunk, so the evidence lens is right that this read is unbounded. Added a minimal, opt-in bound there (only when non_streaming_timeout > 0, so failover-off behavior is unchanged). Design lens's Display-truncation helper adopted; tokio::time::pause replaced by real short timeouts (test-util not enabled).

### PXT — Proxy protocol transforms & streaming

#### PXT-R1

**Ignore null/empty `error` placeholders in the Chat→Responses stream converter and share one placeholder-tolerant Chat SSE error detector**

- Type: fix · Priority: P1 · Effort: S · Review value 4/5, confidence 4/5 (evidence lens: accept, design lens: n/a (not reviewed; the design lens folded the null-error part into PXT-01))
- Batch: B01 (L1_pxt) · Status: planned
- Files: `src-tauri/src/proxy/providers/codex_chat_common.rs`, `src-tauri/src/proxy/providers/streaming_codex_chat.rs`

**Problem.** streaming_codex_chat.rs:777 fails the whole Codex stream when `event_name.as_deref() == Some("error") || chunk.get("error").is_some()`. serde_json's `Value::get` returns `Some(&Value::Null)` for a key that is present with a null value, so a chunk like `{"id":"c1","error":null,"choices":[{"delta":{"content":"hi"}}]}` triggers response.failed on the first chunk; extract_chat_sse_error (streaming_codex_chat.rs:824-844) then falls back to `error.to_string()` and reports the message "null". The same happens for `"error": {}`. These shapes are real: the non-stream fallback in handlers.rs documents that one-api-style gateways put `"error": null` on every chunk (test chat_sse_to_response_value_tolerates_null_error_field, handlers.rs:2575-2582) and that empty-object / empty-message placeholders must not fail a successful stream (C12, handlers.rs:2889-2896), and it filters them with `.filter(|e| !e.is_null()).and_then(error_event_message)` (handlers.rs:2079-2085, helper at :1966-1974). The streaming Codex Chat bridge — the path Codex actually uses for stream:true (handlers.rs:1004-1007) — has no such guard, so Codex users behind those gateways get an immediate failure.

**Proposal.** 1. In codex_chat_common.rs add `pub(crate) fn chat_sse_error(event_name: Option<&str>, chunk: &Value) -> Option<(String, Option<String>)>`: if event_name equals 'error' (ASCII case-insensitive) return Some, with the message taken from chunk.error (message/detail non-empty string, or error itself a non-empty string), else from chunk itself (same keys), else 'upstream error event in SSE stream'; otherwise, if `chunk.get("error")` is non-null and yields a non-empty message (error.message or error.detail as a non-empty string, or error itself a non-empty string), return Some; else None. The type is error.type or error.code (string; a numeric code rendered as a string, e.g. "429"). Mirror the semantics of handlers.rs error_event_message (C12/C18).
2. Replace streaming_codex_chat.rs:777-782 with `if let Some((message, error_type)) = chat_sse_error(event_name.as_deref(), &chunk) { ... }` and delete extract_chat_sse_error.
3. PXT-01 reuses the same helper for the Claude bridge.

**Acceptance criteria.**
- A Chat stream whose chunks all carry `"error": null` next to normal content converts to response.created ... response.completed with the full text (no response.failed).
- Chunks carrying `"error": {}` or `"error": {"message":""}` likewise complete normally.
- The existing failure tests chat_sse_error_event_emits_failed_without_completed and chat_sse_data_only_error_emits_failed_without_completed (streaming_codex_chat.rs:1230, :1244) still produce response.failed with the same message and type.
- `event: error` with data `{"message":"insufficient_user_quota","code":429}` produces response.failed with message 'insufficient_user_quota' and type '429'.
- Unit tests for chat_sse_error cover null, {}, empty message, string error, nested message, detail, numeric code.

**Test plan.** codex_chat_common.rs tests (create `#[cfg(test)] mod tests` if absent): chat_sse_error_ignores_placeholders, chat_sse_error_extracts_message_and_type. streaming_codex_chat.rs tests: null_error_placeholder_does_not_fail_stream, empty_error_object_does_not_fail_stream, named_error_event_without_error_key_fails. Run `cd src-tauri && cargo test --lib -- proxy::providers::codex_chat_common proxy::providers::streaming_codex_chat` and `cargo clippy --lib --tests -- -D warnings`.

**Risks.** An upstream that signals an error only through an error object without any message (e.g. `{"error":{"code":500}}`) and no `event: error` line is no longer treated as a failure by this check; this matches the non-stream fallback (C12), and a stream that then ends without finish_reason is still reported as stream_truncated by the existing EOF logic (streaming_codex_chat.rs:804-819). Land first: PXT-01 depends on the helper. Touches the streaming_codex_chat.rs stream loop; PXT-R2/PXT-13 edit other functions in the same file.

**Review notes.** Evidence-lens addition, re-verified: streaming_codex_chat.rs:777 uses `chunk.get("error").is_some()` (true for `error: null`), and handlers.rs documents with tests that gateways send null/{} placeholders. Design-lens judgment done here: small, self-contained, high impact for Codex users behind one-api-style gateways (every stream fails on its first chunk), and it provides the shared detector PXT-01 needs, so it is kept as a separate prerequisite rather than folded into PXT-01.

#### PXT-R2

**Handle message-shaped (fake-stream) chunks in the Chat→Responses stream converter instead of completing with empty output**

- Type: fix · Priority: P2 · Effort: S · Review value 3/5, confidence 4/5 (evidence lens: accept, design lens: n/a (not reviewed; design-lens judgment done in reconciliation))
- Batch: B01 (L1_pxt) · Status: planned
- Files: `src-tauri/src/proxy/providers/streaming_codex_chat.rs`

**Problem.** Some relays fake streaming by wrapping a complete chat.completion in a single SSE event whose choice carries `message` instead of `delta` (shape documented and handled for the non-stream fallback: handlers.rs:2597-2617, tests chat_sse_to_response_value_unwraps_message_shaped_fake_stream and chat_sse_to_response_value_message_snapshot_overrides_deltas). ChatToResponsesState::handle_chat_chunk only reads `choice.get("delta")` (streaming_codex_chat.rs:144) and ignores `message`, then records finish_reason (:168-170), so the stream finalizes as response.completed with no output: Codex shows an empty answer and drops any tool calls. Message-shaped tool_calls also have no `index`; push_tool_call_delta defaults a missing index to 0 (:336), so several calls in one message would collapse into one.

**Proposal.** In handle_chat_chunk, when `choice.delta` is absent or null and `choice.message` is an object, process the message as a delta, but only if no text, reasoning or tool item has been added yet for this response (a snapshot arriving after real deltas is ignored, because emitted deltas cannot be retracted). For message tool_calls, pass each call with a synthesized `index` equal to its position in the array when `index` is missing (clone into a small Value only in this rare path). Reuse chat_delta_reasoning_text, push_content_delta and push_tool_call_delta so inline <think> splitting, reasoning and custom-tool handling apply unchanged.

**Acceptance criteria.**
- A single message-shaped chunk with content 'full answer' and finish_reason 'stop', followed by [DONE], produces an output_text item 'full answer' and response.completed.
- A message-shaped chunk with two tool_calls lacking `index` produces two function_call output items with the right call_ids, names and arguments.
- Deltas 'par' followed by a message snapshot 'full' produce exactly 'par' (no duplication).
- A chunk with `"delta": null` and no message behaves as today.
- Existing streaming_codex_chat tests pass.

**Test plan.** streaming_codex_chat.rs tests: message_shaped_chunk_produces_output_text, message_shaped_tool_calls_without_index_are_distinct, message_snapshot_after_deltas_is_ignored, null_delta_without_message_is_noop. Run `cd src-tauri && cargo test --lib -- proxy::providers::streaming_codex_chat` and `cargo clippy --lib --tests -- -D warnings`.

**Risks.** Differs from the non-stream fallback, where a later snapshot overrides earlier deltas; streaming cannot retract emitted deltas, so ignoring the snapshot is the only safe option. Touches handle_chat_chunk, which PXT-13 also edits (push_content_delta/flush internals); land in either order and rebase. The Claude-side equivalent is part of PXT-02.

**Review notes.** Evidence-lens addition, re-verified: handle_chat_chunk reads only choice.get("delta") (streaming_codex_chat.rs:144) and push_tool_call_delta defaults missing index to 0 (:336). Design-lens judgment: small, self-contained, mirrors a shape the non-stream path already supports; not a duplicate of PXT-02 (different converter). Added a null-delta no-op criterion.

#### PXT-01

**Surface mid-stream upstream errors and finalize [DONE]-without-finish_reason in the Chat→Anthropic stream converter**

- Type: fix · Priority: P1 · Effort: M · Review value 5/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B02 (L1_pxt) · Status: planned
- Files: `src-tauri/src/proxy/providers/streaming.rs`
- Depends on: PXT-R1

**Problem.** (1) Mid-stream errors are reported as a normal end of turn. The read loop (streaming.rs:186-207) handles each `data:` line on its own and never reads the block's `event:` field; it decodes with `if let Ok(chunk) = serde_json::from_str::<OpenAIStreamChunk>(data)` (streaming.rs:209), and OpenAIStreamChunk (streaming.rs:13-23) has no `error` field. An OpenRouter-style failure chunk `{"error":{"code":"server_error","message":"Provider disconnected"},"choices":[{"delta":{"content":""},"finish_reason":"error"}]}` reaches the finish_reason branch (streaming.rs:517-621) and map_stop_reason (streaming.rs:701-715) maps the unknown value 'error' to "end_turn" with only a log::warn!, so Claude Code receives message_delta(end_turn) + message_stop and accepts a truncated answer as complete. A data-only `{"error":{...}}` chunk, or an `event: error` block, decodes to a chunk with empty choices and is skipped without a trace. The non-streaming fallback already fails closed on both shapes (handlers.rs chat_sse_to_response_value, handlers.rs:2068-2085; tests handlers.rs:2872-2887) while deliberately tolerating the `"error": null` / `"error": {}` / empty-message placeholders that one-api-style gateways put on every chunk (handlers.rs:2575-2582, 2889-2896; predicate error_event_message at handlers.rs:1966-1974). (2) A `[DONE]` with no prior finish_reason produces an invalid lifecycle: at streaming.rs:188-206 `pending_message_delta` is None, so only a bare `message_stop` is emitted; the open text/thinking block (`current_non_tool_block_index`) and any open or pending tool blocks are never closed and no message_delta is sent. If no choice chunk ever arrived, message_stop is emitted without message_start. handlers.rs treats [DONE]-without-finish_reason after real choices as a successful completion (test handlers.rs:2755-2768) but a choiceless stream + [DONE] as a failure (handlers.rs:2781-2795); the streaming path should follow the same rules.

**Proposal.** 1. Use the shared, placeholder-tolerant detector `chat_sse_error(event_name: Option<&str>, chunk: &Value) -> Option<(String, Option<String>)>` that PXT-R1 adds to codex_chat_common.rs; do not re-implement it. A plain `Option<Value>` error field on OpenAIStreamChunk is NOT sufficient because `{}`/empty-message placeholders must be ignored.
2. streaming.rs, per SSE block: first scan the block's lines once for `strip_sse_field(l, "event")` and keep `event_name`. Keep processing each `data:` line individually as today (do not switch to joining data lines; that would change behavior for non-compliant upstreams that put several complete JSON data lines into one block). For each data line, before typed decoding: if event_name is 'error' (ASCII case-insensitive) or the raw data contains `"error"` (cheap substring pre-check), parse the payload as `Value` and call chat_sse_error; if `event: error` carries non-JSON data, use the trimmed data (max 200 chars, char-boundary safe) as the message. Additionally treat `choices[0].finish_reason == "error"` as an error even without an error object (message 'Upstream stream finished with finish_reason=error').
3. Add `fn anthropic_error_type(upstream: Option<&str>) -> &'static str`: pass through invalid_request_error, authentication_error, permission_error, not_found_error, rate_limit_error, api_error, overloaded_error; values containing 'rate_limit' or equal to '429' -> rate_limit_error; containing 'overloaded' or equal to '503'/'529' -> overloaded_error; else api_error. On any error signal emit exactly one `event: error` with `{"type":"error","error":{"type":T,"message":M}}`, set `stream_ended_with_error = true` and break out of the line loop, block loop and upstream read loop (flag), mirroring the Err branch at streaming.rs:629-643 (no message_delta/message_stop afterwards).
4. Extract the block-finalization code of the finish_reason branch (streaming.rs:531-618: close the non-tool block, late-start pending tools sorted by anthropic index with fallback id/name, close all open tool blocks) into a free function `fn finalize_open_blocks(current_non_tool_block_type: &mut Option<&'static str>, current_non_tool_block_index: &mut Option<u32>, tool_blocks_by_index: &mut HashMap<usize, ToolBlockState>, open_tool_block_indices: &mut HashSet<u32>) -> Vec<Bytes>` (PXT-03/PXT-04 reuse and may extend it) and call it from the finish_reason branch with unchanged behavior. Add `fn message_start_bytes(id: &str, model: &str, usage: Value) -> Bytes` used by the existing message_start site and the new [DONE] path.
5. On `[DONE]` with no pending message_delta and has_emitted_message_delta == false: if no choice was ever seen, emit an error event (api_error, 'Upstream Chat Completions stream ended without any choices') and set stream_ended_with_error; otherwise emit message_start if not yet sent, then finalize_open_blocks, then message_delta (stop_reason `tool_use` if any ToolBlockState.started, else `end_turn`; usage = latest_usage) and message_stop; set has_emitted_message_delta and has_sent_message_stop.
6. Unchanged: EOF with neither [DONE] nor finish_reason still emits no success terminal events (test_stream_end_without_finish_reason_does_not_emit_success_terminal_events, streaming.rs:1201-1213).

**Acceptance criteria.**
- A data-only `{"error":{"message":"boom"}}` chunk after some text produces exactly one Anthropic `error` event with error.message 'boom' and type api_error, and no message_delta or message_stop after it.
- A chunk with finish_reason 'error' plus `error:{"code":429,"message":"slow down"}` produces an error event of type rate_limit_error; a finish_reason 'error' chunk without an error object also produces an error event; neither ever produces message_delta(end_turn).
- An `event: error` block whose data has no `error` key (`{"message":"insufficient_user_quota","code":429}`) produces an error event of type rate_limit_error carrying that message; `event: error` with `{"error":{"type":"overloaded_error","message":"x"}}` produces type overloaded_error.
- Chunks carrying `"error": null`, `"error": {}` or `"error": {"message":""}` next to normal content stream exactly as before (no error event).
- Text deltas followed by `[DONE]` with no finish_reason produce content_block_stop for the text block, exactly one message_delta(end_turn), and message_stop as the last event.
- Tool-call deltas followed by `[DONE]` with no finish_reason close every tool block and use stop_reason tool_use.
- A bare `[DONE]`, or a usage-only chunk followed by `[DONE]`, with no choice ever seen, produces an error event and no message_stop.
- All existing streaming.rs tests pass unchanged.

**Test plan.** streaming.rs tests module (use collect_anthropic_events, streaming.rs:725): test_data_only_error_chunk_emits_error_event, test_finish_reason_error_emits_error_event (asserts rate_limit_error mapping), test_finish_reason_error_without_error_object, test_named_error_event_without_error_key_emits_error_event, test_error_placeholders_do_not_abort_stream (null, {}, empty message), test_done_without_finish_reason_closes_text_block, test_done_without_finish_reason_after_tool_calls_uses_tool_use, test_choiceless_done_emits_error; unit test for anthropic_error_type. Run `cd src-tauri && cargo test --lib -- proxy::providers::streaming` and `cargo clippy --lib --tests -- -D warnings`, `cargo fmt --check`.

**Risks.** Gateways that put `error: null` / `{}` placeholders on every chunk must not trip the new path; the shared R1 detector only fires on `event: error` or an error with a non-empty message. Returning an error event instead of end_turn is a visible change but matches handlers.rs's non-stream fallback, the Responses bridge and the existing transport-error branch. A choiceless [DONE] previously produced an invalid bare message_stop and now produces an error event (same rule as handlers.rs:2781-2795). Order for the streaming.rs chain (all edit the single async_stream body of create_anthropic_sse_stream): R1 -> 01 -> 02 -> 03 -> 04 -> 17 -> 15. Implement sequentially, each on top of the previous merge; never in parallel worktrees. If a ticket in the chain is not selected, depend on the previous selected one.

**Review notes.** Both lenses verified the defects (no error probe at streaming.rs:209, finish_reason 'error' -> end_turn via map_stop_reason, bare message_stop on [DONE]). Contradictions resolved from code: (a) design lens wanted only `error: null` ignored; evidence lens is right that `{}`/empty-message placeholders must also be ignored (handlers.rs:2889-2896 C12 + error_event_message) -> use R1's shared detector; the streaming_codex_chat.rs null-error fix the design lens folded in lives in PXT-R1. (b) bare [DONE]: design proposed an empty successful lifecycle, evidence an error; handlers.rs:2781-2795 rejects choiceless+[DONE], so error wins. Took design's finalize_open_blocks signature, message_start helper, error-type mapper and `cargo test --` syntax. Did not adopt design's join-data-lines restructuring (changes current per-line semantics); only the block's event name is recorded.

#### PXT-02

**Decode OpenAI Chat stream chunks tolerantly (missing index/delta, message-shaped chunks, reasoning variants, null usage) in the Chat→Anthropic bridge**

- Type: fix · Priority: P1 · Effort: M · Review value 4/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B02 (L1_pxt) · Status: planned
- Files: `src-tauri/src/proxy/providers/streaming.rs`, `src-tauri/src/proxy/providers/transform.rs`, `src-tauri/src/proxy/providers/codex_chat_common.rs`
- Depends on: PXT-01

**Problem.** streaming.rs decodes every chunk into strict typed structs and drops the whole chunk without logging when decoding fails (streaming.rs:209 `if let Ok(chunk) = ...`, no else branch), losing its content, tool deltas, finish_reason and usage. Realistic shapes that trigger this: (a) `DeltaToolCall.index: usize` (streaming.rs:45) is required, so a tool_call delta without `index` fails, while the Chat→Responses converter defaults it (streaming_codex_chat.rs:336 `.unwrap_or(0)`). (b) `StreamChoice.delta: Delta` (streaming.rs:27) is required, so `{"choices":[{"finish_reason":"stop"}]}` or `"delta": null` loses its finish_reason and the stream never finalizes. Worse, fake-stream relays send the whole completion as `choices[0].message` instead of `delta` (shape documented and handled for the non-stream fallback, handlers.rs:2597-2617); streaming.rs fails to decode that chunk, so the entire answer is dropped and Claude Code receives an empty turn. (c) `#[serde(default, alias = "reasoning_content")] reasoning: Option<String>` (streaming.rs:37-38): serde-derive returns a duplicate-field error when both keys are present (even `"reasoning":null` next to `"reasoning_content":"..."`) and a type error when `reasoning` is an object; `reasoning_details` is ignored. (d) Usage counters are `#[serde(default)] u32` (streaming.rs:64-85); `default` only covers a missing key, so an explicit `null` (e.g. `"cached_tokens":null`) fails the whole chunk, which usually also carries finish_reason, and token accounting drops to zero. (e) An empty reasoning string opens a thinking block: streaming.rs:270 `if let Some(reasoning) = &choice.delta.reasoning` has no emptiness check (content has one at :315), so a provider that sends `"reasoning_content":""` next to every content delta makes the converter close the text block, open an empty thinking block and reopen a new text block on every chunk. The non-streaming path has a related gap: openai_to_anthropic reads only `message.reasoning_content` (transform.rs:545-550), so non-streamed `message.reasoning` (OpenRouter, Kimi, newer vLLM) and `reasoning_details` are lost. codex_chat_common::extract_reasoning_field_text (codex_chat_common.rs:8-34) already handles every variant, filters empty strings, and is used by the Codex bridges.

**Proposal.** 1. codex_chat_common.rs: add `pub(crate) fn extract_reasoning_from_fields(reasoning_content: Option<&Value>, reasoning: Option<&Value>, reasoning_details: Option<&Value>) -> Option<String>` containing the current priority logic (reasoning_content string, reasoning string, reasoning.{content,text,summary}, reasoning_details), and make extract_reasoning_field_text(value) delegate to it with value.get(..) for the three keys (Codex behavior unchanged).
2. streaming.rs Delta: replace the aliased field with `#[serde(default)] reasoning_content: Option<Value>`, `#[serde(default)] reasoning: Option<Value>`, `#[serde(default)] reasoning_details: Option<Value>`; add `fn delta_reasoning_text(d: &Delta) -> Option<String>` calling extract_reasoning_from_fields and use it at streaming.rs:270 (empty strings now yield None, fixing (e)).
3. `StreamChoice.delta`: make it `#[serde(default)] Option<Delta>` (null or missing -> None) and add `#[serde(default)] message: Option<Delta>`. Effective delta = delta, else message, else empty. Process a `message` only if nothing has been emitted for the turn yet (no text/thinking/tool block started), so a trailing snapshot after real deltas is not duplicated (streaming cannot retract deltas; the non-stream path overrides instead).
4. `DeltaToolCall.index: Option<usize>`. Add `fn resolve_tool_slot(tool_blocks_by_index: &HashMap<usize, ToolBlockState>, index: Option<usize>, id: Option<&str>, position: usize, last_touched: Option<usize>) -> usize`: explicit index wins; else a non-empty id matching an existing state's id returns that slot; a new non-empty id gets `max(existing slots)+1` (0 when empty); an id-less continuation goes to `last_touched` or 0. Message-shaped tool_calls without index are assigned by id/array position. Track `last_touched_tool_slot` in the stream.
5. Add `fn de_lenient_u32` (null/missing -> 0, unsigned or signed integer clamped to 0..=u32::MAX, finite float truncated and clamped, anything else -> 0) and `fn de_lenient_opt_u32` (null -> None) and apply them with `#[serde(default, deserialize_with = ...)]` to every counter in Usage and PromptTokensDetails.
6. On a non-empty, non-[DONE] data payload that still fails to decode: `log::warn!` once per stream with the first 200 chars (char-boundary safe), later failures at `log::debug!`.
7. transform.rs openai_to_anthropic: replace the reasoning_content-only read (transform.rs:545-550) with `extract_reasoning_field_text(message)`.

**Acceptance criteria.**
- A tool_call delta without `index` (id+name in first delta, arguments in id-less continuations) produces one tool_use block with the right id, name and concatenated arguments; two index-less calls with different ids produce two blocks.
- A choice without `delta` (and one with `"delta": null`) that carries finish_reason 'stop' finalizes the stream with message_delta(end_turn).
- A message-shaped chunk `{"choices":[{"index":0,"message":{"role":"assistant","content":"full answer"},"finish_reason":"stop"}]}` followed by [DONE] produces one text block 'full answer' and message_delta(end_turn); a message snapshot after real deltas does not duplicate text.
- A delta containing both `reasoning: null` and `reasoning_content: "x"` produces a thinking_delta 'x' and keeps the chunk's content.
- A delta with `reasoning: {"content":"x"}` or `reasoning_details: [{"text":"x"}]` produces a thinking block.
- Three content chunks each carrying `"reasoning_content": ""` produce exactly one text block and no thinking block.
- A usage chunk with `"cached_tokens": null` and `"prompt_tokens": 12.0` still yields input_tokens 12 and the right output_tokens in message_delta.
- A non-streaming response with `message.reasoning` (string) or `message.reasoning_details` produces a leading thinking block.
- A malformed data payload logs a warning instead of disappearing without a trace.
- extract_reasoning_field_text behaves identically for all existing Codex bridge tests; all existing streaming.rs, transform.rs, streaming_codex_chat.rs and transform_codex_chat.rs tests pass.

**Test plan.** streaming.rs tests: test_tool_call_without_index, test_two_index_less_tool_calls_by_id, test_choice_without_delta_finishes, test_null_delta_finishes, test_message_shaped_chunk_streams_full_answer, test_message_snapshot_after_deltas_ignored, test_reasoning_and_reasoning_content_both_present, test_reasoning_object_and_details, test_empty_reasoning_content_does_not_open_thinking_block, test_usage_with_null_and_float_counters; unit tests for de_lenient_u32 and resolve_tool_slot. transform.rs tests: test_openai_to_anthropic_reads_reasoning_alias, test_openai_to_anthropic_reads_reasoning_details. codex_chat_common.rs: table test that extract_reasoning_field_text and extract_reasoning_from_fields agree. Run `cd src-tauri && cargo test --lib -- proxy::providers::streaming proxy::providers::transform proxy::providers::codex_chat_common proxy::providers::transform_codex_chat` and `cargo clippy --lib --tests -- -D warnings`.

**Risks.** Typed decoding stays; extra cost is three Option<Value> fields allocated only when present. When a delta carries reasoning and content, reasoning is still emitted first. The index-less slot heuristic only applies when `index` is absent, so standard providers are unaffected. A message snapshot after deltas is ignored rather than overriding (differs from the non-stream fallback by necessity). Upper end of M; keep refactors out. codex_chat_common.rs gains its first `#[cfg(test)] mod tests` in whichever of PXT-R1/PXT-02/PXT-13 lands first; the others append to it. Order for the streaming.rs chain (all edit the single async_stream body of create_anthropic_sse_stream): R1 -> 01 -> 02 -> 03 -> 04 -> 17 -> 15. Implement sequentially, each on top of the previous merge; never in parallel worktrees. If a ticket in the chain is not selected, depend on the previous selected one.

**Review notes.** Both lenses verified the four decode hazards and the empty-reasoning block thrash. Merged evidence lens's message-shaped fake-stream handling (handlers.rs:2597-2617 handles it non-stream; streaming.rs drops the whole answer) with design lens's precise helper/deserializer/slot-resolution spec and test syntax. Value raised to 4 because a fake-stream relay currently yields an empty turn.

#### PXT-03

**Make the Copilot infinite-whitespace guard actually terminate the stream and stop false positives inside JSON strings**

- Type: fix · Priority: P1 · Effort: S · Review value 3/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B02 (L1_pxt) · Status: planned
- Files: `src-tauri/src/proxy/providers/streaming.rs`
- Depends on: PXT-01, PXT-02

**Problem.** The guard is documented as '当 function call 参数中的连续空白字符达到阈值时，强制终止流' (streaming.rs:94-102) but does not end the stream. At streaming.rs:431-452, once `state.consecutive_whitespace >= INFINITE_WHITESPACE_THRESHOLD` it only sets `state.aborted = true`; later deltas for that tool are skipped (`if state.aborted { continue; }`, streaming.rs:399-402) but the outer read loop keeps consuming upstream until the provider stops at max_tokens. That can be minutes of pure whitespace while the user waits and the upstream connection stays open. The detector also counts every `ch.is_whitespace()` char (streaming.rs:433-439), including spaces inside JSON string literals; CHANGELOG.md:280 records that legitimate indented-code arguments were falsely aborted at threshold 20 (#2647), and the fix only raised the threshold to 500. The converter serves every openai_chat provider, not only Copilot.

**Proposal.** 1. Add a pure scanner: `#[derive(Default, Clone)] struct JsonWsScan { in_string: bool, escape: bool, run: usize }` and `fn advance_json_ws_scan(scan: &mut JsonWsScan, fragment: &str)`. Per char: if in_string, handle escape/closing quote; a raw `\n` or `\r` (never valid inside a JSON string) increments run, any other in-string char resets run to 0; outside strings, whitespace increments run, `"` enters a string and resets run, any other char resets run. Replace ToolBlockState.consecutive_whitespace with `ws_scan: JsonWsScan`.
2. When `ws_scan.run >= INFINITE_WHITESPACE_THRESHOLD`: log::warn!, then emit in order the bytes from PXT-01's finalize_open_blocks (closes the non-tool block, late-starts pending tools with fallback id/name, closes every open tool block), message_delta with stop_reason "tool_use" and latest_usage, and message_stop. Set has_emitted_message_delta = true, pending_message_delta = None, has_sent_message_stop = true and an `aborted_stream` flag, then break out of the tool loop, the SSE block loop and the read loop so the upstream body is dropped. The post-loop block (streaming.rs:649-670) must not emit anything more.
3. Remove the per-tool `aborted` field (the stream now ends instead).

**Acceptance criteria.**
- Arguments `{"a":1}` followed by 600 raw newlines (split over several chunks) produce a closed tool_use block, exactly one message_delta(stop_reason tool_use) and message_stop as the last event, and the converter stops polling the upstream (counting stream).
- Arguments containing 600 consecutive spaces inside a JSON string value are forwarded completely and not aborted.
- 600 spaces outside strings (between tokens) still trigger the abort.
- advance_json_ws_scan handles an escaped quote (`\"`) and a backslash split across two fragments.
- Existing streaming.rs tests pass.

**Test plan.** streaming.rs tests: test_whitespace_guard_terminates_stream_and_stops_polling (wrap `stream::iter(chunks)` with `.inspect(|_| counter.fetch_add(1, Ordering::SeqCst))` on an Arc<AtomicUsize>; feed 20 chunks where the threshold is crossed by chunk ~5; assert counter < 20, exactly one message_delta, last event message_stop); test_whitespace_inside_json_string_not_aborted; test_whitespace_outside_string_aborts; unit tests for advance_json_ws_scan (escapes split across fragments, raw newline inside string counts). Run `cd src-tauri && cargo test --lib -- proxy::providers::streaming` and `cargo clippy --lib --tests -- -D warnings`.

**Risks.** Ending the stream early is safe only because detection no longer fires on legitimate in-string content. Trade-off: a pathological run of spaces/tabs inside a string literal is no longer detected (raw-newline runs still are). Arguments emitted before the abort may be incomplete JSON; Claude Code then reports a tool-input error, which is still better than waiting for max_tokens. Order for the streaming.rs chain (all edit the single async_stream body of create_anthropic_sse_stream): R1 -> 01 -> 02 -> 03 -> 04 -> 17 -> 15. Implement sequentially, each on top of the previous merge; never in parallel worktrees. If a ticket in the chain is not selected, depend on the previous selected one.

**Review notes.** Both lenses agree and verified (aborted flag only skips that tool's deltas; read loop continues; whitespace counted regardless of JSON context; CHANGELOG.md:280 history). Took design lens's exact scanner and terminal-event bookkeeping, evidence lens's line numbers and in-string trade-off note.

#### PXT-05

**Convert multimodal tool_result, URL images and document blocks correctly in the Anthropic→OpenAI Chat request transform**

- Type: fix · Priority: P1 · Effort: M · Review value 4/5, confidence 4/5 (evidence lens: accept, design lens: revise)
- Batch: B03 (L1_pxt) · Status: planned
- Files: `src-tauri/src/proxy/providers/transform.rs`

**Problem.** convert_message_to_openai (transform.rs:348-490) still flattens rich content, although v3.17 fixed this for the Responses bridge ('is_error flag, images, and PDF documents are fully preserved ... instead of being flattened into a single JSON string', docs/release-notes/v3.17.0-en.md:173). (1) For a tool_result with array content, transform.rs:418-423 `Some(v) => canonical_json_string(v)` serializes the raw Anthropic blocks into the tool message. A text result `[{"type":"text","text":"a\nb"}]` reaches the model as escaped JSON noise; Claude Code MCP tools and Task/subagent results use array content, and copilot_optimizer::merge_tool_results (copilot_optimizer.rs:566-588) appends text blocks into array-content tool_results, so this affects many tool results on every openai_chat provider including GitHub Copilot. An image result from Claude Code's Read tool or MCP screenshots is sent as a multi-megabyte base64 string inside text, inflating tokens by orders of magnitude and causing context-overflow 400s instead of image understanding. `is_error` is dropped. (2) Image blocks ignore `source.type`: transform.rs:386-399 always builds `data:{media_type};base64,{data}`, so a `{"type":"url","url":...}` source becomes `data:image/png;base64,` with an empty payload. (3) `document` blocks (PDFs, text documents) hit `_ => {}` at transform.rs:446 and are silently dropped. transform_responses.rs:20-138 already has the correct helpers for the Responses path.

**Proposal.** 1. Add `fn anthropic_image_to_chat_part(block: &Value) -> Option<Value>`: source.type url with http(s) URL -> `{"type":"image_url","image_url":{"url":URL}}`; base64 (or missing type) with non-empty data -> data URL (media_type default image/png); otherwise None. Use it in the top-level `"image"` arm (fall back to current behavior only when it returns None and data is present).
2. Add `fn anthropic_document_to_chat_part(block: &Value) -> Option<Value>`: base64 -> `{"type":"file","file":{"filename":title|filename|"document.pdf","file_data":"data:<mt>;base64,<data>"}}` (same shape transform_codex_chat already emits for input_file, transform_codex_chat.rs:1024-1031); source.type text -> `{"type":"text","text":data}`; url -> text part `[Document: <url>]`. Add a `"document"` arm to the main block match pushing into content_parts.
3. Add `fn anthropic_tool_result_to_chat(block: &Value) -> (String, Vec<Value>)`: string content stays as is; arrays: text parts joined with "\n", image/document parts converted with the helpers above into the media Vec, unconvertible or unknown parts rendered with canonical_json_string into the text. If the text is empty and media is non-empty, use `[tool returned N attachment(s); see the next user message]`. If `is_error == true`, prefix `Error: ` unless the text already starts with it.
4. In the tool_result arm push the tool message with that text and append the media to a local `tool_media: Vec<Value>`. After the loop, if tool_media is non-empty, build the user content as [text label `Content returned by tool call(s) <ids>:`, ...tool_media, ...existing content_parts] and force array form (do not collapse to a string). This keeps all tool messages contiguous right after the assistant tool_calls message and creates the user message when the turn had no other blocks.

**Acceptance criteria.**
- A tool_result with `[{"type":"text","text":"a"},{"type":"text","text":"b"}]` becomes a tool message with content 'a\nb'.
- A tool_result containing a base64 image becomes a tool message whose content contains no base64 data, followed by one user message with an image_url part holding the data URL.
- A tool_result containing only an image yields non-empty tool content (placeholder text).
- Several tool_results in one user turn produce consecutive tool messages, then one user message holding all media followed by the turn's own text parts.
- `is_error: true` produces tool content starting with 'Error: '.
- An image block with a url source becomes image_url.url equal to that URL.
- A base64 PDF document becomes a `file` content part; a text-source document becomes a text part.
- String tool_result content is unchanged (test_anthropic_to_openai_tool_result passes) and all existing transform.rs tests pass.

**Test plan.** transform.rs tests: test_tool_result_text_array_flattened, test_tool_result_image_moved_to_user_message, test_tool_result_image_only_has_placeholder_text, test_multiple_tool_results_keep_tool_messages_contiguous, test_tool_result_is_error_marked, test_image_url_source, test_document_base64_to_file_part, test_document_text_source. Run `cd src-tauri && cargo test --lib -- proxy::providers::transform` and `cargo clippy --lib --tests -- -D warnings`.

**Risks.** A provider that rejects `file` parts now returns 400 where it previously answered without the PDF (documents are not covered by the media fallback); the Codex→Chat bridge already emits the same part, so behavior becomes consistent; mention in the PR. Images keep the existing media_sanitizer fallback because it runs on the Anthropic body before conversion (forwarder.rs:1331-1338) and recurses into tool_result content (media_sanitizer.rs:115-124). For Copilot, X-Initiator is derived from the Anthropic body before transform, so the extra user message does not change premium-request classification. Different function from PXT-02/PXT-17 (openai_to_anthropic) in the same file.

**Review notes.** Both lenses verified transform.rs:418-423, 386-399, 446 and the safety of the pre-transform media fallback. Took design lens's precise helper signatures, media-only placeholder and insertion point; kept evidence lens's Codex-bridge precedent for `file` parts.

#### PXT-06

**Flatten array-valued function_call_output into Chat tool text and forward its images as a user message (Codex→Chat)**

- Type: fix · Priority: P2 · Effort: M · Review value 3/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B05 (L1_pxt) · Status: planned
- Files: `src-tauri/src/proxy/providers/transform_codex_chat.rs`, `src-tauri/src/proxy/media_sanitizer.rs`

**Problem.** Codex sends `function_call_output.output` as an array of `input_text`/`input_image` items for image-producing tools (view_image, MCP screenshots). transform_codex_chat.rs:634-639 converts any non-string output with `Some(v) => canonical_json_string(v)`, so the Chat tool message receives the raw JSON, including the full base64 data URL, as text: it wastes context, often overflows it, and the model never sees the image. The same file already has a correct part converter, responses_content_to_chat_content (transform_codex_chat.rs:975-1057), mapping input_text, input_image and input_file to Chat parts, but the tool-output branch does not use it. Moving images into real image parts needs the media fallback to see them: the reactive unsupported-image retry checks `contains_image_blocks(provider_body)` on the Responses-format body (forwarder.rs:186-194), and media_sanitizer::responses_input_item_has_image_blocks / replace_images_in_responses_input_item (media_sanitizer.rs:190-222) only inspect `input_image` items and `content` arrays, never a function_call_output `output` array.

**Proposal.** 1. transform_codex_chat.rs, `function_call_output` arm: when `output` is an array, convert it with responses_content_to_chat_content("user", output). If the result is a string, use it as tool content. If it is an array, join its text parts with "\n" for the tool content and move image_url/file/input_audio parts into a new `pending_tool_media: &mut Vec<Value>` parameter threaded next to pending_tool_calls. If the joined text is empty, use `[tool returned N attachment(s); see the next user message]`. Plain string outputs keep canonicalize_json_string_if_parseable.
2. Add `fn flush_pending_tool_media(messages: &mut Vec<Value>, media: &mut Vec<Value>)` that pushes one `{"role":"user","content":[{"type":"text","text":"Content returned by tool calls:"}, ...media]}`. Call it at the start of append_responses_item_as_chat_message for any item type other than function_call_output / custom_tool_call_output / tool_search_output, and at end of input before the final flush_pending_tool_calls, so tool messages stay contiguous after the assistant tool_calls message.
3. media_sanitizer.rs: in responses_input_item_has_image_blocks and replace_images_in_responses_input_item also inspect `item["output"]` when it is an array (reuse content_has_image_blocks / replace_images_in_content_with_text_type with text type "input_text"), so both the proactive text-only replacement and the reactive retry cover tool-output images.
4. Leave custom_tool_call_output and tool_search_output unchanged.

**Acceptance criteria.**
- A function_call_output with `[{"type":"input_text","text":"ok"}]` becomes a tool message with content 'ok'.
- A function_call_output with an input_image produces a tool message without base64 text, followed by a user message that has an image_url part with the same data URL.
- Two consecutive outputs with images produce two contiguous tool messages and then a single user message holding both images, placed before the next assistant/user message.
- media_sanitizer::contains_image_blocks returns true for a Responses body whose only image is inside function_call_output.output, and replace_image_blocks_with_marker replaces it with an input_text marker.
- Existing transform_codex_chat and media_sanitizer tests pass.

**Test plan.** transform_codex_chat.rs tests (via responses_to_chat_completions): responses_function_call_output_text_array_flattened, responses_function_call_output_image_forwarded_as_user_message, responses_parallel_outputs_with_images_keep_tool_messages_contiguous. media_sanitizer.rs tests: detects_image_inside_function_call_output_array, replaces_image_inside_function_call_output_array. Run `cd src-tauri && cargo test --lib -- proxy::providers::transform_codex_chat proxy::media_sanitizer` and `cargo clippy --lib --tests -- -D warnings`.

**Risks.** Text-only Chat models now receive real image parts; the proactive and (with step 3) reactive media fallbacks cover them. media_sanitizer.rs is shared with the Claude path and may be touched by proxy-core tickets (e.g. PXC-19); the change is additive (two functions gain an `output` traversal).

**Review notes.** Both lenses independently found that the reactive image retry would not see images moved out of function_call_output.output and added media_sanitizer.rs. Took design lens's exact flush points and media-only placeholder.

#### PXT-07

**Fail closed in the Gemini→Anthropic stream: error events, truncation detection, usage-only chunks and one shared finishReason mapper**

- Type: fix · Priority: P1 · Effort: M · Review value 4/5, confidence 3/5 (evidence lens: revise, design lens: revise)
- Batch: B04 (L1_pxt) · Status: planned
- Files: `src-tauri/src/proxy/providers/streaming_gemini.rs`, `src-tauri/src/proxy/providers/transform_gemini.rs`

**Problem.** create_anthropic_sse_stream_from_gemini disguises failures as successful turns, against the v3.17 rule that a truncated stream is reported as incomplete rather than as success. (1) After the loop it always emits message_delta + message_stop with `map_finish_reason(latest_finish_reason, ...)` (streaming_gemini.rs:555-572). If the upstream closes without any finishReason (a truncated stream), the turn is reported as `end_turn`. Compare streaming_responses.rs:1481-1533, which reports text-only truncation as max_tokens and tool/reasoning truncation as a stream_truncated error, and streaming.rs, which emits no success terminal events at all on truncation (test streaming.rs:1201-1213). (2) An in-band `{"error":{"code":503,"status":"UNAVAILABLE",...}}` SSE payload has no candidates, so it is ignored (only message_start is emitted, :308-321) and the stream ends as an empty successful end_turn. (3) A transport error is propagated as `yield Err(std::io::Error::other(..)); return;` (streaming_gemini.rs:405-408), which aborts the HTTP body with no Anthropic `error` event, unlike streaming.rs:629-643. (4) latest_usage is set only on the first chunk (`if latest_usage.is_none()`, :304-306) or inside the candidate branch (:339-341), so a trailing usage-only chunk is ignored and output tokens are under-counted. (5) There are two different finishReason mappers: streaming_gemini.rs:18-33 maps any unknown reason to `tool_use` when tools exist and never warns; transform_gemini.rs:1142-1167 maps unknown reasons to `end_turn` and warns. The same upstream reply (e.g. finishReason 'OTHER' with a functionCall) gets different stop_reasons streamed and non-streamed. Neither handles IMAGE_SAFETY or MALFORMED_FUNCTION_CALL, which currently become an empty successful end_turn. (6) `[DONE]` breaks only the inner block loop (:283-285), so later blocks are still processed.

**Proposal.** 1. transform_gemini.rs: add `pub(crate) enum GeminiStop { Reason(&'static str), Failure(String) }` and `pub(crate) fn gemini_stop_reason(reason: Option<&str>, has_tool_use: bool, has_output: bool, blocked: bool) -> GeminiStop`. blocked -> refusal; SAFETY/RECITATION/SPII/BLOCKLIST/PROHIBITED_CONTENT/IMAGE_SAFETY -> refusal; MAX_TOKENS -> max_tokens; STOP/FINISH_REASON_UNSPECIFIED/None -> tool_use if has_tool_use else end_turn; MALFORMED_FUNCTION_CALL/UNEXPECTED_TOOL_CALL/TOO_MANY_TOOL_CALLS with !has_output -> Failure("Gemini finished with <reason>"); any other value -> log::warn! and tool_use/end_turn. Replace both map_finish_reason functions with it; in gemini_to_anthropic a Failure returns ProxyError::TransformError.
2. Stream: before candidate handling, if the payload has a non-null top-level `error`, emit only `event: error` (no message_start needed before an error event) with type RESOURCE_EXHAUSTED/429 -> rate_limit_error, UNAVAILABLE/503 -> overloaded_error, else api_error, message = error.message, then stop (no message_delta/message_stop, no shadow record).
3. Err branch: emit an Anthropic error event `{"type":"error","error":{"type":"stream_error","message":"Stream error: ..."}}` as Ok bytes and stop, mirroring streaming.rs:629-643.
4. EOF without any finishReason and not blocked by promptFeedback.blockReason: no visible text and no tool calls -> error event type stream_truncated; tool calls exist -> error event stream_truncated (arguments may be partial); only text -> close blocks and emit message_delta(max_tokens) + message_stop. A gemini_stop_reason Failure also yields an error event. Record the shadow turn only when the stream finishes successfully.
5. Update latest_usage from every chunk that carries usageMetadata (drop the `is_none` guard and the candidate-only update).
6. Make `[DONE]` end the outer read loop (flag).

**Acceptance criteria.**
- A stream whose only chunk has text 'Hel' and no finishReason ends with message_delta(stop_reason max_tokens), not end_turn.
- A stream with no candidates followed by EOF yields an `error` event of type stream_truncated and no message_stop.
- A stream with only promptFeedback.blockReason (no candidates) still yields the existing 'Request blocked by Gemini safety filters' text and stop_reason refusal (not a truncation error).
- An in-band `{"error":{"code":503,"status":"UNAVAILABLE","message":"m"}}` chunk yields an `error` event of type overloaded_error, with no message_stop and no shadow record.
- An upstream transport error yields an Anthropic `error` event and every stream item is Ok.
- A trailing usage-only chunk updates message_delta usage.
- finishReason OTHER with a functionCall maps to tool_use in both gemini_to_anthropic and the stream.
- finishReason MALFORMED_FUNCTION_CALL with no parts produces an error (stream: error event; non-stream: TransformError), not an empty end_turn.
- All existing streaming_gemini.rs and transform_gemini.rs tests pass (their fixtures already end with finishReason STOP).

**Test plan.** streaming_gemini.rs tests (collect_stream_output helper / futures::executor::block_on): truncated_text_stream_reports_max_tokens, empty_truncated_stream_reports_error, blocked_prompt_without_candidates_still_refuses, inband_error_payload_emits_error_event, transport_error_emits_error_event (stream of [Ok(chunk), Err(io::Error)]), trailing_usage_only_chunk_updates_usage, malformed_function_call_reports_error, done_sentinel_stops_reading. transform_gemini.rs tests: stop_reason_parity_for_other_with_tool, image_safety_maps_refusal, malformed_function_call_non_stream_errors. Run `cd src-tauri && cargo test --lib -- proxy::providers::streaming_gemini proxy::providers::transform_gemini` and `cargo clippy --lib --tests -- -D warnings`.

**Risks.** Relays that never send finishReason would now see max_tokens/stream_truncated instead of end_turn; real Gemini always sends it on the last candidate chunk, and this matches streaming_responses.rs. Same files as PXT-08 (different functions) and PXT-09 (depends on this; both edit gemini_to_anthropic and the stream body). PXT-15 later migrates encode_sse in streaming_gemini.rs. Top of the M range; keep refactors out.

**Review notes.** Both lenses verified all six points. Evidence lens wins on the fact that streaming.rs emits nothing on truncation (it does not emit max_tokens); used its comparison text and promptFeedback.blockReason criterion. Took design lens's gemini_stop_reason signature (has_output), stream_error type for transport errors and shadow-recording rule. Value 4: MALFORMED_FUNCTION_CALL and in-band 503s are common real Gemini outcomes currently shown as success.

#### PXT-08

**Forward images, documents and is_error from Anthropic tool_result to Gemini as inlineData parts and an error response**

- Type: fix · Priority: P2 · Effort: S · Review value 3/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B04 (L1_pxt) · Status: planned
- Files: `src-tauri/src/proxy/providers/transform_gemini.rs`

**Problem.** normalize_tool_result_response (transform_gemini.rs:727-746) handles array tool results badly. If any text block exists, the text is joined and every image is silently dropped. If there is no text, for example a Claude Code Read of a screenshot, the raw Anthropic blocks including the base64 data are embedded as JSON in `functionResponse.response.content` (`json!({ "content": Value::Array(blocks.clone()) })`, :738), so the model receives megabytes of base64 as structured data and cannot see the image. `is_error` is ignored in the tool_result arm (transform_gemini.rs:680-718), although Gemini documents an `error` key in functionResponse.response for failures. Top-level image/document blocks are already converted to inlineData parts in convert_message_content_to_parts (transform_gemini.rs:591-630), so the conversion logic exists.

**Proposal.** 1. Extract the existing base64 image/document -> `{"inlineData":{"mimeType":mt,"data":data}}` code of convert_message_content_to_parts (transform_gemini.rs:591-630) into `fn anthropic_media_to_inline_data(block: &Value) -> Option<Value>` (None for non-base64 sources) and reuse it for top-level blocks, keeping their current TransformError for non-base64 sources.
2. Replace normalize_tool_result_response with `fn tool_result_to_gemini(content: Option<&Value>, is_error: bool) -> (Value, Vec<Value>)`. Response: `{"content": text}` normally and `{"error": text}` when is_error (text = string content, or text parts joined with "\n"; an empty text with media becomes `[attachment(s) follow]`). Extra parts: base64 image and document blocks -> inlineData via the helper; url-source media -> text note in the response text (`[image: <url>]`); any other block -> canonical_json_string appended to the text.
3. In convert_message_content_to_parts (tool_result arm) collect the extra parts into a local `pending_media` and append them right after the last functionResponse of the contiguous tool_result run (flush when the next block is not a tool_result, and at the end of the message), never between functionResponse parts.
4. String and text-only content produce exactly today's output, so shadow/replay tests do not change.

**Acceptance criteria.**
- A tool_result with only a base64 image produces a functionResponse whose `response` contains no base64, followed by an inlineData part carrying the same data and mimeType.
- A tool_result with text and an image keeps both: text in response.content and the image in an inlineData part.
- Two tool_results with images in one user message produce [functionResponse, functionResponse, inlineData, inlineData].
- `is_error: true` produces `response.error` instead of `response.content`.
- String and text-only tool results produce byte-identical output to today; existing transform_gemini tests (functionResponse name and id resolution) pass.

**Test plan.** transform_gemini.rs tests: tool_result_image_becomes_inline_data_part, tool_result_text_and_image_preserved, parallel_tool_results_media_after_function_responses, tool_result_is_error_uses_error_key, tool_result_document_inline_data. Run `cd src-tauri && cargo test --lib -- proxy::providers::transform_gemini` and `cargo clippy --lib --tests -- -D warnings`.

**Risks.** Some older Gemini models may ignore images in this position, which is still better than base64 text. The media_sanitizer fallback runs on the Anthropic body before transform and recurses into tool_result content, so text-only fallback still works. Same file as PXT-07/PXT-09 but different functions; PXC-09 (proxy core) touches tool-schema-hint plumbing, not these functions.

**Review notes.** Both verified normalize_tool_result_response (images dropped / base64 embedded) and ignored is_error. Function name corrected from code: convert_message_content_to_parts (design lens wrote convert_message_to_parts). Merged evidence lens's helper reuse with design lens's placement rule and placeholder text.

#### PXT-10

**Add a cross-converter streaming conformance test harness (protocol invariants and rechunking invariance)**

- Type: test · Priority: P2 · Effort: M · Review value 3/5, confidence 4/5 (evidence lens: revise, design lens: accept)
- Batch: B06 (L1_pxt) · Status: planned
- Files: `src-tauri/src/proxy/providers/stream_conformance_tests.rs`, `src-tauri/src/proxy/providers/mod.rs`

**Problem.** There are five stream converters (streaming.rs, streaming_responses.rs, streaming_gemini.rs, streaming_codex_chat.rs, streaming_codex_anthropic.rs) with 86 example-based tests between them. None checks protocol invariants generically or varies chunk boundaries; multi-byte splitting is tested only at hand-picked offsets (e.g. streaming.rs:928-966). This is why lifecycle bugs slip through, such as the bare message_stop on [DONE] (streaming.rs:188-206) and out-of-order content_block_start indices (streaming.rs:383-397).

**Proposal.** Create `src-tauri/src/proxy/providers/stream_conformance_tests.rs`, registered as `#[cfg(test)] mod stream_conformance_tests;` in providers/mod.rs. Contents: (1) `fn assert_anthropic_lifecycle(events: &[Value])`: first event is message_start unless the stream is a single error event; content_block_start indices contiguous from 0 and strictly increasing; deltas only target started, unstopped blocks and the delta kind matches the block type (text_delta<->text, thinking_delta/signature_delta<->thinking, input_json_delta<->tool_use); every block stopped before the single message_delta, message_stop last; or the stream ends with an `error` event and nothing after it. (2) `fn assert_responses_lifecycle(events: &[Value])`: response.created first; every output_item.added has a matching output_item.done with the same output_index; output_index values unique; exactly one of response.completed / response.incomplete / response.failed, last. (3) `fn rechunk_variants(bytes: &[u8]) -> Vec<Vec<Bytes>>`: one chunk, 1-byte chunks, and 2-way splits — every offset when the fixture is <= 512 bytes, otherwise a deterministic set of <= 128 offsets that always includes every offset inside a multi-byte UTF-8 character and the offsets around each `\n\n` / `\r\n\r\n` delimiter. For each converter (create_anthropic_sse_stream, create_anthropic_sse_stream_from_responses, create_anthropic_sse_stream_from_gemini(stream, None, None, None, None), create_responses_sse_stream_from_chat, create_responses_sse_stream_from_anthropic) and each fixture, output must be byte-identical across variants after normalizing ids matching Gemini's synthesized-id prefix (transform_gemini.rs:32-40), and must satisfy the lifecycle checker. Drive converters with futures::executor::block_on (already used in streaming_gemini tests). (4) Fixture corpus (<= ~1.5 KB each, at least 5 per input protocol): plain text, reasoning->text, text->parallel tools, tool arguments containing multi-byte UTF-8, CRLF delimiters. Only fixtures that pass on current code go in now (e.g. streaming.rs fixtures end with finish_reason + [DONE]); fix tickets add their regression fixtures here once this has merged.

**Scope amendment (selection chair).** PXT-04 (tool_use blocks in monotonic index order) is not in this phase. Do not add Chat->Anthropic fixtures with several or out-of-order tool-call slots; if added, mark them #[ignore = "needs PXT-04"], because assert_anthropic_lifecycle requires strictly increasing content_block_start indices. Land the harness early with fixtures that already pass. Each streaming fix in this phase (PXT-R1/01/02/03/05/07/R2/13) adds its regression fixture once it lands.

**Acceptance criteria.**
- The harness runs all five converters over at least five fixtures each, with every rechunk variant.
- The invariant checkers have negative self-tests that feed hand-made invalid sequences (out-of-order start, delta after stop, missing message_stop, events after error) and assert a panic (#[should_panic]).
- `cargo test --lib proxy::providers::stream_conformance_tests` passes in under 10 seconds in a debug build.

**Test plan.** This ticket is the tests. Run `cd src-tauri && cargo test --lib proxy::providers::stream_conformance_tests` and `cargo clippy --lib --tests -- -D warnings`.

**Risks.** 2-way splits multiply converter runs, hence the bounded fixture size and offset sampling. Gemini synthesized ids are random and must be normalized. Fixtures that hit known bugs (PXT-01/02/04/07) must not be added until those land. providers/mod.rs also gets one-line edits from PXT-15 and PXT-19 (trivial merges). Schedule early: it is the safety net for the streaming fix chain.

**Review notes.** Both lenses verified the five entry points and that Gemini ids are the only nondeterminism. Evidence lens wins on facts (86 existing tests, not ~60) and the bounded split strategy for the 10 s budget; design lens's exact constructor list kept. Test-only, new file.

#### PXT-11

**Remove quadratic copying of thinking text in the Anthropic→Responses stream converter**

- Type: perf · Priority: P2 · Effort: S · Review value 2/5, confidence 5/5 (evidence lens: revise, design lens: revise)
- Batch: B05 (L1_pxt) · Status: planned
- Files: `src-tauri/src/proxy/providers/streaming_codex_anthropic.rs`

**Problem.** In handle_content_block_delta, every `thinking_delta` runs `block.accum.push_str(text); block.source_block["thinking"] = json!(block.accum);` (streaming_codex_anthropic.rs:310-318). That copies the whole accumulated thinking string into a new JSON string on every delta, which is O(n^2): a 60 KB thinking block in about 3,000 deltas copies roughly 90 MB per request. The assignment is redundant because close_block overwrites the same field from `text` (:412-415) before it is used, and nothing else reads source_block["thinking"]. Every delta also clones `item_id` (:286).

**Proposal.** 1. Delete the per-delta `block.source_block["thinking"] = json!(block.accum);` line (close_block already sets it).
2. In handle_content_block_delta stop cloning item_id per delta: copy `output_index`, then build events with `&block.item_id` inside each match arm (the Read/custom-tool early return only needs `block.name`, so borrow `self.tool_context` before taking `block`, or compute that check into a local bool first).
3. Leave close_block as is: has_substantive_output (:447-454) reads block.accum for unsigned thinking blocks whose reasoning item is None (:416-420), so accum must not be taken; the remaining one-time clones there are O(n).

**Acceptance criteria.**
- The final reasoning item for a 2,000-delta thinking block contains the exact concatenated text and the signature (encrypted_content round-trips).
- A stream with a single unsigned thinking block that is then truncated is still reported as incomplete (has_substantive_output unchanged).
- No per-delta assignment to source_block["thinking"] and no per-delta item_id clone remain.
- All existing streaming_codex_anthropic tests pass unchanged.

**Test plan.** streaming_codex_anthropic.rs tests: test_long_thinking_stream_reasoning_item_text (2,000 thinking_delta events plus a signature_delta; assert the response.completed reasoning item's summary text equals the concatenation and its encrypted_content decodes via decode_anthropic_thinking_block to the same thinking and signature), test_unsigned_thinking_then_truncation_is_incomplete. Run `cd src-tauri && cargo test --lib -- proxy::providers::streaming_codex_anthropic` and `cargo clippy --lib --tests -- -D warnings`.

**Risks.** Low: removes a redundant write and a per-delta clone. No other ticket in this area touches this file.

**Review notes.** Both lenses verified the O(n^2) assignment and both removed the unsafe mem::take of accum. Took design lens's trimmed scope (no close_block changes) plus evidence lens's unsigned-thinking regression test.

#### PXT-13

**Stream inline <think> reasoning incrementally in the Chat→Responses converter instead of buffering until </think>**

- Type: fix · Priority: P2 · Effort: M · Review value 3/5, confidence 4/5 (evidence lens: accept, design lens: revise)
- Batch: B01 (L1_pxt) · Status: planned
- Files: `src-tauri/src/proxy/providers/streaming_codex_chat.rs`, `src-tauri/src/proxy/providers/codex_chat_common.rs`

**Problem.** For models that put reasoning inline (`<think>...</think>` in `content`, e.g. MiniMax, or vLLM/Ollama without a reasoning parser), InlineThinkMode::Reasoning appends every delta to `inline_think.buffer` (streaming_codex_chat.rs:199-203) and drain_complete_inline_think (:206-224) calls split_leading_think_block on the whole buffer, which runs `text[body_start..].find("</think>")` (codex_chat_common.rs:211-227) and returns None until the close tag arrives. Codex therefore receives no reasoning events while the model thinks (possibly minutes) and then everything in one burst; during that time nothing is sent after response.created, which can hit Codex's stream idle timeout. Each delta also rescans the whole buffer (quadratic in the think section). Separately, when `</think>` is the last thing in a delta, the answer separator ("\n\n") arriving in the next delta is passed through unstripped, because after drain_complete_inline_think switches to InlineThinkMode::Text, push_content_delta forwards deltas verbatim (:176-180).

**Proposal.** Add to codex_chat_common.rs: `pub(crate) enum ThinkPiece { Reasoning(String), Text(String) }` and `pub(crate) struct InlineThinkSplitter { state: Detecting|Reasoning|AfterClose|Text, buf: String, held_ws: String }` with `push(&mut self, delta: &str) -> Vec<ThinkPiece>` and `finish(&mut self) -> Vec<ThinkPiece>`. Detecting: reuse leading_think_prefix_decision semantics (move it to codex_chat_common). Reasoning: search `</think>` only in the unconsumed tail starting at `consumed.saturating_sub(7)` rounded down to a char boundary; emit reasoning text immediately except (a) a trailing suffix that is a prefix of `</think>` (<= 7 bytes) and (b) trailing whitespace (held so the concatenation equals today's `.trim()` result); drop leading whitespace after `<think>` once. AfterClose: strip answer-separator chars (`\r\n\t `) across deltas until the first other char, then switch to Text. Text: pass through. finish(): flush held reasoning (unclosed think -> reasoning, trimmed) or held Detecting text. In streaming_codex_chat.rs replace InlineThinkState, push_content_delta's buffering, drain_complete_inline_think and flush_inline_think_at_boundary with the splitter: Reasoning pieces -> push_reasoning_delta; first Text piece -> finalize_reasoning then push_text_delta; tool_calls / [DONE] / finalize -> splitter.finish(). Keep split_leading_think_block for the non-streaming path (transform_codex_chat.rs:1391, 1405).

**Acceptance criteria.**
- Deltas '<thi','nk>\nAB','C</th','ink>\n\nanswer' produce at least one response.reasoning_summary_text.delta before the close tag arrives, a final reasoning item text 'ABC', and output text 'answer', with no '<think>' or '</think>' in any event.
- Deltas '<think>x</think>' then '\n\nanswer' produce output text 'answer' (separator stripped across deltas).
- Concatenating all Reasoning pieces equals split_leading_think_block's trimmed reasoning for the same full input, for the close tag split at every byte offset.
- Non-think content is forwarded unchanged apart from the Detecting hold-back of at most 7 bytes.
- converts_inline_think_chat_sse_to_reasoning_without_leaking_tags and all other existing streaming_codex_chat tests pass.

**Test plan.** codex_chat_common.rs tests (create `#[cfg(test)] mod tests` if no earlier ticket has): splitter_streams_reasoning_before_close, splitter_close_tag_split_at_every_offset (loop over offsets, compare with split_leading_think_block), splitter_multibyte_adjacent_to_tag (CJK reasoning with tag split next to it), splitter_strips_separator_across_deltas, splitter_non_think_text_passthrough, splitter_unclosed_think_flushes_as_reasoning_on_finish. streaming_codex_chat.rs: inline_think_reasoning_streams_incrementally. Run `cd src-tauri && cargo test --lib -- proxy::providers::codex_chat_common proxy::providers::streaming_codex_chat` and `cargo clippy --lib --tests -- -D warnings`.

**Risks.** Reasoning events are emitted earlier; final content is unchanged except the separator fix. Whitespace trimming must match `.trim()`; covered by the offset property test. codex_chat_common.rs is also edited by PXT-R1 and PXT-02 (separate append-only functions; whoever lands first creates the tests module). streaming_codex_chat.rs handle_chat_chunk is also edited by PXT-R2 (message-shaped chunks) and the stream loop by PXT-R1. PXT-17 reuses the splitter.

**Review notes.** Both verified the buffer-until-close behaviour. Retyped perf -> fix per design lens (the user-visible effect is no reasoning events and possible idle timeout; CPU cost is minor). Verified in code the design lens's extra finding: after drain_complete_inline_think switches to Text mode, a separator in the next delta is forwarded verbatim (streaming_codex_chat.rs:176-180), so AfterClose state is added.

#### PXT-19

**Remove the dead providers/models module and unused ProviderType helpers, and deduplicate Claude provider-type detection**

- Type: refactor · Priority: P3 · Effort: S · Review value 2/5, confidence 4/5 (evidence lens: accept, design lens: revise)
- Batch: B06 (L1_pxt) · Status: planned
- Files: `src-tauri/src/proxy/providers/models/mod.rs`, `src-tauri/src/proxy/providers/models/anthropic.rs`, `src-tauri/src/proxy/providers/models/openai.rs`, `src-tauri/src/proxy/providers/mod.rs`

**Problem.** (1) providers/models/ (anthropic.rs 106 lines and openai.rs 115 lines, both `#![allow(dead_code)]`) defines AnthropicRequest, OpenAIRequest and related types that nothing in src/ or tests/ references; it is only declared by `pub mod models;` (providers/mod.rs:27); the transforms use serde_json::Value throughout. (2) ProviderType::needs_transform (mod.rs:94-102), default_endpoint (:105-118) and get_adapter_for_provider_type (:253-265) are `#[allow(dead_code)]` and used only by their own tests (mod.rs:289-330). (3) ProviderType::from_app_type_and_config duplicates the Claude branch of ClaudeAdapter::provider_type (claude.rs:457-490): the Copilot, CodexOAuth, OpenRouter and bearer_only checks are written twice (mod.rs:124-188). forwarder.rs:546 uses this copy to decide whether the signature rectifier applies, so the two can drift silently; its `#[allow(dead_code)]` (mod.rs:122) is stale.

**Proposal.** 1. Delete src-tauri/src/proxy/providers/models/ and `pub mod models;` (mod.rs:27).
2. Delete ProviderType::needs_transform, ProviderType::default_endpoint, get_adapter_for_provider_type and their tests; drop now-unused imports (e.g. CHATGPT_CODEX_BASE_URL if unused).
3. Make the AppType::Claude | AppType::ClaudeDesktop arm of from_app_type_and_config return `ClaudeAdapter::new().provider_type(provider)` and remove its stale `#[allow(dead_code)]`. Keep the AppType::Gemini arm as is (GeminiAdapter's extract_auth vs extract_key_raw may differ for JSON credentials).
4. Add one parity test asserting from_app_type_and_config == ClaudeAdapter::provider_type for: copilot meta, copilot base_url, codex_oauth meta, openrouter base_url, bearer_only (settings and env), gemini_native with ya29 key, plain Anthropic.

**Scope amendment (selection chair).** This ticket owns deleting src-tauri/src/proxy/providers/models and the dead ProviderType helpers. QA-20 is not in this phase; if it is picked later, it drops its step 3. The one-line edits to providers/mod.rs collide only with PXT-10's mod registration, which is a trivial merge.

**Acceptance criteria.**
- `cargo check` and `cargo clippy --lib --tests -- -D warnings` pass; no `#[allow(dead_code)]` remains on the removed or delegated items.
- test_provider_type_detection (claude.rs), the from_app_type_* tests in mod.rs and the new parity test pass.
- `grep -rn "providers::models" src-tauri/src` finds nothing.

**Test plan.** Run `cd src-tauri && cargo test --lib -- proxy::providers` and `cargo clippy --lib --tests -- -D warnings`.

**Risks.** forwarder.rs:546 uses from_app_type_and_config for rectifier gating; the parity test guards against behavior change (forwarder only tests for Claude|ClaudeAuth). CROSS-AREA DUPLICATE: QA-20 also deletes proxy/providers/models; QA-20 states that if PXT-19 is selected its models-directory step is dropped, so PXT-19 owns that deletion. providers/mod.rs also gets one-line mod edits from PXT-10 and PXT-15 (trivial merges).

**Review notes.** Both verified the dead code and the duplicated Claude detection. Took design lens's narrower proposal (leave Gemini arm, remove stale allow, add parity test). Cross-area overlap with QA-20 (models deletion) resolved in favour of PXT-19 owning it, as QA-20 itself proposes.

### SVP — Proxy service & provider service

#### SVP-R1

**Stop app exit (and ephemeral-port start) from overwriting Codex/Gemini/Grok per-app retry and timeout settings with Claude's values**

- Type: fix · Priority: P1 · Effort: S · Review value 4/5, confidence 5/5 (evidence lens: accept, design lens: accept)
- Batch: B10 (L3_svp) · Status: planned
- Files: `src-tauri/src/services/proxy.rs`, `src-tauri/src/database/dao/proxy.rs`

**Problem.** stop_with_restore_keep_state step 3 (services/proxy.rs:1348-1353) does `if let Ok(mut config) = self.db.get_proxy_config().await { config.live_takeover_active = false; let _ = self.db.update_proxy_config(config).await; }`. get_proxy_config reads only the Claude row (dao/proxy.rs:419-430: `... FROM proxy_config WHERE app_type = 'claude'`), and update_proxy_config (dao/proxy.rs:459-485) has NO WHERE clause: `UPDATE proxy_config SET listen_address = ?1, listen_port = ?2, max_retries = ?3, enable_logging = ?4, streaming_first_byte_timeout = ?5, streaming_idle_timeout = ?6, non_streaming_timeout = ?7` for every row. It does not even write live_takeover_active, so the step's stated purpose is void. cleanup_before_exit (lib.rs:1688-1713) calls stop_with_restore_keep_state on every quit while any app is taken over, so each quit silently replaces the Codex/Gemini/Grok Build max_retries and the three timeouts with Claude's (seeded defaults differ: claude 6/90/180/600 vs codex 3/60/120/600, gemini 5/60/120/600, dao/proxy.rs:362-410), discarding values users tuned per app in AutoFailoverConfigPanel. persist_ephemeral_listen_port_if_needed (proxy.rs:574-589) uses the same all-rows write when listen_port == 0, clobbering the same columns on start(). Note: listen_port == 0 is not settable from the UI (ProxyPanel enforces 1024-65535), so the ephemeral-port clobber is defensive (tests/dev) while the exit-path clobber hits every user who quits with takeover active.

**Proposal.** 1) Delete step 3 of stop_with_restore_keep_state (keep the remaining steps and numbering comments consistent).
2) DAO: add `pub async fn update_listen_port(&self, port: u16) -> Result<(), AppError>` = `UPDATE proxy_config SET listen_port = ?1, updated_at = datetime('now')` (global field, all rows, like update_global_proxy_config does).
3) persist_ephemeral_listen_port_if_needed: call update_listen_port(actual_port) instead of update_proxy_config(resolved_config).
No migration (lost values cannot be recovered); Database::update_proxy_config stays for its remaining callers (tests' use_ephemeral_proxy_port).
4) Fix the doc comment of Database::update_proxy_config to state it overwrites the global AND tuning columns of every row from a Claude-row-sourced ProxyConfig (legacy; tests only after this ticket and SVP-18).

**Acceptance criteria.**
- With codex row tuned (max_retries=1, streaming_first_byte_timeout=33, streaming_idle_timeout=44, non_streaming_timeout=55) and a Claude backup + taken-over live, stop_with_restore_keep_state leaves the codex row values and the claude row values unchanged
- With listen_port=0, start() persists the OS-assigned port to every row's listen_port but leaves every row's max_retries/timeouts unchanged
- Existing tests start_with_takeover_ephemeral_port_writes_actual_live_url (or its SVP-15 port) and the keep-state restore tests pass

**Test plan.** services/proxy.rs tests (#[tokio::test] #[serial], TempHome, Database::memory): `keep_state_restore_preserves_per_app_tuning` (call use_ephemeral_proxy_port FIRST if needed, then tune codex 1/33/44/55 and gemini 4/50/100/500 via db.update_proxy_config_for_app, seed claude settings.json + save_live_backup("claude", ..) + placeholder live, call stop_with_restore_keep_state, assert codex/gemini/grokbuild/claude tuning unchanged and Claude live restored). `ephemeral_port_persist_does_not_touch_per_app_tuning` (use_ephemeral_proxy_port, tune codex, start(), assert codex tuning unchanged and codex listen_port == running port). DAO unit test for update_listen_port in dao/proxy.rs `mod tests` (~line 906). Run `cd src-tauri && cargo test services::proxy -- --test-threads=1` and `cargo test --lib dao::proxy`.

**Risks.** None functional: the deleted step had no effect besides the clobber (update_proxy_config never writes live_takeover_active). No migration (already-lost values cannot be recovered). Overlaps SVP-02 (rewrites stop_with_restore_keep_state; lands after this) and SVP-15 (removes set_live_takeover_active calls nearby). SVP-18 deletes ProxyService::update_config, the other caller of persist_ephemeral_listen_port_if_needed (keep the helper; start() uses it).

**Review notes.** Duplicate new ticket: both lenses independently proposed SVP-R1 for the same bug; merged into one. Reconciler verified dao/proxy.rs:459-485 update_proxy_config has no WHERE clause and copies max_retries/timeouts from the claude row (get_proxy_config, 419-428) to every row, and stop_with_restore_keep_state step 3 (proxy.rs:1348-1353) calls it on every exit with takeover residue (lib.rs:1688-1713). Design title/AC used; evidence note on ephemeral-port reachability and doc-comment fix added.

#### SVP-01

**Roll back current-provider pointers when a normal switch (or add) fails to write live config, so the next switch cannot backfill the wrong provider**

- Type: fix · Priority: P1 · Effort: M · Review value 4/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B13 (L3_svp) · Status: planned
- Files: `src-tauri/src/services/provider/mod.rs`, `src-tauri/src/database/dao/providers.rs`, `src-tauri/tests/provider_service.rs`, `src-tauri/tests/provider_commands.rs`

**Problem.** ProviderService::switch_normal commits both current pointers before the live write: `crate::settings::set_current_provider(&app_type, Some(id))?;` (services/provider/mod.rs:2673) and `state.db.set_current_provider(app_type.as_str(), id)?;` (mod.rs:2676), then `write_live_with_common_config(state.db.as_ref(), &app_type, provider)?;` (mod.rs:2680). If the live write fails (e.g. Codex target without `auth` -> `AppError::Config("Codex 供应商配置缺少 'auth' 字段")` from live.rs write_live_snapshot, IO error, unwritable settings.json) the function returns Err but local+DB current already point at the failed target B while the live file still holds A's config. The next switch to any C then runs the backfill (mod.rs:2626-2667): `current_id` = B, `read_live_settings` returns A's live config, and `state.db.save_provider(app_type.as_str(), &current_provider)` (mod.rs:2657) overwrites B's stored settings with A's config -> silent credential/config loss for B. The existing test even documents the inconsistency instead of preventing it: tests/provider_commands.rs:653-664 (`current_id.is_none() || current_id.as_deref() == Some("invalid")`). ProviderService::add has the same shape: mod.rs:2125-2131 sets DB current then writes live with `?`, and uses DB `get_current_provider` instead of the effective (local-first) current, so with a local current set but DB is_current empty (after a cloud-sync import) adding a provider overwrites the live config of the provider the UI shows as current. Note: `auth` is enforced by validate_provider_settings on add/update (services/provider/mod.rs:3428-3460, test at mod.rs:690), so a Codex row without auth only arrives via import/sync; other realistic live-write failures are IO/permission errors, an invalid common-config snippet in build_effective_settings_with_common_config (live.rs:698-718), and Claude Desktop apply_provider errors (ClaudeDesktop also goes through switch_normal, mod.rs:522-524).

**Proposal.** 1) DAO (database/dao/providers.rs): add `pub fn clear_current_provider(&self, app_type: &str) -> Result<(), AppError>` = `UPDATE providers SET is_current = 0 WHERE app_type = ?1`.
2) ProviderService::switch_normal, non-additive branch only (OMO early-return and the backfill block stay as they are): before touching pointers capture `let prev_local = crate::settings::get_current_provider(&app_type);` and `let prev_db = state.db.get_current_provider(app_type.as_str())?;`. Keep the order local-set -> DB-set -> live write, but: if the DB set fails, restore the local pointer before returning; if `write_live_with_common_config` fails, call a new private helper `fn restore_current_pointers(state: &AppState, app_type: &AppType, prev_local: Option<&str>, prev_db: Option<&str>)` that runs `settings::set_current_provider(app_type, prev_local)` and `db.set_current_provider(app, prev)` / `db.clear_current_provider(app)` (None), logging any rollback failure with log::error!, then return the ORIGINAL write error. Mirrors hot_switch_provider_inner's rollback (services/proxy.rs:~2526-2560: local pointer restored from previous_local_provider_id when the DB write fails). Additive-mode apps (OpenCode/OpenClaw/Hermes) are untouched.
3) ProviderService::add, non-additive branch: replace `state.db.get_current_provider(..)?.is_none()` with `crate::settings::get_effective_current_provider(&state.db, &app_type)?.is_none()`; when it is None, write live FIRST (`write_live_with_common_config(..)?`) and only then `state.db.set_current_provider(..)?` (if the pointer write fails, current stays None so no later backfill can target the wrong provider).

**Acceptance criteria.**
- Codex: A valid and current (live written), B saved directly via db.save_provider without `auth`; ProviderService::switch(B) returns Err(AppError::Config(..auth..)); afterwards db.get_current_provider("codex") == Some("a") and ProviderService::current(&state, AppType::Codex) == "a"
- After that failed switch, switch(C) succeeds and db.get_provider_by_id("b","codex").settings_config is equal (serde_json::Value ==) to its value before the failed switch
- provider_commands.rs switch_provider_codex_missing_auth_returns_error_and_keeps_state asserts `current_id.is_none()` (the lax `|| == Some("invalid")` branch and the misleading comment are removed)
- add() of a Claude provider while local settings point at an existing provider X and DB is_current is empty leaves ~/.claude/settings.json byte-identical and DB current None
- All existing provider_service / provider_commands tests pass; cargo clippy --all-targets -- -D warnings clean

**Test plan.** tests/provider_service.rs (use support::{test_mutex, reset_test_fs, ensure_test_home, create_test_state}): `switch_failure_keeps_previous_current_and_does_not_corrupt_target_on_next_switch` (seed Codex A/C valid with auth+config, B = json!({"config": "..."}) via state.db.save_provider; ProviderService::switch(A) ok; switch(B) err; assert pointers == A; snapshot B; switch(C) ok; assert B unchanged). `add_respects_effective_current_provider` (save Claude provider x, `cc_switch_lib::update_settings(AppSettings { current_provider_claude: Some("x".into()), ..Default::default() })`, write a sentinel ~/.claude/settings.json, ProviderService::add(new provider, false); assert file content unchanged and state.db.get_current_provider("claude") == None). Tighten tests/provider_commands.rs:653-664 (lax `current_id.is_none() || == Some("invalid")` assert in switch_provider_codex_missing_auth_returns_error_and_keeps_state, test starts at line 620). Run `cd src-tauri && cargo test --test provider_service --test provider_commands` and `cargo clippy --all-targets -- -D warnings`.

**Risks.** add(): only the local-current/DB-empty divergence changes behaviour (it no longer hijacks live). Rollback must never run for additive apps. If the rollback itself fails we log and still return the original error (no worse than today). Overlap: dao/providers.rs also gets new fns from SVP-13/SVP-14 (adjacent additions only); mod.rs switch_normal/add are not edited by other tickets.

**Review notes.** Both lenses revise. Evidence facts adopted: P0->P1 because the missing-auth trigger only arrives via import/sync (validate_provider_settings rejects it on add/update); realistic triggers are IO/permission errors, an invalid common-config snippet and Claude Desktop apply errors. Design proposal/tests adopted: named DAO clear_current_provider, explicit rollback helper, add() writes live first, local current seeded via exported update_settings (settings::set_current_provider is crate-private).

#### SVP-02

**Release proxy takeover per app atomically: restore + delete backup under the app's switch lock, and fall back to SSOT when a backup is unparsable**

- Type: fix · Priority: P1 · Effort: M · Review value 3/5, confidence 3/5 (evidence lens: revise, design lens: revise)
- Batch: B10 (L3_svp) · Status: planned
- Files: `src-tauri/src/services/proxy.rs`
- Depends on: SVP-R1

**Problem.** All bulk release paths restore every app first and only delete backups if *all* apps succeeded: restore_live_configs (services/proxy.rs:1755-1777) joins errors, and callers bail with `self.restore_live_configs().await?;` before `delete_all_live_backups()` in stop_with_restore (proxy.rs:1299 vs 1319-1322), stop_with_restore_keep_state (1346) and recover_from_crash (2150 vs 2158-2161). So if e.g. Claude's restore fails but Codex/Gemini succeed, their (now stale) backups survive; on next launch lib.rs:1045-1058 sees `has_any_live_backup` and recover_from_crash re-writes those stale backups over whatever the user changed in Codex/Gemini while CC Switch was closed (e.g. `codex login`, manual config edits). Second, restore_live_config_for_app_with_fallback_inner (proxy.rs:1788) does `serde_json::from_str(&backup.original_config).map_err(|e| format!("解析 {app_type_str} 备份失败: {e}"))?` (proxy.rs:1802): a corrupt backup row (only possible via external DB edits/corruption, since backups are written with serde_json::to_string) aborts instead of using the SSOT/placeholder-cleanup fallbacks that the same function already implements, so recovery fails on every startup forever and the live file stays pointed at 127.0.0.1. Third, the bulk paths take the per-app switch lock only inside restore_live_config_for_app_with_fallback (proxy.rs:1779-1786) and release it before deleting backups, and disable_takeover_for_app_sync (proxy.rs:925-957) takes no lock at all, so a concurrent hot switch (failover or UI) can write a fresh backup/proxy live between restore and delete, leaving live on placeholders with no backup.

**Proposal.** 1) Add `async fn release_takeover_for_app_locked(&self, app: &AppType, clear_enabled: bool) -> Result<(), String>` (caller holds the app's switch lock): restore_live_config_for_app_with_fallback_inner(app)? -> db.delete_live_backup(app)? -> if clear_enabled { re-read row via get_proxy_config_for_app, set enabled=false, update_proxy_config_for_app }. Add `async fn release_takeover_for_app(&self, app, clear_enabled)` that acquires `self.switch_locks.lock_for_app(app.as_str())` and calls the locked variant.
2) Replace restore_live_configs with `async fn release_all_takeovers(&self, clear_enabled: bool) -> Result<(), String>` looping over [Claude, Codex, Gemini, GrokBuild], calling release_takeover_for_app for each and collecting errors (joined with "；"); a successful app's backup is deleted immediately even if another app fails.
3) stop_with_restore: stop() (warn on error) -> release_all_takeovers(true) -> clear_all_provider_health -> return the joined error if any. stop_with_restore_keep_state and recover_from_crash: release_all_takeovers(false) (enabled flags preserved for startup auto-restore) then the remaining steps. Drop delete_all_live_backups from these three paths (per-app deletion replaces it).
4) disable_takeover_for_app_sync: acquire `let _guard = futures::executor::block_on(self.switch_locks.lock_for_app(app_type.as_str()));` at the top; the body only calls *_inner/DB methods (no re-lock).
5) restore_live_config_for_app_with_fallback_inner: if `serde_json::from_str(&backup.original_config)` fails, log::warn and fall through to the SSOT/cleanup branch exactly like the existing placeholder-backup case (the caller then deletes the bad row).
6) restore_live_configs (proxy.rs:1755-1777) is still called by start_with_takeover (proxy.rs:647, 668); keep it (or make it delegate to release_all_takeovers' restore-only loop) until SVP-15 deletes that bulk path. If SVP-15 has already landed, delete restore_live_configs here.
7) Leave the set_live_takeover_active calls in these functions alone (SVP-15 removes them) and do not reintroduce stop_with_restore_keep_state's old step 3 (removed by SVP-R1, which lands first).

**Acceptance criteria.**
- With Claude and Gemini backups present and the Claude restore forced to fail, recover_from_crash returns Err; the Gemini backup row is deleted and ~/.gemini/.env no longer contains PROXY_MANAGED; the Claude backup row is retained
- A backup row containing invalid JSON no longer aborts restore: with placeholder live and current provider p1, live is rebuilt from p1 (SSOT) and the row is deleted
- disable_takeover_for_app_sync blocks while another holder owns lock_switch_for_test("claude") and completes after the guard is dropped
- stop_with_restore_keep_state leaves proxy_config.enabled untouched; stop_with_restore clears it only for apps that restored successfully
- Existing restore tests (restore_waits_for_hot_switch_and_restores_latest_backup, restore_falls_through_to_ssot_when_backup_is_proxy_placeholder) pass

**Test plan.** services/proxy.rs tests (#[tokio::test] #[serial], TempHome): `recover_from_crash_deletes_backups_of_apps_that_restored` (std::fs::create_dir_all(get_claude_settings_path()) so the Claude write fails even as root; seed Claude backup + Gemini backup + placeholder .env; assert outcomes above). `restore_with_unparsable_backup_falls_back_to_ssot` (db.save_live_backup("claude", "not json"), placeholder live, current provider p1). `disable_takeover_sync_waits_for_switch_lock` (multi_thread runtime: hold lock_switch_for_test, run disable_takeover_for_app_sync in tokio::task::spawn_blocking, assert not finished after 50ms via tokio::time::timeout, finished after drop). Run `cd src-tauri && cargo test services::proxy -- --test-threads=1`.

**Risks.** Behaviour change: partial success now deletes the successful apps' backups (intended). recover_from_crash still returns Err on any failure, so startup logging is unchanged. Deadlock risk: release_takeover_for_app_locked must only call *_inner methods. Overlaps: SVP-R1 (stop_with_restore_keep_state step 3), SVP-15 (removes set_live_takeover_active calls in the same functions), SVP-20 (tests disable_takeover_for_app_sync behaviour).

**Review notes.** Both lenses revise with the same diagnosis (verified restore_live_configs joins errors, callers bail before delete_all_live_backups; parse error at 1802 aborts before SSOT fallback; disable_takeover_for_app_sync takes no lock). Merged design proposal (locked/unlocked helper split, release_all_takeovers, keep_state/recover keep enabled flags) with evidence note that the corrupt-backup case is defensive only. Clarified that restore_live_configs still has callers in start_with_takeover until SVP-15.

#### SVP-04

**Route update_global_proxy_config through ProxyService so the logging toggle applies to the running proxy and the UI cannot overwrite runtime-owned proxy_enabled**

- Type: fix · Priority: P1 · Effort: M · Review value 4/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B11 (L3_svp) · Status: planned
- Files: `src-tauri/src/commands/proxy.rs`, `src-tauri/src/services/proxy.rs`, `src-tauri/src/proxy/server.rs`

**Problem.** The command `update_global_proxy_config` (commands/proxy.rs:104-113) writes straight to the DB: `db.update_global_proxy_config(config)` (dao/proxy.rs:98-121 updates proxy_enabled, listen_address, listen_port, enable_logging). The running server never learns about it: request logging reads the in-memory `state.config.enable_logging` (proxy/response_processor.rs:465-469, 566-570, 605-611), which only changes through `ProxyServer::apply_runtime_config` (server.rs:373-375), called solely from ProxyService::update_config (services/proxy.rs:3117-3119). The UI's 'enable logging' switch is rendered only while the proxy runs (ProxyPanel.tsx:315 `isRunning && status ?` block, switch at ~411) and calls handleLoggingChange -> updateGlobalConfig (ProxyPanel.tsx:105-111). Result: turning request logging off while the proxy runs keeps recording usage/request logs until the proxy restarts (privacy + DB growth), and the toast claims success. The same payload spreads the cached `...globalConfig`, so a stale `proxyEnabled` from the React Query cache overwrites the runtime flag that start()/stop() maintain (services/proxy.rs:520-533, 1268-1280).

**Proposal.** 1) services/proxy.rs: add `pub async fn update_global_config(&self, mut config: GlobalProxyConfig) -> Result<(), String>`: read `previous = self.db.get_global_proxy_config()`; set `config.proxy_enabled = previous.proxy_enabled` (runtime-owned, maintained by start()/stop() at proxy.rs:520-533 and 1268-1280); persist with `self.db.update_global_proxy_config(config.clone())`. Then, if a server is running (`self.server.read().await.as_ref()`), hot-apply ONLY the logging flag: `let mut rt = server.runtime_config().await; rt.enable_logging = config.enable_logging; server.apply_runtime_config(&rt).await;`. Do NOT copy address/port into the running server's runtime config and do NOT restart: the UI only exposes address/port while stopped (ProxyPanel.tsx:515) and they take effect on the next start exactly as today; the cached payload may carry stale address/port values.
2) commands/proxy.rs update_global_proxy_config (104-113) -> `state.proxy_service.update_global_config(config).await`.
3) proxy/server.rs: add `pub(crate) async fn runtime_config(&self) -> ProxyConfig { self.state.config.read().await.clone() }` next to apply_runtime_config (373-375), plus a #[cfg(test)] ProxyService accessor returning the running server's runtime config. Frontend unchanged.

**Acceptance criteria.**
- With the proxy running, update_global_config(enable_logging=false) makes the running server's runtime_config().enable_logging == false without restart, and db.get_global_proxy_config().enable_logging == false
- The running server's runtime listen_address/listen_port are unchanged by the call
- A payload with proxy_enabled=false while the server runs leaves db.get_global_proxy_config().proxy_enabled == true; with the server stopped and proxy_enabled previously false, a payload with true leaves it false
- With the proxy stopped, listen_address / listen_port / enable_logging are persisted exactly as before
- pnpm typecheck passes (frontend API unchanged); existing services::proxy tests pass

**Test plan.** services/proxy.rs tests (#[tokio::test] #[serial], TempHome, Database::memory, use_ephemeral_proxy_port): `global_logging_toggle_applies_to_running_server` (start(); update_global_config(GlobalProxyConfig{enable_logging:false, ..current}); assert runtime + DB false). `global_config_preserves_runtime_proxy_enabled` (start(); send proxy_enabled=false; assert DB true). `global_config_persists_address_while_stopped`. Run `cd src-tauri && cargo test services::proxy -- --test-threads=1` and `pnpm typecheck`.

**Risks.** Touches proxy/server.rs with a small accessor only. proxy_enabled from the UI payload is ignored (it is informational and owned by start/stop). Address/port changes while running keep today's semantics (persisted, applied on next start). File-level overlap only: commands/proxy.rs is also edited by SVP-12 (stop_proxy_server/switch_proxy_provider), SVP-18 (deletes update_proxy_config, the other apply_runtime_config caller) and SVP-19 (get_circuit_breaker_stats).

**Review notes.** Both lenses revise identically on diagnosis (command writes DB only; logging gates read in-memory ProxyState.config which only apply_runtime_config changes; switch shown only while running). Both dropped the restart delegation (update_config is dead, see SVP-03). Chose the evidence variant for the hot-apply (copy only enable_logging onto the current runtime config) over reloading the whole claude row, to avoid pushing possibly stale cached address/port into runtime state; kept design ACs/tests.

#### SVP-05

**Stop per-app proxy config saves and the failover toggle from clobbering takeover/failover flags with stale values**

- Type: fix · Priority: P1 · Effort: M · Review value 4/5, confidence 4/5 (evidence lens: accept, design lens: accept)
- Batch: B11 (L3_svp) · Status: planned
- Files: `src-tauri/src/commands/proxy.rs`, `src-tauri/src/commands/failover.rs`, `src-tauri/src/database/dao/proxy.rs`, `src/lib/query/proxy.ts`, `src/hooks/useProxyStatus.ts`, `src/lib/query/failover.ts`, `src-tauri/tests/proxy_commands.rs`

**Problem.** `update_proxy_config_for_app` (commands/proxy.rs:133-145) writes the full AppProxyConfig from the frontend, including `enabled` and `auto_failover_enabled` (dao/proxy.rs:275-312 `UPDATE proxy_config SET enabled = ?2, auto_failover_enabled = ?3, ...`). Its only caller, AutoFailoverConfigPanel (AutoFailoverConfigPanel.tsx:161-174), sends `enabled: config.enabled` and `autoFailoverEnabled: formData.autoFailoverEnabled`, both taken from the cached `["appProxyConfig", appType]` query; neither the takeover toggle (useProxyStatus.ts:124-153 invalidates only proxyStatus/proxyTakeoverStatus) nor the failover toggle (lib/query/failover.ts:201-246, autoFailoverEnabled key only) invalidates that cache. Enabling takeover or failover and then saving timeouts writes enabled=false/auto_failover=false back: the DB says takeover is off while the live config still points at the proxy and a backup exists (get_takeover_status lies, startup auto-restore skips the app, normal switches start fighting the takeover). set_auto_failover_enabled (commands/failover.rs:89-162) has the same full-row read-modify-write: it reads the row (line 89-94), awaits switch_proxy_target (lines 141-151), then writes the stale row back (`config.auto_failover_enabled = enabled; ... update_proxy_config_for_app(config)`, lines 155-162), so a takeover disable that ran during the await is undone (enabled=true resurrected). Both controls live on the same Settings > Proxy failover tab (ProxyTabContent.tsx:196-206: FailoverQueueManager with the failover toggle above AutoFailoverConfigPanel), and the header ProxyToggle/FailoverToggle stay mounted, so the stale-cache save is easy to hit.

**Proposal.** Backend: (a) DAO `pub async fn update_proxy_tuning_for_app(&self, config: &AppProxyConfig) -> Result<(), AppError>` updating only max_retries, streaming_first_byte_timeout, streaming_idle_timeout, non_streaming_timeout, circuit_failure_threshold, circuit_success_threshold, circuit_timeout_seconds, circuit_error_rate_threshold, circuit_min_requests, updated_at; (b) DAO `pub async fn set_auto_failover_enabled_flag(&self, app_type: &str, enabled: bool) -> Result<(), AppError>` updating only auto_failover_enabled. Command update_proxy_config_for_app uses (a) (flags are owned by set_proxy_takeover_for_app / set_auto_failover_enabled). Extract `pub(crate) async fn set_auto_failover_enabled_internal(state: &AppState, app_type: &str, enabled: bool) -> Result<Option<String>, String>` (returns the P1 id when enabling) from the Tauri command; it uses (b) instead of writing the stale row; the command keeps the provider-switched emit + tray refresh. Expose `set_auto_failover_enabled_test_hook` (cfg_attr doc(hidden) like get_default_cost_multiplier_test_hook) and `update_proxy_config_for_app_test_hook`. Internal full-row writers (set_takeover_for_app, stop_with_restore) keep using the existing DAO since they re-read the row under the switch lock. Frontend: invalidate ["appProxyConfig", appType] in useSetProxyTakeoverForApp.onSuccess (src/lib/query/proxy.ts), setTakeoverForAppMutation.onSuccess (src/hooks/useProxyStatus.ts) and useSetAutoFailoverEnabled.onSettled (src/lib/query/failover.ts).

**Acceptance criteria.**
- update_proxy_config_for_app with enabled=false/autoFailoverEnabled=false while the DB row has enabled=true/auto_failover_enabled=true updates the timeouts but leaves both flags true
- set_auto_failover_enabled only changes auto_failover_enabled; a concurrent enabled=false written between read and write is not resurrected
- set_auto_failover_enabled(true) without takeover still errors; with an empty queue it auto-adds the current provider and removes it again if the P1 switch fails
- Both takeover mutations and the failover toggle invalidate ["appProxyConfig", appType]; pnpm typecheck and pnpm test:unit pass

**Test plan.** DAO unit tests in the existing `mod tests` of src-tauri/src/database/dao/proxy.rs (~line 906) for update_proxy_tuning_for_app (flags untouched, tuning changed) and set_auto_failover_enabled_flag (only the flag touched). tests/proxy_commands.rs: `update_app_proxy_config_preserves_flags`, `set_auto_failover_does_not_touch_enabled`, `set_auto_failover_rolls_back_auto_added_queue_item_on_official_p1` via the new *_test_hook fns (they compile regardless of the test-hooks feature; only doc(hidden) is gated). Run `cd src-tauri && cargo test --features test-hooks --test proxy_commands`, `cargo test --lib dao::proxy`, `pnpm typecheck`, `pnpm test:unit`.

**Risks.** Frontend still sends the flags (now ignored) - no IPC break. Overlap: commands/failover.rs is also touched by SVP-12 (error strings) -> SVP-12 depends on this ticket; dao/proxy.rs also touched by SVP-R1 and SVP-15 (different fns).

**Review notes.** Both lenses accept. Merged: evidence problem (adds that both controls share the Settings > Proxy failover tab, ProxyTabContent.tsx:196-206), design proposal (exact DAO fn names/columns, internal fn + test hooks, all three mutations to invalidate). SVP-12 edits the same set_auto_failover_enabled body and lands after this.

#### SVP-06

**Serialize ProviderService::update and the sync-to-live paths with the per-app switch lock and dedupe the takeover-ownership check**

- Type: fix · Priority: P1 · Effort: M · Review value 3/5, confidence 3/5 (evidence lens: accept, design lens: revise)
- Batch: B12 (L3_svp) · Status: planned
- Files: `src-tauri/src/services/provider/mod.rs`, `src-tauri/src/services/provider/live.rs`, `src-tauri/src/services/proxy.rs`

**Problem.** ProviderService::switch explicitly serializes with takeover toggles (`state.proxy_service.lock_switch_for_app(...)`, services/provider/mod.rs:2534-2543, comment: 'a just-started takeover cannot be overwritten by a normal live write'). The other writers of the same live file/backup do not: ProviderService::update decides `has_live_backup || live_taken_over` (mod.rs:2298-2309) and then either writes live directly (mod.rs:2341) or updates the backup, without the lock; same for sync_current_provider_for_app (mod.rs:2774-2801), reapply_current_codex_official_live (mod.rs:74-90) and live.rs sync_current_provider_for_app_respecting_takeover (live.rs:1243-1268). set_takeover_for_app(true) holds the lock while it backs up live, syncs tokens and writes proxy live (services/proxy.rs:733-808). If a provider edit lands between backup_live_config_strict and takeover_live_config_strict, the edit is written to live (then overwritten by takeover) while the backup keeps the pre-edit config, so releasing takeover restores stale settings. The 5 copies of the `futures::executor::block_on(state.db.get_live_backup(..)).ok().flatten().is_some() || detect_takeover_in_live_config_for_app(..)` ownership check are duplicated verbatim (mod.rs:74-81, 2298-2309, 2544-2551, 2774-2782; live.rs:1243-1249).

**Proposal.** 1) ProxyService: `pub(crate) fn live_owned_by_takeover(&self, app: &AppType) -> bool` (= block_on(db.get_live_backup).ok().flatten().is_some() || detect_takeover_in_live_config_for_app(app)); replace the 5 copies.
2) ProxyService: `pub(crate) fn lock_switch_blocking(&self, app: &AppType) -> Option<tokio::sync::OwnedMutexGuard<()>>` returning Some(futures::executor::block_on(self.switch_locks.lock_for_app(..))) only for Claude/Codex/Gemini/GrokBuild; use it in switch() instead of its inline matches!.
3) Make `update_live_backup_from_provider_inner` pub(crate).
4) ProviderService::update (non-additive path), ProviderService::sync_current_provider_for_app, reapply_current_codex_official_live and live.rs sync_current_provider_for_app_respecting_takeover: acquire `let guard = state.proxy_service.lock_switch_blocking(&app_type);` immediately BEFORE get_effective_current_provider, so the is-current decision, the ownership check and the backup/live write are atomic w.r.t. hot switches and failover; call update_live_backup_from_provider_inner (never the self-locking variant) while holding it; `drop(guard)` before McpService::sync_enabled_for_app.
5) Add a comment documenting that none of these functions may be called while the same app lock is held (grep confirms: callers are Tauri commands, ProfileService, import sync).

**Acceptance criteria.**
- While a test holds lock_switch_for_app("claude"), ProviderService::update of the current Claude provider (backup present) does not complete; it completes after the guard is dropped and the backup reflects the update
- Failover race: Claude A current with backup; test holds the lock, starts update(A edited) in spawn_blocking, switches current to B (db + settings) and writes B's backup, drops the lock -> backup still equals B's settings (update sees A is no longer current)
- No deadlock and no regression: update_current_claude_provider_syncs_live_when_proxy_takeover_detected_without_backup and update_current_codex_provider_refreshes_and_clears_catalog_during_takeover pass
- rg 'get_live_backup\(app_type.as_str\(\)\)\)' in services/provider finds no remaining ad-hoc ownership checks (single helper)

**Test plan.** services/provider/mod.rs tests (#[tokio::test(flavor = "multi_thread")] #[serial], temp HOME like the existing tests): hold `state.proxy_service.lock_switch_for_app("claude").await`, run ProviderService::update in tokio::task::spawn_blocking, assert `tokio::time::timeout(50ms, handle)` times out, drop guard, await completion and assert backup content. Add the failover-race test above and the same blocking test for sync_current_provider_for_app. Run `cd src-tauri && cargo test services::provider -- --test-threads=1` and `cargo test --test provider_service`.

**Risks.** block_on of a tokio mutex from sync code is the established pattern (switch()); must never be reached from a task that already holds the same app lock. ProviderService::update is also edited by SVP-07 (lands after this). live.rs is otherwise untouched by this list. Evidence lens checked callers of update / sync_current_provider_for_app / reapply_current_codex_official_live / sync_current_provider_for_app_respecting_takeover (services/config.rs, commands/config.rs:348, commands/settings.rs:82, OpenCode/OpenClaw paths in provider/mod.rs): none holds the per-app lock, so no nested-lock deadlock. SVP-08 calls sync_current_provider_for_app from sync_universal_to_apps (no lock held there). SVP-09 makes the post-import sync use the real ProxyService so the lock taken here is actually shared on that path.

**Review notes.** Evidence accepts, design revises. Adopted the design proposal: take the guard BEFORE get_effective_current_provider (not just before the ownership check) so the is-current decision, ownership check and backup/live write are atomic vs failover hot switches; MCP sync after dropping the guard; failover-race acceptance test. Problem text uses evidence version listing the five duplicate ownership-check sites.

#### SVP-07

**Refresh Gemini (hot switch + edit) and Grok Build (edit) takeover live config so the client uses the selected provider's model**

- Type: fix · Priority: P1 · Effort: M · Review value 3/5, confidence 4/5 (evidence lens: accept, design lens: accept)
- Batch: B12 (L3_svp) · Status: planned
- Files: `src-tauri/src/services/proxy.rs`, `src-tauri/src/services/provider/mod.rs`
- Depends on: SVP-06

**Problem.** During takeover the proxy does not remap Gemini models (no Gemini handling in proxy/model_mapper.rs; the Gemini handler forwards the model from the request URI), so the model the Gemini CLI uses comes from GEMINI_MODEL in ~/.gemini/.env, which presets set per provider (geminiProviderPresets.ts:62,80,98...). hot_switch_provider_inner only refreshes live for Claude, Codex and Grok (`if matches!(app_type_enum, AppType::Claude) ... else if live_taken_over && Codex ... else if live_taken_over && GrokBuild`, services/proxy.rs:2469-2483); for Gemini only the backup is updated, so after switching provider A (e.g. OpenRouter `google/gemini-3.5-flash`) to B the CLI keeps sending A's model id to B -> model-not-found errors until takeover is released. The rollback path has the same gap (proxy.rs:476-489). Editing the current provider during takeover (ProviderService::update, services/provider/mod.rs:2323-2344) refreshes live only for Claude and Codex, so a Grok Build model/context_window edit (grok live keeps `[model.X]` from the provider, grok_config.rs:247-254) or a Gemini GEMINI_MODEL edit does not take effect until takeover is turned off.

**Proposal.** 1) Add `fn apply_gemini_takeover_env(config: &mut Value, proxy_url: &str)` (sets GOOGLE_GEMINI_BASE_URL=proxy_url and GEMINI_API_KEY=PROXY_TOKEN_PLACEHOLDER, creating `env` when missing) and use it in the three existing Gemini takeover blocks (takeover_live_configs, takeover_live_config_strict, takeover_live_config_best_effort).
2) Add `pub async fn sync_gemini_live_from_provider_while_proxy_active(&self, provider: &Provider) -> Result<(), String>`: effective = build_effective_settings_with_common_config(db, Gemini, provider); live = json!({"env": effective["env"] or {}}); apply_gemini_takeover_env(&mut live, &proxy_url); self.write_gemini_live(&live) (writes .env only; settings.json untouched).
3) Call it in hot_switch_provider_inner and rollback_hot_switch_preparation for `live_taken_over && AppType::Gemini`.
4) ProviderService::update `is_running()` branch: add `live_taken_over && Gemini` -> sync_gemini_live_..., and `live_taken_over && GrokBuild` -> sync_grok_live_from_provider_while_proxy_active.

**Acceptance criteria.**
- Gemini taken over (backup + placeholder .env) + hot_switch_provider("gemini", "b") leaves .env with B's GEMINI_MODEL, GEMINI_API_KEY=PROXY_MANAGED and GOOGLE_GEMINI_BASE_URL equal to the proxy URL; the backup holds B's real GEMINI_API_KEY
- rollback_hot_switch_preparation(Gemini, previous backup, Some("a"), true, true, None) rewrites .env with A's GEMINI_MODEL plus proxy fields
- Editing the current Grok Build provider's model while taken over and running rewrites live config.toml model and keeps the proxy base_url/api_key placeholder; same for a Gemini GEMINI_MODEL edit
- ~/.gemini/settings.json is never written by these paths

**Test plan.** services/proxy.rs tests (#[serial], TempHome): `hot_switch_gemini_updates_live_model_while_keeping_proxy_fields`, `rollback_hot_switch_gemini_restores_previous_live_model` (direct call). services/provider/mod.rs tests: `update_current_grok_provider_refreshes_takeover_live`, `update_current_gemini_provider_refreshes_takeover_live` (server started on an ephemeral port so is_running() is true). Run `cd src-tauri && cargo test services:: -- --test-threads=1`.

**Risks.** Gemini .env becomes provider env + takeover fields, matching normal-switch semantics (write_gemini_live writes provider env as-is); extra user-added .env keys not in the provider are dropped on hot switch, exactly as a normal switch does. Overlaps SVP-06 in ProviderService::update (land after it) and SVP-15 (Gemini helper reuse).

**Review notes.** Both lenses accept (verified hot_switch_provider_inner/rollback refresh live only for Claude/Codex/Grok; Gemini handler takes the model from the URI; ProviderService::update refreshes only Claude/Codex). Design version adopted: one apply_gemini_takeover_env helper reused by the three existing takeover blocks, and a direct rollback_hot_switch_preparation test (json_to_env never fails, so a forced hot-switch failure is impractical).

#### SVP-08

**Universal provider sync/delete: refresh live config for in-use child providers and refuse deleting a child that is current**

- Type: fix · Priority: P2 · Effort: M · Review value 3/5, confidence 4/5 (evidence lens: revise, design lens: accept)
- Batch: B13 (L3_svp) · Status: planned
- Files: `src-tauri/src/services/provider/mod.rs`, `src-tauri/tests/provider_service.rs`

**Problem.** sync_universal_to_apps (services/provider/mod.rs:3913-3963) only rewrites DB rows (`state.db.save_provider("claude", &claude_provider)?` etc.). When the child (`universal-claude-{id}`) is the current Claude/Codex/Gemini provider, the user's edited API key/base URL/models never reach ~/.claude/settings.json, Codex config or Gemini .env; the frontend listener only invalidates queries (App.tsx:381-388), so Claude Code keeps the old key until the user manually re-switches. With takeover active the backup is not updated either. delete_universal (mod.rs:3886-3910) and the 'app disabled' branches of sync (`let _ = state.db.delete_provider("claude", &claude_id);`) delete child rows unconditionally, bypassing ProviderService::delete's 'cannot delete current provider' guard (mod.rs:2416-2424) and leaving the current pointer dangling (falls back to the first/other provider on next read).

**Proposal.** 1) Pre-flight (before any mutation) for every child the operation would delete (delete_universal: each enabled app; sync: each app now disabled): apply the same guard as ProviderService::delete (mod.rs:2416-2424): if `crate::settings::get_current_provider(&app).as_deref() == Some(child_id) || state.db.get_current_provider(app.as_str())?.as_deref() == Some(child_id)` return `AppError::localized("universal.child_in_use", format!("统一供应商的子供应商 {child_id} 正在被 {app} 使用，请先切换到其他供应商"), format!("Child provider {child_id} of this universal provider is currently used by {app}; switch to another provider first"))`.
2) In sync_universal_to_apps, after saving each child, if it is the effective current provider of that app (settings::get_effective_current_provider) call `ProviderService::sync_current_provider_for_app(state, app)` (takeover-aware: updates the backup when taken over, otherwise writes live + MCP); collect per-app failures and return them joined after all apps were processed.
3) Replace the three copy-pasted per-app blocks with a loop over `[(AppType::Claude, UniversalProvider::to_claude_provider as fn(&UniversalProvider) -> Option<Provider>), (AppType::Codex, ..), (AppType::Gemini, ..)]` and a `fn universal_child_id(app: &AppType, id: &str) -> String`.

**Acceptance criteria.**
- After switching Claude to universal-claude-U and changing U's apiKey, sync_universal_to_apps writes the new token into ~/.claude/settings.json
- With takeover backup present for Claude, the sync updates the backup instead of the live file
- delete_universal returns an error and deletes nothing while universal-claude-U is current
- Non-current children keep today's behaviour
- A child that is DB-current while the local current points at another provider is also refused (same rule as ProviderService::delete)

**Test plan.** tests/provider_service.rs: `universal_sync_refreshes_live_for_current_child`, `universal_sync_updates_backup_when_taken_over` (seed db.save_live_backup("claude", ..) + placeholder live), `delete_universal_refuses_when_child_is_current`, `universal_sync_disabling_app_refuses_when_child_is_current`. Run `cd src-tauri && cargo test --test provider_service`.

**Risks.** Refusing deletion is a deliberate behaviour change (same rule as ProviderService::delete). MCP re-projection inside sync_current_provider_for_app may surface errors not seen before; they are returned like that function does elsewhere. Edits only the universal section of mod.rs (SVP-17 moves it later).

**Review notes.** Evidence revises, design accepts. Factual correction from the evidence lens applied: the delete pre-flight must mirror ProviderService::delete (local OR DB current, verified mod.rs:2416-2424), not only the effective current, otherwise a DB-current child with a different local current would still be deleted. Live refresh still keyed on the effective current. Design proposal otherwise kept (localized error text, loop over apps).

#### SVP-13

**Stop loading every provider (plus N+1 endpoint queries) to validate the current provider id on each proxied request**

- Type: perf · Priority: P1 · Effort: S · Review value 3/5, confidence 5/5 (evidence lens: revise, design lens: accept)
- Batch: B13 (L3_svp) · Status: planned
- Files: `src-tauri/src/settings.rs`, `src-tauri/src/database/dao/providers.rs`

**Problem.** get_effective_current_provider (settings.rs:1003-1027) checks that the locally stored id exists with `let providers = db.get_all_providers(app_type.as_str())?; if providers.contains_key(&local_id)`. get_all_providers (dao/providers.rs:20-109) deserializes every provider's settings_config/meta JSON and runs one extra `SELECT url, added_at FROM provider_endpoints ...` per provider (lines 75-77), all while holding the single DB mutex. This runs on every proxied request when failover is off (handler_context.rs:136 -> provider_router.rs:81-88), on every ProviderService::current() call from the UI, ~12 times in services/proxy.rs takeover/hot-switch paths, and in tray rebuilds; with 30 providers that is 31 queries + 30 JSON parses per request, contending with usage logging writes.

**Proposal.** Add `Database::provider_exists(&self, app_type: &str, id: &str) -> Result<bool, AppError>` (`SELECT 1 FROM providers WHERE id = ?1 AND app_type = ?2 LIMIT 1`, uses the existing PK). Use it in get_effective_current_provider; keep the 'clear stale local id and fall back to DB' semantics unchanged.

**Acceptance criteria.**
- get_effective_current_provider issues no get_all_providers call (code review) and behaviour is unchanged: valid local id returned; unknown local id cleared and DB current returned
- DAO unit test for provider_exists in database/tests.rs (true / false / other app_type false)
- All existing settings/provider/proxy tests pass

**Test plan.** Add DAO tests to database/tests.rs (the existing Database test module, database/mod.rs:32 — dao/providers.rs has no test module) for provider_exists (true / unknown id false / same id other app_type false), and a settings.rs test (mod tests at settings.rs:1147) `effective_current_clears_unknown_local_id_and_falls_back_to_db`. Run `cd src-tauri && cargo test --lib database:: settings:: && cargo test --test provider_service`.

**Risks.** Overlaps settings/database areas (one tiny DAO fn; adjacent to SVP-01/SVP-14 additions in dao/providers.rs). The N+1 inside get_all_providers is left to the database area. The failover-on path still loads all providers per request (out of scope).

**Review notes.** Both lenses keep (verified settings.rs:1003-1027 loads all providers just for contains_key; get_all_providers parses every row and runs a per-provider endpoints query; called per proxied request when failover is off; providers PK (id, app_type) makes the probe an index lookup). Evidence test-location fix applied: dao/providers.rs has no test module, use database/tests.rs and settings.rs mod tests.

#### SVP-19

**Implement get_circuit_breaker_stats and show live breaker state in the provider health badge tooltip**

- Type: feature · Priority: P2 · Effort: M · Review value 2/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B14 (L3_svp) · Status: planned
- Files: `src-tauri/src/commands/proxy.rs`, `src-tauri/src/services/proxy.rs`, `src-tauri/src/proxy/server.rs`, `src/components/providers/ProviderHealthBadge.tsx`, `src/components/providers/ProviderCard.tsx`, `src/lib/query/failover.ts`, `src/i18n/locales/en.json`, `src/i18n/locales/zh.json`, `src/i18n/locales/zh-TW.json`, `src/i18n/locales/ja.json`

**Problem.** The command is a stub: `let _ = (state, provider_id, app_type); Ok(None)` (commands/proxy.rs:446-455, comment 'currently returns None'), although ProviderRouter::get_circuit_breaker_stats already returns real CircuitBreakerStats (proxy/provider_router.rs:217-230; Serialize camelCase in circuit_breaker.rs:390-399) and the frontend hook useCircuitBreakerStats exists unused (lib/query/failover.ts:83-90). The health badge only says 'N consecutive failures' (ProviderHealthBadge.tsx:66-69) and cannot tell users whether a provider is Open vs HalfOpen or how many requests failed, which is the key question when failover skips a provider.

**Proposal.** Backend: `pub async fn get_circuit_breaker_stats(&self, provider_id: &str, app_type: &str) -> Option<CircuitBreakerStats>` on ProxyServer delegating to self.state.provider_router (drop its #[allow(dead_code)]); ProxyService passthrough returning None when no server; the command calls it. Frontend: useCircuitBreakerStats(providerId, appType, enabled: boolean) with `enabled: enabled && !!providerId && !!appType` and refetchInterval 10000; ProviderCard calls it with `enabled = isProxyRunning && isInFailoverQueue && !!health` and passes `stats` to ProviderHealthBadge; the badge appends tooltip lines `health.breakerState.{closed|open|halfOpen}` and `health.requestsFailed` ({{failed}}/{{total}}) when stats are present. Add the keys to en/zh/zh-TW/ja.

**Scope amendment (selection chair).** In ProviderCard.tsx, gate useCircuitBreakerStats with the same condition FEA-09 adds for useProviderHealth (isProxyRunning && isInFailoverQueue, plus !!health), so the two polls share one gate. Land after FEA-09; both edit ProviderCard.tsx and src/lib/query/failover.ts. QA-11 keeps the useCircuitBreakerStats hook for this ticket, so do not re-add it.

**Acceptance criteria.**
- get_circuit_breaker_stats returns Some(stats) for a provider whose breaker exists in a running proxy and None when the proxy is stopped or the breaker does not exist
- Badge tooltip shows breaker state and failed/total when stats are provided; unchanged when not
- No stats polling for cards whose health badge is not rendered (hook disabled)
- en/zh/zh-TW/ja contain the new keys; pnpm typecheck, pnpm test:unit, pnpm format:check pass

**Test plan.** Rust (services/proxy.rs tests, #[serial], ephemeral port): start the server, create a breaker via the router (e.g. record a failure through the router's existing record API or get_or_create_circuit_breaker), assert ProxyService::get_circuit_breaker_stats returns Some; stop -> None. Vitest: tests/components/ProviderHealthBadge.test.tsx renders with stats (open / half_open) and without, asserting the title text. Run `cd src-tauri && cargo test services::proxy -- --test-threads=1`, `pnpm test:unit`, `pnpm typecheck`.

**Risks.** Small additive IPC behaviour change (Some instead of None). ProviderCard is shared with the providers UI area; keep the change to props wiring. Cross-area conflict: FEA-14 deletes the currently unused useCircuitBreakerStats/useResetCircuitBreaker hooks from src/lib/query/failover.ts; whichever lands second reconciles (FEA-14 should keep useCircuitBreakerStats if this lands first; otherwise re-add the ~10-line hook here). FEP-19 deletes HealthStatusIndicator only (ProviderHealthBadge stays). src/lib/query/failover.ts is also edited by SVP-05 (different hook).

**Review notes.** Both lenses revise identically: stub command verified (commands/proxy.rs:446-455), router stats exist behind #[allow(dead_code)], hook unused. Polling gate fixed to the badge render condition (ProviderCard.tsx:442 `isProxyRunning && isInFailoverQueue && health`) so only badge-bearing cards poll. Modest feature value.

#### SVP-20

**Add takeover lifecycle round-trip tests for Claude, Gemini and Grok Build plus disable_takeover_for_app_sync**

- Type: test · Priority: P2 · Effort: M · Review value 3/5, confidence 4/5 (evidence lens: revise, design lens: accept)
- Batch: B14 (L3_svp) · Status: planned
- Files: `src-tauri/src/services/proxy.rs`

**Problem.** All set_takeover_for_app unit tests in services/proxy.rs target Codex (4049, 4100, 4276, 4289, 4357, 4394, 4604, 4657 use "codex"); tests/provider_service.rs:632/684 also use codex. Claude has only partial coverage: tests/profile_roundtrip.rs:647 profile_switch_auto_disables_takeover_before_apply enables Claude takeover and exercises disable_takeover_for_app_sync indirectly via ProfileService::apply (asserting enabled=false and live pointing at the real endpoint), but never checks backup deletion, byte-equal restore, or the async disable path. Gemini (.env) and Grok Build (config.toml) have no enable->disable round trip at all, and the 'already enabled but live does not match current proxy' rebuild branch (proxy.rs:741-777) is untested for every app. These paths rewrite users' real CLI config files.

**Proposal.** Add #[serial] tokio tests in services/proxy.rs using TempHome + use_ephemeral_proxy_port (proxy.rs:3240): for Gemini and Grok Build: seed provider + current + live file; set_takeover_for_app(app, true) -> live points at the running port with PROXY_MANAGED placeholder, backup equals original live, proxy_config.enabled=true; set_takeover_for_app(app, false) -> live semantically equal to the original, backup row gone, enabled=false, server stopped when last app. Claude: async enable/disable round trip asserting backup deletion and semantic equality of settings.json (complements the profile test). Rebuild case (Claude or Gemini): enabled=true with backup present but live already restored -> enable re-takes over and keeps the original backup. disable_takeover_for_app_sync on a taken-over Gemini: .env restored, backup deleted, enabled=false, server still running.

**Acceptance criteria.**
- At least 6 new tests: Gemini round trip, Grok Build round trip, Claude async round trip, rebuild branch, Gemini sync-disable, server-stops-on-last-app
- Tests are hermetic (temp HOME, OS-assigned port) and pass with `--test-threads=1` and in the default parallel run thanks to #[serial]

**Test plan.** `cd src-tauri && cargo test services::proxy::tests -- --test-threads=1` then full `cargo test`.

**Risks.** Tests start real listeners on 127.0.0.1:0; no external network. Gemini hot-switch expectations belong to SVP-07, keep them out of this ticket to stay independent. Assert current behaviour only so the tests stay valid when SVP-02 adds locking/per-app release and SVP-10 adds stop-on-failure; land before SVP-16 moves the test module.

**Review notes.** Evidence revises, design accepts. Evidence fact verified by reconciler: tests/profile_roundtrip.rs:647-740 (profile_switch_auto_disables_takeover_before_apply) already enables Claude takeover and exercises disable_takeover_for_app_sync indirectly (asserts enabled=false and real endpoint), so the evidence-refocused test list (Gemini/Grok round trips, Claude async round-trip details, rebuild branch, direct Gemini sync-disable) is used.

### DB — Database & usage statistics

#### DB-01

**Fix hourly usage trend overwriting the last bucket when a log lands exactly on the range end**

- Type: fix · Priority: P1 · Effort: S · Review value 3/5, confidence 5/5 (evidence lens: accept, design lens: accept)
- Batch: B17 (L4_db) · Status: planned
- Files: `src-tauri/src/services/usage_stats.rs`

**Problem.** get_daily_trends hourly mode (usage_stats.rs:852-946) computes bucket_count = ceil(duration/3600) (L856-858) and groups detail rows by `CAST((l.created_at - ?1) / ?3 AS INTEGER)` with an inclusive `l.created_at <= ?2`. When the duration is an exact multiple of 3600 — always the case for the '1d' preset, which sends start = end - 86400 (src/lib/usageRange.ts:38-42) — a row with created_at == end_ts gets bucket_idx == bucket_count. L942-945 then does `if bucket_idx >= bucket_count { bucket_idx = bucket_count - 1; } map.insert(bucket_idx, stat);` — HashMap::insert REPLACES the aggregate already stored for the last hour (rows arrive ORDER BY bucket_idx ASC), so the last bar shows only the request(s) from the boundary second. Because the dashboard refetches ~200 ms after every `usage-log-recorded` event with endDate = now (seconds), the freshly written row very often has created_at == end_ts: with the '1d' preset (and any custom range whose length is a whole number of hours; the default 'today' preset is only affected when now-midnight is an exact hour multiple) right after each request the latest hour collapses to ~1 request while get_usage_summary (same inclusive bounds) still counts everything, so chart and hero disagree.

**Proposal.** In get_daily_trends (usage_stats.rs:835-1172) introduce a private aggregate `#[derive(Default, Clone)] struct TrendBucket { request_count: u64, total_cost: f64, total_tokens: u64, total_input_tokens: u64, total_output_tokens: u64, total_cache_creation_tokens: u64, total_cache_read_tokens: u64 }` with `fn add(&mut self, other: &TrendBucket)` and `fn into_daily_stats(self, date: String) -> DailyStats` (formats cost with `{:.6}` exactly as today). Hourly branch: the row mapper returns (i64, TrendBucket); after the `< 0` skip, clamp `idx = idx.min(bucket_count - 1)` and merge with `map.entry(idx).or_default().add(&bucket)` instead of `map.insert`. Daily branch: detail rows and rollup rows both become TrendBucket and are merged with the same `add` (removes `entry.total_cost.parse().unwrap_or(0.0)` + re-format at L1124-1125). Empty buckets use `TrendBucket::default().into_daily_stats(date)`. Do NOT change the SQL placeholder layout; if an SQL-side clamp is preferred, inline `bucket_count - 1` as an integer literal (`MIN(CAST(... AS INTEGER), {last_idx})`) rather than adding `?4`, because the extra filter placeholders are anonymous `?` and would be renumbered.

**Acceptance criteria.**
- 1d range (end - start = 86400) with 3 rows at end-1800 and 1 row at created_at == end: stats.len() == 24, stats[23].request_count == 4 and its total_cost/token fields equal the sum of the 4 rows
- For an hourly range whose rows are all still in proxy_request_logs (no rollups), the sum of bucket request_count and total_cost equals get_usage_summary for the same (start, end, app_type, provider, model)
- Bucket count, bucket labels (`date`) and the `{:.6}` cost formatting are unchanged; no `total_cost.parse()` remains in get_daily_trends
- All existing get_daily_trends tests (test_get_daily_trends_respects_shorter_than_24_hours, test_get_daily_trends_groups_ranges_longer_than_24_hours_by_local_day, provider/model filter tests) pass

**Test plan.** Add to the tests module of src-tauri/src/services/usage_stats.rs (Database::memory(), insert rows with explicit created_at like test_get_daily_trends_respects_shorter_than_24_hours): `test_hourly_trend_merges_end_boundary_row` (asserts stats[23].request_count == 4 and summed cost) and `test_hourly_trend_totals_match_summary` (random-ish spread of rows over 24h incl. one at start and one at end; compare sums with get_usage_summary). Run `cd src-tauri && cargo test --lib usage_stats`.

**Risks.** None for the response shape. Same function as DB-12 (refactor) — land DB-01 first; DB-12 must keep TrendBucket.

**Review notes.** Both accept; evidence and code agree (usage_stats.rs:940-946 clamp + HashMap::insert overwrite). Took the evidence problem text (default 'today' preset rarely hit, '1d' and whole-hour custom ranges always) and the design proposal (Rust-side TrendBucket merge, no new ?4 placeholder because the filter placeholders are anonymous `?`). Value 3: reach limited to the 1d/whole-hour ranges.

#### DB-02

**Make cost backfill honour Grok Build's cache-inclusive input semantics and centralise the cache-inclusive app list**

- Type: fix · Priority: P1 · Effort: S · Review value 3/5, confidence 4/5 (evidence lens: accept, design lens: revise)
- Batch: B17 (L4_db) · Status: planned
- Files: `src-tauri/src/services/usage_stats.rs`, `src-tauri/src/services/sql_helpers.rs`, `src-tauri/src/proxy/usage/calculator.rs`, `src-tauri/src/proxy/usage/logger.rs`

**Problem.** maybe_backfill_log_costs (usage_stats.rs:1820) decides input semantics with `let cache_inclusive_app = matches!(log.app_type.as_str(), "codex" | "gemini");` — it omits grokbuild, while the proxy logger stores grokbuild rows as INPUT_TOKEN_SEMANTICS_TOTAL (proxy/usage/logger.rs:74-79, `"codex" | "gemini" | "grokbuild"`), CostCalculator::calculate_for_app subtracts cache for grokbuild (calculator.rs:62) and SQL aggregation treats it as cache-inclusive (sql_helpers.rs:19). So when a zero-cost grokbuild row (model unpriced at request time) is backfilled after pricing appears — update_model_pricing → backfill_missing_usage_costs_for_model (commands/usage.rs:243), startup backfill (lib.rs:1107), pre-prune backfill (usage_rollup.rs:84) — input_cost is charged on input_tokens that already include cache_read + cache_creation, double-billing cached tokens permanently (rows with cost > 0 never re-enter backfill). The list is hand-copied in 4 places. Secondary: backfill formats every component with `{:.6}` (L1846-1850) while live rows store full Decimal precision; a request costing < $0.0000005 backfills to "0.000000", stays in the `CAST(total_cost_usd AS REAL) <= 0` set forever and is re-UPDATEd on every backfill run and on every get_request_logs page render (L1553).

**Proposal.** 1) src-tauri/src/services/sql_helpers.rs (single source of truth): add `pub(crate) fn is_cache_inclusive_app_type(app_type: &str) -> bool { CACHE_INCLUSIVE_APP_TYPES.contains(&app_type) }` and `pub(crate) fn billable_input_tokens(app_type: &str, semantics: i64, input: u64, cache_read: u64, cache_creation: u64) -> u64` returning `input` when the app is not cache-inclusive or semantics == INPUT_TOKEN_SEMANTICS_FRESH, `input.saturating_sub(cache_read).saturating_sub(cache_creation)` for TOTAL, and `input.saturating_sub(cache_read)` for LEGACY. 2) Replace the literal lists: logger.rs:74-79 -> `if is_cache_inclusive_app_type(&log.app_type) { TOTAL } else { FRESH }`; calculator.rs:62 -> `let input_includes_cache_read = is_cache_inclusive_app_type(app_type);`; usage_stats.rs:1820-1832 -> `let billable_input_tokens = billable_input_tokens(&log.app_type, log.input_token_semantics, ...)`. Leave has_matching_proxy_usage_log's `"codex" | "gemini" | "opencode"` (L377, dedup concept) untouched. 3) In maybe_backfill_log_costs persist the five cost fields with `.to_string()` (same as UsageLogger::log_request) instead of `format!("{x:.6}")`, so sub-micro-dollar costs are not rounded to 0 and the row leaves the `CAST(total_cost_usd AS REAL) <= 0` candidate set.

**Acceptance criteria.**
- A grokbuild row with input_token_semantics = TOTAL, input 1000, cache_read 300, cache_creation 200, output 0 and zero cost is backfilled with input_cost_usd computed on 500 tokens
- test_backfill_distinguishes_legacy_and_total_cache_semantics, test_backfill_missing_usage_costs_keeps_claude_fresh_input and all other backfill tests still pass
- A row whose true cost is 2.5e-7 USD is backfilled to a non-zero total_cost_usd and a second backfill_missing_usage_costs() call returns Ok(0)
- `rg '"codex" \| "gemini"' src-tauri/src` only matches the has_matching_proxy_usage_log dedup list and non-cost code (deeplink/config); calculator.rs, logger.rs and usage_stats.rs backfill use the sql_helpers helpers

**Test plan.** sql_helpers.rs tests: `billable_input_tokens_matches_semantics` (claude+TOTAL -> no subtraction, grokbuild+TOTAL, codex+LEGACY, gemini+FRESH, saturation when cache > input) and `is_cache_inclusive_app_type_lists_grokbuild`. usage_stats.rs tests: `test_backfill_grokbuild_total_semantics_subtracts_cache`, `test_backfill_tiny_cost_not_rounded_to_zero` (insert a model_pricing row with a tiny price, assert second backfill returns 0). Run `cd src-tauri && cargo test --lib sql_helpers usage_stats calculator logger`.

**Risks.** Value-preserving swap of literal lists in two proxy files (PXC-13 also edits logger.rs; trivial conflict). Already-backfilled wrong grokbuild rows are not recomputed (would need a separate repair).

**Review notes.** Both lenses verified usage_stats.rs:1820 omits grokbuild while logger.rs:74-79 / calculator.rs:62 / sql_helpers.rs:19 include it (re-checked). Took the design proposal (pure billable_input_tokens helper in sql_helpers.rs next to the semantics constants instead of a new CostCalculator API) and the shared fact correction from both lenses: live rows use Decimal::to_string(), not normalize().

#### DB-03

**Keep device-local session-sync cursors and concurrently written logs when applying a WebDAV/S3 snapshot**

- Type: fix · Priority: P1 · Effort: M · Review value 4/5, confidence 4/5 (evidence lens: accept, design lens: revise)
- Batch: B16 (L4_db) · Status: planned
- Files: `src-tauri/src/database/backup.rs`
- Depends on: DB-04

**Problem.** (1) SYNC_SKIP_TABLES / SYNC_PRESERVE_TABLES (backup.rs:19-34) omit `session_log_sync`, the per-device cursor table (file path -> mtime / line offset) used by all session parsers (session_usage.rs:362-406, session_usage_codex.rs:171-212). export_sql_string_for_sync uploads this machine's cursors and import_sql_string_for_sync (called by sync_protocol.rs:326 from the WebDAV/S3 download paths webdav_sync.rs:147 / s3_sync.rs:125) replaces the local table with the remote device's rows. On the importing device: (a) its own cursors vanish, so the next 60 s sync rescans every transcript from line 0, and messages whose detail rows were already rolled up and deleted (usage_rollup.rs:177) no longer match `proxy_request_id_exists` and are re-inserted, then double-counted in usage_daily_rollups after the next prune; (b) when both machines share a home path, the remote (mtime, offset) is adopted for a different local file, so files with mtime <= the remote value are skipped and appended lines below the remote offset are never imported. (2) The local snapshot of preserved tables is taken at L105-109, before executing the remote SQL, create_tables/migrations and validation (L120-130); main is overwritten only at L133-140, so any proxy log / session row written in that window is lost. (3) restore_tables (L179-236) copies preserved rows into the file-backed staging DB with `target_conn.execute(&insert_sql, ...)` per row in autocommit mode — one prepare + one journaled, fsynced transaction per row; with 30 days of proxy logs (1e5 rows) a sync download takes minutes.

**Proposal.** 1) Add "session_log_sync" to SYNC_SKIP_TABLES and SYNC_PRESERVE_TABLES (backup.rs:19-34). 2) Remove the early `snapshot_to_memory()` from the import path (L105-109); keep snapshot_to_memory for exports. 3) Replace restore_tables with `fn copy_preserved_tables(source: &Connection, target: &Connection, tables: &[&str]) -> Result<(), AppError>`: open ONE `target.unchecked_transaction()`; per table skip if missing on either side; column list = source columns that also exist in target (get_table_columns on both, keep source order); `DELETE FROM "t"` in target; prepare `INSERT INTO "t" (cols) VALUES (?1..)` once; stream `SELECT cols FROM "t"` from source; commit once. 4) Extend DB-04's `swap_in_staging(&self, staging: &Connection, preserve: &[&str])`: take `lock_conn!(self.conn)`, if preserve is non-empty call `copy_preserved_tables(&main_guard, staging, preserve)`, then run the Backup staging -> main while still holding the same guard, so rows written by the proxy/session sync during staging are never lost. import_sql_string_for_sync passes SYNC_PRESERVE_TABLES; import_sql_string passes &[].

**Acceptance criteria.**
- export_sql_string_for_sync() output contains no `INSERT INTO "session_log_sync"`
- After import_sql_string_for_sync the local session_log_sync rows are identical to before, also when the remote SQL contains session_log_sync rows (simulate an older exporter by appending an INSERT for a remote cursor to the dump)
- A proxy_request_logs row inserted into main after the staging DB was finalized but before swap_in_staging survives the import
- copy_preserved_tables commits exactly once (commit_hook counter on the target == 1) for 3 tables x 100 rows, and tolerates a target table that has extra/reordered columns
- Existing sync_import_preserves_local_only_tables and tests/import_export_sync.rs pass

**Test plan.** backup.rs tests: `sync_export_skips_session_log_sync`, `sync_import_preserves_session_log_sync` (local cursor row kept, injected remote cursor row absent), `sync_import_keeps_rows_written_during_staging` (call the split steps directly: build+finalize staging, insert into main, swap_in_staging), `copy_preserved_tables_single_transaction` (rusqlite `commit_hook` counter on an in-memory target). Run `cd src-tauri && cargo test --lib database::backup && cargo test --test import_export_sync`.

**Risks.** The main DB lock is held during the preserved-table copy (single transaction, well under a second for 1e5 rows; far shorter than today's per-row autocommit window). Must land after DB-04 (uses its helpers); DB-05 touches the same function. Compat: an OLDER build that downloads a snapshot produced by the new exporter gets an empty session_log_sync (instead of the remote device's cursors) and rescans — no worse than today, where it adopts foreign cursors.

**Review notes.** Both lenses verified backup.rs:19-34 omit session_log_sync, the snapshot is taken before execute_batch/migrations (L105-109 vs swap at L133-140) and restore_tables does one autocommit INSERT per row. Took the design proposal (built on DB-04's new_staging_db/finalize_staging/swap_in_staging, directly testable copy_preserved_tables) and the evidence lens's call-path detail and older-reader compat note.

#### DB-04

**Stage and validate a backup before restoring it (restoring the oldest backup currently wipes the database)**

- Type: fix · Priority: P0 · Effort: M · Review value 5/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B15 (L4_db) · Status: planned
- Files: `src-tauri/src/database/backup.rs`, `src-tauri/src/database/schema.rs`

**Problem.** Data loss: restore_from_backup (backup.rs:552-599) first creates the safety backup (`let safety_backup = self.backup_database_file()?;`, L573). backup_database_file ends with `Self::cleanup_db_backups(&backup_dir)?` (L333), which sorts all *.db files by mtime ascending and deletes the oldest beyond effective_backup_retain_count (default 10, L337-367). When the folder already holds `retain` backups (the steady state with daily periodic backups) and the user restores the OLDEST entry, that file is deleted before it is read; `Connection::open(&backup_path)` (L580, READ_WRITE|CREATE) creates a new empty file and `Backup::new(&source_conn, &mut main_conn)` + `step(-1)` (L583-590) overwrites the live DB with an empty database. create_tables/apply_schema_migrations/ensure_model_pricing_seeded (L593-595) then build empty tables and the command reports success: all providers, MCP servers, prompts and settings rows are gone. Robustness: unlike import_sql_string_inner (stages into a temp DB and validates before touching main, L112-130), restore performs no integrity, version or schema check before overwriting main: (a) a backup written by a newer app (user_version > SCHEMA_VERSION) replaces the live DB and only then fails in apply_schema_migrations_on_conn ('数据库版本过新', schema.rs:421-427) — the running app keeps using a DB it cannot migrate and the next launch refuses to start; (b) any other SQLite file placed in backups/ (or a corrupted one) is copied verbatim and create_tables builds empty tables around it; (c) between the swap and the migrations the proxy logger/session sync see an un-migrated schema. Also, the Backup API copies the database header, so a staged/restored DB whose auto_vacuum is NONE turns the live DB into auto_vacuum=NONE and forces a full backup + VACUUM rebuild at the next start (ensure_incremental_auto_vacuum, mod.rs:142, 232-261). Related: import_sql_string_inner calls backup_database_file() (backup.rs:102) BEFORE executing/validating the dump, so every failed SQL import or failed WebDAV/S3 download creates a backup and, via cleanup_db_backups, rotates out an older real backup.

**Proposal.** Add private helpers in backup.rs shared by restore and SQL import: `fn new_staging_db() -> Result<(NamedTempFile, Connection), AppError>` (Connection::open on the temp path, `PRAGMA foreign_keys = ON`, and `PRAGMA auto_vacuum = INCREMENTAL` before any table exists so the SQL-import path needs no VACUUM); `fn finalize_staging(conn: &Connection, require_basic_state: bool) -> Result<(), AppError>`: (1) `PRAGMA quick_check` must return the single row 'ok' else AppError::localized("backup.restore.corrupt", ..); (2) `Self::get_user_version(conn)? > SCHEMA_VERSION` -> AppError::localized("backup.restore.too_new", ..) BEFORE create_tables; (3) create_tables_on_conn; apply_schema_migrations_on_conn; ensure_model_pricing_seeded_on_conn (change its visibility in schema.rs from private to `pub(super)`); (4) if require_basic_state { validate_basic_state(conn)? }; (5) `Database::ensure_incremental_auto_vacuum_on_conn(conn)?` (mod.rs:217; VACUUM of the temp file is cheap) so the header that Backup copies into main has auto_vacuum=2; `fn swap_in_staging(&self, staging: &Connection) -> Result<(), AppError>` (lock_conn + Backup staging -> main + step(-1); DB-03 later adds preserved tables here). restore_from_backup new order: validate filename (unchanged) -> `Connection::open_with_flags(&backup_path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)` (never creates a file) -> require `Self::table_exists(&source, "providers")?` else AppError::localized("backup.restore.not_cc_switch", ..) -> Backup source -> staging, drop source -> finalize_staging(&staging, false) -> only now `backup_database_file()` for the safety backup -> swap_in_staging. import_sql_string_inner: new_staging_db -> execute_batch -> finalize_staging(&staging, true) -> backup_database_file -> swap_in_staging (the pre-import backup moves after validation, so failed imports no longer create/rotate backups). Error texts via AppError::localized with zh/en strings (no frontend locale change needed).

**Acceptance criteria.**
- Regression: retain = 2, backups/ holds exactly 2 auto backups (older one contains provider 'restored-provider'); restore_from_backup(older) returns Ok and the live DB contains 'restored-provider' (today the live DB ends up empty)
- Restoring a backup whose user_version = SCHEMA_VERSION + 1 returns Err, the live DB keeps its providers and user_version, and no new file appears in backups/
- Restoring a SQLite file without a `providers` table returns Err and the live DB is unchanged; a missing file returns Err and is NOT created
- A valid CC Switch backup with zero providers and zero MCP servers restores successfully; a backup with user_version = SCHEMA_VERSION - 1 is migrated to SCHEMA_VERSION
- After restoring a backup whose auto_vacuum = 0, and after an SQL import, `PRAGMA auto_vacuum` on the live DB returns 2
- sync_import_preserves_local_only_tables and tests/import_export_sync.rs (import_sql_accepts_cc_switch_exported_backup, import_sql_rejects_non_cc_switch_backup) pass
- A SQL import that fails validation (header-valid dump with no providers/mcp_servers rows, or failing SQL) returns Err and creates no new file in backups/

**Test plan.** backup.rs `#[serial]` tests that set CC_SWITCH_TEST_HOME to a fresh temp dir (restore the previous value at the end, like periodic_maintenance_runs_even_when_auto_backup_disabled), use `update_settings(AppSettings { backup_retain_count: Some(2), .. })`, create a placeholder `<home>/.cc-switch/cc-switch.db` so backup_database_file actually writes safety backups, use Database::memory() as the live DB, write backup files with Connection::open + Backup from another Database::memory(), and set mtimes with `std::fs::File::set_modified`: `restore_oldest_backup_survives_rotation`, `restore_rejects_future_schema_backup`, `restore_rejects_foreign_sqlite_file`, `restore_missing_file_is_not_created`, `restore_accepts_backup_without_providers`, `restore_migrates_older_backup`, `import_and_restore_keep_incremental_auto_vacuum`, `failed_import_creates_no_backup`. Run `cd src-tauri && cargo test --lib database::backup && cargo test --test import_export_sync`.

**Risks.** Restore does one extra page copy + quick_check + a VACUUM of the temp file (hundreds of ms on large DBs; the command already runs in spawn_blocking, commands/import_export.rs:157). Behaviour change: failed SQL imports no longer create a pre-import backup. Foundation for DB-03 and DB-05 (same functions) — land first.

**Review notes.** Both revise. I re-read backup.rs:552-599 and 296-367 and confirmed the design lens's new finding: restore_from_backup calls backup_database_file() (L573) whose cleanup_db_backups deletes the oldest *.db beyond retain BEFORE the chosen file is opened; restoring the oldest backup in the steady state deletes it, Connection::open (READ_WRITE|CREATE, L580) creates an empty file and Backup overwrites the live DB with it, then create_tables makes empty tables and the command returns Ok -> P0 data loss. Took the design proposal (read-only open, copy into staging before the safety backup, ensure_incremental_auto_vacuum_on_conn because Backup copies the source header, validate_basic_state only for SQL import, ensure_model_pricing_seeded_on_conn -> pub(super)) and folded in the evidence lens's fix that the pre-import backup moves after validation (+ test).

#### DB-05

**Sandbox execution of imported/synced SQL dumps (deny ATTACH, VACUUM INTO, triggers and unlisted PRAGMAs)**

- Type: security · Priority: P2 · Effort: M · Review value 3/5, confidence 4/5 (evidence lens: accept, design lens: revise)
- Batch: B16 (L4_db) · Status: planned
- Files: `src-tauri/src/database/backup.rs`
- Depends on: DB-04

**Problem.** import_sql_string_inner executes the whole dump with `temp_conn.execute_batch(sql_content)` (backup.rs:119-122). The only gate is validate_cc_switch_sql_export (L166-177), which merely checks that the text starts with '-- CC Switch SQLite 导出'. The same path consumes snapshots downloaded from a WebDAV/S3 server (sync_protocol.rs:309-336 -> import_sql_string_for_sync) and user-picked .sql files. Arbitrary SQL therefore runs with the user's file permissions: `ATTACH DATABASE '/path/to/any.sqlite' AS x; INSERT INTO settings(key,value) SELECT ... FROM x.some_table` copies data out of any SQLite DB on disk (browser history/cookie stores, other apps) into tables that are uploaded on the next sync (settings/providers are not in SYNC_SKIP_TABLES, L19-25) — a compromised sync server or crafted backup can exfiltrate local data. `ATTACH`/`VACUUM INTO` can also create files at arbitrary paths, and `CREATE TRIGGER` statements persist into the live schema after the swap. Scope note: the same trusted import can also add MCP servers or redirect provider base URLs, so this ticket is defense-in-depth against silent local-file reads, arbitrary file creation and persistent triggers, not a complete trust boundary for sync snapshots.

**Proposal.** Add `fn sql_import_authorization(ctx: AuthContext<'_>) -> Authorization` (pure, unit-tested) and install it on the staging connection right before `execute_batch(sql_content)` with `conn.authorizer(Some(sql_import_authorization))`; remove it immediately after execute_batch with `conn.authorizer(None::<fn(AuthContext<'_>) -> Authorization>)` so finalize_staging (create_tables, PRAGMA table_info, migrations) runs unrestricted. Policy: Deny AuthAction::Attach, Detach, CreateTrigger, CreateTempTrigger, CreateView, CreateTempView, CreateVtable, CreateTempTable, CreateTempIndex, AlterTable; Deny Pragma unless `pragma_name` (case-insensitive) is `foreign_keys` or `user_version` (exactly what dump_sql emits, backup.rs:392-397 and the trailing `PRAGMA foreign_keys=ON`); Deny any action whose `database_name` is `Some(db)` with db != "main" (None is allowed: BEGIN/COMMIT, PRAGMA without schema, functions); Allow everything else (CREATE TABLE/INDEX, INSERT, the internal sqlite_master/sqlite_sequence writes, Read, Select, Transaction, Savepoint, Function). Denying Attach also rejects `VACUUM INTO` (SQLite performs an internal ATTACH that goes through the authorizer); optionally also enable rusqlite feature `limits` in src-tauri/Cargo.toml (Cargo.lock unchanged) and call `conn.set_limit(Limit::SQLITE_LIMIT_ATTACHED, 0)` on the staging connection. Map an import failure whose rusqlite error code is `ErrorCode::AuthorizationForStatementDenied` to `AppError::localized("backup.sql.forbidden_statement", "SQL 备份包含不允许的语句（ATTACH、触发器、PRAGMA 等），已拒绝导入。", "The SQL backup contains a forbidden statement (ATTACH, trigger, PRAGMA, ...) and was rejected.")`. Install the authorizer after new_staging_db's own PRAGMAs (DB-04) so they are not subject to the policy.

**Acceptance criteria.**
- A header-valid dump containing `ATTACH DATABASE '<tmp>/evil.db' AS e; CREATE TABLE e.t(x);` returns Err and <tmp>/evil.db does not exist afterwards
- A dump containing `VACUUM INTO '<tmp>/copy.db'` returns Err and the file does not exist
- Dumps containing CREATE TRIGGER, CREATE VIEW, CREATE TEMP TABLE or `PRAGMA writable_schema=1` return Err and the live DB is untouched
- Unit tests of sql_import_authorization cover allow (CreateTable, Insert on main, Pragma foreign_keys/user_version, Transaction with database_name None) and deny cases
- export_sql_string() / export_sql_string_for_sync() output still imports: existing backup.rs tests and tests/import_export_sync.rs import_sql_accepts_cc_switch_exported_backup pass

**Test plan.** backup.rs tests (build dumps as `format!("{CC_SWITCH_SQL_EXPORT_HEADER}\n...")` from a real export plus the malicious statement): `import_rejects_attach`, `import_rejects_vacuum_into`, `import_rejects_trigger_and_view`, `import_rejects_unlisted_pragma`, `import_roundtrip_still_works`, `authorization_policy_unit`. Run `cd src-tauri && cargo test --lib database::backup && cargo test --test import_export_sync`.

**Risks.** Must not reject legitimate dumps from older versions: dump_sql has only emitted CREATE TABLE/INDEX (plus trigger/view SQL that the app never creates), INSERT, BEGIN/COMMIT and the two PRAGMAs. Lands after DB-04 (staging helpers); DB-03 edits the same function.

**Review notes.** Evidence accept (value 2), design revise (value 4). Facts agree: execute_batch at backup.rs:119-122 behind only a header check. Took the design proposal (pure sql_import_authorization policy fn, deny Attach which also blocks VACUUM INTO per the bundled SQLite source, database_name None allowed) and the evidence lens's point that the import path is already trusted for MCP/provider data, so value 3 and priority lowered to P2.

#### DB-06

**Never advance session-log cursors past a partially written trailing JSONL line (Claude & Codex)**

- Type: fix · Priority: P1 · Effort: M · Review value 3/5, confidence 5/5 (evidence lens: accept, design lens: accept)
- Batch: B18 (L4_db) · Status: planned
- Files: `src-tauri/src/services/session_usage.rs`, `src-tauri/src/services/session_usage_codex.rs`

**Problem.** sync_single_file (session_usage.rs:207-219) iterates `reader.lines()` and does `line_offset += 1` before parsing; lines that fail JSON parsing are skipped with `continue` and `update_sync_state(db, &file_path_str, file_modified, line_offset)` (L354) persists the count. BufRead::lines yields a final line without '\n' as Ok(..) (the `Err(_) => continue, // 容忍不完整的最后一行` comment assumes otherwise), so when the 60 s background sync (lib.rs:1127-1148) reads a transcript while Claude Code is mid-append, the half-written line is counted; on the next pass `if line_offset <= last_offset { continue; }` skips it even though it is now complete, and that assistant message is never imported. sync_single_codex_file has the same pattern (session_usage_codex.rs:422-428, 589): the half-read token_count event is counted, next run it only updates prev_total and its own delta (that turn's tokens) is never inserted.

**Proposal.** In session_usage.rs add `pub(crate) fn complete_lines<R: BufRead>(reader: R) -> impl Iterator<Item = Option<String>>` built on `read_until(b'\n', &mut buf)`: yields one item per newline-terminated line (Some(text) with the trailing `\n` / `\r\n` stripped, None when the bytes are not valid UTF-8 — still counted as a line, matching today's behaviour), does NOT yield a trailing fragment that has no `\n` at EOF, and stops on an I/O error. Use it in sync_single_file (`for line in complete_lines(reader) { line_offset += 1; if line_offset <= last_offset { continue; } let Some(line) = line else { continue }; ...`) and sync_single_codex_file (same shape), and in codex_history_replay_boundary / read_codex_session_identity loops (session_usage_codex.rs:103, 135) so line numbering stays consistent. Persisted offsets therefore only ever cover complete lines. (Byte offsets to avoid re-reading whole files are out of scope.)

**Acceptance criteria.**
- Claude: file `<line1>\n<first half of line2>` synced -> stored last_line_offset == 1; after appending the rest of line2 + '\n' (and bumping mtime), the next sync imports line2's message
- Codex: a token_count event that is partial at the first sync is imported with the correct delta after completion; the sum of imported deltas equals the final cumulative total
- complete_lines unit tests: empty input, CRLF, last line without newline (not yielded), invalid UTF-8 (yielded as None)
- Files ending with '\n' behave exactly as before; all existing session_usage* tests pass

**Test plan.** session_usage.rs: `complete_lines_*` unit tests and `test_sync_does_not_consume_partial_trailing_line`; session_usage_codex.rs: `test_codex_partial_trailing_event_imported_after_completion` (reuse write_jsonl/token_count helpers; write the partial bytes with std::fs::write). After each append call `File::options().write(true).open(p)?.set_modified(SystemTime::now() + Duration::from_secs(N))` so the mtime strictly increases. Run `cd src-tauri && cargo test --lib session_usage`.

**Risks.** A writer that never terminates its last line keeps that line unimported until it does (JSONL writers always terminate lines).

**Review notes.** Both accept; verified session_usage.rs:207-219 (offset incremented before parse, unterminated last line yielded by BufRead::lines) and the same pattern in session_usage_codex.rs. Took the design's iterator-form complete_lines helper (also used in codex_history_replay_boundary / read_codex_session_identity for consistent numbering) and its mtime-bump test advice.

#### DB-08

**Update existing session rows when a later transcript snapshot carries more tokens (Claude cross-sync splits, Gemini dead UPSERT)**

- Type: fix · Priority: P2 · Effort: M · Review value 4/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B18 (L4_db) · Status: planned
- Files: `src-tauri/src/services/usage_stats.rs`, `src-tauri/src/services/session_usage.rs`, `src-tauri/src/services/session_usage_gemini.rs`

**Problem.** Claude Code writes several JSONL lines per assistant message; early lines carry message_start usage (e.g. output 26, no stop_reason) and the last one the final usage (output 1349) — see the in-pass dedup at session_usage.rs:292-312 and test_dedup_by_message_id. That dedup only works within one pass: if the 60 s sync runs between those lines, the partial snapshot is inserted as `session:<msg_id>`, and on the next pass should_skip_session_insert (usage_stats.rs:352-361) returns true because proxy_request_id_exists, so the final usage is discarded and output tokens/cost stay under-counted for long streamed messages. Gemini needs the same and even ships `ON CONFLICT(request_id) DO UPDATE SET ...` (session_usage_gemini.rs:302-322, comment 'Gemini 全量重读可能携带更新值'), but it is unreachable: should_skip_session_insert is called first (L263) and returns early for every existing request_id. Side effect: the stale intermediate Claude row also fails the cross-source fingerprint (its output differs from the matching proxy row), so effective_usage_log_filter keeps BOTH it and the proxy row — double counting when the same request also went through the proxy.

**Proposal.** usage_stats.rs: add `pub(crate) struct ExistingSessionRow { pub data_source: String, pub model: String, pub input_tokens: i64, pub output_tokens: i64, pub cache_read_tokens: i64, pub cache_creation_tokens: i64 }`, `pub(crate) fn find_existing_row(conn, request_id) -> Result<Option<ExistingSessionRow>, AppError>` (data_source via data_source_expr so NULL = 'proxy'), and the pure rule `pub(crate) fn session_snapshot_supersedes(existing: &ExistingSessionRow, new: &DedupKey, data_source: &str) -> bool` = existing.data_source == data_source && (any of input/output/cache_read/cache_creation/model differs) && new.output_tokens as i64 >= existing.output_tokens (never downgrade). insert_session_log_entry (Claude, data_source 'session_log') and insert_gemini_session_entry ('gemini_session'): first `find_existing_row`; if Some and supersedes -> recompute cost exactly like the insert path and run `UPDATE proxy_request_logs SET model=?, request_model=?, input_tokens=?, output_tokens=?, cache_read_tokens=?, cache_creation_tokens=?, input_cost_usd=?, output_cost_usd=?, cache_read_cost_usd=?, cache_creation_cost_usd=?, total_cost_usd=? WHERE request_id=? AND COALESCE(data_source,'proxy')=?`, notify_log_recorded if changed, return Ok(true) (counted as imported); if Some and not superseding -> Ok(false); if None -> existing has_matching_proxy_usage_log check + INSERT OR IGNORE. Replace Gemini's dead `ON CONFLICT ... DO UPDATE` with plain INSERT OR IGNORE. Proxy-sourced rows are never modified. Codex/OpenCode keep should_skip_session_insert unchanged.

**Acceptance criteria.**
- Claude: sync a file containing only the intermediate line (output 26, no stop_reason), append the final line (output 1349, stop_reason end_turn), bump mtime, sync again -> exactly one row `session:<id>` with output_tokens 1349 and total_cost_usd recomputed from pricing
- A later snapshot with smaller output_tokens never overwrites a stored row (unit test of session_snapshot_supersedes)
- Gemini: session JSON rewritten with larger tokens for an existing message -> row updated; unchanged file -> no UPDATE and no notify
- A session request_id colliding with a proxy-sourced row (data_source 'proxy' or NULL) is never modified
- All existing session_usage*, usage_stats tests pass

**Test plan.** usage_stats.rs: `session_snapshot_supersedes_rules`, `find_existing_row_maps_null_data_source_to_proxy`. session_usage.rs: `test_sync_upgrades_partial_snapshot_on_next_pass` and `test_sync_never_downgrades_snapshot` (bump mtime with File::set_modified between passes). session_usage_gemini.rs: `test_resync_updates_changed_tokens`. Run `cd src-tauri && cargo test --lib session_usage usage_stats`.

**Risks.** Rows already rolled up and pruned cannot be corrected (unchanged). Extra notify events only when values change. DB-07 (writer refactor) must carry this update path over.

**Review notes.** Both revise to make it standalone (DB-07 now depends on it). Took the evidence problem text (adds the cross-source double-count side effect: the stale session row no longer matches the proxy fingerprint) and the design proposal (find_existing_row + pure session_snapshot_supersedes rule that never downgrades, explicit UPDATE, dead Gemini ON CONFLICT replaced by INSERT OR IGNORE, updates counted as imported so SessionSyncResult/TS types are unchanged).

#### DB-09

**Run usage-dashboard and session-sync commands on the blocking pool instead of the UI thread**

- Type: perf · Priority: P1 · Effort: M · Review value 4/5, confidence 4/5 (evidence lens: accept, design lens: revise)
- Batch: B18 (L4_db) · Status: planned
- Files: `src-tauri/src/commands/usage.rs`, `src-tauri/src/services/session_usage.rs`

**Problem.** Every command in commands/usage.rs is a synchronous `#[tauri::command] pub fn` (L11-328: get_usage_summary, get_usage_summary_by_app, get_usage_trends, get_provider_stats, get_model_stats, get_request_logs, get_request_detail, get_model_pricing, update_model_pricing, check_provider_limits, delete_model_pricing, sync_session_usage, get_usage_data_sources). Tauri 2 executes non-async commands on the main (event-loop/UI) thread, so each aggregate query (correlated dedup NOT EXISTS over the selected window, plus the per-row cost backfill in get_request_logs) and above all sync_session_usage (L278-325, rescans every Claude/Codex/Gemini/OpenCode log) freezes the window — including the spinner DataSourceBar shows during a manual sync. The dashboard fires ~8 of these per refresh and refreshes on every `usage-log-recorded` event while the proxy is busy, each waiting on the DB mutex that proxy writes also hold.

**Proposal.** In commands/usage.rs add `async fn run_db<T: Send + 'static>(db: Arc<Database>, f: impl FnOnce(&Database) -> Result<T, AppError> + Send + 'static) -> Result<T, AppError>` = `tauri::async_runtime::spawn_blocking(move || f(&db)).await.map_err(|e| AppError::Message(format!("后台任务失败: {e}")))?` (pattern: commands/import_export.rs:20-37). Convert all 13 commands to `pub async fn` taking `state: State<'_, AppState>`, cloning `state.db` (Arc<Database>) and running the existing body inside run_db; command names, parameter names and return types stay identical (no frontend change). Move the body of sync_session_usage into `pub fn sync_all_session_sources(db: &Database) -> Result<SessionSyncResult, AppError>` in services/session_usage.rs (pure move, same error aggregation) so the lib.rs periodic loop can call the same function (APP-05). Out of scope (owned by other tickets): spawn_blocking/serialization of the lib.rs periodic loop (APP-05) and event throttling / narrower invalidation in useUsageEventBridge (FEA-08).

**Acceptance criteria.**
- `rg -n '^pub fn' src-tauri/src/commands/usage.rs` finds no #[tauri::command]; every command is `pub async fn` and runs DB work via spawn_blocking
- Frontend invoke names/args unchanged: `pnpm typecheck` and `pnpm test:unit` pass without frontend edits
- sync_session_usage returns the same SessionSyncResult as before (aggregation moved verbatim into sync_all_session_sources)
- `cargo clippy --all-targets -- -D warnings` clean (no needless async / unused State warnings)

**Test plan.** Unit test for run_db (Ok passthrough and error passthrough using a Database::memory() in an Arc, driven with `tauri::async_runtime::block_on`). Existing usage_stats/session_usage tests cover the bodies. Run `cd src-tauri && cargo test --lib commands::usage session_usage && cargo clippy --all-targets`, then `pnpm typecheck && pnpm test:unit`.

**Risks.** Commands now execute concurrently with each other (previously serialized on the UI thread); all DB access still goes through the connection mutex, so correctness is unchanged. DB-10 edits get_model_pricing/update/delete bodies (land DB-09 first). Coordinate with APP-05 (lib.rs) and FEA-08 (frontend throttle).

**Review notes.** Evidence accepted the original (commands + lib.rs periodic loop + 1 s event throttle); design narrowed it to the command conversion. I checked the other areas: APP-05 (accepted by both APP lenses) already moves the lib.rs startup/periodic sync onto spawn_blocking and serializes it, and FEA-08 (kept in rev_FEA.json) adds the ~1 s trailing throttle in useUsageEventBridge, so the narrowed scope avoids three tickets editing the same code. Verified all 13 commands in commands/usage.rs are sync `#[tauri::command] pub fn` (main thread in Tauri 2).

#### DB-10

**Stop re-seeding built-in model prices that the user deleted**

- Type: fix · Priority: P2 · Effort: S · Review value 3/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B17 (L4_db) · Status: planned
- Files: `src-tauri/src/database/dao/model_pricing.rs`, `src-tauri/src/database/dao/mod.rs`, `src-tauri/src/database/schema.rs`, `src-tauri/src/commands/usage.rs`, `src-tauri/src/database/tests.rs`

**Problem.** delete_model_pricing (commands/usage.rs:262-275) only DELETEs the row, but get_model_pricing — refetched immediately because useDeleteModelPricing invalidates usageKeys.all (src/lib/query/usage.ts:383-391) — first calls `state.db.ensure_model_pricing_seeded()?` (L127), whose seed_model_pricing runs `INSERT OR IGNORE INTO model_pricing` for every built-in id (schema.rs:2376); Database::init does the same on every start (mod.rs:145). Deleting any built-in price (the panel offers Delete on every row, src/components/usage/PricingConfigPanel.tsx:421-428) therefore does nothing visible: the row reappears instantly. Other seeded entities already honour deletion (init_default_skill_repos, dao/skills.rs:239-263 with test deleted_default_skill_repo_is_not_restored; official providers' `official_providers_seeded` flag). get_model_pricing also re-executes ~200 seed/repair statements (174 seed INSERT OR IGNORE + 27 repair UPDATEs) in autocommit mode on every panel load.

**Proposal.** New src-tauri/src/database/dao/model_pricing.rs: `const DELETED_PRICING_KEY: &str = "model_pricing_deleted_builtin_ids"`; `pub(crate) fn load_deleted_pricing_ids(conn: &Connection) -> HashSet<String>` (reads the settings row; missing or invalid JSON -> empty set, never an error); `impl Database { pub fn delete_model_pricing(&self, model_id: &str) -> Result<(), AppError>` (trim id; in one transaction DELETE the row and add the id to the JSON array in `settings`) and `pub fn upsert_model_pricing(&self, model_id, display_name, input, output, cache_read, cache_creation) -> Result<(), AppError>` (INSERT OR REPLACE + remove the id from the tombstone set, one transaction) }`. commands/usage.rs: delete_model_pricing/update_model_pricing delegate to these (validation + backfill call stay in the command); remove `state.db.ensure_model_pricing_seeded()?` from get_model_pricing (startup and restore already seed). schema.rs: seed_model_pricing loads the tombstone set once and skips those ids (repair_current_model_pricing only UPDATEs existing rows, so it cannot resurrect them); wrap seed + repair in ensure_model_pricing_seeded_on_conn in `SAVEPOINT seed_model_pricing` / `RELEASE` (ROLLBACK TO on error) so the ~200 seed/repair statements share one write transaction and nesting inside staging/migration transactions stays legal.

**Acceptance criteria.**
- After db.delete_model_pricing("gpt-5.5"), ensure_model_pricing_seeded() keeps it absent; a `Database::init`-equivalent sequence (create_tables + apply_schema_migrations + ensure_model_pricing_seeded on the same connection) also keeps it absent
- db.upsert_model_pricing("gpt-5.5", ...) persists the row and clears the tombstone; a later delete + reseed again keeps it absent
- Corrupt tombstone JSON in settings does not fail seeding (treated as empty)
- Non-deleted built-ins are still inserted (schema_model_pricing_is_seeded_on_init and model_pricing_seed_repairs_known_outdated_builtin_prices pass)

**Test plan.** database/tests.rs: `deleted_builtin_model_pricing_is_not_reseeded`, `readding_deleted_builtin_clears_tombstone`, `corrupt_pricing_tombstone_is_ignored`. Run `cd src-tauri && cargo test --lib database`.

**Risks.** Tombstones live in the `settings` table, which WebDAV/S3 sync carries — deletions propagate across devices (consistent with other settings). Overlaps commands/usage.rs with DB-09 (land DB-09 first). Ordering only: edits get_model_pricing/update/delete bodies that DB-09 wraps in run_db, and ensure_model_pricing_seeded_on_conn whose visibility DB-04 changes; whichever lands second rebases trivially.

**Review notes.** Both revise; resurrection of deleted built-in prices verified (get_model_pricing re-seeds at commands/usage.rs:127 via INSERT OR IGNORE). Took the design proposal (DAO module with Database methods so the logic is unit-testable, SAVEPOINT because seeding runs inside staging/migration transactions) and the evidence lens's corrected statement count (~200, not ~330). Dependency on DB-09 downgraded to an overlap (ordering only).

#### DB-13

**Add a 'detailed request log retention' setting instead of the hard-coded 30 days**

- Type: feature · Priority: P2 · Effort: M · Review value 3/5, confidence 4/5 (evidence lens: accept, design lens: accept)
- Batch: B19 (L4_db) · Status: planned
- Files: `src-tauri/src/settings.rs`, `src-tauri/src/database/mod.rs`, `src-tauri/src/database/backup.rs`, `src/types.ts`, `src/components/settings/BackupListSection.tsx`, `src/components/settings/SettingsPage.tsx`, `src/i18n/locales/en.json`, `src/i18n/locales/zh.json`, `src/i18n/locales/zh-TW.json`, `src/i18n/locales/ja.json`

**Problem.** rollup_and_prune(30) is hard-coded in Database::init (mod.rs:151) and periodic maintenance (backup.rs:279). After 30 days detail rows are irreversibly collapsed into daily rollups (usage_rollup.rs:60-180): per-request logs, cost breakdowns, latency and hourly trends disappear, and custom ranges older than 30 days only show day-granular totals. Users who need longer audit trails have no knob, although the analogous backup knobs already exist (backup_interval_hours / backup_retain_count, settings.rs:472-478, effective_* at 1065-1088, UI in BackupListSection.tsx:165-240).

**Proposal.** settings.rs: add `#[serde(default, skip_serializing_if = "Option::is_none")] pub usage_log_retain_days: Option<u32>` to AppSettings (camelCase `usageLogRetainDays` via the existing rename_all) and `pub fn effective_usage_log_retain_days() -> i64` (default 30, clamped to [30, 365] so the 30d dashboard preset always has full detail). Replace `rollup_and_prune(30)` in mod.rs:151 and backup.rs:279 with `rollup_and_prune(crate::settings::effective_usage_log_retain_days())`. Frontend: add `usageLogRetainDays?: number` to Settings in src/types.ts; BackupListSection gets a `usageLogRetainDays` prop and a Select (30/60/90/180/365 days) next to backup retention calling `onSettingsChange({ usageLogRetainDays: Number(v) })`, with helper text explaining that older requests are summarized into daily totals and that lowering the value prunes at the next maintenance run; SettingsPage passes the prop and widens the onSettingsChange type. Add keys to en/zh/zh-TW/ja.

**Acceptance criteria.**
- Default behaviour unchanged (30 days) when the setting is absent
- With usageLogRetainDays = 90, periodic_backup_if_needed keeps a 40-day-old request log row; with 30 it is rolled up
- Values < 30 or > 365 are clamped; the setting round-trips through get/save settings (camelCase JSON)
- en/zh/zh-TW/ja contain the new keys; changing the select calls onSettingsChange({ usageLogRetainDays })

**Test plan.** settings.rs unit test for default/clamping; backup.rs #[serial] test `periodic_maintenance_respects_custom_log_retention` (pattern of periodic_maintenance_runs_even_when_auto_backup_disabled); vitest case in tests/components/SettingsDialog.test.tsx (or a new BackupListSection test). Run `cd src-tauri && cargo test --lib`, `pnpm typecheck && pnpm test:unit && pnpm format:check`.

**Risks.** Longer retention grows the DB (mention in helper text). Lowering the value prunes at the next maintenance run (expected, irreversible) — helper text should say so. DB-03's preserved-table copy during sync import grows with retention. DB-16 and FEA-20 also edit BackupListSection.tsx; CFG-02/CFG-03/APP-15 edit other functions of settings.rs (low conflict).

**Review notes.** Both accept; rollup_and_prune(30) hard-coded at mod.rs:151 and backup.rs:279, backup knobs and UI pattern exist. Took the design's more explicit proposal (serde attributes, props/type changes, helper text about irreversible pruning); added cross-ticket overlap notes.

#### DB-16

**Exempt user-renamed DB backups from auto-retention and cover backup management with tests**

- Type: fix · Priority: P2 · Effort: S · Review value 3/5, confidence 5/5 (evidence lens: accept, design lens: accept)
- Batch: B15 (L4_db) · Status: planned
- Files: `src-tauri/src/database/backup.rs`, `src/components/settings/BackupListSection.tsx`, `src/i18n/locales/en.json`, `src/i18n/locales/zh.json`, `src/i18n/locales/zh-TW.json`, `src/i18n/locales/ja.json`

**Problem.** cleanup_db_backups (backup.rs:337-367) treats every *.db file in backups/ as rotatable: it sorts all of them by mtime and deletes the oldest beyond effective_backup_retain_count (default 10). Backups renamed through rename_backup (L609-661) — the only way to label a snapshot such as 'before-upgrade' — are deleted like any auto snapshot once enough newer ones exist, and new ones are created often: daily periodic backup, pre-migration backup, every restore's safety backup (L573), every SQL/WebDAV/S3 import (L102) and auto-vacuum rebuilds. Entries whose metadata cannot be read sort first (`.ok()` -> None) and are deleted first. Database::rename_backup/delete_backup/list_backups/cleanup_db_backups have no tests (tests/import_export_sync.rs:920-1017 only covers ConfigService JSON backups).

**Proposal.** In cleanup_db_backups only entries whose file name matches `^db_backup_\d{8}_\d{6}(_\d+)?\.db$` (regex 1.10 is already a dependency; compile once via std::sync::LazyLock) participate in retention; any other .db file (renamed by the user) is kept until deleted manually. Sort key: `metadata().and_then(|m| m.modified()).ok()` mapped so that None sorts as newest (e.g. `Reverse`/`unwrap_or(SystemTime::now())`), never deleted first. Add a one-line hint under the backup list ('Renamed backups are kept until you delete them') in en/zh/zh-TW/ja and render it in BackupListSection.tsx.

**Acceptance criteria.**
- With retain = 2, a renamed 'keep-me.db' older than three auto backups survives cleanup and exactly the two newest auto backups remain
- rename_backup rejects '../x', 'a/b', 'a\\b', empty, >100 chars and an existing name; delete_backup rejects traversal and non-.db names
- list_backups returns newest first; hint text present in en/zh/zh-TW/ja

**Test plan.** backup.rs #[serial] tests using CC_SWITCH_TEST_HOME and update_settings(backup_retain_count): `cleanup_keeps_renamed_backups`, `rename_backup_validates_names`, `delete_backup_validates_names`, `list_backups_sorted_newest_first`. Run `cd src-tauri && cargo test --lib database::backup`, `pnpm test:unit && pnpm format:check`.

**Risks.** Users who rename many backups accumulate files (explicit choice, visible and deletable in the list).

**Review notes.** Both accept; cleanup_db_backups rotates every *.db incl. renamed files and deletes unreadable-mtime entries first. Took the design's precise regex/sort-key proposal (regex crate already a dependency; frontend already parses the same name pattern). Complements DB-04 (restore ordering) without conflicting.

### CFG — Client config writers, MCP & prompts

#### CFG-R1

**Restrict ~/.cc-switch data directory and cc-switch.db to owner-only permissions on unix**

- Type: security · Priority: P1 · Effort: S · Review value 3/5, confidence 4/5 (evidence lens: accept, design lens: missing (done by reconciler))
- Batch: B20 (L5_cfg) · Status: planned
- Files: `src-tauri/src/config.rs`, `src-tauri/src/database/mod.rs`, `src-tauri/src/database/backup.rs`, `src-tauri/tests/app_config_load.rs`

**Problem.** All provider API keys live in the SQLite database ~/.cc-switch/cc-switch.db, plus SQL/DB backups in ~/.cc-switch/backups and the WebDAV password / S3 secret in settings.json. Database::init (database/mod.rs:99-108) creates the directory with `std::fs::create_dir_all(parent)` (0755 under the usual umask 022) and opens the DB with `Connection::open(&db_path)` (SQLite creates it 0644; its -wal/-shm files inherit the DB file's mode). Nothing ever tightens these permissions: a repo-wide grep for set_mode/from_mode/0o700/0o600 finds only gemini_config.rs:170/185, settings.rs:687 (settings.json on create only) and the two proxy auth stores. Backups are written by atomic_write/file copies with default modes (database/backup.rs:66, 239). On any multi-user unix machine (shared workstation, dev server, CI box) every local user can read all stored API keys from the DB and its backups.

**Proposal.** Add `pub fn ensure_private_dir(path: &Path)` and `pub fn ensure_private_file(path: &Path)` in config.rs: #[cfg(unix)] if `mode & 0o077 != 0`, chmod to 0o700 / 0o600; log::warn on failure and never return an error (startup must not fail because of chmod); no-ops on non-unix. In Database::init (database/mod.rs:99-108): after create_dir_all, call ensure_private_dir(parent) only when parent is the default app config dir (config::get_home_dir().join(".cc-switch"), i.e. no app_store override is set); for a user-chosen override dir leave the directory mode alone (it may be a shared/synced folder) and only tighten files. After Connection::open, call ensure_private_file(&db_path) and, if they exist, on `cc-switch.db-wal` / `cc-switch.db-shm`. In database/backup.rs where the backups dir is created (create_dir_all at ~:309, plus any other create_dir_all of the backups dir), call ensure_private_dir(&backup_dir) (cc-switch owns this subdir even under an override).

**Acceptance criteria.**
- On unix, after Database::init with the default location, ~/.cc-switch is 0700 and cc-switch.db is 0600, including for a pre-existing 0755 dir / 0644 DB.
- With an app-config-dir override, the DB file becomes 0600 but the override directory's own mode is left unchanged.
- The backups directory is 0700 after a DB backup is created.
- A chmod failure only logs a warning; Database::init still succeeds.
- No behaviour change on Windows; cargo test and cargo clippy --all-targets -- -D warnings pass.

**Test plan.** #[cfg(unix)] unit tests in config.rs on tempfile::tempdir paths: ensure_private_dir 0755 -> 0700, ensure_private_file 0644 -> 0600, already-private paths untouched, nonexistent path is a silent no-op. Integration test in src-tauri/tests/app_config_load.rs (test_mutex + reset_test_fs + ensure_test_home): pre-create <test home>/.cc-switch with mode 0755, call support::create_test_state() (which runs Database::init), assert dir mode & 0o777 == 0o700 and cc-switch.db mode & 0o777 == 0o600. Run: cd src-tauri && cargo test --test app_config_load && cargo test config::.

**Risks.** Users who intentionally share ~/.cc-switch with another account would lose access; this is the expected secure default and override dirs are left alone. Check for a duplicate ticket in the database/backup area before scheduling. The integration test must restore nothing global: reset_test_fs recreates the test home each time.

**Review notes.** New ticket from the evidence lens; design lens not run, done here. Re-verified database/mod.rs:99-108 (create_dir_all + Connection::open, default modes), backup dir creation at database/backup.rs:309, and that the only chmod-style hardening in the crate is gemini_config.rs, settings.rs:687 (on create) and the two proxy auth stores. Value: the DB holds every provider API key, and default homes on macOS (0755) and several Linux distros let other local accounts traverse into ~/.cc-switch. Proposal is minimal, warn-only and keeps user-chosen override dirs untouched; added database/backup.rs to files (the proposal edits it). No duplicate found in the DB area.

#### CFG-01

**Harden config::atomic_write: private perms from creation, fsync, temp cleanup, symlink-preserving rename**

- Type: security · Priority: P1 · Effort: M · Review value 4/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B20 (L5_cfg) · Status: planned
- Files: `src-tauri/src/config.rs`, `src-tauri/src/codex_config.rs`, `src-tauri/src/gemini_config.rs`

**Problem.** Every live-config write (Claude settings, Codex auth.json/config.toml, Gemini .env, MCP files, prompts, Hermes/OpenClaw configs) goes through config::atomic_write (config.rs:297-354). (1) Secret exposure: config.rs:317-321 `let mut f = fs::File::create(&tmp)...; f.write_all(data)...; f.flush()` creates the temp file with the umask default (typically 0644) and writes the payload into it; the target's mode is copied only afterwards and the error is ignored (config.rs:323-330, `let _ = fs::set_permissions(&tmp, ...)`). A file that does not exist yet stays 0644: Codex auth.json is written via `write_json_file(&auth_path, auth)?` (codex_config.rs:244, rollback `atomic_write(&auth_path, &bytes)` at :250) inside ~/.codex (created 0755 by create_dir_all), so an API key written for a user who never ran `codex login` is world-readable; even when an existing auth.json is 0600 the temp file holds the secret at 0644 until the chmod. (Gemini .env is less exposed: write_gemini_env_atomic chmods ~/.gemini to 0700 before writing (gemini_config.rs:163-171) and the file to 0600 afterwards (:179-187); that post-hoc chmod becomes redundant with a private writer.) (2) Durability: no `sync_all()` before `fs::rename(&tmp, path)` (config.rs:346) and no parent-dir fsync, so a crash/power loss can leave a zero-length config (classic ext4/xfs rename-without-fsync). (3) The temp file `{file_name}.tmp.{nanos}` (config.rs:311-315) is leaked whenever write or rename fails, and two writers in the same clock tick share one temp path (File::create truncates the other writer's temp). (4) Symlinks: `fs::rename` replaces a symlinked config (dotfile managers: ~/.claude/settings.json -> ~/dotfiles/...) with a regular file, silently detaching the user's dotfiles. (5) Windows: config.rs:334-341 removes the target before renaming even though std::fs::rename on Windows already replaces an existing file (MoveFileExW + MOVEFILE_REPLACE_EXISTING), creating a window with no file at all.

**Proposal.** Rewrite config::atomic_write around one internal fn `atomic_write_with_mode(path: &Path, data: &[u8], private: bool) -> Result<(), AppError>`; `atomic_write(path, data)` calls it with private=false and a new `pub fn atomic_write_private(path, data)` with private=true. Also add `pub fn write_json_file_private<T: Serialize>(path, data)` (same as write_json_file incl. sort_json_keys, but via atomic_write_private). Steps: (a) Destination: if `fs::symlink_metadata(path)` says symlink, resolve it: `fs::canonicalize(path)` when the target exists, otherwise `link.parent().join(fs::read_link(path)?)` for a dangling link. Write to the resolved path (temp file in the resolved parent, so rename stays on one filesystem). If creating the temp file in the resolved parent fails (e.g. read-only /nix/store targets from home-manager), log::warn and fall back to today's behaviour (write next to `path`, replacing the link). (b) Temp file: name `.{file_name}.tmp.{pid}.{n}` where n comes from a static AtomicU64; open with `OpenOptions::new().write(true).create_new(true)` (unix: `.mode(0o600)` when private, else `.mode(0o666)` so the umask applies exactly as today); retry with the next counter on AlreadyExists (max 16). tempfile::Builder (already a regular dependency, used in database/backup.rs) is an acceptable alternative if it yields the same mode semantics. (c) unix permissions before any byte is written: private -> `file.set_permissions(0o600)`; non-private with an existing target -> exact copy of the target's mode via `file.set_permissions` (fchmod, not path chmod); non-private new file -> leave the umask-derived mode. (d) `write_all`, then `sync_all()`. (e) Rename: unix `fs::rename`, then best-effort `File::open(parent)?.sync_all()` (ignore errors). Windows: try `fs::rename` first; only if it fails with PermissionDenied fall back to remove+rename (today's logic). (f) A small RAII guard struct removes the temp path in Drop unless the rename succeeded. Callers: codex_config.rs:244 -> write_json_file_private, :250 -> atomic_write_private; gemini_config.rs:176 -> atomic_write_private (after create_dir_all) and delete the post-rename chmod block (:179-187). Keep the parent-dir 0700 logic in write_gemini_env_atomic unchanged.

**Acceptance criteria.**
- unix: a new file written by atomic_write_private has mode 0o600; an existing 0o644 file rewritten by atomic_write_private becomes 0o600; the temp file never exists with a broader mode (opened with create_new + final mode, fchmod before write).
- unix: atomic_write preserves an existing target's mode exactly (0o640 stays 0o640, 0o600 stays 0o600) and a new non-private file gets the same mode as before this change (0o666 & !umask).
- Writing through a symlink updates the link target and `symlink_metadata(link)` still reports a symlink; a dangling symlink creates its target file; if the target directory is not writable the write falls back to replacing the link and still succeeds.
- When the rename fails (destination path is a non-empty directory) atomic_write returns Err and the parent directory contains no `.tmp.` entries.
- 8 threads writing different payloads to the same path all return Ok and the final content equals exactly one of the payloads (no interleaving, no leftover temp files).
- Codex auth.json (write_codex_live_atomic) and Gemini .env (write_gemini_env_atomic) are created with mode 0o600 on unix.
- cargo test, cargo clippy --all-targets -- -D warnings and cargo fmt --check pass.

**Test plan.** Add tests to the existing `#[cfg(test)] mod tests` in src-tauri/src/config.rs using tempfile::tempdir (no global state): (1) #[cfg(unix)] atomic_write_private on a new path -> mode & 0o777 == 0o600; (2) #[cfg(unix)] pre-create 0o644 file, atomic_write_private -> 0o600; (3) #[cfg(unix)] pre-create 0o640, atomic_write -> still 0o640; (4) #[cfg(unix)] target.json + std::os::unix::fs::symlink(link.json -> target.json); atomic_write(link) -> link still symlink, target has new bytes; (5) dangling symlink -> target created; (6) path is a non-empty dir -> Err and read_dir has no entry containing ".tmp."; (7) 8 threads x same path -> all Ok, content in payload set, no temp leftovers. In codex_config.rs and gemini_config.rs add one #[cfg(unix)] #[serial_test::serial] test each: set CC_SWITCH_TEST_HOME to a tempdir, call write_codex_live_atomic(&json!({"OPENAI_API_KEY":"k"}), None) / write_gemini_env_atomic(&map), assert file mode 0o600, then restore the env var. Run: cd src-tauri && cargo test config:: codex_config:: gemini_config:: && cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --check.

**Risks.** Following symlinks is a behaviour change (intended); the read-only-target fallback keeps home-manager/nix setups working. fsync adds a few ms per write; with the current per-server MCP projection (see CFG-06) a provider switch may do many writes of ~/.claude.json, so land CFG-05's no-op skip soon after. canonicalize can fail on exotic mounts: fall back to the original path. Windows code path is only compile-checked here (cargo check on Linux won't build cfg(windows)); keep it minimal. Out of scope: proxy/providers/copilot_auth.rs:~1264 and codex_oauth_auth.rs:~802 carry private copies of the same write pattern; they can adopt atomic_write_private in a follow-up.

**Review notes.** Both lenses revise; facts agree (config.rs:297-354 File::create temp, ignored set_permissions, no fsync, nanos temp name, rename replaces symlinks, Windows remove-then-rename; codex_config.rs:244/250). Took the evidence correction that Gemini .env exposure is mitigated by the 0700 parent chmod (gemini_config.rs:163-171, re-verified) and the design proposal (atomic_write_with_mode, fchmod before write, create_new+retry, RAII cleanup, read-only symlink-target fallback, Windows rename-first). Private copies in copilot_auth.rs/codex_oauth_auth.rs left out of scope.

#### CFG-02

**settings.json: atomic 0600 writes, per-field lenient load and quarantine instead of silent reset to defaults**

- Type: fix · Priority: P1 · Effort: M · Review value 4/5, confidence 4/5 (evidence lens: accept, design lens: revise)
- Batch: B21 (L5_cfg) · Status: planned
- Files: `src-tauri/src/settings.rs`
- Depends on: CFG-01

**Problem.** ~/.cc-switch/settings.json holds the WebDAV password and S3 secret access key (settings.rs WebDavSyncSettings.password / S3SyncSettings.secret_access_key) but save_settings_file (settings.rs:664-698) writes it in place: `OpenOptions::new().create(true).write(true).truncate(true).mode(0o600).open(&path)` then `write_all`. A crash mid-write leaves a truncated file, and `.mode(0o600)` only applies on creation, so a pre-existing 0644 file keeps exposing the secrets. On load (settings.rs:639-661) any deserialize error does `log::warn!("解析设置文件失败，将使用默认设置..."); Self::default()`. One bad field (e.g. an unknown `skillSyncMethod`/`skillStorageLocation` enum value written by a newer version after a downgrade, or a hand edit) discards every setting: config-dir overrides, sync credentials, current provider ids and local migration markers. The next mutate_settings/update_settings then overwrites the file with defaults, so the data is permanently lost with no copy. reload_settings (settings.rs:869-878) uses the same loader.

**Proposal.** (1) Split the writer: `fn save_settings_to_path(path: &Path, settings: &AppSettings) -> Result<(), AppError>` (serialize as today, then config::atomic_write_private from CFG-01; non-unix = plain atomic write) and make save_settings_file call it with settings_path(); delete the hand-rolled unix/non-unix OpenOptions branches. (2) Add `fn load_from_path(path: &Path) -> AppSettings` (pure, no global store) and make load_from_file (and therefore reload_settings) call it. Algorithm: read file (missing/unreadable -> default, as today); try `serde_json::from_str::<AppSettings>`; on success normalize_paths and return. On failure parse as serde_json::Value. If it is an object, for each (key, value) probe `serde_json::from_value::<AppSettings>(json!({ key: value }))`; keep keys that succeed, log::warn each dropped key with its error; deserialize the kept object (cannot fail since every field has #[serde(default)]), normalize_paths, return. If not valid JSON or not an object, use AppSettings::default(). (3) In every failure branch (any key dropped, invalid JSON, non-object), first copy the original bytes to `settings.json.corrupt-<YYYYmmddHHMMSS>` in the same dir (fs::copy; on name collision append `-N`), log the path, and ignore copy errors. (4) Keep normalize_paths unchanged.

**Acceptance criteria.**
- save_settings_file writes via temp file + rename; on unix the resulting file is 0o600 even if it previously existed as 0o644.
- load_from_path on {"language":"en","skillSyncMethod":"bogus","claudeConfigDir":"/x","webdavSync":{...valid...}} returns claude_config_dir=/x, language=en, webdav_sync intact, skill_sync_method=default.
- Any load that drops data (bad key, invalid JSON, non-object root) leaves a settings.json.corrupt-* file with byte-identical original content before anything can be written back.
- A valid settings.json loads exactly as before (same struct, no corrupt-* file created).
- `serde_json::from_str::<AppSettings>("{}")` succeeds (guard test so a future field without #[serde(default)] is caught).
- cargo test passes; new tests use tempdirs and never touch the real HOME.

**Test plan.** Unit tests in the existing settings.rs `mod tests`, all on tempfile::tempdir paths (no global store, no CC_SWITCH_TEST_HOME needed): (a) valid file round-trips through load_from_path with no corrupt-* created; (b) {"language":"en","skillSyncMethod":"bogus","claudeConfigDir":"/x","webdavSync":{...valid...}} keeps the other fields, resets skill_sync_method, and a corrupt-* file with identical bytes exists; (c) {"language":42,...} drops only language; (d) garbage bytes -> default + corrupt-*; (e) `[1,2]` root -> default + corrupt-*; (f) `serde_json::from_str::<AppSettings>("{}")` succeeds; (g) #[cfg(unix)] pre-create a 0o644 file, call save_settings_to_path, assert mode & 0o777 == 0o600. Run: cd src-tauri && cargo test settings:: && cargo test.

**Risks.** Per-key probing relies on every AppSettings field having #[serde(default)] (true today; add a test that {} deserializes so a future non-default field is caught). Some fields with #[serde(flatten)] or aliases may need special handling; check with the probe test. Writing quarantine files must never fail the load; ignore their errors.

**Review notes.** Evidence accept, design revise; facts agree (settings.rs:639-661 any deserialize error -> Self::default(); 664-698 truncate+write_all with .mode(0o600) only on create; every AppSettings field has #[serde(default)], no deny_unknown_fields). Merged the design algorithm (load_from_path, per-key probe, corrupt-* naming with -N) with the evidence test approach (split a pure save_settings_to_path so the 0600 test never touches the global SETTINGS_STORE; reload_settings is not exported from lib.rs).

#### CFG-03

**Fix settings lost updates: lock across read-merge-save and keep backend-owned fields out of frontend saves**

- Type: fix · Priority: P1 · Effort: M · Review value 4/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B21 (L5_cfg) · Status: planned
- Files: `src-tauri/src/settings.rs`, `src-tauri/src/commands/settings.rs`
- Depends on: CFG-02

**Problem.** save_settings (commands/settings.rs:62-71) takes `let existing = crate::settings::get_settings();` (a snapshot outside any lock), merges, and calls `crate::settings::update_settings(merged)`; update_settings (settings.rs:748-758) even writes the file before taking the write lock. Background writers mutate the same store in between: set_current_provider on provider switch / proxy failover (services/provider/mod.rs:2221,2673; services/provider/live.rs:1561; services/proxy.rs:2526) and update_webdav_sync_status/update_s3_sync_status (settings.rs:1115-1143). Those changes are lost. The unify-codex rollback (commands/settings.rs:85, `crate::settings::update_settings(existing)`) runs after a potentially slow reapply_current_codex_official_live and restores the whole stale snapshot, reverting anything changed concurrently. Independently, merge_settings_for_save (commands/settings.rs:13-52) only treats `local_migrations` as backend-owned; the eight `current_provider_*` fields and `webdav_sync.status` / `s3_sync.status` (last_remote_etag and manifest hashes used for sync conflict detection) are taken from the frontend payload. Several UI paths save a stale cached settings object wholesale: `const { webdavSync: _, ...rest } = settingsData; await settingsApi.save({ ...rest, commonConfigConfirmed: true })` (src/components/providers/forms/ProviderForm.tsx:281-283, UsageScriptModal.tsx:467-469, FirstRunNoticeDialog.tsx:29-30), and the Settings page builds its payload from a form draft (src/hooks/useSettings.ts ~182-222, 320-361, stripping only webdavSync/s3Sync). The ['settings'] query is not refreshed on provider switch, so such a save after a tray switch/failover rewrites currentProviderClaude (etc.) back to the old id and replays a stale s3Sync.status. Also get_settings_for_frontend sets webdav_backup=None (settings.rs:744), so every frontend save erases the legacy webdav_backup field.

**Proposal.** (1) settings.rs: add `pub fn update_settings_with<F>(f: F) -> Result<(AppSettings, AppSettings), AppError> where F: FnOnce(&AppSettings) -> AppSettings` returning (previous, saved): take the write lock (poison-recovering like mutate_settings), call f(&guard), normalize_paths, save_settings_file, swap, return. Change update_settings to save while holding the write lock (same order as mutate_settings, settings.rs:760-774). (2) commands/settings.rs save_settings: `let (existing, merged) = crate::settings::update_settings_with(|existing| merge_settings_for_save(settings, existing))?;` and derive unify_codex_changed/unify_codex_enabled from (existing, merged). (3) Rollback: add a pure `fn restore_unify_fields(current: &AppSettings, previous: &AppSettings) -> AppSettings` (clone current, copy unify_codex_session_history and unify_codex_migrate_existing from previous) and replace `update_settings(existing)` with `update_settings_with(|cur| restore_unify_fields(cur, &existing))`, so concurrent changes are not reverted. (4) merge_settings_for_save: additionally copy from `existing` unconditionally: current_provider_claude, _claude_desktop, _codex, _gemini, _grokbuild, _opencode, _openclaw, _hermes, and webdav_backup; for webdav_sync and s3_sync, when incoming is Some set `incoming.status = existing.status.clone()` if existing is Some, else `Default::default()`. Add a comment explaining these are backend-owned. Frontend unchanged (the backend now ignores the stale fields those dialogs replay).

**Acceptance criteria.**
- save_settings performs read, merge, save and swap under one write-lock acquisition (no get_settings() snapshot before the merge).
- update_settings persists while holding the write lock.
- A payload with currentProviderClaude='old' when the store has 'new' leaves 'new' stored; same for each of the 8 current_provider_* fields.
- A payload with a stale webdavSync.status / s3Sync.status does not change the stored status, while user-editable fields in the same payload (baseUrl, username, enabled, bucket...) are applied; incoming sync with no existing sync gets a default status.
- webdav_backup present in the store survives a frontend save that omits it.
- The unify-codex rollback restores only unify_codex_session_history / unify_codex_migrate_existing and does not revert other concurrently changed settings.
- Existing password / secret refill behaviour and tests in commands/settings.rs remain unchanged.
- cargo test passes.

**Test plan.** Unit tests in commands/settings.rs `mod tests` (pure merge): (a) table over the 8 current_provider_* fields: existing Some("new"), incoming Some("old") -> "new"; incoming None -> existing kept; (b) webdav: existing status.last_sync_at=Some(200), incoming status.last_sync_at=Some(100) + changed base_url -> merged keeps 200 and the new base_url; same for s3; (c) incoming webdav Some while existing None -> status == default; (d) webdav_backup preserved; (e) restore_unify_fields: current has language='en' and current_provider_claude='p2', previous has unify flag false -> result has unify false AND keeps language/provider. settings.rs `mod tests`, #[serial_test::serial] with a CC_SWITCH_TEST_HOME tempdir: thread A calls update_settings_with(|s| { tx.send(()); sleep(50ms); let mut n = s.clone(); n.language = Some("en".into()); n }); main waits on rx then calls set_current_provider(&AppType::Claude, Some("p2")) (blocks until A finishes); join; assert get_settings() has language en AND current_provider_claude p2. Run: cd src-tauri && cargo test settings && cargo test.

**Risks.** No UI path legitimately sets current provider ids via save_settings (rg 'currentProvider' src/ shows only schema/types; switching goes through provider commands). Holding the lock during file I/O slightly increases contention; settings writes are rare. Same file as CFG-02; implement after it.

**Review notes.** Both revise; facts agree (commands/settings.rs:62-71 snapshot-merge-save; merge only protects local_migrations; update_settings saves before locking at settings.rs:748-758; background writers set_current_provider / update_*_sync_status). Conflict on the rollback at commands/settings.rs:85: design kept update_settings(existing), evidence replaced it. Re-read the code: the rollback restores the whole stale snapshot after a slow live rewrite, so it can revert concurrent switches; took the evidence fix (restore only the two unify fields) via a testable pure helper. Added design items: webdav_backup preservation (get_settings_for_frontend nulls it, settings.rs:744) and status handling when existing sync is None, plus the deterministic channel+sleep test. Cross-area: APP-15 is a duplicate of the locking half (APP design lens already rejected it as dup of CFG-03); keep only this one.

#### CFG-04

**Gemini MCP sync overwrites user timeout and injects 60000ms into every server**

- Type: fix · Priority: P1 · Effort: S · Review value 4/5, confidence 5/5 (evidence lens: accept, design lens: revise)
- Batch: B24 (L5_cfg) · Status: planned
- Files: `src-tauri/src/gemini_mcp.rs`

**Problem.** gemini_mcp::set_mcp_servers_map (gemini_mcp.rs:76-166) post-processes every server with `const DEFAULT_STARTUP_MS: u64 = 10_000; const DEFAULT_TOOL_MS: u64 = 60_000;` ... `.unwrap_or(DEFAULT_STARTUP_MS)` ... `.unwrap_or(DEFAULT_TOOL_MS)` ... `obj.insert("timeout", final_timeout)` (gemini_mcp.rs:128-153). Because every sync is a read->rewrite of the whole mcpServers map (mcp/gemini.rs:115-144: read_mcp_servers_map then set_mcp_servers_map), this runs over ALL live entries, including servers cc-switch does not manage: (a) an entry with Gemini's native `timeout: 300000` and no startup/tool fields is rewritten to `timeout: 60000` on every MCP toggle/provider switch; (b) every entry without a timeout gets an explicit `timeout: 60000`, which is 10x shorter than Gemini CLI's own default of 600000 ms, so long-running tools start timing out. Also `extract_timeout(.., "startup_timeout_sec", ..).or_else(|| extract_timeout(.., "startup_timeout_ms", ..))` short-circuits, so when both the _sec and _ms keys exist the _ms key is left in the Gemini file. gemini_mcp.rs has no tests.

**Proposal.** Extract the per-entry conversion from set_mcp_servers_map into a pure `fn to_gemini_spec(id: &str, spec: &Value) -> Result<Value, AppError>` (server-unwrapping, http url->httpUrl, UI-field stripping, timeout logic) and call it in the loop. Timeout rule: always remove all of startup_timeout_sec, startup_timeout_ms, tool_timeout_sec, tool_timeout_ms (sec values x1000, fractional allowed); if the spec already has a numeric `timeout`, keep it unchanged (Gemini-native wins); else if at least one cross-app value was present, set timeout = max(present values); else write no timeout key. Delete DEFAULT_STARTUP_MS / DEFAULT_TOOL_MS.

**Acceptance criteria.**
- to_gemini_spec on {command:'x', timeout:300000} keeps timeout 300000.
- to_gemini_spec on {command:'x'} produces no `timeout` key.
- {command:'x', tool_timeout_sec:120} -> timeout 120000 and none of the 4 cross-app keys remain; {startup_timeout_sec:5, startup_timeout_ms:9000} -> both keys removed.
- {command:'x', timeout:5000, tool_timeout_sec:120} -> timeout 5000, cross-app keys removed.
- {tool_timeout_sec:1.5} -> timeout 1500.
- An unmanaged live entry with timeout 300000 in ~/.gemini/settings.json still has 300000 after McpService::sync_all_enabled projects a different server.
- Existing tests (tests/mcp_commands.rs gemini cases) pass.

**Test plan.** New `#[cfg(test)] mod tests` in gemini_mcp.rs for to_gemini_spec covering the cases above plus http (type http + url -> httpUrl, no type key) and stripping of homepage/docs/tags. Integration test in src-tauri/tests/mcp_commands.rs (test_mutex + reset_test_fs + ensure_test_home): create ~/.gemini/settings.json {"theme":"x","mcpServers":{"ext":{"command":"a","timeout":300000}}}, create state with one DB server enabled for gemini (no timeouts), call McpService::sync_all_enabled, assert ext.timeout==300000, managed entry has no timeout, theme unchanged. cargo test gemini_mcp && cargo test --test mcp_commands.

**Risks.** Users who implicitly relied on the injected 60 s get Gemini CLI's default (longer) instead, which is the documented CLI behaviour. Same function is restructured by CFG-05; land CFG-04 first.

**Review notes.** Evidence accept, design revise; both verified gemini_mcp.rs:128-153 (defaults always applied, insert overwrites native timeout) and that mcp/gemini.rs:115-144 re-processes the whole live map on every write, so unmanaged entries are clobbered too. Took the design pure-fn signature and concrete integration test; kept the evidence fact that Gemini CLI default is 600000 ms and the *_ms leak AC.

#### CFG-07

**Codex/Grok MCP TOML import/export correctness (url-only servers, unknown type aborts import, duplicated headers, swallowed parse errors)**

- Type: fix · Priority: P1 · Effort: M · Review value 4/5, confidence 5/5 (evidence lens: accept, design lens: accept)
- Batch: B25 (L5_cfg) · Status: planned
- Files: `src-tauri/src/mcp/codex.rs`, `src-tauri/src/mcp/grokbuild.rs`, `src-tauri/tests/mcp_commands.rs`

**Problem.** Several bugs in mcp/codex.rs. (1) Import: `let typ = entry_tbl.get("type").and_then(|v| v.as_str()).unwrap_or("stdio");` (codex.rs:75-78). Codex's native streamable-HTTP entries are `[mcp_servers.x] url = "https://..."` with no `type`. They are classified as stdio, have no command, fail validation and are silently skipped, so the user's remote servers never import. grokbuild.rs:68-74 already infers http from url. (2) For an unknown type, `log::warn!("跳过未知类型..."); return changed;` (codex.rs:146-149) returns from the whole import_servers_tbl closure, so every server after the first unknown one is skipped instead of only that entry. (3) Headers: the import core fields for http are `["type", "url", "http_headers"]` (codex.rs:85-89). A `headers` key is read as a fallback (128-144), but the generic extra-field pass (152-209) then copies the raw `headers` key again and can overwrite the normalized value. On export, json_server_to_toml_table uses the same core list (codex.rs:568-572), so a unified spec with `headers` is emitted twice: once as an `[mcp_servers.x.http_headers]` table (636-651) and again as an inline `headers` table from the generic pass (655-675). (4) remove_server_from_codex swallows TOML parse errors: `Err(e) => { log::warn!("解析 Codex config.toml 失败: {e}，跳过删除操作"); return Ok(()); }` (codex.rs:417-424). The UI reports success while the server is still active. remove_server_from_grokbuild has the same pattern (grokbuild.rs around line 170).

**Proposal.** (1) In import_from_codex's import_servers_tbl closure (mcp/codex.rs:66-238): when `type` is missing, use "http" if the table has `url`, else "stdio" (same rule as grokbuild.rs:68-74). (2) In the unknown-type arm (codex.rs:146-149) replace `return changed;` with `continue;` so only that entry is skipped. (3) Add "headers" to the http/sse core field list in both import (codex.rs:85-89) and export json_server_to_toml_table (codex.rs:568-572), so import uses only the normalized value (http_headers first, legacy headers as fallback) and export emits only the `[mcp_servers.x.http_headers]` table. Grok's json_server_to_grokbuild_toml_table keeps remapping http_headers->headers. (4) remove_server_from_codex (codex.rs:404-445) and remove_server_from_grokbuild (grokbuild.rs:158-180): on parse failure return `AppError::McpValidation(format!("解析 {path} 失败: {e}"))` (include path) instead of Ok(()); if the id is absent from both [mcp_servers] and [mcp.servers], return Ok(()) without writing.

**Acceptance criteria.**
- A config.toml with `[mcp_servers.remote]\nurl = "https://x"` (no type) imports as {type:'http', url:'https://x'} via McpService::import_from_codex.
- An unknown-type entry followed by two valid entries imports both valid entries.
- json_server_to_toml_table({type:'http', url, headers:{A:'B'}}) yields a table with `http_headers` and without a `headers` key; Grok output still has `headers` and no `http_headers` (existing grokbuild tests pass).
- Importing an entry with both http_headers={A='1'} and headers={A='2'} yields spec.headers == {A:'1'}.
- remove_server_from_codex/remove_server_from_grokbuild return Err on unparseable TOML and leave the file byte-identical; removing an absent id leaves the file byte-identical.
- cargo test passes, including tests/mcp_commands.rs and tests/import_export_sync.rs.

**Test plan.** Unit tests in a new `#[cfg(test)] mod tests` in mcp/codex.rs for json_server_to_toml_table (http with headers; stdio unchanged). Integration tests in tests/mcp_commands.rs under test_mutex/reset_test_fs (create ~/.codex): (a) url-only server -> import_from_codex -> DB entry type http; (b) `[mcp_servers.bad] type="ws"` first + 2 valid -> 2 imported; (c) http_headers vs headers precedence; (d) write 'not = [valid' to config.toml, enable a server for codex in DB, call McpService::toggle_app(.., Codex, false) -> Err, file bytes unchanged; (e) same for Grok with ~/.grok/config.toml; (f) remove absent id -> bytes unchanged. cargo test --test mcp_commands && cargo test.

**Risks.** Changing remove to return Err could surface errors in flows that previously succeeded silently (e.g. bulk provider switch with a broken config.toml). That is desirable, but make the error message actionable with the path and parse error. Ensure Grok export, which remaps http_headers to headers, keeps working.

**Review notes.** Both lenses accept; all four defects verified by both (codex.rs:75-78 stdio default for url-only entries; `return changed` at 146-149 aborts the closure; headers duplicated on export 636-651 + 655-675 and re-copied on import; remove fns swallow parse errors at codex.rs:417-424 / grokbuild.rs:166-172). Used the design wording (exact error format, absent-id no-write, explicit Grok regression tests). Note: delete_server removes the DB row before live removal, so the new Err surfaces an orphan instead of hiding it.

#### CFG-08

**OpenCode MCP sync: merge-on-write to preserve user-owned enabled/timeout/oauth (mirror Hermes)**

- Type: fix · Priority: P2 · Effort: M · Review value 3/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B24 (L5_cfg) · Status: planned
- Files: `src-tauri/src/mcp/opencode.rs`

**Problem.** convert_to_opencode_format always emits `"enabled": true` for local and remote entries (mcp/opencode.rs:75-76, 95-96) and never carries OpenCode-only fields; sync_single_server_to_opencode (opencode.rs:179-194) then replaces the live entry wholesale via opencode_config::set_mcp_server (opencode_config.rs:186-198). A user who set `enabled: false`, a `timeout`, or an `oauth` block for a cc-switch-managed server in opencode.json loses them on the next provider switch (project_servers_to_app re-syncs every enabled server) or MCP toggle. Hermes already solves this with HERMES_EXTRA_FIELDS + merge_hermes_spec (mcp/hermes.rs:32-40, 209-233), where existing live values win for those fields; OpenCode is the inconsistent outlier.

**Proposal.** Add `const OPENCODE_EXTRA_FIELDS: &[&str] = &["enabled", "timeout", "oauth"];` and a pure `fn merge_opencode_spec(existing: &Value, new_spec: &Value) -> Value` in mcp/opencode.rs mirroring merge_hermes_spec: start from new_spec (output of convert_to_opencode_format); for each extra field present in `existing`, overwrite the new value with the existing one, except `oauth`, which is carried only when the new entry's type is "remote". In sync_single_server_to_opencode: `let existing = opencode_config::get_mcp_servers()?.get(id).cloned();` and, if Some, write merge_opencode_spec(&existing, &converted). Do NOT add these fields to the unified spec on import (they would leak into Codex/Claude exports through their generic extra-field passes).

**Acceptance criteria.**
- A live entry {type:'remote', url:'u1', enabled:false, timeout:9000, oauth:{clientId:'c'}} synced with a spec whose url is 'u2' ends up {type:'remote', url:'u2', enabled:false, timeout:9000, oauth:{clientId:'c'}}.
- A server not yet in opencode.json is written with enabled:true and no timeout/oauth.
- When the spec changes from remote to stdio (local), a previous oauth is dropped while enabled/timeout are kept.
- Removing headers/environment from the server in cc-switch removes them from the live entry (converter-owned keys always come from the newly converted value).
- Unified specs in the DB are unchanged by import (no timeout/oauth added).
- cargo test passes.

**Test plan.** Unit tests in mcp/opencode.rs `mod tests` for merge_opencode_spec (the three cases above, pure Values). Integration test in tests/mcp_commands.rs (test_mutex/reset_test_fs; create ~/.config/opencode/opencode.json with mcp.srv = remote entry with enabled:false,timeout,oauth; DB server 'srv' enabled for opencode with a different url): McpService::sync_enabled_for_app(&state, &AppType::OpenCode) -> assert url updated and the three fields preserved.

**Risks.** Preserving `enabled:false` means a user who disabled the server inside opencode.json must re-enable it there; this matches Hermes semantics (cc-switch owns presence, the client owns its toggles). Overlaps CFG-16 (opencode_config.rs write path) — independent functions; if CFG-16 lands first, do the read+merge inside its locked update closure. If CFG-16 lands first, perform the read + merge inside its locked update_opencode_config closure instead of a separate get_mcp_servers() read.

**Review notes.** Both revise and agree on facts (enabled:true injection at opencode.rs:75-76/95-96, wholesale replace via opencode_config::set_mcp_server, Hermes precedent) and on dropping the import round-trip (timeout/oauth would leak into Codex TOML via codex.rs:655-675). Lenses differed on carrying unknown keys: took the design whitelist (OPENCODE_EXTRA_FIELDS) because copying arbitrary old keys resurrects stale fields on type change; kept the evidence AC that converter-owned removals propagate.

#### CFG-10

**Remove the dead legacy MCP command surface (9 Tauri commands, claude_mcp single-file APIs, frontend stubs, MSW handlers)**

- Type: refactor · Priority: P2 · Effort: M · Review value 3/5, confidence 5/5 (evidence lens: revise, design lens: revise)
- Batch: B25 (L5_cfg) · Status: planned
- Files: `src-tauri/src/commands/mcp.rs`, `src-tauri/src/lib.rs`, `src-tauri/src/claude_mcp.rs`, `src-tauri/src/services/mcp.rs`, `src/lib/api/mcp.ts`, `src/types.ts`, `tests/msw/handlers.ts`, `src-tauri/tests/mcp_commands.rs`

**Problem.** commands/mcp.rs:14-154 still exposes 9 pre-v3.7 commands (get_claude_mcp_status, read_claude_mcp_config, upsert_claude_mcp_server, delete_claude_mcp_server, validate_mcp_command, get_mcp_config, upsert_mcp_server_in_config, delete_mcp_server_in_config, set_mcp_enabled), registered in lib.rs:1259-1277. upsert_claude_mcp_server calls claude_mcp::upsert_mcp_server (claude_mcp.rs:197-267), which writes ~/.claude.json directly, bypassing the SQLite source of truth (the next projection reverts it). The frontend wrappers in src/lib/api/mcp.ts:12-84 are never called: `rg 'mcpApi\.' src` finds only getAllServers, upsertUnifiedServer, toggleApp, deleteUnifiedServer and importFromApps (src/hooks/useMcp.ts). The #[deprecated] McpService::get_servers/set_enabled/sync_enabled (services/mcp.rs:249-291) exist only for these commands. tests/msw/handlers.ts:171-210 mocks four of the dead endpoints.

**Proposal.** Delete the 9 commands and their lib.rs registrations. In claude_mcp.rs delete McpStatus, get_mcp_status, upsert_mcp_server, delete_mcp_server, validate_command_in_path (and now-unused imports such as std::env). KEEP read_mcp_json: it is used by mcp/claude.rs:52 import_from_claude. Delete McpService::get_servers, set_enabled and sync_enabled. Frontend: delete getStatus, readConfig, upsertServer, deleteServer, validateCommand, getConfig, upsertServerInConfig, deleteServerInConfig, setEnabled from mcpApi; delete the McpStatus and McpConfigResponse interfaces from src/types.ts if no longer referenced; delete the four MSW handlers and any tests/msw state helpers that become unused. Port tests/mcp_commands.rs's custom-profile test (around lines 950-1000, uses get_claude_mcp_status/read_claude_mcp_config) to assert `get_claude_mcp_path() == custom_dir.join(".claude.json")` and that McpService::import_from_claude returns 0 without creating that file. set_mcp_enabled_for_codex_writes_live_config already uses McpService::toggle_app; just rename it (e.g. toggle_app_for_codex_writes_live_config). Leave the legacy sync_enabled_to_* helpers (used by tests/import_export_sync.rs).

**Acceptance criteria.**
- None of the 9 command names appear in src-tauri/src/lib.rs, src/ or tests/msw (rg).
- claude_mcp.rs no longer contains functions that write mcpServers outside McpService projection (set_mcp_servers_map and the onboarding flag helpers remain); read_mcp_json remains and import_from_claude still works.
- pnpm typecheck, pnpm test:unit, pnpm format:check, cargo test and cargo clippy --all-targets -- -D warnings pass.
- The ported custom-profile test still asserts the override path is used and no file is created.

**Test plan.** Before deleting, rg -n each removed symbol across src-tauri and src to prove there are no other callers. Run cd src-tauri && cargo test --test mcp_commands --test import_export_sync && cargo clippy --all-targets -- -D warnings; pnpm typecheck && pnpm test:unit && pnpm format:check.

**Risks.** Only the app's own frontend can invoke these IPC commands and it does not; acceptable. Overlaps claude_mcp.rs with CFG-05 and services/mcp.rs/lib.rs with CFG-11 (different regions; trivial rebase).

**Review notes.** Both revise with identical corrections: read_mcp_json must stay (mcp/claude.rs:52 import_from_claude uses it) and set_mcp_enabled_for_codex_writes_live_config already uses McpService::toggle_app (rename only). Verified the 9 commands, lib.rs registrations, unused mcpApi wrappers and MSW handlers. Removes an IPC path that writes ~/.claude.json behind the DB's back; low risk.

#### CFG-12

**Prompts: never clear CLAUDE.md/AGENTS.md when saving a non-enabled prompt; backfill live edits before disabling; single enabled prompt in upsert**

- Type: fix · Priority: P1 · Effort: M · Review value 5/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B26 (L5_cfg) · Status: planned
- Files: `src-tauri/src/services/prompt.rs`, `src-tauri/tests/prompt_service.rs`

**Problem.** PromptService::upsert_prompt (services/prompt.rs:28-58) saves the incoming prompt and, whenever incoming.enabled is false and no prompt in the DB is enabled afterwards, clears the live file: `if !any_enabled { ... write_text_file(&target_path, "")?; }` (lines 44-54). It never checks whether this call actually disabled the prompt that was enabled. Consequences: (a) Creating or editing any disabled prompt while none is enabled wipes the user's unmanaged ~/.claude/CLAUDE.md (or AGENTS.md/GEMINI.md); the UI save path sends new prompts with enabled=false (src/hooks/usePromptActions.ts savePrompt -> promptsApi.upsertPrompt). (b) import_from_file (prompt.rs:146-173) imports the live file as a disabled prompt via upsert_prompt and then immediately empties that live file. (c) Deep-link prompt import (deeplink/prompt.rs:69-79) upserts with enabled=false (clearing the file) and then calls enable_prompt, whose backfill/backup logic (prompt.rs:74-121) now sees an empty file and creates no backup, so the original CLAUDE.md content is lost permanently. (d) The disable toggle sends cached content: `await promptsApi.upsertPrompt(appId, id, { ...prompts[id], enabled: false })` (usePromptActions.ts:107-111), so edits made to the live file outside cc-switch (Claude Code's `#` memory shortcut, /memory, manual edits) are destroyed without a copy; enable_prompt already backfills live content (`回填 live 提示词内容到已启用项`) but the upsert path never does. (e) Saving an edit of the enabled prompt (upsert with enabled=true) overwrites the live file without capturing external edits, and does not disable the other prompts, so two prompts can be enabled; enable_prompt then backfills into whichever `.find(|(_, p)| p.enabled)` returns first. services/prompt.rs has no tests.

**Proposal.** Extract from enable_prompt: `fn read_live_content(target_path: &Path) -> Option<String>` (missing/unreadable/blank -> None) and `fn save_backup_prompt(state, app, content) -> Result<(), AppError>` (the existing backup-prompt shape from prompt.rs:98-116, id `backup-{secs}` with a `-N` suffix if taken; skip when any stored prompt already has identical trimmed content). Refactor enable_prompt onto them with unchanged semantics. In upsert_prompt, before saving, load the app's prompts; let `prev` = stored prompt with incoming.id and `db_enabled` = the currently enabled stored prompt. (A) incoming.enabled == false: if prev is Some and prev.enabled (this call disables the enabled prompt): read live; if live.trim() != prev.content.trim(): when incoming.content == prev.content (pure toggle, the UI case) set incoming.content = live and updated_at = now (backfill), otherwise (content edited and disabled in one save) keep incoming and save live via save_backup_prompt. Save incoming; if no other prompt remains enabled, clear the live file as today. In every other disabled case (create/edit/import of a prompt that was not enabled) save only and NEVER touch the live file. (B) incoming.enabled == true: if db_enabled exists with a different id, backfill live into it exactly like enable_prompt; if db_enabled is the same id and live differs from both prev.content and incoming.content, save live as a backup prompt; if nothing is enabled and live is non-empty, save_backup_prompt(live) (same as enable_prompt). Then set enabled=false on every other prompt of this app (save them), save incoming and write the file. Comparisons use trim(); no behaviour change when live equals DB content.

**Acceptance criteria.**
- With no prompt enabled and a non-empty live CLAUDE.md, creating or editing a disabled prompt leaves the live file byte-identical.
- PromptService::import_from_file no longer empties the live file it imported.
- Deep-link prompt import with enabled=true over an unmanaged CLAUDE.md leaves a backup prompt containing the original content.
- Disabling the enabled prompt (same content as stored) after the live file was edited externally stores the live content in that prompt and then empties the file; no backup prompt is created.
- Disabling with edited incoming content keeps the incoming content and creates exactly one backup prompt containing the live content.
- Saving an edit of the enabled prompt when the live file has external edits creates a backup prompt with the live content, then writes the new content.
- After upsert_prompt(B, enabled=true) exactly one prompt (B) is enabled for that app, and a previously enabled A received the live-content backfill.
- When the live file equals the DB content, no backup prompt is created and nothing else changes (existing enable_prompt behaviour and tests/profile_roundtrip.rs pass).
- cargo test passes.

**Test plan.** New src-tauri/tests/prompt_service.rs (`#[path = "support.rs"] mod support;` with test_mutex + reset_test_fs + ensure_test_home + create_test_state; PromptService is re-exported from lib.rs). Use AppType::Claude; live path = <test home>/.claude/CLAUDE.md (create .claude). Cases: (1) live 'mine', DB empty, upsert new disabled prompt -> file still 'mine'; (2) import_from_file -> file still has its content and the imported prompt holds it; (3) live 'mine', upsert disabled prompt X then enable_prompt(X) (deep-link sequence) -> a 'backup-*' prompt has 'mine', file == X.content; (4) save A(enabled,'base'), live 'base'+'extra', upsert_prompt(A, enabled=false, content 'base') -> A.content contains 'extra', file empty, no backup; (5) same but incoming content 'edited' -> A.content=='edited', exactly one backup with the live content; (6) A enabled, live externally edited, upsert_prompt(B, enabled=true) -> A.enabled false and A.content==live, B enabled, file==B.content; (7) A enabled, live externally edited, upsert_prompt(A, enabled=true, content 'new') -> backup with live content, file=='new'; (8) live == DB -> no backup. Run: cd src-tauri && cargo test --test prompt_service && cargo test --test profile_roundtrip && cargo test.

**Risks.** Preservation may resurrect text the user meant to discard; it is stored as a disabled backup prompt the user can delete, which is safer than silent loss. AGENTS.md/GEMINI.md paths go through the same prompt_file_path, so behaviour is uniform. Cross-area: SYN-15 adds PromptService::disable_active_prompt (profile apply) in services/prompt.rs; coordinate so it reuses read_live_content/save_backup_prompt.

**Review notes.** Both revise. Evidence lens found a worse variant, re-verified at services/prompt.rs:39-55: the clear condition only checks `!any_enabled`, so creating/editing ANY disabled prompt while none is enabled, import_from_file (prompt.rs:146-173) and deep-link import (deeplink/prompt.rs:69-79) all wipe an unmanaged CLAUDE.md, and the deeplink path then enables over an empty file so no backup is ever made. Merged that "clear only on enabled->disabled transition" rule with the design's fully specified backfill/backup cases (pure toggle vs edited content, edit of the enabled prompt, single-enabled enforcement) and its 5 integration tests. Cross-area: SYN-15 adds PromptService::disable_active_prompt in the same file; it should reuse the read_live_content/save_backup_prompt helpers introduced here.

#### CFG-13

**Never replace unparseable user JSON with {}: Gemini settings.json selectedType and Claude plugin config.json**

- Type: fix · Priority: P1 · Effort: S · Review value 4/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B22 (L5_cfg) · Status: planned
- Files: `src-tauri/src/gemini_config.rs`, `src-tauri/src/claude_plugin.rs`

**Problem.** gemini_config::update_selected_type (gemini_config.rs:294-333), used on Gemini provider switch (write_packycode_settings / write_google_oauth_settings at :351-371; callers live.rs:~1657 and gemini_auth.rs:~139), reads ~/.gemini/settings.json and does `serde_json::from_str::<Value>(&content).unwrap_or_else(|_| serde_json::json!({}))` (line 306), then writes the result. Gemini CLI strips comments when loading settings.json, so users can have `// comments` or trailing commas; one parse failure replaces the whole file (theme, mcpServers, auth, tools) with `{"security":{"auth":{"selectedType":...}}}` and no copy is kept. A non-object root is silently left unchanged. It also writes via write_json_file (line 332), which alphabetizes every key in the user's file (config.rs:257-286). claude_plugin::write_claude_config (claude_plugin.rs:50-87) does the same reset for ~/.claude/config.json: `Ok(serde_json::Value::Object(map)) => ..., _ => serde_json::json!({})`, and writes with a non-atomic `fs::write` (line 83); clear_claude_config also uses fs::write (line 117) but already returns Ok(false) without writing on invalid JSON. claude_dir() (claude_plugin.rs:9-16) honours the claudeConfigDir override but falls back to `dirs::home_dir()` instead of config::get_home_dir(), so CC_SWITCH_TEST_HOME is ignored, unlike config::get_claude_config_dir (config.rs:37-43); the module has no tests.

**Proposal.** Gemini update_selected_type: if the file exists, parse with serde_json; on failure try `json5::from_str::<Value>` (json5 is already a dependency, used by opencode_config.rs). If JSON5 succeeds, copy the original to `settings.json.bak-<YYYYmmddHHMMSS>` (same dir; `-N` suffix on collision) and log that comments will be lost. If both fail, or the root is not an object, return `AppError::localized("gemini.settings.invalid", zh, en)` including the path and parse error, without writing. Write with order preservation: `serde_json::to_string_pretty` + config::write_text_file (no sort_json_keys; reuse CFG-05's config::write_json_value_pretty if it has landed). claude_plugin: claude_dir() -> `Ok(crate::config::get_claude_config_dir())` (same override semantics, plus CC_SWITCH_TEST_HOME). write_claude_config: invalid JSON or non-object root -> Err(AppError::localized("claude.plugin_config.invalid", ...)) without writing; keep the 'no change -> no write' logic. clear_claude_config keeps returning Ok(false) on invalid JSON. Both writes go through config::write_text_file (atomic).

**Acceptance criteria.**
- update_selected_type on a settings.json with `// comment` + {"theme":"x","mcpServers":{...}} keeps theme and mcpServers, sets security.auth.selectedType, and leaves a settings.json.bak-* with the original bytes.
- update_selected_type on garbage or on `[1]` returns Err and leaves the file byte-identical.
- Key order of a valid settings.json is preserved (no alphabetical re-sort) after update_selected_type.
- write_claude_config on {"a":1} produces {"a":1,"primaryApiKey":"any"}; on "[1,2]" or invalid JSON returns Err and leaves the file unchanged.
- clear_claude_config keeps other keys on valid JSON and still returns Ok(false) without writing on invalid JSON.
- claude_plugin paths resolve under CC_SWITCH_TEST_HOME and the claudeConfigDir override.
- cargo test passes.

**Test plan.** #[serial_test::serial] unit tests with a CC_SWITCH_TEST_HOME tempdir guard (pattern: src/deeplink/tests.rs TestHomeGuard). gemini_config.rs: call write_packycode_settings() for the JSON5-with-comment, garbage, non-object and key-order cases. claude_plugin.rs (new mod tests): write_claude_config/clear_claude_config cases and claude_config_path() under the test home. cargo test gemini_config claude_plugin.

**Risks.** Returning an error where the old code silently 'succeeded' changes UX for users with broken files, but they now get a message instead of losing data. Comments in Gemini settings.json are still dropped on rewrite (documented, with backup). Overlaps gemini_config.rs with CFG-01/CFG-19 (different functions).

**Review notes.** Both revise. Verified gemini_config.rs:294-333 (unwrap_or {} at line 306, then write_json_file which also alphabetizes) and claude_plugin.rs. Took evidence factual corrections: claude_dir() already honours the claudeConfigDir override (only the home fallback uses dirs::home_dir and ignores CC_SWITCH_TEST_HOME), and clear_claude_config already returns Ok(false) without writing on invalid JSON (must stay non-erroring). Took the design proposal (order-preserving write, non-object root, localized keys) and dropped the CFG-01 dependency (existing write_text_file/atomic_write suffice).

#### CFG-14

**Env-conflict deletion: strict assignment parsing, line-targeted removal, rc-file allowlist, atomic writes, safe restore**

- Type: security · Priority: P1 · Effort: L · Review value 4/5, confidence 4/5 (evidence lens: accept, design lens: revise)
- Batch: B23 (L5_cfg) · Status: planned
- Files: `src-tauri/src/services/env_checker.rs`, `src-tauri/src/services/env_manager.rs`
- Depends on: CFG-01

**Problem.** env_checker.rs:122-124 treats any non-comment line containing '=' as an assignment: `trimmed.starts_with("export ") || (!trimmed.starts_with('#') && trimmed.contains('='))`, and the name is everything before the first '=' — so `if [ "$OPENAI_API_KEY" = "" ]; then` is reported as a conflict named `if [ "$OPENAI_API_KEY"`. delete_single_env (env_manager.rs:105-143) receives `source_path` 'path:line' but uses only `parts[0]` and removes EVERY line whose prefix-before-'=' equals the name, which for the bogus conflict deletes the user's `if` line (breaking the rc file) and in general also deletes same-name assignments inside functions/conditionals. It writes back with `fs::write(file_path, new_content.join("\n"))` (line 139): drops the trailing newline, normalizes CRLF, is non-atomic, and replaces a symlinked ~/.zshrc with a regular file. The path comes from the IPC payload with no allowlist, and /etc/profile, /etc/bashrc (scanned at env_checker.rs:112-113) are attempted too. create_backup (env_manager.rs:43-66) names backups with second resolution (`env-backup-{%Y%m%d_%H%M%S}.json`, collisions overwrite) and uses fs::write; get_backup_dir (69-72) uses dirs::home_dir instead of the app config dir. restore_single_env (unix, 200-229) appends `format!("\nexport {}={}", var_name, var_value)` with the value already stripped of quotes, so values with spaces/'#'/'$' are corrupted; restore of a backup containing a unix 'system' entry fails the whole restore (`无法恢复类型为 system`).

**Proposal.** Restructure into pure, testable functions: (1) env_checker: `pub(crate) fn parse_assignment(line: &str) -> Option<(&str /*name*/, &str /*raw value*/)>` matching `^\s*(export\s+)?([A-Za-z_][A-Za-z0-9_]*)=` (no regex crate needed, but regex is available); `pub(crate) fn rc_files(home: &Path) -> Vec<PathBuf>` returning the 5 home rc files (no /etc paths for deletion purposes; keep scanning /etc/* read-only, marking them so the UI can still show them); `fn scan_rc_content(path, content, keywords) -> Vec<EnvConflict>` used by check_shell_configs. (2) env_manager: `fn remove_assignment_line(content: &str, line_no: usize, var_name: &str) -> Result<String, String>` — verify the 1-based line parses (parse_assignment) to var_name, else Err('file changed, re-scan'); remove only that line; preserve the original line ending style (\r\n vs \n) and trailing newline. delete_single_env parses source_path with `rsplit_once(':')`, rejects paths not in rc_files(get_home_dir()) (canonicalized comparison) with a clear error, groups conflicts per file and applies removals in descending line order, then writes via config::atomic_write. (3) Backups: directory `config::get_app_config_dir().join("backups")`, name `env-backup-{%Y%m%d_%H%M%S%3f}.json` plus `-N` if it exists, written with config::atomic_write. (4) Restore: shell-quote the value with single quotes (`'` -> `'\''`), append `export NAME='value'` with a leading newline only if the file does not end with one, write atomically, allowlist the path as in delete; skip 'system' entries on unix with log::warn instead of failing. Keep Windows code paths unchanged.

**Acceptance criteria.**
- parse_assignment: `export A=1`, `A=1`, `  A="x y"` parse; `if [ "$A" = y ]`, `alias a=b`, `# export A=1`, `A =1` do not.
- check_env_conflicts no longer reports `if [ ... = ...` / `alias` lines.
- Deleting a conflict removes only the reported line; a second assignment of the same var elsewhere in the file is kept; the trailing newline and CRLF style are preserved.
- A delete whose line no longer matches returns Err and leaves the file unchanged.
- A delete or restore for a path outside the home rc-file list (e.g. /etc/profile, ~/.ssh/config) is rejected without modifying anything.
- Two backups created within the same second produce two files under the app config dir.
- Restoring value `a b $c #d` then running `sh -c '. file; printf %s "$VAR"'` prints exactly `a b $c #d` (unix test).
- cargo test passes.

**Test plan.** Unit tests in env_checker.rs for parse_assignment (table) and scan_rc_content. Unit tests in env_manager.rs for remove_assignment_line (CRLF, trailing newline, wrong line -> Err, duplicate assignment kept) and the shell-quoting helper; #[cfg(unix)] #[serial_test::serial] test with CC_SWITCH_TEST_HOME tempdir: write home/.zshrc, call delete_env_vars with a conflict for line N, assert file content; symlink variant (~/.zshrc -> ~/dotfiles/zshrc stays a symlink once CFG-01 lands; assert content at minimum); allowlist rejection; backup uniqueness; restore + `std::process::Command::new("sh")` round-trip. Note check_shell_configs currently reads $HOME directly — switch it to config::get_home_dir() so tests can isolate it.

**Risks.** Stricter parsing skips exotic declarations (`typeset -x`, `declare -x`, fish `set -gx`); acceptable, documented. Line verification can fail if the file changed since the scan; the UI shows the error and the user re-scans. Largest ticket in the set (~350 lines incl. tests); if needed split restore-quoting/backups into a follow-up.

**Review notes.** Evidence accept, design revise; facts agree (env_checker.rs:122-126 naive `contains('=')` detection, /etc files scanned; env_manager.rs split(':') ignores the line number and removes every same-name line, fs::write drops trailing newline / not atomic / replaces symlinks, no path allowlist on the IPC payload, second-resolution backups, dirs::home_dir backup dir, unquoted restore, unix 'system' entries fail restore). Took the design restructuring into pure fns (parse_assignment, rc_files, remove_assignment_line) so tests do not mutate $HOME, effort L, and dropped commands/env.rs from files (signatures unchanged). /etc files stay scan-only; delete/restore reject them.

#### CFG-19

**Gemini .env parser/serializer: dotenv compatibility (export prefix, quotes, inline comments) and safe quoting on write**

- Type: fix · Priority: P2 · Effort: S · Review value 3/5, confidence 5/5 (evidence lens: accept, design lens: accept)
- Batch: B22 (L5_cfg) · Status: planned
- Files: `src-tauri/src/gemini_config.rs`

**Problem.** parse_env_file (gemini_config.rs:26-50) does `line.split_once('=')` and `let value = value.trim().to_string();` (line 40) without dotenv semantics: an `export ` prefix makes the key `export GEMINI_API_KEY`, which fails the `key.chars().all(|c| c.is_alphanumeric() || c == '_')` check, so the line is dropped; `GEMINI_API_KEY="abc"` is imported with the literal quotes; `GOOGLE_GEMINI_BASE_URL=https://x # proxy` keeps the comment. Gemini CLI loads .env with dotenv, so cc-switch's backfill of the live .env into the current provider (read_gemini_env, :143-153) stores wrong values or loses the API key entirely (export form). serialize_env_file (gemini_config.rs:126-140) writes `format!("{key}={value}")` unquoted, so values containing '#', leading/trailing spaces or newlines are truncated or corrupt the file. parse_env_file_strict (:74-123, currently #[allow(dead_code)]) has the same gaps.

**Proposal.** Add a shared `fn parse_env_line(line: &str) -> Option<Result<(String, String), &'static str>>` (None for blank and `#` comment lines) used by parse_env_file (skip Err lines) and parse_env_file_strict (map Err to its existing localized errors). Rules: trim leading whitespace and trailing CR; strip an optional `export` keyword followed by whitespace; split on the first '='; trim and validate the key exactly as today. Value: if it starts with a single quote, take the text up to the next single quote literally; if it starts with a double quote, take the text up to the next unescaped double quote and unescape backslash-n (newline), backslash-quote and backslash-backslash; otherwise trim it and cut at the first '#' that is preceded by whitespace, then trim again. serialize_env_file: keep writing simple values unquoted (unchanged output for typical API keys and URLs); wrap a value in double quotes, escaping backslash, double quote and newline, when it is non-empty and contains any of: leading/trailing whitespace, '#', a single or double quote, a backslash, or a newline. Keys stay sorted as today.

**Acceptance criteria.**
- `export GEMINI_API_KEY=abc` -> GEMINI_API_KEY=abc.
- `KEY="a b"` -> `a b`; `KEY='a#b'` -> `a#b`; `KEY=val # comment` -> `val`; `KEY=abc#def` -> `abc#def`; `KEY=` -> empty string; CRLF lines parse without a trailing \r.
- For values ['a b', 'x#y', 'q"q', "s'q", 'l1\nl2', ' lead'] serialize_env_file then parse_env_file returns the original map.
- Simple values (API keys, URLs without spaces/#) serialize exactly as today (KEY=value).
- Existing gemini_config tests pass; cargo test passes.

**Test plan.** Table-driven unit tests in gemini_config.rs `mod tests` for parse_env_line/parse_env_file (12+ cases incl. CRLF, export, quotes, inline comments, empty), a round-trip loop over tricky values, and an unchanged-output test for simple values. cargo test gemini_config.

**Risks.** Values that previously contained literal quotes on purpose would now be unquoted, which matches dotenv and Gemini CLI semantics. Overlaps with CFG-01 and CFG-13 in gemini_config.rs.

**Review notes.** Both lenses accept; verified parse_env_file (gemini_config.rs:26-50: split_once + trim, key check rejects `export KEY`), serialize_env_file (126-140 unquoted) and that parse_env_file_strict is dead code. Took the design rules (inline comment only after whitespace so `abc#def` survives; explicit serializer quoting triggers; round-trip table). Real impact: an `export GEMINI_API_KEY=...` line is dropped from the live->provider backfill.

### APP — App shell, commands, deep links, sessions

#### APP-01

**Move CLI version probes off the async runtime and bound them with a timeout**

- Type: perf · Priority: P1 · Effort: M · Review value 3/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B27 (L2_pxc_app) · Status: planned
- Files: `src-tauri/src/commands/misc.rs`

**Problem.** `get_tool_versions` (commands/misc.rs:152-178) is an `async` Tauri command that awaits `get_single_tool_version_impl` (misc.rs:716-800), which runs blocking subprocesses directly on a tokio worker: `try_get_version` (misc.rs:1000-1041) does `Command::new(shell).arg(flag).arg(format!("{tool} --version")).output()` with flag `-lic` (interactive login shell, loads the user's full rc files), and on NotFound falls back to `scan_cli_version` (misc.rs:1677-1740), which runs `--version` for every candidate in the search path list. The frontend fires all 7 tools concurrently (src/components/settings/AboutSection.tsx:350-354 `Promise.all(TOOL_NAMES.map(... refreshToolVersions([toolName] ...)))`), so up to 7 blocking shells occupy tokio workers at once. The proxy server runs on the same runtime (proxy/server.rs:141 `tokio::spawn`), so opening the About page stalls proxied requests for as long as the slowest shell startup (often 0.5-3 s with oh-my-zsh/nvm). None of the probes has a timeout either: a hanging rc file or a CLI that blocks in `--version` keeps the command (and its UI spinner) pending forever. The same unbounded `.output()` is used by `resolve_path_default` (misc.rs:1812-1832) and `enumerate_tool_installations` (misc.rs:1896-1901); those already run inside `spawn_blocking` but still have no timeout. Note for the fix: the remote lookup is NOT independent of the local probe. fetch_npm_latest_for_tool (misc.rs:912-920) passes the probed local version into pick_latest_version(&dist_tags, npm_prerelease_tags(tool), local_version) so that a Claude Code user on the `next` channel sees the right latest version; any concurrency change must keep feeding the probed local version into that selection.

**Proposal.** 1) Add a cross-platform (not cfg-gated) helper in commands/misc.rs: `fn output_with_timeout(cmd: &mut std::process::Command, timeout: std::time::Duration) -> std::io::Result<std::process::Output>`. It sets stdin=Stdio::null(), stdout/stderr=Stdio::piped(), spawns, moves the two pipes into two `std::thread::spawn` readers that `read_to_end` into a Vec, polls `child.try_wait()` every ~20 ms until the deadline. On normal exit: join both readers and return Output{status, stdout, stderr}. On deadline: `child.kill()`, `child.wait()`, and return `io::Error::new(ErrorKind::TimedOut, ..)` WITHOUT joining the reader threads (a grandchild spawned by `$SHELL -lic` can keep the pipe open; the detached readers exit when the last writer closes). 2) Route the non-Windows probes through it: try_get_version (15 s; it starts an interactive login shell), the non-Windows branch of scan_cli_version (10 s), enumerate_tool_installations and resolve_path_default (10 s; they already run inside spawn_blocking but have no timeout). In try_get_version map TimedOut to `ShellProbe::NotFound(..)` so the directory-scan fallback still runs; in scan_cli_version treat TimedOut as a diagnostic `FoundButFailed("--version timed out after Ns")` candidate. Windows-only call sites (run_windows_tool_version_command, try_get_version_wsl) cannot be compiled in the Linux container: either leave them unchanged or limit the edit to replacing the `.output()` expression with `output_with_timeout(&mut cmd, ..)`, nothing else. 3) In get_single_tool_version_impl run the local probe in `tokio::task::spawn_blocking` (owned `String` tool / wsl_shell / wsl_shell_flag; map JoinError to `ShellProbe::NotFound`). Do NOT run the remote fetch concurrently via a naive tokio::join!: fetch_npm_latest_for_tool(.., local_version) needs the local version to pick prerelease dist-tags (misc.rs:912-920 -> pick_latest_version). If you want the overlap, split it: fetch `fetch_npm_dist_tags` / GitHub / PyPI concurrently with the probe, then call pick_latest_version(&dist_tags, npm_prerelease_tags(tool), local) after both complete; keep the opencode npm->GitHub fallback order. Keep ToolVersion JSON unchanged.

**Acceptance criteria.**
- get_single_tool_version_impl performs no blocking std::process call on the async worker; the local probe runs inside spawn_blocking
- Every non-Windows `--version` / `command -v` probe in misc.rs (try_get_version, scan_cli_version, enumerate_tool_installations, resolve_path_default) goes through output_with_timeout
- output_with_timeout returns ErrorKind::TimedOut within timeout + 1 s for a child that sleeps forever (also when a grandchild keeps the pipe open), and the direct child has been killed and reaped
- Probes run with stdin = Stdio::null() (a child that reads stdin returns immediately)
- pick_latest_version still receives the locally detected version (prerelease channel selection for claude unchanged)
- ToolVersion serialization (field names, installed_but_broken semantics) is unchanged

**Test plan.** Unit tests in commands/misc.rs `mod tests`, all `#[cfg(unix)]`: `output_with_timeout_returns_output` (sh -c 'echo hi; echo err >&2; exit 3' -> stdout 'hi\n', stderr 'err\n', exit code 3); `output_with_timeout_kills_on_deadline` (sh -c 'sleep 30', 300 ms -> ErrorKind::TimedOut, elapsed < 3 s); `output_with_timeout_returns_even_if_grandchild_holds_pipe` (sh -c 'sleep 30 & sleep 30', 300 ms -> TimedOut in < 3 s, proves the reader threads are not joined on timeout); `output_with_timeout_handles_large_output` (sh -c 'head -c 1048576 /dev/zero' -> stdout.len() == 1048576, would deadlock without the pipe drains); `output_with_timeout_stdin_is_null` (sh -c 'cat' returns promptly with empty stdout). Existing pick_latest_version tests must keep passing. Run `cargo test --lib commands::misc`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

**Risks.** Killing `$SHELL -lic` does not kill grandchildren (no process-group kill without a libc dependency); they linger until they exit, but the command returns on time. Timeouts must be generous (slow rc files). Windows code paths cannot be compiled here; keep Windows edits to the `.output()` expression or skip them (CI covers Windows). Conflicts: APP-03/APP-04 move this code; land APP-01 first.

**Review notes.** Both lenses revise; facts agree (blocking .output() probes on tokio workers in get_tool_versions, misc.rs:152-178/716-800/1000-1041/1677-1740; AboutSection fires 7 in parallel; no timeouts). Merged: evidence problem text (local version feeds pick_latest_version), design proposal (do not join reader threads on timeout so a grandchild holding the pipe cannot defeat the deadline; remote/local overlap optional and only via raw dist-tags), union of tests (added evidence's stdin-null test). Land before APP-03.

#### APP-02

**Stop leaking provider API keys via world-readable, never-deleted temp files when opening a provider terminal**

- Type: security · Priority: P1 · Effort: M · Review value 4/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B27 (L2_pxc_app) · Status: planned
- Files: `src-tauri/src/commands/misc.rs`

**Problem.** `open_provider_terminal` writes the provider env (ANTHROPIC_AUTH_TOKEN, OPENAI_API_KEY, GEMINI_API_KEY) to `temp_dir().join(format!("claude_{}_{}.json", provider_id, pid))` (misc.rs:2724-2728) using `std::fs::write` (misc.rs:2773), which creates the file with default permissions (0644 under the usual umask). On Linux `/tmp` is shared, so other local users can read the key. The launcher scripts (misc.rs:2795-2803 macOS, 3126-3134 Linux) rely on `trap 'rm -f "{config_path}" "{script_file}"' EXIT` for cleanup, but the scripts end with `{exec_line}`, which is always `exec <user shell>` (build_exec_line, misc.rs:1125-1143). Neither bash nor dash runs EXIT traps on `exec`: `bash -c 'trap "echo fired" EXIT; exec true'` prints nothing (verified in this container for bash and dash). The key file and the launcher script therefore stay in /tmp indefinitely. The Windows variant correctly runs `del` after `claude` returns (misc.rs:3229-3235). The launcher name `cc_switch_launcher_{pid}.sh` (misc.rs:2789, 3122) is also constant per process, so two quick launches overwrite each other's script. The provider id (DB-controlled) is interpolated into a path that is then embedded in shell text.

**Proposal.** 1) Add `fn create_private_temp_file(prefix: &str, suffix: &str, contents: &[u8]) -> Result<PathBuf, String>` in commands/misc.rs: `tempfile::Builder::new().prefix(prefix).suffix(suffix).tempfile_in(std::env::temp_dir())`, write_all + flush, then `.keep()` and return the path (tempfile creates the file 0600 on Unix with an unpredictable name; tempfile is already a normal dependency). In launch_terminal_with_env replace the `claude_{provider_id}_{pid}.json` path + write_claude_config with `create_private_temp_file("cc_switch_claude_", ".json", &build_claude_config_json(&env_vars)?)` (split write_claude_config into a pure `build_claude_config_json(env_vars) -> Result<Vec<u8>, String>`; if write_claude_config stays for the Windows path, on cfg(unix) open with `OpenOptionsExt::mode(0o600)`). The provider id and PID no longer appear in any path. 2) Add `#[cfg_attr(windows, allow(dead_code))] fn build_unix_provider_launcher_script(config_path: &Path, script_path: &Path, provider_command: &str, final_cd_command: &str, exec_line: &str) -> String` (pure, compiled on Linux so tests run). Output: `#!/usr/bin/env sh`; `trap 'rm -f -- <q(config)> <q(script)>' EXIT HUP INT TERM` with both paths quoted via shell_single_quote and an action that is ONLY the rm (no `exit`: per POSIX the trap runs after the foreground claude returns, so after a Ctrl+C inside claude the script continues to the user shell; without the INT trap dash itself dies with status 130 on Ctrl+C and skips cleanup - verified in the container); the two echo lines (echo the quoted path, not a double-quoted interpolation); `{provider_command}`; then an explicit `rm -f -- <q(config)> <q(script)>` line (EXIT traps never fire on `exec`); then `{final_cd_command}{exec_line}`. Use it from launch_linux_terminal and launch_macos_terminal; create the launcher script itself with create_private_temp_file("cc_switch_launcher_", ".sh", ..) and then set mode 0o700 (replaces the fixed `cc_switch_launcher_{pid}.sh` and the 0o755 chmod). 3) Keep the existing failure cleanup (remove both files if no terminal could be spawned, misc.rs:3197-3199). The Windows .bat flow keeps its `del` lines and only receives the new config path.

**Acceptance criteria.**
- On Unix the settings file passed to `claude --settings` has mode 0600 and its file name contains neither the provider id nor the PID
- The generated launcher script deletes the config and script files on a standalone `rm -f --` line after the claude command and before the exec line
- The trap line covers EXIT HUP INT TERM and its action contains no `exit`
- The launcher script file has mode 0700 and a unique name per launch
- Two consecutive calls to create_private_temp_file with the same prefix return distinct paths
- Existing build_exec_line / build_provider_command_line / build_final_shell_cd_command tests still pass

**Test plan.** Unit tests in commands/misc.rs: `launcher_script_removes_secrets_before_exec` (index of the standalone `rm -f --` line > index of provider_command and < index of exec_line; trap line contains 'EXIT', 'HUP', 'INT', 'TERM' and its quoted action contains no 'exit'); `launcher_script_quotes_paths_with_spaces_and_quotes` (config path `/tmp/a b/it's.json` appears only in shell_single_quote form); `#[cfg(unix)] create_private_temp_file_is_0600_and_unique` (mode & 0o777 == 0o600; two calls -> different paths; clean up afterwards); `#[cfg(target_os = "linux")] launcher_script_executes_and_cleans_up`: write config + script via the helpers, build the script with provider_command='true', final_cd_command='', exec_line='exit 0', run `sh <script>`, assert both files are gone. Run `cargo test --lib commands::misc`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

**Risks.** Deleting the --settings file only after claude returns is safe even if Claude Code re-reads it during the session. macOS code paths compile only on macOS; sharing the pure builder keeps them covered by Linux tests. With the INT trap, a Ctrl+C inside claude now drops the user into their shell instead of closing the window under dash (desired). Land before APP-03, which moves these functions.

**Review notes.** Both lenses revise and verified the 0644 temp file with provider id/PID name and that EXIT traps never fire on `exec`. Contradiction on the trap signal set resolved by testing in the container: the scripts run as `sh <script>` and /bin/sh is dash; with a child that handles SIGINT and exits 0 (like claude), dash WITHOUT an INT trap dies with status 130 (cleanup line never runs, window closes), while with `trap 'rm ...' INT` (no exit in the action) it runs the trap after the child returns and continues to the explicit rm and exec. The evidence lens's objection only applies to a trap action containing `exit`. Kept design's EXIT HUP INT TERM with an action that is only `rm -f --`; adopted evidence's `--` and 0700 script mode.

#### APP-05

**Run startup/periodic backup, maintenance and session-usage sync on the blocking pool instead of tokio workers**

- Type: perf · Priority: P1 · Effort: S · Review value 3/5, confidence 4/5 (evidence lens: accept, design lens: accept)
- Batch: B29 (L2_pxc_app) · Status: planned
- Files: `src-tauri/src/lib.rs`

**Problem.** The startup recovery task is `tauri::async_runtime::spawn(async move { ... })` (lib.rs:1042), and it calls synchronous, I/O-heavy functions directly on the async worker. `state.db.periodic_backup_if_needed()` (lib.rs:1071) copies the SQLite file, runs rollup_and_prune and `PRAGMA incremental_vacuum` (database/backup.rs:236-290). The daily timer repeats it (lib.rs:1085). The session-usage task (lib.rs:1093-1170) runs `backfill_missing_usage_costs`, `sync_claude_session_logs` (walks every `~/.claude/projects/**.jsonl`, services/session_usage.rs:61-104), `sync_codex_usage`, `sync_gemini_usage` and `sync_opencode_usage` on startup and then every 60 s, again inline in async code. The local proxy uses the same runtime (proxy/server.rs:141, proxy/forwarder.rs `tokio::spawn`), so each sync pass blocks one worker for the whole directory walk, and on a 4-core machine that delays proxied/streaming requests. Also, `tokio::time::interval` uses the default MissedTickBehavior::Burst, so a sync slower than 60 s is immediately followed by catch-up runs.

**Proposal.** 1) Add in lib.rs: `async fn run_blocking_step<T, F>(name: &'static str, f: F) where T: Send + 'static, F: FnOnce() -> Result<T, AppError> + Send + 'static` (result value discarded) that awaits `tauri::async_runtime::spawn_blocking(f)` and logs `log::warn!("{name} failed: {e}")` on Err and `log::error!("{name} panicked: {join_err}")` on JoinError. Never panics. 2) In the recovery task (lib.rs:1042-1172): wrap `initialize_common_config_snippets` (clone the AppHandle into the closure and call `app_handle.state::<AppState>()` inside, since the fn takes &AppState), the startup `periodic_backup_if_needed`, the daily timer's `periodic_backup_if_needed`, `backfill_missing_usage_costs`, and each of the four session sync calls (startup and periodic) in run_blocking_step, each closure capturing a clone of the `Arc<Database>`. Await steps sequentially so passes never overlap; the existing inner `run_step` helper is replaced. 3) After creating each `tokio::time::interval`, call `interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay)`. 4) Keep order: crash recovery -> common snippets -> restore_proxy_state_on_startup -> startup backup -> spawn timers. has_any_live_backup / recover_from_crash / restore_proxy_state_on_startup are already async and stay as they are.

**Acceptance criteria.**
- No synchronous Database maintenance or session-log sync call remains directly in the async bodies at lib.rs:1042-1172; all go through run_blocking_step (spawn_blocking)
- Both intervals use MissedTickBehavior::Delay
- Startup order crash recovery -> snippet init -> proxy restore -> backup is preserved
- A failing or panicking step is logged and does not abort the timer loop

**Test plan.** lib.rs `mod tests`: `#[tokio::test(flavor = "current_thread")] async fn blocking_step_does_not_starve_runtime()`: spawn a task that increments an AtomicUsize every 10 ms, await `run_blocking_step("t", || { std::thread::sleep(Duration::from_millis(300)); Ok(()) })`, assert counter >= 5 (inline execution would leave it at 0 on a current-thread runtime). `run_blocking_step_survives_error_and_panic`: a step returning Err(AppError::Message(..)) and a step that panics both return normally. Run `cargo test --lib`, clippy, fmt.

**Risks.** Steps now run on blocking-pool threads concurrently with commands; they already use the DB mutex (lock_conn!) and are already callable from commands (e.g. commands/usage.rs:282), so no new races. Log timing changes slightly. Same lib.rs as APP-08/09/17/19/20 but a different hunk (lib.rs:1040-1172). Cross-area: DB-09 edits the same periodic session-sync block (adds spawn_blocking + a SESSION_SYNC try_lock guard) and SVP-15 touches restore_proxy_state_on_startup; if DB-09 lands first, keep its guard and only add the backup/snippet wrapping and MissedTickBehavior::Delay.

**Review notes.** Both lenses accept; facts agree (recovery task at lib.rs:1041 runs periodic_backup_if_needed and four session-log syncs inline on a tokio worker shared with the proxy; default MissedTickBehavior::Burst). Merged design proposal/tests (AppHandle clone for initialize_common_config_snippets, JoinError/panic logging, loose counter threshold) with evidence risk notes. Cross-area: DB-09 also wraps the periodic session-sync steps in spawn_blocking and adds a sync guard; coordinate (whichever lands second reuses run_blocking_step and puts DB-09's try_lock guard inside the closure).

#### APP-06

**Enforce execution limits in the usage-script QuickJS sandbox (deadline, memory, response size; run off the async runtime)**

- Type: security · Priority: P1 · Effort: M · Review value 4/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B28 (L6_syn_app) · Status: planned
- Files: `src-tauri/src/usage_script.rs`

**Problem.** execute_usage_script creates bare runtimes, `Runtime::new()` + `Context::full(&runtime)` (usage_script.rs:34-48 and 114-128), with no interrupt handler, memory limit or stack limit, then synchronously `ctx.eval(script_with_vars)` (usage_script.rs:51, 131) and `extractor.call(...)` (usage_script.rs:161). The function is `async`, but these stages run inline on a tokio worker. A script such as `while(true){}` or an extractor that loops forever never returns and permanently blocks that worker. The tray refreshes usage on hover (tray.rs:1032-1125 via queryProviderUsage) and auto-query intervals rerun it, so repeated runs can exhaust all workers and freeze the proxy and every async command. Usage scripts can come from untrusted deep links: build_provider_meta decodes `usageScript` from the URL and enables it by default when code is present (deeplink/provider.rs:246-262, `enabled = request.usage_enabled.unwrap_or(!code.is_empty())`). The HTTP response body is read unbounded via `resp.text()` (usage_script.rs:266) and then fully parsed into JS (usage_script.rs:151). rquickjs 0.8.1 exposes `Runtime::set_interrupt_handler` and `set_memory_limit` (rquickjs-core-0.8.1 src/runtime/base.rs:71,105), and the crate is built without rust-alloc (Cargo.toml:66 features array-buffer/classes), so the memory limit is effective. Deep recursion is already bounded: QuickJS defaults to a 256 KiB JS stack limit (rquickjs-sys-0.8.1 quickjs/quickjs.h:286, applied at quickjs.c:1841), so `function f(){return f()} f()` already throws a RangeError today.

**Proposal.** 1) In usage_script.rs add `pub(crate) struct ScriptLimits { stage_timeout: Duration, memory_bytes: usize, max_response_bytes: usize }` with `fn for_timeout(timeout_secs: u64) -> Self`: stage_timeout = clamp(timeout_secs, 2, 10) s, memory 64 MiB, response 2 MiB. Do NOT add a stack limit field or call set_max_stack_size: QuickJS already caps the JS stack at 256 KiB by default (rquickjs-sys-0.8.1 quickjs.h:286), which is safe on tokio's 2 MiB blocking-thread stacks; a larger value would loosen it. 2) `fn new_limited_runtime(limits: &ScriptLimits, interrupted: Arc<AtomicBool>) -> Result<Runtime, AppError>`: Runtime::new(), set_memory_limit(limits.memory_bytes), and `set_interrupt_handler(Some(Box::new(move || { let hit = Instant::now() >= deadline; if hit { interrupted.store(true, Ordering::Relaxed) } hit })))` with deadline = Instant::now() + stage_timeout at runtime creation (in this build rquickjs has no `parallel` feature, so InterruptHandler is `Box<dyn FnMut() -> bool + 'static>`). The crate is built without the `allocator`/`rust-alloc` feature, so the memory limit is effective. 3) Extract the two existing stage bodies verbatim into `fn eval_request_config(script: &str, limits: &ScriptLimits) -> Result<String, AppError>` (usage_script.rs:33-95) and `fn run_extractor(script: &str, response: &str, limits: &ScriptLimits) -> Result<Value, AppError>` (113-210); each creates its own runtime INSIDE the function (rquickjs Runtime is !Send). execute_usage_script calls them via `tokio::task::spawn_blocking(move || ..)` with owned Strings; map JoinError to the existing `usage_script.runtime_create_failed` style error. 4) Error mapping: if the interrupted flag is set -> `AppError::localized("usage_script.timeout", "脚本执行超时", "Script execution timed out")`; if the rquickjs error is `Error::Allocation` or an exception whose message contains "out of memory" -> `usage_script.memory_limit` ("脚本内存超出限制" / "Script exceeded memory limit"). All other existing keys unchanged. The frontend displays zh/en from the AppError, so no locale JSON changes. 5) send_http_request: if `resp.content_length() > Some(max_response_bytes)` return `usage_script.response_too_large` without reading; otherwise read with a `resp.chunk().await` loop, erroring with `usage_script.response_too_large` once the accumulated length exceeds the cap; chunk read errors keep the key `usage_script.read_response_failed` (services/provider/usage.rs:59-66 matches on request_failed/read_response_failed). Decode with String::from_utf8_lossy (resp.text() semantics for UTF-8 bodies).

**Acceptance criteria.**
- An infinite loop in the request-config stage or in the extractor fails with key usage_script.timeout within stage_timeout + 1 s and does not block a tokio worker (both stages run via spawn_blocking)
- A script allocating unboundedly fails with an error (usage_script.memory_limit or the existing config_parse_failed/extractor_exec_failed) instead of growing the process
- Unbounded recursion still returns an error without crashing the process (QuickJS default 256 KiB stack limit kept; no larger stack limit is configured)
- Responses larger than max_response_bytes fail with usage_script.response_too_large without being fully buffered
- usage_script.request_failed / read_response_failed keys and all existing tests unchanged

**Test plan.** usage_script.rs tests (no network): `eval_request_config_times_out_on_infinite_loop` (limits with stage_timeout=300 ms; `while(true){}` -> key usage_script.timeout, elapsed < 2 s); `run_extractor_times_out` (script `({request:{url:'https://x.test',method:'GET'}, extractor:function(r){for(;;){}}})`, response '{}'); `eval_memory_limit_enforced` (memory_bytes = 8 MiB, `let a=[]; for(;;) a.push('x'.repeat(1<<20))` -> Err); `deep_recursion_is_an_error` (`function f(){return f()} f()` -> Err; note QuickJS's default 256 KiB stack limit already makes this pass, it is a regression guard); `eval_request_config_happy_path` (returns JSON containing the url). Match on `AppError::Localized { key, .. }`. Run `cargo test --lib usage_script`, clippy, fmt.

**Risks.** Legitimate heavy extractors must fit under 64 MiB heap / 2 MiB response / 10 s; usage endpoints return small JSON. spawn_blocking adds one thread hop per stage (negligible). APP-07 builds on ScriptLimits and the same functions; land APP-06 first.

**Review notes.** Both lenses revise; facts agree (bare Runtime/Context, synchronous eval/extractor.call inside an async fn, unbounded resp.text(), deep links enable usage scripts by default). Contradiction on the stack limit resolved for the evidence lens (verified rquickjs-sys-0.8.1 quickjs.h:286 JS_DEFAULT_STACK_SIZE = 256 KiB): dropped design's stack_bytes = 1 MiB, which would loosen the existing limit. Kept design's other limits (64 MiB heap, 2 MiB body), runtime-inside-blocking-closure rule (Runtime is !Send), Error::Allocation mapping and read_response_failed key preservation. Interrupt handler type in this build is Box<dyn FnMut() -> bool + 'static> (no parallel feature).

#### APP-07

**Add end-to-end tests for execute_usage_script against a loopback HTTP server**

- Type: test · Priority: P2 · Effort: M · Review value 3/5, confidence 4/5 (evidence lens: accept, design lens: accept)
- Batch: B28 (L6_syn_app) · Status: planned
- Files: `src-tauri/src/usage_script.rs`
- Depends on: APP-06

**Problem.** usage_script.rs has only three unit tests (usage_script.rs:519-666) covering URL validation helpers. None of the pipeline is tested: template variable substitution (build_script_with_vars, usage_script.rs:399-418), the request-config eval, header/body forwarding, the HTTP error preview truncation (usage_script.rs:275-291), JSON parse errors, the extractor result validation (validate_result/validate_single_usage, usage_script.rs:295-397), or the same-origin rejection happening before any request is sent. This code runs for every usage-enabled provider and is reachable from deep-link imports. Regressions surface only as user-visible 'usage query failed' toasts. execute_usage_script always uses the global client `crate::proxy::http_client::get()` (usage_script.rs:228), which follows system proxies (proxy/http_client.rs:188-196). That makes loopback tests flaky in environments with HTTP(S)_PROXY set.

**Proposal.** 1) Test seam: move the body of execute_usage_script into `pub(crate) async fn execute_usage_script_with(client: &reqwest::Client, limits: &ScriptLimits, script_code, api_key, base_url, timeout_secs, access_token, user_id, template_type)`; the public execute_usage_script keeps its signature and delegates with `crate::proxy::http_client::get()` and `ScriptLimits::for_timeout(timeout_secs)`. send_http_request takes `client: &reqwest::Client` as a parameter. If APP-06 is not scheduled, drop the ScriptLimits parameter and the response_too_large case. 2) In `#[cfg(test)] mod e2e` start an axum 0.7 Router on `tokio::net::TcpListener::bind("127.0.0.1:0")` (axum is a normal dependency) with handlers: `/ok` -> 200 `{"balance":12.5,"plan":"pro"}` and records the Authorization header in an `Arc<Mutex<Option<String>>>`; `/err` -> 500 with a 300-char ASCII body; `/text` -> 200 `not json`; `/big` -> 200 with a 3 MiB body; every handler increments an `Arc<AtomicUsize>` hit counter. (A lighter std TcpListener one-shot server pattern already exists in services/coding_plan.rs tests, spawn_once_server/http_response ~1966-1997; either is acceptable.) 3) Client: `reqwest::Client::builder().no_proxy().build()` so HTTP(S)_PROXY in the environment is ignored; do not set NO_PROXY env vars (process-global). Scripts use `{{baseUrl}}/ok` etc. with base_url `http://127.0.0.1:<port>` (loopback http is allowed by validate_base_url/validate_request_url).

**Acceptance criteria.**
- Success case: extractor returns {remaining: r.balance, unit:'USD', planName: r.plan, isValid:true}; result validated; the server saw `Authorization: Bearer <apiKey>` after {{apiKey}} substitution
- HTTP 500: error key usage_script.http_error and the message contains a 200-char preview followed by '...'
- Non-JSON body: key usage_script.response_parse_failed
- Extractor returning {remaining:'x'} -> usage_script.remaining_type_error; returning [] -> usage_script.empty_array
- Non-custom template with request URL http://localhost:<port>/ok and base_url http://127.0.0.1:<port> -> usage_script.request_host_mismatch, and the server hit counter stays 0; same host but different port -> usage_script.request_port_mismatch, 0 hits
- template_type 'custom' allows a request to a different loopback port
- Oversized body (/big) -> usage_script.response_too_large
- Tests pass with HTTP_PROXY/HTTPS_PROXY set

**Test plan.** Add `#[cfg(test)] mod e2e` in usage_script.rs with one `#[tokio::test]` per acceptance bullet; assert on `AppError::Localized { key, .. }`. Run `cargo test --lib usage_script`, clippy, fmt.

**Risks.** Port binding in CI sandboxes is fine on 127.0.0.1:0. Keep the tests independent of global settings and of the global HTTP client.

**Review notes.** Both lenses accept; only 3 helper-level tests exist and the pipeline is untested. Merged design's precise seam signature, loopback host-vs-port mismatch recipe (localhost vs 127.0.0.1) and per-bullet ACs with evidence's pointer to the lighter std TcpListener pattern and the fallback if APP-06 is not scheduled. Verified every asserted error key exists in usage_script.rs (http_error, response_parse_failed, remaining_type_error, empty_array, request_host_mismatch, request_port_mismatch).

#### APP-08

**Never write raw deep-link URLs (which carry API keys) to the log file; apply the persisted log level before startup imports**

- Type: security · Priority: P1 · Effort: S · Review value 4/5, confidence 4/5 (evidence lens: revise, design lens: accept)
- Batch: B29 (L2_pxc_app) · Status: planned
- Files: `src-tauri/src/lib.rs`, `src-tauri/src/commands/deeplink.rs`

**Problem.** Provider deep links carry secrets in query params (apiKey, usageApiKey, usageAccessToken, base64 config). Three places still log the raw URL. 1) The registered `parse_deeplink` command (exposed to the webview via deeplinkApi.parseDeeplink, src/lib/api/deeplink.ts:78-79, currently without a caller) does `log::info!("Parsing deep link URL: {url}")` (commands/deeplink.rs:11). 2) The macOS `RunEvent::Opened` arm does `log::info!("RunEvent::Opened with URL: {url_str}")` (lib.rs:1614) at INFO, the default level (proxy/types.rs:236), so every deep link opened on macOS writes the API key to `<app_config_dir>/logs/cc-switch.log`. 3) handle_deeplink_url does `log::debug!("Deep link URL (raw) from {source}: {url_str}")` (lib.rs:143). Debug logging is effectively on during startup: the log plugin is initialised at `LevelFilter::Trace` (lib.rs:355-357) and the persisted level is only applied at lib.rs:968-979, after the first-launch imports, deep-link registration and tray creation. Additionally, that macOS arm (lib.rs:1611-1667) is a full duplicate: tauri-plugin-deep-link 2.4.7 already converts RunEvent::Opened into a `deep-link://new-url` event in its own on_event hook (src/lib.rs:542-553), which the app's on_open_url handler (lib.rs:885-907) routes through handle_deeplink_url. Every macOS deep link is therefore parsed and emitted to the frontend twice. redact_url_for_log (lib.rs:95-124) exists but has no tests.

**Proposal.** 1) Delete the raw debug log at lib.rs:143. In commands/deeplink.rs:11 log `crate::redact_url_for_log(&url)` instead (make the fn `pub(crate)`). 2) Remove the deep-link handling from the macOS `RunEvent::Opened` arm (lib.rs:1611-1667) entirely, leaving the `_ => {}` fallthrough: the plugin + on_open_url path already performs lightweight-mode exit, redacted logging, parse, emit and focus. This is a pure deletion inside the macOS-only block (cannot be compiled on Linux, so keep it to deleting the arm). 3) Preserve the one behaviour the deleted arm had that handle_deeplink_url lacks: when focus_main_window is true, also unminimize/show/focus the main window on the parse-error branch so the deeplink-error toast is visible. 4) Right after the log plugin is added (lib.rs:372), call `log::set_max_level(log::LevelFilter::Info)`. Move the persisted-level block (lib.rs:968-979) to immediately after the database init loop (`let db = loop { ... }`, lib.rs:452-~470), reading `db.get_log_config()` from that local Arc, so the user's level applies before the first-launch imports. 5) Add unit tests for redact_url_for_log.

**Acceptance criteria.**
- No log macro in lib.rs or commands/deeplink.rs interpolates the raw deep-link URL string
- The macOS RunEvent::Opened arm no longer parses or emits deep links (single implementation via the plugin's new-url event -> on_open_url -> handle_deeplink_url)
- handle_deeplink_url focuses the main window on parse errors too when focus_main_window is true
- Max log level is Info (not Trace) from log-plugin init until the persisted level is applied, and the persisted level is applied before the first-launch import phase
- redact_url_for_log has tests proving query values and fragments are never included

**Test plan.** lib.rs `mod tests`: `redact_url_hides_query_values` (`ccswitch://v1/import?resource=provider&apiKey=sk-secret&name=x` -> output == `ccswitch://v1/import?[keys:apiKey,name,resource]`, does not contain 'sk-secret'); `redact_url_handles_unparseable_input` ('not a url?apiKey=sk' -> 'not a url?[redacted]'); `redact_url_strips_fragment` ('not a url#frag' -> 'not a url'; 'ccswitch://v1/import#apiKey=sk' -> output contains no 'sk'). Review grep: `rg -n 'log::.*\{url' src-tauri/src/lib.rs src-tauri/src/commands/deeplink.rs` shows only redacted uses. Run `cargo test --lib`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`. The macOS deletion is reviewed by reading (the Linux container cannot build macOS); check no import becomes unused on macOS.

**Risks.** Less debugging detail for deep-link issues, but the redacted form keeps scheme, host, path and parameter names. Removing the macOS arm relies on the plugin's on_event hook (verified in tauri-plugin-deep-link 2.4.7); if the plugin is upgraded, re-check that it still emits deep-link://new-url for RunEvent::Opened. The macOS block cannot be compiled here: keep the change a pure deletion. Overlaps lib.rs with APP-09 (handle_deeplink_url), APP-17 (log plugin init) and APP-20 (DB-init region): land APP-08 first.

**Review notes.** Evidence revise vs design accept; contradiction on how to fix the macOS RunEvent::Opened arm. Verified tauri-plugin-deep-link-2.4.7 src/lib.rs:542-553: its on_event hook already emits deep-link://new-url for RunEvent::Opened, which on_open_url (lib.rs:885-907) routes through handle_deeplink_url, so the app's own Opened arm (lib.rs:1611-1667) double-parses/double-emits; design's 'call handle_deeplink_url from the arm' would keep the duplicate. Took evidence's deletion plus the focus-on-error preservation. Corrected the 'invoked by the frontend' claim: deeplinkApi.parseDeeplink exists (src/lib/api/deeplink.ts:78-79) but has no caller; QA-20 does not remove parse_deeplink. Took design's log-level AC wording and fragment test.

#### APP-09

**Deliver deep links that cold-start the app (pending-request buffer + get_current + frontend pull)**

- Type: fix · Priority: P1 · Effort: M · Review value 4/5, confidence 3/5 (evidence lens: revise, design lens: revise)
- Batch: B29 (L2_pxc_app) · Status: planned
- Files: `src-tauri/src/lib.rs`, `src-tauri/src/deeplink/mod.rs`, `src-tauri/src/deeplink/tests.rs`, `src-tauri/src/commands/deeplink.rs`, `src/lib/api/deeplink.ts`, `src/components/DeepLinkImportDialog.tsx`, `tests/msw/handlers.ts`, `tests/components/DeepLinkImportDialog.test.tsx`
- Depends on: APP-08

**Problem.** When a ccswitch:// link launches the app (no running instance), the link is dropped. On Windows/Linux, tauri-plugin-deep-link reads argv during plugin init and immediately emits `deep-link://new-url` (tauri-plugin-deep-link-2.4.7 src/lib.rs:75-80 → handle_cli_arguments 196-221, `self.app.emit("deep-link://new-url", vec![url])`). That happens before CC Switch's setup registers its `app.deep_link().on_open_url(...)` listener (lib.rs:887). Tauri events are not buffered, so the URL is lost, and the code never calls `deep_link().get_current()`. Even when the backend handles a URL, it only emits a fire-and-forget `deeplink-import` event (lib.rs:155). The frontend listens only after React mounts (DeepLinkImportDialog.tsx:52-90), so URLs handled during startup (including macOS cold launch, where the plugin turns RunEvent::Opened into deep-link://new-url) race with webview load. The codebase already solves the same race for init errors with a pull command (`get_init_error`, commands/misc.rs:78-84 'avoid event subscription race').

**Proposal.** Backend: 1) deeplink/mod.rs: `static PENDING_DEEPLINK: std::sync::Mutex<Option<DeepLinkImportRequest>>` with `pub fn set_pending_deeplink(req: DeepLinkImportRequest)` (latest wins) and `pub fn take_pending_deeplink() -> Option<DeepLinkImportRequest>` (poison-tolerant). 2) handle_deeplink_url (lib.rs:131): on successful parse call set_pending_deeplink(request.clone()) BEFORE emitting `deeplink-import`. 3) commands/deeplink.rs: `#[tauri::command] pub fn take_pending_deeplink() -> Option<DeepLinkImportRequest>`; register `commands::take_pending_deeplink` in generate_handler (app commands need no capability entry). 4) In setup right after `app.deep_link().on_open_url(..)` (lib.rs:885-907): `if let Ok(Some(urls)) = app.deep_link().get_current() { for u in urls { if handle_deeplink_url(app.handle(), u.as_str(), true, "cold_start") { break; } } }` - on Windows/Linux the plugin stores the argv URL in `current` and emits deep-link://new-url during plugin init, before our listener exists (tauri-plugin-deep-link-2.4.7 src/lib.rs:75-80, 196-221). Frontend: 5) `deeplinkApi.takePendingDeeplink(): Promise<DeepLinkImportRequest | null>` = `invoke("take_pending_deeplink")` with `?? null`. 6) DeepLinkImportDialog: factor the deeplink-import handler body into `const openRequest = useCallback(async (payload) => {..merge config if config/configUrl.. setRequest; setIsOpen(true)})`. In the effect: after registering listeners call `deeplinkApi.takePendingDeeplink().then(p => p && openRequest(p)).catch(() => {})`; in the event listener also call `void deeplinkApi.takePendingDeeplink().catch(() => {})` so a request already shown via the event is not re-opened on remount (e.g. after lightweight mode recreates the window - which this also fixes). No new user-facing strings. 7) tests/msw/handlers.ts: add a default `http.post(`${TAURI_ENDPOINT}/take_pending_deeplink`, () => HttpResponse.json(null))` so existing App-level tests do not hit an unhandled invoke.

**Acceptance criteria.**
- A deep link parsed before the frontend subscribed is shown once the dialog mounts (pull path)
- A deep link received while the UI is running is shown via the event and is not re-shown on remount
- take_pending_deeplink returns the latest request once, then None
- On Windows/Linux cold start, setup calls deep_link().get_current() and handles the URL
- pnpm typecheck and existing vitest suites pass (default MSW handler added)

**Test plan.** Rust deeplink/tests.rs: `#[serial_test::serial] pending_deeplink_take_semantics` (set A, set B, take -> B, take -> None). Vitest tests/components/DeepLinkImportDialog.test.tsx (new): wrap in QueryClientProvider; (a) `server.use(http.post("http://tauri.local/take_pending_deeplink", () => HttpResponse.json({version:'v1', resource:'provider', app:'claude', name:'Cold Start', endpoint:'https://api.example.com', apiKey:'sk-x'})))`, render, `await screen.findByText(/Cold Start/)`; (b) handler returns null -> no dialog role rendered; (c) `emitTauriEvent('deeplink-import', {...name:'Live'})` (helper in tests/msw/tauriMocks.ts) opens the dialog and the component issues a take_pending_deeplink call (assert via a counter in the handler). Run `cargo test --lib deeplink`, `pnpm test:unit`, `pnpm typecheck`, `pnpm format:check`.

**Risks.** On macOS cold start the plugin's new-url event and get_current() may both deliver the same URL; the shared pending slot (latest wins) and the single request/isOpen dialog state make this idempotent. With APP-08 the app's own duplicate Opened arm is gone. The real cold-start launch cannot be tested in the container; the get_current call is a few lines. Adds a command to generate_handler (trivial textual conflict with other lib.rs tickets); depends on APP-08 because both edit handle_deeplink_url.

**Review notes.** Both lenses revise; verified in plugin source that on Windows/Linux init() emits deep-link://new-url via handle_cli_arguments before CC Switch registers on_open_url (lib.rs:885) and get_current() is never called; frontend only listens after mount. Merged design's concrete backend/frontend steps, MSW default handler and vitest using emitTauriEvent (exists in tests/msw/tauriMocks.ts:41) with evidence's macOS note (the plugin itself turns RunEvent::Opened into new-url). Real cold-start launch cannot be exercised in the container (confidence 3).

#### APP-13

**Fix session head/tail reader dropping the tail when the 16 KB window starts mid-UTF-8 character or the last line is longer than 16 KB**

- Type: fix · Priority: P1 · Effort: S · Review value 4/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B30 (L6_syn_app) · Status: planned
- Files: `src-tauri/src/session_manager/providers/utils.rs`, `src-tauri/src/session_manager/providers/claude.rs`

**Problem.** read_head_tail_lines (session_manager/providers/utils.rs:13-49) is the metadata reader for Claude (claude.rs:128), Codex (codex.rs:300), OpenClaw (openclaw.rs:187) and Hermes (hermes.rs:312) sessions. For files ≥ 16 KB it seeks to `file_len - 16384` and collects `tail_reader.lines().map_while(Result::ok)` (utils.rs:36-40), then skips the first partial line (utils.rs:43). Two defects follow. (a) If the seek lands inside a multi-byte UTF-8 character, which is very common for CJK transcripts because 2 of every 3 bytes of a Chinese character are continuation bytes, the first `lines()` item is invalid UTF-8. BufRead::lines yields Err(InvalidData), and map_while stops right there, so the whole tail is empty. (b) If the last JSONL line is longer than 16 KB (large tool results or base64 images are routine in Claude Code logs), the window holds only that partial line and skip_first drops it, so the tail is again empty. With an empty tail, parse_session gets last_active_at=None and summary=None (claude.rs:190-226), and scan_sessions then sorts by created_at (session_manager/mod.rs:88-92). Recently active long sessions sink to the bottom of the session manager and show no summary. The <16 KB path (utils.rs:22-29) also uses map_while, so one invalid line truncates everything after it.

**Proposal.** Rewrite read_head_tail_lines (session_manager/providers/utils.rs:13-49) byte-wise, keeping the signature `io::Result<(Vec<String>, Vec<String>)>` so callers (claude.rs:128, codex.rs:300, openclaw.rs:187, hermes.rs:312) are unchanged. 1) Head: BufReader + `read_until(b'\n', &mut buf)` up to head_n lines; decode each with `String::from_utf8_lossy` and strip the trailing '\n'/'\r'. Keep today's semantics otherwise: empty lines are returned and counted exactly as BufRead::lines does; an invalid line no longer stops the loop; EOF stops. 2) Tail: window = 16 KiB; loop { start = len.saturating_sub(window); read `[start, len)` into a Vec<u8>; split on b'\n'; drop a trailing empty segment (file ends with '\n'); if start > 0 drop the first (partial) segment; if at least one segment remains OR start == 0 OR window >= 4 MiB -> stop; else window *= 2 }. Growth is triggered ONLY when the window contains no complete line (typically a single >16 KiB final line), so typical files still read exactly 16 KiB; do not grow just to reach tail_n lines (that would multiply I/O across thousands of sessions). Keep the last tail_n segments, decode lossily, strip '\r'. 3) Small files (< 16 KiB): read all bytes once and split lossily the same way (no map_while), head = first head_n, tail = last tail_n.

**Acceptance criteria.**
- A >16 KiB JSONL file whose tail seek offset falls inside a multi-byte UTF-8 character still returns the complete lines of the last 16 KiB window (last element == last written line)
- A file whose final line is 100 KB returns that full line as the last tail element (window grows to >= 128 KiB)
- A file whose lines are all < 16 KiB is read with a single 16 KiB tail window (no growth), so fewer than tail_n lines may be returned exactly as today
- An invalid UTF-8 line in the middle no longer truncates later head/tail lines (small and large files)
- Claude parse_session for such files yields Some(last_active_at) and a summary

**Test plan.** utils.rs `mod tests` (tempfile): `tail_survives_seek_into_multibyte_char` (write JSON-ish lines of '中' repeated so that (len - 16384) is not on a char boundary - assert the precondition with `(bytes[len - 16384] & 0xC0) == 0x80` - then assert the last tail element == the last written line); `tail_includes_oversized_last_line` (small lines then a 100_000-char last line); `tail_does_not_grow_for_normal_lines` (40 lines of 2 KiB each with tail_n = 30 -> fewer than 30 tail lines returned, i.e. the window stayed 16 KiB); `invalid_utf8_line_does_not_truncate` (inject b"\xff\xfe\n" mid-file in a small and a large file; later lines still present); `small_file_head_and_tail_keep_empty_lines`. claude.rs test `parse_session_reads_last_active_from_long_cjk_session`: ~40 KB session whose last line is a CJK assistant message with timestamp T -> meta.last_active_at == Some(T). Run `cargo test --lib session_manager`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

**Risks.** Worst case reads up to 4 MiB for a file whose last line is huge (bounded). Lossy decoding only replaces broken bytes; complete JSON lines parse as before.

**Review notes.** Both lenses revise with the same correction (grow the tail window only when it holds no complete line, never to reach tail_n, to avoid an I/O regression across thousands of sessions). Merged design's precise algorithm with evidence's no-growth test. One deviation from design: keep today's empty-line semantics (BufRead::lines returns and counts empty lines; callers skip them as JSON parse failures), so the fix changes only decoding/partial-line behaviour. Added claude.rs to files because the parse_session regression test lives there.

### SYN — Skills, cloud sync & auxiliary services

#### SYN-02

**Make skill install/update/ZIP-install replacement atomic and stop leaking temp download directories**

- Type: fix · Priority: P2 · Effort: M · Review value 3/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B33 (L6_syn_app) · Status: planned
- Files: `src-tauri/src/services/skill.rs`, `src-tauri/tests/skill_sync.rs`

**Problem.** 1) Temp-dir leaks: download_repo (skill.rs:2200-2235) does `tempfile::tempdir()?` then `let _ = temp_dir.keep();` (2203) and returns a bare PathBuf. When every branch fails it returns Err without deleting the dir, and the main/master fallbacks extract into the same dir, so a half-extracted first attempt pollutes the next branch's result. Every caller wraps it in `timeout(60s, self.download_repo(..))` (install 653-668, check_updates 903-920, update_skill 1012-1024, fetch_repo_skills 1916-1930); a timeout drops the future after keep() and leaks the dir. Early `?` returns skip the manual `fs::remove_dir_all(&temp_dir)`: install 684-690 (canonical_source map_err ?) and 700 (`Self::copy_dir_recursive(&canonical_source, &dest)?`), fetch_repo_skills 1935 (scan_dir_recursive ?). extract_local_zip does the same `let _ = temp_dir.keep();` (2691) and leaks on any mid-extraction error, and install_from_zip leaks on `?` at 2632 (copy), 2654 (save_skill) and 2657 (sync_to_app_dir), skipping the cleanup at 2669. Each leak is a full extracted repo/ZIP in the OS temp dir (not cleaned automatically on Windows/macOS).
2) update_skill deletes the live copy before the replacement exists: `fs::remove_dir_all(&dest)?;` then `Self::copy_dir_recursive(&source, &dest)?;` (1060-1063). A copy failure leaves a partial skill (possibly without SKILL.md, which then makes validate_sync_source_dir fail for it in every app) while the DB row still points at it; the safety backup result is discarded: `let _ = Self::create_uninstall_backup(&skill);` (1056).
3) install copies straight into the SSOT (`Self::copy_dir_recursive(&canonical_source, &dest)?`, 700). A failed copy leaves a half-written dest, and the next Install sees `if !dest.exists()` (644) false, skips the download and registers the truncated folder in the DB. install_from_zip similarly does `let _ = fs::remove_dir_all(&dest);` + copy (2629-2632), and replace_dest_with_copy (1682-1722) removes dest before `fs::rename(&tmp, dest)`, losing it if the rename fails.

**Proposal.** - download_repo returns `Result<(tempfile::TempDir, String)>`, creating a fresh TempDir per branch attempt (failed attempts drop and clean themselves); no keep(). Callers (install, check_updates, update_skill, fetch_repo_skills) use `temp_dir.path()` and delete their manual `fs::remove_dir_all(&temp_dir)` calls; drop on error/timeout/early return now cleans up. extract_local_zip returns `Result<tempfile::TempDir>`; install_from_zip holds it for the whole function and uses `.path()` (keep the `skill_dir == temp_dir` root-detection comparison working against `temp_dir.path()`).
- Add `fn install_dir_atomically(source: &Path, dest: &Path) -> Result<()>` delegating to `fn install_dir_atomically_with(source, dest, copy: impl Fn(&Path, &Path) -> Result<()>)` (copier injectable for tests): require `source/SKILL.md` to be a file (validate_sync_source_dir semantics); copy into sibling `.{name}.tmp-{pid}-{nonce}`; if dest exists or is a symlink rename it to `.{name}.old-{pid}-{nonce}`; rename staging -> dest; if that rename fails rename old back; finally remove old (best effort, log::warn). On any error remove staging. Re-implement replace_dest_with_copy on top of it (keep its signature, its validate_sync_source_dir call and the existing test replace_dest_with_copy_rejects_empty_source_without_touching_existing_dest).
- install: treat dest as already installed only when `dest.join("SKILL.md").is_file()` (keeps today's adopt-existing behaviour that Unified-mode users rely on for folders installed by the `skills` CLI); a dest without SKILL.md is treated as stale: download and place via install_dir_atomically.
- update_skill: if `create_uninstall_backup(&skill)` returns Err while dest exists, abort before touching files (propagate the error); replace via install_dir_atomically; save the DB row only after success (already the order).
- install_from_zip: replace the remove_dir_all + copy (2629-2632) with install_dir_atomically (overwrite policy for same-named non-DB folders unchanged).
- No new SKILL_DIRECTORY_CONFLICT error and no frontend/locale changes.

**Acceptance criteria.**
- skill.rs contains no `.keep()` on temp dirs; download_repo/extract_local_zip return tempfile::TempDir; no `fs::remove_dir_all(&temp_dir)` bookkeeping remains in install/update_skill/check_updates/fetch_repo_skills/install_from_zip
- install_dir_atomically_with: (a) replaces an existing dest with the new content; (b) with a copier that returns Err after writing one file, the previous dest is byte-identical; (c) a source without SKILL.md is rejected without touching dest; (d) in all cases no `.tmp-` / `.old-` siblings remain
- install with an existing SSOT folder lacking SKILL.md re-downloads instead of registering it; with SKILL.md present behaviour is unchanged
- update_skill aborts with Err and leaves files and DB row unchanged when the pre-update backup fails; a copy failure leaves old files and the DB row unchanged
- Existing skill.rs unit tests (incl. replace_dest_with_copy_rejects_empty_source_without_touching_existing_dest) and tests/skill_sync.rs pass

**Test plan.** Unit tests in the skill.rs tests module for install_dir_atomically_with using tempfile::tempdir() and an injected failing copier (do not rely on chmod: the container runs tests as root, which bypasses permission bits). Optionally one #[cfg(unix)] end-to-end case with the real copier: a dangling symlink in the source (`std::os::unix::fs::symlink("missing", src.join("broken"))`) makes fs::copy fail with ENOENT mid-copy; assert dest unchanged. Unit test that the TempDir returned by extract_local_zip is removed after drop. tests/skill_sync.rs: `install_from_zip_replaces_existing_ssot_dir` - write a ZIP with zip::ZipWriter containing foo/SKILL.md (v2), pre-create ~/.cc-switch/skills/foo/SKILL.md (v1, not in DB), call SkillService::install_from_zip and assert SSOT holds v2 and no `.foo.tmp-*`/`.foo.old-*` remain. Run `cd src-tauri && cargo test --lib services::skill && cargo test --test skill_sync && cargo clippy --lib --tests -- -D warnings`.

**Risks.** TempDir drop deletes the extracted repo as soon as the handle goes out of scope - every use of the path must happen while the handle is alive (watch for PathBuf clones taken earlier). Signature changes are private to skill.rs. Must land before SYN-01 (same functions: download_repo/download_and_extract/extract_local_zip/install_from_zip). Touches replace_dest_with_copy, used by sync_to_app_dir (SYN-04 edits sync_to_app only).

**Review notes.** Both lenses verified keep() at 2203/2691, timeout drops, early-return leaks and update_skill remove-then-copy, and both independently dropped the proposed SKILL_DIRECTORY_CONFLICT (would regress Unified mode) and the frontend/locale changes. Merged: design's per-branch TempDir, injectable copier, replace_dest_with_copy rename bug and install_from_zip coverage; evidence's extra leak sites and the dangling-symlink failure injection (chmod does not work as root). Ordering: lands before SYN-01.

#### SYN-04

**sync_to_app: keep other tools' skill symlinks in Unified mode and continue past a broken skill**

- Type: fix · Priority: P2 · Effort: S · Review value 3/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B33 (L6_syn_app) · Status: planned
- Files: `src-tauri/src/services/skill.rs`, `src-tauri/src/lib.rs`, `src-tauri/tests/support.rs`, `src-tauri/tests/skill_sync.rs`

**Problem.** 1) In Unified mode the SSOT is ~/.agents/skills (get_ssot_dir, skill.rs:475-486), the directory shared with the `skills` CLI whose lock file cc-switch itself parses (parse_agents_lock, 382-433). sync_to_app (1768-1812) removes every entry in an app's skills dir that is a symlink into the SSOT but has no DB row: `if Self::is_symlink_to_ssot(&path, &ssot_dir) { Self::remove_path(&path)?; }` (1799-1801). sync_to_app runs for every app on each sync_current_to_live (services/provider/live.rs:1297-1302: config import, WebDAV/S3 post-download sync) and after migrate_storage, so in Unified mode it silently unlinks every skill the other CLI linked into ~/.claude/skills, ~/.codex/skills, etc. (they then show up as 'unmanaged').
2) Both loops abort on the first error: `Self::remove_path(&path)?` (1794, 1800) and `Self::sync_to_app_dir(&skill.directory, app)?;` (1805-1809). sync_to_app_dir validates the SSOT source first (validate_sync_source_dir, 1666-1680), so one DB skill whose SSOT dir is missing or lacks SKILL.md stops every later skill (get_all_installed_skills orders by name, database/dao/skills.rs:20-27) from being linked into that app. Reachable in normal use: a cloud-sync download where the remote device's SSOT entry for a DB skill was a symlink outside the SSOT root (zip_dir_recursive skips it, archive.rs:229-237), a folder deleted by hand, or a partial storage migration (SYN-03). Callers only log it (live.rs:1299-1302) or discard it (migrate_storage 1210), so the loss is silent.

**Proposal.** - Orphan branch: when `crate::settings::get_skill_storage_location() == SkillStorageLocation::Unified`, remove the orphan symlink only if it is dangling (`!path.exists()`, i.e. target gone); in CcSwitch mode keep the current removal (cc-switch owns ~/.cc-switch/skills). Links of DB-known skills disabled for the app are removed in both modes. Add a doc comment stating the ownership rule.
- Make sync_to_app best-effort: in both loops replace `?` with error collection (`format!("{dir}: {err:#}")` into a Vec) and continue; at the end return `Err(anyhow!("{n} skill(s) failed to sync to {app:?}: {joined}"))` when non-empty, else Ok(()). No signature change; callers keep their current handling (live.rs warns; SYN-03 surfaces it in MigrationResult.errors).
- Test support: add `SkillStorageLocation` to the `services::skill::{..}` re-export in lib.rs and ".agents" to reset_test_fs in tests/support.rs (same one-line changes as SYN-03; whichever lands first adds them).

**Acceptance criteria.**
- Unified mode: an orphan symlink into ~/.agents/skills whose target exists survives sync_to_app
- Unified mode: a dangling orphan symlink into ~/.agents/skills is removed
- Both modes: a link of a DB-known skill disabled for the app is removed
- With DB skills `a-missing` (no SSOT folder) and `b-present` (valid SSOT folder), both enabled for OpenCode, sync_to_app(OpenCode) returns Err mentioning a-missing AND ~/.config/opencode/skills/b-present exists afterwards
- When all skills are valid the result is Ok; existing test sync_to_app_removes_disabled_and_orphaned_ssot_symlinks (CcSwitch mode) and the rest of tests/skill_sync.rs pass

**Test plan.** tests/skill_sync.rs (test_mutex + reset_test_fs; #[cfg(unix)] or the existing symlink_dir helper where links are created): `sync_to_app_preserves_foreign_symlinks_in_unified_mode` - `update_settings(AppSettings { skill_storage_location: SkillStorageLocation::Unified, ..Default::default() })`; create ~/.agents/skills/foreign/SKILL.md and link it (absolute target) into ~/.config/opencode/skills/foreign; create a dangling absolute link ~/.config/opencode/skills/gone -> ~/.agents/skills/gone; run SkillService::sync_to_app(&state.db, &AppType::OpenCode); assert foreign link exists and gone is removed; reset_test_fs() at the end. `sync_to_app_continues_after_missing_ssot_skill` - write_skill only for b-present under ~/.cc-switch/skills, save two InstalledSkill rows with apps.opencode = true named 'A Missing' / 'B Present' so the missing one sorts first; assert is_err and that the b-present entry exists. Run `cd src-tauri && cargo test --test skill_sync && cargo clippy --lib --tests -- -D warnings`.

**Risks.** Unified-mode users keep links to skills deleted elsewhere only while the target still exists (harmless). A dangling *relative* link whose un-normalized path does not start with the SSOT is not recognized by is_symlink_to_ssot (pre-existing; it is simply left alone). Callers that relied on abort-on-first-error now get more work done plus an aggregated error. Overlaps SYN-03 (lib.rs/support.rs one-liners, migrate_storage consumes the aggregated error).

**Review notes.** Both lenses verified the orphan branch at 1799-1801 and that sync_to_app runs for every app from live.rs. Merged the evidence lens's new SYN-R1 (first failing skill aborts the rest, `?` at 1807) into this ticket, as the design lens did, because both edit the same 40-line function; took R1's name-ordered failing test. Test support uses the lib.rs export + ~/.agents cleanup shared with SYN-03.

#### SYN-05

**Preserve unmanaged skill folders when applying a WebDAV/S3 snapshot**

- Type: fix · Priority: P1 · Effort: M · Review value 4/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B32 (L6_syn_app) · Status: planned
- Files: `src-tauri/src/services/webdav_sync/archive.rs`, `src-tauri/src/services/sync_protocol.rs`

**Problem.** apply_snapshot (sync_protocol.rs:309-339) calls `restore_skills_zip(skills_zip)?;` (324), which replaces the whole SSOT with the archive: `fs::rename(&ssot, &bak)` (archive.rs:149) -> `copy_dir_recursive(&extracted, &ssot)` (152) -> `let _ = fs::remove_dir_all(&bak);` (160). The SkillsBackup from backup_current_skills lives in a TempDir dropped at the end of apply_snapshot. Every top-level entry of the local SSOT that is missing from the remote zip is therefore permanently deleted - including folders cc-switch does not manage. Hidden top-level entries are always lost too: zip_dir_recursive never archives names starting with '.' (archive.rs:223-225), yet the whole SSOT is replaced. In Unified mode the SSOT is ~/.agents/skills, shared with the `skills` CLI, so downloading a snapshot (manually, or the one a second device uploaded) wipes every skill installed by that other tool on this machine, with no backup left.

**Proposal.** - archive.rs: change the signature to `pub(crate) fn restore_skills_zip(raw: &[u8], keep_local: &HashSet<String>) -> Result<(), AppError>` (keep_local holds lowercase top-level names; only caller is apply_snapshot). After `copy_dir_recursive(&extracted, &ssot)` succeeds and before `remove_dir_all(&bak)`: for each entry of `bak` (read_dir) whose lowercase name is in keep_local and that does not exist in the new ssot (case-insensitive against the extracted top-level names), `fs::rename(bak/name, ssot/name)` (O(1), keeps symlinks); on rename error fall back to copy (dir: copy_dir_recursive, file: fs::copy) with log::warn; log preserved names at info. The failure/rollback branch (154-158) is unchanged.
- sync_protocol.rs: add pure `pub(crate) fn unmanaged_top_level_entries(on_disk: &[String], managed_dirs: &HashSet<String>) -> HashSet<String>` (lowercases both sides; hidden entries and plain files included). In apply_snapshot, before restore, compute on_disk from `fs::read_dir(SkillService::get_ssot_dir())` (empty when missing) and managed_dirs from the local `db.get_all_installed_skills()?` directories (read before the import), and pass the result to restore_skills_zip.
- Managed skills keep mirror semantics (deleted on the remote -> deleted locally); unmanaged names present in the archive are taken from the archive.

**Acceptance criteria.**
- Local SSOT {managed-a/, foreign-x/, .hidden/}, DB manages only managed-a, archive {managed-b/} -> after restore the SSOT is exactly {managed-b, foreign-x, .hidden}
- If the archive contains foreign-x, the archive's content wins
- #[cfg(unix)]: a preserved top-level symlink is still a symlink after restore
- unmanaged_top_level_entries is case-insensitive (`Foo` managed hides `foo` on disk)
- DB import failure in apply_snapshot still restores the pre-download SSOT via restore_skills_from_backup (path untouched)

**Test plan.** archive.rs tests with #[serial] (serial_test) and a temporary CC_SWITCH_TEST_HOME saved/restored as in database/backup.rs:787-855, plus `update_settings(AppSettings::default())` so the SSOT is $HOME/.cc-switch/skills. Build the archive bytes from a staging dir with zip::ZipWriter directly (zip_skills_ssot zips the live SSOT, so do not use it for fixtures), create the local SSOT layout, call restore_skills_zip(&bytes, &keep) and assert the tree. Unit-test unmanaged_top_level_entries in sync_protocol.rs. Run `cd src-tauri && cargo test --lib webdav_sync::archive` and `cargo test --lib sync_protocol`.

**Risks.** Stray unmanaged folders that a download used to delete are now kept (intended). Same file as SYN-06 (restore side vs zip side, different functions; both add tests to the archive.rs test module - rebase, no ordering requirement). Complementary to SYN-04 (Unified orphan rule).

**Review notes.** Both lenses confirmed real data loss (bak deleted, SkillsBackup TempDir dropped) for Unified-mode users. Took design's move-from-bak preservation (keeps symlinks, no copy cost) and fixture guidance, evidence's inclusion of hidden entries/files and removal of the hard SYN-06 dependency (different functions).

#### SYN-06

**Name symlinked entries by their own path in skills.zip and skip dangling links (fixes sync upload failures)**

- Type: fix · Priority: P2 · Effort: M · Review value 3/5, confidence 4/5 (evidence lens: revise, design lens: accept)
- Batch: B32 (L6_syn_app) · Status: planned
- Files: `src-tauri/src/services/webdav_sync/archive.rs`

**Problem.** zip_dir_recursive (archive.rs:207-290) canonicalizes each entry and derives the ZIP name from the target, not the link: `let real_path = match fs::canonicalize(&path) {..}` (229) and `let rel = real_path.strip_prefix(root)` (241).
- File symlinks: common case is a skill that ships `CLAUDE.md -> AGENTS.md` inside its own folder (a `skills` CLI install in Unified mode, or a hand-made skill): AGENTS.md is written as `skill-a/AGENTS.md`, then CLAUDE.md canonicalizes to the same path and `start_file("skill-a/AGENTS.md")` hits zip 2.4.2 `insert_file_data` -> InvalidArchive("Duplicate filename") -> `webdav.sync.zip_start_file_failed`, so every WebDAV/S3 upload (manual and auto) fails while that link exists. Cross-skill links (`skill-a/LICENSE -> ../skill-b/LICENSE`) fail the same way.
- Directory symlinks (`skill-a/shared -> ../skill-b/shared`): the content is stored only under `skill-b/shared/` (the later real visit is skipped as already visited) and `skill-a/shared` is missing after restore on other devices.
- Dangling symlinks: canonicalize fails -> `Err(_) => path.clone()` (238), `real_path.is_dir()` is false, start_file succeeds and then `fs::File::open(&real_path)` (279) returns ENOENT, propagated as an AppError so build_local_snapshot fails. In Unified mode a link whose target was deleted by another tool is enough to break WebDAV/S3 sync entirely.
Each file is also fully buffered (`file.read_to_end(&mut buf)`, 281). No test covers zip_skills_ssot with links.

**Proposal.** Recurse with (real_dir, logical_rel_prefix): ZIP entry names always come from the logical path under the SSOT. File symlinks whose canonical target is inside root are dereferenced (target content stored under the link's own name); directory symlinks inside root are recursed under the link's name, guarded by a recursion-stack set of canonical dirs (push on enter, pop on leave) instead of the global `visited` set, so cycles (`skill-a/loop -> ..`) terminate and are skipped with a warning; targets outside root keep being skipped with the existing warning (top-level behaviour unchanged). Dangling symlinks (canonicalize error on an entry whose symlink_metadata says symlink) are skipped with log::warn instead of failing the archive. Stream file contents with `std::io::copy(&mut file, writer)`. Keep sorted ordering and the fixed DateTime::default() mtime so output stays deterministic.

**Acceptance criteria.**
- An SSOT containing `skill-a/AGENTS.md` + `skill-a/CLAUDE.md -> AGENTS.md`, a cross-skill file link `skill-a/LICENSE -> ../skill-b/LICENSE` and a dir link `skill-a/shared -> ../skill-b/shared` zips successfully and contains skill-a/AGENTS.md, skill-a/CLAUDE.md, skill-a/LICENSE, skill-b/LICENSE, skill-a/shared/x, skill-b/shared/x
- A cycle (`skill-a/loop -> ..`) terminates and the looping entry is skipped with a warning
- A dangling symlink inside the SSOT is skipped with a warning and zip_skills_ssot succeeds
- Zipping the same SSOT twice yields byte-identical archives
- restore_skills_zip round-trip yields regular files at every logical path

**Test plan.** #[cfg(unix)] tests in archive.rs (#[serial], temporary CC_SWITCH_TEST_HOME saved/restored as in database/backup.rs:787-855, plus update_settings(AppSettings::default())) creating symlinks with std::os::unix::fs::symlink: in-skill file link, cross-skill file link, dir link, cycle `skill-a/loop -> ..`, dangling link; call zip_skills_ssot, read entry names with ZipArchive, zip twice and compare bytes, then restore_skills_zip and assert regular files at all logical paths. Run `cd src-tauri && cargo test --lib webdav_sync::archive`.

**Risks.** skills.zip grows when the same content is reachable via links; the snapshot hash changes once for affected users. Same file as SYN-05 (different functions; shared test module).

**Review notes.** Both verified naming from the canonical target and zip 2.4.2's 'Duplicate filename'. Merged design's common in-skill CLAUDE.md -> AGENTS.md example (makes the failure plausible, not exotic) with evidence's dangling-symlink abort (File::open ENOENT at 279), which is added to proposal/criteria/tests.

#### SYN-07

**Auto-sync: refuse to overwrite a remote snapshot written by another device since the last sync**

- Type: feature · Priority: P1 · Effort: M · Review value 4/5, confidence 3/5 (evidence lens: revise, design lens: revise)
- Batch: B31 (L6_syn_app) · Status: planned
- Files: `src-tauri/src/services/sync_protocol.rs`, `src-tauri/src/services/webdav_sync.rs`, `src-tauri/src/services/s3_sync.rs`, `src-tauri/src/services/auto_sync.rs`, `src-tauri/src/services/webdav_auto_sync.rs`, `src-tauri/src/services/s3_auto_sync.rs`, `src/App.tsx`, `src/i18n/locales/en.json`, `src/i18n/locales/zh.json`, `src/i18n/locales/zh-TW.json`, `src/i18n/locales/ja.json`
- Depends on: SYN-08

**Problem.** Auto-sync uploads blindly: run_auto_sync_upload (webdav_auto_sync.rs:106-136, s3_auto_sync.rs:106-135) calls upload (webdav_sync.rs:64-108, s3_sync.rs:49-91), which PUTs db.sql, skills.zip and manifest.json without looking at the remote. The status fields persisted after every successful sync - last_remote_manifest_hash / last_remote_etag (persist_sync_success, webdav_sync.rs:191-205, s3_sync.rs:168-182; sha256 of the uploaded or downloaded manifest bytes) - are written but never read (grep: only the writers, TS types and zod schema). Auto-sync only ever uploads, so with two devices on auto-sync (the feature's main use case) any config edit on device B that has not downloaded A's latest snapshot silently replaces A's newer data on the remote for every device (last-writer-wins data loss). Manual upload already shows a confirm dialog with remote info (WebdavSyncSection.tsx:545-569); auto-sync has no guard.

**Proposal.** - sync_protocol.rs: `#[derive(Debug, PartialEq, Eq)] pub(crate) enum UploadDecision { Proceed, Diverged }` and pure `pub(crate) fn classify_remote_for_upload(last_known_remote_hash: Option<&str>, remote_manifest: Option<&[u8]>) -> UploadDecision` (remote None -> Proceed; sha256_hex(remote) == last_known -> Proceed; otherwise, including last_known None with a remote present -> Diverged); `pub(crate) const REMOTE_DIVERGED_KEY: &str = "sync.remote_diverged"` and `fn remote_diverged_error(device: &str, created_at: &str) -> AppError` (AppError::localized with zh/en text naming the device and time).
- webdav_sync.rs / s3_sync.rs: `pub(crate) enum UploadMode { Force, IfRemoteUnchanged }`, `upload(db, settings, mode)`. With IfRemoteUnchanged, FIRST (before ensure_remote_directories and build_local_snapshot) fetch the current-layout manifest (webdav: get_bytes(remote_file_url(.., Current, REMOTE_MANIFEST), MAX_MANIFEST_BYTES); s3: get_object(s3_key(.., REMOTE_MANIFEST), MAX_MANIFEST_BYTES)); a missing current-layout manifest counts as absent (legacy layout ignored because upload writes the current layout). Classify against `settings.status.last_remote_manifest_hash`; on Diverged parse the manifest best-effort for deviceName/createdAt and return remote_diverged_error. Factor this into `async fn ensure_remote_unchanged(settings, auth|creds) -> Result<(), AppError>` for testing. Manual upload commands pass Force (behaviour unchanged).
- Auto-sync worker (the shared module from SYN-08): call upload(.., IfRemoteUnchanged). On an AppError::Localized whose key is REMOTE_DIVERGED_KEY: compute `first_occurrence = settings.status.last_error.as_deref() != Some(err.to_string().as_str())` before persisting (the message embeds device + createdAt, so a newer remote upload re-notifies, repeated flushes against the same remote do not, and the state survives restarts); persist the error with source "auto" (keeps the existing auto-error banner in WebdavSyncSection.tsx); emit `{source:"auto", status:"conflict", error, deviceName, firstOccurrence}` instead of status "error".
- App.tsx: extend SyncStatusUpdatedPayload (App.tsx:115-119) with `deviceName?: string; firstOccurrence?: boolean`; in both webdav/s3 handlers, for status "conflict" show `toast.warning(t("settings.webdavSync.autoSyncConflictToast", { device }))` / `t("settings.s3Sync.autoSyncConflictToast", { device })` only when firstOccurrence; add both keys to en/zh/zh-TW/ja (another device uploaded newer data; download or upload manually).

**Acceptance criteria.**
- classify_remote_for_upload: absent -> Proceed; equal hash -> Proceed; different hash -> Diverged; last_known None + remote present -> Diverged
- ensure_remote_unchanged against a local server serving a manifest whose sha256 differs returns the sync.remote_diverged error after exactly one GET (no MKCOL/PUT)
- After a successful manual download or upload (which persist last_remote_manifest_hash), the next auto upload proceeds
- Manual upload/download commands behave exactly as before
- The conflict toast appears once per divergence episode and is translated in 4 locales; repeated flushes against the same remote do not toast again

**Test plan.** sync_protocol.rs unit tests for classify_remote_for_upload. webdav_sync.rs tokio test: single-connection std::net::TcpListener server (pattern of coding_plan.rs:1966-1997 ensure_no_proxy_for_loopback + spawn_once_server) answering `200` with a manifest body; WebDavSyncSettings{base_url: http://127.0.0.1:port/dav, status.last_remote_manifest_hash: Some("other")}; assert ensure_remote_unchanged returns Err with key sync.remote_diverged and the captured request line starts with GET (and is the only request). Same for s3_sync.rs with endpoint `http://127.0.0.1:port` (path-style). Unit test for the first_occurrence rule. Run `cd src-tauri && cargo test --lib sync_protocol && cargo test --lib webdav_sync && cargo test --lib s3_sync && cargo test --lib auto_sync`, `pnpm typecheck && pnpm format:check`.

**Risks.** A device that enabled auto-sync without ever syncing manually now reports a conflict until the user syncs once (intended). One extra small GET per auto upload. Depends on SYN-08 (otherwise apply the worker change to both webdav_auto_sync.rs and s3_auto_sync.rs). Edits `upload` in webdav_sync.rs/s3_sync.rs like SYN-09 and SYN-20. App.tsx conflicts with cross-area FEA-15, which moves these listeners into src/hooks/useAppEventBridges.ts - whichever lands second edits the listener where it lives.

**Review notes.** Both verified the write-only status hashes and the hash semantics. Both moved the check before MKCOL/snapshot. Conflict on first-occurrence detection: evidence wanted an in-memory last-conflict hash, design compared the persisted last_error. Chose design's rule: AppError::Localized displays a deterministic '{zh} ({en})' string embedding device+createdAt (error.rs:49), so equality is exact, needs no new state and survives restarts. Kept evidence's deviceName in the payload/toast and legacy-layout note.

#### SYN-08

**Merge the duplicated WebDAV/S3 auto-sync workers into one generic module and share a single sync lock**

- Type: refactor · Priority: P3 · Effort: M · Review value 2/5, confidence 4/5 (evidence lens: accept, design lens: revise)
- Batch: B31 (L6_syn_app) · Status: planned
- Files: `src-tauri/src/services/auto_sync.rs`, `src-tauri/src/services/webdav_auto_sync.rs`, `src-tauri/src/services/s3_auto_sync.rs`, `src-tauri/src/services/sync_protocol.rs`, `src-tauri/src/services/webdav_sync.rs`, `src-tauri/src/services/s3_sync.rs`, `src-tauri/src/services/mod.rs`, `src-tauri/src/commands/webdav_sync.rs`, `src-tauri/src/commands/s3_sync.rs`

**Problem.** webdav_auto_sync.rs (274 lines) and s3_auto_sync.rs (270 lines) are line-for-line copies (a normalized diff differs only in the import alias and the formatting of the upload call): AutoSyncSuppressionGuard, should_trigger_for_table, enqueue_change_signal, auto_sync_wait_duration, should_run_auto_sync, persist_auto_sync_error, emit_auto_sync_status_updated, run_worker_loop and their tests, differing only in the settings getter/updater, upload fn, event name and log tag. Every auto-sync change (e.g. SYN-07) has to be made twice. Each transport also has its own lock (`pub fn sync_mutex()` in webdav_sync.rs:32 and s3_sync.rs:26) although both restore paths rename the same SSOT (restore_skills_zip, archive.rs:143-160). The UI enforces WebDAV/S3 mutual exclusion (WebdavSyncSection.tsx:865-915 disables the other type), so concurrent WebDAV+S3 operations are only reachable via hand-edited settings - the shared lock is cheap defense; maintainability is the main motivation.

**Proposal.** Create services/auto_sync.rs with the shared pure helpers (should_trigger_for_table, enqueue_change_signal, auto_sync_wait_duration), `pub(crate) struct AutoSyncChannel { tx: OnceLock<Sender<String>>, suppress: AtomicUsize }` with const fn new(), a suppression-guard type parameterized by `&'static AutoSyncChannel`, and a generic `async fn run_worker_loop<F, Fut>(rx: Receiver<String>, tag: &'static str, flush: F) where F: Fn() -> Fut, Fut: Future<Output = Result<(), AppError>>`. Keep webdav_auto_sync.rs / s3_auto_sync.rs as thin modules owning their `static CHANNEL: AutoSyncChannel` and transport-specific run_auto_sync_upload, re-exporting the same public API used by database/mod.rs:87-88, lib.rs:957-961 and commands (notify_db_changed, start_worker, AutoSyncSuppressionGuard::new()). Move sync_mutex()/run_with_sync_lock into sync_protocol.rs and make webdav_sync::sync_mutex / s3_sync::sync_mutex delegate to it (existing command tests keep compiling). Move the duplicated tests into auto_sync.rs once.

**Acceptance criteria.**
- webdav_sync::sync_mutex() and s3_sync::sync_mutex() return the same pointer (new test sync_lock_is_shared_across_transports)
- No duplicated helper bodies remain between webdav_auto_sync.rs and s3_auto_sync.rs; net reduction of at least ~150 lines
- Call sites in database/mod.rs, lib.rs, commands/webdav_sync.rs and commands/s3_sync.rs are unchanged
- All existing auto-sync and sync command tests pass (moved, not deleted)

**Test plan.** Move the existing tests into auto_sync.rs; add sync_lock_is_shared_across_transports. Keep every test that locks or try_locks the now-shared mutex (commands/webdav_sync.rs and commands/s3_sync.rs lock tests) under #[serial] so WebDAV and S3 tests cannot contend. Run `cd src-tauri && cargo test --lib auto_sync && cargo test --lib commands::webdav_sync && cargo test --lib commands::s3_sync && cargo clippy --lib -- -D warnings`.

**Risks.** A long WebDAV transfer would delay an S3 operation (only reachable when both are enabled, which the UI prevents). Must land before SYN-07/SYN-09 to avoid editing both copies. Cross-area SVP-09 also edits commands/webdav_sync.rs and commands/s3_sync.rs (different functions).

**Review notes.** Confirmed by normalized diff that the two worker modules are identical apart from naming. Design lens corrected the motivation: the cross-transport race is largely unreachable because the UI enforces mutual exclusion (verified WebdavSyncSection.tsx:865-915), so P3/value 2 maintainability refactor that makes SYN-07 a single change. Added evidence's #[serial] note for the shared lock.

#### SYN-10

**WebDAV: only reuse the stored password when the server origin and username are unchanged**

- Type: security · Priority: P2 · Effort: S · Review value 3/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B31 (L6_syn_app) · Status: planned
- Files: `src-tauri/src/commands/webdav_sync.rs`

**Problem.** The UI never receives stored secrets (get_settings_for_frontend, settings.rs:735-745 clears them) and sends an empty password while the field is untouched (WebdavSyncSection.tsx:463 `password: passwordTouched ? form.password : ""`, 480 `webdavTestConnection(settings, !passwordTouched)`, 507 save with passwordTouched; the post-save auto-test at 532 always passes preserve=true). The backend then substitutes the stored password regardless of what else changed: `if preserve_empty_password && incoming.password.is_empty() { incoming.password = existing_settings.password; }` (resolve_password_for_request, commands/webdav_sync.rs:46-56). Editing only the server URL (or username) and pressing Test connection or Save therefore sends the old server's password in an HTTP Basic auth header (reversible base64) to the new - possibly mistyped or untrusted - host.
(The S3 counterpart resolve_secret_for_request, commands/s3_sync.rs:41-51, is out of scope: SigV4 never transmits the secret, only an HMAC bound to the signed host.)

**Proposal.** - Add `fn same_webdav_identity(new: &WebDavSyncSettings, old: &WebDavSyncSettings) -> bool`: parse both base URLs with crate::services::webdav::parse_base_url and compare scheme, lowercase host and `port_or_known_default()`, plus trimmed username; any parse failure -> false. Path-only changes (URL path, remote root, profile) on the same origin keep reusing.
- Change resolve_password_for_request to return `Result<WebDavSyncSettings, AppError>`: reuse the stored password only when preserve flag && incoming empty && same identity. If identity differs, incoming is empty, preserve flag is set and the stored password is non-empty, return `AppError::localized("webdav.password.required_for_new_server", "服务器地址或用户名已更改，请重新输入密码", "Server address or username changed; please re-enter the password.")` (backend-localized; no locale files needed). If there is no stored password, nothing is reused and no error is raised. webdav_test_connection and webdav_sync_save_settings propagate it with `.map_err(|e| e.to_string())` before any request is sent.

**Acceptance criteria.**
- Same origin, different path/remote_root/profile, same username -> stored password reused
- Different scheme, host, port or username -> not reused; test and save return the webdav.password.required_for_new_server error and no request is sent
- An explicit password (passwordTouched / preserve=false) is always used as-is, including an explicitly empty one (resolve_password_for_request_allows_explicit_empty_password still passes)
- No stored password + changed server -> no error (nothing to reuse)
- Existing test resolve_password_for_request_preserves_existing_when_requested is updated so `existing` shares base_url and username with the incoming settings (today it uses WebDavSyncSettings::default() with an empty URL/username and would otherwise fail)

**Test plan.** In commands/webdav_sync.rs tests (around 233-260): update resolve_password_for_request_preserves_existing_when_requested as above; add cases: path-only change reuses; host/port/scheme/username change errors; unparsable URL does not reuse; preserve=false keeps empty; no stored password -> Ok. Run `cd src-tauri && cargo test --lib commands::webdav_sync`.

**Risks.** Users moving to a new WebDAV host or username must retype the password (intended); http->https upgrades on the same host also require re-entry (conservative). The frontend already surfaces command errors as toasts. File also edited by SYN-08/SYN-09 (different functions).

**Review notes.** Both lenses verified the reuse path end to end and both narrowed to WebDAV (S3 secret never leaves the machine) and corrected the 'existing tests pass unchanged' criterion. Took design's Result-returning resolver and no-stored-password edge case; evidence's error-is-backend-localized note (no locale files).

#### SYN-18

**Run blocking skill commands off the UI thread (with a skill-filesystem lock)**

- Type: perf · Priority: P2 · Effort: S · Review value 3/5, confidence 4/5 (evidence lens: accept, design lens: revise)
- Batch: B33 (L6_syn_app) · Status: planned
- Files: `src-tauri/src/commands/skill.rs`

**Problem.** In Tauri 2, commands declared without `async` run on the main (UI) thread. Several skill commands do heavy filesystem work there: install_skills_from_zip (commands/skill.rs:327 -> install_from_zip: unzip + recursive copy + SHA-256 of every file), uninstall_skill_unified (69 -> full backup copy + recursive delete), restore_skill_backup (77), import_skills_from_apps (110 -> recursive copies + hashing), scan_unmanaged_skills (102 -> scans all app dirs, ~/.agents and the SSOT, parsing every SKILL.md), toggle_skill_app (89 -> full copy in Copy sync mode). migrate_skill_storage (162-166) is async but calls the synchronous SkillService::migrate_storage inline on a tokio worker. Large ZIPs or many skills freeze the window. The codebase already uses spawn_blocking for comparable commands (commands/import_export.rs:20-65).

**Proposal.** Make install_skills_from_zip, uninstall_skill_unified, restore_skill_backup, import_skills_from_apps, scan_unmanaged_skills and toggle_skill_app `async`; clone `app_state.db` (Arc<Database>) and run the service call inside `tauri::async_runtime::spawn_blocking`, mapping JoinError to String. Do the same for migrate_skill_storage. Because the main thread used to serialize these implicitly, add `static SKILL_FS_LOCK: tokio::sync::Mutex<()>` (via OnceLock, or `const_new` if available in the pinned tokio) and acquire it with `.lock().await` BEFORE spawn_blocking in each of these seven commands (async wait, no thread blocked, no poisoning). Do not take it in the network-bound install_skill_unified / update_skill / check_skill_updates (would block toggles for up to 60 s). Command names, argument names and return types unchanged.

**Acceptance criteria.**
- The seven listed commands are async and wrap the service call in spawn_blocking while holding SKILL_FS_LOCK
- No TypeScript changes required (invoke is already promise-based); `pnpm typecheck` passes
- cargo check/clippy pass; tests/skill_sync.rs passes unchanged

**Test plan.** Unit test in commands/skill.rs that SKILL_FS_LOCK serializes two spawned tasks (pattern of webdav_sync_mutex_serializes_concurrent_access in commands/webdav_sync.rs). Run `cd src-tauri && cargo test --test skill_sync && cargo test --lib commands::skill && cargo clippy --lib -- -D warnings`, `pnpm typecheck`.

**Risks.** Async commands borrowing State<'_> must return Result (they do). Concurrency with the already-async install/update paths is unchanged from today. Only commands/skill.rs changes, so no overlap with the service-layer skill tickets (SYN-03 changes MigrationResult, which this wrapper passes through untouched).

**Review notes.** Both verified the sync commands and the inline migrate_storage call. Took design's tokio Mutex awaited before spawn_blocking (a std Mutex would block the main thread for toggle and needs poison handling), added toggle_skill_app and excluded network-bound commands from the lock.

#### SYN-19

**Show localized messages for structured skill errors in ZIP install / update toasts**

- Type: fix · Priority: P2 · Effort: S · Review value 3/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B33 (L6_syn_app) · Status: planned
- Files: `src/lib/errors/skillErrorParser.ts`, `src/components/skills/UnifiedSkillsPanel.tsx`, `src/i18n/locales/en.json`, `src/i18n/locales/zh.json`, `src/i18n/locales/zh-TW.json`, `src/i18n/locales/ja.json`, `tests/lib/skillErrorParser.test.ts`

**Problem.** Backend skill errors are JSON strings produced by format_skill_error (error.rs:124-146), e.g. {"code":"NO_SKILLS_IN_ZIP","context":{},"suggestion":"checkZipContent"}. Only the discovery install path parses them (SkillsPage.tsx:262-272 via formatSkillError). UnifiedSkillsPanel shows the raw JSON: ZIP install `toast.error(t("skills.installFailed"), { description: String(error) })` (227-229), check updates (243-245), single update (254-256) and update-all (267-270), so users literally see JSON for NO_SKILLS_IN_ZIP / EMPTY_ARCHIVE / DOWNLOAD_TIMEOUT / SKILL_DIR_NOT_FOUND. In addition INVALID_SKILL_DIRECTORY, emitted by skill.rs at 578, 589, 694 and 2598, is missing from getErrorI18nKey (skillErrorParser.ts:31-43) and renders as 'Unknown error' even on the SkillsPage path. It carries different context keys: `directory` for repo installs (578, 589, 694) but `zip` (the ZIP path, when no usable install name can be derived) for ZIP installs (2596-2600).

**Proposal.** - skillErrorParser.ts: export `getErrorI18nKey(code: string, context?: Record<string, string>)`; add INVALID_SKILL_DIRECTORY, returning `skills.error.invalidSkillInZip` when `context?.zip` is set and `context.directory` is not, else `skills.error.invalidSkillDirectory`. formatSkillError passes the parsed context.
- Add `skills.error.invalidSkillDirectory` ("Invalid skill directory: {{directory}}") and `skills.error.invalidSkillInZip` ("Could not derive a valid skill directory name from the ZIP: {{zip}}") to en/zh/zh-TW/ja. No backend change.
- UnifiedSkillsPanel.tsx: route the catch blocks of handleInstallFromZip (title skills.installFailed), handleCheckUpdates (common.error), handleUpdateSkill and handleUpdateAll (skills.updateFailed; keep the `${update.name}: ` prefix on the description) through `formatSkillError(error instanceof Error ? error.message : String(error), t, title)` as SkillsPage.tsx does. Non-JSON errors keep passing through unchanged (formatSkillError already does this).

**Acceptance criteria.**
- Every code passed to format_skill_error in src-tauri/src/services/skill.rs and src-tauri/src/commands/skill.rs (today: DOWNLOAD_FAILED, DOWNLOAD_TIMEOUT, EMPTY_ARCHIVE, INVALID_SKILL_DIRECTORY, NO_SKILLS_IN_ZIP, SKILL_DIRECTORY_CONFLICT, SKILL_DIR_NOT_FOUND, SKILL_NOT_FOUND) maps to a key other than skills.error.unknownError, enforced by a source-grepping test
- INVALID_SKILL_DIRECTORY renders the directory for repo installs and the ZIP path for ZIP installs (no empty/unfilled placeholder)
- ZIP install / check updates / update / update-all failures show translated title + description, never raw JSON
- Non-JSON error strings pass through unchanged
- New keys present in en/zh/zh-TW/ja

**Test plan.** New tests/lib/skillErrorParser.test.ts (vitest): stub t = (k, ctx) => `${k}|${JSON.stringify(ctx ?? {})}`; assert key selection, context interpolation and suggestion append for structured errors, both INVALID_SKILL_DIRECTORY context shapes, raw passthrough for non-JSON; drift guard reading src-tauri/src/services/skill.rs and src-tauri/src/commands/skill.rs with node:fs, extracting codes via /format_skill_error\(\s*"([A-Z_]+)"/g and asserting getErrorI18nKey(code) !== "skills.error.unknownError". Run `pnpm test:unit && pnpm typecheck && pnpm format:check`.

**Risks.** None significant. SYN-01 adds two codes to the same mapping later (the drift guard forces it). Cross-area FEA-20 edits UnifiedSkillsPanel.tsx for accessibility (different JSX regions).

**Review notes.** Both verified the raw String(error) toasts and the missing INVALID_SKILL_DIRECTORY mapping, and both caught the `zip` vs `directory` context mismatch. Chose evidence's frontend-only two-key fix over design's backend key rename: the message stays accurate for the ZIP case and the ticket no longer touches skill.rs (already edited by SYN-01/02). Kept design's check-updates handler and the drift-guard test (verified the regex finds all 17 call sites / 8 codes).

### FEP — Frontend: provider management

#### FEP-01

**Persist preset partner metadata (isPartner / partnerPromotionKey) for every new provider, not only when custom endpoints were added**

- Type: fix · Priority: P1 · Effort: S · Review value 3/5, confidence 5/5 (evidence lens: accept, design lens: accept)
- Batch: B35 (L7_fe) · Status: planned
- Files: `src/components/providers/forms/ProviderForm.tsx`, `src/components/providers/forms/helpers/providerMeta.ts (new)`, `tests/components/providerMeta.test.ts (new)`

**Problem.** In ProviderForm.performSubmit the only code that copies the preset's partner flags into meta is nested inside `if (!isEditMode && draftCustomEndpoints.length > 0) { ... if (activePreset?.isPartner) {...isPartner: true} if (activePreset?.partnerPromotionKey) {...} }` (src/components/providers/forms/ProviderForm.tsx:1411-1451). `draftCustomEndpoints` only holds endpoints the user manually added in the speed-test panel (EndpointSpeedTest.tsx:199-216 forwards only `isCustom` entries), so the common path 'pick preset, paste key, save' never persists isPartner/partnerPromotionKey into meta. The top-level `payload.isPartner` set at ProviderForm.tsx:1396-1398 is dropped: AddProviderDialog.handleSubmit (AddProviderDialog.tsx:120-132) only copies name/notes/websiteUrl/settingsConfig/icon/iconColor/category/meta. Consequences: (a) backend Gemini auth detection reads `meta.partner_promotion_key` first (src-tauri/src/services/provider/gemini_auth.rs:38-50; preset `partnerPromotionKey: "google-official"` at src/config/geminiProviderPresets.ts:45) and otherwise falls back to name matching (`name == "google" || starts_with("google ")`), so a 'Google Official' provider the user renamed is treated as a generic API-key provider; (b) the partner star in ProviderCard.tsx:455-465 (`provider.category === "third_party" && provider.meta?.isPartner`) never shows for these providers. GrokBuildProviderForm.tsx:355-368 always persists both flags, so behaviour is inconsistent between forms. In the same block `hadEndpoints`/`needsClearEndpoints` (ProviderForm.tsx:1424-1429) are dead: add mode means initialData is undefined (`isEditMode = Boolean(initialData)`, line 272) and the block is already guarded by `draftCustomEndpoints.length > 0`.

**Proposal.** 1) New file src/components/providers/forms/helpers/providerMeta.ts exporting `applyPresetPartnerMeta(meta: ProviderMeta | undefined, preset: { isPartner?: boolean; partnerPromotionKey?: string } | null | undefined): ProviderMeta | undefined` - returns meta unchanged when preset has neither flag, otherwise `{...(meta ?? {}), isPartner: true}` / `partnerPromotionKey` as applicable (never writes `isPartner: false`). 2) In performSubmit: keep the custom-endpoint block but reduce it to `payload.meta = mergeProviderMeta(initialData?.meta, customEndpointsToSave)` (delete hadEndpoints/needsClearEndpoints and the partner code inside it). 3) After that block add `if (!isEditMode) { payload.meta = applyPresetPartnerMeta(payload.meta, activePreset); }` so the result flows into `baseMeta` (line 1453) unchanged. Edit mode is untouched (existing meta preserved via baseMeta). No backend change; no migration (existing providers keep their meta).

**Acceptance criteria.**
- applyPresetPartnerMeta(undefined, {isPartner: true, partnerPromotionKey: 'x'}) returns {isPartner: true, partnerPromotionKey: 'x'}; with a preset lacking both flags it returns the input meta by reference
- Creating a provider from a partner preset WITHOUT custom endpoints yields onSubmit payload.meta containing isPartner: true and the preset's partnerPromotionKey (e.g. Gemini 'Google Official' -> partnerPromotionKey 'google-official')
- Creating from a non-partner preset or the custom template adds neither key
- Edit mode never adds or removes partner keys
- Custom endpoints added in the speed-test panel are still saved in meta.custom_endpoints; hadEndpoints/needsClearEndpoints no longer exist
- pnpm typecheck and pnpm test:unit pass

**Test plan.** New tests/components/providerMeta.test.ts: table tests for applyPresetPartnerMeta (partner+promo, promo-only, isPartner-only, null preset, existing meta keys preserved incl. custom_endpoints). If FEP-12 has landed, add a case to tests/components/ProviderForm.submit.test.tsx: appId='gemini', select the 'Google Official' preset, submit, assert payload.meta.partnerPromotionKey === 'google-official'. Run pnpm test:unit && pnpm typecheck.

**Risks.** Low. Only newly created providers are affected; existing rows keep their meta. The partner star starts appearing for new third_party partner-preset providers (intended; matches GrokBuildProviderForm). FEP-11 later extends the same helpers/providerMeta.ts file. ProviderForm.tsx is edited by FEP-01, 02, 04, 06, 08, 10, 11, 13 - implement serially in the order FEP-12 -> 01 -> 02 -> 04 -> 06 -> 08 -> 10 -> 13 -> 11 (different blocks, but adjacent edits conflict in parallel worktrees).

**Review notes.** Both lenses verified (ProviderForm.tsx:1396-1451, AddProviderDialog drops top-level isPartner, EndpointSpeedTest only forwards custom URLs, gemini_auth.rs reads meta.partner_promotion_key first). Took the design lens's tightened helper signature (no edit-mode param; caller guards) and criteria.

#### FEP-02

**Block Codex/Gemini saves when auth/config editors contain invalid JSON instead of silently saving the stale initial settingsConfig**

- Type: fix · Priority: P1 · Effort: M · Review value 4/5, confidence 4/5 (evidence lens: revise, design lens: accept)
- Batch: B36 (L7_fe) · Status: planned
- Files: `src/components/providers/forms/ProviderForm.tsx`, `src/components/providers/forms/helpers/buildAppSettingsConfig.ts (new)`, `src/i18n/locales/en.json`, `src/i18n/locales/zh.json`, `src/i18n/locales/zh-TW.json`, `src/i18n/locales/ja.json`, `tests/components/buildAppSettingsConfig.test.ts (new)`

**Problem.** Codex submit: `try { const authJson = JSON.parse(codexAuth); ... settingsConfig = JSON.stringify(configObj); } catch (err) { settingsConfig = values.settingsConfig.trim(); }` (src/components/providers/forms/ProviderForm.tsx:1284-1324); Gemini is the same: `const configObj = geminiConfig.trim() ? JSON.parse(geminiConfig) : {}; ... } catch (err) { settingsConfig = values.settingsConfig.trim(); }` (1325-1336). The Codex/Gemini editors keep their own state (useCodexConfigState / useGeminiConfigState) and never write the full config back to the RHF `settingsConfig` field, which is only set from defaultValues (CODEX_DEFAULT_CONFIG / GEMINI_DEFAULT_CONFIG in add mode, lines 378-399) and on preset change (form.reset at 1721-1727; Gemini key/baseUrl/model are mirrored by updateGeminiEnvField 777-792 but other env lines and config are not). So when the Codex auth editor holds invalid JSON - or is emptied, since `JSON.parse("")` throws while validateCodexAuth treats empty as valid (useCodexConfigState.ts:171-182) - or the Gemini config editor holds invalid JSON, the user's TOML/env/config edits are silently discarded and the ORIGINAL (edit mode) or DEFAULT TEMPLATE (add mode) settingsConfig is saved with a success toast. handleSubmit (998-1257) never consults codexAuthError / geminiConfigError although the editors display them.

**Proposal.** 1) New pure module src/components/providers/forms/helpers/buildAppSettingsConfig.ts: `type BuildResult = { ok: true; value: string } | { ok: false; errorKey: 'providerForm.codexAuthInvalid' | 'providerForm.geminiConfigInvalid' }`; `buildCodexSettingsConfig({ auth, config, catalogModels, category }: { auth: string; config: string; catalogModels: CodexCatalogModel[]; category?: ProviderCategory }): BuildResult` - moves the existing body verbatim (setCodexWireApi 'responses' for non-official, normalizeCodexCatalogModelsForSave, setCodexModelNameInConfig fallback when no model, modelCatalog only when non-empty). Empty/whitespace auth -> `{}`; auth that does not parse or is not a plain object (null/array/primitive) -> error. `buildGeminiSettingsConfig({ env, config, envStringToObj }): BuildResult` - empty config -> `{}`; invalid JSON or non-object -> error. normalizeCodexCatalogModelsForSave stays exported from ProviderForm (re-export if moved) because tests/components/ProviderForm.codexCatalog.test.ts imports it. 2) In handleSubmit, right after the overrides check and BEFORE soft-issue collection, call the builder for appId codex/gemini; on `ok: false` -> `toast.error(t(errorKey))` and return (hard reject, onSubmit not called, confirm dialog not shown). 3) performSubmit uses `result.value`; delete both catch fallbacks to values.settingsConfig. 4) Add providerForm.codexAuthInvalid and providerForm.geminiConfigInvalid to en/zh/zh-TW/ja. Scope notes: useCodexConfigState.ts is not changed (validateCodexAuth already treats empty input as valid; localising its inline messages is FEP-08). TOML syntax validation of config.toml is out of scope - only Codex auth JSON and Gemini config JSON block the save. FEP-11 must reuse these builders and not re-extract settingsConfig logic.

**Acceptance criteria.**
- Submitting a Codex provider whose auth editor contains '{bad' does not call onSubmit and shows toast.error('providerForm.codexAuthInvalid')
- Submitting a Codex provider with an empty auth editor saves auth {} together with the edited TOML (not the stale/default settingsConfig)
- Codex auth '[1]' or 'null' is rejected the same way
- Submitting a Gemini provider with invalid or non-object config JSON does not call onSubmit
- For valid input, buildCodexSettingsConfig/buildGeminiSettingsConfig output is byte-identical to the previous inline implementation (fixtures: official codex untouched, non-official forced wire_api=responses, catalog -> modelCatalog + model fallback)
- Neither performSubmit nor handleSubmit falls back to values.settingsConfig for codex/gemini
- New keys exist in en, zh, zh-TW and ja; pnpm typecheck, pnpm test:unit, pnpm format:check pass

**Test plan.** New tests/components/buildAppSettingsConfig.test.ts: codex valid non-official (assert parsed TOML wire_api == 'responses'), official untouched, catalog -> modelCatalog + model fallback, catalog empty -> no modelCatalog key, empty auth -> auth {}, '{bad' -> errorKey, '[]' -> errorKey; gemini env+config combine, empty config -> {}, invalid JSON -> errorKey, '[1]' -> errorKey. Existing tests/components/ProviderForm.codexCatalog.test.ts must still pass. Optional RTL case in the FEP-12 harness. Run pnpm test:unit && pnpm typecheck && pnpm format:check.

**Risks.** Users who previously 'saved' with a broken editor are now blocked (intended - their edits were silently lost before). Codex auth that parses to a non-object ('[1]', 'null') was previously saved and is now rejected, matching the inline validateCodexAuth error. Keep the transformation byte-identical for valid input to avoid TOML churn. ProviderForm.tsx is edited by FEP-01, 02, 04, 06, 08, 10, 11, 13 - implement serially in the order FEP-12 -> 01 -> 02 -> 04 -> 06 -> 08 -> 10 -> 13 -> 11 (different blocks, but adjacent edits conflict in parallel worktrees). Locale JSON files are also edited by FEP-02, FEP-07, FEP-08 and FEP-17 - append keys inside their existing namespace objects to keep merges trivial.

**Review notes.** Both lenses verified the catch fallbacks to the stale/default values.settingsConfig (ProviderForm.tsx:1284-1336) and that handleSubmit ignores codexAuthError/geminiConfigError. Merged design's typed builder spec and test matrix with the evidence lens's file correction (useCodexConfigState.ts removed) and scope notes (no TOML validation, FEP-11 reuses builders).

#### FEP-03

**Apply Hermes provider-key renames in EditProviderDialog (currently silently dropped)**

- Type: fix · Priority: P1 · Effort: S · Review value 3/5, confidence 5/5 (evidence lens: accept, design lens: accept)
- Batch: B37 (L7_fe) · Status: planned
- Files: `src/components/providers/EditProviderDialog.tsx`, `tests/components/EditProviderDialog.test.tsx`

**Problem.** ProviderForm renders an editable provider-key field for Hermes (ProviderForm.tsx:2020-2084; disabled only when the key is locked because it is already in Hermes' live config, `isProviderKeyLocked` 971-991), validates it (1115-1139) and submits `payload.providerKey = hermesForm.hermesProviderKey` (1383-1384). EditProviderDialog only honours the key for two of the three additive apps: `const nextProviderId = (appId === "opencode" || appId === "openclaw") && values.providerKey?.trim() ? values.providerKey.trim() : provider.id;` (src/components/providers/EditProviderDialog.tsx:191-195). The backend supports renames for every additive app: `AppType::is_additive_mode()` includes Hermes (src-tauri/src/app_config.rs:404-408) and `ProviderService::update` handles `original_id != provider.id` for additive apps (src-tauri/src/services/provider/mod.rs:2138-2224); originalId is already forwarded (EditProviderDialog.tsx:212-215 -> useProviderActions.ts:139-140 -> mutations.ts:150-155). Result: a Hermes user edits an unlocked key, clicks save, sees a success toast and the key is unchanged.

**Proposal.** In EditProviderDialog.tsx add a module-level `const PROVIDER_KEY_APPS = new Set<AppId>(["opencode", "openclaw", "hermes"]);` and compute `nextProviderId = PROVIDER_KEY_APPS.has(appId) && values.providerKey?.trim() ? values.providerKey.trim() : provider.id`. Keep sending `originalId: provider.id` (already done). No other change; OMO providers are unaffected because ProviderForm does not set providerKey for OMO in edit mode (ProviderForm.tsx:1373-1378).

**Acceptance criteria.**
- Editing a Hermes provider and submitting providerKey 'new-key' calls onSubmit with provider.id === 'new-key' and originalId === the old id
- Submitting the unchanged key keeps provider.id
- Claude/Codex/Gemini edits never change id even if values.providerKey is present
- Existing EditProviderDialog tests still pass

**Test plan.** Extend tests/components/EditProviderDialog.test.tsx. The existing ProviderForm mock (lines ~41-80) submits a fixed set of fields and does not forward providerKey, so add a hoisted `const formSubmitExtras = vi.hoisted(() => ({ value: {} as Record<string, unknown> }))`, spread `...formSubmitExtras.value` into the mocked form's onSubmit values and reset it in beforeEach. Cases: (1) appId='hermes', apiMocks.getCurrent resolves '', formSubmitExtras.value = { providerKey: 'new-key' }, click save -> handleSubmit.mock.calls[0][0] has provider.id === 'new-key' and originalId === old id; (2) appId='openclaw' with providerKey (regression, still renamed); (3) appId='claude' with providerKey 'x' -> provider.id unchanged. Run pnpm test:unit.

**Risks.** Low; mirrors the existing opencode/openclaw path the backend already supports for Hermes. Backend still rejects renames of keys already in live config. Same file as FEP-05 (different function) - trivial merge.

**Review notes.** Both lenses verified EditProviderDialog.tsx:191-195 hard-codes opencode|openclaw while the backend renames all additive apps incl. Hermes (app_config.rs:404-408, ProviderService::update). Merged design's PROVIDER_KEY_APPS proposal with the evidence lens's extra openclaw regression case. Value 3: silent no-op, but Hermes key renames are niche.

#### FEP-04

**Subscribe ProviderForm to settingsConfig with useWatch so field hooks stop overwriting JSON-editor edits with a stale snapshot**

- Type: fix · Priority: P1 · Effort: M · Review value 4/5, confidence 4/5 (evidence lens: accept, design lens: revise)
- Batch: B36 (L7_fe) · Status: planned
- Files: `src/components/providers/forms/ProviderForm.tsx`, `src/components/providers/forms/hooks/useApiKeyState.ts`, `src/components/providers/forms/hooks/useBaseUrlState.ts`, `src/components/providers/forms/hooks/useModelState.ts`, `src/components/providers/forms/hooks/useCommonConfigSnippet.ts`, `src/components/providers/forms/CommonConfigEditor.tsx`, `tests/components/ProviderForm.settingsSync.test.tsx (new)`, `tests/hooks/useApiKeyState.test.tsx`

**Problem.** ProviderForm passes render-time snapshots of settingsConfig to the Claude field hooks: `useApiKeyState({ initialConfig: form.getValues("settingsConfig") })` (ProviderForm.tsx:449), `useBaseUrlState({ settingsConfig: form.getValues(...) })` (460), `useModelState({ settingsConfig: form.getValues(...) })` (479), plus useTemplateValues (716) and useCommonConfigSnippet (729). The JSON editors write with `form.setValue("settingsConfig", ...)` (2407, 2432, 2467; handleSettingsConfigChange 410-415). In react-hook-form 7.65 setValue only re-renders the root when the field is watched (node_modules/react-hook-form/dist/index.esm.mjs:1703 `isWatched(name, _names) && _subjects.state.next(...)`; the following `{name, values}` emission does not pass shouldRenderFormState for the root), and ProviderForm only watches websiteUrl/name (1582-1649, 2342). CommonConfigEditor.tsx:55-57 even documents it: 'parent uses form.getValues which doesn't trigger re-renders'. Therefore after a JSON edit the root does not re-render and the next change through any hook handler starts from the pre-edit snapshot and writes it back, silently reverting the JSON edit: API key `setApiKeyInConfig(initialConfig || "{}", ...)` (useApiKeyState.ts:57-67), base URL `JSON.parse(settingsConfig || "{}")` (useBaseUrlState.ts:88-112), model fields (useModelState.ts:147-149 latestConfigRef only refreshed on render), and the common-config toggle `updateCommonConfigSnippet(settingsConfig, ...)` (useCommonConfigSnippet.ts:204-227). Also the structured inputs never reflect values edited in the JSON (e.g. a token pasted into env).

**Proposal.** 1) ProviderForm: `import { useWatch } from "react-hook-form"`; `const watchedSettingsConfig = useWatch({ control: form.control, name: "settingsConfig" }) ?? "";` and pass it instead of form.getValues("settingsConfig") to useApiKeyState (initialConfig), useBaseUrlState, useModelState, useTemplateValues and useCommonConfigSnippet, and as the `value` of the three editors (2406, 2431, 2466). 2) Make the mutating handlers independent of render timing: add an optional `getSettingsConfig?: () => string` param to useApiKeyState, useBaseUrlState (Claude/Gemini handlers) and useModelState, used inside handlers as `getSettingsConfig?.() ?? <prop>`; pass `() => form.getValues("settingsConfig")` from ProviderForm (pattern already used by useOpenclawFormState.ts:105-118). Same for useCommonConfigSnippet.handleCommonConfigToggle. 3) Keep CommonConfigEditor's local mirror (it keeps the checkbox toggles in sync) but update its comment. 4) Verify the existing sync effects stay idempotent (useApiKeyState effect compares extracted vs current; useBaseUrlState uses isUpdatingRef; useModelState uses lastConfigRef) - no new effects needed. If useWatch-driven re-renders cause CodeMirror cursor churn, the getter in step 2 alone already fixes the data loss (handlers read form.getValues at call time); keep step 1 only as far as it is needed for the structured inputs to reflect JSON edits.

**Acceptance criteria.**
- Claude form: edit the JSON to add env.FOO='bar', then type in the API key input, submit -> payload settingsConfig contains env.FOO and the new ANTHROPIC_AUTH_TOKEN
- Same for base URL input and a model input after a JSON edit
- Same for toggling the common-config checkbox after a JSON edit (JSON edit preserved)
- Editing ANTHROPIC_AUTH_TOKEN directly in the JSON updates the API key input value
- No render loop: typing one character in the API key input causes a bounded number of ProviderForm renders (no 'Maximum update depth' warning)
- Existing tests (tests/hooks/useApiKeyState.test.tsx, useModelState.test.tsx, CommonConfigEditor.test.tsx) pass; pnpm typecheck passes

**Test plan.** New tests/components/ProviderForm.settingsSync.test.tsx (self-contained; reuse tests/components/helpers/renderProviderForm.tsx if FEP-12 landed first): wrap ProviderForm appId='claude' in QueryClientProvider(createTestQueryClient()), vi.mock('@/components/JsonEditor') as a textarea (as tests/components/GrokBuildProviderForm.test.tsx:7-21). fireEvent.change the textarea to JSON containing env.FOO='bar' and ANTHROPIC_BASE_URL, then fireEvent.change the API key input, click submit, parse onSubmit.mock.calls[0][0].settingsConfig and assert env.FOO==='bar' and env.ANTHROPIC_AUTH_TOKEN===typed key. Repeat for base URL. Add hook-level tests to tests/hooks/useApiKeyState.test.tsx: with a stale initialConfig prop but a getSettingsConfig getter returning newer JSON, handleApiKeyChange writes onto the getter's JSON. Run pnpm test:unit && pnpm typecheck.

**Risks.** The root form re-renders on every JSON keystroke (it already does on every structured-field keystroke). Sync effects must stay idempotent to avoid cursor jumps in CodeMirror. useCommonConfigSnippet.ts is also edited by FEP-08 (validateJsonConfig translation args, different lines). ProviderForm.tsx is edited by FEP-01, 02, 04, 06, 08, 10, 11, 13 - implement serially in the order FEP-12 -> 01 -> 02 -> 04 -> 06 -> 08 -> 10 -> 13 -> 11 (different blocks, but adjacent edits conflict in parallel worktrees).

**Review notes.** Both lenses verified RHF 7.65 setValue only re-renders the root for watched fields and that ProviderForm never watches settingsConfig, so hook handlers write back stale snapshots. Took design's version (adds the common-config toggle victim, keeps the CommonConfigEditor mirror, self-contained test) plus the evidence lens's getter-only fallback if useWatch causes editor churn.

#### FEP-05

**Make EditProviderDialog's live-config load total and mount ProviderForm only after it settles**

- Type: fix · Priority: P2 · Effort: M · Review value 3/5, confidence 4/5 (evidence lens: accept, design lens: revise)
- Batch: B37 (L7_fe) · Status: planned
- Files: `src/components/providers/EditProviderDialog.tsx`, `tests/components/EditProviderDialog.test.tsx`

**Problem.** The live-load effect in src/components/providers/EditProviderDialog.tsx:45-132 has incomplete states: in the generic branch (100-126) a falsy/non-object live config never sets hasLoadedLive, and the outer `try { ... } finally { // no-op }` has no catch, so a rejected `providersApi.getCurrent` becomes an unhandled promise rejection (`void load()`). Meanwhile ProviderForm renders immediately with the DB config (234-249) and is re-initialised when `initialData` changes (useMemo 162-179 -> ProviderForm `form.reset(defaultValues)` effect at ProviderForm.tsx:649-651). Two consequences: (a) anything the user typed before the live read resolves is wiped by the reset; (b) hooks that only use useState initializers never re-sync - useOpenclawFormState.ts:70-103 - so for OpenClaw (which loads `openclawApi.getLiveProvider`, 80-97) the structured fields keep DB values while the JSON editor shows the live config, and a later field edit (handleOpenclawModelsChange, useOpenclawFormState.ts:145-153) writes DB-derived models over the live config. (Hermes/OpenCode never load live: getCurrent returns '' for additive apps, ProviderService::current mod.rs:2078-2082; OpenCode is skipped explicitly.)

**Proposal.** Replace `liveSettings` + `hasLoadedLive` with `const [loadState, setLoadState] = useState<{ status: "loading" | "ready"; liveSettings: Record<string, unknown> | null }>(...)`. In the effect: when `!open || !provider` reset to loading; otherwise every branch (proxy takeover, opencode, openclaw success/null/error, generic current+live, generic not-current, generic live null, getCurrent/live rejection) ends with `status: "ready"`; catch errors with console.warn and fall back to liveSettings null (DB config). Keep the cancelled guard. Render: while loading show a centered `<Loader2 className="h-5 w-5 animate-spin" />` inside FullScreenPanel and disable the footer Save button (`disabled={isFormSubmitting || loadState.status !== "ready"}`); when ready render `<ProviderForm key={provider.id} ... />` so state hooks initialise once with final data. initialSettingsConfig/codex modelCatalog merging logic stays unchanged.

**Acceptance criteria.**
- If getCurrent rejects, no unhandled rejection occurs and the form renders with the DB settingsConfig
- If the live config is null/non-object, the form still renders (status becomes ready) with the DB config
- The mocked ProviderForm is first rendered only after loading settles and receives the live config as its first initialData when available (no DB->live re-initialisation)
- OpenClaw: when getLiveProvider returns a config different from the DB, the first initialData passed to ProviderForm is the live config
- Save button is disabled while loading; existing EditProviderDialog tests (codex modelCatalog preservation, proxy takeover) still pass

**Test plan.** Extend tests/components/EditProviderDialog.test.tsx (ProviderForm already mocked): make the mock record every initialData it receives (vi.fn spy). Cases: (1) getCurrent rejects -> form rendered with provider.settingsConfig, spy called with DB config only, test passes without unhandled-rejection error; (2) getCurrent resolves provider.id and getLiveProviderSettings resolves null -> form rendered; (3) appId='openclaw', getOpenClawLiveProvider resolves {baseUrl: 'live'} -> first recorded initialData.settingsConfig.baseUrl === 'live' and no earlier DB-config render; (4) while a deferred getCurrent is pending the Save button is disabled and the form is absent. Run pnpm test:unit.

**Risks.** Brief spinner on open (local IPC, typically <50ms). Keep the dialog shell visible to avoid layout jumps. Same file as FEP-03 (different function).

**Review notes.** Both lenses verified the missing catch / unset hasLoadedLive (EditProviderDialog.tsx:100-126) and that OpenClaw's useState-only form state keeps DB values while the JSON shows the live config. Took design's precise loadState spec, Save-button disabling and four test cases. Value 3 (evidence 3 / design 2): besides the unhandled rejection it prevents DB-derived models being written over OpenClaw's live config.

#### FEP-08

**Localize provider validation messages (zod schema, validateJsonConfig, Codex auth validation)**

- Type: fix · Priority: P2 · Effort: M · Review value 2/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B36 (L7_fe) · Status: planned
- Files: `src/lib/schemas/provider.ts`, `src/utils/providerConfigUtils.ts`, `src/components/providers/forms/hooks/useCommonConfigSnippet.ts`, `src/components/providers/forms/hooks/useCodexConfigState.ts`, `src/components/providers/forms/hooks/useGeminiConfigState.ts`, `src/components/providers/forms/ProviderForm.tsx (resolver line only)`, `src/components/providers/forms/ClaudeDesktopProviderForm.tsx (resolver line only)`, `src/components/providers/forms/GrokBuildProviderForm.tsx (resolver line only)`, `src/i18n/locales/en.json`, `src/i18n/locales/zh.json`, `src/i18n/locales/zh-TW.json`, `src/i18n/locales/ja.json`, `tests/utils/providerSchema.test.ts (new)`, `src/utils/providerConfigUtils.test.ts`, `tests/hooks/useCodexConfigState.validation.test.ts (new)`

**Problem.** User-facing validation strings bypass i18n. src/lib/schemas/provider.ts: parseJsonError builds Chinese messages (5-36), `websiteUrl: z.string().url("请输入有效的网址")` and `settingsConfig ... .min(1, "请填写配置内容")` (40-44); this schema is the zodResolver for ProviderForm (404), ClaudeDesktopProviderForm (345) and GrokBuildProviderForm (159), and the website-URL / Claude JSON errors are shown via FormMessage. src/utils/providerConfigUtils.ts: validateJsonConfig has a Chinese default fieldName and Chinese messages (73-88); updateCommonConfigSnippet returns '配置 JSON 解析失败，无法应用通用配置' (103) and calls validateJsonConfig(snippet, '通用配置片段') (114). useCommonConfigSnippet.ts:261 `validateJsonConfig(value, "通用配置片段")` and 340 `validateJsonConfig(extracted, "提取的配置")`. Conversely useCodexConfigState.validateCodexAuth returns English-only 'Auth JSON must be an object' / 'Invalid JSON format' (171-182) and useGeminiConfigState.validateGeminiConfig returns English-only strings (122-133). en/ja users see Chinese errors; zh users see English ones. Note: McpFormModal does NOT use this validateJsonConfig (it uses useMcpValidation's own, already-localized one).

**Proposal.** 1) provider.ts: add `createProviderSchema(t: TFunction)` (zod v4 is in use, ^4.1.12) returning the same object shape with messages t('providerForm.validation.invalidUrl'), t('providerForm.validation.configRequired') and a parseJsonError(error, t) that maps to providerForm.validation.jsonInvalid / jsonInvalidAt ({{position}}) / jsonInvalidLineCol ({{line}}, {{column}}) / jsonInvalidDetail ({{detail}}). Keep exporting `providerSchema` (built with the current strings) and `ProviderFormData` type so nothing else breaks. In the three forms use `const schema = useMemo(() => createProviderSchema(t), [t]); useForm({ resolver: zodResolver(schema), ... })`. 2) providerConfigUtils.ts: add an optional last parameter `t?: TFunction` to validateJsonConfig and updateCommonConfigSnippet; when provided, return t('providerForm.validation.mustBeObject', { field }) / t('providerForm.validation.jsonSyntax', { field }) / t('providerForm.validation.configParseFailed'); when absent keep today's strings. Pass `t` and translated field names (t('providerForm.validation.fieldCommonSnippet'), t('providerForm.validation.fieldExtractedConfig')) from useCommonConfigSnippet (it already has t). 3) validateCodexAuth / validateGeminiConfig use useTranslation's t (both hooks can call useTranslation) with keys providerForm.validation.authMustBeObject / jsonSyntax. 4) Add all providerForm.validation.* keys to en/zh/zh-TW/ja. (When adding useTranslation to useCodexConfigState/useGeminiConfigState, add `t` to the validators' useCallback deps.)

**Scope amendment (selection chair).** Absorbs QA-06. Use QA-06's lazy design instead of createProviderSchema(t):
- src/lib/schemas/provider.ts imports the i18next singleton (`import i18n from "i18next"`, NOT '@/i18n').
- It uses zod v4 lazy messages `{ error: () => i18n.t('providerForm.validation.<key>') }`.
- parseJsonError returns i18n.t(...) with {{position}}/{{line}}/{{column}}/{{detail}} interpolation.
providerSchema therefore stays a module-level constant, so the zodResolver lines in ProviderForm.tsx, ClaudeDesktopProviderForm.tsx and GrokBuildProviderForm.tsx are NOT edited. That keeps this ticket out of the FEP-12 -> FEP-01 -> FEP-02 -> FEP-04 ProviderForm chain.
Keep the rest of FEP-08:
- an optional t parameter on validateJsonConfig and updateCommonConfigSnippet, passed from useCommonConfigSnippet;
- validateCodexAuth and validateGeminiConfig translated with useTranslation in useCodexConfigState.ts and useGeminiConfigState.ts, with t added to their useCallback deps.
Use a single providerForm.validation.* namespace in all four locales. The zh values must reproduce today's Chinese wording exactly.
Tests: add QA-06's cases, i.e. providerSchema with crafted SyntaxError variants (position, line/column, other) and the providerConfigUtils cases. Use an isolated i18next instance or load the real resources, because tests/setupTests.ts initialises empty resources.
Do not localize the dead parseJsonError in src/lib/schemas/common.ts; QA-11 deletes it.
Land after FEP-04 (both edit useCommonConfigSnippet.ts) and after FEA-13 (locale parity guard).

**Absorbs:** QA-06

**Acceptance criteria.**
- createProviderSchema(fakeT).safeParse({ ..., websiteUrl: 'nope' }) yields the message fakeT('providerForm.validation.invalidUrl'); empty settingsConfig -> configRequired; '{bad' -> a jsonInvalid* key
- providerSchema (legacy export) still parses valid input and produces today's Chinese messages
- validateJsonConfig('[1]', 'X', fakeT) returns the translated mustBeObject message; without t it returns 'X必须是 JSON 对象' (unchanged)
- useCodexConfigState: setting auth to '{bad' sets codexAuthError to the translated key text
- All new keys exist in en, zh, zh-TW, ja; pnpm typecheck and pnpm test:unit pass

**Test plan.** New tests/utils/providerSchema.test.ts: fakeT = (k, o) => `T:${k}` ; assert messages for invalid URL, empty config, invalid JSON; legacy providerSchema still accepts valid input. Extend src/utils/providerConfigUtils.test.ts with validateJsonConfig/updateCommonConfigSnippet cases with and without t. Extend tests/hooks/useCodexConfigState.catalog.test.ts (or a new useCodexConfigState.validation.test.ts) for the auth error key. Run pnpm test:unit && pnpm typecheck.

**Risks.** Schema shared by 3 forms - keep field shapes and ProviderFormData identical; parseJsonError position info passed as interpolation params. McpFormModal is NOT affected (it uses useMcpValidation's own validateJsonConfig). useCommonConfigSnippet.ts is also edited by FEP-04 (getter for the toggle handler, different lines); ClaudeDesktopProviderForm.tsx is also edited by FEP-13 (presetEntries memo). Locale JSON files are also edited by FEP-02, FEP-07, FEP-08 and FEP-17 - append keys inside their existing namespace objects to keep merges trivial. The FEP-07 guard test automatically covers the new literal keys.

**Review notes.** Both lenses corrected the false McpFormModal claim (it uses useMcpValidation's own validator). Took design's key names and test plan, added useGeminiConfigState.ts (design added validateGeminiConfig but not the file), dropped the non-real FEP-07 dependency. i18n polish of error strings - value 2.

#### FEP-12

**Add a ProviderForm submit characterization test harness covering all six apps**

- Type: test · Priority: P1 · Effort: M · Review value 4/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B35 (L7_fe) · Status: planned
- Files: `tests/components/ProviderForm.submit.test.tsx (new)`, `tests/components/helpers/renderProviderForm.tsx (new)`, `tests/msw/handlers.ts (optional: only if a missing handler is better added globally)`

**Problem.** ProviderForm.tsx (2578 lines) has no end-to-end submit test: tests/components/AddProviderDialog.test.tsx:29 and EditProviderDialog.test.tsx:41 mock ProviderForm entirely, and tests/components/ProviderForm.codexCatalog.test.ts only covers the exported normalize helper. The submit pipeline (998-1567) builds per-app settingsConfig and meta with many branches (codex wire api/catalog 1284-1324, gemini env merge 1325-1336, provider keys 1056-1139, partner meta 1411-1451, nextMeta 1458-1560). Fixes FEP-01/02/04 and refactors FEP-10/11/13 have no characterization net.

**Proposal.** 1) tests/components/helpers/renderProviderForm.tsx: `renderProviderForm({ appId, initialData?, providerId? })` renders ProviderForm (submitLabel 'submit', showButtons true) inside QueryClientProvider(createTestQueryClient() from tests/utils/testQueryClient.ts) and returns { onSubmit: vi.fn(), user: userEvent.setup(), ...renderResult }. vi.mock is hoisted per test file, so module mocks live in the test file (export shared fixtures from the helper): '@/components/JsonEditor' as a textarea with aria-label from props (as tests/components/GrokBuildProviderForm.test.tsx:7-21). 2) Tauri IPC: tests/msw/handlers.ts covers get_providers, get_current_provider, get_openclaw_live_provider_ids and get_opencode_live_provider_ids but NOT several commands ProviderForm triggers on mount - at least get_common_config_snippet, set_common_config_snippet, update_toml_common_config_snippet, get_hermes_live_provider_ids and the Copilot / Codex-OAuth auth-status commands. setupTests uses onUnhandledRequest: 'warn', so such invokes fall through to a real fetch of http://tauri.local and reject. Export a `registerProviderFormHandlers()` from the helper that calls server.use(...) with deterministic handlers (get_common_config_snippet -> null, update_toml_common_config_snippet -> echo the configToml arg, get_hermes_live_provider_ids -> [], auth status -> unauthenticated/empty). Run the file once and add a handler for every MSW unhandled-request warning. Mock heavy children (EndpointSpeedTest, icon picker dialog) only if slow. 3) tests/components/ProviderForm.submit.test.tsx with >= 8 scenarios asserting parsed onSubmit payloads (JSON.parse(settingsConfig), meta via toMatchObject / inline snapshots): claude custom (name, key, base URL -> env.ANTHROPIC_AUTH_TOKEN/ANTHROPIC_BASE_URL), claude preset, claude edit preserving unrelated existing meta keys, codex custom (auth.OPENAI_API_KEY, TOML wire_api='responses', model), gemini custom (env GEMINI_API_KEY/GOOGLE_GEMINI_BASE_URL), opencode/openclaw/hermes add (payload.providerKey === typed key), and one duplicate-key rejection (toast.error, onSubmit not called). Soft-issue scenarios must click the ConfirmDialog confirm button. i18n in tests returns keys, so query by role/label/test id, not translated text. Document known bugs the snapshots encode (FEP-01 partner meta, FEP-02 stale fallback) with `// TODO(FEP-xx)` comments.

**Acceptance criteria.**
- At least 8 submit scenarios across claude, codex, gemini, opencode, openclaw, hermes pass
- The file runs in < 15s locally and every tauri command it triggers has an MSW handler (no unhandled-request warnings, no real fetches, no unhandled rejections)
- renderProviderForm / registerProviderFormHandlers are importable by later tests (FEP-01/02/04/10/11/13)
- No production code changes

**Test plan.** pnpm test:unit -- tests/components/ProviderForm.submit.test.tsx (check the output for MSW warnings); then the full pnpm test:unit and pnpm typecheck.

**Risks.** jsdom + a 2578-line component can be slow; mock heavy children only if needed. Unhandled tauri invokes reject (tests/msw/tauriMocks.ts) - cover them with handlers. Tests-only; no overlap with production files. Should land first among the ProviderForm tickets (FEP-10/11/13 depend on it).

**Review notes.** Both lenses verified that no test renders the real ProviderForm. Merged design's harness/scenario spec with the evidence lens's correction that tests/msw/handlers.ts lacks several mount-time commands (get_common_config_snippet, toml snippet update, hermes live ids, auth status) which reject via a real fetch; acceptance now requires a handler for every triggered command. Enabler for FEP-01/02/04/10/11/13.

#### FEP-15

**Fix ProviderList search: clear filter on close, disable drag-reorder while filtered, match endpoint URLs**

- Type: fix · Priority: P2 · Effort: S · Review value 3/5, confidence 4/5 (evidence lens: revise, design lens: accept)
- Batch: B37 (L7_fe) · Status: planned
- Files: `src/components/providers/ProviderList.tsx`, `tests/components/ProviderList.test.tsx`

**Problem.** Pressing Escape only hides the search bar: `if (key === "escape") { setIsSearchOpen(false); }` (src/components/providers/ProviderList.tsx:261-263, a global keydown listener, so Escape pressed anywhere - e.g. closing another dialog - also triggers it), and the close button (~497-503) does the same, but filteredProviders (280-289) keeps applying `searchTerm`. The list stays filtered - or shows 'No providers match your search.' - with no visible search box or indicator, so providers appear to be missing. The matcher only checks `[provider.name, provider.notes, provider.websiteUrl]` (283), not the endpoint/base URL that the card displays when there are no notes/websiteUrl (ProviderCard.extractApiUrl 106-136), so searching for a host visible on a card can return nothing. DnD stays active on the filtered subset (SortableContext items = filteredProviders, 371-377) while useDragSort.handleDragEnd computes arrayMove over the full sortedProviders (src/hooks/useDragSort.ts:59-74), so reordering in a filtered view moves items relative to hidden ones.

**Proposal.** 1) Escape handler and close button: `setIsSearchOpen(false); setSearchTerm("");`. 2) `const isFiltering = searchTerm.trim() !== ""`; pass `dragDisabled={isFiltering}` to SortableProviderCard and call `useSortable({ id: provider.id, disabled: dragDisabled })` (and omit dragHandleProps listeners when disabled). 3) Extend the matcher fields with the provider's endpoint: use `extractProviderEndpoint(appId, provider)` from src/utils/providerCredentials.ts if FEP-18 has landed; otherwise add a local `getSearchableEndpoint(provider)` covering env.ANTHROPIC_BASE_URL, env.GOOGLE_GEMINI_BASE_URL, codex TOML (extractCodexBaseUrl), baseUrl, base_url, options.baseURL, to be replaced by FEP-18's util. Clearing on Escape is safe even though the listener is global: Escape only matters while the search bar is open, and when it is closed the term is now always empty.

**Acceptance criteria.**
- After typing a term and pressing Escape (or clicking the close button), all providers are visible again and reopening search shows an empty input
- While a search term is active, useSortable is called with disabled: true for every rendered card; with an empty term disabled is false
- Searching for part of a provider's base URL (claude env.ANTHROPIC_BASE_URL, openclaw baseUrl) finds it
- Existing tests/components/ProviderList.test.tsx cases pass

**Test plan.** Extend tests/components/ProviderList.test.tsx (useSortable and ProviderCard are already mocked there): (1) open search with keyDown {key:'f', metaKey:true}, type 'beta', keyDown {key:'Escape'} -> both cards rendered; (2) with term 'beta' assert useSortableMock last calls include {id:'beta', disabled:true}; (3) provider with settingsConfig {env:{ANTHROPIC_BASE_URL:'https://relay.example.com'}} found by 'relay.example'. pnpm test:unit.

**Risks.** Low. Clearing on Escape/close removes the hidden-filter state (undesired anyway). Soft dependency on FEP-18 for the shared extractor (if FEP-15 lands first with a local helper, FEP-18 replaces it). Does not overlap FEP-16 (narrowed to useDragSort).

**Review notes.** Both lenses verified Escape/close only hide the bar while the filter persists (ProviderList.tsx:259-263, 501), the name/notes/websiteUrl-only matcher, and DnD over the filtered subset vs arrayMove on the full list. Evidence lens's corrections (card shows the endpoint only without notes/websiteUrl; filtered DnD is surprising, not incorrect) are already reflected in design's text; took design's concrete useSortable-disabled spec and tests.

#### FEP-17

**Fix universal provider form: drop empty model overrides (FE+BE), make preview mirror backend conversion, dedupe build logic, handle sync failure after save**

- Type: fix · Priority: P2 · Effort: M · Review value 3/5, confidence 4/5 (evidence lens: accept, design lens: revise)
- Batch: B37 (L7_fe) · Status: planned
- Files: `src/components/universal/UniversalProviderFormModal.tsx`, `src/components/universal/UniversalProviderPanel.tsx`, `src/components/universal/universalPreview.ts (new)`, `src-tauri/src/provider.rs`, `src/i18n/locales/en.json`, `src/i18n/locales/zh.json`, `src/i18n/locales/zh-TW.json`, `src/i18n/locales/ja.json`, `tests/components/universalPreview.test.ts (new)`

**Problem.** 1) updateModel stores "" when a model field is cleared (src/components/universal/UniversalProviderFormModal.tsx:115-126); the backend converters use `models.and_then(|m| m.model.clone()).unwrap_or_else(...)` (src-tauri/src/provider.rs:723-740, 770-781, 835-843), so `Some("")` is kept and an empty ANTHROPIC_MODEL / ANTHROPIC_DEFAULT_*_MODEL / codex `model = ""` / GEMINI_MODEL is written to the app configs instead of the fallback. 2) The preview (129-185) uses different rules from the backend: haiku default 'claude-haiku-4-20250514' and sonnet/opus 'claude-sonnet-4-20250514' (backend falls back to the main model), codex default 'gpt-5.5' (backend 'gpt-4o'), and always appends /v1 (backend: keep if it ends with /v1, append only for origin-only URLs, provider.rs:783-795) - users are shown a config that is not what gets written. 3) handleSubmit (189-245) duplicates buildProvider (248-300). 4) UniversalProviderPanel.handleSave (54-86): a successful upsert followed by a failed sync shows the generic 'saveError' and skips loadProviders(), although the provider was saved (the modal already closed), inviting a re-add that creates a duplicate (new random id per submit).

**Proposal.** 1) updateModel: when `value.trim() === ""` delete the field from `prev[app]` instead of storing "". 2) Backend: add `fn non_empty(v: &Option<String>) -> Option<String>` (trimmed-empty -> None) in provider.rs and use it for every model/haiku/sonnet/opus/reasoning_effort lookup in to_claude_provider/to_codex_provider/to_gemini_provider, so existing stored "" values also fall back. Add #[cfg(test)] cases. 3) New src/components/universal/universalPreview.ts exporting `buildUniversalPreview({ baseUrl, apiKey, models, apps })` that mirrors the backend rules exactly (claude fallback chain, codex default 'gpt-4o' + reasoning 'high', codex base URL rule, gemini default 'gemini-2.5-pro', TOML text identical to provider.rs format string); use it for the three preview memos. 4) handleSubmit: `const provider = buildProvider(); if (!provider) return; onSave(provider); onClose();`. 5) Panel handleSave: split try blocks - if upsert succeeds but sync fails, call loadProviders(), setEditingProvider(null) and toast.warning(t('universalProvider.savedButSyncFailed', {error})) ; add that key to all four locales. (Accessibility of the API-key toggle/switches from the original ticket is out of scope here.)

**Acceptance criteria.**
- Clearing a model field removes the key from the saved universal provider's models
- Rust unit tests: models with "" or "  " for model/haiku/sonnet/opus produce the fallbacks (main model / defaults) in to_claude_provider, to_codex_provider (gpt-4o) and to_gemini_provider
- buildUniversalPreview output equals the backend conversion for shared fixtures (origin-only URL -> /v1 appended; URL with path -> unchanged; '/v1' suffix kept; missing haiku -> main model; codex default gpt-4o)
- Upsert success + sync failure: list reloads (contains the new provider) and a warning toast with savedButSyncFailed is shown
- cargo test provider:: passes; pnpm test:unit, pnpm typecheck, cargo fmt --check, cargo clippy pass

**Test plan.** Rust: add #[cfg(test)] cases in src-tauri/src/provider.rs next to the existing universal tests (around 1150-1260): empty-string models -> fallbacks for all three converters; run `cargo test provider::`. TS: tests/components/universalPreview.test.ts with fixtures whose expected values are copied from the Rust tests. Optional: a UniversalProviderPanel test mocking universalProvidersApi (upsert resolves, sync rejects) asserting loadProviders re-fetch and toast.warning. pnpm test:unit && pnpm typecheck.

**Risks.** Existing universal providers with "" stored will resolve to fallbacks on next sync (desired). Stored JSON shape unchanged. provider.rs is a backend file - coordinate with backend-area tickets touching UniversalProvider converters. Locale JSON files are also edited by FEP-02, FEP-07, FEP-08 and FEP-17 - append keys inside their existing namespace objects to keep merges trivial.

**Review notes.** Both lenses verified updateModel storing '' (UniversalProviderFormModal.tsx:115-126), provider.rs converters keeping Some('') (723-843), the preview/backend default and /v1 mismatches, handleSubmit/buildProvider duplication and the panel's upsert-then-sync handling. Took design's version: backend non_empty() also covers reasoning_effort, shared fixtures, and the a11y sub-item dropped to keep one concern per ticket.

### FEA — Frontend: app shell & feature pages

#### FEA-01

**Handle failures in the provider remove/delete confirm flow so the dialog closes and the user sees an error**

- Type: fix · Priority: P1 · Effort: S · Review value 3/5, confidence 5/5 (evidence lens: revise, design lens: revise)
- Batch: B38 (L7_fe) · Status: planned
- Files: `src/App.tsx`, `src/i18n/locales/en.json`, `src/i18n/locales/zh.json`, `src/i18n/locales/zh-TW.json`, `src/i18n/locales/ja.json`, `tests/integration/App.test.tsx`

**Problem.** src/App.tsx:656-691 `handleConfirmAction` awaits two calls with no try/catch: `await providersApi.removeFromLiveConfig(provider.id, activeApp);` (L663) and `await deleteProvider(provider.id);` (L688), followed by `setConfirmAction(null);` (L690). It is wired as `onConfirm={() => void handleConfirmAction()}` (L1641). If the backend rejects (e.g. a locked or malformed OpenCode/OpenClaw/Hermes live config), (a) for 'remove' there is no error toast at all, only an unhandled promise rejection; (b) for 'delete', `useDeleteProviderMutation` (src/lib/query/mutations.ts:249-257) shows a toast but `mutateAsync` still rejects; in both cases `setConfirmAction(null)` never runs, so the confirm dialog stays open and clicking Confirm again repeats the failing call. No i18n key exists for a remove failure (only `notifications.removeFromConfigSuccess`, en.json:238).

**Proposal.** In src/App.tsx `handleConfirmAction` (L656-691): add `const confirmInFlightRef = useRef(false)`; return early if it is set, set it before the backend calls and clear it in `finally`. Wrap the body in try/catch/finally: for action 'remove', on rejection call `toast.error(t('notifications.removeFromConfigFailed', { error: extractErrorMessage(err) || t('common.unknown'), defaultValue: '从配置移除失败: {{error}}' }))` (defaultValue follows the App.tsx convention, e.g. L683; extractErrorMessage is already imported); for action 'delete', catch and swallow the rejection (useDeleteProviderMutation.onError in src/lib/query/mutations.ts:249-257 already shows `notifications.deleteFailed`). Always call `setConfirmAction(null)` in `finally`. ConfirmDialog (src/components/ConfirmDialog.tsx:15-28) has no loading/disabled prop; do NOT add one, the ref guard is enough. Add `notifications.removeFromConfigFailed` = 'Failed to remove from config: {{error}}' to en/zh/zh-TW/ja (zh: '从配置移除失败: {{error}}').

**Acceptance criteria.**
- When remove_provider_from_live_config rejects, toast.error is called once with the removeFromConfigFailed message containing the backend error, and the confirm dialog closes
- When delete_provider rejects, toast.error is called exactly once (from the mutation), the confirm dialog closes, and vitest reports no unhandled rejection
- Double-clicking confirm while a request is in flight issues only one backend call
- Successful remove/delete flows behave exactly as before (existing App.test.tsx cases pass)
- notifications.removeFromConfigFailed exists in all 4 locales with the {{error}} placeholder

**Test plan.** tests/integration/App.test.tsx: extend the ProviderList mock (L24-54) to also destructure `onDelete` and `onRemoveFromConfig` and render buttons `delete` -> `onDelete(providers[currentProviderId])` and `remove-from-config` -> `onRemoveFromConfig?.(Object.values(providers)[0])` (additive apps may have an empty currentProviderId). Import `server` from '../msw/server' and `http, HttpResponse` from 'msw'; TAURI_ENDPOINT is not exported from tests/msw/handlers.ts, so use the literal 'http://tauri.local'. Case 1 (delete): `server.use(http.post('http://tauri.local/delete_provider', () => HttpResponse.text('boom', { status: 500 })))`, wait for provider-list, click `delete`, click `confirm-delete`, `await waitFor(() => expect(screen.queryByTestId('confirm-dialog')).toBeNull())`, assert `toastErrorMock` called exactly once. Case 2 (remove): seed `setProviders('openclaw', { 'oc-1': {...minimal provider} })` (openclaw has no providers by default in tests/msw/state.ts), click `switch-openclaw` (AppSwitcher mock), wait for the list, `server.use(http.post('http://tauri.local/remove_provider_from_live_config', () => HttpResponse.text('locked', { status: 500 })))` (there is no default handler for this command), click `remove-from-config`, then `confirm-delete`; assert the dialog is gone and `toastErrorMock` was called once with a string containing 'locked' (tests run with empty i18n resources, so t() renders the interpolated defaultValue). Run `pnpm test:unit -- tests/integration/App.test.tsx` and `pnpm typecheck`.

**Risks.** Low. Must not double-toast on delete. App.tsx is touched by FEA-02/04/08/10/15/16/19/20; this change is confined to handleConfirmAction (FEA-16 later touches the per-app branches inside it). tests/integration/App.test.tsx ProviderList mock is also extended by FEA-02/FEA-20 - additive edits. Land before FEA-15/16.

**Review notes.** Both lenses revise with the same corrections: ConfirmDialog has no loading prop (ref guard instead), test plan rewritten (ProviderList mock lacks delete/remove buttons, TAURI_ENDPOINT not exported, no default remove_provider_from_live_config handler), tests/msw/handlers.ts dropped from files. Merged: kept defaultValue per App.tsx convention so the toast assertion can check the backend message; noted openclaw must be seeded via setProviders and the remove button should not rely on currentProviderId.

#### FEA-02

**Stop masking provider-list load failures as an empty list; show an error state with retry**

- Type: fix · Priority: P1 · Effort: M · Review value 4/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B38 (L7_fe) · Status: planned
- Files: `src/lib/query/queries.ts`, `src/App.tsx`, `src/i18n/locales/en.json`, `src/i18n/locales/zh.json`, `src/i18n/locales/zh-TW.json`, `src/i18n/locales/ja.json`, `tests/integration/App.test.tsx`

**Problem.** src/lib/query/queries.ts:59-92 `useProvidersQuery` catches the list error and returns an empty object: `try { providers = await providersApi.getAll(appId); } catch (error) { console.error("获取供应商列表失败:", error); }` (L72-76). The query therefore never enters the error state; ProviderList receives `{}` and renders the first-run `ProviderEmptyState` (src/components/providers/ProviderList.tsx:361 `if (sortedProviders.length === 0)`), which invites users to import/add providers even though their data exists and only the DB read failed (e.g. locked DB, migration error). Because `retry: 1` (src/lib/query/queryClient.ts) never sees an error, no retry happens either, and the 10 s `refetchInterval` (L67) keeps silently replacing real data with an empty list on a transient failure.

**Proposal.** In `useProvidersQuery` (src/lib/query/queries.ts:57-91) remove the try/catch around `providersApi.getAll(appId)` so its rejection fails the query (keep the soft-fail try/catch for `providersApi.getCurrent`). In App.tsx (L279) also destructure `isError` and `error` from useProvidersQuery. In the default (providers) branch of renderContent (around L983) render, instead of <ProviderList>, a small inline error panel when `isError && data === undefined`: AlertTriangle icon, `t('provider.loadFailed')`, `extractErrorMessage(error)` and a Button `t('common.retry')` calling `refetch()`. Note TanStack v5 semantics: after a failed refetch of a query that already has data, `data` is retained and `isError` is true -> keep showing ProviderList (no error panel); placeholderData is only used while status is 'pending', so a failing first load for a newly selected app ends with data undefined -> error panel. Add `provider.loadFailed` ('Failed to load providers') and `common.retry` ('Retry'; does not exist yet under `common`) to all 4 locales. Other consumers (useHermesFormState, useOmoModelSource, useOpenclawFormState, useOpenClawModelOptions) already read `data?.providers` and need no change; verify with grep.

**Acceptance criteria.**
- If get_providers rejects on first load, the providers view shows the error panel (provider.loadFailed + message + Retry) and ProviderList is not rendered
- Clicking Retry after the backend recovers renders ProviderList with the providers
- If a background refetch fails after a successful load, the previously loaded providers stay displayed and no error panel appears
- A get_current_provider failure still yields a rendered list with currentProviderId ''
- Both new keys exist in all 4 locales

**Test plan.** tests/integration/App.test.tsx: renderApp (L148-157) uses `new QueryClient()` whose default retry is 3 with exponential backoff (~7 s) and the hook does not override retry, so add an optional client parameter to renderApp and pass `new QueryClient({ defaultOptions: { queries: { retry: false } } })` in the new cases. Case 1: `server.use(http.post('http://tauri.local/get_providers', () => HttpResponse.text('db locked', { status: 500 })))`; render; `await screen.findByText('provider.loadFailed')`; assert 'db locked' is shown and `screen.queryByTestId('provider-list')` is null; then `server.resetHandlers()`, click the 'common.retry' button, `await screen.findByTestId('provider-list')`. Case 2 (background refetch failure keeps data): load successfully, then make get_providers fail and trigger a refetch (emitTauriEvent('provider-switched', { appType: 'claude' })), assert provider-list is still rendered and no error panel appears. Case 3: get_current_provider returns 500 -> provider-list still renders. Run `pnpm test:unit -- tests/integration/App.test.tsx`, `pnpm typecheck`.

**Risks.** Low. Production queryClient has retry: 1, so a transient error costs one extra attempt before the panel shows. Other consumers (useHermesFormState, useOmoModelSource, useOpenclawFormState, useOpenClawModelOptions, App.tsx:279-283) already read `data?.providers ?? {}`. Overlaps App.tsx render branch with FEA-10/16 and the renderApp helper in App.test.tsx with FEA-01/20; land before FEA-15.

**Review notes.** Both lenses revise identically: drop the redundant isPlaceholderData clause (TanStack v5 placeholderData only applies while pending), add common.retry (does not exist), and disable retries in the test QueryClient (default retry 3 + backoff would time out). Merged evidence's background-refetch case with design's get_current_provider case. Real user impact: a DB read failure currently shows the first-run onboarding instead of an error.

#### FEA-03

**Prevent WorkspaceFileEditor from saving stale or empty content after a failed or racing file load**

- Type: fix · Priority: P1 · Effort: S · Review value 4/5, confidence 5/5 (evidence lens: accept, design lens: accept)
- Batch: B38 (L7_fe) · Status: planned
- Files: `src/components/workspace/WorkspaceFileEditor.tsx`, `tests/components/WorkspaceFileEditor.test.tsx`

**Problem.** WorkspaceFileEditor is always mounted (src/components/workspace/WorkspaceFilesPanel.tsx:151-153 passes `filename={editingFile ?? ""} isOpen={!!editingFile}`), so its `content` state survives between files. The load effect (WorkspaceFileEditor.tsx:38-53) neither resets `content` when a new file opens nor records a failure: on `.catch` it only shows a toast. The Save button is `disabled={saving || loading}` (L73), so after a failed read (backend `read_workspace_file`, src-tauri/src/commands/workspace.rs:310-322, fails on e.g. non-UTF-8 or permission errors) the editor shows the previous file's text (or '') and Save writes it into the newly opened file, silently overwriting it: data loss. There is also no stale-response guard, so quickly opening file A then B can let A's slower response populate B's editor. DailyMemoryPanel.tsx:201-216 handles the same case correctly by closing the editor on load failure. The component additionally hand-rolls a dark-mode MutationObserver (L26-36) although `useDarkMode` exists.

**Proposal.** In src/components/workspace/WorkspaceFileEditor.tsx: add `const [loadError, setLoadError] = useState<string | null>(null)` and `const requestIdRef = useRef(0)`. In the load effect (L38-52), when `isOpen && filename`: `const id = ++requestIdRef.current; setContent(''); setLoadError(null); setLoading(true);` then in then/catch/finally ignore the result unless `id === requestIdRef.current`; on catch set `loadError` to `extractErrorMessage(err)` (keep the existing toast). Render: when `loadError` is set, show an inline error block (`t('workspace.loadFailed')` + message) instead of MarkdownEditor. Save button: `disabled={saving || loading || loadError !== null}`; also early-return in handleSave if loadError is set. Replace the hand-rolled MutationObserver (L24-36) with `const isDarkMode = useDarkMode()` from src/hooks/useDarkMode.ts. No locale changes (reuse workspace.loadFailed). Treat a `null` result from workspaceApi.readFile (missing file) as '' as today.

**Acceptance criteria.**
- After a failed read, the Save button is disabled and workspaceApi.writeFile is never called
- Opening file B after file A never shows A's content in B, even when A's read resolves after B's
- Reopening a file that previously failed clears the error and loads normally when the read succeeds
- Successful open/edit/save flow is unchanged

**Test plan.** New tests/components/WorkspaceFileEditor.test.tsx: `vi.mock('@/lib/api/workspace', () => ({ workspaceApi: { readFile: vi.fn(), writeFile: vi.fn() } }))`; `vi.mock('@/components/MarkdownEditor', () => ({ default: ({ value, onChange }: any) => <textarea data-testid='editor' value={value} onChange={(e) => onChange(e.target.value)} /> }))`; mock `sonner`. Cases: (1) readFile rejects -> Save button (name 'common.save') disabled, clicking it does not call writeFile, error text 'workspace.loadFailed' shown; (2) render filename='A.md' with a deferred promise, rerender filename='B.md' resolving 'B-content', then resolve A with 'A-content' -> editor shows 'B-content'; (3) happy path: resolve 'x', change textarea to 'y', click Save -> writeFile('A.md','y'). Run `pnpm test:unit -- tests/components/WorkspaceFileEditor.test.tsx`, `pnpm typecheck`.

**Risks.** Low; only behavioural change is on error paths.

**Review notes.** Both lenses accept; data-loss path (failed read -> stale buffer -> Save overwrites the newly opened file) verified at WorkspaceFileEditor.tsx:38-53/L73 and WorkspaceFilesPanel.tsx:151-155. Took the design lens's concrete proposal/test mocks (workspaceApi.readFile/writeFile, request-id guard, useDarkMode).

#### FEA-04

**Listen for the tray's proxy-flags-changed event so proxy/failover toggles in the UI stay in sync**

- Type: fix · Priority: P1 · Effort: S · Review value 3/5, confidence 5/5 (evidence lens: revise, design lens: revise)
- Batch: B38 (L7_fe) · Status: planned
- Files: `src/hooks/useProxyFlagsBridge.ts`, `src/App.tsx`, `tests/hooks/useProxyFlagsBridge.test.tsx`

**Problem.** The backend emits `proxy-flags-changed` with payload `{ appType, proxyEnabled, autoFailoverEnabled, providerId }` when the user clicks the tray 'Auto' item (src-tauri/src/tray.rs:503-587: may add the current provider to the failover queue, starts the proxy server, enables takeover for the app and sets auto_failover=true; emitted at L581) and when the user clicks a provider in the tray (tray.rs:590-631: sets auto_failover=false; emitted at L625). Nothing in the frontend subscribes to it (`grep -rn proxy-flags-changed src` returns nothing). The companion `provider-switched` event only triggers a providers refetch for the active app (src/App.tsx:351-378). Meanwhile `useAutoFailoverEnabled` (src/lib/query/failover.ts:189-196) and the failover queue queries have no polling, the takeover status query in src/hooks/useProxyStatus.ts:34-38 has no polling, and proxyStatus only polls when it already believes the server is running (`refetchInterval: (query) => (query.state.data?.running ? 2000 : false)`, L28) - so after a tray 'Auto' that starts the proxy, the main window keeps showing the proxy as stopped and the Failover/Proxy switches stale until a window-focus refetch. Toggling a stale switch then sends the opposite of what the user expects.

**Proposal.** Add src/hooks/useProxyFlagsBridge.ts built on `useTauriEvent` (src/hooks/useTauriEvent.ts). Payload type (tray.rs:575-580 and :619-624): `{ appType?: string; proxyEnabled?: boolean; autoFailoverEnabled?: boolean; providerId?: string }`. On `proxy-flags-changed` invalidate `['proxyStatus']`, `['proxyTakeoverStatus']`, `['autoFailoverEnabled', appType]`, `['failoverQueue', appType]` and `['availableProvidersForFailover', appType]` (handle_auto_click may add the current provider to an empty queue, tray.rs:509-523); if appType is missing, fall back to the prefix keys `['autoFailoverEnabled']`, `['failoverQueue']`, `['availableProvidersForFailover']`. Do NOT invalidate providers: both tray handlers also emit `provider-switched` right after (tray.rs:585, :629), which App.tsx:351-379 already handles. Mount `useProxyFlagsBridge()` once in App next to the other useTauriEvent bridges (App.tsx ~L381).

**Acceptance criteria.**
- Emitting proxy-flags-changed with appType 'claude' invalidates proxyStatus, proxyTakeoverStatus, ['autoFailoverEnabled','claude'], ['failoverQueue','claude'] and ['availableProvidersForFailover','claude']
- After unmount, emitting the event causes no further invalidations
- No behaviour change when the event is never emitted

**Test plan.** New tests/hooks/useProxyFlagsBridge.test.tsx: renderHook inside a QueryClientProvider with `vi.spyOn(client, 'invalidateQueries')`. The `listen` mock in tests/msw/tauriMocks.ts registers asynchronously, so `await waitFor(...)` / flush a microtask before calling `emitTauriEvent('proxy-flags-changed', { appType: 'claude', proxyEnabled: true, autoFailoverEnabled: true, providerId: 'p1' })`; assert the five keys were invalidated (`expect.objectContaining({ queryKey: [...] })`). Unmount, emit again, assert call count unchanged. Run `pnpm test:unit -- tests/hooks/useProxyFlagsBridge.test.tsx`, `pnpm typecheck`.

**Risks.** Minimal; invalidations are cheap local IPC. App.tsx mount line overlaps FEA-15 (which should move it into useAppEventBridges); land FEA-04 first. FEA-14 removes the 2 s takeover polling in ProxyPanel and relies on this bridge for tray-driven changes.

**Review notes.** Both lenses revise. Evidence lens corrected the trigger (tray 'Auto' item and tray provider clicks, not a plain proxy toggle) and payload shape; both added failoverQueue/availableProvidersForFailover keys. Lenses disagreed on invalidating providers: verified tray.rs emits provider-switched immediately after proxy-flags-changed at L585/L629 and App.tsx already refetches on it, so followed the design lens and dropped it.

#### FEA-09

**Only poll provider health when the proxy is running and the provider is in the failover queue**

- Type: perf · Priority: P1 · Effort: S · Review value 3/5, confidence 5/5 (evidence lens: revise, design lens: revise)
- Batch: B14 (L3_svp) · Status: planned
- Files: `src/lib/query/failover.ts`, `src/components/providers/ProviderCard.tsx`, `tests/hooks/useProviderHealth.test.tsx`

**Problem.** src/lib/query/failover.ts:12-20 `useProviderHealth` polls unconditionally: `enabled: !!providerId && !!appType, refetchInterval: 5000`. It is called by every ProviderCard (src/components/providers/ProviderCard.tsx:176), but the card only displays the result when `isProxyRunning && isInFailoverQueue && health` (L442). With 30 providers and the proxy stopped (the default), the visible app issues ~6 get_provider_health IPC + SQLite calls per second (src-tauri/src/commands/proxy.rs:312-321) for data that is never shown, and each result re-renders the card.

**Proposal.** Change `useProviderHealth(providerId, appType, options: { enabled?: boolean } = {})` in src/lib/query/failover.ts:12-20: `const enabled = (options.enabled ?? true) && !!providerId && !!appType`; `enabled`, `refetchInterval: enabled ? 5000 : false`. ProviderCard.tsx:176 passes `{ enabled: isProxyRunning && isInFailoverQueue }` (both are already props; the badge at L442 renders only under that condition). ProxyPanel.tsx:719 needs NO change: ProviderQueueItem is only rendered inside the running-state branch (ProviderQueueGroup requires a non-null ProxyStatus).

**Acceptance criteria.**
- With the proxy stopped or the provider not in the failover queue, ProviderCard triggers no get_provider_health calls
- When the proxy runs and the provider is in the queue, health is fetched and refetchInterval is 5000 as before
- ProxyPanel queue health badges behave as before

**Test plan.** New tests/hooks/useProviderHealth.test.tsx: `vi.mock('@/lib/api/failover', () => ({ failoverApi: { getProviderHealth: vi.fn().mockResolvedValue({ is_healthy: true, consecutive_failures: 0 }) } }))`; renderHook with `{ enabled: false }` inside a QueryClientProvider, flush promises, assert getProviderHealth not called; rerender with `{ enabled: true }`, `await waitFor` called once; assert `client.getQueryCache().find({ queryKey: ['providerHealth','p1','claude'] })?.options.refetchInterval === 5000`. Run `pnpm test:unit`, `pnpm typecheck`.

**Risks.** Touches one line of ProviderCard.tsx (providers area); trivial merge. failover.ts also edited by FEA-14 (different functions).

**Review notes.** Both lenses revise identically: ProxyPanel change is unnecessary (ProviderQueueItem only renders in the running branch, ProxyPanel.tsx:315). Took the evidence lens's problem (get_provider_health hits SQLite, polling only while visible) and the design lens's module-mocked hook test (more reliable than fake timers + MSW in jsdom).

#### FEA-13

**Restore i18n key parity (30 missing zh-TW keys, 10 keys missing everywhere) and add a locale parity test**

- Type: fix · Priority: P1 · Effort: M · Review value 4/5, confidence 5/5 (evidence lens: accept, design lens: accept)
- Batch: B34 (L7_fe) · Status: planned
- Files: `src/i18n/locales/en.json`, `src/i18n/locales/zh.json`, `src/i18n/locales/zh-TW.json`, `src/i18n/locales/ja.json`, `tests/i18n/localeParity.test.ts`

**Problem.** A key diff shows en/zh/ja have 2583 keys and zh-TW 2555. zh-TW lacks 30 `settings.*` keys used by the tool installer UI (AboutSection.tsx, ToolInstallRow.tsx, ToolUpgradeConfirmDialog.tsx): manualInstallCommands, updateAllTools, currentVersion, latestVersion, updateAvailableShort, toolInstall, toolUpdate, toolReady, toolActionDone/Partial/Failed, toolNotRunnable, toolActionVersionUnchangedTitle/VersionUnchanged, toolActionInstalledNotRunnable, installedNotRunnable, toolCheckEnv, toolDiagnose, toolDiagnosing, toolConflictTitle/Hint/Default/NotRunnable, toolDiagnoseNoConflict/Failed, toolUpgradeConfirmTitle/Hint/WillRun/ConfirmBtn, toolUpgradeUnanchoredHint; zh-TW users see English fallbacks. zh-TW also has an orphan `settings.oneClickInstall`. Ten keys are used in code but exist in no locale, so en/ja users see the Chinese defaultValue: provider.duplicateLiveIdsLoadFailed (App.tsx:757), usage.unpriced (RequestLogTable.tsx:280, RequestDetailPanel.tsx:289), proxy.server.stopped / proxy.server.stopFailed (useProxyStatus.ts:72,84), claudeDesktop.route.stopBlockedByTakeover (ClaudeDesktopRouteToggle.tsx:45), failover.tooltip.takeoverRequired (FailoverToggle.tsx:46), providerForm.requiredFields (GrokBuildProviderForm.tsx:304), providerForm.providerKeyStatusLoading (ProviderForm.tsx:1071), codexConfig.noCommonConfigToApply (useCodexCommonConfig.ts:324), notifications.proxyReasonClaudeDesktop (useProviderActions.ts:218). There is no automated parity check, which is how these regressions slipped in.

**Proposal.** Add the 30 missing zh-TW `settings.*` keys (Traditional Chinese with Taiwan terminology, derived from zh) and remove the unused orphan `settings.oneClickInstall` from zh-TW (code only uses `settings.oneClickInstallHint`). Add the 10 keys used in code but missing from every locale (provider.duplicateLiveIdsLoadFailed, usage.unpriced, proxy.server.stopped, proxy.server.stopFailed, claudeDesktop.route.stopBlockedByTakeover, failover.tooltip.takeoverRequired, providerForm.requiredFields, providerForm.providerKeyStatusLoading, codexConfig.noCommonConfigToApply, notifications.proxyReasonClaudeDesktop) to all four locales, using the existing defaultValue (zh) text as source and keeping the same {{placeholders}} as the call sites. Do NOT touch `providerForm.partnerPromotion.*` (zh-TW-only `aicoding` entry is partner content). Add tests/i18n/localeParity.test.ts: flatten each JSON; assert identical key sets across en/zh/zh-TW/ja ignoring the prefix `providerForm.partnerPromotion.`; assert identical sets of `{{name}}` placeholders per key (currently 0 mismatches); scan `src/**/*.{ts,tsx}` (fs recursion) with `/\bt\(\s*["']([A-Za-z0-9_.-]+)["']/g` and assert each key exists in en.json either as a leaf or as an object prefix (`k + '.'`) — template-literal/dynamic keys are naturally skipped. The scanner regex's `\s*` already covers multi-line calls (`t(\n  "key"`); also treat `key_one`/`key_other` plural variants as present. Mark the test file `// @vitest-environment node` (pure fs/JSON).

**Scope amendment (selection chair).** Absorbs QA-04, QA-05, QA-07 and FEP-07. Already covered: QA-05's 10 keys and FEP-07's 4 provider-UI keys are in FEA-13's 10-key list, and QA-04's 30 zh-TW settings.* keys and the orphan settings.oneClickInstall removal are already in scope. Extra work:
(1) From QA-04: update the stale zh-TW settings.oneClickInstallHint to '安裝或升級 Claude Code / Codex / Gemini CLI / OpenCode / OpenClaw / Hermes'.
(2) From QA-05: define failover.tooltip.takeoverRequired with {{app}} and proxy.server.stopFailed with {{detail}}. Change the two template-literal defaultValues to the interpolated form, passing app/detail as t() options:
- src/components/proxy/FailoverToggle.tsx:48 -> '请先接管 {{app}}，再启用故障转移'
- src/hooks/useProxyStatus.ts:86 -> '停止代理服务失败: {{detail}}'
(3) From QA-07: keep exactly one guard file, tests/i18n/localeParity.test.ts. It must also:
- assert string-vs-object node-type parity per key;
- allow empty-string values only for ALLOW_EMPTY = providerForm.modelPlaceholder, providerForm.smallModelPlaceholder, providerForm.haikuModelPlaceholder;
- export ALLOW_EXTRA (zh-TW providerForm.partnerPromotion.*) and ALLOW_EMPTY as constants, each with a one-line reason;
- scan the WHOLE text of each file, not line by line, in src/**/*.{ts,tsx} excluding *.test.* and src/i18n/locales, with /(?<![\w$.])(?:i18n\.)?t\(\s*(["'])([A-Za-z0-9_.-]+)\1/g, so i18n.t( and multi-line t( calls are caught;
- keep FEA-13's leaf-or-object-prefix rule and the _one/_other plural rule;
- report locale or file:line plus the key on failure.
Land first: the parity test guards every other ticket that adds locale keys (FEP-02, FEP-08, FEP-17, FEA-01, FEA-02, FEA-17, FEA-18, SVP-19, SYN-19, DB-13).

**Absorbs:** QA-04, QA-05, QA-07, FEP-07

**Acceptance criteria.**
- All four locale files have identical key sets except the allowlisted partner prefix
- Every literal t('...') key used in src exists in en.json
- localeParity test fails if a key is added to only one locale
- pnpm format:check passes for the JSON files

**Test plan.** New tests/i18n/localeParity.test.ts with the three assertions (reviewer confirmed: after the additions the literal-key scan reports 0 missing using the leaf-or-prefix rule; placeholders already match). Run `pnpm test:unit -- tests/i18n`, `pnpm format:check`.

**Risks.** Translation quality for zh-TW/ja should be reviewed by a native speaker; the literal-usage scan must ignore keys in comments and dynamic keys to avoid false failures. Locale JSONs are also touched by FEA-01/02/17/18/19/20 (merge conflicts are trivial but sequencing helps).

**Review notes.** Both lenses accept and independently recomputed the key diff (en/zh/ja 2583, zh-TW 2555; exactly the 30 settings.* keys; 10 keys missing everywhere; zh-TW-only oneClickInstall unused and partnerPromotion.aicoding allowlisted; placeholders already consistent). Took the design lens's precise proposal (leaf-or-prefix rule) plus the evidence lens's scanner notes. Should land first: its parity test guards FEA-01/02/17/18/20 key additions.

#### FEA-17

**Open request details from the usage log table (wire up the unused RequestDetailPanel)**

- Type: feature · Priority: P2 · Effort: M · Review value 3/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B40 (L7_fe) · Status: planned
- Files: `src/components/usage/RequestLogTable.tsx`, `src/components/usage/RequestDetailPanel.tsx`, `src/i18n/locales/en.json`, `src/i18n/locales/zh.json`, `src/i18n/locales/zh-TW.json`, `src/i18n/locales/ja.json`, `tests/components/RequestLogTable.test.tsx`
- Depends on: FEA-13

**Problem.** src/components/usage/RequestDetailPanel.tsx (324 lines, with its own useRequestDetail query, src/lib/query/usage.ts:334-340) is imported nowhere, and RequestLogTable rows (src/components/usage/RequestLogTable.tsx:195-310) are not interactive. As a result fields that every row already carries (PaginatedLogs.data is Vec<RequestLogDetail>, src-tauri/src/services/usage_stats.rs:116-160) are never visible: errorMessage (the upstream error of failed requests, shown only in the unused panel at L312-318), durationMs, isStreaming, pricingModel, dataSource and the per-component cost breakdown (the table shows status, models, tokens, total cost, latency and first-token time). The panel itself duplicates locale mapping (L22-29) instead of the table's locale helper, uses a hardcoded `bg-gray-100` skeleton (L35) and light-only red error colours that break dark mode. RequestLogTable also ignores query errors (only `isLoading` is read, L74/L149), so a failed logs query renders as an empty table.

**Proposal.** In RequestLogTable add `const [selectedRequestId, setSelectedRequestId] = useState<string | null>(null)` and a ref to the activating row element; make each TableRow clickable and focusable (`tabIndex={0}`, `role='button'`, `aria-label` with time + model, `onClick`, `onKeyDown` Enter/Space -> select; `cursor-pointer hover:bg-muted/50`). Render `{selectedRequestId && <RequestDetailPanel requestId={selectedRequestId} onClose={() => setSelectedRequestId(null)} />}` (the panel is already a Dialog using useRequestDetail -> get_request_detail, usage.ts:334-340; optionally pass the row as placeholderData since list rows already carry the full RequestLogDetail). Radix Dialog only restores focus to a DialogTrigger, so add an `onCloseAutoFocus` prop path to RequestDetailPanel's DialogContent that calls `e.preventDefault()` and focuses the originating row. In RequestDetailPanel replace `bg-gray-100` (L35) with `bg-muted`, add dark-mode variants to the red error box (e.g. `dark:border-red-900 dark:bg-red-950/40 dark:text-red-300`), use the same locale helper RequestLogTable uses instead of its own mapping (L22-29), and show durationMs/isStreaming/dataSource. In RequestLogTable read `isError`/`error` from useRequestLogs (today only isLoading is read, L74/L149) and render a single row with `t('usage.logsLoadFailed')` + extracted message instead of 'noData'. Add only genuinely new keys (e.g. `usage.logsLoadFailed`, `usage.duration`, `usage.streaming`, `usage.dataSource` if not present) to all 4 locales; `usage.unpriced` is added by FEA-13.

**Scope amendment (selection chair).** QA-11 keeps src/components/usage/RequestDetailPanel.tsx and useRequestDetail for this ticket. When this ticket lands, remove the RequestDetailPanel entry from QA-11's ALLOW_UNREACHABLE if it is there. Land before FEA-18 (shared RequestLogTable toolbar).

**Acceptance criteria.**
- Clicking a row or pressing Enter/Space on a focused row opens the detail dialog, which shows status, models, tokens, cost breakdown, timings and the errorMessage for failed requests
- Closing the dialog (Escape or close button) unmounts it and returns focus to the originating row
- A failed logs query shows the error row instead of 'noData'
- Panel skeleton and error box have dark-mode styles (no bg-gray-100 / light-only colours)
- New keys exist in all 4 locales (enforced by FEA-13's parity test)

**Test plan.** Extend the EXISTING tests/components/RequestLogTable.test.tsx (it module-mocks '@/lib/query/usage' with only useRequestLogs at L23-25 and mocks ui/table with a TableRow that drops props): add `useRequestDetail: (id: string) => useRequestDetailMock(id)` to that mock returning `{ data: { ...row, errorMessage: 'upstream timeout' }, isLoading: false }`; make the TableRow mock forward props (`({ children, ...props }) => <tr {...props}>{children}</tr>`); provide one log row with statusCode 500. Cases: click the row -> `await screen.findByText(/upstream timeout/)`; `fireEvent.keyDown(row, { key: 'Enter' })` -> dialog opens; useRequestLogsMock returns `{ isError: true, error: new Error('db busy'), data: undefined }` -> error text shown. Run `pnpm test:unit -- tests/components/RequestLogTable.test.tsx`, `pnpm typecheck`.

**Risks.** RequestLogTable overlaps FEA-18 (toolbar) — land FEA-17 first. Depends on FEA-13 for usage.unpriced.

**Review notes.** Both lenses revise: test file already exists (extend its module mocks, not MSW), panel is already a Dialog, usage.unpriced belongs to FEA-13. Lenses contradicted each other on focus return; evidence lens is right (Radix Dialog's onCloseAutoFocus focuses only triggerRef, which is null without a DialogTrigger), so onCloseAutoFocus handling was added. Also kept the evidence fact that firstTokenMs is already shown and the dark-mode error-box fix.

#### FEA-18

**Export filtered request logs to CSV via a native save dialog**

- Type: feature · Priority: P3 · Effort: M · Review value 2/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B40 (L7_fe) · Status: planned
- Files: `src/lib/usageCsv.ts`, `src/components/usage/RequestLogTable.tsx`, `src/lib/api/usage.ts`, `src-tauri/src/commands/import_export.rs`, `src-tauri/src/lib.rs`, `src/i18n/locales/en.json`, `src/i18n/locales/zh.json`, `src/i18n/locales/zh-TW.json`, `src/i18n/locales/ja.json`, `tests/lib/usageCsv.test.ts`
- Depends on: FEA-17

**Problem.** Users can browse request logs page by page (RequestLogTable pageSize 20) but cannot export them for cost reconciliation; the only export path is the full SQL backup (`save_file_dialog`, src-tauri/src/commands/import_export.rs:82-93, SQL filter only). There is no generic text-export command, so the frontend cannot write a CSV without granting arbitrary filesystem paths.

**Proposal.** Frontend: pure `buildRequestLogsCsv(rows: RequestLog[], columns)` in src/lib/usageCsv.ts — RFC 4180 quoting (quote fields containing comma, quote, CR/LF; double inner quotes), CRLF line endings, UTF-8 BOM, and formula-injection guard (prefix `'` to string cells starting with = + - @ \t \r; numeric columns are emitted as numbers and not prefixed). Columns: time (ISO), app, provider, requestModel, model, input/output/cacheRead/cacheCreation tokens, totalCostUsd, latencyMs, firstTokenMs, statusCode, errorMessage, dataSource. Export button in the RequestLogTable toolbar: loop `usageApi.getRequestLogs(currentFilters, page, 1000)` until a page returns < 1000 rows or 50,000 rows are collected (toast warning if truncated). Backend: new command `save_text_export(app, default_name: String, content: String) -> Result<Option<String>, String>` in src-tauri/src/commands/import_export.rs next to `save_file_dialog`: reject content > 50 MB, open `app.dialog().file().add_filter("CSV", &["csv"]).set_file_name(&default_name).blocking_save_file()`, return Ok(None) on cancel, otherwise write via a testable `fn write_export_file(path: &Path, content: &str) -> Result<(), AppError>` using `crate::config::write_text_file`/`atomic_write`, and return the path. The frontend never supplies a path. Register in src-tauri/src/lib.rs invoke_handler next to `commands::save_file_dialog` (L1324). Add i18n keys (usage.exportCsv, usage.exportSuccess, usage.exportTruncated, usage.exportFailed) to all 4 locales. Follow save_file_dialog's existing argument naming (`#[allow(non_snake_case)] defaultName: String`) or rely on Tauri's default camelCase mapping; add `usageApi.saveTextExport(defaultName, content)` in src/lib/api/usage.ts. Stop the page loop also when the collected count reaches PaginatedLogs.total.

**Acceptance criteria.**
- CSV contains a header row and one row per log matching current filters, correctly quoted
- Cells starting with =,+,-,@ are neutralized
- Cancelling the save dialog shows no error
- cargo test/clippy and pnpm test:unit pass

**Test plan.** tests/lib/usageCsv.test.ts: header row, quoting of commas/quotes/newlines, BOM presence, CRLF, formula guard on '=SUM(1)' / '+1' / '@x' / '-1' strings but not on numeric cells, empty input -> header only. Rust unit tests in import_export.rs: size-limit rejection and write_export_file writes exact bytes to a tempfile path. Run `pnpm test:unit`, `pnpm typecheck`, `cargo test --lib import_export`, `cargo clippy`.

**Risks.** Touches backend command registration (overlap with backend areas editing lib.rs, trivial). The native dialog cannot be tested headless, so it stays a thin wrapper. RequestLogTable overlaps FEA-17; land after it.

**Review notes.** Both lenses revise with consistent facts (only an SQL-filtered save dialog exists, no fs plugin so a backend write command is required, get_request_logs has 0-based paging and no page-size clamp). Took the design lens's detailed proposal (columns, numeric cells not formula-guarded, write via config::write_text_file/atomic_write which exist at config.rs:289/297, registration next to save_file_dialog at lib.rs:1324) and its Rust tests; sequenced after FEA-17.

#### FEA-19

**Add keyboard shortcuts for switching apps and adding a provider, extracted into a testable hook**

- Type: feature · Priority: P3 · Effort: S · Review value 2/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B41 (L7_fe) · Status: planned
- Files: `src/hooks/useAppShortcuts.ts`, `src/App.tsx`, `src/components/AppSwitcher.tsx`, `tests/hooks/useAppShortcuts.test.tsx`

**Problem.** App.tsx:600-625 has an inline keydown handler supporting only Cmd/Ctrl+, (settings) and Esc (back). Switching among up to 8 apps requires the mouse, and the logic is untested because it lives inside the 1,673-line component.

**Proposal.** Create src/hooks/useAppShortcuts.ts with a pure `resolveAppShortcut(e: Pick<KeyboardEvent,'key'|'metaKey'|'ctrlKey'|'altKey'|'shiftKey'|'isComposing'|'defaultPrevented'|'target'>, ctx: { currentView, visibleAppIds: AppId[], dialogOpen: boolean }) -> { type: 'openSettings' } | { type: 'back' } | { type: 'switchApp', app: AppId } | { type: 'addProvider' } | null` and `useAppShortcuts({ currentViewRef, visibleAppIds, onOpenSettings, onBack, onSwitchApp, onAddProvider })` that registers one window keydown listener. Move the existing App.tsx:600-625 logic into it unchanged (Cmd/Ctrl+, always; Escape ignored when defaultPrevented, `document.body.style.overflow === 'hidden'` (dialog open heuristic already used), view === 'providers', or `isTextEditableTarget(e.target)` from src/utils/domUtils). New: Cmd/Ctrl+1..8 -> Nth app of `APP_IDS.filter(id => visibleApps[id])` (same order as AppSwitcher's ALL_APPS); Cmd/Ctrl+N -> open Add Provider only when currentView === 'providers'. New shortcuts are ignored when isComposing, altKey/shiftKey pressed, editable target, or dialog open; preventDefault only when handled. IMPORTANT: AppSwitcher persists the last app to localStorage ('cc-switch-last-app') inside its click handler while App passes `onSwitch={setActiveApp}`; the shortcut path must persist too (export a `persistLastApp(app)` helper from AppSwitcher or write the same key in onSwitchApp). Optional hint: append the shortcut to the AppSwitcher button title (no new i18n keys needed, e.g. `${name} (⌘1)` / `Ctrl+1`). Do not handle Cmd/Ctrl+F (ProviderList.tsx:247-267 owns it). There are 8 apps, so digits 1..8 map to `APP_IDS.filter(id => visibleApps[id])` (APP_IDS order equals AppSwitcher's ALL_APPS).

**Acceptance criteria.**
- Cmd/Ctrl+2 switches to the second visible app and persists it as last app; out-of-range numbers do nothing
- Shortcuts are ignored while typing in inputs/textarea/contenteditable, during IME composition, or with a dialog open
- Existing Cmd/Ctrl+, and Escape behaviour unchanged
- Cmd/Ctrl+N opens the add-provider dialog only in the providers view

**Test plan.** tests/hooks/useAppShortcuts.test.tsx: table-driven tests of resolveAppShortcut (meta vs ctrl, digit mapping with hidden apps, out-of-range, editable target, dialogOpen, isComposing, Escape in providers view -> null, skillsDiscovery Escape -> back). renderHook test dispatching `new KeyboardEvent('keydown', { key: '2', ctrlKey: true })` on window and asserting onSwitchApp called with the second visible app; unmount removes the listener. Run `pnpm test:unit`, `pnpm typecheck`.

**Risks.** Cmd+N may be intercepted by some webviews/OS; only preventDefault when handled. App.tsx keydown effect is also targeted by FEA-15 — land FEA-19 first.

**Review notes.** Both lenses revise: reuse isTextEditableTarget and the body-overflow dialog heuristic instead of a [role=dialog] query. Design lens additionally found that AppSwitcher persists 'cc-switch-last-app' only in its own click handler (verified AppSwitcher.tsx:39-42; App passes setActiveApp), so the shortcut path must persist too; it also dropped mandatory new i18n keys (design wins on proposal). Kept the evidence lens's Cmd/Ctrl+F non-shadowing note.

### QA — Tooling, CI, i18n hygiene & build

#### QA-01

**Grant process:allow-exit so the DB-upgrade 'Quit' button works, and add a Tauri capability guard test**

- Type: fix · Priority: P1 · Effort: S · Review value 4/5, confidence 5/5 (evidence lens: revise, design lens: accept)
- Batch: B43 (L4_db) · Status: planned
- Files: `src-tauri/capabilities/default.json`, `tests/config/tauriCapabilities.test.ts`

**Problem.** src-tauri/capabilities/default.json:8-21 grants 'process:allow-restart' but NOT 'process:allow-exit' (tauri-plugin-process 2.3.1 permissions/default.toml: process:default = [allow-exit, allow-restart]; only the restart half is granted). @tauri-apps/plugin-process exit() is 'invoke("plugin:process|exit", {code})', which the ACL rejects. It is called in two places: (1) src/components/DatabaseUpgrade.tsx:292 'onClick={() => void exit(0)}' - the 'Quit' button of the recovery screen rendered when get_init_error returns kind 'db_version_too_new' (src/main.tsx:76-92); the rejection is swallowed by 'void', so the button does nothing and the user is stuck on a screen whose purpose is to let them quit/upgrade. (2) src/main.tsx:63 'await exit(1)' at the end of handleConfigLoadError: in bootstrap() (:94-97) the rejection escapes to the catch at :99-102 and the normal <App/> is rendered on top of a failed config load (the comment at :96 'exit(1) 会终止进程' is false); in the configLoadError event listener (:68-70) it becomes an unhandled rejection and the app keeps running. Nothing in the test suite checks that frontend plugin/window calls are permitted by the capability file, so this class of bug is invisible until runtime.

**Proposal.** 1) Add "process:allow-exit" to src-tauri/capabilities/default.json (no other permission changes here; trimming is QA-03). 2) New tests/config/tauriCapabilities.test.ts (vitest, node:fs only, same style as tests/components/ProviderCardLayout.test.ts): (a) read and JSON.parse src-tauri/capabilities/default.json -> granted:Set<string>; expand '<plugin>:default' entries via a hard-coded DEFAULT_SETS table copied from the locked plugin versions' permissions/default.toml (process:default=[process:allow-exit, process:allow-restart]; dialog:default=[allow-ask, allow-confirm, allow-message, allow-save, allow-open]; updater:default=[allow-check, allow-download, allow-install, allow-download-and-install]; opener:default=[allow-open-url, allow-reveal-item-in-dir, allow-default-urls]) - gen/schemas is gitignored so it cannot be read in CI. (b) walk src/**/*.{ts,tsx} (skip *.test.*), and on the whole file text collect named imports from '@tauri-apps/plugin-*' for both static 'import { a, b as c } from "@tauri-apps/plugin-x"' and dynamic 'const { a } = await import("@tauri-apps/plugin-x")' (src/lib/updater.ts:31). (c) map via PLUGIN_FN_PERMISSIONS = { 'plugin-process': {exit:'process:allow-exit', relaunch:'process:allow-restart'}, 'plugin-dialog': {message:'dialog:allow-message', ask:'dialog:allow-ask', confirm:'dialog:allow-confirm', open:'dialog:allow-open', save:'dialog:allow-save'}, 'plugin-updater': {check:'updater:allow-check'}, 'plugin-opener': {openUrl:'opener:allow-open-url', openPath:'opener:allow-open-path', revealItemInDir:'opener:allow-reveal-item-in-dir'} }; an imported function missing from the table fails with '<file>: add <plugin>.<fn> to PLUGIN_FN_PERMISSIONS'. (d) in files importing from '@tauri-apps/api/window', collect method calls on 'getCurrentWindow()' and on identifiers assigned from it (App.tsx:454-484, 862-882) and map mutators via WINDOW_METHOD_PERMISSIONS {minimize:'core:window:allow-minimize', toggleMaximize:'core:window:allow-toggle-maximize', close:'core:window:allow-close', setDecorations:'core:window:allow-set-decorations', startDragging:'core:window:allow-start-dragging'}; getters/listeners covered by core:default (isMaximized, onResized, ...) go in a CORE_DEFAULT_WINDOW_METHODS allowlist; unknown methods fail with an actionable message. (e) any 'data-tauri-drag-region' occurrence (App.tsx:1063, FullScreenPanel.tsx:101, lib/platform.ts:43) requires core:window:allow-start-dragging. (f) assert every required permission is granted; failure message lists permission + file paths. Export the tables/helpers inside the test file only (no src changes). (g) Also treat bare/global alert(...) / window.alert(...) and confirm(...) / window.confirm(...) calls as dialog usages: tauri-plugin-dialog 2.6.0's init script (src/init-iife.js) overrides window.alert -> plugin:dialog|message and window.confirm -> plugin:dialog|confirm, so they require dialog:allow-message / dialog:allow-confirm (none exist in src today). Usages of @tauri-apps/api/{event,app,path,core} and window getters/listeners (listen, getVersion, homeDir/join, onResized, isMaximized) are covered by core:default (core:window:default includes allow-is-maximized in tauri 2.10.3) and need no mapping.

**Acceptance criteria.**
- default.json contains "process:allow-exit"; no other permission changes
- tests/config/tauriCapabilities.test.ts passes; temporarily removing process:allow-exit makes it fail and the message names src/components/DatabaseUpgrade.tsx and src/main.tsx
- Temporarily importing a plugin function that is not in the mapping table (e.g. openUrl from '@tauri-apps/plugin-opener' with it removed from the table, or 'ask' from '@tauri-apps/plugin-dialog' with 'ask' removed) fails with an actionable 'add <plugin>.<fn> to PLUGIN_FN_PERMISSIONS' message naming the file
- pnpm typecheck, pnpm test:unit, pnpm format:check pass; cd src-tauri && cargo check passes (tauri-build validates permission identifiers)

**Test plan.** New tests/config/tauriCapabilities.test.ts with three it() blocks: plugin function imports are permitted; getCurrentWindow() mutator calls are permitted; drag-region implies allow-start-dragging. Verify each failure mode with a temporary edit. Run pnpm test:unit, pnpm typecheck, pnpm format:check, cd src-tauri && cargo check.

**Risks.** Grants the webview the ability to terminate the app (it can already close the main window). The permission-mapping tables need maintenance when new plugin APIs are used; the failure message tells the developer what to add. QA-03 edits the same two files (narrows permissions and adds the inverse check) and must land after this ticket.

**Review notes.** Both lenses verified: default.json lacks process:allow-exit (plugin default = [allow-exit, allow-restart]); exit() at DatabaseUpgrade.tsx:292 ('void exit(0)') and main.tsx:63 is ACL-denied, so the Quit button is dead and bootstrap falls through to <App/>. Took design lens's precise problem/proposal (explicit DEFAULT_SETS / PLUGIN_FN_PERMISSIONS / WINDOW_METHOD_PERMISSIONS tables) and evidence lens's corrected 'unmapped function' AC example (relaunch was already mapped). Reconciler re-verified plugin default.toml sets in the cargo registry and added the dialog init-script alert/confirm mapping (moved here from the evidence lens's QA-03 note because it belongs to the forward usage->permission direction).

#### QA-02

**Narrow Vite envPrefix from TAURI_ to TAURI_ENV_ so the updater signing key can never be inlined into the bundle**

- Type: security · Priority: P2 · Effort: S · Review value 3/5, confidence 5/5 (evidence lens: accept, design lens: accept)
- Batch: B43 (L4_db) · Status: planned
- Files: `vite.config.ts`, `tests/config/viteConfig.test.ts`

**Problem.** vite.config.ts:30 sets 'envPrefix: ["VITE_", "TAURI_"]'. The release workflow writes TAURI_SIGNING_PRIVATE_KEY and TAURI_SIGNING_PRIVATE_KEY_PASSWORD into $GITHUB_ENV (.github/workflows/release.yml:183-185) before 'pnpm tauri build' (:245, :268-275), whose beforeBuildCommand runs 'pnpm run build:renderer' = 'vite build' (src-tauri/tauri.conf.json:10). With the bare 'TAURI_' prefix both secrets are part of the client env Vite exposes. Today only import.meta.env.DEV is referenced (src/components/settings/SettingsPage.tsx:162), so nothing leaks yet, but any future whole-object access (e.g. 'console.log(import.meta.env)' or spreading it) makes Vite inline the complete exposed env object, shipping the updater private key and its password inside the public JS of every release. Tauri v2 renamed its build vars to TAURI_ENV_* and recommends that prefix; no code reads any TAURI_* variable.

**Proposal.** Change vite.config.ts:30 to 'envPrefix: ["VITE_", "TAURI_ENV_"]'. Add tests/config/viteConfig.test.ts that reads vite.config.ts as text with node:fs (importing it would load code-inspector-plugin and node-only code), extracts the envPrefix array with a regex (/envPrefix:\s*\[([^\]]*)\]/ then split on commas and strip quotes), and asserts: the array is non-empty, no entry is the empty string, and for each entry p neither 'TAURI_SIGNING_PRIVATE_KEY'.startsWith(p) nor 'TAURI_SIGNING_PRIVATE_KEY_PASSWORD'.startsWith(p).

**Acceptance criteria.**
- vite.config.ts envPrefix is ["VITE_", "TAURI_ENV_"]
- tests/config/viteConfig.test.ts passes and fails if 'TAURI_' (or '') is re-added
- pnpm build:renderer succeeds; with a temporary uncommitted 'console.log(import.meta.env)' in src/main.tsx and TAURI_SIGNING_PRIVATE_KEY=LEAK_CANARY_123 exported, 'grep -r LEAK_CANARY_123 dist/' finds nothing (and does find it with the old prefix) - record the result in the PR description

**Test plan.** Add the config test; run pnpm test:unit, pnpm typecheck, pnpm format:check, pnpm build:renderer; perform the canary check locally and record it in the PR description.

**Risks.** Latent hardening, not an active leak: the evidence lens built the renderer with a canary TAURI_* var and nothing was inlined today (only import.meta.env.DEV is referenced). Any future code wanting Tauri build vars must use the v2 TAURI_ENV_* names (nothing uses TAURI_* today). QA-15 reformats vite.config.ts: keep the regex whitespace-tolerant and land QA-02 first.

**Review notes.** Both lenses accept; vite.config.ts:30 envPrefix ['VITE_','TAURI_'] and release.yml:183-185 secrets confirmed. Took design lens's explicit regex/test spec and canary AC (which also checks the old prefix leaks); recorded evidence lens's finding that nothing leaks today (latent hardening).

#### QA-08

**Add a frontend<->backend IPC contract test and make the MSW Tauri mock fail on unhandled or stale commands**

- Type: test · Priority: P2 · Effort: M · Review value 3/5, confidence 4/5 (evidence lens: accept, design lens: revise)
- Batch: B45 (final) · Status: planned
- Files: `tests/ipc/commandContract.test.ts`, `tests/msw/handlers.ts`, `tests/setupTests.ts`

**Problem.** 1) ~270 distinct invoke("...") command names in src are matched to the 285 entries of tauri::generate_handler! (src-tauri/src/lib.rs:1201-1525) only by convention; a typo or a removed/renamed command only fails at runtime. 2) Tauri maps snake_case Rust params to camelCase JS keys (and a few commands use explicit camelCase params with #[allow(non_snake_case)], e.g. queryProviderUsage at commands/provider.rs:383-388); a wrong payload key yields a runtime 'missing required key' error. A prototype parser comparing #[tauri::command] signatures with literal invoke payloads found no mismatches today, so the guard can land green. 3) tests/msw/handlers.ts mocks five commands that no longer exist in the backend: import_mcp_from_claude / import_mcp_from_codex (:176-177), select_config_directory (:261), reorder_failover_queue / set_failover_item_enabled (:355-356). 4) tests/setupTests.ts:11 'server.listen({ onUnhandledRequest: "warn" })': a full vitest run prints 18 MSW 'request without a matching handler' warnings (get_installed_skills x14 from SettingsDialog tests, list_profiles x4); those invokes reject silently, so tests pass while exercising error paths nobody intended.

**Proposal.** New tests/ipc/commandContract.test.ts (node:fs, pure parsing): (a) Registered commands: slice src-tauri/src/lib.rs from 'tauri::generate_handler![' to the matching ']', strip // comments, take the last path segment of each entry (expect 285). (b) Rust signatures: for every '#[tauri::command' attribute in src-tauri/src/**/*.rs (268 plain + 17 with rename_all = "camelCase"), read the following 'fn <name>(' with balanced parens; split params at top-level commas (track <>/()/[] depth), drop '#[...]' param attributes, skip params whose type matches /^(tauri::)?(State|AppHandle|Window|WebviewWindow|Webview|ipc::Channel|Channel)\b/; param is optional iff type starts with Option<; JS key = camelCase(name) unless the attribute has rename_all = "snake_case" (none today); already-camelCase names (queryProviderUsage: providerId) stay as is. (c) Frontend calls: in src/**/*.{ts,tsx} (not tests) find /invoke(?:<[^>]*>)?\(\s*["']([A-Za-z0-9_]+)["']/g on whole-file text; if the next non-space char after the name is ',' followed by '{', extract the balanced object literal and its top-level keys (identifier before ':' or shorthand identifier; if a '...spread' is present skip the key checks for that call); non-literal payloads (e.g. invoke("upsert_mcp_server_in_config", payload) in src/lib/api/mcp.ts) only get the name check. Assertions: every invoked name is registered; every literal payload key is a parameter of that command; every required (non-Option) param is present unless the call uses a spread; every '${TAURI_ENDPOINT}/<name>' handler in tests/msw/handlers.ts is a registered command; sanity: >= 270 commands parsed. Unparseable signatures are collected and reported, not failed. MSW: delete the 5 stale handlers (import_mcp_from_claude, import_mcp_from_codex :176-177, select_config_directory :261, reorder_failover_queue, set_failover_item_enabled :355-356); add get_installed_skills -> [] and list_profiles -> []; in tests/setupTests.ts replace onUnhandledRequest: 'warn' with a callback that pushes unhandled 'http://tauri.local/*' URLs into an array (other URLs: console.warn) and add an afterEach that throws listing them, then clears the array.

**Scope amendment (selection chair).** Land early. Once the strict MSW mock is in, every ticket in this phase that adds a command (e.g. APP-09 take_pending_deeplink, FEA-18's export command) must add its default MSW handler and contract entry. CFG-10 removes the legacy MCP command handlers: the contract test must follow the post-CFG-10 command list and must not allowlist removed commands.

**Acceptance criteria.**
- commandContract.test.ts passes; temporarily renaming a command in generate_handler!, or a payload key in src/lib/api/*.ts, makes it fail with file:line and command name
- Full pnpm test:unit run prints zero MSW 'without a matching request handler' warnings for tauri.local, and an unhandled tauri.local invoke in any test now fails that test
- The 5 stale handlers are removed; whole suite still green; pnpm typecheck and pnpm format:check pass

**Test plan.** Implement the contract test and setup change; verify failure modes by temporary edits (rename a handler in tests/msw/handlers.ts, change a payload key in src/lib/api/providers.ts, drop the get_installed_skills handler). Run pnpm test:unit, pnpm typecheck, pnpm format:check.

**Risks.** Rust-signature regex parsing is heuristic; keep it tolerant and report (not fail on) unparseable signatures, with a sanity assertion that at least 270 commands were parsed. Turning unhandled requests into failures may surface hidden test gaps that need extra handlers.

**Review notes.** Both lenses verified: 285 generate_handler! entries, every literal invoke name is registered, 5 stale MSW handlers (handlers.ts:176-177, 261, 355-356) target unregistered commands, and a full vitest run prints exactly 18 unhandled warnings (14x get_installed_skills, 4x list_profiles) so the fail-on-unhandled switch lands green once those handlers exist. Took design lens's detailed parser spec (param-type skip list, Option, rename_all attribute form, spread/non-literal payloads) and evidence lens's corrected command count. Upper end of M (~300-400 lines). QA-20 extends this test file and must land after it.

#### QA-09

**Load Prettier lazily in the usage-script editor instead of bundling ~600 KB into the startup chunk**

- Type: perf · Priority: P2 · Effort: S · Review value 3/5, confidence 5/5 (evidence lens: revise, design lens: revise)
- Batch: B41 (L7_fe) · Status: planned
- Files: `src/components/UsageScriptModal.tsx`, `src/utils/formatUsageScript.ts`, `tests/utils/formatUsageScript.test.ts`

**Problem.** src/components/UsageScriptModal.tsx:19-21 statically imports 'prettier/standalone', 'prettier/parser-babel' and 'prettier/plugins/estree'; they are used only inside handleFormat (:696-718) when the user clicks 'Format'. UsageScriptModal is itself statically imported by src/App.tsx:72, so Prettier lands in the single startup chunk. A production build (vite 7.3, 'vite build') emits one 4,180.63 kB entry chunk (gzip 1,236 kB) and warns 'Some chunks are larger than 500 kB'; sourcemap attribution shows prettier standalone.mjs (78 KB) + plugins/babel.js (327 KB) + plugins/estree.mjs (201 KB) = ~606 KB of source in it - the largest single npm contributor, larger than recharts (573 KB).

**Proposal.** Add src/utils/formatUsageScript.ts exporting 'async function formatUsageScript(code: string): Promise<string>' that does 'const [prettier, babel, estree] = await Promise.all([import("prettier/standalone"), import("prettier/plugins/babel"), import("prettier/plugins/estree")])' and returns (await prettier.format(code, { parser: 'babel', plugins: [babel, estree], semi: true, singleQuote: false, tabWidth: 2, printWidth: 80 })).trim() (cast plugins only if the types require it). Remove the three static prettier imports at UsageScriptModal.tsx:19-21; handleFormat (:696-718) calls formatUsageScript(script.code) and keeps the existing success/error toasts. Do NOT move prettier from devDependencies to dependencies: Vite bundles it either way for this desktop app, and leaving package.json/pnpm-lock.yaml untouched avoids conflicts with QA-13/QA-15/QA-16/QA-17.

**Acceptance criteria.**
- grep -rn 'from "prettier' src returns nothing; only dynamic import("prettier/...") remains in src/utils/formatUsageScript.ts
- pnpm build:renderer emits separate chunk(s) for prettier and the entry chunk (dist/assets/index-*.js) shrinks by at least 300 kB minified versus the baseline measured before the change on the same commit
- Format button behaviour unchanged (helper unit-tested)

**Test plan.** New tests/utils/formatUsageScript.test.ts: formatUsageScript('const a=1') resolves to 'const a = 1;'; formatUsageScript('const = ;') rejects. Run pnpm test:unit, pnpm typecheck, pnpm format:check, pnpm build:renderer (paste before/after entry chunk size in the PR).

**Risks.** First click on Format pays a one-time local dynamic-import cost (negligible). Overlaps App.tsx with nothing (QA-10 may additionally lazy-load UsageScriptModal; both compatible).

**Review notes.** Both lenses revise identically: static prettier imports at UsageScriptModal.tsx:19-21 used only in handleFormat, UsageScriptModal statically imported by App.tsx:72, prettier ~590-606 KB of the single 4,180 kB entry chunk; both dropped the devDependencies->dependencies move (no runtime effect, forces lockfile churn). Took design lens's exact helper/AC (baseline-relative size check). Independent of QA-10 (QA-10 does not lazy-load UsageScriptModal).

#### QA-10

**Code-split the app: lazy-load non-default views, the usage dashboard (recharts) and CodeMirror editors**

- Type: perf · Priority: P2 · Effort: M · Review value 3/5, confidence 4/5 (evidence lens: revise, design lens: revise)
- Batch: B41 (L7_fe) · Status: planned
- Files: `src/App.tsx`, `src/components/settings/SettingsPage.tsx`, `src/components/JsonEditor.tsx`, `src/components/JsonEditorImpl.tsx`, `src/components/MarkdownEditor.tsx`, `src/components/MarkdownEditorImpl.tsx`, `src/components/skills/SkillsPage.tsx`, `src/components/skills/skillsPageHeaderActions.ts`, `tests/components/JsonEditorLazy.test.tsx`, `tests/integration/App.test.tsx`

**Problem.** There is no code splitting at all: grep finds no React.lazy / lazy( / dynamic component import in src, and vite.config.ts:16-19 has no chunking options, so 'vite build' produces one 4,180.63 kB entry chunk (gzip 1,236 kB) that WebKitGTK/WebView2 must parse before first paint. src/App.tsx:60-97 statically imports every view - SettingsPage (:66), UnifiedMcpPanel (:73), PromptPanel (:74), UnifiedSkillsPanel (:80), AgentsPanel (:83), UniversalProviderPanel (:84), SessionManagerPage (:87, pulls flexsearch via useSessionSearch), WorkspaceFilesPanel (:92), OpenClaw panels (:93-95), HermesMemoryPanel (:97) - although the switch at App.tsx:897-968 renders exactly one view at a time. SettingsPage.tsx:51 statically imports UsageDashboard -> UsageTrendChart (recharts, ~573 KB source in the bundle). JsonEditor/MarkdownEditor (CodeMirror: @codemirror/view 458 KB, state 141 KB, language 99 KB, autocomplete 86 KB, commands 79 KB, lezer markdown/javascript/html/css ...) are default-imported by ~17 forms and panels.

**Proposal.** 1) Move getSkillsPageHeaderActions, SKILLS_PAGE_HEADER_ACTIONS and the SkillsPageSource type (SkillsPage.tsx:55-85; no JSX, so a .ts module) to src/components/skills/skillsPageHeaderActions.ts (use 'import type' for SkillsPageHandle to avoid a runtime cycle) and re-export them from SkillsPage.tsx so tests/components/SkillsPageInstall.test.tsx keeps working; App.tsx imports them from the new module. 2) App.tsx: replace the static imports of the non-default views with React.lazy, using '.then(m => ({ default: m.X }))' for named exports: SettingsPage, SkillsPage, UnifiedMcpPanel, PromptPanel, UnifiedSkillsPanel, AgentsPanel, UniversalProviderPanel (from '@/components/universal'), SessionManagerPage, WorkspaceFilesPanel, EnvPanel, ToolsPanel, AgentsDefaultsPanel, HermesMemoryPanel. Keep ProviderList, dialogs, AppSwitcher, toggles, UsageScriptModal and OpenClawHealthBanner eager. Wrap the non-'providers' branches of renderContent() (App.tsx:894-968) in one <Suspense fallback={<ViewFallback/>}> where ViewFallback is a minimal flex-1 placeholder with a Loader2 spinner. Header buttons already use optional chaining on the panel refs (App.tsx:1292-1386), so null refs before load are safe; React.lazy forwards refs to the forwardRef panels. The initial view can be restored from localStorage (App.tsx:162-168), so the fallback must work for any view on first paint. 3) SettingsPage.tsx:51: lazy-load UsageDashboard (the only path to recharts via UsageTrendChart) with its own <Suspense>. 4) git mv src/components/JsonEditor.tsx -> JsonEditorImpl.tsx and MarkdownEditor.tsx -> MarkdownEditorImpl.tsx (exporting their props interfaces); the original paths become thin wrappers: 'const Impl = lazy(() => import("./JsonEditorImpl"))', rendering <Suspense fallback={<div className="rounded-md border" style={{ height }} />}><Impl {...props} /></Suspense>, keeping the default export and props type so the 11 JsonEditor / 5 MarkdownEditor importers and the 4 vi.mock('@/components/JsonEditor') test mocks keep working. These two are the only modules importing @codemirror/*. 5) No manualChunks. Scope note: if the orchestrator also selects FEA-10 (same views + recharts split + helper extraction), drop steps 1-3 here and keep only step 4 (CodeMirror wrappers) with its test.

**Scope amendment (selection chair).** Absorbs FEA-10. Keep all of QA-10 steps 1-4 and ignore QA-10's note to drop steps 1-3 if FEA-10 is selected. From FEA-10:
- implement the Suspense fallback as a reusable src/components/common/ViewFallback.tsx (centered Loader2 spinner), used by App.tsx's view boundary and by SettingsPage's UsageDashboard boundary;
- add an App.test case that renders a lazily loaded non-default view (mocked SettingsPage), including an initial view restored from localStorage on first paint.
FEA-10's dependency on FEA-15 was ordering-only and lapses. Land after this phase's other App.tsx edits (FEA-01, FEA-02, FEA-04, FEA-19) and keep the App.tsx diff to imports and the Suspense wrapper. QA-11's reachability guard must count the new dynamic import() edges.

**Absorbs:** FEA-10

**Acceptance criteria.**
- pnpm build:renderer emits separate chunks for recharts, CodeMirror and the lazy views; the entry chunk (dist/assets/index-*.js) contains neither the string 'recharts-wrapper' nor 'cm-content' (today only JsonEditor.tsx/MarkdownEditor.tsx contain 'cm-content' in src)
- The entry chunk shrinks by at least 800 kB minified (~20%) versus the baseline measured on the same base commit before the change (QA-09's prettier savings are not counted)
- All existing vitest suites pass, including tests/components/SkillsPageInstall.test.tsx and the tests that render SettingsPage directly (tests that query lazily rendered content use findBy*/waitFor)
- pnpm typecheck passes; the public props and default exports of JsonEditor/MarkdownEditor are unchanged

**Test plan.** Add tests/components/JsonEditorLazy.test.tsx that renders the real JsonEditor wrapper (no mock) and awaits the CodeMirror DOM ('.cm-editor') via findBy/waitFor. Adjust tests/integration/App.test.tsx only if a view it opens becomes lazy. Run pnpm test:unit, pnpm typecheck, pnpm format:check, pnpm build:renderer (paste a before/after chunk table into the PR).

**Risks.** Brief Suspense fallback on first navigation to a view (local disk, typically <50 ms). App.tsx is a 1.7k-line hotspot that other areas' tickets also edit - keep the diff limited to imports and the Suspense wrapper. If QA-09 has not landed, prettier remains in the entry chunk via UsageScriptModal (independent). CROSS-AREA: FEA-10 duplicates steps 1-3.

**Review notes.** Both lenses revise and agree: no React.lazy anywhere, App.tsx:60-97 static view imports while one view renders, SettingsPage.tsx:51 -> UsageDashboard -> recharts, CodeMirror only via JsonEditor/MarkdownEditor. Conflicts resolved: size AC - evidence lens measured with a sourcemap that '>=40%' is unreachable and estimated ~800 kB movable; design lens proposed >=1,000 kB; evidence wins on facts (>=800 kB) combined with design lens's marker-string checks (reconciler verified 'cm-content' occurs only in the two editor files). SkillsPage: evidence lens's helper extraction made mandatory (reconciler verified the helper has no JSX -> .ts) so SkillsPage can be split. Added FEA-10's localStorage initial-view note. QA-11's reachability guard must follow the new dynamic imports.

#### QA-11

**Delete 15 unreferenced frontend modules (~1.9k LOC) and add a module-reachability guard test**

- Type: refactor · Priority: P2 · Effort: M · Review value 2/5, confidence 5/5 (evidence lens: revise, design lens: accept)
- Batch: B46 (final) · Status: planned
- Files: `src/components/ColorPicker.tsx`, `src/components/icons/TerminalIcons.tsx`, `src/components/mode-toggle.tsx`, `src/components/prompts/PromptFormModal.tsx`, `src/components/providers/HealthStatusIndicator.tsx`, `src/components/proxy/CircuitBreakerConfigPanel.tsx`, `src/components/skills/RepoManager.tsx`, `src/components/usage/DataSourceBar.tsx`, `src/components/usage/RequestDetailPanel.tsx`, `src/config/iconInference.ts`, `src/hooks/useDebouncedValue.ts`, `src/hooks/useProxyConfig.ts`, `src/lib/schemas/common.ts`, `src/lib/schemas/mcp.ts`, `src/lib/schemas/settings.ts`, `tests/repo/moduleReachability.test.ts`

**Problem.** An import-graph walk from src/main.tsx plus all test files (resolving '@/', relative paths and index files; there is no import.meta.glob in src) shows 15 modules nothing imports: ColorPicker.tsx (79 lines), icons/TerminalIcons.tsx (190), mode-toggle.tsx (25), prompts/PromptFormModal.tsx (164; superseded by PromptFormPanel imported at prompts/PromptPanel.tsx:8), providers/HealthStatusIndicator.tsx (51), proxy/CircuitBreakerConfigPanel.tsx (356), skills/RepoManager.tsx (202; RepoManagerPanel is the live one), usage/DataSourceBar.tsx (125), usage/RequestDetailPanel.tsx (324), config/iconInference.ts (77), hooks/useDebouncedValue.ts (16), hooks/useProxyConfig.ts (48; duplicates useProxyConfig in src/lib/query/proxy.ts:137), lib/schemas/common.ts (98), lib/schemas/mcp.ts (42), lib/schemas/settings.ts (80) - 1,877 lines. They still cost maintenance (PromptFormModal and HealthStatusIndicator were edited by sweeping commits 1c0ee0c and 0603954), they contain hardcoded Chinese strings that pollute i18n audits, and tsc's noUnusedLocals cannot detect unreferenced files.

**Proposal.** Delete the 15 files. Add tests/repo/moduleReachability.test.ts: roots = src/main.tsx plus every *.test.{ts,tsx} under src and tests; follow static 'import ... from', 'export ... from', side-effect 'import "..."' and dynamic import('...') specifiers (so QA-10 lazy chunks count); resolve '@/' -> src/, relative paths, extension probing (.ts, .tsx, .js, .json, .css and asset files) and index.{ts,tsx}; ignore bare package specifiers. Assert every src/**/*.{ts,tsx} except *.d.ts and *.test.* is reachable, with an ALLOW_UNREACHABLE array (initially empty) for intentional exceptions; the failure lists the unreachable files. Coordination: if FEA-17 (wire up RequestDetailPanel) is selected, do NOT delete src/components/usage/RequestDetailPanel.tsx; put it in ALLOW_UNREACHABLE with reason 'wired by FEA-17' (remove the entry once FEA-17 lands). If FEA-14 / FEP-19 are also selected, they must drop their deletions that overlap this ticket (FEA-14: ColorPicker, mode-toggle, PromptFormModal, CircuitBreakerConfigPanel, RepoManager, DataSourceBar, hooks/useProxyConfig; FEP-19: schemas/{common,mcp,settings}, iconInference, HealthStatusIndicator) - this ticket owns dead-file deletion and the guard; the AC count of 15 shrinks accordingly.

**Scope amendment (selection chair).** Absorbs FEA-14 and FEP-19. This ticket owns all dead-frontend deletions plus tests/repo/moduleReachability.test.ts, which must follow dynamic import() so QA-10's lazy chunks count.
(1) Do NOT delete src/components/usage/RequestDetailPanel.tsx; FEA-17 wires it up. If FEA-17 has not landed, list it in ALLOW_UNREACHABLE with reason 'wired by FEA-17'. Delete the other 14 listed files, including hooks/useDebouncedValue.ts, since FEA-11 is not in this phase.
(2) From FEP-19: also delete src/components/providers/forms/hooks/useCustomEndpoints.ts and its re-export in forms/hooks/index.ts.
(3) From FEA-14, landing after FEA-04:
- In src/lib/query/proxy.ts, remove the dead exports useProxyStatus, useIsProxyRunning, useIsLiveTakeoverActive, useStartProxyServer, useStopProxyServer, useSwitchProxyProvider and useProxyConfig.
- Switch ProxyPanel.tsx:51 from useProxyTakeoverStatus (2 s polling) to takeoverStatus from src/hooks/useProxyStatus.ts, then delete useProxyTakeoverStatus.
- In src/lib/query/failover.ts, remove useResetCircuitBreaker but KEEP useCircuitBreakerStats, which SVP-19 wires up.
- In src/lib/query/usage.ts, remove useUsageSummary and useProviderLimits (and usageKeys.limits if it is then unused), but keep useRequestDetail, which FEA-17 uses.
- In src/hooks/useGlobalProxy.ts, remove useUpstreamProxyStatus.
- In src/main.tsx, remove the configLoadError listener that is never emitted; keep handleConfigLoadError for the get_init_error path.
- In tests/integration/App.test.tsx, remove the stale @/components/mcp/McpPanel vi.mock.

**Absorbs:** FEA-14, FEP-19

**Acceptance criteria.**
- The 15 files are gone; pnpm typecheck, pnpm test:unit and pnpm build:renderer pass
- Before deletion the new test reports exactly these 15 files; afterwards it is green
- Adding a new unimported .tsx under src makes moduleReachability.test.ts fail naming the file; a module reachable only through import('...') is not flagged

**Test plan.** Implement the reachability test; run it before deletion (expect exactly these 15) and after (green). Run pnpm test:unit, pnpm typecheck, pnpm format:check, pnpm build:renderer.

**Risks.** Low: none of the files is referenced (both lenses re-verified with independent import-graph walks); i18n keys only used by them become unused (not enforced by QA-07). usage.unpriced remains used by RequestLogTable.tsx:280 (QA-05). The reachability test must follow dynamic import() so QA-10's lazy modules are not flagged.

**Review notes.** Both lenses independently walked the import graph (static, re-export, dynamic, vi.mock) and found exactly these 15 unreachable modules (~1.9k lines); live replacements exist. Took design lens's resolver spec (side-effect imports, test roots, extension probing) and evidence lens's cross-area coordination (FEA-14/FEP-19 overlapping deletions, FEA-17 resurrecting RequestDetailPanel). Value 2: zero-risk cleanup plus a cheap guard.

#### QA-12

**Remove unused Rust dependencies (tower-http 0.5, http-body, objc2 0.5, objc2-app-kit 0.2) and replace once_cell with std**

- Type: refactor · Priority: P2 · Effort: S · Review value 2/5, confidence 5/5 (evidence lens: accept, design lens: accept)
- Batch: B27 (L2_pxc_app) · Status: planned
- Files: `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/src/provider_defaults.rs`, `src-tauri/src/tray.rs`, `src-tauri/src/proxy/http_client.rs`, `src-tauri/src/commands/misc.rs`

**Problem.** src-tauri/Cargo.toml:53 'tower-http = { version = "0.5", features = ["cors"] }' has zero references (grep tower_http / CorsLayer), and Cargo.lock shows tower-http 0.5.2 is depended on only by cc-switch while reqwest uses 0.6.8 - a whole duplicate crate compiled for nothing. :58 'http-body = "1"' has zero references (only http-body-util is used). :100-101 macOS-only 'objc2 = "0.5"' and 'objc2-app-kit = { version = "0.2", features = ["NSColor"] }' have zero references (no objc2/NSColor in src) and pull a second objc2 0.5 / objc2-foundation 0.2 / block2 0.5 / objc2-core-data/-core-image/-metal/-quartz-core 0.2 tree next to the 0.6/0.3 versions Tauri already uses (Cargo.lock: objc2 0.5.2 <- cc-switch, block2, objc2-app-kit 0.2.2 ...). :74 'once_cell' is used in only 4 files (provider_defaults.rs:1, tray.rs:5, proxy/http_client.rs:6, commands/misc.rs:6) while 46 other sites already use std LazyLock/OnceLock (rust-version 1.85 >= 1.80). :114 duplicates 'tempfile = "3"' in dev-dependencies although it is already a normal dependency at :71 (used by database/backup.rs:14).

**Proposal.** Delete tower-http, http-body, objc2, objc2-app-kit and once_cell from [dependencies]/[target...] and tempfile from [dev-dependencies]. Replace once_cell::sync::Lazy with std::sync::LazyLock and once_cell::sync::OnceCell with std::sync::OnceLock (same API: get_or_init / get / set). Keep tower 0.4 (used for tower::Service at proxy/server.rs:190). Let 'cargo check' rewrite Cargo.lock (removals only; no network needed).

**Acceptance criteria.**
- cargo check / cargo clippy -- -D warnings / cargo test pass on Linux
- Cargo.lock no longer contains tower-http 0.5.2, objc2 0.5.2, objc2-app-kit 0.2.2 or objc2-foundation 0.2.2; no other version changes
- grep -rn once_cell src-tauri/src returns nothing

**Test plan.** No new tests needed (pure dependency hygiene); run cd src-tauri && cargo fmt --check && cargo check && cargo clippy -- -D warnings && cargo test. macOS compile is covered by the existing macos-latest CI job (nothing references the removed crates).

**Risks.** Very low. once_cell remains a transitive dependency; LazyLock semantics match Lazy. Cargo.toml also edited by QA-03 (tauri features line) - trivial merge.

**Review notes.** Both lenses accept with Cargo.lock reverse-dependency checks: tower-http 0.5.2, http-body, objc2 0.5 / objc2-app-kit 0.2 tree exist only because of cc-switch's unused direct deps; once_cell used in exactly 4 files with only Lazy/OnceCell get/set; duplicate tempfile dev-dep; tower 0.4 still needed. Unchanged. Serialize with QA-03 (Cargo.toml/Cargo.lock); commands/misc.rs also touched by QA-19 (different function).

#### QA-14

**Harden CI: build the renderer, run clippy on all targets, enforce --locked, and use .node-version**

- Type: dx · Priority: P2 · Effort: M · Review value 3/5, confidence 4/5 (evidence lens: accept, design lens: revise)
- Batch: B30 (L6_syn_app) · Status: planned
- Files: `.github/workflows/ci.yml`, `.github/workflows/release.yml`, `src-tauri/tests/*.rs (clippy fixes only)`, `src-tauri/src/** #[cfg(test)] modules (clippy fixes only)`

**Problem.** (1) The frontend job (.github/workflows/ci.yml:44-54) runs typecheck, format:check and unit tests but never 'vite build', so bundling-only failures (unresolvable asset import, PostCSS/Tailwind errors, Rollup-only errors, broken dynamic imports from code splitting) are first discovered by release.yml at release time. (2) ci.yml:102 'cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings' lints only lib/bin targets; the 7.7k lines of integration tests in src-tauri/tests/*.rs and all #[cfg(test)] modules are never linted. (3) Neither clippy (:102) nor 'cargo test' (:105) uses --locked, so a Cargo.toml change without a matching committed Cargo.lock passes CI by silently re-resolving (the pnpm side already uses --frozen-lockfile, :45). (4) CI and release use 'node-version: "20"' (ci.yml:24, release.yml:38) while the repo pins 22.12.0 in .node-version - dev/CI drift.

**Proposal.** 1) ci.yml frontend job: add a 'Build renderer' step running 'pnpm build:renderer' after 'Unit tests'. 2) ci.yml backend job: change Clippy to 'cargo clippy --manifest-path src-tauri/Cargo.toml --locked -- -D warnings' on all OSes, and add a Linux-only step (if: runner.os == 'Linux') 'cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --locked -- -D warnings' - Windows/macOS-only test code cannot be linted/fixed from the Linux container, so --all-targets is only enforced where it can be verified. Fix the warnings it surfaces in test code (start with 'cargo clippy --fix --all-targets --allow-dirty', then hand-fix; if a lint is noise in tests, add a narrowly scoped #[allow(clippy::<lint>)] on the test module with a comment). 3) 'cargo test --manifest-path src-tauri/Cargo.toml --locked'. 4) Replace 'node-version: "20"' with 'node-version-file: .node-version' in ci.yml:24 and release.yml:38.

**Scope amendment (selection chair).** Land early, so the renderer build, clippy --all-targets and --locked guard the other 99 tickets. The build:renderer step also verifies QA-09/QA-10 lazy chunks, and --locked catches lockfile drift from QA-12. Enforce --all-targets only on the Linux leg.
Keep test-code clippy fixes mechanical: run cargo clippy --fix first, then add a narrowly scoped #[allow] with a comment for test-only noise. Rebase over QA-18's src-tauri/tests/support.rs changes instead of rewriting them.

**Acceptance criteria.**
- cd src-tauri && cargo clippy --all-targets --locked -- -D warnings passes on Linux
- cargo test --locked and cargo fmt --check pass; pnpm build:renderer passes
- Both workflow files parse as YAML and read Node from .node-version; the Windows/macOS matrix legs run clippy without --all-targets
- Clippy fixes in test code are behaviour-preserving (no assertions removed or weakened)

**Test plan.** Locally: cd src-tauri && cargo clippy --all-targets --locked -- -D warnings && cargo test --locked && cargo fmt --check; pnpm build:renderer; pnpm test:unit. Validate YAML with python3 -c 'import yaml,sys;[yaml.safe_load(open(p)) for p in sys.argv[1:]]' .github/workflows/ci.yml .github/workflows/release.yml.

**Risks.** The number of clippy findings in test code is unknown until run (could push the diff past 400 lines; mechanical --fix output keeps it reviewable). CI time grows by the renderer build and a test-target clippy on Linux. --locked fails CI if a future PR edits Cargo.toml without committing Cargo.lock (intended). clippy.toml from QA-19 applies to --all-targets too (no test code calls dirs::home_dir today), and clippy fixes may touch src-tauri/tests/support.rs (QA-18) - trivial rebases.

**Review notes.** Both lenses verified ci.yml:44-54 never builds the renderer, clippy at :102 lints lib/bin only, no --locked on :102/:105, Node '20' vs .node-version 22.12.0; evidence lens confirmed Cargo.lock is in sync (cargo tree --locked --offline) and vite build works (~10 s). Took design lens's proposal restricting --all-targets to the Linux leg (Windows/macOS-only test code cannot be fixed or verified in this container) and its behaviour-preservation AC. Number of test-code clippy findings is unknown (confidence 4).

#### QA-18

**Make Rust integration-test HOME isolation per-process and neutralize env vars that redirect app dirs**

- Type: test · Priority: P1 · Effort: S · Review value 4/5, confidence 5/5 (evidence lens: revise, design lens: revise)
- Batch: B30 (L6_syn_app) · Status: planned
- Files: `src-tauri/tests/support.rs`

**Problem.** src-tauri/tests/support.rs:8-23 ensure_test_home() uses a fixed path 'std::env::temp_dir().join("cc-switch-test-home")' and remove_dir_all()s it on first use in every test process. All 10 integration-test binaries that include support.rs share that path, so any two concurrent test processes (two worktrees or CI jobs on one machine, re-running 'cargo test' while another run is active, or cargo-nextest which runs each test as its own process) wipe each other's live HOME mid-test -> flaky failures. It also only overrides HOME/USERPROFILE/CC_SWITCH_TEST_HOME, not variables that redirect app directories outside HOME: HERMES_HOME (src-tauri/src/hermes_config.rs:58), OPENCODE_DB and XDG_DATA_HOME (src-tauri/src/opencode_config.rs:53,69; session_manager/providers/opencode.rs:16-20). A developer with HERMES_HOME set runs integration tests against their real Hermes config; the lib unit-test helper already guards against exactly this (hermes_config.rs:1157-1176, test with_test_home_neutralizes_hermes_env_vars at :2410) but the integration support module does not. reset_test_fs() (:27-53) cleans .claude/.codex/.cc-switch/.gemini/.grok/.config/.openclaw/profiles but not .hermes (default Hermes dir) or .local (OpenCode data under ~/.local/share/opencode), so state leaks between tests inside one binary. On Windows (CI runs windows-latest) the default Hermes dir is derived from LOCALAPPDATA (hermes_config.rs default_hermes_dir -> windows_local_hermes_dir), which the support module also leaves untouched, while the lib helper (hermes_config.rs:1157-1176) neutralises it.

**Proposal.** In src-tauri/tests/support.rs ensure_test_home(): use 'std::env::temp_dir().join(format!("cc-switch-test-home-{}", std::process::id()))'; inside the OnceLock init also std::env::remove_var("HERMES_HOME"), remove_var("OPENCODE_DB"), remove_var("XDG_DATA_HOME") and, under #[cfg(windows)], remove_var("LOCALAPPDATA") (default Hermes dir on Windows is %LOCALAPPDATA%\hermes - hermes_config.rs:69-75; this mirrors the lib helper at hermes_config.rs:1157-1176). Add ".hermes" and ".local" to the reset_test_fs() list (and "AppData" under cfg(windows)). Add 'pub fn test_home_is_isolated()'-style assertions in a new small test in an existing integration file (e.g. tests/app_type_parse.rs or hermes_roundtrip.rs): after ensure_test_home(), HOME and CC_SWITCH_TEST_HOME point to a directory whose name ends with the current pid, and HERMES_HOME/OPENCODE_DB/XDG_DATA_HOME are unset. (Edition 2021: set_var/remove_var are safe calls.)

**Acceptance criteria.**
- Two concurrent 'cargo test --test provider_commands' processes both pass
- HERMES_HOME=/tmp/should-not-be-touched XDG_DATA_HOME=/tmp/xdg-should-not-be-touched cargo test --test hermes_roundtrip --test provider_service leaves both directories absent/untouched
- All integration tests still pass on Linux; cargo clippy --all-targets -- -D warnings and cargo fmt --check pass

**Test plan.** Add the env/home assertion test; run cd src-tauri && cargo test --tests, plus two parallel invocations of one test binary; cargo clippy --all-targets -- -D warnings; cargo fmt --check.

**Risks.** Per-pid directories are left in the temp dir after runs (same as today's single dir; a recycled pid's stale dir is wiped on init). Should land EARLY in the implementation phase: parallel worktrees on one machine share /tmp, so concurrent 'cargo test' runs currently wipe each other's HOME. src-tauri/tests files may also receive clippy-only edits from QA-14.

**Review notes.** Both lenses verified support.rs:7-24 (fixed temp_dir()/cc-switch-test-home remove_dir_all'd by every process), missing HERMES_HOME/OPENCODE_DB/XDG_DATA_HOME neutralisation, and reset list lacking .hermes/.local; both added Windows LOCALAPPDATA neutralisation mirroring hermes_config.rs:1157-1176. Took design lens's concrete proposal/AC and evidence lens's problem text; reconciler corrected the binary count to 10 (grep 'mod support'). Raised to P1/value 4 per evidence lens: the upcoming multi-worktree implementation phase runs concurrent cargo test processes on one machine, which is exactly the collision scenario.

## Backlog for the following phase (accepted, not scheduled)

These 82 tickets passed cross-review but were not selected for this phase (full specs are retained in the planning data). Notable deferrals and reasons:

- **PXC-16** — Value 3, confidence 3; one vote (selector 1 picked it, selector 2 had it as an alternate). It edits forward_with_retry_inner, response_processor and handlers.rs stream sites, which 7 selected PXC tickets also edit. Its breaker-reporting design was contested by the reviewers. Its prerequisites PXC-17 and PXC-10 are selected, so it can lead the next phase.
- **PXC-19** — Value 3, confidence 4; one vote. Wide but mechanical: about 29 UpstreamError sites across 5 files. It reworks the same forward() error branch as PXC-18, PXC-01 and PXC-11. Best done after those land.
- **PXT-04** — Value 3, confidence 3; one vote. It is the next link in the single async_stream chain (PXT-R1 -> 01 -> 02 -> 03), which must be serial. Deferred to keep that chain at 4 steps. PXT-10 carries an amendment so its fixtures do not assume PXT-04's ordering.
- **PXT-09** — A Gemini thinking feature: value 3, confidence 3, one vote. It depends on PXT-07, which is itself confidence 3 and lands this phase. Do it after PXT-07 has settled.
- **DB-07** — The only P1 left out besides the absorbed i18n tickets: perf, value 3, confidence 3, one vote. It is a shared session-usage writer built on top of DB-06 and DB-08, which are both selected. Deferred so those two correctness fixes land first without being merged into a refactor.
- **APP-19** — A Linux deep-link .desktop re-registration fix: value 3, confidence 4, one vote. It edits the lib.rs setup next to APP-09 and APP-08, both selected. A good next-phase pick.
- **SYN-15** — Value 3, confidence 4, zero votes, but an alternate for two selectors. It needs CFG-12's prompt backfill helper, so it should follow CFG-12.
- **CFG-09** — MCP upsert validation: value 3, confidence 4, one vote. It overlaps selected work in the MCP and skills area (CFG-10, SYN-02, SYN-04).
- **SYN-03** — A rollback for skill storage migration: value 3, confidence 4, one vote. It is a rare path, and the selected SYN fixes cover the commoner data-loss paths.
- **APP-14** — A session metadata cache: perf, value 3, confidence 3, one vote. It should follow APP-13's reader fix.
- **FEA-20** — An accessibility pass: value 3, confidence 4, zero votes. It touches about 23 files and would conflict with most frontend tickets.
- **QA-16** — dx, value 3. A vitest major upgrade plus lockfile churn needs registry access, and it would destabilise the test runner mid-phase. QA-14 was chosen as the phase's dx ticket instead.
- **QA-19** — dx, value 3. It touches 10 backend files that CFG, SVP and APP tickets also edit. QA-18 already covers the main test HOME-isolation risk.
- **SVP-15** — A takeover dead-path and dedupe refactor that must land after every SVP takeover fix. Its hard dependency SVP-10 is not selected.
- **SVP-16** — Splits services/proxy.rs. It depends on 11 tickets, including the unselected SVP-10, SVP-11, SVP-15 and SVP-18. This mechanical move must be the last edit to the file, so it goes in the next phase.
- **SVP-17** — Splits provider/mod.rs. It depends on SVP-11, SVP-14 and SVP-18, none of which are selected. Same next-phase reasoning as SVP-16.
- **FEP-18** — A shared providerCredentials util plus an OpenClaw/Hermes endpoint fix: value 3, one vote. It should be ordered before FEP-15's extractor work in a later phase.
- **CFG-05** — Preserves MCP writer order and skips no-op writes: value 3, one vote. It follows CFG-04, which is selected.
- **CFG-16** — OpenCode write ordering and locking: value 3, one vote. It shares a lock closure with CFG-08, which is selected, so it should follow CFG-08.
- **SYN-01** — Hardens skill ZIP extraction: security, value 3, confidence 3, zero votes. It builds on SYN-02 and SYN-19, both selected, so it is ready for the next phase.

| ID | Type | Pri | Title |
|---|---|---|---|
| PXC-03 | security | P2 | Enforce a real request-body size limit and return 400/413 (not 500) for unreadable or malformed client bodies |
| PXC-04 | security | P3 | Cap decompressed size in content_encoding to stop decompression bombs on request and response bodies |
| PXC-08 | perf | P2 | Stop the SSE usage collector from parsing and retaining every chunk for OpenAI, Codex and Gemini streams |
| PXC-09 | perf | P2 | Remove redundant deep clones of the request body and provider list on the proxy hot path |
| PXC-12 | refactor | P2 | Deduplicate handlers.rs: merge the Responses/compact handlers, share timeout and response-builder helpers, and fix quadratic tool-argument concatenation |
| PXC-13 | refactor | P2 | Unify usage-row writing, honor enable_logging for failed requests, and move request-log INSERTs to the blocking pool |
| PXC-14 | perf | P3 | Avoid redundant proxy_config reads per request and skip the INSERT re-seed for app types without a proxy_config row |
| PXC-15 | fix | P3 | Bound the circuit-breaker error-rate window so the error-rate threshold reflects recent traffic |
| PXC-16 | fix | P2 | Report mid-stream upstream errors and stream timeouts to the circuit breaker and provider health |
| PXC-19 | fix | P2 | Forward Retry-After, rate-limit and request-id headers on upstream error responses |
| PXC-20 | dx | P3 | Remove dead proxy modules and functions (response_handler, ProxySession, HandlerConfig, ApiType, unused helpers) |
| PXT-04 | fix | P2 | Preserve tool-call identity and emit tool_use content blocks in monotonic index order in the Chat→Anthropic stream |
| PXT-09 | feature | P2 | Support thinking on the Gemini Native bridge: map Anthropic thinking to thinkingConfig and Gemini thought parts to thinking blocks |
| PXT-12 | fix | P2 | Stop re-copying accumulated text in anthropic_sse_to_message_value and merge every message_delta usage field |
| PXT-15 | refactor | P3 | Introduce a shared Anthropic SSE event builder module and migrate streaming.rs and streaming_gemini.rs to it |
| PXT-17 | feature | P3 | Split inline <think> blocks into Anthropic thinking on the Claude openai_chat bridge (stream and non-stream) |
| PXT-18 | perf | P3 | Make SSE framing cheaper: zero-alloc strip_sse_field, single-pass delimiter search in take_sse_block, and a borrowed block iterator for whole-body SSE aggregators |
| SVP-09 | fix | P3 | Make AppState cloneable and stop post-import sync from running against a detached ProxyService |
| SVP-10 | fix | P2 | Stop the proxy server again when enabling takeover fails and no other app is taken over |
| SVP-11 | fix | P2 | Capture in-app Claude settings edits into common config before a takeover hot switch rewrites settings.json |
| SVP-12 | fix | P3 | Fix wrong-language backend errors: usage-script errors for ja users and Chinese-only proxy/failover command errors |
| SVP-14 | perf | P2 | Persist provider drag-sort with one targeted UPDATE transaction instead of full-row rewrites of every provider |
| SVP-15 | refactor | P2 | Delete the dead start_with_takeover bulk path and dedupe takeover URL/env/token helpers in services/proxy.rs |
| SVP-16 | refactor | P2 | Turn services/proxy.rs into a directory module: move the 4K-line test module out and extract the pure Claude takeover projection |
| SVP-17 | refactor | P2 | Split services/provider/mod.rs: move the 1.8K-line inline test module out and extract common-config, validation and universal-provider submodules |
| SVP-18 | refactor | P3 | Remove dead provider/proxy code: unused icon map, extract_credentials, non-persisting update_endpoint_last_used, and the uncalled update_proxy_config command chain |
| DB-07 | perf | P1 | Write Claude/Codex session-usage imports per file in one transaction through a shared writer |
| DB-12 | refactor | P2 | Extract a UsageScope SQL-clause builder shared by the usage aggregate and log queries |
| DB-14 | perf | P2 | Load provider endpoints with one query and index provider_endpoints(app_type, provider_id) |
| DB-15 | perf | P3 | Make app_type filters index-friendly and drop unused proxy_request_logs indexes |
| CFG-05 | fix | P2 | Claude/Gemini MCP writers: preserve mcpServers order, skip no-op writes, share JSON helpers |
| CFG-06 | perf | P3 | Batch MCP projection for Claude/Gemini/Codex: one read-modify-write per app and per-server error isolation |
| CFG-09 | fix | P2 | Validate MCP server id and spec structure in McpService::upsert_server (covers deeplink imports) |
| CFG-11 | refactor | P3 | Deduplicate MCP import plumbing: shared merge helper, generic McpService::import_from(app) and a startup loop |
| CFG-15 | fix | P2 | Stop key-order churn in Hermes/OpenClaw typed sections (HashMap -> IndexMap) and close the OpenClaw read-modify-write race |
| CFG-16 | fix | P2 | OpenCode config writes: stop alphabetizing opencode.json, serialize read-modify-write with a lock, skip no-op writes |
| CFG-20 | fix | P3 | Common-config snippets must be JSON objects; fix zh-TW users getting Simplified Chinese validation errors |
| APP-03 | refactor | P2 | Split commands/misc.rs (step 1): extract terminal launching into commands/misc/terminal.rs and dedupe terminal selection |
| APP-10 | security | P2 | Validate endpoints, homepage and usage base URL that come from deep-link config payloads |
| APP-12 | security | P3 | Harden deep-link skill repo/branch validation, cap URL size, and build requests with ..Default::default() |
| APP-14 | perf | P2 | Cache parsed session metadata by (path, size, mtime) so reopening the session manager does not re-read thousands of files |
| APP-16 | perf | P2 | Stop holding the Copilot/Codex auth-manager write lock across network calls in auth commands |
| APP-17 | fix | P2 | Keep the app alive when the log file target or the tray cannot be initialized during setup |
| APP-18 | refactor | P2 | Centralize and serialize tray menu rebuilds; publish submenu handles only for the installed menu |
| APP-19 | fix | P2 | Re-register the Linux deep-link .desktop handler when its Exec path no longer matches the running binary/AppImage |
| APP-20 | refactor | P2 | Extract first-launch imports from the lib.rs setup closure into startup::run_first_launch_imports with timing and an integration test |
| SYN-01 | security | P2 | Harden skill ZIP extraction: download/extract size and entry caps, symlink self-recursion guard, contained paths, extraction on the blocking pool |
| SYN-03 | fix | P2 | Roll back skill storage migration on a failed move instead of switching the SSOT location |
| SYN-09 | perf | P3 | Build/apply sync snapshots on the blocking pool and cache the hostname fallback for the device name |
| SYN-11 | fix | P3 | S3: sign the AWS-encoded canonical URI and remove the authorization-header unwrap in SigV4 signing |
| SYN-12 | feature | P3 | S3: surface S3 error codes and auto-correct clock skew (RequestTimeTooSkewed) |
| SYN-13 | refactor | P3 | Extract a shared JSON-fetch helper for balance queries, truncate HTTP error bodies, and unit-test the balance parsers |
| SYN-14 | test | P3 | Unit-test subscription credential/usage parsing and make Gemini tier order deterministic |
| SYN-15 | fix | P2 | Profile apply: deactivate the active prompt when the target project captured 'no prompt' |
| SYN-16 | fix | P3 | Parse oh-my-openagent JSONC with json5 so trailing commas no longer break import |
| SYN-17 | security | P2 | Remove unused IPC commands that hand raw GitHub Copilot tokens to the webview |
| SYN-20 | perf | P3 | WebDAV transport: cache ensured remote directories and retry transient failures of idempotent requests |
| FEP-06 | perf | P2 | Stop ProviderForm from loading other apps' common-config snippets and provider lists |
| FEP-09 | refactor | P2 | Extract a shared useModelFetch hook (with stale-response guard) and stable row keys for per-app model lists |
| FEP-10 | refactor | P2 | Extract ProviderKeyField component and providerKey helpers from ProviderForm's triplicated OpenCode/OpenClaw/Hermes blocks |
| FEP-11 | refactor | P2 | Extract ProviderForm's meta construction and managed-auth detection into tested pure helpers |
| FEP-13 | refactor | P3 | Resolve presets by entry id via a preset registry and collapse the six useApiKeyLink calls |
| FEP-14 | refactor | P2 | Extract useCodexCatalogRows hook and CodexModelCatalogEditor from CodexFormFields with direct tests for the parent/child sync |
| FEP-16 | perf | P2 | Make provider drag reordering optimistic (plus ja-JP collation for the name tie-break) |
| FEP-18 | fix | P2 | Create shared providerCredentials util and fix 'no endpoint configured' on OpenClaw/Hermes/OpenCode cards |
| FEP-20 | fix | P2 | Accessibility pass: preset selection state, expand toggle state, real disabled semantics and missing labels in provider UI |
| FEA-05 | fix | P2 | Keep unsaved Hermes memory edits when switching between Memory and User tabs |
| FEA-06 | fix | P2 | Add Hermes to the session manager provider filter and show a proper label in its tooltip |
| FEA-07 | fix | P2 | Treat Hermes config-dir changes like other apps in settings save (sanitize + live re-sync) |
| FEA-08 | perf | P2 | Throttle and narrow usage-dashboard invalidations; dedupe profile-apply invalidations |
| FEA-11 | perf | P2 | Replace the heavy FlexSearch 'full' index for session search with a debounced substring matcher |
| FEA-12 | perf | P2 | Virtualize the session list when it exceeds a threshold |
| FEA-15 | refactor | P2 | Extract App.tsx event bridges and window-chrome effects into hooks and fix the onResized listener leak |
| FEA-16 | refactor | P3 | Introduce an app capability registry to replace scattered per-app conditionals and label chains |
| FEA-20 | fix | P2 | Give icon-only buttons accessible names and make hover-only actions keyboard reachable, with a static guard test |
| QA-03 | security | P3 | Trim unused webview plugin permissions and remove the unused asset protocol |
| QA-13 | dx | P3 | Remove unused npm dependencies and the broken, destructive icon scripts |
| QA-15 | dx | P3 | Extend Prettier format/format:check to tests/ and root config files and reformat the 14 drifted files |
| QA-16 | dx | P2 | Align vitest with Vite 7, typecheck the build-config project, and enable noImplicitReturns/noImplicitOverride |
| QA-17 | dx | P3 | Fix contributor-facing drift: CONTRIBUTING (pnpm lint, i18n paths, Node version, command naming), broken labeler globs, engines field, version-sync test |
| QA-19 | dx | P3 | Forbid direct dirs::home_dir() via clippy disallowed-methods and route all callers through config::get_home_dir()/try_get_home_dir() |
| QA-20 | refactor | P3 | Remove dead Tauri commands and the dead proxy/providers/models module hidden behind #![allow(dead_code)] |

## Rejected in cross-review

| ID | Title | Reason |
|---|---|---|
| PXT-14 | Stop re-parsing every Responses SSE event in the Codex chat-history recorder | Lenses disagreed; checked codex_chat_history.rs:367-445. The claim is accurate (inspect_sse_block parses every Responses event although it only acts on /response/id, output_item.done and completed), but each skipped parse is a ~150-byte JSON (~1-2 us) on a network-bound stream, i.e. a few ms over a  |
| PXT-16 | Split the 1,260-line Responses→Anthropic stream function into a ResponsesToAnthropicState with per-event handlers | Both lenses verified the evidence (create_anthropic_sse_stream_from_responses spans streaming_responses.rs:293-1546, 7 message_start constructions, repeated close-text-block code) but rejected it: an L-sized behaviour-preserving rewrite of ~1,250 lines, far beyond the ~400 changed-line budget, chain |
| SVP-03 | Harden ProxyService::update_config restart: keep the old listener when the new bind fails and re-point every taken-over app even if one fails | Both lenses reject: the flaws in ProxyService::update_config (proxy.rs:3033-3123) are real but unreachable from the product. Its only caller is the legacy update_proxy_config command (commands/proxy.rs:79-84) whose frontend wrappers (src/hooks/useProxyConfig.ts:14, src/lib/query/proxy.ts:137) are ne |
| DB-11 | Refuse a newer-schema database before create_tables mutates it, and take the pre-migration backup first | Lenses disagreed (evidence reject, design accept). I checked lib.rs:418-450: Database::stored_user_version_exceeds_supported(&db_path) is called BEFORE Database::init with a comment that it must precede create_tables' DROP/ALTER, and shows the db_version_too_new recovery screen without opening the D |
| DB-17 | Move built-in model pricing seed/repair tables out of schema.rs into a data module | Lenses disagreed (evidence accept value 2, design reject). Decided reject: facts are accurate (seed/repair tables span schema.rs:1516-2743), but converting ~200 positional tuples into structs and moving ~1,230 lines is a >2,000-line diff far beyond the one-sitting budget, carries exactly the misorde |
| DB-18 | Export filtered request logs to CSV from the Usage dashboard | Cross-area DUPLICATE of FEA-18 ('Export filtered request logs to CSV via a native save dialog'), which the FEA reconciliation already kept (rev_FEA.json). Rejected here to avoid scheduling the feature twice. If the selector prefers this backend-streaming design over FEA-18's frontend 50k-row loop, t |
| CFG-17 | Consolidate path helpers: one tilde expander honoring CC_SWITCH_TEST_HOME, poison-safe settings getters, de-duplicated normalize_paths | Lenses disagreed (evidence revise value 2, design reject). Re-checked: dirs::home_dir vs config::get_home_dir differ only when CC_SWITCH_TEST_HOME is set (tests); the `settings_store().read().ok()?` getters (settings.rs:881-929, 963, 1107, 1129) only misbehave after a panic inside the write lock, an |
| CFG-18 | Shared rotating-backup helper for Hermes/OpenClaw/ConfigService with collision-free names and atomic writes | Both lenses reject: core claims are false. create_hermes_backup (hermes_config.rs:363-381) and create_openclaw_backup (openclaw_config.rs:385-403) already write via atomic_write and avoid same-second collisions with a `while backup_path.exists()` counter; ConfigService::create_backup (services/confi |
| APP-04 | Split commands/misc.rs (step 2): extract tool version detection, search paths and install/upgrade planning into dedicated modules | Both lenses reject: ~2,400 moved code lines + ~1,400 test lines is far beyond the single-sitting budget, the moved clusters are dominated by cfg(windows)/cfg(macos) items that cannot be compiled in the Linux container (only x86_64-unknown-linux-gnu installed), it conflicts with APP-01/APP-03 in the  |
| APP-11 | Validate MCP server specs and ids from deep links before persisting and syncing them to live configs | Both lenses revise and the defect is real (deep-link MCP import persists unvalidated specs/ids via upsert_server, deeplink/mcp.rs:98-145). Rejected as a cross-area DUPLICATE of CFG-09 (kept by both CFG lenses), which adds validate_server_id (same rules: non-empty, trim-stable, <=128 chars, no contro |
| APP-15 | Make save_settings merge-and-write atomic to stop it clobbering concurrent backend settings updates | Lenses disagree (evidence accept, design reject as duplicate). Checked CFG-03 in cand_CFG.json / rev_CFG_evidence.json: it adds update_settings_with (read-merge-save under one write lock), makes update_settings save under the lock, extends merge_settings_for_save to keep backend-owned fields, and it |
| SYN-R1 | sync_to_app: keep syncing the remaining skills when one skill fails and report all failures | Valid finding, but duplicate of the robustness half of SYN-04: both edit the same 40-line sync_to_app. Its acceptance criterion and name-ordered failing test were folded into SYN-04. |
