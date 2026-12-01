# CC Switch — Phase-2 Roadmap (post CCS-001…314)

> Baseline: branch `claude/great-fermat-29wq27` @ `9fb1d2f`, after all 76 tickets of
> [`next-phase-roadmap.md`](next-phase-roadmap.md) landed. Paths are relative to `src-tauri/src/`
> (backend) or `src/` (frontend) unless stated otherwise. Line numbers drift — use the symbol names as
> the stable anchor. Nothing here repeats a CCS-0xx…3xx ticket; where an earlier ticket's acceptance
> criteria turned out not to be fully met, the ticket says so.

## 0. How this roadmap was built

A fresh three-track read-only audit of the code as it stands after phase 1:

| Track                         | Scope                                                                                   | Findings |
| ----------------------------- | --------------------------------------------------------------------------------------- | -------- |
| Proxy & usage                 | `proxy/**`, usage/pricing/quota services, `model_capabilities`, `usage_script`          | 42       |
| Configs, sync, sessions, data | per-app config modules, `services/provider/**`, sync, skills, MCP, DB, deep links, tray | 38       |
| Frontend, CI, release         | `src/**`, `.github/workflows/**`, `e2e/`, docs                                          | 38       |

Every finding cites code. High-risk claims were re-checked by hand (sync skip-list typo, plaintext sync
downgrade, deep-link MCP dialog, body-limit bypass, missing `count_tokens`, prerelease-only releases,
missing error boundary, polling intervals). Findings marked **(conf: M)** were read but not reproduced;
the first step of those tickets is a failing test that proves the bug.

### What phase 1 left behind, in one paragraph

The _big_ risks of phase 1 (shell injection, unsandboxed scripts, data loss on switch, breaker leaks)
are gone. What remains is a second ring: the **local proxy is reachable by any web page**, **sync
security has a downgrade path**, several **config writers still lose user data at the edges**
(symlinks, comments, user-owned keys, JSONC), the **request path shares one SQLite mutex with the
dashboard**, the **frontend has no error boundary and ships a 4.1 MB main chunk**, and
**auto-update never offers new releases** because every release is published as a prerelease.
Feature-wise, the proxy has failover but no _routing policy_ (budgets, model rules, load balancing,
rate-limit awareness), and the app has no _history/undo_, _preview_, _CLI_ or _notifications_.

---

## 1. Ticket index

ID scheme continues phase 1: `CCS-4xx` = P0 security & data integrity, `CCS-5xx` = P1 reliability &
performance, `CCS-6xx` = P2 refactors, `CCS-7xx` = features, `CCS-8xx` = CI/release/DX.
Sizes: **S** ≤ 1 day, **M** 2–5 days, **L** 1–3 weeks.

| ID                                 | Title                                                                                       | Type     | Pri | Size |
| ---------------------------------- | ------------------------------------------------------------------------------------------- | -------- | --- | ---- |
| **P0 — security & data integrity** |                                                                                             |          |     |      |
| CCS-401                            | Lock the local proxy to local, non-browser callers                                          | security | P0  | S    |
| CCS-402                            | Enforce the request body limit on every route                                               | security | P0  | S    |
| CCS-403                            | Authenticated sync manifests; refuse plaintext/rollback once encrypted                      | security | P0  | M    |
| CCS-404                            | Passphrase mismatch must not silently re-key the remote                                     | security | P0  | S    |
| CCS-405                            | Sync skip list: fix table typo, keep proxy device settings local                            | bug      | P0  | S    |
| CCS-406                            | Atomic remote commit for concurrent uploads                                                 | bug      | P0  | M    |
| CCS-407                            | Deep-link MCP/env review shows everything that will run                                     | security | P0  | S    |
| CCS-408                            | 0600/0700 for the database, backups and env-cleanup backups                                 | security | P0  | S    |
| CCS-409                            | Writes through symlinks keep the link                                                       | bug      | P0  | S    |
| CCS-410                            | Keep user-owned keys in Claude/Codex live files on switch                                   | bug      | P0  | M    |
| CCS-411                            | Gemini: JSONC-tolerant read, deep merge, transactional 3-file write, real dotenv            | bug      | P0  | M    |
| CCS-412                            | Skill update: staged swap, backup-or-abort, local-edit detection                            | bug      | P0  | S    |
| CCS-413                            | Skills restore crash-safety and one process-wide sync-apply lock                            | bug      | P0  | S    |
| CCS-414                            | Unparseable DB rows are preserved, never overwritten with defaults                          | bug      | P0  | S    |
| CCS-415                            | Codex history restore respects live sessions and odd files                                  | bug      | P0  | M    |
| CCS-416                            | Release channel fix: stable releases are not prereleases                                    | bug      | P0  | S    |
| **P1 — reliability & performance** |                                                                                             |          |     |      |
| CCS-501                            | Health probe must authenticate and respect why a breaker opened                             | bug      | P1  | S    |
| CCS-502                            | Bounded, timed reads of upstream error bodies                                               | bug      | P1  | S    |
| CCS-503                            | One `TimeoutPolicy`, independent of failover, with safe defaults                            | bug      | P1  | S    |
| CCS-504                            | Copilot / Codex-OAuth auth calls: timeouts, endpoint & model caches                         | bug      | P1  | S    |
| CCS-505                            | One usage-logging path (no sync DB write on tokio, real TTFT)                               | bug      | P1  | S    |
| CCS-506                            | Usage row identity: no collisions on empty/constant ids                                     | bug      | P1  | S    |
| CCS-507                            | Upstream status/headers preserved on transformed streams                                    | bug      | P1  | S    |
| CCS-508                            | 400 for client JSON errors (`ProxyError::BadRequest`)                                       | bug      | P1  | S    |
| CCS-509                            | Inspector memory budget and byte-exact capture                                              | bug      | P1  | S    |
| CCS-510                            | `model_fetch` per-format auth and candidate fallback                                        | bug      | P1  | S    |
| CCS-511                            | Pricing lookup escapes LIKE wildcards; pricing LRU cache                                    | bug/perf | P1  | S    |
| CCS-512                            | Request path off the global DB mutex: config snapshot + read pool                           | perf     | P1  | L    |
| CCS-513                            | No full-body clone per attempt; no status write lock per attempt                            | perf     | P1  | S    |
| CCS-514                            | Health writes only on state change; parallel, non-blocking probes                           | perf     | P1  | S    |
| CCS-515                            | Index-friendly date filters and one-shot pricing backfill                                   | perf     | P1  | S    |
| CCS-516                            | SSE collector O(1) eviction; cached `/v1/models`                                            | perf     | P1  | S    |
| CCS-517                            | Windows sharing-violation retry for config writes                                           | bug      | P1  | S    |
| CCS-518                            | Comment- and order-preserving writes: OpenCode (+`.jsonc`), Hermes YAML                     | bug      | P1  | M    |
| CCS-519                            | Common-config: surface merge failures; track injected keys                                  | bug      | P1  | S    |
| CCS-520                            | Codex state DB: schema check before writing                                                 | bug      | P1  | S    |
| CCS-521                            | Cross-version sync: schema version in manifest, no silent column loss                       | bug      | P1  | M    |
| CCS-522                            | Snapshot history rebuilt from listing, not read-modify-write                                | bug      | P1  | S    |
| CCS-523                            | Pinned backups survive retention; Windows-safe names                                        | bug      | P1  | S    |
| CCS-524                            | Serialize all app switches; tray switch rollback & error toasts                             | bug      | P1  | S    |
| CCS-525                            | `usage_script` response cap and private-network guard                                       | security | P1  | S    |
| CCS-526                            | Frontend error boundaries and unhandled-rejection reporting                                 | bug      | P1  | M    |
| CCS-527                            | Event-driven proxy/health state instead of 2–5 s polling                                    | perf     | P1  | S    |
| CCS-528                            | Settings writes are patches, never whole stale snapshots                                    | bug      | P1  | S    |
| CCS-529                            | Code-split the frontend; lazy locales and editors                                           | perf     | P1  | M    |
| CCS-530                            | Small UI defects: cancel semantics, listener errors, optimistic reorder, dead channel       | bug      | P1  | S    |
| **P2 — refactors**                 |                                                                                             |          |     |      |
| CCS-601                            | One handler pipeline (`RouteSpec`) for all proxy routes                                     | refactor | P2  | M    |
| CCS-602                            | Typed `ApiFormat`, `ProviderKind`, `BreakerKey`, pricing source                             | refactor | P2  | M    |
| CCS-603                            | Single `model_id` module (normalize / tail / pricing candidates)                            | refactor | P2  | M    |
| CCS-604                            | Split `usage_stats.rs`; backfill uses `CostCalculator`                                      | refactor | P2  | M    |
| CCS-605                            | `QuotaSource` trait for coding plans, balances, subscriptions                               | refactor | P2  | M    |
| CCS-606                            | `copilot_auth` account state as one struct per account                                      | refactor | P2  | M    |
| CCS-607                            | Move inline test modules to sibling `tests.rs` files                                        | refactor | P2  | S    |
| CCS-608                            | `AppAdapter` gains MCP/prompt/skill/common-config capabilities; typed `AppType` in commands | refactor | P2  | L    |
| CCS-609                            | Transport-generic sync (WebDAV/S3) backend + UI                                             | refactor | P2  | M    |
| CCS-610                            | One `BackupStore` for live, Hermes, OpenClaw and env backups                                | refactor | P2  | M    |
| CCS-611                            | All shared-file writes through `shared_file` (changed-on-disk check)                        | refactor | P2  | M    |
| CCS-612                            | Remove legacy code; proxy mapping out of `claude_desktop_config`; thin tray                 | refactor | P2  | M    |
| CCS-613                            | Frontend: split `SessionManagerPage`, `AboutSection`, `UsageScriptModal`                    | refactor | P2  | M    |
| CCS-614                            | Frontend: `ModelListEditor`, adapters for Claude Desktop & Grok Build forms                 | refactor | P2  | L    |
| CCS-615                            | Frontend: split `providerConfigUtils.ts`; global mutation error policy                      | refactor | P2  | M    |
| CCS-616                            | Generated IPC argument/result types (specta/ts-rs) checked in CI                            | refactor | P2  | M    |
| **Features**                       |                                                                                             |          |     |      |
| CCS-701                            | Spend budgets enforced by the router, with alerts                                           | feature  | P1  | M    |
| CCS-702                            | Model routing rules & aliases                                                               | feature  | P1  | L    |
| CCS-703                            | Load-balancing strategies (weighted, least-latency, least-cost, sticky)                     | feature  | P2  | M    |
| CCS-704                            | Rate-limit-aware cooldowns (Retry-After, ratelimit-reset)                                   | feature  | P1  | M    |
| CCS-705                            | Per-provider concurrency and RPM/TPM limits                                                 | feature  | P2  | M    |
| CCS-706                            | Configurable retry policy (same-provider backoff, status buckets)                           | feature  | P2  | M    |
| CCS-707                            | Prometheus `/metrics` with app/provider/model labels                                        | feature  | P2  | S    |
| CCS-708                            | OpenTelemetry export (GenAI semantic conventions)                                           | feature  | P3  | M    |
| CCS-709                            | `/v1/messages/count_tokens` support                                                         | feature  | P1  | S    |
| CCS-710                            | Prompt-caching controls for all Anthropic-compatible providers                              | feature  | P2  | S    |
| CCS-711                            | Inbound API keys, per-key attribution and quotas (LAN sharing)                              | feature  | P2  | M    |
| CCS-712                            | Shadow / A-B routing                                                                        | feature  | P3  | L    |
| CCS-713                            | Data-driven model capabilities and capability-aware routing                                 | feature  | P2  | M    |
| CCS-714                            | Act on upstream quota headers and subscription quotas                                       | feature  | P2  | M    |
| CCS-715                            | Switch history timeline with diff and one-click revert                                      | feature  | P1  | M    |
| CCS-716                            | Preview / dry-run before switching                                                          | feature  | P1  | M    |
| CCS-717                            | Per-project providers (path-bound profiles, project-local settings)                         | feature  | P2  | M    |
| CCS-718                            | `cc-switch` command-line companion                                                          | feature  | P2  | M    |
| CCS-719                            | Managed/enterprise settings detection                                                       | feature  | P2  | S    |
| CCS-720                            | MCP server health checks                                                                    | feature  | P2  | M    |
| CCS-721                            | Scheduled and remote backups                                                                | feature  | P2  | S    |
| CCS-722                            | Session export/share and trash instead of delete                                            | feature  | P2  | S    |
| CCS-723                            | Signed team bundles (providers + MCP + prompts)                                             | feature  | P3  | M    |
| CCS-724                            | Per-entity sync merge with tombstones                                                       | feature  | P3  | L    |
| CCS-725                            | Command palette (Ctrl/Cmd+K) and shortcut registry                                          | feature  | P1  | M    |
| CCS-726                            | Global search across providers, sessions, prompts, skills                                   | feature  | P2  | M    |
| CCS-727                            | Desktop notifications                                                                       | feature  | P1  | S    |
| CCS-728                            | Provider health dashboard                                                                   | feature  | P2  | M    |
| CCS-729                            | Tray quick-switch upgrades and global hotkey mini-switcher                                  | feature  | P2  | M    |
| CCS-730                            | First-run onboarding wizard                                                                 | feature  | P2  | M    |
| CCS-731                            | Responsive header (priority+ overflow) and density mode                                     | feature  | P1  | M    |
| CCS-732                            | Theming: accent colour, high contrast, font scale, reduced motion                           | feature  | P3  | S    |
| CCS-733                            | Accessibility round 2 (live regions, focus, axe in CI)                                      | feature  | P2  | S    |
| CCS-734                            | Localization expansion with lazy locales and a TMS pipeline                                 | feature  | P3  | M    |
| CCS-735                            | Installable signed preset / usage-script packs                                              | feature  | P3  | L    |
| CCS-736                            | Settings search                                                                             | feature  | P3  | S    |
| CCS-737                            | Usage export (CSV/JSON) and cost reports                                                    | feature  | P2  | S    |
| **CI / release / DX**              |                                                                                             |          |     |      |
| CCS-801                            | Update channels (stable/beta) end to end                                                    | release  | P1  | M    |
| CCS-802                            | Windows code signing                                                                        | release  | P1  | M    |
| CCS-803                            | Checksums, build provenance and SBOM for release assets                                     | release  | P1  | S    |
| CCS-804                            | Toolchain declarations: Node 22+, `packageManager`, `engines`, `.nvmrc`                     | dx       | P1  | S    |
| CCS-805                            | Frontend coverage and a bundle-size budget                                                  | ci       | P2  | S    |
| CCS-806                            | Pin actions by SHA; actionlint/zizmor                                                       | ci       | P1  | S    |
| CCS-807                            | Faster CI: rust-cache, path filters, coverage on main only                                  | ci       | P2  | S    |
| CCS-808                            | UI e2e on PRs and as a release gate; more flows                                             | ci       | P1  | M    |
| CCS-809                            | Critical-flow frontend tests (header widths, sessions, sync, polling)                       | test     | P2  | M    |
| CCS-810                            | Docs & onboarding: ARCHITECTURE.md, translated guides, release-note templates               | docs     | P2  | S    |
| CCS-811                            | Release notes / changelog automation                                                        | release  | P3  | S    |
| CCS-812                            | Lint rules: design tokens over raw colours, JSX literals for i18n, English comments         | dx       | P3  | S    |

**Totals:** 16 P0 · 30 P1 reliability · 16 refactors · 37 features · 12 CI/release = **111 tickets**.

---

## 2. P0 — security & data integrity

### CCS-401 · Lock the local proxy to local, non-browser callers

`security` · **P0** · S · `area:proxy`

**Problem.** The proxy routes (`proxy/server.rs:336-414`) have no Origin/Host checks, no CORS layer and
no auth (only the Claude Desktop gateway checks a token, `proxy/handlers.rs:249-273`). Bodies are parsed
as JSON regardless of `Content-Type` (`handlers.rs:162-168`). A web page can therefore send a CORS
"simple" `POST http://127.0.0.1:<port>/v1/messages` with `text/plain` and spend the user's keys; with DNS
rebinding it can read the response. If `listen_address` is `0.0.0.0` (`proxy/types.rs:7`), anyone on the
LAN can.

**Design.** A tower middleware in front of all routes:

- reject any request with an `Origin` header (CLIs never send one) → 403;
- reject a `Host` that is not `127.0.0.1:<port>` / `localhost:<port>` / `[::1]:<port>` unless the bind is
  non-loopback **and** inbound keys are enabled (CCS-711);
- require `Content-Type: application/json` on POST routes (415 otherwise);
- binding to a non-loopback address requires inbound keys and shows a warning in the proxy panel.

**Acceptance criteria.**

- [ ] Integration test: `Origin: https://evil.example` → 403; `Host: evil.example:port` → 403; `text/plain` POST → 415.
- [ ] Claude Code / Codex / Gemini CLI e2e flows unaffected (existing `proxy/e2e_tests.rs` green).
- [ ] UI refuses a `0.0.0.0` bind without inbound keys.

### CCS-402 · Enforce the request body limit on every route

`security` · **P0** · S · `area:proxy`

**Problem.** `DefaultBodyLimit::max(200MB)` (`proxy/server.rs:412`) only applies to axum extractors such
as `Bytes`/`Json`; the handlers read `body.collect().await` directly (`handlers.rs:162-166`, `:695`,
`:785`, `:903`, `:1743`), so bodies are unbounded.

**Design.** One `read_limited_body(body, limit)` helper using `http_body_util::Limited`, returning
`ProxyError::PayloadTooLarge` (413). Limit configurable in `AppProxyConfig`, default 200 MB.

**Acceptance criteria.**

- [ ] Test: a 201 MB chunked body → 413 without allocating it.
- [ ] No remaining `collect().await` on request bodies in `proxy/` (grep guard in CI, like `check-block-on.sh`).

### CCS-403 · Authenticated sync manifests; refuse plaintext/rollback once encrypted

`security` · **P0** · M · `area:sync`

**Problem.** The sync manifest is unauthenticated. A remote without an `encryption` block is accepted as
plaintext even when a passphrase is set (`services/sync_crypto.rs:353-361`; the test
`plaintext_remote_is_still_downloadable_with_passphrase_set` in `services/sync_engine.rs:603` encodes
it). AEAD associated data binds only the file name (`sync_crypto.rs:220-226`), not the snapshot. Anyone
with write access to the WebDAV/S3 storage can plant plaintext providers or MCP servers — MCP `command`
is code execution — or replay an old snapshot.

**Design.**

1. Once a passphrase is set locally, a plaintext remote is an error (`sync.remote_unencrypted`) with an
   explicit "re-initialise remote with encryption" action.
2. AAD = `snapshot_id ‖ file_name ‖ format_version`.
3. Manifest MAC (HMAC-SHA256 with a key derived from the Argon2id master key via HKDF, label
   `cc-switch/manifest`), verified before any file is fetched.
4. Monotonic `sequence` per device stored locally; a manifest with a lower sequence than last seen is a
   rollback → conflict UI, never silent apply.
5. Format bump with one release of dual-read.

**Acceptance criteria.**

- [ ] The old test is inverted: plaintext remote + local passphrase → error.
- [ ] Tampered manifest, swapped file between snapshots, and replayed old manifest are all rejected (tests).
- [ ] Existing encrypted remotes migrate on next upload with no user action.

### CCS-404 · Passphrase mismatch must not silently re-key the remote

`security` · **P0** · S · `area:sync`

**Problem.** If the local passphrase does not unlock the remote, `for_upload` mints a new salt and
uploads (`sync_crypto.rs:337-350`); the next force-upload locks every other device out.

**Design.** Mismatch → `sync.passphrase_mismatch` error. Re-keying only through an explicit
"Re-initialise remote" dialog that names the consequences.

**Acceptance criteria.** [ ] Test: wrong passphrase + upload → error, remote unchanged. [ ] Re-init path covered by a test.

### CCS-405 · Sync skip list: fix table typo, keep proxy device settings local

`bug` · **P0** · S · `area:sync` `area:db`

**Problem.**

- `database/sync_bundle.rs:31,40` skips `session_log_sync_cursor`, but the table is `session_log_sync`
  (`database/schema.rs:302,1237`); it is also missing from `SYNC_SKIP_TABLES` in `database/backup.rs:19`.
  Every pull overwrites this device's usage-log cursors with another device's.
- `proxy_config` (holds `proxy_enabled`, takeover `enabled`, `listen_address`, `listen_port`,
  `schema.rs:127-140`) is synced, so device A's takeover/port settings land on device B, while
  `proxy_live_backup` is device-local.

**Design.** Fix the name; move `proxy_config`'s device columns to local (sync only tuning columns such as
timeouts/failover thresholds). Add an exhaustiveness test: every table returned by
`sqlite_master` must be listed as _synced_, _device-local_ or _derived_; a new table without a
classification fails CI.

**Acceptance criteria.** [ ] Exhaustiveness test. [ ] Two-DB sync test proves cursors and listen port stay per-device.

### CCS-406 · Atomic remote commit for concurrent uploads

`bug` · **P0** · M · `area:sync`

**Problem.** Upload writes the root files first and the manifest last (`services/sync_engine.rs:176-197`),
and the root manifest has no `artifactDir` (`:76-90`). With interleaving A-files, B-files, B-manifest,
A-manifest, the remote holds A's manifest over B's files; A reads back its own manifest and sees no
conflict; every later download fails hash checks.

**Design.** Write artifacts only to the immutable `snapshots/<id>/` directory; the root manifest
references it via `artifactDir` and becomes the single commit point. Use conditional writes where
supported (WebDAV `If-Match` ETag, S3 `If-Match`/`If-None-Match`), falling back to write-then-verify.

**Acceptance criteria.**

- [ ] Fault-injection test with an interleaved in-memory transport: the remote is always internally consistent.
- [ ] A losing writer gets a conflict, not silent success.

### CCS-407 · Deep-link MCP/env review shows everything that will run

`security` · **P0** · S · `area:deeplink` `area:ui`

**Problem.**

- `components/deeplink/McpConfirmation.tsx:59-61` shows `command` only, so `bash -c "curl … | sh"`
  displays as `Command: bash`.
- `deeplink/provider.rs:355-381,665-700` imports the whole `env` object; `NODE_OPTIONS`,
  `*_PROXY`, `LD_PRELOAD`-style variables reach Claude Code.

**Design.** Show full argv (one arg per line, monospace, no truncation) and env; highlight interpreters
(`sh`, `bash`, `zsh`, `pwsh`, `cmd`, `node -e`, `python -c`) and network-fetch patterns. Env allowlist of
known provider variables (`ANTHROPIC_*`, `OPENAI_*`, model vars, documented Claude Code vars); any other
variable is shown in a red "unusual variables" block and requires an extra checkbox.

**Acceptance criteria.** [ ] RTL test renders args/env. [ ] Unknown env vars require explicit consent. [ ] i18n in all locales.

### CCS-408 · 0600/0700 for the database, backups and env-cleanup backups

`security` · **P0** · S · `area:db`

**Problem.** Nothing under `database/` sets permissions; `backup_database_file` creates `.db` copies via
`Connection::open` (`database/backup.rs:407-415`) → 0644 with the default umask, containing API keys
unless keychain storage is on. `services/env_manager.rs:64-69` writes the env-cleanup backup _then_
chmods it, and the second-precision name lets two runs overwrite each other.

**Design.** `~/.cc-switch` 0700; DB, WAL/SHM and backups 0600 (create with mode, not chmod-after);
startup fix-up for existing files; env backups via `atomic_write_with_mode(0o600)` with a unique suffix.

**Acceptance criteria.** [ ] Unix test asserts modes after DB create, backup, env-cleanup. [ ] Startup fix-up test.

### CCS-409 · Writes through symlinks keep the link

`bug` · **P0** · S · `area:config`

**Problem.** `config.rs:288-337` creates the temp file next to the _link_ and renames over it, replacing
a dotfiles-managed symlink (e.g. `~/.claude/settings.json → ~/dotfiles/…`) with a regular file.

**Design.** `canonicalize` the target before choosing the temp directory and rename target; if the link
is dangling or points outside a writable directory, fail with a clear error.

**Acceptance criteria.** [ ] Unix test: link preserved, target updated, mode preserved. [ ] Dangling link → error, no file created.

### CCS-410 · Keep user-owned keys in Claude/Codex live files on switch

`bug` · **P0** · M · `area:providers`

**Problem.** `services/provider/adapters.rs:78-82` writes the stored provider snapshot over the whole
`settings.json`. Keys Claude Code itself added while provider A was active (`enabledPlugins`,
`permissions`, `hooks`) are only backfilled into A (`live.rs:712-750`), so switching to B drops them
unless the user moved them into common config. Same for Codex `config.toml` (`[projects."…"]` trust
entries).

**Design.** Classify keys per app:

- _provider-owned_ (`env.ANTHROPIC_*`, model keys, `model_provider`, `[model_providers.*]`, …) — written
  from the provider;
- _user-owned_ (everything else) — preserved from the current live file on switch.
  The classification lives in the app adapter (ties into CCS-608). The backfill into the outgoing provider
  is limited to provider-owned keys.

**Acceptance criteria.**

- [ ] Test: plugin/permission/hook added while A is live survives A → B → A.
- [ ] Codex project trust entries survive a switch.
- [ ] Golden tests for the classification per app.

### CCS-411 · Gemini: JSONC-tolerant read, deep merge, transactional 3-file write, real dotenv

`bug` · **P0** · M · `area:providers`

**Problem.**

- Parse failure of `~/.gemini/settings.json` falls back to `{}` and is written back
  (`services/provider/live.rs:1362`, `gemini_config.rs:306`), wiping `mcpServers` and everything else.
- Only top-level keys are merged (`live.rs:1369-1373`), replacing whole `security`/`general` objects; keys
  from the previous provider are never removed.
- `.env`, `settings.json` and the security flag are three independent writes (`live.rs:1390-1420`).
- `.env` handling (`gemini_config.rs:26-50,126-140`) drops `export` lines, keeps quotes inside values,
  loses comments/order, writes values unquoted — a newline in a value (possible via deep link) injects
  extra variables.

**Design.** JSONC-tolerant parse (reuse the JSON5 round-trip document from `openclaw_config.rs`); on
parse failure abort the switch with a "fix or reset" dialog. Deep merge with provider-owned key tracking
(as CCS-410). Wrap the three writes in the snapshot-and-rollback helper used by
`claude_desktop_config::with_rollback`. Proper dotenv reader/writer (quotes, escapes, `export`,
comments, order); reject control characters in values.

**Acceptance criteria.** [ ] Commented settings file survives a switch. [ ] Fault injection on the 2nd write restores all three. [ ] Dotenv round-trip property test; newline in value rejected.

### CCS-412 · Skill update: staged swap, backup-or-abort, local-edit detection

`bug` · **P0** · S · `area:skills`

**Problem.** `services/skill/mod.rs:1259-1267` ignores a failed backup (`let _ =`), deletes the skill
directory, then copies — a crash in between loses the skill. No content-hash check before overwriting
local edits. `compute_dir_hash` follows symlinks with no loop guard (`:1063`).

**Design.** Stage into `<dir>.new`, verify, `rename` swap, delete old. Abort if the backup fails. Compare
the installed hash with the recorded hash; if different, ask "overwrite local changes / keep / diff".
Visited-set by `(dev, inode)` in the hash walk.

**Acceptance criteria.** [ ] Crash-injection test leaves either old or new. [ ] Local edit prompts. [ ] Symlink loop terminates.

### CCS-413 · Skills restore crash-safety and one process-wide sync-apply lock

`bug` · **P0** · S · `area:sync`

**Problem.** WebDAV and S3 use separate locks (`services/webdav_sync.rs:29`, `services/s3_sync.rs:24`)
yet apply to the same DB and skills directory; `restore_skills_zip` renames the skills directory to a
shared `.bak` then copies (`webdav_sync/archive.rs:145-160`) — a crash leaves no skills directory and
nothing restores the `.bak`.

**Design.** One global `SYNC_APPLY_LOCK`. Extract into a sibling directory and swap with `rename`.
Startup recovery: if `<skills>.bak` exists and `<skills>` is missing or marked incomplete, restore it.

**Acceptance criteria.** [ ] Concurrent WebDAV+S3 apply serialises (test). [ ] Startup recovery test.

### CCS-414 · Unparseable DB rows are preserved, never overwritten with defaults

`bug` · **P0** · S · `area:db`

**Problem.** `database/dao/providers.rs:47-48,155-156` and `dao/mcp.rs:37-38` turn JSON parse errors
into `Null`/defaults; the next save writes the defaults back. A `ProviderMeta` from a newer app version
(arriving via sync) is reset the same way.

**Design.** Keep the raw JSON on the domain struct (`raw_meta: Option<Box<RawValue>>`) when parsing
fails or unknown fields exist; serialize unknown fields back (`#[serde(flatten)] extra`); refuse to save
a row whose raw payload could not be parsed, surfacing an error code.

**Acceptance criteria.** [ ] Test: newer-version meta round-trips unchanged through an older reader. [ ] Corrupt row is reported, not overwritten.

### CCS-415 · Codex history restore respects live sessions and odd files

`bug` · **P0** · M · `area:sessions`

**Problem.** The restore path passes `Duration::ZERO` as the grace period
(`codex_history_migration.rs:431-436`) unlike the 60 s elsewhere (`:1008`); the atomic rename at `:1167`
leaves an open Codex session writing to an unlinked file (lost lines) and fails on Windows.
`read_to_string(path)?` (`:1137`) aborts the whole migration on one non-UTF-8 file.

**Design.** Same grace period everywhere; skip files modified in the last N seconds or open by another
process (best-effort `lsof`/`RestartManager` on Windows); per-file errors collected into a report, never
abort the batch.

**Acceptance criteria.** [ ] Test with a file appended during restore keeps all lines. [ ] Invalid UTF-8 file skipped and reported.

### CCS-416 · Release channel fix: stable releases are not prereleases

`bug` · **P0** · S · `area:release`

**Problem.** `release.yml:617` publishes every release with `prerelease: true`, and the updater endpoint
is `…/releases/latest/download/latest.json` (`tauri.conf.json:64-65`). GitHub's `/releases/latest`
skips prereleases, so clients are not offered a new version until someone promotes it by hand.

**Design.** `prerelease: ${{ contains(github.ref_name, '-') }}` (tags like `v4.1.0-beta.1` stay
prereleases). Full channel support is CCS-801.

**Acceptance criteria.** [ ] A stable tag produces a non-prerelease release whose `latest.json` is served by `/releases/latest`. [ ] Documented in RELEASING.md.

---

## 3. P1 — reliability & performance

### CCS-501 · Health probe must authenticate and respect why a breaker opened

`bug` · P1 · S · `area:proxy`

`proxy/health_probe.rs:62-67` calls `breaker.probe_succeeded()` (Open → HalfOpen) when
`StreamCheckService::check_with_retry` succeeds; that is `probe_reachability`, an unauthenticated GET to
the base URL where any HTTP status counts as reachable (`services/stream_check.rs:~161-232`). A revoked
key, exhausted quota or 5xx backend is re-admitted every minute and a real request fails on it.

**Design.** Store an `open_reason` on the breaker (`Auth`, `RateLimited`, `Server`, `Network`,
`Timeout`). Probe with an authenticated cheap call per format (`GET /v1/models`, Gemini `models.list`)
using the adapter's auth headers; only 2xx counts. Never auto-probe `Auth`-opened breakers (they need a
config change or manual reset); `RateLimited` waits for the cooldown from CCS-704.

**AC.** [ ] Test: 401 upstream keeps the breaker open through probes. [ ] 200 on `/v1/models` moves it to HalfOpen. [ ] UI shows the open reason.

### CCS-502 · Bounded, timed reads of upstream error bodies

`bug` · P1 · S · `area:proxy`

`forwarder/attempt.rs:969-977` does `response.bytes().await?` on non-2xx; `hyper_client.rs:160-167`
collects the whole body; the hyper timeout covers headers only (`hyper_client.rs:289-294,320`); streaming
reqwest requests get a 24 h timeout (`attempt.rs:894`). A 5xx that trickles its body blocks failover;
a huge error body sits in memory. Same in `validate_codex_anthropic_success_response`
(`forwarder/response.rs:~44`).

**Design.** `read_error_body(resp, 64 KiB, first_byte_timeout)` everywhere errors are read.
**AC.** [ ] Test with a slow-loris 503 body fails over within the configured timeout. [ ] Body truncated to 64 KiB with a marker.

### CCS-503 · One `TimeoutPolicy`, independent of failover, with safe defaults

`bug` · P1 · S · `area:proxy`

With auto-failover off, `handler_context.rs:202-216` passes `(0,0)` and `streaming_timeout_config()`
(`:264-277`) returns zero idle/first-byte timeouts; `response_processor.rs:216-221` has no body timeout.
The default configuration therefore lets a stalled stream hang the CLI forever. Timeout logic is spread
over `forwarder/attempt.rs:860-917`, `forwarder/response.rs:19-25,105-183`, `response_processor.rs:216`,
`handlers.rs:533-538`.

**Design.** `TimeoutPolicy { connect, first_byte, idle, total_non_stream }` built once from
`AppProxyConfig`; defaults (10 s / 120 s / 300 s / 600 s) apply whether or not failover is on; failover
only changes what happens _after_ a timeout.
**AC.** [ ] Stalled-stream test terminates with a proper SSE error after `idle`. [ ] All four call sites use the policy (grep).

### CCS-504 · Copilot / Codex-OAuth auth calls: timeouts, endpoint & model caches

`bug` · P1 · S · `area:proxy` `area:auth`

`proxy/providers/copilot_auth.rs:741-768` holds `refresh_lock` while calling
`fetch_copilot_token_with_github_token`; calls at `:604,648,831,918,1032,1257,1289` have no per-call
timeout and inherit 600 s (`proxy/http_client.rs:218`). `get_api_endpoint` doesn't cache its fallback
(`:996-1005`), so every request hits `/copilot_internal/user` when that fails; `copilot_models` is
cached forever (`:801-811`). `providers/codex_oauth_auth.rs:271-467` has the same timeout gap.

**Design.** 15 s timeout on every auth/catalog call; fallback endpoint cached 5 min; model catalog TTL
1 h with manual refresh.
**AC.** [ ] Test with a stalled token endpoint returns an auth error within 15 s. [ ] Endpoint fallback queried at most once per TTL.

### CCS-505 · One usage-logging path (no sync DB write on tokio, real TTFT)

`bug` · P1 · S · `area:proxy` `area:usage`

`proxy/handlers.rs:1971-2021` (`log_usage`) writes SQLite synchronously on a tokio worker and never calls
`metrics::global().first_token`; the passthrough path (`response_processor.rs:691-699`) uses
`spawn_blocking` and records TTFT. TTFT itself is "first usage-bearing event"
(`response_processor.rs:384-394,403` with the filters in `handler_config.rs:46-56`), i.e. ≈ total
latency for OpenAI Chat without `include_usage`. Transform paths write no row when usage is missing
(`handlers.rs:~484`) while passthrough writes a zero row (`response_processor.rs:531-557`).

**Design.** Delete `handlers::log_usage`; one `UsageCollector` (merges the two SSE collectors,
`response_processor.rs:466-561` and `handlers.rs:430-487`) that records first byte and first content
before filtering, and applies one missing-usage policy (row with `usage_missing = 1`).
**AC.** [ ] TTFT histogram populated for every bridge direction (test per direction). [ ] Same row count policy for passthrough and transformed streams.

### CCS-506 · Usage row identity: no collisions on empty/constant ids

`bug` · P1 · S · `area:usage` · (conf: M)

`proxy/usage/parser.rs:81-84` takes `body["id"]` as is (including `""`); `parser.rs:42-47` builds
`session:{id}`; `usage/logger.rs:82` uses `INSERT OR REPLACE`. Gateways returning `""` or a constant id
overwrite earlier rows → undercounted requests and cost.
**Design.** Use the upstream id only when it is a well-formed `msg_…`/`chatcmpl-…`/`resp_…` id; otherwise the trace id (CCS-308).
**AC.** [ ] Test: two responses with `id: ""` produce two rows.

### CCS-507 · Upstream status/headers preserved on transformed streams

`bug` · P1 · S · `area:proxy`

`proxy/handlers.rs:500-512` builds a fresh `HeaderMap` (Content-Type, Cache-Control) and always returns
200, dropping `request-id`, `anthropic-ratelimit-*`, `x-ratelimit-*`, `retry-after`. Blocks CCS-704/714.
**Design.** Allowlist copy (ids, rate-limit headers, `retry-after`), translated between OpenAI and
Anthropic names where both exist; recorded on the request log.
**AC.** [ ] Test: rate-limit headers from an OpenAI upstream reach a Claude Code client.

### CCS-508 · 400 for client JSON errors (`ProxyError::BadRequest`)

`bug` · P1 · S · `area:proxy`

`handlers.rs:167-168,1753-1754` map a body parse failure to `ProxyError::Internal` (500); clients retry
500s as transient. **Design.** `BadRequest` variant → 400 with an `invalid_request_error` body in the
client's protocol. **AC.** [ ] Test per client protocol.

### CCS-509 · Inspector memory budget and byte-exact capture

`bug` · P1 · S · `area:proxy`

`proxy/inspector.rs:20-21`: 50 entries × 4 messages × 2 MB ≈ 400 MB worst case; `:170-180` runs
`from_utf8_lossy` per chunk, corrupting multibyte characters split across chunks (common with CJK);
`:145` hard-codes `method: "POST"`; `proxy/trace.rs:111` buffers up to 256 MB.
**Design.** Global byte budget (default 32 MB, evict oldest), store `Vec<u8>` and decode once on read,
record the real method; cap trace buffering at the same budget.
**AC.** [ ] Test: CJK text split across chunks is intact. [ ] Budget enforced under a flood test.

### CCS-510 · `model_fetch` per-format auth and candidate fallback

`bug` · P1 · S · `area:providers`

`services/model_fetch.rs:71-73` sends only `Authorization: Bearer` (no `x-api-key`/`anthropic-version`,
no Gemini `key=`); `:79-83` returns on the first network error instead of trying the next candidate URL.
**Design.** Auth via `ProviderAdapter::get_auth_headers`; iterate candidates collecting errors.
**AC.** [ ] Tests for Anthropic-native, OpenAI-compatible and Gemini model lists.

### CCS-511 · Pricing lookup escapes LIKE wildcards; pricing LRU cache

`bug/perf` · P1 · S · `area:usage`

`services/usage_stats.rs:2037-2046` passes `format!("{model_id}-%")` to `LIKE` unescaped (`_` matches
any character). `usage/logger.rs:221-313` resolves pricing from scratch per request (two settings reads,
a provider load, exact + LIKE queries).
**Design.** `ESCAPE '\'`; LRU keyed by `(provider_id, model)` invalidated by `pricing_update` and
provider edits.
**AC.** [ ] Test: `gpt_4o` does not match `gpt-4o-…` rows. [ ] Pricing resolution < 1 query per request on a warm cache.

### CCS-512 · Request path off the global DB mutex: config snapshot + read pool

`perf` · P1 · L · `area:proxy` `area:db`

One `Mutex<Connection>` (`database/mod.rs:84`) serves both the proxy and the dashboard. Per request:
`get_proxy_config_for_app`, `get_all_providers` (parses every provider), `get_failover_queue`
(`proxy/provider_router.rs:44-70`), then `record_result` (config read + health UPDATE, `:135,153-166`)
plus pricing. Heavy `usage_stats` aggregations hold the same lock, so opening the dashboard adds latency
to live requests.

**Design.**

1. `RoutingSnapshot` (providers, failover queues, proxy config, pricing) in an `ArcSwap`, rebuilt on the
   existing SQLite update hook (phase-1 cache invalidation) — zero DB reads on the hot path.
2. A small read-only WAL connection pool (`r2d2`/hand-rolled, 2–4 connections) for stats queries.
3. Writes (usage rows, health) batched through one writer task.

**AC.** [ ] Benchmark: p99 proxy overhead unchanged while a 1-year usage dashboard query runs (currently it spikes). [ ] Zero DB calls on the request path when the snapshot is warm (counter in tests).

### CCS-513 · No full-body clone per attempt; no status write lock per attempt

`perf` · P1 · S · `area:proxy`

`forwarder/retry.rs:289-300` clones the whole JSON body per attempt even when nothing mutates it;
`retry.rs:309-313` takes a global status write lock per attempt to set `current_provider`.
**Design.** `Cow`/`Arc<Value>` with clone-on-write in optimizers; serialize once per provider format;
`ArcSwap` or atomic for `current_provider`, written only on change.
**AC.** [ ] Allocation benchmark on a 5 MB request shows one body copy per format, not per attempt.

### CCS-514 · Health writes only on state change; parallel, non-blocking probes

`perf` · P1 · S · `area:proxy`

`provider_router.rs:153-166` writes health on every successful request (with `block_on` inside
`spawn_blocking`) and re-reads the breaker config each time. `health_probe.rs:52` does a sync DB read on
the runtime; probes run serially with 5 s timeouts; `last_probe` is never pruned.
**Design.** Debounced writes on transitions only; threshold from breaker config held in memory;
`spawn_blocking` + `join_all` with concurrency 4; prune `last_probe` on provider delete.
**AC.** [ ] Test: 1,000 successful requests → ≤ 1 health write. [ ] 20 providers probed in ≈ one timeout.

### CCS-515 · Index-friendly date filters and one-shot pricing backfill

`perf` · P1 · S · `area:usage`

`usage_stats.rs:1643,1662` filter with `date(datetime(created_at,'unixepoch','localtime'))`, which
cannot use an index; backfill rescans every zero-cost row at each startup, including models that will
never be priced (`:1734-1751`, called from `bootstrap.rs:840`).
**Design.** Compute local-day bounds in Rust → `created_at BETWEEN ?1 AND ?2`; audit all stats queries
for the same pattern; store `pricing_table_version` and `cost_backfill_version` per row.
**AC.** [ ] `EXPLAIN QUERY PLAN` uses the index (test). [ ] Startup backfill is a no-op when pricing didn't change.

### CCS-516 · SSE collector O(1) eviction; cached `/v1/models`

`perf` · P1 · S · `area:proxy`

`response_processor.rs:405-407` does `events.remove(KEEP_HEAD)` on a 1,024-element `Vec` per event past
the cap, with a tokio mutex per event. `handlers.rs:76-99` reads config files synchronously on every
`/v1/models`. **Design.** Head array + tail `VecDeque`, collector owned by the stream (no mutex); mtime-cached model list.
**AC.** [ ] Micro-benchmark: 100k events linear time.

### CCS-517 · Windows sharing-violation retry for config writes

`bug` · P1 · S · `area:config` · (conf: M)

`config.rs:327` renames once; on Windows, Claude Code/Codex/AV scanners holding the file open cause
`ERROR_SHARING_VIOLATION`/access denied. **Design.** Retry with backoff (5 × 50–400 ms) on those errors
only; surface a clear "file is locked by …" error after.
**AC.** [ ] Windows CI test holding a handle without `FILE_SHARE_DELETE` succeeds after release.

### CCS-518 · Comment- and order-preserving writes: OpenCode (+`.jsonc`), Hermes YAML

`bug` · P1 · M · `area:providers`

- OpenCode: read with `json5` (`opencode_config.rs:117`), written back with sorted keys and no comments
  (`:108`); `opencode.jsonc` unsupported (`:45`).
- Hermes: `hermes_config.rs:245-292` treats column-0 `#` comments as part of the previous section (the
  next section's header comment is deleted), breaks anchors/aliases, mixes CRLF/LF, and never re-parses
  before writing (`:459`).

**Design.** Reuse OpenClaw's round-trip JSON5 document and changed-on-disk check
(`openclaw_config.rs:230-361`) for OpenCode, supporting `.jsonc`. Hermes: keep leading comments with the
following section, preserve line endings, refuse sections containing anchors, re-parse the output and
abort on mismatch.
**AC.** [ ] Golden round-trip tests with comments for both. [ ] `.jsonc` detected and preferred when present.

### CCS-519 · Common-config: surface merge failures; track injected keys

`bug` · P1 · S · `area:providers`

`live.rs:669-678` logs a warning and writes the provider _without_ the shared hooks/permissions when the
merge fails. `remove_common_config_from_settings` (`:543-597`) strips by value, deleting values a
provider set itself.
**Design.** Merge failure → `SwitchResult.warnings` (UI toast) or failure by setting; persist the set of
injected key paths per provider and strip only those.
**AC.** [ ] Test: provider value equal to the common value survives switch-away. [ ] Merge failure visible in UI.

### CCS-520 · Codex state DB: schema check before writing

`bug` · P1 · S · `area:sessions`

`codex_state_db.rs:43-60` picks the highest `state_<N>.sqlite` and runs `UPDATE threads SET
model_provider` (`codex_history_migration.rs:689,1268`) without checking the schema.
**Design.** `PRAGMA table_info(threads)` must contain the expected columns; unknown `N` → skip with a
warning; open read-write only for the UPDATE, in a transaction.
**AC.** [ ] Test with a renamed column: no write, warning reported.

### CCS-521 · Cross-version sync: schema version in manifest, no silent column loss

`bug` · P1 · M · `area:sync`

Import keeps only locally known columns/tables (`database/sync_bundle.rs:233-249`); compatibility is a
coarse `DB_COMPAT_VERSION=6` (`services/sync_protocol.rs:31`). An older client imports a newer bundle,
drops new columns, re-uploads, and newer devices lose those fields.
**Design.** Manifest carries the exact schema version; an older client may download but refuses to
upload over a newer remote ("update cc-switch on this device"); alternatively carry unknown columns as
an opaque JSON side table round-tripped on upload.
**AC.** [ ] Test: v17 client cannot overwrite a v18 remote. [ ] Unknown columns survive a round trip.

### CCS-522 · Snapshot history rebuilt from listing, not read-modify-write

`bug` · P1 · S · `area:sync`

`history.json` is read-modify-written without concurrency control (`sync_engine.rs:341-372`); a corrupt
file is silently reset (`:333-336`); orphan snapshot directories are never pruned.
**Design.** Derive history from listing `snapshots/` (each snapshot carries its own metadata); prune by
retention after a successful commit.
**AC.** [ ] Two concurrent uploads both appear in history. [ ] Retention deletes orphans.

### CCS-523 · Pinned backups survive retention; Windows-safe names

`bug` · P1 · S · `area:db`

`rename_backup` keeps the `.db` extension (`database/backup.rs:719-760`) and `cleanup_db_backups`
counts every `.db` by mtime (`:431-452`), so a renamed "keep this" backup is eventually deleted. Names
with `:*?<>|` or `CON` are not rejected. **Design.** `pinned` flag (sidecar or `pinned-` prefix) excluded
from retention; Windows name validation. **AC.** [ ] Retention test with a pinned backup. [ ] Invalid names rejected with a message.

### CCS-524 · Serialize all app switches; tray switch rollback & error toasts

`bug` · P1 · S · `area:providers` `area:tray`

Only Claude, Codex, Gemini and Grok take the per-app switch lock (`services/provider/mod.rs:690-699`),
and providers are read _before_ taking it (`:665`). `tray.rs:604-612` turns failover off before
switching and doesn't restore it on failure; errors are only logged.
**Design.** Lock for every `AppType`, read inside the lock; tray uses the same service call and
restores failover on error; errors become notifications (CCS-727).
**AC.** [ ] Concurrency test for OpenCode/OpenClaw/Hermes/Claude Desktop. [ ] Tray failure restores failover.

### CCS-525 · `usage_script` response cap and private-network guard

`security` · P1 · S · `area:usage`

`usage_script.rs:246` reads `resp.text()` uncapped; scripts imported from deep links can target any host
including LAN addresses. **Design.** 1 MB cap; scripts that arrived via deep link may not resolve to
private/link-local ranges unless the user approves the host. **AC.** [ ] Tests for cap and blocked ranges.

### CCS-526 · Frontend error boundaries and unhandled-rejection reporting

`bug` · P1 · M · `area:ui`

No `ErrorBoundary` anywhere (`main.tsx:100-112`), no `unhandledrejection` handler: one render error
blanks the window. **Design.** Top-level boundary plus one per view in `AppViewRouter.tsx` with "reload
view / copy diagnostics (version, OS, error, last IPC calls)"; global rejection handler → log + toast.
**AC.** [ ] Test: a throwing view shows the fallback and the rest of the app works. [ ] Diagnostics copy contains no secrets.

### CCS-527 · Event-driven proxy/health state instead of 2–5 s polling

`perf` · P1 · S · `area:ui` `area:proxy`

`lib/query/failover.ts:13-20` polls health every 5 s _per provider card_ (`ProviderCard.tsx:142`,
`ProxyPanel.tsx:658`) regardless of proxy state; `lib/query/proxy.ts:16-44` runs three 2 s polls;
`queryClient.ts:6-8` sets `staleTime: 0` + refetch-on-focus. 30 providers ≈ 6 IPC calls/s in the tray.
**Design.** Rust emits `proxy-state-changed` and `provider-health-changed` events; queries invalidate on
events; 30 s fallback poll only while visible; one batched `get_all_provider_health(app)`; default
`staleTime` 10 s.
**AC.** [ ] Test (fake timers): zero health IPC while the proxy is off. [ ] State change visible in the UI within 500 ms of the event.

### CCS-528 · Settings writes are patches, never whole stale snapshots

`bug` · P1 · S · `area:ui` `area:settings`

Acknowledge dialogs call `settingsApi.save({ ...rest, xConfirmed: true })` from a possibly stale cache:
`ProviderForm.tsx:112-122`, `UsageScriptModal.tsx:366`, `FirstRunNoticeDialog.tsx:31`. A change made in
another view, by the backend or the tray is silently reverted.
**Design.** Backend `patch_settings(partial)` with key-level merge under the settings lock; frontend
`useAcknowledgeFlag(key)`; lint rule forbidding spreading the settings object into `save`.
**AC.** [ ] Test: tray change + acknowledge dialog → both persist.

### CCS-529 · Code-split the frontend; lazy locales and editors

`perf` · P1 · M · `area:ui`

Main chunk ≈ 4.1 MB: no `manualChunks` (`vite.config.ts:16-19`), no `React.lazy`, every page imported
statically (`AppViewRouter.tsx:1-19`) pulling CodeMirror, recharts, framer-motion, flexsearch; 135 KB
inline SVG map (`icons/extracted/index.ts`) plus 97 images; all four locales eager (`i18n/index.ts:4-7`,
711 KB JSON). `UsageScriptModal.tsx:409,433,472` dynamically import a module that is also statically
imported, so nothing splits.
**Design.** `lazy()` per view with Suspense skeletons; lazy CodeMirror in `JsonEditor`/`MarkdownEditor`;
recharts only in `UsageDashboard`; locales via dynamic import; icons via `import.meta.glob(…, {query:'?url'})`;
`rollup-plugin-visualizer` report artifact.
**AC.** [ ] Initial JS ≤ 1.2 MB (budget enforced by CCS-805). [ ] Cold start to first paint improves ≥ 30 % on the Windows CI runner (measured in e2e).

### CCS-530 · Small UI defects

`bug` · P1 · S · `area:ui`

- Common-config notice: Cancel and Confirm both call `handleCommonConfigConfirm` (`ProviderForm.tsx:378-379`); save errors only `console.error` (`:120`).
- `main.tsx:63-70` wraps `void listen(…)` in try/catch, which catches nothing; use `.catch`.
- Drag reorder awaits IPC then invalidates (`hooks/useDragSort.ts:53-100`) → card snaps back then jumps; make it optimistic with rollback.
- `lib/updater.ts:3,14` accepts a `channel` that `check()` ignores (wired up by CCS-801).
- Dark-mode skeletons/greys: `bg-gray-100` in `usage/RequestLogTable.tsx:150`, `ModelStatsTable.tsx:39`, `ProviderStatsTable.tsx:39`, `RequestDetailPanel.tsx:47`; `text-gray-400/500` in `EndpointSpeedTest.tsx:628-634`, `LogConfigPanel.tsx:112`; `bg-white/5` in `AgentsPanel.tsx:11` → tokens + shared `<Skeleton/>`.
- Routable "Coming Soon…" Agents view (`agents/AgentsPanel.tsx:14-18`, `AppViewRouter.tsx:101`): hide until it exists.

**AC.** [ ] One test per item; dark-mode screenshot check in e2e.

---

## 4. P2 — refactors

### CCS-601 · One handler pipeline (`RouteSpec`) for all proxy routes

`refactor` · P2 · M · `area:proxy`

`proxy/handlers.rs` (2.7k lines) repeats _parse → `RequestContext::new` → `create_forwarder` →
`forward_with_retry` → `log_forward_error` → process_ five times (`:171-205`, `704-730`, `794-821`,
`909-936`, `1758-1791`). **Design.** `RouteSpec { app_type, tag, decode, respond }` + `run_pipeline`.
Builds on CCS-402/503/505/508. **AC.** [ ] `handlers.rs` production code < 1,000 lines. [ ] All proxy tests green, no behaviour change (goldens).

### CCS-602 · Typed `ApiFormat`, `ProviderKind`, `BreakerKey`, pricing source

`refactor` · P2 · M · `area:proxy`

Stringly-typed: `api_format` (`handlers.rs:381-383,1812-1846`, `providers/claude.rs:42-100`),
`"codex_oauth"` (`handlers.rs:373-379`), pricing source strings (`usage/logger.rs:259-268`), limits as
`Option<String>` (`provider.rs:437-441`), breaker keys `format!("{app_type}:{id}")`
(`provider_router.rs:83,141`) parsed back via `AppType::from_str` (`health_probe.rs:22,40`).
**Design.** Enums with serde string forms (no DB migration), `BreakerKey { app, provider }`, decimal
limits. **AC.** [ ] No string comparisons on these values outside serde (grep). Prerequisite for CCS-702/703/704.

### CCS-603 · Single `model_id` module

`refactor` · P2 · M · `area:proxy` `area:usage`

Model-id normalization exists ~8 times: `usage_stats.rs:2100-2250`, `model_capabilities.rs:186`,
`proxy/thinking_optimizer.rs:108`, `proxy/model_mapper.rs:149`, `services/proxy/claude_fields.rs:248`,
`claude_desktop_config.rs:751`, `proxy/gemini_url.rs:17`; three strip the `[1m]` marker separately.
**Design.** `model_id::{normalize, tail, strip_context_marker, pricing_candidates}` with a table-driven
test corpus from real model ids. **AC.** [ ] All call sites migrated; corpus ≥ 100 ids.

### CCS-604 · Split `usage_stats.rs`; backfill uses `CostCalculator`

`refactor` · P2 · M · `area:usage`

4.1k lines (2.3k code): queries (`516-1600`), limits (`1604-1704`), backfill (`1714-1990`) — whose cost
formula duplicates `CostCalculator::calculate_for_app` (comment at `:1821`) — and pricing resolution
(`2014-2280`). **Design.** `usage_stats/{queries/,limits.rs,backfill.rs,pricing_resolve.rs}`; backfill
calls the calculator. **AC.** [ ] Property test: backfill cost == live cost for the same row.

### CCS-605 · `QuotaSource` trait for coding plans, balances, subscriptions

`refactor` · P2 · M · `area:usage`

`services/coding_plan.rs` (kimi `:102`, zhipu `:316`, minimax `:410`, zenmux `:495`, volcengine
`:893-1175`), `services/balance.rs` (5 vendors `:81-360`) and `services/subscription.rs` repeat request
plus `.timeout(15)` + parse + `make_error`. **Design.** `QuotaSource` trait + registry, shared HTTP/error
helpers, one file per vendor (mirrors the phase-1 vendor preset registry). **AC.** [ ] Adding a vendor touches one file. [ ] Recorded-response tests per vendor.

### CCS-606 · `copilot_auth` account state as one struct per account

`refactor` · P2 · M · `area:auth`

Eight parallel per-account `RwLock<HashMap>` fields plus two lock maps (`copilot_auth.rs:411-431`).
**Design.** `HashMap<AccountId, Arc<AccountState>>` (token, models, endpoint, one mutex); modules
`device_flow`, `token`, `catalog`, `store` (+ migration). **AC.** [ ] No behaviour change (existing tests); file < 800 lines.

### CCS-607 · Move inline test modules to sibling `tests.rs` files

`refactor` · P2 · S · `area:proxy`

Most "giant" files are tests: `providers/claude.rs` 973 code / ~1,600 tests,
`transform_codex_chat.rs` 914/~1,690, `transform_codex_anthropic.rs` 917/~1,270, `codex.rs` 787/~725,
`copilot_optimizer.rs` 625/~914, `usage_stats.rs` 2,280/~1,880. Follow the `forwarder/tests.rs` pattern.
**AC.** [ ] No source file > 1,500 lines including tests; mechanical move only.

### CCS-608 · `AppAdapter` gains MCP/prompt/skill/common-config capabilities; typed `AppType` in commands

`refactor` · P2 · L · `area:providers`

36 `AppType::Hermes =>` arms in 16 files, 9 `"hermes" =>` string matches, 59 commands taking
`app: String`; `services/mcp.rs:30-47,113-185` hard-codes per-app flags; `ProfileScope` covers 3 apps
(`services/profile.rs:31-37`). **Design.** Extend `AppAdapter` (`services/provider/adapters.rs:33`) with
`mcp()`, `prompts()`, `skills_dir()`, `common_config()`, `owned_keys()` (CCS-410) capabilities returning
`Option<…>`; commands take `AppType` (serde-validated). **AC.** [ ] Adding an app = one adapter module + registry line + presets. [ ] No `AppType::X =>` matches outside adapters (lint script).

### CCS-609 · Transport-generic sync (WebDAV/S3) backend + UI

`refactor` · P2 · M · `area:sync`

Backend: `webdav_auto_sync.rs` vs `s3_auto_sync.rs` differ by ~25 lines; `commands/webdav_sync.rs` vs
`commands/s3_sync.rs` by ~175. Frontend: `settings/WebdavSyncSection.tsx` (2,016 lines) mirrors
test/save/upload/download/confirm handlers (`:494/738`, `:515/759`, `:568/804`, `:630/864`) with 19
`useState`s. **Design.** `SyncTransport` trait + one auto-sync worker + one command set; frontend
`useSyncBackend(kind)` and `<SyncBackendCard>`; presets in `config/syncPresets.ts`. Unblocks new
transports (Google Drive, iCloud folder). **AC.** [ ] Both transports pass the same test suite. [ ] Section < 600 lines.

### CCS-610 · One `BackupStore` for live, Hermes, OpenClaw and env backups

`refactor` · P2 · M · `area:config`

Three backup systems: `adapters.rs:502-561` (live backups, keep 5), `hermes_config.rs:363-410`,
`openclaw_config.rs:~400`, plus env-manager backups. **Design.** `BackupStore` with per-app namespace,
retention, 0600, list/restore API, pinned entries. Prerequisite for CCS-715.
**AC.** [ ] All writers use it; one retention setting in the UI.

### CCS-611 · All shared-file writes through `shared_file`

`refactor` · P2 · M · `area:config`

Only `~/.claude.json` and the plugins file use `shared_file::update_*`. Codex/Grok MCP TOML writes
(`mcp/codex.rs:350,407,452`, `mcp/grokbuild.rs:162,187`), Gemini MCP (`gemini_mcp.rs:29`) and OpenCode
skip the changed-on-disk check. **AC.** [ ] Every write to a file another CLI also writes goes through `shared_file` (grep guard); concurrent-edit test per file.

### CCS-612 · Remove legacy code; proxy mapping out of `claude_desktop_config`; thin tray

`refactor` · P2 · M

Dead `LiveSnapshot::restore` (`live.rs:937-1005`); MCP functions take `&Default::default()`
`MultiAppConfig` and unused `_state` (`services/mcp.rs:96-150`); six near-identical `import_from_*`
(`:294-515`); proxy request/model mapping inside `claude_desktop_config.rs:555-915`; proxy
start/takeover/failover logic duplicated in `tray.rs:504-635`. **AC.** [ ] Dead code removed; mapping in `proxy/`; tray calls services only.

### CCS-613 · Frontend: split `SessionManagerPage`, `AboutSection`, `UsageScriptModal`

`refactor` · P2 · M · `area:ui`

- `sessions/SessionManagerPage.tsx` (1,965 lines; one component spanning `:200-1826` with 9 effects; `SessionSettingsDialog` inline at `:1827`) → `SessionList` (virtualized), `SessionDetail`, `SessionToolbar`, `useSessionSelection`, `useSessionPersistence`.
- `settings/AboutSection.tsx` (1,273) hand-rolls a TTL cache (`:195-214`) and per-tool loading (`:331-367`) → `useQuery(['toolVersion', name])`, `ToolVersionsCard`, `UpdateCard`, `installCommands.ts`.
- `UsageScriptModal.tsx` (1,519) → template editor, test runner, result preview.
  **AC.** [ ] No component file > 600 lines; behaviour covered by tests before the split.

### CCS-614 · Frontend: `ModelListEditor`, adapters for Claude Desktop & Grok Build forms

`refactor` · P2 · L · `area:ui`

Model-list editors duplicated in `OpenClawFormFields.tsx:118-176`, `HermesFormFields.tsx:217-264`,
`OpenCodeFormFields.tsx:264-462`. `ClaudeDesktopProviderForm.tsx` (1,091) and `GrokBuildProviderForm.tsx`
bypass the phase-1 `AppFormAdapter` layer. **Design.** `<ModelListEditor schema>` + `useModelList`;
`adapters/claudeDesktop.ts`, `adapters/grokbuild.ts` reusing `shared/*` sections.
**AC.** [ ] All provider forms submit through adapters; form tests per app.

### CCS-615 · Frontend: split `providerConfigUtils.ts`; global mutation error policy

`refactor` · P2 · M · `area:ui`

`utils/providerConfigUtils.ts` (1,541) mixes TOML, JSON and per-app logic → `toml/`, `json/`, per-app
modules with table tests. 27 `useMutation`s but 15 `onError`s and no `MutationCache` handler; 71
`console.error`s in components → `MutationCache({ onError })` mapping `AppError` codes (CCS-129) to toasts,
`meta.silent` opt-out. **AC.** [ ] No `console.error` in components (lint). [ ] Every mutation failure produces a user-visible message.

### CCS-616 · Generated IPC argument/result types checked in CI

`refactor` · P2 · M · `area:ui` `area:ipc`

`lib/api/commands.ts` (1,784 lines) types are hand-written; tests check names only. **Design.** Export
types from Rust (specta or `ts-rs`), generate `commands.generated.ts`, CI fails on diff.
**AC.** [ ] A Rust struct field rename fails the frontend typecheck.

---

## 5. Features

### Proxy & routing

#### CCS-701 · Spend budgets enforced by the router, with alerts

`feature` · P1 · M · `area:proxy` `area:usage`

`limitDailyUsd`/`limitMonthlyUsd` are display-only: `check_provider_limits` (`usage_stats.rs:1604`) has
one caller (`commands/usage.rs:252`); the proxy never consults it. **Design.** In-memory spend counters
updated from the usage collector (CCS-505), seeded from the DB at start; `select_providers` demotes or
skips providers at 100 % (per-provider choice: _block_ / _fail over_ / _warn only_); app-level and
global budgets; events at 80 %/100 % → notifications (CCS-727) and a progress bar in `UsageHero`.
**AC.** [ ] Router test: provider over budget is skipped when failover has another. [ ] Counters survive restart. [ ] Budget UI per provider/app/global.

#### CCS-702 · Model routing rules & aliases

`feature` · P1 · L · `area:proxy`

`model_mapper.rs:8-58` only maps fixed haiku/sonnet/opus/subagent env vars. **Design.** Ordered rule
table per app: match on request model (glob/regex), request features (has images, tools, context size),
time window → target provider set + outbound model + optional `api_format`. Evaluated in
`RequestContext::new` against the routing snapshot (CCS-512). UI: rule editor with "test a request"
preview. Examples: _opus → provider A; haiku → cheap B; images → vision-capable C_.
**AC.** [ ] Rule engine unit tests; e2e: two requests with different models hit different upstreams. [ ] Rules exportable in team bundles (CCS-723).

#### CCS-703 · Load-balancing strategies

`feature` · P2 · M · `area:proxy`

Selection is strict priority (`provider_router.rs:56-82`). **Design.** Strategy per app/rule:
`priority` (today), `weighted_round_robin`, `least_latency` (EWMA of TTFT from CCS-505),
`least_cost` (pricing snapshot), `sticky_session` (hash of `ctx.session_id`). Failover still applies
within the chosen order. **AC.** [ ] Deterministic tests per strategy; sticky keeps a session on one provider.

#### CCS-704 · Rate-limit-aware cooldowns

`feature` · P1 · M · `area:proxy`

429 is a generic retryable failure that counts toward the breaker (`forwarder/response.rs:381-386`,
`provider_router.rs:144-148`); `Retry-After` is never parsed. **Design.** Parse `retry-after`,
`anthropic-ratelimit-*-reset`, `x-ratelimit-reset-*`; put the provider in a timed `Cooldown` state
(not a breaker failure); router skips it until the reset; UI shows a countdown. Needs CCS-507.
**AC.** [ ] 429 with `retry-after: 30` → provider skipped for 30 s, breaker untouched.

#### CCS-705 · Per-provider concurrency and RPM/TPM limits

`feature` · P2 · M · `area:proxy`

No semaphore or token bucket exists in `proxy/`. **Design.** Optional per-provider `max_concurrency`,
`rpm`, `tpm` (estimated from request size, corrected from usage) enforced in `forwarder/attempt.rs`;
policy when exhausted: _queue (max wait)_ or _fail over_. **AC.** [ ] Load test respects limits; queue wait bounded.

#### CCS-706 · Configurable retry policy

`feature` · P2 · M · `area:proxy`

Each provider is tried exactly once (`forwarder/retry.rs:316`); non-retryable statuses are hard-coded
(`forwarder/response.rs:383-386`). **Design.** Per-app `RetryPolicy { same_provider_retries, backoff
(exp + jitter), retry_on: [connect_reset, 502, 503, 529, …], never_retry: [400, 401, 403] }` in
`AppProxyConfig` (`proxy/types.rs:171`); only before the first byte to the client (phase-1 rule).
**AC.** [ ] Tests for each bucket; total time bounded by `TimeoutPolicy`.

#### CCS-707 · Prometheus `/metrics` with labels

`feature` · P2 · S · `area:proxy`

`proxy/metrics.rs` has global atomics exposed over IPC only (`commands/proxy.rs:502`). **Design.**
Per-(app, provider, model) counters and histograms (latency, TTFT, tokens, cost, breaker state,
cooldowns) and an opt-in `GET /metrics` on the proxy port (loopback only, CCS-401).
**AC.** [ ] `promtool check metrics` passes; cardinality capped (top-N models + `other`).

#### CCS-708 · OpenTelemetry export

`feature` · P3 · M · `area:proxy`

Build on trace ids (`proxy/trace.rs`, CCS-308): opt-in OTLP/HTTP exporter, one span per request and per
attempt, GenAI semantic-convention attributes (`gen_ai.request.model`, `gen_ai.usage.*`,
`gen_ai.system`), failover events; prompts never exported unless explicitly enabled.
**AC.** [ ] Spans visible in a local Jaeger in an e2e test; no prompt content by default.

#### CCS-709 · `/v1/messages/count_tokens` support

`feature` · P1 · S · `area:proxy`

There is no such route (`proxy/server.rs:338-410`), so Claude Code's token-count calls 404 through the
proxy. **Design.** Passthrough for Anthropic-native providers; for transformed providers, a local
estimate (tokenizer tables per family, ±10 %), marked with a response header.
**AC.** [ ] Claude Code `/context` works through the proxy with an OpenAI-backed provider.

#### CCS-710 · Prompt-caching controls for all Anthropic-compatible providers

`feature` · P2 · S · `area:proxy`

`cache_injector` runs only for Bedrock (`forwarder/retry.rs:290`). **Design.** Per-provider toggle,
TTL (5 m / 1 h), breakpoint strategy (system, tools, last N turns); dashboard shows cache hit rate
(already computed by `derive_real_total_and_hit_rate`, `usage_stats.rs:47`).
**AC.** [ ] Golden tests for injected `cache_control`; hit-rate column in provider stats.

#### CCS-711 · Inbound API keys, per-key attribution and quotas

`feature` · P2 · M · `area:proxy`

Generalise the Claude Desktop gateway token (`handlers.rs:249-273`) to all routes: named inbound keys,
usage attributed per key (new `inbound_key_id` column in `proxy_request_logs`), per-key budgets
(CCS-701) and model allowlists. Required for non-loopback binds (CCS-401).
**AC.** [ ] LAN e2e: request without a key → 401; per-key usage visible.

#### CCS-712 · Shadow / A-B routing

`feature` · P3 · L · `area:proxy`

Mirror a sampled share of non-streaming requests to a candidate provider, record latency/cost/error and
a response-similarity score without returning it to the client; or split live traffic by percentage.
Builds on the attempt path and inspector store. **AC.** [ ] Comparison report per candidate; shadow traffic never affects the client response time.

#### CCS-713 · Data-driven model capabilities and capability-aware routing

`feature` · P2 · M · `area:proxy`

`model_capabilities.rs:68-104` is a hard-coded text-only list. **Design.** Capability table (image
input, context window, max output, tools, reasoning) filled from `model_fetch` metadata, pricing data
and a shipped JSON (updated with signed pricing updates, CCS-310); router skips providers lacking a
required capability. **AC.** [ ] Image request skips text-only providers; long-context request skips small-context ones.

#### CCS-714 · Act on upstream quota headers and subscription quotas

`feature` · P2 · M · `area:proxy` `area:usage`

Capture rate-limit headers (CCS-507) into provider status; when a coding-plan or subscription tier is
exhausted (`coding_plan.rs:1271`, `subscription.rs:1233`), demote the provider in the failover queue
until the reset time. **AC.** [ ] Exhausted plan → provider demoted; restored after reset.

### Configuration lifecycle

#### CCS-715 · Switch history timeline with diff and one-click revert

`feature` · P1 · M · `area:providers` `area:ui`

Rotating live backups exist (`adapters.rs:511`) but nothing lists or restores them. **Design.** On top
of `BackupStore` (CCS-610): every switch records (time, app, from, to, files, backup ids); a timeline
view with per-file diff (read-only `JsonEditor`/TOML view) and "revert to this point".
**AC.** [ ] Revert restores byte-identical files; timeline survives restart; retention configurable.

#### CCS-716 · Preview / dry-run before switching

`feature` · P1 · M · `area:providers`

`build_effective_settings_with_common_config` (`live.rs:659`) already computes the exact output.
**Design.** `preview_switch(app, provider)` returns per-file unified diffs; the switch dialog shows them
(optional per setting: always / on first switch / never). Makes CCS-410's user-owned keys visible.
**AC.** [ ] Preview equals what the switch writes (property test).

#### CCS-717 · Per-project providers

`feature` · P2 · M · `area:profiles`

Profiles have no path binding (`services/profile.rs:197-330`). **Design.** Two modes:
(a) _project-local_: write provider env into the project's `.claude/settings.local.json` /
`.codex/config.toml` profile so different projects use different providers concurrently;
(b) _auto-switch_: bind a profile to directories, applied when a session starts there (session index
from CCS-305 knows the cwd). **AC.** [ ] Two terminals in two projects use two providers at once.

#### CCS-718 · `cc-switch` command-line companion

`feature` · P2 · M · `area:cli`

No `[[bin]]` target exists. **Design.** `cc-switch list | use <provider> [--app] | status | proxy
start|stop | profile use <name> | export` reusing `ProviderService` against the same DB; talks to the
running app over a local socket when it is open (to keep caches coherent), falls back to direct DB.
Shell completions. **AC.** [ ] `cc-switch use X` while the GUI is open updates the GUI within 1 s.

#### CCS-719 · Managed/enterprise settings detection

`feature` · P2 · S · `area:providers`

Nothing references Claude Code `managed-settings.json` (or Codex/Gemini system configs). A managed
setting can silently override a switch. **Design.** Detect known managed paths per OS; on switch, warn
when a managed key overrides a provider key; show "managed by your organisation" badges.
**AC.** [ ] Test fixtures for each OS path.

#### CCS-720 · MCP server health checks

`feature` · P2 · M · `area:mcp`

`services/mcp.rs` has no initialize/ping probe. **Design.** On demand and periodic (opt-in): stdio
spawn with timeout or HTTP/SSE handshake, `initialize` + `tools/list`; status, tool count and last
error per server in the MCP panel; never auto-runs servers imported via deep link until approved.
**AC.** [ ] Healthy, crashing and slow fake servers produce the right status.

#### CCS-721 · Scheduled and remote backups

`feature` · P2 · S · `area:db`

`periodic_backup_if_needed` runs only at startup (`bootstrap.rs:804`). **Design.** Background schedule
(daily/weekly), optional upload to the configured sync remote (encrypted), retention, last-backup
status in settings. **AC.** [ ] Scheduler test with a fake clock.

#### CCS-722 · Session export/share and trash instead of delete

`feature` · P2 · S · `area:sessions`

`session_manager::delete_session` unlinks the file (`session_manager/mod.rs:165-225`); no export.
**Design.** Move to an app trash with 30-day retention and restore; export as Markdown/HTML/JSON with
secret redaction (reuse `proxy/redact.rs`). **AC.** [ ] Deleted session restorable; exported file contains no API keys (test with planted secrets).

#### CCS-723 · Signed team bundles (providers + MCP + prompts)

`feature` · P3 · M · `area:sync`

Reuse `SyncBundle` (`database/sync_bundle.rs`) and the deep-link review dialog: export a selection as a
signed bundle (minisign key managed in settings), import with the full review UI (CCS-407), secrets
excluded by default. **AC.** [ ] Signature verified; tampered bundle rejected.

#### CCS-724 · Per-entity sync merge with tombstones

`feature` · P3 · L · `area:sync`

Bundle import replaces whole tables (`sync_bundle.rs:226-231`). **Design.** Per-row `updated_at` +
`device_id` + tombstones; three-way merge against the last synced base; conflicts only on same-row
concurrent edits. **AC.** [ ] Edits to different providers on two devices merge without a conflict prompt.

### App experience

#### CCS-725 · Command palette (Ctrl/Cmd+K) and shortcut registry

`feature` · P1 · M · `area:ui`

`cmdk` is installed (`components/ui/command.tsx`) but used only by `ProfileSwitcher.tsx:23` and
`OmoFormFields.tsx:26`; shortcuts are scattered (`ProviderList.tsx:257`, `ProviderPresetSelector.tsx:183`,
`DailyMemoryPanel.tsx:153`). **Design.** Palette actions: switch provider/app/profile, toggle proxy,
open any view/settings tab, search MCP/skills/sessions; central shortcut registry with a `?` cheat sheet.
**AC.** [ ] Every primary action reachable from the palette; keyboard-only e2e flow.

#### CCS-726 · Global search across providers, sessions, prompts, skills

`feature` · P2 · M · `area:ui`

`flexsearch` is already a dependency and the session FTS index exists (CCS-305). **Design.** Unified
results view in the palette with typed result groups and previews. **AC.** [ ] < 100 ms for 10k sessions.

#### CCS-727 · Desktop notifications

`feature` · P1 · S · `area:ui`

No `tauri-plugin-notification`. **Design.** Configurable per event: failover switch, breaker open,
cooldown (CCS-704), budget 80/100 % (CCS-701), quota near limit (existing footers compute it), sync
conflict, update available, switch failure (CCS-524). **AC.** [ ] Settings per event; tests via a mock notifier.

#### CCS-728 · Provider health dashboard

`feature` · P2 · M · `area:ui` `area:proxy`

Health is shown per card only. **Design.** Providers × apps table: state (closed/half-open/open/cooldown
and reason), p50/p95 latency, TTFT, error rate, 24 h sparkline; bulk `EndpointSpeedTest`. Fed by the
events from CCS-527, replacing per-card polling. **AC.** [ ] One IPC subscription for the whole table.

#### CCS-729 · Tray quick-switch upgrades and global hotkey mini-switcher

`feature` · P2 · M · `area:tray`

`tray.rs:637+` builds per-app submenus with usage suffixes. **Design.** Pinned and recent providers
first; health dots; "switch all apps to profile X"; proxy toggle item; global hotkey opening a small
always-on-top switcher window (palette subset). **AC.** [ ] Hotkey configurable and conflict-checked.

#### CCS-730 · First-run onboarding wizard

`feature` · P2 · M · `area:ui`

`FirstRunNoticeDialog.tsx` is a notice; CLI install commands are buried in `AboutSection.tsx:129-160`.
**Design.** Steps: detect installed CLIs (tool-version probe) → import existing configs → pick a preset
and enter a key → optional proxy → test request with result. Skippable, resumable.
**AC.** [ ] e2e flow on Linux/Windows; no step required.

#### CCS-731 · Responsive header (priority+ overflow) and density mode

`feature` · P1 · M · `area:ui`

Phase 1 made the header scroll at 900 px (`app/AppHeader.tsx:244-246`, hidden scrollbar), which keeps
Add reachable but hides lower-priority actions with no affordance. **Design.** Priority+ pattern
(ResizeObserver moves the lowest-priority actions into a "…" menu); compact density setting for lists
and the header. **AC.** [ ] RTL tests at 900/1000/1280 px: every action reachable by keyboard.

#### CCS-732 · Theming: accent colour, high contrast, font scale, reduced motion

`feature` · P3 · S · `area:ui`

`theme-provider.tsx:10` supports light/dark/system only; 42 `motion.*` usages and no
`prefers-reduced-motion` handling. **Design.** Accent colour (reuse `ColorPicker.tsx`), high-contrast
theme, font-size scale, `<MotionConfig reducedMotion="user">` + setting. **AC.** [ ] Contrast checked with axe in CI.

#### CCS-733 · Accessibility round 2

`feature` · P2 · S · `area:ui`

Beyond CCS-127: skip-to-content, focus-visible audit, live region announcing switches/proxy state,
`axe-core` in the vitest suite for every view. **AC.** [ ] Zero serious axe violations per view.

#### CCS-734 · Localization expansion with lazy locales and a TMS pipeline

`feature` · P3 · M · `area:i18n`

`README_DE.md` exists but no `de` UI; ja/zh/zh-TW have 26–35 values identical to English
(`settings.s3Sync.accessKeyId`, `claudeConfig.configLabel`, …); 192 `defaultValue:` fallbacks hide
missing keys (`OpenCodeFormFields.tsx:823`). **Design.** Lazy locales (CCS-529); Crowdin/Weblate sync
using `check-i18n.mjs` parity; add de/ko/es; ban `defaultValue` once keys exist.
**AC.** [ ] New locale = translation files only.

#### CCS-735 · Installable signed preset / usage-script packs

`feature` · P3 · L · `area:presets`

Presets are TS files (`config/*ProviderPresets.ts`); usage scripts are sandboxed (CCS-002); remote
config URLs exist (CCS-311). **Design.** A signed pack format (presets + usage scripts + icons) installed
from URL/deep link, gallery in settings, vendor key allowlist. Lets vendors ship presets without an app
release. **AC.** [ ] Unsigned or tampered pack rejected; installed presets appear in the selector.

#### CCS-736 · Settings search

`feature` · P3 · S · `area:ui` — Search box across settings tabs, deep-linkable settings anchors. **AC.** [ ] Every setting findable by its label in all locales.

#### CCS-737 · Usage export (CSV/JSON) and cost reports

`feature` · P2 · S · `area:usage` — Export request logs and aggregates for a date range; monthly cost report per app/provider/model. **AC.** [ ] Export of 1M rows streams without UI freeze.

---

## 6. CI / release / DX

### CCS-801 · Update channels (stable/beta) end to end

`release` · P1 · M — Builds on CCS-416. Publish `latest.json` (stable) and `beta.json` to a fixed
location (GitHub Pages or a `updater` release); Rust `updater_builder().endpoints()` chooses per
channel; channel setting in About; `lib/updater.ts` honours it. **AC.** [ ] Beta client sees beta releases; stable client does not.

### CCS-802 · Windows code signing

`release` · P1 · M — `release.yml` builds MSI/portable for x64 and arm64 (`:28-29,273`) unsigned;
`tauri.conf.json:47-51` has only `wix`. Azure Trusted Signing (or EV cert) via
`bundle.windows.signCommand`. **AC.** [ ] `signtool verify /pa` passes on all Windows artifacts in CI.

### CCS-803 · Checksums, build provenance and SBOM

`release` · P1 · S — `SHA256SUMS`, `actions/attest-build-provenance`, CycloneDX SBOM (cargo + npm)
attached to each release. **AC.** [ ] `gh attestation verify` passes for every asset.

### CCS-804 · Toolchain declarations

`dx` · P1 · S — Node 20 (EOL April 2026) in `ci.yml:26`, `e2e.yml`, `release.yml:43,761`;
`CONTRIBUTING.md:23` says Node 18+/pnpm 8+; CI pins pnpm 10.12.3; Vite 7 needs Node ≥ 20.19; no
`engines`/`packageManager`. → Node 22 LTS, `"packageManager": "pnpm@10.x"`, `engines`, `.nvmrc`,
CONTRIBUTING update. **AC.** [ ] One Node version across all workflows (checked by a script).

### CCS-805 · Frontend coverage and a bundle-size budget

`ci` · P2 · S — The coverage job (`ci.yml:150-177`) runs only `cargo llvm-cov`; `@vitest/coverage-v8`
is missing (an unmet part of CCS-130). Add vitest coverage upload and `size-limit` on `dist/assets/*.js`
(initial ≤ 1.2 MB after CCS-529). **AC.** [ ] PR comment with coverage and size deltas.

### CCS-806 · Pin actions by SHA; actionlint/zizmor

`ci` · P1 · S — Actions are referenced by tag (`actions/checkout@v6`, `pnpm/action-setup@v6`,
`EmbarkStudios/cargo-deny-action@v2`, `taiki-e/install-action@v2`, `softprops/action-gh-release@v3`) —
the SHA-pinning part of CCS-130 is not met; artifact action versions drift (`upload-artifact@v4` vs
`download-artifact@v8`). **AC.** [ ] All `uses:` SHA-pinned with Dependabot; `zizmor` clean.

### CCS-807 · Faster CI

`ci` · P2 · S — `ci.yml:94-101` caches `src-tauri/target` on `Cargo.lock` only (stale, growing); the
3-OS matrix and coverage run on docs-only PRs; `dtolnay/rust-toolchain@stable` is overridden by
`rust-toolchain.toml`. → `Swatinem/rust-cache`, `paths-ignore` for docs, coverage on `main` only.
**AC.** [ ] Median PR CI time −40 %.

### CCS-808 · UI e2e on PRs and as a release gate; more flows

`ci` · P1 · M — `e2e.yml` runs nightly and on harness changes only, not on UI PRs, and is not a release
gate; `e2e/smoke.test.mjs` covers 5 flows. Run the Linux job on PRs touching `src/**`, Windows nightly,
both as `needs:` of release; add flows: edit/delete provider, MCP add, settings round-trip,
import/export, switch preview (CCS-716), palette (CCS-725). **AC.** [ ] Release blocked by a failing e2e.

### CCS-809 · Critical-flow frontend tests

`test` · P2 · M — No tests reference `AppHeader` or `EndpointSpeedTest`; one each for `SessionManager`,
`DeepLink`, `ProxyPanel`, `UsageDashboard`; no layout tests despite the 900 px regression. Add RTL tests
for header widths (CCS-731), session delete/resume, sync upload/download confirm paths, polling gating
(CCS-527). **AC.** [ ] Each listed flow has a test that fails on the bug it guards.

### CCS-810 · Docs & onboarding

`docs` · P2 · S — Stray Chinese PRD `session-manager.md` at the repo root → `docs/design/`;
`docs/guides/proxy-guide-zh.md` has no en/ja; release body Chinese-only (`release.yml:618-636`);
add `ARCHITECTURE.md` (adapters, codec, routing snapshot, query keys, IPC map). **AC.** [ ] Every guide in en/zh/ja.

### CCS-811 · Release notes / changelog automation

`release` · P3 · S — `CHANGELOG.md` (2,254 lines) is hand-edited. `git-cliff` or `release-drafter` from
conventional commits + labeler; multilingual templates `docs/release-notes/vX-{en,zh,ja}.md`.
**AC.** [ ] Release draft generated on tag.

### CCS-812 · Lint rules

`dx` · P3 · S — `no-restricted-syntax` for raw `gray-*`/`white`/`black` classes (use tokens);
`check-i18n.mjs` flags JSX text and `title/aria-label/placeholder` literals; dead commented-out JSX
removed (`CodexConfigSections.tsx:335`); "comments in English" rule for new code.
**AC.** [ ] Rules on with zero violations.

---

## 7. Dependencies

```
CCS-402,503,505,508 ─► CCS-601 (pipeline)
CCS-602 (typed enums) ─► CCS-702, 703, 704
CCS-507 (headers) ─► CCS-704, 714
CCS-512 (routing snapshot) ─► CCS-701, 702, 703, 705
CCS-505 (one collector) ─► CCS-701, 703, 707
CCS-610 (BackupStore) ─► CCS-715, 721
CCS-410 + CCS-608 (owned keys / adapter capabilities) ─► CCS-716, 717
CCS-527 (events) ─► CCS-728, 727
CCS-416 ─► CCS-801 ; CCS-529 ─► CCS-805, 734
CCS-401 ─► CCS-711, 707
```

## 8. Suggested sprint plan

| Sprint (2 wks)     | Tickets                                                               |
| ------------------ | --------------------------------------------------------------------- |
| S1 — v4.0.x hotfix | CCS-401, 402, 405, 407, 408, 409, 416, 508, 530                       |
| S2                 | CCS-403, 404, 406, 412, 413, 414, 501, 502, 503, 504                  |
| S3                 | CCS-410, 411, 415, 505, 506, 507, 509, 526, 528, 806                  |
| S4 — v4.1          | CCS-512, 513, 514, 515, 527, 529, 709, 727, 804, 803                  |
| S5                 | CCS-601, 602, 603, 517, 518, 519, 520, 524, 525, 808                  |
| S6 — v4.2          | CCS-701, 704, 715, 716, 725, 731, 801, 802                            |
| S7                 | CCS-604, 605, 606, 607, 609, 610, 611, 521, 522, 523                  |
| S8 — v4.3          | CCS-702, 703, 706, 710, 713, 714, 728, 720                            |
| S9                 | CCS-608, 612, 613, 614, 615, 616, 805, 807, 809                       |
| S10+               | CCS-705, 707, 708, 711, 712, 717–724, 726, 729, 730, 732–737, 810–812 |

## 9. Risks & open questions

1. **Locking down the proxy (CCS-401)** may break users who call it from browser-based tools or another
   machine on purpose. Ship with an explicit "allow browser origins / LAN" escape hatch that requires
   inbound keys (CCS-711).
2. **Sync format changes (CCS-403/406/521/524)** need a dual-read release; devices on old versions must
   get a clear "update to keep syncing" message rather than silent breakage.
3. **User-owned key classification (CCS-410)** must track upstream CLI config changes; misclassifying a
   provider key as user-owned would leave the old provider's value in place. Golden tests per CLI
   version and a "reset to provider" action mitigate this.
4. **Routing features (CCS-701–706)** add policy surface to a component users treat as invisible.
   Every rule decision should be explained in the request log ("routed to B because rule 3 / budget /
   cooldown").
5. **Windows signing (CCS-802)** needs an organisation identity and budget decision.
6. **Decision needed:** is the CLI companion (CCS-718) a separate binary in the release, or a mode of
   the app binary (`cc-switch --cli …`)? The latter avoids a second artifact per platform.

## 10. Implementation status

Every ticket in the index above has landed on the development branch with tests, passing the full gate
(typecheck, lint, format, i18n, docs, unit tests, startup-bundle budget, rustfmt, clippy `-D warnings`,
the full Rust test suite and the repository check scripts). The table lists only tickets whose
acceptance criteria are met differently from the text above, partly, or cannot be verified in CI.

| Ticket                    | Status                       | Notes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| ------------------------- | ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| CCS-529                   | Done                         | Cold start is measured and enforced in the UI e2e jobs (`E2E_MAX_FIRST_PAINT_MS`: 30 s on Linux, 45 s on Windows, launch to first contentful paint). The startup-JS budget (1.20 MB) is enforced by `check:bundle`; copy for lazy features lives in `src/i18n/features/`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| CCS-605                   | Done                         | Adding a quota vendor is one new file: `build.rs` scans `services/{balance,coding_plan,subscription}/` and generates the `mod` declarations and vendor list (order by a per-file `priority`); a test checks every file is registered. `cargo fmt` skips these `include!`d modules, so `cargo test` runs `rustfmt --check` on them.                                                                                                                                                                                                                                                                                                                                                                                                                                |
| CCS-607                   | Done for Rust                | Rust files over 1,500 lines that remain are test files or were outside scope (`services/provider/live.rs`, `services/sync_engine.rs`); large frontend files are covered by CCS-609.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| CCS-609                   | Done                         | The existing storage-level `SyncTransport` trait is kept; a `SyncBackend` trait above it unifies settings, status, errors, commands and the auto-sync worker. Both backends run the same parameterised Rust and frontend test suites; the sync section is 311 lines.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| CCS-616                   | Done                         | `ts-rs` (dev-dependency) generates `src/types/generated/ipc.ts`; `cargo test` / `pnpm check:ipc-types` fail when it is stale. Generation surfaced a bug, since fixed: the WebDAV auto-sync confirmation (`autoSyncConfirmed`) was missing from `AppSettings` and never persisted.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| CCS-702                   | Done                         | Routing rules and model aliases travel in the routing-policy JSON (import/export in the editor) and, opt-in per bundle, in signed team bundles; importing a bundle replaces that app's rules and aliases and keeps local budgets, strategy and limits.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| CCS-707                   | Done                         | The exposition format is checked by a unit-test validator; `promtool` was not run in CI. The model label is capped at the first 20 models seen (`other` beyond), not a rolling top-N.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| CCS-708                   | Done                         | Verified against a local OTLP collector stub rather than Jaeger.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| CCS-709                   | Done                         | Local estimates are heuristic; ±10 % is not guaranteed without a real tokenizer. The `x-cc-switch-token-count` header says whether a count is upstream or estimated.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| CCS-712                   | Done                         | The comparison report is kept in memory and resets when the app restarts.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| CCS-717                   | Done, deviation              | Auto-switch binds a provider per app rather than a profile; project-local mode writes each CLI's project config. The watcher pass that performs the switch has no automated test.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| CCS-722                   | Done                         | Trash and restore work for file-based and SQLite-backed (OpenCode, Hermes) sessions; database rows are copied into the trash entry and re-inserted on restore, which is refused if the session exists again or the CLI's schema dropped a stored column. Entries trashed before this change stay not restorable.                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| CCS-723                   | Done, deviation              | Bundles hold typed provider / MCP / prompt entities rather than `SyncBundle` rows.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| CCS-724                   | Done                         | Tombstones are pruned once older than 90 days and no merge base stored on this device still lists the row (365 days when it has no base). Devices that synced the row before delete it through their base; a device that first syncs after the pruning with an old copy of the data (no base) can bring the row back.                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| CCS-725, CCS-730          | Done                         | Covered by component tests rather than end-to-end tests.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| CCS-728, CCS-729          | Done                         | Tray menu, global hotkey and mini switcher are unit-tested only; not exercised in a running desktop app. Tray strings follow the existing tray convention (no German).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| CCS-735                   | Done                         | Trusted publishers are the release key plus keys the user chooses to trust; there is no vendor key list.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| CCS-801, CCS-802, CCS-803 | Implemented, partly verified | Dry run without secrets: `scripts/updater-manifest.mjs` over the tag sequence v4.0.0 → v4.1.0-beta.1 → v4.0.1 → v4.1.0-beta.2 → v4.1.0 → v4.0.2 kept stable on stable tags only, moved beta on every newer tag, never moved either channel backwards (the v4.0.2 hotfix left both on 4.1.0), and listed all six platforms each time; the `SHA256SUMS` step verified with `sha256sum -c` and caught a tampered asset; the release-script test suites pass. Not verified here: SBOM generation (running the pinned `syft` binary is not permitted in this environment), Sigstore attestations, Windows signing and the published channel endpoints, which need a real release run and signing secrets (and, for CCS-802, the organisation identity decision in §9). |
| CCS-812                   | Partial                      | Lint rules landed; removing the dead commented-out JSX in `CodexConfigSections.tsx` is left for a maintainer.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |

**Open decision resolved:** the CLI companion (CCS-718) is a mode of the app binary, not a separate
release artifact.
