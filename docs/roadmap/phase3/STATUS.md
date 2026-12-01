# Phase 3 status

All 90 tickets are implemented in this branch. 73 have every acceptance box ticked. The other 17 are done as far as the repository allows: what is left is a CI run that has not happened yet, a store or signing account, a human reviewer, or a tool that was not available in the build environment. [OWNER-CHECKLIST.md](OWNER-CHECKLIST.md) lists those steps in order.

The full gate (Rust fmt, clippy on Linux and the Windows target, `cargo test`; frontend typecheck, lint, size, format, i18n, unit tests and coverage) passes on the merged branch.

## Waves

| Wave | Tickets |
|---|---|
| 1 | MCP & ecosystem (EX-01, 02, 03, 04, 07, 08, 09); agent workflows (AG-02, 03, 04, 05, 08, 09, 13, 14, CA-13); proxy & routing (CA-14..17, RT-03..08, QA-06) |
| 2 | Projects & sessions (AG-01, 06, 07, 10, 11, 12); budgets & latency (OB-01..06); telemetry & alerts (OB-07..11); takeover for more apps (RT-01, RT-02, CA-18) |
| 3 | Sync & teams (CL-01..06, CA-12, QA-02); plugins & JetBrains (CA-19..23); local API v2 & VS Code (EX-05, EX-06, QA-05); headless proxy & web (MO-01..07); accessibility & performance (AX-01..05, QA-07) |
| 4 | Release & owner steps (CA-01..08); typed IPC & coded errors (CA-09, QA-04); coverage, fuzzing, visual and desktop tests (QA-01, QA-03, CA-10, CA-11) |

## Open acceptance boxes

| Ticket | What is missing | Why |
|---|---|---|
| CA-01, CA-04 | A signed beta release verified by `scripts/verify-release.mjs` | Certificates, GPG key and secrets (owner) |
| CA-02 | A real vendor preset published through the catalog workflow | Owner runs the workflow |
| CA-03 | First green runs of the dormant jobs, then branch protection | Needs GitHub Actions; ledger in `docs/dev/ci-first-runs.md` |
| CA-05 | Marketplace and Open VSX listings | Publisher accounts and tokens |
| CA-06 | Flathub, AUR, Homebrew and winget submissions | Accounts; Flathub needs a decision on `--filesystem=home` and the runtime |
| CA-07 | Native-speaker review of de, fr, es, ko, pt-BR | Reviewers; packets via `scripts/i18n-review.mjs` |
| CA-08 | VoiceOver and NVDA pass | Testers; script in `docs/dev/screen-reader/` |
| CA-10 | Green `visual` job | First CI run (baselines were rendered in this container; fonts may differ) |
| CA-11 | Green Desktop E2E with the 8 specs | First CI run; spec 05 was not re-run after the tray fix |
| QA-01 | Rust coverage gate with a real floor | First main run; then set `RUST_LINE_FLOOR` in `scripts/check-rust-coverage.mjs` to that value minus 1 |
| QA-03 | Nightly cargo-fuzz run of the 9 targets | The sanitizer build did not fit this environment; 1M mutated inputs per target ran locally without a crash |
| CA-23 | Green `jetbrains.yml` run | JetBrains' servers were blocked here; the plugin module was never compiled. Bump `verifierIdeVersions` to the two latest IDEs |
| MO-02 | `docker run` of the proxy image | No Docker in this environment; `proxy-image` CI job untested |
| AX-02 | 150 % zoom spec in Desktop E2E | Needs tauri-driver in CI |
| CL-05 | Bundle signature checked with the `minisign` CLI | `minisign` could not be installed here; the test runs when it is present |
| AG-01 | Pin precedence checked against each CLI's docs | The docs sites were blocked here; the precedence section is written but unchecked |

## Schema and ADRs

* Schema versions 25–35. 25, 32 and 33 are reserved no-op steps that keep the numbering sequential; see `docs/dev/database.md`.
* ADRs 0014–0028.

## Behaviour changes to note in the release notes

* `/health` on the proxy no longer needs a token; `/status` and `/metrics` need a client key with the `read` scope (MO-05).
* `cc-switch-cli --json` prints errors on stderr as `{"error":{code,message,exit}}` (MO-07).
* Webhook settings return a masked URL (`urlPreview`, `hasUrl`); `test_usage_webhook` returns the HTTP status (OB-10).
* The legacy snapshot sync mode is gone; sync always merges (CA-12).
* Error messages from commands are coded and translated in the UI; the CLI and local API show English (QA-04).
* The local API's `budgets.list` result carries `lockedByTeam`; `budgets.save` is new (CL-02 / EX-05).

## Follow-ups (not in any ticket)

* 30-day usage dashboard aggregates take 0.56–1.56 s on 1M rows; they need pre-aggregated recent days (`docs/dev/performance.md`).
* `#[error]` display strings in `error.rs` and error sites under `services/` are still Chinese-first (QA-04 covered `commands/`).
* User-manual pages added in phase 3 are English-only in several places (hooks, project pins, budgets, passthrough, JetBrains, CLI notarization line).
* Aider has no MCP support, so it is the one built-in declarative app without MCP sync (EX-08).
* The hooks library and Codex profiles live in the device-local overlay file and are not synced (ADR-0015, ADR-0021).
* Library items disabled on another device are not removed from this device's folders after a sync (AG-06/07).
* Passthrough routes (RT-01) skip the response cache, routing rules and sticky sessions; a hanging provider does not trigger its fallback.
* 27 known contrast violations in the Ladle stories are listed in `tests/visual/known-violations.json` (the list can only shrink).
