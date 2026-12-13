# CC Switch — next phase plan

_Generated 2026-12-13 from commit `613fef7` (v3.17.0). Companion files: [tickets.md](./tickets.md) (all 100 tickets in full) and [tickets.json](./tickets.json) (machine-readable, ready for bulk issue creation)._

## Stabilise before you grow: stop silent data loss, authenticate the proxy, then split the monoliths.

CC Switch's core flows work and the suite is green (2,007 Rust unit tests, 462 Vitest tests), but 22 subsystem reviews found 306 verified defects or gaps. Most cluster in one pattern: config writers that rebuild whole documents and silently drop user content (backups, Gemini settings.json, CLAUDE.md, MCP fields, Grok TOML, takeover restore).

The second cluster is trust boundaries: the local proxy injects provider keys for any local caller, deep links and skill zips are under-validated, the usage-script sandbox is unbounded, and the release job exposes the updater signing key to build code.

This plan picks 100 tickets: 8 guardrails first, then data-loss and security fixes, proxy/protocol correctness, config/form/UI correctness, and finally tests and refactors of the largest modules.

**100 tickets** — 81 fix · 10 refactor · 9 improve — 2 P0 · 48 P1 · 50 P2 · 0 P3 — roughly 144 engineer-days of effort (S≈0.5d, M≈1.5d, L≈4d, XL≈8d).

## Goals for the phase

- Zero known P0/P1 data-loss or secret-exposure bugs.
- Local proxy accepts only authenticated, same-host callers.
- Every config writer preserves content it does not own.
- Test suite is reliable in CI and as root; i18n parity enforced.
- services/proxy.rs, App.tsx and ProviderFormFull split behind tests.

## Working principles

- Guardrails before refactors: land tests that pin current behaviour before moving code.
- Never rewrite a user file you only partly own; edit in place and keep unknown fields and comments.
- Fail loudly: surface parse and IO errors instead of resetting to defaults.
- One ticket, one commit, with a regression test.

## Milestones

| Milestone | Window | Tickets | Effort | Goal |
|---|---|---|---|---|
| **M1 · Guardrails** | Weeks 1-2 | 8 | ~12d | Make the test suite trustworthy and CI strict enough to protect every later change. |
| **M2 · Stop data loss and close security holes** | Weeks 2-5 | 31 | ~41d | Fix every P0/P1 that can lose user data, leak secrets or let an untrusted caller act. |
| **M3 · Proxy and protocol correctness** | Weeks 4-7 | 21 | ~24d | Make the proxy, failover and protocol transforms faithful to upstream behaviour and bill usage correctly. |
| **M4 · Config, forms and UI correctness** | Weeks 6-9 | 25 | ~28d | Remove silent data loss and stale state from per-app config writers, provider forms and panels. |
| **M5 · Tests and structural refactors** | Weeks 9-14 | 15 | ~39d | Add characterization tests, then split the largest modules behind them. |

### M1 · Guardrails (Weeks 1-2)

Make the test suite trustworthy and CI strict enough to protect every later change.

Exit criteria:

- [ ] `cargo test` passes as root and non-root with no cascade failures
- [ ] i18n parity test runs in CI
- [ ] PR CI builds the renderer
- [ ] Release workflow uses least-privilege tokens

| ID | Title | P | Bucket | Effort | Epic | Depends on |
|---|---|---|---|---|---|---|
| [CCS-001](./tickets.md#ccs-001) | Enforce backend test isolation: ban direct dirs::home_dir and share one TestHome guard | P2 | Improve | M | E8 | — |
| [CCS-002](./tickets.md#ccs-002) | Add an i18n integrity test to CI and add the 10 keys missing from every locale | P2 | Fix | S | E8 | — |
| [CCS-003](./tickets.md#ccs-003) | Fail tests on unmocked Tauri commands and add an invoke/generate_handler contract test | P2 | Improve | M | E8 | — |
| [CCS-004](./tickets.md#ccs-004) | Build the renderer and Tauri app in PR CI rather than first building at release time | P2 | Improve | M | E8 | — |
| [CCS-005](./tickets.md#ccs-005) | Unify frontend toolchain: pin Node/pnpm, run Vitest on Vite 7, add coverage and ESLint | P2 | Improve | L | E8 | — |
| [CCS-006](./tickets.md#ccs-006) | Scope release workflow token and keep signing secrets away from third-party build code | P1 | Fix | M | E8 | — |
| [CCS-007](./tickets.md#ccs-007) | Fail releases on version drift, missing signatures or an incomplete updater latest.json | P1 | Fix | M | E8 | — |
| [CCS-008](./tickets.md#ccs-008) | Grant process:allow-exit so the database-upgrade Quit button can exit the app | P2 | Fix | S | E8 | — |

### M2 · Stop data loss and close security holes (Weeks 2-5)

Fix every P0/P1 that can lose user data, leak secrets or let an untrusted caller act.

Exit criteria:

- [ ] No open P0/P1 data-loss or security tickets
- [ ] Each fix has a regression test

| ID | Title | P | Bucket | Effort | Epic | Depends on |
|---|---|---|---|---|---|---|
| [CCS-009](./tickets.md#ccs-009) | Prevent backup restore from rotating away its own source and restoring an empty database | P0 | Fix | M | E1 | — |
| [CCS-010](./tickets.md#ccs-010) | Fix zip-slip in skill repo download and validate repo owner/name/branch | P0 | Fix | M | E6 | — |
| [CCS-011](./tickets.md#ccs-011) | Re-sync live app configs after restoring a DB backup to avoid cross-provider backfill | P1 | Fix | S | E1 | CCS-009 |
| [CCS-012](./tickets.md#ccs-012) | Detect remote changes before auto-sync uploads instead of blindly overwriting the remote | P1 | Fix | M | E1 | — |
| [CCS-013](./tickets.md#ccs-013) | Parse Gemini settings.json as JSONC and stop resetting it to {} on parse errors | P1 | Fix | M | E2 | — |
| [CCS-014](./tickets.md#ccs-014) | Stop Codex history migration from replacing rollout files Codex is appending to | P1 | Fix | M | E2 | — |
| [CCS-015](./tickets.md#ccs-015) | Stop prompt saves and disables from wiping live CLAUDE.md/AGENTS.md without backfill | P1 | Fix | M | E2 | — |
| [CCS-016](./tickets.md#ccs-016) | Stop skill installs from deleting or silently adopting unmanaged SSOT directories | P1 | Fix | M | E2 | — |
| [CCS-017](./tickets.md#ccs-017) | Fix session tail reader losing all tail lines when the 16 KB window splits a UTF-8 char | P1 | Fix | S | E2 | — |
| [CCS-018](./tickets.md#ccs-018) | Make shell-rc env deletion line-precise, syntax-safe, newline-preserving and atomic | P1 | Fix | M | E6 | — |
| [CCS-019](./tickets.md#ccs-019) | Commit the current provider only after the live config write succeeds (switch/add/update) | P1 | Fix | M | E3 | — |
| [CCS-020](./tickets.md#ccs-020) | Isolate per-app failures in sync_current_to_live and gate Claude Desktop by platform | P1 | Fix | S | E3 | — |
| [CCS-021](./tickets.md#ccs-021) | Preserve in-app edits to taken-over Claude/Codex live configs on restore and hot switch | P1 | Fix | L | E4 | — |
| [CCS-022](./tickets.md#ccs-022) | Stop per-app failover config saves from overwriting takeover and auto-failover flags | P1 | Fix | M | E4 | — |
| [CCS-023](./tickets.md#ccs-023) | Authenticate local proxy callers and reject browser/DNS-rebinding requests | P1 | Fix | M | E4 | — |
| [CCS-024](./tickets.md#ccs-024) | Stop provider terminals from leaving API keys in world-readable temp files | P1 | Fix | S | E7 | — |
| [CCS-025](./tickets.md#ccs-025) | Unify deep-link intake: buffer cold-start links, dedupe macOS, stop logging raw URLs | P1 | Fix | M | E7 | — |
| [CCS-026](./tickets.md#ccs-026) | Show full MCP server specs and an always-on write warning in the deep-link confirmation | P1 | Fix | M | E7 | — |
| [CCS-027](./tickets.md#ccs-027) | Honor the deep-link enabled flag for MCP/prompt imports and stop blanking prompt files | P1 | Fix | M | E1 | — |
| [CCS-028](./tickets.md#ccs-028) | Reject CR/LF in Gemini .env values and control characters in deep-link parameters | P1 | Fix | S | E6 | — |
| [CCS-029](./tickets.md#ccs-029) | Treat MCP headers as a core field in Codex TOML conversion to stop logging tokens | P1 | Fix | S | E6 | — |
| [CCS-030](./tickets.md#ccs-030) | Freeze the effective app config dir at startup; stop runtime override refreshes | P1 | Fix | M | E7 | — |
| [CCS-031](./tickets.md#ccs-031) | Keep backend-owned fields out of save_settings and merge under the settings lock | P1 | Fix | M | E7 | — |
| [CCS-032](./tickets.md#ccs-032) | Write settings.json atomically and stop silently resetting it on parse errors | P1 | Fix | M | E7 | — |
| [CCS-033](./tickets.md#ccs-033) | Warn before binding the proxy to a non-loopback address and de-duplicate proxy-config toasts | P2 | Fix | S | E7 | CCS-023 |
| [CCS-034](./tickets.md#ccs-034) | Sandbox usage scripts: CPU deadline, memory/stack limits, off-runtime execution, body cap | P2 | Fix | M | E6 | — |
| [CCS-035](./tickets.md#ccs-035) | Create secret-bearing live config and backup files with 0600 instead of the umask | P2 | Fix | M | E2 | CCS-036 |
| [CCS-036](./tickets.md#ccs-036) | Harden config::atomic_write: no delete-before-rename on Windows, fsync, temp cleanup | P2 | Fix | M | E2 | — |
| [CCS-037](./tickets.md#ccs-037) | Restrict SQL backup/sync import to expected statements; block ATTACH and triggers | P2 | Fix | M | E6 | — |
| [CCS-038](./tickets.md#ccs-038) | Enforce a real request-body limit and header-read timeout on the local proxy | P2 | Fix | S | E6 | — |
| [CCS-039](./tickets.md#ccs-039) | Keep device-local state out of sync (usage scan offsets, proxy flags, current project) | P2 | Fix | M | E1 | — |

### M3 · Proxy and protocol correctness (Weeks 4-7)

Make the proxy, failover and protocol transforms faithful to upstream behaviour and bill usage correctly.

Exit criteria:

- [ ] Breaker permits are cancellation-safe
- [ ] Converters surface mid-stream errors and truncation
- [ ] Cost backfill tests pass

| ID | Title | P | Bucket | Effort | Epic | Depends on |
|---|---|---|---|---|---|---|
| [CCS-040](./tickets.md#ccs-040) | Release HalfOpen circuit-breaker permits when a forwarding attempt is cancelled | P1 | Fix | M | E4 | — |
| [CCS-041](./tickets.md#ccs-041) | Preserve upstream status semantics and headers when relaying failures to clients | P1 | Fix | M | E4 | — |
| [CCS-042](./tickets.md#ccs-042) | Apply first-byte, connect and body timeouts consistently on the hyper raw transport | P1 | Fix | M | E4 | — |
| [CCS-043](./tickets.md#ccs-043) | Honor system proxy settings on the hyper raw transport like the reqwest client does | P1 | Fix | M | E4 | — |
| [CCS-044](./tickets.md#ccs-044) | Fix cost backfill over-billing cached input tokens for Grok Build rows | P1 | Fix | S | E1 | — |
| [CCS-045](./tickets.md#ccs-045) | Normalize model IDs on save so custom prices with uppercase letters are matched | P1 | Fix | S | E1 | — |
| [CCS-046](./tickets.md#ccs-046) | Stop failing Codex chat streams on `error: null` chunks; port aggregator chunk hardening | P1 | Fix | M | E5 | — |
| [CCS-047](./tickets.md#ccs-047) | Handle JSON bodies and an unterminated final SSE frame on the Codex chat stream path | P1 | Fix | M | E5 | — |
| [CCS-048](./tickets.md#ccs-048) | Convert structured function_call_output content instead of JSON-stringifying it | P1 | Fix | M | E5 | — |
| [CCS-049](./tickets.md#ccs-049) | Stop Gemini shadow replay from overwriting client assistant turns by position or name | P1 | Fix | M | E5 | — |
| [CCS-050](./tickets.md#ccs-050) | Fix tool_result, image and document conversion in the Anthropic→Chat transform | P1 | Fix | M | E5 | — |
| [CCS-051](./tickets.md#ccs-051) | Report mid-stream errors and unfinished streams in the OpenAI→Anthropic SSE converter | P1 | Fix | M | E5 | — |
| [CCS-052](./tickets.md#ccs-052) | Stop stripping underscore-prefixed keys inside tool-call arguments and schema values | P2 | Fix | S | E4 | — |
| [CCS-053](./tickets.md#ccs-053) | Handle response.incomplete, error and data-only events in the Responses SSE aggregator | P2 | Fix | S | E4 | — |
| [CCS-054](./tickets.md#ccs-054) | Treat empty upstream message ids as missing so usage rows stop overwriting each other | P2 | Fix | S | E4 | — |
| [CCS-055](./tickets.md#ccs-055) | Stop quit cleanup from copying Claude's retries/timeouts onto every app's proxy_config | P2 | Fix | S | E4 | — |
| [CCS-056](./tickets.md#ccs-056) | Stop re-seeding deleted built-in model prices on every pricing read and startup | P2 | Fix | M | E1 | — |
| [CCS-057](./tickets.md#ccs-057) | Fix Chat-to-Responses termination: empty [DONE] streams, truncated tools, content_filter | P2 | Fix | M | E5 | — |
| [CCS-058](./tickets.md#ccs-058) | Report truncated, errored and malformed Gemini streams instead of a fake end_turn | P2 | Fix | M | E5 | — |
| [CCS-059](./tickets.md#ccs-059) | Drop the outer RwLock write guard on CopilotAuthManager so login can't stall proxying | P2 | Fix | S | E5 | — |
| [CCS-060](./tickets.md#ccs-060) | Bound Codex OAuth token calls with timeouts and stop holding the state write lock | P2 | Fix | M | E5 | — |

### M4 · Config, forms and UI correctness (Weeks 6-9)

Remove silent data loss and stale state from per-app config writers, provider forms and panels.

Exit criteria:

- [ ] MCP round-trip keeps per-server fields
- [ ] Provider forms have component tests for the fixed flows

| ID | Title | P | Bucket | Effort | Epic | Depends on |
|---|---|---|---|---|---|---|
| [CCS-061](./tickets.md#ccs-061) | Fix MCP import transport inference: Codex url-only servers are skipped, then deleted | P1 | Fix | S | E2 | — |
| [CCS-062](./tickets.md#ccs-062) | Stop Gemini MCP sync from overwriting every server's timeout with 60 s | P1 | Fix | S | E2 | — |
| [CCS-063](./tickets.md#ccs-063) | Make MCP delete/upsert best-effort per app and stop orphaning live entries on failure | P1 | Fix | M | E2 | — |
| [CCS-064](./tickets.md#ccs-064) | Preserve OpenCode/Hermes per-server fields and enabled:false across MCP sync and toggle | P1 | Fix | M | E2 | — |
| [CCS-065](./tickets.md#ccs-065) | Fix OMO custom agent/category rows vanishing on first edit | P1 | Fix | M | E3 | — |
| [CCS-066](./tickets.md#ccs-066) | Stop Grok Build form from discarding or reformatting the user's raw config.toml | P1 | Fix | M | E3 | — |
| [CCS-067](./tickets.md#ccs-067) | Block Codex/Gemini save on invalid JSON instead of silently re-saving the stale config | P1 | Fix | S | E3 | — |
| [CCS-068](./tickets.md#ccs-068) | Give the Claude common-config modal a draft; persist only on Save and make Cancel revert | P1 | Fix | M | E3 | — |
| [CCS-069](./tickets.md#ccs-069) | Stop Claude structured field edits from overwriting raw JSON edits (stale snapshots) | P1 | Fix | M | E3 | — |
| [CCS-070](./tickets.md#ccs-070) | Fix protocol-specific base-URL paths in OpenCode, OpenClaw and Hermes presets | P1 | Fix | S | E3 | — |
| [CCS-071](./tickets.md#ccs-071) | Make FullScreenPanel stack-aware so Escape and scroll lock affect only the top panel | P1 | Fix | M | E7 | — |
| [CCS-072](./tickets.md#ccs-072) | Detect conflicting same-ID MCP specs on import and deep link instead of overwriting | P2 | Fix | M | E2 | — |
| [CCS-073](./tickets.md#ccs-073) | Make Codex history migrations skip failing files instead of aborting the whole run | P2 | Fix | M | E2 | CCS-014 |
| [CCS-074](./tickets.md#ccs-074) | Normalize curly quotes only when they break TOML parsing, not inside string values | P2 | Fix | S | E3 | — |
| [CCS-075](./tickets.md#ccs-075) | Persist preset partner metadata (isPartner, partnerPromotionKey) without draft endpoints | P2 | Fix | S | E3 | — |
| [CCS-076](./tickets.md#ccs-076) | Reset preset-scoped state on preset switch (apiFormat, key field, full URL, endpoints) | P2 | Fix | S | E3 | — |
| [CCS-077](./tickets.md#ccs-077) | Localize provider-form validation messages and add the two missing i18n keys | P2 | Fix | M | E3 | CCS-002 |
| [CCS-078](./tickets.md#ccs-078) | Correct OpenClaw preset costs (~1000x too low) and the Bedrock Haiku model id/pricing | P2 | Fix | S | E3 | — |
| [CCS-079](./tickets.md#ccs-079) | Keep monochrome provider icons visible in dark mode (#000000 on currentColor SVGs) | P2 | Fix | S | E3 | — |
| [CCS-080](./tickets.md#ccs-080) | Keep cwd, unknown fields and the server ID when applying the MCP wizard in edit mode | P2 | Fix | S | E7 | — |
| [CCS-081](./tickets.md#ccs-081) | Report skill update-check failures instead of claiming all skills are up to date | P2 | Fix | M | E7 | — |
| [CCS-082](./tickets.md#ccs-082) | Normalize Tauri invoke rejections into Error objects so failure toasts are never blank | P2 | Fix | M | E7 | — |
| [CCS-083](./tickets.md#ccs-083) | Fix cloud-sync enabled-state mismatch that makes Upload fail with a generic error | P2 | Fix | M | E7 | — |
| [CCS-084](./tickets.md#ccs-084) | Let profiles record 'no active prompt' so applying a project disables the old prompt | P2 | Fix | M | E1 | — |
| [CCS-085](./tickets.md#ccs-085) | Build S3 keys from encoded segments, sign the same path, and handle AWS China endpoints | P2 | Fix | M | E1 | — |

### M5 · Tests and structural refactors (Weeks 9-14)

Add characterization tests, then split the largest modules behind them.

Exit criteria:

- [ ] services/proxy.rs, App.tsx and ProviderFormFull are split
- [ ] Forwarder has a mock-upstream harness

| ID | Title | P | Bucket | Effort | Epic | Depends on |
|---|---|---|---|---|---|---|
| [CCS-086](./tickets.md#ccs-086) | Add a mock-upstream integration harness for the forwarder retry loop and transports | P1 | Improve | L | E4 | CCS-040 |
| [CCS-087](./tickets.md#ccs-087) | Add tests for quit restore, crash recovery, Gemini takeover and failover enablement | P2 | Improve | M | E4 | CCS-021 |
| [CCS-088](./tickets.md#ccs-088) | Add parser and transport tests for subscription.rs (1 test) and balance.rs (0 tests) | P2 | Improve | M | E6 | — |
| [CCS-089](./tickets.md#ccs-089) | Add catalog-wide invariant tests for all provider preset catalogs | P2 | Improve | M | E3 | — |
| [CCS-090](./tickets.md#ccs-090) | Stamp fresh databases at SCHEMA_VERSION and test schema equivalence with upgrades | P2 | Improve | M | E1 | — |
| [CCS-091](./tickets.md#ccs-091) | Split services/proxy.rs (7,215 lines) into a services/proxy/ module tree | P2 | Refactor | M | E9 | CCS-087 |
| [CCS-092](./tickets.md#ccs-092) | Split forward_with_retry_inner into an attempt state machine with single bookkeeping | P2 | Refactor | L | E9 | CCS-086 |
| [CCS-093](./tickets.md#ccs-093) | Extract a shared Anthropic SSE writer and finish/usage mappers for all converters | P2 | Refactor | L | E9 | CCS-051 |
| [CCS-094](./tickets.md#ccs-094) | Introduce an McpTarget trait and project MCP with one read and one write per app | P2 | Refactor | L | E9 | CCS-064 |
| [CCS-095](./tickets.md#ccs-095) | Split schema.rs into DDL, per-version migration modules and pricing seed data | P2 | Refactor | M | E9 | CCS-090 |
| [CCS-096](./tickets.md#ccs-096) | Introduce a query-key registry and shared invalidation helpers for the data layer | P2 | Refactor | M | E9 | — |
| [CCS-097](./tickets.md#ccs-097) | Decompose App.tsx and replace scattered app checks with a capability map | P2 | Refactor | L | E9 | CCS-096 |
| [CCS-098](./tickets.md#ccs-098) | Split ProviderFormFull into per-app editors and stop mounting other apps' hooks/queries | P2 | Refactor | L | E9 | CCS-069 |
| [CCS-099](./tickets.md#ccs-099) | Split lib.rs run() into bootstrap modules with table-driven startup imports | P2 | Refactor | L | E9 | CCS-025 |
| [CCS-100](./tickets.md#ccs-100) | Delete dead response_handler.rs, ProxySession and unused usage parsers | P2 | Refactor | S | E9 | — |

## Epics

| Epic | Goal | Tickets | Fix / Refactor / Improve |
|---|---|---|---|
| **E1 · Backup, sync and persistence integrity** | Backups restore what they captured, sync never silently overwrites the other side, and usage/cost rows are billed correctly. | 11 | 10 / 0 / 1 |
| **E2 · Live config, MCP, skills and prompts** | Writing any CLI's live config, MCP servers, skills or prompts never discards user content or comments. | 13 | 13 / 0 / 0 |
| **E3 · Provider domain, forms and presets** | Switching and editing providers is transactional, and forms never lose or corrupt input. | 15 | 14 / 0 / 1 |
| **E4 · Proxy runtime and failover** | The local proxy is authenticated, relays upstream semantics faithfully, and takeover/failover state is consistent. | 13 | 11 / 0 / 2 |
| **E5 · Protocol transforms** | Anthropic / OpenAI Chat / Responses / Gemini conversions report errors and truncation honestly and keep tool and media content intact. | 10 | 10 / 0 / 0 |
| **E6 · Security hardening** | Untrusted input (deep links, zips, SQL imports, user scripts) is bounded and secrets stay private. | 8 | 7 / 0 / 1 |
| **E7 · App shell and UI reliability** | Settings, deep links, dialogs and data caches behave predictably and report failures. | 12 | 12 / 0 / 0 |
| **E8 · Quality and release guardrails** | CI catches the classes of regression found here, and releases are safe to sign and ship. | 8 | 4 / 0 / 4 |
| **E9 · Architecture refactors** | Break up the largest modules behind tests so future fixes are local. | 10 | 0 / 10 / 0 |

## Architecture health by subsystem

Each subsystem was read by one explorer agent and every ticket candidate was re-checked against the code by an independent adversarial verifier. Health is the explorer's 1–5 score (5 = excellent).

| Subsystem | Health | Tickets | Notes |
|---|---|---|---|
| **App bootstrap, tray, settings & commands** (`app-shell-commands`) | 2/5 | 6 | Feature-complete and heavily commented, but the shell layer has several confirmed correctness and security defects (secret leakage, lost settings updates and non-atomic writes, the data directory changing at runtime, dropped deep links), blocking work on the UI and runtime threads, and two very large catch-all files with minimal test coverage. |
| **Feature panels & UI primitives** (`feature-panels-ui`) | 3/5 | 4 | The panels work and core flows are partly tested, but the shared primitives (FullScreenPanel, CodeMirror wrappers) have lifecycle bugs every caller inherits, deep-link confirmation does not show what will be written, and the two largest components are monolithic with the riskiest pieces untested or mocked out. |
| **Frontend shell, hooks & data layer** (`frontend-shell-data`) | 3/5 | 3 | Typecheck and the 462 unit tests pass and every invoked IPC command exists, but full-snapshot settings saves, hand-written query keys and invalidation chains, string-typed IPC errors and a 1,500-line App component make regressions likely each time an app is added. |
| **Quota/balance integrations, stream check, env, usage scripts** (`integrations-quota`) | 3/5 | 3 | The transient/deterministic error semantics are carefully designed and coding_plan.rs has 41 tests, but several problems pull the score down: unbounded user JS runs on the shared runtime, rc edits are destructive and not line-precise, the 15 copy-pasted fetch pipelines feed an error contract that the frontend parses from text, auth locks are held across OAuth I/O, and subscription.rs, balance.rs and the env tools have almost no tests. |
| **Live config: Hermes, Claude Desktop, OpenClaw, OpenCode; MCP sync** (`live-config-apps-mcp`) | 2/5 | 6 | The individual writers are carefully built: atomic rename, Hermes write lock with backups, OpenClaw round-trip JSON5 with optimistic conflict detection, Claude Desktop four-file rollback. Claude, Codex and Gemini import and toggle have integration tests. The MCP layer on top is weaker. It is untyped, unvalidated, not transactional across apps, and re-implemented per app. Its conversions are lossy and have no tests. Together these produce several confirmed silent overwrite or deletion paths: Codex url-only servers deleted on switch, Gemini timeouts reset to 60 s, OpenCode disabled servers re-enabled, same-id import conflicts, and orphaned entries after a partial delete. There are no service-level tests for OpenCode, Hermes or Grok Build. |
| **Live config: Codex, Gemini, Grok** (`live-config-codex-gemini-grok`) | 3/5 | 5 | Codex TOML transforms are careful and heavily tested, but the shared write primitive, the Gemini and Claude-plugin readers, and the history migration have data-loss and credential-permission gaps, and codex_config.rs is a 3.5K-line module mixing many concerns. |
| **SQLite schema, DAOs & usage analytics** (`persistence-analytics`) | 3/5 | 5 | Functional, well-commented code with solid targeted tests, but a single Mutex<Connection> shared by the proxy hot path and main-thread analytics, a 3k-line schema.rs mixing DDL, migrations and price data, copy-pasted query scaffolding and several pricing/backfill correctness bugs keep it at average health. |
| **Presets, i18n & icons** (`presets-i18n-icons`) | 2/5 | 4 | Preset, locale and icon data is large, hand-copied across seven catalogs and already drifting into user-visible defects (wrong endpoint paths, prices ~1000x too low, missing categories and keys, invisible icons), with no schema or catalog-level validation, although the code that consumes it is typed and partly spot-tested. |
| **Provider domain model & switching** (`provider-domain`) | 3/5 | 2 | Feature-rich and broadly tested on happy paths, with sound building blocks (atomic file writes, a hot switch that can roll back), but the normal switch and sync paths lack atomicity, failure isolation and full lock coverage, and per-app logic is duplicated across two oversized files. |
| **Per-app provider forms & provider list** (`provider-forms-apps-list`) | 2/5 | 3 | Main flows work and the Codex TOML helpers are well tested, but several per-app forms silently lose or corrupt user config (OMO custom rows, Grok raw TOML, Claude Desktop routes), dialogs drop unsaved input, and the model-list logic is copy-pasted with few component tests. |
| **Provider editor core** (`provider-forms-core`) | 2/5 | 7 | Happy paths work and the suite passes, but a 2.3K-line god component with three divergent per-app state models, triplicated common-config machinery and several silent data-loss paths on save has almost no tests over its transforms or submit pipeline. |
| **Proxy request pipeline & HTTP clients** (`proxy-pipeline`) | 2/5 | 9 | Functionally rich and heavily patched, but concentrated in two god functions with hand-duplicated bookkeeping, two inconsistent upstream transports, lossy error relaying and no end-to-end tests of the failover loop. |
| **Proxy routing, failover, circuit breaker, rectifiers & usage accounting** (`proxy-resilience`) | 3/5 | 2 | The code is feature-rich and mostly well commented. Unit tests cover the usage parsers, model mapping, Gemini URL handling and rectifier detection well, and the maintainers clearly chase accounting edge cases (the C9 fix in handlers.rs:2256). The core resilience pieces are weaker. The HalfOpen permit is not cancellation-safe and can leave a provider stuck permanently. The breaker state is split across separate locks, uses stale snapshots, and measures error rate over its whole lifetime. Failover bookkeeping is duplicated across about 12 places in the forwarder. Real breaker state is invisible to users because the stats command is a stub. Several accounting paths quietly under- or over-report tokens and cost. |
| **Proxy service orchestration & live-config takeover** (`proxy-service`) | 2/5 | 5 | The crash-recovery building blocks are carefully designed: strict backup, placeholder detection, SSOT fallback and hot-switch rollback. Codex and Grok hot switches are well tested. But nothing owns proxy_config state: several full-row writers silently overwrite takeover and failover flags and per-app tuning. Teardown is not atomic and all-or-nothing, restore throws away edits the CLIs made, and the local listener has no authentication. A 7.2K-line file with about 20 per-app match arms and about 400 dead lines makes every change risky. |
| **Tests, CI, tooling & docs** (`quality-infra`) | 3/5 | 8 | Multi-OS CI and roughly 2,600 tests exist, but the app is never built before a release tag, the release pipeline has too many privileges and few checks, and nothing gates on dependencies, i18n, lint, coverage or the frontend/Rust command contract. |
| **Cross-cutting security** (`security`) | 2/5 | 5 | Several defenses exist (enclosed_name in 2 of 3 extractors, 0600 OAuth stores, gateway token, same-origin usage checks) but are applied inconsistently, leaving a deep-link-reachable zip-slip, unauthenticated proxy routes and an unbounded script sandbox. |
| **Settings, proxy & usage UI** (`settings-proxy-usage-ui`) | 3/5 | 2 | Feature-rich and unusually well commented, with solid WebDAV, usage and pricing tests and careful keep-last-good handling. Against that: god components, duplicated WebDAV/S3 and footer code, drifted hard-coded app lists, unenforced numeric ranges, missing error states and an unguarded non-loopback proxy bind. These make changes risky and let regressions (Grok Build failover tab, Copilot footer, S3 enabled state) ship unnoticed. |
| **Skills, prompts & session manager** (`skills-prompts-sessions`) | 2/5 | 3 | The scope has many features and some tests, but several reachable flows silently destroy user files (live prompt files, unmanaged skill directories), multi-step file operations are not crash-safe, and session scanning and usage parsing have correctness and scaling gaps. |
| **WebDAV/S3 sync, backups, import/export & deep links** (`sync-backup-deeplink`) | 3/5 | 7 | The primitives are solid: hash- and size-verified manifests, temp-DB import with skills rollback, zip-slip and size limits, and a URL redaction helper. Several verified data-loss paths undercut them: restore can wipe the DB, auto-sync overwrites remote changes blindly, deep-link imports write live MCP configs and blank prompt files without consent, and download overwrites device-local state. About 900 lines of near-duplicate WebDAV/S3 plumbing have no end-to-end tests. |
| **Protocol adapters: Anthropic/OpenAI-chat, Gemini, Copilot** (`transforms-anthropic-gemini-copilot`) | 3/5 | 6 | The adapters are actively hardened and well unit-tested, but duplicated streaming, non-streaming and aggregator state machines, heuristic Gemini shadow replay and string-typed format dispatch still leave several paths that silently corrupt history or report failures as success. |
| **Codex (Responses) <-> Chat Completions bridge** (`transforms-codex-chat`) | 3/5 | 4 | Broad feature coverage and about 120 focused tests, but the streaming path that Codex always uses lacks fixes already made in sibling parsers, and edge cases in ids, history and stream termination can silently break or stall Codex sessions. |
| **Responses <-> Anthropic bridges & Codex OAuth** (`transforms-responses-anthropic`) | 3/5 | 1 | The bridges are defensive, recently hardened and well tested (about 200 tests), but stream lifecycle invariants are not enforced, logic is duplicated across parsing paths that have drifted apart (including a 1,244-line god function), and OAuth persistence and locking can lose credentials or stall requests. |

<details><summary>Subsystem summaries</summary>

#### App bootstrap, tray, settings & commands (`app-shell-commands`)

This scope is the Tauri 2 shell of CC Switch. lib.rs (2134 lines) assembles the app: the single-instance, deep-link, dialog, store, window-state, updater and log plugins. It runs an ~880-line .setup closure that resolves the app-config-dir override (app_store.rs), starts logging, prechecks and initializes SQLite, migrates legacy config.json, builds AppState and runs per-app startup imports (live configs, MCP, prompts, skills, OMO). The same closure registers the deep-link handler, builds the tray, starts the WebDAV/S3 workers, OAuth managers and global HTTP client, and spawns crash recovery, proxy restore, backups and a 60 s session-usage loop. lib.rs also registers ~280 commands and handles exit and restart. tray.rs renders per-app CheckMenuItem submenus with usage suffixes, Auto (failover) entries and project profiles. settings.rs keeps AppSettings in ~/.cc-switch/settings.json behind a process-wide RwLock cache, including the device-level current_provider_* values that override the DB's is_current. commands/ exposes 285 #[tauri::command] functions. misc.rs (5414 lines) mixes CLI-tool version/install/update logic, two of the three terminal launchers and app utilities.

Main structural risks:
- **Secret leakage:** provider terminals leave API keys in temp files whose EXIT trap never runs, and macOS deep-link URLs, which can carry API keys, are logged raw at info level.
- **State coherence:** a getter refreshes the app-config-dir cache at runtime while the DB connection stays on the old directory. save_settings sends the backend-owned current_provider_* fields back without holding a lock. settings.json is truncated in place and silently reset to defaults on a parse failure.
- **Lost deep links:** links that launch the app are dropped.
- **Threading:** 97 sync commands run on the UI thread. Blocking probes, sync loops and block_on run on the tokio workers that the local proxy also uses.
- **Maintainability:** run() is ~1450 lines and misc.rs is a catch-all module. About 260 commands return String errors, and the frontend parses Chinese message text.

Bootstrap, tray and settings persistence have almost no tests.

#### Feature panels & UI primitives (`feature-panels-ui`)

Scope: the feature panels App.tsx renders beside the provider list, plus shared UI primitives. Sessions: SessionManagerPage (1,753 lines; FlexSearch, react-virtual for messages only) over a backend scan of seven CLIs. Skills: UnifiedSkillsPanel, SkillsPage, RepoManagerPanel. MCP: UnifiedMcpPanel, McpFormModal (CodeMirror JSON/TOML) and McpWizardModal. Also the Workspace/Daily Memory markdown editors, OpenClaw env/tools/agent-defaults panels, prompts (PromptPanel uses a hand-rolled usePromptActions hook and window CustomEvents instead of TanStack Query), profiles and UsageScriptModal (1,621 lines). Deep links arrive as a Tauri 'deeplink-import' event; DeepLinkImportDialog merges it, previews it per resource and imports it. Shared primitives: FullScreenPanel (16 call sites), ConfirmDialog, AppToggleGroup, JsonEditor/MarkdownEditor (CodeMirror 6), theme-provider and the shadcn/Radix ui/* components.

Main risks:
(1) Shared primitives have lifecycle bugs that every caller inherits. FullScreenPanel does not track nesting: one Escape closes nested panels and discards provider edits, and an inner panel's cleanup removes the outer panel's scroll lock. It also has no dialog semantics. The CodeMirror wrappers capture onChange when the editor is created, which already corrupts McpFormModal's ID and name. 13 copy-pasted dark-mode observers rebuild the editors.
(2) Deep-link confirmation is incomplete. MCP args/env/cwd are hidden, and the write warning only shows when an unrelated flag is set. configUrl links get an Import button that always fails. Links that launch the app are lost, and macOS handles each link twice.
(3) Silent data bugs: the MCP wizard drops cwd and extra fields and can change a server's ID; OpenClaw 'Not set' never saves; skill update checks report success when they fail; Hermes is missing from the session filter.
(4) Two oversized components, an unvirtualized session list, and no tests for the riskiest pieces (tests mock out FullScreenPanel and JsonEditor). Icon-only and hover-only controls lack accessible names, and about 680 lines of components are dead.

#### Frontend shell, hooks & data layer (`frontend-shell-data`)

frontend-shell-data is CC Switch's React shell and data layer. main.tsx calls get_init_error, then mounts either DatabaseUpgrade or App inside the QueryClient, Theme and Update providers under StrictMode. App.tsx is 1,673 lines; App() alone runs from line 170 to 1671. It owns the active app and view (persisted to localStorage), window controls, five Tauri event bridges (provider-switched, profile-applied, WebDAV/S3 sync status, proxy warnings), startup migration checks, 14 views and per-app header toolbars. Instead of a capability model it uses 28 literal activeApp comparisons and 17 sharedFeatureApp comparisons. src/hooks wraps the workflows: useProviderActions runs provider CRUD and switching with their proxy and tray side effects, and useSettings combines the form, directory and metadata hooks and saves the whole Settings object. src/lib/api has 24 thin invoke-wrapper modules; every command name they invoke is registered in Rust. src/lib/query holds TanStack Query hooks with 166 inline query keys across 25 files, and each mutation writes its own invalidation chain. types.ts copies the Rust serde structs by hand.

Main structural risks:
1. Settings saves send the full snapshot, so they replay backend-owned fields such as currentProvider* (which steer proxy routing) and either overwrite or quietly persist unsaved form edits.
2. Invalidation chains drift: add skips the live-ID caches, some invalidations target dead omo keys, usage-script keys sit under the dashboard's root, and backup restore never re-syncs live configs.
3. Tauri rejects with plain strings, but onError handlers read error.message, and the test mocks reject with Error objects, which hides the problem.
4. Proxy state goes through two parallel hook layers, and about 25 exports are unused.
5. TS types have drifted from Rust and plugin types.
6. Missing translations go unnoticed because tests use empty i18n resources.

#### Quota/balance integrations, stream check, env, usage scripts (`integrations-quota`)

This scope turns third-party account state into usage badges, footers and tray text. Three native fetcher families return a shared SubscriptionQuota {credential_status, tiers: Vec<QuotaTier{name, utilization, resets_at}>} or a UsageResult {data: Vec<UsageData>}. services/subscription.rs reads the Claude, Codex and Gemini CLIs' own OAuth credentials (files, or the macOS Keychain through the `security` CLI) and calls first-party usage endpoints. services/coding_plan.rs covers Kimi, Zhipu personal/team, MiniMax CN/EN, ZenMux and Volcengine (AK/SK-signed). services/balance.rs covers five prepaid-balance APIs. commands/provider.rs::query_provider_usage_inner dispatches on usage_script.template_type (Copilot, token_plan, balance, official subscription or JS script) and feeds UsageCache and the tray. Errors use a two-channel contract. Transport failures are Err: the frontend rejects, retries and keeps the last good value. Deterministic failures are Ok(success:false), and their message text ("HTTP 429", "Network error", Chinese variants) is re-parsed by isTransientUsageError in TypeScript. usage_script.rs evaluates user JS in rquickjs twice, around a single reqwest call with HTTPS and same-origin checks. stream_check.rs is now a reachability probe: any HTTP status counts as reachable. env_checker.rs and env_manager.rs find ANTHROPIC/OPENAI/GEMINI variables in the process env, the Windows registry and seven rc files, and delete them with a JSON backup. commands/auth.rs, copilot.rs and codex_oauth.rs wrap the Copilot and Codex OAuth managers in Arc<RwLock<_>>, which the proxy forwarder also uses. Main structural risks: 15 copy-pasted HTTP pipelines; four vendor tables kept in sync by hand (two Rust, two TS); a stringly-typed error contract across IPC; JS with no CPU or memory limits running on the same runtime as the proxy; destructive rc rewrites that ignore the reported line; locks held across OAuth I/O; and almost no tests for subscription, balance, the env tools or script execution.

#### Live config: Hermes, Claude Desktop, OpenClaw, OpenCode; MCP sync (`live-config-apps-mcp`)

Scope: CC Switch's writers for third-party app configs (Hermes config.yaml, OpenClaw openclaw.json, OpenCode opencode.json, Claude Desktop 3P profiles) and the unified MCP layer that projects servers into six apps.

**Data model.** MCP servers live in the SQLite table `mcp_servers`: an untyped `server_config` JSON column plus one boolean column per app. In code they are `McpServer { server: serde_json::Value, apps: McpApps }`.

**Write flow.** `McpService` (services/mcp.rs) writes the DB first. It then calls per-app `sync_single_server_to_*` / `remove_server_from_*` in mcp/{claude,codex,gemini,grokbuild,opencode,hermes}.rs. Each call is a full read-modify-write of the target file:
- ~/.claude.json and Gemini: serde_json.
- Codex and Grok: toml_edit.
- OpenCode: read as JSON5, written as sorted plain JSON.
- Hermes: text-level YAML section splicing.

**When projections run.** On every provider switch (provider/mod.rs:2743), every toggle, and after cloud restore (live.rs:1295). For Codex and Grok, the live `[mcp_servers]` is rebuilt purely from the DB on each switch, so anything the importers cannot ingest is deleted. First launch imports from all six apps and merges by id.

**What is solid.** The file writers themselves are careful: atomic temp+rename, Hermes lock and backups, OpenClaw comment-preserving JSON5 with conflict detection, Claude Desktop snapshot rollback.

**Main structural risks:**
1. No shared target abstraction. Six hand-copied converters/importers differ on transport inference, `enabled` handling and field preservation.
2. Specs are validated only inside importers, never on upsert or deep link.
3. Multi-app operations are not transactional. They stop at the first failing app after the DB has already changed.
4. Per-server read-modify-write with no locks (except Hermes and OpenClaw) multiplies writes and allows lost updates.
5. Lossy conversions silently rewrite user-owned fields (Gemini `timeout`, OpenCode `enabled`/`oauth`/`timeout`, Hermes `enabled`) and strip JSONC comments.
6. A dead v3.6 IPC surface, including a write path to ~/.claude.json that bypasses the DB, is still registered.

#### Live config: Codex, Gemini, Grok (`live-config-codex-gemini-grok`)

This scope covers every write cc-switch makes into the CLIs' own config files. config.rs resolves the home, app and Claude paths and provides the shared write primitives: write_json_file (sorted keys), write_text_file, and atomic_write (temp file + rename), used at about 48 production call sites. codex_config.rs (3,497 lines) builds Codex live state:
- auth.json+config.toml writes versus config-only writes; in preserve-official-auth mode the key moves into a provider-scoped experimental_bearer_token.
- Model-catalog projection into cc-switch-model-catalog.json, with the template taken from models_cache.json, then `codex debug models --bundled`, then bundled JSON.
- The official proxy route and the unified 'custom' session bucket.
- toml_edit field edits used by proxy takeover.

codex_history_migration.rs and codex_state_db.rs rewrite session_meta.model_provider in rollout JSONL files and threads.model_provider in state_5.sqlite. They keep timestamped backup generations, device-settings completion markers, a ledger-based restore and a process mutex. gemini_config.rs implements the ~/.gemini/.env codec and sets security.auth.selectedType in settings.json. grok_config.rs validates and edits ~/.grok/config.toml, claude_plugin.rs toggles primaryApiKey in ~/.claude/config.json, and prompt_files.rs maps prompt files per app.

Main structural risks:
1. The write primitive is weaker than its name: no fsync, delete-before-rename on Windows, and credential files created with umask permissions.
2. Lenient readers replace files they can't parse (Gemini settings.json with comments, the Claude plugin config), and the .env codec isn't dotenv-compatible.
3. The history migration swaps out rollout files a running Codex may still be appending to, and aborts on the first bad item.
4. Codex TOML helpers find provider tables inconsistently (inline tables bypass takeover) across 21 parse sites in one oversized module.

The Codex TOML transforms themselves are carefully reasoned and covered by about 1,600 lines of unit tests.

#### SQLite schema, DAOs & usage analytics (`persistence-analytics`)

Scope covers the SQLite layer (database/mod.rs, schema.rs, migration.rs, DAOs, tests) and usage analytics (usage_stats.rs, sql_helpers.rs, usage_cache.rs, commands/usage.rs, usage_events.rs). One rusqlite Connection sits behind a std::sync::Mutex in Database (Arc-shared via AppState) and is locked from 197 lock_conn! sites, including async DAO functions on proxy tokio tasks and 13 synchronous Tauri usage commands that run on the main thread; no WAL, synchronous or busy_timeout pragma is set. Database::init runs create_tables (current DDL plus swallowed legacy ALTERs and a proxy_config DROP/RENAME conversion), then a pre-migration backup, 15 user_version migrations in one SAVEPOINT, INSERT OR IGNORE seeding of 174 prices plus 27 repairs (repeated on every get_model_pricing call) and rollup_and_prune(30). Data flow: the proxy UsageLogger and four session importers write proxy_request_logs (input_token_semantics marks total vs fresh input); rollup_and_prune backfills zero costs, aggregates rows older than local midnight minus 30 days into usage_daily_rollups through the cross-source dedup EXISTS filter, then deletes them; dashboard queries union detail rows with full-day rollups and normalize input via fresh_input_sql; price lookup lowercases candidate IDs with a restricted LIKE prefix fallback; a 200 ms debounced event invalidates every usage query. format!-built SQL only splices internal aliases, constants or validated identifiers; no injection found. Structural risks: business rules duplicated across files (the cache-inclusive app list exists four times and already diverged for grokbuild; model-ID normalization lives in Rust and TS); schema knowledge spread through a 3,024-line schema.rs (41% price data) with fresh installs, upgrades and Database::memory() tests taking different schema paths; one global mutex shared by the proxy hot path, maintenance and main-thread analytics; a 4,153-line usage_stats.rs with hand-copied query scaffolding; and no end-to-end test that retention, dedup and sync preserve dashboard totals.

#### Presets, i18n & icons (`presets-i18n-icons`)

This scope covers the static data behind provider setup. Seven per-app preset catalogs live in src/config: claude 70, claudeDesktop 67, codex 63, gemini 20, opencode 59, openclaw 59 and hermes 60 entries, about 10.7K lines. Each declares its own preset interface. The interfaces repeat about 13 vendor fields (URLs, referral links, partner/promotion keys, category, icon, iconColor, endpointCandidates, templateValues) around an app-specific settingsConfig: an env map, a Codex TOML string, AI-SDK options, or OpenClaw/Hermes provider objects. ProviderForm turns each array into index-based PresetEntry ids ("codex-12"). AddProviderDialog, useProviderCategory and useApiKeyLink then look presets up again by index through per-app if/else chains. Smaller catalogs sit alongside: universal, coding-plan, MCP and UA presets, plus a dead iconInference.ts. src/i18n/index.ts eagerly bundles en/zh/zh-TW/ja (665 KB, about 2,580 keys each), picks the language from localStorage or navigator with zh as the default, and falls back to en. Components carry about 800 inline defaultValue fallbacks, mostly Chinese. src/icons/extracted is a hand-maintained registry of 70 inline SVG strings and 26 bundled raster/large-SVG URLs; metadata.ts drives icon search, and the generator scripts are broken.

Main structural risks: there is no single source of truth. 57 vendors are copied into five or more catalogs, and URLs, protocol-specific path suffixes, model ids, context windows, prices, colors and categories have already drifted. Wrong paths are fatal for OpenCode, OpenClaw and Hermes because they bypass the proxy. There is no schema or catalog-wide test, and unit tests initialise i18n with empty resources, so missing keys are masked by Chinese defaults and only show up in production. Language/locale mapping is duplicated in five places, and <html lang> is hard-coded to zh-CN.

#### Provider domain model & switching (`provider-domain`)

This scope covers the provider data model (src-tauri/src/provider.rs: Provider, ProviderMeta, UniversalProvider) and ProviderService (services/provider/mod.rs, 3986 lines, about 1840 of them inline tests). ProviderService handles CRUD, switching, backfill, extracting/migrating/syncing common-config snippets, validation and universal providers. The scope also covers live.rs (2594 lines: per-app live readers, writers and importers, the JSON/TOML merge-and-strip logic, and takeover-aware sync), the provider DAOs and seeds, and the model-fetch and speed-test helpers. A normal switch touches four stores: the device settings file, SQLite (rows plus is_current), the target app's live files and, under proxy takeover, the live backup. switch() takes a per-app tokio lock (Claude/Codex/Gemini/GrokBuild only), then does one of two things. It either hot-switches through the proxy, which writes before it commits and can roll back, or it runs switch_normal. switch_normal backfills the outgoing provider from live, commits the new current id to settings and the DB, and only then writes live with the common-config snippet. Main structural risks: (1) the normal path is not atomic. A failed live write leaves the current provider flipped, later backfills copy one provider's credentials into another, and the test suite explicitly accepts this. (2) sync_current_to_live, which runs after imports and cloud restores, stops at the first app that fails (for example Claude Desktop on Linux). (3) Only switch() holds the per-app lock. The update, sync and import paths check takeover ownership without it, and post-import sync builds a throwaway AppState with its own lock manager. (4) DAO reads silently replace unparseable or unknown meta with defaults, and many paths re-save whole rows, so the loss becomes permanent. (5) A user-owned Gemini settings.json is replaced when it cannot be parsed, and OAuth mode is guessed from the display name. (6) Per-app rules are spread over 14 match blocks, 6 copies of takeover detection and 12 OMO string checks, so new apps miss cases. The import sync is only tested through a test-only ConfigService.

#### Per-app provider forms & provider list (`provider-forms-apps-list`)

This scope covers the per-app provider editing UI and its helpers. ProviderForm (outside the listed files) hosts app-specific field components (OpenCodeFormFields, OmoFormFields, OpenClawFormFields, HermesFormFields). ClaudeDesktopProviderForm and GrokBuildProviderForm are standalone react-hook-form forms that each re-implement the form shell, preset-selector wiring and model fetching. ProviderPresetSelector renders grouped, searchable presets. The list side is ProviderList (dnd-kit SortableContext, search, failover toggles) → SortableProviderCard → ProviderCard (per-card TanStack queries for health and usage, badges derived from config) → ProviderActions. The Add and Edit dialogs wrap ProviderForm in FullScreenPanel; the Add dialog also embeds the universal-provider panel and modal. On the utility side, providerConfigUtils.ts (1534 lines) combines JSON deep-merge for common-config snippets with about 40 regex/line-based Codex TOML getters and setters. grokBuildConfig.ts round-trips Grok TOML through smol-toml, and textNormalization.ts rewrites typographic quotes.

Main structural risks:
(1) The same data lives in structured state and in raw config text or parent props, and the sync paths lose data. OMO rebuilds local rows from props and drops drafts. Grok Build rebuilds the whole TOML, losing comments, or all content on a parse error. Claude Desktop rewrites routes when modes are toggled.
(2) Helpers rewrite whole documents (quote normalization, Grok stringify), and the TOML header regex only matches exact strings.
(3) Several dialogs throw away unsaved input: tab unmount, Escape, and the universal modal closing before its save resolves.
(4) Model-list editors are copy-pasted across five forms, so validation exists in one copy (OpenCode headers) and not in the others.
(5) List cards are not memoized and each one polls health every 5 s.

Codex TOML setters are well unit-tested. The newer per-app forms (Hermes, OpenClaw, OMO rows) have no component tests, and the JSON half of providerConfigUtils has none.

#### Provider editor core (`provider-forms-core`)

provider-forms-core is the provider editor. ProviderForm.tsx (2,578 lines) routes claude-desktop and grokbuild to their own forms and renders every other app through ProviderFormFull (lines 254-2569: 27 useState, about 25 custom hooks, 99 `appId ===` checks). That component holds the preset selector, the per-app field components (ClaudeFormFields 1,045 lines/58 props, CodexFormFields 1,027/42, GeminiFormFields 212), the raw editors and common-config modals, the endpoint speed test, the Copilot/Codex OAuth device-code sections and the submit pipeline: handleSubmit (hard and soft validation), then performSubmit (settings and meta assembly), then onSubmit. Each app keeps its state differently. Claude edits a JSON string in RHF `settingsConfig` that the root never watches, so its API-key, base-URL, model, template and common-config hooks work from render-time snapshots. Codex holds auth/config/catalog in useCodexConfigState and serializes only at submit. Gemini holds env/config strings plus a partial mirror in RHF. Common config is implemented three times (JSON deep merge, backend toml_edit IPC, env merge; 1,463 hook lines) and is coupled to backend side effects: set_common_config_snippet migrates all providers and rewrites the live config. Main risks are competing sources of truth and stale closures (17 setTimeout(0) re-entrancy flags in hooks), silent fallbacks and no gating on save, per-keystroke global persistence in the Claude snippet modal, whole-text quote normalization of TOML, preset-scoped state that is not reset, cross-app hooks and IPC queries mounted for every app, and positional preset IDs decoded against unfiltered arrays (useProviderCategory; latent until a preset is hidden). There are almost no tests for the config-transforming hooks or the payload builder. Adjacent but out of scope: JsonEditor captures its first onChange, and Copilot detection is a `githubcopilot.com` substring check that the backend proxy repeats.

#### Proxy request pipeline & HTTP clients (`proxy-pipeline`)

This scope is the local HTTP proxy that Claude Code, Codex, Gemini CLI, Grok Build and Claude Desktop are pointed at during takeover. server.rs runs a manual hyper 1.x HTTP/1.1 accept loop around an Axum router (no caller authentication except the Claude Desktop gateway token) and peeks each connection's first 8 KB to capture original header casing. handlers.rs (3,119 lines) parses bodies, builds a RequestContext (handler_context.rs reads app config, rectifier/optimizer settings and the failover queue from SQLite on every request) and calls RequestForwarder::forward_with_retry. forwarder.rs (4,769 lines) owns the failover loop (circuit-breaker probe permits, rectifier retries, Copilot/Codex OAuth tokens, protocol-conversion decisions, header rewriting, 2xx semantic-failure checks) and two upstream transports: pooled reqwest (system proxy, connect timeout) and a hyper raw-write path for native Anthropic traffic (new TCP+TLS per request, explicit proxy only, silent fallback to a webpki-only hyper-util client). response_processor.rs and sse.rs pass through or aggregate SSE and collect usage; failures become ProxyError, mapped by IntoResponse and error_mapper.

Main structural risks: two god functions (forward_with_retry_inner 722 lines, forward 1,115 lines) with 4 hand-copied success paths and 8 failure paths, where probe-permit release depends on every exit being written by hand and cancellation is not covered; two transports that disagree on timeouts, proxy discovery, TLS roots, retries and pooling; error relaying that drops upstream headers and turns semantic failures into 422/500; synchronous SQLite on the hot path under a global mutex; and no end-to-end tests of the loop or transports. Not ticketed (lower value): quadratic take_sse_block aggregation, about four full body clones per attempt, unbounded synchronous decompression, usage collectors retaining every chunk, and no header-read timeout or graceful connection drain.

#### Proxy routing, failover, circuit breaker, rectifiers & usage accounting (`proxy-resilience`)

Scope: proxy routing and resilience plus usage accounting in src-tauri/src/proxy.

For each request, RequestContext (handler_context.rs) reads the proxy, rectifier and optimizer configs and calls ProviderRouter::select_providers once. With auto-failover on, it returns the failover queue filtered by in-memory circuit breakers. These are keyed "app:provider" and built lazily from the per-app config. With failover off, it returns only the current provider.

Forwarder::forward_with_retry_inner then walks the list. For each provider it takes a breaker permit (HalfOpen allows one probe) and clones the body. It applies the opt-in Bedrock thinking optimizer and cache injector, plus the Copilot optimizer, then forwards. On error it first tries same-provider rectifier retries (media, thinking signature, thinking budget), then sorts the error into fail over or return. A success spawns FailoverSwitchManager::try_switch. That hot-switches the current provider under a per-app SwitchLock and rewrites the live CLI configs.

Usage flows from the SSE collector, or the non-stream body, through the TokenUsage parsers to UsageLogger and CostCalculator. Input is treated as fresh or total depending on app type. Rows go into proxy_request_logs, deduplicated against session-log imports by request_id session:{message_id} with INSERT OR REPLACE.

Main risks:
- **Cancellation safety.** The HalfOpen permit is a bare counter. It leaks when hyper drops the handler on client disconnect, and the provider is then never probed again.
- **Breaker design.** The breaker is a non-atomic set of tokio locks and atomics, and its error rate is measured over the breaker's whole lifetime.
- **Duplicated bookkeeping.** Permit and success handling is copy-pasted across about 12 places in the forwarder.
- **Request rewriting.** Rectifiers and optimizers rewrite requests by heuristic and can turn one failed request into a worse one.
- **Accounting drift by protocol.** Empty ids collapse rows into one, Gemini tool-prompt tokens are counted as output, server-tool input is under-counted, and 1h-cache and long-context pricing are missing.
- **Hot-path SQLite.** Synchronous SQLite runs on the request path under one global mutex.

Tests are strong for parsers, model mapping and Gemini URLs, thin for breaker transitions, and absent for failover_switch.rs and switch_lock.rs.

#### Proxy service orchestration & live-config takeover (`proxy-service`)

Scope: ProxyService (src-tauri/src/services/proxy.rs: 7,215 lines, of which 3,180 are production code and 4,035 are tests, 56 tests in all), the proxy, failover and global_proxy Tauri commands, and the DAOs for proxy_config, proxy_live_backup and the failover queue.

ProxyService owns three things: the axum ProxyServer handle, the per-app switch locks, and the live-config takeover protocol. Takeover runs in four steps:
1. Back up the CLI's live config.
2. Sync the live token into the current provider row.
3. Rewrite live to http://127.0.0.1:<port> with the PROXY_MANAGED placeholder.
4. Set proxy_config.enabled.

Teardown has five entry points: set_takeover_for_app(false), stop_with_restore, stop_with_restore_keep_state (runs on every quit), recover_from_crash (at launch) and disable_takeover_for_app_sync (for profiles). They share one fallback chain: backup, then SSOT, then placeholder cleanup. At launch, every app whose enabled flag is still 1 is taken over again. Hot switch rebuilds the backup and the live config from the DB provider, with rollback. The failover queue (providers.in_failover_queue, ordered by sort_index) is driven from three separate places: the failover command, the tray and circuit reset.

Structural risks:
- No single owner for proxy_config state. Six full-row writers, a stale frontend payload and a legacy all-rows mirror that runs on quit overwrite enabled, auto_failover_enabled and per-app tuning.
- Takeover treats the DB provider as the only source of truth, so anything the CLIs write into their live configs while taken over is lost on restore or hot switch.
- Teardown is not atomic per app. Restore runs per app under the lock, but all backups are deleted for every app afterwards without a lock, and any error aborts the whole teardown.
- The listener accepts unauthenticated requests but adds the user's real API keys.
- About 20 per-app match arms, five hardcoded app lists and about 400 dead lines (including a crash-safety flag that does nothing) make every change wide and easy to get out of sync.

The Codex and Grok hot-switch paths are well tested. Quit restore, crash recovery with a real backup, Gemini takeover and turning failover on are not.

#### Tests, CI, tooling & docs (`quality-infra`)

Scope: CC Switch's quality infrastructure. This covers ci.yml (frontend typecheck/prettier/Vitest on Ubuntu; backend fmt/clippy/test on Ubuntu, Windows and macOS) and release.yml (a tag-triggered 5-leg matrix that compiles, signs/notarizes and uploads installers, then echo-assembles the updater latest.json served via /releases/latest). It also covers the labeler/stale/Claude-review/Dependabot automation, the Rust suites (~2,060 unit + 114 integration tests isolated via CC_SWITCH_TEST_HOME and serial_test), the 72 Vitest files where invoke is mocked by command name through MSW, the toolchain/dependency manifests (pnpm lockfile v9, 750-crate Cargo.lock, rust-toolchain 1.95, .node-version 22.12) and the contributor docs.

Key flows: a PR runs CI checks that never produce a build. A tag runs release.yml, which builds every platform with signing secrets in the job environment, publishes a prerelease and generates latest.json for the Tauri updater.

Main structural risks:
(1) The app is first built at tag time. Failures that only a build shows (missing Vite assets, or the Tauri CLI JS/crate mismatch check that the next lockfile refresh will turn on) appear only after a release has started.
(2) The release job has too many privileges. Every build leg gets contents: write, and secrets are pasted into scripts and exported job-wide via GITHUB_ENV while hundreds of crate build scripts run.
(3) Release integrity depends on people getting it right by hand: three version fields edited manually, missing signatures only produce warnings, and latest.json is never validated.
(4) Nothing gates on advisories or unused dependencies, i18n key integrity (10 keys are missing from every locale), lint, coverage, capability/ACL coverage, or drift between frontend command names and Rust commands.
(5) Test isolation relies on convention: 12 direct dirs::home_dir calls, about 10 ad-hoc env guards, and one fixed shared temp home.
(6) Toolchain and docs have drifted: end-of-life Node 20 in CI, Vitest on Vite 5 while the app uses Vite 7, a false MSRV, and outdated prerequisites.

Looking for test gaps also turned up a usage-script QuickJS sandbox with no limits and a missing process:allow-exit permission.

#### Cross-cutting security (`security`)

Scope: a security review across CC Switch's trust boundaries. Covered: the ccswitch:// deep-link pipeline (deeplink/parser.rs, then DeepLinkImportDialog and the *Confirmation.tsx dialogs, then import_{provider,mcp,prompt,skill}_from_deeplink, then ProviderService/McpService/PromptService and the skill DAO). Also the local axum/hyper proxy (server.rs routing, handlers.rs body handling, forwarder credential injection, the PROXY_MANAGED placeholder, the Claude Desktop gateway token), rquickjs usage scripts, skill repo download and extraction, WebDAV/S3 sync (SQL dump/import, skills.zip), secret storage (cc-switch.db, live CLI configs written by config::atomic_write, OAuth stores, settings.json, Gemini .env), logging, CSP/capabilities, and macOS session-resume terminals. Model fetch, speed test and stream check only call endpoints the user typed in, and only when the user acts, so there are no SSRF tickets. Capabilities and open_external (http/https only) look fine.

Key flows: the user confirms one deep link, and that link can save and activate a provider, write MCP servers into live CLI configs, enable prompts, and register skill repos that are downloaded as soon as the Skills page opens. The proxy adds real provider or OAuth credentials to every request that reaches its routes, and those routes have no authentication.

Structural risks: safe helpers exist but are not used everywhere. 1 of 3 zip extractors skips enclosed_name. 4 separate URL-redaction helpers exist alongside log lines that print the raw URL. 2 byte-identical 0600 writers exist, but the generic atomic_write and the SQLite DB use default permissions. A 200 MB DefaultBodyLimit is configured but never applies, because the handlers read the raw body. Trust decisions are made in React dialogs (truncated previews, warnings shown only for flags the backend ignores) instead of being enforced in Rust. Deep-link parameters have no central validation (control characters, git ref syntax, env-key allowlist). No tests cover remote archive extraction, deep-link MCP import, the Codex http_headers path, or usage-script resource limits.

#### Settings, proxy & usage UI (`settings-proxy-usage-ui`)

Scope: the React layer for CC Switch's Settings page (src/components/settings, 21 files), proxy/failover controls (src/components/proxy), the usage dashboard (src/components/usage) and the provider-card quota footers. That is about 14.4k lines.

SettingsPage renders six Radix tabs. Inactive tabs unmount, and the whole page unmounts when the user leaves settings, so any in-flight work kept in component state is lost on navigation.

Most sections autosave via useSettings().autoSaveSettings. The Rectifier, Log and ConnectivityCheck panels hand-roll useEffect+invoke fetches. Proxy, failover, usage and quota data use TanStack Query hooks in src/lib/query and src/hooks; two of those modules define the same proxy query keys with different polling.

ProxyTabContent hosts:
- ProxyPanel: listen address/port, per-app takeover, queue view, polled stats.
- Per-app FailoverQueueManager and AutoFailoverConfigPanel.
- Rectifier and global-proxy settings.

UsageDashboard owns the filters and a refresh interval. These feed UsageHero, a recharts trend chart, a server-paginated request log, stats tables and pricing management. A Tauri event bridge invalidates the whole ["usage"] key namespace on every usage-log-recorded event.

All quota footers except Copilot poll per provider with keep-last-good logic. Timers are cleaned up correctly and tables are paginated, so rendering is not the bottleneck; query churn is.

Main risks:
- Two god components: WebdavSyncSection (1,867 lines of mirrored WebDAV/S3 state) and AboutSection (1,272 lines, with install locks held in component state).
- Per-app lists hard-coded in 8+ places that have already drifted: Grok Build is missing from the failover settings.
- Documented numeric ranges that neither the UI nor the backend enforces.
- A listen address that silently exposes the injected API keys.
- Copy-pasted footer code.
- Query errors shown as empty data.
- About 805 lines of orphaned components.

#### Skills, prompts & session manager (`skills-prompts-sessions`)

This scope spans four subsystems that all read or change other CLIs' files in the user's home directory.

Skills: SkillService (services/skill.rs, 3,150 lines, with one impl spanning about 2,400 lines) downloads GitHub archive ZIPs or local ZIPs and finds SKILL.md directories. It copies them into an SSOT directory (~/.cc-switch/skills, or the shared ~/.agents/skills in Unified mode) and stores InstalledSkill rows with per-app SkillApps flags in SQLite (dao/skills.rs). It then links or copies each skill into every CLI's skills directory (SyncMethod). It also handles hash-based update checks, uninstall backups, importing unmanaged skills, storage migration and skills.sh search.

Prompts: PromptService keeps prompts per app in SQLite and mirrors the one enabled prompt into CLAUDE.md, AGENTS.md or GEMINI.md. It only backfills live edits when a prompt is enabled.

Session manager: seven provider modules (JSONL, JSON and SQLite stores) are scanned in parallel threads on every list refresh. Full transcripts are loaded on demand, and deletes are checked against canonicalized provider roots. Resume goes through a macOS-only osascript/open launcher that duplicates the one in commands/misc.rs.

Session-usage parsers: Claude, Codex, Gemini and OpenCode logs are imported into proxy_request_logs every 60 s. They track progress with line-count or mtime cursors in session_log_sync and deduplicate against proxy rows by exact token match.

Main structural risks:
- File changes take several steps, are not atomic and ignore conflicts. The same "destination exists" check deletes the directory in one install path and silently reuses it in another, and saving a prompt can truncate the live file.
- Heavy I/O runs on the Tauri main thread or on tokio workers.
- Session scans cache nothing, and usage cursors force whole-file rescans.
- Logic is duplicated: two ZIP extractors, two terminal launchers, four ~115-line usage insert functions and three JSONL walkers.
- Tests cover happy paths but not partial writes, UTF-8 boundaries, conflicts or failure recovery.

#### WebDAV/S3 sync, backups, import/export & deep links (`sync-backup-deeplink`)

Scope: cloud sync (services/sync_protocol.rs, webdav.rs + webdav_sync.rs, s3.rs + s3_sync.rs, webdav_auto_sync.rs / s3_auto_sync.rs, commands/{webdav_sync,s3_sync,sync_support,import_export}.rs), SQLite backup/import/restore (database/backup.rs), project profiles (services/profile.rs, dao/profiles.rs) and ccswitch:// deep links (deeplink/*, the URL handlers in lib.rs, DeepLinkImportDialog and deeplink/*Confirmation.tsx).

Key flows: protocol v2 uploads db.sql (an SQL dump without the log tables) and skills.zip, then manifest.json with a sha256 and size per artifact. Download verifies both, runs the SQL in a temp DB, migrates it, restores local-only tables, Backup-copies the result into the main connection and re-projects live configs. A SQLite update_hook feeds a debounced auto-upload worker per backend. Backups are full SQLite copies rotated by mtime, and restore copies the chosen file straight into the main DB. Deep links are parsed in Rust, emitted to the webview, merged with inline config, confirmed and imported. Profiles snapshot and apply provider, MCP, skill and prompt selections per scope.

Strengths: artifacts are verified by hash and size, archives have zip-slip and entry/size limits, imports go through a temp DB with skills rollback, a URL redaction helper exists, and the parser and protocol helpers have solid unit tests.

Structural risks: restore skips the temp-DB validation path, and its own rotation can delete the restore source. Sync is last-writer-wins: the status hashes are written but never read, multi-object commits happen in place, and nothing detects conflicts. The sync boundary is per table and leaks device-local state (usage scan offsets, proxy takeover flags, the current-project pointer). Deep-link imports have side effects beyond what the dialog promises, and one macOS path logs raw secret-bearing URLs. WebDAV and S3 are parallel copy-paste stacks with separate locks, drifting behavior and no transport seam for end-to-end tests.

#### Protocol adapters: Anthropic/OpenAI-chat, Gemini, Copilot (`transforms-anthropic-gemini-copilot`)

This scope covers the Claude-facing protocol adapters in src-tauri/src/proxy/providers, which let Claude Code use OpenAI Chat-compatible, Gemini-native and GitHub Copilot upstreams.

Request path: forwarder.rs resolves a string api_format (anthropic, openai_chat, openai_responses or gemini_native; for Copilot, the live /models vendor picks responses or chat). claude.rs::transform_claude_request_for_api_format then dispatches to transform.rs (anthropic_to_openai) or to transform_gemini.rs (anthropic_to_gemini_with_shadow plus gemini_schema.rs).

Response path: handlers.rs picks streaming.rs (OpenAI chunk to Anthropic SSE), streaming_gemini.rs, or a non-streaming converter.

Gemini thought signatures and synthesized call ids are kept between turns in an in-memory GeminiShadowStore (200 sessions x 64 turns, keyed by provider and session) and replayed into later requests. copilot_auth.rs handles device flow, token exchange, and per-account endpoint and model discovery, all behind an outer Arc<RwLock<CopilotAuthManager>>.

Structural risks:
1. Each protocol has separate streaming and non-streaming state machines, plus a third hardened chat aggregator in handlers.rs. Fixes C9, C12, C15, C17 and C18 exist only in that aggregator, so error, finish, id and usage handling diverge. The OpenAI and Gemini streams turn mid-stream errors and truncation into end_turn, and empty ids collapse usage dedup keys.
2. Gemini shadow replay matches turns by position and tool name, and overwrites client history with the matched turn.
3. streaming.rs is a ~520-line generator with 20 hand-written SSE emitters. Its strict serde structs silently drop any chunk that does not fit them.
4. Format names and Copilot detection are plain strings, duplicated in 5+ places, next to dead ProviderType and transform_response scaffolding.
5. Copilot control-plane calls run under long-held locks, with 600 s timeouts and caches that never expire.

There are many unit tests, but each covers one fixture; nothing checks protocol invariants across converters.

#### Codex (Responses) <-> Chat Completions bridge (`transforms-codex-chat`)

Scope: the bridge that lets the Codex CLI (an OpenAI Responses API client) use upstreams that only speak Chat Completions.

Request path:
- handlers.rs builds a CodexToolContext, flattening namespace, custom and tool_search tools into Chat function names.
- CodexChatHistoryStore::enrich_request restores the tool calls and reasoning_content that Codex strips. It keys them by previous_response_id or by a unique call_id. The store is in memory and capped at 512 responses.
- responses_to_chat_completions_with_reasoning converts the input items into messages. It groups pending tool calls, attaches real or placeholder reasoning, and hoists every system or developer message to the head. It also applies the provider reasoning parameters that codex.rs infers.

Response path:
- ChatToResponsesState (streaming_codex_chat.rs) maps Chat SSE deltas onto the Responses event lifecycle through the codex_responses_sse builders. It handles one text item, one reasoning item, inline <think> detection and index-ordered tool calls. The output is teed into the history store.
- chat_completion_to_response_with_context handles JSON bodies.
- handlers.rs::chat_sse_to_response_value aggregates SSE for non-stream clients.

Main structural risks:
1. Three Chat-SSE parsers have drifted apart. The hardened one (fixes C2/C3/C9/C12/C15/C17) sits on the rarely used non-stream path. Codex always streams, so it goes through the unhardened converter.
2. The Chat and Anthropic Responses emitters duplicate one state machine. They disagree on JSON fallback, EOF handling, whether the terminal event is idempotent, and status mapping.
3. Correctness depends on ids from the upstream. Constant fallback ids feed a cache that is bounded only by response count.
4. transform_codex_chat.rs (3.5k lines) is a hub. It hosts protocol-neutral code that the Anthropic bridge and all Codex error paths import.
5. Some risks are unverified. /responses/compact goes through the same conversion with no compaction semantics. Encrypted reasoning_details are never round-tripped. output_format is declared but never read.

#### Responses <-> Anthropic bridges & Codex OAuth (`transforms-responses-anthropic`)

This scope covers the two bridges between OpenAI Responses and Anthropic Messages, plus ChatGPT (Codex OAuth) credentials.

**Codex → Anthropic upstream:** `responses_request_to_anthropic` (transform_codex_anthropic.rs) uses `CodexToolContext` (from transform_codex_chat) to flatten function, namespace, custom and tool_search tools. It then:
- re-nests the flat `input[]` into alternating user/assistant messages and drops incomplete tool turns;
- turns thinking on only when a signed thinking block can be replayed;
- maps effort to a thinking budget or to adaptive thinking.

Responses come back through `AnthropicToResponsesState` (streaming_codex_anthropic.rs), which emits events with the shared `codex_responses_sse` builders, or through JSON and mislabelled-SSE aggregation fallbacks. Anthropic signed thinking travels in `reasoning.encrypted_content` inside a private `ccswitch-anthropic-thinking-v1:` envelope.

**Claude Code → Responses upstream:** `anthropic_to_responses` (transform_responses.rs) lifts tool_use/tool_result to top-level items and applies the Codex OAuth contract (store:false, encrypted reasoning, forced stream). Streams are converted by the 1,244-line `create_anthropic_sse_stream_from_responses`. OpenAI reasoning items round-trip inside thinking signatures under `ccswitch-openai-reasoning-v1:` (reasoning_bridge.rs).

**Credentials:** `CodexOAuthManager` runs the device-code login, keeps multi-account refresh tokens in codex_oauth_auth.json (0600 on Unix) and caches access tokens behind per-account refresh mutexes. The commands layer also wraps it in an outer tokio RwLock.

**Main structural risks:**
- Each direction has 2–4 hand-written state machines (live stream, JSON returned to a stream request, mislabelled-SSE aggregation, non-stream). Their behaviour has already drifted on usage, truncation and unsigned thinking.
- One macro-bodied god function receives most Responses fixes; rustfmt cannot format it.
- SSE parsing and end-of-stream handling are re-implemented in each module.
- Private envelopes and foreign tool ids leak to native upstreams after a provider switch or failover.
- OAuth persistence and locking are not safe against crashes, slow auth servers or concurrent saves.

Test coverage is broad (about 200 tests) but rarely checks stream lifecycle invariants.

</details>

## Baseline signals (measured at the start of the phase)

- `pnpm install --frozen-lockfile`: OK
- `pnpm typecheck` (tsc --noEmit): PASS
- `pnpm format:check` (prettier): PASS
- `pnpm test:unit` (vitest 2.1.9): PASS — 72 files, 462 tests, ~24s
- No ESLint config or `lint` script, although CONTRIBUTING.md documents `pnpm lint` and "ESLint for linting".
- CONTRIBUTING.md i18n section lists `src/locales/{en,zh,ja}/translation.json` (actual: `src/i18n/locales/{en,zh,zh-TW,ja}.json`) and says "three languages" (there are four: en, zh, zh-TW, ja).
- i18n parity: en/zh/ja have 2583 keys each; zh-TW has 2555 (30 missing, e.g. settings.manualInstallCommands, settings.updateAllTools, settings.toolInstall...; 2 stale extras: settings.oneClickInstall, providerForm.partnerPromotion.aicoding). ~140-156 values per locale identical to English.
- Toolchain drift: `.node-version` = 22.12.0, CI (ci.yml, release.yml) uses Node 20, CONTRIBUTING says Node 18+; `packageManager` not pinned in package.json while CI pins pnpm 10.12.3 (local pnpm 10.28.0).
- Major-version-behind deps (pnpm outdated): react/react-dom 18->19, @types/react 18->19, vite 7->8, vitest 2.1.9->5.1, @vitejs/plugin-react 4->6, typescript 5.9->7.0, tailwindcss 3->4, i18next 25->27, react-i18next 16->18, framer-motion 12->15, lucide-react 0.542->1.x, @hookform/resolvers 5->7, msw 2->3, jsdom 25->31, @testing-library/jest-dom 6->8, @types/node 20->26, code-inspector-plugin 1->2.
- `cargo fmt --check`: PASS
- `cargo clippy --all-targets -- -D warnings`: PASS (default lint groups only)
- `cargo test --no-fail-fast`: lib unit tests 2007 passed / 2 ignored (s3.rs:883, s3.rs:893); integration tests pass except:
- `tests/support.rs` is auto-discovered by Cargo as its own (empty) integration test binary *and* included via `#[path = "support.rs"] mod support;` in each test, which is why it needs `#[allow(dead_code)]` on helpers (idiomatic fix: tests/support/mod.rs or tests/common/mod.rs).
- Duplicate crate versions in the dependency graph: reqwest 0.12 (ours) + 0.13 (pulled by tauri-plugin-updater 2.10), tower 0.4 + 0.5, tower-http 0.5 + newer, toml 0.8 + newer, toml_edit x4, thiserror 1 + 2, dirs x3, webpki-roots x2, syn 1 + 2, etc.

## Success metrics

| Metric | Today | Target at end of phase |
|---|---|---|
| Known P0/P1 defects | 57 | 0 |
| Integration tests passing as root | 2/26 in import_export_sync | 26/26 |
| zh-TW missing locale keys | 30 | 0 (enforced in CI) |
| Largest Rust module | services/proxy.rs 7,215 lines | < 2,000 lines |
| Largest React component | ProviderForm.tsx 2,578 lines | < 1,000 lines |

## Risks and mitigations

| Risk | Mitigation |
|---|---|
| Proxy authentication breaks existing CLI setups that call the proxy directly. | Write the token into the takeover config automatically; allow an opt-out setting for one release. |
| JSONC/TOML in-place editing changes formatting users rely on. | Round-trip tests with comments and unknown keys for every writer. |
| Large refactors collide with upstream churn. | Refactors go last (M5), each behind characterization tests, and are split into small commits. |
| Platform-specific fixes (Windows/macOS) cannot be validated on Linux CI. | Unit-test the pure logic; mark platform paths for manual QA. |

## How this plan was produced

- Collected baseline signals: typecheck, prettier, vitest, cargo fmt/clippy/test, dependency and locale audits.
- 22 explorer agents each reviewed one subsystem and proposed 13-14 evidence-backed tickets (306 total).
- A separate verifier per subsystem re-read the cited code and confirmed (199) or corrected (107) each candidate; none were refuted.
- 100 tickets were selected by severity, user impact and coverage; overlapping candidates were merged (see each ticket's Related list).
