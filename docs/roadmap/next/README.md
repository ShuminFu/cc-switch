# CC Switch — Roadmap, phase 2

> Status: **In progress — see [STATUS.md](STATUS.md)** · Drafted 2026-11-30 · Base: branch `claude/nifty-feynman-s6le9x` after the first roadmap ([../README.md](../README.md), status in [../STATUS.md](../STATUS.md)).
>
> **90 tickets** in [tickets.md](tickets.md) (CSV: [tickets.csv](tickets.csv)).

## 1. Where the project stands now

The first roadmap (90 tickets) is implemented:
- **Hardening:** keychain storage, encrypted sync, and a LAN token for the proxy.
- **A reliable proxy:** sliding-window breakers, fail-back, retry policies, health probes, and a bounded-memory request path.
- **Structured errors and generated bindings:** every command returns `AppError` with a stable code, and the provider, settings and proxy APIs use generated types.
- **Normalized enablement data**, an incremental session index (schema v18), an activity center, a trash, release channels, a signed catalog, project hooks, a German UI, and coverage gates.

What is left breaks down as follows:

| Area | Today | Gap |
|---|---|---|
| Proxy | Ordered failover with breakers | No rate-limit awareness (0 `Retry-After` handling), no routing rules, no live request view |
| Cost | Per-provider limits, dashboard | No budgets/alerts, no export (0 CSV code), no forecasting, no per-project attribution |
| Sync | Encrypted snapshot sync | Whole-snapshot replace: concurrent edits on two devices lose data |
| Platform | GUI only; deeplinks | No CLI, no automation API, no editor integrations; 8 supported apps |
| Code health | 18 generated wrappers | 227 literal `invoke("…")` calls left; 6 Rust files over 2,400 lines; 48 lint warnings |
| Release | Signing wired but dormant | Owner secrets and the first catalog publication are outstanding |

## 2. Themes and milestones

| Milestone | Theme | Tickets | Outcome |
|---|---|---|---|
| **N0** | Carry-over, hygiene and developer experience | 21 | The carry-overs are finished (memory, signing, catalog demo, legacy columns), bindings cover every command, CI is faster, and there are real end-to-end tests |
| **N1** | Proxy intelligence | 14 | Requests are routed by rule, cost, latency and rate limit, and can be inspected and replayed |
| **N2** | Cost and observability | 10 | Budgets and alerts, exports, forecasts, attribution, webhooks |
| **N3** | Sync, teams, security and reliability | 15 | Conflict-free sync, team bundles, key rotation, a threat model with fuzzing, atomic apply |
| **N4** | Platform and ecosystem | 14 | A companion CLI and socket API, editor and launcher integrations, plugins, more CLIs, local models, packaging |
| **N5** | UX, accessibility and sessions | 16 | A command palette, onboarding, WCAG AA, drift detection, full-text session search, more languages |

By priority there are 15 P1, 40 P2 and 35 P3 tickets. By type: 60 features, 7 chores, 5 tests, 4 refactors, 4 fixes, 4 docs, 4 security and 2 performance tickets.

### Suggested order

1. **N0 first:**
   - NX-01, NX-02 and NX-03 close the first roadmap.
   - NX-05 (bindings) and NX-10 (macOS CI) remove the biggest verification blind spots.
   - DX-04 (end-to-end UI tests) makes the larger features below safe to land.
2. **N1 and N2 in parallel.** They touch different layers. PX-01 (`Retry-After`) and CO-01 (budgets) are the most requested behaviours and need no schema changes.
3. **N3 starts with TS-01.** Every team and multi-device feature depends on per-record merge.
4. **N4 starts with PL-01 and PL-02.** The CLI and socket API unblock the editor, launcher and shell-hook improvements.
5. **N5 runs alongside.** UX-01 and UX-03 come first, since they affect every other screen.

## 3. Dependency highlights

```mermaid
graph LR
  NX05[NX-05 bindings] --> DX03[DX-03 stories]
  PX03[PX-03 inspector] --> PX04[PX-04 replay]
  PX03 --> PX05[PX-05 shadow]
  CO01[CO-01 budgets] --> CO02[CO-02 forecast]
  CO01 --> CO09[CO-09 anomalies]
  CO01 --> UX09[UX-09 tray]
  TS01[TS-01 merge sync] --> TS02[TS-02 background sync]
  TS03[TS-03 team bundles] --> SR03[SR-03 signed deeplinks]
  PL02[PL-02 socket API] --> PL01[PL-01 CLI]
  PL01 --> PL04[PL-04 launchers]
  PL02 --> PL03[PL-03 editor ext.]
  PL05[PL-05 plugins] --> PL06[PL-06 more CLIs]
  PL12[PL-12 MCP tests] --> SR07[SR-07 process limits]
  TS08[TS-08 importers] --> UX02[UX-02 onboarding]
  NX02[NX-02 signing] --> PL08[PL-08 packages]
  NX02 --> NX03[NX-03 catalog demo]
```

## 4. Schema changes planned

| Ticket | Change |
|---|---|
| NX-04 | v19: rebuild `mcp_servers` / `skills` without the `enabled_*` columns |
| PX-02 | `routing_rules` table |
| CO-04 | `project_id` dimension on request logs and rollups |
| TS-01 | per-record change log (`updated_at`, `device_id`) on synced tables |
| PL-14 | `prompt_versions` table |
| UX-11 | FTS5 index next to `session_index` |

Each one follows docs/dev/database.md: bump `SCHEMA_VERSION`, write an idempotent migration, and test the chain from v12.

## 5. Risks

- **Sync merge (TS-01)** is the riskiest change: a bug loses user data. Ship it behind a setting and keep the snapshot path for one release. Test with recorded multi-device fixtures.
- **Streaming serialization (NX-01)** touches the raw HTTP path that preserves header case. Keep the current path as a fallback for bodies under 256 KB, which already go out in a single write.
- **The plugin system (PL-05)** widens the attack surface. Distribute plugins only through the signed catalog at first, and limit their file access to the paths they declare.
- **Socket API (PL-02):** authentication and file permissions must be reviewed on all three operating systems before it ships (SR-02).
- **Owner dependencies:** NX-02, NX-03 and PL-08 need repository secrets and releases. Plan them alongside a release, not in the middle of a cycle.

## 6. Out of scope

- A hosted CC Switch service or accounts. Everything stays local-first, and team sharing uses user-provided hosting.
- Mobile apps.
- Proxying for non-AI traffic.
