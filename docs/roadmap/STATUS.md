# Roadmap status

Snapshot of where each ticket in [tickets.md](tickets.md) stands on branch `claude/nifty-feynman-s6le9x`. "Done (activation pending owner)" means the work is complete and only needs secrets or a release from the repository owner.

| Ticket | Title | Status | Notes |
|---|---|---|---|
| SEC-01 | Zip-slip path traversal in skill archive extraction | Done |  |
| SEC-02 | MCP deeplink import writes unvalidated commands to every app's live config | Done |  |
| SEC-03 | API keys written to predictable, world-readable temp files when launching a terminal | Done |  |
| SEC-04 | Newly created secret-bearing files get default (0644) permissions | Done |  |
| SEC-05 | Proxy routes inject real credentials without authenticating the caller | Done |  |
| SEC-06 | Usage scripts run in QuickJS without memory or time limits | Done |  |
| SEC-07 | `load_messages` skips the provider-root containment check | Done |  |
| SEC-08 | User-supplied S3 endpoint can panic the app | Done |  |
| SEC-09 | Debug logs contain full request/response bodies and may contain credentials | Done |  |
| FIX-01 | Windows `atomic_write` deletes the target before renaming (data loss on failure) | Done |  |
| FIX-02 | DB init mutates the schema before the pre-migration backup and before the "DB too new" check | Done |  |
| FIX-03 | Enable SQLite WAL mode and busy_timeout | Done |  |
| FIX-04 | Shell rc editor (`env_manager`) breaks Windows paths, removes too much, writes non-atomically | Done |  |
| FIX-05 | Remaining raw `fs::write` calls on user config files | Done |  |
| FIX-06 | Writing Claude `settings.json` re-sorts all user keys | Done |  |
| FIX-07 | `codex debug models` subprocess has no timeout and flashes a console on Windows | Done |  |
| PRX-01 | Raw-write fallback can send the same POST upstream twice (double billing) | Done |  |
| PRX-02 | With failover off, all timeouts are disabled — a stalled stream can hang for 24 h | Done |  |
| PRX-03 | Hyper raw path ignores `streaming_first_byte_timeout` | Done |  |
| PRX-04 | Raw hyper path opens a new TCP+TLS connection per request | Done |  |
| PRX-05 | Header-case map is captured once per connection, then reused for all keep-alive requests | Done |  |
| PRX-06 | Lifecycle races: lock held across `.await`, check-then-act start, no rollback on failed restart | Done |  |
| PRX-07 | Proxy restart discards breaker state and conversation history; stop doesn't drain | Done |  |
| PRX-08 | Circuit breaker correctness: non-atomic transitions, lifetime counters, inconsistent defaults | Done |  |
| PRX-09 | Fail-back flapping rewrites live configs on every recovery | Done |  |
| PRX-10 | Replace ~9 hand-rolled SSE loops with one `SseDecoder` (fixes truncated final events) | Done |  |
| PRX-11 | Bound memory: response buffering caps and no per-attempt body clones | Done | Benchmark test: a 50 MB request through 3 providers peaks at the same proxy heap as through 1 (152 MB, ~3x the body; was ~7x). Target amended by the owner to "no per-attempt growth, under 3x". |
| PRX-12 | Malformed client JSON returns 500 instead of 400 | Done |  |
| PRX-13 | Usage is logged even when logging is disabled, if the config lock is contended | Done |  |
| PRX-14 | Unify stop-reason mapping and usage builders across protocol bridges | Done |  |
| PRX-15 | Synchronous SQLite calls on tokio workers in the request hot path | Done |  |
| REF-01 | Introduce an `AppAdapter` trait to replace per-app `match` sprawl | Done |  |
| REF-02 | Normalize per-app enablement into a table (no migration per new app) | Done | Legacy enabled_<app> columns still written for one release by design; drop after v17. |
| REF-03 | Structured `AppError` across all commands (`{ code, message, params }`) | Done |  |
| REF-04 | Generate TypeScript bindings for commands and DTOs (tauri-specta) | Done | ts-rs types for provider/settings/proxy DTOs; `src/types/generated/commands.ts` typed wrappers used by the provider, proxy and settings APIs; `Provider`/`ProviderMeta`/`Settings` are the generated types plus explicit refinements; CI drift check. (ts-rs instead of tauri-specta.) Found and fixed: `autoSyncConfirmed` was dropped on save; takeover status lacked hermes/claude-desktop. |
| REF-05 | Make commands async and remove `futures::executor::block_on` | Done |  |
| REF-06 | Split `commands/misc.rs` (5.4k lines) and unify terminal launchers | Done |  |
| REF-07 | Split `services/provider/mod.rs` (4k) and `live.rs` (2.6k) | Done |  |
| REF-08 | Split proxy god files and add a `TakeoverTarget` trait | Done |  |
| REF-09 | `schema.rs`: migration table + move pricing seed data to a resource file | Done |  |
| REF-10 | Split `codex_config.rs` (3.5k lines) | Done |  |
| REF-11 | Split `lib.rs` startup and move imports off the synchronous setup path | Done |  |
| REF-12 | Remove dead code and unused config fields | Done |  |
| REF-13 | Usage stats: move cost backfill off the read path, make limit queries indexable | Done |  |
| FE-01 | Split `ProviderForm.tsx` (2.6k lines) into per-app strategies | Done |  |
| FE-02 | Vendor registry for presets + stable preset IDs | Done |  |
| FE-03 | App shell: navigation hook, event bridges, code splitting, lazy locales | Done | App.tsx 432 lines; lazy views, provider dialogs and icon set; main chunk 4,161 kB (ticket baseline) → 707 kB. |
| FE-04 | Route all `invoke` calls through the API layer | Done |  |
| FE-05 | Consistent mutation error handling + unhandled promise fix | Done |  |
| FE-06 | Edit dialog may wipe unsaved edits on background refetch | Done |  |
| FE-07 | i18n completeness, parity, and no Chinese-only fallbacks | Done |  |
| FE-08 | Accessibility pass: icon buttons, clickable divs, automated checks | Done |  |
| FE-09 | Replace 2–5 s proxy polling with backend events | Done |  |
| FE-10 | Remove or hide the "Agents — Coming Soon" stub view | Done |  |
| FE-11 | Split remaining oversized components | Done | No component file > 800 lines (largest 752). |
| FE-12 | Eliminate `any` hot spots | Done | 1 justified `any` left in src/ (McpServer index signature); no-explicit-any is an error. |
| FEAT-01 | Show circuit-breaker state per provider in the UI | Done |  |
| FEAT-02 | Enforce provider daily/monthly spend limits in the proxy | Done |  |
| FEAT-03 | Active health probes for open breakers | Done |  |
| FEAT-04 | One-click session resume on Windows and Linux | Done |  |
| FEAT-05 | Persistent, incremental session index + sensitive-info masking | Done | `session_index` table (schema v18, device-local: excluded from sync) caches session metadata for every provider: per file for Claude, Codex, Gemini, Grok Build, OpenCode, Hermes (JSONL) and OpenClaw (display names applied on top), and per store for the OpenCode/Hermes SQLite databases (re-read only when the database or its WAL changes). 1,000 sessions list in ~3 ms warm vs ~260 ms cold (benchmark test). Masking on display and copy is tested. |
| FEAT-06 | Store secrets in the OS keychain | Done |  |
| FEAT-07 | End-to-end encrypted WebDAV/S3 sync payloads | Done |  |
| FEAT-08 | Remote, signed preset & pricing catalog | Done (activation pending owner) | Signed catalog, verification, cache, fallback, tests and the Catalog workflow are in; the live "preset without a release" demo happens when the owner publishes a release and runs the workflow. |
| FEAT-09 | Project profiles: directory auto-activation and import/export | Done | Design doc approved by the owner; activation always asks before switching. |
| FEAT-10 | Deeplink completion: claude-desktop target, `config_url`, unified app list | Done |  |
| FEAT-11 | MCP parity across apps | Done |  |
| FEAT-12 | Spike: proxy/takeover for OpenCode, OpenClaw and Hermes | Done |  |
| FEAT-13 | Configurable failover policies (retry, backoff, fail-back) | Done |  |
| FEAT-14 | German locale (app + manual) | Done | Full review of all 2,703 German UI strings (149 fixed) and the German manual (20 files aligned with the UI labels). A native-speaker pass is still welcome. |
| FEAT-15 | Activity center (notifications & background events) | Done | Includes optional OS notifications per event kind. |
| FEAT-16 | Undo / trash for destructive actions | Done |  |
| FEAT-17 | Release channels (stable/beta) with real release notes in the updater | Done |  |
| QA-01 | Add ESLint (typescript-eslint, react-hooks, jsx-a11y) to CI | Done |  |
| QA-02 | i18n key-parity check in CI | Done |  |
| QA-03 | Supply-chain scanning: cargo-deny, pnpm audit, CodeQL | Done |  |
| QA-04 | Proxy end-to-end test harness with a mock upstream | Done |  |
| QA-05 | Migration chain tests from every historical schema version | Done |  |
| QA-06 | Frontend test gaps + coverage thresholds | Done | Coverage thresholds enforced; every listed item tested; MSW fallbacks generated from the backend command registry plus drift tests (mocks must name real commands, every `invoke("…")` in src/ must be registered). |
| QA-07 | Build the app bundle on PRs (catch packaging breakage early) | Done |  |
| QA-08 | Use the pinned Rust toolchain consistently | Done |  |
| QA-09 | Code signing for Windows (Authenticode) and Linux packages | Done (activation pending owner) | Authenticode + GPG signing steps are in release.yml; they activate when the owner adds the certificate/key secrets (owner decision, recorded). |
| QA-10 | Flatpak: build it or drop it | Done |  |
| QA-11 | Release automation: version bump, Unreleased changelog, notes | Done |  |
| QA-12 | Fix repo automation paper cuts | Done |  |
| DOC-01 | Architecture & contributor docs (+ CLAUDE.md/AGENTS.md) | Done |  |
| DOC-02 | Fix stale CONTRIBUTING.md | Done |  |
| DOC-03 | User manual: 3.17 features and corrections | Done |  |
| DOC-04 | Move and refresh the Session Manager PRD | Done |  |
| DOC-05 | Threat model in SECURITY.md | Done |  |
