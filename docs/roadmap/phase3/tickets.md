# Phase-3 tickets

90 tickets. Columns in [tickets.csv](tickets.csv). Status of the previous roadmap: [../next/STATUS.md](../next/STATUS.md).

Prefixes: **CA** carry-over & gaps from phase 2 (STATUS notes, ADR known limits) · **AG** agent, CLI & session workflows · **RT** routing & proxy · **OB** observability & cost · **CL** collaboration & sync · **EX** extensions & ecosystem (MCP, plugins, editors, local API) · **MO** remote & web companion · **AX** accessibility & UX · **QA** quality & developer experience. IDs do not overlap with the first roadmap or with phase 2 (NX, PX, CO, TS, SR, PL, UX, DX).

## Index

| ID              | Title                                                                                | Type     | Pri | Size | Milestone |
| --------------- | ------------------------------------------------------------------------------------ | -------- | --- | ---- | --------- |
| [CA-01](#ca-01) | Activate Windows/Linux signing and verify a signed release (NX-02 follow-up)         | chore    | P1  | S    | M0        |
| [CA-02](#ca-02) | Publish a preset through the remote catalog (NX-03 follow-up)                        | chore    | P2  | S    | M0        |
| [CA-03](#ca-03) | First green runs for the dormant CI jobs, then make them required                    | test     | P1  | M    | M0        |
| [CA-04](#ca-04) | Sign and notarize the standalone CLI binaries (PL-01 follow-up)                      | chore    | P2  | S    | M0        |
| [CA-05](#ca-05) | Publish the VS Code extension to the Marketplace and Open VSX (PL-03 follow-up)      | chore    | P3  | S    | M0        |
| [CA-06](#ca-06) | Submit packages to Flathub, AUR, Homebrew and winget (PL-08 follow-up)               | chore    | P3  | S    | M0        |
| [CA-07](#ca-07) | Native-speaker review for de, fr, es, ko and pt-BR (NX-12 / UX-14 follow-up)         | docs     | P3  | S    | M0        |
| [CA-08](#ca-08) | Manual screen-reader pass with VoiceOver and NVDA (UX-03 follow-up)                  | test     | P2  | S    | M0        |
| [CA-09](#ca-09) | Type the remaining 129 `cmd_untyped` commands (NX-05 follow-up)                      | refactor | P2  | M    | M0        |
| [CA-10](#ca-10) | Visual snapshots and real-engine contrast checks for Ladle stories (DX-03 follow-up) | test     | P3  | M    | M0        |
| [CA-11](#ca-11) | Grow the desktop end-to-end suite beyond the three smoke specs (DX-04 follow-up)     | test     | P2  | M    | M0        |
| [CA-12](#ca-12) | Remove the legacy snapshot sync mode (TS-01 follow-up)                               | refactor | P3  | S    | M0        |
| [QA-01](#qa-01) | Rust coverage report and gate                                                        | test     | P2  | S    | M0        |
| [QA-02](#qa-02) | Property tests for sync merge and team-bundle diff                                   | test     | P2  | M    | M0        |
| [QA-03](#qa-03) | Fuzz the local API, plugin and bundle parsers and inbound JSON                       | security | P2  | S    | M0        |
| [QA-04](#qa-04) | Structured, localized errors for the remaining `MESSAGE` call sites                  | fix      | P2  | L    | M0        |
| [QA-05](#qa-05) | Reference docs for the local API and the CLI                                         | docs     | P3  | S    | M0        |
| [AG-01](#ag-01) | Pin a provider per project without switching the global config                       | feature  | P1  | L    | M1        |
| [AG-02](#ag-02) | `cc-switch-cli run`: start a CLI once with a chosen provider                         | feature  | P1  | M    | M1        |
| [AG-03](#ag-03) | Open a terminal with any provider for Codex, Gemini CLI and Grok Build               | feature  | P2  | M    | M1        |
| [AG-04](#ag-04) | Manage Codex `[profiles.*]` from providers                                           | feature  | P2  | M    | M1        |
| [AG-05](#ag-05) | Claude Code hooks manager                                                            | feature  | P1  | M    | M1        |
| [AG-06](#ag-06) | Subagent library for Claude Code and OpenCode                                        | feature  | P2  | M    | M1        |
| [AG-07](#ag-07) | Custom slash-command library (Claude Code commands, Codex prompts, Gemini commands)  | feature  | P2  | M    | M1        |
| [AG-08](#ag-08) | Permission and sandbox presets for Claude Code and Codex                             | feature  | P2  | M    | M1        |
| [AG-09](#ag-09) | Resume a session with a chosen provider                                              | feature  | P2  | S    | M1        |
| [AG-10](#ag-10) | Show tool calls and file edits in the session view                                   | feature  | P2  | L    | M1        |
| [AG-11](#ag-11) | Session bookmarks, notes and tags                                                    | feature  | P3  | S    | M1        |
| [AG-12](#ag-12) | Session cleanup by age and size                                                      | feature  | P3  | S    | M1        |
| [AG-13](#ag-13) | Compose several prompt snippets per app                                              | feature  | P1  | M    | M1        |
| [AG-14](#ag-14) | One prompt for several apps                                                          | feature  | P3  | S    | M1        |
| [CA-13](#ca-13) | Prompt variables (PL-14 follow-up)                                                   | feature  | P2  | M    | M1        |
| [RT-01](#rt-01) | Proxy takeover for OpenCode, OpenClaw and Hermes (FEAT-12 spike, step 1)             | feature  | P1  | XL   | M2        |
| [RT-02](#rt-02) | Per-provider fallback for additive apps (FEAT-12 spike, step 2)                      | feature  | P3  | M    | M2        |
| [RT-03](#rt-03) | Serve `/v1/messages/count_tokens`                                                    | feature  | P2  | S    | M2        |
| [RT-04](#rt-04) | Context-window aware routing and overflow fallback                                   | feature  | P2  | M    | M2        |
| [RT-05](#rt-05) | Project and session conditions in routing rules                                      | feature  | P2  | S    | M2        |
| [RT-06](#rt-06) | Routing simulator                                                                    | feature  | P3  | S    | M2        |
| [RT-07](#rt-07) | Per-provider outbound proxy and custom CA                                            | feature  | P2  | M    | M2        |
| [RT-08](#rt-08) | Secret scanning of outbound prompts                                                  | security | P2  | M    | M2        |
| [CA-14](#ca-14) | Stream Codex request bodies (NX-01 known limit)                                      | perf     | P1  | M    | M2        |
| [CA-15](#ca-15) | Frame-wise parsing for large bodies made of many short strings (ADR-0013 limit)      | perf     | P3  | M    | M2        |
| [CA-16](#ca-16) | Follow 307/308 redirects for streamed request bodies (ADR-0013 limit)                | fix      | P3  | S    | M2        |
| [CA-17](#ca-17) | Converter-fed usage for the Responses and Gemini converters                          | perf     | P3  | M    | M2        |
| [CA-18](#ca-18) | Proxy takeover for declarative apps (ADR-0010 limit)                                 | feature  | P3  | L    | M2        |
| [QA-06](#qa-06) | Proxy soak and concurrency test                                                      | test     | P2  | M    | M2        |
| [OB-01](#ob-01) | Session and project budgets                                                          | feature  | P1  | M    | M3        |
| [OB-02](#ob-02) | Rolling-window budgets (5-hour and weekly)                                           | feature  | P2  | S    | M3        |
| [OB-03](#ob-03) | Claude Code status line: provider, session cost and budget                           | feature  | P1  | S    | M3        |
| [OB-04](#ob-04) | Latency percentiles and time-to-first-token per provider and model                   | feature  | P2  | S    | M3        |
| [OB-05](#ob-05) | Prompt-cache savings report                                                          | feature  | P2  | S    | M3        |
| [OB-06](#ob-06) | Visible unpriced usage                                                               | fix      | P2  | S    | M3        |
| [OB-07](#ob-07) | Provider uptime history                                                              | feature  | P3  | M    | M3        |
| [OB-08](#ob-08) | OpenTelemetry export of proxy traces                                                 | feature  | P3  | M    | M3        |
| [OB-09](#ob-09) | Grafana dashboard for `/metrics`                                                     | feature  | P3  | S    | M3        |
| [OB-10](#ob-10) | Webhook presets for Slack, Discord, Telegram and ntfy                                | feature  | P3  | S    | M3        |
| [OB-11](#ob-11) | MCP context cost: tokens each enabled server adds                                    | feature  | P2  | S    | M3        |
| [EX-01](#ex-01) | Keep MCP server secrets in the keychain                                              | security | P1  | M    | M4        |
| [EX-02](#ex-02) | Project-scoped MCP servers (`.mcp.json`)                                             | feature  | P2  | M    | M4        |
| [EX-03](#ex-03) | MCP sync for Claude Desktop and OpenClaw                                             | feature  | P2  | M    | M4        |
| [EX-04](#ex-04) | MCP health checks for OAuth-protected remote servers                                 | feature  | P3  | M    | M4        |
| [EX-05](#ex-05) | Local API v2: MCP, prompts, proxy control and event subscription                     | feature  | P1  | M    | M4        |
| [EX-06](#ex-06) | VS Code extension: usage status bar, project pin and MCP toggles                     | feature  | P2  | M    | M4        |
| [EX-07](#ex-07) | TOML and YAML in the declarative engine                                              | feature  | P2  | M    | M4        |
| [EX-08](#ex-08) | More CLIs through declarative specs                                                  | feature  | P3  | M    | M4        |
| [EX-09](#ex-09) | Project-scoped skills and a skill editor                                             | feature  | P3  | M    | M4        |
| [CA-19](#ca-19) | Signed, catalog-distributed plugins (ADR-0010 follow-up)                             | security | P2  | M    | M4        |
| [CA-20](#ca-20) | Usage-script templates as a plugin kind (ADR-0010 follow-up)                         | feature  | P3  | S    | M4        |
| [CA-21](#ca-21) | Declarative apps: skills and prompts (ADR-0010 limit)                                | feature  | P3  | M    | M4        |
| [CA-22](#ca-22) | Declarative apps: sessions (ADR-0010 limit)                                          | feature  | P3  | M    | M4        |
| [CA-23](#ca-23) | JetBrains plugin (PL-03 follow-up)                                                   | feature  | P3  | L    | M4        |
| [CL-01](#cl-01) | Sync routing rules, provider hooks and prompt versions                               | feature  | P1  | M    | M4        |
| [CL-02](#cl-02) | Team policies in bundles                                                             | feature  | P2  | L    | M4        |
| [CL-03](#cl-03) | Background update check for team bundles                                             | feature  | P2  | S    | M4        |
| [CL-04](#cl-04) | Team join link                                                                       | feature  | P3  | S    | M4        |
| [CL-05](#cl-05) | Sign team bundles inside the app                                                     | feature  | P3  | M    | M4        |
| [CL-06](#cl-06) | Folder sync transport (iCloud Drive, Dropbox, OneDrive, network share)               | feature  | P2  | M    | M4        |
| [MO-01](#mo-01) | Headless proxy service (`cc-switch-cli proxy serve`)                                 | feature  | P1  | L    | M5        |
| [MO-02](#mo-02) | Container image and service units for the headless proxy                             | chore    | P3  | S    | M5        |
| [MO-03](#mo-03) | Read-only web dashboard served by the proxy                                          | feature  | P2  | L    | M5        |
| [MO-04](#mo-04) | Remote actions from the web dashboard                                                | feature  | P3  | M    | M5        |
| [MO-05](#mo-05) | Named client keys for LAN access                                                     | security | P1  | M    | M5        |
| [MO-06](#mo-06) | Pair a phone with a QR code                                                          | feature  | P3  | S    | M5        |
| [MO-07](#mo-07) | Remote CLI over SSH                                                                  | feature  | P3  | M    | M5        |
| [AX-01](#ax-01) | Respect "reduce motion"                                                              | fix      | P2  | S    | M5        |
| [AX-02](#ax-02) | Interface zoom and text size                                                         | feature  | P3  | S    | M5        |
| [AX-03](#ax-03) | Global hotkey for the command palette                                                | feature  | P3  | S    | M5        |
| [AX-04](#ax-04) | Virtualize long lists                                                                | perf     | P2  | M    | M5        |
| [AX-05](#ax-05) | Home overview                                                                        | feature  | P2  | M    | M5        |
| [QA-07](#qa-07) | Start-up and usage-query performance budgets                                         | perf     | P2  | M    | M5        |

## M0 · Carry-over, release & quality

### CA-01

**Activate Windows/Linux signing and verify a signed release (NX-02 follow-up)**  
`chore` · **P1** · release · Size **S** · **M0**

**Evidence**

- `.github/workflows/release.yml` reads `WINDOWS_CERTIFICATE` / `WINDOWS_CERTIFICATE_PASSWORD` and `LINUX_GPG_PRIVATE_KEY`; the steps skip without them. Phase-2 STATUS: NX-02 _activation pending owner_.

**Proposal**

- Owner provides the certificate (OV/EV or Azure Trusted Signing) and a release GPG key, adds the secrets and cuts a `-beta` tag.
- Record the key fingerprint in SECURITY.md and the user manual's install page.

**Acceptance criteria**

- [ ] The beta release log shows `signtool verify /pa` passing for the MSI and exe.
- [ ] `gpg --verify` passes for the Linux artifacts with `cc-switch-release-key.asc`.

_Code-side done (signature check before publish (`scripts/verify-release.mjs`), `REQUIRE_SIGNING` ratchet, fingerprint pinning; ADR-0026). Remaining owner steps: [OWNER-CHECKLIST.md](OWNER-CHECKLIST.md)._

**Depends on:** owner (certificates, secrets)

---

### CA-02

**Publish a preset through the remote catalog (NX-03 follow-up)**  
`chore` · **P2** · presets · Size **S** · **M0**

**Evidence**

- `services/catalog.rs` downloads `catalog.json` + `.sig` from the latest release and verifies it with `catalog::verify`; phase-2 STATUS: NX-03 _activation pending owner_.

**Proposal**

- Run `catalog.yml` for one real vendor preset, sign it with the updater key and attach it to a release.

**Acceptance criteria**

- [ ] A fresh install shows the new preset after the daily refresh without an app update.
- [ ] A tampered `catalog.json` falls back to the bundled copy (manual check recorded in STATUS).

_Code-side done (`scripts/catalog-check.mjs` (pre-upload check, tamper/restore), `catalog.yml` dry run, preset-name test; ADR-0026). Remaining owner steps: [OWNER-CHECKLIST.md](OWNER-CHECKLIST.md)._

**Depends on:** owner (release, signing key)

---

### CA-03

**First green runs for the dormant CI jobs, then make them required**  
`test` · **P1** · ci · Size **M** · **M0**

**Evidence**

- `ci.yml` job `keychain-linux` is not in `backend.needs` (`[rust-lint, rust-test, rust-cross]`); the ARM64 legs of `rust-cross`, `e2e-desktop.yml` and the nightly `fuzz.yml` are marked _needs first CI run_ in phase-2 STATUS.

**Proposal**

- Trigger each job with `workflow_dispatch`, fix what fails, then add `keychain-linux` and `e2e-desktop` to the required checks.
- Fuzz crashes open an issue with the minimized input attached.

**Acceptance criteria**

- [ ] One green run of each job is linked from STATUS.
- [ ] `backend.needs` includes `keychain-linux`; branch protection lists `Desktop E2E`.

_Code-side done (`backend.needs` includes `keychain-linux`, `Desktop E2E` requirable, fuzz crash issues, `scripts/ci-first-runs.mjs` + ledger; ADR-0026). Remaining owner steps: [OWNER-CHECKLIST.md](OWNER-CHECKLIST.md)._

**Depends on:** owner (branch protection)

---

### CA-04

**Sign and notarize the standalone CLI binaries (PL-01 follow-up)**  
`chore` · **P2** · release · Size **S** · **M0**

**Evidence**

- `release.yml` step _Build companion CLI (cc-switch-cli)_ builds the macOS universal binary with `lipo` and copies the Windows/Linux binaries; that step has no `codesign`, `notarytool`, `signtool` or `gpg` call.

**Proposal**

- macOS: `codesign --options runtime` with the app's Developer ID, notarize as a zip. Windows: reuse the Authenticode step. Linux: detached GPG signature.

**Acceptance criteria**

- [ ] `spctl --assess --type install` accepts the downloaded macOS CLI.
- [ ] Every CLI asset has a signature that verifies in the release log.

_Code-side done (CLI signing/notarization steps in `release.yml`, verified by `scripts/verify-release.mjs`; ADR-0026). Remaining owner steps: [OWNER-CHECKLIST.md](OWNER-CHECKLIST.md)._

**Depends on:** CA-01, owner (Apple credentials)

---

### CA-05

**Publish the VS Code extension to the Marketplace and Open VSX (PL-03 follow-up)**  
`chore` · **P3** · integrations · Size **S** · **M0**

**Evidence**

- `integrations/vscode/package.json` declares publisher `cc-switch`, version `0.1.0`; 0 workflows in `.github/workflows/` mention `vsce` or `ovsx`.

**Proposal**

- Release job that packages the `.vsix`, attaches it to the GitHub release and publishes with `VSCE_PAT` / `OVSX_PAT` when present.

**Acceptance criteria**

- [ ] The extension installs from both registries; the `.vsix` is attached to the release.

_Code-side done (`vscode-extension` release job, `scripts/vscode-release.mjs`, extension icon; ADR-0026). Remaining owner steps: [OWNER-CHECKLIST.md](OWNER-CHECKLIST.md)._

**Depends on:** owner (publisher accounts, tokens)

---

### CA-06

**Submit packages to Flathub, AUR, Homebrew and winget (PL-08 follow-up)**  
`chore` · **P3** · packaging · Size **S** · **M0**

**Evidence**

- `packaging/` holds `README.md` and `templates/`; phase-2 STATUS: manifests are generated, _submission pending owner_.

**Proposal**

- Owner (or a named maintainer) submits once; a release job opens the version-bump PRs afterwards.

**Acceptance criteria**

- [ ] `brew install --cask`, `winget install`, `yay -S` and `flatpak install` install the current release.

_Code-side done (`package-submit` release job, `scripts/submit-packages.mjs` (dry run, `flathub-check`), Flathub screenshots/OARS; ADR-0026). Remaining owner steps: [OWNER-CHECKLIST.md](OWNER-CHECKLIST.md)._

**Depends on:** owner (maintainer accounts)

---

### CA-07

**Native-speaker review for de, fr, es, ko and pt-BR (NX-12 / UX-14 follow-up)**  
`docs` · **P3** · i18n · Size **S** · **M0**

**Evidence**

- `src/i18n/locales/` has 9 locales; phase-2 STATUS lists NX-12 as _pending owner_ and UX-14 as _review pending_.

**Proposal**

- Recruit one reviewer per locale; reviewed keys are tracked in a `reviewed` list per locale so later changes show up as unreviewed.

**Acceptance criteria**

- [ ] Each locale has a recorded review date and reviewer handle in `docs/dev/` (or the locale README).

_Code-side done (`scripts/i18n-review.mjs` packets, apply and per-locale records, `docs/dev/i18n-review.md`; ADR-0026). Remaining owner steps: [OWNER-CHECKLIST.md](OWNER-CHECKLIST.md)._

**Depends on:** owner (reviewers)

---

### CA-08

**Manual screen-reader pass with VoiceOver and NVDA (UX-03 follow-up)**  
`test` · **P2** · a11y · Size **S** · **M0**

**Evidence**

- The _Results_ table in `docs/dev/accessibility.md` has two `_pending_` rows ("Manual pass not yet recorded").

**Proposal**

- Run the manual checklist on macOS and Windows, file one issue per finding, fix the serious ones in this milestone.

**Acceptance criteria**

- [ ] Both rows record date, version and result; no open finding rated serious.

_Code-side done (`docs/dev/screen-reader/script.json`, `scripts/a11y-manual.mjs` checklist/template/record; ADR-0026). Remaining owner steps: [OWNER-CHECKLIST.md](OWNER-CHECKLIST.md)._

**Depends on:** owner (a human tester on each OS)

---

### CA-09

**Type the remaining 129 `cmd_untyped` commands (NX-05 follow-up)**  
`refactor` · **P2** · ipc · Size **M** · **M0**

**Evidence**

- `src-tauri/src/ipc_bindings/generate/object_commands.rs` has 129 `cmd_untyped("…")` entries (e.g. `list_activity`, `auth_get_status`); their wrappers are generic `<R = unknown>` and callers pass hand-written types from `src/types`.

**Proposal**

- Derive `ts_rs::TS` on the DTOs (MCP servers, skills, prompts, usage stats first) and switch the entries to `cmd(…)`; delete the duplicated UI types.

**Acceptance criteria**

- [x] ≤ 10 `cmd_untyped` entries remain, each with a comment saying why.
- [x] `pnpm typecheck` passes with the duplicated types removed.

**Depends on:** —

---

### CA-10

**Visual snapshots and real-engine contrast checks for Ladle stories (DX-03 follow-up)**  
`test` · **P3** · ui · Size **M** · **M0**

**Evidence**

- `ladle/stories/` has 6 story files; phase-2 STATUS: _visual snapshot tests are not done_. `docs/dev/accessibility.md`: `color-contrast` is disabled in jsdom, so contrast is manual only.

**Proposal**

- Playwright against `ladle build`: one screenshot per story in light/dark, plus axe with `color-contrast` enabled.

**Acceptance criteria**

- [ ] A CI job fails on a pixel diff above threshold or a contrast violation; baselines live in the repo.

**Depends on:** —

---

### CA-11

**Grow the desktop end-to-end suite beyond the three smoke specs (DX-04 follow-up)**  
`test` · **P2** · e2e · Size **M** · **M0**

**Evidence**

- `tests/e2e-desktop/specs/` has `01-app-starts`, `02-switch-provider`, `03-open-settings` only.

**Proposal**

- Add specs for proxy start/stop with a fake upstream, MCP add + sync, session search, and import/export, each with an isolated `HOME`.

**Acceptance criteria**

- [ ] ≥ 8 specs pass in `e2e-desktop.yml`; a flaky spec is quarantined, not retried silently. *All 8 specs pass in a local tauri-driver run under xvfb (spec 05 after waiting for toasts to close); the first `e2e-desktop.yml` run is still to come.*

**Depends on:** CA-03

---

### CA-12

**Remove the legacy snapshot sync mode (TS-01 follow-up)**  
`refactor` · **P3** · sync · Size **S** · **M0**

**Evidence**

- `services/sync_local.rs` still has `enum SyncMode`; `sync_poll.rs` branches to `snapshot_pull` for `SyncMode::Snapshot`; `SyncMergePanel.tsx` offers the toggle. architecture.md: kept "for one release".

**Proposal**

- Migrate `syncMode = "snapshot"` preferences to `merge` on start-up, remove the branch and the toggle.

**Acceptance criteria**

- [x] A test upgrades a snapshot-mode config and the next sync runs the merge path.
- [x] 0 matches for `SyncMode::Snapshot` outside the migration.

**Depends on:** one release after TS-01 shipped

---

### QA-01

**Rust coverage report and gate**  
`test` · **P2** · ci · Size **S** · **M0**

**Evidence**

- Frontend coverage has thresholds in `vitest.config.*` (lines 70) and a baseline check; `ci.yml` has 0 matches for `llvm-cov` or `tarpaulin`.

**Proposal**

- `cargo llvm-cov` on the Linux test leg, upload lcov, and fail a PR that drops more than 0.5 points below main (same rule as `scripts/check-coverage-baseline.mjs`).

**Acceptance criteria**

- [ ] The PR summary shows Rust line coverage; a test PR that deletes tests fails the gate.

**Depends on:** —

---

### QA-02

**Property tests for sync merge and team-bundle diff**  
`test` · **P2** · sync · Size **M** · **M0**

**Evidence**

- `services/sync_merge.rs` and `team_bundle::diff` decide what is overwritten; `src-tauri/Cargo.toml` has no `proptest` or `quickcheck` dependency.

**Proposal**

- `proptest` generators for record sets and edit sequences on two devices; check convergence, no lost one-sided edits, and idempotent re-sync.

**Acceptance criteria**

- [x] 1,000 cases per property run in `cargo test` in < 30 s; shrunk failures are saved as regression fixtures.

**Depends on:** —

---

### QA-03

**Fuzz the local API, plugin and bundle parsers and inbound JSON**  
`security` · **P2** · security · Size **S** · **M0**

**Evidence**

- `src-tauri/fuzz/fuzz_targets/` has `config_merge`, `deeplink` and `sse`. The JSON-RPC reader in `local_api/`, `declarative_apps::plugins`, `team_bundle::parse_bundle` and `proxy/inbound_json.rs` (hand-written frame scanner, ADR-0013) take untrusted input and have no target.

**Proposal**

- Add four targets; seed corpora from the unit-test fixtures; add them to the `fuzz.yml` matrix.

**Acceptance criteria**

- [ ] Each target runs 10 min nightly without a crash; `inbound_json` output is checked against `serde_json::from_slice`.

**Depends on:** CA-03

---

### QA-04

**Structured, localized errors for the remaining `MESSAGE` call sites**  
`fix` · **P2** · errors · Size **L** · **M0**

**Evidence**

- `AppError::from(String)` yields `AppError::Message` with code `MESSAGE` (`error.rs`); ~376 lines in `commands/` and `services/` build errors via `AppError::from(format!…)` / `map_err(|e| format!…)`. 73 `format!` strings in `commands/` contain Chinese text, e.g. `open_provider_terminal`: "提供商 {providerId} 不存在".

**Proposal**

- Replace user-facing ones with coded variants (`NOT_FOUND`, `IO`, …) plus params, render them with `t()`; keep `Message` for internal errors only.
- Add a clippy-style test that fails on new Chinese literals in `AppError` constructors.

**Acceptance criteria**

- [x] 0 Chinese string literals in `AppError` constructors under `commands/`.
- [x] `docs/dev/error-codes.md` lists every new code; each has a key in all locales.

**Depends on:** —

---

### QA-05

**Reference docs for the local API and the CLI**  
`docs` · **P3** · docs · Size **S** · **M0**

**Evidence**

- `local_api::methods::dispatch` serves 8 methods (`app.info`, `apps.list`, `providers.list`, `providers.switch`, `profiles.list`, `profiles.activate`, `proxy.status`, `usage.today`); they are described only in architecture.md prose and `docs/user-manual/en/7-automation/`.

**Proposal**

- A generated method table (name, params, result, errors) from a single Rust description, plus a JSON Schema for third-party clients.

**Acceptance criteria**

- [x] A test fails when `dispatch` gains a method missing from the reference.

**Depends on:** —

---

## M1 · Agent & project workflows

### AG-01

**Pin a provider per project without switching the global config**  
`feature` · **P1** · projects · Size **L** · **M1**

**Evidence**

- The project hook (`services/profile_link.rs`, `POSIX_CORE`) finds `.cc-switch.toml` and opens `ccswitch://v1/import?resource=profile&action=activate…`; `docs/dev/specs/profile-auto-activation.md`: profile apply "turns proxy takeover off and rewrites live configs". Two terminals in two projects therefore fight over one global provider.

**Proposal**

- New `provider = "<name>"` (per app) in `.cc-switch.toml`. Pinning writes project-scoped config only: Claude Code `.claude/settings.local.json` (`env`), Gemini CLI `.gemini/settings.json`; Codex uses a generated profile (AG-04).
- With the proxy on, the pin becomes a routing rule on the project instead (RT-05), so the live config stays on the proxy.
- The project file stays secret-free; keys are written only into the git-ignored local file, with a warning if it is tracked.

**Acceptance criteria**

- [x] Two projects pinned to different providers run side by side; the global `~/.claude/settings.json` is byte-for-byte unchanged (test with captured writes).
- [x] Unpinning removes exactly the keys CC Switch added.
- [ ] The manual documents the precedence assumed per CLI, verified against each CLI's docs. *Claude Code and Gemini CLI checked against their docs (2026-12; the manual's Claude `env` and git-ignore wording corrected). Codex still open: its configuration docs (developers.openai.com) were unreachable from the build environment.*

**Depends on:** AG-04 (Codex), RT-05 (proxy mode)

---

### AG-02

**`cc-switch-cli run`: start a CLI once with a chosen provider**  
`feature` · **P1** · cli · Size **M** · **M1**

**Evidence**

- `cli/mod.rs` subcommands: `Status`, `List`, `Switch`, `ProfileList`, `ProfileActivate`, `ProxyStatus`, `UsageToday`, `Hook`, `Completions`; nothing launches a CLI without switching.
- The GUI already does this for Claude only: `commands/misc/terminal.rs::launch_terminal_with_env` writes a `0600` temp settings file and runs `claude --settings`.

**Proposal**

- `cc-switch-cli run [--app claude|codex|gemini|grokbuild] --provider <name> -- <args>` execs the CLI with the provider's env (Claude/Gemini) or a temp `CODEX_HOME` overlay (Codex); temp files are removed on exit.

**Acceptance criteria**

- [x] The global live config is unchanged after `run` (test).
- [x] Exit code and signals pass through; temp files are gone after normal exit and Ctrl-C.

**Depends on:** —

---

### AG-03

**Open a terminal with any provider for Codex, Gemini CLI and Grok Build**  
`feature` · **P2** · terminal · Size **M** · **M1**

**Evidence**

- `open_provider_terminal` (`commands/misc.rs`) accepts any app, but `build_provider_command_line` always runs `claude --settings …`; `extract_env_vars_from_config` only maps base URLs for Claude and Gemini.

**Proposal**

- Reuse the AG-02 launcher per app (command + env/overlay), and hide the action for apps that cannot run unswitched.

**Acceptance criteria**

- [x] For each of the four apps the generated command line is covered by a quoting test per OS.
- [x] Opening a Codex terminal no longer starts `claude`.

**Depends on:** AG-02

---

### AG-04

**Manage Codex `[profiles.*]` from providers**  
`feature` · **P2** · codex · Size **M** · **M1**

**Evidence**

- `[profiles.*]` tables appear only in `codex_config/tests.rs` (preserved on round trip); CC Switch never writes them, so `codex --profile <name>` cannot select a CC Switch provider.

**Proposal**

- Opt-in per provider: "expose as Codex profile" writes `[profiles.cc-<slug>]` plus its `model_providers` entry; keys stay in `auth.json`-compatible env vars.

**Acceptance criteria**

- [x] `codex --profile cc-<slug>` uses that provider while the default provider is unchanged (fixture test on the TOML).
- [x] Removing the provider removes its profile; user-written profiles are untouched.

**Depends on:** —

---

### AG-05

**Claude Code hooks manager**  
`feature` · **P1** · claude · Size **M** · **M1**

**Evidence**

- 0 matches for `PreToolUse` in `src-tauri/src` and `src/`; the only `"hooks"` UI is the proxy's `ProviderHooksPanel.tsx` (PX-10). Users edit the `hooks` block of `~/.claude/settings.json` by hand, and a provider switch must not drop it.

**Proposal**

- A Hooks view: list/add/edit hooks per event and matcher, enable/disable, test-run a command with a sample payload in `process_util::isolated`; library entries can be synced like MCP servers and shared in team bundles.

**Acceptance criteria**

- [x] Hooks survive provider switches and proxy takeover (round-trip test).
- [x] A disabled hook is removed from the live file and restored on enable.

**Depends on:** —

---

### AG-06

**Subagent library for Claude Code and OpenCode**  
`feature` · **P2** · agents · Size **M** · **M1**

**Evidence**

- 0 matches for `.claude/agents` in the codebase; the only agent UI is OpenClaw's `AgentsDefaultsPanel.tsx` (`openclawAgents` view).

**Proposal**

- Store agent definitions (front-matter + prompt) in the database, enable per app like skills, write them to `~/.claude/agents/` (and OpenCode's agent folder), with import of existing files and versions like prompts.

**Acceptance criteria**

- [x] Import → edit → disable → enable round-trips the file byte-for-byte when unchanged.
- [x] Agents appear in sync records, global search and team bundles.

**Depends on:** —

---

### AG-07

**Custom slash-command library (Claude Code commands, Codex prompts, Gemini commands)**  
`feature` · **P2** · commands · Size **M** · **M1**

**Evidence**

- 0 matches for `.claude/commands`, `codex/prompts` or `.gemini/commands` in `src-tauri/src`; `session_manager/providers/claude.rs` only recognises slash commands when reading transcripts.

**Proposal**

- One command library, rendered to each app's format (Markdown for Claude/Codex, TOML for Gemini CLI) and enabled per app; global or per project (AG-01).

**Acceptance criteria**

- [x] A command enabled for three apps produces three valid files (golden tests); disabling removes only CC Switch-owned files.

**Depends on:** —

---

### AG-08

**Permission and sandbox presets for Claude Code and Codex**  
`feature` · **P2** · agents · Size **M** · **M1**

**Evidence**

- No non-test code reads or writes Claude Code's `permissions` block, and 0 matches for Codex `approval_policy` / `sandbox_mode`.

**Proposal**

- Presets ("read-only review", "trusted repo", "CI") mapping to Claude `permissions.allow/deny/ask` and Codex `approval_policy` + `sandbox_mode`, applied globally or per project, with a diff preview (UX-07).

**Acceptance criteria**

- [x] Applying then removing a preset restores the previous file exactly.
- [x] The diff dialog shows the permission changes before writing.

**Depends on:** —

---

### AG-09

**Resume a session with a chosen provider**  
`feature` · **P2** · sessions · Size **S** · **M1**

**Evidence**

- `launch_session_terminal(command, cwd, custom_config)` runs `SessionMeta.resume_command` with whatever provider is globally active.

**Proposal**

- A provider picker on _Resume_; the launch goes through the AG-02 runner so the resumed session uses that provider without a global switch.

**Acceptance criteria**

- [x] Resuming with provider B leaves the live config on provider A (test with the runner stubbed).

**Depends on:** AG-02

---

### AG-10

**Show tool calls and file edits in the session view**  
`feature` · **P2** · sessions · Size **L** · **M1**

**Evidence**

- `SessionMessage` has only `role`, `content`, `ts`; `session_manager/providers/utils.rs::extract_text_from_item` turns a `tool_use` into `[Tool: <name>]`, so inputs (file paths, edits, commands) are dropped.

**Proposal**

- Add structured `parts` (text, tool call with input, tool result) for Claude Code and Codex; render edit/write calls as a unified diff and commands with their output; masking applies.

**Acceptance criteria**

- [x] A fixture session with `Edit`, `Write` and `Bash` calls renders diffs and commands (component test).
- [x] Export (UX-12) includes the tool calls; the 5 MB export budget still holds.

**Depends on:** —

---

### AG-11

**Session bookmarks, notes and tags**  
`feature` · **P3** · sessions · Size **S** · **M1**

**Evidence**

- `SessionMeta` has no pin/note/tag fields, and the session index tables (schema v18/v23) store only file-derived data.

**Proposal**

- A small `session_annotations` table (provider, session id, pinned, note, tags) joined into the list and search filters (`#tag`).

**Acceptance criteria**

- [x] Annotations survive a full re-index and session file moves with the same id.
- [x] Migration follows `docs/dev/database.md` (version bump, idempotent, test).

**Depends on:** —

---

### AG-12

**Session cleanup by age and size**  
`feature` · **P3** · sessions · Size **S** · **M1**

**Evidence**

- `session_manager::delete_sessions` deletes explicit requests only; there is no age, size or project filter, and no disk-usage summary.

**Proposal**

- _Clean up_ dialog: filter by app, age, size and project, show the total, move to the trash (FEAT-16) instead of deleting; skip pinned sessions (AG-11).

**Acceptance criteria**

- [x] Dry run lists exactly the files that would be removed; restore from trash brings them back.

**Depends on:** AG-11 (pins)

---

### AG-13

**Compose several prompt snippets per app**  
`feature` · **P1** · prompts · Size **M** · **M1**

**Evidence**

- `PromptService::enable_prompt` sets `enabled = false` on every other prompt of the app and overwrites the whole prompt file (`prompt_files::prompt_file_path`: CLAUDE.md / AGENTS.md / GEMINI.md) with one prompt's content.

**Proposal**

- Allow several enabled prompts with an order; write them between `<!-- cc-switch:begin id -->` markers so user text outside the markers survives.

**Acceptance criteria**

- [x] Hand-written text outside the markers is preserved across enable/disable (test).
- [x] Existing single-prompt users see no change after upgrade.

**Depends on:** —

---

### AG-14

**One prompt for several apps**  
`feature` · **P3** · prompts · Size **S** · **M1**

**Evidence**

- Prompts are keyed by `(app_type, id)` (`prompts` table, sync kind `prompt`); sharing one instruction set across Claude Code, Codex and Gemini CLI means three copies.

**Proposal**

- A prompt can target several apps (like universal providers); it renders into each app's file via the AG-13 markers.

**Acceptance criteria**

- [x] Editing a shared prompt updates every targeted file in one staged apply (`config::apply_staged`).

**Depends on:** AG-13

---

### CA-13

**Prompt variables (PL-14 follow-up)**  
`feature` · **P2** · prompts · Size **M** · **M1**

**Evidence**

- Phase-2 STATUS: PL-14 _prompt variables, tags and search from the proposal are not done_; 0 matches for `{{` in `prompt.rs` / `services/prompt.rs`.

**Proposal**

- `{{name}}` placeholders with defaults, filled per project (`.cc-switch.toml`) or globally, plus built-ins (`{{project_name}}`, `{{date}}`); rendering happens at write time, the library keeps the template.

**Acceptance criteria**

- [x] Unknown variables block the write with a coded error naming them.
- [x] Version history (v24) stores templates, not rendered text.

**Depends on:** AG-13

---

## M2 · Proxy & routing

### RT-01

**Proxy takeover for OpenCode, OpenClaw and Hermes (FEAT-12 spike, step 1)**  
`feature` · **P1** · proxy · Size **XL** · **M2**

**Evidence**

- `app_adapter.rs` sets `proxy_takeover: false` for OpenCode, OpenClaw and Hermes. `docs/dev/specs/proxy-additive-apps.md` recommends "go": `/<app>/<provider-id>/*` passthrough routes with usage tracking. `proxy/server.rs::build_router` has no `/opencode`, `/openclaw` or `/hermes` route.

**Proposal**

- Passthrough routes keyed by provider id, forwarding with the provider's own credentials and protocol; per-provider opt-in takeover that rewrites only that provider's `baseURL` / `baseUrl` / `base_url`; usage, budgets and the inspector apply. No failover yet.

**Acceptance criteria**

- [x] One e2e scenario per protocol (Anthropic, OpenAI chat, Google) in `proxy/e2e_tests.rs` logs usage with the right `app_type`.
- [x] Stopping the proxy restores each rewritten provider exactly.

**Depends on:** —

---

### RT-02

**Per-provider fallback for additive apps (FEAT-12 spike, step 2)**  
`feature` · **P3** · proxy · Size **M** · **M2**

**Evidence**

- The spike defers failover because "this provider's failover queue … does not exist for additive apps today"; `FailoverPolicy` is stored per app (`failover_policy.<app>`).

**Proposal**

- An optional fallback list per additive provider, using the existing breaker and `ProviderRouter`, only between providers of the same protocol.

**Acceptance criteria**

- [x] e2e: primary returns 503 ×N, the breaker opens and the fallback serves; usage rows name the serving provider.

**Depends on:** RT-01

---

### RT-03

**Serve `/v1/messages/count_tokens`**  
`feature` · **P2** · proxy · Size **S** · **M2**

**Evidence**

- 0 matches for `count_tokens` in `src-tauri/src`; `build_router` has no such route, so Claude Code's token-count calls through the proxy get a 404.

**Proposal**

- Forward to Anthropic-format upstreams; for bridged providers, answer with a local estimate (tokenizer heuristic) flagged `x-cc-switch-estimate: 1`. Never counted as usage.

**Acceptance criteria**

- [x] e2e: passthrough and estimated responses both match Anthropic's response shape; no `proxy_request_logs` row is written.

**Depends on:** —

---

### RT-04

**Context-window aware routing and overflow fallback**  
`feature` · **P2** · proxy · Size **M** · **M2**

**Evidence**

- `model_capabilities.rs` only knows image input (`ImageInputCapability`); 0 matches for `context_length_exceeded` or "prompt is too long" in `proxy/`, so an overflow error counts as a provider failure or reaches the client unchanged.

**Proposal**

- Per-model context limits (from models.dev pricing data or manual); skip providers whose model cannot fit the estimated prompt, and on an overflow error retry on the next provider with a larger window without tripping the breaker.

**Acceptance criteria**

- [x] e2e: an overflow 400 from provider A leads to provider B; A's breaker stays closed.
- [x] Routing decisions show the reason in the inspector.

**Depends on:** —

---

### RT-05

**Project and session conditions in routing rules**  
`feature` · **P2** · proxy · Size **S** · **M2**

**Evidence**

- `RoutingConditions` (`proxy/routing.rs`) matches `model_glob`, body size, `stream`, `has_tools` and `time_window` only, although every request already carries `project_id` and `client_cwd` (CO-04, UX-13).

**Proposal**

- Add `project` (id or path glob) and `session_id` conditions, evaluated from `RequestMeta`; AG-01 creates project rules automatically.

**Acceptance criteria**

- [x] Two requests that differ only in working directory route to different providers (e2e).

**Depends on:** —

---

### RT-06

**Routing simulator**  
`feature` · **P3** · proxy · Size **S** · **M2**

**Evidence**

- Routing rules, balancing, sticky sessions, breakers, budgets and concurrency all affect the chosen provider; there is no dry run (0 matches for `simulate` / `dry_run` in `routing.rs` and `commands/proxy_tools.rs`).

**Proposal**

- "Which provider would serve this?" form (model, size, stream, tools, project, time) or a logged request: shows the ordered candidate list and why each was skipped, without sending anything.

**Acceptance criteria**

- [x] Simulated order equals the order `RequestContext::new` produces in unit tests over the same state.

**Depends on:** RT-05

---

### RT-07

**Per-provider outbound proxy and custom CA**  
`feature` · **P2** · proxy · Size **M** · **M2**

**Evidence**

- `proxy/http_client.rs::init(proxy_url)` configures one global upstream proxy; `ProviderMeta` has no proxy or CA field, so a corporate gateway behind a TLS-inspecting proxy and a public provider cannot be mixed.

**Proposal**

- Optional `outboundProxy` (http/socks5, or "direct") and `caBundle` path per provider; one pooled client per distinct setting, applied by `prewarm.rs` too.

**Acceptance criteria**

- [x] e2e with two fake upstreams: one through a test CONNECT proxy, one direct.
- [x] Provider export and team bundles never include the CA file contents.

**Depends on:** —

---

### RT-08

**Secret scanning of outbound prompts**  
`security` · **P2** · proxy · Size **M** · **M2**

**Evidence**

- `proxy/redact.rs` ("Redaction helpers for proxy logs") is used only for logs and captures; request bodies go upstream unchanged. `session_manager/mask.rs` already has secret patterns (`sk-…`, `AKIA…`, bearer tokens).

**Proposal**

- Opt-in per app: scan outbound message text with the shared patterns; modes `warn` (activity event), `redact` (replace in place via `Cow::to_mut`) or `block` (protocol-shaped 400).

**Acceptance criteria**

- [x] e2e for each mode; with the feature off the bytes on the wire are unchanged (ADR-0013 test still green).
- [x] Scanning a 1 MB body adds < 5 ms (bench).

**Depends on:** —

---

### CA-14

**Stream Codex request bodies (NX-01 known limit)**  
`perf` · **P1** · proxy · Size **M** · **M2**

**Evidence**

- `proxy/handlers/codex.rs` reads the body with `.collect()…to_bytes()` in three handlers (around lines 21, 141 and 290); `docs/dev/performance.md` lists this as a known limit. Claude and Gemini handlers use `inbound_json`.

**Proposal**

- Use `inbound_json` when the body is not compressed; for `zstd`/`gzip` bodies, decompress as a stream into the frame parser.

**Acceptance criteria**

- [x] A 50 MB Codex `/responses` request peaks < 1.5× the body for 1 and 3 attempts (new e2e like `failover_attempts_do_not_copy_a_large_request_body`).

**Depends on:** —

---

### CA-15

**Frame-wise parsing for large bodies made of many short strings (ADR-0013 limit)**  
`perf` · **P3** · proxy · Size **M** · **M2**

**Evidence**

- `performance.md`: a large body with no string ≥ 64 KB "still parses through one contiguous buffer (~2× while parsing)".

**Proposal**

- Split the skeleton at top-level array elements (`messages[*]`) and parse them incrementally, so only one message is buffered twice.

**Acceptance criteria**

- [x] A 50 MB body of 10,000 short messages peaks < 1.5× (test_alloc); bytes on the wire unchanged.

**Depends on:** —

---

### CA-16

**Follow 307/308 redirects for streamed request bodies (ADR-0013 limit)**  
`fix` · **P3** · proxy · Size **S** · **M2**

**Evidence**

- ADR-0013: "a 307/308 redirect is not followed for requests over 256 KB (the redirect response is returned as an upstream error)".

**Proposal**

- On 307/308, re-run the chunked serializer against the new location (same as the stale-connection path), at most once, same-origin or HTTPS only.

**Acceptance criteria**

- [x] e2e: a 1 MB request to an upstream that answers 307 succeeds at the target.

**Depends on:** —

---

### CA-17

**Converter-fed usage for the Responses and Gemini converters**  
`perf` · **P3** · proxy · Size **M** · **M2**

**Evidence**

- `performance.md`: "The Responses and Gemini converters keep the old path"; `SseUsageCollector::fed_by_producer` is used only by the Chat → Anthropic converter (ADR-0012).

**Proposal**

- Feed usage from both converters and write their deltas directly, as done for Chat.

**Acceptance criteria**

- [x] `sse_overhead` bench gains Responses and Gemini cases, each ≤ 2× passthrough; output bytes unchanged (golden tests).

**Depends on:** —

---

### CA-18

**Proxy takeover for declarative apps (ADR-0010 limit)**  
`feature` · **P3** · plugins · Size **L** · **M2**

**Evidence**

- ADR-0010: "Declarative apps get providers and MCP only. Proxy takeover, failover, usage tracking … still need a full `AppType` integration"; 0 matches for `proxy` in `services/declarative_apps/`.

**Proposal**

- An optional `proxy` section in the spec (protocol + which declared key holds the base URL); reuse the RT-01 passthrough routes under `/x/<app-id>/<provider-id>`.

**Acceptance criteria**

- [x] Qwen Code requests through the proxy are logged with `app_type = qwen-code` (e2e with a fake upstream).

**Depends on:** RT-01

---

### QA-06

**Proxy soak and concurrency test**  
`test` · **P2** · proxy · Size **M** · **M2**

**Evidence**

- `proxy/e2e_tests.rs` has 42 scenarios; concurrency is covered only by `concurrency_limit_spills_third_request_to_next_provider` and `concurrency_limit_queues_on_last_provider`. Nothing checks heap, file descriptors or pooled connections over time.

**Proposal**

- A nightly job: 100 concurrent streaming clients for 10 minutes with failover and breaker churn against fake upstreams; sample heap and FDs.

**Acceptance criteria**

- [x] Heap and open FDs return within 10% of the start value after the run; no request is lost or duplicated.

**Depends on:** —

---

## M3 · Cost & observability

### OB-01

**Session and project budgets**  
`feature` · **P1** · cost · Size **M** · **M3**

**Evidence**

- `services/usage_controls/budget.rs`: `BudgetScope` is `Global`, `App` or `Provider`. `proxy_request_logs` already has indexed `session_id` and a `project_id` column (CO-04), so per-session and per-project spend is known but cannot be capped.

**Proposal**

- Add `Session` (applies to every session, e.g. "max $5 per session") and `Project` (one project id) scopes with the existing notify/throttle/block actions; a blocked session gets a protocol-shaped error naming the budget.

**Acceptance criteria**

- [x] e2e: the request that crosses a $1 session budget passes, the next one in that session is blocked, another session is not.
- [x] Budgets of the new scopes show progress in the Budgets panel and the tray.

**Depends on:** —

---

### OB-02

**Rolling-window budgets (5-hour and weekly)**  
`feature` · **P2** · cost · Size **S** · **M3**

**Evidence**

- `BudgetPeriod` is `Daily` or `Monthly`; subscription plans and many relays reset on rolling 5-hour or weekly windows.

**Proposal**

- `Weekly` (calendar, configurable start day) and `Rolling { hours }` periods; rolling sums use the `(provider_id, app_type, created_at)` index.

**Acceptance criteria**

- [x] Unit tests for window boundaries across DST changes; a rolling budget frees up as old requests leave the window.

**Depends on:** —

---

### OB-03

**Claude Code status line: provider, session cost and budget**  
`feature` · **P1** · cli · Size **S** · **M3**

**Evidence**

- 0 matches for `statusLine` in `src-tauri/src`; session cost exists (`services/session_cost.rs`) but is only visible in the app.

**Proposal**

- `cc-switch-cli statusline` reads Claude Code's status-line JSON on stdin and prints provider, session cost, today's spend and the nearest budget; offered as a one-click `statusLine` entry in common config. Works offline via the CLI's direct-DB mode.

**Acceptance criteria**

- [x] Output in < 50 ms with the app closed (bench on a 100k-row database).
- [x] Installing/removing the status line round-trips `settings.json`.

**Depends on:** OB-01 (budget display)

---

### OB-04

**Latency percentiles and time-to-first-token per provider and model**  
`feature` · **P2** · usage · Size **S** · **M3**

**Evidence**

- `ProviderStatsTable.tsx` shows `avgLatencyMs` only; `ModelStatsTable.tsx` has no latency column. `proxy_request_logs.first_token_ms` is stored but not aggregated; 0 matches for `p95` / `percentile` in `src-tauri/src`.

**Proposal**

- p50/p95 of `first_token_ms` and `duration_ms` per provider and model for the selected range, plus a sparkline.

**Acceptance criteria**

- [x] Percentiles match a reference computation on fixture rows; the query stays < 200 ms on 1M rows (QA-07). *Met by QA-07's per-day cache: 44 ms on 1M rows. The cache is filled in the background at start-up and by the periodic job (`warm_latency_day_cache`), so reports read it instead of filling it; only a report in the first moments after the v35 upgrade, before the warm-up finishes, fills days itself (about 700 ms once).*

**Depends on:** —

---

### OB-05

**Prompt-cache savings report**  
`feature` · **P2** · usage · Size **S** · **M3**

**Evidence**

- `UsageHero.tsx` shows `cacheHitRate`; no view turns `cache_read_tokens` into money saved, and response-cache hits (`request_tag = cache_hit`) are logged at cost 0 without the avoided cost.

**Proposal**

- "Saved" figure per provider/model: cache reads priced at the input rate minus the cache-read rate, plus avoided cost of response-cache hits.

**Acceptance criteria**

- [x] Unit tests on pricing fixtures; the figure is in CSV/JSON exports (CO-03).

**Depends on:** —

---

### OB-06

**Visible unpriced usage**  
`fix` · **P2** · usage · Size **S** · **M3**

**Evidence**

- Requests for models without a `model_pricing` row are stored with `total_cost_usd = '0'` until `backfill_missing_usage_costs` finds a price (`usage_stats/tests.rs::test_backfill_skips_request_model_fallback_for_real_unpriced_model`); the dashboard does not show how much traffic is unpriced, so budgets under-count it.

**Proposal**

- Count unpriced requests/tokens in the hero, list the model names with an "Add price" action (models.dev picker), and an opt-in budget rule that prices unknown models at a fallback rate.

**Acceptance criteria**

- [x] A fixture with one unpriced model shows its token count and the action; adding the price backfills and the warning disappears.

**Depends on:** —

---

### OB-07

**Provider uptime history**  
`feature` · **P3** · usage · Size **M** · **M3**

**Evidence**

- `provider_health` keeps one current row per provider (`PRIMARY KEY (provider_id, app_type)`); history exists only implicitly in `proxy_request_logs` and `stream_check_logs`.

**Proposal**

- Hourly rollup of success/error/rate-limited counts per provider; an uptime bar (30 days) on the provider card and in the digest (CO-08).

**Acceptance criteria**

- [x] Rollups are covered by retention (CO-10) and rebuilt idempotently from logs.

**Depends on:** —

---

### OB-08

**OpenTelemetry export of proxy traces**  
`feature` · **P3** · observability · Size **M** · **M3**

**Evidence**

- 0 matches for `otlp` / `opentelemetry` in the codebase; `/metrics` (PX-12) has counters but no per-request spans.

**Proposal**

- Opt-in OTLP/HTTP exporter: one span per request with attempts as child spans (provider, model, status, tokens, cost; never bodies or headers), batch-exported off the request path.

**Acceptance criteria**

- [x] e2e against a fake collector receives a 3-attempt failover as one trace with 3 children; with export off no exporter task runs.

**Depends on:** —

---

### OB-09

**Grafana dashboard for `/metrics`**  
`feature` · **P3** · observability · Size **S** · **M3**

**Evidence**

- `integrations/prometheus/` has only `cc-switch.rules.yml` and its test file; the metrics (`cc_switch_requests_total`, `cc_switch_cost_usd_total`, `cc_switch_circuit_breaker_state`, …) have no dashboard.

**Proposal**

- `integrations/grafana/cc-switch.json` with spend, error rate, latency histogram and breaker panels.

**Acceptance criteria**

- [x] CI validates that every query references a metric `metrics.rs` emits.

**Depends on:** —

---

### OB-10

**Webhook presets for Slack, Discord, Telegram and ntfy**  
`feature` · **P3** · notifications · Size **S** · **M3**

**Evidence**

- `services/usage_controls/webhook.rs` POSTs one generic JSON shape (`X-CC-Switch-Event`, HMAC signature); chat tools need their own payload formats.

**Proposal**

- A `format` per webhook (`generic`, `slack`, `discord`, `telegram`, `ntfy`) rendering a short localized message from the activity payload.

**Acceptance criteria**

- [x] Golden tests per format; a test-send button reports the HTTP status.

**Depends on:** —

---

### OB-11

**MCP context cost: tokens each enabled server adds**  
`feature` · **P2** · mcp · Size **S** · **M3**

**Evidence**

- `McpHealthResult.tools` stores tool names only (`services/mcp_health.rs`); users cannot see how much of the context window their enabled MCP servers' tool definitions take.

**Proposal**

- Keep tool descriptions and input schemas from `tools/list` in the health cache, estimate their tokens, and show a per-app total with the largest servers first.

**Acceptance criteria**

- [x] Estimates are within 10% of a reference tokenizer on fixture tool lists; the total updates when a server is toggled.

**Depends on:** —

---

## M4 · Extensions, teams & sync

### EX-01

**Keep MCP server secrets in the keychain**  
`security` · **P1** · mcp · Size **M** · **M4**

**Evidence**

- `secrets.rs` covers provider `settings_config`, universal providers and `settings.json` secrets; it has 0 references to MCP, and MCP code (`mcp/`, `services/mcp.rs`) never calls `secrets::`. Tokens in MCP `env` / `headers` stay plaintext in `cc-switch.db`, sync snapshots and git export.

**Proposal**

- Treat secret-looking `env` and `headers` values (same rules as SR-01) as keychain references; resolve on live write and on health checks; strip them from team bundles.

**Acceptance criteria**

- [x] After migration the database contains no MCP secret values (test greps the DB file).
- [x] Live configs still receive plaintext; git export and bundles contain references or nothing.

**Depends on:** —

---

### EX-02

**Project-scoped MCP servers (`.mcp.json`)**  
`feature` · **P2** · mcp · Size **M** · **M4**

**Evidence**

- `.mcp.json` appears only in a comment in `mcp/validation.rs`; MCP sync writes the user-level configs only, so a server needed by one repository is enabled everywhere.

**Proposal**

- Enable a server for a project: write the repository's `.mcp.json` (Claude Code) and `.gemini/settings.json` `mcpServers` (Gemini CLI); secrets as `${VAR}` references, never inline.

**Acceptance criteria**

- [x] Round trip keeps user-added servers in `.mcp.json`; no secret value is written into the repository (test).

**Depends on:** EX-01

---

### EX-03

**MCP sync for Claude Desktop and OpenClaw**  
`feature` · **P2** · mcp · Size **M** · **M4**

**Evidence**

- `app_adapter.rs` sets `mcp: false` for `claude-desktop` and `openclaw`; `claude_desktop_config.rs` has no `mcpServers` handling.

**Proposal**

- MCP targets for both apps (stdio only for Claude Desktop), with the FEAT-11 round-trip test pattern.

**Acceptance criteria**

- [x] Capabilities flip to `mcp: true`; enabling a server writes it, disabling removes only CC Switch-managed entries.

**Depends on:** —

---

### EX-04

**MCP health checks for OAuth-protected remote servers**  
`feature` · **P3** · mcp · Size **M** · **M4**

**Evidence**

- `services/mcp_health.rs` has 0 matches for `401`, `www-authenticate` or `auth`; `mcp/hermes.rs` notes "CC Switch has no OAuth UI" and only preserves the `auth: "oauth"` field.

**Proposal**

- Recognise a 401 with `WWW-Authenticate` as "needs sign-in" instead of "down"; optional sign-in through MCP OAuth (PKCE, loopback redirect) with tokens in the keychain, used only for health checks and tool listing.

**Acceptance criteria**

- [x] A fake OAuth MCP server shows "needs sign-in", then healthy after sign-in (integration test).

**Depends on:** EX-01

---

### EX-05

**Local API v2: MCP, prompts, proxy control and event subscription**  
`feature` · **P1** · api · Size **M** · **M4**

**Evidence**

- `local_api::methods::dispatch` has 8 methods, only two of which mutate (`providers.switch`, `profiles.activate`); clients must poll because there is no subscription.

**Proposal**

- Add `mcp.list/toggle`, `prompts.list/enable`, `proxy.start/stop`, `budgets.list`, `sessions.cost`, and `events.subscribe` (pushes `provider-switched`, `usage-log-recorded`, budget events as JSON-RPC notifications). Version the protocol in `local-api.json`.

**Acceptance criteria**

- [x] Every method has a CLI command and a test in `local_api/tests.rs`; a subscriber receives a switch made in the UI within 1 s.
- [x] Old clients that send v1 methods keep working.

**Depends on:** QA-05 (reference generation)

---

### EX-06

**VS Code extension: usage status bar, project pin and MCP toggles**  
`feature` · **P2** · integrations · Size **M** · **M4**

**Evidence**

- `integrations/vscode/package.json` contributes two commands (`ccSwitch.refresh`, `ccSwitch.switchProvider`).

**Proposal**

- Status bar with today's spend and budget state (via `events.subscribe`), "Pin provider for this workspace" (AG-01), and an MCP tree view with toggles.

**Acceptance criteria**

- [x] `npm test` covers each command against the fake API server; the status bar updates on a pushed event.

**Depends on:** EX-05, AG-01

---

### EX-07

**TOML and YAML in the declarative engine**  
`feature` · **P2** · plugins · Size **M** · **M4**

**Evidence**

- `services/declarative_apps/spec.rs::FileFormat` is `Json` or `Env`; CLIs configured in TOML or YAML cannot be described as plugins.

**Proposal**

- `toml` (via `toml_edit`, comment-preserving) and `yaml` formats with the same dotted key paths and sandbox rules; update `docs/plugins/plugin.schema.json`.

**Acceptance criteria**

- [x] Round-trip tests keep comments and unknown keys in both formats; existing plugins validate unchanged.

**Depends on:** —

---

### EX-08

**More CLIs through declarative specs**  
`feature` · **P3** · plugins · Size **M** · **M4**

**Evidence**

- `app_adapter::declarative_app_specs` ships two specs (Qwen Code, Crush); phase-2 STATUS notes their config formats are "documented as assumptions".

**Proposal**

- Add specs for two or three widely requested CLIs (e.g. Goose, Aider) once EX-07 lands, each with a config fixture taken from the CLI's own docs and a manual page.

**Acceptance criteria**

- [x] Each spec passes the validation, switch and MCP round-trip tests; the manual lists the CLI version the format was checked against.

**Depends on:** EX-07; owner (which CLIs)

---

### EX-09

**Project-scoped skills and a skill editor**  
`feature` · **P3** · skills · Size **M** · **M4**

**Evidence**

- `commands/skill.rs` installs, imports, updates and uninstalls skills into user-level app skill folders (`get_app_skills_dir`); 0 matches for `project` in `services/skill/`, and no command creates or edits a skill.

**Proposal**

- Install a skill into a project's `.claude/skills/` (or app equivalent); create/edit `SKILL.md` with front-matter validation in the app.

**Acceptance criteria**

- [x] A skill created in the editor installs, appears in the target CLI's folder and exports as a zip that `install_skills_from_zip` accepts.

**Depends on:** —

---

### CA-19

**Signed, catalog-distributed plugins (ADR-0010 follow-up)**  
`security` · **P2** · plugins · Size **M** · **M4**

**Evidence**

- ADR-0010: "Catalog-distributed plugins would need a signature check like the catalog (ADR-0003); only local plugins are supported"; 0 matches for `signature` / `verify` in `services/declarative_apps/`.

**Proposal**

- A plugin index in the signed catalog; downloads are verified with `catalog::verify` before they reach `<data>/plugins`; locally added plugins stay allowed but are marked "unsigned".

**Acceptance criteria**

- [x] A tampered plugin download is rejected with a coded error; the Extensions page shows signed/unsigned.

**Depends on:** CA-02

---

### CA-20

**Usage-script templates as a plugin kind (ADR-0010 follow-up)**  
`feature` · **P3** · plugins · Size **S** · **M4**

**Evidence**

- ADR-0010: "Usage-script templates are not a plugin kind yet"; templates live in the app's usage-script UI (`UsageScriptModal.tsx`).

**Proposal**

- Optional `usageScripts` section (data + script text, still run in the existing QuickJS sandbox with its limits) that appears in the template picker.

**Acceptance criteria**

- [x] A sample plugin adds a template; disabling the plugin removes it from the picker.

**Depends on:** CA-19

---

### CA-21

**Declarative apps: skills and prompts (ADR-0010 limit)**  
`feature` · **P3** · plugins · Size **M** · **M4**

**Evidence**

- `AppSpec` has `files`, `provider`, `presets` and `mcp` only; ADR-0010 lists skills and prompts as needing a full `AppType`.

**Proposal**

- Optional `skillsDir` and `promptFile` declarations (home-relative, same sandbox), wired into the skill and prompt services.

**Acceptance criteria**

- [x] A Qwen Code spec with `promptFile = ~/.qwen/QWEN.md` receives the enabled prompt (test).

**Depends on:** —

---

### CA-22

**Declarative apps: sessions (ADR-0010 limit)**  
`feature` · **P3** · plugins · Size **M** · **M4**

**Evidence**

- `session_manager/providers/` has one module per built-in app; declarative apps have no session support (phase-2 STATUS, PL-06).

**Proposal**

- A `sessions` section: glob of JSONL files plus field paths for role, text, timestamp and session id; indexed and searched like built-in sessions.

**Acceptance criteria**

- [x] A fixture spec lists, searches and exports sessions; malformed lines are skipped and counted.

**Depends on:** —

---

### CA-23

**JetBrains plugin (PL-03 follow-up)**  
`feature` · **P3** · integrations · Size **L** · **M4**

**Evidence**

- Phase-2 STATUS: PL-03 _No JetBrains plugin_; `integrations/` has `alfred`, `powertoys`, `prometheus`, `raycast`, `vscode`.

**Proposal**

- Kotlin plugin speaking the local API (or shelling out to `cc-switch-cli --json`), with provider switch, status-bar spend and project pin.

**Acceptance criteria**

- [ ] `runIde` smoke test in CI; plugin verifier passes for the two latest IDE versions.

**Depends on:** EX-05; owner (JetBrains Marketplace account)

---

### CL-01

**Sync routing rules, provider hooks and prompt versions**  
`feature` · **P1** · sync · Size **M** · **M4**

**Evidence**

- `services/sync_records.rs::KINDS` covers `provider`, `mcp`, `skill`, `prompt`, `profile`, `skill_repo` and `setting`; 0 matches for `routing_rules`, `provider_hooks` or `prompt_versions` in the sync, team-bundle and git-export services. These phase-2 tables stay on one device.

**Proposal**

- New record kinds for the three tables (hooks keyed by provider), included in merge sync, git export and optionally team bundles.

**Acceptance criteria**

- [x] Two-device merge test: a routing rule created on A and a hook edited on B both arrive; conflicts surface in `SyncConflictDialog`.

**Depends on:** —

---

### CL-02

**Team policies in bundles**  
`feature` · **P2** · teams · Size **L** · **M4**

**Evidence**

- `TeamBundle` carries `providers`, `mcp_servers`, `skills`, `prompts` and `profiles`; 0 matches for `policy` or `locked` in `services/team_bundle.rs`.

**Proposal**

- Optional signed `policy`: allowed provider base-URL patterns, required budgets, routing rules and proxy settings that members can see but not edit while subscribed; violations are shown, not silently fixed.

**Acceptance criteria**

- [x] A policy-locked budget cannot be edited or deleted in the UI or local API; unsubscribing unlocks it.

**Depends on:** CL-01

---

### CL-03

**Background update check for team bundles**  
`feature` · **P2** · teams · Size **S** · **M4**

**Evidence**

- `team_bundle.rs` fetches a bundle only when the member asks (`fetch_bundle`); there is no schedule, so members miss updates.

**Proposal**

- Daily check per subscription (like PL-13): a newer `bundleVersion` with a valid signature records an activity event and shows the diff; nothing is applied automatically.

**Acceptance criteria**

- [x] Network errors keep the last result silently; an invalid signature records a warning event.

**Depends on:** —

---

### CL-04

**Team join link**  
`feature` · **P3** · teams · Size **S** · **M4**

**Evidence**

- `deeplink/` handles `provider`, `mcp`, `prompt`, `skill` and `profile` resources; subscribing to a team needs the URL and public key pasted by hand.

**Proposal**

- `ccswitch://v1/team?url=…&pubkey=…&name=…` opens the subscribe dialog with the bundle diff; signed deeplinks (SR-03) optional.

**Acceptance criteria**

- [x] Parser tests reject non-HTTPS URLs (except `file:` in dev builds) and malformed keys.

**Depends on:** —

---

### CL-05

**Sign team bundles inside the app**  
`feature` · **P3** · teams · Size **M** · **M4**

**Evidence**

- `team_bundle.rs` docs: bundles are signed with "`minisign -S` or `tauri signer sign`", outside the app; `export_bundle` writes the unsigned JSON.

**Proposal**

- Generate a team key pair (secret key in the keychain, passphrase-protected), sign on export, and show the public key for the join link.

**Acceptance criteria**

- [ ] A bundle signed in the app verifies with `catalog::verify` and with the `minisign` CLI.
  _(`catalog::verify`: tested. The `minisign -V` check in `team_bundle/phase3_tests.rs` runs when the CLI is installed; it was not available in the build environment, so it still needs one run on a machine or CI image with `minisign`.)_

**Depends on:** —

---

### CL-06

**Folder sync transport (iCloud Drive, Dropbox, OneDrive, network share)**  
`feature` · **P2** · sync · Size **M** · **M4**

**Evidence**

- `services/sync_transport.rs` implements `SyncTransport` for WebDAV, S3 and an in-memory test transport only.

**Proposal**

- A folder transport with atomic temp-file + rename uploads and a lock file; detects the cloud client's conflict copies and reports them.

**Acceptance criteria**

- [x] A new contract test suite runs against the memory and folder transports; two devices syncing through one folder converge (QA-02 fixtures).

**Depends on:** —

---

## M5 · Remote companion, accessibility & scale

### MO-01

**Headless proxy service (`cc-switch-cli proxy serve`)**  
`feature` · **P1** · cli · Size **L** · **M5**

**Evidence**

- The CLI has `ProxyStatus` but no way to start the proxy; the proxy only runs inside the desktop app. `ProxyServer` already takes `app_handle: Option<tauri::AppHandle>` (`proxy/server.rs`), and the CLI can open the database directly when the app is closed.

**Proposal**

- `cc-switch-cli proxy serve [--listen addr]` runs the same `ProxyServer` with `app_handle = None`, using the database and settings of the data dir; a lock file prevents two proxies on one database; events go to the log.

**Acceptance criteria**

- [x] On a machine without a display the proxy serves an e2e request, logs usage and honours the LAN access token.
- [x] Starting the desktop app while the service runs shows "proxy running elsewhere" instead of a port error.

**Depends on:** —

---

### MO-02

**Container image and service units for the headless proxy**  
`chore` · **P3** · packaging · Size **S** · **M5**

**Evidence**

- `packaging/` has package-manager templates only; there is no Dockerfile, systemd unit or launchd plist for running CC Switch as a service.

**Proposal**

- Minimal image (CLI binary only, data dir as a volume), a systemd user unit and a launchd plist, built in the release workflow.

**Acceptance criteria**

- [ ] `docker run` with a mounted data dir answers `/health`; the image runs as non-root.

**Depends on:** MO-01

---

### MO-03

**Read-only web dashboard served by the proxy**  
`feature` · **P2** · web · Size **L** · **M5**

**Evidence**

- `build_router` serves `/health`, `/status` and `/metrics` besides the API routes; spend, budgets, provider health and the live log are only visible in the desktop window.

**Proposal**

- `/ui/` (off by default): a small static bundle with today's spend, budgets, provider health and recent requests, reading JSON endpoints under `/ui/api/`; same access-token rule as other routes on a LAN address, plus a strict CSP.

**Acceptance criteria**

- [x] With the setting off, `/ui/` returns 404; with it on and a LAN address, requests without a valid key get 401 (e2e).
- [x] The JSON endpoints never return bodies, keys or headers (redaction test).

**Depends on:** MO-05

---

### MO-04

**Remote actions from the web dashboard**  
`feature` · **P3** · web · Size **M** · **M5**

**Evidence**

- Mutations exist only in the UI and the local socket API (`providers.switch`, `profiles.activate`); a phone or another laptop cannot pause the proxy or switch a provider.

**Proposal**

- Switch provider, pause/resume the proxy and acknowledge alerts from `/ui/`, allowed only for client keys with the `control` scope, with CSRF protection and an activity event per action.

**Acceptance criteria**

- [x] A `read` key gets 403 on every action; actions emit the same events as the UI (test with `EventSink`).

**Depends on:** MO-03, MO-05

---

### MO-05

**Named client keys for LAN access**  
`security` · **P1** · proxy · Size **M** · **M5**

**Evidence**

- `proxy/access.rs` checks one "per-install access token" for every remote client; it cannot be revoked per device and usage cannot be attributed to a client.

**Proposal**

- Named keys with scopes (`proxy`, `read`, `control`), created/revoked in Settings, hashed at rest; the key name is stored on `proxy_request_logs` so usage and budgets can be filtered per client. The old token keeps working as a key named "legacy".

**Acceptance criteria**

- [x] A revoked key gets 401 on the next request (e2e); usage rows carry the key name.
- [x] Schema change follows `docs/dev/database.md`.

**Depends on:** —

---

### MO-06

**Pair a phone with a QR code**  
`feature` · **P3** · web · Size **S** · **M5**

**Evidence**

- Remote access today means copying the LAN address and token by hand (`RemoteAccessNotice.tsx`).

**Proposal**

- Settings shows a QR code with the dashboard URL and a fresh `read` key (short-lived until first use); the page can be added to the home screen.

**Acceptance criteria**

- [x] An unused pairing key expires after 10 minutes; a used one appears in the key list with its device label.

**Depends on:** MO-03, MO-05

---

### MO-07

**Remote CLI over SSH**  
`feature` · **P3** · cli · Size **M** · **M5**

**Evidence**

- The local API listens only on a Unix socket / named pipe (`local_api/transport.rs`); managing CC Switch on a dev server or VM needs a shell there plus a GUI.

**Proposal**

- `cc-switch-cli --ssh user@host …` runs `cc-switch-cli --json` remotely over the user's SSH and renders the result locally; no new network listener.

**Acceptance criteria**

- [x] Integration test with a fake `ssh` wrapper; errors from the remote side keep their codes.

**Depends on:** MO-01

---

### AX-01

**Respect "reduce motion"**  
`fix` · **P2** · a11y · Size **S** · **M5**

**Evidence**

- `framer-motion` is imported in 15 files under `src/` and there are 117 `animate-` class usages, but 0 matches for `motion-reduce`, `motion-safe` or `prefers-reduced-motion`; the manual checklist has an unchecked "reduce motion" item.

**Proposal**

- `MotionConfig reducedMotion="user"` at the root, `motion-reduce:` variants for CSS animations, and an in-app override.

**Acceptance criteria**

- [x] With reduced motion emulated, view transitions and toasts have no movement (component test with `matchMedia` mocked).

**Depends on:** —

---

### AX-02

**Interface zoom and text size**  
`feature` · **P3** · a11y · Size **S** · **M5**

**Evidence**

- No zoom or text-size setting exists (`src/lib/settingsRegistry.ts`); the 200% zoom check in `docs/dev/accessibility.md` is manual and unchecked.

**Proposal**

- A 90–150% scale in Settings → Appearance (WebView zoom) with Ctrl/Cmd +/−/0, persisted per device.

**Acceptance criteria**

- [x] Main views have no horizontal scrolling at 150% (e2e screenshot check). *`specs/04-zoom.e2e.ts` passed in a local tauri-driver run under xvfb.*

**Depends on:** —

---

### AX-03

**Global hotkey for the command palette**  
`feature` · **P3** · ux · Size **S** · **M5**

**Evidence**

- Ctrl/Cmd+K works only while the window is focused; `src-tauri/Cargo.toml` has no `tauri-plugin-global-shortcut`.

**Proposal**

- Optional system-wide shortcut that shows the window with the palette open (switch provider, pause proxy) and hides it again after the action.

**Acceptance criteria**

- [x] The shortcut is configurable, off by default, and a conflict with another app is reported instead of failing silently.

**Depends on:** —

---

### AX-04

**Virtualize long lists**  
`perf` · **P2** · ui · Size **M** · **M5**

**Evidence**

- `@tanstack/react-virtual` is used only in `SessionDetail.tsx`; `SessionList.tsx` renders every grouped session (`groupedSessions.map` → `directoryGroup.sessions.map`) and the provider list renders every card.

**Proposal**

- Virtualize the session list (with group headers), the provider list (keeping dnd-kit keyboard sorting) and the live inspector.

**Acceptance criteria**

- [x] With 5,000 sessions and 500 providers, first render < 300 ms and scrolling stays above 50 fps in the profiler (bench recorded in `performance.md`).
- [x] axe checks and keyboard navigation still pass.

**Depends on:** —

---

### AX-05

**Home overview**  
`feature` · **P2** · ui · Size **M** · **M5**

**Evidence**

- `src/components/app/views.ts` has 14 views and `DEFAULT_VIEW = "providers"`; the state of the other apps, the proxy, budgets and alerts is spread over several screens.

**Proposal**

- An optional start view: current provider per app, proxy and breaker state, today's spend vs budgets, drift and update notices, each linking to its screen.

**Acceptance criteria**

- [x] Every card links to the right view; axe passes; the view loads with one batched query.

**Depends on:** —

---

### QA-07

**Start-up and usage-query performance budgets**  
`perf` · **P2** · performance · Size **M** · **M5**

**Evidence**

- `docs/dev/performance.md` has budgets for streaming conversion and request memory only; `src-tauri/benches/` has `proxy_transforms`, `session_scan`, `sessions` and `sse_overhead`, none for start-up or usage queries on a large `proxy_request_logs` table.

**Proposal**

- Benches for cold start to first paint and for the dashboard queries on 1M log rows; budgets added to `performance.md` and run in `bench.yml`.

**Acceptance criteria**

- [x] Budgets recorded (e.g. dashboard < 200 ms on 1M rows); a regression above 20% fails the bench job.

**Depends on:** —

---
