# Phase 2 roadmap status

Snapshot of where each ticket in [tickets.md](tickets.md) stands on branch `claude/nifty-feynman-s6le9x`. "Needs first CI run" means the code and workflow are in place but the job has not run on GitHub yet; "pending owner" means it needs accounts, secrets or people only the repository owner has.

| Ticket | Title | Status | Notes |
|---|---|---|---|
| NX-01 | Stream request JSON into the upstream socket (PRX-11 follow-up) | Done | A 50 MB request now peaks at ~1.15x the body (was 3.05x), for 1 and 3 attempts; inbound parsing streamed too (ADR-0013, `docs/dev/performance.md`). SSE response conversion: 1.76x of passthrough (ADR-0012). |
| NX-02 | Activate Windows/Linux signing and verify a signed release (QA-09 follow-up) | Done (activation pending owner) | Workflow steps are in place; signing secrets must be added by the repository owner and a signed release verified. |
| NX-03 | Ship a preset through the remote catalog end-to-end (FEAT-08 follow-up) | Done (activation pending owner) | Needs the owner to publish a preset through the remote catalog. |
| NX-04 | Drop the legacy `enabled_<app>` columns (REF-02 phase 2) | Done |  |
| NX-05 | Move the remaining 209 hand-written invokes onto generated bindings (REF-04 phase 2) | Done | No raw `invoke("…")` left in `src/`; ESLint rejects new ones. COMMAND_NAMES camelCase bug fixed. |
| NX-06 | Fix the 47 remaining lint warnings and make warnings fatal | Done |  |
| NX-07 | Ratchet frontend coverage from 61% to 70% lines | Done |  |
| NX-08 | Split the five largest Rust modules | Done |  |
| NX-09 | Split `providerConfig/toml.ts` and the large preset files | Done |  |
| NX-10 | Run macOS clippy and the keychain integration test in CI | Done (needs first CI run) | macOS leg runs clippy and the keychain round-trip; the new `keychain-linux` job is not yet part of the required check until it has run green. |
| NX-11 | Remove the stray `/nonexistent` test artifact and guard tests against root writes | Done |  |
| NX-12 | Native-speaker review of German and new locale QA process | Pending owner | Needs native-speaker reviewers (German and the new fr/es/ko/pt-BR locales). |
| PX-01 | Honor `Retry-After` and rate-limit headers in failover | Done |  |
| PX-02 | Rule-based model routing | Done |  |
| PX-03 | Request inspector: live log of proxied requests | Done |  |
| PX-04 | Replay a logged request against another provider | Done |  |
| PX-05 | Provider A/B and shadow testing | Done |  |
| PX-06 | Latency-aware and weighted load balancing | Done |  |
| PX-07 | Prompt-cache aware sticky routing | Done |  |
| PX-08 | Per-provider concurrency limits and queueing | Done |  |
| PX-09 | Response cache for identical non-streaming requests | Done |  |
| PX-10 | Request/response hooks (transform scripts) | Done |  |
| PX-11 | Native OpenAI Responses API passthrough for Claude-format clients | Done |  |
| PX-12 | Proxy metrics endpoint (Prometheus/OpenMetrics) | Done | Rules in `integrations/prometheus/`; CI runs `promtool check rules`, `test rules` and `check metrics`. |
| PX-13 | HTTP/2 and connection pre-warming for upstreams | Done |  |
| PX-14 | Graceful degradation when every provider is down | Done |  |
| CO-01 | Budgets with alerts and soft/hard enforcement | Done |  |
| CO-02 | Cost forecast for the current month | Done |  |
| CO-03 | Export usage as CSV/JSON | Done |  |
| CO-04 | Per-project cost attribution | Done |  |
| CO-05 | Pricing source of truth from models.dev with diffing | Done |  |
| CO-06 | Token usage for subscription (non-metered) providers | Done |  |
| CO-07 | Usage webhooks | Done |  |
| CO-08 | Daily/weekly usage digest | Done |  |
| CO-09 | Anomaly detection on spend and errors | Done |  |
| CO-10 | Usage database retention and size controls | Done |  |
| TS-01 | Conflict-aware sync (three-way merge per record) | Done |  |
| TS-02 | Background sync with change detection | Done |  |
| TS-03 | Team workspaces: shared provider/MCP/skill bundles | Done |  |
| TS-04 | Git-backed configuration repository | Done |  |
| TS-05 | Device management for sync | Done |  |
| TS-06 | Encrypted, scheduled local backups to a folder | Done |  |
| TS-07 | Provider key rotation helper | Done |  |
| TS-08 | Import from other tools | Done |  |
| PL-01 | `cc-switch` companion CLI | Done | Standalone CLI binaries are built in the release workflow; the macOS binary is not notarized. |
| PL-02 | Local socket API for automation | Done |  |
| PL-03 | VS Code / JetBrains extension | Done (publishing pending owner) | VS Code extension in `integrations/vscode/`; Marketplace / Open VSX publishing needs a publisher account. No JetBrains plugin. |
| PL-04 | Raycast / Alfred / PowerToys Run commands | Done |  |
| PL-05 | Plugin system for new apps and provider formats | Done | Data-only plugins. Signature checks for catalog-distributed plugins and usage-script templates as a plugin kind are not done. |
| PL-06 | Support more AI CLIs (Qwen Code, Crush, Kimi CLI, Cursor CLI…) | Done | Qwen Code and Crush via declarative specs (providers, switching, MCP); no proxy/session/skills support for them. Config formats documented as assumptions in the manual. |
| PL-07 | Local model providers: Ollama / LM Studio / llama.cpp discovery | Done |  |
| PL-08 | Flatpak and AUR/Homebrew/winget packages | Done (submission pending owner) | Manifests generated from releases; store/package-manager submission needs maintainer accounts (`packaging/README.md`). |
| PL-09 | Portable mode hardening and USB profile | Done |  |
| PL-10 | Auto-update with delta packages and rollback | Done | Rollback to the previous version; no delta updates because the Tauri v2 updater has none (ADR-0011). Linux deb/rpm not covered. |
| PL-11 | Linux ARM64 and Windows ARM64 parity in CI | Done (needs first CI run) | ARM64 Linux/Windows legs added to `rust-cross`. |
| PL-12 | MCP server registry browser with health checks | Done |  |
| PL-13 | Skills update checker | Done |  |
| PL-14 | Prompt library with versions and variables | Done | Version history, diff and restore (schema v24). Prompt variables, tags and search from the proposal are not done. |
| UX-01 | Command palette (Ctrl/Cmd+K) | Done |  |
| UX-02 | First-run onboarding wizard | Done |  |
| UX-03 | Accessibility audit (WCAG 2.2 AA) | Done (manual pass pending) | Automated a11y checks are in place; a manual screen-reader pass needs a human. |
| UX-04 | Provider health and status at a glance | Done |  |
| UX-05 | Bulk actions on providers | Done |  |
| UX-06 | Tags and search across providers, MCP, skills, prompts | Done |  |
| UX-07 | Diff view before writing live configs | Done |  |
| UX-08 | Live-config drift detection | Done |  |
| UX-09 | Tray menu redesign | Done |  |
| UX-10 | Theming: high-contrast and custom accent colours | Done |  |
| UX-11 | Session manager: full-text search across all sessions | Done |  |
| UX-12 | Session export to Markdown/HTML | Done |  |
| UX-13 | Session analytics: tokens and cost per session | Done |  |
| UX-14 | Localization: French, Spanish, Korean, Brazilian Portuguese | Done (review pending) | All keys hand-translated; native-speaker review tracked in NX-12. |
| UX-15 | Undo for more destructive actions | Done |  |
| UX-16 | Settings search and reorganisation | Done |  |
| SR-01 | Per-provider secret scopes and redaction audit | Done |  |
| SR-02 | Threat model and security review of the proxy and deeplinks | Done (needs first CI run) | Fuzz targets and nightly workflow added; real libFuzzer runs need nightly Rust in CI. |
| SR-03 | Signed deeplinks for team distribution | Done |  |
| SR-04 | Crash reporting (opt-in, privacy-preserving) | Done |  |
| SR-05 | Database integrity checks and automatic repair | Done |  |
| SR-06 | Atomic multi-file apply with rollback | Done |  |
| SR-07 | Resource limits for MCP/skill test runs and usage scripts audit | Done |  |
| DX-01 | Developer setup script and devcontainer | Done |  |
| DX-02 | Faster CI: shared Rust cache and split jobs | Done |  |
| DX-03 | Storybook (or Ladle) for UI components | Done | Ladle workshop with 11 stories; visual snapshot tests are not done. |
| DX-04 | End-to-end UI tests with tauri-driver/WebdriverIO | Done (needs first CI run) | tauri-driver + WebdriverIO scaffolding with 3 smoke specs; never run locally (needs a display and WebKitWebDriver). |
| DX-05 | Benchmark suite in CI | Done |  |
| DX-06 | Architecture decision records | Done |  |
| DX-07 | User manual: proxy, security and sync chapters | Done |  |
| DX-08 | Public changelog site and release notes automation | Done |  |
| DX-09 | Error-code catalogue in the UI | Done |  |

Schema version after phase 2: 24 (v19 project id … v23 session full-text search, v24 prompt versions).
