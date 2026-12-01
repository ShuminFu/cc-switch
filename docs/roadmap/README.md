# CC Switch — Next-Phase Roadmap (post v3.17.0)

> Status: **Proposal** · Baseline commit: `613fef7` (main, after v3.17.0) · Drafted 2026-11-29
>
> Implementation status per ticket: [`STATUS.md`](./STATUS.md). Next phase (90 tickets): [`next/`](./next/README.md). Phase 3 (90 tickets, implemented): [`phase3/`](./phase3/README.md), status in [`phase3/STATUS.md`](./phase3/STATUS.md).
>
> All `file:line` references in this roadmap and in [`tickets.md`](./tickets.md) point at that baseline commit. Line numbers drift; search by symbol name if they no longer match.

## 1. Where the project is today

CC Switch has grown fast: 8 releases in ~2 months (3.15.0 → 3.17.0), ~229k lines of Rust + TypeScript, 8 supported apps (Claude Code, Claude Desktop, Codex, Gemini CLI, Grok Build, OpenCode, OpenClaw, Hermes), a multi-protocol local proxy, usage/cost accounting, sessions, MCP, skills, prompts, profiles and WebDAV/S3 sync.

The feature surface is strong. The debt is concentrated in a few places:

| Signal | Evidence |
|---|---|
| **Fix churn is concentrated in Codex and the proxy.** | In the 3.15–3.17 changelog "Fixed" sections, ~68 of 176 bullets touch Codex, ~62 touch proxy/takeover/protocol bridges and ~31 touch usage/pricing. Post-release commits (`613fef7`, `6d316c0`, `9ca1a41`) keep the pattern going. |
| **God files.** | `services/proxy.rs` 7.2k lines, `commands/misc.rs` 5.4k, `proxy/forwarder.rs` 4.8k, `services/usage_stats.rs` 4.2k, `services/provider/mod.rs` 4.0k, `codex_config.rs` 3.5k, `ProviderForm.tsx` 2.6k (95 `appId ===` branches), `App.tsx` 1.7k. |
| **No per-app abstraction.** | There is no backend trait per app. 35+ `match app_type` arms are spread across modules, and per-app bool columns (`enabled_claude` … `enabled_hermes`) mean every new app needs a DB migration (v14→v15 was added just for Grok Build). |
| **Security and data-safety gaps.** | Zip-slip in skill install, unvalidated MCP deeplink import, API keys written to world-readable temp files, an unauthenticated proxy when bound to `0.0.0.0`, and on Windows an "atomic" write that deletes the target before the rename. |
| **Stringly-typed IPC.** | 268 `invoke` command names with hand-synced TS types. 244 of 267 commands return `Result<_, String>`. The frontend maps errors by matching **Chinese backend error strings** (`src/utils/errorUtils.ts`). |
| **Quality gates are missing.** | No ESLint, no i18n parity check, no proxy end-to-end tests, no `cargo deny`/audit, no coverage, and no Windows Authenticode signing. |

## 2. Guiding principles for the next phase

1. **Stop the bleeding first.** Security and data-loss issues ship in a patch release before any refactor.
2. **Each fix class gets one test.** Every recurring bug category (SSE edge cases, protocol mapping, migrations) gets a regression harness, so the same class of bug cannot come back silently.
3. **Abstractions before new apps.** Land the `AppAdapter` trait and the normalized enablement table *before* adding a 9th app. A new app should be about one adapter file plus presets.
4. **Incremental, behaviour-preserving refactors.** Split big files as mechanical moves first (no logic change, green tests), then make semantic changes in separate PRs.
5. **Data-driven presets and pricing.** Move partner presets and model pricing out of compiled code, so routine preset churn no longer needs an app release.

## 3. Milestones

```
Week:        1   2   3   4   5   6   7   8   9  10  11  12  13  14  15  16  17  18
M0 Hardening ████████                                                    → v3.17.1
M1 Proxy reliability     ████████████████████                            → v3.18.0
M2 Backend foundations           ████████████████████████████            (rolling)
M3 Frontend foundations              ████████████████████████████        (rolling)
M4 Features                                          ████████████████████ → v3.19 / v3.20
QA/CI/Docs   ═══════════════════════════════════════════════════════════ (continuous)
```

### M0 — Hardening (v3.17.1, ~2 weeks)
**Goal:** close every known security hole and data-loss path. Small, reviewable PRs only.

- Security: SEC-01 (zip-slip), SEC-02 (MCP deeplink validation), SEC-03 (temp-file secrets), SEC-04 (secret file perms), SEC-05 (proxy auth on non-loopback), SEC-06 (QuickJS limits), SEC-07 (session path check), SEC-08 (S3 panic).
- Data safety: FIX-01 (Windows atomic write), FIX-02 (DB init order and backup), FIX-07 (Codex subprocess timeout).
- Proxy: PRX-01 (duplicate upstream request / double billing).
- Locale: FE-07a (10 keys missing from every locale, plus 30 missing zh-TW keys) and QA-02 (parity check).
- CI and docs: QA-05 (migration chain fixtures, needed by FIX-02), QA-08 (toolchain pin), QA-12 (labeler/PR template), DOC-02 (CONTRIBUTING).

**Exit criteria:** every SEC-* ticket has a regression test, and the patch release notes include a security section. Coordinate disclosure through GHSA per `SECURITY.md`.

### M1 — Proxy reliability (v3.18.0, ~5 weeks)
**Goal:** make the proxy predictable under failure, and stop the protocol-bridge regression treadmill.

- Foundation: QA-04 (end-to-end harness with a mock upstream). This must land first; everything below adds cases to it.
- SSE: PRX-10 (`SseDecoder`), PRX-14 (single stop-reason and usage mapping).
- Timeouts and transport: PRX-02, PRX-03, PRX-05, PRX-04.
- Concurrency and lifecycle: PRX-06, PRX-07, PRX-08, PRX-09.
- Robustness: PRX-11, PRX-12, PRX-13, PRX-15.
- Visible wins: FEAT-01 (breaker stats in the UI), FEAT-02 (enforce spend limits).

**Exit criteria:**
- The end-to-end suite covers failover, fail-back, SSE truncation, timeouts and all five protocol bridges.
- No `proxy`-labelled regression appears in the first two patch releases after 3.18.0.

### M2 — Backend foundations (rolling, ~8 weeks, parallel with M1/M3)
**Goal:** make adding an app or a command cheap and type-safe.

- REF-03 (typed `AppError`), then REF-04 (generated TS bindings), then FE-04/FE-05 on the frontend.
- REF-01 (`AppAdapter` trait), then REF-02 (normalized enablement table), then FEAT-11 (MCP parity).
- REF-05 (async commands / no `block_on`), FIX-03 (WAL + busy_timeout).
- Mechanical splits: REF-06, REF-07, REF-08, REF-09, REF-10, REF-11.
- Cleanup: REF-12 (dead code), REF-13 (usage backfill).

**Exit criteria:**
- Adding a hypothetical 9th app touches 1 adapter module, 1 presets file and i18n only, with no migration.
- No file under `src-tauri/src` is over 2,500 non-test lines.

### M3 — Frontend foundations (rolling, ~8 weeks)
**Goal:** a maintainable UI with clear quality gates.

- QA-01 (ESLint), QA-02 (i18n parity CI), FE-07 (full i18n cleanup).
- FE-01 (ProviderForm strategies), FE-02 (vendor registry + stable preset IDs).
- FE-03 (App shell, navigation, code splitting), FE-11 (split large components).
- FE-05, FE-06, FE-08 (a11y), FE-09 (event-driven proxy status), FE-10 (Agents stub), FE-12 (`any` cleanup).

**Exit criteria:**
- ESLint and i18n parity are blocking in CI.
- The initial JS chunk is at least 40% smaller than the baseline (measure in FE-03).
- `ProviderForm.tsx` is under 600 lines.

### M4 — Features (v3.19 / v3.20)
Prioritized by user value against dependency readiness:

| Priority | Ticket | Feature |
|---|---|---|
| P1 | FEAT-04 | Session resume on Windows/Linux |
| P1 | FEAT-06 | OS keychain storage for secrets |
| P1 | FEAT-07 | End-to-end encrypted sync payloads |
| P1 | FEAT-08 | Remote preset and pricing catalog |
| P1 | FEAT-09 | Project profiles: directory auto-activation, import/export |
| P2 | FEAT-03 | Active health probes |
| P2 | FEAT-05 | Persistent session index + redaction |
| P2 | FEAT-10 | Deeplink completion |
| P2 | FEAT-13 | Failover policies |
| P2 | FEAT-15 | Activity center |
| P2 | FEAT-16 | Undo / trash |
| P2 | FEAT-17 | Release channels |
| P3 | FEAT-12 | Proxy routes for OpenCode/OpenClaw/Hermes (spike) |
| P3 | FEAT-14 | German locale |

### Continuous — QA / CI / Docs
QA-03, QA-05, QA-06, QA-07, QA-09, QA-10, QA-11 and DOC-01 … DOC-05.

## 4. Dependency graph (critical paths)

```
QA-04 (proxy e2e harness) ──► PRX-10 ──► PRX-14
                         ├──► PRX-01/02/03/05
                         └──► PRX-08 ──► PRX-09 ──► FEAT-13
                                    └──► FEAT-01, FEAT-03

REF-03 (typed errors) ──► REF-04 (specta bindings) ──► FE-04 ──► FE-05
                                                  └──► FE-07 (drop errorUtils string matching)

REF-01 (AppAdapter) ──► REF-02 (enablement table) ──► FEAT-11 (MCP parity)
                   └──► FEAT-10 (deeplink app list unification)

REF-06 (misc.rs split, unified terminal launcher) ──► FEAT-04 (cross-platform resume)

FE-02 (vendor registry) ──► FEAT-08 (remote catalog) ◄── REF-09 (pricing seed → resource)

FEAT-06 (keychain) ──► FEAT-07 (encrypted sync)
```

## 5. Risks and mitigations

| Risk | Mitigation |
|---|---|
| Big refactors collide with the high feature and preset cadence. | Do mechanical moves in short-lived PRs merged within a day. Freeze the affected file for that window and announce it in the PR. |
| DB migration for REF-02 corrupts user data. | Fix FIX-02 (backup order) first. Add QA-05 golden-DB chain tests and keep the old columns readable for one release. |
| Keychain (FEAT-06) is unavailable on some Linux setups. | Fall back to the current storage with a visible warning, behind a setting. |
| The SSE decoder rewrite changes streaming behaviour. | Land QA-04 first with recorded fixtures from real upstreams. Roll out per bridge, one PR each. |
| Security fixes are disclosed before release. | Use private GHSA advisories, then publish them after v3.17.1 ships. |

## 6. Ticket index

See **[tickets.md](./tickets.md)** for full ticket bodies (evidence, proposal, acceptance criteria, dependencies). A flat CSV for import into GitHub Projects, Linear or Jira is in **[tickets.csv](./tickets.csv)**.

| Prefix | Category | Count |
|---|---|---|
| SEC | Security fixes | 9 |
| FIX | Correctness / data-safety fixes (core) | 7 |
| PRX | Proxy fixes and hardening | 15 |
| REF | Backend refactors | 13 |
| FE | Frontend fixes and refactors | 12 |
| FEAT | Features | 17 |
| QA | CI / testing / release engineering | 12 |
| DOC | Documentation | 5 |
| **Total** | | **90** |
