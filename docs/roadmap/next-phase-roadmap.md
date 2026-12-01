# CC Switch — Next-Phase Roadmap & Ticket Backlog

> Baseline: `v3.17.0` + 10 commits (HEAD `613fef7`, Grok Build support landed).
> Line references are against that commit and will drift; treat them as starting points.
> Size: **S** < 1 day · **M** 1–3 days · **L** 3–8 days · **XL** > 8 days (split before starting).
> Priority: **P0** ship ASAP (hotfix) · **P1** this phase · **P2** this phase if capacity · **P3** later.

---

## 0. Why this roadmap looks the way it does

Signals from the code and the last six releases (3.16.1 → 3.17.0, ~103 "Fixed" entries):

| Churn source | Share of fixes | Root cause in code |
|---|---|---|
| Proxy protocol bridges (esp. Codex Responses↔Chat/Anthropic) | ~35% | Pairwise converters with no shared intermediate form; `transform_*.rs` + `streaming_*.rs` ≈ 12.5k lines; stop-reason mapping written 6×; SSE parsing re-implemented 8× |
| Takeover / live-config writes / common-config | ~20% | `services/proxy.rs` (7.2k lines) hand-writes takeover per app; no app adapter abstraction (37 `match app_type` sites) |
| Usage & quota accounting | ~15% | Pricing seed + repair inline in `schema.rs`; costs stored as `TEXT`; per-vendor quota code |
| Codex OAuth / identity | ~8% | — |
| Windows/Linux platform quirks | ~8% | Two separate terminal-launch implementations; session resume macOS-only |
| UI polish | ~12% | God components (ProviderForm 2.6k lines, 95 `appId ===` branches) |

On top of that, "Added/Changed" is dominated by **preset/sponsor edits** that require a full release each time (one vendor is hand-copied into up to 7 preset files; drift already visible).

**Not worth a ticket:** a blanket "remove all `.unwrap()`" sweep. Of ~1,244 unwraps, only ~45 are in production paths and most are on constant regexes or checked invariants. There is no `.lock().unwrap()` in production code. The few real ones are in FIX-07.

### Phase plan

| Phase | Target | Theme | Exit criteria |
|---|---|---|---|
| **Phase 0** | `v3.17.1` (≈1 week) | Security & correctness hotfixes | All P0 SEC tickets merged; no known path for a malicious archive/script/LAN client to cause damage |
| **Phase 1** | `v3.18.0` (≈3–4 weeks) | Guardrails & foundations: lint, CI checks, typed errors, DB hardening, golden tests | CI blocks i18n drift, lint violations and bridge regressions; proxy hot path no longer serialises on a single SQLite mutex |
| **Phase 2** | `v3.19.0` (≈5–6 weeks) | Core refactors: app adapter, protocol IR, god-file splits, preset registry, frontend decomposition | `services/proxy.rs`, `forwarder.rs`, `ProviderForm.tsx` each < 1,200 prod lines; adding a new app/vendor touches ≤ 3 files |
| **Phase 3** | `v3.20.0+` (rolling) | Features: budgets, cross-platform sessions, remote presets, parity, keychain, CLI | Per-feature acceptance criteria below |

Phase 3 quick wins that don't depend on Phase 2 (FEAT-01 budgets, FEAT-11 Grok parity, FEAT-03 session masking) can start in parallel with Phase 1/2.

### Dependency graph (critical path)

```
INFRA-09 golden corpus ──► REF-13 ProtocolBridge/IR ──► (fewer bridge fixes)
REF-10 AppLiveAdapter ──► REF-11 split proxy.rs ──► FEAT-09 proxy for OpenCode/OpenClaw/Hermes
REF-14 split misc.rs / unify terminal ──► FEAT-02 cross-platform session resume
REF-18 vendor registry ──► FEAT-05 remote signed preset feed
REF-02 tauri-specta ──► REF-24 typed settingsConfig
REF-04 DB WAL/pool ──► REF-17 async service layer
REF-01 typed errors ──► FEAT-13 CLI/headless
```

---

## Follow-ups discovered during implementation

| ID | Title | Type | Pri | Size |
|---|---|---|---|---|
| DEP-01 ✅ | Upgrade rusqlite to ≥0.41 (bundled SQLite CVE, RUSTSEC-2026-0459; MSRV 1.89) — now rusqlite 0.43 / libsqlite3-sys 0.40 (`fallible_uint` keeps usize conversions); hooks return `Result`, and a failed import-authorizer install now aborts the import; deny ignore removed; `rust-version` 1.89 | security | P1 | M |
| DEP-02 🟡 | Upgrade `zip` to a fixed major and drop the deny.toml ignores — direct dep now 9.9 (all six advisories patched); ignores remain only for zip 4.x inside tauri-plugin-updater. Re-checked 2026-12-01: tauri-plugin-updater 2.14.1 moved to `zip = "^9"`, but it requires `tauri ^2.12` and we are on 2.10.3; `cargo update -p tauri-plugin-updater --precise 2.14.1` pulls tauri 2.12.7, wry 0.54→0.57, tao 0.34→0.37, tray-icon 0.21→0.25, webview2-com 0.38→0.39 and tauri-build/codegen/macros 2.7, and `@tauri-apps/api` (2.8.0) would need the matching minor. That is a framework upgrade needing a macOS/Windows smoke test and an ACL regeneration, so it should be its own ticket; the ignores stay until then (the advisories are in extract/AES/stream paths the updater does not use for our signed bundles) | security | P2 | S |
| DEP-03 ✅ | Upgrade i18next to ≥26.3.4 (deepExtend advisory, moderate) — now 26.7.2; react-i18next 16 peer satisfied | security | P3 | S |
| DEP-05 ✅ | Clear high/critical `pnpm audit` findings in the dev toolchain: vite 7.3.8, postcss 8.5.34, vitest 3.2.7 (+ coverage-v8 3.2.7), transitive rollup/nanoid/picomatch/ws/form-data/browserslist/source-map-js refreshed, `tinypool` overridden to ^2.1.2 (prototype-pollution RCE). `pnpm audit --audit-level high` is clean | security | P1 | S |
| DEP-04 🟡 | Ratchet ESLint warnings down from 309 (start with `exhaustive-deps`, `no-explicit-any`) — now 173: all `no-unused-vars`, `no-empty` and `no-empty-pattern` warnings fixed, and the jsx-a11y rules that its recommended preset leaves off (the deprecated `label-has-for`, `control-has-associated-label`, `anchor-ambiguous-text`) are no longer force-enabled; most of what remains is `no-explicit-any` (122). Later: `providerConfigUtils`, `tomlUtils`, App.tsx panel refs / drag styles and `UsageScriptModal` credentials were typed; ratchet now 93 → 82 (REF-24 settings accessors) → 75 (endpoint-candidate extraction in AddProviderDialog takes `unknown` and accepts only strings; Grok Build TOML tests use a typed view) → 69 (DailyMemoryPanel: the delete icons were click-only `div`s nested inside the row buttons, so keyboard users could open a file but never delete one. They are now sibling `<button>`s labelled `common.delete` that show on hover or keyboard focus, and the memory-directory link is a button; covered by new tests) → 64 (REF-24: OpenCode/OpenClaw/Hermes/Gemini form hooks use the generated settings types) → 55 (REF-24: `Provider.settingsConfig` is `unknown`-valued; preset tests, Codex auth presets and `useCustomEndpoints` lost their `any`) → 17: the `catch (e: any)` blocks in McpFormModal / UsageScriptModal / MCP schema take `unknown`, prettier plugins use the `Plugin` type, `parseSmartMcpJson` returns `Record<string, unknown>`, the usage-script `body` is `unknown`, the trend-chart tooltip is typed; `exhaustive-deps` fixed where the added dependency is stable or the memo was missing (SessionManagerPage's `sessions` array is memoised, OMO built-in agent keys and the slim file reader, `t`, a ref, an unused `selectedPresetId` dep); the two shadcn headings render `children` explicitly; click-only wrappers that only stop propagation are `role="presentation"`; the models.dev rows (`role=button`) are focusable and toggle on Enter/Space; the workspace path link is a `<button>`; the two control-character regexes (TOML escaping, model-name sanitising) are intentional and carry a justified disable. `lint:ci` cap is 17. Left on purpose: 5 `no-autofocus` (dialogs and search boxes that should take focus), 5 `exhaustive-deps` that are deliberate run-once / on-open effects (CodeMirror init in JsonEditor / MarkdownEditor, McpWizardModal reset on open, EditProviderDialog keyed by provider id), `McpServer`'s legacy `[key: string]: any` index (changing it to `unknown` breaks ~10 call sites in MCP UI and API), 2 combobox `aria-controls` (Radix's PopoverTrigger sets it at runtime; adding a static one would override it), the Copilot avatar `onError` (lint false positive), the scrollable `<pre tabIndex=0>` in the deep-link prompt preview (keyboard scrolling) and the EndpointSpeedTest row click (the row contains its own delete button, so making the row a button would nest interactive elements; needs a layout change) | infra | P2 | M |
| TEST-01 ✅ | `export_sql_returns_error_for_invalid_path` fails when tests run as root (`/nonexistent` is creatable) — now uses a regular file as the parent; the full suite runs with no `--skip` | test | P3 | S |

## Ticket index

| ID | Title | Type | Pri | Size | Phase |
|---|---|---|---|---|---|
| SEC-01 ✅ | Zip-slip in skill archive extraction | fix/security | P0 | S | 0 |
| SEC-02 ✅ | Require auth when proxy listens on non-loopback | fix/security | P0 | M | 0 |
| SEC-03 ✅ | Sandbox usage scripts (timeout, memory, blocking) | fix/security | P0 | S | 0 |
| SEC-04 ✅ | API key written to world-readable predictable temp file | fix/security | P1 | S | 0 |
| SEC-05 ✅ | Shell injection via session `cwd` / custom terminal template | fix/security | P1 | S | 0 |
| SEC-06 ✅ | `open_external` scheme allowlist | fix/security | P2 | S | 0 |
| SEC-07 ✅ | Deep-link MCP stdio import: mandatory confirmation | fix/security | P2 | S | 0 |
| FIX-01 ✅ | Missing i18n keys leak Chinese fallbacks into en/ja | fix | P1 | S | 0 |
| FIX-02 ✅ | zh-TW locale missing 30 keys / 2 stale | fix | P1 | S | 0 |
| FIX-03 ✅ | Two `useProxyStatus` hooks fight over one query key | fix | P1 | S | 0 |
| FIX-04 ✅ | OpenClaw "Kimi For Coding" base URL drift | fix | P1 | S | 0 |
| FIX-05 ✅ | `visibleApps` fallback re-runs effect every render | fix | P2 | S | 0 |
| FIX-06 ✅ | Zod validation messages hard-coded in Chinese | fix | P2 | S | 0 |
| FIX-07 ✅ | Runtime panics on user-controlled input (S3 headers, auth `unreachable!`) | fix | P1 | S | 0 |
| FIX-08 ✅ | `block_on` inside async `save_settings` blocks tokio worker | fix | P1 | M | 1 |
| FIX-09 ✅ | Proxy restart holds server write-lock across await | fix | P2 | S | 1 |
| FIX-10 ✅ | Non-atomic settings save/rollback | fix | P2 | S | 1 |
| FIX-11 ✅ | Blocking file I/O inside async handlers | fix | P2 | S | 1 |
| INFRA-01 ✅ | Add ESLint (hooks, a11y, restricted imports) | infra | P1 | M | 1 |
| INFRA-02 ✅ | i18n key-parity + used-key check in CI | infra | P1 | S | 1 |
| INFRA-03 ✅ | Coverage reporting (vitest + cargo-llvm-cov) | infra | P2 | S | 1 |
| INFRA-04 ✅ | Supply chain: cargo-deny/audit, SBOM, attestations | infra | P1 | S | 1 |
| INFRA-05 | Windows Authenticode signing | infra | P2 | M | 1 |
| INFRA-06 ✅ | Bundle-size budget + visualizer | infra | P2 | S | 1 |
| INFRA-07 ✅ | CHANGELOG / docs gate for user-facing PRs | infra | P3 | S | 1 |
| INFRA-08 ✅ | Proxy end-to-end test harness (axum router + mock upstream) | test | P1 | M | 1 |
| INFRA-09 ✅ | Golden-fixture corpus for protocol bridges | test | P1 | M | 1 |
| INFRA-10 ✅ | DB migration upgrade-path tests (v1 → current) | test | P1 | S | 1 |
| INFRA-11 ✅ | Fill unit-test gaps in untested backend modules | test | P2 | M | 1 |
| INFRA-12 ✅ | Frontend test gaps (hooks, payload builders, preset consistency) | test | P2 | M | 1 |
| REF-01 ✅ | Typed, serialisable `AppError` across all commands | refactor | P1 | L | 1 |
| REF-02 🟡 | Generate TS bindings with tauri-specta (8 markers left: `Settings`, provider/universal-provider reads via `ProviderMeta`, deep-link request) | refactor | P1 | L | 1 |
| REF-03 🟡 | Frontend data layer: query-key factory, sane defaults, no raw `invoke` — no raw `invoke` remains outside `src/lib/api` (App, DatabaseUpgrade, theme-provider, useProxyConfig and clipboard now use typed wrappers; `no-restricted-imports` reports 0) | refactor | P1 | M | 1 |
| REF-04 🟡 | SQLite: WAL, busy_timeout, off-hot-path reads, config cache (release p95 bench open) | refactor/perf | P1 | M | 1 |
| REF-05 ✅ | DB: single-source migrations, pricing seed as resource, numeric costs | refactor | P2 | M | 1 |
| REF-10 ✅ | `AppLiveAdapter` trait for per-app live config & takeover | refactor | P1 | L | 2 |
| REF-11 ✅ | Split `services/proxy.rs` | refactor | P1 | L | 2 |
| REF-12 ✅ | Split `proxy/forwarder.rs` mega-functions | refactor | P1 | L | 2 |
| REF-13 🟡 | `ProtocolBridge` + canonical IR, shared stop-reason & SSE codec (PRs 1–4 done; quirk collapse + −40% open) | refactor | P1 | XL | 2 |
| REF-14 ✅ | Split `commands/misc.rs`; unify terminal launchers | refactor | P1 | M | 2 |
| REF-15 ✅ | Break up `lib.rs::run()` bootstrap | refactor | P2 | M | 2 |
| REF-16 ✅ | `AdditiveProviderStore` trait (Hermes/OpenClaw/OpenCode) | refactor | P2 | M | 2 |
| REF-17 ✅ | Async-first service layer (remove `futures::executor::block_on`) | refactor | P2 | L | 2 |
| REF-18 🟡 | Vendor registry + per-app preset projection — registry is JSON, Desktop and 40 OpenCode presets are projections, ~3,340 lines removed; one-entry-per-vendor open (per-app models/endpoints) | refactor | P1 | L | 2 |
| REF-19 🟡 | `ProviderForm` per-app adapter registry | refactor | P1 | L | 2 |
| REF-18 🟡 | Vendor registry + per-app preset projection | refactor | P1 | L | 2 |
| REF-19 🟡 | `ProviderForm` per-app adapter registry (registry + payload snapshots done; per-app state still in the form: 1,820 lines, 22 `appId ===`) | refactor | P1 | L | 2 |
| REF-20 ✅ | Decompose `App.tsx` | refactor | P2 | M | 2 |
| REF-21 ✅ | `WebdavSyncSection` state machine + split | refactor | P2 | M | 2 |
| REF-22 ✅ | Decompose `SessionManagerPage` | refactor | P2 | M | 2 |
| REF-23 ✅ | Decompose `UsageScriptModal`; typed credential extraction | refactor | P2 | M | 2 |
| REF-24 ✅ | Typed `settingsConfig` discriminated union | refactor | P2 | M | 2 |
| REF-25 ✅ | Misc backend hygiene (split other god files, test module placement) | refactor | P3 | M | 2 |
| PERF-01 ✅ | Code-split views/modals; lazy prettier/CodeMirror/recharts | perf | P2 | M | 2 |
| PERF-02 ✅ | Virtualise the session list | perf | P2 | M | 2 |
| PERF-03 ✅ | Session search index: build once, lighter tokenizer | perf | P2 | S | 2 |
| PERF-04 ✅ | Lazy-load provider icons | perf | P3 | S | 2 |
| A11Y-01 ✅ | Accessible names for icon buttons & dialogs | a11y | P2 | S | 2 |
| FEAT-01 ✅ | Provider budgets & spend alerts | feature | P1 | L | 3 |
| FEAT-02 ✅ | Cross-platform session resume (Windows/Linux) | feature | P1 | M | 3 |
| FEAT-03 ✅ | Session privacy masking + export (Markdown/JSONL) | feature | P2 | M | 3 |
| FEAT-04 ✅ | Session lifecycle: pin, tags, filters, disk cleanup | feature | P3 | M | 3 |
| FEAT-05 🟡 | Signed remote preset feed + deep-link `config_url` — implemented; maintainer key, hosted feed and staging demo pending | feature | P1 | L | 3 |
| FEAT-06 ✅ | Project Profiles for all apps | feature | P2 | M | 3 |
| FEAT-07 ✅ | Shareable / team profile bundles | feature | P3 | L | 3 |
| FEAT-08 ✅ | Proxy routing strategies (weighted, latency, cost) | feature | P2 | L | 3 |
| FEAT-09 🟡 | Proxy takeover for OpenCode, OpenClaw, Hermes (done; real-client smoke passed for OpenCode + Hermes, OpenClaw needs Node 24 to run) | feature | P2 | L | 3 |
| FEAT-10 ⛔ | OpenClaw MCP sync | feature | P2 | M | 3 |
| FEAT-11 🟡 | Grok Build parity pack (docs done; local usage parser blocked on log format) | feature | P1 | M | 3 |
| FEAT-12 🟡 | Secrets in OS keychain + encrypted sync payloads | feature/security | P1 | L | 3 |
| FEAT-13 ✅ | `cc-switch` CLI / headless proxy daemon | feature | P3 | L | 3 |
| FEAT-14 ✅ | Update channels (stable / beta) | feature | P3 | S | 3 |
| FEAT-15 🟡 | Pluggable quota adapters — feed delivery done; `coding_plan.rs` stays hand-written | feature | P3 | L | 3 |
| FEAT-16 🟡 | Package-manager distribution (Homebrew, winget, Flatpak in CI; manifests rendered, arm64 Flatpak added, first run pending) | feature/infra | P3 | M | 3 |

---

# Phase 0 — Security & correctness hotfixes (`v3.17.1`)

### SEC-01 · ✅ Done (`e5a0977`) · Zip-slip in skill archive extraction
**Type** fix/security · **Priority** P0 · **Size** S · **Area** `src-tauri/src/services/skill.rs`

**Problem.** The GitHub-archive skill install path builds output paths with `dest.join(relative_path)`, where `relative_path` comes straight from `file.name()` (`skill.rs:~2276–2303`). An entry such as `repo-main/../../.zshrc` writes outside the skills directory. Symlink targets are validated later (`~2499`), but regular files and directories are not. The local-ZIP path (`extract_local_zip`, `~2697`) already uses `enclosed_name()`, so the two paths are inconsistent. Downloads are read with `response.bytes()` and have no size cap (`~2255`).

**Tasks**
- [ ] Use `file.enclosed_name()` (or normalise the path and reject any `..`/absolute component), then assert `outpath.starts_with(dest)` after join.
- [ ] Extract one shared `safe_extract(archive, dest, strip_root)` helper and use it on both the GitHub and local ZIP paths.
- [ ] Cap the archive download size (e.g. 50 MB, configurable const), the total uncompressed size, and the entry count (zip-bomb guard).
- [ ] Run extraction in `spawn_blocking` (it currently does synchronous I/O inside an async fn; see FIX-11).

**Acceptance criteria**
- Unit tests with crafted archives (`../`, absolute path, `..\\` on Windows, a symlink to outside, a zip bomb) all fail with a typed error and write nothing outside `dest`.
- Existing skill install tests (`tests/skill_sync.rs`) pass.

---

### SEC-02 · ✅ Done · Require authentication when the proxy listens on a non-loopback address
**Type** fix/security · **Priority** P0 · **Size** M · **Area** `proxy/server.rs`, `proxy/types.rs`, `services/proxy.rs`, settings UI

**Problem.** `listen_address` is free text (`proxy/types.rs:7`), and `0.0.0.0` is supported (`services/proxy.rs:~1477`). The axum router (`proxy/server.rs:~291–370`) has no auth layer except on the Claude Desktop gateway route. Anyone on the LAN can therefore spend the user's stored API keys, and `/status` leaks state. The gateway token check uses `!=` (`handlers.rs:~274`), which is not constant-time. No CORS policy is set, so a malicious web page could also target `127.0.0.1` through simple requests.

**Tasks**
- [ ] Generate a per-install proxy token stored in settings (rotatable from the UI).
- [ ] Add a tower middleware: if the bound address is not loopback, require `Authorization: Bearer <token>` or `x-api-key: <token>` on every route. On loopback, keep the current behaviour but reject requests that carry a browser `Origin` header (cross-site).
- [ ] Inject the token into takeover live configs when a non-loopback address is used. The placeholder key fields (`PROXY_MANAGED`) can carry it.
- [ ] Compare tokens in constant time (`subtle::ConstantTimeEq`) everywhere, including the gateway route.
- [ ] Settings UI: show a warning banner and a confirm dialog when the address is set to anything other than `127.0.0.1`/`::1`/`localhost`.

**Acceptance criteria**
- Proxy E2E test (INFRA-08): non-loopback bind without a token returns 401; with the token it returns 200; on loopback, a request with `Origin: https://evil.example` returns 403.
- Takeover still works out of the box with the default loopback settings.
- Release notes document the behaviour change.

---

### SEC-03 · ✅ Done (`e5a0977`) · Sandbox custom usage scripts
**Type** fix/security · **Priority** P0 · **Size** S · **Area** `src-tauri/src/usage_script.rs`

**Problem.** Usage scripts are evaluated with QuickJS (`ctx.eval`, `usage_script.rs:51, 132`) with no interrupt handler, memory limit or stack limit, inside an async fn. A `while(true){}`, which can also arrive through a deep link (`deeplink/provider.rs:~246`), permanently hangs a tokio worker on every auto-query tick. The same-origin check on the script's outbound requests is skipped when `base_url` is empty (`~506`).

**Tasks**
- [ ] `rt.set_interrupt_handler` with a deadline (default 10 s), plus `set_memory_limit` (e.g. 32 MB) and `set_max_stack_size`.
- [ ] Run evaluation in `tokio::task::spawn_blocking` and wrap the whole query in `tokio::time::timeout`.
- [ ] Fail closed when `base_url` is empty: allow no outbound requests unless the user explicitly sets an allowed host list.
- [ ] Show which hosts a deep-link-imported script may reach before it is saved.

**Acceptance criteria**
- Tests: an infinite loop returns a timeout error within the deadline; allocating 1 GB returns an OOM error; an empty `base_url` with a fetch to an arbitrary host is rejected. None of these block other commands.

---

### SEC-04 · ✅ Done (`e5a0977`) · API key written to a world-readable, predictable temp file
**Type** fix/security · **Priority** P1 · **Size** S · **Area** `commands/misc.rs:~2719–2776`

**Problem.** The "open in terminal" provider flow writes `<tmp>/claude_<id>_<pid>.json`, which contains the provider env including API keys, using `std::fs::write`. That gives it default 0644 permissions and a guessable name, and the file is not reliably removed.

**Tasks**
- [ ] Create the file with `tempfile::Builder` (random name, 0600 on Unix, restricted ACL on Windows).
- [ ] Delete it after the launched shell reads it (have the launcher script `rm` it, plus best-effort cleanup of stale files on startup).
- [ ] Prefer passing env vars directly to the spawned process where the terminal supports it.

**Acceptance criteria**
- On macOS and Linux the file mode is `0600`. No `claude_*.json` remains in tmp a minute after launching. A test covers the file mode.

---

### SEC-05 · ✅ Done (`e5a0977`) · Shell injection through session `cwd` and the custom terminal template
**Type** fix/security · **Priority** P1 · **Size** S · **Area** `session_manager/terminal/mod.rs:~280–325`

**Problem.** `shell_escape` wraps values in double quotes, so `$(…)` and backticks still expand. A session `cwd` comes from on-disk session files, which a repo or another tool can write. In the custom template, `{command}` and `{cwd}` are substituted raw into `sh -c`. `escape_osascript` has the same issue for AppleScript.

**Tasks**
- [ ] Replace `shell_escape` with POSIX single-quote escaping (`'` → `'\''`), or use the `shell-escape` crate.
- [ ] Custom template: substitute already-escaped values, and document that placeholders are pre-quoted.
- [ ] Validate that `cwd` is an existing directory before launch.
- [ ] Share the escaping helper with `commands/misc.rs` launchers (see REF-14).

**Acceptance criteria**
- Unit tests for `cwd` values containing `$(touch /tmp/pwned)`, a backtick, `"`, `'` and a newline. The command is never executed and the directory is still entered correctly when it really exists.

---

### SEC-06 · ✅ Done · `open_external` scheme allowlist
**Type** fix/security · **Priority** P2 · **Size** S · **Area** `commands/misc.rs:~24`

**Problem.** Any string that isn't http(s) gets `https://` prefixed and is opened. Preset and remote data (and FEAT-05 in the future) flow into this command.

**Tasks**
- [ ] Parse with `url::Url`. Allow `https`, `http` and `mailto`, plus a small explicit set of app deep-link schemes (e.g. `warp://`, if needed). Reject everything else with a typed error.

**Acceptance criteria**
- Tests: `file:///etc/passwd`, `javascript:` and `smb://` are rejected; `https://…` opens.

---

### SEC-07 · ✅ Done · Mandatory confirmation for deep-link MCP stdio imports
**Type** fix/security · **Priority** P2 · **Size** S · **Area** `deeplink/mcp.rs`, deep-link confirm UI

**Problem.** An MCP deep link can register an arbitrary stdio `command` + `args`, which the CLI then runs. Make sure the confirm dialog cannot be skipped and shows the exact command line.

**Tasks**
- [ ] Audit the frontend deep-link flow: every MCP import with a stdio transport must show the full command, args and env keys, with no "remember my choice".
- [ ] Flag high-risk patterns (`curl … | sh`, `bash -c`, `powershell -enc`) with a red warning.
- [ ] Add tests in `tests/deeplink_import.rs` covering stdio payloads.

**Acceptance criteria**
- No code path imports a stdio MCP server from a deep link without an explicit user click on a dialog that displays the command.

---

### FIX-01 · ✅ Done · Missing i18n keys leak Chinese fallback text into en/ja/zh-TW
**Type** fix · **Priority** P1 · **Size** S · **Area** `src/i18n/locales/*.json`

**Problem.** These keys are used in code but defined in no locale, so their Chinese `defaultValue` shows in every language:
`provider.duplicateLiveIdsLoadFailed` (App.tsx:~757), `providerForm.requiredFields` (GrokBuildProviderForm.tsx:~304), `providerForm.providerKeyStatusLoading` (ProviderForm.tsx:~1071), `codexConfig.noCommonConfigToApply` (useCodexCommonConfig.ts:~324), `claudeDesktop.route.stopBlockedByTakeover` (ClaudeDesktopRouteToggle.tsx:~45), `failover.tooltip.takeoverRequired` (FailoverToggle.tsx:~46), `usage.unpriced` (RequestDetailPanel.tsx:~289), `notifications.proxyReasonClaudeDesktop` (useProviderActions.ts:~218), `proxy.server.stopped`, `proxy.server.stopFailed` (useProxyStatus.ts:~72, 84).

**Tasks**
- [ ] Add all keys to zh, zh-TW, en and ja.
- [ ] Land together with INFRA-02 so this class of bug is caught automatically.

**Acceptance criteria**
- The INFRA-02 script reports 0 missing keys. A manual smoke test in English shows no CJK text on the affected screens.

---

### FIX-02 · ✅ Done · zh-TW locale is out of sync
**Type** fix · **Priority** P1 · **Size** S

**Problem.** zh-TW is missing 30 `settings.*` tool install/update keys (`settings.updateAllTools`, `settings.toolInstall`, …) and still has 2 stale keys (`settings.oneClickInstall`, `providerForm.partnerPromotion.aicoding`).

**Acceptance criteria**
- Key-parity check (INFRA-02) passes for zh-TW.

---

### FIX-03 · ✅ Done · Two `useProxyStatus` hooks share one query key with different polling
**Type** fix · **Priority** P1 · **Size** S · **Area** `src/hooks/useProxyStatus.ts:~23`, `src/lib/query/proxy.ts:~12`

**Problem.** Both use `["proxyStatus"]`. One polls every 2 s conditionally through raw `invoke`; the other polls every 5 s unconditionally and is re-exported from `@/lib/query`. Observers on the same key fight over the interval, and which file a component imports from silently changes its behaviour.

**Tasks**
- [ ] Keep one implementation in `lib/query/proxy.ts`, built on `proxyApi`. Keep the conditional fast-poll (only while transitioning or running) and delete the other.
- [ ] Update all importers.

**Acceptance criteria**
- Exactly one `useQuery` definition for the proxy-status key. Component tests in `tests/hooks` cover the polling cadence.

---

### FIX-04 · ✅ Done · OpenClaw "Kimi For Coding" base URL drift
**Type** fix · **Priority** P1 · **Size** S · **Area** `src/config/openclawProviderPresets.ts:~827, 845`

**Problem.** OpenClaw uses `https://api.kimi.com/v1`, while the OpenCode (`~859`) and Codex (`~606`) presets use `https://api.kimi.com/coding/v1` and Hermes (`~700`) uses `/coding/`. The Hermes entry also has no `apiKeyUrl`. This is likely a copy-paste bug that sends Kimi For Coding users to the wrong endpoint.

**Tasks**
- [ ] Confirm the correct OpenAI-compatible endpoint for the Kimi For Coding plan, and fix OpenClaw and Hermes.
- [ ] Add a cross-app preset consistency test (part of INFRA-12) asserting that the same vendor has the same base host, path family and `apiKeyUrl` across apps, unless explicitly overridden.

**Acceptance criteria**
- A consistency test exists, catches this case, and passes after the fix.

---

### FIX-05 · ✅ Done · `visibleApps` fallback object re-runs an effect every render
**Type** fix · **Priority** P2 · **Size** S · **Area** `src/App.tsx:~193, 216`

**Problem.** The default object is created inline on every render and is a dependency of the active-app effect, so the effect fires on every render. If every app is hidden, it falls back to `"claude"` even though Claude is hidden.

**Tasks**
- [ ] Hoist or memoise the default.
- [ ] Define the all-hidden behaviour: show an empty state with a link to settings, or force at least one visible app in settings validation.

**Acceptance criteria**
- A React test asserts the effect runs once per real change. Hiding all apps does not render a hidden app.

---

### FIX-06 · ✅ Done · Zod validation messages are hard-coded in Chinese
**Type** fix · **Priority** P2 · **Size** S · **Area** `src/lib/schemas/provider.ts:~8–44`, `src/lib/schemas/common.ts:~9–29`

**Problem.** Messages like `"请输入有效的网址"` are literals. `parseJsonError` rewrites browser JSON errors into Chinese with regexes, whatever the UI language, and the helper is duplicated between the two files.

**Tasks**
- [ ] Return i18n keys or error codes from the schemas (or build the schemas from a factory that takes `t`) and translate them in the form layer.
- [ ] Deduplicate `parseJsonError` into `lib/schemas/json.ts`.

**Acceptance criteria**
- With the UI in English, invalid URL and invalid JSON errors show English text. A test covers both.

---

### FIX-07 · ✅ Done · Runtime panics on user-controlled input
**Type** fix · **Priority** P1 · **Size** S

**Problem and locations**
- `services/s3.rs:~145–147, 226, 380`: `HeaderValue::from_str(..).unwrap()` / `.parse().unwrap()` on a host and content-type derived from the user's S3 endpoint. A malformed endpoint panics the sync task.
- `commands/auth.rs:~106, 149, 181, 229, 256, 283, 303`: `_ => unreachable!()` after a string provider check. Replace with an enum or return `Err`.
- `services/subscription.rs:~1260, 1296, 1338`: `token.expect(..)` relies on an implicit status/token coupling. Model the result as an enum.
- `services/model_fetch.rs:~159`: `find("://").unwrap()`; use `split_once`.
- Guarded-but-brittle unwraps in `proxy/handlers.rs:~2138`, `proxy/providers/claude.rs:~213/219` and `transform_codex_anthropic.rs:~411/839`: convert to `if let`/`let else`.

**Acceptance criteria**
- A test with an S3 endpoint containing a newline/space returns a typed error, not a panic. `clippy::unwrap_used` is denied in `proxy/` and `services/s3.rs` (allowed in tests) to stop regressions.

---

# Phase 1 — Guardrails & foundations (`v3.18.0`)

### FIX-08 · ✅ Done · `block_on` inside async `save_settings` blocks a tokio worker
**Type** fix · **Priority** P1 · **Size** M · **Area** `commands/settings.rs:~82`, `services/provider/mod.rs:~75, 83`

**Problem.** `reapply_current_codex_official_live` calls `futures::executor::block_on` and is invoked directly from the `async fn save_settings` command. Under contention on `switch_locks` (`services/proxy.rs:~2289`) this can deadlock the runtime. `commands/profile.rs:~163` already has a comment noting that `switch` "will panic on a runtime thread if made async".

**Tasks**
- [ ] Short-term: wrap the synchronous service call in `tokio::task::spawn_blocking` from the async command.
- [ ] Audit the other 38 `block_on` sites and tag each "safe (non-runtime thread)" or "unsafe". REF-17 tracks removing them for good.

**Acceptance criteria**
- A stress test (in INFRA-08) running `save_settings` concurrently with provider switches completes without hanging.

### FIX-09 · ✅ Done · Proxy restart holds the server write-lock across await
**Type** fix · **Priority** P2 · **Size** S · **Area** `services/proxy.rs:~3051`

> A `lifecycle` mutex now serialises start, stop and config-triggered restart, closing the check-then-start race in `start()` as a side benefit. The `server` RwLock is held only while the instance is taken out or put back. Test: `status_reads_do_not_wait_for_lifecycle_operations` holds the lifecycle lock and checks that `get_status` answers within 50 ms.

The `self.server.write().await` guard is held across `server.stop().await` and the restart, so every status read stalls for the whole restart. Take the server out of the lock (`Option::take`), drop the guard, stop and start, then reinsert.
**Acceptance criteria**: `get_status` stays responsive (< 50 ms) during a restart in a test.

### FIX-10 · ✅ Done · Non-atomic settings save and rollback
**Type** fix · **Priority** P2 · **Size** S · **Area** `commands/settings.rs:~71–89`

> When the unify toggle changes, `save_settings` now stages the new settings in memory only (`stage_settings_in_memory`) and rewrites the Codex live config (atomic write). The settings file is written only after that succeeds. If the live write fails, memory is rolled back and neither file has been touched. If the settings write itself fails, the live config is reapplied from the old settings. The mechanism is tested by `staged_settings_never_touch_disk_until_committed`; the command-level fault injection needs a Tauri `State` and is not automated.

`save_settings` writes settings, rewrites the live config, and on failure writes the old settings back. A crash in between leaves them split. Instead, compute the new live config first (pure), write settings and the live config through temp file + rename, and commit the settings only after the live write succeeds.
**Acceptance criteria**: a fault-injection test (failing live write) leaves both files unchanged.

### FIX-11 · ✅ Done · Blocking file I/O inside async handlers
**Type** fix · **Priority** P2 · **Size** S

`proxy/handlers.rs:~95` (`std::fs::read_to_string` in `handle_models`, on the proxy hot path), and `services/skill.rs:~2238–2302` (synchronous zip extraction in an async fn). Switch to `tokio::fs` or `spawn_blocking`. Add a `clippy.toml` `disallowed-methods` entry for `std::fs::*` inside `proxy/`.

---

### INFRA-01 · ✅ Done · Add ESLint with hooks, a11y and restricted-import rules
**Type** infra · **Priority** P1 · **Size** M

**Problem.** The frontend has no linter at all. CI runs only `tsc`, prettier and vitest.

**Tasks**
- [ ] ESLint flat config with `typescript-eslint`, `eslint-plugin-react-hooks` (error), `eslint-plugin-jsx-a11y` (warn → error after A11Y-01), `@typescript-eslint/no-explicit-any` (warn), and `no-restricted-imports` banning `@tauri-apps/api/core` outside `src/lib/api/**`.
- [ ] `pnpm lint` script plus a CI step. Start with `--max-warnings` set at today's baseline and ratchet it down.
- [ ] Fix all `react-hooks/exhaustive-deps` errors (this would have caught FIX-05).

**Acceptance criteria**
- CI fails on new lint errors. The raw-`invoke` ban is enforced (REF-03 removes the existing violations).

### INFRA-02 · ✅ Done · i18n key-parity and used-key check in CI
**Type** infra · **Priority** P1 · **Size** S

**Tasks**
- [ ] `scripts/check-i18n.ts`: (1) every locale has exactly the key set of `zh.json`; (2) every static `t("…")` / `i18nKey="…"` in `src/` exists in `zh.json`; (3) report unused keys (warning only).
- [ ] CI step `pnpm i18n:check`.
- [ ] Follow-up: remove the 802 Chinese `defaultValue:` literals once the check is green, so missing keys fail loudly instead of leaking Chinese.

**Acceptance criteria**
- The script fails on today's `main` (it detects FIX-01 and FIX-02) and passes after those fixes.

### INFRA-03 · ✅ Done · Coverage reporting
**Type** infra · **Priority** P2 · **Size** S
Run `vitest --coverage` (already configured in `vitest.config.ts`) and `cargo llvm-cov` on the Ubuntu job. Upload both as artifacts and post a PR summary comment. No gate initially; record the baseline in this doc.

### INFRA-04 · ✅ Done · Supply-chain checks
**Type** infra · **Priority** P1 · **Size** S
- [ ] `cargo deny check` (advisories, licenses, bans, duplicate versions) and `pnpm audit --prod` in CI.
- [ ] Generate an SBOM (CycloneDX for both Cargo and pnpm) in `release.yml` and attach it to the GitHub release.
- [ ] `actions/attest-build-provenance` for every release artifact.
- [ ] Pin third-party actions to commit SHAs (extends the CODEOWNERS hardening done in 3.17.0).

### INFRA-05 · Windows Authenticode signing
**Type** infra · **Priority** P2 · **Size** M
`release.yml` has no Authenticode step, so the MSI/NSIS installers ship unsigned and trigger SmartScreen warnings. Use Azure Trusted Signing or an EV certificate through `signCommand` in `tauri.windows.conf.json`, for both x64 and ARM64.
**Acceptance criteria**: `Get-AuthenticodeSignature` reports `Valid` on the release artifacts.

### INFRA-06 · ✅ Done · Bundle-size budget
**Type** infra · **Priority** P2 · **Size** S
Add `rollup-plugin-visualizer` (only when `ANALYZE=1`), a CI step that records the gzipped size of the main chunk, and a failure on a >10% regression against `main`. This sets the baseline for PERF-01.

### INFRA-07 · CHANGELOG/docs gate · ✅ Done
> `.github/workflows/changelog.yml` runs `scripts/check-changelog.mjs`: PRs titled `feat:`/`fix:` (or labelled feat/fix/bug) must add a non-empty line inside `## [Unreleased]`; the `no-changelog` label skips the check.
**Type** infra · **Priority** P3 · **Size** S
A PR labelled `feat` or `fix` must touch `CHANGELOG.md` (`[Unreleased]` section), or carry a `no-changelog` label. Motivation: Grok Build (#5453) landed with no changelog entry or user-manual page.

### INFRA-08 · ✅ Done · Proxy end-to-end test harness
> Now 16 scenarios. Added `claude_to_openai_chat_round_trips_tool_calls`: the OpenAI Chat upstream checks that Anthropic `tools` arrive as OpenAI functions, that `tool_calls` come back as a `tool_use` block with `stop_reason: tool_use`, and that the provider key replaces the client's. Added `breaker_opens_skips_and_recovers_through_half_open`: P1 trips at threshold 1, is skipped while open, then a half-open probe after the 1 s timeout reaches the recovered P1 and the breaker closes. Five consecutive runs were stable.

> `src-tauri/src/proxy/e2e_tests.rs` (in-crate, so it runs on every OS CI job) starts the real server on an ephemeral port in front of axum mock upstreams. It has 7 scenarios: credential replacement and header stripping, a cross-site browser request being rejected, malformed JSON returning 400, a 429 passing through without tripping the breaker, `stop()` closing keep-alive connections, failover to P2 on a P1 500, and a usage row written with the right tokens. Now 14 scenarios (incl. a FEAT-08 round-robin + session-stickiness run): added SSE streaming passthrough, `Retry-After` forwarding on 429 (PRX-04), the health endpoint, 404 for unknown routes, a Codex Responses round trip (provider key replaces the client's) and a Gemini `generateContent` round trip (`start_custom_upstream` / `start_proxy_with` make a new scenario ~20–40 lines). Still open: an OpenAI Chat upstream, tool-call scenarios and breaker half-open.
**Type** test · **Priority** P1 · **Size** M · **Area** `src-tauri/tests/proxy_e2e.rs` (new)

**Problem.** There is no test that drives a real request through the axum router, forwarder, transform and response. Bridge regressions are found by users.

**Tasks**
- [ ] A test helper that starts the proxy on an ephemeral port with an in-memory DB, plus a `wiremock` upstream per protocol (Anthropic Messages, OpenAI Chat, OpenAI Responses, Gemini).
- [ ] Scenarios: streaming and non-streaming; tool calls; failover on a 5xx; circuit-breaker open/half-open; usage row written with the correct tokens and cost; auth (SEC-02).
- [ ] Run on all three OS CI jobs.

**Acceptance criteria**
- At least 20 scenarios green. Adding a scenario takes no more than about 30 lines.

### INFRA-09 · ✅ Done · Golden-fixture corpus for protocol bridges

> `src-tauri/src/proxy/providers/golden_tests.rs` is a table-driven runner with an `UPDATE_GOLDEN=1` mode. There are now 41 fixtures across 9 bridges in `src-tauri/tests/fixtures/bridges/`, including tool_choice variants, parallel tool calls/results, schemas without `type` (#4706), cache_control system blocks, images, thinking history, incomplete/max-token finishes and function_call_output.
**Type** test · **Priority** P1 · **Size** M · **Prerequisite for** REF-13

**Tasks**
- [ ] `src-tauri/tests/fixtures/bridges/<from>_to_<to>/<case>/{request.json, upstream_response.(json|sse), expected_client_response.(json|sse)}`.
- [ ] Seed it from every bridge bug fixed in 3.16.x–3.17.x: reasoning round-trip, encrypted reasoning, parallel tool calls, tool-call identity/order (#5310), `tool_choice`, `web_search`, schema without `type` (#4706), truncated stream, 2xx body carrying a semantic error, cache_control breakpoints, `prompt_cache_key`.
- [ ] A table-driven runner that compares normalised JSON, with an `UPDATE_GOLDEN=1` mode.

**Acceptance criteria**
- At least 40 fixtures across the 5 bridge pairs. The runner is part of `cargo test`.

### INFRA-10 · ✅ Done · DB migration upgrade-path tests
> `upgrades_from_intermediate_versions_match_fresh_install` builds databases at schema v5, v10, v12, v14 and v16. It starts from the v3.8 v1 seed and runs the real migrations through the new `apply_schema_migrations_to(target)`, then writes a row at that stage. It then upgrades each to `SCHEMA_VERSION` and asserts the same schema as a fresh install, `integrity_check` = ok, and that rows from v1 and from the intermediate version survive. These databases are generated, not checked-in binary snapshots, so they cannot go stale.
> Added `migrate_v15_to_v16_adds_pricing_tier_columns_and_seeds_claude_tiers` for the new v16 step.

> `upgraded_v1_schema_matches_fresh_install` migrates a v3.8 schema-v1 DB and checks it against a fresh install: tables, columns, types, NOT NULL, PK, defaults and indexes all match, and `integrity_check` passes. The existing `migration_from_v3_8_schema_v1_to_current_schema_v3` and the v4 and v10→v11 tests cover data survival. Still open: checked-in snapshots for the intermediate versions (v5, v10, v12, v14).
**Type** test · **Priority** P1 · **Size** S
Check in SQLite snapshots for schema v1, v5, v10, v12 and v14. A test opens each one, migrates it to `SCHEMA_VERSION` (15), and asserts a row-count snapshot and that `PRAGMA integrity_check` passes. Also assert that a fresh install and an upgraded install produce an identical schema (`sqlite_master` diff). This guards REF-05.

### INFRA-11 · Backend unit-test gaps · ✅ Done
> WebDAV and S3 now have mock-server tests (`services/webdav.rs` and `services/s3.rs` → `mock_server_tests`), using in-process axum servers with in-memory stores. WebDAV covers PROPFIND success and 401, the MKCOL chain plus the 405→PROPFIND fallback, PUT/GET/HEAD/DELETE, 404→`None`, the `max_bytes` limit, and a streamed `put_file`/`get_to_file`. S3 covers HEAD bucket (ok, wrong bucket, wrong key → 403), the object round trip, the size limit and streamed files. The S3 mock checks the SigV4 credential scope and that `x-amz-content-sha256` matches the body it received.
> Added `#[cfg(test)]` coverage for `proxy/handler_config.rs`, `database/dao/settings.rs`, `database/dao/skills.rs`, `services/balance.rs` and `deeplink/parser.rs` (happy path + rejection paths). `services/mcp.rs`, `proxy/server.rs` and `database/migration.rs` were already exercised by `tests/mcp_commands.rs`, `proxy/e2e_tests.rs` and the migration dry-run tests in `database/tests.rs`. Still open: WebDAV/S3 mock-server tests.
**Type** test · **Priority** P2 · **Size** M
Modules with no tests: `mcp/codex.rs`, `services/mcp.rs`, `services/balance.rs`, `proxy/server.rs`, `deeplink/parser.rs` (only covered indirectly), `opencode_config.rs`, `proxy/handler_config.rs`, `proxy/error.rs`, `database/dao/{settings,skills}.rs`, `database/migration.rs`, plus usage stats/pricing and WebDAV/S3 sync (mock server). Target: every listed module has a `#[cfg(test)]` block that covers its happy path and one failure path.

### INFRA-12 · Frontend test gaps · ✅ Done
> `useSessionSearch` and the cross-app preset consistency test already existed; added `useTauriEvent` (latest-handler delivery, unsubscribe on unmount and before `listen` resolves). Added tests for `useBackupManager` (refetch after mutations, restore invalidates all queries, errors propagate), `useProxyConfig` (save toast plus config/status invalidation, error toast), `useUsageCacheBridge` (script and subscription events land in the query cache, unknown kinds are ignored, unsubscribe on unmount), `useAutoCompact` (overflow → compact, expand only when the remembered width fits, 250 ms animation lock) and `usePromptActions` (reload with a missing live file, optimistic toggle with rollback, delete undo restores the prompt disabled, failures propagate). The REF-19 builder tests also cover ProviderForm's payload table. Also added `useManagedAuth` (device flow copies the code, opens the browser and finishes on account; keeps polling on `authorization_pending`; real errors stop polling; cancel; logout and account mutations; timers cleared on unmount), plus component tests for `DatabaseUpgrade` (each phase, download progress, retry, update vanished before install), `AboutSection` (version, update channel save, release notes URL, install with updater fallback, portable path) and `UsageScriptModal` (save with template type, `return` validation, test run caches the result, bare-string rejection).
**Type** test · **Priority** P2 · **Size** M
- Hooks with no tests: `useSessionSearch`, `useManagedAuth`, `useAutoCompact`, `useBackupManager`, `usePromptActions`, `useProxyConfig`, `useTauriEvent`, `useUsageCacheBridge`.
- Components: `UsageScriptModal`, `AboutSection`, `DatabaseUpgrade`.
- A per-app payload-builder test table for ProviderForm (unlocked by REF-19).
- A cross-app preset consistency test (see FIX-04).

---

### REF-01 · ✅ Done · Typed, serialisable `AppError` across all commands
> `AppError::code()` gives every variant a stable code (`CONFIG`, `INVALID_INPUT`, `IO`, `DATABASE`, `LOCALIZED`, …), and errors serialize as `{ code, message, key?, en?, status? }`; `message` is the exact old string. All 289 commands that returned `Result<_, String>` now return `AppError`. Signatures were rewritten by script, and the ~210 resulting type mismatches were repaired from compiler spans: `AppError::from(…)` / `.map_err(AppError::from)`, with `From<String>` mapping legacy strings to `AppError::Message`, so displayed text is unchanged. `tests/command_error_types.rs` is the CI guard (0 commands return a `String` error). Frontend: every `invoke` goes through `lib/api/invoke.ts`, which turns structured errors into `CommandError` (`code`/`key`/`en`/`status`, with `toString()` and `message` equal to the old text, so existing `String(err)` and `err.message` call sites behave the same) and passes string errors through. `isAppError(err, code)` lets callers branch on codes. `extractErrorMessage` shows `errors.<key>` translations or the English text in non-Chinese UIs, and `commandErrorTitle` maps the 15 codes to titles translated in all four locales. JSON-encoded skill errors still parse, because their message is the same JSON. Skill errors are typed now. `format_skill_error` returns a `SkillError` (`code`, `context`, `suggestion`) whose `Display` is the exact legacy JSON, so the frontend `parseSkillError` is untouched. It converts to the new `AppError::Skill` (stable code `SKILL`). The skill commands convert service errors with `AppError::from_anyhow_skill`, which recovers a `SkillError` even when it is behind `anyhow` context; previously the context text replaced the structured JSON. Unrelated errors still become `Message`. Tests cover byte-identical JSON (`serde_json` uses `preserve_order`), the payload code, and recovery through context. Generic `AppError::Message` call sites: 120 → 79. Four new variants display their text unchanged (`#[error("{0}")]`) but carry stable codes: `NotFound` (`NOT_FOUND`, 9 sites), `Conflict` (`CONFLICT`, 2), `Unsupported` (`UNSUPPORTED`, 5) and `ConfigParse` (`CONFIG_PARSE`, 25: invalid Codex/Claude/Gemini/Grok config files and snippets). They were classified by message keyword and pinned by a unit test. The two provider-service tests that pinned the old generic variant for "provider not found" and "cannot delete the current provider" now expect `NotFound` / `Conflict`. A new frontend test reads the codes from `error.rs` and requires a title in all four locales; it found that `SKILL` had none, which is now fixed. The remaining 79 are genuinely generic (I/O wrapping, tray menu construction, sync rollbacks) and stay `MESSAGE`. The last open point from the problem statement, `AppError::Database(String)` dropping the rusqlite error kind, is closed for every error that reaches `AppError` through `From<rusqlite::Error>` (`?`): it now becomes `AppError::Sqlite { detail, message }`, with the same `DATABASE` code and byte-identical text, plus a stable `detail` (`DATABASE_BUSY`, `DATABASE_LOCKED`, `CONSTRAINT`, `READ_ONLY`, `DISK_FULL`, `CORRUPT`, `NOT_A_DATABASE`, `CANNOT_OPEN`, `PERMISSION_DENIED`, `IO`, `NO_ROWS`, `TYPE_MISMATCH`, `SQLITE`, `OTHER`). The payload gained the optional `detail` field from the ticket's `{ code, message, details? }` design, and the frontend `CommandError` exposes it (`err.detail`), so a caller can tell "database busy, retry" from a real failure. Not changed, deliberately: the ~440 DAO call sites that build `AppError::Database(e.to_string())` by hand keep the generic form. Moving them to `?` is mechanical but touches every DAO file, which the database hot-path work is editing concurrently; it can be done file by file later without any API change.
**Type** refactor · **Priority** P1 · **Size** L · **Area** `src-tauri/src/error.rs`, `commands/*`

**Problem.** There are 294 commands returning `Result<_, String>` against 38 returning `AppError`, and 258 `map_err(|e| e.to_string())`. Most messages are flattened Chinese strings, so the frontend cannot branch on the error kind (it has to match message text) or localise errors. `AppError::Database(String)` also drops the rusqlite error kind.

**Tasks**
- [x] `impl Serialize for AppError` → `{ code: "PROVIDER_NOT_FOUND", message, details? }`, with stable codes in an enum.
- [x] Migrate commands one module at a time (proxy, provider, mcp, skill, sync, …). Keep `anyhow` internal-only.
- [x] Frontend: a `CommandError` type, `isAppError(e, code)`, and an i18n lookup `errors.<code>` with `message` as the fallback.
- [x] Replace `format_skill_error` string codes in `services/skill.rs` with `AppError` variants.

**Acceptance criteria**
- 0 commands return `Result<_, String>`. A lint (grep in CI) prevents new ones. The top 20 error codes are translated in all locales.

### REF-02 · 🟡 All commands generated; 8 markers left · Generate TS bindings with tauri-specta
> **Latest pass (28 → 8 markers: 6 `unwrapAs`, 2 `trustArg`).** Rust types were made precise for the TS side only, so every JSON payload stays byte-identical (serde round-trip tests added for each changed type). OpenClaw section types (`OpenClawDefaultModel` / `ModelCatalogEntry` / `AgentsDefaults` / `EnvConfig` / `ToolsConfig`) export their flattened catch-alls as `unknown` index signatures and their empty-vec fields as optional, and are now generated aliases; the live-provider read is a JSON object via `Shaped`. `LogConfig.level` exports as a `LogLevel` union. `LogFilters` / `PricingTiersInput` export `Option` fields as optional, and specta's `cacheCreation1HCost` (serde reads `cacheCreation1hCost`) was fixed with an explicit rename. `Provider.settingsConfig` exports as an opaque object and `LocalProxyRequestOverrides.body` as an object, so `addProvider` / `updateProvider` / `upsertUniversalProvider` take the frontend types directly. `Shaped<T>` also deserializes, so `upsertClaudeMcpServer` takes a `McpServerSpec`. `McpConfigResponse.servers` holds server *specs*, not `McpServer` entries (the frontend type was wrong), and `McpServer` itself (with `tags` optional) is now the generated type. `import_from_deeplink_unified` declares its tagged result union. specta rc.22 applies field attributes in order, so `#[serde(default, skip_serializing_if = …)]` exports a required field while `#[serde(skip_serializing_if = …, default)]` exports an optional one; the reordered attributes carry a comment. **Remaining 8, each blocked on Rust/REF-24 work:** `getSettings` / `saveSettings` / `patchSettings` (`AppSettings` fields with field-level `serde(default)` export as optional although always sent, and the frontend `Settings` differs in many nested unions; this is REF-24's typed settings); `getProviders` / `getUniversalProviders` / `getUniversalProvider` (the generated `ProviderMeta` has `Partial<Record>` maps, `string` where the frontend has unions such as `limitPolicy` / `apiFormat` / `claudeDesktopMode` / `category`, and `UsageScript.language: string`, so the frontend `ProviderMeta` would have to become the generated type first); `parseDeeplink` / `mergeDeeplinkConfig` (`DeepLinkImportRequest.app` / `resource` are `String` in `src-tauri/src/deeplink/mod.rs`, left alone while that module is being reworked).
> Pinned `tauri-specta 2.0.0-rc.21` / `specta 2.0.0-rc.22` / `specta-typescript 0.0.9`. rc.29 needs a `__tauri_command_name_*` helper that `tauri-macros 2.5.5` does not emit. The runtime handler is still `generate_handler!`, and specta is used only for export. All 287 annotated commands, across 33 modules, are exported by `src/bindings.rs` to `src/lib/api/bindings/<module>.ts`. Each module has a test that fails when the committed file is stale; that is the CI drift check. Their I/O types derive `specta::Type`, and `AppError` maps to a generated `CommandErrorPayload`. Every frontend call goes through the generated `commands.*`, so **no string-literal `invoke(` remains** (guarded by `tests/lib/noStringInvoke.test.ts`). Command names and argument names and order are now compile-checked: a renamed command or argument breaks `pnpm typecheck`. Return types use the generated types for profiles, sessions, prompts, Hermes, auth, Copilot, env, OMO, proxy config and reachability; their hand-written mirrors are now aliases of the generated types. Elsewhere, where the hand-written interfaces still differ (mostly `?:` vs `| null`, or narrower unions), calls are marked explicitly: 16 `unwrapAs<T>()` returns and 15 `trustArg()` inputs. Commands that build their result with `json!` now declare its shape through `bindings::Shaped<T>` (serialized as the raw value, typed as `T`). This covers WebDAV/S3 test, upload, download, save and remote info, plus config export/import, and `ConfigTransferResult`, `RemoteSnapshotInfo` and the sync result types are now generated aliases. Structs whose fields all fall back to `Default` now use a struct-level `#[serde(default)]` instead of per-field defaults (same deserialization, pinned by a test), so specta exports their fields as required: `McpApps`, `SkillApps`, `RectifierConfig`, `OptimizerConfig`, `LogConfig`. All skill types in `src/lib/api/skills.ts` are now generated aliases, and the skills module has no markers left. In specta rc.22, a field-level `serde(default)` overrides `specta(optional = false)`. That change also exposed two cases of drift: the frontend's `McpApps` required an `openclaw` flag the backend never sends, and treated `grokbuild` as optional although it is always sent. These markers are the remaining migration list. Most of them sit where Rust holds untyped JSON (`serde_json::Value`, e.g. `McpServer.server`, provider `settingsConfig`) while the frontend type is richer. Removing them needs typed Rust structures first, the same work as REF-24. Drift the bindings exposed and that is now fixed: `McpConfigResponse` was serialized as `config_path` while the frontend expected `configPath`, and `ProxyTakeoverStatus` declared a `hermes` field the backend never sends. Since then three more markers are gone: `McpImportConflict` and the failover `Provider` are now aliases of the generated types (their consumers only read fields both shapes share), and `installSkillUnified` takes the generated `DiscoverableSkill` directly. **Remaining: 14 `unwrapAs` and 14 `trustArg`**, each blocked on a concrete Rust-side change rather than on frontend work: `Provider` / `UniversalProvider` / `McpServer` / `Settings` / OpenClaw config carry `serde_json::Value` (`settingsConfig`, `server`, env/tools maps) that the frontend types more richly (REF-24); `DeepLinkImportRequest.app` and the import result are narrower unions on the frontend than the `String` / `Value` Rust declares; `LogConfig.level` is a `String` in `proxy/types.rs` (a `specta(type = …)` override or a Rust enum would fix it, left to the proxy owners); `getRequestLogs` / pricing-tier inputs and `saveSettings` / `patchSettings` take `?:` optionals where specta emits `| null`. Each marker can be removed as soon as its Rust type is made precise; the frontend side is a one-line change per marker.

**Type** refactor · **Priority** P1 · **Size** L

**Problem.** There are 268 `#[tauri::command]` functions and about 263 string-literal `invoke("…")` names. Rust structs (for example `Provider`, `provider.rs:11`) are mirrored by hand in `src/types.ts`, including serde renames. Nothing catches drift at compile time.

**Tasks**
- [ ] Add `specta` + `tauri-specta`. Derive `specta::Type` on the command I/O types and export `src/lib/api/bindings.ts` in `debug` builds.
- [ ] Have CI check that the generated bindings are up to date (`git diff --exit-code`).
- [ ] Migrate `src/lib/api/*` to call the generated functions, module by module, and delete the hand-written duplicates in `types.ts`.

**Acceptance criteria**
- No string-literal `invoke(` calls remain. Renaming a Rust command field breaks `pnpm typecheck`.

### REF-03 · 🟡 Partly done · Frontend data layer cleanup
> Query keys: `lib/query/keys.ts` (`queryKeys`) now backs the most common keys (settings, profiles, proxy status/config/takeover, MCP, sessions, skills, providers per app, failover queue); the literal `queryKey:` usages for those were replaced in 22 files with identical values. Every query key used in more than one place now comes from `queryKeys` (added: OpenCode live IDs, OMO / OMO Slim current-provider and count, upstream proxy status, unmanaged skills, proxy running, global proxy URL/config, auto-failover, provider health and circuit-breaker stats with prefix keys for invalidation, session-messages prefix), across 11 files with identical values. 20 single-use literals remain. Query defaults are now `staleTime: 30_000` with `refetchOnWindowFocus` kept on, so focusing the window refetches only data older than 30 s instead of every query, and mutation invalidations still refresh immediately. The provider list opts into `staleTime: 0` because the tray and `cc-switch-cli` can switch providers outside the UI. Focus refetching stays on (unlike the ticket's suggestion) so external changes still appear. Pinned by `tests/lib/queryClientDefaults.test.ts`. AboutSection's hand-rolled module-level caches (`toolVersionsCache` with its own TTL and merge logic, `appVersionCache`) are replaced by `hooks/useToolVersions.ts`: one react-query entry per tool (`queryKeys.toolVersion(name)`, 10-minute stale time, kept for the session, no focus refetch because each probe spawns a process and makes a network call), still loading progressively per tool. `refreshToolVersions` keeps returning fresh results for the post-upgrade version check, and `useAppVersion` caches the app version. AboutSection.tsx is 1,325 → 1,160 lines; tests pin one probe per tool, no re-probe on remount, and a forced refresh. UniversalProviderPanel's manual `loadProviders` / loading state and its 11 direct API calls became `lib/query/universal.ts` (`useUniversalProvidersQuery`, `useSaveUniversalProvider({ provider, sync })`, `useDeleteUniversalProvider`, `useSyncUniversalProvider`); mutations invalidate the list, so the five hand-placed `loadProviders()` calls are gone. New tests cover listing, load-error toast, edit-without-sync, duplicate-and-sync and delete-with-undo. Re-audit of the ticket's remaining list: ProviderList's and useManagedAuth's API calls already run inside `queryFn` / `mutationFn`, and SessionManagerPage's are one-off imperative actions (save dialogs, export, terminal launch) that don't belong in the cache. Grepping for `*Api.` calls overstates the remaining work. WebdavSyncSection is covered by the REF-21 decision. Later pass: code added since had brought back 39 literal `queryKey: [...]` arrays and 12 literal keys in `setQueryData` / `getQueryData`; all now come from `queryKeys` (new: session messages per file and per mask, scan issues, OMO / OMO Slim prefixes, profile status per scope, per-app proxy config, LAN access token, routing strategy, rate-limit cooldowns, health-probe config/history, model-routing validate/preview, Claude Desktop default routes, the `liveConfig` prefix with switch preview / external edits / backups / activity, DB backups, content summary, remote snapshots, cross-device usage, models.dev pricing, skill updates / auto-check / skills.sh search, Codex OAuth and Copilot quota) or the existing domain factories (`usageKeys.dataSources` / `rollupTimezone`, `subscriptionKeys.quota`), with identical values; `tests/lib/queryKeys.test.ts` pins the values and the prefix relations invalidation relies on. `grep "queryKey: \["` outside `keys.ts` now finds nothing; the remaining module-local `const X_KEY = [...] as const` single-use keys (doctor report, storage stats, keychain status, inspector entries, FX config) are named once and left in place. The dev-only counter exists: `lib/query/focusRefetchProbe.ts`, installed in `main.tsx` under `import.meta.env.DEV`, logs `[REF-03] window focus refetched N queries` with their keys at debug level after each focus (one query fetch is one command call for nearly every query here). Its test runs the app's `queryClient` defaults and shows data younger than 30 s is not refetched on focus while `staleTime: 0` queries are. Still open: reading that number in the running app (main provider view and the usage dashboard) to confirm the ≤ 5 target; it needs `pnpm tauri dev` and was not done here. If it is over 5, the next step is per-query `refetchOnWindowFocus: false` for queries the event bridges already keep fresh.
**Type** refactor · **Priority** P1 · **Size** M

**Problem**
- Raw `invoke` bypasses `lib/api` in `useProxyStatus.ts` (9 calls), `useProxyConfig.ts`, `DatabaseUpgrade.tsx` (4), `App.tsx` (2) and `theme-provider.tsx`.
- Query keys are string literals: `["providers"` appears 23 times, `["skills"` 21 times, `["proxyStatus"` 18 times, with hand-listed invalidations.
- The global defaults `staleTime: 0` + `refetchOnWindowFocus: true` (`lib/query/queryClient.ts:7–8`) across 57 queries cause an IPC refetch storm on every window focus.
- 34 component files call `*Api.` directly with ad-hoc loading and error state.

**Tasks**
- [ ] A `queryKeys` factory (`queryKeys.providers.list(app)`, …) used everywhere.
- [ ] Defaults: `staleTime: 30_000` and `refetchOnWindowFocus: false`; opt in per query where freshness matters (usage, proxy status).
- [ ] Move direct API calls into `useQuery`/`useMutation` hooks, starting with AboutSection (12 calls), App (12), UniversalProviderPanel (9), WebdavSyncSection (8), useManagedAuth (7), ProviderList (7) and UsageScriptModal (7).

**Acceptance criteria**
- 0 raw `invoke` outside `lib/api` (enforced by INFRA-01). Focusing the window triggers no more than 5 IPC calls (measured with a dev-only counter).

### REF-04 · 🟡 WAL, caches and batched usage done; release benchmark open · SQLite hardening and moving the DB off the proxy hot path

> On open, the file DB now gets `journal_mode=WAL`, `synchronous=NORMAL`, `busy_timeout=5000` and `foreign_keys=ON`, with 0600 permissions on the db, -wal and -shm files (test: `file_database_uses_wal_busy_timeout_and_private_permissions`). This is safe because every backup and restore goes through the SQLite Backup API. Settings reads (rectifier / optimizer / routing configs read on every proxied request) now go through a read cache invalidated by a generation counter: the SQLite update hook bumps it on any `settings` write, the rollback hook on rollbacks, and Backup-API restores bump it explicitly (test `settings_cache_sees_writes_and_rollbacks`). Batched usage inserts are done (maintainer go-ahead 2026-12-01): `proxy/usage/batch_writer.rs` gives the proxy one `usage-log-writer` thread, and requests only enqueue. Rows are written in a single transaction every 250 ms or 50 rows, each keeping the `created_at` taken at enqueue. The dedup refresh still runs per row, and the UI gets one event per batch. If the thread cannot start, rows fall back to synchronous writes; `ProxyServer::stop` (desktop exit and CLI Ctrl-C both call it) flushes the queue, and dropping the queue writes what is left. `UsageLogger::log_request` stays synchronous for every other caller, and pricing is unchanged (`build_calculated_log` is shared). Tests cover the flush, timer, full-batch and drop paths. The remaining hot-path reads are cached too: `database/read_cache.rs` adds a generation-keyed `ReadCache`, and the same counter now also advances on any row write to `providers`, `provider_endpoints` and `proxy_config` (plus rollbacks and Backup-API restores). `get_proxy_config_for_app`, `get_all_providers`, `get_provider_by_id`, `get_current_provider` and `get_failover_queue` read through it, so `select_providers`, `record_result` and breaker creation do no SQL on a warm cache. Writes committed by another connection or process (the `cc-switch` CLI shares the DB) do not fire this connection's update hook, so reads also poll `PRAGMA data_version` at most once a second, with `try_lock` so the hot path never waits, and bump the generation when it changed (test `commits_from_another_connection_bump_the_generation`). Cross-process edits therefore become visible within about 1 s; this also fixes the same blind spot the settings cache already had. Provider rows are cached *unresolved* and keychain references are resolved on every read, so results are identical to querying (test `provider_and_proxy_config_caches_see_every_write` covers direct SQL writes, endpoints, current/failover changes, proxy config updates, a rolled-back transaction and deletes). This is a cache-with-invalidation rather than the proposed `ArcSwap<ProxyRuntimeConfig>` snapshot: it needs no change event wiring and every writer (UI, sync import, CLI) invalidates it for free. Benchmark: `proxy::e2e_tests::proxy_overhead_benchmark` (`#[ignore]`, run with `--ignored --nocapture`) sends 50 concurrent streaming requests (20 chunks, 5 ms apart) directly and through the proxy while a thread issues UI reads. On a **debug** build in this container: direct p95 138 ms, proxied p95 213 ms (added p95 ~75 ms, dominated by unoptimised per-chunk processing on 4 workers), UI reads p95 0.1 ms, max 15 ms. Still open: (1) the < 5 ms added-p95 criterion needs a release-build run of that benchmark, which was not done here (shared disk too small for a second release target dir); (2) a reader pool / DB thread with `spawn_blocking` was not added: with WAL and the caches, a warm proxy request does no reads, and the per-request write left on the hot path is `update_provider_health_with_threshold` in `record_result`; moving that behind the usage batch writer is the natural next step if the release benchmark misses the target.
**Type** refactor/perf · **Priority** P1 · **Size** M · **Area** `database/mod.rs:~49, 108`, `proxy/handler_context.rs:~106`, `proxy/provider_router.rs:~53–91`

**Problem.** One `std::sync::Mutex<Connection>`, with no WAL and no `busy_timeout`. Every proxied request runs about 3–5 synchronous queries on tokio workers (config reads, plus `get_all_providers` with JSON parsing), all serialised behind the same mutex as UI queries and usage logging. Under streaming load the UI stalls and latency rises.

**Tasks**
- [ ] `PRAGMA journal_mode=WAL; synchronous=NORMAL; busy_timeout=5000; foreign_keys=ON` at open. Set DB file permissions to 0600.
- [ ] A small `r2d2_sqlite` pool (1 writer + N readers) or a dedicated DB thread with an mpsc channel. Wrap every async call with `spawn_blocking`.
- [ ] A `ProxyState` config snapshot (`Arc<ArcSwap<ProxyRuntimeConfig>>`) refreshed on a settings or provider change event, so the hot path does no DB reads.
- [ ] Batch usage-log inserts (channel + flush every 250 ms or 50 rows).

**Acceptance criteria**
- A benchmark of 50 concurrent streaming requests through the mock upstream shows p95 added proxy overhead < 5 ms, and UI commands stay < 50 ms during the load (record before/after numbers in the PR).

### REF-05 · ✅ Done · DB schema: single-source migrations, pricing seed as a resource, numeric costs
> The 174 built-in prices and 27 guarded repairs moved from ~1,230 lines of Rust tuples into `src-tauri/src/resources/model_pricing.json`, loaded once with `include_str!` and serde. A dump of the seeded table is byte-identical before and after, and tests cover resource validity (unique IDs, non-negative prices) and that repairs only touch rows still at the old built-in values. A `seed_version` gate was **not** added: seeding measured 1.7 ms per start on a file-backed WAL DB, and since `model_pricing` is synced between devices a stored version would need extra invalidation on sync import, so the complexity isn't worth it. Single-source DDL: **not done, deliberately.** The acceptance criterion it serves, "fresh vs upgraded schema diff is empty", is already enforced by `upgraded_v1_schema_matches_fresh_install` and `upgrades_from_intermediate_versions_match_fresh_install` (from v1, v5, v10, v12, v14 and v16; they also check row survival and `integrity_check`), so the two DDL copies cannot drift silently. Deleting either copy is risky. The migrations' `CREATE TABLE IF NOT EXISTS` blocks let each migration run on its own (several tests migrate a seeded old schema without `create_tables`), and making fresh installs replay v0→v17 would change startup on every user's database. Numeric cost columns: **done with nano-USD** (maintainer decision 2026-12-01; micro-USD would round sub-µUSD requests to 0). Schema v18 adds `total_cost_nanos INTEGER` (1 USD = 1e9) to `proxy_request_logs` and `usage_daily_rollups`. AFTER INSERT / AFTER UPDATE OF `total_cost_usd` triggers keep it in sync for every writer (proxy batch writer, session importers, backfill, sync import, rollup upserts), so no insert site needed dual-writing. The migration backfills existing rows; `ensure_cost_nanos` also runs from `create_tables`, so the fresh-vs-upgraded drift tests stay green. The 13 cost `SUM(CAST(… AS REAL))` aggregates in `usage_stats.rs`, `session_usage.rs` and `usage_rollup.rs` now sum exact integers. Equality and `<= 0` checks still compare the exact text. Tests cover backfill, insert / update / replace triggers, rollups, 0.3 µUSD → 300 nanos, and an exact 10,000-row sum. The TEXT columns remain authoritative for this release; dropping them is the follow-up the ticket planned.
**Type** refactor · **Priority** P2 · **Size** M · **Area** `database/schema.rs`

**Problem**
- `create_tables_on_conn` re-declares tables that migrations also create: `proxy_request_logs` at ~197/676, `model_pricing` at ~236/709/1254, `usage_daily_rollups` at ~277/1105/1313. That is two sources of truth that can drift.
- About 880 lines of pricing seed (`~1516–2398`) plus repair logic (`~2398–2746`) run on every startup.
- Costs are stored as `TEXT` (`total_cost_usd TEXT`), so every aggregate needs a CAST and sorting can be lexicographic.

**Tasks**
- [ ] Fresh installs run the same ordered migration list (consider `rusqlite_migration`). Delete the duplicate DDL.
- [ ] Move pricing to `src-tauri/resources/model_pricing.json` with a `seed_version`, and re-seed only when the version increases. This also prepares for FEAT-05.
- [ ] Migration v16: add `*_cost_micros INTEGER` columns, backfill them, and switch queries to them. Keep the TEXT columns for one release, then drop them.

**Acceptance criteria**
- INFRA-10 passes. The fresh vs. upgraded schema diff is empty. Startup time with an existing DB improves (measure it).

---

# Phase 2 — Core refactors (`v3.19.0`)

### REF-10 · `AppLiveAdapter` trait for per-app live config and takeover · ✅ Done
> `Capabilities` slice is in place. `src-tauri/src/app_capabilities.rs` holds the single per-app feature table (`AppType::capabilities()`: proxy takeover, MCP, skills, prompts, profiles). A test pins it against the existing gates (`McpApps`/`SkillApps::is_enabled_for`, `prompt_file_path`, `ProfileScope::for_app`). `prompt_file_path` now gates on it, and it is served by the `get_app_capabilities` command. A drift test exports it as `src/config/appCapabilities.generated.json`, and the frontend derives `SKILLS_APP_IDS`, `MCP_APP_IDS`, `PROMPTS_APP_IDS` and `PROFILES_APP_IDS` from that file. `PROXY_TAKEOVER_APPS` stays a literal for its union type, and `tests/config/appCapabilities.test.ts` pins it to the table. The `AppLiveAdapter` trait (`services/proxy/live_adapter.rs`: `read_live`, `write_live`, `detect_takeover`) is implemented for Claude, Codex, Gemini and Grok Build behind a `live_adapter(app)` registry, which a test pins to `capabilities().proxy_takeover`. The four pure dispatch matches now use it: `sync_live_to_provider`, `backup_live_config_strict`, `write_live_config_for_app` and `detect_takeover_in_live_config_for_app`. The per-app loops are also gone: `sync_live_to_providers`, `backup_live_configs` and `detect_takeover_in_live_configs` iterate `live_adapters()`, as do `restore_live_configs`, the stop-time enabled-flag reset and the port-change live refresh (via `ProxyTakeoverStatus::is_taken_over`). `restore_live_config_for_app_inner` writes backups through `adapter.write_live`. `strip_takeover` (placeholder cleanup) is now an adapter method, and `cleanup_takeover_placeholders_in_live_for_app` dispatches through it. Applying takeover is now adapter code too: `apply_takeover`, `write_takeover` and `takeover_url`, with the provider rules expressed as `takeover_uses_provider` and `takeover_is_all_or_nothing` (Codex). `takeover_live_configs`, `takeover_live_config_strict` and `takeover_live_config_best_effort` are each a few lines over the registry, and the round-trip test also checks that a best-effort refresh is idempotent. `live_takeover_matches_current_proxy` uses `detect_takeover` plus `live_points_at(takeover_url)`, so no per-app `match` is left on the takeover path; the direct per-app live calls that remain are inside the adapters' own implementations. MCP projection has its own registry, `services/mcp_target.rs` (`McpTarget`: `upsert`, `remove`, and `project`, batched for Claude/Codex/Gemini). It covers all six MCP apps and is pinned to `capabilities().mcp`. `McpService`'s three per-app matches and its hard-coded OpenClaw/Claude Desktop skip now dispatch through it. File-level snapshots for the additive apps are in place: `additive_app_live_files_match_snapshots` adds two providers, deletes one, and compares the OpenCode/OpenClaw/Hermes live files byte-for-byte with `src-tauri/tests/fixtures/live_snapshots/*.snap`, regenerating and failing on drift. The Claude Desktop 3P profile has a snapshot too: its writer is path-injected (only the path lookup is macOS/Windows-only), so `claude_desktop_live_files_match_snapshot` runs on every platform against a temp home. Over pre-existing user files (an MCP server in the normal config, an org policy in the 3P config, a user profile in `_meta.json`) it applies a direct provider, switches to a proxy provider and restores official, and compares all four files after each step with `tests/fixtures/live_snapshots/claude-desktop.snap`. The snapshot pins that user keys survive, that release strips only CC Switch's gateway keys from `enterpriseConfig`, and that `appliedId` falls back to the user's own profile. Round-trip tests cover every adapter (`takeover_round_trip_restores_live_for_every_adapter`: seed → takeover detected → release restores the identical live config; the test fails if an adapter has no case). `takeover_is_refused_for_apps_without_live_adapter` covers the remaining app (Claude Desktop). OpenCode, OpenClaw and Hermes joined the registry with FEAT-09.

**Type** refactor · **Priority** P1 · **Size** L

**Problem.** `AppType` has 8 variants (`app_config.rs:~370`). There are 37 `match app_type` sites and 584 `AppType::` references across services, commands and proxy. Takeover is hand-written four times: `cleanup_*_takeover_placeholders` (`services/proxy.rs:~2035–2140`), `is_*_live_taken_over` (`~2200–2270`), and `read_*_live`/`write_*_live` pairs (`~2776–3010`). About 20% of recent fixes are in this area.

**Proposed design**
```rust
pub trait AppLiveAdapter: Send + Sync {
    fn app(&self) -> AppType;
    fn live_paths(&self) -> LivePaths;
    fn read_live(&self) -> Result<LiveConfig, AppError>;
    fn write_live(&self, cfg: &LiveConfig) -> Result<(), AppError>;      // atomic
    fn supports(&self) -> Capabilities;                                 // proxy, mcp, prompts, profiles, ...
    fn apply_takeover(&self, cfg: &mut LiveConfig, proxy: &ProxyEndpoint) -> Result<(), AppError>;
    fn detect_takeover(&self, cfg: &LiveConfig) -> bool;
    fn strip_takeover(&self, cfg: &mut LiveConfig);
    fn project_mcp(&self, cfg: &mut LiveConfig, servers: &[McpServer]) -> Result<(), AppError>;
    fn extract_common_config(&self, cfg: &LiveConfig) -> Option<CommonSnippet>;
}
```
- An `AdapterRegistry` keyed by `AppType`. `Capabilities` replaces the scattered "app X doesn't support Y" checks, and the frontend gets it through one `get_app_capabilities` command, which replaces UI-side `appId ===` gates.

**Tasks**
- [ ] Define the trait and implement it for Claude and Codex first, the two most-patched apps, with the existing behaviour kept byte-for-byte (snapshot tests of the written files).
- [ ] Port Gemini, Grok, Claude Desktop, OpenCode, OpenClaw and Hermes.
- [ ] Replace `match app_type` in takeover, backup/restore and MCP projection with registry calls.

**Acceptance criteria**
- Snapshot tests of the live files after switch, takeover and restore are identical before and after the refactor for all 8 apps. Adding a 9th app needs one new adapter file plus a registry line on the backend.

### REF-11 · Split `services/proxy.rs` (7,215 lines, ~3,181 production lines) · ✅ Done
> `services/proxy.rs` 7,262 → 2,289 lines: tests → `proxy/tests.rs`; `impl ProxyService` split across `proxy/claude_takeover.rs` (model-field injection), `proxy/takeover_detect.rs` (detection, placeholder cleanup, crash recovery) and `proxy/live_io.rs` (per-app live read/write). The hot-switch path is separated: `proxy/hot_switch.rs` (≈500 lines) holds `update_live_backup_from_provider`, `hot_switch_provider(_inner)`, `switch_proxy_target`, the MCP/auth preservation helpers and the Codex takeover projection helpers. The moved private methods became `pub(super)`. The takeover backup / apply / restore orchestration moved to `proxy/takeover_live.rs` (≈330 lines, next to `live_adapter.rs`). services/proxy.rs is now 1,269 lines (from 7,262) and holds only the lifecycle entry points (start / stop / `set_takeover_for_app` / crash recovery) and status/config. All 1,206 proxy tests pass unchanged.
**Type** refactor · **Priority** P1 · **Size** L · **Depends on** REF-10

| New module | Moves from (approximate) |
|---|---|
| `services/proxy/lifecycle.rs` | server start/stop/restart and status (518–1370) |
| `services/proxy/takeover.rs` | takeover orchestration over `AppLiveAdapter` (1372–2140) |
| `services/proxy/live_backup.rs` | backup/restore of live configs |
| `services/proxy/crash_recovery.rs` | crash detection and startup restore (2148–2270) |
| `services/proxy/hot_switch.rs` | hot provider switch and `switch_locks` (2395–2700) |
| `services/proxy/config.rs` | proxy and circuit-breaker config API (3012+) |
| `services/proxy/tests/*.rs` | the existing test module |

**Acceptance criteria**
- No file over 1,000 production lines. Pure move plus adapter calls, no behaviour change. INFRA-08 is green.

### REF-12 · Split `proxy/forwarder.rs` mega-functions · ✅ Done
> `proxy/forwarder.rs` 5,087 → 2,689 lines: tests → `forwarder/tests.rs`, stateless helpers (endpoint rewrites, error summaries, header/body overrides, log summaries) → `forwarder/helpers.rs`. `forward` started shrinking: the anthropic-beta computation (`outbound_anthropic_beta`, covering native Claude, Codex→Anthropic emulation and the `[1m]` context marker) and the tracing/CDN header strip list (`is_stripped_infrastructure_header`) are now pure helpers with unit tests. The ~215-line ordered outbound-header construction is now `build_outbound_headers(OutboundHeaderInputs { … })` in `forwarder/helpers.rs`, moved verbatim behind a destructured input struct. It strips hop-by-hop, private and tracing headers, replaces `host` and auth in place, and appends accept, user-agent and anthropic headers as needed. `forward` is ~1,150 → ~900 lines. In `forward_with_retry_inner`, the success bookkeeping (circuit-breaker success, current-provider update, success stats, failover count and async provider switch, `ForwardResult`) was copied four times: on the main path and in the media, thinking-signature and budget rectifier retries. A normalized comparison confirmed the copies were identical, and they are now one `commit_success` (the main path still records its latency sample). The post-rectifier failover decision is the pure `rectifier_retry_should_fail_over` (timeouts, forward failures and upstream 5xx fail over; 4xx, invalid request, transform, payload-size and auth errors return to the client), with a unit test. `forward_with_retry_inner` is ~790 → 614 lines; all proxy tests (INFRA-08 harness included) pass unchanged. The three rectifier retry tails (media fallback, thinking signature, thinking budget: retry on the same provider, then commit, fail over, or return) are now `retry_same_provider(&AttemptCtx, body, RetryLabels)` returning `RetryOutcome`. Each path keeps its exact log codes (RECT-002/003/011/012, [Media]). The four copies of "client error: release the permit neutrally, count a failure, return" are `reject_client_error`; both were matched with a strict pattern, so only identical copies were replaced. `forward_with_retry_inner` is now 485 lines. From `forward`, the Copilot optimizer step (classify, then sanitize / merge / strip / downgrade, then deterministic ids, in the order copilot-api requires) moved to `optimize_copilot_request`, and the two Codex request conversions to `build_codex_chat_body` and `build_codex_anthropic_body`; the latter also reports whether the `[1m]` marker was stripped. The managed-account token fetches are `copilot_auth` and `codex_oauth_auth` (the latter also returns the account id used for `ChatGPT-Account-Id`). The Copilot dynamic endpoint is `copilot_api_endpoint`, and the final URL decision is the pure `resolve_upstream_url` (Gemini native, the "full URL" switch, and the pasted-full-endpoint fallbacks on the Codex paths that prevent `/v1/messages/v1/messages`), unit-tested. `forward` is 909 → 625 lines. Finished: `forward` is now a ~125-line sequence of phases. `forwarder/request_build.rs` holds the request side: `RouteFlags::new` (full-URL / Copilot / Codex bridge / official passthrough / additive flags), `map_request_model` (model routing, thinking normalisation, `[1m]` strip, Copilot normalisation and optimizer), `effective_base_url` (Copilot dynamic endpoint), `prepare_request` + `convert_request_body` (API-format resolution, endpoint rewrite, URL, body conversion, private-field filter and body overrides, outbound model), `outbound_auth` (managed-account tokens, sensitive marking, `ChatGPT-Account-Id`, Codex OAuth session headers, Copilot optimizer headers) and `assemble_outbound_headers`. `forwarder/send.rs` holds `send_upstream` (timeouts, pooled reqwest vs header-case-preserving hyper path) and `finish_upstream_response` (2xx priming and semantic validation, error-body decompression, inspector finish). `forward_with_retry_inner` is a ~155-line loop over `forwarder/retry.rs`: `admit_provider` (budget + breaker permit), `mark_attempting`, `half_open_permit_guard`, `handle_attempt_error` (media → thinking-signature → thinking-budget rectifier, each its own method, then `fail_over_or_return`) and `finish_without_success`; the NonRetryable branch was an identical copy of `reject_client_error` and now calls it. `build_outbound_headers` (239 lines) is split into a per-header `place_client_header` and `append_missing_headers`. Every function in `forwarder*` is now ≤ ~150 lines (largest: `forward_with_retry_inner` ~155, `place_client_header` ~150, mostly comments). New test `failover_decision_table_by_status_and_error_kind` pins which statuses / error kinds fail over. All 1,272 proxy tests (INFRA-08 e2e and INFRA-09 goldens included) pass unchanged; code was moved verbatim, log codes untouched. The ticket's `validate.rs` / `error_log.rs` / `url_rewrite.rs` files were not created: those helpers already live in `forwarder/helpers.rs` from the earlier split, and splitting that file further was not needed for the function-size goal.
**Type** refactor · **Priority** P1 · **Size** L

**Problem.** `forward_with_retry_inner` (~386–1114, about 730 lines) and `forward` (~1114–2234, about 1,120 lines) are each a single function, plus response validation, error categorisation and URL rewriting (~2711–3160).

**Tasks**
- [ ] `forwarder/request_build.rs` (headers, auth, URL rewrite), `forwarder/retry.rs` (a retry/failover loop as a small state machine), `forwarder/validate.rs` (detecting semantic errors in 2xx bodies), `forwarder/error_log.rs`, and `forwarder/url_rewrite.rs`.
- [ ] Every function under about 150 lines. Unit tests for the retry decisions (which status codes and body errors trigger failover).

**Acceptance criteria**
- INFRA-08 and INFRA-09 green. No behaviour change.

### REF-13 · `ProtocolBridge` with a canonical intermediate representation · 🟡 PRs 1–4 done; quirk collapse and size target open
> PR 1 is done. `proxy/providers/stop_reason.rs` adds a canonical `StopReason` with parsers for OpenAI Chat `finish_reason`, Gemini `finishReason`, Responses `status`/`incomplete_details` and Anthropic `stop_reason`, plus projections to Anthropic and to Responses `(status, reason)`. The six per-bridge mappings now delegate to it. That fixed a divergence where non-streaming Gemini replied `end_turn` for an unknown `finishReason` with tool calls, while streaming replied `tool_use`. Every production stream parser already goes through `proxy/sse.rs` (`take_sse_block` / `take_sse_block_resume`); the remaining `split("\n\n")` copies are in test modules. All golden fixtures pass.
>
> PR 2 is done. `proxy/providers/canonical/` holds the canonical model (`Request`, `Message`, `ContentPart`, `Tool`, `ToolChoice`, `Usage`, `StopReason`, `Response`, and a block-structured `StreamEvent`), the `ProtocolCodec` trait, a generic stream driver (`canonical/stream.rs::bridge_sse_stream`: bytes → `SseEvent` → `decode_stream` → canonical → `encode_stream` → bytes) and two codecs: `anthropic.rs` (request decode, response encode, stream encode) and `openai_chat.rs` (request encode, response decode, stream decode). Directions no bridge needs yet return `TransformError` from the trait's default methods; PR 3 fills in Anthropic request encode / response decode / stream decode for the Codex→Anthropic bridge. `proxy/sse.rs` gained `SseEvent` (`parse_block` / `to_wire`).
>
> The Claude ⇄ OpenAI Chat bridge (`transform::anthropic_to_openai_with_reasoning_content`, `transform::openai_to_anthropic`, `streaming::create_anthropic_sse_stream`) now dispatches on `canonical::CANONICAL_CHAT_BRIDGE`. **The flag defaults to the new path (`true`)** because parity is exact: the old bodies are kept as `legacy_*` and `canonical/parity_tests.rs` compares the serialised bytes (key order included; `serde_json` uses `preserve_order`) of both paths for all 9 `anthropic_to_openai` golden fixtures plus 22 request edge cases (each with `preserve_reasoning_content` off and on), 16 Chat responses (including the three error shapes) and 10 Chat SSE streams. Each stream is fed whole and in 1-, 3- and 17-byte chunks, with and without a transport error at the end, and the chunk sequences must match. The existing `transform`/`streaming`/handler unit suites pass on both settings of the flag. No callers changed, and `forwarder.rs` is untouched. Cross-cutting passes stayed where they were: `clean_schema` is called from the Chat encoder, the billing-header strip and `resolve_reasoning_effort` are called from the Anthropic decoder, and `prompt_cache_key` / `stream_options.include_usage` are still injected in `claude.rs`.
>
> *Divergences:* the two paths produce identical output. Some legacy quirks are deliberately reproduced, and the canonical model must keep them until the legacy path is deleted. (1) Sampling parameters (`max_tokens`, `temperature`, `top_p`, `stop_sequences`, `stream`), tool `description` and unrecognised `tool_choice` values are held as raw JSON and passed through verbatim. (2) Non-streaming usage truncates `input_tokens`/`output_tokens` to `u32` and also reads `input_tokens_details.cache_write_tokens`. The streaming decoder keeps the old typed chunk structs, so a chunk whose usage fields are `null` or overflow `u32` is dropped whole. Streaming and non-streaming usage therefore still differ, as they did before. (3) A Chat tool-call index is given an Anthropic block index the first time it is seen, even if the call is later aborted by the Copilot whitespace guard, so block indices can have gaps. (4) Information the Chat side never needed is lost at decode time: thinking `signature`, `tool_result.is_error`, URL image sources (they become `data:image/png;base64,`) and server-tool fields. PR 3 must add these to the model before `Anthropic.encode_request` exists.
>
> *Line counts:* before, the Claude⇄Chat converters were 724 + 709 = 1,433 non-test lines (`transform.rs` + `streaming.rs`; about 250 of the `transform.rs` lines are helpers shared with other bridges). PR 2 adds 1,560 non-test lines (`canonical/mod.rs` 307, `anthropic.rs` 311, `openai_chat.rs` 853, `stream.rs` 89) plus 408 lines of parity tests and about 35 lines of flag/`SseEvent` glue. About 1,240 legacy lines (`legacy_*` bodies and their private helpers) become removable once the flag is retired. Net bridge code only falls once PRs 3–4 reuse these codecs for the Responses and Gemini bridges.
>
> PR 3 is done. `canonical/openai_responses.rs` adds the OpenAI Responses codec (request decode, response encode, stream encode). `canonical/anthropic_upstream.rs` adds the Anthropic directions the Codex→Anthropic bridge needs (request encode, response decode, stream decode). `canonical/openai_chat_codex.rs` adds the Chat directions the Codex→Chat bridge needs (request encode, response decode, stream decode), selected by `OpenAiChatCodec::for_codex`. The roadmap asked for Chat request decode / response encode / stream encode, but the Codex→Chat bridge has Chat as its upstream, so it needs these three directions instead. Before Anthropic request encoding, the canonical model gained the fields PR 2 dropped: `Reasoning.signature`, `ToolResult.is_error`, `ImageSource::{Base64, Url, OpenAi}`, `Document`, `File`, `Audio`, `Refusal`, and `Opaque` for Anthropic-native blocks (server-tool blocks, and signed thinking replayed through Responses `encrypted_content`). The Anthropic decoder now fills these. The Claude→Chat encoder ignores them, so PR 2 parity is unchanged; a URL image still becomes `data:image/png;base64,` on that path. The model also gained `Message.reasoning`, `ToolUse.arguments`, `Tool.strict` / `openai_function`, `Request.reasoning` / `parallel_tool_calls` / `openai_passthrough`, `Response.created` / `openai_usage`, `Usage.reasoning_tokens`, and the stream events `Metadata`, `ToolUseStop`, `BlockStart::NativeReasoning`, `BlockDelta::{Signature, ToolIdentity}`. `stream.rs` gained `bridge_sse_block_stream`, a block-level driver: one event per SSE block (`SseEvent::from_block`), it stops on an upstream error event, holds a buffer that looks like a JSON document, and passes the residual buffer to `finish_stream_with_residual`.
>
> Both Codex bridges now dispatch on new flags in the same style as PR 2: `canonical::CANONICAL_CODEX_CHAT_BRIDGE` (`responses_to_chat_completions_with_reasoning`, `chat_completion_to_response_with_context`, `create_responses_sse_stream_from_chat_with_context`) and `canonical::CANONICAL_CODEX_ANTHROPIC_BRIDGE` (`responses_request_to_anthropic`, `anthropic_response_to_responses_with_context`, `create_responses_sse_stream_from_anthropic_with_context`, `responses_sse_events_from_anthropic_message`). **Both default to the new path (`true`)** because parity is exact. The old bodies are kept as `legacy_*`. `canonical/codex_parity_tests.rs` compares the serialised bytes of both paths for:
> - requests: all 7 Codex request golden fixtures plus the 5 Responses requests in the `anthropic_to_responses` expectations, and 109 more request edge cases (a full history covering every item, content and reasoning-placement branch, 60 combinations of model × reasoning × `tool_choice` × sampling / token / passthrough fields, every `tool_choice` with and without tools, thinking-history validation). Every request goes through both bridges, with 7 Chat reasoning configs and 2 Anthropic `max_tokens` defaults.
> - responses: all 6 Codex response golden fixtures, 12 Chat responses and 10 Anthropic responses (Anthropic ones also through the JSON-to-SSE replay), each with an empty and a full Codex tool context.
> - streams: 18 Chat SSE streams and 18 Anthropic SSE streams, each with both tool contexts, fed whole and in 1-, 3- and 17-byte chunks, with and without a transport error at the end.
>
> The existing `transform_codex_*` / `streaming_codex_*` / handler unit suites pass with both flags on and with both off. `forwarder.rs` is untouched; `build_codex_chat_body` / `build_codex_anthropic_body` keep their signatures. Cross-cutting passes stayed where they were and are reused from the legacy files: `CodexToolContext` (tool flattening and name restoration), `collapse_system_messages_to_head`, `backfill_tool_call_reasoning_placeholders`, `apply_reasoning_options`, `inject_openai_stream_include_usage`, the Anthropic history clean-up (`drop_incomplete_tool_turns` etc.), `trailing_turn_supports_thinking`, the effort / thinking-budget mapping, the Read `pages:""` sanitiser and the `codex_responses_sse` builders. The `[1m]` suffix, Claude Code system prompt and cache injection stay in `forwarder.rs`.
>
> *Divergences:* the two paths produce identical output on the whole corpus. One mutation-test survivor is an equivalent mutant: the per-tool streamed reasoning `trim_start` can't be observed because the item builder trims again. Exact parity has a structural cost. The two legacy Codex bridges read the same Responses input differently and produce differently shaped Responses output. Both codecs therefore take a `CodexBridge::{Chat, Anthropic}` switch saying which legacy behaviour to reproduce:
> - *reading:* untrimmed vs trimmed system text; `type:"text"` parts accepted vs ignored; whitespace-only text kept vs dropped; `call_id` that is not a string (Chat keeps `""`, Anthropic falls back to `id`); incomplete tool calls kept vs dropped; lenient vs strict function-argument parsing; plaintext reasoning attached as `reasoning_content` vs only signed thinking replayed; bare `input_*` items keeping their role vs being forced to `user`; tool output flattened to a string vs structured blocks.
> - *grouping:* Chat-style turns with pending reasoning vs Anthropic-style same-role merging.
> - *output:* item ids `{id}_msg` / `rs_{id}` vs `{id}_msg_{n}` / `rs_{id}_{n}`; the Chat bridge re-sends the custom-tool input delta at the end, and still emits `response.failed` after `response.completed`.
>
> These, the raw-JSON passthroughs (`model`, `reasoning`, `openai_function`, `openai_usage`), and the Chat-vs-Anthropic usage key orders are deliberate legacy quirks. PR 4 should pick one behaviour per quirk, regenerate the goldens, and drop `CodexBridge`.
>
> *Line counts:* before, the two Codex bridges were about 4,890 non-test lines (`transform_codex_chat.rs` 1,838 + `streaming_codex_chat.rs` 845 + `transform_codex_anthropic.rs` 1,437 + `streaming_codex_anthropic.rs` ~770). PR 3 adds about 3,120 non-test lines (`openai_responses.rs` 1,471, `openai_chat_codex.rs` 861, `anthropic_upstream.rs` 790), about 280 lines of model, flag, driver and `SseEvent` glue, and 909 lines of parity tests. About 2,700 legacy lines (the `legacy_*` bodies and their private helpers) become removable once the flags are retired. About 1,000 lines of shared helpers that the codecs reuse from the legacy files (`CodexToolContext`, item builders, usage mapping, history clean-up) must move under `canonical/` first. As after PR 2, net bridge code only falls after the legacy paths are deleted.
>
> PR 4 is done, except for the quirk collapse and the size target. `canonical/gemini.rs` adds the Gemini Native codec (request encode, response decode, stream decode), with the Gemini-only state inside the codec: the shadow store (borrowed for non-streaming calls, shared `Arc` for streams), the schema-hint tool-argument rectifier, and the synthesized `gemini_synth_*` ids that are stripped again before going upstream. `anthropic_to_gemini_with_shadow`, `gemini_to_anthropic_with_shadow_and_hints` and `create_anthropic_sse_stream_from_gemini` now run `Anthropic.decode → canonical → Gemini.encode` and back (new entry points `canonical::{anthropic_request_to_gemini, gemini_response_to_anthropic, gemini_stream_to_anthropic}`). The Gemini stream uses the block driver, which gained one hook, `propagate_transport_error`: Gemini keeps handing a transport error to the client as `Err` instead of a `stream_error` event, as before. Before the old code was deleted, `canonical/gemini_parity_tests.rs` compared the serialised bytes of both paths, shadow-store contents included and synthesized ids normalised, for all 5 + 3 Gemini golden fixtures, 24 request edge cases (each without and with a seeded shadow store), 12 responses (with and without schema hints) and 9 streams (whole and in 1/3/17-byte chunks, with and without a transport error, with and without a shadow store). *Deliberate divergences:* (1) Claude Code's `x-anthropic-billing-header` is now stripped from the system instruction, as on the Chat path; (2) a `[DONE]` block is skipped rather than pausing block processing until the next network chunk; (3) inputs the canonical model cannot tell apart behave like their well-formed twin: string `tool_choice: "any"` maps to `ANY` instead of an error, a missing `messages` array sends `contents: []`, and an image with a non-`base64`/`url` source type (or a `url` source that also carries `data`) is sent as inline data instead of being rejected.
>
> The legacy pairwise code is deleted. That covers PR 2's `legacy_*` in `transform.rs` / `streaming.rs`, PR 3's in the four Codex files and the Gemini ones, the three `CANONICAL_*` flags, and every private helper that became dead (removed iteratively until `cargo check` reported no dead code). Equivalence is still pinned: while both paths existed and matched byte for byte, the canonical outputs of all three parity corpora were recorded as SHA-256 snapshots (`tests/fixtures/bridge_parity/*.json`, one digest per case over all its variants, see `canonical/snapshot.rs`). The parity suites now compare against those snapshots (`*_matches_snapshot`; regenerate with `UPDATE_GOLDEN=1` only for intended changes). New codec round-trip tests in `canonical/gemini.rs` check that a Gemini response → Anthropic message → next request restores the real `functionCall` id and `thoughtSignature` through the shadow store and drops synthesized ids, that stream and non-streaming decoding agree, and that every canonical `tool_choice` maps correctly. All proxy tests pass (1,274 at commit time).
>
> *Line counts* (non-test lines of the bridge files plus `canonical/`): 11,724 before PR 2, 17,102 before this PR, **12,287 now** (−28% from the PR 3 peak, +5% from before the refactor). The roadmap's −40% target is **not met**, for two reasons. First, the deliberate quirk switches stay: `CodexBridge` and the PR 2 / PR 3 quirk lists are still reproduced, because collapsing them changes client-visible output and needs a reviewed snapshot update. Second, `transform_responses.rs` / `streaming_responses.rs` (Claude → Responses, about 2,400 lines) were never in the PR plan and are still hand-written pairwise code. Also still open: moving the ~1,000 lines of Codex helpers the codecs reuse (`CodexToolContext`, item builders, history clean-up) from the `transform_codex_*` files into `canonical/`. That move was skipped here to keep the diff reviewable.
**Type** refactor · **Priority** P1 · **Size** XL (split into 4 PRs) · **Depends on** INFRA-09

**Problem.** Five pairwise request/response converters plus five streaming converters (about 12.5k lines). Stop-reason mapping is written six times (`streaming.rs:~701`, `transform_gemini.rs:~1142`, `streaming_gemini.rs:~18`, `transform_codex_chat.rs:~1757`, `transform_codex_anthropic.rs:~116`, `transform_responses.rs:~358`). SSE `split("\n\n")` parsing is re-implemented 8 times even though `proxy/sse.rs::take_sse_block` exists. This is the single largest source of bug churn (~35%).

**Design**
- `canonical::{Request, Message, ContentPart (text|image|tool_use|tool_result|reasoning{encrypted?}), Tool, ToolChoice, Usage, StopReason, StreamEvent}`.
- `trait ProtocolCodec { fn decode_request; fn encode_request; fn decode_response; fn encode_response; fn decode_stream(&mut self, SseEvent) -> Vec<StreamEvent>; fn encode_stream(&mut self, StreamEvent) -> Vec<SseEvent>; }`, implemented for Anthropic Messages, OpenAI Chat, OpenAI Responses and Gemini.
- Any A→B bridge becomes `A.decode → canonical → B.encode`. Cross-cutting passes (cache-breakpoint injection, schema cleaning, media sanitiser, model mapping, `prompt_cache_key`) run once, on the canonical form.

**PR plan**
1. A canonical model + `stop_reason.rs` + a single SSE codec in `proxy/sse.rs`. Migrate the existing converters to use the shared pieces (low risk).
2. Anthropic and OpenAI Chat codecs; route `transform.rs` through them behind an internal flag; golden parity.
3. Responses codec; route both Codex bridges.
4. Gemini codec; delete the old pairwise files.

**Acceptance criteria**
- All INFRA-09 fixtures pass at each step. Total bridge code drops at least 40%. A new protocol needs one codec, not N converters.

### REF-14 · Split `commands/misc.rs` and unify the terminal launchers · ✅ Done (macOS manual checklist pending)
> `commands/misc.rs` 5,648 → 965 lines: tests → `misc/tests.rs`, remote version lookups + cache → `misc/remote_versions.rs`, CLI search paths → `misc/tool_paths.rs`, install/update command builders → `misc/lifecycle.rs`, installation enumeration + anchored upgrades → `misc/installations.rs`, provider/trusted-command terminal launchers → `misc/terminal.rs`. The primitives both launchers duplicated now live in `terminal_shared.rs`: POSIX single-quoting (`shell_single_quote` and `shell_escape` were two implementations), AppleScript escaping, PATH lookup (Linux `which_command` shelled out to `which`; it now uses the same PATH scan as session resume), and the Warp launch (self-deleting 0755 launcher script + `warp://action/new_tab` URL, previously copied in both). Unit-tested, including a quoting round-trip through `sh`. Not verified on macOS: this container has no macOS SDK, so the macOS-gated call sites (`applescript_string_literal`, `launch_macos_warp`) were checked by reading only; the Warp path needs a manual run before release. Tool-version probing (local shell, WSL, located-executable scan, env type / WSL distro detection) moved to `misc/versions.rs` and shell validation, terminal command-line building, provider env extraction and launch-cwd resolution to `misc/shell.rs`; **`commands/misc.rs` is now 416 lines of thin command wrappers (target < 500 met).** **One launcher now.** `src/platform/terminal/` holds the single `launch(&TerminalKind, &LaunchSpec)` API used by the provider terminal, trusted backend commands (Hermes dashboard) and session resume. `LaunchSpec { label, cwd, banner, command: Argv | TrustedLine, cleanup, after: InteractiveShell | WaitForKey }` is rendered by `script.rs` into one launcher (POSIX `sh`, or a batch file on Windows), written to a random owner-only temp file (previously a predictable `cc_switch_launcher_<pid>.sh` at 0755). Per-platform code only makes a terminal run that file: `macos.rs` (Terminal.app / iTerm2 AppleScript, Ghostty AppleScript with `open -na` fallback, Warp URI, `open -na` for Alacritty / kitty / WezTerm / Kaku), `linux.rs` (one merged emulator table, preferred first, PATH plus common-dir lookup) and `windows.rs` (`cmd /C start` for cmd / PowerShell / pwsh / Windows Terminal, falling back to cmd). `TerminalKind::parse` maps the setting / session target per platform (`iterm`, `iTerm` and `iterm2` are one kind now). Behaviour changes, all deliberate: session resume runs its command through the user's interactive shell like the provider terminal (so GUI-launched kitty/Alacritty/WezTerm see the user's PATH), with the command passed as argv; the provider config file holding the API key is deleted as soon as `claude` exits (the old `trap … EXIT` never fired because the script ends in `exec $SHELL`); Linux uses the session table's argv flags for both flows (`xfce4-terminal -x`, `mate-terminal -x`, `kitty` without `-e`); WezTerm/Kaku use `start [--cwd] --` for the provider flow too; a custom session template's `{command}` is now `sh <launcher>`. `session_manager/terminal` is now only input validation plus a `LaunchSpec`, and `commands/misc/terminal.rs` only builds specs. The macOS and Linux modules are compiled in tests on every Unix host, so the AppleScript / `open` argv builders (tests moved from the macOS-only test block) now run in Linux CI; the script renderer is tested for both shells (`sh -n` syntax check included). Linux and Windows clippy are clean. **Not verified:** the actual macOS launches (no macOS SDK here; `cargo check --target aarch64-apple-darwin` could not build the C dependencies). Before release, run the checklist by hand on macOS: Terminal, iTerm2, Ghostty (cold and warm), kitty, WezTerm, Kaku, Alacritty, Warp and a custom template, each for "open provider terminal", session resume and the Hermes dashboard.
**Type** refactor · **Priority** P1 · **Size** M · **Unblocks** FEAT-02

**Problem.** `commands/misc.rs` (5,414 lines) mixes tool-version probing and npm/PyPI/GitHub lookups (~153–1000), PATH discovery (~1290–1860), install/update command builders (~1946–2500), a complete second set of macOS/Linux/Windows terminal launchers (~2602–3320) and window theming. `session_manager/terminal/mod.rs` has its own macOS-only launcher, and the Warp URL code is duplicated (`terminal/mod.rs:~230` vs `misc.rs:~3076`).

**Tasks**
- [ ] `services/tools/{versions,install,paths}.rs`.
- [x] `platform/terminal/{mod,macos,linux,windows}.rs` with a single `launch(TerminalKind, LaunchSpec { argv, cwd, env })` API. Both the provider "open terminal" flow and session resume call it. Use SEC-05 escaping.
- [x] `commands/misc.rs` becomes thin command wrappers only (< 500 lines).

**Acceptance criteria**
- One terminal launcher implementation. All existing terminals (Terminal, iTerm, Ghostty, kitty, WezTerm, Kaku, Alacritty, Warp, custom) still work on macOS, verified manually with a checklist in the PR.

### REF-15 · Break up the `lib.rs::run()` bootstrap · ✅ Done
> Per-table startup imports/migrations → `bootstrap::run_startup_imports(&AppState)`; crash recovery, proxy-state restore and background usage sync → `bootstrap::spawn_startup_recovery(AppHandle)`. Deep-link routing moved to `bootstrap/deeplink.rs` (`handle_deeplink_url`, `redact_url_for_log`, with redaction unit tests); `bootstrap` is now a directory module. The macOS-only `RunEvent::Opened` branch still emits directly, so `Emitter` stays imported under `cfg(target_os = "macos")`. That build path could not be compiled here (only Linux and Windows targets are installed). lib.rs is 1,730 → 1,638 lines. The rest is split too: `bootstrap/logging.rs` (log plugin, previous-run log kept as `cc-switch.prev.log`), `bootstrap/storage.rs` (config.json validation loop, too-new DB precheck, DB init retry loop, JSON migration with the retry marker, and the two error dialogs; returns `None` to enter the recovery screen), `bootstrap/tray.rs` (tray builder plus the macOS template icon), `bootstrap/handlers.rs` (the ~350-entry `generate_handler!`), and `bootstrap/setup.rs` (the `setup` closure body, now `.setup(crate::bootstrap::setup::setup)`). `build.rs` and `tests/command_acl.rs` read the handler registry from its new file; the generated `permissions/app-sets.toml` is byte-identical, and the ACL test caught the move before the path was updated. **lib.rs is now 686 lines (from 1,730) and `run()` 241 lines (from ~1,460)**: builder plugins, window events and the `RunEvent` exit handling. Not done: driving the runtime handler from tauri-specta `collect_commands!`. Bindings use per-domain builders that exist only in drift tests, so one runtime builder would change the generated file layout. Linux and Windows clippy clean; the macOS-gated code (tray icon, silent-start tray policy) moved with its `cfg` and was reviewed by reading, since no macOS SDK is available here.
**Type** refactor · **Priority** P2 · **Size** M
`run()` is about 1,460 lines (~227–1689) covering setup, migrations, tray, deep links and a ~300-entry `generate_handler!`. Split into `bootstrap/{setup.rs, startup_restore.rs, tray.rs, deeplink.rs, handlers.rs}`. With REF-02, the handler list comes from tauri-specta's `collect_commands!`.

### REF-16 · ✅ Done · `AdditiveProviderStore` trait
> `services/provider/live.rs` defines `AdditiveProviderStore` (`APP`, `LABEL`, `live_entries()`), implemented by `OpenCodeStore`, `OpenClawStore` and `HermesStore`. The startup live-to-DB import, previously written three times, is now a single `import_additive_from_live::<S>()` that creates live-managed providers and updates changed ones. Per-app differences stay in `live_entries()`: OpenClaw skips entries with no models and names new providers after their first model, and only OpenCode syncs display names on update. The `import_*_providers_from_live` functions remain as one-line wrappers, and existing import tests pass unchanged. The format back ends (YAML/JSON5/JSON read and write) stay in their modules. `validate_config_toml` turned out not to be a real duplicate: Grok's version validates the `[models]` schema, while Codex's only parses, so both stay.
**Type** refactor · **Priority** P2 · **Size** M
`hermes_config.rs`, `openclaw_config.rs` and `opencode_config.rs` each expose `get_providers`/`get_provider`/`set_provider`/`remove_provider` over YAML, JSON5 and JSON. Extract a trait with format back ends and share the startup auto-import logic (the 3.17.0 fix "live edits sync into DB on startup" was implemented three times). Also deduplicate `validate_config_toml` (`codex_config.rs:~271`, `grok_config.rs:~63`).

### REF-17 · ✅ Done · Async-first service layer
> Done. `ProviderService::{switch, update, sync_current_provider_for_app, sync_current_to_live}`, `reapply_current_codex_official_live`, `ProfileService::{apply, apply_detailed}` and `import_provider_from_deeplink` are now `async fn`, as are the commands that call them (`switch_provider`, `update_provider`, `apply_profile`, `import_from_deeplink`). `ProxyService::disable_takeover_for_app_sync` became the async `disable_takeover_for_app`. The tray's provider and profile clicks run on `tauri::async_runtime::spawn` instead of `spawn_blocking`. The tray menu no longer blocks while the proxy is starting or stopping: it treats the proxy as running for that moment and rebuilds once the lock is released. `set_app_handle` uses `try_write`. The profile apply lock is now a `tokio::sync::Mutex`, because the guard is held across `await`. `clippy.toml` disallows `futures::executor::block_on` and `tauri::async_runtime::block_on`. Two production call sites keep an explicit `#[allow]`: the CLI's `run()` entry point, and `run_post_import_sync`, which runs on a `spawn_blocking` thread because the sync-own-write marker is thread-local. Tests drive the async calls with a `BlockOnExt::wait()` helper. Clippy's `let_underscore_future` lint caught one rollback path that would have silently dropped the `reapply` future; it is now awaited. 2,397 Rust tests pass.
> The 25 proxy-DAO methods (`get_proxy_config_for_app`, `get_live_backup`, provider-health calls, and the rest) were `async fn`s wrapping synchronous rusqlite calls under a mutex. They are now plain `fn`s. 113 `.await`s and `block_on` wrappers in production code and 108 in tests were removed by a compiler-driven script (each "not a future" error located the exact span) and re-verified by the full test suite. The tray's Auto-mode handler is now an `async fn` on `tauri::async_runtime::spawn` instead of a `spawn_blocking` closure calling `block_on`. Remaining `block_on` sites all await genuinely async proxy-service work (server start/stop, switch locks) from the synchronous `ProviderService::switch` path, plus a tray menu fallback. Removing them needs `switch` to become async, which ripples into its sync command callers.
**Type** refactor · **Priority** P2 · **Size** L · **Depends on** REF-04, FIX-08
Remove the 39 `futures::executor::block_on` calls (`services/provider/mod.rs`, `services/proxy.rs:~505, 929–951`, `tray.rs:~534–712`, `services/provider/live.rs:~1243`, `claude_desktop_config.rs:~918`). Make `ProviderService::switch` and its friends `async`. The tray menu handlers use `tauri::async_runtime::spawn`.
**Acceptance criteria**: `grep block_on src-tauri/src` returns 0 hits outside tests, and a clippy `disallowed-methods` entry keeps it that way.

### REF-18 · 🟡 Registry JSON + Desktop/OpenCode projections done, line target met; one-entry-per-vendor open · Vendor registry and per-app preset projection
> `src/config/vendors/registry.ts` holds the metadata (`websiteUrl`, `apiKeyUrl`, `icon`, `iconColor`, partner flags, `category`, `nameKey`) for the 56 vendors whose values were identical in every preset file. Each app's preset now spreads `...vendorMeta("<name>")` instead of repeating them. A dump of all seven preset arrays was deep-equal before and after (no behaviour change), and the preset files shrank by about 1,560 lines net. The repeated `templateValues` API-key block (96 copies) is now `apiKeyTemplate(placeholder?, label?)`, a factory so each preset keeps its own mutable `editorValue`; that removed another ~570 lines, again with deep-equal output. The registry is `as const` JSON data, ready for FEAT-05. `tests/config/vendorRegistry.test.ts` checks that every preset of a registry vendor matches the registry and that each entry is used by at least two apps. Drift fix: 22 missing values were filled from the other apps' presets. `apiKeyUrl` was missing for DeepSeek, Bailian, Kimi, ModelScope and BaiLing in several apps, and Codex lacked AiHubMix's icon and key URL, DMXAPI's key URL, and the AICodeMirror / CrazyRouter category. A dump diff confirmed only those 22 fields changed, and the 8 vendors that became consistent moved into the registry (64 total). Left as-is because they may be intentional: StepFun's international `.ai` URLs in Hermes, Kimi For Coding's differing key URLs, the Hermes-only `nameKey`s, and the DeepSeek / OpenRouter icon colours (OpenRouter's `#6566F1` may be a typo of Tailwind's `#6366F1`). `endpoints` / `models` in the registry: **not done, by measurement.** Of the 61 vendors that appear in more than one of the Claude / Codex / Gemini preset lists, only 1 has the same `endpointCandidates` in every app; the other 60 differ because each app speaks a different protocol (Anthropic-style vs OpenAI-style vs Gemini paths), and models differ the same way. A single per-vendor endpoint list would be wrong for nearly every vendor. The right shape is per-protocol endpoints (`{ anthropic?, openai?, gemini? }`), and that is the FEAT-05 remote-feed schema decision, so the `toXxxPreset(v)` projections wait for it. **Claude Desktop is now a projection.** Its presets were hand translations of the Claude Code presets ("翻译来源"), and a comparison showed every metadata field, `baseUrl`, `endpointCandidates`, `apiFormat` and OAuth type already identical. `toClaudeDesktopPreset(claudePreset, override)` derives them, and the model routes come from the three `ANTHROPIC_DEFAULT_*_MODEL` values: none → passthrough Claude routes (direct), all `anthropic/claude-*` → mapped routes (direct), otherwise branded routes through the proxy. `claudeDesktopProviderPresets.ts` keeps only the Desktop order and 13 typed overrides for genuine differences (`mode: proxy` for Bailian / OpenRouter / TheRouter, passthrough routes for Kimi For Coding / AtlasCloud / PIPELLM, 1M context for five relays, no `apiKeyField` for PatewayAI). The projected list deep-equals the former array (`tests/config/fixtures/claudeDesktopPresets.snapshot.json`, `toStrictEqual`), and the file went from 845 to ~330 lines, so preset code is down ~2,650 lines in total. A new Claude Code vendor reaches Desktop by adding its name to that list. Still open, and why: the OpenAI-protocol apps (Codex, OpenCode, OpenClaw, Hermes) cannot be projected from one another the same way, because their model lists, context windows, costs and `suggestedDefaults` differ per app and the per-protocol registry `endpoints` / `models` schema is the FEAT-05 feed decision; until then the 3,000-line target and "one registry entry per new vendor" are not met.
> **2026-12-01 update.** A deep-equal dump of every preset array (Claude, Claude Desktop, Codex, Gemini, Hermes, OpenClaw, OpenCode, universal) is now committed as `tests/config/fixtures/allPresets.snapshot.json` and checked by `tests/config/allPresetsSnapshot.test.ts` (`toStrictEqual`; regenerate with `UPDATE_PRESET_SNAPSHOT=1` only for an intentional preset change). The allow-list of intentional differences for this round is empty: the dump did not change. **OpenCode is now a projection of OpenClaw.** Measurement showed both describe the same endpoint and model list in two config shapes, so `toOpenCodePreset(openclawPreset, override)` derives the AI SDK package from the OpenClaw `api`, `options.baseURL` from `baseUrl`, `models` as `{ id: { name } }`, renames the `baseUrl` template value to `baseURL` and copies the template values (each preset keeps its own `editorValue`). 40 of the 59 OpenCode presets are projected (overrides: 11 base URLs — mostly the `/v1` suffix the Anthropic SDK needs — 2 SDK packages, one missing `setCacheKey`, one missing `name`); 19 stay hand-written because they have no OpenClaw counterpart (OpenCode Go, Oh My OpenCode…) or a genuinely different model list. `opencodeProviderPresets.ts` went from 1,528 to 835 lines, so preset code is down about **3,340 lines** in total — the 3,000-line target is met. **The registry is pure JSON**: the data moved to `src/config/vendors/registry.json` (the same shape as the FEAT-05 feed's `vendors` section); `registry.ts` keeps the types, the allowed field list (`VENDOR_META_KEYS`, mirrored by the Rust feed validator) and `vendorMeta()`, and a test checks fields and categories. **Still open, precisely:** "adding a new vendor to all apps touches one registry entry" is not met. Claude, Codex, Gemini, OpenClaw and Hermes presets remain hand-written per app because their model lists, context windows, costs, `suggestedDefaults` and endpoint shapes differ per app (60 of 61 multi-app vendors have different `endpointCandidates`; only 8 Hermes model lists equal the OpenClaw ones; OpenClaw `suggestedDefaults` follow no derivable rule for 46 of 58 presets). Getting there needs a per-protocol `endpoints` / `models` registry schema and accepting per-app model differences as data, which would change preset output and so needs a product decision rather than a refactor. The FEAT-05 feed ships per-app `presets` entries in the meantime.
**Type** refactor · **Priority** P1 · **Size** L · **Unblocks** FEAT-05

**Problem.** The `config/*ProviderPresets.ts` files total about 10.9k lines. 18 vendors appear in all 7 files and 63 vendors in 3 or more. About 2,200 lines are repeated metadata, and the `templateValues` apiKey/baseUrl boilerplate appears 125 times. Drift is already happening (FIX-04, a missing `apiKeyUrl`, model lists that differ per file), and every sponsor change edits 6–7 files (for example the SudoCode and Code0 changes in 3.17.0).

**Tasks**
- [ ] `src/config/vendors/registry.ts`: `Vendor { id, name, websiteUrl, apiKeyUrl, category, partner?, icon, iconColor, endpoints: { anthropic?, openaiChat?, openaiResponses?, gemini? }, models: ModelSpec[] (id, contextWindow, modalities) }`.
- [ ] Projections `toClaudePreset(v)`, `toCodexPreset(v)`, `toGeminiPreset(v)`, `toOpenCodePreset(v)`, `toOpenClawPreset(v)`, `toHermesPreset(v)`, `toClaudeDesktopPreset(v)`, plus a typed `overrides` map for genuine per-app exceptions.
- [x] Migration safety: a snapshot test asserting that projected presets deep-equal the current hand-written arrays (with an explicit allow-list for intentional fixes), then delete the old arrays.
- [x] Keep the registry pure JSON-serialisable data, so FEAT-05 can ship it remotely.

**Acceptance criteria**
- Adding a new vendor to all apps touches one registry entry. Preset code shrinks by at least 3,000 lines. The cross-app consistency test (INFRA-12) is green.

### REF-19 · 🟡 Adapter registry and payload snapshots in place; per-app state still in the form · `ProviderForm` per-app adapter registry
> **Latest pass.** Safety net first: `tests/components/providers/ProviderForm.presetPayloads.test.tsx` renders the real form for each of the 331 presets of Claude, Codex, Gemini, OpenCode, OpenClaw and Hermes, selects the preset, submits unchanged (confirming soft issues, filling the provider key of additive apps) and snapshots what reaches `onSubmit` (or the toast / form error when refused); time and UUIDs are pinned. The OMO Slim preset is skipped because selecting it never settles under jsdom. All 330 snapshots stayed identical across the following steps. `forms/adapters/<app>.ts` now export a `ProviderFormAdapter` (`forms/adapters/index.ts` is the registry): each lists its preset entries, applies a preset (resetting only its own state through a `PresetApplyContext`, returning the shared field values), resets its state for "custom", and declares static capabilities (full-URL base, model routing, local proxy overrides, pricing/budget section). The per-app field sections and config editors are dispatched through two app-keyed tables, and the additive apps' taken-key sources are one table. ProviderForm.tsx is 2,052 → 1,820 lines with 52 → 22 `appId ===` lines. **Still open:** the < 500-line / zero-branch target needs each app's state to move into an adapter `useAppState` hook. The remaining 22 lines are: 2 in the `ProviderForm` router (Claude Desktop / Grok Build forms), about 17 gating shared hooks by app (`useTemplateValues`, `useCommonConfigSnippet`, `useCodexCommonConfig`, `useGeminiConfigState`, `useGeminiCommonConfig`, the OpenCode / OpenClaw / Hermes live-id queries, the Claude api-format / key-field initialisers, the Codex custom-template effect, OMO initial settings), the Claude-only template validation and the OpenClaw suggested-defaults rebase in submit. Moving those hooks into the adapters means calling them conditionally per app, so `ProviderFormFull` must be keyed by app id, and `validateProviderSubmit` / `buildProviderMeta` / `selectSettingsConfig` need a per-app input object instead of the current flat one.
> `useProviderKeyLock` / pure `resolveProviderKeyLock()` replaced the two lock memos in `ProviderForm.tsx` (table-tested: additive apps, OMO exemption, loading state, non-additive apps). The three copies of the OpenCode / OpenClaw / Hermes provider-key validation in `handleSubmit` became one pure `validateAdditiveProviderKey()` (table-tested: empty, format, loading, duplicate, locked keys not counted as duplicates). The ~110-line `nextMeta` construction in `handleSubmit` is now the pure `buildProviderMeta()` (`forms/helpers/buildProviderMeta.ts`, together with `normalizeCodexChatReasoningForSave`). A differential test compares it with a verbatim copy of the old inline code over a 288-input grid (8 apps × category × Codex API format × OAuth/Copilot × two value variants) and finds them identical. The per-app `settingsConfig` construction in `performSubmit` (Codex `{auth, config, modelCatalog}` with the forced `wire_api` and default-model fill, Gemini `{env, config}`, OpenCode OMO/OMO Slim) is now `buildCodexSettingsConfig` / `buildGeminiSettingsConfig` / `buildOmoSettingsConfig` in `forms/helpers/buildSettingsConfig.ts`, moved verbatim and table-tested. Pre-submit validation is now the pure `validateProviderSubmit()` (`forms/helpers/validateProviderSubmit.ts`). It returns the first hard reject or the list of soft issues as i18n keys plus options, checked in the original order, and is table-tested. It merges the three copy-pasted OpenCode/OpenClaw/Hermes key checks into one. `detectManagedAuth()` replaces the Copilot/Codex-OAuth detection that was duplicated in `handleSubmit` and `performSubmit`. ProviderForm.tsx is 2,582 → 2,235 lines, with 89 → 76 `appId ===` branches. The submit-time per-app dispatch is now `forms/adapters/submitPayload.ts`: `selectSettingsConfig(app, category, sources)` (Codex / Gemini field editors, OpenCode OMO drafts, otherwise the trimmed JSON editor) and `resolveSubmitProviderKey(app, …)` (each additive app's own key; generated `omo-` / `omo-slim-` keys on create; unchanged on edit). Both are table-tested, and ProviderForm's `performSubmit` lost its two `appId ===` chains (2,235 → 2,218 lines). Later pass (the file had grown back to 2,244 lines with 71 `appId ===` lines): the three copy-pasted provider-key inputs (OpenCode / OpenClaw / Hermes, ~200 lines) are one `AdditiveProviderKeyField` component driven by a per-app wording table (i18n prefix plus Hermes' fallbacks), fed from an `additiveKeyBindings` table in the form, which `handleSubmit` also reads for the key it validates. `forms/adapters/perApp.ts` adds `forApp(appId, table, fallback)` (an app listed in the table keeps its own value even when it is empty) and `defaultSettingsConfigFor(appId)`, replacing the five-way default-config chain and the endpoint / API-key chains handed to `validateProviderSubmit`; the "custom preset" reset is a per-app handler table. Tested for all three apps (sanitising, duplicate vs locked, invalid format, loading) and for the lookups. ProviderForm.tsx is now 2,052 lines with 52 `appId ===` lines. Still open: those 52 branches, mostly in state setup (per-app hooks enabled by app, preset entries, preset application) and in field rendering (`appId === "x" && <XFormFields …/>` blocks and the config-editor chain), which need per-app form-section components owning their own state before ProviderForm can shrink toward the < 500-line target. Preset entry and preset application were not moved because REF-18 is restructuring the preset arrays they read.
**Type** refactor · **Priority** P1 · **Size** L

**Problem.** `ProviderFormFull` (`ProviderForm.tsx:~254`) has 28 `useState`, 16 memos and callbacks, and 95 `appId === "…"` branches. `handleSubmit` is about 650 lines (~998–1653). Claude, Codex and Gemini handlers are inline (~410–850), while OpenCode, OMO, OpenClaw and Hermes already use hooks.

**Tasks**
- [ ] `forms/adapters/<app>.ts` exporting `ProviderFormAdapter { useAppState(initial), Fields: FC, validate(values), buildPayload(values, ctx): ProviderPayload }`.
- [ ] Extract pure `buildXxxPayload()` functions with table-driven tests (INFRA-12).
- [ ] Extract `useProviderKeyLock` (~905–997).
- [ ] `ProviderForm.tsx` keeps only preset selection, basic fields, `<adapter.Fields/>` and submit orchestration (target < 500 lines).

**Acceptance criteria**
- Zero `appId ===` branches inside ProviderForm.tsx. Payload snapshot tests show identical output for every preset before and after.

### REF-20 · Decompose `App.tsx` · ✅ Done
> Extracted `useLastCrashNotice`, `useAppShortcuts`, `useWindowControls`, `useEnvConflicts` and `useMigrationNotices` hooks (App.tsx 1,750 → 1,506 lines). The `View` type and its pure rules now live in `src/app/views.ts`, with tests: `viewTitle` (replaces a 14-way `currentView ===` chain in the header), `backTarget` and `showsOpenClawHealth`. The pure parts of "duplicate provider" moved to `src/app/providerDuplication.ts` with tests: deep-copied config and meta placed at `sortIndex + 1`, the unique `-copy`/`-copy-N` key, and shifting the later providers' sort index. App.tsx is now 1,433 lines. The header is split into `src/app/` components: `WindowDragBar` (drag strip and self-drawn window controls), `HeaderTitle` (back + title on secondary views; brand, settings, update badge and takeover-only usage entry on the provider view, with a typed `SettingsTab`), `ViewToolbarActions` (prompts / MCP / skills / skills-discovery buttons driving the panels' imperative handles) and `AppNavButtons`, whose three hand-copied per-app button groups (Hermes, OpenClaw, default) are now the data table `navButtonsFor(app, support)`. Tests pin the per-app order, title keys, the collapse-not-remove behavior for unsupported skills/sessions, handle wiring and the settings-tab routing. App.tsx is now 1,060 lines. The view router is `src/app/ViewRouter.tsx`: the secondary-view switch, the view-transition animation and the lazy imports of the twelve secondary views moved there; the provider list is passed in as a node because it depends on ~20 pieces of App state. Tested for the providers passthrough, lazy loading with close wiring, and the shared app reaching the sessions view. App.tsx is now 940 lines (from 1,750). Backend event bridges (provider-switched listener; universal-provider sync, profile-applied, WebDAV/S3 sync status and official-provider warning events) are `hooks/useAppEventBridges.ts`, tested for active-app filtering, unsubscribe, auto-sync-only toasts and tray-error tolerance. The provider-list I/O (OMO disable, open website, confirm remove/delete, duplicate, open terminal, refresh after import) is `app/useProviderListActions.ts`, typed against `useProviderActions` and tested: remove vs delete paths, collision-free copy keys across DB and live config, aborting on unreadable live ids or a failed sort-order shift, the cancelled directory picker, and link-open errors. App.tsx is now 644 lines (from 1,750). Startup state moved to `app/appState.ts`: the app list existed three times (App's `VALID_APPS` and `APP_DISPLAY_ORDER`, AppSwitcher's `ALL_APPS`) and the last-app storage key twice; now there is one `APP_DISPLAY_ORDER` and one `LAST_APP_STORAGE_KEY`. `readInitialApp` / `readInitialView` / `persistView` now tolerate unavailable storage, `fallbackVisibleApp` is the hidden-app rule, and `supportsSessions` replaces the two copied seven-way session checks. Tested. App.tsx is now 563 lines (from 1,750). The `<header>` is `AppHeader` (title / controls / toolbar slots); the provider-view proxy, failover and profile controls are `ProxyProfileControls`, and the app switcher, nav buttons and add button are `ProviderToolbar`. The Hermes dashboard launch confirm is `HermesLaunchDialog`. The provider list view is `ProvidersView`, and which apps get remove-from-config, OMO disable, open-terminal and set-as-default is the pure `gateProviderListActions`, tested for all eight apps. The add / edit / usage-script / confirm dialogs are `ProviderDialogs`, which also owns the keep-last-value behavior during close animations. All tested. **App.tsx is now 373 lines (from 1,750), meeting the <400 target.** No `as any` or `useRef<any>` remain in App.tsx or `src/app/`; panel refs use the panels' `*Handle` types, and `WebkitAppRegion` is typed via the `CSSProperties` augmentation in `vite-env.d.ts`.
**Type** refactor · **Priority** P2 · **Size** M
Has 13 useState and 13 useEffect. Extract `useStartupNotices()` (migration toasts, skills migration, env conflicts), `useActiveApp(visibleApps)` (fixes FIX-05 for good), `useProviderSwitchListener`, `<AppHeader>` (drag region, using a typed `dragRegionStyle` and a `CSSProperties` augmentation for `WebkitAppRegion` that removes 8 `as any`), typed panel refs via `useImperativeHandle` interfaces (replacing 4 `useRef<any>`), and a `<ViewRouter>`. Target: App.tsx < 400 lines.

### REF-21 · `WebdavSyncSection` state machine and split · ✅ Done
> WebDAV / S3 presets and `detectPreset` now live in `config/syncPresets.ts` (unit-tested). The action/dialog state machine is in place: `settings/sync/syncFlowReducer.ts` (`start` / `finish` / `openDialog` / `closeDialog` / `confirm`), with one `useReducer` each for WebDAV and S3. It replaces six `useState`s (action state, dialog type and remote info per backend). Confirming an upload or download is one atomic `confirm` event, and opening a dialog records its remote info in the same event. Every transition is unit-tested, and the existing 18 component tests pass unchanged. `<SyncActions>` is done. The status-and-actions block (last sync, auto-sync error, test/save with saved/unsaved status, upload/download with the fetching state, save-before-sync hint) was duplicated for WebDAV and S3 except for the i18n prefix; it is now one component used by both, together with `ActionButton` (`settings/sync/`). A test asserts that every templated key exists for both prefixes in all four locales. The four upload/download confirmation dialogs (two per backend, identical except for the prefix and WebDAV's extra remote-path / db-compat rows and legacy-layout notice) are now `SyncUploadDialog` and `SyncDownloadDialog`; the WebDAV-only content is behind optional `remoteDetails` / `isLegacy` props that S3 doesn't pass, so both render exactly as before. Tested for key coverage in all locales and for the WebDAV/S3 differences. The field split is done: `WebdavFields` and `S3Fields` render the connection fields from shared row primitives (`SyncTextField`, `SyncSwitchField`, `SyncPresetField`, `SyncPresetHint`), while state stays in the page. S3's nine per-field inline handlers became one `updateS3Field` / `updateS3Toggle` pair (the secret still marks itself touched). Tested for key coverage, field routing, password masking, preset hints and the disabled state. WebdavSyncSection.tsx is now 1,008 lines (from 1,761). Not done, deliberately: react-query mutations. `syncFlowReducer` already owns the busy state and rejects a second action while one runs (the race this ticket was about), so `useMutation` would add a second, parallel pending flag (`isPending` vs `flow.action`) without changing behavior. Revisit if these calls gain retries or optimistic updates.
**Type** refactor · **Priority** P2 · **Size** M
Has 28 useState, 6 dialogs and overlapping confirm flows that can race (bug class). Steps: move the WebDAV and S3 presets to `config/syncPresets.ts`; add a `useReducer` machine (`idle → testing → saving → confirmUpload → uploading → confirmDownload → downloading → error`); use react-query mutations; split into `<WebdavForm>`, `<S3Form>` and `<SyncActions>`. Add reducer unit tests for every transition.

### REF-22 · Decompose `SessionManagerPage` · ✅ Done
> Extracted `SessionDetailActions` (pin / tags / masking / export / resume / delete), `VirtualSessionRows`, and `useSessionListPrefs` (view mode, group expansion and masking, persisted with storage errors tolerated; hook-tested). The grouped list became virtualisable via shared header renderers (PERF-02). The toolbar's search box is now `SessionSearchInput` (Escape or × closes and clears; blur closes only when empty), with its own tests. The batch-mode toggle, previously duplicated for the search and normal toolbars, is now one `BatchModeToggle` component, also tested. The view-mode selector and "collapse all" button are `ListViewModeControls`. The time-range and directory filter is `SessionFilterMenu`, which owns `TimeRange` and is tested for the active highlight and both filter changes. The provider filter is `ProviderFilterSelect`. It owns `ProviderFilter`, and its options are now a data table instead of six copied `SelectItem` blocks; a test pins the option order, and Hermes still has no entry, as before. The storage menu is `SessionStorageMenu`. It now owns its disk-usage state and loader, which removes them from the page, and is tested for size formatting, loading on open, the "older than N days" selections and the failure fallback. The batch-mode action bar is `BatchActionBar` (count, select all, clear, export, delete with in-progress and disabled states), tested. SessionManagerPage.tsx is 2,063 → ~1,640 lines. In the detail pane, the resume-command preview is `ResumeCommandPreview`. It keeps the distinction between the templated display text and the copy fallback, and is tested. The detail-header metadata (last active, project dir, session file; one shared copy-path button) is `SessionMetaRow`, tested. The message list (header, loading and empty states, virtual rows) is `SessionMessageList`. The page keeps the scroll container and the virtualizer, because table-of-contents navigation drives them; the component is tested with a stand-in virtualizer. SessionManagerPage.tsx is 2,063 → 1,500 lines, with 12 extracted, individually tested components. What remains in the page is state, data fetching and the dialogs that coordinate them.
**Type** refactor · **Priority** P2 · **Size** M
Has 15 useState. Extract `useSessionListPrefs` (localStorage, ~78–170), `useSessionSelection` (multi-select and batch delete, ~442–569), and the components `<SessionToolbar>`, `<SessionList>` (grouped and flat; target of PERF-02) and `<SessionDetail>`.

### REF-23 · Decompose `UsageScriptModal` and type credential extraction · ✅ Done
> Templates, template name keys, balance-provider detection and the official-subscription check moved to `config/usageTemplates.ts` (unit-tested); prettier was already lazy-loaded on "Format". `utils/usageCredentials.ts::extractCredentials(provider, appId)` replaces the inline extraction (10 `as any` removed, unit-tested per app shape). `handleTest` is now a per-template adapter registry (`components/usage/usageTestAdapters.ts`: official subscription, balance, Coding Plan with ZenMux / Volcengine / Zhipu-team credential selection, GitHub Copilot, and backend script for general/newapi/custom). Each adapter returns `{ ok, summary, cache }` or `{ ok: false, error }`, and the modal keeps only the toasts and the cache write. Each adapter is unit-tested, and the modal tests pass unchanged.
**Type** refactor · **Priority** P2 · **Size** M
Move templates to `config/usageTemplates.ts`. Add a typed `extractCredentials(provider, appId)` util with tests (removes 13 `as any`, ~236–289). Split the 150-line `handleTest` (~507–690) into per-template test adapters (Copilot, Coding Plan, balance, custom). Load prettier/babel/estree with `import()` only when "Format" is clicked (~19–21).

### REF-24 · ✅ Done · Typed `settingsConfig` discriminated union
> Rust keeps the untyped `serde_json::Value` in storage, so unknown fields round-trip unchanged, while a `#[specta(type = Shape)]` field override gives the generated TS a precise type. First use: `McpServer.server` → `McpServerSpecShape` (`type`/`command`/`args`/`env`/`cwd`/`url`/`headers`). The frontend `McpServerSpec` is now that generated type plus an index signature for community extras. Provider settings: `ClaudeSettingsShape`, `CodexSettingsShape`, `GeminiSettingsShape` and `GrokBuildSettingsShape` in `provider.rs` export `ClaudeSettings` / `CodexSettings` / `GeminiSettings` / `GrokBuildSettings` (`bindings/provider_settings.ts`). `types/providerSettings.ts` maps them by app (`ProviderSettingsByApp`), and the `settingsOf(config, app)` accessor replaced the `as any` / `Record<string, any>` casts in `useProviderActions` and the Gemini preset path (lint warnings 89 → 82, ratchet lowered). Because providers don't carry their app id, this is a per-app map plus an accessor rather than a single tagged union. OpenCode and OpenClaw now export their existing typed configs (`OpenCodeProviderConfig`, `OpenClawProviderConfig`) into the same map. Hermes now has `HermesSettingsShape` (`name`, `base_url`, `api_key`, `api_mode`, `models`, `rate_limit_delay`) in the map too, and the frontend `HermesApiMode` union is the generated one. The hand-written OpenCode/OpenClaw/Hermes form types are now aliases of the generated ones (`OpenCodeProviderConfig`/`Options`/`Model`, `OpenClawProviderConfig`/`OpenClawModel` in `types.ts`; `HermesModel`/`HermesProviderSettingsConfig` in `hermesProviderPresets.ts`). The earlier 70 errors had two causes. (1) Flattened `extra: HashMap<String, Value>` catch-alls were exported as an intersection with a `JsonValue` index signature, which narrows every named field to `T & JsonValue`; `#[specta(type = crate::bindings::ExtraFields)]` now exports them as `Partial<{ [key in string]: unknown }>`, which keeps named fields exact and still admits unknown keys (TS only, serde untouched). (2) OpenClaw's UI edits fields the backend only passes through (`authHeader`, per-model `reasoning`/`input`/`maxTokens`/`compat`, cost cache prices); `OpenClawProviderConfigShape` in `provider.rs` names them, while `openclaw_config::OpenClawProviderConfig` stays the (de)serialization type. `HashMap` still exports as `Partial<Record<…>>`. That is accurate, because a lookup can miss, and specta-typescript 0.0.9 has no switch for it. The few places that turn a generated map into `Record` form state go through `toRecord()` in `types/providerSettings.ts`, and `Object.entries` loops skip `undefined`. Form hooks now type their JSON updaters and field readers with these types instead of `Record<string, any>` / `as T` (`useOpencodeFormState`, `useOpenclawFormState`, `useHermesFormState`, plus `useGeminiConfigState` via `settingsOf`). `opencodeFormUtils` lost its casts. Lint warnings 69 → 64, ratchet lowered. `McpApps` is now the generated type, so the `claude-desktop` / `openclaw` flags are gone. `MCP_APP_IDS` is typed `McpAppId[]`, guarded by a `Record<McpAppId, true>` that fails to compile on drift and a test that the capability table's MCP apps all have a flag. `McpFormModal` no longer sends `openclaw`, which the backend always ignored. **Closed:** `Provider.settingsConfig` is now `ProviderSettingsJson` (`{ [key: string]: unknown }`, in `types/providerSettings.ts`), so a field can no longer be read without going through `settingsOf(config, app)`, `jsonField()` (for nested `JsonValue`s such as Codex `auth`) or an explicit narrowing. A generic `Provider<A extends AppId>` was considered and rejected: provider objects flow through app-agnostic code (lists, drag sort, duplication, failover, universal providers), `AppId` includes `claude-desktop` with no settings type, and a type parameter would only restate an unchecked assumption, while `unknown` makes every read declare which app shape it expects. Only one call site (a test) failed to compile after the switch, because earlier REF-24 work had already routed reads through `settingsOf`; the remaining `settingsConfig` casts were migrated too (37 → 7, the rest are `JSON.parse` of form strings and `as Provider` test fixtures), as were the `Record<string, any>` in `codingPlanProviders`/`usageTemplates`/Codex presets and the `as any` in `useCustomEndpoints`, `mutations.ts` (a no-op `delete`) and the Claude preset tests (`as any` 34 → 24; lint warnings 64 → 55, ratchet lowered). Zod validation: `lib/schemas/providerSettings.ts` has one schema per app mirroring the generated types, all `looseObject` so unknown keys pass, plus a compile-time guard that each schema's inferred type is assignable to its generated type (a Rust shape change breaks `pnpm typecheck` until the schema follows). `providersApi.getAll` and `vscodeApi.getLiveProviderSettings` (switch-mode apps only; additive apps return their whole config file there) run `checkProvidersSettings`/`checkProviderSettings`, which only log a `console.warn` on mismatch and always return the raw value unchanged. OpenCode OMO entries and `claude-desktop` are checked as plain JSON objects. Tests: `tests/lib/providerSettingsSchemas.test.ts` (valid shape per app, minimal shapes, unknown-key passthrough incl. nested, invalid shapes → one warning and the raw value untouched, OMO/generic fallback) and `tests/lib/providersApiValidation.test.ts` (boundary wiring).
**Type** refactor · **Priority** P2 · **Size** M · **Depends on** REF-02
`Provider.settingsConfig: Record<string, any>` (`types.ts:14`) is the root of 48 casts. Replace it with `ClaudeSettings | CodexSettings { auth, config } | GeminiSettings | …` keyed by app, generated from Rust (specta) and validated with zod at the API boundary.

### REF-25 · Backend hygiene bundle · ✅ Done
> Inline test modules moved to sibling `tests.rs` files: `services/provider` (3,986 → 2,148 lines), `services/proxy.rs` (7,262 → ~3,200), `commands/misc.rs` (5,648 → ~3,740), `codex_config.rs` (3,577 → ~1,970), `proxy/handlers.rs`, `services/skill.rs`. `usage_stats.rs` 4,623 → 1,798 lines: `usage_stats/{pricing_resolver,backfill,tests,budget_tests}.rs`. `services/skill.rs` 3,547 → 1,914 lines: `skill/{app_sync,discovery,zip_install,tests}.rs`. `codex_config.rs` 3,577 → 897 lines: `codex_config/{catalog,official_route,tests}.rs`. `proxy/handlers.rs` 3,161 → 221 lines: `handlers/{claude,codex,gemini,aggregate,tests}.rs` (SSE aggregation kept in `handlers/aggregate.rs` rather than `proxy/sse.rs`, since it is only used by the handlers). `services/provider/mod.rs` → 1,508 lines with `provider/{common_config,universal}.rs`.
**Type** refactor · **Priority** P3 · **Size** M
- Move the test module out of the middle of `services/provider/mod.rs` (~118–1958) into `provider/tests.rs`. Split out `provider/common_config.rs` and `provider/universal.rs`.
- Split `usage_stats.rs` → `usage/{queries,pricing_resolver,backfill}.rs`; `codex_config.rs` → `codex/{paths,auth,catalog,takeover,session_bucket}.rs`; `proxy/handlers.rs` → `handlers/{claude,codex,gemini,errors}.rs` with SSE aggregation moved to `proxy/sse.rs`; `services/skill.rs` → `skill/{install,sync,backup,discovery,archive}.rs`.

---

### PERF-01 · ✅ Done · Code-split views and heavy dependencies
**Type** perf · **Priority** P2 · **Size** M
There is no `React.lazy` anywhere. `App.tsx` statically imports SettingsPage, UsageScriptModal (which pulls in prettier), the MCP, Prompt, Skills and Workspace panels, and SessionManagerPage. CodeMirror, recharts (12 files) and framer-motion all end up in the main chunk, and there are no `manualChunks`.
**Tasks**: lazy-load each top-level view and modal behind `<Suspense>`; add `manualChunks` for codemirror, recharts and the editor stack.
**Acceptance criteria**: main chunk gzip size reduced by at least 35% against the INFRA-06 baseline, and cold start to first paint measured before and after.

### PERF-02 · Virtualise the session list · ✅ Done
> Grouped mode is virtualised too. `flattenGroupedRows()` (`sessions/utils.ts`, unit-tested) turns the expanded provider → directory → session tree into one row list in the nested render order, and `VirtualRows<T>` (now generic; `VirtualSessionRows` wraps it) renders it once it exceeds 150 rows. Group headers became shared render functions, each wrapped in its own `Collapsible` in virtual mode, so expanding and collapsing still work. Smaller lists keep the original nested markup. The old flat-mode test was a false positive: jsdom reports 0×0 sizes, so zero rows rendered and the assertion matched the detail-pane heading. Both tests now give the viewport and rows a real size, count list rows only, and assert 0 < rows < 60 of 300. The 10k-session 60 fps check still needs a real browser.
> `VirtualSessionRows` virtualises the flat list once it exceeds 150 sessions (scroll element = the Radix ScrollArea viewport, rows measured with `measureElement`). Still open: grouped mode (flattened header/row list).
**Type** perf · **Priority** P2 · **Size** M · **Depends on** REF-22
Only the message pane is virtualised (~331). The left list renders every row in both grouped (~1236–1380) and flat (~1392) modes. Use `@tanstack/react-virtual` over a flattened list of headers and rows, keeping keyboard navigation and the scroll-to-selected behaviour.
**Acceptance criteria**: 10k synthetic sessions scroll at 60 fps with initial render < 200 ms.

### PERF-03 · ✅ Done · Session search index

> The index is now built once per session list (switching the provider filter no longer rebuilds it). It uses `forward` tokenisation and no longer indexes `sourcePath`. Results are filtered by provider after searching and sorted by recency whether or not there is a query. A substring fallback keeps mid-word matches working. Tested in `tests/hooks/useSessionSearch.test.tsx`.
**Type** perf · **Priority** P2 · **Size** S
`useSessionSearch.ts:~27` rebuilds a FlexSearch index (`tokenize: "full"`, `resolution: 9`, which costs quadratic memory, and it indexes the full `sourcePath`) on every provider-filter change. Fix: build once per session list, filter after searching, use `forward` tokenisation, drop `sourcePath` from the indexed fields, and use the same recency sort whether or not there is a query.

### PERF-04 · ✅ Closed · Lazy-load provider icons

> IconPicker is now `React.lazy` with a Suspense spinner, and `@lobehub/icons-static-svg` moved to devDependencies. The inline SVG map stays in the main chunk because `ProviderIcon` on the home list needs it, so the bundle change is small (main chunk 812 KB gz). The rest of this ticket is an async per-icon loader inside `ProviderIcon` (`import.meta.glob` with `?url`). **Closed by maintainer decision (2026-12-01):** the per-icon async loader is not worth it. The home list renders icons on first paint anyway, so lazy-loading would only move the bytes into a burst of requests and add icon pop-in.
**Type** perf · **Priority** P3 · **Size** S
`icons/extracted/index.ts` (135 KB of inline SVG strings) is imported eagerly by IconPicker and BasicFormFields. Switch to `import.meta.glob('./*.svg', { query: '?url' })` and lazy-load IconPicker. Move `@lobehub/icons-static-svg` to `devDependencies`, since it is only used at build time by `scripts/extract-icons.js`.

### A11Y-01 · ✅ Done · Accessible names for icon buttons and dialogs
**Type** a11y · **Priority** P2 · **Size** S
38 of 98 `size="icon"` buttons have no `aria-label`/`title`. Examples: `FullScreenPanel.tsx:~131` (the Back button on every full-screen panel), `mode-toggle.tsx:~19`, `EnvWarningBanner.tsx:~152`, `SessionManagerPage.tsx:~827`, `FailoverQueueManager.tsx:~205`, and the model inputs and dropdowns. The fullscreen `DialogContent` in `BasicFormFields.tsx:~79` has no `DialogTitle`, and `OmoFormFields.tsx:~1090` uses a `<div onClick>`.
**Tasks**: an `IconButton` component with a required `label` prop; a `VisuallyHidden` dialog title; turn on `jsx-a11y` as an error (INFRA-01).

---

# Phase 3 — Features (`v3.20.0+`)

### FEAT-01 · ✅ Done · Provider budgets and spend alerts
**Type** feature · **Priority** P1 · **Size** L · **Builds on** existing dead plumbing

**What exists.** The `providers.limit_daily_usd` and `limit_monthly_usd` columns (`schema.rs:~603`), `check_provider_limits` (`usage_stats.rs:~1599`), `usageApi.checkProviderLimits`, and the `useProviderLimits` hook (`lib/query/usage.ts:~349`). Nothing renders, sets or enforces any of it.

**Scope**
- [ ] Provider form: "Daily limit (USD)" and "Monthly limit (USD)" fields, plus an optional global per-app budget.
- [ ] Footer and tray: a spend meter (`$12.40 / $20 today`) with colour thresholds at 80% and 100%.
- [ ] Notifications: desktop notification at 80% and 100% (add `tauri-plugin-notification`), once per period.
- [ ] Policy per provider when over budget: `warn` (default) | `failover` (skip it in the queue via `failover_switch.rs`) | `block` (return a 429 with a clear message from the proxy).
- [ ] Usage dashboard: a budget line on the daily trend chart.
- [ ] Note: this only applies to proxy-routed traffic. The UI must say so.

**Acceptance criteria**
- An E2E test (INFRA-08): a provider with a $0.01 daily limit and the `failover` policy routes the next request to the next queue entry after the limit is crossed, and the notification fires once.

### FEAT-02 · ✅ Done · Cross-platform session resume
**Type** feature · **Priority** P1 · **Size** M · **Depends on** REF-14, SEC-05

**What exists.** `session_manager/terminal/mod.rs:~13` returns "Terminal resume is only supported on macOS", even though `commands/misc.rs` already contains Linux and Windows launchers. The PRD (`session-manager.md` §6.2) always planned this.

**Scope**
- [ ] Windows: Windows Terminal (`wt.exe -d <cwd> …`), PowerShell and cmd, with resume commands quoted for PowerShell.
- [ ] Linux: detect `x-terminal-emulator`, gnome-terminal, konsole, kitty, WezTerm, Alacritty and Ghostty; a custom template as the fallback.
- [ ] Settings: the default terminal picker lists only terminals detected on this OS.

**Acceptance criteria**
- Resume works for Claude and Codex sessions on Windows 11 and Ubuntu 24.04 (manual checklist in the PR). Unit tests cover the argv each launcher builds.

### FEAT-03 · Session privacy masking and export · ✅ Done

> Done: on-screen masking toggle (eye button, remembered per viewer; `mask` flag on `get_session_messages` / `get_session_message_full`), `session_manager/redact.rs` (regex masking of PEM/Anthropic/OpenAI/AWS/GitHub/Google/Slack/npm/JWT/Bearer/key=value/email), `export_session` command (Markdown/JSONL, masked by default, file written 0600 or returned for clipboard), Export menu in the session detail header. Batch export: "Export selected" in selection mode writes the chosen sessions into one masked Markdown file (`export_sessions`; JSONL lines carry `provider` / `sessionId`).
**Type** feature · **Priority** P2 · **Size** M

**Scope**
- [ ] A redaction pass over transcript rendering (from the PRD §7): API keys (`sk-…`, `sk-ant-…`, AWS, GitHub tokens, JWT, bearer headers), emails, plus user-defined regexes. On by default for display, with a reveal toggle.
- [ ] Export a session as Markdown or JSONL (with masking applied by default) to a file or the clipboard. Batch export of the selected sessions.

**Acceptance criteria**
- Redaction tests for at least 10 secret formats. The export round-trips (re-parsing the JSONL gives the same message count).

### FEAT-04 · Session lifecycle features · ✅ Done

> Done: `session_annotations` table (created idempotently, no schema bump) + DAO with tag normalisation; `list_session_annotations` / `set_session_annotation` commands; pin toggle and tag editor in the session header, pinned-first sorting, "pinned only" filter, tag badges and tag filter chip in the list; time-range (24h/7d/30d) and "has project directory" filters. Disk usage: `get_session_disk_usage` sums session files per source; the session toolbar's storage menu shows it and can pre-select sessions older than 30 / 90 / 180 days for the existing batch-delete confirmation. Resume-command templates: per-CLI `sessionResumeTemplates` (Settings → Terminal) with `{id}` substitution; templates with shell operators or without `{id}` are ignored, and the backend still rejects metacharacters.
**Type** feature · **Priority** P3 · **Size** M
From the PRD backlog (§13): pin/favourite, tags, filtering by time range / "has directory" / app (FR-5), configurable resume-command templates, and a "disk usage" view with cleanup of sessions older than N days. Pins and tags are stored in the CC Switch DB, never written into the CLI's files.

### FEAT-05 · 🟡 Implemented; maintainer key, hosted feed and staging demo pending · Signed remote preset feed and deep-link `config_url`
> Implemented (2026-12-01). **Feed format**: `{ version, min_app_version, payload, signature }`; `payload` is a JSON string `{ schema: 1, vendors, presets: { <app>: [...] }, pricing: { models, repairs }, balanceAdapters }` — `vendors` is the REF-18 `registry.json` shape, `pricing` the REF-05 seed shape. The ed25519 signature (ring, already in the dependency graph, so `cargo deny` is unaffected) covers `"cc-switch-preset-feed/v1\n" + version + "\n" + min_app_version + "\n" + payload`. **Backend** (`services/preset_feed.rs`): verifies signature → `min_app_version` (semver, release numbers) → schema → contents; unknown payload fields, unknown preset apps, unknown vendor fields, presets without a name, negative/non-numeric prices or unsafe balance adapters reject the whole feed. The envelope is cached in the app config dir (`preset-feed.json`) and re-verified on every load; a feed older than the cached one is ignored. Startup loads the cache only (offline start never touches the network), then a background task checks once a day (`check_preset_feed_now` on demand) and emits `preset-feed-updated`. Any failure keeps the last verified feed or the bundled data and is reported as `lastError`. Pricing rows use the seed rules (INSERT OR IGNORE; repairs only change rows still at the old value), so user price edits survive; nothing in the payload can address user providers (test: a user provider and a user-edited price are unchanged after applying a feed). Settings `presetFeedEnabled` (default on) / `presetFeedUrl` (default `DEFAULT_PRESET_FEED_URL`). **Frontend**: `get_preset_feed_status` returns the verified payload; `presetFeedApply.ts` (lazy-loaded) merges it into the bundled preset arrays in place — `vendors` override registry metadata by name, `presets[app]` entries modify the preset with the same name or are appended when complete — and restores the bundled arrays when updates are turned off. Settings → General → "Preset updates": Automatic / Off toggle, feed URL, "last updated" + feed version, "Check now". **Deep-link `config_url`**: `services/safe_fetch.rs` (SEC-06 has no network guard, only a scheme allowlist for the OS opener) — https only, no URL credentials, every DNS answer must be public (private, loopback, link-local, CGNAT, multicast, documentation, reserved, IPv4-mapped/NAT64 forms rejected; table tests), connection pinned to the checked address (no rebinding), no proxy, no redirects, 256 KB streamed cap, 10 s timeout. `merge_deeplink_config` fetches it and inlines it as `config`, so the existing confirm dialog shows the fetched content and the import uses exactly that. **Maintainer tooling**: `scripts/sign-preset-feed.mjs keygen | payload | sign | verify`, private key from `CC_SWITCH_PRESET_FEED_KEY` / `CC_SWITCH_PRESET_FEED_KEY_FILE`; a fixture signed by the script with a throw-away key is verified by a Rust test. **Still open:** (1) `PRESET_FEED_PUBLIC_KEY` is a placeholder whose private key was discarded — a maintainer must run `keygen`, keep the private key in CI secrets and replace the constant; until then every fetched feed is rejected and the bundled presets are used; (2) nothing is published at the default URL yet (`raw.githubusercontent.com/farion1231/cc-switch/main/preset-feed/feed.json`); (3) the acceptance demo "a preset change ships without an app release (staging)" needs (1) and (2). Not verified here: a live fetch against a real host (the sandbox has no such feed; fetch paths are covered up to the network call).
**Type** feature · **Priority** P1 · **Size** L · **Depends on** REF-18, SEC-06

**Problem.** Every sponsor or URL change requires a full release. `deeplink/provider.rs:~595` has "TODO: implement remote fetching in next phase".

**Scope**
- [x] The feed format is the REF-18 registry JSON plus `{ version, min_app_version, signature }`, signed with an ed25519 key. The public key is embedded in the app (separate from the updater key).
- [x] Rust fetches it daily, caches it under the app data dir, and falls back to the bundled registry if the signature is invalid, the schema is incompatible, or the network is offline.
- [x] The feed may only add or modify presets and pricing rows (FEAT synergy with REF-05). It can never change user providers.
- [x] Settings: "Preset updates: Automatic / Off" and a "last updated" timestamp.
- [x] Deep-link `config_url`: fetch with SSRF guards (https only, no private IP ranges, 256 KB cap, 10 s timeout) and show the result in the existing confirm dialog.

**Acceptance criteria**
- A tampered feed is rejected and the bundled data is used. Offline start works. A preset change ships without an app release (demonstrated in staging).

### FEAT-06 · Project Profiles for all apps · ✅ Done
> `ProfileScope` gains `gemini` and `grokbuild` (payload slots default for old profiles; tray, `CurrentProfileIds`, frontend scope maps and tooltips updated; `gemini_profile_scope_roundtrip` integration test). OpenCode, OpenClaw and Hermes are in too: `ProfileScope`, `PerApp` and `CurrentProfileIds` cover all eight apps, and additive apps get a new `liveProviders` slot, the set of DB-managed providers currently in the live config. Hand-written live entries and the OMO variants, which have their own activation, are not managed. Applying a profile adds and removes providers to reach that set via the new `ProviderService::add_to_live_config`, which, unlike `switch`, doesn't repoint Hermes' default model. Drift reports `<app>.providers`. Snapshots now capture only the capabilities an app has (OpenClaw has no MCP/skills), so unsupported slots stay `None`. The capability table marks all three as `profiles: true`; tray, switcher and tooltips are updated in all four locales. Tested with `additive_profile_restores_live_provider_set` (capture → drift → apply restores the exact set, for all three apps). Multi-app projects are done: `ProfileService::captured_scopes` lists every scope a project has a snapshot for, and the new `apply_profile_all_scopes` command applies each in turn (scope-prefixed warnings; one scope failing doesn't stop the others). The switcher has an "Apply this project to all its apps" action. Building a multi-app project is just updating it from each app page. Fixed in passing: after applying a project, the frontend refreshed only the Claude, Claude Desktop and Codex provider lists, so Gemini, Grok Build and additive apps showed stale lists until the next refetch. It now invalidates every app's list. Tests: `captured_scopes_lists_every_scope_with_a_snapshot`, and API routing for `"all"`.
**Type** feature · **Priority** P2 · **Size** M
Profiles (new in 3.17.0) cover only Claude, Claude Desktop and Codex (`services/profile.rs:~68–74`; `for_app(Gemini)` returns `None`). Extend `ProfileScope` to Gemini, Grok Build, OpenCode, OpenClaw and Hermes through `AppLiveAdapter` capabilities (REF-10), and allow a multi-app profile bundle ("Work": Claude → X, Codex → Y, Gemini → Z). Extend `tests/profile_roundtrip.rs` to cover every app.

### FEAT-07 · Shareable and team profile bundles · ✅ Done
> `services/profile_bundle.rs`: `export_profile_bundle` writes a versioned JSON bundle (profile payload + referenced providers, MCP servers, prompts, skill sources) with every secret-looking field blanked and remaining strings passed through the session redactor; `import_profile_bundle` adds only missing items (MCP servers start disabled, nothing touches live configs), creates a de-duplicated profile, and reports providers that need keys and skills to install. Export/Import buttons in the profile manager. In-app key prompt done: after an import that stripped secrets, `BundleKeyPromptDialog` lists each provider's missing fields (labelled from the importer's JSON-Pointer paths) as password inputs. Entered values are written at those pointers (`utils/jsonPointer.ts`, RFC 6901) and saved through the normal provider update; empty fields are left for later. Tested (pointer set / escape / non-resolving, dialog save and skip-empty). Deep-link sharing is done: `profile_share_link` encodes the same secrets-stripped bundle as `ccswitch://v1/import?resource=profile&config=<base64url>`, capped at 64 KiB (larger projects get a clear "export a bundle file instead" error). The project manager has a "Copy share link" button. Opening a link shows the project name in the deep-link dialog, imports through the same `import_bundle` (adds only missing items, MCP disabled, no live changes), and opens the key prompt for providers without keys. Tests cover the link → parser → bundle round trip with a non-ASCII name, non-bundle rejection, and the size cap in both directions. Sync-storage sharing is done (`services/shared_projects.rs`). "Publish to sync storage" uploads the `export_bundle` output to `<remote_root>/shared-projects/<name>.json` of whichever sync backend is enabled (WebDAV first, then S3; a localized `shared_projects.not_configured` error otherwise). That is the WebDAV URL `<base_url>/<remote_root segments>/shared-projects/<name>.json` or the S3 key `<remote_root>/shared-projects/<name>.json`, beside the `v2/db-v6/<profile>/` snapshot tree and outside any sync profile, so it never touches snapshot paths and devices on different sync profiles see the same folder. `<name>` is the project name reduced to Unicode letters/digits, single spaces, `-`, `_` and `.` (no separators, `..`, leading dots or SigV4-sensitive characters, max 64 chars). Import and unpublish accept only names that sanitising leaves unchanged. Publishing again replaces the copy. The publish command takes a project id, never JSON from the UI, so only secrets-stripped bundles are uploaded. **Not encrypted, by decision**: the sync passphrase is personal, so encrypting with it would lock out the teammates the bundle is for, and bundles hold no secrets. The storage's own access control protects them, as it would an exported file. Listing uses new transport calls: WebDAV `PROPFIND Depth: 1` (`webdav::list_directory`) and S3 `ListObjectsV2` with continuation tokens (`s3::list_objects`, query signed in canonical encoding). Both parse XML through a small namespace-agnostic `quick-xml` helper (`sync_xml.rs`) with 4 MiB listing caps. Bundles reuse the 1 MiB manifest cap and the existing clients, auth and retry. "Import from sync storage" downloads through `import_bundle` (same rules) and opens the key prompt for `missing_secrets`. The dialog shows size and modified time and can remove a shared project after a confirmation. Commands: `publish_shared_project`, `list_shared_projects`, `import_shared_project`, `unpublish_shared_project` (bindings regenerated). Tests: name sanitising / validation, remote layout for both backends (not under `v2/`), backend selection, a publish → list → import → re-import → republish → unpublish round trip against an in-memory folder (no secret in the uploaded bytes, plain JSON, key fields reported, stray / unsafe names skipped), bad bundle and unsafe-name rejection. The extended in-process WebDAV and S3 mock servers cover `PROPFIND Depth: 1` with percent-decoded non-ASCII names and paginated, signed `ListObjectsV2`. Frontend tests cover publish, list → import → key prompt, list error and confirmed removal. Not verified against real WebDAV / S3 servers (only the in-process mocks).
**Type** feature · **Priority** P3 · **Size** L · **Depends on** FEAT-06, FEAT-12
Export a profile as a bundle with secrets stripped (providers referenced by preset id + base URL, MCP servers, skills repos, prompts), shared as a file, a deep link, or a read-only path in the existing WebDAV/S3 sync (`sync_protocol.rs` is manifest-based). The importer prompts for the missing keys.

### FEAT-08 · Proxy routing strategies · ✅ Done
> `cheapest` added. It does a stable sort by the provider's `meta.costMultiplier` (missing, invalid or negative → ×1), so providers with the same multiplier keep queue order. It is selectable in the failover panel (4 locales) and exported to the frontend as part of the generated `RoutingStrategy` union. A router test checks the order against the priority baseline across repeated selections. It uses the per-provider multiplier rather than per-model pricing, because the multiplier is what usage billing already applies to every model on that provider.
> `RoutingStrategy` per app (settings key `routing_strategy_<app>`, `get/set_routing_strategy` commands, selector in the failover panel). Round robin rotates the queue head; lowest latency sorts by an EWMA of real time-to-headers (`record_latency` from the forwarder; unsampled providers are tried first). Non-priority strategies keep a client-provided session id on its provider (1 h TTL, 10k entries) unless that provider drops out of the available set; cooled-down providers stay at the tail. Unit tests per strategy plus a proxy-level E2E (`round_robin_spreads_requests_and_keeps_sessions_sticky`). `weighted` uses smooth weighted round robin over `meta.routingWeight` (×1–×10 selector per queue item, `set_provider_routing_weight` command; unit test checks a 3:1 split). Still open: `cheapest` (needs per-provider model pricing and FEAT-01 budgets).
**Type** feature · **Priority** P2 · **Size** L
Today failover is an ordered queue only (`failover_switch.rs`, `circuit_breaker.rs`, `health.rs`). Add a per-app strategy: `priority` (current) | `round_robin` | `weighted` | `lowest_latency` (EWMA from real traffic plus `speedtest.rs`) | `cheapest` (pricing table, respecting FEAT-01 budgets). Session stickiness keyed on `prompt_cache_key` or the conversation id, so prompt caches aren't defeated.
**Acceptance criteria**: E2E tests per strategy; stickiness keeps a conversation on one upstream unless that upstream's breaker opens.

### FEAT-09 · 🟡 Done; real-client smoke passed for OpenCode and Hermes, OpenClaw pending · Proxy takeover for OpenCode, OpenClaw and Hermes
> Done for all three apps (maintainer approved 2026-12-01), except a smoke test with the real clients. These apps keep many providers live at once and the user picks provider and model inside the app, so a single "current provider" route doesn't fit. Instead, takeover rewrites **every routable provider entry** to `http://<proxy>/<app>/p/<provider_key>` (the key is percent-encoded) and replaces its API key with `PROXY_MANAGED`. The proxy base maps 1:1 onto the real base URL: the client SDK appends its usual path (`/chat/completions`, `/v1/messages`, …) and the proxy forwards to `real base URL + rest`, so no per-protocol path suffix is needed.
>
> **Live side** (`services/proxy/additive_takeover.rs`, registered in `live_adapter`): the live value is `{"raw": "<file text>"}`, so the backup holds the original file and release writes it back byte-for-byte. If the file was changed while taken over (CC Switch adding, editing or deleting a provider, MCP sync, Hermes `model:` switches, user edits), writing the backup back would lose those changes. In that case release instead reverts only the entries that still point at the proxy, using the backup's (or else the DB's) real base URL and key, and keeps everything else. A new `AppLiveAdapter::restore_backup` hook (default: `write_live`) carries this. Takeover output only rewrites the provider section (`provider` / `models` via the JSON5 round-trip editor, Hermes `custom_providers` / `model` via section replace), so comments elsewhere survive. `detect_takeover` recognises the proxy URLs or the placeholder, and `strip_takeover` (no-backup fallback) restores entries from the DB. Before takeover, the live providers are imported into the DB (`import_additive_app_from_live`). That import, and the startup import, now skip entries that look taken over, so a crash can no longer write proxy URLs or placeholders into the DB.
>
> **Entries left direct** (logged): unsupported protocols (OpenCode Bedrock / Vertex / Azure, OpenClaw `bedrock-converse-stream`, Hermes `bedrock_converse`). Also left direct: Hermes entries without `api_mode` (Hermes infers the protocol from the URL, and rewriting the URL would change what it infers), entries with no explicit http(s) base URL (we don't guess SDK defaults), and keys that are templates the client expands (`{env:X}`, `{file:…}`, `${X}`). The last group is entries whose key/base URL don't match a DB provider. Hermes' read-only `providers:` dict is untouched; `model.base_url` is rewritten only when it equals the current provider's base URL.
>
> **Proxy side**: `/{opencode|openclaw|hermes}/p/:key/*rest` (any method, `proxy/handlers/additive.rs`). The handler looks the provider up by app + key, and an unknown key returns a 404 with a clear message. `RequestContext::for_provider` pins the failover chain to that one provider, and the existing `forward_with_retry` forwards the request. That keeps budgets (FEAT-01), circuit-breaker recording, timeouts, the hop-by-hop/private header stripping and `_`-field filtering, and pooled reqwest. The new `AdditiveAdapter` (`proxy/providers/additive.rs`) resolves the protocol from each app's own field (OpenCode `npm`, OpenClaw `api`, Hermes `api_mode`). Auth is `Authorization: Bearer` for OpenAI-compatible, `x-api-key` for Anthropic (the client's `anthropic-version` / `anthropic-beta` pass through, and no Claude Code beta is injected), and `x-goog-api-key` for Google. The body is not model-mapped or otherwise rewritten. Responses stream through `process_response`, and usage goes to `proxy_request_logs` under the app's `app_type` and the provider's id via the batch writer. The Anthropic parser is used as-is. OpenAI (Chat/Responses auto-detected) and Gemini usage is converted to fresh-input semantics first, because these app types are recorded as fresh and cached input would otherwise be billed twice.
>
> **No cross-provider failover, by design**: a request names a specific provider and model, and sending it to another provider would answer with a model the user didn't pick. Upstream errors go back to the client, and the breaker still records them. The header's failover toggle is hidden for these apps, and the proxy panel shows no queue for them.
>
> Other changes: `proxy_config` rows for the three apps (schema v19 rebuilds the table to widen its `app_type` CHECK; earlier rebuild paths use the widened CHECK too). `capabilities().proxy_takeover = true` for the three apps, with the generated JSON regenerated. `get_takeover_status` gains a `hermes` field (TS type + bindings). Startup restore follows the capability table instead of a hard-coded list. The UI changes are `PROXY_TAKEOVER_APPS` + `PER_PROVIDER_ROUTING_APPS`, the proxy panel takeover switches for all seven apps, and a per-provider tooltip.
>
> Tests: `takeover_round_trip_restores_live_for_every_adapter` now has cases for all seven adapters. The additive cases are real OpenCode JSONC / OpenClaw JSON5 / Hermes YAML files with comments: seed → takeover detected and pointing at `/<app>/p/p1` with no real key left → idempotent best-effort refresh → release restores identical bytes. `additive_release_keeps_changes_made_during_takeover` covers a provider added mid-takeover plus the import guard, and `additive_strip_takeover_restores_entries_from_database` covers a lost backup. Unit tests cover the document transforms, segment encoding, Hermes `model.base_url`, protocol detection, adapter auth, the endpoint split and fresh-input parsing. INFRA-08 e2e: OpenCode openai-compatible (Bearer, path + query, body unchanged, cookie stripped, usage row `opencode`/`deepseek` with 30 fresh input tokens), Hermes Anthropic SSE (x-api-key, client anthropic headers untouched, percent-encoded key, usage row), OpenClaw Responses + body-less GET, and an unknown key → 404 with no upstream call. There is also a v18→v19 migration test.
>
> **Smoke test (2026-12-01)**: `src-tauri/tests/additive_takeover_smoke.rs` sets up a fake OpenAI-compatible upstream, adds the provider through `ProviderService`, turns takeover on through `ProxyService`, then acts as the client: it reads `baseURL`/`apiKey` (OpenCode) or `base_url`/`api_key` (Hermes) from the taken-over file and streams a chat completion through the proxy; the upstream must see the real key, and release must restore the file byte for byte. It runs in CI with this fake client. With `CC_SWITCH_SMOKE_OPENCODE=<opencode>` / `CC_SWITCH_SMOKE_HERMES=<hermes>` it also runs the real CLIs (`opencode run -m p1/fake-model …`, `hermes -z …`). Run here with **OpenCode 1.19.6** (`npm i opencode-ai`) and **Hermes Agent 0.19.0** (`pip install hermes-agent`): both answered with the upstream's reply through the proxy, with the real key injected. The first OpenCode run found a real bug, now fixed: the JSONC root-section editor wrote a newly added root key as a JSON5 bare key (`provider: {`), and OpenCode refused to load the whole config; new root keys are now quoted (`openclaw_config::rewrite_json5_root_sections`, test `new_root_keys_are_quoted_for_jsonc_callers`). **Still open**: OpenClaw with the real client — `openclaw@2026.11.13` requires Node ≥ 24.16 and this environment has Node 22, so it was not installed; its takeover is covered by the fake-client-level tests above and the INFRA-08 e2e only. Providers added or edited in CC Switch *while* takeover is active are written with their real URL and go direct until takeover is toggled again or the app restarts (release handles them correctly). Non-JSON request bodies (e.g. multipart uploads) are rejected with 400. A Bearer-only Anthropic gateway can't be reached through the proxy (auth follows the protocol, not the client's header choice).

**Type** feature · **Priority** P2 · **Size** L · **Depends on** REF-10, REF-11
`get_takeover_status` (`services/proxy.rs:~686–724`) always returns false for OpenCode and OpenClaw and has no Hermes field. Implement `apply_takeover`/`detect_takeover` in their adapters, which brings failover, proxy usage stats and budgets to these apps. This closes the biggest gaps in the parity matrix.

### FEAT-10 · ⛔ Blocked upstream · OpenClaw MCP sync
> OpenClaw has no native MCP configuration to project into: upstream issue openclaw/openclaw#4834 ("Native MCP support") was closed as *not planned* on 2026-02-01, and its ACP client ignores `mcpServers`. Only an unshipped proposal (`agents.list[].mcp.servers`) exists, so writing it into users' configs would be guesswork. Revisit if OpenClaw ships and documents an MCP config key.
**Type** feature · **Priority** P2 · **Size** M
`services/mcp.rs:~142` says "OpenClaw MCP support is still in development (Issue #4834)", and MCP sync skips OpenClaw (`~230`). Implement `project_mcp` for OpenClaw's config, with import, export and round-trip tests.

### FEAT-11 · Grok Build parity pack · 🟡 Docs done; usage parser blocked on log format
> Checked again 2026-12-01: the repository has no Grok Build log sample with token usage. The only known on-disk format is the session one used by `session_manager/providers/grokbuild.rs` (`sessions/**/summary.json` with `info.id`, titles and timestamps, plus `chat_history.jsonl` with `type`/`content`/`timestamp` per message), and neither the parser's fixtures nor those fields carry token counts or model ids per turn. Writing `session_usage_grok.rs` without a real sample would mean guessing field names, so it stays blocked until someone provides a `chat_history.jsonl` / summary from a recent Grok Build version that records usage (or xAI documents it). The subscription quota query is blocked the same way (no documented endpoint).
**Type** feature · **Priority** P1 · **Size** M
Grok Build (#5453) landed after 3.17.0 and still lacks:
- [ ] A local session-log usage parser (`services/session_usage_grok.rs`, mirroring the Codex and Gemini parsers).
- [x] A Profile scope (FEAT-06).
- [ ] An official subscription quota query, if Grok exposes one (`services/subscription.rs`).
- [x] A user-manual page in en, zh and ja, a CHANGELOG entry, and README coverage (the README has no matrix table; Grok Build is listed in every feature section).

### FEAT-12 · 🟡 Encrypted sync + opt-in keychain (all secret kinds) done · Secrets in the OS keychain and encrypted sync payloads
> Encrypted sync: setting a passphrase (Settings → Cloud sync; stored only in the local `settings.json`, never synced) encrypts the uploaded `db.sql` and `skills.zip` with XChaCha20-Poly1305. The key is derived with Argon2id (19 MiB, t=2), with a fresh salt and nonce per artifact (`services/sync_crypto.rs`). The manifest records `encryption`, and the artifact hashes cover the ciphertext, while `snapshot_id` stays plaintext-based so unchanged data still skips auto-upload. Downloads decrypt before touching any local data and fail cleanly with `sync.passphrase_required` / `sync.passphrase_wrong`; older clients that ignore the field fail on the non-UTF-8 SQL instead of importing it. Tests: crypto round-trip, wrong passphrase, tamper detection, no plaintext leak, plus a protocol round-trip that fails without the passphrase. Trade-offs: an encrypted `skills.zip` is read into memory and, because the nonce is random, re-uploaded every time instead of being reused content-addressed. Stripping secrets from unencrypted uploads is done (maintainer go-ahead 2026-12-01). With no passphrase, `export_sql_string_for_sync_stripped` dumps an in-memory copy in which secret-looking string fields (`*api_key*`, `*auth_token*`, `*secret*`, `*password*`, `Authorization`, `*_TOKEN`, …) in `providers.settings_config`, `mcp_servers.server_config` and the `universal_providers` settings row are replaced by a marker. On import, `restore_secrets` fills each marker from this device's copy of the same row, or clears it, so the marker never reaches a live config. Stripped manifests carry `secrets: "stripped"` and declare protocol version 3, which this version accepts and older clients refuse instead of importing placeholders as keys. The settings page warns when no passphrase is set. Tests cover key detection, path-wise restore, the three tables, an end-to-end export → import keeping local keys and clearing remote-only ones, and the version gate. OS keychain done (opt-in, maintainer go-ahead 2026-12-01). `services/secret_store.rs` defines a `SecretStore` trait with a `keyring` 3.6 backend (pure Rust: `apple-native`, `windows-native`, zbus `async-secret-service` with `async-io` + `crypto-rust`, no libdbus; `cargo deny` passes) and an in-memory store for tests. Settings → Cloud sync has a "Store provider API keys in the system keychain" switch backed by `migrate_secrets_to_keychain` / `restore_secrets_from_keychain` / `get_secret_storage_status`. The flag is the device-local DB setting `secrets_in_keychain` (kept on sync import, SQL import and backup restore, never synced). Migration probes the keychain first and refuses with `secrets.keychain_unavailable` (headless Linux, Flatpak without Secret Service) before changing anything. Per provider it writes every secret field (same `is_secret_key` set as sync stripping), verifies the read-back, and only then compare-and-swaps the row to `secret://provider/<app_type>/<id>/<json path>` references (percent-encoded), with `secure_delete` on and a WAL `TRUNCATE` checkpoint afterwards. Providers that fail keep their plaintext and are listed in the report. Restore does the reverse and deletes the keychain entries only after the row is written. All `settings_config` reads in the DAO (`get_all_providers`, `get_provider_by_id`, `get_current_omo_provider`) resolve references after releasing the DB lock, with an in-memory cache. Unresolvable references are left in place and logged once, never blanked. Writes (`save_provider`, `update_provider_settings_config`) externalise while the flag is on and fall back to plaintext if the keychain fails. Passphrase sync export resolves references in an in-memory copy, and stripped export turns them into the marker. Sync import, SQL import and backup restore re-externalise when the flag is on. Local SQL export and the binary backups keep references by design (same-device restore; see the comment on `export_sql_string`). Tests use the in-memory store: migrate → DAO read returns real values → dump has no `sk-` → restore, plus unavailable keychain, read-back mismatch and save fallback, encrypted export containing real values, and import re-externalising. Follow-ups done (2026-12-01). The keychain now covers every row kind that holds keys (`SecretKind` in `dao/provider_secrets.rs`): `providers.settings_config` (`secret://provider/<app>/<id>/<path>`), `mcp_servers.server_config` env values and headers such as `Authorization` (`secret://mcp/<id>/<path>`), the `universal_providers` settings row (`secret://universal/<id>/apiKey`) and `proxy_live_backup.original_config` (`secret://live-backup/<app>/<path>`). Secrets inside config text fields (Grok / Codex `config.toml`, the raw OpenCode / OpenClaw / Hermes files in live backups) are found by parsing the text as JSON5, TOML or YAML and replaced in place by `<field ref>/@NNNN` tokens in one left-to-right pass; texts that already contain `secret://` are skipped, so resolving is an exact inverse and takeover release writes byte-identical files. Reads resolve at the DAO boundary (`get_all_mcp_servers`, `get_all_universal_providers`, `get_live_backup`, which returns the stored text unchanged when it has no references), so MCP projection and takeover restore keep writing real values; writes (`save_mcp_server`, universal provider saves, `save_live_backup`) externalise while the flag is on and fall back to plaintext on keychain errors. Migrate / restore / status iterate all four kinds with the same probe, read-back verification and compare-and-swap; the report now has `mcpServers`, `universalProviders` and `liveBackups` counts and each failure carries a `kind`. Passphrase sync export resolves all kinds; stripped export resolves first and then replaces whole-field secrets with the marker (live backups are never synced). Deleting a provider, MCP server, universal provider or live backup (and rewriting a row without a field) deletes the keychain entries it owned, unless another row still contains the reference. Tests (in-memory store): every kind migrates → DB dump has no `sk-` → DAO reads and live backups come back exact → restore returns all plaintext; deletion cleanup; shared-reference safety; live-backup fallback; sync exports; MCP projection into `~/.claude.json` with the keychain on; and `takeover_round_trip_with_keychain_keeps_keys_out_of_the_database`, which runs the per-adapter takeover round trip with migration during takeover and checks the dump. Stripped sync now also covers secrets embedded in config text (Grok / Codex TOML and similar): each becomes `<marker>:<key path>`, filled on import from the same key path in this device's copy of that text, or emptied. It also covers secrets passed as MCP command-line args (`--api-key sk-…`, `--token=…`), restored by position from the local server. Tests cover both, including the no-local-copy case. Still open: pre-existing `backups/*.db` files and the legacy JSON → DB first-run migration still hold plaintext. Values over 1 KiB stay in the DB (Windows credential size limit). Restoring an old local backup after deleting a row leaves its references unresolvable (logged, never blanked). macOS was reviewed by reading only (unsigned or re-signed builds may show a Keychain access prompt).
**Type** feature/security · **Priority** P1 · **Size** L

**Problem.** Provider API keys sit in plain JSON in `providers.settings_config` (SQLite, no file-permission hardening). The WebDAV password and S3 secret sit in `settings.json` (0600). Full SQL dumps uploaded to WebDAV/S3 (`database/backup.rs:~47–59`) contain every key unencrypted.

**Scope**
- [ ] A `SecretStore` abstraction: `keyring` crate (macOS Keychain, Windows Credential Manager, Secret Service on Linux) with a fallback to an encrypted local file for headless or Flatpak setups without Secret Service.
- [ ] Store references (`secret://provider/<id>/api_key`) in the DB, resolved on live-config write and proxy forward (cached in memory).
- [ ] A migration that moves existing keys on first launch, with a rollback path.
- [ ] Sync: optionally encrypt uploads with a user passphrase (age/XChaCha20-Poly1305 + Argon2id). Without a passphrase, upload with secrets stripped and show a warning.

**Acceptance criteria**
- After migration, `sqlite3 cc-switch.db .dump | grep sk-` returns nothing. An encrypted sync round-trips between two machines with the passphrase and fails cleanly without it.

### FEAT-13 · `cc-switch` CLI and headless proxy daemon · ✅ Done
> New `cc-switch-cli` binary (`src/bin/cc-switch-cli.rs` → `cc_switch_lib::cli`, no new dependencies; `default-run` keeps the desktop binary as the default): `list [<app>]`, `current <app>`, `switch <app> <id-or-name>` (refuses while the app is taken over, since local routing owns its live config), `profiles`, `profile apply <profile> <scope>` (same takeover guard), `usage [--days N] [--app]`, all with `--json`. `proxy status [--json]` reports the listen address and per-app takeover flags from the shared DB, and probes `/health` to say whether a proxy is actually running. `proxy serve` is the headless daemon: it runs the real `ProxyServer` in the foreground until Ctrl-C, refuses to start when something already answers on the port (for example the desktop app), and leaves every app's live config alone. It uses the new tokio `signal` feature; `cargo deny` passes. Tested by a parser test and a probe test against a real server on an ephemeral port. The binary was smoke-tested (stopped → serve → running JSON → second serve refused → Ctrl-C clean exit). Shipping: the release workflow now builds `cc-switch-cli` on every matrix runner and attaches standalone archives to the release (`CC-Switch-CLI-<tag>-Linux-<arch>.tar.gz`, `-macOS-universal.tar.gz` built with `lipo` and signed with the release identity when present, `-Windows[-arm64].zip`). The Linux branch of that step was run here end to end (release build, archive contains a working 12 MB binary); the macOS and Windows branches will first run on the next tag. The CLI is shipped next to the installers rather than inside them as a Tauri sidecar, so installer builds are untouched.
**Type** feature · **Priority** P3 · **Size** L · **Depends on** REF-01, REF-17
The services layer is already UI-agnostic (integration-tested in `src-tauri/tests`). Add a `cc-switch` binary (clap): `list`, `switch <app> <provider>`, `profile apply <name>`, `proxy start|stop|status`, `usage --since 7d`, with `--json` output. The headless mode runs the proxy with no window (for SSH/dev boxes). The desktop app and the CLI share the DB safely thanks to WAL (REF-04).

### FEAT-14 · ✅ Done · Update channels
> Settings → About has a Stable / Beta selector (`updateChannel` setting). The new `check_for_update` command and `install_update_and_restart` build the updater from that setting: stable keeps the `releases/latest/download/latest.json` endpoint from `tauri.conf.json`, while beta points at `releases/download/updater-beta/beta.json`. The release workflow now copies every build's verified `latest.json` to `beta.json` on a fixed `updater-beta` pre-release, creating it on first use. Since publishes are pre-releases that maintainers promote by hand, stable only gets promoted builds and beta gets every build. The frontend checks through the command instead of the JS plugin, so the channel applies to both checking and installing. Unit test for channel selection. The new workflow step has not run yet; the first release after this will create `updater-beta`.
**Type** feature · **Priority** P3 · **Size** S
`tauri.conf.json:~62–66` has a single `releases/latest/download/latest.json` endpoint. Add a `beta.json` endpoint published from pre-releases, and a Settings toggle "Update channel: Stable / Beta".

### FEAT-15 · Pluggable quota adapters · 🟡 Declarative engines done, balance parsers retired, feed delivery done; coding-plan quotas stay hand-written
> `config/quotaAdapters.ts`: a `QuotaAdapterSpec` (request + field-path mappings + unit/scale) compiles to the existing sandboxed `{request, extractor}` usage-script format, so declarative adapters reuse the SEC-03 engine with no new runtime. Three proof adapters (DeepSeek, OpenRouter, SiliconFlow — mirroring `balance.rs`) are unit-tested by evaluating the compiled script; the custom template has a "Load an adapter…" picker. Backend (2026-12-01): `services/balance.rs` no longer hand-codes each vendor. Its five vendors (six adapters: DeepSeek, StepFun, SiliconFlow CN / EN, OpenRouter, Novita) are now data in `services/balance_adapters.json` — host match, URL, optional `items` array and `base` object, number fields with defaults (`remaining` / `total` / `used`, remaining derived as total − used), `divideBy`, plan name / unit as fixed values or paths, validity as a boolean path (`$.` = response root) or "remaining > 0", and an invalid message — executed by one request function (unchanged error-channel semantics) and one pure parser, `apply_adapter`. The per-vendor functions (~330 lines) are gone; `adapters_match_the_hand_written_parsers` checks each vendor's response shapes (including missing fields, string numbers, the `data` fallback and the error for a missing required `data`) against what the old parsers returned. Still open: (1) ~~shipping adapters through the FEAT-05 signed feed~~ — done, see below; (2) `coding_plan.rs` (Kimi / Zhipu / MiniMax coding plans) stays hand-written, because those use several endpoints per vendor, tier tables and rolling windows that the single-request adapter format does not describe.
> **Feed delivery (2026-12-01).** The FEAT-05 signed feed's `balanceAdapters` section (same JSON as `balance_adapters.json`) overrides bundled adapters by `id` or adds new vendors; the bundled file stays the fallback and is used whenever updates are off or no feed verifies. Because an adapter sends the user's API key, a feed adapter must request an https URL on one of its own `hosts` (checked when the feed is verified) and, at lookup time, that host must be the provider's own host or one the bundled adapter with the same id already uses — otherwise it is ignored and the bundled adapter is used (tests: override, addition, key-exfiltration attempts). Remaining: item (2) above only.
**Type** feature · **Priority** P3 · **Size** L
`services/coding_plan.rs` (2.2k lines) and `balance.rs` hand-code each vendor (Zhipu, MiniMax, GLM, Kimi…), and these generate steady fix churn. Define a declarative quota adapter (endpoint, auth header template, JSONPath mappings for used/limit/reset) shipped in the FEAT-05 feed, with the sandboxed usage-script engine (SEC-03) as the escape hatch. Port 3 existing vendors as proof.

### FEAT-16 · Package-manager distribution · 🟡 Manifests + arm64 Flatpak in CI; first run and publishing secrets pending
> `.github/workflows/packaging.yml` runs on each published release: builds the Flatpak bundle from the x86_64 `.deb` (`flatpak-github-actions`) and uploads it, runs `brew bump-cask-pr cc-switch` when `HOMEBREW_GITHUB_API_TOKEN` is set, and opens a winget PR when `vars.WINGET_PACKAGE_ID` + `WINGET_TOKEN` are configured. Templates and rendering (2026-12-01): `packaging/homebrew/cc-switch.rb.in` (cask: DMG URL, `livecheck`, `auto_updates`, `zap` paths) and `packaging/winget/{version,installer,locale.en-US}.yaml.in` (schema 1.6.0, x64 + arm64 MSI, `Scope: user` to match the per-user WiX template) are filled by `scripts/render-package-manifests.mjs` with the SHA-256 of the released installers; a missing asset or unknown placeholder fails the run, so no manifest with a placeholder hash is produced. A new `manifests` job runs it on every release and attaches `CC-Switch-<tag>-package-manifests.zip` (also a workflow artifact), so maintainers can submit the cask / winget manifests by hand even before the publishing secrets exist. The Flatpak job is now a matrix (x86_64 on `ubuntu-24.04`, aarch64 on `ubuntu-24.04-arm` from the arm64 `.deb`). Tests: `tests/scripts/renderPackageManifests.test.mjs`. Still pending, not doable from here: none of these jobs has run yet (they trigger on a published release), the winget package id default `farion1231.CCSwitch` and the Homebrew/winget secrets need maintainer confirmation, and the aarch64 Flatpak build depends on the flathub container image being available for arm64 runners.
**Type** feature/infra · **Priority** P3 · **Size** M
Build Flatpak in CI (today `flatpak/` is a manual deb-to-flatpak recipe), add a Homebrew cask bump action, and publish a winget manifest PR on each release.

---

---

## Detailed area backlogs

The main roadmap above holds the cross-cutting tickets. A second audit pass split the code into seven areas and added the following tickets, each with evidence, steps and acceptance criteria:

| File | Prefix | Tickets | Feature ideas |
|---|---|---|---|
| [tickets/live-config-writers.md](tickets/live-config-writers.md) | LIVE | 22 (5 ✅) | 5 |
| [tickets/proxy-internals.md](tickets/proxy-internals.md) | PRX | 23 | 4 |
| [tickets/mcp-skills-prompts-deeplinks.md](tickets/mcp-skills-prompts-deeplinks.md) | MCP, SKILL, PROMPT, DL | 25 | 6 |
| [tickets/sync-db-settings-profiles.md](tickets/sync-db-settings-profiles.md) | SYNC, DB, SET, PROF | 22 | 6 |
| [tickets/usage-pricing-quota.md](tickets/usage-pricing-quota.md) | USE | 22 | 7 |
| [tickets/sessions-tray-platform.md](tickets/sessions-tray-platform.md) | SESS, PLAT, REL | 24 | 6 |
| [tickets/frontend-ux.md](tickets/frontend-ux.md) | UX | 26 | 7 |

**Total backlog:** 74 roadmap tickets + 164 area tickets + 41 area feature ideas = **279 items**.

### Area P0/P1 items to pull into Phases 0–1

| Phase | Tickets |
|---|---|
| Phase 0 (`v3.17.1`) | LIVE-06, USE-03, PRX-05, PRX-06, PRX-08, PRX-11, SYNC-07, MCP-03, DL-02, SKILL-05, PLAT-08 |
| Phase 1 (`v3.18.0`) | LIVE-07/08/10/13/14/19/21, PRX-01/02/04, MCP-01/02/04/05/07/12, SKILL-01, PROMPT-01, SYNC-01/02/03/05/06, DB-01/04, SET-01/02, USE-01/02/04/05/15, SESS-01/02/03, PLAT-01/04/05/06/09, UX-01/02/03/04/07/09/14 |

## Suggested sprint slicing (2-week sprints, ~2 engineers)

| Sprint | Tickets |
|---|---|
| S1 (Phase 0) | SEC-01, SEC-02, SEC-03, SEC-04, SEC-05, FIX-01, FIX-02, FIX-03, FIX-04, FIX-07, INFRA-02 → **v3.17.1** |
| S2 | INFRA-01, INFRA-04, INFRA-08, INFRA-09, INFRA-10, FIX-08, SEC-06, SEC-07, FIX-05, FIX-06 |
| S3 | REF-01 (start), REF-03, REF-04, FIX-09–11, FEAT-11, INFRA-03, INFRA-06 → **v3.18.0** |
| S4 | REF-02, REF-05, REF-10, REF-13 (PR 1), FEAT-01 |
| S5 | REF-11, REF-12, REF-13 (PR 2), REF-18, REF-14 |
| S6 | REF-13 (PR 3–4), REF-19, REF-20, PERF-01, A11Y-01, FEAT-02 → **v3.19.0** |
| S7+ | FEAT-05, FEAT-12, FEAT-06, FEAT-09, FEAT-10, FEAT-03, FEAT-08, remaining REF/PERF, then P3 items |

## Labels for issue import

`type:fix` · `type:security` · `type:refactor` · `type:feature` · `type:infra` · `type:test` · `type:perf` · `type:a11y` · `priority:P0..P3` · `size:S|M|L|XL` · `phase:0..3` · `area:proxy|takeover|db|frontend|presets|session-manager|sync|skills|mcp|usage|i18n|ci|release`
