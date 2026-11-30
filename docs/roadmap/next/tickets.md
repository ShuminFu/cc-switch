# Next-phase tickets

90 tickets. Columns in [tickets.csv](tickets.csv). Status of the previous roadmap: [../STATUS.md](../STATUS.md).

Prefixes: **NX** carry-over/hygiene · **PX** proxy · **CO** cost/usage · **TS** teams & sync · **SR** security & reliability · **PL** platform/ecosystem · **UX** user experience · **DX** developer experience & docs.

## Index

| ID | Title | Type | Pri | Size | Milestone |
|---|---|---|---|---|---|
| [NX-01](#nx-01) | Stream request JSON into the upstream socket (PRX-11 follow-up) | perf | P2 | M | N0 |
| [NX-02](#nx-02) | Activate Windows/Linux signing and verify a signed release (QA-09 follow-up) | chore | P1 | S | N0 |
| [NX-03](#nx-03) | Ship a preset through the remote catalog end-to-end (FEAT-08 follow-up) | chore | P1 | S | N0 |
| [NX-04](#nx-04) | Drop the legacy `enabled_<app>` columns (REF-02 phase 2) | refactor | P2 | S | N0 |
| [NX-05](#nx-05) | Move the remaining 209 hand-written invokes onto generated bindings (REF-04 phase 2) | refactor | P1 | L | N0 |
| [NX-06](#nx-06) | Fix the 47 remaining lint warnings and make warnings fatal | chore | P2 | S | N0 |
| [NX-07](#nx-07) | Ratchet frontend coverage from 61% to 70% lines | test | P2 | M | N0 |
| [NX-08](#nx-08) | Split the five largest Rust modules | refactor | P2 | L | N0 |
| [NX-09](#nx-09) | Split `providerConfig/toml.ts` and the large preset files | refactor | P3 | M | N0 |
| [NX-10](#nx-10) | Run macOS clippy and the keychain integration test in CI | test | P1 | S | N0 |
| [NX-11](#nx-11) | Remove the stray `/nonexistent` test artifact and guard tests against root writes | fix | P3 | S | N0 |
| [NX-12](#nx-12) | Native-speaker review of German and new locale QA process | docs | P3 | S | N0 |
| [PX-01](#px-01) | Honor `Retry-After` and rate-limit headers in failover | feature | P1 | M | N1 |
| [PX-02](#px-02) | Rule-based model routing | feature | P1 | L | N1 |
| [PX-03](#px-03) | Request inspector: live log of proxied requests | feature | P1 | M | N1 |
| [PX-04](#px-04) | Replay a logged request against another provider | feature | P2 | M | N1 |
| [PX-05](#px-05) | Provider A/B and shadow testing | feature | P3 | L | N1 |
| [PX-06](#px-06) | Latency-aware and weighted load balancing | feature | P2 | M | N1 |
| [PX-07](#px-07) | Prompt-cache aware sticky routing | feature | P2 | M | N1 |
| [PX-08](#px-08) | Per-provider concurrency limits and queueing | feature | P2 | M | N1 |
| [PX-09](#px-09) | Response cache for identical non-streaming requests | feature | P3 | M | N1 |
| [PX-10](#px-10) | Request/response hooks (transform scripts) | feature | P3 | L | N1 |
| [PX-11](#px-11) | Native OpenAI Responses API passthrough for Claude-format clients | feature | P3 | L | N1 |
| [PX-12](#px-12) | Proxy metrics endpoint (Prometheus/OpenMetrics) | feature | P3 | S | N1 |
| [PX-13](#px-13) | HTTP/2 and connection pre-warming for upstreams | perf | P3 | M | N1 |
| [PX-14](#px-14) | Graceful degradation when every provider is down | feature | P2 | S | N1 |
| [CO-01](#co-01) | Budgets with alerts and soft/hard enforcement | feature | P1 | M | N2 |
| [CO-02](#co-02) | Cost forecast for the current month | feature | P2 | S | N2 |
| [CO-03](#co-03) | Export usage as CSV/JSON | feature | P1 | S | N2 |
| [CO-04](#co-04) | Per-project cost attribution | feature | P2 | M | N2 |
| [CO-05](#co-05) | Pricing source of truth from models.dev with diffing | feature | P2 | S | N2 |
| [CO-06](#co-06) | Token usage for subscription (non-metered) providers | feature | P3 | M | N2 |
| [CO-07](#co-07) | Usage webhooks | feature | P3 | S | N2 |
| [CO-08](#co-08) | Daily/weekly usage digest | feature | P3 | S | N2 |
| [CO-09](#co-09) | Anomaly detection on spend and errors | feature | P3 | M | N2 |
| [CO-10](#co-10) | Usage database retention and size controls | feature | P2 | S | N2 |
| [TS-01](#ts-01) | Conflict-aware sync (three-way merge per record) | feature | P1 | L | N3 |
| [TS-02](#ts-02) | Background sync with change detection | feature | P2 | M | N3 |
| [TS-03](#ts-03) | Team workspaces: shared provider/MCP/skill bundles | feature | P2 | L | N3 |
| [TS-04](#ts-04) | Git-backed configuration repository | feature | P3 | M | N3 |
| [TS-05](#ts-05) | Device management for sync | feature | P3 | S | N3 |
| [TS-06](#ts-06) | Encrypted, scheduled local backups to a folder | feature | P2 | S | N3 |
| [TS-07](#ts-07) | Provider key rotation helper | feature | P2 | M | N3 |
| [TS-08](#ts-08) | Import from other tools | feature | P2 | M | N3 |
| [PL-01](#pl-01) | `cc-switch` companion CLI | feature | P1 | L | N4 |
| [PL-02](#pl-02) | Local socket API for automation | feature | P2 | M | N4 |
| [PL-03](#pl-03) | VS Code / JetBrains extension | feature | P3 | L | N4 |
| [PL-04](#pl-04) | Raycast / Alfred / PowerToys Run commands | feature | P3 | S | N4 |
| [PL-05](#pl-05) | Plugin system for new apps and provider formats | feature | P3 | L | N4 |
| [PL-06](#pl-06) | Support more AI CLIs (Qwen Code, Crush, Kimi CLI, Cursor CLI…) | feature | P2 | L | N4 |
| [PL-07](#pl-07) | Local model providers: Ollama / LM Studio / llama.cpp discovery | feature | P2 | M | N4 |
| [PL-08](#pl-08) | Flatpak and AUR/Homebrew/winget packages | chore | P2 | M | N4 |
| [PL-09](#pl-09) | Portable mode hardening and USB profile | feature | P3 | S | N4 |
| [PL-10](#pl-10) | Auto-update with delta packages and rollback | feature | P3 | L | N4 |
| [PL-11](#pl-11) | Linux ARM64 and Windows ARM64 parity in CI | test | P2 | S | N4 |
| [PL-12](#pl-12) | MCP server registry browser with health checks | feature | P2 | M | N4 |
| [PL-13](#pl-13) | Skills update checker | feature | P3 | S | N4 |
| [PL-14](#pl-14) | Prompt library with versions and variables | feature | P2 | M | N4 |
| [UX-01](#ux-01) | Command palette (Ctrl/Cmd+K) | feature | P1 | M | N5 |
| [UX-02](#ux-02) | First-run onboarding wizard | feature | P2 | M | N5 |
| [UX-03](#ux-03) | Accessibility audit (WCAG 2.2 AA) | fix | P1 | M | N5 |
| [UX-04](#ux-04) | Provider health and status at a glance | feature | P2 | S | N5 |
| [UX-05](#ux-05) | Bulk actions on providers | feature | P3 | S | N5 |
| [UX-06](#ux-06) | Tags and search across providers, MCP, skills, prompts | feature | P3 | M | N5 |
| [UX-07](#ux-07) | Diff view before writing live configs | feature | P2 | M | N5 |
| [UX-08](#ux-08) | Live-config drift detection | feature | P2 | M | N5 |
| [UX-09](#ux-09) | Tray menu redesign | feature | P3 | S | N5 |
| [UX-10](#ux-10) | Theming: high-contrast and custom accent colours | feature | P3 | S | N5 |
| [UX-11](#ux-11) | Session manager: full-text search across all sessions | feature | P2 | M | N5 |
| [UX-12](#ux-12) | Session export to Markdown/HTML | feature | P3 | S | N5 |
| [UX-13](#ux-13) | Session analytics: tokens and cost per session | feature | P3 | M | N5 |
| [UX-14](#ux-14) | Localization: French, Spanish, Korean, Brazilian Portuguese | feature | P3 | M | N5 |
| [UX-15](#ux-15) | Undo for more destructive actions | feature | P2 | S | N5 |
| [UX-16](#ux-16) | Settings search and reorganisation | feature | P3 | S | N5 |
| [SR-01](#sr-01) | Per-provider secret scopes and redaction audit | security | P1 | M | N3 |
| [SR-02](#sr-02) | Threat model and security review of the proxy and deeplinks | security | P1 | M | N3 |
| [SR-03](#sr-03) | Signed deeplinks for team distribution | security | P2 | S | N3 |
| [SR-04](#sr-04) | Crash reporting (opt-in, privacy-preserving) | feature | P2 | M | N3 |
| [SR-05](#sr-05) | Database integrity checks and automatic repair | fix | P2 | S | N3 |
| [SR-06](#sr-06) | Atomic multi-file apply with rollback | fix | P2 | M | N3 |
| [SR-07](#sr-07) | Resource limits for MCP/skill test runs and usage scripts audit | security | P3 | S | N3 |
| [DX-01](#dx-01) | Developer setup script and devcontainer | chore | P2 | S | N0 |
| [DX-02](#dx-02) | Faster CI: shared Rust cache and split jobs | chore | P2 | S | N0 |
| [DX-03](#dx-03) | Storybook (or Ladle) for UI components | chore | P3 | M | N0 |
| [DX-04](#dx-04) | End-to-end UI tests with tauri-driver/WebdriverIO | test | P2 | L | N0 |
| [DX-05](#dx-05) | Benchmark suite in CI | test | P3 | S | N0 |
| [DX-06](#dx-06) | Architecture decision records | docs | P3 | S | N0 |
| [DX-07](#dx-07) | User manual: proxy, security and sync chapters | docs | P2 | M | N0 |
| [DX-08](#dx-08) | Public changelog site and release notes automation | docs | P3 | S | N0 |
| [DX-09](#dx-09) | Error-code catalogue in the UI | feature | P3 | S | N0 |

## N0 · Carry-over, hygiene & developer experience

### NX-01
**Stream request JSON into the upstream socket (PRX-11 follow-up)**  
`perf` · **P2** · proxy · Size **M** · **N0**

**Evidence**
- A 50 MB request peaks at ~152 MB proxy heap (~3x the body), measured by `proxy::e2e_tests::failover_attempts_do_not_copy_a_large_request_body`.
- `forward` in `proxy/forwarder/attempt.rs` serializes the whole outbound JSON with `to_vec_exact` before `hyper_client::send_raw_request` writes it.

**Proposal**
- Serialize the outbound `Value` in fixed-size chunks (e.g. 256 KB) through a bounded channel into `conn.writer`; compute `Content-Length` with the counting writer already used by `to_vec_exact`.
- Make model mapping borrow-or-clone (`Cow<Value>`) so providers without a model mapping don't copy the body.
- On a stale pooled connection, re-run the streaming serializer instead of keeping a byte buffer.

**Acceptance criteria**
- [ ] The e2e benchmark asserts peak < 2x the body for 1 and 3 attempts.
- [ ] No regression in the existing 12 proxy e2e scenarios.

**Depends on:** —

---

### NX-02
**Activate Windows/Linux signing and verify a signed release (QA-09 follow-up)**  
`chore` · **P1** · release · Size **S** · **N0**

**Evidence**
- `release.yml` has Authenticode and GPG steps that skip when `WINDOWS_CERTIFICATE` / `LINUX_GPG_PRIVATE_KEY` are absent (STATUS.md: *activation pending owner*).

**Proposal**
- Owner buys/creates the certificate (OV/EV or Azure Trusted Signing) and a release GPG key; add the four secrets.
- Cut a `-beta` tag to exercise the steps, then document the key fingerprint in SECURITY.md.

**Acceptance criteria**
- [ ] `signtool verify /pa` passes for MSI and exe in the beta release log.
- [ ] `gpg --verify` and `rpm --checksig` pass with `cc-switch-release-key.asc`.

**Depends on:** owner decision

---

### NX-03
**Ship a preset through the remote catalog end-to-end (FEAT-08 follow-up)**  
`chore` · **P1** · presets · Size **S** · **N0**

**Evidence**
- `catalog/presets.json` is empty for every app; the Catalog workflow has never run.

**Proposal**
- After the next release, add one real vendor preset to `catalog/presets.json`, run the workflow, and confirm the preset appears in an installed build without a rebuild.
- Add a smoke check to the workflow: download the uploaded `catalog.json` + `.sig` and verify them with `minisign` against the updater public key.

**Acceptance criteria**
- [ ] A screenshot/recording of the preset appearing in an unchanged app build is linked from STATUS.md.
- [ ] The workflow fails if the uploaded signature does not verify.

**Depends on:** NX-02 (signing secret)

---

### NX-04
**Drop the legacy `enabled_<app>` columns (REF-02 phase 2)**  
`refactor` · **P2** · database · Size **S** · **N0**

**Evidence**
- Schema v17 kept `mcp_servers.enabled_*` and `skills.enabled_*` for one release; `dao/mcp.rs` and `dao/skills.rs` still write them.

**Proposal**
- Schema v19: stop writing the columns, then rebuild both tables without them (SQLite table-rebuild pattern inside the migration SAVEPOINT).
- Remove the column fallback from `dao/enablement.rs` callers; rows without enablement rows become 'disabled everywhere'.

**Acceptance criteria**
- [ ] Migration chain test v12 → v19 keeps enablement.
- [ ] `grep -rn enabled_claude src-tauri/src` only finds migrations.

**Depends on:** one release after v17

---

### NX-05
**Move the remaining 209 hand-written invokes onto generated bindings (REF-04 phase 2)**  
`refactor` · **P1** · ipc · Size **L** · **N0**

**Evidence**
- `src/lib/api/*` still contains 227 literal `invoke("…")` calls; `src/types/generated/commands.ts` has 18 typed wrappers (proxy, provider CRUD, settings).

**Proposal**
- Extend `src-tauri/src/ipc_bindings.rs` module by module (mcp → skills → prompts → usage → sessions → sync → misc); add `ts_rs::TS` to each DTO.
- Add a lint rule (`no-restricted-syntax`) that rejects `invoke("…")` in `src/lib/api` once a module is migrated.

**Acceptance criteria**
- [ ] `grep -c 'invoke("' src/lib/api` reaches 0.
- [ ] Every DTO used by the UI lives in `src/types/generated` or is documented as UI-only.

**Depends on:** REF-04

---

### NX-06
**Fix the 47 remaining lint warnings and make warnings fatal**  
`chore` · **P2** · frontend · Size **S** · **N0**

**Evidence**
- `pnpm lint` reports 48 warnings: 24 `jsx-a11y/control-has-associated-label`, 12 `react-hooks/exhaustive-deps`, 5 `jsx-a11y/no-autofocus`, plus role/heading/no-control-regex findings.

**Proposal**
- Fix the a11y labels (most are icon buttons inside tables), audit each `exhaustive-deps` case (several are deliberate one-shot effects: annotate them), then run eslint with `--max-warnings 0` in CI.

**Acceptance criteria**
- [ ] `pnpm lint --max-warnings 0` passes in CI.

**Depends on:** —

---

### NX-07
**Ratchet frontend coverage from 61% to 70% lines**  
`test` · **P2** · frontend · Size **M** · **N0**

**Evidence**
- `vitest.config.ts` enforces 56/71/49 (lines/branches/functions); the current run measures ~61.7% lines, 53% functions.

**Proposal**
- Raise thresholds to the current numbers now; add tests for the least-covered directories reported by `coverage/lcov-report` (settings sub-forms, usage dashboard, skills panel).
- Fail the PR job if coverage drops by more than 0.5 points vs `main` (store the baseline artifact).

**Acceptance criteria**
- [ ] Thresholds ≥ 70/75/60.
- [ ] A PR that deletes a tested branch fails CI.

**Depends on:** QA-06

---

### NX-08
**Split the five largest Rust modules**  
`refactor` · **P2** · backend · Size **L** · **N0**

**Evidence**
- Rust files over 2,000 lines: `proxy/providers/transform_codex_chat.rs` (3,529), `services/skill.rs` (3,122), `transform_codex_anthropic.rs` (2,718), `codex_history_migration.rs` (2,630), `proxy/providers/claude.rs` (2,547), `hermes_config.rs` (2,444).

**Proposal**
- Split each into a directory module along its natural seams (request transform / response transform / streaming / tests), as done for `services/provider` and `proxy/forwarder` in REF-05/REF-07.
- Keep the public paths via re-exports.

**Acceptance criteria**
- [ ] No non-test Rust file exceeds 1,500 lines.
- [ ] `cargo test` count unchanged.

**Depends on:** —

---

### NX-09
**Split `providerConfig/toml.ts` and the large preset files**  
`refactor` · **P3** · frontend · Size **M** · **N0**

**Evidence**
- `src/utils/providerConfig/toml.ts` is 1,198 lines; `openclawProviderPresets.ts` 1,491, `codexProviderPresets.ts` 1,130, `opencodeProviderPresets.ts` 1,024 lines.

**Proposal**
- Split `toml.ts` by concern (parse/read helpers, Codex config editing, MCP TOML).
- Move preset model lists into per-vendor JSON next to `presets/vendors.ts` so the catalog (FEAT-08) can override them.

**Acceptance criteria**
- [ ] No file under `src/` exceeds 800 lines except generated files.
- [ ] The preset snapshot test (`tests/config/presetVendors.test.ts`) passes unchanged.

**Depends on:** FE-02

---

### NX-10
**Run macOS clippy and the keychain integration test in CI**  
`test` · **P1** · ci, security · Size **S** · **N0**

**Evidence**
- macOS-only code (`commands/misc/terminal.rs`, AppleScript launchers, Keychain backend) was only reviewed, never compiled, during REF-03/FEAT-06; secrets tests use an in-memory backend.

**Proposal**
- Add `cargo clippy --target aarch64-apple-darwin` to the macOS CI leg.
- Add an `#[ignore]`d integration test that round-trips a real secret through `KeyringBackend`; run it on macOS (login keychain) and on Linux with `gnome-keyring-daemon --unlock` under `dbus-run-session`.

**Acceptance criteria**
- [ ] The macOS leg runs clippy with `-D warnings`.
- [ ] The keychain test runs green on macOS and Linux CI.

**Depends on:** FEAT-06

---

### NX-11
**Remove the stray `/nonexistent` test artifact and guard tests against root writes**  
`fix` · **P3** · tests · Size **S** · **N0**

**Evidence**
- A test running as root once created `/nonexistent`; the test was fixed but nothing prevents regressions.

**Proposal**
- Add a CI step that runs `cargo test` as a non-root user, and a check that `/nonexistent` does not exist afterwards.

**Acceptance criteria**
- [ ] CI fails if any test writes outside its temp dir root-only paths.

**Depends on:** —

---

### NX-12
**Native-speaker review of German and new locale QA process**  
`docs` · **P3** · i18n · Size **S** · **N0**

**Evidence**
- `de.json` (2,703 strings) was machine-translated and reviewed by a model (149 fixes); no human review yet.

**Proposal**
- Invite a native reviewer via a `translation` issue template; add a `scripts/i18n-diff.mjs` that lists changed English strings since a tag so translators see what to update.

**Acceptance criteria**
- [ ] Reviewer sign-off recorded in CHANGELOG.
- [ ] `pnpm i18n:diff v3.18.0` lists changed keys per locale.

**Depends on:** —

---

### DX-01
**Developer setup script and devcontainer**  
`chore` · **P2** · dx · Size **S** · **N0**

**Evidence**
- Setup needs Rust, pnpm, webkit, dbus and other system packages (CONTRIBUTING lists them by hand).

**Proposal**
- `scripts/bootstrap.sh` (Linux/macOS) and a `.devcontainer` with all dependencies and the gate commands as tasks.

**Acceptance criteria**
- [ ] A fresh devcontainer runs the full gate green.

**Depends on:** —

---

### DX-02
**Faster CI: shared Rust cache and split jobs**  
`chore` · **P2** · ci · Size **S** · **N0**

**Evidence**
- The Rust job builds clippy, tests and Windows cross-checks sequentially; a full local gate takes ~10 minutes.

**Proposal**
- Use sccache / rust-cache with a shared key, run clippy and tests in parallel jobs, and only build the Windows cross-check when `src-tauri` changes.

**Acceptance criteria**
- [ ] Median PR CI time drops by ≥ 30% (measured over 20 runs).

**Depends on:** —

---

### DX-03
**Storybook (or Ladle) for UI components**  
`chore` · **P3** · frontend · Size **M** · **N0**

**Evidence**
- UI components are developed inside the full app.

**Proposal**
- Stories for ui/ primitives and the main panels with mocked IPC (reuse the generated MSW fallbacks).

**Acceptance criteria**
- [ ] Stories build in CI; visual snapshots for primitives.

**Depends on:** QA-06

---

### DX-04
**End-to-end UI tests with tauri-driver/WebdriverIO**  
`test` · **P2** · tests · Size **L** · **N0**

**Evidence**
- There are no tests that drive the real app window.

**Proposal**
- A Linux CI job runs the built app under xvfb with tauri-driver: add provider, switch, enable proxy, view usage.

**Acceptance criteria**
- [ ] Five core flows pass on every PR touching src/ or src-tauri/.

**Depends on:** —

---

### DX-05
**Benchmark suite in CI**  
`test` · **P3** · performance · Size **S** · **N0**

**Evidence**
- Benchmarks (session index, proxy memory) exist as tests with loose bounds.

**Proposal**
- Criterion benchmarks for the proxy transforms, SSE parser and session scan; store results and comment regressions > 10% on PRs.

**Acceptance criteria**
- [ ] Bench job runs on main and comments on PRs.

**Depends on:** —

---

### DX-06
**Architecture decision records**  
`docs` · **P3** · docs · Size **S** · **N0**

**Evidence**
- Decisions such as ts-rs vs tauri-specta, JSON-file vs DB session index, keychain references live in commit messages only.

**Proposal**
- `docs/adr/` with ADRs for the major decisions of the last roadmap and a template.

**Acceptance criteria**
- [ ] At least 8 ADRs covering FEAT-06/07/08/15, REF-02/03/04, FEAT-05.

**Depends on:** —

---

### DX-07
**User manual: proxy, security and sync chapters**  
`docs` · **P2** · docs · Size **M** · **N0**

**Evidence**
- The manual has no pages on keychain storage, encrypted sync, the activity center, trash, update channels or project hooks.

**Proposal**
- Add pages in en/zh/ja/de; link from in-app help icons.

**Acceptance criteria**
- [ ] Each feature from the last roadmap has a manual page in all four manual languages.

**Depends on:** —

---

### DX-08
**Public changelog site and release notes automation**  
`docs` · **P3** · docs, release · Size **S** · **N0**

**Evidence**
- Release notes are hand-written per language.

**Proposal**
- Generate draft notes from conventional commits grouped by ticket id; translators fill the localized notes.

**Acceptance criteria**
- [ ] Draft notes exist for every tag.

**Depends on:** FEAT-17

---

### DX-09
**Error-code catalogue in the UI**  
`feature` · **P3** · errors, ui · Size **S** · **N0**

**Evidence**
- Errors now carry stable codes (REF-03) but the UI only shows the message.

**Proposal**
- Show the code with a 'learn more' link to a manual page per code family; copy-to-clipboard for bug reports.

**Acceptance criteria**
- [ ] Every code in docs/dev/error-codes.md has a manual anchor.

**Depends on:** REF-03

---

## N1 · Proxy intelligence

### PX-01
**Honor `Retry-After` and rate-limit headers in failover**  
`feature` · **P1** · proxy · Size **M** · **N1**

**Evidence**
- No code reads `Retry-After` or `x-ratelimit-*` headers (grep finds 0 matches in `src-tauri/src`).

**Proposal**
- On 429/503, parse `Retry-After` (seconds or HTTP date) and `anthropic-ratelimit-*` / `x-ratelimit-reset-*`; park the provider until that time instead of counting a breaker failure.
- Expose 'rate limited until HH:MM' in the failover queue UI.

**Acceptance criteria**
- [ ] e2e scenario: a 429 with `Retry-After: 30` skips the provider for 30 s and does not trip the breaker.
- [ ] The UI shows the reset time.

**Depends on:** PRX-04

---

### PX-02
**Rule-based model routing**  
`feature` · **P1** · proxy · Size **L** · **N1**

**Evidence**
- Routing is per app: the current provider plus a failover queue. Users who want 'Haiku-class requests to the cheap provider' must switch manually.

**Proposal**
- Add ordered routing rules per app: match on requested model (glob), request size, `stream`, tool use, or time window → target provider (optionally with a model rewrite).
- Evaluate rules before failover; unmatched requests use the current provider.
- Store rules in a `routing_rules` table (schema bump).

**Acceptance criteria**
- [ ] Rules are editable in a new 'Routing' tab with drag-to-reorder.
- [ ] e2e scenarios for model-glob and size rules.
- [ ] Usage logs record which rule matched.

**Depends on:** —

---

### PX-03
**Request inspector: live log of proxied requests**  
`feature` · **P1** · proxy, ui · Size **M** · **N1**

**Evidence**
- Request logs exist (`proxy_request_logs`) but the UI only shows aggregates and a detail panel per row; there is no live view while debugging a CLI.

**Proposal**
- A 'Live' tab streaming new rows via the existing `usage-log-recorded` event: time, app, provider, model, status, latency, tokens, matched rule.
- Click to view redacted request/response bodies (opt-in body capture with a size cap and auto-expiry).

**Acceptance criteria**
- [ ] New requests appear within 1 s.
- [ ] Bodies are only stored when capture is on, are redacted with `proxy::redact`, and are deleted after 24 h.

**Depends on:** —

---

### PX-04
**Replay a logged request against another provider**  
`feature` · **P2** · proxy · Size **M** · **N1**

**Evidence**
- Comparing providers today means re-running the CLI by hand.

**Proposal**
- From the inspector (PX-03), 'Replay on…' sends the captured request to a chosen provider (non-streaming) and shows both responses side by side with latency and cost.

**Acceptance criteria**
- [ ] Replay never writes live configs and is excluded from usage limits but recorded with a `replay` tag.

**Depends on:** PX-03

---

### PX-05
**Provider A/B and shadow testing**  
`feature` · **P3** · proxy · Size **L** · **N1**

**Evidence**
- No way to evaluate a new provider on real traffic without switching.

**Proposal**
- Optional per-app shadow provider: a sampled percentage of requests is duplicated (fire-and-forget, non-streaming) to the shadow; record latency, error rate and token usage only (responses discarded).
- Dashboard compares primary vs shadow.

**Acceptance criteria**
- [ ] Shadow traffic never affects the client response or latency (separate task, bounded queue).
- [ ] Costs of shadow calls are shown separately.

**Depends on:** PX-03

---

### PX-06
**Latency-aware and weighted load balancing**  
`feature` · **P2** · proxy · Size **M** · **N1**

**Evidence**
- The failover queue is strictly ordered; healthy secondary providers sit idle.

**Proposal**
- Per-app strategy: `ordered` (today), `weighted` (static weights), `fastest` (EWMA of time-to-first-byte from the health probe and real traffic).

**Acceptance criteria**
- [ ] Unit tests for weight distribution (±5% over 10k picks) and EWMA updates.
- [ ] Breaker and limit checks still apply.

**Depends on:** FEAT-03

---

### PX-07
**Prompt-cache aware sticky routing**  
`feature` · **P2** · proxy · Size **M** · **N1**

**Evidence**
- Switching providers mid-session loses Anthropic/OpenAI prompt-cache hits; `promptCacheRouting` exists only for Codex.

**Proposal**
- Pin a conversation (session id header / first-message hash) to the provider that served it for a TTL; fail over only on errors.
- Report cache-hit rate per provider in usage stats.

**Acceptance criteria**
- [ ] e2e: two requests with the same session id go to the same provider while it is healthy.

**Depends on:** —

---

### PX-08
**Per-provider concurrency limits and queueing**  
`feature` · **P2** · proxy · Size **M** · **N1**

**Evidence**
- Parallel agents (e.g. Claude Code sub-agents) can exceed a provider's concurrency quota and trigger 429 bursts.

**Proposal**
- Optional max concurrent requests per provider; excess requests wait (with timeout) or spill to the next provider.

**Acceptance criteria**
- [ ] e2e: with limit 2, a third concurrent request spills over.
- [ ] Queue wait time appears in the inspector.

**Depends on:** —

---

### PX-09
**Response cache for identical non-streaming requests**  
`feature` · **P3** · proxy · Size **M** · **N1**

**Evidence**
- Tools such as title generators and lint helpers send identical small requests repeatedly.

**Proposal**
- Opt-in per app: cache non-streaming responses keyed by a hash of (provider, model, body) for a short TTL, size-capped LRU, never for requests with tools or temperature > 0 unless forced.

**Acceptance criteria**
- [ ] Cache hits are marked in logs and cost 0.
- [ ] Disabled by default.

**Depends on:** —

---

### PX-10
**Request/response hooks (transform scripts)**  
`feature` · **P3** · proxy, extensibility · Size **L** · **N1**

**Evidence**
- Users patch headers/bodies with `localProxyRequestOverrides` (static JSON only).

**Proposal**
- Sandboxed QuickJS hooks (reuse the `usage_script` runtime limits) that can modify the outbound request and inspect the response; per provider, with a test console.

**Acceptance criteria**
- [ ] Hooks run with the same 32 MB / 10 s limits as usage scripts.
- [ ] A failing hook falls back to the unmodified request and logs an activity event.

**Depends on:** SEC-06

---

### PX-11
**Native OpenAI Responses API passthrough for Claude-format clients**  
`feature` · **P3** · proxy · Size **L** · **N1**

**Evidence**
- Claude-format → Responses conversion exists for Codex but not as a generic provider format; some vendors expose only `/v1/responses`.

**Proposal**
- Add `openai_responses` as an api format for Claude providers using the existing `transform_responses.rs` / `streaming_responses.rs` paths, with tool-call and thinking mapping.

**Acceptance criteria**
- [ ] e2e scenarios for text, tool use and streaming.

**Depends on:** —

---

### PX-12
**Proxy metrics endpoint (Prometheus/OpenMetrics)**  
`feature` · **P3** · proxy, ops · Size **S** · **N1**

**Evidence**
- No machine-readable metrics; power users scrape the UI.

**Proposal**
- Optional `/metrics` on the proxy port (loopback only by default): requests, errors, latency histograms, tokens and cost per provider/app, breaker states.

**Acceptance criteria**
- [ ] Off by default; protected by the remote-access token when bound to LAN.
- [ ] Output validates with `promtool check metrics`.

**Depends on:** SEC-08

---

### PX-13
**HTTP/2 and connection pre-warming for upstreams**  
`perf` · **P3** · proxy · Size **M** · **N1**

**Evidence**
- The raw HTTP/1.1 path (`hyper_client.rs`) opens one TCP+TLS connection per concurrent request; first requests pay a TLS handshake.

**Proposal**
- Pre-warm one pooled connection per enabled provider at proxy start and after config changes; evaluate HTTP/2 for upstreams that support it (keeping header-case preservation for HTTP/1.1 ones).

**Acceptance criteria**
- [ ] Time-to-first-byte for the first request after start drops measurably in the e2e harness.

**Depends on:** —

---

### PX-14
**Graceful degradation when every provider is down**  
`feature` · **P2** · proxy · Size **S** · **N1**

**Evidence**
- `AllProvidersCircuitOpen` returns an error immediately; CLIs show a generic failure.

**Proposal**
- Return a protocol-correct error message that names the next probe time and the providers tried; optionally fall back to an 'emergency' provider that ignores breakers.

**Acceptance criteria**
- [ ] Claude/Codex/Gemini clients display the message text.
- [ ] Emergency provider is opt-in.

**Depends on:** —

---

## N2 · Cost & observability

### CO-01
**Budgets with alerts and soft/hard enforcement**  
`feature` · **P1** · usage · Size **M** · **N2**

**Evidence**
- FEAT-02 added per-provider daily/monthly limits that block requests; there are no app-wide or monthly totals and no early warnings.

**Proposal**
- Budgets at app, provider and global scope with thresholds (50/80/100%); actions: notify (activity + OS notification), throttle, or block.
- Show remaining budget in the tray menu.

**Acceptance criteria**
- [ ] Crossing a threshold records one activity event per period.
- [ ] Hard budgets block with the existing `ProviderLimitExceeded` error code.

**Depends on:** FEAT-02, FEAT-15

---

### CO-02
**Cost forecast for the current month**  
`feature` · **P2** · usage · Size **S** · **N2**

**Evidence**
- The usage dashboard shows spend so far only.

**Proposal**
- Linear + weekday-weighted projection from `usage_daily_rollups`; show forecast vs budget.

**Acceptance criteria**
- [ ] Unit tests with fixture rollups; forecast hidden when fewer than 3 days of data.

**Depends on:** CO-01

---

### CO-03
**Export usage as CSV/JSON**  
`feature` · **P1** · usage · Size **S** · **N2**

**Evidence**
- No export exists (grep finds no CSV writer); users screenshot the dashboard for expense reports.

**Proposal**
- Export the filtered request log or daily rollups as CSV or JSON via the save dialog.

**Acceptance criteria**
- [ ] Columns documented; numbers match the dashboard totals for the same filter.

**Depends on:** —

---

### CO-04
**Per-project cost attribution**  
`feature` · **P2** · usage, profiles · Size **M** · **N2**

**Evidence**
- Usage is attributed to app/provider/model, not to the project being worked on.

**Proposal**
- Tag requests with the active project profile (and the session cwd when the CLI sends it); dashboard breakdown by project.

**Acceptance criteria**
- [ ] Rollups gain a `project_id` dimension (schema bump with migration test).

**Depends on:** FEAT-09

---

### CO-05
**Pricing source of truth from models.dev with diffing**  
`feature` · **P2** · pricing · Size **S** · **N2**

**Evidence**
- `scripts/build-catalog.mjs` only adds missing models; changed prices upstream are never proposed.

**Proposal**
- The Catalog workflow opens a PR with a price diff table when models.dev prices differ from `model_pricing.json`.

**Acceptance criteria**
- [ ] The PR lists old/new prices per model; no automatic overwrite of existing rows.

**Depends on:** FEAT-08

---

### CO-06
**Token usage for subscription (non-metered) providers**  
`feature` · **P3** · usage · Size **M** · **N2**

**Evidence**
- Subscription plans (Claude Pro/Max, Copilot) show $0 cost, hiding how close users are to plan limits.

**Proposal**
- Show tokens and request counts against configurable plan quotas (5-hour windows, weekly caps) with a progress meter.

**Acceptance criteria**
- [ ] Quota windows are configurable per provider and reset correctly across DST changes.

**Depends on:** —

---

### CO-07
**Usage webhooks**  
`feature` · **P3** · usage, integrations · Size **S** · **N2**

**Evidence**
- No outbound integration exists (no webhook code).

**Proposal**
- POST JSON to a user URL on budget thresholds, breaker trips and daily summaries; HMAC-signed, retried with backoff.

**Acceptance criteria**
- [ ] Secrets stored in the keychain.
- [ ] Delivery failures appear in the activity center.

**Depends on:** FEAT-06, FEAT-15

---

### CO-08
**Daily/weekly usage digest**  
`feature` · **P3** · usage · Size **S** · **N2**

**Evidence**
- Users have to open the dashboard to see spend.

**Proposal**
- Optional OS notification or activity entry each morning/Monday with yesterday's/last week's spend, top model and anomalies.

**Acceptance criteria**
- [ ] Digest respects quiet hours and the per-kind notification setting.

**Depends on:** FEAT-15

---

### CO-09
**Anomaly detection on spend and errors**  
`feature` · **P3** · usage · Size **M** · **N2**

**Evidence**
- A misconfigured agent loop can burn budget for hours before anyone notices.

**Proposal**
- Detect spend/request rate > 3σ above the trailing 7-day hourly baseline and error-rate spikes; raise an activity event with a link to the inspector.

**Acceptance criteria**
- [ ] Detector unit-tested on synthetic series; at most one alert per hour per app.

**Depends on:** CO-01

---

### CO-10
**Usage database retention and size controls**  
`feature` · **P2** · usage, database · Size **S** · **N2**

**Evidence**
- `proxy_request_logs` grows unbounded apart from the startup pruning job; large installs report multi-GB databases.

**Proposal**
- Configurable retention (raw logs N days, rollups forever), a 'Storage' panel with table sizes and a vacuum button.

**Acceptance criteria**
- [ ] Retention runs in `run_startup_maintenance` and daily; tests for boundary days.

**Depends on:** —

---

## N3 · Sync, teams, security & reliability

### TS-01
**Conflict-aware sync (three-way merge per record)**  
`feature` · **P1** · sync · Size **L** · **N3**

**Evidence**
- WebDAV/S3 sync replaces the whole database snapshot; concurrent edits on two devices silently lose one side (no conflict handling exists in `sync_protocol.rs`).

**Proposal**
- Keep a per-record change log (updated_at + device id) and merge providers/MCP/skills/prompts/profiles record by record; surface true conflicts in a resolve dialog.

**Acceptance criteria**
- [ ] Test: edit different providers on two devices → both changes survive.
- [ ] Same record edited on both → user picks a side.

**Depends on:** FEAT-07

---

### TS-02
**Background sync with change detection**  
`feature` · **P2** · sync · Size **M** · **N3**

**Evidence**
- Auto-sync uploads on local changes; remote changes are only fetched manually or at startup.

**Proposal**
- Poll the remote manifest hash on an interval (default 10 min, backoff on errors) and apply remote snapshots automatically when there are no local unsynced changes.

**Acceptance criteria**
- [ ] No download when the manifest hash is unchanged.
- [ ] Activity events for applied remote changes.

**Depends on:** TS-01

---

### TS-03
**Team workspaces: shared provider/MCP/skill bundles**  
`feature` · **P2** · teams · Size **L** · **N3**

**Evidence**
- Sharing works one item at a time (deeplinks, project export).

**Proposal**
- A 'team bundle' (signed JSON: providers without secrets, MCP servers, skills, prompts, profiles) hosted on any URL/Git repo; members subscribe and get updates, with per-item local overrides.

**Acceptance criteria**
- [ ] Bundles never contain secrets; members are prompted for keys.
- [ ] Updating a bundle shows a diff before applying.

**Depends on:** FEAT-08, FEAT-09

---

### TS-04
**Git-backed configuration repository**  
`feature` · **P3** · sync · Size **M** · **N3**

**Evidence**
- Some users version their CLI configs in Git manually.

**Proposal**
- Optional export of the (secret-free) configuration to a local Git repo on every change, with readable per-item files; import from a repo.

**Acceptance criteria**
- [ ] Secrets are never written (keychain references or omitted).
- [ ] Round-trip test: export → import yields identical records.

**Depends on:** FEAT-06

---

### TS-05
**Device management for sync**  
`feature` · **P3** · sync · Size **S** · **N3**

**Evidence**
- Sync manifests record a device name but the UI does not list devices.

**Proposal**
- List devices that synced (name, last seen, app version); allow revoking a device's passphrase-derived access by rotating the sync passphrase.

**Acceptance criteria**
- [ ] Rotation re-encrypts the remote snapshot and other devices are prompted for the new passphrase.

**Depends on:** FEAT-07

---

### TS-06
**Encrypted, scheduled local backups to a folder**  
`feature` · **P2** · backup · Size **S** · **N3**

**Evidence**
- DB backups live in `~/.cc-switch/backups` on the same disk.

**Proposal**
- Schedule encrypted backups (FEAT-07 envelope) to a user folder (e.g. an iCloud/Dropbox/NAS path) with retention.

**Acceptance criteria**
- [ ] Restore from such a backup is tested end to end.

**Depends on:** FEAT-07

---

### TS-07
**Provider key rotation helper**  
`feature` · **P2** · security, providers · Size **M** · **N3**

**Evidence**
- Rotating an API key means editing every provider that uses it and re-syncing live configs.

**Proposal**
- 'Rotate key' action: replace a key across all providers that reference it (matched by keychain account or value hash), rewrite live configs, record an activity event.

**Acceptance criteria**
- [ ] Dry-run lists affected providers.
- [ ] Old key is removed from the keychain.

**Depends on:** FEAT-06

---

### TS-08
**Import from other tools**  
`feature` · **P2** · import · Size **M** · **N3**

**Evidence**
- New users re-enter providers they already configured elsewhere (shell env vars, `.env` files, other switchers).

**Proposal**
- Importers for environment variables (`ANTHROPIC_*`, `OPENAI_*`, `GEMINI_*`), `.env` files and the CLIs' own native config, with a preview and de-duplication by base URL + key hash.

**Acceptance criteria**
- [ ] Preview shows what will be created; secrets go straight to the keychain.

**Depends on:** FEAT-06

---

### SR-01
**Per-provider secret scopes and redaction audit**  
`security` · **P1** · security · Size **M** · **N3**

**Evidence**
- Keychain storage covers JSON keys matching a name heuristic (`secrets::is_secret_key`); Codex `config.toml` bearer tokens and usage-script keys inside provider `meta` are not covered (documented in docs/dev/secure-storage.md).

**Proposal**
- Extend protection to TOML strings (`experimental_bearer_token`), `meta.usage_script` credentials, OAuth tokens of managed auth providers and webhook secrets.
- Add a test that scans a fixture DB for any value matching common key patterns after migration.

**Acceptance criteria**
- [ ] Fixture scan finds no plaintext secrets in the DB or settings.json.

**Depends on:** FEAT-06

---

### SR-02
**Threat model and security review of the proxy and deeplinks**  
`security` · **P1** · security · Size **M** · **N3**

**Evidence**
- The proxy can be exposed to the LAN (SEC-08) and deeplinks can create providers and activate projects.

**Proposal**
- Write a STRIDE threat model (docs/dev/threat-model.md), run cargo-fuzz targets for the SSE parser, deeplink parser and TOML/JSON config merges, and fix findings.

**Acceptance criteria**
- [ ] Fuzz targets run in a nightly CI job for 10 min each without crashes.

**Depends on:** —

---

### SR-03
**Signed deeplinks for team distribution**  
`security` · **P2** · deeplinks · Size **S** · **N3**

**Evidence**
- Any web page can open a `ccswitch://` link; the confirmation dialog is the only guard.

**Proposal**
- Optional `sig` parameter verified against trusted keys (team keys from TS-03); verified links show a badge, unverified ones a warning.

**Acceptance criteria**
- [ ] Tampered signed links are rejected with a clear error.

**Depends on:** TS-03

---

### SR-04
**Crash reporting (opt-in, privacy-preserving)**  
`feature` · **P2** · reliability · Size **M** · **N3**

**Evidence**
- Crashes are written to `~/.cc-switch/crash.log`; maintainers rely on users attaching it.

**Proposal**
- Opt-in upload of redacted crash reports (no paths, keys or URLs) to a self-hostable endpoint; 'copy diagnostics' button for issues.

**Acceptance criteria**
- [ ] Off by default; the exact payload is previewable before sending.

**Depends on:** —

---

### SR-05
**Database integrity checks and automatic repair**  
`fix` · **P2** · database · Size **S** · **N3**

**Evidence**
- A corrupted DB currently shows an init error dialog with retry/quit only.

**Proposal**
- Run `PRAGMA quick_check` at startup (background) and on failure offer: restore latest backup, export what is readable, or start fresh.

**Acceptance criteria**
- [ ] Test with a deliberately corrupted DB file.

**Depends on:** FIX-02

---

### SR-06
**Atomic multi-file apply with rollback**  
`fix` · **P2** · safety · Size **M** · **N3**

**Evidence**
- Switching a provider can write several files (settings.json, .claude.json MCP, auth.json); a failure midway leaves a mixed state.

**Proposal**
- Stage all writes, then rename in sequence; on failure roll back from the staged originals; record an activity event.

**Acceptance criteria**
- [ ] Fault-injection test (fail the 2nd write) leaves all files unchanged.

**Depends on:** SEC-04

---

### SR-07
**Resource limits for MCP/skill test runs and usage scripts audit**  
`security` · **P3** · security · Size **S** · **N3**

**Evidence**
- PL-12 will spawn MCP servers; usage scripts already run in QuickJS with limits.

**Proposal**
- Spawn test processes with a minimal environment (no provider keys), a temp cwd, and kill-on-timeout of the whole process group.

**Acceptance criteria**
- [ ] Test: a server that forks children is fully cleaned up.

**Depends on:** PL-12

---

## N4 · Platform & ecosystem

### PL-01
**`cc-switch` companion CLI**  
`feature` · **P1** · cli · Size **L** · **N4**

**Evidence**
- Everything requires the GUI; the FEAT-09 shell hook goes through deeplinks.

**Proposal**
- A small binary (same crate, `--cli` entry or separate bin) talking to the running app over a local socket, or directly to the DB when the app is closed: `list`, `switch <app> <provider>`, `profile activate`, `proxy status`, `usage today`, `hook <shell>`.

**Acceptance criteria**
- [ ] Shell completions for bash/zsh/fish/pwsh.
- [ ] Writes go through the same services as the GUI (no duplicated logic).
- [ ] The shell hook can use the CLI instead of deeplinks (no dialog when `--yes`).

**Depends on:** FEAT-09

---

### PL-02
**Local socket API for automation**  
`feature` · **P2** · api · Size **M** · **N4**

**Evidence**
- Scripts can only drive the app through deeplinks.

**Proposal**
- Authenticated JSON-RPC over a Unix socket / named pipe (token in the keychain) exposing read APIs and a vetted set of mutations; used by PL-01.

**Acceptance criteria**
- [ ] Socket file is user-only (0600 / pipe ACL).
- [ ] Mutations emit the same events as the UI.

**Depends on:** FEAT-06

---

### PL-03
**VS Code / JetBrains extension**  
`feature` · **P3** · integrations · Size **L** · **N4**

**Evidence**
- Developers switch providers inside the editor via a terminal.

**Proposal**
- Thin extensions using PL-02: status bar with current provider/project, quick switch, open inspector.

**Acceptance criteria**
- [ ] Extensions published to the marketplaces; no secrets handled by the extension.

**Depends on:** PL-02

---

### PL-04
**Raycast / Alfred / PowerToys Run commands**  
`feature` · **P3** · integrations · Size **S** · **N4**

**Evidence**
- Quick switching is limited to the tray menu.

**Proposal**
- Script commands for the launchers built on PL-01.

**Acceptance criteria**
- [ ] Documented in the user manual with install steps.

**Depends on:** PL-01

---

### PL-05
**Plugin system for new apps and provider formats**  
`feature` · **P3** · extensibility · Size **L** · **N4**

**Evidence**
- Adding an app means changing `app_adapter.rs`, MCP targets, presets and UI (see docs/dev/adding-an-app.md).

**Proposal**
- Declarative app plugins (JSON + optional QuickJS) describing config paths, live-config templates, MCP format and session parsing; loaded from `~/.cc-switch/plugins` with a signature check for catalog-distributed ones.

**Acceptance criteria**
- [ ] A sample plugin adds a fictional app with providers + MCP without Rust changes.
- [ ] Plugins cannot touch files outside their declared paths.

**Depends on:** REF-01, FEAT-08

---

### PL-06
**Support more AI CLIs (Qwen Code, Crush, Kimi CLI, Cursor CLI…)**  
`feature` · **P2** · apps · Size **L** · **N4**

**Evidence**
- 8 apps are supported; users request more CLIs regularly.

**Proposal**
- Add apps via the adapter registry (or PL-05 once available), starting with the most requested in issues; each with presets, MCP target and session parser where possible.

**Acceptance criteria**
- [ ] Each new app passes the MCP round-trip test (FEAT-11) and has a manual page in all locales.

**Depends on:** PL-05 (soft)

---

### PL-07
**Local model providers: Ollama / LM Studio / llama.cpp discovery**  
`feature` · **P2** · providers · Size **M** · **N4**

**Evidence**
- Local runtimes are only configurable as generic custom providers.

**Proposal**
- Detect running local servers (default ports), list their models, and create providers with one click; health probe treats them as zero-cost.

**Acceptance criteria**
- [ ] Detection never blocks startup (timeouts < 300 ms).
- [ ] Works with the proxy's format conversion for Claude clients.

**Depends on:** —

---

### PL-08
**Flatpak and AUR/Homebrew/winget packages**  
`chore` · **P2** · packaging · Size **M** · **N4**

**Evidence**
- `flatpak/` contains a manifest with a status note; no official AUR, Homebrew cask or winget entries are maintained.

**Proposal**
- Publish to Flathub; add release-workflow jobs that open PRs to the Homebrew cask, winget-pkgs and AUR on stable tags.

**Acceptance criteria**
- [ ] Each channel installs the latest stable within 48 h of a release.

**Depends on:** NX-02

---

### PL-09
**Portable mode hardening and USB profile**  
`feature` · **P3** · packaging · Size **S** · **N4**

**Evidence**
- A Windows portable zip exists; data still defaults to the user profile unless overridden.

**Proposal**
- Detect a `portable` marker next to the executable and keep all data (DB, settings, trash, catalog cache) beside it; keychain disabled with a clear notice.

**Acceptance criteria**
- [ ] Portable mode test on Windows CI leaves no files in `%USERPROFILE%`.

**Depends on:** —

---

### PL-10
**Auto-update with delta packages and rollback**  
`feature` · **P3** · release · Size **L** · **N4**

**Evidence**
- Updates download full installers; a broken update can only be fixed by reinstalling.

**Proposal**
- Evaluate binary diffs for the updater artifacts; keep the previous version for one-click rollback on macOS/Windows.

**Acceptance criteria**
- [ ] Rollback restores the previous binary and refuses DB schemas it cannot read (FIX-02 path).

**Depends on:** FEAT-17

---

### PL-11
**Linux ARM64 and Windows ARM64 parity in CI**  
`test` · **P2** · ci · Size **S** · **N4**

**Evidence**
- Release builds exist for ARM64 but CI tests run on x86_64 only.

**Proposal**
- Add ARM64 runners (ubuntu-24.04-arm, windows-11-arm) to the test matrix (Rust tests only).

**Acceptance criteria**
- [ ] ARM64 legs are required checks.

**Depends on:** —

---

### PL-12
**MCP server registry browser with health checks**  
`feature` · **P2** · mcp · Size **M** · **N4**

**Evidence**
- MCP servers come from presets or deeplinks; there is no way to check that a configured server actually starts.

**Proposal**
- Browse an MCP registry (catalog-distributed list); 'Test' launches stdio servers in a sandboxed temp dir / pings http servers and lists their tools.

**Acceptance criteria**
- [ ] Test times out after 10 s and kills the process tree.
- [ ] Results are cached and shown as a status badge.

**Depends on:** FEAT-08, FEAT-11

---

### PL-13
**Skills update checker**  
`feature` · **P3** · skills · Size **S** · **N4**

**Evidence**
- Installed skills record a content hash but there is no update check against their source repo.

**Proposal**
- Periodically compare installed skills with the repo HEAD; show 'update available' with a diff and one-click update.

**Acceptance criteria**
- [ ] Network failures are silent; respects the catalog auto-update setting.

**Depends on:** —

---

### PL-14
**Prompt library with versions and variables**  
`feature` · **P2** · prompts · Size **M** · **N4**

**Evidence**
- Prompts are single texts per app; edits overwrite history.

**Proposal**
- Version history per prompt with diff/restore; `{{variables}}` filled at activation time; tags and search.

**Acceptance criteria**
- [ ] Restoring a version rewrites the live prompt file atomically.
- [ ] Schema bump with migration test.

**Depends on:** —

---

## N5 · UX, accessibility & sessions

### UX-01
**Command palette (Ctrl/Cmd+K)**  
`feature` · **P1** · ui · Size **M** · **N5**

**Evidence**
- Navigation is mouse-driven; only a few shortcuts exist (`useViewNavigation`: Ctrl/Cmd+, and Escape).

**Proposal**
- A palette listing actions (switch provider per app, activate project, open views, toggle proxy, copy hook…) with fuzzy search, built on the existing `ui/command.tsx`.

**Acceptance criteria**
- [ ] Every top-level view and the most common actions are reachable from the palette.
- [ ] Fully keyboard operable, screen-reader labelled.

**Depends on:** —

---

### UX-02
**First-run onboarding wizard**  
`feature` · **P2** · ui · Size **M** · **N5**

**Evidence**
- New users land on an empty provider list; import/detection features are spread across views.

**Proposal**
- Wizard: detect installed CLIs, import existing configs (TS-08), choose language/theme, optional keychain and sync setup.

**Acceptance criteria**
- [ ] Skippable and re-runnable from Settings.
- [ ] Completes without network access.

**Depends on:** TS-08

---

### UX-03
**Accessibility audit (WCAG 2.2 AA)**  
`fix` · **P1** · a11y · Size **M** · **N5**

**Evidence**
- 24 `jsx-a11y/control-has-associated-label` and other a11y lint warnings remain; no screen-reader test pass has been done.

**Proposal**
- Fix lint findings, test VoiceOver/NVDA flows (switch provider, add provider, proxy toggle), ensure focus order and visible focus rings, check colour contrast in both themes.

**Acceptance criteria**
- [ ] axe-core run in component tests reports no serious violations.
- [ ] Manual screen-reader checklist recorded in docs/dev.

**Depends on:** NX-06

---

### UX-04
**Provider health and status at a glance**  
`feature` · **P2** · ui · Size **S** · **N5**

**Evidence**
- Breaker state and health probe results are shown only in the failover queue.

**Proposal**
- Status dot on every provider card (healthy / degraded / open / rate limited until…), with tooltip details.

**Acceptance criteria**
- [ ] States update via the proxy-state event without polling.

**Depends on:** FEAT-03, PX-01

---

### UX-05
**Bulk actions on providers**  
`feature` · **P3** · ui · Size **S** · **N5**

**Evidence**
- Deleting, tagging or adding many providers to the failover queue is one-by-one.

**Proposal**
- Multi-select with delete (to trash), add/remove failover, export, tag.

**Acceptance criteria**
- [ ] Bulk delete is undoable as one action.

**Depends on:** FEAT-16

---

### UX-06
**Tags and search across providers, MCP, skills, prompts**  
`feature` · **P3** · ui · Size **M** · **N5**

**Evidence**
- Large setups (dozens of providers) have no filtering beyond the app tabs.

**Proposal**
- Free-form tags on providers/MCP/skills/prompts; a global search box with tag filters.

**Acceptance criteria**
- [ ] Search returns results in < 50 ms for 1,000 items (benchmark).

**Depends on:** —

---

### UX-07
**Diff view before writing live configs**  
`feature` · **P2** · ui, safety · Size **M** · **N5**

**Evidence**
- Switching providers rewrites CLI config files without showing what changes.

**Proposal**
- Optional 'review changes' mode showing a per-file diff (secrets masked) before applying a switch, project activation or common-config edit.

**Acceptance criteria**
- [ ] Diff uses the same writer as the real apply (no drift).
- [ ] Off by default; remembered per action.

**Depends on:** —

---

### UX-08
**Live-config drift detection**  
`feature` · **P2** · safety · Size **M** · **N5**

**Evidence**
- If a user edits `~/.claude/settings.json` by hand, CC Switch only notices on the next switch.

**Proposal**
- Watch live config files (notify crate, debounced); when they diverge from the expected state, show a banner with 'keep mine' (import into the provider) or 'restore'.

**Acceptance criteria**
- [ ] No false positives from CC Switch's own writes (write-generation tracking).

**Depends on:** —

---

### UX-09
**Tray menu redesign**  
`feature` · **P3** · ui · Size **S** · **N5**

**Evidence**
- The tray lists providers per app but not projects, budgets or proxy status in one place.

**Proposal**
- Sections: current project, per-app provider submenus, proxy on/off with status, today's spend, quick 'open inspector'.

**Acceptance criteria**
- [ ] Tray rebuilds on events only (no polling).
- [ ] Localized in all 5 languages.

**Depends on:** CO-01

---

### UX-10
**Theming: high-contrast and custom accent colours**  
`feature` · **P3** · ui · Size **S** · **N5**

**Evidence**
- Light/dark/system themes only.

**Proposal**
- High-contrast theme and an accent colour picker stored in settings.

**Acceptance criteria**
- [ ] Contrast ratios ≥ 7:1 in high-contrast mode (automated check).

**Depends on:** —

---

### UX-11
**Session manager: full-text search across all sessions**  
`feature` · **P2** · sessions · Size **M** · **N5**

**Evidence**
- Search covers titles/summaries; message content search loads one session at a time.

**Proposal**
- Build a FlexSearch/SQLite FTS5 index of message text alongside `session_index` (FEAT-05), updated incrementally.

**Acceptance criteria**
- [ ] Searching 1,000 sessions returns in < 200 ms warm.
- [ ] Index respects masking and can be disabled.

**Depends on:** FEAT-05

---

### UX-12
**Session export to Markdown/HTML**  
`feature` · **P3** · sessions · Size **S** · **N5**

**Evidence**
- Sessions can be copied message by message only.

**Proposal**
- Export a session as Markdown or a self-contained HTML file with masking applied.

**Acceptance criteria**
- [ ] Export of a 5 MB session completes in < 2 s.

**Depends on:** FEAT-05

---

### UX-13
**Session analytics: tokens and cost per session**  
`feature` · **P3** · sessions, usage · Size **M** · **N5**

**Evidence**
- Usage and sessions are separate views.

**Proposal**
- Link proxied requests to sessions (session id header / cwd + time window) and show cost per session in the session list.

**Acceptance criteria**
- [ ] Attribution accuracy documented; unmatched requests are not guessed.

**Depends on:** CO-04

---

### UX-14
**Localization: French, Spanish, Korean, Brazilian Portuguese**  
`feature` · **P3** · i18n · Size **M** · **N5**

**Evidence**
- Five locales exist (en, zh, zh-TW, ja, de).

**Proposal**
- Add fr, es, ko, pt-BR with the FEAT-14 process (machine draft + review + parity check) and translated manuals for the getting-started section.

**Acceptance criteria**
- [ ] Parity check passes for each new locale.
- [ ] System locale auto-selection covers them.

**Depends on:** NX-12

---

### UX-15
**Undo for more destructive actions**  
`feature` · **P2** · ui · Size **S** · **N5**

**Evidence**
- FEAT-16 covers provider and MCP deletion; deleting prompts, skills, profiles and universal providers is still immediate.

**Proposal**
- Extend the trash to prompts, skills (including their files), profiles and universal providers.

**Acceptance criteria**
- [ ] Each kind restores fully, including live files, with a test.

**Depends on:** FEAT-16

---

### UX-16
**Settings search and reorganisation**  
`feature` · **P3** · ui · Size **S** · **N5**

**Evidence**
- Settings grew to five tabs and many accordions; features are hard to find.

**Proposal**
- Searchable settings (filter by label/description) and deep links to individual settings from other views.

**Acceptance criteria**
- [ ] Every setting is reachable by search in all locales.

**Depends on:** —

---
