# cc-switch — next development phase (v3.18 cycle)

This folder is the reviewed plan for the next development phase: **100 tickets** covering fixes, security
hardening, performance, refactors, new features, tests, i18n/a11y and tooling, plus a reviewed backlog.

**Status:** all 100 tickets are implemented, reviewed and merged, and post-merge integration audits are
done. See [STATUS.md](STATUS.md) for the per-ticket record, gate results and audit findings. The open
backlog was carried into the next phase: [../v3.19/](../v3.19/README.md).

## How this plan was produced

1. **Discovery** — nine auditors each read one area of the codebase in depth (proxy core, protocol
   translation, config writers, data/usage, sync/MCP/skills, app shell, frontend architecture, frontend
   UX/i18n/a11y, tooling/CI) and drafted 161 candidate tickets with `file:line` evidence, a proposed
   solution, acceptance criteria and a test plan.
2. **Cross-review** — for every area, two independent adversarial skeptics (who did not write the tickets)
   tried to refute each claim against the code, and a design reviewer then ruled on every ticket:
   corrected facts, tightened the design (backward compatibility, cross-platform behaviour, testability,
   scope) and wrote implementer instructions (**Review notes**). Outcome: 157 accepted (most with changes),
   4 rejected (duplicates or not worth doing).
3. **Selection** — tickets were ranked by reviewed value per effort and priority. The 100 selected include
   every P0 and nearly every P1; the remainder was chosen for breadth across fixes, perf, features,
   refactors, tests and tooling. The other 57 accepted tickets are kept in full in [backlog.md](backlog.md).
4. **Batching** — tickets are grouped into 24 implementation batches that own a coherent set of files and
   keep dependency chains inside one batch; wave 2 batches build on wave 1.

Ground rules for every ticket: verifiable in a Linux container with `cargo test`/`clippy`, `vitest` and
`tsc`; size S (≤ ~2h) or M (≤ ~1 day); persisted data stays backward compatible (additive, versioned
migrations); user-facing strings in all four locales (en, zh, zh-TW, ja).

**Mix** — types: fix 60, security 14, perf 9, feature 5, i18n 3, test 3, refactor 3, devex 2, a11y 1; priorities: P0 3, P1 44, P2 52, P3 1; effort: M 37, S 63.

Area documents (full ticket text): [PROXYCORE](PROXYCORE.md), [PROXYXFORM](PROXYXFORM.md), [CONFIG](CONFIG.md), [DATA](DATA.md), [SYNC](SYNC.md), [SHELL](SHELL.md), [FEARCH](FEARCH.md), [FEUX](FEUX.md), [DEVEX](DEVEX.md), [backlog](backlog.md).

## The 100 tickets

| # | Ticket | Area | Type | Priority | Effort | Batch | Title |
|---|---|---|---|---|---|---|---|
| 1 | [CONFIG-01](CONFIG.md#config-01) | CONFIG | fix | P0 | S | B06 | Stop wiping ~/.gemini/settings.json when it cannot be parsed |
| 2 | [CONFIG-02](CONFIG.md#config-02) | CONFIG | fix | P0 | M | B05 | Make ~/.cc-switch/settings.json writes atomic and loading lenient |
| 3 | [CONFIG-03](CONFIG.md#config-03) | CONFIG | fix | P1 | S | B05 | Stop save_settings from overwriting backend-owned current-provider state |
| 4 | [CONFIG-04](CONFIG.md#config-04) | CONFIG | fix | P1 | M | B06 | Merge snippet arrays into provider arrays instead of replacing them (fix lost provider array entries) |
| 5 | [CONFIG-05](CONFIG.md#config-05) | CONFIG | fix | P1 | S | B06 | Preserve unknown OpenCode provider keys through live writes and the startup import |
| 6 | [CONFIG-06](CONFIG.md#config-06) | CONFIG | fix | P1 | S | B06 | Make sync_current_to_live best-effort per app (one broken app must not skip the rest) |
| 7 | [CONFIG-07](CONFIG.md#config-07) | CONFIG | fix | P1 | M | B05 | Harden atomic_write (temp mode, fsync, temp cleanup, symlinks, Windows replace) |
| 8 | [CONFIG-08](CONFIG.md#config-08) | CONFIG | fix | P1 | M | B05 | Make Codex history migrations per-file fault-tolerant and stop orphaning live session files |
| 9 | [CONFIG-09](CONFIG.md#config-09) | CONFIG | fix | P1 | M | B06 | Make ProviderMeta forward-compatible (don't wipe meta on unknown keys or variants) |
| 10 | [CONFIG-16](CONFIG.md#config-16) | CONFIG | perf | P2 | S | B05 | Avoid loading every provider to validate the current provider id |
| 11 | [SHELL-01](SHELL.md#shell-01) | SHELL | fix | P1 | M | B11 | Queue deep-link imports in the backend so links that arrive before the webview listens are delivered (cold start, lightweight mode) |
| 12 | [SHELL-02](SHELL.md#shell-02) | SHELL | security | P1 | S | B11 | Remove the duplicate macOS deep-link dispatch and stop logging raw deep-link URLs (API keys) |
| 13 | [SHELL-03](SHELL.md#shell-03) | SHELL | fix | P1 | S | B11 | Re-register the Linux deep-link handler when its Exec/MimeType is stale, off the main thread |
| 14 | [SHELL-04](SHELL.md#shell-04) | SHELL | fix | P1 | S | B12 | Fix the Linux autostart entry for AppImage (stable $APPIMAGE path, Desktop-Entry quoting) and self-heal stale entries |
| 15 | [SHELL-05](SHELL.md#shell-05) | SHELL | security | P1 | M | B13 | Write provider-terminal temp files privately with unique names and delete the API-key config before exec |
| 16 | [SHELL-07](SHELL.md#shell-07) | SHELL | fix | P1 | S | B12 | Freeze the effective app config dir for the session and make the settings getter return the stored value |
| 17 | [FEARCH-01](FEARCH.md#fearch-01) | FEARCH | fix | P1 | M | B16 | Read the live settingsConfig in the Claude form hooks so JSON-editor edits are not reverted |
| 18 | [FEARCH-02](FEARCH.md#fearch-02) | FEARCH | fix | P1 | S | B16 | Block Codex/Gemini submit on invalid auth.json / config JSON instead of silently saving the stale config |
| 19 | [FEARCH-03](FEARCH.md#fearch-03) | FEARCH | perf | P2 | S | B16 | Only poll provider health for cards that display it (proxy running and in failover queue) |
| 20 | [FEARCH-07](FEARCH.md#fearch-07) | FEARCH | fix | P2 | S | B17 | Surface provider-list load failures instead of rendering an empty list |
| 21 | [FEARCH-09](FEARCH.md#fearch-09) | FEARCH | fix | P2 | S | B16 | Honor the Hermes provider-key rename in EditProviderDialog |
| 22 | [FEUX-01](FEUX.md#feux-01) | FEUX | i18n | P1 | S | B20 | Add the missing usage.appFilter.grokbuild label and guard dynamic i18n key families |
| 23 | [FEUX-03](FEUX.md#feux-03) | FEUX | fix | P1 | S | B19 | Fix stale onChange closures and value echo in JsonEditor/MarkdownEditor (MCP form silently overwrites user-edited ID/name) |
| 24 | [FEUX-04](FEUX.md#feux-04) | FEUX | fix | P1 | S | B19 | Keep unsaved Hermes memory edits when switching between the Agent/User tabs |
| 25 | [FEUX-05](FEUX.md#feux-05) | FEUX | security | P1 | M | B11 | Harden the deep-link confirmation dialog: full prompt preview, existing-MCP notice, consistent secret masking, and no request replacement during review |
| 26 | [FEUX-10](FEUX.md#feux-10) | FEUX | feature | P2 | S | B18 | Open request details from the usage log table (make upstream error messages visible) |
| 27 | [FEUX-14](FEUX.md#feux-14) | FEUX | fix | P1 | M | B19 | Make Escape close only the top-most FullScreenPanel, and give panels dialog semantics, focus management and a ref-counted scroll lock |
| 28 | [DATA-01](DATA.md#data-01) | DATA | fix | P0 | S | B08 | Validate and stage a backup before restoring it so restore can never wipe the live database |
| 29 | [DATA-03](DATA.md#data-03) | DATA | fix | P1 | M | B09 | Let session re-sync upgrade existing session rows (Claude streaming snapshots; dead Gemini upsert) |
| 30 | [DATA-04](DATA.md#data-04) | DATA | fix | P1 | M | B09 | Stop re-importing pruned session history (resumed Gemini/OpenCode sessions; sync download overwriting session_log_sync) |
| 31 | [DATA-07](DATA.md#data-07) | DATA | perf | P1 | S | B08 | Run usage Tauri commands on the blocking pool instead of the main thread |
| 32 | [DATA-09](DATA.md#data-09) | DATA | security | P1 | S | B10 | Bound usage-script JavaScript execution (time, memory, response size) and run it on the blocking pool |
| 33 | [DATA-10](DATA.md#data-10) | DATA | fix | P1 | S | B10 | Fix session-list tail parsing that loses last-activity/summary on multibyte or long last lines |
| 34 | [DEVEX-01](DEVEX.md#devex-01) | DEVEX | fix | P2 | S | B12 | Grant process:allow-exit so the DB-recovery "Quit" button works |
| 35 | [DEVEX-02](DEVEX.md#devex-02) | DEVEX | i18n | P2 | S | B20 | Add a locale-parity test and fill the 30 missing zh-TW keys |
| 36 | [DEVEX-03](DEVEX.md#devex-03) | DEVEX | i18n | P1 | S | B20 | Fail CI on t("…") keys missing from en.json and add the 10 missing keys |
| 37 | [DEVEX-04](DEVEX.md#devex-04) | DEVEX | perf | P2 | S | B20 | Stop building unused staticlib/cdylib artifacts (about 1.85 GB per debug build) |
| 38 | [DEVEX-12](DEVEX.md#devex-12) | DEVEX | devex | P2 | S | B20 | Gate releases on version consistency and drop work the release never uses |
| 39 | [PROXYCORE-01](PROXYCORE.md#proxycore-01) | PROXYCORE | fix | P1 | M | B01 | Release circuit-breaker HalfOpen permits through an RAII guard so cancelled requests cannot wedge a provider |
| 40 | [PROXYCORE-02](PROXYCORE.md#proxycore-02) | PROXYCORE | fix | P1 | M | B01 | Apply the first-byte timeout to the hyper path's header wait and bound the error/validate body reads in forward() |
| 41 | [PROXYCORE-03](PROXYCORE.md#proxycore-03) | PROXYCORE | fix | P1 | S | B02 | Stop replaying a request through the hyper-util fallback after the raw request was written |
| 42 | [PROXYCORE-05](PROXYCORE.md#proxycore-05) | PROXYCORE | fix | P1 | S | B02 | Fix the char-boundary panic and userinfo leak in mask_url's fallback |
| 43 | [PROXYCORE-15](PROXYCORE.md#proxycore-15) | PROXYCORE | fix | P1 | M | B21 | Make the "enable logging" switch take effect at runtime, honour it for failed requests, and bound stored error text |
| 44 | [PROXYXFORM-01](PROXYXFORM.md#proxyxform-01) | PROXYXFORM | fix | P1 | M | B03 | Emit Anthropic errors and finalize or flag truncated streams in the Chat→Anthropic SSE converter |
| 45 | [PROXYXFORM-02](PROXYXFORM.md#proxyxform-02) | PROXYXFORM | fix | P1 | M | B03 | Parse Chat Completions chunks tolerantly and share usage/reasoning extraction between streaming and non-streaming |
| 46 | [PROXYXFORM-03](PROXYXFORM.md#proxyxform-03) | PROXYXFORM | fix | P1 | M | B04 | Emit Anthropic errors for Gemini stream failures and stop reporting truncation as end_turn |
| 47 | [PROXYXFORM-04](PROXYXFORM.md#proxyxform-04) | PROXYXFORM | fix | P1 | S | B04 | Strip the rotating Claude Code billing header from Gemini systemInstruction |
| 48 | [PROXYXFORM-05](PROXYXFORM.md#proxyxform-05) | PROXYXFORM | fix | P1 | M | B03 | Convert tool_result media, is_error, URL images and documents faithfully on the Anthropic→Chat path |
| 49 | [PROXYXFORM-09](PROXYXFORM.md#proxyxform-09) | PROXYXFORM | fix | P1 | S | B04 | Resolve the Codex upstream base_url with the active-provider TOML resolver instead of substring search |
| 50 | [PROXYXFORM-11](PROXYXFORM.md#proxyxform-11) | PROXYXFORM | fix | P2 | S | B22 | Send max_completion_tokens for GPT-5-family models on Chat Completions upstreams |
| 51 | [SYNC-04](SYNC.md#sync-04) | SYNC | security | P1 | M | B15 | Harden skill archive extraction (zip-slip, size and entry caps, self-referential symlinks) |
| 52 | [SYNC-05](SYNC.md#sync-05) | SYNC | fix | P1 | S | B07 | Never clear a live prompt file whose content is not stored; back-fill external edits on disable |
| 53 | [SYNC-06](SYNC.md#sync-06) | SYNC | fix | P1 | M | B23 | Make env-var conflict delete/restore safe for shell rc files |
| 54 | [SYNC-07](SYNC.md#sync-07) | SYNC | security | P1 | M | B11 | Validate deep-link MCP specs, honour enabled=false, and preview the full spec before import |
| 55 | [SYNC-08](SYNC.md#sync-08) | SYNC | fix | P1 | M | B14 | Add a pull-before-push guard to auto-sync uploads (conflict detection, skip unchanged) |
| 56 | [SYNC-09](SYNC.md#sync-09) | SYNC | fix | P1 | M | B15 | Sync restore must not wipe unmanaged skills; swap the skills dir by rename on the same filesystem |
| 57 | [SYNC-12](SYNC.md#sync-12) | SYNC | fix | P1 | S | B07 | Fix Codex MCP HTTP mapping (duplicate headers, url-only import) and stop logging field values |
| 58 | [CONFIG-10](CONFIG.md#config-10) | CONFIG | security | P2 | M | B23 | Create credential-bearing live files and cc-switch backups with owner-only permissions |
| 59 | [CONFIG-11](CONFIG.md#config-11) | CONFIG | fix | P2 | S | B07 | Make OpenClaw/Hermes typed writes deterministic (stop spurious rewrites and backup churn) |
| 60 | [CONFIG-13](CONFIG.md#config-13) | CONFIG | fix | P2 | S | B06 | Make Gemini .env parsing and serialization match dotenv |
| 61 | [CONFIG-14](CONFIG.md#config-14) | CONFIG | fix | P2 | S | B07 | Make the Codex catalog template lookup non-fatal, bounded and memoized |
| 62 | [PROXYXFORM-13](PROXYXFORM.md#proxyxform-13) | PROXYXFORM | test | P2 | M | B03 | Add an Anthropic SSE protocol-contract checker to the Anthropic-output converter tests |
| 63 | [SHELL-15](SHELL.md#shell-15) | SHELL | security | P2 | S | B12 | Remove the unused token-returning Copilot IPC commands and the unused window permission, and narrow CSP connect-src |
| 64 | [FEARCH-08](FEARCH.md#fearch-08) | FEARCH | fix | P2 | S | B17 | Handle failures and re-entry in the provider remove/delete confirmation flow |
| 65 | [FEARCH-10](FEARCH.md#fearch-10) | FEARCH | fix | P2 | S | B17 | Include the Hermes config dir in settings sanitization and live re-sync detection |
| 66 | [FEARCH-17](FEARCH.md#fearch-17) | FEARCH | fix | P2 | S | B16 | Share one "provider needs local routing" rule between the switch warning and the card badge (and warn for gemini_native) |
| 67 | [FEUX-06](FEUX.md#feux-06) | FEUX | security | P2 | S | B19 | Require explicit confirmation before binding the local proxy to a non-loopback address, and warn while one is configured |
| 68 | [FEUX-07](FEUX.md#feux-07) | FEUX | fix | P2 | S | B18 | Fix the Sessions provider filter (missing Hermes, raw-id tooltip) and stop unhandled rejections on delete |
| 69 | [FEUX-11](FEUX.md#feux-11) | FEUX | fix | P2 | S | B18 | Add error states and dark-mode-safe loading/status colours to the usage dashboard |
| 70 | [FEUX-12](FEUX.md#feux-12) | FEUX | fix | P2 | S | B17 | Make ConfirmDialog async-aware to prevent double-submitting destructive actions |
| 71 | [DATA-02](DATA.md#data-02) | DATA | security | P2 | S | B08 | Sandbox imported SQL with a SQLite authorizer (deny ATTACH/VACUUM INTO, non-allowlisted PRAGMAs, triggers/views/vtables) |
| 72 | [DATA-05](DATA.md#data-05) | DATA | fix | P2 | S | B09 | Never count an unterminated trailing JSONL line as synced |
| 73 | [DATA-11](DATA.md#data-11) | DATA | fix | P2 | S | B08 | Stop resurrecting deleted built-in model prices |
| 74 | [DATA-13](DATA.md#data-13) | DATA | security | P2 | S | B10 | Harden terminal-resume command construction against shell injection |
| 75 | [PROXYCORE-06](PROXYCORE.md#proxycore-06) | PROXYCORE | fix | P2 | S | B02 | Enforce the request body size limit and return 400 for malformed request JSON |
| 76 | [PROXYCORE-07](PROXYCORE.md#proxycore-07) | PROXYCORE | security | P2 | S | B02 | Cap decompressed body size in content_encoding |
| 77 | [PROXYCORE-11](PROXYCORE.md#proxycore-11) | PROXYCORE | fix | P2 | M | B02 | Shut down client connections on ProxyServer::stop and enable header-read and peek timeouts |
| 78 | [PROXYCORE-18](PROXYCORE.md#proxycore-18) | PROXYCORE | fix | P2 | S | B01 | Make failover hot-switches a no-op when the target is already current or a newer switch happened |
| 79 | [PROXYXFORM-06](PROXYXFORM.md#proxyxform-06) | PROXYXFORM | fix | P2 | S | B04 | Send Gemini tool-result media as inlineData and stop hard-failing non-base64 sources |
| 80 | [PROXYXFORM-08](PROXYXFORM.md#proxyxform-08) | PROXYXFORM | fix | P2 | M | B22 | Make Chat→Anthropic tool_use output protocol-valid (stop_reason, id charset, ordered indices) |
| 81 | [SYNC-03](SYNC.md#sync-03) | SYNC | security | P2 | S | B15 | Validate skill directory names and repo identifiers before filesystem and URL use |
| 82 | [SYNC-10](SYNC.md#sync-10) | SYNC | fix | P2 | S | B14 | Share one sync lock between WebDAV and S3 operations |
| 83 | [SYNC-11](SYNC.md#sync-11) | SYNC | fix | P2 | S | B14 | Encode S3 object keys per SigV4, reject dot segments, and stop panicking on bad header bytes |
| 84 | [SYNC-18](SYNC.md#sync-18) | SYNC | security | P2 | S | B23 | Restrict permissions on the app data dir, live DB, DB backups, SQL exports and env backups (unix) |
| 85 | [SHELL-09](SHELL.md#shell-09) | SHELL | perf | P2 | S | B13 | Run tool-version probes off the async workers and fetch npm dist-tags cheaply with a short timeout |
| 86 | [SHELL-10](SHELL.md#shell-10) | SHELL | perf | P2 | S | B12 | Run background session-usage syncs, cost backfill and periodic backups on the blocking pool |
| 87 | [FEARCH-04](FEARCH.md#fearch-04) | FEARCH | perf | P2 | S | B17 | Stop re-rendering the whole App every 2 s while the proxy runs; delete dead duplicate proxy hooks |
| 88 | [FEUX-09](FEUX.md#feux-09) | FEUX | feature | P2 | M | B24 | Add find-in-conversation (Mod+F) to the session detail pane |
| 89 | [FEUX-15](FEUX.md#feux-15) | FEUX | feature | P2 | M | B19 | Guard unsaved edits in full-screen editors and add Mod+S to save |
| 90 | [PROXYXFORM-15](PROXYXFORM.md#proxyxform-15) | PROXYXFORM | feature | P2 | M | B22 | Stream inline <think>…</think> content as thinking blocks on the Claude Chat path |
| 91 | [SHELL-08](SHELL.md#shell-08) | SHELL | feature | P2 | S | B12 | Ask the user (Retry / Use default this session / Exit) when the configured data directory is missing at startup |
| 92 | [DATA-18](DATA.md#data-18) | DATA | refactor | P2 | M | B09 | Extract a shared session-usage row writer for the four session parsers |
| 93 | [PROXYCORE-12](PROXYCORE.md#proxycore-12) | PROXYCORE | refactor | P2 | M | B01 | Deduplicate success and client-error bookkeeping in forward_with_retry_inner |
| 94 | [SHELL-16](SHELL.md#shell-16) | SHELL | refactor | P3 | M | B13 | Move provider-terminal launching out of commands/misc.rs into the child module commands/misc/terminal.rs |
| 95 | [SHELL-12](SHELL.md#shell-12) | SHELL | test | P2 | S | B12 | Parse tray menu event ids into a typed action (with tests) and delete the unreachable Auto path |
| 96 | [PROXYCORE-16](PROXYCORE.md#proxycore-16) | PROXYCORE | test | P2 | M | B21 | Add an end-to-end proxy test harness with a mock upstream (core scenarios) |
| 97 | [FEUX-13](FEUX.md#feux-13) | FEUX | a11y | P2 | M | B24 | Give icon-only controls accessible names and reveal hover-only actions on keyboard focus |
| 98 | [DEVEX-08](DEVEX.md#devex-08) | DEVEX | devex | P2 | S | B20 | Pin Node and pnpm in one place, move CI off EOL Node 20, and build the renderer in CI |
| 99 | [SYNC-15](SYNC.md#sync-15) | SYNC | perf | P2 | S | B14 | Run snapshot build/apply on the blocking pool instead of async workers |
| 100 | [FEUX-08](FEUX.md#feux-08) | FEUX | perf | P2 | M | B24 | Virtualize long flat session lists and defer search filtering |

## Implementation batches

Tickets inside a batch land in the listed order (later tickets may depend on earlier ones). Batches in the same wave touch largely disjoint files; wave 2 starts after wave 1 has merged.

| Batch | Wave | Theme | Tickets (in order) |
|---|---|---|---|
| B01 | 1 | proxy-retry | PROXYCORE-01 → PROXYCORE-02 → PROXYCORE-12 → PROXYCORE-18 |
| B02 | 1 | proxy-server | PROXYCORE-03 → PROXYCORE-05 → PROXYCORE-06 → PROXYCORE-07 → PROXYCORE-11 |
| B03 | 1 | xform-chat | PROXYXFORM-13 → PROXYXFORM-01 → PROXYXFORM-02 → PROXYXFORM-05 |
| B04 | 1 | xform-gemini-codex | PROXYXFORM-03 → PROXYXFORM-04 → PROXYXFORM-06 → PROXYXFORM-09 |
| B05 | 1 | config-core | CONFIG-07 → CONFIG-02 → CONFIG-03 → CONFIG-16 → CONFIG-08 |
| B06 | 1 | config-live | CONFIG-01 → CONFIG-04 → CONFIG-05 → CONFIG-06 → CONFIG-13 → CONFIG-09 |
| B07 | 1 | config-misc | CONFIG-11 → CONFIG-14 → SYNC-05 → SYNC-12 |
| B08 | 1 | data-backup | DATA-01 → DATA-02 → DATA-11 → DATA-07 |
| B09 | 1 | data-sessions | DATA-03 → DATA-05 → DATA-04 → DATA-18 |
| B10 | 1 | data-misc | DATA-10 → DATA-13 → DATA-09 |
| B11 | 1 | deeplink | SHELL-02 → SHELL-01 → SYNC-07 → FEUX-05 → SHELL-03 |
| B12 | 1 | shell-startup | SHELL-07 → SHELL-08 → SHELL-04 → SHELL-10 → SHELL-12 → SHELL-15 → DEVEX-01 |
| B13 | 1 | shell-misc | SHELL-05 → SHELL-09 → SHELL-16 |
| B14 | 1 | sync-transport | SYNC-15 → SYNC-10 → SYNC-08 → SYNC-11 |
| B15 | 1 | skills | SYNC-03 → SYNC-04 → SYNC-09 |
| B16 | 1 | fe-provider-forms | FEARCH-01 → FEARCH-02 → FEARCH-09 → FEARCH-17 → FEARCH-03 |
| B17 | 1 | fe-app-shell | FEARCH-04 → FEARCH-07 → FEUX-12 → FEARCH-08 → FEARCH-10 |
| B18 | 1 | fe-usage-sessions | FEUX-11 → FEUX-10 → FEUX-07 |
| B19 | 1 | fe-editors-panels | FEUX-03 → FEUX-14 → FEUX-15 → FEUX-04 → FEUX-06 |
| B20 | 1 | devex-i18n | DEVEX-04 → DEVEX-03 → DEVEX-02 → FEUX-01 → DEVEX-08 → DEVEX-12 |
| B21 | 2 | proxy-logging-e2e | PROXYCORE-15 → PROXYCORE-16 |
| B22 | 2 | xform-chat-2 | PROXYXFORM-08 → PROXYXFORM-11 → PROXYXFORM-15 |
| B23 | 2 | permissions | CONFIG-10 → SYNC-06 → SYNC-18 |
| B24 | 2 | fe-sessions-2 | FEUX-13 → FEUX-08 → FEUX-09 |

Known shared hot spots (expect trivial merges): `src-tauri/src/lib.rs` (B11, B12, B21), `settings.rs` /
`commands/settings.rs` (B05, B12, B14), `database/backup.rs` (B08, B09, B14, B23), `sync_protocol.rs`
(B14, B15), the four locale files (most frontend batches).

## Definition of done (per ticket)

- Acceptance criteria and test plan of the ticket (as amended by its Review notes) are met.
- `pnpm typecheck`, `pnpm format:check`, `pnpm test:unit` pass; `cargo fmt --check`,
  `cargo clippy --all-targets -- -D warnings`, `cargo test` pass.
- New user-facing strings exist in all four locales.
- One Conventional Commit per ticket, tagged with the ticket ID.

Pre-work already landed: `DEVEX-00` (`c06bf59`) made the backend integration tests robust when run as root
and against a poisoned shared test mutex, so the backend suite starts green.
