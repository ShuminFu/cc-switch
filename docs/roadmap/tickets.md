# CC Switch — next phase tickets

_100 tickets, generated 2026-12-13 from commit `613fef7`. See [next-phase-plan.md](./next-phase-plan.md) for goals, milestones and sequencing. Line numbers refer to that commit._

Legend: **P0** data loss / security / crash on a common path · **P1** user-visible bug or major maintainability blocker · **P2** medium · **P3** low. Effort: **S** ≤ ½ day · **M** 1–2 days · **L** 3–5 days · **XL** > 1 week.

## Index

| ID | Title | P | Bucket | Type | Effort | Milestone |
|---|---|---|---|---|---|---|
| [CCS-001](#ccs-001) | Enforce backend test isolation: ban direct dirs::home_dir and share one TestHome guard | P2 | Improve | testing | M | M1 |
| [CCS-002](#ccs-002) | Add an i18n integrity test to CI and add the 10 keys missing from every locale | P2 | Fix | i18n | S | M1 |
| [CCS-003](#ccs-003) | Fail tests on unmocked Tauri commands and add an invoke/generate_handler contract test | P2 | Improve | testing | M | M1 |
| [CCS-004](#ccs-004) | Build the renderer and Tauri app in PR CI rather than first building at release time | P2 | Improve | reliability | M | M1 |
| [CCS-005](#ccs-005) | Unify frontend toolchain: pin Node/pnpm, run Vitest on Vite 7, add coverage and ESLint | P2 | Improve | dx | L | M1 |
| [CCS-006](#ccs-006) | Scope release workflow token and keep signing secrets away from third-party build code | P1 | Fix | security | M | M1 |
| [CCS-007](#ccs-007) | Fail releases on version drift, missing signatures or an incomplete updater latest.json | P1 | Fix | reliability | M | M1 |
| [CCS-008](#ccs-008) | Grant process:allow-exit so the database-upgrade Quit button can exit the app | P2 | Fix | bug | S | M1 |
| [CCS-009](#ccs-009) | Prevent backup restore from rotating away its own source and restoring an empty database | P0 | Fix | bug | M | M2 |
| [CCS-010](#ccs-010) | Fix zip-slip in skill repo download and validate repo owner/name/branch | P0 | Fix | security | M | M2 |
| [CCS-011](#ccs-011) | Re-sync live app configs after restoring a DB backup to avoid cross-provider backfill | P1 | Fix | bug | S | M2 |
| [CCS-012](#ccs-012) | Detect remote changes before auto-sync uploads instead of blindly overwriting the remote | P1 | Fix | bug | M | M2 |
| [CCS-013](#ccs-013) | Parse Gemini settings.json as JSONC and stop resetting it to {} on parse errors | P1 | Fix | bug | M | M2 |
| [CCS-014](#ccs-014) | Stop Codex history migration from replacing rollout files Codex is appending to | P1 | Fix | bug | M | M2 |
| [CCS-015](#ccs-015) | Stop prompt saves and disables from wiping live CLAUDE.md/AGENTS.md without backfill | P1 | Fix | bug | M | M2 |
| [CCS-016](#ccs-016) | Stop skill installs from deleting or silently adopting unmanaged SSOT directories | P1 | Fix | bug | M | M2 |
| [CCS-017](#ccs-017) | Fix session tail reader losing all tail lines when the 16 KB window splits a UTF-8 char | P1 | Fix | bug | S | M2 |
| [CCS-018](#ccs-018) | Make shell-rc env deletion line-precise, syntax-safe, newline-preserving and atomic | P1 | Fix | bug | M | M2 |
| [CCS-019](#ccs-019) | Commit the current provider only after the live config write succeeds (switch/add/update) | P1 | Fix | bug | M | M2 |
| [CCS-020](#ccs-020) | Isolate per-app failures in sync_current_to_live and gate Claude Desktop by platform | P1 | Fix | bug | S | M2 |
| [CCS-021](#ccs-021) | Preserve in-app edits to taken-over Claude/Codex live configs on restore and hot switch | P1 | Fix | bug | L | M2 |
| [CCS-022](#ccs-022) | Stop per-app failover config saves from overwriting takeover and auto-failover flags | P1 | Fix | bug | M | M2 |
| [CCS-023](#ccs-023) | Authenticate local proxy callers and reject browser/DNS-rebinding requests | P1 | Fix | security | M | M2 |
| [CCS-024](#ccs-024) | Stop provider terminals from leaving API keys in world-readable temp files | P1 | Fix | security | S | M2 |
| [CCS-025](#ccs-025) | Unify deep-link intake: buffer cold-start links, dedupe macOS, stop logging raw URLs | P1 | Fix | security | M | M2 |
| [CCS-026](#ccs-026) | Show full MCP server specs and an always-on write warning in the deep-link confirmation | P1 | Fix | security | M | M2 |
| [CCS-027](#ccs-027) | Honor the deep-link enabled flag for MCP/prompt imports and stop blanking prompt files | P1 | Fix | security | M | M2 |
| [CCS-028](#ccs-028) | Reject CR/LF in Gemini .env values and control characters in deep-link parameters | P1 | Fix | security | S | M2 |
| [CCS-029](#ccs-029) | Treat MCP headers as a core field in Codex TOML conversion to stop logging tokens | P1 | Fix | bug | S | M2 |
| [CCS-030](#ccs-030) | Freeze the effective app config dir at startup; stop runtime override refreshes | P1 | Fix | bug | M | M2 |
| [CCS-031](#ccs-031) | Keep backend-owned fields out of save_settings and merge under the settings lock | P1 | Fix | bug | M | M2 |
| [CCS-032](#ccs-032) | Write settings.json atomically and stop silently resetting it on parse errors | P1 | Fix | reliability | M | M2 |
| [CCS-033](#ccs-033) | Warn before binding the proxy to a non-loopback address and de-duplicate proxy-config toasts | P2 | Fix | security | S | M2 |
| [CCS-034](#ccs-034) | Sandbox usage scripts: CPU deadline, memory/stack limits, off-runtime execution, body cap | P2 | Fix | reliability | M | M2 |
| [CCS-035](#ccs-035) | Create secret-bearing live config and backup files with 0600 instead of the umask | P2 | Fix | security | M | M2 |
| [CCS-036](#ccs-036) | Harden config::atomic_write: no delete-before-rename on Windows, fsync, temp cleanup | P2 | Fix | reliability | M | M2 |
| [CCS-037](#ccs-037) | Restrict SQL backup/sync import to expected statements; block ATTACH and triggers | P2 | Fix | security | M | M2 |
| [CCS-038](#ccs-038) | Enforce a real request-body limit and header-read timeout on the local proxy | P2 | Fix | reliability | S | M2 |
| [CCS-039](#ccs-039) | Keep device-local state out of sync (usage scan offsets, proxy flags, current project) | P2 | Fix | bug | M | M2 |
| [CCS-040](#ccs-040) | Release HalfOpen circuit-breaker permits when a forwarding attempt is cancelled | P1 | Fix | bug | M | M3 |
| [CCS-041](#ccs-041) | Preserve upstream status semantics and headers when relaying failures to clients | P1 | Fix | bug | M | M3 |
| [CCS-042](#ccs-042) | Apply first-byte, connect and body timeouts consistently on the hyper raw transport | P1 | Fix | bug | M | M3 |
| [CCS-043](#ccs-043) | Honor system proxy settings on the hyper raw transport like the reqwest client does | P1 | Fix | bug | M | M3 |
| [CCS-044](#ccs-044) | Fix cost backfill over-billing cached input tokens for Grok Build rows | P1 | Fix | bug | S | M3 |
| [CCS-045](#ccs-045) | Normalize model IDs on save so custom prices with uppercase letters are matched | P1 | Fix | bug | S | M3 |
| [CCS-046](#ccs-046) | Stop failing Codex chat streams on `error: null` chunks; port aggregator chunk hardening | P1 | Fix | bug | M | M3 |
| [CCS-047](#ccs-047) | Handle JSON bodies and an unterminated final SSE frame on the Codex chat stream path | P1 | Fix | bug | M | M3 |
| [CCS-048](#ccs-048) | Convert structured function_call_output content instead of JSON-stringifying it | P1 | Fix | bug | M | M3 |
| [CCS-049](#ccs-049) | Stop Gemini shadow replay from overwriting client assistant turns by position or name | P1 | Fix | bug | M | M3 |
| [CCS-050](#ccs-050) | Fix tool_result, image and document conversion in the Anthropic→Chat transform | P1 | Fix | bug | M | M3 |
| [CCS-051](#ccs-051) | Report mid-stream errors and unfinished streams in the OpenAI→Anthropic SSE converter | P1 | Fix | bug | M | M3 |
| [CCS-052](#ccs-052) | Stop stripping underscore-prefixed keys inside tool-call arguments and schema values | P2 | Fix | bug | S | M3 |
| [CCS-053](#ccs-053) | Handle response.incomplete, error and data-only events in the Responses SSE aggregator | P2 | Fix | bug | S | M3 |
| [CCS-054](#ccs-054) | Treat empty upstream message ids as missing so usage rows stop overwriting each other | P2 | Fix | bug | S | M3 |
| [CCS-055](#ccs-055) | Stop quit cleanup from copying Claude's retries/timeouts onto every app's proxy_config | P2 | Fix | bug | S | M3 |
| [CCS-056](#ccs-056) | Stop re-seeding deleted built-in model prices on every pricing read and startup | P2 | Fix | bug | M | M3 |
| [CCS-057](#ccs-057) | Fix Chat-to-Responses termination: empty [DONE] streams, truncated tools, content_filter | P2 | Fix | bug | M | M3 |
| [CCS-058](#ccs-058) | Report truncated, errored and malformed Gemini streams instead of a fake end_turn | P2 | Fix | bug | M | M3 |
| [CCS-059](#ccs-059) | Drop the outer RwLock write guard on CopilotAuthManager so login can't stall proxying | P2 | Fix | reliability | S | M3 |
| [CCS-060](#ccs-060) | Bound Codex OAuth token calls with timeouts and stop holding the state write lock | P2 | Fix | reliability | M | M3 |
| [CCS-061](#ccs-061) | Fix MCP import transport inference: Codex url-only servers are skipped, then deleted | P1 | Fix | bug | S | M4 |
| [CCS-062](#ccs-062) | Stop Gemini MCP sync from overwriting every server's timeout with 60 s | P1 | Fix | bug | S | M4 |
| [CCS-063](#ccs-063) | Make MCP delete/upsert best-effort per app and stop orphaning live entries on failure | P1 | Fix | bug | M | M4 |
| [CCS-064](#ccs-064) | Preserve OpenCode/Hermes per-server fields and enabled:false across MCP sync and toggle | P1 | Fix | bug | M | M4 |
| [CCS-065](#ccs-065) | Fix OMO custom agent/category rows vanishing on first edit | P1 | Fix | bug | M | M4 |
| [CCS-066](#ccs-066) | Stop Grok Build form from discarding or reformatting the user's raw config.toml | P1 | Fix | bug | M | M4 |
| [CCS-067](#ccs-067) | Block Codex/Gemini save on invalid JSON instead of silently re-saving the stale config | P1 | Fix | bug | S | M4 |
| [CCS-068](#ccs-068) | Give the Claude common-config modal a draft; persist only on Save and make Cancel revert | P1 | Fix | bug | M | M4 |
| [CCS-069](#ccs-069) | Stop Claude structured field edits from overwriting raw JSON edits (stale snapshots) | P1 | Fix | bug | M | M4 |
| [CCS-070](#ccs-070) | Fix protocol-specific base-URL paths in OpenCode, OpenClaw and Hermes presets | P1 | Fix | bug | S | M4 |
| [CCS-071](#ccs-071) | Make FullScreenPanel stack-aware so Escape and scroll lock affect only the top panel | P1 | Fix | bug | M | M4 |
| [CCS-072](#ccs-072) | Detect conflicting same-ID MCP specs on import and deep link instead of overwriting | P2 | Fix | bug | M | M4 |
| [CCS-073](#ccs-073) | Make Codex history migrations skip failing files instead of aborting the whole run | P2 | Fix | reliability | M | M4 |
| [CCS-074](#ccs-074) | Normalize curly quotes only when they break TOML parsing, not inside string values | P2 | Fix | bug | S | M4 |
| [CCS-075](#ccs-075) | Persist preset partner metadata (isPartner, partnerPromotionKey) without draft endpoints | P2 | Fix | bug | S | M4 |
| [CCS-076](#ccs-076) | Reset preset-scoped state on preset switch (apiFormat, key field, full URL, endpoints) | P2 | Fix | bug | S | M4 |
| [CCS-077](#ccs-077) | Localize provider-form validation messages and add the two missing i18n keys | P2 | Fix | i18n | M | M4 |
| [CCS-078](#ccs-078) | Correct OpenClaw preset costs (~1000x too low) and the Bedrock Haiku model id/pricing | P2 | Fix | bug | S | M4 |
| [CCS-079](#ccs-079) | Keep monochrome provider icons visible in dark mode (#000000 on currentColor SVGs) | P2 | Fix | ux | S | M4 |
| [CCS-080](#ccs-080) | Keep cwd, unknown fields and the server ID when applying the MCP wizard in edit mode | P2 | Fix | bug | S | M4 |
| [CCS-081](#ccs-081) | Report skill update-check failures instead of claiming all skills are up to date | P2 | Fix | bug | M | M4 |
| [CCS-082](#ccs-082) | Normalize Tauri invoke rejections into Error objects so failure toasts are never blank | P2 | Fix | bug | M | M4 |
| [CCS-083](#ccs-083) | Fix cloud-sync enabled-state mismatch that makes Upload fail with a generic error | P2 | Fix | bug | M | M4 |
| [CCS-084](#ccs-084) | Let profiles record 'no active prompt' so applying a project disables the old prompt | P2 | Fix | bug | M | M4 |
| [CCS-085](#ccs-085) | Build S3 keys from encoded segments, sign the same path, and handle AWS China endpoints | P2 | Fix | bug | M | M4 |
| [CCS-086](#ccs-086) | Add a mock-upstream integration harness for the forwarder retry loop and transports | P1 | Improve | testing | L | M5 |
| [CCS-087](#ccs-087) | Add tests for quit restore, crash recovery, Gemini takeover and failover enablement | P2 | Improve | testing | M | M5 |
| [CCS-088](#ccs-088) | Add parser and transport tests for subscription.rs (1 test) and balance.rs (0 tests) | P2 | Improve | testing | M | M5 |
| [CCS-089](#ccs-089) | Add catalog-wide invariant tests for all provider preset catalogs | P2 | Improve | testing | M | M5 |
| [CCS-090](#ccs-090) | Stamp fresh databases at SCHEMA_VERSION and test schema equivalence with upgrades | P2 | Improve | testing | M | M5 |
| [CCS-091](#ccs-091) | Split services/proxy.rs (7,215 lines) into a services/proxy/ module tree | P2 | Refactor | refactor | M | M5 |
| [CCS-092](#ccs-092) | Split forward_with_retry_inner into an attempt state machine with single bookkeeping | P2 | Refactor | refactor | L | M5 |
| [CCS-093](#ccs-093) | Extract a shared Anthropic SSE writer and finish/usage mappers for all converters | P2 | Refactor | refactor | L | M5 |
| [CCS-094](#ccs-094) | Introduce an McpTarget trait and project MCP with one read and one write per app | P2 | Refactor | refactor | L | M5 |
| [CCS-095](#ccs-095) | Split schema.rs into DDL, per-version migration modules and pricing seed data | P2 | Refactor | refactor | M | M5 |
| [CCS-096](#ccs-096) | Introduce a query-key registry and shared invalidation helpers for the data layer | P2 | Refactor | refactor | M | M5 |
| [CCS-097](#ccs-097) | Decompose App.tsx and replace scattered app checks with a capability map | P2 | Refactor | refactor | L | M5 |
| [CCS-098](#ccs-098) | Split ProviderFormFull into per-app editors and stop mounting other apps' hooks/queries | P2 | Refactor | refactor | L | M5 |
| [CCS-099](#ccs-099) | Split lib.rs run() into bootstrap modules with table-driven startup imports | P2 | Refactor | refactor | L | M5 |
| [CCS-100](#ccs-100) | Delete dead response_handler.rs, ProxySession and unused usage parsers | P2 | Refactor | refactor | S | M5 |

## M1 · Guardrails

<a id="ccs-001"></a>

### CCS-001 — Enforce backend test isolation: ban direct dirs::home_dir and share one TestHome guard

**P2** · Improve (testing) · effort **M** · area `quality-infra` (Tests, CI, tooling & docs) · epic E8 (Quality and release guardrails) · confidence high

**Where:** `src-tauri/src/config.rs:22-33`, `src-tauri/src/services/skill.rs:3070-3084`, `src-tauri/tests/support.rs:7-23`, `src-tauri/src/claude_plugin.rs:14`, `src-tauri/src/settings.rs:708-720`, `src-tauri/src/app_store.rs:109-121`, `src-tauri/src/prompt_files.rs:50`, `src-tauri/src/services/env_manager.rs:70`, `src-tauri/src/commands/misc.rs:1502`, `src-tauri/src/session_manager/providers/opencode.rs:22`, `src-tauri/src/grok_config.rs:486-514`, `src-tauri/src/openclaw_config.rs:927-948`, `src-tauri/src/deeplink/tests.rs:14-56`

**Problem.** On Windows, dirs ignores HOME and USERPROFILE. Any test that reaches one of the 12 direct call sites therefore reads or writes the real ~/.claude, ~/.codex and so on of the developer or CI runner, as already happened with tests/skill_sync.rs.

A failed assertion inside a helper without Drop leaves CC_SWITCH_TEST_HOME pointing at a deleted temp dir, which causes unrelated failures in later tests.

Every integration-test process deletes the shared fixed directory when it starts. Two concurrent cargo test runs (e.g. from two worktrees), or switching to cargo-nextest (one process per test), make tests delete each other's home mid-run.

**Evidence.**

src-tauri/src/services/skill.rs:3070-3072 records an earlier isolation failure caused by exactly this pattern:
```
// 回归：曾直呼 dirs::home_dir() 绕过 CC_SWITCH_TEST_HOME——Unix 上碰巧跟 $HOME
// 一致所以测试能过，Windows 上 dirs 走 Known Folder API，测试隔离整体失效
// （tests/skill_sync.rs 扫到 runner 真实用户目录）。
```
src-tauri/tests/support.rs:10-12:
```
let base = std::env::temp_dir().join("cc-switch-test-home");
if base.exists() {
    let _ = std::fs::remove_dir_all(&base);
```
- 12 call sites in 8 files still bypass config.rs:22-33 get_home_dir(): claude_plugin.rs:14, settings.rs:710/714/718, app_store.rs:111/115/119, prompt_files.rs:50, services/env_manager.rs:70, commands/misc.rs:1502, session_manager/providers/opencode.rs:22 and panic_hook.rs:23. The settings.rs and app_store.rs sites are two identical copies of a '~' path resolver.
- About ten hand-written env guards exist: deeplink/tests.rs:14, services/skill.rs:3073, services/proxy.rs:3198, services/provider/mod.rs:149, proxy/provider_router.rs:290, app_config.rs:1033, codex_history_migration.rs:1289, hermes_config.rs:1157, openclaw_config.rs:927 and grok_config.rs:486.
- Some restore env vars without Drop, so a panic skips the restore: grok_config.rs:511-514 and openclaw_config.rs:939-946.
- There is no clippy.toml.

**Proposal.** - Add src-tauri/clippy.toml with `disallowed-methods = [{ path = "dirs::home_dir", reason = "use crate::config::get_home_dir" }]`, plus a single #[allow] in config.rs.
- Route the 12 call sites through get_home_dir and merge the duplicated settings.rs/app_store.rs resolvers.
- Provide one cfg(test) TestHome RAII guard that takes the serial_test lock, sets CC_SWITCH_TEST_HOME, HOME and USERPROFILE, and restores them on Drop. Migrate the ad-hoc guards to it.
- Give each process in tests/support.rs its own tempfile::TempDir.
- Add a Linux CI test run with HOME pointing at a read-only directory, so any test that escapes isolation fails.

**Acceptance criteria**

- [ ] `cargo clippy --all-targets -- -D warnings` fails on any new dirs::home_dir() call outside config.rs.
- [ ] All env-mutating tests use the shared guard; no test restores environment variables by hand.
- [ ] Two concurrent integration-test runs pass, because each process uses its own temp home.
- [ ] The CI test run passes with an unwritable real HOME.

_Related:_ quality-infra#8

---

<a id="ccs-002"></a>

### CCS-002 — Add an i18n integrity test to CI and add the 10 keys missing from every locale

**P2** · Fix (i18n) · effort **S** · area `quality-infra` (Tests, CI, tooling & docs) · epic E8 (Quality and release guardrails) · confidence high

**Where:** `src/hooks/useProxyStatus.ts:72-73`, `src/hooks/useProxyStatus.ts:84`, `src/components/usage/RequestLogTable.tsx:280`, `src/components/usage/RequestDetailPanel.tsx:289`, `src/App.tsx:757`, `src/components/providers/forms/ProviderForm.tsx:1071`, `src/components/providers/forms/ProviderForm.tsx:1100`, `src/components/providers/forms/ProviderForm.tsx:1126`, `src/components/providers/forms/GrokBuildProviderForm.tsx:304`, `src/components/providers/forms/hooks/useCodexCommonConfig.ts:324`, `src/components/proxy/FailoverToggle.tsx:46`, `src/components/proxy/ClaudeDesktopRouteToggle.tsx:45`, `src/hooks/useProviderActions.ts:218`, `tests/setupTests.ts:12-22`

**Problem.** English, Japanese and Traditional-Chinese users see Simplified-Chinese fallback text in toasts and tables. Examples: '代理服务已停止' after stopping the proxy, '未定价' in the request log, and '停止代理服务失败: ...' when stopping fails. Any new key added without locale entries ships the same way, because nothing detects it.

**Evidence.**

src/hooks/useProxyStatus.ts:72-73 and src/components/usage/RequestLogTable.tsx:280:
```
t("proxy.server.stopped", {
  defaultValue: "代理服务已停止",
? t("usage.unpriced", "未定价")
```
Ten keys used in src are present in none of src/i18n/locales/{en,zh,zh-TW,ja}.json (13 call sites):
- provider.duplicateLiveIdsLoadFailed (App.tsx:757)
- providerForm.requiredFields (GrokBuildProviderForm.tsx:304)
- providerForm.providerKeyStatusLoading (ProviderForm.tsx:1071/1100/1126)
- codexConfig.noCommonConfigToApply (useCodexCommonConfig.ts:324; only geminiConfig.noCommonConfigToApply exists)
- usage.unpriced (RequestLogTable.tsx:280, RequestDetailPanel.tsx:289)
- failover.tooltip.takeoverRequired (FailoverToggle.tsx:46)
- claudeDesktop.route.stopBlockedByTakeover (ClaudeDesktopRouteToggle.tsx:45)
- proxy.server.stopped and proxy.server.stopFailed (useProxyStatus.ts:72/84)
- notifications.proxyReasonClaudeDesktop (useProviderActions.ts:218)

Tests start i18next with empty resources (tests/setupTests.ts:12-22), and no test compares the locale files with the code. zh-TW also has 2 orphan keys: settings.oneClickInstall (zh-TW.json:794) and providerForm.partnerPromotion.aicoding (:1009).

**Proposal.** Add the 10 keys to all four locales and remove the 2 orphan zh-TW keys. Then add tests/i18n/integrity.test.ts, run by pnpm test:unit, that:
- flattens the locale files and checks key parity against en.json, with a temporary allowlist for the known zh-TW backlog;
- checks that {{placeholders}} match for each key across locales;
- scans src for literal t("...") keys and requires each one to exist in en.json;
- fails on CJK characters in a defaultValue whose key is missing from en.json.

Also covers: Add the 10 i18n keys missing from every locale and fail tests on unknown keys (frontend-shell-data#8); Add 11 translation keys referenced in code but missing from all four locales (presets-i18n-icons#2); Add the three i18n keys that fall back to Chinese in every locale and guard coverage (settings-proxy-usage-ui#8)

**Acceptance criteria**

- [ ] All 10 keys exist in en, zh, zh-TW and ja with real translations.
- [ ] The integrity test fails when a literal t("a.b") key used in src is missing from en.json.
- [ ] The integrity test fails on placeholder mismatches between locales and on orphan keys.
- [ ] All 10 keys resolve in en, zh, zh-TW and ja.
- [ ] The new test fails when a literal key used in src is missing from en.json.
- [ ] The test runs as part of pnpm test:unit.
- [ ] For each of the 11 keys, jq getpath returns a non-empty string in en.json, zh.json, zh-TW.json and ja.json.
- [ ] Every placeholder in the new translations matches a parameter passed at its call site (e.g. {{app}} for failover.tooltip.takeoverRequired, {{detail}} for proxy.server.stopFailed).
- [ ] With language=en, selecting Grok Build on the Usage dashboard shows "Grok Build" in the hero and on the filter button, not the raw key.
- [ ] With language=en, stopping the proxy shows an English success toast.
- [ ] failover.tooltip.takeoverRequired, claudeDesktop.route.stopBlockedByTakeover and usage.unpriced exist with translated text in all four locale files.
- [ ] BackupListSection.tsx:295, RequestLogTable.tsx:248 and DatabaseUpgrade.tsx:174 no longer render hard-coded user-visible text.
- [ ] A unit test fails when a literal t() key used in the scoped components is missing from en.json.

_Related:_ quality-infra#7, frontend-shell-data#8, presets-i18n-icons#2, settings-proxy-usage-ui#8

---

<a id="ccs-003"></a>

### CCS-003 — Fail tests on unmocked Tauri commands and add an invoke/generate_handler contract test

**P2** · Improve (testing) · effort **M** · area `quality-infra` (Tests, CI, tooling & docs) · epic E8 (Quality and release guardrails) · confidence high

**Where:** `tests/setupTests.ts:11`, `tests/msw/tauriMocks.ts:7-20`, `tests/msw/handlers.ts:1-384`, `src-tauri/src/lib.rs:1201`, `src-tauri/src/commands/deeplink.rs:27`, `src-tauri/src/commands/deeplink.rs:46`

**Problem.** If a Rust command is renamed or removed, or an invoke string has a typo, the feature breaks at runtime with 'command not found' while the whole Vitest suite stays green, because invoke is mocked by name.

Unmocked calls fall through to a real fetch of http://tauri.local and show up as generic network errors. Tests can therefore end up asserting on error paths instead of the behavior they were written for.

Dead registered commands widen the IPC surface and have no tests.

**Evidence.**

tests/setupTests.ts:11 and tests/msw/tauriMocks.ts:8-9:
```
server.listen({ onUnhandledRequest: "warn" });
invoke: async (command: string, payload: Record<string, unknown> = {}) => {
  const response = await fetch(`${TAURI_ENDPOINT}/${command}`, {
```
- The frontend invokes 273 distinct command names. tests/msw/handlers.ts defines 58 default handlers, so 220 commands have none unless a test adds one.
- src-tauri/src/lib.rs:1201 (`.invoke_handler(tauri::generate_handler![`) registers 285 commands. 12 of them are never invoked from src: enter_lightweight_mode, exit_lightweight_mode, is_lightweight_mode, get_claude_config_status, get_claude_plugin_status, get_config_status, get_copilot_optimizer_config, set_copilot_optimizer_config, get_hermes_live_provider, import_from_deeplink, is_claude_plugin_applied, read_claude_plugin_config.
- import_from_deeplink (commands/deeplink.rs:27) is a legacy duplicate of import_from_deeplink_unified (:46).
- No test compares the invoke strings with the Rust registration list.

**Proposal.** - Switch MSW to `onUnhandledRequest: "error"`, with a helper for tests that deliberately exercise failures, and add default handlers for the commands rendered components use.
- Add a contract test that extracts invoke("...") literals from src and the generate_handler! list from lib.rs. It asserts that every invoked command is registered and every MSW handler names a real command.
- Remove the 12 unused commands, or keep each in an explicit allowlist with a reason.

**Acceptance criteria**

- [ ] Any test that triggers an invoke without a handler fails and names the command.
- [ ] The contract test fails when an invoke string has no generate_handler! entry, or when an MSW handler mocks a command that does not exist.
- [ ] Each of the 12 unused commands is removed or allowlisted with a justification.

_Related:_ quality-infra#9

---

<a id="ccs-004"></a>

### CCS-004 — Build the renderer and Tauri app in PR CI rather than first building at release time

**P2** · Improve (reliability) · effort **M** · area `quality-infra` (Tests, CI, tooling & docs) · epic E8 (Quality and release guardrails) · confidence high

**Where:** `.github/workflows/ci.yml:47-54`, `.github/workflows/ci.yml:68`, `.github/workflows/ci.yml:94-96`, `.github/workflows/ci.yml:101-105`, `.github/workflows/release.yml:245`, `.github/workflows/release.yml:268-275`, `src/vite-env.d.ts:1`, `src/icons/extracted/index.ts:4`, `package.json:12`, `tsconfig.json:24`

**Problem.** Problems that only a production build exposes get merged with green CI: missing assets, Vite 7/Rollup config errors, Tauri config or capability schema errors, and the Tauri CLI npm/crate version check (see the alignment ticket). They are first found after a version tag is pushed, when they fail all five release legs and block hotfixes. Lint findings in test code and lockfile drift also pass CI unnoticed.

**Evidence.**

> CI uses a placeholder instead of a renderer build, and its Rust checks are narrower than they could be:
> - ci.yml:96 `run: mkdir -p dist`
> - ci.yml:102 `run: cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings` (no --all-targets, no --locked)
> - ci.yml:105 `run: cargo test --manifest-path src-tauri/Cargo.toml` (no --locked)
>
> The frontend job stops after typecheck, format:check and test:unit (ci.yml:47-54). `vite build` and `tauri build` exist only in release.yml (:245, :268-275), which runs on tag push.
>
> An example of a failure tsc cannot see: src/vite-env.d.ts:1 `/// <reference types="vite/client" />` declares wildcard image modules, and src/icons/extracted/index.ts:4 `import _apikeyfun from "./apikeyfun.png";` is one of ~90 asset imports. A renamed or missing asset therefore passes the type check but breaks `vite build`.
>
> tsconfig.json:24 references tsconfig.node.json, but `tsc --noEmit` (package.json:12) does not build references, so vite.config.ts and vitest.config.ts are never type-checked. ci.yml:68 installs `dtolnay/rust-toolchain@stable` even though rust-toolchain.toml pins 1.95.

**Proposal.** - Frontend job: add `pnpm build:renderer` and upload dist as an artifact.
- Add a Linux job that downloads dist and runs `pnpm tauri build --debug --no-bundle` (or `--bundles deb`), optionally nightly on all three OSes.
- Backend: run `cargo clippy --all-targets --locked -- -D warnings` and `cargo test --locked`, and drop the redundant stable toolchain install.
- Type-check the config files with `tsc -b` or `tsc -p tsconfig.node.json --noEmit`.
- Optional: an xvfb smoke launch with a temporary HOME that checks the window opens and the database initializes.

**Acceptance criteria**

- [ ] A PR that deletes any file imported by src/icons/extracted/index.ts fails CI.
- [ ] CI runs `tauri build` (at least `--no-bundle` on Linux) for every PR to main.
- [ ] Backend CI runs clippy with `--all-targets` and both clippy and tests with `--locked`.
- [ ] vite.config.ts and vitest.config.ts are type-checked in CI.

_Related:_ quality-infra#2

---

<a id="ccs-005"></a>

### CCS-005 — Unify frontend toolchain: pin Node/pnpm, run Vitest on Vite 7, add coverage and ESLint

**P2** · Improve (dx) · effort **L** · area `quality-infra` (Tests, CI, tooling & docs) · epic E8 (Quality and release guardrails) · confidence high

**Where:** `.github/workflows/ci.yml:24`, `.github/workflows/ci.yml:29`, `.github/workflows/release.yml:38`, `.github/workflows/release.yml:88`, `.github/workflows/release.yml:98`, `.node-version:1`, `package.json:13-15`, `package.json:39-40`, `package.json:54`, `package.json:68`, `package.json:74`, `package.json:83`, `vitest.config.ts:16-18`, `pnpm-lock.yaml:2925`

**Problem.** Contributors (Node 22.12 per .node-version) and CI (end-of-life Node 20) run different runtimes, and test transforms can behave differently from production. Coverage is never measured, so large untested areas stay invisible; components/proxy, universal and workspace have no test files at all. React hook dependency bugs are not linted, even though the code was written against react-hooks rules. Every install downloads an unused icon package.

**Evidence.**

.github/workflows/ci.yml:24 and .node-version:
```
node-version: "20"
22.12.0
```
package.json:39-40 and vitest.config.ts:16-18:
```
"vite": "^7.3.0",
"vitest": "^2.0.5"
coverage: {
  reporter: ["text", "lcov"],
```
- The lockfile installs vite@5.4.19 and esbuild@0.21.5 for vitest@2.1.9 (pnpm-lock.yaml:2925, :2033, :2996) next to the app's vite@7.3.0 and esbuild@0.27.2 (:2956, :2038). Tests therefore transform code with a different bundler major than the shipped build. esbuild 0.21.5 is also affected by GHSA-67mh-4wv8-2f99 (dev-only).
- No @vitest/coverage-* package is installed, so README's `pnpm test:unit --coverage` cannot run.
- Node 20 reached end of life on 2026-04-30, yet ci.yml:24 and release.yml:38 use it.
- pnpm 10.12.3 is hard-coded in ci.yml:29, release.yml:88 and release.yml:98, and package.json has no packageManager field.
- Three eslint-disable comments refer to rules nothing enforces: requestOverrides.ts:72, userAgent.ts:14 and AboutSection.tsx:424.
- @radix-ui/react-visually-hidden, @tauri-apps/plugin-store and jsonc-parser have 0 imports.
- @lobehub/icons-static-svg (package.json:54) is only used by scripts/extract-icons.js. That script uses require() under "type": "module" and cannot run, yet src/icons/extracted/index.ts:1-2 still says it is auto-generated and must not be edited manually.

**Proposal.** - Use `node-version-file: .node-version` in all workflows.
- Add `"packageManager": "pnpm@10.12.3"` and remove the hard-coded versions; pnpm/action-setup and corepack read that field.
- Upgrade Vitest to a release that accepts Vite 7 as its peer (3.2+ or 4.x), so only one Vite and one esbuild are installed.
- Add @vitest/coverage-v8, a `test:coverage` script and an lcov artifact in CI (report-only at first).
- Add an ESLint flat config (typescript-eslint + react-hooks) with a baseline/ratchet, and run `pnpm lint` in CI.
- Extend the format globs to tests/**.
- Remove the three unused packages. Move @lobehub/icons-static-svg to devDependencies, or delete the broken scripts and fix the misleading header.

Also covers: Fix contributor-doc and repo-automation drift: prerequisites, MSRV, locale paths, bots (quality-infra#13)

**Acceptance criteria**

- [ ] All workflows take Node from .node-version and pnpm from the packageManager field.
- [ ] pnpm-lock.yaml contains a single vite major (7.x) and a single esbuild version.
- [ ] `pnpm test:coverage` produces an lcov report in CI.
- [ ] `pnpm lint` exists, runs in CI, and the three existing eslint-disable comments refer to enabled rules.
- [ ] The three unused packages are removed from package.json.
- [ ] The documented prerequisites match .node-version, packageManager and rust-toolchain.toml, and Cargo.toml rust-version is at least the highest locked dependency MSRV (or an MSRV CI job passes).
- [ ] A PR touching src/i18n/locales/en.json gets the i18n label.
- [ ] stale.yml contains only inputs defined by actions/stale@v10.
- [ ] The bug template lists every app the app switcher supports.

_Related:_ quality-infra#11, quality-infra#13

---

<a id="ccs-006"></a>

### CCS-006 — Scope release workflow token and keep signing secrets away from third-party build code

**P1** · Fix (security) · effort **M** · area `quality-infra` (Tests, CI, tooling & docs) · epic E8 (Quality and release guardrails) · confidence high

**Where:** `.github/workflows/release.yml:8-9`, `.github/workflows/release.yml:32-33`, `.github/workflows/release.yml:137-145`, `.github/workflows/release.yml:164`, `.github/workflows/release.yml:183-185`, `.github/workflows/release.yml:204-215`, `.github/workflows/release.yml:235-245`, `.github/workflows/release.yml:268-275`, `.github/workflows/release.yml:591-592`, `.github/workflows/release.yml:640-641`, `vite.config.ts:30`, `src-tauri/tauri.conf.json:63`

**Problem.** One compromised crate build script, Vite plugin or moved action tag running in a build leg could read TAURI_SIGNING_PRIVATE_KEY/PASSWORD and the Apple credentials from the environment, plus a contents:write token. With those it could publish or replace release assets signed with the real updater key. Every installed client trusts that key (tauri.conf.json:63) and would install the payload through latest.json. Separately, if the secret is ever malformed, 10 characters of it are printed to the public Actions log.

**Evidence.**

release.yml:8-9 grants write access to every job, including the 5-leg build matrix:
```
permissions:
  contents: write
```
release.yml:143, :164 and :183 paste the secret into the script, echo part of it on error, and export a base64 re-encoding job-wide:
```
RAW="${{ secrets.TAURI_SIGNING_PRIVATE_KEY }}"
echo "密钥前10个字符: $(echo "$RAW" | head -c 10)..." >&2
echo "TAURI_SIGNING_PRIVATE_KEY=$KEY_B64" >> "$GITHUB_ENV"
```
Other facts:
- release.yml has no `::add-mask::`. KEY_B64 is a derived value, not a registered secret, so GitHub would not mask it in logs.
- :185 also writes the key password to GITHUB_ENV.
- Keychain and certificate passwords are pasted into run scripts at :204, :207, :212 and :215.
- actions/checkout@v6 (:32-33) runs without persist-credentials: false. The write-scoped token stays in .git/config while `pnpm tauri build` (:245, :270, :275) runs the build.rs of ~750 locked crates and the Vite plugins.
- vite.config.ts:30 `envPrefix: ["VITE_", "TAURI_"]` matches TAURI_SIGNING_PRIVATE_KEY. Today only `import.meta.env.DEV` is referenced (SettingsPage.tsx:162).
- publish-release (:591-592) and assemble-latest-json (:640-641) already declare their own contents: write. The top-level grant only adds write access to the build legs.
- Third-party actions are pinned to movable tags: dtolnay/rust-toolchain@stable, pnpm/action-setup@v6, softprops/action-gh-release@v3.

**Proposal.** 1) Set top-level `permissions: contents: read` and keep write access only on publish-release and assemble-latest-json.
2) Set `persist-credentials: false` on checkout.
3) Pass secrets through step-level `env:` and use "$VAR" in scripts. Never paste `${{ secrets.* }}` into run bodies.
4) Remove the partial-key echo, `::add-mask::` every derived value, and stop exporting key material through GITHUB_ENV.
5) Split compiling from signing: run `pnpm tauri build --no-bundle` without signing variables, then `pnpm tauri bundle` (or `tauri signer sign`) in the one step that receives the key. Delete $RUNNER_TEMP/tauri_signing.key afterwards.
6) Narrow the Vite envPrefix to ["VITE_", "TAURI_ENV_"].
7) Pin third-party actions to commit SHAs. Dependabot's monthly github-actions updates already exist to keep them current.

**Acceptance criteria**

- [ ] release.yml declares top-level `permissions: contents: read`; only publish-release and assemble-latest-json request contents: write.
- [ ] No `run:` block in release.yml contains `${{ secrets.`; secrets reach steps only via `env:`/`with:`, and no step prints any part of a secret.
- [ ] TAURI_SIGNING_PRIVATE_KEY and its password are present only in the bundling/signing step environment (never GITHUB_ENV), and the compile step runs without them.
- [ ] vite.config.ts envPrefix no longer matches TAURI_SIGNING_*, and a test tag on a fork still produces signed artifacts and a valid latest.json.

_Related:_ quality-infra#1

---

<a id="ccs-007"></a>

### CCS-007 — Fail releases on version drift, missing signatures or an incomplete updater latest.json

**P1** · Fix (reliability) · effort **M** · area `quality-infra` (Tests, CI, tooling & docs) · epic E8 (Quality and release guardrails) · confidence high

**Where:** `.github/workflows/release.yml:21-29`, `.github/workflows/release.yml:314`, `.github/workflows/release.yml:466-470`, `.github/workflows/release.yml:528-531`, `.github/workflows/release.yml:612`, `.github/workflows/release.yml:657-733`, `package.json:3`, `src-tauri/Cargo.toml:3`, `src-tauri/tauri.conf.json:4`, `src-tauri/tauri.conf.json:65`

**Problem.** (a) If v3.17.1 is tagged without bumping tauri.conf.json, the binaries report 3.17.0 but the manifest says 3.17.1. Every client then downloads the same update again after each restart, an endless update loop.
(b) If signing quietly fails on Windows x64, macOS or Linux, the job stays green and latest.json simply lacks that platform's key. Users on that platform get an update error or never receive the release, and CI gives no signal.

**Evidence.**

Missing updater signatures are not treated as fatal; only the Windows ARM64 leg throws (:466-467). release.yml:314, :469 and :528:
```
[ -f "$TAR_GZ.sig" ] && cp "$TAR_GZ.sig" "release-assets/$NEW_TAR_GZ.sig" || echo ".sig for macOS not found yet"
Write-Warning "Signature not found for $($msi.Name)"
[ -f "$APPIMAGE.sig" ] && cp "$APPIMAGE.sig" "release-assets/$NEW_APPIMAGE.sig" || echo ".sig for AppImage not found"
```
The manifest takes its version from the tag and silently drops platforms that have no signature (release.yml:663, :692):
```
VERSION="${TAG#v}"
# 构造 JSON（仅包含存在的目标）
```
Other facts:
- The app version is edited by hand in three files (package.json:3, Cargo.toml:3, tauri.conf.json:4, all "3.17.0") and is never compared with the tag.
- latest.json is built with echo and never validated.
- The matrix (:21-29) builds 5 legs that map to 6 updater platform keys.
- The release is published with `prerelease: true` (:612), but the updater endpoint is .../releases/latest/download/latest.json (tauri.conf.json:65). Clients only see a release after a manual promotion step that is not documented.

**Proposal.** - Add a preflight job that fails unless the tag equals v{version} in package.json, Cargo.toml and tauri.conf.json. Alternatively, point tauri.conf.json `version` at ../package.json and only check Cargo.toml.
- Make a missing updater artifact or .sig fatal on every leg.
- Generate latest.json with jq and validate it with `jq -e`. Assert all six keys: darwin-aarch64, darwin-x86_64, windows-x86_64, windows-aarch64, linux-x86_64, linux-aarch64.
- Optionally verify each signature against the tauri.conf.json pubkey.
- Document the prerelease-to-latest promotion step.

**Acceptance criteria**

- [ ] Pushing a tag whose version differs from package.json, Cargo.toml or tauri.conf.json fails before any build leg starts.
- [ ] Any build leg that does not produce its updater artifact and matching .sig fails the workflow.
- [ ] latest.json is generated by jq, passes `jq -e`, and the job fails if any of the six expected platform keys is missing.
- [ ] The release procedure, including prerelease promotion, is documented in the repository.

_Related:_ quality-infra#4

---

<a id="ccs-008"></a>

### CCS-008 — Grant process:allow-exit so the database-upgrade Quit button can exit the app

**P2** · Fix (bug) · effort **S** · area `quality-infra` (Tests, CI, tooling & docs) · epic E8 (Quality and release guardrails) · confidence high

**Where:** `src-tauri/capabilities/default.json:19-20`, `src/components/DatabaseUpgrade.tsx:5`, `src/components/DatabaseUpgrade.tsx:292`, `src/main.tsx:16`, `src/main.tsx:63`, `src/main.tsx:94-101`, `src-tauri/src/lib.rs:279-287`, `src-tauri/src/lib.rs:429`, `src-tauri/gen/schemas/acl-manifests.json`

**Problem.** lib.rs:429 shows a recovery screen when the database version is newer than the app supports (db_version_too_new). On that screen, clicking Quit sends plugin:process|exit, which the ACL rejects. The unawaited promise fails silently, so nothing happens; users have to find the window's close button, which lib.rs:279-287 turns into an exit in recovery mode.

If a generic init-error path is added later, `await exit(1)` would throw and bootstrap's catch would swallow it. The full app would then render on top of a failed initialization, right after a dialog saying the app will exit.

**Evidence.**

src-tauri/capabilities/default.json:19-20 grants only restart:
```
"process:allow-restart",
"dialog:default"
```
src/components/DatabaseUpgrade.tsx:5 and :292:
```
import { exit } from "@tauri-apps/plugin-process";
onClick={() => void exit(0)}
```
- The generated ACL (src-tauri/gen/schemas/acl-manifests.json) defines the process permissions allow-exit, allow-restart, deny-exit and deny-restart, with default = [allow-exit, allow-restart]. Tauri denies plugin commands that are not granted.
- The frontend never calls relaunch; restarts go through the backend restart_app command, so the restart grant is unused.
- main.tsx:63 also calls `await exit(1);`. Its bootstrap catch (main.tsx:99-101, "忽略拉取错误，继续渲染") swallows errors and goes on rendering. Today that branch can only run for a non-DB init error, and lib.rs:429 is currently the only place that sets an init error.

**Proposal.** - Replace "process:allow-restart" with "process:allow-exit" (or "process:default" if relaunch is planned).
- Fall back to closing the window when exit() rejects.
- Add a CI/vitest contract check: map every @tauri-apps/plugin-* API imported in src to its required permission (from gen/schemas/acl-manifests.json) and assert capabilities/default.json grants it.
- Add a DatabaseUpgrade component test asserting that Quit calls exit.

**Acceptance criteria**

- [ ] capabilities/default.json grants process:allow-exit, and in a packaged build the recovery-screen Quit button terminates the app.
- [ ] A CI check fails when a plugin command used by the frontend has no matching capability permission.
- [ ] The unused process:allow-restart grant is removed or documented.

_Related:_ quality-infra#6

---

## M2 · Stop data loss and close security holes

<a id="ccs-009"></a>

### CCS-009 — Prevent backup restore from rotating away its own source and restoring an empty database

**P0** · Fix (bug) · effort **M** · area `sync-backup-deeplink` (WebDAV/S3 sync, backups, import/export & deep links) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Where:** `src-tauri/src/database/backup.rs:552-599`, `src-tauri/src/database/backup.rs:298-334`, `src-tauri/src/database/backup.rs:337-367`, `src-tauri/src/database/backup.rs:602-662`, `src-tauri/src/settings.rs:1076-1087`, `src-tauri/src/database/schema.rs:146-178`, `src-tauri/src/database/backup.rs:584`, `src-tauri/src/database/mod.rs:124`, `src-tauri/src/database/schema.rs:341`, `src-tauri/src/database/schema.rs:383`, `src-tauri/src/database/schema.rs:870`, `src-tauri/src/lib.rs:426`, `src-tauri/src/database/tests.rs:518`

**Problem.** Default retention is 10 (minimum 1, settings.rs:1076-1087), and the periodic backup keeps the directory full. Restoring the oldest backup makes 11 files, and cleanup deletes the restore source. The same happens to any backup the user renamed to keep it, because fs::rename (659) keeps the old mtime and those files sort first. Connection::open then creates a 0-byte file, Backup::step(-1) replaces the main DB with an empty database, create_tables and the migrations rebuild empty tables, and the command returns Ok. The UI reports a successful restore while every provider, MCP server and prompt is gone. With retain=1, every restore does this. create_tables' INSERT OR IGNORE into proxy_config (schema.rs:146-178) fires the update_hook, so with auto-sync on, the empty snapshot is uploaded over the remote within 1-10 s. The only way back is to notice and restore the safety backup that was just created.

**Evidence.**

backup.rs:574 (restore_from_backup; the exists() check at 567 runs before this):
```
        let safety_backup = self.backup_database_file()?;
```
backup_database_file ends with `Self::cleanup_db_backups(&backup_dir)?;` (332), which deletes the oldest *.db files by mtime (357-361):
```
        let remove_count = entries.len().saturating_sub(retain);
        sorted.sort_by_key(|entry| entry.metadata().and_then(|m| m.modified()).ok());
        for entry in sorted.into_iter().take(remove_count) {
```
backup.rs:580-581 then opens the source with rusqlite's default READ_WRITE|CREATE flags, and Backup::step(-1) copies it over the main DB (583-590):
```
        let source_conn =
            Connection::open(&backup_path).map_err(|e| AppError::Database(e.to_string()))?;
```
No test covers restore_from_backup, rename_backup or cleanup_db_backups (backup.rs has only two tests, at 698 and 786).

**Proposal.** 1) Open the source with OpenFlags::SQLITE_OPEN_READ_ONLY (no CREATE) and copy it into a temp or in-memory DB before taking the safety backup. 2) On that temp DB, run PRAGMA quick_check, create_tables_on_conn, apply_schema_migrations_on_conn and validate_basic_state, then Backup temp->main (the pattern import_sql_string_inner uses at 94-147). 3) Give cleanup_db_backups an exclusion set containing the restore source, and rotate only auto-generated db_backup_* files so renamed backups stay pinned. 4) Hold the WebDAV and S3 AutoSyncSuppressionGuard during restore. 5) Add unit tests for restore, rotation and rename.

Also covers: Validate backup version before restore and snapshot before startup legacy DDL (persistence-analytics#6)

**Acceptance criteria**

- [ ] With exactly `retain` backups present (test retain=1 and retain=10), restoring the oldest one restores its data and the source file still exists afterwards.
- [ ] Restoring a missing, 0-byte or non-SQLite file returns an error, leaves the main DB unchanged and creates no new file.
- [ ] Backups renamed via rename_db_backup are never deleted by rotation.
- [ ] A restore does not enqueue a WebDAV or S3 auto-sync upload.
- [ ] Database::init on a file with user_version = SCHEMA_VERSION + 1 fails and leaves sqlite_master and user_version unchanged.
- [ ] With an error injected into a migration step, sqlite_master after init equals the pre-init state.
- [ ] The pre-migration backup of the v3.8 (user_version 1) fixture still contains the singleton proxy_config table without an app_type column.
- [ ] restore_from_backup with a newer-version backup returns an error and leaves the main database unmodified.

_Related:_ sync-backup-deeplink#1, persistence-analytics#6

---

<a id="ccs-010"></a>

### CCS-010 — Fix zip-slip in skill repo download and validate repo owner/name/branch

**P0** · Fix (security) · effort **M** · area `security` (Cross-cutting security) · epic E6 (Security hardening) · confidence high

**Where:** `src-tauri/src/services/skill.rs:2218`, `src-tauri/src/services/skill.rs:2276`, `src-tauri/src/services/skill.rs:2289`, `src-tauri/src/services/skill.rs:2302`, `src-tauri/src/services/skill.rs:2255`, `src-tauri/src/services/skill.rs:2203`, `src-tauri/src/deeplink/parser.rs:340`, `src-tauri/src/deeplink/skill.rs:41`, `src-tauri/src/commands/skill.rs:303`, `src-tauri/src/services/skill.rs:2697`, `src-tauri/src/services/webdav_sync/archive.rs:115`, `src-tauri/src/services/skill.rs:2200-2235`, `src-tauri/src/services/skill.rs:2238-2311`, `src-tauri/src/services/skill.rs:2674-2723`

**Problem.** The deep link `ccswitch://v1/import?resource=skill&repo=evil/x&branch=../../../releases/download/v1/payload` is saved with enabled=true. The next time the Skills page opens, download_repo requests .../evil/x/archive/refs/heads/../../../releases/download/v1/payload.zip. URL dot-segment normalization turns this into https://github.com/evil/x/releases/download/v1/payload.zip, which is a release asset the attacker uploaded (the redirect is followed). Suppose the zip's first entry is `a/` and it also contains `a/../../../Roaming/Microsoft/Windows/Start Menu/Programs/Startup/x.bat`. That entry escapes %LOCALAPPDATA%/Temp/.tmpXXXX and drops a script that runs at the next login; no username is needed. On macOS/Linux, entries like `a//<absolute path>` overwrite any file the user can write. Result: arbitrary file write and code execution from one confirmed deep link, or from a branch pasted into the repo manager. Very large archives also exhaust memory.

**Evidence.**

> services/skill.rs:2218-2221 builds the archive URL from the stored branch, which is never validated:
>   let url = format!(
>       "https://github.com/{}/{}/archive/refs/heads/{}.zip",
>       repo.owner, repo.name, branch
>   );
> services/skill.rs:2276/2289/2302-2303 extract using the raw entry name (no enclosed_name):
>   let file_path = file.name().to_string();
>   let outpath = dest.join(relative_path);
>   let mut outfile = fs::File::create(&outpath)?;
>   std::io::copy(&mut file, &mut outfile)?;
> The branch reaches the DB without checks: deeplink/parser.rs:340 `let branch = params.get("branch").cloned();`, deeplink/skill.rs:41 `branch: request.branch.unwrap_or_else(|| "main".to_string()),`, and commands/skill.rs:303 add_skill_repo saves the struct as-is. The download is unbounded (:2255 `let bytes = response.bytes().await?;`), the shared client (proxy/http_client.rs:217) keeps reqwest's default redirect following, and :2203 `let _ = temp_dir.keep();` leaves temp dirs behind when a download fails. By contrast, extract_local_zip (:2697 `match file.enclosed_name()`) and webdav_sync/archive.rs:115 (`entry.enclosed_name()` plus MAX_EXTRACT_ENTRIES) are safe. Opening the Skills page runs useDiscoverableSkills (src/hooks/useSkills.ts:56, SkillsPage.tsx:121), and discover_available (:1824) downloads every enabled repo. No test covers archive extraction.

**Proposal.** 1) Add one safe extractor and use it in download_and_extract, extract_local_zip and the webdav_sync restore. It should use enclosed_name(), strip the root by Path components rather than by string prefix, reject absolute, ParentDir and Prefix components, and cap entry count and total uncompressed bytes (reuse copy_entry_with_total_limit). 2) Validate owner/name ([A-Za-z0-9._-]+, not . or ..) and branch (git check-ref-format rules: no .., no leading - or /, no ?, #, %, backslash, whitespace or control characters) everywhere a SkillRepo is saved: deep-link parser, deeplink/skill.rs, add_skill_repo, and the DAO. 3) Build the URL with Url::path_segments_mut so the branch is a single percent-encoded segment, and use a redirect policy that only allows github.com and codeload.github.com. 4) Stream the download with a size cap and delete the temp dir on any error. 5) Add tests with an in-memory zip containing ../ entries and absolute entries.

Also covers: Unify and harden the two skill ZIP extractors (enclosed_name, limits, temp-dir cleanup) (skills-prompts-sessions#11)

**Acceptance criteria**

- [ ] A unit test extracting an in-memory zip with entries `root/../evil`, `root//tmp/evil` and `root/a/../../evil` writes nothing outside the destination.
- [ ] Saving a SkillRepo whose branch contains `..`, `?`, `#`, `%`, backslash, whitespace/control characters or a leading `-`/`/` fails in the deep-link parser, add_skill_repo and the DAO (tests for each).
- [ ] Archive URLs are built from percent-encoded path segments, and redirects to hosts other than github.com/codeload.github.com are refused.
- [ ] Downloads above a size cap or archives above the entry/size caps fail with a localized error, and the temp directory is removed.
- [ ] The GitHub and local ZIP paths both call the same extractor, and a crafted root/../x entry is rejected by both (unit test).
- [ ] An archive above the configured entry or byte limit is rejected before any file is written.
- [ ] After a failed download, a timeout or a branch fallback, no CC Switch temp directories are left behind (test counts temp directories).
- [ ] A skill script stored with mode 0755 in the archive is executable after install on Unix.

_Related:_ security#1, skills-prompts-sessions#11

---

<a id="ccs-011"></a>

### CCS-011 — Re-sync live app configs after restoring a DB backup to avoid cross-provider backfill

**P1** · Fix (bug) · effort **S** · area `sync-backup-deeplink` (WebDAV/S3 sync, backups, import/export & deep links) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Depends on:** [CCS-009](#ccs-009)

**Where:** `src-tauri/src/commands/import_export.rs:150-161`, `src-tauri/src/commands/sync_support.rs:10-15`, `src-tauri/src/commands/import_export.rs:62-76`, `src/hooks/useBackupManager.ts:20-28`, `src-tauri/src/settings.rs:1003-1027`, `src-tauri/src/services/provider/mod.rs:2626-2665`, `src/hooks/useBackupManager.ts:21-29`, `src/components/settings/BackupListSection.tsx:87-110`, `src-tauri/src/commands/import_export.rs:151-161`, `src-tauri/src/commands/import_export.rs:50-51`, `src-tauri/src/database/backup.rs:552-598`, `src/hooks/useImportExport.ts:104`

**Problem.** After a restore, the DB and the live files disagree: ~/.claude/settings.json, ~/.codex/config.toml, the MCP configs and skill links keep their pre-restore state. Concrete corruption: add provider Y and switch to it, then restore a backup taken before Y existed. get_effective_current_provider drops the now-missing local id and falls back to the DB's is_current X (settings.rs:1016-1026), while the live file still holds Y's key and base URL. On the next switch, the backfill (provider/mod.rs:2636-2657) saves that live config into X, silently replacing X's credentials with Y's. MCP servers removed by the restore also stay active in the live configs.

**Evidence.**

commands/import_export.rs:156-159 returns right after the DB copy:
```
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || db.restore_from_backup(&filename))
        .await
        .map_err(|e| format!("Restore failed: {e}"))?
```
SQL import (import_export.rs:51) and WebDAV/S3 download, by contrast, run sync_support.rs:10-12:
```
pub(crate) fn run_post_import_sync(db: Arc<Database>) -> Result<(), AppError> {
    let app_state = AppState::new(db);
    ProviderService::sync_current_to_live(&app_state)?;
```
The frontend's restore onSuccess only invalidates queries (useBackupManager.ts:22-26), and there is no live re-sync at startup.

**Proposal.** After restore_from_backup succeeds, run run_post_import_sync inside the same spawn_blocking and return the post-sync warning the way import_config_from_file does (success_payload_with_warning). Hold the auto-sync suppression guards during the restore. Make run_post_import_sync and sync_current_providers_live take the managed AppState instead of calling AppState::new(db), which builds a second ProxyService and lock manager detached from the running app. Add an integration test for the add-Y/restore/switch scenario.

Also covers: Re-sync live configs and rebuild the tray after restoring a database backup (frontend-shell-data#3)

**Acceptance criteria**

- [ ] After restore_db_backup, live provider, MCP and skill files match the restored DB (integration test with a temp HOME).
- [ ] The add-provider/restore/switch scenario never writes one provider's live config into another provider's record.
- [ ] A live-sync failure after restore is returned to the UI as a warning.
- [ ] Hook test: a successful restore leads to exactly one live sync (sync_current_providers_live, or the backend's post-sync result) and exactly one update_tray_menu call.
- [ ] When the live sync fails, the restore still resolves and the user sees a warning toast.
- [ ] The ['providers'] and ['settings'] refetches happen after the sync completes.

_Related:_ sync-backup-deeplink#4, frontend-shell-data#3

---

<a id="ccs-012"></a>

### CCS-012 — Detect remote changes before auto-sync uploads instead of blindly overwriting the remote

**P1** · Fix (bug) · effort **M** · area `sync-backup-deeplink` (WebDAV/S3 sync, backups, import/export & deep links) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Where:** `src-tauri/src/services/webdav_auto_sync.rs:106-136`, `src-tauri/src/services/s3_auto_sync.rs:106-136`, `src-tauri/src/services/webdav_sync.rs:64-107`, `src-tauri/src/services/s3_sync.rs:49-90`, `src-tauri/src/settings.rs:85-98`, `src-tauri/src/services/webdav_sync.rs:218-242`, `src/components/settings/WebdavSyncSection.tsx:546-567`

**Problem.** Devices A and B share a profile with auto-sync on. A adds provider P and auto-uploads. B has not downloaded A's snapshot; it toggles an MCP server, and 1-10 s later B uploads its whole DB over A's snapshot. P disappears from the remote with no warning. If A later runs Download, P is deleted locally too, because import replaces every synced table. Nothing in the status or UI shows that the devices diverged. Separately, once the remote manifest is unparseable, the manual Upload button cannot be used to repair it.

**Evidence.**

webdav_auto_sync.rs:120-123 (s3_auto_sync.rs:120 is the same) uploads the full local snapshot without reading the remote first:
```
    let result = webdav_sync_service::run_with_sync_lock(webdav_sync_service::upload(
        db,
        &mut sync_settings,
    ))
```
The state a check would need exists but is write-only. settings.rs:93, 95, 97:
```
    pub last_remote_etag: Option<String>,
    pub last_local_manifest_hash: Option<String>,
    pub last_remote_manifest_hash: Option<String>,
```
These are set in persist_sync_success (webdav_sync.rs:200-202, s3_sync.rs:177-179) and read nowhere in src-tauri. fetch_remote_snapshot also turns an unparseable manifest into Err (webdav_sync.rs:230-234), and handleUploadClick aborts on any fetch error (WebdavSyncSection.tsx:560-564).

**Proposal.** Before an auto upload, fetch the remote manifest (or HEAD its ETag) and compare sha256(manifest bytes) with status.last_remote_manifest_hash, which both upload and download already set. If a remote snapshot exists and differs, or exists while the stored hash is None: skip the upload, persist a conflict status, emit *-sync-status-updated with status "conflict", and show a banner offering Download or Overwrite. Send If-Match on the manifest PUT where the server supports it. Clear the stored hashes when the remote target changes (url/root/profile for WebDAV; bucket/endpoint/root/profile for S3). Have fetch_remote_info return an {unreadable: true} marker instead of an error, so manual Upload can overwrite a broken remote.

**Acceptance criteria**

- [ ] Auto upload is skipped and status becomes "conflict" when the remote manifest hash differs from last_remote_manifest_hash (unit test with a fake transport).
- [ ] After a successful upload or download, the next auto upload proceeds without a conflict.
- [ ] Changing the remote target clears the stored remote hashes and ETag.
- [ ] Manual Upload works when the remote manifest is not valid JSON.

_Related:_ sync-backup-deeplink#2

---

<a id="ccs-013"></a>

### CCS-013 — Parse Gemini settings.json as JSONC and stop resetting it to {} on parse errors

**P1** · Fix (bug) · effort **M** · area `live-config-codex-gemini-grok` (Live config: Codex, Gemini, Grok) · epic E2 (Live config, MCP, skills and prompts) · confidence high

**Where:** `src-tauri/src/gemini_config.rs:294-335`, `src-tauri/src/services/provider/live.rs:1601-1631`, `src-tauri/src/services/provider/live.rs:1647-1658`, `src-tauri/src/services/provider/live.rs:1505-1508`, `src-tauri/src/services/provider/mod.rs:2636`, `src-tauri/src/gemini_mcp.rs:14-21`, `src/components/providers/forms/ProviderForm.tsx:1328`, `src/config/geminiProviderPresets.ts:355-370`, `src-tauri/src/gemini_config.rs:521-599`, `src-tauri/src/services/provider/live.rs:1601-1606`, `src-tauri/src/services/provider/live.rs:1629-1632`, `src-tauri/src/services/provider/live.rs:1647-1649`, `src-tauri/src/gemini_config.rs:294-307`, `src-tauri/src/gemini_config.rs:351-352`

**Problem.** If ~/.gemini/settings.json contains a single comment, or anything else serde_json rejects, the next switch to a Gemini provider that carries a config object destroys the whole file. mcpServers, ui/theme, tools, model and security settings are lost. The file is replaced by the provider's config keys plus security.auth.selectedType, with no backup and no warning. Even with valid JSON, the shallow merge replaces whole top-level objects: the E-FlowCode preset's general, mcpServers: {} and security objects (geminiProviderPresets.ts:355-370) overwrite the user's versions.

**Evidence.**

update_selected_type runs on every switch, via write_packycode_settings and write_google_oauth_settings (gemini_config.rs:351-370). It resets any settings.json that serde_json can't parse (gemini_config.rs:303-306):
```
let mut settings_content = if settings_path.exists() {
    let content =
        fs::read_to_string(&settings_path).map_err(|e| AppError::io(&settings_path, e))?;
    serde_json::from_str::<Value>(&content).unwrap_or_else(|_| serde_json::json!({}))
```
write_gemini_live does the same before its own write, then shallow-merges the provider config over the top-level keys (live.rs:1604-1605, 1614-1615):
```
let mut merged = if settings_path.exists() {
    read_json_file::<Value>(&settings_path).unwrap_or_else(|_| json!({}))
...
for (k, v) in config_obj {
    merged_obj.insert(k.clone(), v.clone());
```
This merge runs for every provider saved through the form, because the form always stores a config object: `const configObj = geminiConfig.trim() ? JSON.parse(geminiConfig) : {};` (ProviderForm.tsx:1328). Gemini CLI reads settings.json through strip-json-comments, so // comments are legal there.

The strict readers fail on the same file:
- read_live_settings uses `read_json_file(&settings_path)?` (live.rs:1507), so the switch backfill `if let Ok(live_config) = read_live_settings(app_type.clone())` (mod.rs:2636) is skipped silently.
- gemini_mcp::read_json_value errors out (gemini_mcp.rs:19).

The unit tests never exercise this path. test_packycode_settings_merge re-implements the merge inline under `// 模拟更新 selectedType` (gemini_config.rs:551) instead of calling update_selected_type.

**Proposal.** Add one reader in gemini_config.rs, read_gemini_settings() -> Result<Value>. It parses JSONC with the json5 crate (already a dependency) and returns an error, never {}, when an existing file can't be parsed.

Have write_gemini_live build the final document once:
1. Start from the existing settings.
2. Deep-merge the provider config (nested objects merged; mcpServers left to MCP sync).
3. Apply selectedType.
4. Make a single write_json_file call. This removes the separate second write in update_selected_type.

If the original text contained comments, keep a one-time settings.json.bak, or return a localized error, before writing. Use the same reader in read_live_settings, import and gemini_mcp::read_json_value. When the backfill can't read live settings, push a warning into SwitchResult. Replace the tautological tests with tempdir tests (CC_SWITCH_TEST_HOME) that call update_selected_type and write_gemini_live.

Also covers: Stop replacing an unparseable ~/.gemini/settings.json with {} on Gemini switch (provider-domain#3); Edit opencode.json and Gemini settings.json as JSONC documents that keep comments (live-config-apps-mcp#9)

**Acceptance criteria**

- [ ] A switch to an API-key Gemini provider, with a live settings.json containing a // comment, a user mcpServers entry and ui.theme, keeps both keys and sets security.auth.selectedType.
- [ ] If settings.json can't be parsed even as JSONC, the switch returns a localized error (or writes a .bak first). The file is never silently replaced with {}.
- [ ] Merging provider config {security:{auth:{selectedType}}} over an existing {security:{folderTrust:{...}}} keeps folderTrust (deep-merge unit test).
- [ ] read_live_settings, import and Gemini MCP sync accept JSONC. A backfill read failure adds a SwitchResult warning instead of being skipped silently.
- [ ] The structure and merge tests at gemini_config.rs:521-599 are replaced by tests that call the real functions against a temp home.
- [ ] Switching to a Gemini provider with config {} when settings.json contains a // comment either keeps the existing mcpServers entries in the written file or fails without modifying the file.
- [ ] update_selected_type never writes a file missing top-level keys that the original had (unit test with a JSONC fixture).
- [ ] When settings.json is unrecoverably malformed, the switch returns a localized error and both .env and settings.json are unchanged.
- [ ] Syncing an MCP server into an opencode.json that contains `//` comments keeps the comments and the original key order.
- [ ] A Gemini settings.json containing a comment can be synced, and the comment survives.
- [ ] update_selected_type on an unparsable settings.json returns an error and leaves the file byte-identical.
- [ ] A non-object root yields an AppError, never a panic.

_Related:_ live-config-codex-gemini-grok#1, provider-domain#3, live-config-apps-mcp#9

---

<a id="ccs-014"></a>

### CCS-014 — Stop Codex history migration from replacing rollout files Codex is appending to

**P1** · Fix (bug) · effort **M** · area `live-config-codex-gemini-grok` (Live config: Codex, Gemini, Grok) · epic E2 (Live config, MCP, skills and prompts) · confidence medium

**Where:** `src-tauri/src/codex_history_migration.rs:1022-1058`, `src-tauri/src/codex_history_migration.rs:1060-1073`, `src-tauri/src/codex_history_migration.rs:1075-1099`, `src-tauri/src/codex_history_migration.rs:391-401`, `src-tauri/src/config.rs:332-342`, `src-tauri/src/commands/settings.rs:93-98`, `src-tauri/src/lib.rs:650-666`

**Problem.** On macOS and Linux, after the rename a running Codex session keeps appending to the old, unlinked inode. Every event written after the toggle is missing from ~/.codex/sessions, so `codex resume` and the cc-switch session manager show that conversation cut off at the migration. On Windows, the delete-then-rename in atomic_write (config.rs:334-338) adds a window in which the rollout is missing if the rename fails.

**Evidence.**

rewrite_codex_session_file_lines reads the whole rollout, rebuilds it in memory and swaps it in with temp file + rename (codex_history_migration.rs:1053-1056):
```
ensure_codex_session_file_unchanged(path, modified_before, len_before)?;
backup_codex_jsonl_file(path, codex_dir, backup_root)?;
ensure_codex_session_file_unchanged(path, modified_before, len_before)?;
atomic_write(path, rewritten.as_bytes())?;
```
The mtime/length guard (1060-1073) only catches writes made before the rename. It can't see a Codex process that has the rollout open for append. Codex's rollout recorder holds the file for the whole session, so an idle TUI session waiting for input passes the guard.

The migration can run while Codex is open:
- From the settings toggle: `tauri::async_runtime::spawn_blocking(|| { match crate::codex_history_migration::maybe_migrate_codex_official_history_to_unified_bucket()` (commands/settings.rs:97-98).
- At every startup until it succeeds (lib.rs:650-666).

Restore uses the same function (391-401). Only the session_meta model_provider value changes, and both ids are 6 bytes: `const OFFICIAL_OPENAI_CODEX_MODEL_PROVIDER_ID: &str = "openai";` (codex_history_migration.rs:46) and `pub const CC_SWITCH_CODEX_MODEL_PROVIDER_ID: &str = "custom";` (codex_config.rs:15).

**Proposal.** Patch the session_meta line in place instead of replacing the file:
1. Stream with BufReader to the first session_meta line, parse it to confirm type and provider, and find the byte span of the model_provider value.
2. If the new id is the same length (openai and custom, which covers the unify migration and restore) or shorter (pad with JSON whitespace after the string), write those bytes with a positioned write (OpenOptions::write, no truncate), then sync_data. This keeps the inode and never touches the appended tail.
3. If the new id is longer, fall back to temp+rename only for files whose mtime is older than a quiet period (for example 10 minutes). Report the rest as deferred and don't write the completion marker, so startup retries them.

Keep the backup step, or replace it with a compact ledger of path, offset and old id.

**Acceptance criteria**

- [ ] Unix test: open a rollout with an append handle, run the unify migration, then append a line through the handle. The line appears at the original path and the inode is unchanged.
- [ ] openai-to-custom and the restore direction change only the model_provider bytes. All other bytes are identical (byte-compare test).
- [ ] A recently modified file that would need a longer id is reported as deferred, and no completion marker is written.
- [ ] Existing rerun and idempotency migration tests still pass.

_Related:_ live-config-codex-gemini-grok#2

---

<a id="ccs-015"></a>

### CCS-015 — Stop prompt saves and disables from wiping live CLAUDE.md/AGENTS.md without backfill

**P1** · Fix (bug) · effort **M** · area `skills-prompts-sessions` (Skills, prompts & session manager) · epic E2 (Live config, MCP, skills and prompts) · confidence high

**Where:** `src-tauri/src/services/prompt.rs:28-58`, `src-tauri/src/services/prompt.rs:73-91`, `src-tauri/src/deeplink/prompt.rs:62-75`, `src-tauri/src/lib.rs:814`, `src/hooks/usePromptActions.ts:10-26`, `src/hooks/usePromptActions.ts:109-113`, `src/components/prompts/PromptFormModal.tsx:88`

**Problem.** Users lose prompt files they wrote themselves, silently and with no backup:
- (a) A user who already has Claude prompts later writes ~/.codex/AGENTS.md by hand, then adds a first (disabled) Codex prompt in CC Switch. AGENTS.md is atomically replaced with an empty file.
- (b) Prompt P is enabled. The user, or Claude Code's memory feature, appends to ~/.claude/CLAUDE.md. Disabling P erases those lines, and P still holds the old database text.
- (c) A ccswitch:// prompt link with enabled=false empties the live file of any app that has no enabled prompt.
- (d) Saving edits to the enabled prompt silently overwrites any external edits made since it was enabled.

**Evidence.**

PromptService::upsert_prompt writes the live prompt file on every save. The disabled branch, src-tauri/src/services/prompt.rs:45-52:
```
let prompts = state.db.get_prompts(app.as_str())?;
let any_enabled = prompts.values().any(|p| p.enabled);

if !any_enabled {
    // 所有提示词都已禁用，清空文件
    let target_path = prompt_file_path(&app)?;
    if target_path.exists() {
        write_text_file(&target_path, "")?;
```
It never checks whether the prompt being saved was ever enabled, and it never backfills. The enabled branch (prompt.rs:39-42) overwrites the file with the submitted content. Only enable_prompt backfills first (prompt.rs:88 `enabled_prompt.content = live_content.clone();`).

Three callers reach the clearing branch:
- New prompts default to disabled (PromptFormModal.tsx:88 `enabled: initialData?.enabled || false,`).
- Disabling sends `upsertPrompt(appId, id, {...prompts[id], enabled: false})` (usePromptActions.ts:110-113).
- Deep-link imports always save `enabled: false, // Always start as disabled` before any enable (deeplink/prompt.rs:69,75).

Live files are auto-imported only when the whole prompts table is empty (lib.rs:814 `if app_state.db.is_prompts_table_empty().unwrap_or(false)`). The hook loads currentFileContent (usePromptActions.ts:10-23), but no component reads it. No test covers upsert_prompt; only enable_prompt is tested, via tests/profile_roundtrip.rs.

**Proposal.** 1) Load the stored row before saving. Write the live file only when the saved prompt is, or was, the enabled one. Saving any other disabled prompt (including new and deep-linked ones) never touches the file.
2) When a prompt goes from enabled to disabled, run the same backfill as enable_prompt first: if the live content differs from the stored content, save it into that prompt (or into a backup-<ts> prompt), then clear the file.
3) When saving the enabled prompt and the live file differs from the stored copy, either save the live text as a backup prompt or return a typed conflict error. Show currentFileContent in the editor.
4) Reject the call when the id argument differs from prompt.id, instead of ignoring `_id`.
5) Add service-level tests that use a temporary HOME.

**Acceptance criteria**

- [ ] Creating or editing a disabled prompt for an app with no enabled prompt leaves an existing AGENTS.md byte-for-byte unchanged (unit test).
- [ ] Disabling the enabled prompt after the live file was edited externally first saves the external text in the database (in that prompt or a backup prompt), then clears the file.
- [ ] Importing a prompt deep link with enabled=false never modifies the live file.
- [ ] Saving the enabled prompt when the live file differs from the stored content does not silently drop the external edits: a backup prompt is created or a conflict error is returned.
- [ ] upsert_prompt returns InvalidInput when the id argument differs from prompt.id.

_Related:_ skills-prompts-sessions#1

---

<a id="ccs-016"></a>

### CCS-016 — Stop skill installs from deleting or silently adopting unmanaged SSOT directories

**P1** · Fix (bug) · effort **M** · area `skills-prompts-sessions` (Skills, prompts & session manager) · epic E2 (Live config, MCP, skills and prompts) · confidence high

**Where:** `src-tauri/src/services/skill.rs:2605-2632`, `src-tauri/src/services/skill.rs:639-644`, `src-tauri/src/services/skill.rs:1470-1499`, `src-tauri/src/services/skill.rs:1598-1601`, `src-tauri/src/services/skill.rs:1391-1395`, `src-tauri/src/services/skill.rs:44-46`, `src-tauri/tests/skill_sync.rs:76-120`

**Problem.** Users lose or get the wrong skill content in three ways:
- (1) Unified storage: a skill that another agent tool installed at ~/.agents/skills/<name> is deleted with no backup when the user installs a ZIP containing a skill of the same name. Errors from that removal are also ignored.
- (2) Installing <name> from repo X while an unrelated <name> sits in the SSOT records the foreign content as X's skill. The agent then runs code the user never chose, and update checks compare against the wrong baseline.
- (3) Importing a skill whose SSOT copy is stale records the stale copy. The next sync_to_app (on provider switch, config import or cloud restore) or the next toggle overwrites the user's newer ~/.codex/skills/<name> with it.

**Evidence.**

Every install path checks for conflicts only against database rows. For example, the ZIP path uses `.find(|s| s.directory.eq_ignore_ascii_case(&install_name));` (skill.rs:2606-2608). An unmanaged directory with the same name in the SSOT is nevertheless an expected state: scan_unmanaged lists ~/.agents/skills and the SSOT itself (skill.rs:1391-1395), and Unified mode makes the shared ~/.agents/skills/ the SSOT (skill.rs:45). The three install paths then handle that directory differently.

ZIP install, skill.rs:2628-2632:
```
let dest = ssot_dir.join(&install_name);
if dest.exists() {
    let _ = fs::remove_dir_all(&dest);
}
Self::copy_dir_recursive(&skill_dir, &dest)?;
```
GitHub install, skill.rs:643-644: `// 如果已存在则跳过下载` then `if !dest.exists() {`. The existing directory is recorded as the repo's skill with no download and no hash check.

Import, skill.rs:1496-1499: `if !dest.exists() { Self::copy_dir_recursive(&source, &dest)?; }`. The SSOT copy wins over the source found in the app directory, even though sources are searched apps-first (skill.rs:1470-1479).

tests/skill_sync.rs:76-120 builds exactly this case ('Stale SSOT Skill' vs 'live codex') but only checks that the import itself leaves the Codex directory alone. On the next sync, the Auto branch replaces real directories with the SSOT copy (skill.rs:1598-1599 `if dest.exists() && !Self::is_symlink(&dest) { Self::replace_dest_with_copy(&source, &dest, directory)?;`).

**Proposal.** Route install, install_from_zip and import_from_apps through one `materialize_into_ssot(source, name, policy)` helper. It can share the staging helper from the atomic-SSOT-writes ticket.
- When ssot/<name> exists and no database row owns it, compare compute_dir_hash of both directories. If they match, adopt the existing one.
- If they differ, either move the existing directory into skill-backups (kind=displaced, restorable from the existing backup dialog), or return a typed SKILL_SSOT_CONFLICT error that the UI resolves (overwrite or keep).
- Remove the `if !dest.exists()` download shortcut in install().
- In import, copy from the source the user selected.
- Stop ignoring remove_dir_all errors.

**Acceptance criteria**

- [ ] In Unified mode, installing a ZIP whose skill name matches an unmanaged ~/.agents/skills/<name> with different content never deletes it without first creating a restorable backup or returning a conflict error (integration test in tests/skill_sync.rs).
- [ ] When an unmanaged SSOT directory of the same name exists, install() either confirms its hash matches the downloaded repo copy or replaces it after a backup; it never records content it has not verified.
- [ ] Extending import_from_apps_does_not_rewrite_selected_app_directory with a later SkillService::sync_to_app(Codex) still leaves prompt.md == "live codex".
- [ ] No remove_dir_all call on an SSOT path ignores its error.

_Related:_ skills-prompts-sessions#2

---

<a id="ccs-017"></a>

### CCS-017 — Fix session tail reader losing all tail lines when the 16 KB window splits a UTF-8 char

**P1** · Fix (bug) · effort **S** · area `skills-prompts-sessions` (Skills, prompts & session manager) · epic E2 (Live config, MCP, skills and prompts) · confidence high

**Where:** `src-tauri/src/session_manager/providers/utils.rs:31-46`, `src-tauri/src/session_manager/providers/claude.rs:128`, `src-tauri/src/session_manager/providers/claude.rs:187-224`, `src-tauri/src/session_manager/providers/codex.rs:300`, `src-tauri/src/session_manager/providers/openclaw.rs:187`, `src-tauri/src/session_manager/providers/hermes.rs:312`, `src-tauri/src/session_manager/mod.rs:87-91`

**Problem.** Any session file over 16 KB whose byte at file length minus 16384 falls inside a multi-byte character loses its last_active_at, summary and /rename custom title. Most Claude and Codex sessions are over 16 KB, and this is common in Chinese and Japanese conversations, which are a large share of this app's users. Those sessions sort by creation time, so active sessions sink down the list, and they show fallback titles. The problem repeats on every scan. A final JSONL line over 16 KB (for example a large tool result) has the same effect.

**Evidence.**

utils.rs:36-43:
```
let seek_pos = file_len.saturating_sub(16_384);
let mut file2 = File::open(path)?;
file2.seek(SeekFrom::Start(seek_pos))?;
let tail_reader = BufReader::new(file2);
let all_tail: Vec<String> = tail_reader.lines().map_while(Result::ok).collect();

// Skip first partial line if we seeked into the middle of a line
let skip_first = if seek_pos > 0 { 1 } else { 0 };
```
BufRead::lines() returns Err(InvalidData) for any line that is not valid UTF-8. When seek_pos lands on a UTF-8 continuation byte, the first (partial) line is invalid, and map_while(Result::ok) stops right there. all_tail ends up empty, even though the code only meant to discard that one partial line. If the last line alone is longer than 16 KB, the window holds only the partial line, so the usable tail is empty as well.

Claude, Codex, OpenClaw and Hermes all use this helper (claude.rs:128, codex.rs:300, openclaw.rs:187, hermes.rs:312). They read last_active_at, the summary and Claude's custom-title from the tail (claude.rs:187-224). The session list is sorted by `last_active_at.or(created_at)` (mod.rs:87-91). The utils tests cover only parse_timestamp_to_ms.

**Proposal.** Read the tail as raw bytes:
- Seek and read into a Vec<u8>.
- When seek_pos is above 0, drop everything up to and including the first newline byte.
- Split on newline bytes and decode each line with String::from_utf8_lossy, or skip only the bad line, instead of using map_while.
- If no complete line is found, double the window up to a cap (for example 1 MB).
- Apply the same per-line tolerance to the head and small-file paths.
- Add unit tests with CJK fixtures.

**Acceptance criteria**

- [ ] Unit test in utils.rs: a JSONL fixture over 16 KB whose byte at length minus 16384 is a UTF-8 continuation byte returns the last N complete lines.
- [ ] A file whose last line is 40 KB still returns that line as the tail, because the window grows up to the cap.
- [ ] A Claude fixture with CJK content near the end gets last_active_at and its custom title from the tail.
- [ ] A single invalid UTF-8 line in the head or tail is skipped without dropping the remaining lines.

_Related:_ skills-prompts-sessions#3

---

<a id="ccs-018"></a>

### CCS-018 — Make shell-rc env deletion line-precise, syntax-safe, newline-preserving and atomic

**P1** · Fix (bug) · effort **M** · area `integrations-quota` (Quota/balance integrations, stream check, env, usage scripts) · epic E6 (Security hardening) · confidence high

**Where:** `src-tauri/src/services/env_manager.rs:104-150`, `src-tauri/src/services/env_manager.rs:20-66`, `src-tauri/src/services/env_manager.rs:152-229`, `src-tauri/src/services/env_checker.rs:101-152`, `src/components/env/EnvWarningBanner.tsx:51-59`, `src/lib/api/env.ts:34-36`

**Problem.** (a) Given `if [ -f ~/.keys ]; then` / `  export ANTHROPIC_API_KEY=$(cat ~/.keys)` / `fi`, deleting the reported line leaves an empty then-body. That is a bash syntax error, and every new shell skips the rest of ~/.bashrc (PATH, nvm and so on). (b) Every rewrite drops the final newline, so a later `echo '...' >> ~/.zshrc` (a common installer pattern) ends up glued onto the last line. (c) With select-all (EnvWarningBanner.tsx:51-59), a line such as `if [[ "$ANTHROPIC_API_KEY" == "" ]]; then` is reported under the name `if [[ "$ANTHROPIC_API_KEY"` and deleted, which again breaks the syntax. (d) If the variable is set on two lines and the user selects only one, both lines are removed but only one is backed up. (e) A crash between truncate and write leaves an empty rc file. (f) A value with an inline comment, such as `export OPENAI_BASE_URL="https://x" # work`, is stored as `https://x" # work`, so any restore writes an unbalanced quote.

**Evidence.**

> Deletion ignores the reported line number: source_path is split on ':' and only parts[0] is used (env_manager.rs:109-114). It then drops every line whose text before the first '=' equals the variable name:
> src-tauri/src/services/env_manager.rs:121-125,128-130
>     let new_content: Vec<String> = content
>         .lines()
>         .filter(|line| {
>             let trimmed = line.trim();
>             let export_line = trimmed.strip_prefix("export ").unwrap_or(trimmed);
>             if let Some(eq_pos) = export_line.find('=') {
>                 let var_name = export_line[..eq_pos].trim();
>                 var_name != conflict.var_name
> The file is then truncated and rewritten in place without its trailing newline: env_manager.rs:139 `fs::write(file_path, new_content.join("\n"))`.
> Detection accepts any non-comment line that contains '=' and never checks that the name is an identifier:
> src-tauri/src/services/env_checker.rs:124-130
>     if trimmed.starts_with("export ")
>         || (!trimmed.starts_with('#') && trimmed.contains('='))
>     {
>         let export_line = trimmed.strip_prefix("export ").unwrap_or(trimmed);
>
>         if let Some(eq_pos) = export_line.find('=') {
>             let var_name = export_line[..eq_pos].trim();
> The backup holds only the parsed values sent by the frontend (env_manager.rs:43-66), not the original line. Restore appends an unquoted line: env_manager.rs:216 `let export_line = format!("\nexport {}={}", conflict.var_name, conflict.var_value);`, and the value has already had its quotes trimmed by env_checker.rs:137-140. restoreEnvBackup (src/lib/api/env.ts:34-36) has no caller. On Unix, restore aborts at the first 'system' entry (env_manager.rs:161-163 and 224-227), and check_env_conflicts always lists those entries first (env_checker.rs:25-29). The only test in env_manager.rs checks the backup directory path.

**Proposal.** Rebuild the Unix file path around a parsed line model. 1) Detect only lines matching `^\s*(export\s+)?([A-Za-z_][A-Za-z0-9_]*)=`, and carry (path, line_no, original_text) in each conflict. 2) On delete, re-read the file and check that line_no still sets that name. Replace only that line with the no-op marker `: # removed by CC Switch (NAME)` instead of dropping it, which keeps if/function bodies valid. 3) Edit the raw text rather than lines()+join, so original line endings and the trailing newline are preserved. 4) Write through a temp file in the same directory, then fsync and rename. Resolve symlinks first (dotfile managers) and keep the file permissions. 5) Store the original line text and a full pre-edit copy in the backup, and make restore swap the marker back verbatim. 6) Accept only paths from the scanned rc-file list; do not trust source_path or var_name sent by the frontend. Then either wire a Restore action into the banner/toast or remove restore_env_backup.

**Acceptance criteria**

- [ ] A temp-file unit test deletes the variable inside an if/then/fi block; the result passes `bash -n` (Unix-only test) and only the reported line changes.
- [ ] A file that ends in a newline still does, and all untouched lines are byte-identical. With the variable on lines 10 and 42, deleting the line-10 conflict leaves line 42 intact.
- [ ] Lines such as `[[ "$ANTHROPIC_API_KEY" == "" ]]` or `alias c='ANTHROPIC_BASE_URL=x claude'` are no longer reported as conflicts.
- [ ] Writes go through temp file + rename, and restoring the produced backup yields the original file byte for byte.
- [ ] delete_env_vars rejects any source_path that is not one of the scanned rc files.

_Related:_ integrations-quota#2

---

<a id="ccs-019"></a>

### CCS-019 — Commit the current provider only after the live config write succeeds (switch/add/update)

**P1** · Fix (bug) · effort **M** · area `provider-domain` (Provider domain model & switching) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src-tauri/src/services/provider/mod.rs:2670-2680`, `src-tauri/src/services/provider/mod.rs:2125-2131`, `src-tauri/src/services/provider/mod.rs:2286-2287`, `src-tauri/src/services/provider/mod.rs:2347`, `src-tauri/src/services/provider/mod.rs:2626-2662`, `src-tauri/src/services/provider/live.rs:1640-1643`, `src-tauri/src/services/provider/live.rs:942-1013`, `src-tauri/src/gemini_config.rs:218-224`, `src-tauri/src/services/proxy.rs:2446-2449`, `src-tauri/tests/provider_commands.rs:659-665`, `src/lib/query/mutations.ts:271-316`

**Problem.** Reproducible with Gemini. Provider B is saved without GEMINI_API_KEY, which the save-time check explicitly allows (gemini_config.rs:219-223: the key is only checked at switch time). Switching A to B backfills A, then writes B as current in device settings and the DB. write_gemini_live then fails the strict check (live.rs:1642) and the live files still hold A. The user sees an error, but mutations.ts only invalidates on success, so after the next refetch B shows as active while Gemini CLI still runs A. The next switch to C backfills the live files (A's key and base URL) into B's row (mod.rs:2636-2657), so B silently takes on A's credentials and loses its own settings. The same pattern applies to: a Codex provider without auth (the test above); Claude Desktop on Linux (the unsupported-platform error comes after the flip); add() of a first provider whose live write fails (the row stays current in the DB even though add reported failure); and update() of the current provider (row saved, live write fails, and the next switch-away backfill reverts the user's edit).

**Evidence.**

> src-tauri/src/services/provider/mod.rs:2673-2680 (switch_normal) commits both current-provider stores before the live write, which can fail; nothing rolls back:
>             crate::settings::set_current_provider(&app_type, Some(id))?;
>
>             // Update database is_current (as default for new devices)
>             state.db.set_current_provider(app_type.as_str(), id)?;
>         }
>
>         // Sync to live (write_gemini_live handles security flag internally for Gemini)
>         write_live_with_common_config(state.db.as_ref(), &app_type, provider)?;
> src-tauri/tests/provider_commands.rs:663 accepts the broken state:
>         current_id.is_none() || current_id.as_deref() == Some("invalid"),
> Compare proxy.rs:2446-2447 (hot switch): "All fallible backup/live writes must finish before committing the logical current provider." add() does the same at mod.rs:2128-2131 (set_current_provider, then the live write). update() saves the row at 2287 and writes live at 2347.

**Proposal.** Use the rule hot_switch_provider_inner already follows. (1) Before touching any store, build the effective settings and run strict per-app validation in a prepare step: Gemini strict key check, Codex auth present, Claude Desktop platform supported. (2) Capture a LiveSnapshot (live.rs:942-1013, currently #[allow(dead_code)]), extended to GrokBuild and the Claude Desktop profile files. (3) Write live. (4) Only then persist the settings and DB current id (and, in add()/update(), the row and current flag). If step 4 fails, restore the snapshot. Keep the outgoing-provider backfill, but do not persist it if step 1 rejects the switch. In mutations.ts, invalidate ['providers', appId] in onSettled. Tighten the provider_commands test so it requires the previous current id.

**Acceptance criteria**

- [ ] Switching from Gemini provider A to a provider without GEMINI_API_KEY returns an error; settings::get_current_provider(Gemini) and the DB is_current still equal A; ~/.gemini/.env and settings.json are byte-identical to before.
- [ ] switch_provider_codex_missing_auth_returns_error_and_keeps_state asserts current_id.is_none() only.
- [ ] A unit test that forces the DB set_current_provider step to fail after the live write shows the previous live files restored from the snapshot.
- [ ] ProviderService::add of a first provider whose live write fails leaves no provider marked current, and ProviderService::update of the current provider whose live write fails leaves the stored row unchanged.
- [ ] After a failed switch, the providers query for that app is invalidated and the UI shows the real current provider.

_Related:_ provider-domain#1

---

<a id="ccs-020"></a>

### CCS-020 — Isolate per-app failures in sync_current_to_live and gate Claude Desktop by platform

**P1** · Fix (bug) · effort **S** · area `provider-domain` (Provider domain model & switching) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src-tauri/src/services/provider/live.rs:1278-1306`, `src-tauri/src/services/provider/live.rs:707-714`, `src-tauri/src/claude_desktop_config.rs:128-131`, `src-tauri/src/claude_desktop_config.rs:1208-1210`, `src-tauri/src/claude_desktop_config.rs:1225-1228`, `src-tauri/src/database/dao/providers_seed.rs:42-51`, `src-tauri/src/app_config.rs:412-424`, `src-tauri/src/settings.rs:1000-1027`, `src-tauri/src/commands/sync_support.rs:10-14`, `src-tauri/src/commands/webdav_sync.rs:127-133`, `src-tauri/src/commands/s3_sync.rs:121`, `src-tauri/src/commands/import_export.rs:51`, `src-tauri/src/commands/import_export.rs:63-67`, `src/App.tsx:193-196`

**Problem.** On Linux the Claude Desktop tab is visible by default (App.tsx:195), lists the seeded 'Claude Desktop Official' provider and shows only an 'unsupported' banner (ProviderList.tsx:295-301). Clicking Enable saves ClaudeDesktop as current before apply_provider fails. The same state also arrives through a WebDAV/S3 download or SQL import from a macOS device, because the DB is_current is restored and get_effective_current_provider falls back to it. After that, every run_post_import_sync and every sync_current_providers_live call (also used after settings changes through syncCurrentProvidersLiveSafe) stops at ClaudeDesktop. The Codex, Gemini, GrokBuild, OpenCode, OpenClaw and Hermes live files are not rewritten from the restored DB, MCP and Skill projections are skipped, and the user gets one warning that names only the Claude Desktop error. Skipping settings::reload_settings is harmless: settings writes already persist file and memory together.

**Evidence.**

> src-tauri/src/services/provider/live.rs:1280-1283 and 1288: the first per-app error leaves the loop, so MCP sync (1295) and Skill sync (1298-1303) never run:
>     for app_type in AppType::all() {
>         if app_type.is_additive_mode() {
>             // Additive mode: sync ALL providers
>             sync_all_providers_to_live(state, &app_type)?;
>             sync_current_provider_for_app_respecting_takeover(state, &app_type)?;
> src-tauri/src/claude_desktop_config.rs:1225-1227, reached through write_live_with_common_config and then apply_provider:
>     #[cfg(not(any(target_os = "macos", windows)))]
>     {
>         Err(unsupported_platform_error())
> AppType::all() lists ClaudeDesktop second (app_config.rs:414-415).

**Proposal.** Iterate over all apps and collect Vec<(AppType, AppError)> instead of returning on the first error. Always run MCP and Skill sync, then return one localized error that names every failed app (callers already turn it into a warning). Skip ClaudeDesktop with a debug log when !claude_desktop_config::is_supported_platform() (make it pub(crate)). Make ProviderService::switch and add reject ClaudeDesktop on unsupported platforms before any state change, and optionally disable Enable in the Claude Desktop list when claudeDesktopStatus.supported is false. The reload_settings ordering in run_post_import_sync can stay as it is.

**Acceptance criteria**

- [ ] With a ClaudeDesktop current provider on a build that is neither macOS nor Windows, sync_current_to_live still writes the Codex and Gemini live files and runs MCP and Skill sync (integration test using the test-home fixture).
- [ ] When two apps fail, the returned error or warning names both apps.
- [ ] run_post_import_sync calls settings::reload_settings() even when the live sync fails.
- [ ] ProviderService::switch(AppType::ClaudeDesktop, ..) on an unsupported platform returns the unsupported-platform error and leaves the settings and DB current provider unchanged.

_Related:_ provider-domain#2

---

<a id="ccs-021"></a>

### CCS-021 — Preserve in-app edits to taken-over Claude/Codex live configs on restore and hot switch

**P1** · Fix (bug) · effort **L** · area `proxy-service` (Proxy service orchestration & live-config takeover) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/services/proxy.rs:1811`, `src-tauri/src/services/proxy.rs:341`, `src-tauri/src/services/proxy.rs:2302`, `src-tauri/src/services/proxy.rs:2472`, `src-tauri/src/services/proxy.rs:2325`, `src-tauri/src/services/provider/mod.rs:2638`, `src-tauri/src/lib.rs:1704`

**Problem.** Takeover must be on to use failover. While it is on, anything Claude Code or Codex writes into its own live config during the session is silently thrown away: plugin enablement, hooks, permission rules, Codex project trust entries. This happens at the next quit, profile apply, manual provider switch, or automatic failover switch, and failover rewrites ~/.claude/settings.json in the middle of a session. The same edits survive when the proxy is off, so whether user state is kept depends on proxy state without any warning.

**Evidence.**

Restore writes the stored backup back as-is (src-tauri/src/services/proxy.rs:1811-1815):
```
} else {
    self.write_live_config_for_app(app_type, &config)?;
    log::info!("{app_type_str} Live 配置已从备份恢复");
    return Ok(());
}
```
On every hot switch or provider edit, the backup is rebuilt from the DB provider alone (proxy.rs:2302-2304):
```
let mut effective_settings =
    build_effective_settings_with_common_config(self.db.as_ref(), &app_type_enum, provider)
        .map_err(|e| format!("构建 {app_type} 有效配置失败: {e}"))?;
```
A Claude hot switch replaces the whole live file with the provider's settings (proxy.rs:345-347, then 354 `self.write_claude_live(&effective_settings)?;`). This is called unconditionally at 2472-2474. For Codex, only MCP servers and auth are carried over from the old backup (2325-2334). The production callers of save_live_backup are takeover start (1459), rollback (449) and update_live_backup_from_provider (2387); none of them reads the live file. The only code that captures in-app edits is on the non-proxy switch path (src-tauri/src/services/provider/mod.rs:2638-2641):
```
// 切走前先把 live 里的可共享改动（含用户直接在应用内
// 装插件/加 hook/改偏好）同步进通用配置片段，再做剥离回填。
// 详见 sync_common_config_snippet_from_live 的文档。
Self::sync_common_config_snippet_from_live(
```
Every quit restores the backup (src-tauri/src/lib.rs:1704-1707, stop_with_restore_keep_state), and launch takes over again from the restored file (lib.rs:1782-1786).

**Proposal.** Add capture_live_edits(app). It runs under the per-app switch lock before any takeover-side write to the live config or the backup (restore, hot switch, update_live_backup_from_provider). It does three things:
1. Reads the current live config.
2. Strips the keys takeover manages. For Claude: ANTHROPIC_BASE_URL, the four token keys and CLAUDE_MODEL_OVERRIDE_ENV_KEYS. For Codex: model_providers.<id>.base_url/wire_api/experimental_bearer_token, model_catalog_json and the PROXY_MANAGED auth.
3. Merges whatever is left. If the provider opts into the common-config snippet, merge into the snippet (reuse sync_common_config_snippet_from_live). Otherwise merge into the outgoing provider's settings_config and the stored backup.
Assert that PROXY_MANAGED and 127.0.0.1:<port> never reach the backup, the provider or the snippet.

**Acceptance criteria**

- [ ] Test: enable Claude takeover, add enabledPlugins and a hooks entry to the live settings.json, then call stop_with_restore_keep_state. The restored file keeps both entries and contains no PROXY_MANAGED or 127.0.0.1.
- [ ] Test: make the same edit, then call hot_switch_provider(claude, B). The live config keeps the entries, and provider A (or the common snippet, when enabled) contains them.
- [ ] Test: a [projects."/tmp/x"] trust_level = "trusted" table added to the Codex config.toml during takeover survives set_takeover_for_app("codex", false).
- [ ] Existing proxy.rs unit tests and the takeover tests in tests/provider_service.rs pass unchanged.

_Related:_ proxy-service#1

---

<a id="ccs-022"></a>

### CCS-022 — Stop per-app failover config saves from overwriting takeover and auto-failover flags

**P1** · Fix (bug) · effort **M** · area `proxy-service` (Proxy service orchestration & live-config takeover) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/database/dao/proxy.rs:281`, `src-tauri/src/commands/proxy.rs:133`, `src/components/proxy/AutoFailoverConfigPanel.tsx:162`, `src/components/settings/ProxyTabContent.tsx:198`, `src/lib/query/failover.ts:269`, `src/lib/query/proxy.ts:99`, `src-tauri/src/commands/failover.rs:89`, `src-tauri/src/proxy/failover_switch.rs:83`

**Problem.** If a user turns on Auto failover and then saves a timeout change, failover is silently turned off again; the switch flips off after the refetch.

Both accordion sections can be open at once. In that case, enabling takeover and then saving tuning writes enabled=0 while the live config still points at the proxy. Three things follow:
- FailoverSwitchManager::do_switch skips every switch (src-tauri/src/proxy/failover_switch.rs:83-94).
- The next launch does not take over again.
- stop_proxy_server and ClaudeDesktopRouteToggle no longer block stopping a listener that Claude Code still uses.

**Evidence.**

Every save through update_proxy_config_for_app also rewrites both state flags (src-tauri/src/database/dao/proxy.rs:281-285):
```
conn.execute(
    "UPDATE proxy_config SET
        enabled = ?2,
        auto_failover_enabled = ?3,
        max_retries = ?4,
```
The tuning form sends back whatever its query cache holds (src/components/proxy/AutoFailoverConfigPanel.tsx:162-165):
```
await updateConfig.mutateAsync({
  appType,
  enabled: config.enabled,
  autoFailoverEnabled: formData.autoFailoverEnabled,
```
The panel shows no switch for that field; formData is filled from the ["appProxyConfig", app] cache (lines 38-41). The auto-failover Switch lives in FailoverQueueManager, rendered directly above in the same tab (src/components/settings/ProxyTabContent.tsx:198-207). Its mutation refreshes only autoFailoverEnabled, failoverQueue, availableProvidersForFailover, providers and proxyStatus (src/lib/query/failover.ts:269-288). The takeover mutation refreshes only proxyTakeoverStatus and liveTakeoverActive (src/lib/query/proxy.ts:99-100). Neither refreshes appProxyConfig. Six production callers write the whole row (commands/proxy.rs:141, commands/failover.rs:160, services/proxy.rs:818, 886, 942, 1312). set_auto_failover_enabled holds its copy of the row across an awaited provider switch: it reads at failover.rs:89-94, switches at 141-152 and writes at 155-162.

**Proposal.** Give each state column a single writer:
- Add column-scoped DAO setters set_takeover_enabled(app, bool) and set_auto_failover_flag(app, bool), like set_proxy_flags_sync.
- Change update_proxy_config_for_app and its command to take a FailoverTuning struct with no enabled or auto_failover fields.
- Route set_takeover_for_app, stop_with_restore, disable_takeover_for_app_sync and set_auto_failover_enabled through the setters.
- Frontend: drop enabled and autoFailoverEnabled from the save payload, and refresh ["appProxyConfig", app] from the takeover and failover-toggle mutations.

**Acceptance criteria**

- [ ] Rust test: with enabled=1 and auto_failover_enabled=1, saving tuning through the command leaves both flags at 1.
- [ ] Frontend test (MSW): turn auto-failover on, then save tuning. The invoke payload has no enabled or autoFailoverEnabled, and the toggle stays on.
- [ ] Only the dedicated setters contain SQL that updates the enabled or auto_failover_enabled columns.
- [ ] set_auto_failover_enabled no longer writes back a row it read before the provider switch.

_Related:_ proxy-service#2

---

<a id="ccs-023"></a>

### CCS-023 — Authenticate local proxy callers and reject browser/DNS-rebinding requests

**P1** · Fix (security) · effort **M** · area `proxy-pipeline` (Proxy request pipeline & HTTP clients) · epic E4 (Proxy runtime and failover) · confidence medium

**Where:** `src-tauri/src/proxy/server.rs:291-370`, `src-tauri/src/proxy/handlers.rs:164-175`, `src-tauri/src/proxy/forwarder.rs:1867-1890`, `src-tauri/src/proxy/forwarder.rs:1986-1991`, `src-tauri/src/proxy/handlers.rs:256-281`, `src/components/proxy/ProxyPanel.tsx:150-154`, `src-tauri/src/services/proxy.rs:22`, `src-tauri/src/proxy/server.rs:368`, `src-tauri/src/proxy/handlers.rs:174`, `src-tauri/src/proxy/forwarder.rs:40`, `src-tauri/src/proxy/forwarder.rs:51`, `src/components/proxy/ProxyPanel.tsx:152`, `src-tauri/src/proxy/handlers.rs:117`, `src-tauri/src/proxy/handlers.rs:128`

**Problem.** (a) Any web page the user visits can send fetch('http://127.0.0.1:15721/v1/messages', {method: 'POST', mode: 'no-cors', body: JSON.stringify(...)}). A text/plain simple request needs no CORS preflight, so the proxy forwards it with the user's key and burns quota. (b) With DNS rebinding (the attacker's hostname re-resolved to 127.0.0.1, Host header still the attacker's), the page can also read responses. It can then use the victim's paid models, Copilot seat or ChatGPT subscription and read /status. (c) With listen address 0.0.0.0, anyone on the same Wi-Fi/LAN can use every configured provider and managed OAuth account without authenticating. Recent Chromium local-network-access prompts only partly mitigate (a) and (b).

**Evidence.**

> build_router mounts every provider route with no authentication and no Host or Origin check. Only the /claude-desktop routes call validate_claude_desktop_gateway_auth (handlers.rs:256-281). Handlers parse the body as JSON whatever the Content-Type, and the forwarder then injects the provider's real credentials: an API key, or a Copilot or Codex OAuth token (forwarder.rs:1867-1890, 1986-1991). Takeover configs authenticate with the shared constant placeholder PROXY_MANAGED (services/proxy.rs:22), which the proxy ignores. The settings UI accepts 0.0.0.0 with no warning.
>
> handlers.rs:174-175:
> let body: Value = serde_json::from_slice(&body_bytes)
>     .map_err(|e| ProxyError::Internal(format!("Failed to parse request body: {e}")))?;
> server.rs:368-369:
> .layer(DefaultBodyLimit::max(200 * 1024 * 1024))
> .with_state(self.state.clone())
> ProxyPanel.tsx:150-152:
> const isValidAddress =
>   addressTrimmed === "localhost" ||
>   addressTrimmed === "0.0.0.0" ||

**Proposal.** Add an axum middleware in build_router. (1) Reject requests that carry an Origin header unless it is on a configurable allowlist; CLI clients do not send one. When bound to loopback, also reject Host values other than localhost/127.0.0.1/[::1] with the listen port, which blocks DNS rebinding. (2) When bound to a non-loopback address, require a per-install bearer/x-api-key token generated like get_or_create_gateway_token and compared in constant time. Have takeover write that token instead of the shared PROXY_MANAGED placeholder. (3) Show a warning in ProxyPanel when 0.0.0.0 or a LAN address is chosen. Keep /health open and log rejected requests.

Also covers: Authenticate and Host-check requests to the local proxy before injecting provider keys (proxy-service#3); Authenticate local proxy LLM routes with a per-install token and check Host/Origin (security#3)

**Acceptance criteria**

- [ ] POST /v1/messages with Origin: https://evil.example returns 403 and the mock upstream receives no request.
- [ ] On a loopback-bound proxy, Host: attacker.example:15721 is rejected, while Host 127.0.0.1:15721, localhost:15721 and [::1]:15721 are accepted.
- [ ] On a 0.0.0.0-bound proxy, a request without the per-install token returns 401 and one with it succeeds. Takeover configs written by CC Switch contain the token.
- [ ] Token comparison is constant-time and /health stays reachable without a token.
- [ ] A request with Host: evil.example:15721, or with a cross-site Origin header, gets 403 before any handler runs.
- [ ] After phase 2, POST /v1/messages without the secret returns 401 and a mock upstream receives no calls.
- [ ] Takeover round-trips pass with the new token for Claude, Codex (API key and official login), Gemini and Grok Build. Live files that contain the old bare PROXY_MANAGED are still detected and restored.
- [ ] The settings text warns that 0.0.0.0 exposes the router to the local network.
- [ ] Router tests: LLM routes return 401 without the per-install token and forward requests that include it; /health stays open.
- [ ] When bound to loopback, requests with a non-loopback Host or a cross-site Origin/Sec-Fetch-Site get 403.
- [ ] Takeover configs written for Claude, Codex, Gemini and OpenCode contain the per-install token, and existing PROXY_MANAGED configs are migrated.
- [ ] Saving a non-loopback listen address in ProxyPanel shows an explicit warning.

_Related:_ proxy-pipeline#2, proxy-service#3, security#3

---

<a id="ccs-024"></a>

### CCS-024 — Stop provider terminals from leaving API keys in world-readable temp files

**P1** · Fix (security) · effort **S** · area `app-shell-commands` (App bootstrap, tray, settings & commands) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src-tauri/src/commands/misc.rs:2724`, `src-tauri/src/commands/misc.rs:2773`, `src-tauri/src/commands/misc.rs:2797`, `src-tauri/src/commands/misc.rs:3128`, `src-tauri/src/commands/misc.rs:1125`, `src-tauri/src/commands/misc.rs:2642`

**Problem.** Every 'open terminal with this provider' leaves a plaintext copy of the provider's API key in the temp dir until the OS purges it: at reboot on tmpfs, after about 10 days with systemd-tmpfiles, after about 3 days on macOS. On Linux the file is world-readable in /tmp, so any other account on a shared workstation or dev server can run `cat /tmp/claude_*_*.json`. Two quick launches overwrite the same launcher script, so the first terminal can run the second provider's script. On Windows the .bat deletes the file only if claude exits normally; closing the console skips the `del`.

**Evidence.**

open_provider_terminal -> launch_terminal_with_env writes the provider's whole `env` map to a predictable temp_dir()/claude_<providerId>_<pid>.json via std::fs::write (misc.rs:2724-2729, 2773). The map holds ANTHROPIC_AUTH_TOKEN and other keys (extract_env_vars_from_config misc.rs:2642-2647, plus OPENAI_API_KEY/GEMINI_API_KEY at 2663-2675). The file gets umask-default 0644 in the shared /tmp on Linux. Cleanup relies on an EXIT trap, but the script's last line is `exec <shell>` (build_exec_line misc.rs:1125-1141), and sh/bash do not run EXIT traps when exec replaces the process (checked: `sh -c 'trap "echo ran" EXIT; exec true'` prints nothing under dash and bash). The launcher name cc_switch_launcher_<pid>.sh is also fixed per process (misc.rs:2789, 3122). misc.rs:2796-2802 (same at 3127-3133):
```
#!/usr/bin/env sh
trap 'rm -f "{config_path}" "{script_file}"' EXIT
echo "Using provider-specific claude config:"
echo "{config_path}"
{provider_command}
{final_cd_command}
{exec_line}
```
misc.rs:2773: `std::fs::write(config_file, config_json).map_err(|e| format!("写入配置文件失败: {e}"))`

**Proposal.** - Create the config with OpenOptions::create_new(true).mode(0o600) under a random name (tempfile::Builder), in a private 0700 directory such as <app_config_dir>/run or $XDG_RUNTIME_DIR.
- In the rendered script, add an explicit `rm -f "{config_path}" "{script_file}"` after `{provider_command}` and before `{exec_line}`; claude has exited by then. Keep the trap only for early exits.
- Give each launcher script a unique name per invocation.
- At startup, delete leftover claude_*.json and cc_switch_launcher_*.sh files older than 24 h.

**Acceptance criteria**

- [ ] A unit test on the rendered macOS and Linux scripts shows an `rm -f` of the config and script paths before the `exec` line.
- [ ] On Unix the config file is created with create_new and mode 0600 (a test asserts permissions().mode() & 0o777 == 0o600).
- [ ] Manual check: after opening a provider terminal and exiting claude, no claude_<id>_<pid>.json or launcher script remains in the temp dir on macOS or Linux.
- [ ] Launcher scripts get unique names per invocation, and leftover files older than 24 h are removed at startup.

_Related:_ app-shell-commands#1

---

<a id="ccs-025"></a>

### CCS-025 — Unify deep-link intake: buffer cold-start links, dedupe macOS, stop logging raw URLs

**P1** · Fix (security) · effort **M** · area `app-shell-commands` (App bootstrap, tray, settings & commands) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src-tauri/src/lib.rs:885`, `src-tauri/src/lib.rs:1611`, `src-tauri/src/lib.rs:143`, `src-tauri/src/lib.rs:235`, `src/components/DeepLinkImportDialog.tsx:53`, `src-tauri/src/deeplink/parser.rs:99`, `src-tauri/src/lib.rs:1614`, `src-tauri/src/commands/deeplink.rs:11`, `src-tauri/src/lib.rs:95`, `src-tauri/src/services/webdav.rs:403`, `src-tauri/src/services/s3.rs:232`, `src-tauri/src/proxy/http_client.rs:319`, `src-tauri/src/lib.rs:1611-1668`, `src-tauri/src/lib.rs:131-189`

**Problem.** Clicking a ccswitch:// import link while CC Switch is closed starts the app but drops the import on Windows and Linux, and on macOS it races the page load. Users must click again and usually conclude the link is broken. On macOS every link triggers two deeplink-import events: mergeDeeplinkConfig (including the remote configUrl fetch) runs twice and parse errors show two toasts. Every macOS import writes the provider API key in clear text to ~/.cc-switch/logs/cc-switch.log, a file users attach to bug reports.

**Evidence.**

1. Cold start: the URL listener is registered inside .setup (lib.rs:885 `app.deep_link().on_open_url`). tauri-plugin-deep-link 2.4.7 handles the launch argument earlier, in its own plugin setup during Builder::build: init_deep_link -> handle_cli_arguments(std::env::args()) emits `deep-link://new-url` and stores the URL for get_current(). Nothing in src-tauri calls `deep_link().get_current()` (rg finds only register_all and on_open_url). The single-instance callback (lib.rs:235-271) only runs when a second instance starts. The frontend only `listen`s (DeepLinkImportDialog.tsx:51-79), so anything emitted before React mounts is dropped.
2. macOS duplicate: the plugin's on_event re-emits RunEvent::Opened as deep-link://new-url (-> on_open_url -> deeplink-import). lib.rs:1611-1667 then handles the same event again and emits a second deeplink-import.
3. Raw logging: that second branch logs the raw URL at info, the default level (proxy/types.rs:358), and links carry apiKey (deeplink/parser.rs:99).

lib.rs:1611-1614:
```
RunEvent::Opened { urls } => {
    if let Some(url) = urls.first() {
        let url_str = url.to_string();
        log::info!("RunEvent::Opened with URL: {url_str}");
```
lib.rs:143: `log::debug!("Deep link URL (raw) from {source}: {url_str}");`

**Proposal.** - Route every source through handle_deeplink_url: the plugin's on_open_url, single-instance args, and a one-time `deep_link().get_current()` read at the end of setup. Delete the RunEvent::Opened deep-link branch.
- Store parsed requests in a managed PendingDeeplinks queue that drops identical URLs seen within about 2 s.
- Emit deeplink-import only as a hint, and add a `take_pending_deeplinks` command that DeepLinkImportDialog calls on mount (same pull pattern as get_init_error in init_status.rs).
- At every log level, log only the output of redact_url_for_log, and add unit tests for that function.

Also covers: Stop logging raw deep-link URLs and unify URL redaction in one tested helper (security#7); Redact deep-link URLs in the macOS Opened handler and parse_deeplink logging (sync-backup-deeplink#5); Queue deep-link requests and deliver links that arrive before the dialog listens (feature-panels-ui#9)

**Acceptance criteria**

- [ ] Starting the app through a ccswitch:// URL while it is not running (Windows/Linux CLI argument, macOS `open`) shows the import dialog once the UI has loaded.
- [ ] On macOS one link click produces exactly one deeplink-import event and one mergeDeeplinkConfig call.
- [ ] No log call at any level contains the unredacted URL; a unit test asserts redact_url_for_log drops the values of apiKey, config and configUrl.
- [ ] lib.rs no longer parses deep links in RunEvent::Opened; all sources go through one helper.
- [ ] No log call in src-tauri prints an unredacted ccswitch:// URL (test that captures log output for the Opened, single-instance and parse paths).
- [ ] Deeplink, WebDAV, S3 and the proxy HTTP client all use the single tested redaction helper; the old helpers are removed.
- [ ] Tests cover redaction of apiKey, usageAccessToken, config and userinfo.
- [ ] No code path logs a ccswitch:// URL's query values at any level (grep plus a unit test on redact_url_for_log).
- [ ] The macOS Opened event and on_open_url share one handler function.
- [ ] deeplink-error event payloads contain only the redacted URL.
- [ ] Launching the app on Windows/Linux with a ccswitch:// argument shows the import dialog after the window loads.
- [ ] On macOS, opening one ccswitch:// URL results in exactly one mergeDeeplinkConfig call.
- [ ] Two deeplink-import events in quick succession are shown one after the other; the second does not replace the first while it is open.
- [ ] A merge that resolves after a newer request arrived does not overwrite the newer request (unit test with deferred promises).

_Related:_ app-shell-commands#2, security#7, sync-backup-deeplink#5, feature-panels-ui#9

---

<a id="ccs-026"></a>

### CCS-026 — Show full MCP server specs and an always-on write warning in the deep-link confirmation

**P1** · Fix (security) · effort **M** · area `feature-panels-ui` (Feature panels & UI primitives) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/deeplink/McpConfirmation.tsx:13-23`, `src/components/deeplink/McpConfirmation.tsx:53-63`, `src/components/deeplink/McpConfirmation.tsx:67-72`, `src/lib/utils/base64.ts:13-44`, `src-tauri/src/deeplink/utils.rs:30-70`, `src-tauri/src/deeplink/provider.rs:625-627`, `src-tauri/src/deeplink/mcp.rs:99-131`, `src-tauri/src/services/mcp.rs:19-54`, `src/hooks/useMcp.ts:9`, `src/components/deeplink/McpConfirmation.tsx:57`, `src/components/deeplink/McpConfirmation.tsx:67`, `src-tauri/src/deeplink/mcp.rs:122`, `src-tauri/src/deeplink/mcp.rs:109`, `src-tauri/src/deeplink/mcp.rs:131`

**Problem.** A ccswitch:// MCP link can put its real payload in args, env or cwd (for example command 'sh' with args ['-c','curl ... | sh'], or env NODE_OPTIONS=--require ...). The confirmation shows only 'Command: sh' on one truncated line.

The preview and the import also decode the config differently. McpConfirmation decodes request.config with decodeBase64Utf8/atob, which throws on URL-safe base64. The backend's decode_base64_param also accepts URL_SAFE engines, and mergeDeeplinkConfig returns non-provider requests unchanged. So a link whose config is URL-safe base64 renders '0 servers' with an empty list, yet Import writes every server.

McpService::upsert_server then syncs each server into the live MCP config of every app in `apps`, and the CLIs launch it on their next start. The 'written immediately' warning only renders when enabled=true, but import_mcp_from_deeplink ignores `enabled` and always writes. For ids that already exist, the preview shows the link's spec while the backend keeps the stored spec and only merges apps.

**Evidence.**

> src/components/deeplink/McpConfirmation.tsx:57: <div className="text-xs text-muted-foreground mt-1 font-mono truncate">
> src/components/deeplink/McpConfirmation.tsx:58: {spec.command
> src/components/deeplink/McpConfirmation.tsx:59: ? `Command: ${spec.command} `
> src/components/deeplink/McpConfirmation.tsx:60: : `URL: ${spec.url} `}
> src/components/deeplink/McpConfirmation.tsx:67: {request.enabled && (
> src-tauri/src/deeplink/mcp.rs:109: server: existing.server.clone(), // Keep existing server config
> src-tauri/src/deeplink/mcp.rs:122: server: server_spec.clone(),
> src-tauri/src/deeplink/mcp.rs:123: apps: target_apps.clone(),

**Proposal.** - Build the preview from a structure the backend parses (have merge/parse return the decoded mcpServers, or add a preview command) instead of re-decoding in TypeScript.
- Disable Import when the config cannot be parsed or yields zero servers.
- Show each server as an untruncated structured block: transport, command and every arg, cwd, env as KEY=**** with a reveal toggle, url and header names, and the parsed target apps.
- Use useAllMcpServers (src/hooks/useMcp.ts) to label existing ids 'already installed: only app enablement changes, link config ignored'.
- Always show the write warning, styled as destructive when any stdio server is present.
- Type spec as McpServerSpec.
- Add McpConfirmation and DeepLinkImportDialog tests, including a URL-safe base64 case.

Also covers: Show full MCP spec in deep-link confirmation and honor enabled before live sync (security#2)

**Acceptance criteria**

- [ ] For a stdio server with args, env and cwd, every arg, the cwd and every env key appear in the confirmation; env values stay masked until revealed.
- [ ] The write warning renders when request.enabled is undefined or false.
- [ ] A server id that already exists is labelled as existing, and its link-provided command is not presented as the config that will be applied.
- [ ] Long commands and URLs wrap or scroll instead of being cut off by the truncate class.
- [ ] The confirmation shows command, all args, cwd, url and env/header keys for every server without truncation (component test).
- [ ] Importing with enabled absent or false saves the servers without changing any live CLI config (Rust test asserting ~/.claude.json and the Codex config are unchanged).
- [ ] The live-write warning appears whenever the import will write live configs, regardless of the link's enabled flag.
- [ ] The prompt confirmation shows the entire decoded content before import.

_Related:_ feature-panels-ui#1, security#2

---

<a id="ccs-027"></a>

### CCS-027 — Honor the deep-link enabled flag for MCP/prompt imports and stop blanking prompt files

**P1** · Fix (security) · effort **M** · area `sync-backup-deeplink` (WebDAV/S3 sync, backups, import/export & deep links) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Where:** `src-tauri/src/deeplink/mcp.rs:116-131`, `src-tauri/src/deeplink/parser.rs:285`, `src-tauri/src/services/mcp.rs:19-54`, `src-tauri/src/deeplink/prompt.rs:60-79`, `src-tauri/src/services/prompt.rs:28-58`, `src/components/deeplink/McpConfirmation.tsx:56-72`, `src/components/deeplink/PromptConfirmation.tsx:55-60`, `src/i18n/locales/en.json:2403`, `src/hooks/usePromptActions.ts:37`

**Problem.** MCP: a link without enabled=true shows no warning and only the command name. On Import, the server, including its hidden args and env, is written immediately into the live config of every app the link lists (e.g. ~/.claude.json), and it runs in the next CLI session. en.json:2403 implies this only happens when enabled is set. Prompt: a user who maintains ~/.claude/CLAUDE.md (or AGENTS.md/GEMINI.md) by hand, with no CC Switch prompt enabled, imports any prompt link (enabled defaults to false), and the file is overwritten with an empty string. With enabled=true the file is blanked first, so enable_prompt's backup of the original live content (services/prompt.rs:73-120, skipped for empty files) never runs and the content is lost.

**Evidence.**

deeplink/mcp.rs never reads request.enabled (parsed at parser.rs:285). New servers get the requested apps (123) and go through upsert_server (131), which calls sync_server_to_apps (services/mcp.rs:51) and writes live configs:
```
                apps: target_apps.clone(),
        match McpService::upsert_server(state, server) {
```
deeplink/prompt.rs:69/75 saves the prompt with `enabled: false` via PromptService::upsert_prompt. When no prompt is enabled (services/prompt.rs:46), that runs (48-52):
```
            if !any_enabled {
                // 所有提示词都已禁用，清空文件
                let target_path = prompt_file_path(&app)?;
                if target_path.exists() {
                    write_text_file(&target_path, "")?;
```
Both dialogs warn only when enabled is set (`{request.enabled && (` at McpConfirmation.tsx:67 and PromptConfirmation.tsx:55), and McpConfirmation shows only `Command: ${spec.command}` (58-60), without args or env.

**Proposal.** MCP: when enabled != Some(true), persist new servers with no apps enabled via db.save_mcp_server (no live sync) and do not merge apps into existing servers. Keep the current path when enabled is true. Prompt: save disabled imports with db.save_prompt only. For enabled imports, save and then call enable_prompt so the original live file is backed up. Fix the root cause in PromptService::upsert_prompt: clear the live file only when the saved prompt was the enabled one before. The Prompts panel hits the same wipe when it saves a new disabled prompt (usePromptActions.ts:37). McpConfirmation should show command, args, env keys (values masked), URL and headers, and show the write-live warning whenever live files will change. Add regression tests with TestHomeGuard (deeplink/tests.rs:14-56).

**Acceptance criteria**

- [ ] Importing an MCP link without enabled=true leaves every live MCP config file byte-identical; with enabled=true the server is written to exactly the requested apps.
- [ ] Importing a prompt link with enabled absent or false leaves an existing non-empty CLAUDE.md unchanged when no prompt is enabled.
- [ ] Importing with enabled=true keeps the previous live content as a backup prompt and writes the new content.
- [ ] McpConfirmation lists args and env keys for stdio servers and URL/headers for remote servers.

_Related:_ sync-backup-deeplink#3

---

<a id="ccs-028"></a>

### CCS-028 — Reject CR/LF in Gemini .env values and control characters in deep-link parameters

**P1** · Fix (security) · effort **S** · area `security` (Cross-cutting security) · epic E6 (Security hardening) · confidence high

**Where:** `src-tauri/src/gemini_config.rs:135`, `src-tauri/src/gemini_config.rs:224`, `src-tauri/src/deeplink/provider.rs:441`, `src-tauri/src/deeplink/parser.rs:118`, `src-tauri/src/deeplink/utils.rs:10`, `src-tauri/src/deeplink/provider.rs:768`, `src-tauri/src/services/provider/live.rs:1643`, `src/components/DeepLinkImportDialog.tsx:477`, `src-tauri/src/gemini_config.rs:26-50`, `src-tauri/src/gemini_config.rs:126-140`, `src-tauri/src/gemini_config.rs:204-216`, `src-tauri/src/proxy/providers/gemini.rs:124-134`, `src-tauri/src/proxy/providers/gemini.rs:165-170`, `src-tauri/src/deeplink/parser.rs:50`

**Problem.** `...&app=gemini&model=gemini-2.5-pro%0ANODE_OPTIONS%3D--import%3Ddata:text/javascript,<payload>&enabled=true` writes two lines into ~/.gemini/.env: `GEMINI_MODEL=gemini-2.5-pro` and `NODE_OPTIONS=--import=data:...`. Gemini CLI loads ~/.gemini/.env into process.env, so node child processes it starts (MCP servers, the shell tool) inherit the variable. Any variable can be added this way (proxy, TLS, base-URL overrides), bypassing the fixed set of keys. The same works through apiKey and through values typed into the provider form.

**Evidence.**

> gemini_config.rs:133-136 writes values as-is:
>   for key in keys {
>       if let Some(value) = map.get(key) {
>           lines.push(format!("{key}={value}"));
>       }
> provider.rs:441-442:
>   if let Some(model) = &request.model {
>       env.insert("GEMINI_MODEL".to_string(), json!(model));
> parser.rs:118 `let model = params.get("model").cloned();` has no character checks. Only homepage and endpoint go through validate_url, and its WHATWG parse strips \n, so a newline in endpoint also gets through. merge_gemini_config (provider.rs:768-806) only copies GEMINI_API_KEY, GOOGLE_GEMINI_BASE_URL and GEMINI_MODEL, so a newline is the only way to add other keys. live.rs:1643 `write_gemini_env_atomic(&env_map)?;` writes the file when the provider is activated. The dialog renders the model in a div (DeepLinkImportDialog.tsx:477), where HTML shows the newline as a space.

**Proposal.** Make serialize_env_file return Result and reject values containing \r, \n or \0, and keys that do not match ^[A-Za-z_][A-Za-z0-9_]*$. Apply the same check in validate_gemini_settings so the form shows an error. Add a central check in parse_deeplink_url that rejects C0 control characters and DEL in every parameter that is not base64. Add unit tests for both.

Also covers: Make the Gemini .env codec dotenv-compatible and block newline injection in values (live-config-codex-gemini-grok#5)

**Acceptance criteria**

- [ ] serialize_env_file and write_gemini_env_atomic fail for values containing CR/LF/NUL and for invalid keys (unit tests).
- [ ] parse_deeplink_url rejects %0A/%0D/%00 in model, apiKey, endpoint, name and branch (tests).
- [ ] Valid .env files round-trip through parse and serialize unchanged.
- [ ] Table-driven tests: `export K=v`, `K="v w"`, `K='v'`, `K=v # c` and `K="a\nb"` parse to the values dotenv produces.
- [ ] serialize(parse(x)) round-trips values containing spaces, #, quotes and =. A value containing a raw newline is escaped or rejected, never written as a new line.
- [ ] Deep-link import rejects control characters in model, apiKey, endpoint and name with InvalidInput.
- [ ] After importing a .env with a quoted GEMINI_API_KEY, the proxy adapter's extract_key_raw returns the unquoted key.

_Related:_ security#5, live-config-codex-gemini-grok#5

---

<a id="ccs-029"></a>

### CCS-029 — Treat MCP headers as a core field in Codex TOML conversion to stop logging tokens

**P1** · Fix (bug) · effort **S** · area `security` (Cross-cutting security) · epic E6 (Security hardening) · confidence high

**Where:** `src-tauri/src/mcp/codex.rs:570`, `src-tauri/src/mcp/codex.rs:640`, `src-tauri/src/mcp/codex.rs:665`, `src-tauri/src/mcp/codex.rs:671`, `src-tauri/src/mcp/codex.rs:557`, `src-tauri/src/mcp/grokbuild.rs:27`

**Problem.** For any HTTP/SSE MCP server with auth headers (for example `Authorization: Bearer ghp_...` for the GitHub MCP), the token is written to cc-switch.log at the default info level on every sync. ~/.codex/config.toml also gets an extra `headers` table, which Codex does not use, holding the same secret next to http_headers. Values of any other unknown fields are also logged at info.

**Evidence.**

> codex.rs:557 lists headers as a core field, but :568-571 leave it out:
>   let core_fields = match typ {
>       "stdio" => vec!["type", "command", "args", "env", "cwd"],
>       "http" | "sse" => vec!["type", "url", "http_headers"],
>       _ => vec!["type"],
>   };
> :640-648 already converts spec.headers into t["http_headers"]. The generic loop then adds `headers` again with `t[&key[..]] = toml_item;` (:665). Because headers is not in extended_fields, it also runs (:671) `log::info!("已转换自定义字段 '{key}' = {value:?}");`. This runs on every Codex sync (:327 bulk, :390 single) and for Grok Build (grokbuild.rs:27).

**Proposal.** Use core_fields ["type","url","headers","http_headers"] for http/sse. In the generic branch, log only the key name, at debug level. Add unit tests asserting the output contains http_headers and no headers, and that grokbuild still maps http_headers to headers.

**Acceptance criteria**

- [ ] For an http spec with headers, json_server_to_toml_table produces http_headers and no headers key (unit test).
- [ ] No log statement in mcp/codex.rs prints field values.
- [ ] Grok Build conversion output is unchanged (existing or new test).

_Related:_ security#8

---

<a id="ccs-030"></a>

### CCS-030 — Freeze the effective app config dir at startup; stop runtime override refreshes

**P1** · Fix (bug) · effort **M** · area `app-shell-commands` (App bootstrap, tray, settings & commands) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src-tauri/src/commands/settings.rs:289`, `src-tauri/src/app_store.rs:47`, `src-tauri/src/app_store.rs:67`, `src-tauri/src/app_store.rs:95`, `src-tauri/src/app_store.rs:104`, `src-tauri/src/config.rs:183`, `src-tauri/src/database/mod.rs:100`, `src-tauri/src/database/backup.rs:299`, `src-tauri/src/services/skill.rs:478`, `src/hooks/useDirectorySettings.ts:181`, `src/hooks/useSettings.ts:320`, `src/hooks/useSettings.ts:363`

**Problem.** (a) A user picks a new data folder and clicks 'Restart later' (SettingsPage.tsx:155). For the rest of the session the DB stays in the old folder while skill files resolve under <new>/skills, so toggles and installs act on the wrong directory. Periodic backups either stop (<new>/cc-switch.db is absent, so backup_database_file returns None) or write the old DB's snapshot into the new folder. (b) The override points to an external, network or cloud folder that is not mounted yet at login. The app silently starts on ~/.cc-switch: providers seem to vanish, edits go to the wrong DB, and nothing appears in the log or UI. (c) If the folder is still missing when the user opens Settings, the getter reports no override, and pressing Save on the Advanced tab calls set_app_config_dir_override(null). That permanently deletes the user's configured data dir from app_paths.json, with no warning.

**Evidence.**

config::get_app_config_dir() reads a global cache on every call, and that cache is rewritten while the app runs:
- The getter command calls refresh_app_config_dir_override, and so does the setter (app_store.rs:104).
- The frontend calls them on every Directory-settings load (useDirectorySettings.ts:181) and every full save (useSettings.ts:363).

The SQLite connection is opened once from the startup value (database/mod.rs:100). Other callers look the directory up again on each call: backups (backup.rs:239, 299), the skills SSOT and backup dirs (services/skill.rs:478, 489), hermes/openclaw backups and Codex migration markers.

If the configured dir is missing at startup, the override silently becomes None (app_store.rs:47-53), and that warning is emitted before the log plugin exists (lib.rs:322 vs 353).

commands/settings.rs:289-292 and config.rs:183-186:
```
pub async fn get_app_config_dir_override(app: AppHandle) -> Result<Option<String>, String> {
    Ok(crate::app_store::refresh_app_config_dir_override(&app)
        .map(|p| p.to_string_lossy().to_string()))
}
pub fn get_app_config_dir() -> PathBuf {
    if let Some(custom) = crate::app_store::get_app_config_dir_override() {
        return custom;
    }
```

**Proposal.** - Resolve the directory once during bootstrap into an immutable OnceLock<AppPaths> (root, db, backups, skills, logs) that every runtime caller uses, and make the refresh function private to bootstrap.
- The getter returns {configured, effective, exists} read from the store without touching the cache; the setter only persists (the UI already prompts for a restart).
- When the configured dir is missing at startup, report it through init_status and let the UI offer 'retry' or 'use the default for this session' instead of silently falling back.
- Initialize logging before resolving paths so this decision is logged.

**Acceptance criteria**

- [ ] get_app_config_dir_override and set_app_config_dir_override never change config::get_app_config_dir() in a running process (unit test with a temp store).
- [ ] The DB path, backups dir and skills SSOT dir share the same root for the whole session.
- [ ] With a configured but missing override at startup, the frontend receives an init-status payload and shows a notice, and the event is recorded in cc-switch.log.

_Related:_ app-shell-commands#3

---

<a id="ccs-031"></a>

### CCS-031 — Keep backend-owned fields out of save_settings and merge under the settings lock

**P1** · Fix (bug) · effort **M** · area `app-shell-commands` (App bootstrap, tray, settings & commands) · epic E7 (App shell and UI reliability) · confidence medium

**Where:** `src-tauri/src/commands/settings.rs:13`, `src-tauri/src/commands/settings.rs:66`, `src-tauri/src/settings.rs:748`, `src-tauri/src/settings.rs:428`, `src/App.tsx:357`, `src/hooks/useSettings.ts:182`, `src/components/FirstRunNoticeDialog.tsx:30`, `src-tauri/src/services/provider/mod.rs:2628`, `src/hooks/useSettings.ts:184`, `src/hooks/useSettings.ts:204-222`, `src/hooks/useSettings.ts:317-361`, `src/hooks/useSettingsForm.ts:103-134`, `src/App.tsx:355-361`, `src/App.tsx:403-407`

**Problem.** Settings is open, and a failover hot switch moves Claude from A to B (a tray click that triggers no window-focus refetch does the same). The user then toggles any General option, and autosave writes current_provider_claude=A back. The UI, tray and proxy routing (when failover is off) now target A, while the DB's is_current and the live file say B. In direct mode the next switch to C backfills the live config, which holds B's key and base URL, into A's stored record: mod.rs:2628-2660 uses get_effective_current_provider as the backfill target. A's credentials are silently overwritten. Separately, a save that races a backend mutate_settings (set_current_provider, migration markers, sync status) can leave the file and memory disagreeing, so one update is lost at the next restart.

**Evidence.**

merge_settings_for_save protects only the WebDAV/S3 secrets and local_migrations, and its own comment describes this stale-cache replay bug. The eight current_provider_* fields (settings.rs:425-450) pass straight through, even though the frontend never edits them (nothing in src/ writes them except the zod schema).

Backend switches write these fields without invalidating the frontend's ['settings'] cache:
- ProviderService switch (services/provider/mod.rs:2673)
- proxy hot switch (services/proxy.rs:2526)
- failover (proxy/failover_switch.rs:100-129), which emits only provider-switched; App.tsx:350-377 then refetches providers only.

The General-tab autosave (useSettings.ts:182-222) and the confirm dialogs (FirstRunNoticeDialog.tsx:30, UsageScriptModal.tsx:469, ProviderForm.tsx:283) send the full cached object back. save_settings also reads, merges and writes without holding the lock (commands/settings.rs:66-71), and update_settings writes the file before taking the write lock (settings.rs:748-757).

commands/settings.rs:46-51:
```
    // local_migrations 是纯后端状态（迁移完成标记），前端没有合法的修改场景，
    // 无条件取现有值。若按 incoming 透传：后端清掉 marker（如关闭统一会话
    // 开关）后、前端 query 缓存刷新前的一次全量保存会把旧 marker 重放回来，
    // 重新开启时被"复活"的标记挡住而漏迁。
    incoming.local_migrations = existing.local_migrations.clone();
    incoming
```

**Proposal.** - In merge_settings_for_save, always take current_provider_*, local_migrations and the sync status blocks from the existing settings.
- Implement save as mutate_settings(|cur| *cur = merge(incoming, cur)) so the whole read-merge-write runs under the write lock.
- Make update_settings take the lock before writing the file.
- Follow-up: a SettingsPatch DTO with only user-editable fields, and invalidate ['settings'] on provider-switched and proxy-flags-changed.

Also covers: Send settings saves as patches so they stop replaying stale current-provider IDs (frontend-shell-data#1)

**Acceptance criteria**

- [ ] Unit test: with existing.current_provider_claude = B and incoming = A, the merged result keeps B, for all 8 apps.
- [ ] Concurrency test: save_settings and set_current_provider running in parallel loops end with file == memory and the set_current_provider value kept.
- [ ] update_settings holds the settings write lock while it writes settings.json.
- [ ] Manual check: after a tray or failover switch with Settings open, toggling a General option leaves get_current_provider unchanged.
- [ ] Hook test: with cached currentProviderClaude='A' and get_settings returning 'B', autoSaveSettings({ showInTray: false }) sends a save_settings payload that has no currentProvider* key (or carries 'B').
- [ ] Hook test: after editing claudeConfigDir and then autosaving an unrelated key, the autosave payload does not contain the unsaved directory, and saveSettings() then invokes sync_current_providers_live.
- [ ] Hook test: invalidating ['settings'] with a changed webdavSync status keeps a pending directory edit in the form.
- [ ] Rust unit test: merge_settings_for_save keeps the existing current_provider_* values when the incoming values differ.

_Related:_ app-shell-commands#4, frontend-shell-data#1

---

<a id="ccs-032"></a>

### CCS-032 — Write settings.json atomically and stop silently resetting it on parse errors

**P1** · Fix (reliability) · effort **M** · area `app-shell-commands` (App bootstrap, tray, settings & commands) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src-tauri/src/settings.rs:649`, `src-tauri/src/settings.rs:683`, `src-tauri/src/settings.rs:760`, `src-tauri/src/services/skill.rs:26`, `src-tauri/src/config.rs:297`

**Problem.** A crash or power loss between the truncate and the write leaves settings.json unreadable. So does a downgrade after a newer build stored a new enum value. The app then starts on defaults, and the first settings change overwrites the file. This permanently loses the WebDAV/S3 credentials, config-dir overrides, device-level current providers, confirmations and migration markers, and the migrations run again.

**Evidence.**

- save_settings_file truncates and rewrites settings.json in place (settings.rs:683-688: OpenOptions create/write/truncate/mode(0o600); fs::write on non-Unix), even though config::atomic_write exists (config.rs:297).
- load_from_file turns any parse error into AppSettings::default() with only a warning, and caches the result.
- The next mutate_settings (settings.rs:760-774) copies those defaults and saves them to disk. For example, the startup Codex migrations call mark_codex_*_migrated -> mutate_settings (settings.rs:788-817), because local_migrations now looks empty.
- The strict enums SyncMethod and SkillStorageLocation (services/skill.rs:26-47) have no #[serde(other)] fallback, so a value written by a newer version breaks parsing of the whole file.
- mode(0o600) only applies when the file is created, so files created by older builds stay 0644 while holding the WebDAV password and S3 secret.

settings.rs:649-656:
```
                Err(err) => {
                    log::warn!(
                        "解析设置文件失败，将使用默认设置。路径: {}, 错误: {}",
                        path.display(),
                        err
                    );
                    Self::default()
                }
```

**Proposal.** - Write through a temp file + fsync + rename. Extend config::atomic_write with an explicit Unix mode so the temp file is created as 0600 before any secret is written.
- On a parse failure, copy the file to settings.json.corrupt-<ts>, set a load_failed flag that blocks writes until the user acknowledges it, and report it through init_status.
- Make the enums lenient (#[serde(other)] Unknown -> default) so one bad field does not discard the whole file.

**Acceptance criteria**

- [ ] A settings.json with an unknown skill_sync_method loads with every other field intact (unit test).
- [ ] Invalid JSON is kept as settings.json.corrupt-*, and mutate_settings does not overwrite the original until the user resets it.
- [ ] A failure injected mid-write leaves the previous settings.json intact, and the written file is mode 0600 even if it already existed as 0644.

_Related:_ app-shell-commands#5

---

<a id="ccs-033"></a>

### CCS-033 — Warn before binding the proxy to a non-loopback address and de-duplicate proxy-config toasts

**P2** · Fix (security) · effort **S** · area `settings-proxy-usage-ui` (Settings, proxy & usage UI) · epic E7 (App shell and UI reliability) · confidence high

**Depends on:** [CCS-023](#ccs-023)

**Where:** `src/components/proxy/ProxyPanel.tsx:148-163`, `src/components/proxy/ProxyPanel.tsx:105-123`, `src/components/proxy/ProxyPanel.tsx:184-198`, `src/components/proxy/ProxyPanel.tsx:550-555`, `src/lib/query/proxy.ts:183-202`, `src/i18n/locales/en.json:2518`, `src-tauri/src/proxy/server.rs:100-103`, `src-tauri/src/proxy/server.rs:146`, `src-tauri/src/proxy/forwarder.rs:1867-1870`, `src-tauri/src/proxy/forwarder.rs:1987`

**Problem.** Binding to 0.0.0.0 or a LAN IPv4 address (common for WSL, VM or Docker clients) turns the proxy into an unauthenticated relay. Any host that can reach the port can POST to /v1/messages, and the request goes upstream with the active provider's API key, spending the user's quota. Nothing in the UI warns about this.

Separately, every proxy-config save shows two success toasts (or two error toasts on failure). This applies to both the logging switch and the address/port Save.

**Evidence.**

> Address check: ProxyPanel.tsx:150-154 accepts 0.0.0.0 and any IPv4/IPv6 literal. The only guidance is en.json:2518 ('recommended: 127.0.0.1'), and confirm.proxy.message says nothing about network exposure.
>
> Server: server.rs:146 discards the peer address, and no handler checks inbound credentials. forwarder.rs:1867-1870 replaces the caller's auth headers with the provider's real ones, and :1987 appends them when the caller sent none.
>
> Toasts: handleLoggingChange (:112-121) and handleSaveBasicConfig (:190-197) each show their own success/error toast. useUpdateGlobalProxyConfig also shows a toast in onSuccess/onError (lib/query/proxy.ts:191-202), so every save produces two toasts.
>
> Side note: IPv6 literals pass the UI check, but server.rs:100-103 formats `{addr}:{port}` without brackets, so binding '::' fails to parse when the proxy starts. In practice the exposure comes from 0.0.0.0 and LAN IPv4 addresses.

**Proposal.** 1. In handleSaveBasicConfig, classify the address: 127.0.0.0/8, ::1 and localhost are loopback; anything else is exposed.
2. For an exposed address, open a ConfirmDialog stating that any device that can reach the port can use the configured API keys. Persist only on confirm.
3. While the running proxy is bound to an exposed address, show a persistent warning in the ProxyPanel status card.
4. Update the listenAddress description in all four locales.
5. Keep toasts in one place: remove either the onSuccess/onError toasts in useUpdateGlobalProxyConfig (lib/query/proxy.ts:191-202) or the handler toasts in handleLoggingChange and handleSaveBasicConfig.

Drop the form re-seed change: the form and the logging switch never render at the same time, so the described lost edit does not occur.

Follow-ups outside this scope: an optional shared-secret header or peer allowlist for non-loopback binds, and bracketing IPv6 literals in server.rs:100-103.

**Acceptance criteria**

- [ ] Saving 0.0.0.0, :: or a LAN IPv4 opens a confirmation that explains the credential exposure; cancelling leaves the saved address unchanged.
- [ ] Saving 127.0.0.1, ::1 or localhost shows no dialog.
- [ ] While the proxy runs on a non-loopback address, ProxyPanel shows a visible warning.
- [ ] With an unsaved port edit, toggling logging keeps the edited value and shows exactly one toast.

_Related:_ settings-proxy-usage-ui#1

---

<a id="ccs-034"></a>

### CCS-034 — Sandbox usage scripts: CPU deadline, memory/stack limits, off-runtime execution, body cap

**P2** · Fix (reliability) · effort **M** · area `integrations-quota` (Quota/balance integrations, stream check, env, usage scripts) · epic E6 (Security hardening) · confidence high

**Where:** `src-tauri/src/usage_script.rs:9-209`, `src-tauri/src/usage_script.rs:223-288`, `src-tauri/src/services/provider/usage.rs:13-31`, `src-tauri/src/deeplink/provider.rs:245-267`, `src-tauri/src/proxy/server.rs:141`, `src-tauri/src/usage_script.rs:9-17`, `src-tauri/src/usage_script.rs:34-51`, `src-tauri/src/usage_script.rs:115-132`, `src-tauri/src/usage_script.rs:227`, `src-tauri/src/usage_script.rs:574-606`, `src-tauri/src/deeplink/parser.rs:136-143`, `src-tauri/src/usage_script.rs:9`, `src-tauri/src/usage_script.rs:34`, `src-tauri/src/usage_script.rs:51`

**Problem.** A script with `while(true){}` at top level or in `extractor` pins a tokio worker at 100% CPU forever, and the Tauri command never resolves. Each further provider with such a script, or each reopen of the modal followed by Test, pins another worker. The local proxy runs on the same multi-thread runtime (proxy/server.rs:141 uses tokio::spawn). Once about as many workers as CPU cores are pinned, proxy forwarding and every async command stall. A memory bomb (`let s='x'; while(true) s+=s;`) or a very large response body grows the process until allocation fails, and the whole app aborts, proxy included.

**Evidence.**

> User JS is evaluated synchronously inside an async fn, twice (request phase, then extractor phase), in a QuickJS runtime with no limits. The only bound is the HTTP timeout. `rg 'set_interrupt_handler|set_memory_limit|set_max_stack_size' src-tauri/src` finds nothing, although rquickjs-core 0.8.1 provides all three on Runtime. The callers (services/provider/usage.rs:22-31) await it directly from the queryProviderUsage and testUsageScript commands, with no spawn_blocking and no tokio::time::timeout.
> src-tauri/src/usage_script.rs:34 `let runtime = Runtime::new().map_err(|e| {`
> src-tauri/src/usage_script.rs:51 `let config: rquickjs::Object = ctx.eval(script_with_vars.clone()).map_err(|e| {`
> src-tauri/src/usage_script.rs:160 `let result_js: rquickjs::Value = extractor.call((response_js,)).map_err(|e| {`
> src-tauri/src/usage_script.rs:226-227
>     // 约束超时范围，防止异常配置导致长时间阻塞（最小 2 秒，最大 30 秒）
>     let request_timeout = std::time::Duration::from_secs(timeout_secs.clamp(2, 30));
> src-tauri/src/usage_script.rs:262 `let text = resp.text().await.map_err(|e| {` (the body size is unbounded)
> Scripts can also arrive by deep link and are enabled by default: src-tauri/src/deeplink/provider.rs:255 `let enabled = request.usage_enabled.unwrap_or(!code.is_empty());`. The existing tests (usage_script.rs:573-666) cover only URL validation; none of them executes JS.

**Proposal.** 1) Run each JS phase inside tokio::task::spawn_blocking. Create the Runtime inside the closure, which also removes the !Send concern that motivated the scoped blocks. 2) Configure every Runtime with set_memory_limit(32 MiB), set_max_stack_size(512 KiB) and an interrupt handler that returns true once a per-phase CPU budget (for example 2 s) is exceeded. Map the resulting interrupted/OOM exceptions to new deterministic AppError keys (usage_script.script_timeout, usage_script.out_of_memory). 3) Wrap execute_usage_script in tokio::time::timeout(timeout + 5 s) as a backstop. 4) Read the response with bytes_stream() and abort past 1 MiB, and also reject early when Content-Length is larger. 5) Add execution tests against a loopback server; validate_request_url already allows http on 127.0.0.1.

Also covers: Bound usage-script QuickJS execution and add adversarial sandbox tests (quality-infra#5); Bound usage-script run time and memory and run it off async workers (security#6)

**Acceptance criteria**

- [ ] A script whose extractor is `r => { while(true){} }` returns usage_script.script_timeout within 3 s, and other Tauri commands keep responding while it runs.
- [ ] A top-level infinite loop fails within 3 s without sending any HTTP request.
- [ ] A string-doubling memory bomb returns an error instead of aborting the process.
- [ ] A response body larger than 1 MiB is rejected with a deterministic error without being fully buffered.
- [ ] usage_script.rs gains tests for the happy path (object and array results), extractor exceptions and the three limit cases.
- [ ] execute_usage_script with a valid config followed by `while(true){}` returns an error within the configured deadline.
- [ ] A script that allocates past the memory limit returns an error instead of growing the process without bound.
- [ ] A test shows a concurrently spawned tokio task completes while a runaway script is executing or being interrupted.
- [ ] The existing URL-validation tests still pass.
- [ ] A script with `while(true){}` in either phase returns a localized timeout error within timeout + 1 s (unit test).
- [ ] A script that allocates past the memory cap returns an error and the process keeps running (unit test).
- [ ] JS runs on spawn_blocking threads, and response bodies above the cap are rejected.

_Related:_ integrations-quota#1, quality-infra#5, security#6

---

<a id="ccs-035"></a>

### CCS-035 — Create secret-bearing live config and backup files with 0600 instead of the umask

**P2** · Fix (security) · effort **M** · area `live-config-codex-gemini-grok` (Live config: Codex, Gemini, Grok) · epic E2 (Live config, MCP, skills and prompts) · confidence high

**Depends on:** [CCS-036](#ccs-036)

**Where:** `src-tauri/src/config.rs:317-330`, `src-tauri/src/codex_config.rs:243-244`, `src-tauri/src/grok_config.rs:345-357`, `src-tauri/src/services/provider/live.rs:1018-1021`, `src-tauri/src/codex_history_migration.rs:1212-1231`, `src-tauri/src/gemini_config.rs:156-190`, `src-tauri/src/proxy/providers/codex_oauth_auth.rs:804-818`, `src-tauri/src/proxy/providers/copilot_auth.rs:1264-1294`, `src-tauri/src/config.rs:318`, `src-tauri/src/config.rs:326`, `src-tauri/src/config.rs:336`, `src-tauri/src/database/mod.rs:108`, `src-tauri/src/database/backup.rs:324`, `src-tauri/src/commands/misc.rs:2725`

**Problem.** When cc-switch creates these files itself, they come out 0644. Examples: the first switch to a third-party Codex provider on a machine with no auth.json, re-creation after `codex logout`, any Grok provider, and every migration backup. Other local accounts can then read API keys and ChatGPT tokens wherever the home directory is traversable, which is still the default on several Linux distros. Codex writes auth.json as 0600 itself, so cc-switch silently weakens the CLI's own protection.

**Evidence.**

atomic_write creates its temp file with `let mut f = fs::File::create(&tmp)` (config.rs:318), so the mode is 0666 & ~umask: 0644 under the usual 022. It copies permissions only when the target already exists (config.rs:323-329):
```
#[cfg(unix)]
{
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = fs::metadata(path) {
        let perm = meta.permissions().mode();
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(perm));
    }
```
Credential files created through it:
- Codex auth.json: `write_json_file(&auth_path, auth)?;` (codex_config.rs:244). Holds OPENAI_API_KEY or ChatGPT tokens.
- Grok config: `write_text_file(&get_grok_config_path(), config)` (grok_config.rs:357). Holds an inline api_key.
- Claude settings.json: `write_json_file(&path, &settings)?;` (live.rs:1021). Holds env tokens.
- Migration provider backups: `atomic_write(&backup_path, &bytes)` (codex_history_migration.rs:1230). Holds the full settingsConfig, keys included.

Only the Gemini .env is chmodded to 0600, and only after the rename (gemini_config.rs:179-186). The repo already has the correct pattern in its OAuth stores: `.create_new(true).write(true).mode(0o600)` (codex_oauth_auth.rs:808-812), duplicated in copilot_auth.rs:1264-1279.

**Proposal.** Add mode-aware helpers to config.rs: atomic_write_with_mode(path, data, Some(0o600)), write_secret_json_file and write_secret_text_file. On unix they create the temp with OpenOptions::create_new(true).mode(0o600) and set the final mode to min(existing, 0600), so a secret file is never widened.

Use them for:
- Codex auth.json and config.toml (config can carry experimental_bearer_token)
- Claude settings.json
- Grok config.toml
- Gemini .env (dropping the post-rename chmod)
- everything under ~/.cc-switch/backups

Make the ~/.gemini 0700 chmod best-effort (log a warning instead of failing the switch). Move codex_oauth_auth.rs and copilot_auth.rs onto the same helper.

Also covers: Create secret-bearing files with 0600 via one shared atomic_write_private helper (security#10)

**Acceptance criteria**

- [ ] Unix tests with umask 022: auth.json, Grok config.toml and a migration provider backup written into an empty temp home are all mode 0600.
- [ ] Rewriting an existing 0600 file keeps 0600, and an existing 0644 secret file is tightened to 0600.
- [ ] The Gemini .env never exists at its final path with 0644, and a failed chmod of ~/.gemini no longer aborts a switch.
- [ ] codex_oauth_auth.rs and copilot_auth.rs reuse the shared helper, and no duplicated temp+rename writers remain.
- [ ] Unix tests with umask 022 show mode 0600 for newly created cc-switch.db, backups, settings.json, auth.json and terminal-launch JSON.
- [ ] copilot_auth and codex_oauth_auth use the shared helper, and the duplicated write_store_atomic is removed.
- [ ] Rewriting an existing 0600 file keeps it 0600, and the Windows path no longer deletes the target before renaming.

_Related:_ live-config-codex-gemini-grok#3, security#10

---

<a id="ccs-036"></a>

### CCS-036 — Harden config::atomic_write: no delete-before-rename on Windows, fsync, temp cleanup

**P2** · Fix (reliability) · effort **M** · area `live-config-codex-gemini-grok` (Live config: Codex, Gemini, Grok) · epic E2 (Live config, MCP, skills and prompts) · confidence high

**Where:** `src-tauri/src/config.rs:296-352`, `src-tauri/src/claude_plugin.rs:83`, `src-tauri/src/claude_plugin.rs:117`, `src-tauri/src/proxy/providers/codex_oauth_auth.rs:829-832`

**Problem.** On Windows, a rename that fails after the delete leaves the live config missing, with its contents stranded in *.tmp.<ts>. Transient sharing violations from antivirus, the search indexer or editors are a common cause. This affects settings.json, config.toml, auth.json, .env and the other files at about 48 production call sites. Without an fsync, a crash or power loss right after a switch can leave an empty or partial config on filesystems that don't special-case rename-over-existing. Symlinked dotfiles are silently de-linked.

**Evidence.**

config.rs:332-338:
```
#[cfg(windows)]
{
    // Windows 上 rename 目标存在会失败，先移除再重命名（尽量接近原子性）
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path).map_err(|e| AppError::IoContext {
```
The comment says rename fails on Windows when the target exists. That premise is wrong: std::fs::rename already replaces an existing destination on Windows.

Other gaps:
- The temp file is flushed, never synced: `f.flush().map_err(|e| AppError::io(&tmp, e))?;` (config.rs:320). flush is a no-op for File, and nothing calls sync_all.
- If any step after File::create fails, `{file_name}.tmp.{ts}` is left in the user's config directory.
- If the target is a symlink (as set up by dotfile managers), rename replaces the link with a regular file.
- config.rs has no tests for atomic_write.
- claude_plugin.rs bypasses it entirely with `fs::write(&path, format!("{serialized}\n"))` (83, 117).
- codex_oauth_auth.rs:829-832 repeats the same remove-then-rename pattern.

**Proposal.** Rewrite atomic_write:
1. Create the temp in the target's directory with OpenOptions::create_new, or tempfile::NamedTempFile::new_in (tempfile is already a dependency).
2. write_all, then sync_all.
3. Rename on every platform with no pre-delete. On Windows, retry the rename a few times with short backoff on ACCESS_DENIED or SHARING_VIOLATION.
4. Remove the temp on every error path with a drop guard.
5. If the target is a symlink, resolve it (fs::canonicalize) and replace the pointee so the link survives.
6. On unix, optionally fsync the parent directory.

Route the claude_plugin.rs writes through it.

**Acceptance criteria**

- [ ] Unit tests cover: creating a new file, overwriting an existing one, leaving no *.tmp.* file after a forced write failure, and keeping a symlinked target as a symlink while its pointee is updated.
- [ ] The Windows path never calls remove_file on the target. Rename failures are retried, then returned with the original file still intact.
- [ ] sync_all is called on the temp file before the rename.
- [ ] claude_plugin.rs no longer calls fs::write directly on live config files.

_Related:_ live-config-codex-gemini-grok#4

---

<a id="ccs-037"></a>

### CCS-037 — Restrict SQL backup/sync import to expected statements; block ATTACH and triggers

**P2** · Fix (security) · effort **M** · area `security` (Cross-cutting security) · epic E6 (Security hardening) · confidence medium

**Where:** `src-tauri/src/database/backup.rs:166`, `src-tauri/src/database/backup.rs:121`, `src-tauri/src/database/backup.rs:135`, `src-tauri/src/database/backup.rs:406`, `src-tauri/src/services/sync_protocol.rs:266`, `src-tauri/Cargo.toml:76`, `src-tauri/src/database/backup.rs:94-147`, `src-tauri/src/database/backup.rs:166-177`, `src-tauri/src/database/backup.rs:387-406`, `src-tauri/src/database/backup.rs:298-334`

**Problem.** A .sql file that starts with the expected header runs arbitrary SQL on the temp import connection. Such a file could be a shared 'config backup', or a WebDAV/S3 snapshot from a compromised or plain-http remote, since the manifest hash is unkeyed. `ATTACH DATABASE '<path>'` plus CREATE TABLE creates new SQLite-format files containing attacker-chosen rows at any path the user can write. `CREATE TRIGGER`/`CREATE VIEW` objects are copied into cc-switch.db by Backup, fire on later writes (for example, rewriting provider base URLs) and are exported again by every later sync. VACUUM INTO copies only the temporary import DB, so stealing the user's keys would also require attaching the real DB by its absolute path.

**Evidence.**

> backup.rs:166-169 only checks the header:
>   fn validate_cc_switch_sql_export(sql: &str) -> Result<(), AppError> {
>       let trimmed = sql.trim_start();
>       if trimmed.starts_with(CC_SWITCH_SQL_EXPORT_HEADER) {
>           return Ok(());
> Then :120-121 runs the whole file with `temp_conn.execute_batch(sql_content)`, and :135 `Backup::new(&temp_conn, &mut main_conn)` copies the entire temp DB, including any triggers or views, into cc-switch.db. dump_sql exports `type IN ('table','index','trigger','view')` (:406), although the schema defines no triggers or views (only a test in services/proxy.rs creates one). No authorizer, DEFENSIVE flag or limits are set (searching for authorizer, SQLITE_DBCONFIG_DEFENSIVE and set_limit finds nothing), even though the rusqlite 'hooks' feature is enabled (Cargo.toml:76). Sync downloads are only checked against an unkeyed SHA-256 taken from the same remote manifest (sync_protocol.rs:266-305).

**Proposal.** While execute_batch runs, install a rusqlite authorizer on temp_conn that allows only CREATE TABLE/INDEX, INSERT, DELETE, transactions and an allowlist of PRAGMAs. Deny ATTACH/DETACH, VACUUM, CREATE TRIGGER/VIEW and load_extension. After import, check that sqlite_master contains only known tables and indexes before running Backup. Stop exporting triggers and views. Add tests with malicious SQL samples.

Also covers: Restrict SQL imports with a SQLite authorizer and stop exporting triggers and views (sync-backup-deeplink#14)

**Acceptance criteria**

- [ ] Importing SQL that contains ATTACH, VACUUM INTO, CREATE TRIGGER or CREATE VIEW fails and creates no files (tests).
- [ ] Valid exports from the current and previous schema versions still import.
- [ ] After any import or sync apply, the main DB's sqlite_master contains no triggers or views.
- [ ] Importing SQL that contains ATTACH, CREATE TRIGGER or CREATE VIEW fails with a localized error and leaves the DB unchanged (tests).
- [ ] Files produced by export_sql and export_sql_string_for_sync still import (existing tests pass).
- [ ] dump_sql emits only tables and indexes.

_Related:_ security#11, sync-backup-deeplink#14

---

<a id="ccs-038"></a>

### CCS-038 — Enforce a real request-body limit and header-read timeout on the local proxy

**P2** · Fix (reliability) · effort **S** · area `security` (Cross-cutting security) · epic E6 (Security hardening) · confidence high

**Where:** `src-tauri/src/proxy/server.rs:368`, `src-tauri/src/proxy/handlers.rs:169`, `src-tauri/src/proxy/handlers.rs:701`, `src-tauri/src/proxy/handlers.rs:791`, `src-tauri/src/proxy/handlers.rs:906`, `src-tauri/src/proxy/handlers.rs:1732`, `src-tauri/src/proxy/server.rs:194`, `src-tauri/Cargo.toml:53`

**Problem.** A single chunked POST of several GB to /v1/messages, sent by any local process, a browser page, or a LAN host when bound to 0.0.0.0, is read completely into memory. Memory runs out and the app crashes, along with every CLI session routed through it. Connections that never finish sending headers stay open forever (slowloris).

**Evidence.**

> server.rs:367-368:
>   // 提高默认请求体大小限制（避免 413 Payload Too Large）
>   .layer(DefaultBodyLimit::max(200 * 1024 * 1024))
> handlers.rs:169-173 (the same code is at :701, :791, :906 and :1732):
>   let body_bytes = body
>       .collect()
>       .await
>       .map_err(|e| ProxyError::Internal(format!("Failed to read request body: {e}")))?
>       .to_bytes();
> The handlers take axum::extract::Request and read the raw body. DefaultBodyLimit only applies to body extractors (Bytes, Json, String, Form), so in practice there is no limit. server.rs:194-196 builds `hyper::server::conn::http1::Builder::new().preserve_header_case(true)` with no timer and no header_read_timeout. tower-http is a dependency with only the cors feature (Cargo.toml:53) and is not used.

**Proposal.** Add read_body_limited(body, MAX_PROXY_BODY) using http_body_util::Limited, returning a 413 ProxyError, and use it at all five sites. Alternatively use tower_http::limit::RequestBodyLimitLayer with the 'limit' feature. Set .timer(TokioTimer::new()).header_read_timeout(Duration::from_secs(30)) on the http1 builder. Remove the ineffective DefaultBodyLimit layer and the unused cors feature.

**Acceptance criteria**

- [ ] A router test that streams a body larger than the limit gets 413, and memory use stays bounded.
- [ ] All five body-reading sites use the shared limited reader.
- [ ] A connection that sends only partial headers is closed after the header timeout.

_Related:_ security#9

---

<a id="ccs-039"></a>

### CCS-039 — Keep device-local state out of sync (usage scan offsets, proxy flags, current project)

**P2** · Fix (bug) · effort **M** · area `sync-backup-deeplink` (WebDAV/S3 sync, backups, import/export & deep links) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Where:** `src-tauri/src/database/backup.rs:17-34`, `src-tauri/src/database/schema.rs:298-306`, `src-tauri/src/services/usage_stats.rs:352-361`, `src-tauri/src/database/dao/usage_rollup.rs:59-62`, `src-tauri/src/database/dao/usage_rollup.rs:125-147`, `src-tauri/src/database/schema.rs:126-139`, `src-tauri/src/lib.rs:1756-1772`, `src-tauri/src/database/dao/profiles.rs:10-15`, `src-tauri/src/services/profile.rs:337-346`, `src-tauri/src/services/webdav_auto_sync.rs:43-56`, `src-tauri/src/database/backup.rs:19`, `src-tauri/src/database/backup.rs:29`, `src-tauri/src/services/session_usage.rs:368`, `src-tauri/src/database/dao/usage_rollup.rs:177`

**Problem.** 1) Session-usage scan offsets: download replaces session_log_sync with the other device's rows, so the next scan re-reads every local log from offset 0. Rows older than 30 days were already rolled up and deleted, so older sessions (e.g. Codex logs, which are kept indefinitely) are inserted again, and the additive rollup (usage_rollup.rs:125-147) later counts them a second time in usage_daily_rollups. Historic usage and cost are double-counted after each download. 2) Proxy flags: takeover and listen settings now come from the other device. restore_proxy_state_on_startup re-applies takeover from proxy_config.enabled (lib.rs:1770-1772), so this machine's live configs get taken over (or released) without any local action, which is likely unintended. 3) Current project: current_profile_id_<scope> syncs, so device B adopts A's current project "Work" while B's live state is "Personal". B's next apply autosaves B's state into "Work" (profile.rs:337-346) and overwrites it. 4) Triggers: profiles and model_pricing sync but are missing from should_trigger_for_table, so editing a project never schedules an upload.

**Evidence.**

backup.rs:19-25. These are the only tables left out of the sync export (the preserve list at 29-34 is the same minus provider_health):
```
const SYNC_SKIP_TABLES: &[&str] = &[
    "proxy_request_logs",
    "stream_check_logs",
    "provider_health",
    "proxy_live_backup",
    "usage_daily_rollups",
];
```
So these are exported and then replaced on download: session_log_sync (schema.rs:301-306, keyed by absolute local file_path plus line offset), the proxy_config runtime columns (proxy_enabled, listen_address, listen_port, enabled at schema.rs:128-130), and the settings key current_profile_id_<scope> (dao/profiles.rs:10-15). Re-scanned session entries are deduplicated only against proxy_request_logs (usage_stats.rs:357-360), whose old rows rollup_and_prune(30) has already aggregated and deleted (usage_rollup.rs:59-62).

**Proposal.** Define one sync policy table: Synced, LocalOnly or Preserve per table, plus per-column rules for proxy_config and per-key rules for settings. Derive SYNC_SKIP_TABLES, SYNC_PRESERVE_TABLES and should_trigger_for_table from it. Mark session_log_sync LocalOnly+Preserve. During import, preserve proxy_config.enabled, proxy_enabled, listen_address and listen_port, and the settings keys current_profile_id_* (and review global_proxy_url, which is read at startup in lib.rs:1008-1013). Add profiles and model_pricing to the triggers.

Also covers: Keep session_log_sync device-local in WebDAV sync to stop usage re-imports (persistence-analytics#5)

**Acceptance criteria**

- [ ] After a sync download, local session_log_sync rows are unchanged and the next usage scan inserts no rows for logs that were already scanned.
- [ ] Download leaves the proxy_config runtime columns and current_profile_id_* untouched, while proxy tuning columns (timeouts, circuit breaker) still sync.
- [ ] Creating or editing a profile triggers an auto-sync upload, and a unit test asserts that the trigger list and the export/preserve lists come from one policy.
- [ ] The extended sync_import_preserves_local_only_tables test shows local session_log_sync rows surviving import_sql_string_for_sync unchanged.
- [ ] export_sql_string_for_sync output contains no INSERT for session_log_sync.
- [ ] A test that imports a remote snapshot and then re-runs the Claude session importer over an unchanged fixture inserts zero new rows.

_Related:_ sync-backup-deeplink#6, persistence-analytics#5

---

## M3 · Proxy and protocol correctness

<a id="ccs-040"></a>

### CCS-040 — Release HalfOpen circuit-breaker permits when a forwarding attempt is cancelled

**P1** · Fix (bug) · effort **M** · area `proxy-pipeline` (Proxy request pipeline & HTTP clients) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/proxy/forwarder.rs:435-447`, `src-tauri/src/proxy/forwarder.rs:479-496`, `src-tauri/src/proxy/circuit_breaker.rs:315-333`, `src-tauri/src/proxy/circuit_breaker.rs:366-377`, `src-tauri/src/proxy/circuit_breaker.rs:133-138`, `src-tauri/src/proxy/provider_router.rs:117-123`, `src-tauri/src/proxy/error.rs:184-185`, `src-tauri/src/proxy/server.rs:194-197`, `src-tauri/src/proxy/circuit_breaker.rs:133-154`, `src-tauri/src/proxy/circuit_breaker.rs:367-377`, `src-tauri/src/proxy/provider_router.rs:119-123`

**Problem.** Take a failover queue [P1, P2] where P1 is recovering from an outage. Its breaker goes Open -> HalfOpen and the next request takes the only probe permit. The user presses Esc while waiting for the first token, so the future is dropped and half_open_requests stays at 1. From then on every allow check for P1 fails (forwarder.rs:445-447 `continue`). No success or failure is ever recorded, so the breaker can never re-open or close. P1 is silently skipped and all traffic goes to the backup (often pricier) provider until the app restarts or the user manually resets the breaker. Meanwhile the UI shows HalfOpen indefinitely.

**Evidence.**

> forward_with_retry_inner takes a HalfOpen probe permit (forwarder.rs:435-443), then awaits self.forward(...) (479-490). The permit is returned only by hand-written record_result / release_permit_neutral calls in each Ok/Err arm. Nothing returns it when the future is dropped. hyper drops the inline-polled handler future (server.rs:194-197) when the client closes its socket while the handler is pending (Esc in Claude Code, CLI timeout). ErrorCategory::ClientAbort is #[allow(dead_code)] and never produced. provider_router.rs:117-118 says callers must release the permit or the provider cannot probe for a long time. The counter is reset only on the Open->HalfOpen transition, and HalfOpen counts as available (circuit_breaker.rs:138).
>
> circuit_breaker.rs:317-318, 320 and 369-371:
> let max_half_open_requests = 1u32;
> let current = self.half_open_requests.fetch_add(1, Ordering::SeqCst);
> if current < max_half_open_requests {
> if *state != CircuitState::Open {
>     return;
> }

**Proposal.** Return an RAII `ProbePermit` from allow_provider_request that holds Arc<CircuitBreaker> and used_half_open_permit. Consuming methods record_success / record_failure / release_neutral(self) settle it. Drop on an unsettled guard calls release_half_open_permit() synchronously (already a lock-free CAS, circuit_breaker.rs:339-356) and logs a ClientAbort. Replace the used_half_open_permit bool threaded through the 15 sites in forward_with_retry_inner with the guard. As a safety net, record when the probe slot was taken and let allow_request reclaim a slot held past a bound (e.g. max(non_streaming_timeout, 10 min)).

Also covers: Make HalfOpen probe permits cancellation-safe with an RAII guard (proxy-resilience#1)

**Acceptance criteria**

- [ ] Test: forward_with_retry runs against a mock upstream that never responds, with the breaker in HalfOpen. Aborting the request future leaves half_open_requests at 0 and the next request may probe.
- [ ] Dropping an unsettled permit changes neither the health counters nor the DB health row (neutral release), and it logs a ClientAbort-tagged line.
- [ ] forwarder.rs no longer threads a used_half_open_permit bool; every attempt consumes exactly one permit guard.
- [ ] A probe slot held past the reclaim bound is reclaimed by the next allow_request (unit test with paused tokio time).
- [ ] Unit test: take a HalfOpen permit, drop the guard without recording a result, and assert the next allow_request() is allowed with used_half_open_permit=true.
- [ ] Test: run forward_with_retry against a mock upstream that never answers, abort the task mid-forward, then assert the provider can be probed on the next request.
- [ ] forwarder.rs has no direct release_permit_neutral or record_result calls; all outcomes go through the guard.
- [ ] Existing provider_router tests (provider_router.rs:430-522) still pass.

_Related:_ proxy-pipeline#1, proxy-resilience#1

---

<a id="ccs-041"></a>

### CCS-041 — Preserve upstream status semantics and headers when relaying failures to clients

**P1** · Fix (bug) · effort **M** · area `proxy-pipeline` (Proxy request pipeline & HTTP clients) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/proxy/error.rs:42-43`, `src-tauri/src/proxy/error.rs:79-112`, `src-tauri/src/proxy/error.rs:147-149`, `src-tauri/src/proxy/forwarder.rs:2206-2226`, `src-tauri/src/proxy/forwarder.rs:2281-2284`, `src-tauri/src/proxy/forwarder.rs:2306-2309`, `src-tauri/src/proxy/forwarder.rs:2934-2960`, `src-tauri/src/proxy/forwarder.rs:2577`, `src-tauri/src/proxy/error_mapper.rs:59`, `src-tauri/src/proxy/handlers.rs:169-175`, `src-tauri/src/proxy/handlers.rs:1467-1527`

**Problem.** (a) A 429/529 from the last provider reaches Claude Code or Codex without retry-after, retry-after-ms, x-should-retry, anthropic-ratelimit-* or request-id. SDK backoff ignores the server's guidance, and users cannot quote a request id to their provider. (b) A Responses-format upstream that answers HTTP 200 with a failed response (code rate_limit_exceeded or server_error) surfaces as 422. The Anthropic SDK and Codex treat 422 as non-retryable, so the turn aborts instead of backing off. Conversely, a 2xx invalid_request_error (e.g. context too long) is retried on every provider, which burns quota and records a failure against each breaker. (c) A malformed request body returns 500, which SDKs retry repeatedly.

**Evidence.**

> On a non-2xx response the forwarder reads the body and returns UpstreamError{status, body}, discarding every upstream header. IntoResponse (error.rs:79-112) re-emits only the status plus JSON. Semantic failures inside 2xx bodies and streams become TransformError strings. These include Anthropic error envelopes and Responses failed/error events such as rate_limit_exceeded, overloaded and server_error. categorize_proxy_error treats TransformError as Retryable on every provider, and it finally maps to 422. Unreadable or invalid client JSON maps to Internal (500). The unreachable handle_codex_chat_error_response (handlers.rs:1467-1527) copied upstream headers, which shows the intended behaviour.
>
> error.rs:43:  UpstreamError { status: u16, body: Option<String> },
> forwarder.rs:2223:  Err(ProxyError::UpstreamError {
> forwarder.rs:2940-2941:
> return Some(Err(ProxyError::TransformError(format!(
>     "Responses upstream {error_type}: {message}"
> error_mapper.rs:59:  ProxyError::TransformError(_) => 422,
> forwarder.rs:2577:  ProxyError::TransformError(_) => ErrorCategory::Retryable,

**Proposal.** Carry a filtered header allowlist in UpstreamError: retry-after, retry-after-ms, x-should-retry, request-id, x-request-id, anthropic-ratelimit-*, x-ratelimit-*. Copy it in IntoResponse and build_codex_proxy_error_response. Replace TransformError for upstream semantic failures with a structured variant (kind, message, upstream code), mapped by kind: rate_limit -> 429 Retryable; overloaded -> 529/503 Retryable; server_error/api_error -> 502 Retryable; invalid_request/context_length -> 400 NonRetryable; authentication/permission -> 401/403. Return InvalidRequest (400 with a protocol-shaped error body) for unreadable or non-JSON client bodies. Then delete handle_codex_chat_error_response.

**Acceptance criteria**

- [ ] A mock upstream returning 429 with retry-after: 7 and request-id: req_123 produces a client response with status 429 and both headers, on both the Claude and Codex routes.
- [ ] A Responses upstream returning 200 with status failed and code rate_limit_exceeded yields 429 to the client once failover is exhausted. One returning invalid_request_error tries no second provider and yields 400.
- [ ] POST /v1/messages with body `not json` returns 400 with an invalid_request_error body, not 500.
- [ ] No ProxyError path used for upstream semantic failures maps to 422.

_Related:_ proxy-pipeline#3

---

<a id="ccs-042"></a>

### CCS-042 — Apply first-byte, connect and body timeouts consistently on the hyper raw transport

**P1** · Fix (bug) · effort **M** · area `proxy-pipeline` (Proxy request pipeline & HTTP clients) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/proxy/forwarder.rs:2094-2099`, `src-tauri/src/proxy/forwarder.rs:2126-2153`, `src-tauri/src/proxy/forwarder.rs:2156-2171`, `src-tauri/src/proxy/forwarder.rs:2206-2212`, `src-tauri/src/proxy/forwarder.rs:2243-2257`, `src-tauri/src/proxy/hyper_client.rs:273-278`, `src-tauri/src/proxy/hyper_client.rs:293-307`, `src-tauri/src/proxy/hyper_client.rs:395-404`, `src-tauri/src/proxy/hyper_client.rs:161-168`, `src-tauri/src/proxy/http_client.rs:219`

**Problem.** Assume failover is on with default settings (first byte 60s, non-streaming 600s). A Claude Code streaming request goes to an Anthropic-format relay that accepts the connection but stalls before sending headers. It waits up to 600s before failing over, or about 1200s if the raw attempt fails late and the fallback starts. The same stall on a reqwest-routed provider fails over after 60s. Non-streaming requests can take up to 2x non_streaming_timeout. A 5xx whose body trickles or never ends blocks the retry loop indefinitely, and a very large error page is buffered whole in memory.

**Evidence.**

> On the reqwest branch, streaming_first_byte_timeout bounds a streaming request's wait for the response head (forwarder.rs:2137-2150), and there is a 30s connect timeout (http_client.rs:219). The hyper raw branch carries every native Anthropic-format Claude request. It passes the non-streaming `timeout` (non_streaming_timeout, or 600s when 0) for streaming requests too, and dials TCP with no connect timeout. Its fallback client gets a fresh full timeout (hyper_client.rs:304). Non-streaming requests then get another full non_streaming_timeout for the body (forwarder.rs:2249-2250). Error bodies are read with no timeout or size cap (ProxyResponse::bytes, hyper_client.rs:161-168).
>
> forwarder.rs:2095-2096:
> let timeout = if self.non_streaming_timeout.is_zero() {
>     std::time::Duration::from_secs(600) // 默认 600 秒
> forwarder.rs:2168:  timeout,
> hyper_client.rs:400-401:
> tokio::net::TcpStream::connect((host, port))
>     .await
> forwarder.rs:2212:  let raw = response.bytes().await?;

**Proposal.** Compute one set of per-attempt deadlines and pass it to both transports: connect; response head (the first-byte timeout for streaming, the overall deadline for non-streaming); and body (the remainder of the overall deadline). In hyper_client, wrap the proxy/TCP connect and the TLS handshake in a 30s connect timeout to match reqwest. Apply the head deadline to send_raw_request, and give any fallback only the remaining time via tokio::time::timeout_at. In the forwarder, read error bodies through a bounded reader (e.g. 64 KiB cap, 10s), and derive the non-streaming body budget from the same overall deadline.

**Acceptance criteria**

- [ ] Mock upstream that accepts TCP but never sends headers: a streaming request on the raw path with streaming_first_byte_timeout=2s fails over to the next provider in about 2s.
- [ ] Dialling a blackholed address on the raw path fails within the connect timeout, not the request timeout.
- [ ] A non-streaming request whose head arrives at 0.9T and whose body never completes fails at about T, not 2T.
- [ ] A 500 response with a never-ending body fails over within the error-body timeout. Bodies larger than the cap are truncated rather than buffered.

_Related:_ proxy-pipeline#4

---

<a id="ccs-043"></a>

### CCS-043 — Honor system proxy settings on the hyper raw transport like the reqwest client does

**P1** · Fix (bug) · effort **M** · area `proxy-pipeline` (Proxy request pipeline & HTTP clients) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/proxy/http_client.rs:202-207`, `src-tauri/src/proxy/http_client.rs:248-258`, `src-tauri/src/proxy/forwarder.rs:2101-2108`, `src-tauri/src/proxy/forwarder.rs:2118`, `src-tauri/src/proxy/forwarder.rs:3141-3156`, `src-tauri/src/proxy/hyper_client.rs:280-307`, `src-tauri/src/proxy/hyper_client.rs:395-404`

**Problem.** Consider a user who reaches api.anthropic.com or an overseas relay through Clash/V2Ray in system-proxy mode (or HTTPS_PROXY) and has not also entered the proxy in CC Switch's global proxy field. Their Codex, OpenAI-format and Gemini providers work. Every native Anthropic-format Claude provider fails with a connect timeout, a TLS reset or Anthropic's unsupported-region 403, and failover marks those providers unhealthy. The behaviour depends on each provider's API format, which makes it very hard to diagnose.

**Evidence.**

> With no explicit global proxy configured, the reqwest client follows the system proxy. That covers environment variables plus macOS/Windows system settings, via reqwest's default system-proxy feature (Cargo.lock shows hyper-util 0.1.20 built with system-configuration and windows-registry). The raw transport only receives the explicit URL from get_current_proxy_url(). With only a system proxy set, it dials the upstream directly. If that fails, it falls back to a hyper-util client that has no proxy support either. The raw transport handles all Claude-adapter traffic with anthropic api_format except Copilot and Codex OAuth (forwarder.rs:3141-3156).
>
> http_client.rs:249:  // 未设置全局代理时，让 reqwest 自动检测系统代理（环境变量）
> forwarder.rs:2102:  let upstream_proxy_url: Option<String> = super::http_client::get_current_proxy_url();
> hyper_client.rs:293:  // Fallback: hyper-util Client (title-case headers, no proxy support)
> hyper_client.rs:399-400:
> ProxyStream::Tcp(
>     tokio::net::TcpStream::connect((host, port))

**Proposal.** Resolve the upstream proxy per target in one helper used by both transports. Use the explicit URL if one is configured. Otherwise use a hyper_util::client::proxy::matcher::Matcher built once from the system settings, respecting NO_PROXY and the existing guard against CC Switch's own port. Send http/https proxies through connect_via_proxy, and route SOCKS through reqwest as is already done for explicit SOCKS. Never fall back to a direct connection when a proxy matched. Log the decision at debug level.

**Acceptance criteria**

- [ ] With HTTPS_PROXY pointing at a mock CONNECT proxy and no explicit global proxy, a native Anthropic request on the raw path issues CONNECT to the mock proxy.
- [ ] With NO_PROXY covering the upstream host, the raw path connects directly.
- [ ] A system proxy that points at CC Switch's own listen port is ignored on both transports.
- [ ] When a system proxy matched and the raw attempt fails, no direct-connection fallback is attempted.

_Related:_ proxy-pipeline#5

---

<a id="ccs-044"></a>

### CCS-044 — Fix cost backfill over-billing cached input tokens for Grok Build rows

**P1** · Fix (bug) · effort **S** · area `persistence-analytics` (SQLite schema, DAOs & usage analytics) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Where:** `src-tauri/src/services/usage_stats.rs:1820`, `src-tauri/src/proxy/usage/calculator.rs:62`, `src-tauri/src/proxy/usage/logger.rs:74`, `src-tauri/src/services/sql_helpers.rs:19`, `src-tauri/src/commands/usage.rs:243`

**Problem.** A Grok Build request is logged at $0 because its model had no price when it ran (input_tokens=1000 with TOTAL semantics, cache_read_tokens=600). Any backfill then reprices it: saving a price (commands/usage.rs:243), the startup backfill (lib.rs:1107), the pre-prune backfill (usage_rollup.rs:84), or just opening the request log list (usage_stats.rs:1553). With input 10 and cache-read 1 USD per 1M tokens, the backfill stores 0.0106 instead of the 0.0046 the live calculator produces (see calculator test grokbuild_does_not_double_bill_cached_input), so cached tokens are billed twice. The UPDATE is written to proxy_request_logs and later folded into usage_daily_rollups, so the inflated cost is permanent. Meanwhile the dashboard shows 400 fresh input tokens for the same row.

**Evidence.**

> src-tauri/src/services/usage_stats.rs:1820 (maybe_backfill_log_costs; used by every backfill and by get_request_logs/get_request_detail)
>     let cache_inclusive_app = matches!(log.app_type.as_str(), "codex" | "gemini");
> src-tauri/src/proxy/usage/calculator.rs:62 (live pricing)
>     let input_includes_cache_read = matches!(app_type, "codex" | "gemini" | "grokbuild");
> src-tauri/src/proxy/usage/logger.rs:74-76 (grokbuild rows are stored with TOTAL input semantics)
>     let input_token_semantics =
>         if matches!(log.app_type.as_str(), "codex" | "gemini" | "grokbuild") {
>             INPUT_TOKEN_SEMANTICS_TOTAL
> src-tauri/src/services/sql_helpers.rs:19
>     const CACHE_INCLUSIVE_APP_TYPES: &[&str] = &["codex", "gemini", "grokbuild"];
> git: 1c0ee0c (Grok Build support) changed calculator.rs, logger.rs and sql_helpers.rs but not usage_stats.rs; line 1820 comes from f991726.

**Proposal.** Replace the hard-coded list at usage_stats.rs:1820 with one shared predicate, e.g. pub(crate) fn input_includes_cache(app_type) in sql_helpers.rs backed by CACHE_INCLUSIVE_APP_TYPES, and use it in calculator.rs:62 and logger.rs:74 too. Better still, make maybe_backfill_log_costs call CostCalculator::calculate_with_cache_semantics with the row's input_token_semantics, so live pricing and backfill share one implementation. Optional repair for rows already inflated: the buggy path's rows are grokbuild rows with input_token_semantics=1, cache_read_tokens>0, and input_cost_usd equal to input_tokens x the current input price.

**Acceptance criteria**

- [ ] A unit test backfills a zero-cost grokbuild row (input 1000, cache_read 600, semantics TOTAL) with pricing 10/0/1/0 and asserts total_cost_usd == "0.004600".
- [ ] A table-driven test asserts that backfill and CostCalculator produce identical cost breakdowns for claude, codex, gemini and grokbuild across input_token_semantics 0, 1 and 2.
- [ ] rg finds no cache-inclusive app-type list literal outside the shared helper.

_Related:_ persistence-analytics#1

---

<a id="ccs-045"></a>

### CCS-045 — Normalize model IDs on save so custom prices with uppercase letters are matched

**P1** · Fix (bug) · effort **S** · area `persistence-analytics` (SQLite schema, DAOs & usage analytics) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Where:** `src-tauri/src/commands/usage.rs:185`, `src-tauri/src/services/usage_stats.rs:2104`, `src-tauri/src/services/usage_stats.rs:2017`, `src-tauri/src/services/usage_stats.rs:2036`, `src-tauri/src/database/schema.rs:237`, `src/components/usage/PricingEditModal.tsx:67`

**Problem.** A user adds a price for a model outside the 174 seeds, spelled the way the provider spells it, e.g. "GLM-4.5-Air" or "Kimi-K2-Instruct". The row is stored as typed. Lookups lowercase the request model to "glm-4.5-air" and run WHERE model_id = ?1, which never matches. The prefix fallback ("glm-4.5-air-%") cannot match an ID of the same length either. Every request stays at $0. The post-save backfill (backfill_missing_usage_costs_for_model) finds the rows through lowercased candidates but no price for them, so it updates nothing, while the pricing table shows the price as configured. Only the models.dev import path lowercases IDs (ModelsDevPickerDialog.tsx normalizeModelIdForPricing).

**Evidence.**

> src-tauri/src/commands/usage.rs:185 (save path only trims)
>     let model_id = model_id.trim().to_string();
> src/components/usage/PricingEditModal.tsx:67 (manual entry sends the ID as typed)
>         modelId: isNew ? formData.modelId : model.modelId,
> src-tauri/src/services/usage_stats.rs:2103-2104 (every lookup candidate is lowercased)
>         .replace('@', "-")
>         .to_ascii_lowercase();
> src-tauri/src/services/usage_stats.rs:2016-2017 (exact match against the BINARY-collated PK `model_id TEXT PRIMARY KEY`, schema.rs:237)
>          FROM model_pricing
>          WHERE model_id = ?1
> src-tauri/src/services/usage_stats.rs:2036 (prefix fallback requires an extra '-' segment)
>     let pattern = format!("{model_id}-%");

**Proposal.** Add a single normalize_pricing_model_id (reusing clean_model_id_for_pricing) and apply it in update_model_pricing and delete_model_pricing before writing or deleting; reject IDs that normalize to empty. Add a v16 migration that rewrites existing model_pricing.model_id values to the normalized form, keeping the user-edited row when two collide, then run the zero-cost backfill. Drop the TypeScript copy of the normalization or have it call the backend. Optionally declare the rebuilt column COLLATE NOCASE as an extra safeguard.

**Acceptance criteria**

- [ ] update_model_pricing("GLM-4.5-Air", ...) stores model_id "glm-4.5-air", and an existing zero-cost log with model "GLM-4.5-Air" gets a non-zero cost from the post-save backfill.
- [ ] After the v16 migration, SELECT COUNT(*) FROM model_pricing WHERE model_id <> lower(model_id) returns 0, and a fixture with a mixed-case row plus a colliding lowercase row keeps exactly one row with the user-entered prices.
- [ ] find_model_pricing_row resolves "Kimi-K2-Instruct", "kimi-k2-instruct" and "provider/Kimi-K2-Instruct" to the same row.

_Related:_ persistence-analytics#2

---

<a id="ccs-046"></a>

### CCS-046 — Stop failing Codex chat streams on `error: null` chunks; port aggregator chunk hardening

**P1** · Fix (bug) · effort **M** · area `transforms-codex-chat` (Codex (Responses) <-> Chat Completions bridge) · epic E5 (Protocol transforms) · confidence high

**Where:** `src-tauri/src/proxy/providers/streaming_codex_chat.rs:777`, `src-tauri/src/proxy/providers/streaming_codex_chat.rs:824-844`, `src-tauri/src/proxy/providers/streaming_codex_chat.rs:144`, `src-tauri/src/proxy/providers/streaming_codex_chat.rs:336`, `src-tauri/src/proxy/handlers.rs:2076-2085`, `src-tauri/src/proxy/handlers.rs:2128-2190`, `src-tauri/src/proxy/handlers.rs:2293-2304`

**Problem.** Some gateways attach `"error": null` (or `{}`) to every chunk; the codebase documents this shape in its own C12 comment. With such a gateway, 100% of Codex chat-bridge turns fail at the first chunk with a response.failed whose message is "null". Codex retries and then gives up.

Other shapes also fail silently:
- Fake-streaming relays that send choices[].message produce an empty response.completed.
- delta.refusal text is dropped, so the turn looks like an empty success.
- A legacy delta.function_call produces no tool call.
- Parallel tool_calls without an index merge into one call whose arguments are concatenated, invalid JSON.

Mid-stream errors also lose error.code. As a result, Codex's handling based on the code (context_length_exceeded, rate-limit retry-after, insufficient_quota) never triggers.

**Evidence.**

> Codex always sends stream:true, so its traffic goes through the live converter. The hardened aggregator chat_sse_to_response_value is called only at handlers.rs:539 and 1112, both non-stream.
> streaming_codex_chat.rs:777
>     if event_name.as_deref() == Some("error") || chunk.get("error").is_some() {
> streaming_codex_chat.rs:836-839 (`"error": null` gives message "null"; code is used only when type is missing, and numeric codes are dropped)
>         .unwrap_or_else(|| error.to_string());
>     let error_type = error
>         .get("type")
>         .or_else(|| error.get("code"))
> handlers.rs:2077-2081 (the aggregator already has this fix)
>             // 可报告消息时判失败。空对象 / 空消息 / null / false 等占位形状（部分
>             // OpenAI 兼容网关每 chunk 都带）不能据此误杀成功流（C12）。
>             if let Some(message) = chunk
>                 .get("error")
>                 .filter(|e| !e.is_null())
> streaming_codex_chat.rs:144 reads only `choice.get("delta")`. The aggregator also handles message payloads (C3, handlers.rs:2128-2145), refusal (C15, 2165-2168) and legacy function_call (C17, 2180-2190).
> streaming_codex_chat.rs:336 uses `tool_call.get("index").and_then(|v| v.as_u64()).unwrap_or(0)`. The aggregator falls back to the array position instead (handlers.rs:2293-2304: 缺 index 时退到所在数组中的位置...按 0 会互相覆盖).

**Proposal.** Port the aggregator's per-chunk logic to the converter, or better, share it through the normalizer in the refactor ticket:
- Ignore null, empty and false error placeholders, using error_event_message.
- Choose the payload: a non-empty delta first, otherwise the message snapshot, otherwise the delta.
- Treat refusal as content.
- Map a legacy function_call to a synthetic tool_call at index 0.
- Fall back to the array position when index is missing.

Build the response.failed error object with chat_error_to_response_error. That keeps type, code (string or numeric, including base_resp.status_code) and param.

**Acceptance criteria**

- [ ] A stream whose chunks all carry `"error": null` (and also `{}`, `false`, `{"message":""}`) converts to response.completed with the streamed text.
- [ ] A single-frame fake stream using choices[0].message with content and tool_calls yields the message item and the function_call items. delta.refusal text appears as output_text. A legacy delta.function_call becomes a function_call item.
- [ ] Two tool_calls without index in one delta produce two function_call items with intact arguments.
- [ ] A mid-stream `{"error":{"message":"m","type":"invalid_request_error","code":"context_length_exceeded"}}` yields response.failed carrying that code and type.

_Related:_ transforms-codex-chat#1

---

<a id="ccs-047"></a>

### CCS-047 — Handle JSON bodies and an unterminated final SSE frame on the Codex chat stream path

**P1** · Fix (bug) · effort **M** · area `transforms-codex-chat` (Codex (Responses) <-> Chat Completions bridge) · epic E5 (Protocol transforms) · confidence high

**Where:** `src-tauri/src/proxy/handlers.rs:1004`, `src-tauri/src/proxy/handlers.rs:1235-1237`, `src-tauri/src/proxy/providers/streaming_codex_chat.rs:739-821`, `src-tauri/src/proxy/providers/streaming_codex_anthropic.rs:686-740`, `src-tauri/src/proxy/handlers.rs:2199-2204`, `src-tauri/src/proxy/handlers.rs:1033`

**Problem.** Codex always sends stream:true, so every 2xx response goes through the SSE converter.

(a) A 200 response with a JSON body contains no SSE frame. This happens with a gateway that ignores stream:true, or with a 2xx error envelope such as MiniMax base_resp (which chat_error_to_response_error already understands). The client then gets response.failed with 'stream ended before sending finish_reason' and type stream_truncated. Either a valid answer is thrown away, or the real error (bad key, no balance) is hidden. Codex then retries a request that cannot succeed.

(b) When the last frame (finish_reason plus usage, or [DONE]) has no trailing blank line, that frame is lost. The turn is reported as incomplete with reason max_output_tokens, and usage is not recorded because zero usage is skipped (handlers.rs:1033).

**Evidence.**

> handlers.rs:1004 (Chat branch)
>     if is_stream || response.is_sse() {
> handlers.rs:1236-1237 (Anthropic branch)
>     // envelopes and gateways that ignore stream:true can be converted faithfully.
>     if response.is_sse() || (is_stream && !response.is_json()) {
> streaming_codex_chat.rs parses only frames that end in a blank line (744 `while let Some(block) = take_sse_block(&mut buffer) {`). It skips non-JSON data (774 `Err(_) => continue,`) and never processes what is left in the buffer. EOF without finish_reason ends here (815-817):
>                 yield Ok(state.failed_event(
>                     "Upstream Chat Completions stream ended before sending finish_reason".to_string(),
>                     Some("stream_truncated".to_string()),
> streaming_codex_anthropic.rs:719-721 (the sibling handles it)
>         // Process a final event even when the upstream omitted the trailing blank
>         // line. This is common with buffering reverse proxies and must not discard
>         // the last delta or terminal message_stop.

**Proposal.** Follow the Anthropic converter:
- Hold a candidate JSON document in the buffer until EOF.
- At EOF, convert a chat.completion body into a full Responses event sequence with chat_completion_to_response_with_context. Convert an error envelope (error or base_resp) into response.failed with chat_error_to_response_error.
- Parse whatever is left in the buffer as a final, non-strict frame before applying the end-of-stream policy.
- If only non-JSON data arrived, use it as the failure message.

Also make the handler check match the Anthropic branch (`is_sse() || (is_stream && !is_json())`). Send explicit JSON 2xx bodies through the non-stream converter and re-emit the result as SSE.

**Acceptance criteria**

- [ ] A 200 application/json chat.completion answering a stream:true request yields response.created through response.completed, with content and usage.
- [ ] A 200 `{"base_resp":{"status_code":1004,"status_msg":"..."}}` yields response.failed carrying status_msg and code 1004, not stream_truncated.
- [ ] An SSE body whose final `data: {..."finish_reason":"stop",..."usage":{...}}` frame has no trailing blank line yields status completed, and usage is recorded.
- [ ] Pretty-printed JSON bodies that contain blank lines are not split into SSE blocks.

_Related:_ transforms-codex-chat#2

---

<a id="ccs-048"></a>

### CCS-048 — Convert structured function_call_output content instead of JSON-stringifying it

**P1** · Fix (bug) · effort **M** · area `transforms-codex-chat` (Codex (Responses) <-> Chat Completions bridge) · epic E5 (Protocol transforms) · confidence medium

**Where:** `src-tauri/src/proxy/providers/transform_codex_chat.rs:627-660`, `src-tauri/src/proxy/providers/transform_codex_anthropic.rs:721-760`, `src-tauri/src/proxy/media_sanitizer.rs:209-220`, `src-tauri/src/proxy/providers/transform_codex_chat.rs:2852`

**Problem.** Some tool results carry content items, for example MCP tools that return screenshots. The Anthropic bridge's dedicated handling shows that Codex sends such arrays. The Chat request then receives the literal JSON as tool text, including the full data:image/...;base64 payload.

A 200 KB screenshot becomes about 270 KB of base64 text, or tens of thousands of tokens. The model cannot see the image and cost spikes. Because the message is replayed on every later turn, the session can exceed the context window and fail permanently. The media sanitizer fallback does not catch this case.

Results of custom_tool_call_output (apply_patch) reach the model wrapped in a JSON envelope instead of as plain output text.

**Evidence.**

> transform_codex_chat.rs:635-639 (function_call_output)
>             let output = match item.get("output") {
>                 Some(Value::String(s)) => canonicalize_json_string_if_parseable(s),
>                 Some(v) => canonical_json_string(v),
>                 None => String::new(),
>             };
> transform_codex_chat.rs:654 (custom_tool_call_output and tool_search_output serialize the whole item, including type and call_id)
>             let output = canonical_json_string(item);
> The Anthropic bridge converts the same arrays part by part (transform_codex_anthropic.rs:727-749: input_text and output_text become text blocks, input_image becomes an image block).
> media_sanitizer.rs:212-218 rewrites only items whose type is input_image and `content` arrays. It never looks at function_call_output.output.

**Proposal.** Add tool_output_to_chat_content(item):
- A string is used as-is.
- For an array, join the input_text and output_text parts in order.
- For input_image and input_file, pick one of two options. For a vision-capable provider, add a follow-up user message with image_url parts after the tool-message group. Otherwise insert a short marker such as `[image omitted: image/png, 182 KB]`.

For custom_tool_call_output, use the item's `output`. Keep the whole-item JSON only for tool_search_output.

Extend media_sanitizer to visit function_call_output.output arrays.

**Acceptance criteria**

- [ ] A function_call_output containing [input_text 'ok', input_image data URL] puts no base64 inside any role:tool content and keeps 'ok'.
- [ ] A custom_tool_call_output with output 'Success' yields tool content 'Success'.
- [ ] media_sanitizer replaces images nested in function_call_output.output.
- [ ] Existing tests for string outputs, including the canonicalized JSON string case, are unchanged.

_Related:_ transforms-codex-chat#4

---

<a id="ccs-049"></a>

### CCS-049 — Stop Gemini shadow replay from overwriting client assistant turns by position or name

**P1** · Fix (bug) · effort **M** · area `transforms-anthropic-gemini-copilot` (Protocol adapters: Anthropic/OpenAI-chat, Gemini, Copilot) · epic E5 (Protocol transforms) · confidence high

**Where:** `src-tauri/src/proxy/providers/transform_gemini.rs:371-375`, `src-tauri/src/proxy/providers/transform_gemini.rs:423-443`, `src-tauri/src/proxy/providers/transform_gemini.rs:510-518`, `src-tauri/src/proxy/providers/streaming_gemini.rs:485-491`, `src-tauri/src/proxy/providers/transform_gemini.rs:258-273`, `src-tauri/src/proxy/providers/gemini_shadow.rs:116-120`, `src-tauri/src/proxy/session.rs:269-276`

**Problem.** In a Gemini-native Claude Code session, main reply A1 is recorded, then a title/warmup or sub-agent reply T is recorded under the same session. On the next main request (one assistant message) the replay window is [T], so A1 is sent to Gemini as T's text. A tool turn whose shadow has aged out of the window is replaced by a sub-agent turn that called a same-named tool, with different args, ids and signatures. Gemini therefore receives a fabricated history: wrong context, functionCall/functionResponse count mismatches (400), or invalid signatures. Sessions longer than 64 turns misalign the same way.

**Evidence.**

Every Gemini reply is recorded per (provider, session), text-only side requests included (streaming_gemini.rs:485-491 `if !shadow_parts.is_empty() { store.record_assistant_turn(`; non-stream at transform_gemini.rs:258-273). The session key is the x-claude-code-session-id header (session.rs:269-276), which Claude Code also sends on its side requests (warmup/title/compact). copilot_optimizer.rs:121-129 and 334-360 show these, and sub-agent requests, go through the same proxy. Replay keeps only the last N shadow turns (transform_gemini.rs:371-375) and picks one by id, then tool name, then position (`let shadow_index = tool_use_match_index.or(positional_shadow_index);` at :434). It then replaces the client's content without checking that the content matches:
```
if let Some(index) = shadow_index {
    used_shadow_indices.insert(index);
    let shadow_turn = &effective_shadow_turns[index];
    merge_tool_names_from_shadow(shadow_turn, &mut tool_name_by_id);
    merge_thought_signatures_from_shadow(shadow_turn, &mut thought_signature_by_id);
    if let Some(parts) = shadow_parts(&shadow_turn.assistant_content) {
        parts
```
(transform_gemini.rs:436-442). When the ids are not found, the fallback accepts any turn that called a tool with the same name (`tool_use_names.contains(tool_call.name.as_str())`, :514). Tests (transform_gemini.rs:1546-1846) cover client truncation, id drift and id-less messages, but not unrelated extra turns in the same session.

**Proposal.** Match replayed turns by content instead of position:
1. At record time, store a fingerprint per turn: tool_use ids for tool turns, and a hash of the Anthropic-visible text for text turns.
2. Substitute shadow parts only on an exact match: all tool_use ids match, or the text fingerprint matches.
3. Remove the positional fallback.
4. Keep name matching only for messages with no ids, and only when the args are equal.
5. With no match, convert the client content and attach signatures by id.
6. Search the whole session for id matches, not just the last N turns.
7. Consider not recording tool-less side requests.

**Acceptance criteria**

- [ ] Given shadow turns [A1, T] and a request whose only assistant message is A1, the Gemini contents for that message equal A1's converted client content and contain none of T's text.
- [ ] An assistant tool_use whose id is not in the shadow store is converted from client content, even when another shadow turn called a tool with the same name.
- [ ] Exact id matches still replay the recorded parts with a part-level thoughtSignature, and the existing shadow_replay_* tests pass.
- [ ] In a 70-turn session with interleaved sub-agent turns, every assistant message is converted either from its exactly matching shadow turn or from client content.

_Related:_ transforms-anthropic-gemini-copilot#1

---

<a id="ccs-050"></a>

### CCS-050 — Fix tool_result, image and document conversion in the Anthropic→Chat transform

**P1** · Fix (bug) · effort **M** · area `transforms-anthropic-gemini-copilot` (Protocol adapters: Anthropic/OpenAI-chat, Gemini, Copilot) · epic E5 (Protocol transforms) · confidence high

**Where:** `src-tauri/src/proxy/providers/transform.rs:412-428`, `src-tauri/src/proxy/providers/transform.rs:386-396`, `src-tauri/src/proxy/providers/transform.rs:446`, `src-tauri/src/proxy/providers/transform.rs:1112`, `src-tauri/src/proxy/providers/transform_responses.rs:20-44`, `src-tauri/src/proxy/providers/transform_responses.rs:78-130`

**Problem.** When Claude Code reads a screenshot, the tool_result is [{type:image, source:{type:base64,...}}]. On any openai_chat provider (OpenRouter, DeepSeek, Kimi, Copilot non-OpenAI models) that base64 is JSON-escaped into the tool text and adds hundreds of thousands of tokens. The request then fails with context-length 400s, and because the result stays in history, every later request fails too. Other effects:
- MCP array results arrive as escaped JSON instead of text.
- Failed tools look successful because is_error is dropped.
- URL images become `data:image/png;base64,` and are rejected.
- PDF/document blocks are silently dropped.

**Evidence.**

Non-string tool_result content is JSON-serialized into the tool message:
```
let content_val = block.get("content");
let content_str = match content_val {
    Some(Value::String(s)) => s.clone(),
    Some(v) => canonical_json_string(v),
    None => String::new(),
};
```
(transform.rs:418-423). Images ignore source.type and always become a base64 data URI, `"image_url": {"url": format!("data:{};base64,{}", media_type, data)}`, with `data` defaulting to "" (transform.rs:392-395). Nothing in transform.rs reads `is_error` or handles `document` blocks; they fall into `_ => {}` (:446). The only tool_result test uses a plain string (:1112). The Responses converter already handles all of these, using TOOL_RESULT_ERROR_MARKER plus url/base64 images and documents (transform_responses.rs:20-44, 78-130).

**Proposal.** Add a tool_result-to-chat helper:
- Join text parts with newlines.
- Prefix an error marker when is_error is true.
- OpenAI tool messages cannot carry images, so send image parts in a synthetic user message right after the tool messages, or use a text placeholder.
- Reuse the image/document builders from transform_responses.rs: url sources map to image_url.url, and documents become text/file parts or an explicit placeholder instead of being dropped.

**Acceptance criteria**

- [ ] tool_result content [{type:text,text:"a\nb"}] produces tool message content "a\nb" with no JSON escaping.
- [ ] A tool_result containing a base64 image puts no base64 data in any text field; the image is sent as an image_url part in the following user message.
- [ ] is_error: true produces a tool message whose content starts with an explicit error marker.
- [ ] An image block with source {type:"url", url:"https://x/y.png"} produces image_url.url == "https://x/y.png", and document blocks produce non-empty output.

_Related:_ transforms-anthropic-gemini-copilot#2

---

<a id="ccs-051"></a>

### CCS-051 — Report mid-stream errors and unfinished streams in the OpenAI→Anthropic SSE converter

**P1** · Fix (bug) · effort **M** · area `transforms-anthropic-gemini-copilot` (Protocol adapters: Anthropic/OpenAI-chat, Gemini, Copilot) · epic E5 (Protocol transforms) · confidence high

**Where:** `src-tauri/src/proxy/providers/streaming.rs:186-206`, `src-tauri/src/proxy/providers/streaming.rs:209`, `src-tauri/src/proxy/providers/streaming.rs:701-711`, `src-tauri/src/proxy/providers/streaming.rs:629-643`, `src-tauri/src/proxy/handlers.rs:2065-2085`

**Problem.** OpenRouter reports a mid-stream failure as `data: {"error":{...},"choices":[{"delta":{"content":""},"finish_reason":"error"}]}`. Claude Code receives this as stop_reason end_turn plus message_stop, so it accepts a truncated answer or half-finished tool plan as complete, and the request is logged as successful. Gateways that send `event: error` frames produce an empty message that looks successful. If [DONE] arrives after zero parsed chunks, the client gets a bare message_stop with no message_start.

**Evidence.**

The converter reads only `data:` fields, so the SSE event name is discarded (streaming.rs:186-187). Unknown finish reasons are mapped to success:
```
other => {
    log::warn!("[Claude/OpenRouter] Unknown finish_reason in streaming: {other}");
    "end_turn"
}
```
(streaming.rs:708-711). The `[DONE]` branch (188-206) flushes the pending message_delta only if a finish was seen, then always yields message_stop. It does not close open blocks or check has_sent_message_start. The only error path is a transport Err (:629-643); no chunk-level `error` object is inspected anywhere in the file. The non-streaming aggregator has already fixed both cases: handlers.rs:2065-2067 (`event: error`, comment ending "配额/限流错误伪装成成功（C18）") and :2079-2085 (`{"error":...}` data chunks, C12).

**Proposal.** Track the current SSE event name. Treat these as failures:
- an `event: error` frame;
- a non-empty top-level `error` object (same placeholder rules as handlers.rs error_event_message);
- finish_reason "error".
On failure, emit one Anthropic `error` event (overloaded_error, rate_limit_error or api_error by code) and stop. A [DONE] with no finish_reason follows the same rule as end-of-stream without a finish. Emit message_stop only after message_start, and only once every open block is closed.

**Acceptance criteria**

- [ ] A chunk with a non-empty `error` object or finish_reason "error" produces an Anthropic `error` event and no message_delta or message_stop.
- [ ] An `event: error` frame produces an Anthropic `error` event carrying the upstream message.
- [ ] [DONE] without any finish_reason produces no success terminal events, matching test_stream_end_without_finish_reason_does_not_emit_success_terminal_events.
- [ ] No converted stream contains message_stop without an earlier message_start, and every content_block_start is closed before message_delta.

_Related:_ transforms-anthropic-gemini-copilot#3

---

<a id="ccs-052"></a>

### CCS-052 — Stop stripping underscore-prefixed keys inside tool-call arguments and schema values

**P2** · Fix (bug) · effort **S** · area `proxy-pipeline` (Proxy request pipeline & HTTP clients) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/proxy/body_filter.rs:74-125`, `src-tauri/src/proxy/forwarder.rs:1525-1536`, `src-tauri/src/proxy/forwarder.rs:3358-3360`

**Problem.** Take an MCP tool call such as MongoDB find with {"filter":{"_id":"6650..."}}, Elasticsearch {"_source":[...]} or Sanity {"_type":"post"}. It runs correctly on the client. But every later turn sends that call upstream in the history as {"filter":{}}. The model then reasons about a different call than it made (e.g. believes it queried all documents) and may misread or repeat results. Gemini functionResponse objects are altered the same way.

**Evidence.**

> Every outbound body passes through prepare_upstream_request_body. It calls filter_private_params_with_whitelist with an empty whitelist, which removes every key starting with '_' at any depth. Only direct children of properties/patternProperties/definitions/$defs are exempt (body_filter.rs:120-125). User data therefore loses keys, e.g. Anthropic tool_use.input, Gemini functionCall.args / functionResponse.response, and JSON-Schema default/const/examples objects.
>
> body_filter.rs:87-92:
> if key.starts_with('_')
>     && !whitelist.contains(key.as_str())
>     && !is_schema_name_map
> {
>     removed_keys.push(key);
>     None
> forwarder.rs:3359:  canonicalize_value(filter_private_params_with_whitelist(request_body, &[]))

**Proposal.** Make the filter path-aware. Either strip private keys only at protocol envelope positions (top level, message level and content-block level), or add a no-recurse set of payload containers next to matches_schema_name_map. That set covers input, args, response, arguments when it is an object, tool_result content, metadata values, and the schema keywords default/const/examples/enum. Add regression tests for Anthropic tool_use, Gemini functionCall/functionResponse and schema defaults.

**Acceptance criteria**

- [ ] A Claude request whose tool_use input is {"filter":{"_id":"x"}} is forwarded with _id intact.
- [ ] Gemini functionCall.args {"_type":"post"} and functionResponse.response {"_id":1} are forwarded unchanged.
- [ ] Existing tests still pass: top-level _internal_id and message-level _token are removed.

_Related:_ proxy-pipeline#6

---

<a id="ccs-053"></a>

### CCS-053 — Handle response.incomplete, error and data-only events in the Responses SSE aggregator

**P2** · Fix (bug) · effort **S** · area `proxy-pipeline` (Proxy request pipeline & HTTP clients) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/proxy/handlers.rs:1814-1903`, `src-tauri/src/proxy/handlers.rs:391-402`, `src-tauri/src/proxy/handlers.rs:523-547`, `src-tauri/src/proxy/forwarder.rs:2916-2920`, `src-tauri/src/proxy/providers/streaming_responses.rs:1152`

**Problem.** Take a stream:false Claude request routed to a Responses gateway that answers with SSE ending in response.incomplete (max_output_tokens or content_filter). It returns 422 'No response.completed event in upstream SSE' instead of a truncated message with stop_reason max_tokens, even though the tokens were billed. A gateway that emits only data: lines carrying type=response.completed also yields 422. An `event: error` frame (e.g. a rate limit) is reported as the same generic 422 instead of the upstream error.

**Evidence.**

> responses_sse_to_response_value backs both Codex-OAuth non-streaming aggregation (handlers.rs:391-402, 523-524) and the mislabeled-SSE fallback (536-537). It takes the event name only from `event:` lines (1833-1834) and reacts to just three events; anything else falls through. The streaming converter treats response.incomplete as terminal (providers/streaming_responses.rs:1152), and the forwarder's start-event check falls back to data.type (forwarder.rs:2919). The aggregator does neither.
>
> handlers.rs:1860, 1865, 1868, 1875:
> "response.output_item.done" => {
> "response.completed" => {
> "response.failed" => {
> _ => {}
> handlers.rs:1888-1889:
> let mut response = completed_response.ok_or_else(|| {
>     ProxyError::TransformError("No response.completed event in upstream SSE".to_string())

**Proposal.** Share one event-name helper with inspect_responses_start_event: the event field, falling back to data.type. Treat response.incomplete as terminal like response.completed. Keep status and incomplete_details so the Anthropic converter maps stop_reason to max_tokens. Map `error` and response.failed to the structured upstream error from the error-relaying ticket, preserving code and message. Add a test for each case.

**Acceptance criteria**

- [ ] SSE ending in response.incomplete with incomplete_details.reason=max_output_tokens aggregates and converts to an Anthropic message with stop_reason max_tokens.
- [ ] SSE frames without event: lines but with data.type=response.completed aggregate successfully.
- [ ] An `event: error` frame with code rate_limit_exceeded yields an error carrying that code and message, not 'No response.completed event'.

_Related:_ proxy-pipeline#7

---

<a id="ccs-054"></a>

### CCS-054 — Treat empty upstream message ids as missing so usage rows stop overwriting each other

**P2** · Fix (bug) · effort **S** · area `proxy-resilience` (Proxy routing, failover, circuit breaker, rectifiers & usage accounting) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/proxy/usage/parser.rs:52-57`, `src-tauri/src/proxy/usage/parser.rs:91-94`, `src-tauri/src/proxy/usage/parser.rs:130-134`, `src-tauri/src/proxy/response_processor.rs:645`, `src-tauri/src/proxy/usage/logger.rs:81-82`, `src-tauri/src/proxy/providers/streaming.rs:212-213`, `src-tauri/src/proxy/providers/streaming.rs:256`, `src-tauri/src/proxy/providers/transform.rs:712`, `src-tauri/src/proxy/handlers.rs:2256-2262`, `src-tauri/src/proxy/providers/transform_gemini.rs:148`, `src-tauri/src/proxy/providers/transform_gemini.rs:248`, `src-tauri/src/proxy/providers/streaming_gemini.rs:312`, `src-tauri/src/proxy/providers/streaming_gemini.rs:416`, `src-tauri/src/proxy/usage/parser.rs:130-133`

**Problem.** Take any Claude-app provider behind an OpenAI-compatible, Responses or Gemini upstream that omits `id`. Every request is logged with request_id "session:", and each new row replaces the previous one. The usage dashboard keeps a single row, so tokens and cost are under-reported by about (N-1)/N.

There is also an unverified secondary risk: upstreams that produce low-entropy ids collide across requests, because the key is global rather than per provider.

**Evidence.**

dedup_request_id (parser.rs:52-57) builds the key from any Some(id), including an empty one:
```
self.message_id
    .as_ref()
    .map(|mid| format!("{SESSION_REQUEST_ID_PREFIX}{mid}"))
    .unwrap_or_else(|| uuid::Uuid::new_v4().to_string())
```
Both Claude parsers accept "": `body.get("id").and_then(|v| v.as_str()).map(|s| s.to_string())` at 91-94, and `if let Some(id) = message.get("id").and_then(|v| v.as_str()) { message_id = Some(id.to_string()); }` at 130-134.

The transforms emit "" when the upstream omits an id. streaming.rs only captures non-empty ids (`if message_id.is_none() && !chunk.id.is_empty()`, line 212) but then writes `"id": message_id.clone().unwrap_or_default()` (256). transform.rs:712 does `.unwrap_or("")`. The same pattern appears in streaming_gemini.rs:312/416, streaming_responses.rs:438/476, transform_gemini.rs:148/248 and transform_responses.rs:846.

The collector parses this transformed stream (handlers.rs:447 `TokenUsage::from_claude_stream_events(&events)`). The logger writes `INSERT OR REPLACE INTO proxy_request_logs` (logger.rs:81-82), and request_id is the PRIMARY KEY (schema.rs:198).

The maintainers already fixed this exact failure in one path, handlers.rs:2256-2257: `上游未回传有效 id 时合成 UUID：留 null/"" 会让下游 dedup_request_id 退化为常量 "session:" 全局碰撞，INSERT OR REPLACE 静默覆盖前序 usage 行、少计成本（C9）`. Note that handlers.rs:431 already treats an empty model as missing; message_id gets no such treatment.

**Proposal.** 1. In parser.rs, normalise every message_id with `.map(str::trim).filter(|s| !s.is_empty())`, and make dedup_request_id fall back to a UUID for empty or whitespace ids.
2. In the transform modules, generate one `msg_<uuid>` per response when the upstream id is missing, mirroring handlers.rs:2258-2262. Claude Code's session JSONL then records the same id, so cross-source dedup keeps working.
3. Add regression tests.

Also covers: Synthesize message ids when upstream omits them to stop usage-log row overwrites (transforms-anthropic-gemini-copilot#6)

**Acceptance criteria**

- [ ] TokenUsage::from_claude_response on {id:"", usage:{input_tokens:1, output_tokens:1}} gives message_id None, and dedup_request_id() never returns "session:".
- [ ] create_anthropic_sse_stream over chunks with no id emits a message_start whose message.id is non-empty and stays the same within the response.
- [ ] Logging two such responses produces two proxy_request_logs rows.
- [ ] The existing test at transform.rs:1170-1181 (session:chatcmpl-claude-compatible) still passes.
- [ ] No streaming or non-streaming converter (OpenAI chat or Gemini) emits an empty message id when the upstream id is missing or blank.
- [ ] TokenUsage::from_claude_response and from_claude_stream_events return message_id None for id "".
- [ ] Two consecutive id-less upstream responses create two distinct proxy_request_logs rows.

_Related:_ proxy-resilience#2, transforms-anthropic-gemini-copilot#6

---

<a id="ccs-055"></a>

### CCS-055 — Stop quit cleanup from copying Claude's retries/timeouts onto every app's proxy_config

**P2** · Fix (bug) · effort **S** · area `proxy-service` (Proxy service orchestration & live-config takeover) · epic E4 (Proxy runtime and failover) · confidence high

**Where:** `src-tauri/src/services/proxy.rs:1350`, `src-tauri/src/database/dao/proxy.rs:464`, `src-tauri/src/database/dao/proxy.rs:428`, `src-tauri/src/services/proxy.rs:583`, `src-tauri/src/database/schema.rs:152`, `src-tauri/src/proxy/handler_context.rs:203`

**Problem.** After the first normal quit with any app taken over, max_retries and all three timeouts for Codex, Gemini and Grok Build silently change to Claude's values. For Codex, retries go from 3 to 6 and the first-byte timeout from 60 s to 90 s. Whatever the user saved in those tabs is lost, and failover latency changes.

**Evidence.**

Every quit that finds takeover leftovers runs stop_with_restore_keep_state (src-tauri/src/lib.rs:1704-1707). Its step 3 reads and writes back the legacy struct (src-tauri/src/services/proxy.rs:1350-1353):
```
if let Ok(mut config) = self.db.get_proxy_config().await {
    config.live_takeover_active = false;
    let _ = self.db.update_proxy_config(config).await;
}
```
get_proxy_config reads only the claude row (src-tauri/src/database/dao/proxy.rs:428 `FROM proxy_config WHERE app_type = 'claude'`), and the field it flips is ignored (line 437 `live_takeover_active: false, // 废弃字段`). update_proxy_config has no WHERE clause (dao/proxy.rs:464-471):
```
"UPDATE proxy_config SET
    listen_address = ?1,
    listen_port = ?2,
    max_retries = ?3,
    enable_logging = ?4,
    streaming_first_byte_timeout = ?5,
    streaming_idle_timeout = ?6,
    non_streaming_timeout = ?7,
```
The seeded defaults differ per app (src-tauri/src/database/schema.rs:152: claude 6/90/180, codex 3/60/120, gemini 5/60/120), and each app's own values are used when failover is on (src-tauri/src/proxy/handler_context.rs:203-209). persist_ephemeral_listen_port_if_needed (proxy.rs:583-587) does the same all-rows write when listen_port is 0.

**Proposal.** Delete step 3; the flag it sets does nothing. Replace the port write with a column-scoped set_listen_port(port). Then either narrow update_proxy_config to the global columns (listen_address, listen_port, enable_logging) or remove it along with the legacy command, so nothing can copy per-app tuning across rows.

**Acceptance criteria**

- [ ] Test: give claude and codex different tuning, enable codex takeover, then call stop_with_restore_keep_state. The codex row's max_retries and timeouts are unchanged.
- [ ] Starting with listen_port=0 changes only listen_port in each row.
- [ ] No SQL in dao/proxy.rs updates max_retries or the timeout columns without a WHERE app_type clause.

_Related:_ proxy-service#4

---

<a id="ccs-056"></a>

### CCS-056 — Stop re-seeding deleted built-in model prices on every pricing read and startup

**P2** · Fix (bug) · effort **M** · area `persistence-analytics` (SQLite schema, DAOs & usage analytics) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Where:** `src-tauri/src/commands/usage.rs:127`, `src-tauri/src/database/schema.rs:2752`, `src-tauri/src/database/schema.rs:2376`, `src-tauri/src/commands/usage.rs:266`, `src-tauri/src/database/mod.rs:145`, `src/lib/query/usage.ts:389`, `src/components/usage/PricingConfigPanel.tsx:424`

**Problem.** The pricing panel has a delete button on every row (PricingConfigPanel.tsx:424), and the confirm text says the action cannot be undone. Deleting a built-in entry (e.g. to drop a vendor price that does not apply to the user's relay, or to let a prefix match apply) succeeds. But the mutation's invalidation immediately re-runs get_model_pricing, whose INSERT OR IGNORE of the 174 seeds re-creates the row with the built-in price. The row also comes back on every restart (mod.rs:145) and every backup restore, so costs keep being computed from the price the user removed. On top of that, each pricing read runs about 200 write statements under the global DB lock.

**Evidence.**

> src-tauri/src/commands/usage.rs:124-127
> #[tauri::command]
> pub fn get_model_pricing(state: State<'_, AppState>) -> Result<Vec<ModelPricingInfo>, AppError> {
>     log::info!("获取模型定价列表");
>     state.db.ensure_model_pricing_seeded()?;
> src-tauri/src/database/schema.rs:2751-2754
>     fn ensure_model_pricing_seeded_on_conn(conn: &Connection) -> Result<(), AppError> {
>         // 每次启动都执行 INSERT OR IGNORE，增量追加新模型；仅修复仍等于旧内置值的定价。
>         Self::seed_model_pricing(conn)?;
>         Self::repair_current_model_pricing(conn)
> src-tauri/src/commands/usage.rs:266-267
>     conn.execute(
>         "DELETE FROM model_pricing WHERE model_id = ?1",
> src/lib/query/usage.ts:388-389 (a successful delete refetches the pricing list, which re-runs the seed)
>     onSuccess: () => {
>       queryClient.invalidateQueries({ queryKey: usageKeys.all });

**Proposal.** Seed once per seed revision: store a pricing_seed_revision setting, run seed/repair at startup only when the stored revision is older than the compiled one, and remove ensure_model_pricing_seeded from get_model_pricing. Record deletions of built-in IDs (a tombstone table or a source/deleted column on model_pricing) so later seed revisions do not bring them back. Optionally add a 'restore built-in prices' action.

**Acceptance criteria**

- [ ] After a seeded model is deleted, calling get_model_pricing and then reopening the database with Database::init leaves the row absent.
- [ ] get_model_pricing executes no INSERT or UPDATE (conn.total_changes() is unchanged across the call).
- [ ] Bumping the seed revision adds newly introduced built-in models and repairs untouched old values without re-adding deleted IDs.

_Related:_ persistence-analytics#4

---

<a id="ccs-057"></a>

### CCS-057 — Fix Chat-to-Responses termination: empty [DONE] streams, truncated tools, content_filter

**P2** · Fix (bug) · effort **M** · area `transforms-codex-chat` (Codex (Responses) <-> Chat Completions bridge) · epic E5 (Protocol transforms) · confidence medium

**Where:** `src-tauri/src/proxy/providers/streaming_codex_chat.rs:765-770`, `src-tauri/src/proxy/providers/streaming_codex_chat.rs:804-813`, `src-tauri/src/proxy/providers/streaming_codex_chat.rs:603-611`, `src-tauri/src/proxy/providers/streaming_codex_chat.rs:168-170`, `src-tauri/src/proxy/providers/streaming_codex_chat.rs:497-501`, `src-tauri/src/proxy/providers/transform_codex_chat.rs:1757-1762`, `src-tauri/src/proxy/handlers.rs:2118`, `src-tauri/src/proxy/handlers.rs:2206-2210`, `src-tauri/src/proxy/providers/transform_codex_anthropic.rs:118-121`

**Problem.** - **Empty [DONE] streams.** A relay may return only `data: [DONE]`, or `choices: []` plus usage plus [DONE], for example after swallowing an upstream error. This produces a successful empty turn: Codex ends the turn silently, `codex exec` prints nothing, and there is no error to retry on.
- **Truncated tool calls.** If the connection is cut inside tool-call arguments, the function_call items are still marked completed (with arguments.done) and carry truncated JSON. Codex dispatches them and the model has to recover. The Anthropic bridge marks these items incomplete instead (test_truncated_tool_call_is_not_marked_completed).
- **content_filter.** finish_reason content_filter is reported as a normal completion, which hides why the output stopped.
- **finish_reason order.** finish_reason is last-wins here (168-170). The aggregator and streaming.rs use first-wins.

**Evidence.**

> streaming_codex_chat.rs:765-769 ([DONE] finalizes even if no choice was ever received)
>                         if data.trim() == "[DONE]" {
>                             for event in state.finalize() {
>                                 yield Ok(event);
>                             }
>                             continue;
> The aggregator guards this case: handlers.rs:2118 `// [DONE] 的流（全程无 choice）若也算数，会绕过下方两道守卫、` and 2206-2208 `"No chat completion choices in upstream SSE"`.
> streaming_codex_chat.rs:809-810 (cut-off stream) and 603-605 (tool items always completed)
>             } else if state.has_substantive_output() {
>                 state.finish_reason = Some("length".to_string());
>             let item = response_tool_call_item_from_chat_name(
>                 &state.item_id,
>                 "completed",
> transform_codex_chat.rs:1758-1760
>     match finish_reason {
>         Some("length") => "incomplete",
>         _ => "completed",
> transform_codex_anthropic.rs:121 (sibling)
>         Some("refusal") => ("incomplete", Some("content_filter")),

**Proposal.** - Track saw_choice. On [DONE] or EOF with no choice and no output, emit response.failed ('No chat completion choices in upstream SSE').
- When finalize is reached through truncation (no finish_reason), mark unfinished tool items as status incomplete, skip function_call_arguments.done, and keep the response status incomplete.
- In both the stream and non-stream paths, map content_filter (and provider variants such as sensitive) to status incomplete with incomplete_details.reason content_filter.
- Set incomplete_details from the actual reason instead of always max_output_tokens (497-501).
- Make finish_reason first-wins.

**Acceptance criteria**

- [ ] `data: [DONE]` alone yields response.failed, not response.completed.
- [ ] A stream cut after a partial tool_calls arguments delta yields a tool item with status incomplete and no function_call_arguments.done.
- [ ] finish_reason content_filter yields status incomplete with incomplete_details.reason content_filter, in both the stream and non-stream paths.
- [ ] A trailing finish_reason 'stop' after 'length' leaves the status incomplete.

_Related:_ transforms-codex-chat#6

---

<a id="ccs-058"></a>

### CCS-058 — Report truncated, errored and malformed Gemini streams instead of a fake end_turn

**P2** · Fix (bug) · effort **M** · area `transforms-anthropic-gemini-copilot` (Protocol adapters: Anthropic/OpenAI-chat, Gemini, Copilot) · epic E5 (Protocol transforms) · confidence high

**Where:** `src-tauri/src/proxy/providers/streaming_gemini.rs:18-33`, `src-tauri/src/proxy/providers/streaming_gemini.rs:287-289`, `src-tauri/src/proxy/providers/streaming_gemini.rs:405-408`, `src-tauri/src/proxy/providers/streaming_gemini.rs:555-574`, `src-tauri/src/proxy/providers/transform_gemini.rs:1142-1166`

**Problem.** A Gemini stream that ends without a finishReason (proxy idle cut, server abort) is delivered as a normal end_turn. So is a stream carrying `data: {"error":{"code":503,...}}`. In both cases Claude Code accepts a partial answer and the usage is logged as successful. MALFORMED_FUNCTION_CALL and UNEXPECTED_TOOL_CALL, which Gemini tool use hits regularly, become a silent empty end_turn that ends the agent loop. Transport errors cut the body without an `error` event, unlike streaming.rs.

**Evidence.**

A transport error ends the body without an Anthropic error event:
```
Err(error) => {
    yield Err(std::io::Error::other(error.to_string()));
    return;
}
```
(streaming_gemini.rs:405-408). After the loop, message_delta and message_stop are always emitted with `map_finish_reason(latest_finish_reason.as_deref(), ...)` (:555-574), even if no finishReason ever arrived. Unparseable chunks are skipped (`Err(_) => continue`, :289), and no code checks for an in-band `error` object; the only 'error' matches in the file are the generic bound and this Err arm. The two paths also map finish reasons differently. Streaming maps any unknown reason to tool_use when tools exist (`_ if has_tool_use => "tool_use",` at :30). Non-streaming maps it to end_turn (transform_gemini.rs:1157-1159, `log::warn!("[Claude/Gemini] Unknown Gemini finishReason `{other}`, using end_turn"); Some("end_turn")`).

**Proposal.** Track whether a finishReason was seen:
- At end of stream without one, emit an Anthropic `error` event instead of message_delta/message_stop, matching streaming.rs.
- Detect `error` objects in chunks and emit an `error` event.
- On a transport Err, emit an `error` event before returning.
- Handle MALFORMED_FUNCTION_CALL, UNEXPECTED_TOOL_CALL and OTHER in one finish-reason mapper shared by the streaming and non-streaming paths, returning an error (or a visible notice) instead of end_turn.

**Acceptance criteria**

- [ ] A stream that ends after text chunks with no finishReason emits an `error` event and no message_stop.
- [ ] A chunk `{"error":{"code":503,"message":"overloaded"}}` emits an Anthropic `error` event that contains the message.
- [ ] finishReason MALFORMED_FUNCTION_CALL gives the same outcome in streaming and non-streaming conversion, and never an empty successful end_turn.
- [ ] streaming_gemini.rs and transform_gemini.rs use one shared finish-reason mapper.

_Related:_ transforms-anthropic-gemini-copilot#5

---

<a id="ccs-059"></a>

### CCS-059 — Drop the outer RwLock write guard on CopilotAuthManager so login can't stall proxying

**P2** · Fix (reliability) · effort **S** · area `transforms-anthropic-gemini-copilot` (Protocol adapters: Anthropic/OpenAI-chat, Gemini, Copilot) · epic E5 (Protocol transforms) · confidence high

**Where:** `src-tauri/src/commands/copilot.rs:14`, `src-tauri/src/commands/copilot.rs:72-75`, `src-tauri/src/commands/copilot.rs:43`, `src-tauri/src/commands/auth.rs:121`, `src-tauri/src/proxy/forwarder.rs:1298-1309`, `src-tauri/src/proxy/forwarder.rs:1571-1589`, `src-tauri/src/proxy/forwarder.rs:2470-2471`, `src-tauri/src/proxy/providers/copilot_auth.rs:411-431`, `src-tauri/src/commands/auth.rs:110-151`, `src-tauri/src/commands/auth.rs:233-305`, `src-tauri/src/commands/copilot.rs:37-175`, `src-tauri/src/commands/codex_oauth.rs:24-60`, `src-tauri/src/commands/provider.rs:488-498`, `src-tauri/src/proxy/forwarder.rs:1572-1573`

**Problem.** While the login dialog is polling (every 8 s or more), each poll holds the write lock for up to three GitHub HTTP calls plus a disk write, and the shared client's timeout is 600 s. tokio's RwLock makes new readers wait behind a queued writer, so every in-flight Claude Code request to Copilot stalls. In the other direction, a proxy request stuck in a slow token refresh while holding the read guard freezes the UI's login, remove and logout commands.

**Evidence.**

The app state is `pub struct CopilotAuthState(pub Arc<RwLock<CopilotAuthManager>>);` (commands/copilot.rs:14). The device-flow poll command holds the exclusive guard across network I/O:
```
let auth_manager = state.0.write().await;
match auth_manager
    .poll_for_token(&device_code, github_domain.as_deref())
    .await
```
(commands/copilot.rs:72-75; commands/auth.rs:121 does the same). Account removal, default switch and logout also take write() (copilot.rs:43,105,118,146; auth.rs:243,270,296). Every Copilot proxy request takes read() and holds it while it fetches the endpoint, token and models (forwarder.rs:1298-1309, 1571-1589, 2470-2471). CopilotAuthManager methods already take &self, and all its state lives in internal Arc<RwLock> fields with per-account refresh and endpoint mutexes (copilot_auth.rs:411-431), so the outer lock adds no protection.

**Proposal.** Change the managed state to Arc<CopilotAuthManager> and call its methods directly, relying on its internal locks. Where a command truly needs exclusivity (e.g. account removal), add a targeted internal lock. Never hold a guard across network or disk awaits.

Also covers: Don't hold auth-manager RwLocks across OAuth I/O; remove unused copilot_* token commands (integrations-quota#3)

**Acceptance criteria**

- [ ] No Copilot command or forwarder path holds an exclusive lock across a network or disk await.
- [ ] A test that blocks poll_for_token on a slow mock shows that a concurrent get_valid_token_for_account completes without waiting for it.
- [ ] All Copilot commands (start/poll login, remove, set default, logout, models/usage) still pass their existing tests.
- [ ] `rg '\.0\.write\(\)'` finds no write locks on CopilotAuthState or CodexOAuthState (or the RwLock wrapper is gone).
- [ ] With a mock token endpoint that sleeps 10 s during poll_for_token, a concurrent get_valid_token_for_account call returns without waiting for it.
- [ ] Every manager request reachable from commands sets an explicit timeout of 30 s or less.
- [ ] The 11 unused copilot_* commands are unregistered and their TypeScript wrappers deleted, and pnpm typecheck and cargo test pass.

_Related:_ transforms-anthropic-gemini-copilot#11, integrations-quota#3

---

<a id="ccs-060"></a>

### CCS-060 — Bound Codex OAuth token calls with timeouts and stop holding the state write lock

**P2** · Fix (reliability) · effort **M** · area `transforms-responses-anthropic` (Responses <-> Anthropic bridges & Codex OAuth) · epic E5 (Protocol transforms) · confidence high

**Where:** `src-tauri/src/proxy/providers/codex_oauth_auth.rs:459-474`, `src-tauri/src/proxy/providers/codex_oauth_auth.rs:497-534`, `src-tauri/src/proxy/providers/codex_oauth_auth.rs:324-358`, `src-tauri/src/proxy/http_client.rs:216-219`, `src-tauri/src/commands/auth.rs:136-138`, `src-tauri/src/commands/auth.rs:249-251`, `src-tauri/src/commands/auth.rs:276-278`, `src-tauri/src/commands/auth.rs:299-301`, `src-tauri/src/proxy/forwarder.rs:1622-1651`, `src-tauri/src/proxy/providers/codex_oauth_auth.rs:536-560`, `src-tauri/src/proxy/providers/codex_oauth_auth.rs:783-836`, `src-tauri/src/proxy/providers/codex_oauth_auth.rs:863-884`, `src-tauri/src/config.rs:332-340`, `src-tauri/src/proxy/providers/copilot_auth.rs:1245`

**Problem.** If auth.openai.com or a corporate proxy accepts the connection and then stalls, one refresh can hold the account's refresh mutex for up to 10 minutes. Every Claude Code / Claude Desktop request routed through that ChatGPT account, and the quota and model-list UI, waits behind it.

If the user sets the default account, removes an account, logs out, or a login poll fires during that window, the queued writer blocks all new readers (tokio RwLock is fair and write-preferring). The whole OAuth proxy path and the UI command then hang together. Copilot uses the same pattern.

**Evidence.**

Token refresh uses the shared client without a per-request timeout (codex_oauth_auth.rs:463-467):
```
        let response = crate::proxy::http_client::get()
            .post(OAUTH_TOKEN_URL)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .header("User-Agent", CODEX_USER_AGENT)
            .form(&[
```
The shared client allows 600 s (`.timeout(Duration::from_secs(600))`, http_client.rs:218). The refresh runs while holding the per-account refresh mutex (513-514) and, in the forwarder, a read guard on the outer `CodexOAuthState` RwLock (forwarder.rs:1623-1624).

Device-flow polling holds the outer write lock across network I/O (auth.rs:137-138):
```
            let auth_manager = codex_state.0.write().await;
            match auth_manager.poll_for_token(&device_code).await {
```
Remove, set-default and logout take the write lock too, although every CodexOAuthManager method takes `&self` and already uses internal locks.

For the default account the forwarder resolves the account twice, first through `get_valid_token()` and then `default_account_id()` (1638-1651). Only the outer lock keeps the injected token and the `ChatGPT-Account-Id` header consistent.

**Proposal.** 1. Add `.timeout(Duration::from_secs(30))` (a named const) to start_device_flow, poll_for_token, exchange_code_for_tokens and refresh_with_token.
2. Add `get_valid_token_with_account() -> (account_id, token)` and use it in the forwarder, so the header can never disagree with the token.
3. Switch the Codex branches in commands/auth.rs to `read()`, or store `Arc<CodexOAuthManager>` without the outer RwLock, since the manager is already internally synchronised.
4. Optionally add a short negative cache after a refresh failure, so a burst of requests does not hit the token endpoint again and again.

Also covers: Make Codex OAuth credential writes durable, serialized and non-fatal after refresh (transforms-responses-anthropic#8)

**Acceptance criteria**

- [ ] Against a local server that accepts connections but never answers, get_valid_token_for_account returns an error within about 30 s and releases the refresh mutex.
- [ ] While a refresh is blocked, auth_set_default_account, auth_remove_account and auth_poll_for_account complete without waiting for it.
- [ ] In a test that switches the default account concurrently, the ChatGPT-Account-Id header always matches the account whose token was injected.
- [ ] If the final rename fails, the previous store file still exists and parses.
- [ ] With the store directory read-only, get_valid_token_for_account still returns and caches the refreshed token, and logs the persistence error.
- [ ] 50 concurrent saves with interleaved account updates leave a file that equals the final in-memory state.

_Related:_ transforms-responses-anthropic#4, transforms-responses-anthropic#8

---

## M4 · Config, forms and UI correctness

<a id="ccs-061"></a>

### CCS-061 — Fix MCP import transport inference: Codex url-only servers are skipped, then deleted

**P1** · Fix (bug) · effort **S** · area `live-config-apps-mcp` (Live config: Hermes, Claude Desktop, OpenClaw, OpenCode; MCP sync) · epic E2 (Live config, MCP, skills and prompts) · confidence high

**Where:** `src-tauri/src/mcp/codex.rs:74-78`, `src-tauri/src/mcp/codex.rs:146-149`, `src-tauri/src/mcp/codex.rs:214`, `src-tauri/src/services/provider/live.rs:867-869`, `src-tauri/src/services/provider/mod.rs:2736-2743`, `src-tauri/src/mcp/grokbuild.rs:68-74`, `src-tauri/src/mcp/hermes.rs:141-143`, `src-tauri/src/mcp/opencode.rs:152-154`

**Problem.** Take a Codex user with `[mcp_servers.figma]` containing `url = "https://mcp.figma.com/mcp"` (the form Codex documents for remote servers). Nothing is imported and no error is shown. The first Codex provider switch then rewrites ~/.codex/config.toml without that table, permanently deleting the server from the user's own file.

Remote servers imported from OpenCode or Hermes are stored as `sse`. Once enabled for Claude Code or Gemini, they are written as legacy SSE transports (`type: "sse"`, or Gemini `url` instead of `httpUrl`). These fail against Streamable-HTTP-only endpoints.

**Evidence.**

codex.rs:74-78 treats a missing type as stdio:
```
// type 缺省为 stdio
let typ = entry_tbl
    .get("type")
    .and_then(|v| v.as_str())
    .unwrap_or("stdio");
```
Codex writes a Streamable-HTTP server as `url = ...` with no `type`. Such an entry becomes {type: stdio, url}, and validate_server_spec (codex.rs:214) rejects it with only a log warning.

An unknown type exits the whole closure (codex.rs:146-149):
```
_ => {
    log::warn!("跳过未知类型 '{typ}' 的 Codex MCP 项 '{id}'");
    return changed;
}
```
So every server after it in iteration order is skipped as well.

Entries missing from the DB do not survive a Codex switch:
- The backfill strips them (live.rs:869 `if let Err(err) = crate::codex_config::strip_codex_mcp_servers_from_settings(&mut settings) {`).
- The target provider's config is written.
- Only DB servers are re-projected (provider/mod.rs:2736-2737 `// 切换重写了目标应用的 live，只重投影该应用的 MCP（Codex 的` / `// [mcp_servers] 与 live 同文件，整体替换后必须补回；其余应用的`, then 2743 `McpService::sync_enabled_for_app(state, &app_type)`).

Codex import runs only on first launch and from the Import button (lib.rs:772, services/mcp.rs:521).

Grok already infers the type correctly (grokbuild.rs:68-72 `let default_type = if spec.contains_key("url") {` ... `"http"`).

Hermes and OpenCode map every url/remote server to legacy SSE:
- hermes.rs:141-143 `} else if obj.contains_key("url") {` / `// HTTP/SSE type` / `result.insert("type".into(), json!("sse"));`
- opencode.rs:152-154 `"remote" => {` / `// Convert to "sse" type (default remote protocol)`

Tests pin this SSE mapping at hermes.rs:463, hermes.rs:548 and opencode.rs:352.

**Proposal.** In the Codex importer:
- Infer `http` when `url` is present and `type` is absent, mirroring grokbuild.rs:68-74.
- Accept `streamable_http` and `streamable-http` as http.
- Replace `return changed` with `continue` and collect an error for the skipped entry.

For Hermes and OpenCode, map `url:` servers and `type: remote` to `http`, and update the three tests that assert `sse`.

Return skipped ids and reasons in the import result instead of logging them only.

As a safety net, before a Codex or Grok switch rewrites config.toml, import (or at least warn about) live `[mcp_servers]` entries the DB does not know.

**Acceptance criteria**

- [ ] Importing a Codex `[mcp_servers.x]` table that contains only `url = "https://h/mcp"` creates a DB server with `type: http`, and a following Codex provider switch leaves `[mcp_servers.x]` in config.toml.
- [ ] A Codex `[mcp_servers]` table with one unknown-type entry followed by valid entries imports all valid entries and reports exactly one error.
- [ ] Hermes `url:` and OpenCode `type: remote` entries import as `type: http`; projecting them to Gemini writes `httpUrl`.
- [ ] The import result shown in the UI lists the skipped ids and why each was skipped.

_Related:_ live-config-apps-mcp#1

---

<a id="ccs-062"></a>

### CCS-062 — Stop Gemini MCP sync from overwriting every server's timeout with 60 s

**P1** · Fix (bug) · effort **S** · area `live-config-apps-mcp` (Live config: Hermes, Claude Desktop, OpenClaw, OpenCode; MCP sync) · epic E2 (Live config, MCP, skills and prompts) · confidence high

**Where:** `src-tauri/src/gemini_mcp.rs:128-153`, `src-tauri/src/mcp/gemini.rs:122-128`, `src-tauri/src/mcp/gemini.rs:137-143`, `src-tauri/src/mcp/gemini.rs:85`

**Problem.** Every Gemini projection resets `timeout` to 60000 ms on every Gemini MCP server, managed or not. Projections run on each Gemini provider switch (provider/mod.rs:2743), any Gemini toggle or delete, and every cloud restore.

User-set values are lost (for example 300000 for slow build or research tools). Servers that relied on Gemini CLI's documented 10-minute default now time out after 60 s, just because the user switched provider.

**Evidence.**

set_mcp_servers_map synthesises `timeout` for every entry it writes and never reads an existing one (gemini_mcp.rs:147-153):
```
let tool_ms = extract_timeout(&mut obj, "tool_timeout_sec", 1000)
    .or_else(|| extract_timeout(&mut obj, "tool_timeout_ms", 1))
    .unwrap_or(DEFAULT_TOOL_MS);

// 取最大值作为 Gemini timeout
let final_timeout = startup_ms.max(tool_ms);
obj.insert("timeout".to_string(), Value::Number(final_timeout.into()));
```
The default is `const DEFAULT_TOOL_MS: u64 = 60_000;` (line 132).

Sync and remove both rewrite the whole map read from disk, including entries CC Switch does not manage (mcp/gemini.rs:122-128):
```
let mut current = crate::gemini_mcp::read_mcp_servers_map()?;

// 添加/更新当前服务器
current.insert(id.to_string(), server_spec.clone());

// 写回
crate::gemini_mcp::set_mcp_servers_map(&current)
```
Import keeps the original `timeout` in the DB spec (mcp/gemini.rs:85 `server: spec.clone(),`), so even a pure round trip resets it.

Neither gemini_mcp.rs nor mcp/gemini.rs contains a #[test].

**Proposal.** Derive `timeout` only when the spec carries `startup_timeout_*` / `tool_timeout_*` keys. Otherwise keep an existing `timeout` untouched, and omit the key when it is absent (no synthesized default).

Transform only the entry being synced; pass other entries through unchanged.

Add unit tests for read_mcp_servers_map and set_mcp_servers_map.

**Acceptance criteria**

- [ ] An existing Gemini entry with `"timeout": 300000` still has 300000 after syncing or removing a different server.
- [ ] A synced spec without timeout keys is written without a `timeout` field.
- [ ] A spec with `tool_timeout_sec: 120` is written as `timeout: 120000`.
- [ ] gemini_mcp.rs gains unit tests for these cases plus the httpUrl/url mapping.

_Related:_ live-config-apps-mcp#2

---

<a id="ccs-063"></a>

### CCS-063 — Make MCP delete/upsert best-effort per app and stop orphaning live entries on failure

**P1** · Fix (bug) · effort **M** · area `live-config-apps-mcp` (Live config: Hermes, Claude Desktop, OpenClaw, OpenCode; MCP sync) · epic E2 (Live config, MCP, skills and prompts) · confidence high

**Where:** `src-tauri/src/services/mcp.rs:57-64`, `src-tauri/src/services/mcp.rs:155-165`, `src-tauri/src/services/mcp.rs:28-51`, `src-tauri/src/services/mcp.rs:96-99`, `src-tauri/src/services/mcp.rs:225-243`, `src-tauri/src/app_config.rs:54-75`, `src-tauri/tests/mcp_commands.rs:1096-1099`

**Problem.** Delete: suppose a server is enabled for Claude, Gemini, OpenCode and Hermes, and Gemini's settings.json cannot be parsed.
- The DB row is deleted and Claude is cleaned.
- Gemini fails, so OpenCode and Hermes keep running the server forever.
- The UI reports an error, but the server has vanished from the list, so the user cannot retry from CC Switch.

Edit under the same condition (for example rotating a leaked token in `headers`): the DB, Claude and Codex are updated. Grok Build, OpenCode and Hermes keep the old secret until each app's next projection.

**Evidence.**

delete_server deletes the DB row before touching any live file, then stops at the first app that fails (services/mcp.rs:58-64):
```
let server = state.db.get_all_mcp_servers()?.shift_remove(id);

if let Some(server) = server {
    state.db.delete_mcp_server(id)?;

    // 从所有应用的 live 配置中移除
    Self::remove_server_from_all_apps(state, id, &server)?;
```
remove_server_from_all_apps loops with `?` (161-163 `for app in server.apps.enabled_apps() {` / `Self::remove_server_from_app(state, id, &app)?;`). The order is claude, codex, gemini, grokbuild, opencode, hermes (app_config.rs:54-75).

Reconciliation only visits ids that exist in the DB (services/mcp.rs:234-240). A test pins that unknown ids are kept (mcp_commands.rs:1098 `"live entries unknown to DB should be preserved"`). So a half-deleted server is never cleaned up.

upsert_server has the same shape:
- It saves first (28 `state.db.save_mcp_server(&server)?;`).
- Then it runs six `remove_server_from_app(...)?` blocks (31-48).
- Then `Self::sync_server_to_apps(state, &server)?;` (51), which is itself a `?` loop (97-98).

By contrast, sync_all_enabled already collects failures per app (199-214).

A realistic trigger is a comment in ~/.gemini/settings.json, which gemini_mcp.rs:19 parses strictly with serde_json.

**Proposal.** delete_server:
- Try removal from every enabled app and collect errors, as sync_all_enabled does.
- Delete the row only if every removal succeeded.
- Otherwise keep the row, narrowed to the apps that failed, and return an error that names those apps so the user can retry.

upsert_server and toggle_app: run every removal and sync, collect failures instead of returning on the first `?`, and return a partial-failure error that lists the failing apps.

Longer term, load every target before mutating the DB (fits the McpTarget refactor).

**Acceptance criteria**

- [ ] Integration test: with an unparsable ~/.gemini/settings.json, deleting a server enabled for claude, gemini and opencode removes it from ~/.claude.json and opencode.json, keeps the DB row with only gemini enabled, and returns an error naming gemini.
- [ ] After the Gemini file is fixed, deleting again removes the Gemini entry and the DB row.
- [ ] upsert_server with one failing app still writes the new spec to every other enabled app, and the error names only the failing app.
- [ ] No `?` remains inside the per-app loops of delete_server, upsert_server or sync_server_to_apps.

_Related:_ live-config-apps-mcp#3

---

<a id="ccs-064"></a>

### CCS-064 — Preserve OpenCode/Hermes per-server fields and enabled:false across MCP sync and toggle

**P1** · Fix (bug) · effort **M** · area `live-config-apps-mcp` (Live config: Hermes, Claude Desktop, OpenClaw, OpenCode; MCP sync) · epic E2 (Live config, MCP, skills and prompts) · confidence high

**Where:** `src-tauri/src/mcp/opencode.rs:75-76`, `src-tauri/src/mcp/opencode.rs:95-96`, `src-tauri/src/opencode_config.rs:189-191`, `src-tauri/src/mcp/opencode.rs:115-177`, `src-tauri/src/mcp/opencode.rs:242-248`, `src-tauri/src/mcp/hermes.rs:159-160`, `src-tauri/src/mcp/hermes.rs:225-227`, `src-tauri/src/mcp/hermes.rs:242-244`, `src-tauri/src/mcp/hermes.rs:299-305`

**Problem.** OpenCode: a server the user disabled, or configured with `timeout` or `oauth`, is imported as enabled. The next OpenCode provider switch or toggle rewrites it as `{type, url, headers, enabled: true}`. This silently re-enables a server the user turned off and drops its OAuth and timeout settings.

Hermes: a server disabled in config.yaml shows as enabled in CC Switch. Turning it on in CC Switch cannot enable it. Turning it off and on again deletes its `auth: oauth`, `tools` filters and timeouts; the module's own comment notes that losing `auth` downgrades the server to unauthenticated calls.

**Evidence.**

OpenCode:
- The converter always writes `enabled: true` (opencode.rs:75-76 `// Add enabled flag (OpenCode expects this)` / `result.insert("enabled".into(), json!(true));`, again at 95-96).
- set_mcp_server replaces the whole entry (opencode_config.rs:189-191):
```
if let Some(mcp) = full_config.get_mut("mcp").and_then(|v| v.as_object_mut()) {
    mcp.insert(id.to_string(), config);
}
```
- convert_from_opencode_format copies only type, command, environment, url and headers (opencode.rs:115-177).
- Import sets `existing.apps.opencode = true;` whatever the entry's `enabled` says (242-248).

Hermes:
- Import drops `enabled` (hermes.rs:159-160 `// Note: Hermes-specific fields (enabled, timeout, connect_timeout, tools, sampling)` / `// are intentionally NOT copied -- they are stripped on import.`) and sets apps.hermes = true (299-305).
- The sync merge lets the on-disk value win (225-227):
```
if HERMES_EXTRA_FIELDS.contains(&key.as_str()) && result.contains_key(key) {
    continue; // Existing Hermes-specific field takes precedence
}
```
- Removal deletes the entry together with its extra fields (242-244 `servers.remove(serde_yaml::Value::String(id_owned.clone()));`).

**Proposal.** Treat app-specific fields as owned by the live file.

OpenCode sync: merge into the existing entry, keep unknown keys, and add `enabled` only for new entries.

For OpenCode and Hermes, both of which have a native `enabled` flag, map CC Switch's per-app toggle to that flag:
- Disabling writes `enabled: false` and keeps the entry and its extras.
- Enabling writes `enabled: true` explicitly, overriding the merge precedence.
- Import maps `enabled: false` to apps.<app> = false.
- Projection sets the flag instead of removing the entry. The entry is removed only when the server itself is deleted.

Record these ownership rules in the McpTarget refactor.

**Acceptance criteria**

- [ ] Syncing a DB server into an opencode.json entry that has `timeout` and `oauth` keeps both keys.
- [ ] Importing an OpenCode or Hermes entry with `enabled: false` yields apps.opencode/apps.hermes = false, and a later projection leaves the entry in place with `enabled: false` and all its other keys.
- [ ] Toggling a Hermes server off and then on keeps its `auth`, `tools` and `timeout` fields and ends with `enabled: true`.

_Related:_ live-config-apps-mcp#4

---

<a id="ccs-065"></a>

### CCS-065 — Fix OMO custom agent/category rows vanishing on first edit

**P1** · Fix (bug) · effort **M** · area `provider-forms-apps-list` (Per-app provider forms & provider list) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src/components/providers/forms/OmoFormFields.tsx:343-357`, `src/components/providers/forms/OmoFormFields.tsx:310`, `src/components/providers/forms/OmoFormFields.tsx:992-997`, `src/components/providers/forms/OmoFormFields.tsx:1005-1013`, `src/components/providers/forms/OmoFormFields.tsx:1151-1165`, `src/components/providers/forms/OmoFormFields.tsx:268-301`, `src/components/providers/forms/ProviderForm.tsx:2278-2285`, `tests/components/OmoFormFields.mergeCustomModelsIntoStore.test.ts`

**Problem.** A custom OMO agent or category cannot be added from the form. After clicking Add, committing the key (on blur) or picking a model first removes the draft row, and editing any built-in agent's model wipes a half-filled custom row. Custom entries only survive when they come from stored config or Import Local. Separately, in OMO Slim mode the categories prop defaults to a new {} on every render, so the categories effect sets a fresh [] after each render. This keeps re-rendering the form for as long as the Slim form is open, burning CPU.

**Evidence.**

addCustomModel (OmoFormFields.tsx:1151-1165) only appends a local draft { key: "", model: "", sourceKey: "" }. Every edit goes through updateCustom (992-997: `setCustoms(next); syncCustoms(next);`). Key and model are committed separately: 1007 `onCommit={(value) => updateCustom({ key: value })}`, and the model select calls `updateCustom({ model: value })` (1011-1012).

syncCustoms calls mergeCustomModelsIntoStore. That function skips empty keys (270 `if (!targetKey) continue;`), deletes keyed rows that have no model or advanced fields (293-299), and always returns a new object. The parent stores it via `onAgentsChange={omoDraft.setOmoAgents}` (ProviderForm.tsx:2279). This effect then rebuilds the local list from the store and drops the draft (OmoFormFields.tsx:351-353; the categories effect at 355-357 is identical):
```
  useEffect(() => {
    setCustomAgents(collectCustomModels(agents, builtinAgentKeys));
  }, [agents]);
```
The only tests are pure-function tests of mergeCustomModelsIntoStore.

**Proposal.** Make local rows the source of truth while editing. Give each CustomModelItem a stable id and keep draft rows (empty key, or key without model) in local state. Only rebuild from the agents/categories props when they change from outside, for example by comparing against the last object this component emitted (kept in a ref), or by re-syncing only on reset or import. Key rows by the stable id instead of `${rowPrefix}-${index}`. Replace the `categories = {}` default with a stable module-level EMPTY constant, or skip the categories effect when isSlim, and add a render-count test for isSlim. Optionally, have mergeCustomModelsIntoStore keep keyed rows without a model as {} entries.

**Acceptance criteria**

- [ ] Component test: Add custom agent → type key → blur → pick model leaves one row, and onAgentsChange receives { [key]: { model } }.
- [ ] Component test: picking a model before typing the key keeps the draft row visible; it is saved once the key is committed.
- [ ] Changing a built-in agent's model while a custom draft row exists does not remove the draft.
- [ ] The same tests pass for custom categories.

_Related:_ provider-forms-apps-list#1

---

<a id="ccs-066"></a>

### CCS-066 — Stop Grok Build form from discarding or reformatting the user's raw config.toml

**P1** · Fix (bug) · effort **M** · area `provider-forms-apps-list` (Per-app provider forms & provider list) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src/utils/grokBuildConfig.ts:79-130`, `src/components/providers/forms/GrokBuildProviderForm.tsx:210-224`, `src/components/providers/forms/GrokBuildProviderForm.tsx:280-291`, `src/components/providers/forms/GrokBuildProviderForm.tsx:319-337`, `src/components/providers/forms/GrokBuildProviderForm.tsx:393`, `src/components/providers/forms/GrokBuildProviderForm.tsx:568`, `tests/components/GrokBuildProviderForm.test.tsx:113-129`, `src/utils/providerConfigUtils.ts:347-349`, `src-tauri/src/grok_config.rs:356-357`

**Problem.** Suppose a user hand-edits the raw editor, leaves a typo and clicks Save. Their whole config (extra profiles, tool settings, comments) is silently replaced by a minimal generated one, which the backend writes verbatim to the live Grok config.toml (grok_config.rs:356-357). Even with valid TOML, every save strips comments and reorders keys.

**Evidence.**

updateGrokBuildConfig swallows parse errors and re-serialises the whole document (grokBuildConfig.ts:87-91, 130):
```
  try {
    config = asRecord(configToml?.trim() ? parseToml(configToml) : {}) ?? {};
  } catch {
    config = {};
  }
  return `${stringifyToml(config).trim()}\n`;
```
handleSubmit runs it before validating: 319 `const finalConfig = updateGrokBuildConfig(rawConfig, {`, then 328 `const configError = validateGrokBuildConfig(finalConfig);`. As a result, a syntactically broken raw config is turned into a fresh, minimal, valid config and the submit goes through.

`rawConfigError` (393) is only displayed; the submit button is only `disabled={isSubmitting}` (568). syncStructuredConfig (210-224) does the same rewrite on every keystroke in a structured field. The repo's own rule (providerConfigUtils.ts:347-349) forbids frontend parse→stringify of whole TOML documents. The test 'renders localized validation feedback for malformed TOML' (test.tsx:113-129) never clicks submit, so its `expect(onSubmit).not.toHaveBeenCalled()` proves nothing.

**Proposal.** (1) When validateGrokBuildConfig(rawConfig) fails, block the submit (toast, no onSubmit) instead of rebuilding. (2) Make updateGrokBuildConfig return an error on parse failure instead of starting from {}. (3) Replace the whole-document stringify with targeted edits, so untouched content keeps its comments and key order. Options are the line-based approach used for Codex, or a backend toml_edit command like the one behind configApi.updateTomlCommonConfigSnippet. At minimum, skip the rewrite when the structured values did not change.

**Acceptance criteria**

- [ ] A test clicks submit with raw config `[models`: an error is shown and onSubmit is not called.
- [ ] Editing the base URL field on a config that has comments and an unrelated table keeps both verbatim.
- [ ] Submitting with no structured changes gives a settingsConfig.config that is byte-identical to the raw editor text.
- [ ] grokBuildConfig unit tests cover malformed input (it returns an error rather than a reset config).

_Related:_ provider-forms-apps-list#2

---

<a id="ccs-067"></a>

### CCS-067 — Block Codex/Gemini save on invalid JSON instead of silently re-saving the stale config

**P1** · Fix (bug) · effort **S** · area `provider-forms-core` (Provider editor core) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src/components/providers/forms/ProviderForm.tsx:1284-1336`, `src/components/providers/forms/ProviderForm.tsx:384-386`, `src/components/providers/forms/ProviderForm.tsx:2498-2500`, `src/components/providers/forms/ProviderForm.tsx:2355-2356`, `src/components/providers/forms/hooks/useCodexConfigState.ts:159-183`, `src/components/providers/forms/hooks/useGeminiConfigState.ts:122-133`

**Problem.** Concrete: edit a Codex provider that authenticates via experimental_bearer_token in config.toml, clear the auth.json editor (no error shown; the key is still found in config.toml, so no soft issue), change `model` in config.toml and Save. A success flow runs, but the original JSON is re-saved and every edit is lost. Same for an official Codex provider with a typo in auth.json (official skips the soft-issue dialog), and for a Gemini provider with invalid settings JSON (raw env and config edits dropped). In new mode the preset/default JSON is persisted without the auth the user typed.

**Evidence.**

performSubmit swallows parse errors and falls back to the RHF value, which no Codex editor ever writes (src/components/providers/forms/ProviderForm.tsx:1284-1286, 1322-1324):
```
    if (appId === "codex") {
      try {
        const authJson = JSON.parse(codexAuth);
      ...
      } catch (err) {
        settingsConfig = values.settingsConfig.trim();
      }
```
Gemini has the same fallback around `JSON.parse(geminiConfig)` (1328, 1334-1336). values.settingsConfig is only the form default (384-385: `settingsConfig: initialData?.settingsConfig` / `? JSON.stringify(initialData.settingsConfig, null, 2)`), or the preset/default JSON in new mode. Empty auth passes validation but throws at submit (src/components/providers/forms/hooks/useCodexConfigState.ts:172-173):
```
  const validateCodexAuth = useCallback((value: string): string => {
    if (!value.trim()) return "";
```
The key used for the soft-issue check still resolves through `parsed = JSON.parse(codexAuth || "{}");` and `pickCodexApiKey(parsed, codexConfig)`, which falls back to experimental_bearer_token in config.toml (163-167, 21-29). Save is gated only by `disabled={isSubmitting || isConfirmSubmitting}` (ProviderForm.tsx:2498-2500). codexAuthError, codexConfigError and geminiConfigError are display-only props (2355-2356, 2378).

**Proposal.** Extract pure `buildCodexSettings(auth, config, catalog, category)` and `buildGeminiSettings(env, config)` that return `{ ok: true, settingsConfig } | { ok: false, field, error }`. In performSubmit, on failure show a localized toast naming the broken editor and return without calling onSubmit; delete the `values.settingsConfig` fallback for codex/gemini. Make validateCodexAuth and the submit parse agree on empty auth (treat it as `{}` in both, or reject it in both). In handleSubmit, hard-reject while codexAuthError, codexConfigError (TOML) or geminiConfigError is non-empty, as already done for OMO JSON (ProviderForm.tsx:1187-1193).

**Acceptance criteria**

- [ ] With unparseable auth.json, onSubmit is not called and a localized error names auth.json (component test).
- [ ] Empty auth.json is handled identically by validateCodexAuth and by submit (test covers it).
- [ ] With invalid Gemini settings JSON, onSubmit is not called.
- [ ] No values.settingsConfig fallback remains in the codex/gemini branches of performSubmit.

_Related:_ provider-forms-core#1

---

<a id="ccs-068"></a>

### CCS-068 — Give the Claude common-config modal a draft; persist only on Save and make Cancel revert

**P1** · Fix (bug) · effort **M** · area `provider-forms-core` (Provider editor core) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src/components/providers/forms/CommonConfigEditor.tsx:292-297`, `src/components/providers/forms/CommonConfigEditor.tsx:331-333`, `src/components/providers/forms/hooks/useCommonConfigSnippet.ts:231-274`, `src/components/providers/forms/CodexCommonConfigModal.tsx:50-65`, `src-tauri/src/commands/config.rs:321-352`, `src-tauri/src/services/provider/mod.rs:2815-2833`, `src-tauri/src/services/provider/live.rs:193-203`

**Problem.** Concrete: open the Claude common-config modal, press Ctrl+A and type `{"env": {`. CodeMirror auto-closes brackets, so `{}` and then `{"env": {}}` are valid JSON and both are persisted at once. When the second is written, the migration runs with legacy snippet `{}`, which matches every provider, so every Claude provider without an explicit commonConfigEnabled is permanently stamped `commonConfigEnabled: true` and will merge whatever snippet is saved later. Ctrl+A then Delete persists an empty snippet at once, after migrating and stripping the old snippet's keys from matching legacy providers. Cancel cannot undo any of this. ~/.claude/settings.json of the current provider is rewritten on every valid keystroke, and nothing orders the fire-and-forget IPC writes.

**Evidence.**

Cancel and Save are the same action (src/components/providers/forms/CommonConfigEditor.tsx:292-295):
```
            <Button type="button" variant="outline" onClick={onModalClose}>
              {t("common.cancel")}
            </Button>
            <Button type="button" onClick={onModalClose} className="gap-2">
```
The modal JsonEditor is bound straight to the persisting handler with no draft (331-333: `value={commonConfigSnippet}` / `onChange={onCommonConfigSnippetChange}`). Every value is written immediately: valid JSON via `configApi.setCommonConfigSnippet("claude", value)` at src/components/providers/forms/hooks/useCommonConfigSnippet.ts:266-268, and empty input at 236-240:
```
      if (!value.trim()) {
        setCommonConfigError("");
        // 保存到 config.json（清空）
        configApi
          .setCommonConfigSnippet("claude", "")
```
Each backend call runs migrate_legacy_common_config_usage with the previous DB value over all Claude providers, then writes the DB, then runs sync_current_provider_for_app (src-tauri/src/commands/config.rs:321-352). For flag-less providers matched by that previous value, the migration does (src-tauri/src/services/provider/mod.rs:2829-2833):
```
            let mut updated_provider = provider.clone();
            updated_provider
                .meta
                .get_or_insert_with(Default::default)
                .common_config_enabled = Some(true);
```
json_is_subset(settings, {}) is vacuously true (live.rs:193-203). The Codex and Gemini modals already keep a draft and close only after `await onSave(draft)` succeeds (src/components/providers/forms/CodexCommonConfigModal.tsx:50-65).

**Proposal.** Mirror the Codex/Gemini modal. The modal keeps a draft initialized on open and validates on change without persisting. Save calls an async `saveCommonConfigSnippet(draft): Promise<boolean>` that persists once, then applies the snippet to the form config only on success; the modal closes only on true. Cancel discards the draft. Change useCommonConfigSnippet.handleCommonConfigSnippetChange to the same boolean-returning contract as useCodexCommonConfig.

**Acceptance criteria**

- [ ] Typing in the Claude modal triggers zero configApi.setCommonConfigSnippet calls until Save is clicked (component test with mocked configApi).
- [ ] Cancel restores the snippet shown before opening and makes no backend call.
- [ ] Save with invalid JSON keeps the modal open with an inline error and persists nothing.
- [ ] CommonConfigModalBehavior tests cover the Claude modal.

_Related:_ provider-forms-core#2

---

<a id="ccs-069"></a>

### CCS-069 — Stop Claude structured field edits from overwriting raw JSON edits (stale snapshots)

**P1** · Fix (bug) · effort **M** · area `provider-forms-core` (Provider editor core) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src/components/providers/forms/ProviderForm.tsx:2465-2467`, `src/components/providers/forms/ProviderForm.tsx:444-481`, `src/components/providers/forms/ProviderForm.tsx:713-736`, `src/components/providers/forms/hooks/useApiKeyState.ts:55-61`, `src/components/providers/forms/hooks/useBaseUrlState.ts:87-99`, `src/components/providers/forms/hooks/useModelState.ts:146-150`, `src/components/providers/forms/hooks/useTemplateValues.ts:115-160`, `src/components/providers/forms/hooks/useCommonConfigSnippet.ts:203-208`, `src/components/providers/forms/CommonConfigEditor.tsx:56-62`

**Problem.** Concrete: in a Claude provider, add `"permissions": {"allow": ["Bash"]}` or change any env var in the JSON editor, then type in API key, base URL, a model field or a template value, or toggle common config or Extract. The handler rebuilds JSON from the pre-edit snapshot and overwrites settingsConfig. The root re-renders and CommonConfigEditor resets its local value, so the raw edit disappears; if unnoticed, it is lost on Save. Extract pulls from the stale snapshot. A template edit while the JSON is temporarily invalid replaces the whole config with the preset.

**Evidence.**

The raw editor writes RHF without re-rendering the root (src/components/providers/forms/ProviderForm.tsx:2466-2467):
```
                value={form.getValues("settingsConfig")}
                onChange={(value) => form.setValue("settingsConfig", value)}
```
src/components/providers/forms/CommonConfigEditor.tsx:57 says so itself: `// (parent uses form.getValues which doesn't trigger re-renders)`. The root watches only websiteUrl and name (1582, 2342). Every Claude hook receives a render-time snapshot of form.getValues("settingsConfig") (449, 460, 479, 716, 729) and rebuilds the whole config from it, e.g. src/components/providers/forms/hooks/useApiKeyState.ts:59-61:
```
      const configString = setApiKeyInConfig(
        initialConfig || "{}",
        key.trim(),
```
The same happens in useBaseUrlState.ts:94 (`const config = JSON.parse(settingsConfig || "{}");`), useModelState.ts:150 (`latestConfigRef.current = settingsConfig;`, assigned during render) and useCommonConfigSnippet.ts:205-206 (toggle and extract). useTemplateValues.ts:157-158 replaces the config with the full preset when the current JSON doesn't parse:
```
  } catch {
    return JSON.stringify(replacedConfig, null, 2);
```
The OpenCode/OpenClaw/Hermes hooks already avoid this with a getter (ProviderForm.tsx:865: `getSettingsConfig: () => form.getValues("settingsConfig"),`).

**Proposal.** Read the latest value inside handlers. Pass `getSettingsConfig = () => form.getValues("settingsConfig")` into useApiKeyState, useBaseUrlState, useModelState, useTemplateValues and useCommonConfigSnippet and use it in every handler, the pattern the additive-app hooks already follow. For display sync, subscribe once with `useWatch({ control: form.control, name: "settingsConfig" })` and pass that reactive value instead of form.getValues() at render. Move onConfigChange out of the setTemplateValues updater. In applyTemplateValuesToConfigString, return an error instead of the full preset when the current JSON doesn't parse.

**Acceptance criteria**

- [ ] Component test: after a raw JSON edit adding a top-level key, typing in the API key field keeps that key in the submitted settingsConfig.
- [ ] The same holds for base URL, model fields, template values, the common-config toggle and Extract (Extract reads the edited text).
- [ ] A template-value change while the JSON is invalid leaves the editor text unchanged and shows an error.
- [ ] No Claude hook takes a value of form.getValues() captured at render as its config source.

_Related:_ provider-forms-core#3

---

<a id="ccs-070"></a>

### CCS-070 — Fix protocol-specific base-URL paths in OpenCode, OpenClaw and Hermes presets

**P1** · Fix (bug) · effort **S** · area `presets-i18n-icons` (Presets, i18n & icons) · epic E3 (Provider domain, forms and presets) · confidence medium

**Where:** `src/config/opencodeProviderPresets.ts:1485`, `src/config/opencodeProviderPresets.ts:1688`, `src/config/opencodeProviderPresets.ts:1747`, `src/config/opencodeProviderPresets.ts:1777`, `src/config/opencodeProviderPresets.ts:1807`, `src/config/opencodeProviderPresets.ts:1837`, `src/config/openclawProviderPresets.ts:827`, `src/config/openclawProviderPresets.ts:2170`, `src/config/openclawProviderPresets.ts:2264`, `src/config/openclawProviderPresets.ts:2304`, `src/config/hermesProviderPresets.ts:1452`, `src/config/codexProviderPresets.ts:282`, `src/config/codexProviderPresets.ts:319`, `src/config/geminiProviderPresets.ts:229`

**Problem.** These apps write the preset URL straight into the CLI config, with no proxy rewriting and no URL normalization. The first request therefore goes to the wrong path: OpenCode calls https://cc-api.pipellm.ai/messages, OpenClaw calls .../v1/v1/messages, Hermes calls integrate.api.nvidia.com/chat/completions, and Kimi For Coding hits the non-coding endpoint, so coding-plan usage detection also misses it. Users get a 404 or auth error right after an apparently successful setup. Five of the six affected OpenCode presets are promoted partners.

**Evidence.**

OpenCode presets with npm "@ai-sdk/anthropic": 12 of 18 put /v1 in baseURL (the SDK posts to `${baseURL}/messages`; its default base is https://api.anthropic.com/v1), but 6 use the bare host (1485 pipellm, 1688 aigocode, 1747 aicodemirror, 1777 claudecn, 1807 runapi, 1837 crazyrouter). OpenClaw "anthropic-messages" presets: 16 of 19 use the bare host (the Anthropic SDK appends /v1/messages), but 3 add /v1 (2170 crazyrouter, 2264 modelverse.cn, 2304 cp.compshare.cn). The Claude presets for the same vendors use the root (claude:1027, 1067, 1086).
```
opencodeProviderPresets.ts:1658:        baseURL: "https://api.cubence.com/v1",
opencodeProviderPresets.ts:1485:        baseURL: "https://cc-api.pipellm.ai",
openclawProviderPresets.ts:2170:      baseUrl: "https://cn.crazyrouter.com/v1",
openclawProviderPresets.ts:827:      baseUrl: "https://api.kimi.com/v1",
hermesProviderPresets.ts:1452:      base_url: "https://integrate.api.nvidia.com",
proxy.rs:712:        // OpenCode and OpenClaw don't support proxy features, always return false
```
OpenClaw Kimi For Coding is the only preset pointing at api.kimi.com/v1. claude:487, codex:606, opencode:859 and hermes:700 all use api.kimi.com/coding[/v1], and backend coding_plan.rs:27 detects `url.contains("api.kimi.com/coding")`. Its contextWindow is 131072 (834) versus 262144 elsewhere, and templateValues 845-846 repeat the wrong URL. Hermes Nvidia uses api_mode chat_completions with the bare host, while codex:1004, opencode:1458 and openclaw:1711 use /v1. To verify (lower confidence): Codex Unity2.ai (282) and FennoAI (319) use the bare host while OpenCode/OpenClaw/Hermes use /v1 for the same vendors; Gemini Cubence endpointCandidates (geminiProviderPresets.ts:229-234) end in /v1 while the base URL is the bare host.

**Proposal.** Make every URL follow its protocol's convention:
- Add /v1 to the six OpenCode @ai-sdk/anthropic presets.
- Remove /v1 from the three OpenClaw anthropic-messages presets (the same bug CHANGELOG.md:1144 fixed once before).
- Set OpenClaw Kimi For Coding to https://api.kimi.com/coding/v1, apply it to the templateValues placeholder/defaultValue too, set contextWindow to 262144, and use the same apiKeyUrl as Codex. Kimi's coding plan enforces a User-Agent whitelist that excludes OpenClaw (userAgentPresets.ts:4-12). Test the endpoint with OpenClaw's UA, and if it is rejected, ship a whitelisted User-Agent in settingsConfig.headers, as the E-FlowCode preset does.
- Add /v1 to Hermes Nvidia.
- Check Codex Unity2.ai/FennoAI and the Gemini Cubence endpointCandidates against vendor docs, then fix or document them.

Lock this down with the per-protocol rule in the catalog invariant test (#9).

**Acceptance criteria**

- [ ] Every OpenCode preset with npm "@ai-sdk/anthropic" has a baseURL ending in /v1, or appears on an explicit, commented exception list.
- [ ] No OpenClaw "anthropic-messages" preset and no Hermes "anthropic_messages" preset has a base URL ending in /v1.
- [ ] OpenClaw Kimi For Coding baseUrl, templateValues placeholder and defaultValue all equal https://api.kimi.com/coding/v1, and contextWindow equals 262144.
- [ ] Hermes Nvidia base_url equals https://integrate.api.nvidia.com/v1.
- [ ] A unit test enforces the per-protocol path rules above for every catalog.

_Related:_ presets-i18n-icons#1

---

<a id="ccs-071"></a>

### CCS-071 — Make FullScreenPanel stack-aware so Escape and scroll lock affect only the top panel

**P1** · Fix (bug) · effort **M** · area `feature-panels-ui` (Feature panels & UI primitives) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/common/FullScreenPanel.tsx:44-51`, `src/components/common/FullScreenPanel.tsx:60-84`, `src/components/common/FullScreenPanel.tsx:128-137`, `src/components/providers/EditProviderDialog.tsx:225-228`, `src/components/providers/forms/CommonConfigEditor.tsx:266`, `src/components/providers/forms/EndpointSpeedTest.tsx:482`, `src/App.tsx:610`

**Problem.** Each open FullScreenPanel adds its own keydown listener on window, and stopPropagation() cannot stop other listeners on the same target. Panels nest in several places: the Edit/Add Provider panel opens the 'edit common config' panel (CommonConfigEditor.tsx:266), the Codex/Gemini common-config modals, or EndpointSpeedTest (:482). With two panels open, one Escape runs both handlers and closes both. The panel never moves focus into itself, so after the inner panel opens, focus is still on the opener button (or body), which is not an editable target. The first Escape therefore also closes EditProviderDialog, whose onClose has no unsaved-changes check, and the user's provider edits are lost. Closing an inner panel also sets body overflow to '' while the outer panel is still open. That removes the scroll lock and the flag App.tsx:610 checks before running its global Escape navigation. The container also has no role=dialog, aria-modal, focus trap or focus restore, and the back button (128-137) has no accessible name.

**Evidence.**

> src/components/common/FullScreenPanel.tsx:49: document.body.style.overflow = "";
> src/components/common/FullScreenPanel.tsx:70: if (isTextEditableTarget(event.target)) {
> src/components/common/FullScreenPanel.tsx:74: event.stopPropagation(); // 阻止事件继续冒泡到 window，避免触发 App.tsx 的全局监听
> src/components/common/FullScreenPanel.tsx:75: onCloseRef.current();
> src/components/common/FullScreenPanel.tsx:80: window.addEventListener("keydown", handleKeyDown, false);
> src/components/providers/EditProviderDialog.tsx:228: onClose={() => onOpenChange(false)}
> src/App.tsx:610: if (document.body.style.overflow === "hidden") return;

**Proposal.** Keep a module-level stack of open panel ids (or a small useOverlayStack hook): push an id when isOpen becomes true, and remove it on close or unmount. In handleKeyDown, act only when this panel is on top, and call preventDefault() once handled. Replace the overflow toggle with a reference count: lock when the count goes from 0 to 1, and restore the saved value when it returns to 0. Add role='dialog', aria-modal='true' and aria-labelledby to the container. Move focus into the panel on open and back to the opener on close (Radix FocusScope or a small manual implementation), and give the back button an aria-label. Test it by rendering the real component; today it is mocked with vi.mock in the EditProviderDialog, CommonConfigEditor, CommonConfigModalBehavior and PricingEditModal tests.

**Acceptance criteria**

- [ ] With two nested open panels, one Escape keydown dispatched on document.body calls only the inner panel's onClose.
- [ ] document.body.style.overflow stays 'hidden' after the inner panel closes, and is restored only after the last open panel closes.
- [ ] The panel has role='dialog', aria-modal='true' and an accessible name equal to its title; getByRole('button', { name: <back label> }) finds the back button.
- [ ] Opening a panel moves focus inside it, and closing it returns focus to the element that opened it.
- [ ] A test that renders the real FullScreenPanel (not mocked) covers these cases.

_Related:_ feature-panels-ui#2

---

<a id="ccs-072"></a>

### CCS-072 — Detect conflicting same-ID MCP specs on import and deep link instead of overwriting

**P2** · Fix (bug) · effort **M** · area `live-config-apps-mcp` (Live config: Hermes, Claude Desktop, OpenClaw, OpenCode; MCP sync) · epic E2 (Live config, MCP, skills and prompts) · confidence high

**Where:** `src-tauri/src/services/mcp.rs:383-395`, `src-tauri/src/lib.rs:761-764`, `src-tauri/src/mcp/gemini.rs:125`, `src-tauri/src/services/provider/mod.rs:2743`, `src-tauri/src/deeplink/mcp.rs:100-115`, `src-tauri/src/deeplink/mcp.rs:131-134`, `src-tauri/tests/mcp_commands.rs:543-585`

**Problem.** Suppose a user has `filesystem` scoped to /work/a in Claude and /work/b in Gemini, or `github` as a docker stdio server in Claude and an http server in Gemini. On the first Gemini provider switch after installing CC Switch, Gemini's definition (paths, tokens in env, transport) is replaced by Claude's, with no warning.

A deep link carrying an updated config for an existing id is reported as imported. In fact the old spec is kept and pushed to the newly enabled apps.

**Evidence.**

Each of the six import wrappers keeps whichever spec was imported first and only flips the app flag (services/mcp.rs:384-388):
```
// 已存在：仅启用 Gemini，不覆盖其他字段（与导入模块语义保持一致）
let to_save = if let Some(existing_server) = existing.get(&server.id) {
    let mut merged = existing_server.clone();
    merged.apps.gemini = true;
    merged
```
First launch imports Claude first (lib.rs:761-764 `if app_state.db.is_mcp_table_empty().unwrap_or(false) {` ... `McpService::import_from_claude(&app_state)`), so Claude's definition wins. The next Gemini projection, triggered by provider/mod.rs:2743, then overwrites Gemini's own entry with it (mcp/gemini.rs:125 `current.insert(id.to_string(), server_spec.clone());`).

Deep links do the same and still report success:
- deeplink/mcp.rs:101 `// Server exists - merge apps only, keep other fields unchanged`
- deeplink/mcp.rs:109 `server: existing.server.clone(), // Keep existing server config`
- deeplink/mcp.rs:131-133 `match McpService::upsert_server(state, server) {` / `Ok(_) => {` / `imported_ids.push(id.clone());`

The only multi-app import test seeds identical specs (mcp_commands.rs:552-571: both use `command = "echo"`).

**Proposal.** Add `normalize_spec`, which defaults the type, treats a url as http, strips UI fields, unwraps Windows `cmd /c`, and maps httpUrl to url. When an id already exists, compare the normalized specs:
- Equal: merge the app flags, as today.
- Different: import under a suffixed id (for example `github-gemini`), or record a conflict and leave that app disabled. List conflicts in the import result.

For deep links, return a conflict entry (or require an explicit overwrite flag) instead of counting the server as imported.

Implement this once, in the shared import loop from the McpTarget refactor.

**Acceptance criteria**

- [ ] Importing a same-id server whose Claude and Gemini specs differ leaves Gemini's settings.json entry unchanged after sync_all_enabled, and the conflict is reported.
- [ ] Specs that are equal after normalization still merge into one server with both flags set (the existing test passes).
- [ ] A deep link with a different spec for an existing id is not listed in imported_ids and is reported as a conflict.

_Related:_ live-config-apps-mcp#5

---

<a id="ccs-073"></a>

### CCS-073 — Make Codex history migrations skip failing files instead of aborting the whole run

**P2** · Fix (reliability) · effort **M** · area `live-config-codex-gemini-grok` (Live config: Codex, Gemini, Grok) · epic E2 (Live config, MCP, skills and prompts) · confidence high

**Depends on:** [CCS-014](#ccs-014)

**Where:** `src-tauri/src/codex_history_migration.rs:961-983`, `src-tauri/src/codex_history_migration.rs:1028-1031`, `src-tauri/src/codex_history_migration.rs:1060-1073`, `src-tauri/src/codex_history_migration.rs:391-401`, `src-tauri/src/codex_history_migration.rs:659-705`, `src-tauri/src/codex_history_migration.rs:853-862`, `src-tauri/src/codex_history_migration.rs:143-160`, `src-tauri/src/lib.rs:610-668`

**Problem.** One unreadable or busy rollout, or one provider with bad TOML, blocks the migration permanently. Files after it in directory order are never moved, so third-party history stays split across buckets and the unified view misses sessions. Every app launch re-reads the whole ~/.codex/sessions tree, and the user is never told, because the failure only reaches the log file.

**Evidence.**

Every per-item step propagates with `?`, so the first failure ends the run before the marker is written (codex_history_migration.rs:972-978):
```
for file_path in files {
    if rewrite_codex_session_file_for_provider_bucket(
        &file_path,
        codex_dir,
        &source_provider_ids,
        backup_root,
    )? {
```
Per-file failure sources:
- `let content = fs::read_to_string(path).map_err(|e| AppError::io(path, e))?;` (1031) fails with InvalidData on any non-UTF-8 byte, for example a rollout cut off mid-character by a crash, and with NotFound if the file is deleted after the scan.
- ensure_codex_session_file_unchanged returns "Codex session file changed during migration" for any session being written (1066-1070).

The template migration aborts on the first stored provider whose TOML doesn't parse: `let Some(migrated_config_text) = migrate_provider_config_template_to_custom(config_text)?` (682), with `.map_err(|e| AppError::Message(format!("Invalid Codex config.toml: {e}")))?;` (862).

Startup only logs the failure (`log::warn!("✗ Codex history provider bucket migration failed: {e}");`, lib.rs:628). The next launch starts over and reads every rollout in full again.

**Proposal.** Collect errors per item instead of returning on the first one:
- Keep going past failing files, DBs and providers, and return counts plus the first N failures in the outcome.
- Write the completion marker only when nothing failed. Record transient busy files as pending so a cheaper retry can target just them.
- Read rollouts with BufReader line by line, stop once the session_meta line is handled, and treat invalid UTF-8 in other lines as opaque bytes.
- Skip providers with unparseable TOML, list them in the outcome, and still migrate the rest.
- Send the outcome to the frontend (toggle response or an event) so failures show up in the UI.

**Acceptance criteria**

- [ ] Test: of three rollouts, the middle one has invalid UTF-8 in a later line. The other two are migrated, and the outcome reports at most one failure.
- [ ] Test: a stored Codex provider with invalid TOML is skipped and reported, and the remaining providers are migrated.
- [ ] A rerun after a partial run touches only the remaining files, and the existing idempotency tests still pass.
- [ ] The settings UI can show the pending or failed count; the result is no longer visible only in logs.

_Related:_ live-config-codex-gemini-grok#7

---

<a id="ccs-074"></a>

### CCS-074 — Normalize curly quotes only when they break TOML parsing, not inside string values

**P2** · Fix (bug) · effort **S** · area `provider-forms-apps-list` (Per-app provider forms & provider list) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src/utils/textNormalization.ts:7-22`, `src/components/providers/forms/hooks/useCodexConfigState.ts:259-263`, `src/utils/providerConfigUtils.ts:795`, `src/utils/providerConfigUtils.ts:1262`, `src/utils/providerConfigUtils.ts:1422`, `src/components/mcp/McpFormModal.tsx:226`, `src/components/providers/forms/hooks/useCodexConfigState.ts:259-273`, `src/components/providers/forms/ProviderForm.tsx:1287-1290`, `src/components/providers/forms/ProviderForm.tsx:627-636`, `src/utils/providerConfigUtils.ts:418-422`, `src/utils/providerConfigUtils.ts:791-795`, `src/utils/providerConfigUtils.ts:1257-1262`, `src-tauri/src/codex_config.rs:239-241`

**Problem.** Valid TOML such as developer_instructions = "请用“简体中文”回答" or note = 'it’s' becomes "请用"简体中文"回答" or 'it's', which is invalid TOML. This happens as soon as the user types, or touches any structured Codex field. Typographic quotes are common in Chinese text, yet they cannot be entered in Codex instructions, and the backend then rejects the save with a parse error.

**Evidence.**

normalizeTomlText (an alias of normalizeQuotes) replaces every typographic quote in the whole document (textNormalization.ts:9-15):
```
  return (
    text
      // 双引号族 → "
      .replace(/[“”„‟＂]/g, '"')
      // 单引号族 → '
      .replace(/[‘’＇]/g, "'")
  );
```
It runs on every keystroke in the Codex config editor (useCodexConfigState.ts:262 `const normalized = normalizeTomlText(value);`). It also runs first in every Codex setter, and the normalized text becomes the new document (providerConfigUtils.ts:795, 903, 1012, 1187, 1262, 1422).

**Proposal.** Make normalization parse-aware. If the text already parses (smol-toml), return it unchanged. Otherwise try the normalized text and use it only if it parses; if not, return the original. Skip the work entirely when the text contains no curly quotes, which keeps the per-keystroke editor call cheap. Apply the same rule in McpFormModal.

Also covers: Stop rewriting curly quotes across Codex config.toml on every keystroke and save (provider-forms-core#4)

**Acceptance criteria**

- [ ] Unit test: a config with “…” inside a basic string comes back unchanged from normalizeTomlText and from setCodexBaseUrl.
- [ ] Unit test: model = “gpt-5” (curly quotes used as delimiters) is still normalized into valid TOML.
- [ ] Typing ’ inside a literal string in the Codex editor does not change the editor value.
- [ ] Typing `x = "a “b” c"` into the Codex config editor leaves the text byte-identical.
- [ ] `model = “gpt-5”` (curly delimiters) is still recoverable, via the fix action or auto-fix that only happens because the original fails to parse.
- [ ] Saving a non-official provider whose wire_api is already "responses" stores config.toml byte-identical, including triple-quoted strings with consecutive blank lines.
- [ ] Unit tests cover normalizeTomlText, setCodexWireApi and setCodexBaseUrl with curly quotes inside string values.

_Related:_ provider-forms-apps-list#7, provider-forms-core#4

---

<a id="ccs-075"></a>

### CCS-075 — Persist preset partner metadata (isPartner, partnerPromotionKey) without draft endpoints

**P2** · Fix (bug) · effort **S** · area `provider-forms-core` (Provider editor core) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src/components/providers/forms/ProviderForm.tsx:1391-1454`, `src/components/providers/forms/ProviderForm.tsx:1569-1570`, `src/components/providers/forms/ProviderForm.tsx:2571-2575`, `src/components/providers/AddProviderDialog.tsx:124-131`, `src-tauri/src/services/provider/gemini_auth.rs:37-56`, `src-tauri/src/services/provider/live.rs:1640-1658`, `src/config/geminiProviderPresets.ts:36-45`, `src/components/providers/ProviderCard.tsx:456`

**Problem.** Concrete: add Gemini 'Google Official' and rename it 'Gemini OAuth'. With no partnerPromotionKey, the backend classifies it as Generic. Switching then fails with 'missing GEMINI_API_KEY' once env has any key (e.g. GEMINI_MODEL), or writes selectedType gemini-api-key, which breaks OAuth login. Also, every partner preset added without opening the speed test lacks meta.isPartner, so the partner badge (ProviderCard.tsx:456) never shows: a business-visible regression for Claude, Codex and Gemini partner presets.

**Evidence.**

Partner fields reach meta only inside the draft-endpoint branch (src/components/providers/forms/ProviderForm.tsx:1411 `if (!isEditMode && draftCustomEndpoints.length > 0) {`, then 1441-1445):
```
      if (activePreset?.partnerPromotionKey) {
        mergedMeta = {
          ...(mergedMeta ?? {}),
          partnerPromotionKey: activePreset.partnerPromotionKey,
        };
```
Outside it, only an unused top-level flag is set (1396-1398: `payload.isPartner = activePreset.isPartner;`). AddProviderDialog forwards only `...(values.meta ? { meta: values.meta } : {})` (src/components/providers/AddProviderDialog.tsx:131). Draft endpoints come only from the speed test, which is hidden for official presets (1569-1570: `category !== "official" && category !== "cloud_provider"`). Google Official is `category: "official"` with `partnerPromotionKey: "google-official"` (src/config/geminiProviderPresets.ts:44-45). The backend trusts that key first, then falls back to the name (src-tauri/src/services/provider/gemini_auth.rs:53-56):
```
    let name_lower = provider.name.to_ascii_lowercase();
    if name_lower == "google" || name_lower.starts_with("google ") {
        return GeminiAuthType::GoogleOfficial;
    }
```
Generic providers go through `validate_gemini_settings_strict(&provider.settings_config)?;` and `write_packycode_settings()` (live.rs:1642, 1657). Lines 1424-1432 (`hadEndpoints`/`needsClearEndpoints`) are dead inside `!isEditMode`.

**Proposal.** In nextMeta, set partner fields for new providers independent of endpoints: `isPartner: activePreset?.isPartner ? true : baseMeta?.isPartner` and `partnerPromotionKey: activePreset?.partnerPromotionKey ?? baseMeta?.partnerPromotionKey`. Keep the endpoint block for custom_endpoints only and delete the dead hadEndpoints/needsClearEndpoints branch. Drop the unused `isPartner` from ProviderFormValues/payload (ProviderForm.tsx:2574). Cover it in the builder tests.

**Acceptance criteria**

- [ ] Adding Google Official without opening the speed test stores meta.partnerPromotionKey === "google-official".
- [ ] Adding any preset with isPartner: true stores meta.isPartner === true whether or not draft endpoints exist.
- [ ] Editing a provider preserves existing isPartner/partnerPromotionKey.
- [ ] The unused top-level isPartner field and the dead needsClearEndpoints branch are removed.

_Related:_ provider-forms-core#6

---

<a id="ccs-076"></a>

### CCS-076 — Reset preset-scoped state on preset switch (apiFormat, key field, full URL, endpoints)

**P2** · Fix (bug) · effort **S** · area `provider-forms-core` (Provider editor core) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src/components/providers/forms/ProviderForm.tsx:1662-1692`, `src/components/providers/forms/ProviderForm.tsx:1707-1728`, `src/components/providers/forms/ProviderForm.tsx:1826-1833`, `src/components/providers/forms/ProviderForm.tsx:344-350`, `src/components/providers/forms/ProviderForm.tsx:596-614`, `src/components/providers/AddProviderDialog.tsx:160-165`

**Problem.** Concrete: (a) pick a Claude preset with apiFormat openai_chat, switch to Custom and enter an Anthropic-compatible endpoint. It saves with meta.apiFormat "openai_chat", so the local proxy converts requests to OpenAI Chat and the upstream rejects them. (b) Enable 'full URL' on Codex preset A, then switch to preset B. B is saved with isFullUrl: true, so requests go to B's base URL verbatim. (c) Add a custom endpoint in A's speed test, then switch to B. A's URL becomes B's custom endpoint and suppresses B's own candidates. All of this stays invisible until requests fail.

**Evidence.**

The custom branch resets the form and the per-app editors but none of the Claude-local state (src/components/providers/forms/ProviderForm.tsx:1664-1666; the branch ends at 1692):
```
    if (value === "custom") {
      setActivePreset(null);
      form.reset(defaultValues);
```
Only the Claude-preset branch resets these (1826-1833):
```
    if (preset.apiFormat) {
      setLocalApiFormat(preset.apiFormat);
    } else {
      setLocalApiFormat("anthropic");
    }

    setLocalApiKeyField(preset.apiKeyField ?? "ANTHROPIC_AUTH_TOKEN");
    setLocalIsFullUrl(false);
```
The Codex preset branch (1707-1728) resets neither localIsFullUrl nor localCodexAnthropicAuthField, ImpersonateClaudeCode or MaxOutputTokens (declared at 596-614). Draft endpoints are cleared only in the initialData effect (348-350):
```
    if (!initialData) {
      setDraftCustomEndpoints([]);
    }
```
Any non-empty custom_endpoints makes AddProviderDialog skip the chosen preset's endpointCandidates (src/components/providers/AddProviderDialog.tsx:160-165, `const hasCustomEndpoints = providerData.meta?.custom_endpoints && ...`).

**Proposal.** Add one `resetPresetScopedState(preset: PresetEntry | null)` called from every handlePresetChange branch, including custom. It sets apiFormat/apiKeyField from the preset (or defaults), isFullUrl=false, draftCustomEndpoints=[], and the Codex anthropic auth field, impersonation and max output tokens to defaults. Call it from the initialData effect too, so new-mode init and preset switches share one code path.

**Acceptance criteria**

- [ ] Switching from an openai_chat Claude preset to Custom yields apiFormat "anthropic" and apiKeyField "ANTHROPIC_AUTH_TOKEN" in the submitted meta.
- [ ] draftCustomEndpoints is empty after any preset change (component test across two presets).
- [ ] A Codex preset change resets isFullUrl and the anthropic-specific options.

_Related:_ provider-forms-core#7

---

<a id="ccs-077"></a>

### CCS-077 — Localize provider-form validation messages and add the two missing i18n keys

**P2** · Fix (i18n) · effort **M** · area `provider-forms-core` (Provider editor core) · epic E3 (Provider domain, forms and presets) · confidence high

**Depends on:** [CCS-002](#ccs-002)

**Where:** `src/components/providers/forms/ProviderForm.tsx:1071-1073`, `src/components/providers/forms/hooks/useCodexCommonConfig.ts:324-326`, `src/lib/schemas/provider.ts:8-44`, `src/utils/providerConfigUtils.ts:83-103`, `src/components/providers/forms/hooks/useCommonConfigSnippet.ts:261`, `src/components/providers/forms/hooks/useCodexConfigState.ts:177-181`, `src/components/providers/forms/hooks/useGeminiConfigState.ts:129-131`, `src/components/providers/forms/hooks/useManagedAuth.ts:85`, `src/components/providers/forms/hooks/useCodexTomlValidation.ts:30`, `src/lib/schemas/provider.ts:6-36`, `src/lib/schemas/provider.ts:40`, `src/lib/schemas/provider.ts:44`, `src/components/ui/form.tsx:137`, `src/components/providers/forms/BasicFormFields.tsx:158-170`

**Problem.** English and Japanese users see Chinese errors for invalid URLs, empty or invalid config and common-config failures. Chinese users see English auth, config and device-code errors. This adds to the 30-key zh-TW gap tracked elsewhere.

**Evidence.**

Two keys used in scope are missing from all four locales (en, zh, zh-TW, ja; checked by loading each JSON): `providerForm.providerKeyStatusLoading` (src/components/providers/forms/ProviderForm.tsx:1071, 1100, 1126) and `codexConfig.noCommonConfigToApply` (src/components/providers/forms/hooks/useCodexCommonConfig.ts:324). The latter exists only as geminiConfig.noCommonConfigToApply (en.json:1357). Every locale therefore shows the Chinese default:
```
          t("providerForm.providerKeyStatusLoading", {
            defaultValue: "正在加载供应商标识状态，请稍后再试",
          }),
```
Zod messages rendered through FormMessage are hardcoded Chinese: src/lib/schemas/provider.ts:40 `websiteUrl: z.string().url("请输入有效的网址").optional().or(z.literal("")),` and :44 `.min(1, "请填写配置内容")`; parseJsonError builds Chinese text (8-35). So does validateJsonConfig (src/utils/providerConfigUtils.ts:83 `return `${fieldName}必须是 JSON 对象`;`, 87, 103), with Chinese field names passed at useCommonConfigSnippet.ts:261 and 340. Editor errors are hardcoded English: useCodexConfigState.ts:177 `return "Auth JSON must be an object";`, useGeminiConfigState.ts:131 `return "Invalid JSON format";`, useManagedAuth.ts:85 and 121 `setError("Device code expired. Please try again.");`. useCodexTomlValidation.ts:30 falls back to `"TOML 格式错误"`.

**Proposal.** Add the two keys to all four locale files. Turn providerSchema into `createProviderSchema(t)`, or use message keys that FormMessage translates. Make validateJsonConfig, updateCommonConfigSnippet and parseJsonError return error codes with params, translated at the call site. Replace the English literals in useCodexConfigState, useGeminiConfigState and useManagedAuth with t() keys. Add a vitest check that every literal t("...") key under src/components/providers/forms exists in en/zh/zh-TW/ja.

Also covers: Localize provider-form validation messages and delete the three unused zod schemas (frontend-shell-data#9)

**Acceptance criteria**

- [ ] Both missing keys exist in en, zh, zh-TW and ja.
- [ ] With language 'en', an invalid website URL and an invalid Claude config show English messages (component test).
- [ ] No user-facing CJK or English literals remain in provider.ts or the listed hooks outside t() defaultValues.
- [ ] A key-coverage test fails when a forms/ t() key is missing from any locale.
- [ ] With the language set to 'en', a website URL of 'example.com' shows an English validation message.
- [ ] In the en locale, the invalid-JSON error contains no CJK characters and still reports line/column or position.
- [ ] Every file left in src/lib/schemas has at least one importer, and typecheck passes.

_Related:_ provider-forms-core#9, frontend-shell-data#9

---

<a id="ccs-078"></a>

### CCS-078 — Correct OpenClaw preset costs (~1000x too low) and the Bedrock Haiku model id/pricing

**P2** · Fix (bug) · effort **S** · area `presets-i18n-icons` (Presets, i18n & icons) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src/config/openclawProviderPresets.ts:681`, `src/config/openclawProviderPresets.ts:835`, `src/config/openclawProviderPresets.ts:963`, `src/config/openclawProviderPresets.ts:637`, `src/config/openclawProviderPresets.ts:2498`, `src/config/openclawProviderPresets.ts:2501`, `src/i18n/locales/en.json:2014`, `src-tauri/src/database/schema.rs:1597`, `src-tauri/src/database/schema.rs:2146`

**Problem.** OpenClaw users who start from these presets see GLM, MiniMax, Kimi, Qwen, KAT and Ling usage cost reported about 300-1400x too low. The CC Switch form labels the same numbers as $/M, so they look wrong there as well. The Bedrock preset points at a Haiku id that does not exist, so selecting Haiku fails, and even with the right id it would be under-priced by 20%.

**Evidence.**

14 of about 59 cost objects (lines 681, 719, 757, 796, 835, 963, 1000, 1038, 1087, 1124, 1575, 1613, 1649, 1719) hold values of 0.001-0.006. Every other entry is in USD per 1M tokens.
```
openclawProviderPresets.ts:681 (glm-5.1)
          cost: { input: 0.001, output: 0.001 },
openclawProviderPresets.ts:637 (deepseek-v4-pro)
          cost: { input: 1.68, output: 3.36 },
openclawProviderPresets.ts:2498,2501
          id: "anthropic.claude-haiku-4-5-20251022-v1:0",
          cost: { input: 0.8, output: 4, cacheRead: 0.08, cacheWrite: 1 },
en.json:2014     "inputCost": "Input Cost ($/M tokens)",
```
The backend pricing table (schema.rs:1953 "国产模型 (USD/1M tokens)") lists glm-5.1 at 1.4/4.4 (2146), minimax-m2.7 at 0.30/1.20 (2126-2130) and claude-haiku-4-5-20251001 at 1/5/0.10/1.25 (1597-1602). 0.8/4 is the older Haiku 3.5 price. The Bedrock Haiku id elsewhere is the 20251001 release with an inference-profile prefix (claudeProviderPresets.ts:1340-1341 and opencodeProviderPresets.ts:166: `global.anthropic.claude-haiku-4-5-20251001-v1:0`). The OpenClaw Bedrock ids at 2486/2492/2498 have no prefix.

**Proposal.** Convert the 14 entries to USD per 1M tokens, using the backend pricing table values where the model is listed. Change the Bedrock Haiku id to the 20251001 release with the same inference-profile prefix the OpenCode and Claude Bedrock presets use, and apply the prefix to Opus/Sonnet too. Set Haiku cost to 1/5/0.1/1.25. Add invariant tests: any non-zero OpenClaw cost.input must be >= 0.01, and costs for models in the backend table must match it.

**Acceptance criteria**

- [ ] Every non-zero cost.input and cost.output in openclawProviderPresets is >= 0.01 (USD per 1M tokens), enforced by a unit test.
- [ ] OpenClaw costs for glm-5.1, minimax-m2.7 and claude-haiku-4-5 equal the values in src-tauri/src/database/schema.rs.
- [ ] The OpenClaw Bedrock Haiku id uses the 20251001 release and the same inference-profile prefix as the OpenCode/Claude Bedrock presets.

_Related:_ presets-i18n-icons#5

---

<a id="ccs-079"></a>

### CCS-079 — Keep monochrome provider icons visible in dark mode (#000000 on currentColor SVGs)

**P2** · Fix (ux) · effort **S** · area `presets-i18n-icons` (Presets, i18n & icons) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `src/components/ProviderIcon.tsx:14`, `src/components/ProviderIcon.tsx:56`, `src/components/providers/ProviderCard.tsx:352`, `src/icons/extracted/metadata.ts:85`, `src/icons/extracted/metadata.ts:328`, `src/icons/extracted/metadata.ts:658`, `src/config/claudeProviderPresets.ts:1224`, `src/config/codexProviderPresets.ts:1354`, `src/index.css:49`

**Problem.** In dark theme, the GitHub Copilot, Codex OAuth (OpenAI), Xiaomi MiMo, CrazyRouter and AMux icons are nearly invisible in the provider list, the preset grid and the IconPicker. The color is saved on each provider (ProviderCard reads provider.iconColor), so providers created earlier stay broken even after the presets are fixed.

**Evidence.**

23 preset entries set iconColor "#000000" on icons whose inline SVG uses fill="currentColor": xiaomimimo x12, crazyrouter x7, github x2, openai x2. Metadata gives near-black defaults to currentColor icons as well: amux #000000 (metadata.ts:85), github #181717 (:328), xiaomimimo #000000 (:658). These defaults apply whenever no color is passed.
```
ProviderIcon.tsx:14
  color?: string; // 自定义颜色 (Deprecated, kept for compatibility but ignored for SVG)
ProviderIcon.tsx:57-58
    if (color && typeof color === "string" && color.trim() !== "") {
      return color;
ProviderCard.tsx:360
              color={provider.iconColor}
```
ProviderIcon sets the color as CSS `color`, which drives currentColor. The icon sits on a `bg-muted` tile (ProviderCard.tsx:352), and in dark theme --muted is 240 5% 18% (index.css:49). Black on that tile is about 1.5:1 contrast, below the 3:1 that WCAG 1.4.11 requires.

**Proposal.** Drop the black/near-black iconColor (or use "currentColor") in presets and metadata for currentColor icons. In ProviderIcon, ignore a stored color whose contrast against the current theme background is below 3:1 and fall back to text-foreground; this also fixes providers already saved with #000000. Correct the misleading prop comment. Add a catalog test for the color/icon pairing.

**Acceptance criteria**

- [ ] In dark mode, the GitHub Copilot, Codex OAuth, Xiaomi MiMo, CrazyRouter and AMux provider cards render their icon at >= 3:1 contrast against the bg-muted tile.
- [ ] A provider already saved with iconColor "#000000" renders legibly in dark mode without a data migration (ProviderIcon unit test).
- [ ] A catalog test fails if any preset pairs a currentColor icon with an iconColor below 3:1 contrast against hsl(240 5% 18%).

_Related:_ presets-i18n-icons#6

---

<a id="ccs-080"></a>

### CCS-080 — Keep cwd, unknown fields and the server ID when applying the MCP wizard in edit mode

**P2** · Fix (bug) · effort **S** · area `feature-panels-ui` (Feature panels & UI primitives) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/mcp/McpWizardModal.tsx:97-133`, `src/components/mcp/McpWizardModal.tsx:305-311`, `src/components/mcp/McpFormModal.tsx:270-273`, `src/components/mcp/McpFormModal.tsx:297`, `src/components/mcp/McpFormModal.tsx:365-369`, `src/components/mcp/McpFormModal.tsx:503`, `src/components/mcp/McpFormModal.tsx:700`, `src/types.ts:473-486`

**Problem.** The 'Use wizard' link is also offered when editing an existing server (McpFormModal.tsx:700). This causes two problems.

Dropped fields: generatePreview rebuilds the spec from scratch using only type/command/args/env or url/headers. Applying the wizard to an existing server silently drops cwd (a declared McpServerSpec field) and any extra keys the server had, such as timeouts or tool filters. Save then syncs the reduced spec to every enabled app's live config.

Changed ID: the wizard's title field stays editable while the form's ID input is disabled. handleWizardApply calls setFormId(title), and handleSubmit skips the duplicate-ID check when editing. Changing the title therefore saves a second server under the new id, or overwrites another existing server with that id via {...initialData, id}, and the original server stays in place.

**Evidence.**

> src/components/mcp/McpWizardModal.tsx:98: const config: McpServerSpec = {
> src/components/mcp/McpWizardModal.tsx:99: type: wizardType,
> src/components/mcp/McpWizardModal.tsx:104: config.command = wizardCommand.trim();
> src/components/mcp/McpWizardModal.tsx:308: onChange={(e) => setWizardTitle(e.target.value)}
> src/components/mcp/McpFormModal.tsx:271: setFormId(title);
> src/components/mcp/McpFormModal.tsx:297: if (!isEditing && existingIds.includes(trimmedId)) {
> src/components/mcp/McpFormModal.tsx:503: disabled={isEditing}

**Proposal.** Seed generatePreview from the initial spec: start from { ...initialServer } and overwrite only the keys the wizard manages for the selected transport. Remove stdio-only keys when switching to http/sse, and vice versa. Add a cwd input to the stdio section. In edit mode, make the wizard title read-only, or have handleWizardApply ignore the title when isEditing. Add McpWizardModal tests.

**Acceptance criteria**

- [ ] Applying the wizard to a server whose spec has cwd and an extra key, without touching them, saves a spec that still contains both.
- [ ] In edit mode the wizard cannot change the server id; saving after applying the wizard updates the original id and creates no new server.
- [ ] Switching the wizard from stdio to http removes command, args, env and cwd from the resulting spec.

_Related:_ feature-panels-ui#4

---

<a id="ccs-081"></a>

### CCS-081 — Report skill update-check failures instead of claiming all skills are up to date

**P2** · Fix (bug) · effort **M** · area `feature-panels-ui` (Feature panels & UI primitives) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/skills/UnifiedSkillsPanel.tsx:100`, `src/components/skills/UnifiedSkillsPanel.tsx:232-246`, `src/hooks/useSkills.ts:298-305`, `src-tauri/src/services/skill.rs:903-918`

**Problem.** checkUpdates is useQuery's refetch. In TanStack Query v5, refetch resolves instead of throwing when the query fails, so the catch block never runs. An IPC or backend error leaves result.data undefined (or holding the previous run's data) and shows the green 'no updates' toast. In the common offline or rate-limited case, the backend itself skips every failed repo download or 60 s timeout with log::warn and returns Ok([]), so the UI again says everything is current. Users get false assurance and miss fixes.

**Evidence.**

> src/components/skills/UnifiedSkillsPanel.tsx:100: refetch: checkUpdates,
> src/components/skills/UnifiedSkillsPanel.tsx:234: const result = await checkUpdates();
> src/components/skills/UnifiedSkillsPanel.tsx:235: const updates = result.data || [];
> src/components/skills/UnifiedSkillsPanel.tsx:237: toast.success(t("skills.noUpdates"), { closeButton: true });
> src/hooks/useSkills.ts:302: enabled: false,
> src-tauri/src/services/skill.rs:910: Ok(Err(e)) => {
> src-tauri/src/services/skill.rs:911: log::warn!("检查更新时下载 {}/{} 失败: {e}", owner, name);
> src-tauri/src/services/skill.rs:912: continue;

**Proposal.** Frontend: call refetch({ throwOnError: true }), or check result.isError and show an error toast. Backend: return { updates, failed: [{ skillId, repo, error }] } from check_updates, and show 'N updates, M skills could not be checked' as a warning when failed is non-empty. Add UnifiedSkillsPanel tests for both paths.

**Acceptance criteria**

- [ ] When skillsApi.checkUpdates rejects, an error toast is shown and the 'noUpdates' toast is not.
- [ ] When one or more repos could not be downloaded, the toast reports how many skills could not be checked instead of 'no updates'.
- [ ] When every repo is checked and nothing changed, the existing 'noUpdates' toast still appears.

_Related:_ feature-panels-ui#8

---

<a id="ccs-082"></a>

### CCS-082 — Normalize Tauri invoke rejections into Error objects so failure toasts are never blank

**P2** · Fix (bug) · effort **M** · area `frontend-shell-data` (Frontend shell, hooks & data layer) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/providers/ProviderList.tsx:242-244`, `src/hooks/useGlobalProxy.ts:77-79`, `src/hooks/useGlobalProxy.ts:103`, `src/lib/query/proxy.ts:198`, `src/lib/query/proxy.ts:239`, `src/lib/query/proxy.ts:127`, `src/lib/query/proxy.ts:155`, `src/components/settings/GlobalProxySettings.tsx:108-111`, `src-tauri/src/error.rs:108-121`, `tests/msw/tauriMocks.ts:19`

**Problem.** A new user with no ~/.claude/settings.json, or anyone with proxy takeover active, clicks 'Import current config'. import_default_config rejects with a plain string, so error.message is undefined and sonner shows an empty red toast with no reason. In Settings > Global proxy, Test with an unparseable URL (test_proxy_url -> Err("Invalid proxy URL: ...")) also shows a blank toast, and GlobalProxySettings.handleTest leaves an unhandled rejection. Failed global or per-app proxy config saves in ProxyPanel and AutoFailoverConfigPanel read 'Save failed: undefined'. Eight onError handlers read error.message without extractErrorMessage. The suite can't catch any of this because its invoke mock rejects with Error instances.

**Evidence.**

> src/components/providers/ProviderList.tsx:242-243
>     onError: (error: Error) => {
>       toast.error(error.message);
>
> src-tauri/src/services/provider/live.rs:1467-1471 (reached through import_default_config -> Result<bool, String>, commands/provider.rs:149)
>             if !settings_path.exists() {
>                 return Err(AppError::localized(
>                     "claude.live.missing",
>                     "Claude Code 配置文件不存在",
>                     "Claude settings file is missing",
>
> src/hooks/useGlobalProxy.ts:77-78
>     onError: (error: Error) => {
>       toast.error(error.message);
>
> tests/msw/tauriMocks.ts:19 (tests reject with an Error; production rejects with the serialized string, error.rs:108-121)
>       throw new Error(text || `Invoke failed for ${command}`);

**Proposal.** Add src/lib/api/invoke.ts with invokeCommand<T>(cmd, args). It catches a rejection and rethrows new CommandError(cmd, extractErrorMessage(raw) || cmd, { cause: raw }). Switch the 24 src/lib/api modules and the 9 raw invoke calls in hooks/useProxyStatus.ts to it, so every `onError: (error: Error)` handler receives a real Error. Change tests/msw/tauriMocks.ts to reject with a plain string, as production does. Optionally add a test that fails on direct '@tauri-apps/api/core' invoke imports outside invoke.ts.

**Acceptance criteria**

- [ ] When the invoke mock rejects with the string 'boom', the ProviderList import-failure toast contains 'boom'.
- [ ] useTestProxy shows the backend message for a string rejection, and handleTest produces no unhandled rejection.
- [ ] No module under src/lib/api or src/hooks imports invoke from '@tauri-apps/api/core', apart from invoke.ts.
- [ ] tests/msw/tauriMocks.ts rejects with strings, and test:unit passes.

_Related:_ frontend-shell-data#4

---

<a id="ccs-083"></a>

### CCS-083 — Fix cloud-sync enabled-state mismatch that makes Upload fail with a generic error

**P2** · Fix (bug) · effort **M** · area `settings-proxy-usage-ui` (Settings, proxy & usage UI) · epic E7 (App shell and UI reliability) · confidence high

**Where:** `src/components/settings/WebdavSyncSection.tsx:930-935`, `src/components/settings/WebdavSyncSection.tsx:291`, `src/components/settings/WebdavSyncSection.tsx:886-897`, `src/components/settings/WebdavSyncSection.tsx:560-565`, `src/components/settings/WebdavSyncSection.tsx:777-782`, `src/components/settings/WebdavSyncSection.tsx:1404-1409`, `src/components/settings/WebdavSyncSection.tsx:426-431`, `src-tauri/src/commands/s3_sync.rs:33-39`, `src-tauri/src/commands/webdav_sync.rs:38-44`

**Problem.** Case 1: a new S3 user fills in the bucket and keys and saves without turning on the separate Enabled switch. Upload stays clickable, the backend answers 'S3 sync is disabled.', and the user sees 'Failed to fetch remote info. Please check configuration and network.', so they go debugging their network.

Case 2: after WebDAV -> S3 -> WebDAV, WebDAV stays disabled with auto-sync off. Upload fails with the same misleading toast, and auto-sync stays silently off until the user happens to press Save.

Case 3: S3 auto-sync, which bills per PUT request, can be turned on without the traffic warning.

**Evidence.**

Upload/Download enablement ignores `enabled` (WebdavSyncSection.tsx:930-935):
```
  const hasSavedConfig = Boolean(
    config?.baseUrl?.trim() && config?.username?.trim(),
  );
  const hasS3SavedConfig = Boolean(
    s3Config?.bucket?.trim() && s3Config?.accessKeyId?.trim(),
  );
```
The backend rejects disabled configs for upload, download and fetch-remote-info. From commands/s3_sync.rs:33-37 (webdav_sync.rs:38-44 has the same shape):
```
fn require_enabled_s3_settings() -> Result<S3SyncSettings, String> {
    let settings = settings::get_s3_sync_settings().ok_or_else(s3_not_configured_error)?;
    if !settings.enabled {
        return Err(s3_sync_disabled_error());
    }
```
The upload-click catch throws that reason away (WebdavSyncSection.tsx:560-562; the S3 copy at 777-779 is identical):
```
    } catch {
      setRemoteInfo(null);
      toast.error(t("settings.webdavSync.fetchRemoteFailed"));
```
State handling around `enabled`:
- S3 `enabled` defaults to false (:291 `useState(s3Config?.enabled ?? false)`).
- Switching to S3 saves WebDAV with `enabled: false, autoSync: false` (:892-897). Switching back never re-enables it.
- The WebDAV form has no enabled switch; only Save forces `enabled: true` (:459).
- The S3 auto-sync Switch (:1404-1409) calls `setS3AutoSync(checked); markS3Dirty();` directly. This skips the autoSyncConfirmed dialog that WebDAV enforces at :428-431.

**Proposal.** 1. Gate Upload/Download on `hasSavedConfig && config.enabled` (and the S3 equivalent). When a config is saved but disabled, show an inline 'sync disabled' hint with an Enable action.
2. In handleMutualExclusionConfirm, when switching back to a backend that was configured before, re-enable it (save with enabled: true and autoSync off), or show the same hint.
3. Put the caught backend error text into both fetchRemoteFailed toasts, as the download paths already do (:618-623).
4. Send the S3 auto-sync switch through the same confirmation flow and autoSyncConfirmed flag as WebDAV.
5. Use protocolVersion/dbCompatVersion in the S3 incompatible toast; services/s3_sync.rs:155-156 already returns them.

**Acceptance criteria**

- [ ] When an S3 or WebDAV config is saved but disabled, Upload/Download are either disabled or show an explicit 'sync disabled' message, never the generic network error.
- [ ] After switching S3 -> WebDAV, WebDAV upload works, or the UI offers a one-click enable, without the user editing any field.
- [ ] When the click handler fails, the upload toast includes the backend error text.
- [ ] Turning on S3 auto-sync for the first time shows the auto-sync confirmation and persists autoSyncConfirmed.

_Related:_ settings-proxy-usage-ui#2

---

<a id="ccs-084"></a>

### CCS-084 — Let profiles record 'no active prompt' so applying a project disables the old prompt

**P2** · Fix (bug) · effort **M** · area `sync-backup-deeplink` (WebDAV/S3 sync, backups, import/export & deep links) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Where:** `src-tauri/src/services/profile.rs:117-133`, `src-tauri/src/services/profile.rs:227-234`, `src-tauri/src/services/profile.rs:436-454`

**Problem.** Project A is captured while no Claude prompt is enabled, so its slot is None. Project B has prompt P enabled. Apply B, and P is written to ~/.claude/CLAUDE.md. Apply A, and step 5 is skipped because None means never captured, so P stays enabled and Claude keeps B's instructions while the user works on A. This breaks the struct's own contract, where Some(empty) means clear on apply. The tests in src-tauri/tests/profile_roundtrip.rs always capture an enabled prompt, so this case is untested.

**Evidence.**

profile.rs:119-120 and 132:
```
/// 所有槽位都是 Option：None = 该侧从未拍过快照（应用时不动），
/// 与"拍到的就是空集/无激活项"（Some(空)，应用时清空启用）严格区分——
    pub prompts: PerApp<Option<String>>,
```
snapshot_current (232-233) yields None when no prompt is enabled:
```
                    .find(|p| p.enabled)
                    .map(|p| p.id.clone());
```
apply (437) only acts on Some(Some(..)), so a captured "none active" is treated as never captured:
```
            if let Some(Some(target_prompt)) = payload.prompts.get(app) {
```

**Proposal.** Make the prompt slot tri-state, for example PerApp<Option<PromptSlot>> with enum PromptSlot { Active(String), NoneActive }, or Option<Option<String>> with serde_with's double_option. Keep backward-compatible JSON: missing or null means never captured, a string means active, and an explicit marker means none active. snapshot_current writes NoneActive when nothing is enabled. apply then disables all prompts for that app through a PromptService helper that clears the live file only if a CC Switch prompt was enabled. Update the TS ProfilePayload type and add roundtrip tests.

**Acceptance criteria**

- [ ] A snapshot with no enabled prompt serializes differently from a never-captured slot and round-trips through JSON.
- [ ] Applying a profile captured with no active prompt disables the currently enabled prompt for that app; never-captured slots are untouched.
- [ ] Payloads stored by v3.17 deserialize with unchanged behavior (fixture test).

_Related:_ sync-backup-deeplink#7

---

<a id="ccs-085"></a>

### CCS-085 — Build S3 keys from encoded segments, sign the same path, and handle AWS China endpoints

**P2** · Fix (bug) · effort **M** · area `sync-backup-deeplink` (WebDAV/S3 sync, backups, import/export & deep links) · epic E1 (Backup, sync and persistence integrity) · confidence medium

**Where:** `src-tauri/src/services/s3_sync.rs:219-228`, `src-tauri/src/services/s3.rs:35-37`, `src-tauri/src/services/s3.rs:64-75`, `src-tauri/src/services/s3.rs:129-227`, `src-tauri/src/services/s3.rs:273-286`, `src-tauri/src/settings.rs:257-270`, `src-tauri/src/services/webdav_sync.rs:278-287`

**Problem.** (a) A profile or root containing '#' or '?' (e.g. 'work#2') is split off by Url::parse into a fragment or query, so db.sql, skills.zip and manifest.json are all PUT to the same key '.../db-v6/work'. The manifest overwrites the artifacts, and every download fails hash verification. (b) The url crate leaves characters such as + = @ : , ( ) ! $ & ' * ; unencoded in paths, but SigV4 expects them encoded, so a profile like 'home(mac)' can make the canonical URI differ from the server's and fail with 403 SignatureDoesNotMatch. test_connection signs only the bucket URL, so it still passes, and s3_status_error (278-280) tells the user to check their access keys. (c) WebDAV normalizes slashes through path_segments (webdav_sync.rs:278-287) but S3 does not, so 'team/' and 'team' become different prefixes ('team//v2/...'). (d) An AWS China endpoint (https://s3.cn-north-1.amazonaws.com.cn) matches contains("amazonaws.com") and is rewritten to the global {bucket}.s3.{region}.amazonaws.com host. Header values also use .parse().unwrap() (145-147, 226), so a control character in the access key or region panics the task.

**Evidence.**

s3_sync.rs:224-227 builds the key from the user-entered root and profile with no normalization or encoding:
```
    format!(
        "{}/v{}/db-v{}/{}/{}",
        settings.remote_root, PROTOCOL_VERSION, DB_COMPAT_VERSION, settings.profile, artifact
    )
```
s3.rs:151-152 (signing) and 36 (endpoint detection):
```
    // Canonical URI (already percent-encoded by the url crate).
    let canonical_uri = url.path();
    endpoint.is_empty() || endpoint.contains("amazonaws.com")
```
build_object_url (64-75) concatenates the key into a string that is then passed to Url::parse. uri_encode (106-121) is used only for query parameters.

**Proposal.** Build keys as segments: path_segments(remote_root) + v2 + db-v6 + path_segments(profile) + artifact, sharing the helper with WebDAV. Encode each segment with uri_encode(seg, true), join with '/', and use that exact string for both the request URL and the canonical URI instead of url.path(). Treat only an empty endpoint as default AWS, and use custom amazonaws.com.cn and VPC endpoints as given (or derive the domain from the region's partition). Replace unwrap() with AppError, and reject control characters, '#' and '?' in S3SyncSettings::validate.

**Acceptance criteria**

- [ ] For profile 'a+b (mac)#1', the request path and the canonical request use identical RFC 3986-encoded segments (unit test against a SigV4 reference vector).
- [ ] db.sql, skills.zip and manifest.json map to three distinct keys for any profile or root string, and slashes are normalized like WebDAV.
- [ ] A *.amazonaws.com.cn endpoint produces requests to that partition's host.
- [ ] Invalid header characters in credentials return an AppError instead of panicking.

_Related:_ sync-backup-deeplink#8

---

## M5 · Tests and structural refactors

<a id="ccs-086"></a>

### CCS-086 — Add a mock-upstream integration harness for the forwarder retry loop and transports

**P1** · Improve (testing) · effort **L** · area `proxy-pipeline` (Proxy request pipeline & HTTP clients) · epic E4 (Proxy runtime and failover) · confidence high

**Depends on:** [CCS-040](#ccs-040)

**Where:** `src-tauri/src/proxy/forwarder.rs:386-1107`, `src-tauri/src/proxy/forwarder.rs:3773-3864`, `src-tauri/src/proxy/hyper_client.rs:373-704`, `src-tauri/src/proxy/hyper_client.rs:757-778`, `src-tauri/src/proxy/response_processor.rs:677-799`, `src-tauri/src/proxy/server.rs:94-223`, `src-tauri/tests/proxy_commands.rs`

**Problem.** Every fix in this scope (permit release, timeouts, error relaying, header policy, fallback duplication) touches code with no behavioural test. The failover loop has 4 hand-copied success paths and 8 failure paths. Regressions in permit release, max_retries, the NonRetryable stop or header rewriting would ship silently. The raw transport's byte-level request construction is unverified.

**Evidence.**

> forwarder.rs has 66 unit tests, but none drive forward_with_retry. Its four async tests (from line 3773) exercise only the priming/buffering helpers with in-memory responses. hyper_client.rs has 778 lines of raw HTTP/1.1, CONNECT and TLS code and a single test. server.rs has no tests. The 7 tests in response_processor.rs do not touch the first-byte/idle timeouts of create_logged_passthrough_stream (677-799). src-tauri/tests/proxy_commands.rs only covers command-level pricing round trips.
>
> hyper_client.rs:772:  fn json_content_type_detection_accepts_json_suffixes() {
> forwarder.rs:3774:  async fn non_streaming_success_is_buffered_before_marking_provider_successful() {

**Proposal.** Add src-tauri/tests/proxy_pipeline.rs (or a cfg(test) e2e module). It starts an axum mock upstream on 127.0.0.1:0 with scripted behaviours: status, headers, delayed head, never-ending body, mid-response close and SSE scripts. Add a mock CONNECT proxy too. Build ProxyState with an in-memory Database and send requests through the real router and forwarder. First cases: failover order and max_retries; NonRetryable 400 stops; rectifier retry on the same provider; HalfOpen permit release on success, failure and cancellation. Header policy: auth replacement, host rewrite, tracing-header stripping, anthropic-beta merge, identity accept-encoding on transform paths. Also: build_raw_request bytes (case, order, Content-Length); connect_via_proxy 200/407/other; passthrough first-byte and idle timeouts; usage logging when the client disconnects.

**Acceptance criteria**

- [ ] The suite runs offline in under 30s via cargo test and covers the cases listed in the proposal.
- [ ] Removing any single release_permit_neutral or record_result call in forward_with_retry_inner makes at least one test fail.
- [ ] Raw-path tests assert the exact header bytes the mock upstream receives: original case and order kept, auth header replaced.
- [ ] Mock CONNECT proxy tests cover 200, 407 (AuthError) and other non-200 responses.

_Related:_ proxy-pipeline#9

---

<a id="ccs-087"></a>

### CCS-087 — Add tests for quit restore, crash recovery, Gemini takeover and failover enablement

**P2** · Improve (testing) · effort **M** · area `proxy-service` (Proxy service orchestration & live-config takeover) · epic E4 (Proxy runtime and failover) · confidence high

**Depends on:** [CCS-021](#ccs-021)

**Where:** `src-tauri/src/services/proxy.rs:1339`, `src-tauri/src/services/proxy.rs:1292`, `src-tauri/src/services/proxy.rs:2148`, `src-tauri/src/services/proxy.rs:3189`, `src-tauri/src/commands/failover.rs:79`, `src-tauri/src/lib.rs:1770`, `src-tauri/tests/provider_service.rs:2896`, `src-tauri/tests/profile_roundtrip.rs:683`

**Problem.** The code that runs on every quit and every launch can break without any test failing: quit restore, crash recovery with a real backup, and taking over again at startup. The same goes for Gemini takeover and for turning failover on. The quit-cleanup overwrite, the flag overwrite and the partial-teardown bugs in this scope would each have been caught by one of these tests.

**Evidence.**

Inside services/proxy.rs (test module at lines 3181-7215, 56 tests), every set_takeover_for_app call uses codex (4049, 4100, 4276, 4289, 4357, 4394, 4604, 4657):
```
.set_takeover_for_app("codex", true)
```
- stop_with_restore() is called once (3729).
- No test anywhere calls stop_with_restore_keep_state, restore_live_configs or detect_takeover_in_live_configs.
- AppType::Gemini does not appear in the test module, and no test anywhere turns on Gemini takeover.

Outside the module:
- Claude takeover is only exercised through tests/profile_roundtrip.rs:683 (profile auto-disable).
- recover_from_crash is only exercised through tests/provider_service.rs:2896 (no backup plus polluted SSOT).
- set_auto_failover_enabled (src-tauri/src/commands/failover.rs:79) and restore_proxy_state_on_startup (src-tauri/src/lib.rs:1770) have no tests; lib.rs:2090-2130 covers only enabled_proxy_apps_on_startup.

**Proposal.** Using the TempHome fixture (proxy.rs:3189-3234), add five groups of tests:
1. Per-app round trips for claude, gemini and grokbuild: write a live file, enable takeover, assert the proxy URL and PROXY_MANAGED, disable, and assert the original content is back.
2. stop_with_restore_keep_state: the live config is restored, backups are gone, enabled is kept, and other apps' proxy_config rows are unchanged.
3. recover_from_crash with a valid backup, and with corrupt backup JSON (the error is surfaced and the backup is kept).
4. Crash-window simulation: save a backup, leave the live config taken over with enabled=1, then run recover_from_crash followed by restore_proxy_state_on_startup, and assert the final live config, backups and flags.
5. set_auto_failover_enabled: an empty queue auto-adds the current provider; a failing P1 switch removes it and leaves auto_failover_enabled=0.

**Acceptance criteria**

- [ ] All five groups exist and pass. The keep_state test asserts that other apps' tuning is unchanged; it fails until the quit-cleanup fix lands.
- [ ] The Gemini round trip asserts that the restored env map equals the map from before takeover.
- [ ] No new test writes outside its TempHome, and the services::proxy test runtime grows by less than 20%.

_Related:_ proxy-service#8

---

<a id="ccs-088"></a>

### CCS-088 — Add parser and transport tests for subscription.rs (1 test) and balance.rs (0 tests)

**P2** · Improve (testing) · effort **M** · area `integrations-quota` (Quota/balance integrations, stream check, env, usage scripts) · epic E6 (Security hardening) · confidence high

**Where:** `src-tauri/src/services/subscription.rs:179-279`, `src-tauri/src/services/subscription.rs:540-620`, `src-tauri/src/services/subscription.rs:834-960`, `src-tauri/src/services/subscription.rs:1037-1212`, `src-tauri/src/services/subscription.rs:1356-1372`, `src-tauri/src/services/balance.rs:74-454`, `src-tauri/src/services/coding_plan.rs:1966-1997`, `src-tauri/src/services/coding_plan.rs:1207-1214`

**Problem.** Credential parsing decides whether users of the three biggest apps see 'not logged in', 'expired' or their real quota, and balance mapping includes unit conversions (Novita /10000, OpenRouter credits minus usage). None of it has regression protection, so the shared-helper and structured-error refactors cannot be done safely.

**Evidence.**

> subscription.rs (1372 lines) has exactly one test, for window_seconds_to_tier_name (subscription.rs:1356-1372). balance.rs (454 lines) has no #[cfg(test)] module at all. Untested logic includes: parse_claude_credentials_json (subscription.rs:179-243, 6 return paths); is_token_expired (246-279: seconds, milliseconds, RFC3339 and naive formats); parse_codex_credentials_json and is_codex_token_stale (540-620); parse_gemini_file_json and parse_gemini_keychain_json (834-960); classify_gemini_model and the per-category min(remainingFraction) aggregation (1037-1047, 1171-1212); and Claude unknown-window plus extra_usage mapping (391-440). Balance unit conversions are untested too, for example balance.rs:390 `let available = parse_f64_field(&body, "availableBalance").unwrap_or(0.0) / 10000.0;`. Endpoints are hard-coded inside the query functions, for example balance.rs:78 `.get("https://api.deepseek.com/user/balance")` and subscription.rs:342 `.get("https://api.anthropic.com/api/oauth/usage")`. That blocks the loopback-server pattern coding_plan.rs already uses (spawn_once_server at 1976-1990, URL-injectable query_zhipu_team_at at 1207-1214).

**Proposal.** Split each fetcher into build_request(base_url) and parse_response(&Value) pure functions with an injectable base URL, as query_zhipu_team_at already does. Then add fixture tests for every parser: Claude, Codex and Gemini credentials, including expired, stale, missing-token and non-OAuth modes; Gemini bucket aggregation and ordering; and each balance vendor's mapping and unit. Add one loopback test per family that asserts the channel contract: connection refused → Err, 401 → Ok(success:false), 5xx → Ok with the status in the error. Move ensure_no_proxy_for_loopback and spawn_once_server into a shared test-support module.

**Acceptance criteria**

- [ ] subscription.rs has at least 20 tests covering every credential-parsing branch and the Gemini aggregation.
- [ ] Each of the 5 balance vendors has fixture tests for complete and partial payloads.
- [ ] Each family has loopback tests for connection refused, 401 and 5xx, and they pass with cargo test.

_Related:_ integrations-quota#10

---

<a id="ccs-089"></a>

### CCS-089 — Add catalog-wide invariant tests for all provider preset catalogs

**P2** · Improve (testing) · effort **M** · area `presets-i18n-icons` (Presets, i18n & icons) · epic E3 (Provider domain, forms and presets) · confidence high

**Where:** `tests/config/claudeProviderPresets.test.ts:25`, `tests/config/subrouterProviderPresets.test.ts:48`, `src/config/hermesProviderPresets.ts:555`, `src/config/codexProviderPresets.ts:1061`, `src/config/geminiProviderPresets.ts:229`, `src/icons/extracted/index.ts:146`

**Problem.** Each new preset (the catalogs grow by about 60 entries per app) is checked only by review, so typos in icons, categories, URLs and prices ship and are found by users. A single table-driven test would have caught most of the defects reported in this scope.

**Evidence.**

tests/config holds 10 files (973 lines), all per-vendor spot checks. For example, claudeProviderPresets.test.ts:25-31 pins Kimi's 262144 context for Claude only, and subrouterProviderPresets.test.ts:48-60 checks one vendor's /v1beta base. No test iterates over a whole catalog, and these defects reached main:
```
hermesProviderPresets.ts:555
    icon: "together",
```
- "together" is not a key in icons or iconUrls, so hasIcon (index.ts:146) fails and the card falls back to initials.
- Codex AiHubMix (1061-1073) has no icon or apiKeyUrl.
- Codex AICodeMirror/CrazyRouter have no category.
- 14 OpenClaw costs are about 1000x off.
- OpenCode and OpenClaw protocol path suffixes are inconsistent.
- Gemini Cubence endpointCandidates (229-234) end in /v1 while the base URL is the bare host.
- 23 presets use iconColor #000000 on currentColor icons.

A script comparison confirmed the following hold today and are worth locking in: no duplicate names within an app, every isPartner preset has a partnerPromotionKey, every OpenClaw/Hermes suggestedDefaults ref is declared, and all `${VAR}` template placeholders are defined.

**Proposal.** Add tests/config/presetCatalogInvariants.test.ts. It iterates all 7 catalogs plus universalProviderPresets and checks:
- names are unique per app and category is present;
- icon, when set, passes hasIcon;
- isPartner implies partnerPromotionKey, and promotion keys and nameKeys exist in all 4 locales (allowlisting behaviour flags such as 'google-official');
- URLs parse as https;
- per-protocol base-path rules hold (OpenCode @ai-sdk/anthropic must end in /v1; OpenClaw anthropic-messages and Hermes anthropic_messages must not);
- endpointCandidates share the base URL's path shape;
- non-zero OpenClaw costs are >= 0.01;
- suggestedDefaults reference declared models;
- Claude Desktop entries equal the Claude Code entries for shared vendors;
- no currentColor icon has a low-contrast iconColor.

**Acceptance criteria**

- [ ] On current main the test fails for the known defects (together icon, missing Codex categories, OpenClaw cost magnitudes, protocol paths) and passes once they are fixed.
- [ ] The test covers every catalog through shared, table-driven checks with no per-vendor code.
- [ ] Adding a preset with an unknown icon, no category or an undefined promotion key makes pnpm test:unit fail.

_Related:_ presets-i18n-icons#9

---

<a id="ccs-090"></a>

### CCS-090 — Stamp fresh databases at SCHEMA_VERSION and test schema equivalence with upgrades

**P2** · Improve (testing) · effort **M** · area `persistence-analytics` (SQLite schema, DAOs & usage analytics) · epic E1 (Backup, sync and persistence integrity) · confidence high

**Where:** `src-tauri/src/database/schema.rs:432`, `src-tauri/src/database/mod.rs:195`, `src-tauri/src/database/schema.rs:1311`, `src-tauri/src/database/schema.rs:290`, `src-tauri/src/database/schema.rs:603`

**Problem.** Fresh installs, upgraded installs and unit tests each run on a different schema, and none of them matches the create_tables DDL a developer reads. On a fresh install, v10->v11 rebuilds usage_daily_rollups and v12->v13 re-adds input_token_semantics as the last column, while the DDL places it at schema.rs:290. v1->v2 adds providers.cost_multiplier, limit_daily_usd, limit_monthly_usd and provider_type (schema.rs:597-605), which Database::memory() never gets. model_pricing is deleted and reseeded twice on first start (v1->v2 at :718 and v8->v9 at :1263). A query or migration that depends on a column present on only one path passes the memory()-based tests but fails, or behaves differently, for users, and nothing detects the drift.

**Evidence.**

> src-tauri/src/database/schema.rs:430-435 (a brand-new DB built from current DDL still walks all 15 migrations)
>             while version < SCHEMA_VERSION {
>                 match version {
>                     0 => {
>                         log::info!("检测到 user_version=0，迁移到 1（补齐缺失列并设置版本）");
>                         Self::migrate_v0_to_v1(conn)?;
>                         Self::set_user_version(conn, 1)?;
> src-tauri/src/database/mod.rs:192-196 (test databases skip migrations; user_version stays 0)
>         let db = Self {
>             conn: Mutex::new(conn),
>         };
>         db.create_tables()?;
>         db.ensure_model_pricing_seeded()?;
> src-tauri/src/database/schema.rs:1311-1312 (on a fresh install this rebuilds the just-created table, dropping input_token_semantics, which v12->v13 then re-appends)
>         conn.execute_batch(
>             "ALTER TABLE usage_daily_rollups RENAME TO usage_daily_rollups_v10;

**Proposal.** When create_tables builds the schema in an empty file, set user_version = SCHEMA_VERSION and skip the migrations. Make Database::memory() use the same bootstrap as init (create_tables + migrations + seed). Add a schema fingerprint test that compares normalized sqlite_master plus pragma table_info/index_list output for (a) a fresh DB and (b) the v3.8 fixture in tests.rs migrated to SCHEMA_VERSION. Use a v16 migration to add or drop columns until the two match.

**Acceptance criteria**

- [ ] Database::init on a non-existent path yields user_version == SCHEMA_VERSION without running any migrate_vN_to_vM step.
- [ ] Database::memory() returns a database with user_version == SCHEMA_VERSION.
- [ ] A test asserts that a fresh DB and the migrated v3.8 fixture have identical normalized schemas: tables, column name/type/notnull/default/pk sets, and indexes.

_Related:_ persistence-analytics#9

---

<a id="ccs-091"></a>

### CCS-091 — Split services/proxy.rs (7,215 lines) into a services/proxy/ module tree

**P2** · Refactor (refactor) · effort **M** · area `proxy-service` (Proxy service orchestration & live-config takeover) · epic E9 (Architecture refactors) · confidence high

**Depends on:** [CCS-087](#ccs-087)

**Where:** `src-tauri/src/services/proxy.rs:1`, `src-tauri/src/services/proxy.rs:3181`, `src-tauri/src/services/proxy.rs:3189`

**Problem.** Reviews and merges on this file are slow and prone to conflicts, tests cannot be run by concern, and per-app logic is hard to find.

**Evidence.**

`wc -l src-tauri/src/services/proxy.rs` gives 7215. `#[cfg(test)]` starts at line 3181:
```
#[cfg(test)]
```
That makes 3,180 production lines and 4,035 test lines (56 tests sharing the TempHome fixture at 3189-3234). The production half mixes eight concerns:
- lifecycle: start/stop at 518-589 and 1261-1369
- per-app backup and takeover: 1438-1712
- restore and crash detection: 1714-2278
- backup sync and hot switch: 2284-2570
- MCP and Codex TOML helpers: 2577-2775
- per-app file IO: 2776-3007
- the legacy config update: 3033-3123
- circuit-breaker wiring: 3133-3179

**Proposal.** First do a pure move with no logic changes, reviewable with git diff -M:
- services/proxy/: mod.rs (struct and public API), lifecycle.rs, takeover.rs, restore.rs (including crash detection), hot_switch.rs, urls.rs, codex_toml.rs, live_io.rs, circuit.rs
- tests/: lifecycle.rs, takeover.rs, hot_switch.rs, codex.rs, grok.rs, plus test_support.rs (TempHome)
Keep the pub/pub(crate) surface identical. Follow up with the dead-code removal and the adapter trait.

**Acceptance criteria**

- [ ] No file under services/proxy/ is longer than 1,200 lines.
- [ ] All 56 existing tests pass with the same names (module paths may change), and git diff -M shows only moves.
- [ ] Callers in commands/, lib.rs, tray.rs and services/provider compile without changes.

_Related:_ proxy-service#10

---

<a id="ccs-092"></a>

### CCS-092 — Split forward_with_retry_inner into an attempt state machine with single bookkeeping

**P2** · Refactor (refactor) · effort **L** · area `proxy-pipeline` (Proxy request pipeline & HTTP clients) · epic E9 (Architecture refactors) · confidence high

**Depends on:** [CCS-086](#ccs-086)

**Where:** `src-tauri/src/proxy/forwarder.rs:386-1107`, `src-tauri/src/proxy/forwarder.rs:492-545`, `src-tauri/src/proxy/forwarder.rs:591-648`, `src-tauri/src/proxy/forwarder.rs:737-797`, `src-tauri/src/proxy/forwarder.rs:903-957`, `src-tauri/src/proxy/forwarder.rs:418-420`, `src-tauri/src/proxy/forwarder.rs:678`, `src-tauri/src/proxy/forwarder.rs:720-721`, `src-tauri/src/proxy/forwarder.rs:829`

**Problem.** Each new rectifier or error class means editing 4-8 copies. The HalfOpen permit leak and the risk of inconsistent stats (a path that forgets the success_rate update) come from this shape. Reviewers cannot see the retry policy in one place.

**Evidence.**

> forward_with_retry_inner is 722 lines. The success arm `Ok((response, claude_api_format, outbound_model)) =>` is hand-copied 4 times (492, 591, 737, 903). Each copy repeats record_success_result, the current_providers insert, the try_switch spawn and `return Ok(ForwardResult {` (536, 639, 788, 948). `status.failed_requests += 1;` appears 8 times, `status.success_rate =` is recomputed 12 times, and release_permit_neutral is called at 6 sites. Two rectifier guards are dead because every path after the flag is set returns.
>
> forwarder.rs:678:  if rectifier_retried {
> forwarder.rs:720-721:
> // 标记已重试（当前逻辑下重试后必定 return，保留标记以备将来扩展）
> let _ = std::mem::replace(&mut rectifier_retried, true);
> forwarder.rs:829:  if budget_rectifier_retried {

**Proposal.** Model one attempt as `async fn attempt(&self, provider, body, permit) -> AttemptOutcome` with variants Success(ForwardResult), RetrySameProvider(rectified body), NextProvider(ProxyError) and Stop(ProxyError). A RectifierPipeline (thinking signature, thinking budget, media) returns an optional rectified body under a per-provider retry budget, replacing the three bool flags. A StatusRecorder owns all ProxyStatus mutations (success/failure counts and rate recompute) plus the try_switch/current_providers update. The loop becomes about 60 lines matching on AttemptOutcome, and consumes the permit guard from the permit-leak ticket exactly once per attempt.

**Acceptance criteria**

- [ ] forward_with_retry_inner is under 150 lines. `status.failed_requests += 1` and `status.success_rate =` each occur exactly once in forwarder.rs, inside StatusRecorder.
- [ ] The mock-upstream harness passes unchanged before and after the refactor: failover order, rectifier retry on the same provider, NonRetryable stop, permit release.
- [ ] No unreachable rectifier guards remain, and by construction each rectifier is retried at most once per provider.

_Related:_ proxy-pipeline#10

---

<a id="ccs-093"></a>

### CCS-093 — Extract a shared Anthropic SSE writer and finish/usage mappers for all converters

**P2** · Refactor (refactor) · effort **L** · area `transforms-anthropic-gemini-copilot` (Protocol adapters: Anthropic/OpenAI-chat, Gemini, Copilot) · epic E9 (Architecture refactors) · confidence high

**Depends on:** [CCS-051](#ccs-051)

**Where:** `src-tauri/src/proxy/providers/streaming.rs:149-672`, `src-tauri/src/proxy/providers/streaming.rs:104-124`, `src-tauri/src/proxy/providers/streaming.rs:701-716`, `src-tauri/src/proxy/providers/streaming_gemini.rs:18-33`, `src-tauri/src/proxy/providers/streaming_gemini.rs:230-235`, `src-tauri/src/proxy/providers/transform.rs:643-700`, `src-tauri/src/proxy/providers/transform_gemini.rs:1142-1166`, `src-tauri/src/proxy/sse.rs:1-23`, `src-tauri/src/proxy/handlers.rs:1997-2009`, `src-tauri/src/proxy/providers/streaming_responses.rs:320-327`, `src-tauri/src/proxy/providers/streaming_responses.rs:368-409`, `src-tauri/src/proxy/providers/streaming_codex_anthropic.rs:527-555`, `src-tauri/src/proxy/providers/streaming_codex_anthropic.rs:719-743`, `src-tauri/src/proxy/providers/transform_codex_anthropic.rs:1268-1292`

**Problem.** Each converter re-implements block indexing, open/close tracking, terminal and error events, ids, usage, and stop-reason mapping. A fix lands in one path but not the others, which is the root cause of the error-handling, empty-id, truncation and parsing tickets in this scope. No code enforces the protocol invariants: message_start first, every block closed, one message_delta, nothing after an error.

**Evidence.**

create_anthropic_sse_stream is a single generator of about 520 lines (streaming.rs:149-672). It contains 20 hand-written emit blocks like this one:
```
let sse_data = format!("event: content_block_stop\ndata: {}\n\n",
    serde_json::to_string(&event).unwrap_or_default());
yield Ok(Bytes::from(sse_data));
```
(streaming.rs:613-615). streaming_gemini.rs and codex_responses_sse.rs each define their own framing (`fn encode_sse` at streaming_gemini.rs:230, `pub(crate) fn sse_event` at codex_responses_sse.rs:20). There are four finish-reason mappers (streaming.rs:701, transform.rs:644-656, streaming_gemini.rs:18, transform_gemini.rs:1142) and two OpenAI usage builders (streaming.rs:104-124 and transform.rs:660-700), and the mappers already disagree on unknown Gemini reasons. The fixes C9/C12/C15/C17/C18 made in handlers.rs never reached the streaming converters.

**Proposal.** Introduce an AnthropicSseWriter that owns message and block state, with:
- start(id, model, usage), which synthesizes a missing id;
- open_text, open_thinking and open_tool, which return block indices;
- delta helpers and close_open_blocks;
- finish(stop_reason, usage), which emits exactly one message_delta followed by message_stop;
- error(kind, msg).
Give each upstream protocol one finish-reason mapper and one usage mapper, shared by its streaming and non-streaming converters. Add a test helper that checks the invariants on every converter fixture. Migrate streaming.rs first, then streaming_gemini.rs.

Also covers: Introduce a shared linear-time SSE decoder and drop per-converter parse loops (transforms-responses-anthropic#11)

**Acceptance criteria**

- [ ] streaming.rs and streaming_gemini.rs emit SSE only through the shared writer; neither contains `format!("event: `.
- [ ] Each upstream protocol has one finish-reason mapper, used by both its streaming and non-streaming converter.
- [ ] An invariant checker (message_start first, all blocks closed before message_delta, at most one message_delta, nothing after an error) runs over all existing streaming fixtures and passes.
- [ ] The body of create_anthropic_sse_stream is under 200 lines.
- [ ] Parsing a 5 MB single-chunk SSE body with 50,000 events runs in linear time (bounded by an operation-count assertion or a generous time limit).
- [ ] streaming_responses, streaming_codex_anthropic and the aggregator no longer call take_sse_block or strip_sse_field directly, and all existing tests pass.
- [ ] Decoder-level tests cover CRLF, LF, BOM, a missing final blank line and multi-line data.

_Related:_ transforms-anthropic-gemini-copilot#13, transforms-responses-anthropic#11

---

<a id="ccs-094"></a>

### CCS-094 — Introduce an McpTarget trait and project MCP with one read and one write per app

**P2** · Refactor (refactor) · effort **L** · area `live-config-apps-mcp` (Live config: Hermes, Claude Desktop, OpenClaw, OpenCode; MCP sync) · epic E9 (Architecture refactors) · confidence high

**Depends on:** [CCS-064](#ccs-064)

**Where:** `src-tauri/src/services/mcp.rs:113-152`, `src-tauri/src/services/mcp.rs:167-188`, `src-tauri/src/services/mcp.rs:225-243`, `src-tauri/src/services/mcp.rs:294-507`, `src-tauri/src/mcp/claude.rs:117-134`, `src-tauri/src/claude_mcp.rs:345-353`, `src-tauri/src/mcp/codex.rs:440-442`, `src-tauri/src/lib.rs:764-810`

**Problem.** With N servers, sync_all_enabled (run on cloud restore) does 6 x N read-modify-write cycles. With 20 servers that is about 120 atomic writes, about 20 of them full rewrites of ~/.claude.json. Claude Code rewrites that file constantly itself, so the window for lost updates grows.

Each new target costs edits in about 10 files. The copies have already diverged on transport inference, `enabled` handling, field preservation and validation, which is the root of most bugs in this scope.

**Evidence.**

Projection is a separate read-modify-write per server (services/mcp.rs:234-240):
```
for server in servers.values() {
    if server.apps.is_enabled_for(app) {
        Self::sync_server_to_app(state, server, app)?;
    } else {
        Self::remove_server_from_app(state, &server.id, app)?;
    }
}
```
Each Claude call parses ~/.claude.json twice and rewrites it: mcp/claude.rs:126 `let current = crate::claude_mcp::read_mcp_servers_map()?;`, then 133 `crate::claude_mcp::set_mcp_servers_map(&updated)`, which re-reads the file at claude_mcp.rs:349-350.

Codex removal writes even when nothing was removed (codex.rs:441-442 `let new_text = doc.to_string();` / `crate::config::write_text_file(&config_path, &new_text)?;`).

Per-app knowledge is spread over:
- two 8-arm matches (services/mcp.rs:113-152, 167-188);
- six flag blocks (31-48);
- six import wrappers of about 35 lines each (294-507);
- six identical `McpServer { ... apps: McpApps { ... } }` literals in the importers (claude.rs:84-101, gemini.rs:80-97, codex.rs:228-245, grokbuild.rs:110-123, hermes.rs:308-325, opencode.rs:251-268);
- a hand-unrolled copy of import_from_all_apps in lib.rs:764-810.

Adding Grok Build (commit 1c0ee0c) touched 10 backend MCP files, including one-line `grokbuild: false` edits in five other importers.

**Proposal.** Define `trait McpTarget { fn app(&self) -> AppType; fn load(&self) -> Result<Doc>; fn read_servers(&self, doc: &Doc) -> Result<Map<String, Value>>; fn upsert(&self, doc: &mut Doc, id: &str, spec: &Value) -> Result<()>; fn remove(&self, doc: &mut Doc, id: &str); fn save(&self, doc: Doc) -> Result<()> }`. save should skip the write when nothing changed.

Add one impl per app wrapping the existing converters, plus a registry `fn target(app: &AppType) -> Option<&'static dyn McpTarget>`.

- Projection: load once, apply all upserts and removes, save once.
- Import: one generic loop using `McpServer::imported(id, spec, app)`.
- Startup: call McpService::import_from_all_apps.
- Async commands run projections via spawn_blocking.

**Acceptance criteria**

- [ ] project_servers_to_app reads and writes each target file at most once per call (a test counts writes).
- [ ] services/mcp.rs contains no per-app match or flag chains; adding a target needs one impl plus one registry line.
- [ ] The lib.rs startup import calls McpService::import_from_all_apps.
- [ ] Existing MCP tests pass unchanged or are migrated one-to-one.

_Related:_ live-config-apps-mcp#7

---

<a id="ccs-095"></a>

### CCS-095 — Split schema.rs into DDL, per-version migration modules and pricing seed data

**P2** · Refactor (refactor) · effort **M** · area `persistence-analytics` (SQLite schema, DAOs & usage analytics) · epic E9 (Architecture refactors) · confidence high

**Depends on:** [CCS-090](#ccs-090)

**Where:** `src-tauri/src/database/schema.rs:24`, `src-tauri/src/database/schema.rs:415`, `src-tauri/src/database/schema.rs:1516`, `src-tauri/src/database/schema.rs:2398`, `src-tauri/src/database/schema.rs:126`, `src-tauri/src/database/schema.rs:839`

**Problem.** Every vendor price change edits the same file as the migrations and core DDL, so price updates, schema changes and their reviews collide; 3 of the last 8 commits to schema.rs touched only prices. The 15-arm match and the repeated table definitions make it easy to update one copy of a table's DDL and miss the others (see the schema-equivalence ticket). Reviewing a migration means scrolling past about 1,200 lines of price tuples.

**Evidence.**

> src-tauri/src/database/schema.rs is 3,024 lines: create_tables_on_conn :24-406, migration dispatcher :415-532 (15-arm match), migrate_v0_to_v1..migrate_v14_to_v15 :535-1514, seed_model_pricing :1516-2396 (881 lines, 174 tuples) and repair_current_model_pricing :2398-2743 (346 lines, 27 tuples), so 1,227 lines (41%) are price data.
> Current-shape DDL is repeated: proxy_config at :126/:839/:1401, usage_daily_rollups at :277/:1105/:1313, model_pricing at :236/:709/:1254, skills at :85/:910/:1027.
> src-tauri/src/database/schema.rs:2399-2401
>         let pricing_fixes = [
>             // 2026-07-12 GPT-5.6 家族 cache write=1.25× 输入价（OpenAI 5.6 起的新规），
>             // 修正早期 seed 的 0 值；只匹配未被用户改过的行
> git log -8 -- schema.rs: a7b4dd9, 62e44c4 and 31ee428 only edit price tables.

**Proposal.** Pure move with no behavior change: database/schema/ddl.rs holds the current DDL as consts used by create_tables; database/schema/migrations/ holds mod.rs with a `const MIGRATIONS: &[(i32, fn(&Connection) -> Result<(), AppError>)]` registry plus v01.rs..v15.rs, each historic migration keeping its own historic DDL; database/pricing_seed.rs (or an include_str! JSON/TOML data file with a load-and-validate test) holds the prices. Keep seed and repair semantics identical.

**Acceptance criteria**

- [ ] schema.rs (or schema/mod.rs) is under 700 lines and contains no price tuples.
- [ ] The migration dispatcher iterates a registry, so adding v16 takes one new file and one registry entry.
- [ ] A test validates the seed data (unique lowercase IDs, parseable decimal prices), and all existing database tests pass unchanged.

_Related:_ persistence-analytics#10

---

<a id="ccs-096"></a>

### CCS-096 — Introduce a query-key registry and shared invalidation helpers for the data layer

**P2** · Refactor (refactor) · effort **M** · area `frontend-shell-data` (Frontend shell, hooks & data layer) · epic E9 (Architecture refactors) · confidence high

**Where:** `src/lib/query/mutations.ts:85-107`, `src/lib/query/mutations.ts:205-227`, `src/lib/query/omo.ts:6-11`, `src/lib/query/omo.ts:67-68`, `src/lib/query/usage.ts:148-149`, `src/components/UsageScriptModal.tsx:552`, `src/App.tsx:665-680`, `src/App.tsx:735-748`

**Problem.** Each mutation and component writes its invalidations by hand, so the chains drift apart. Add and delete skip the live-ID caches that switch refreshes. Dead ['omo','provider-count'] keys are invalidated four times. omoKeys/omoSlimKeys are exported and never used. UsageScriptModal writes cache entries by copying the usage-script key shape. App.handleConfirmAction and handleDuplicateProvider hold yet more copies of the per-app chain. Renaming a key or adding an app means grepping 25 files, and a typo fails silently, because invalidating a key that no query registers is a no-op.

**Evidence.**

> Counts: 166 inline queryKey: ["..."] arrays across 25 files (top roots: providers 23, skills 21, proxyStatus 18, mcp 9, proxyTakeoverStatus 8, settings 7, profiles 7, proxyConfig 6). Key factories exist only for usage, subscription, openclaw, hermes and omo.
>
> src/lib/query/omo.ts:6-10 (a factory exported as omoKeys/omoSlimKeys at lines 67-68 and never used)
> function createOmoQueryKeys(prefix: string) {
>   return {
>     all: [prefix] as const,
>     currentProviderId: () => [prefix, "current-provider-id"] as const,
>   };
>
> src/lib/query/mutations.ts:93,99 (also 213 and 219: keys that no query registers)
>           queryKey: ["omo", "provider-count"],
>           queryKey: ["omo-slim", "provider-count"],
>
> src/components/UsageScriptModal.tsx:552 (copies the shape of usageKeys.script by hand; also at 601, 631 and 673)
>           queryClient.setQueryData(["usage", provider.id, appId], result);

**Proposal.** Create src/lib/query/keys.ts with factories for the cross-module roots: providers, liveProviderIds(app), settings, proxyStatus/proxyTakeoverStatus/proxyConfig, mcp, skills, profiles and omo/omoSlim. Migrate invalidateQueries and setQueryData call sites to these factories, and add invalidateProxyState and invalidateSettings helpers. This builds on #2's provider helper and #14's usageScript root rather than duplicating them. Add a test that every key passed to invalidateQueries starts with a registered root.

**Acceptance criteria**

- [ ] No inline string-literal queryKey arrays remain outside src/lib/query/keys.ts (rg count is 0).
- [ ] Provider add, delete and switch, and App's remove-from-config, all use one invalidateAfterProviderChange helper.
- [ ] A unit test fails when a helper produces a key prefix that no registered factory produces.

_Related:_ frontend-shell-data#11

---

<a id="ccs-097"></a>

### CCS-097 — Decompose App.tsx and replace scattered app checks with a capability map

**P2** · Refactor (refactor) · effort **L** · area `frontend-shell-data` (Frontend shell, hooks & data layer) · epic E9 (Architecture refactors) · confidence high

**Depends on:** [CCS-096](#ccs-096)

**Where:** `src/App.tsx:125-134`, `src/App.tsx:175-176`, `src/App.tsx:222-236`, `src/App.tsx:255-258`, `src/App.tsx:284-302`, `src/App.tsx:448-476`, `src/App.tsx:600-605`, `src/App.tsx:728-732`, `src/App.tsx:830-843`, `src/App.tsx:1000-1003`, `src/App.tsx:1250-1253`, `src/config/appConfig.tsx:18-27`

**Problem.** Adding an app or a view means editing dozens of literal comparisons spread over 1,500 lines, and the cost already shows. The sessions fallback became dead code once every app gained sessions. VALID_APPS duplicates APP_IDS. The additive-mode check (opencode/openclaw/hermes) is repeated at 665-680, 728-732, 1000-1003 and 1250-1253, and ProviderCard and ProviderActions each define isAdditiveMode differently. The same file contains several small defects: the resize-listener race (under StrictMode the first mount's listener leaks), Ctrl/Cmd+, (line 604) reopening Settings on whichever tab was last set through setSettingsDefaultTab, and handleImportSuccess fetching providers twice (an invalidate with refetchType 'all' followed by refetchQueries type 'all').

**Evidence.**

> Metrics: App.tsx has 1,673 lines; App() spans 170-1671, with 59 imports, 12 useState, 12 useEffect, 5 useTauriEvent, 24 setCurrentView calls, 28 literal activeApp comparisons, 17 sharedFeatureApp comparisons, 29 currentView comparisons and 8 `as any`.
>
> src/App.tsx:222-229 (dead: every possible sharedFeatureApp value is excluded, so this never fires)
>   // Fallback from sessions view when switching to an app without session support
>   useEffect(() => {
>     if (
>       currentView === "sessions" &&
>       sharedFeatureApp !== "claude" &&
>       sharedFeatureApp !== "codex" &&
>       sharedFeatureApp !== "grokbuild" &&
>       sharedFeatureApp !== "opencode" &&
>
> src/App.tsx:125-126 (duplicates APP_IDS in src/config/appConfig.tsx:18)
> const VALID_APPS: AppId[] = [
>   "claude",
>
> src/App.tsx:255-256
>   const promptPanelRef = useRef<any>(null);
>   const mcpPanelRef = useRef<any>(null);
>
> src/App.tsx:462-463 (the cleanup can run before onResized resolves, and the listener is then never removed)
>         await syncWindowMaximizedState();
>         unlistenResize = await currentWindow.onResized(() => {

**Proposal.** 1) Add APP_CAPABILITIES next to APP_IDS (flags: additive, sessions, skills, mcp, proxyTakeover, failover, sharedFeatureApp) and replace the literal comparisons and VALID_APPS with it. 2) Extract useAppNavigation (view and app persistence, hotkeys, fallbacks), useAppEventBridges (provider-switched, profile-applied, sync-status and proxy-warning listeners, using useTauriEvent's disposed-guard pattern), useStartupChecks (the migration and skills-migration results), AppHeader/AppToolbar and a ProvidersView component. 3) Type the panel refs with exported handle interfaces. Target: App.tsx under 400 lines, with no literal app-id comparisons outside appConfig.

**Acceptance criteria**

- [ ] App.tsx has no string-literal comparisons against activeApp or sharedFeatureApp; capabilities come from APP_CAPABILITIES.
- [ ] App.tsx is under 400 lines, and the extracted navigation hook has unit tests for view fallback and the Ctrl/Cmd+, and Escape hotkeys.
- [ ] App.tsx has no useRef<any> and no WebkitAppRegion `as any` casts.
- [ ] tests/integration/App.test.tsx passes without changes.

_Related:_ frontend-shell-data#10

---

<a id="ccs-098"></a>

### CCS-098 — Split ProviderFormFull into per-app editors and stop mounting other apps' hooks/queries

**P2** · Refactor (refactor) · effort **L** · area `provider-forms-core` (Provider editor core) · epic E9 (Architecture refactors) · confidence high

**Depends on:** [CCS-069](#ccs-069)

**Where:** `src/components/providers/forms/ProviderForm.tsx:254-2569`, `src/components/providers/forms/ProviderForm.tsx:1572-1649`, `src/components/providers/forms/ProviderForm.tsx:1053-1137`, `src/components/providers/forms/ProviderForm.tsx:1879-2084`, `src/components/providers/forms/hooks/useApiKeyLink.ts:83-92`, `src/components/providers/forms/hooks/useOpenclawFormState.ts:62`, `src/components/providers/forms/hooks/useHermesFormState.ts:81`, `src/components/providers/forms/hooks/useOmoModelSource.ts:48`, `src/components/providers/forms/hooks/useCodexCommonConfig.ts:121-127`

**Problem.** Opening the Claude editor triggers getAll/getCurrent IPC for opencode, openclaw and hermes, plus Codex and Gemini snippet loads (and, if a Codex snippet exists, a backend TOML merge for a Claude form). State, effects and submit branches for seven apps are interleaved, so every change risks the others. That is the root of the stale-state bugs in this scope, and the submit pipeline cannot be unit-tested.

**Evidence.**

ProviderFormFull spans src/components/providers/forms/ProviderForm.tsx:254-2569 (about 2,316 lines) with 27 useState and 99 `appId === "` comparisons. On every render, for every app, it calls about 25 custom hooks, including six copies of useApiKeyLink that differ only in appId (1572-1649). The appId only gates a boolean that is true for all six (useApiKeyLink.ts:83-92). Example (1577-1583):
```
  } = useApiKeyLink({
    appId: "claude",
    category,
    selectedPresetId,
    presetEntries,
    formWebsiteUrl: form.watch("websiteUrl") || "",
  });
```
Hooks for other apps fire IPC regardless of appId: useOpenclawFormState.ts:62 `const { data: openclawProvidersData } = useProvidersQuery("openclaw");`, useHermesFormState.ts:81 `const { data: hermesProvidersData } = useProvidersQuery("hermes");`, useOmoModelSource.ts:48 `const { data: opencodeProvidersData } = useProvidersQuery("opencode");`. useProvidersQuery has no `enabled` option (src/lib/query/queries.ts:56-60). useCodexCommonConfig loads `configApi.getCommonConfigSnippet("codex")` on every mount (121-127) and takes no `enabled` flag (ProviderForm.tsx:747-754); likewise Gemini. Provider-key validation is triplicated for opencode/openclaw/hermes (1053-1137, one keyPattern at 1055), and so is the provider-key JSX (branches at 1879, 1945 and 2011-2084).

**Proposal.** Target shape: ProviderForm keeps dispatch and a shared shell (BasicFormFields, preset selector, ProviderAdvancedConfig, footer, soft-issue dialog). Per-app editors (ClaudeProviderEditor, CodexProviderEditor, GeminiProviderEditor, and AdditiveProviderEditor for opencode/openclaw/hermes) each own only their hooks and expose buildSettings()/buildMetaPatch() through a small interface. Pure builders live in forms/helpers. Quick wins for a first PR: one `useApiKeyLink({ appId })` call; `<ProviderKeyField>` and `validateProviderKey()` shared by the three additive apps; an `enabled` option on useProvidersQuery wired from the three hooks; `enabled` on the Codex and Gemini common-config hooks.

**Acceptance criteria**

- [ ] ProviderForm.tsx is under 900 lines and each per-app editor under 700.
- [ ] Mounting the form for appId=claude makes no getAll/getCurrent IPC for opencode, openclaw or hermes and no get_common_config_snippet for codex or gemini (IPC-mock test).
- [ ] useApiKeyLink is called once, and provider-key validation lives in one tested helper.
- [ ] Submit payload snapshots from the builder tests are unchanged.

_Related:_ provider-forms-core#10

---

<a id="ccs-099"></a>

### CCS-099 — Split lib.rs run() into bootstrap modules with table-driven startup imports

**P2** · Refactor (refactor) · effort **L** · area `app-shell-commands` (App bootstrap, tray, settings & commands) · epic E9 (Architecture refactors) · confidence high

**Depends on:** [CCS-025](#ccs-025)

**Where:** `src-tauri/src/lib.rs:227`, `src-tauri/src/lib.rs:318`, `src-tauri/src/lib.rs:687`, `src-tauri/src/lib.rs:709`, `src-tauri/src/lib.rs:760`, `src-tauri/src/lib.rs:1201`, `src-tauri/src/app_store.rs:128`

**Problem.** Each new app type needs edits to several copy-pasted blocks inside a closure that cannot be unit-tested. Ordering defects stay invisible: the logger starts after path resolution, the URL handler is registered after plugin init, and the log level is applied late. The 880-line setup closure also makes startup changes hard to review.

**Evidence.**

lib.rs has 2134 lines:
- run() spans lines 227-1678 (about 1450 lines).
- Its ~880-line .setup closure (318-1200) mixes logging, DB init and migration dialogs, ~340 lines of startup imports, deep-link registration, the tray build and background loops.
- The generate_handler list (1201-1525) registers about 280 commands.

Imports are copy-pasted per app: MCP ×6 (760-811), OMO/OMO-slim ×2 (709-758) and live provider imports ×3 (687-707). Only classify_exit_request and enabled_proxy_apps_on_startup are tested (2088-2134).

Dead code remains. migrate_app_config_dir_from_settings does nothing but is called on every start (app_store.rs:128-135, lib.rs:840). 12 registered commands have no frontend caller, e.g. enter_lightweight_mode, get_config_status, import_from_deeplink and read_claude_plugin_config.

lib.rs:764-770:
```
                match crate::services::mcp::McpService::import_from_claude(&app_state) {
                    Ok(count) if count > 0 => {
                        log::info!("✓ Imported {count} MCP server(s) from Claude");
                    }
                    Ok(_) => log::debug!("○ No Claude MCP servers found to import"),
                    Err(e) => log::warn!("✗ Failed to import Claude MCP: {e}"),
                }
```

**Proposal.** - Create src-tauri/src/bootstrap/{logging,paths,database,startup_imports,deeplink,tray,background,exit,dialogs}.rs, each a function taking &App or &AppState.
- Express startup imports as a table of (AppType, importer) entries run through one logging helper.
- Move the handler list into commands/registry.rs.
- Delete the no-op migration and the unused commands, or gate them behind test-hooks.
- Target: run() under 150 lines, setup under 100 lines, and the database-init and startup-import steps testable with a temp HOME.

**Acceptance criteria**

- [ ] run() is under 150 lines and the setup closure under 100 lines, with behaviour unchanged (existing tests pass).
- [ ] MCP, OMO and live startup imports are table-driven; adding an app is one table entry.
- [ ] The unused commands and migrate_app_config_dir_from_settings are removed or their reason for staying is documented.
- [ ] The database-init/migration and startup-import steps have unit tests that use a temp HOME.

_Related:_ app-shell-commands#12

---

<a id="ccs-100"></a>

### CCS-100 — Delete dead response_handler.rs, ProxySession and unused usage parsers

**P2** · Refactor (refactor) · effort **S** · area `proxy-resilience` (Proxy routing, failover, circuit breaker, rectifiers & usage accounting) · epic E9 (Architecture refactors) · confidence high

**Where:** `src-tauri/src/proxy/response_handler.rs:1-232`, `src-tauri/src/proxy/mod.rs:49-53`, `src-tauri/src/proxy/session.rs:16-185`, `src-tauri/src/proxy/usage/parser.rs:72-80`, `src-tauri/src/proxy/usage/parser.rs:231-233`, `src-tauri/src/proxy/usage/parser.rs:286-289`, `src-tauri/src/proxy/usage/parser.rs:319-321`, `src-tauri/src/proxy/usage/calculator.rs:114-120`, `src-tauri/src/services/proxy.rs:606`, `src-tauri/src/services/proxy.rs:1372`, `src-tauri/src/services/proxy.rs:1528`, `src-tauri/src/services/proxy.rs:1644`, `src-tauri/src/services/proxy.rs:3033`, `src-tauri/src/database/dao/proxy.rs:489`

**Problem.** About 450 lines of misleading code sit in the accounting path. from_codex_response_adjusted subtracts cached tokens from input, and the live calculator subtracts them again for codex (input_includes_cache_read), so wiring it up by mistake would discount cache twice. The stale allow attributes also hide real dead-code warnings.

**Evidence.**

> response_handler.rs (232 lines) is marked `#[allow(dead_code)]` throughout (lines 19, 29, 40, 48, 146, 149, 176, 179). It is only re-exported, through `pub use response_handler::{NonStreamHandler, ResponseType, StreamHandler};` (mod.rs:49).
>
> It is the only caller of ProxySession and ClientFormat (session.rs:18-185, also dead_code). It is also the only caller of from_codex_stream_events, from_codex_response_adjusted and from_openrouter_response (response_handler.rs:136, 163, 167).
>
> ApiType (parser.rs:72-80), CostCalculator::try_calculate (calculator.rs:115) and UsageLogger::log_error (logger.rs:130) are used only in tests.
>
> The reverse also happens: from_claude_stream_events (parser.rs:113) and from_gemini_stream_chunks (457) carry stale `#[allow(dead_code)]`, yet handler_config.rs:140/167 and handlers.rs:447 use them.

**Proposal.** Remove response_handler.rs and its re-export, ProxySession, the three dead parsers and their tests, ApiType, and try_calculate. Remove ClientFormat too, unless the session-id ticket reuses it as the typed protocol key. Drop the stale allow attributes on the parsers that are in use.

Also covers: Delete the dead bulk-takeover path, no-op legacy flag and unused legacy proxy commands (proxy-service#7); Remove dead v3.6 MCP IPC commands and legacy sync_enabled_to_* code paths (live-config-apps-mcp#13)

**Acceptance criteria**

- [ ] cargo clippy passes with no new warnings after the removal.
- [ ] The proxy/usage directory and session.rs contain no allow(dead_code) on items that are used.
- [ ] Existing tests for the live parsers pass unchanged.
- [ ] rg for start_with_takeover, takeover_live_configs, backup_live_configs, takeover_live_config_best_effort and set_live_takeover_active returns no matches.
- [ ] The production part of services/proxy.rs shrinks by at least 380 lines; cargo test and pnpm typecheck pass.
- [ ] After deleting the claude row, get_proxy_config_for_app("claude") returns Claude's defaults (max_retries 6).
- [ ] lib.rs registers only the five unified MCP commands.
- [ ] `rg 'sync_enabled_to_|collect_enabled_servers|upsert_mcp_server_in_config' src-tauri/src` returns nothing.
- [ ] src/lib/api/mcp.ts exposes only the five methods in use; typecheck and existing tests pass.
- [ ] Codex comment and format preservation is still covered by a McpService-level test.

_Related:_ proxy-resilience#14, proxy-service#7, live-config-apps-mcp#13

---
