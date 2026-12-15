# CC Switch — next-phase plan

_Generated 2026-12-13 for the fork `ShuminFu/cc-switch`. Tickets: [TICKETS.md](TICKETS.md) · [tickets.json](tickets.json) · [tickets.csv](tickets.csv) (import-ready) · full finding ledger: [backlog.csv](backlog.csv)._

## 1. Where the fork stands

| Line | What it is | State |
|---|---|---|
| `main` (613fef7) | v3.17.0 | Baseline green except one test harness bug that shows up when tests run as root (§3) |
| PR #1 `claude/compassionate-curie-p9pggb` | 564 commits, 1,478 files, +198.8k/−56.8k; implements 774 previous-roadmap findings (684 done, 20 partial, 29 skipped) | Open and unreviewed. CI red on ubuntu, Windows, macOS, Flatpak and cargo-deny; CodeQL raises 66 alerts |
| `claude/review-upstream-changes-wxfdsw` | upstream v3.17.0 → v3.20.3+ (309 commits) | `main` can fast-forward with 0 conflicts |
| `claude/trusting-cray-cah63j` | 133 point fixes on `main` | Unmerged. Most fixes are duplicated in PR #1 or upstream |

These lines conflict with each other:

| Pair | Files | Hunks |
|---|---|---|
| PR #1 × upstream | 208 | 756 |
| PR #1 × cray | 148 | 635 |
| upstream × cray | 69 | 196 |

**The next phase is mostly about converging these lines.** New feature work should wait until they are converged.

## 2. How this plan was produced

1. **Baseline.** On `main`: typecheck, Prettier, vitest (72 files / 462 tests), cargo fmt, clippy `-D warnings`, and the full Rust test suite (lib: 2,007 passed).
2. **Subsystem sweep.** 20 parallel deep reads, one per subsystem or lens. 11 covered backend subsystems, 5 frontend areas and 4 cross-cutting lenses: security, concurrency/performance, errors/i18n/platform, and the engineering system (CI, tests, tooling, docs).
3. **PR #1 and integration review.** 7 reviews of PR #1's new code: secrets, proxy exposure, pipeline/IR, data layer, adapters, shell/CLI and frontend. 5 integration analyses: landing plan, upstream sync, cray harvest, CI root causes and CodeQL triage.
4. **Verification.** Each finding was checked by a separate skeptical verifier, which also recorded whether the issue is present on `main`, PR #1, cray and upstream.

| | Count |
|---|---|
| Findings | 656 (442 from `main`, 117 from PR #1 code, 97 from integration analysis) |
| Verified | 480: 434 confirmed, 46 partially (corrected), **0 refuted** |
| `main` findings already fixed by PR #1 | 144 of 369 verified. No new tickets for these; they ship by landing PR #1 |
| Fixed only on cray | 7 |
| Fixed upstream | 20 |
| Folded into the 100 tickets | 349 |

The other findings stay in `backlog.csv`, each with its verification state.

Every ticket lists its source findings and how each one was checked:

- `verified:*`: adversarial verifier.
- `spot-checked:*`: a lighter check of the ticket's lead finding.
- `finder-reported`: a secondary finding that the auditor cited but that was not checked again.
- `reproduced`: reproduced in this session.

## 3. Baseline on `main` (this session)

**Frontend.** Typecheck and format pass. Vitest passes (462 tests) but prints noise:

- MSW unhandled `get_installed_skills` / `list_profiles`
- unknown DOM props `darkMode` / `showValidation`

**Backend.** fmt and clippy pass. The lib tests pass: 2,007 passed, 2 ignored. The integration suites also pass, except `tests/import_export_sync.rs`. Run as root, that suite fails 26 tests:

1. `export_sql_returns_error_for_invalid_path` assumes `/nonexistent/directory` cannot be created, which is false for root.
2. Its panic poisons the shared `test_mutex()`, and the other 25 tests fail with PoisonError.

cray already fixes this (847e2eeef, 54b8b3610). See CCS-028.

**Hygiene gaps.**

- CI uses Node 20 while `.node-version` says 22.12.0.
- CONTRIBUTING documents `pnpm lint`, but no ESLint config exists.
- 10 `t()` keys are missing from `en.json`.
- zh-TW lacks 30 `settings.tool*` keys.
- 12 registered Tauri commands are never called by the frontend.

## 4. Strategy — five decisions

1. **Upstream first.** Fast-forward `main` to v3.20.3 before anything else (CCS-001). This is zero-conflict, already-released code, and it is the only order that can still fix the schema collision cleanly.
2. **Fix the schema-number collision before any fork build ships** (CCS-002, CCS-003, CCS-009).
   - PR #1's migrations v16–v18 differ from the v16–v18 that upstream released.
   - A fork build that opens a v3.20 database skips its own columns, and usage queries then fail.
   - Keep `user_version` on upstream numbering and track fork migrations by name.
   - Stop PR #1 snapshots from reaching v3.17/v3.20 peers on the db-v6 sync path.
3. **Land PR #1 as about 40 stacked, revertible slices, not as one merge** (CCS-004).
   - Build each slice from whole first-parent steps with `cherry-pick -m 1`, so the 25 hand-resolved merges are kept.
   - Merge each slice `--no-ff`, behind green CI.
   - Fix each red CI job inside the slice that introduced it (CCS-010…CCS-012, CCS-025).
   - Port upstream's changes to the files PR #1 restructured through tracked port maps (CCS-005…CCS-008, CCS-017…CCS-022).
4. **Use cray as a source of fixes only** (CCS-023). Map its unique fixes onto slices, record which behaviour wins where it conflicts, then archive the branch. PR #1's `access_guard` stays the single proxy auth layer, with cray's token features added to it (CCS-029).
5. **Fork identity and safety before the first pre-release.**
   - Use a fork-owned updater feed, catalog and signing key (CCS-013).
   - Port the upstream #5811 deep-link env-secret fix (CCS-014).
   - Restore container access to the proxy guard (CCS-015).
   - Write release notes and rollback paths for every changed default (CCS-024).

### Behaviour changes in PR #1 that need an explicit decision (CCS-024)

| Change | Risk | Recommendation |
|---|---|---|
| Codex "preserve official auth" defaults to on | Upstream moved to config-only auth writes (Codex 0.149) | Adopt upstream's model and drop the flip (CCS-007) |
| Flatpak file-level grants | Break `atomic_write` (rename into a granted file) | Fix `atomic_write` before narrowing grants |
| Sync credentials move to the OS keychain | Lost on downgrade | Export/escape hatch before the release (CCS-024) |
| Device-local settings stop syncing | Surprising for multi-device users | Release note plus settings hint |
| Restore keeps usage history by default | Changes restore semantics | Release note, explicit toggle in the dialog |
| Proxy requires a token for LAN/WSL/Docker clients | Breaks container setups (`host.docker.internal` gets 403) | Accept container aliases from local peers (CCS-015) and document the token |

## 5. Milestones

| Milestone | Window | Goal | Exit criteria | Tickets |
|---|---|---|---|---|
| **M0 Converge** | weeks 1–4 | One line: upstream v3.20.3 plus PR #1 slices, CI green | `main` = v3.20.3 + landed slices. Schema lineage test matrix green (upgrade, downgrade, mixed peers). All PR #1 CI jobs green; CodeQL baseline triaged and required. cray archived. Fork updater feed live | 32 |
| **M1 Secure the new surface** | weeks 3–7 | Close the trust-boundary gaps around PR #1's secrets, sharing, sync and proxy exposure | No vault placeholder resolves across providers. Imports are inert until reviewed. No secrets in logs or errors (SecretString). OAuth tokens in the keychain | 19 |
| **M2 Correctness** | weeks 6–10 | Data integrity and protocol correctness in code that is present on both lines | Live-file edits survive takeover. Atomic, lock-serialized writes everywhere. Streaming converters pass the gateway-quirk golden corpus. Proxy e2e covers Codex/Gemini in CI | 37 |
| **M3 Scale & polish** | weeks 9–14 | Performance, structured errors and i18n, a11y, developer experience | Structured IPC error contract used by all commands. Startup bundle budget enforced. a11y pass. Specta-generated command registry | 12 |

M0 and M1 overlap on purpose: security fixes to PR #1's code land inside or right after the slice that introduces that code.

## 6. Tracks

| Track | Theme | Tickets |
|---|---|---|
| A | Converge: upstream sync and PR #1 landing | 20 |
| B | Release engineering and CI | 9 |
| C | Security hardening | 22 |
| D | Proxy correctness | 16 |
| E | Live config and local-data integrity | 11 |
| F | Sync, backup and usage data | 6 |
| G | Frontend correctness, a11y and i18n | 8 |
| H | Platform, performance and developer experience | 8 |

**By type:** 69 fix · 23 improve · 8 refactor.

**By priority:** 17 P0 · 46 P1 · 33 P2 · 4 P3.

**Dependencies.** Tickets for code that exists on PR #1 depend on CCS-004, because they should be written against the landed slices and not against old `main`.

## 7. Top risks

- **Schema and sync compatibility (CCS-002/003/009).** This is the only issue that can corrupt users' data across versions. Nothing ships until the lineage matrix is green.
- **Hand-porting upstream into restructured files (CCS-005/006/017).** These are semantic conflicts, not just textual ones. For example, `services/proxy.rs` was deleted by PR #1 but grew by 3.5k lines upstream. Use port maps and parity tests, and re-run the mechanical splits instead of porting diffs by hand.
- **Unreviewable size.** The slices (CCS-004) exist so that every change is reviewable and revertible. Do not merge PR #1 as-is.
- **Drift returns.** A weekly upstream drift report with an upstream-first rule (CCS-045) keeps the fork from falling 300 commits behind again.

## 8. Notes

- GitHub Issues are disabled on this fork, so no issues were filed. `tickets.csv` has one row per ticket, with a Markdown `body` column. With Issues enabled, it can be imported with `gh` or any CSV importer.
- Branch statuses (`present` / `partial` / `fixed` / `not-checked`) are as of PR #1 head 9536d08, cray head 2e719a5, and upstream head bd247a4.

## 9. Integration status

_Updated 2026-12-15, after the last PR #1 slice (S37)._

The integration branch `claude/quirky-feynman-gro9h2` is now one line (CCS-001, CCS-004):

- **Upstream:** v3.20.3 plus 6 later upstream commits (bd247a4), merged first, no-ff (b9fd51d03).
- **PR #1:** 97 of its 99 first-parent steps, landed as 37 reviewable slices, S01–S37. Each slice is one no-ff merge titled `Land PR #1 slice <ID>: …`, with a `PR1-Steps:` trailer. Reverting a slice merge reverts that slice.
- **Dropped steps:** 89 and 99. Both are `docs/roadmap/STATUS.md` snapshots.
  - `docs/roadmap/STATUS.md` stays at PR #1's step-85 snapshot.
  - Do not regenerate it with `pnpm roadmap:status` on this branch. The script reads cluster commit messages, which the `-m 1` slice cherry-picks folded away. A run marks about 550 done findings as OPEN.
- **Review fixes:** each landed slice was reviewed independently. Its must-fix and should-fix findings were fixed in the next slice as `fix(integration): … (review S<NN>)` commits.

How the converged line resolves the key decisions:

| Decision                     | State on the integration branch                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Schema (CCS-002/003/009)     | Upstream migrations v1–v18 are unchanged. Fork migrations are v19–v29, in landing order. The first fork migration (v19) is `breaks_sync`, so fork snapshots use the next DB compat path. PR #1's own v18 byte-offset cursor is dropped in favour of upstream's. The `schema_migrations` ledger is authoritative by name. Fixture tests cover an upstream v3.20.3 DB (user_version 18) and an old-fork DB (PR #1 numbering, user_version 27): `upstream_v3_20_3_database_migrates_to_fork_head` and `old_fork_database_is_repaired_by_name` in `src-tauri/src/database/tests.rs` |
| Codex auth (CCS-007)         | Upstream's Codex 0.149 config-only writes. The "preserve official auth" default stays off (CFG-38 reverted)                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| Pi app (CCS-021)             | Included in PR #1's per-app registries, adapters, forms and ingest                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| Restore keeps usage history  | A visible toggle in the restore dialog, on by default                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| Proxy access guard (CCS-015) | Container host aliases are accepted from local peers                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| Flatpak atomic writes        | Falls back to in-place write+fsync when the target directory is not writable                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |

**Gate on the merged tree (S37):**

- `pnpm typecheck`, `pnpm format:check`, `cargo fmt --check` and `cargo clippy --all-targets -D warnings` are clean.
- `pnpm vitest run` and `cargo test` pass. Counts are in the S37 slice report.
- The four locales are in key parity.

**Still open after the integration** (these are the slice reports' carry-forwards):

- **Typed IPC:**
  - Several PR #1 commands are still plain `#[tauri::command]`: routing, flight recorder, session paging, external import, MCP test, pricing metadata and FX rates.
  - Add `#[specta::specta]` to each, then run `pnpm gen:bindings`.
- **Tests and CI:**
  - Confirm in CI: `pnpm test:e2e` (e2e/ipc-mock.ts may lack upstream's Pi, xAI and Codex multi-account commands), the tauri-driver smoke, and `cargo deny check`.
  - deny.toml lists unused licenses.
  - The ci.yml audit steps need `if: ${{ !cancelled() }}`.
  - Seven frontend suites still mock react-i18next (TEST-13).
- **Architecture ratchet:**
  - Upstream's Codex OAuth and xAI quota helpers still live in `commands/`.
  - `proxy/pipeline/auth.rs` reads `CodexOAuthState` from `commands/`.
- **Frontend:**
  - There is no UI yet for pricing currency, modalities or FX rates.
  - The OpenClaw skills toggle is hidden.
  - The live-write preview has no Pi planner.
- **Next schema change:** register it as fork migration v32 (v30 and v31 are taken), by name, with a probe and an `undo_migration` entry.
