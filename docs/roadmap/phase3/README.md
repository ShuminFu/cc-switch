# CC Switch — Roadmap, phase 3

> Status: **Implemented** (see [STATUS.md](STATUS.md) and [OWNER-CHECKLIST.md](OWNER-CHECKLIST.md)) · Drafted 2026-12-01 · Base: branch `claude/nifty-feynman-s6le9x` after phase 2 ([../next/README.md](../next/README.md), status in [../next/STATUS.md](../next/STATUS.md)).
>
> **90 tickets** in [tickets.md](tickets.md) (CSV: [tickets.csv](tickets.csv)).

## 1. Where the project stands now

Both earlier roadmaps (90 tickets each) are implemented. Phase 2 added:

- **A smarter proxy:** rate-limit parking, routing rules, an inspector with replay and shadow traffic, weighted and fastest-first balancing, sticky sessions, concurrency limits, a response cache, QuickJS hooks, `/metrics`, and request bodies streamed at ~1.15× their size (ADR-0013).
- **Cost controls:** budgets, forecasts, exports, per-project attribution, webhooks, digests, anomaly detection and retention.
- **Sync and teams:** per-record merge sync, background polling, devices, signed team bundles, git export, scheduled backups and key rotation.
- **A platform:** a companion CLI, a local socket API, a VS Code extension, launchers, data-only plugins (Qwen Code, Crush), local models, packaging, update rollback, an MCP registry with health checks, skill update checks and prompt versions.
- **UX:** a command palette, onboarding, WCAG checks, diff-before-write, drift detection, session search, export and cost, and nine locales. Schema version 24.

What is left:

| Area            | Today                                                                         | Gap                                                                                                                                                                      |
| --------------- | ----------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Release         | Signing, catalog, packages and the VS Code extension are wired up             | Owner secrets and accounts are still missing; the CLI binaries are unsigned; 4 CI jobs have never run                                                                    |
| Proxy           | Failover, routing and inspection for Claude, Codex, Gemini CLI and Grok Build | OpenCode/OpenClaw/Hermes have `proxy_takeover: false` despite a "go" spike; Codex handlers still buffer bodies; 0 `count_tokens` handling; one global outbound proxy     |
| Agent workflows | One global provider per app; Claude-only "open terminal with provider"        | No per-project pinning without a global switch; 0 support for Claude Code hooks, subagents, slash commands or permissions; one enabled prompt per app                    |
| Sessions        | List, search, export, cost                                                    | Tool calls are shown as `[Tool: name]`; no notes, pins or cleanup; resume uses the global provider                                                                       |
| Cost            | Budgets per global/app/provider, daily/monthly                                | No session or project budgets, no rolling windows, averages only for latency, unpriced usage invisible, no status line                                                   |
| Ecosystem       | 8 local API methods; 2 VS Code commands; data-only plugins in JSON/.env       | MCP secrets in plaintext; no project-scoped MCP; unsigned plugins only; no TOML/YAML specs; declarative apps lack proxy, skills, prompts and sessions                    |
| Sync & teams    | Merge sync over WebDAV/S3; signed bundles                                     | Routing rules, hooks and prompt versions don't sync; no team policies or update checks                                                                                   |
| Remote          | LAN proxy with one shared token                                               | No headless mode, no web dashboard, no per-device keys                                                                                                                   |
| Quality         | 70% frontend coverage gate, 3 fuzz targets, 3 desktop e2e specs               | No Rust coverage, no property tests, 129 untyped commands, ~376 generic `MESSAGE` errors, and 73 `format!` strings with Chinese text in `commands/` (some are log lines) |

## 2. Themes and milestones

| Milestone | Theme                                   | Tickets | Outcome                                                                                                                                                                                      |
| --------- | --------------------------------------- | ------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **M0**    | Carry-over, release & quality           | 17      | Owner-dependent release work is done, every CI job is green and required, errors are coded and localized, and the safety nets (Rust coverage, property tests, fuzzing) are in place          |
| **M1**    | Agent & project workflows               | 15      | Providers can be pinned per project and used for one run without a global switch; hooks, subagents, slash commands, permissions and composable prompts are managed; sessions show tool calls |
| **M2**    | Proxy & routing                         | 14      | The proxy serves every built-in app, routes by project and context window, scans for leaked secrets, and handles large Codex requests in bounded memory                                      |
| **M3**    | Cost & observability                    | 11      | Session/project and rolling budgets, a Claude Code status line, latency percentiles, cache savings, visible unpriced usage, OTLP and Grafana                                                 |
| **M4**    | Extensions, teams & sync                | 20      | MCP secrets in the keychain and project-scoped MCP, local API v2, richer editor integration, signed plugins in more formats, full sync coverage and team policies                            |
| **M5**    | Remote companion, accessibility & scale | 13      | A headless proxy with a web dashboard and per-device keys, reduced motion and zoom, and lists and queries that stay fast at scale                                                            |

By priority there are 15 P1, 41 P2 and 34 P3 tickets. By type: 59 features, 7 tests, 6 chores, 5 performance, 5 security, 4 fixes, 2 refactors and 2 docs tickets. By size: 35 S, 46 M, 8 L and 1 XL.

About 30% of the tickets close gaps left by phase 2: the 23 **CA** tickets, plus RT-01/RT-02 (FEAT-12 spike), CL-01 (phase-2 tables missing from sync) and QA-04 (error codes). The rest are new user-facing features.

### Suggested order

1. **M0 first, in parallel with M1:**
   - CA-01 and CA-03 unblock signed releases and make the dormant CI jobs count. Schedule CA-01, CA-02 and CA-04..CA-08 with the owner, next to a release.
   - QA-04 (coded errors) touches many commands, so land it before the M1 features add more.
2. **M1 starts with AG-02.** `cc-switch-cli run` is the mechanism AG-03, AG-09 and the Codex part of AG-01 build on. AG-13 (prompt composition) comes before CA-13 and AG-14.
3. **M2 starts with RT-01.** It is the largest ticket and the base for RT-02 and CA-18. RT-05 is small and unblocks the proxy mode of AG-01.
4. **M3 runs alongside M2.** OB-01 and OB-03 need no proxy changes beyond a new budget scope.
5. **M4 starts with EX-01 and CL-01.** EX-01 must land before any feature writes MCP config into repositories (EX-02). CL-01 must land before team policies (CL-02).
6. **M5 starts with MO-05, then MO-01.** Per-device keys come before anything is exposed beyond loopback (MO-03, MO-04, MO-06).

## 3. Dependency highlights

```mermaid
graph LR
  AG02[AG-02 cli run] --> AG03[AG-03 terminal any app]
  AG02 --> AG09[AG-09 resume with provider]
  AG04[AG-04 Codex profiles] --> AG01[AG-01 project pin]
  RT05[RT-05 project routing] --> AG01
  RT05 --> RT06[RT-06 simulator]
  AG01 --> EX06[EX-06 VS Code v2]
  AG13[AG-13 prompt composition] --> AG14[AG-14 multi-app prompt]
  AG13 --> CA13[CA-13 prompt variables]
  AG11[AG-11 session notes] --> AG12[AG-12 cleanup]
  RT01[RT-01 additive-app proxy] --> RT02[RT-02 additive fallback]
  RT01 --> CA18[CA-18 declarative proxy]
  OB01[OB-01 session budgets] --> OB03[OB-03 status line]
  QA05[QA-05 API reference] --> EX05[EX-05 local API v2]
  EX05 --> EX06
  EX05 --> CA23[CA-23 JetBrains]
  EX01[EX-01 MCP secrets] --> EX02[EX-02 project MCP]
  EX01 --> EX04[EX-04 MCP OAuth]
  CA02[CA-02 catalog publish] --> CA19[CA-19 signed plugins]
  CA19 --> CA20[CA-20 script templates]
  EX07[EX-07 TOML/YAML specs] --> EX08[EX-08 more CLIs]
  CL01[CL-01 sync new tables] --> CL02[CL-02 team policies]
  CA01[CA-01 signing] --> CA04[CA-04 CLI signing]
  CA03[CA-03 dormant CI] --> CA11[CA-11 more e2e]
  CA03 --> QA03[QA-03 fuzz targets]
  MO01[MO-01 headless proxy] --> MO02[MO-02 container]
  MO01 --> MO07[MO-07 SSH CLI]
  MO05[MO-05 client keys] --> MO03[MO-03 web dashboard]
  MO03 --> MO04[MO-04 remote actions]
  MO05 --> MO06[MO-06 QR pairing]
```

## 4. Schema changes planned

| Ticket        | Change                                                                                                                            |
| ------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| AG-06 / AG-07 | `agents` and `commands` library tables, enabled per app through `resource_app_enablement`                                         |
| AG-11         | `session_annotations` (pin, note, tags per session)                                                                               |
| OB-07         | Hourly provider-health rollup table                                                                                               |
| MO-05         | `proxy_client_keys` table and a `client_key` column on `proxy_request_logs`                                                       |
| CL-01         | No new tables: new sync record kinds for `routing_rules`, `provider_hooks` (both already have `updated_at`) and `prompt_versions` |

Each one follows `docs/dev/database.md`: bump `SCHEMA_VERSION` (from 24), write an idempotent migration, and test the chain. Budgets (OB-01, OB-02), team policies (CL-02) and pins (AG-01) stay in the `settings` table or the project file and need no migration.

## 5. Risks and open questions for the owner

- **Owner-only work:** CA-01, CA-02 and CA-04..CA-08 need certificates, accounts, reviewers or testers. CA-03 needs branch-protection changes; EX-08 needs a decision on which CLIs; CA-23 needs a JetBrains Marketplace account. If these stay open, M0 cannot close. Plan them around a release.
- **Project pinning (AG-01)** writes into repositories (`.claude/settings.local.json`, `.gemini/settings.json`). Each CLI's precedence rules must be checked against its docs, and keys must never land in a tracked file. **Question:** is writing project-local files acceptable, or should pinning be proxy-only (RT-05)?
- **Remote companion (MO-01..MO-07)** goes against phase 2's "no mobile apps" scope. It stays local-first: no hosted service, no native app, off by default. **Question:** confirm that a LAN web dashboard is in scope, and whether remote _actions_ (MO-04) should ship at all.
- **Secret scanning (RT-08)** edits prompts in flight. It must be opt-in, and with it off the bytes on the wire must not change (ADR-0013 tests). A false positive in `block` mode stops work, so the default mode should be `warn`.
- **Additive-app proxy (RT-01)** rewrites provider base URLs in three more config formats. Restoring them on stop must be exact. Reuse the staged apply with rollback (SR-06), and ship it behind a per-provider opt-in.
- **Team policies (CL-02)** let a bundle author lock settings on members' machines. **Question:** should members always be able to override locally (with a visible warning), or should a lock be hard?
- **New ADRs expected:** project pinning (AG-01), proxy routes for additive and declarative apps (RT-01/CA-18), the remote dashboard and client keys (MO-03/MO-05), and plugin signing (CA-19).

## 6. Out of scope

- A hosted CC Switch service, accounts or a public relay. Remote access stays on the user's own machines.
- Native mobile apps (MO-03 is a web page served by the user's proxy).
- Delta updates: the Tauri v2 updater has none (ADR-0011).
- HTTP/2 to upstreams: evaluated and not adopted (architecture.md, PX-13).
