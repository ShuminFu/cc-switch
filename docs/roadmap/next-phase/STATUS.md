# Next-phase status

Implementation record for the 100 tickets in [README.md](README.md). Code state: `83f6c07` on
`claude/friendly-fermi-uw3tzu` (base: `27ef8d7`, the commit that added this plan).

## Summary

- **100 of 100 tickets implemented**, one commit per ticket, tagged with the ticket ID.
- **Every ticket independently reviewed** against its acceptance criteria and Review notes: 79 passed as
  written, 21 passed after the reviewer fixed a defect it found (the fix is a separate commit in the same
  batch).
- **All 24 batches merged** (`git log --first-parent 27ef8d7..83f6c07`), followed by **8 post-merge
  integration audits** that found 23 candidate cross-batch defects; 20 were confirmed and fixed, 3 were
  refuted (details below).
- Code diff since the plan commit (`src/`, `src-tauri/`): 186 files, +34,080 / −7,158 lines.
- Open items that came up along the way are in [backlog.md](backlog.md#follow-ups-found-during-implementation)
  ("Follow-ups found during implementation"), next to the 57 deferred tickets: 45 items (P1 1, P2 10, P3 34),
  each re-checked against `83f6c07` and independently verified; items found from more than one area were merged.

## Gates at `83f6c07`

| Gate | Result |
|---|---|
| `pnpm typecheck` | pass |
| `pnpm format:check` | pass |
| `pnpm test:unit` | pass: 117 files, 796 tests |
| `cargo fmt --check` | pass |
| `cargo clippy --all-targets -- -D warnings` | pass (no warnings) |
| `cargo test` | pass: 2,675 tests in 15 test binaries (lib: 2,545), 0 failed, 2 ignored (the pre-existing live S3 tests, which need credentials) |

Gates were also run green on every batch branch before its merge and after every merge that needed
conflict resolution.

## How each batch was done

1. An implementer worked in its own git worktree on the batch branch, ticket by ticket in the batch order,
   one commit per ticket, and ran the full gates.
2. A separate reviewer re-read each ticket (with its Review notes) and the diff, checked the acceptance
   criteria and tests, and either passed the ticket or fixed what it found and re-ran the gates.
3. The batch was merged into the development branch with a merge commit; the gates were re-run after
   every merge with conflicts.

### Merge notes

Merge order: B04, B19, B18, B24, B17, B03, B08, B12, B20, B22, B02, B07, B11, B16, B15, B06, B10, B14,
B01, B21, B05, (Frontend A audit fixes), B23, (Frontend B audit fixes), B13, B09, then the backend audit
fixes. Each wave-2 batch (B21–B24) was merged after the batches it builds on. Conflicts were all in shared
hot spots and were resolved by keeping both sides:

- B22 — `proxy/providers/transform.rs`: two new helpers added at the same place.
- B14, B09 — `database/backup.rs`: `dump_sql` gained both `skip_tables` (B08) and `include_timestamp`
  (B14); import list merged.
- B05 — `database/tests.rs`: test functions appended by two batches.
- B23 — `app_store.rs`, `codex_config.rs`, `config.rs`, `openclaw_config.rs`: B23's test-only
  app-config-dir override was rebuilt as a thread-local on top of SHELL-07's write-once session value,
  and B23's tests were adapted to the closure-based `write_root_section` from CONFIG-11.

## Post-merge integration audits

After the merges, each area was audited for defects that only exist in the combination of batches (an
auditor looked for them, an independent verifier tried to refute each one, a fixer fixed the confirmed
ones, and a reviewer checked the fixes).

| Audit | Candidates | Confirmed | Refuted | Fix commits | Fix review |
|---|---|---|---|---|---|
| Frontend A (FEARCH, FEUX-05/12, frontend parts of SHELL/SYNC) | 3 | 3 | 0 | `486ed83` `e5c2912` `d996e87` | passed |
| Frontend B (other FEUX tickets, DEVEX) | 4 | 3 | 1 | `4f5a17c` `9c4a2c0` `641a1ec` | passed |
| Protocol translation (PROXYXFORM) | 5 | 5 | 0 | `3fa40a5` `809e408` `bc98b8b` `057ad9d` `056f54a` | passed |
| Proxy core (PROXYCORE) | 3 | 2 | 1 | `5cb54b9` `175c6b5` | passed |
| Config writers (CONFIG) | 1 | 1 | 0 | `2e4004c` | passed |
| Data and usage (DATA) | 2 | 2 | 0 | `ea2893c` `963eb16` | passed |
| App shell (SHELL) | 2 | 2 | 0 | `fcb436e` `2c3b17a` | passed after reviewer fix (`4142bb6`) |
| Sync, skills, MCP (SYNC) | 3 | 2 | 1 | `c632531` `f8bf4b1` | passed |

Confirmed and fixed:

- **Frontend A** — `ARCHIVE_TOO_LARGE` from local ZIP install and skill updates was shown as raw JSON
  instead of the new localized message; the i18n guard no longer covered the proxy-reason notification
  keys after they moved into `PROXY_REASON_MESSAGES`; a stale `CommonConfigEditor` comment.
- **Frontend B** — the newly wired request detail panel opened below the app header; FEUX-15 dirty checks
  compared raw strings, so a CRLF file stayed "dirty" after an edit was reverted (CodeMirror normalises to
  LF); if loading Hermes `MEMORY.md`/`USER.md` failed, typing enabled Save and saving overwrote the file
  with only the typed text.
- **Protocol translation** — Chat→Anthropic streams treated placeholder `error` fields (`{}`, `false`,
  empty message) as fatal; the Responses→Anthropic converter reserved content indices for reasoning items
  that never emitted a block; Gemini terminal-state tests bypassed the SSE contract checker; the
  non-stream Chat SSE fallback still synthesized repeating `tool_call_{index}` ids; the Gemini converter
  did not parse a final event without a trailing blank line, so PROXYXFORM-03's EOF policy reported
  complete streams as truncated.
- **Proxy core** — the header-case e2e test used a header name that title-casing reproduces, so it could
  not detect lost case preservation; an error body that failed before any byte arrived was reported as
  the bare text "…[truncated]".
- **Config writers** — private (`0o600`) writers hard-failed when `chmod` could not keep an existing
  file's mode (B23's routing undid a B05 review fix).
- **Data** — the SQL import sandbox allowed `CREATE TEMP TABLE`, which shadows main tables during the
  local-table restore and defeats `SYNC_PRESERVE_TABLES`; usage-script response decoding no longer matched
  `reqwest` `text()` (UTF-8 BOM kept, `Content-Type` charset ignored).
- **App shell** — a cold-start deep link was shown again after every in-app restart or update because the
  URL is still in `argv`; the provider API-key config stayed in `/tmp` when the terminal was closed while
  `claude` ran (under `dash` the `EXIT` trap does not fire on `SIGHUP`).
- **Sync** — env-conflict delete plans worked per literal path, so a symlinked rc-file pair silently undid
  a deletion; merged comments still described the copy-based skills restore that B15 removed.

Refuted:

- **Proxy core** — error bodies are decompressed with the shared 256 MiB limit. Refuted as a defect: it is
  the bound PROXYCORE-07 chose for every decompression site, and the error path exposes nothing the 2xx
  path does not.
- **Frontend B** — README Node.js version vs `package.json` `engines`. pnpm only warns, so nothing breaks;
  the docs were aligned anyway (`ae74b5b`).
- **Sync** — the same temp-table shadowing that the Data audit confirmed. The Sync verifier judged it
  harmless under the existing trust model for sync snapshots; the Data verifier showed a working payload
  that wipes preserved local tables. The fix (`ea2893c`) is a strict tightening of the import sandbox and
  reverses the DATA-02 Review note that had dropped the `CreateTemp*` denies.

## Ticket status

All tickets: implementation done; "passed after reviewer fix" means the reviewer found and fixed a defect
in the implementation before the batch was merged. Commits are the ticket's own commits (reviewer fixes
included).

| # | Ticket | Batch | Implementation | Review | Commits | Title |
|---|---|---|---|---|---|---|
| 1 | [CONFIG-01](CONFIG.md#config-01) | B06 | done | passed | `e32865c` | Stop wiping ~/.gemini/settings.json when it cannot be parsed |
| 2 | [CONFIG-02](CONFIG.md#config-02) | B05 | done | passed | `f9ee407` | Make ~/.cc-switch/settings.json writes atomic and loading lenient |
| 3 | [CONFIG-03](CONFIG.md#config-03) | B05 | done | passed | `95d22b2` | Stop save_settings from overwriting backend-owned current-provider state |
| 4 | [CONFIG-04](CONFIG.md#config-04) | B06 | done | passed after reviewer fix | `2cffc3a` | Merge snippet arrays into provider arrays instead of replacing them (fix lost provider array entries) |
| 5 | [CONFIG-05](CONFIG.md#config-05) | B06 | done | passed | `ecc9b46` | Preserve unknown OpenCode provider keys through live writes and the startup import |
| 6 | [CONFIG-06](CONFIG.md#config-06) | B06 | done | passed | `a751aff` | Make sync_current_to_live best-effort per app (one broken app must not skip the rest) |
| 7 | [CONFIG-07](CONFIG.md#config-07) | B05 | done | passed after reviewer fix | `de988f3` | Harden atomic_write (temp mode, fsync, temp cleanup, symlinks, Windows replace) |
| 8 | [CONFIG-08](CONFIG.md#config-08) | B05 | done | passed | `ed71537` | Make Codex history migrations per-file fault-tolerant and stop orphaning live session files |
| 9 | [CONFIG-09](CONFIG.md#config-09) | B06 | done | passed | `c5776a0` | Make ProviderMeta forward-compatible (don't wipe meta on unknown keys or variants) |
| 10 | [CONFIG-16](CONFIG.md#config-16) | B05 | done | passed | `18960f7` | Avoid loading every provider to validate the current provider id |
| 11 | [SHELL-01](SHELL.md#shell-01) | B11 | done | passed after reviewer fix | `e73857b` | Queue deep-link imports in the backend so links that arrive before the webview listens are delivered (cold start, lightweight mode) |
| 12 | [SHELL-02](SHELL.md#shell-02) | B11 | done | passed | `c206f8f` | Remove the duplicate macOS deep-link dispatch and stop logging raw deep-link URLs (API keys) |
| 13 | [SHELL-03](SHELL.md#shell-03) | B11 | done | passed | `c9853ce` | Re-register the Linux deep-link handler when its Exec/MimeType is stale, off the main thread |
| 14 | [SHELL-04](SHELL.md#shell-04) | B12 | done | passed after reviewer fix | `03c6e82` | Fix the Linux autostart entry for AppImage (stable $APPIMAGE path, Desktop-Entry quoting) and self-heal stale entries |
| 15 | [SHELL-05](SHELL.md#shell-05) | B13 | done | passed after reviewer fix | `72faad8` | Write provider-terminal temp files privately with unique names and delete the API-key config before exec |
| 16 | [SHELL-07](SHELL.md#shell-07) | B12 | done | passed | `bd3ed65` | Freeze the effective app config dir for the session and make the settings getter return the stored value |
| 17 | [FEARCH-01](FEARCH.md#fearch-01) | B16 | done | passed | `5a1ef0a` | Read the live settingsConfig in the Claude form hooks so JSON-editor edits are not reverted |
| 18 | [FEARCH-02](FEARCH.md#fearch-02) | B16 | done | passed | `c16dee3` | Block Codex/Gemini submit on invalid auth.json / config JSON instead of silently saving the stale config |
| 19 | [FEARCH-03](FEARCH.md#fearch-03) | B16 | done | passed | `e8ae29f` | Only poll provider health for cards that display it (proxy running and in failover queue) |
| 20 | [FEARCH-07](FEARCH.md#fearch-07) | B17 | done | passed | `52f6816` | Surface provider-list load failures instead of rendering an empty list |
| 21 | [FEARCH-09](FEARCH.md#fearch-09) | B16 | done | passed | `05361c2` | Honor the Hermes provider-key rename in EditProviderDialog |
| 22 | [FEUX-01](FEUX.md#feux-01) | B20 | done | passed | `533008f` | Add the missing usage.appFilter.grokbuild label and guard dynamic i18n key families |
| 23 | [FEUX-03](FEUX.md#feux-03) | B19 | done | passed | `3019efe` | Fix stale onChange closures and value echo in JsonEditor/MarkdownEditor (MCP form silently overwrites user-edited ID/name) |
| 24 | [FEUX-04](FEUX.md#feux-04) | B19 | done | passed | `f15118e` | Keep unsaved Hermes memory edits when switching between the Agent/User tabs |
| 25 | [FEUX-05](FEUX.md#feux-05) | B11 | done | passed | `5a6ace2`, `1c49013` | Harden the deep-link confirmation dialog: full prompt preview, existing-MCP notice, consistent secret masking, and no request replacement during review |
| 26 | [FEUX-10](FEUX.md#feux-10) | B18 | done | passed | `0e9eeca` | Open request details from the usage log table (make upstream error messages visible) |
| 27 | [FEUX-14](FEUX.md#feux-14) | B19 | done | passed | `5ff0881` | Make Escape close only the top-most FullScreenPanel, and give panels dialog semantics, focus management and a ref-counted scroll lock |
| 28 | [DATA-01](DATA.md#data-01) | B08 | done | passed | `5a0d677` | Validate and stage a backup before restoring it so restore can never wipe the live database |
| 29 | [DATA-03](DATA.md#data-03) | B09 | done | passed | `d567b31` | Let session re-sync upgrade existing session rows (Claude streaming snapshots; dead Gemini upsert) |
| 30 | [DATA-04](DATA.md#data-04) | B09 | done | passed after reviewer fix | `faaa2a6` | Stop re-importing pruned session history (resumed Gemini/OpenCode sessions; sync download overwriting session_log_sync) |
| 31 | [DATA-07](DATA.md#data-07) | B08 | done | passed | `c1d9abc` | Run usage Tauri commands on the blocking pool instead of the main thread |
| 32 | [DATA-09](DATA.md#data-09) | B10 | done | passed after reviewer fix | `518ca7c` | Bound usage-script JavaScript execution (time, memory, response size) and run it on the blocking pool |
| 33 | [DATA-10](DATA.md#data-10) | B10 | done | passed | `4492fd5` | Fix session-list tail parsing that loses last-activity/summary on multibyte or long last lines |
| 34 | [DEVEX-01](DEVEX.md#devex-01) | B12 | done | passed | `0a648cc` | Grant process:allow-exit so the DB-recovery "Quit" button works |
| 35 | [DEVEX-02](DEVEX.md#devex-02) | B20 | done | passed after reviewer fix | `2feef1e` | Add a locale-parity test and fill the 30 missing zh-TW keys |
| 36 | [DEVEX-03](DEVEX.md#devex-03) | B20 | done | passed | `40fc86c` | Fail CI on t("…") keys missing from en.json and add the 10 missing keys |
| 37 | [DEVEX-04](DEVEX.md#devex-04) | B20 | done | passed | `fd23964` | Stop building unused staticlib/cdylib artifacts (about 1.85 GB per debug build) |
| 38 | [DEVEX-12](DEVEX.md#devex-12) | B20 | done | passed | `ced903a` | Gate releases on version consistency and drop work the release never uses |
| 39 | [PROXYCORE-01](PROXYCORE.md#proxycore-01) | B01 | done | passed | `e081882` | Release circuit-breaker HalfOpen permits through an RAII guard so cancelled requests cannot wedge a provider |
| 40 | [PROXYCORE-02](PROXYCORE.md#proxycore-02) | B01 | done | passed after reviewer fix | `88f2e54` | Apply the first-byte timeout to the hyper path's header wait and bound the error/validate body reads in forward() |
| 41 | [PROXYCORE-03](PROXYCORE.md#proxycore-03) | B02 | done | passed | `72f37ff` | Stop replaying a request through the hyper-util fallback after the raw request was written |
| 42 | [PROXYCORE-05](PROXYCORE.md#proxycore-05) | B02 | done | passed | `b76bae4` | Fix the char-boundary panic and userinfo leak in mask_url's fallback |
| 43 | [PROXYCORE-15](PROXYCORE.md#proxycore-15) | B21 | done | passed | `6f3dae0` | Make the "enable logging" switch take effect at runtime, honour it for failed requests, and bound stored error text |
| 44 | [PROXYXFORM-01](PROXYXFORM.md#proxyxform-01) | B03 | done | passed | `8b1e55e` | Emit Anthropic errors and finalize or flag truncated streams in the Chat→Anthropic SSE converter |
| 45 | [PROXYXFORM-02](PROXYXFORM.md#proxyxform-02) | B03 | done | passed after reviewer fix | `227dd9d` | Parse Chat Completions chunks tolerantly and share usage/reasoning extraction between streaming and non-streaming |
| 46 | [PROXYXFORM-03](PROXYXFORM.md#proxyxform-03) | B04 | done | passed | `e43113a` | Emit Anthropic errors for Gemini stream failures and stop reporting truncation as end_turn |
| 47 | [PROXYXFORM-04](PROXYXFORM.md#proxyxform-04) | B04 | done | passed | `7238704` | Strip the rotating Claude Code billing header from Gemini systemInstruction |
| 48 | [PROXYXFORM-05](PROXYXFORM.md#proxyxform-05) | B03 | done | passed | `add6654` | Convert tool_result media, is_error, URL images and documents faithfully on the Anthropic→Chat path |
| 49 | [PROXYXFORM-09](PROXYXFORM.md#proxyxform-09) | B04 | done | passed | `e87782e` | Resolve the Codex upstream base_url with the active-provider TOML resolver instead of substring search |
| 50 | [PROXYXFORM-11](PROXYXFORM.md#proxyxform-11) | B22 | done | passed | `57995fd` | Send max_completion_tokens for GPT-5-family models on Chat Completions upstreams |
| 51 | [SYNC-04](SYNC.md#sync-04) | B15 | done | passed after reviewer fix | `e9ed137` | Harden skill archive extraction (zip-slip, size and entry caps, self-referential symlinks) |
| 52 | [SYNC-05](SYNC.md#sync-05) | B07 | done | passed after reviewer fix | `ad045b8` | Never clear a live prompt file whose content is not stored; back-fill external edits on disable |
| 53 | [SYNC-06](SYNC.md#sync-06) | B23 | done | passed after reviewer fix | `8988eb3` | Make env-var conflict delete/restore safe for shell rc files |
| 54 | [SYNC-07](SYNC.md#sync-07) | B11 | done | passed | `ad03984` | Validate deep-link MCP specs, honour enabled=false, and preview the full spec before import |
| 55 | [SYNC-08](SYNC.md#sync-08) | B14 | done | passed after reviewer fix | `bd206c5` | Add a pull-before-push guard to auto-sync uploads (conflict detection, skip unchanged) |
| 56 | [SYNC-09](SYNC.md#sync-09) | B15 | done | passed | `aed130e` | Sync restore must not wipe unmanaged skills; swap the skills dir by rename on the same filesystem |
| 57 | [SYNC-12](SYNC.md#sync-12) | B07 | done | passed | `af1f4d5` | Fix Codex MCP HTTP mapping (duplicate headers, url-only import) and stop logging field values |
| 58 | [CONFIG-10](CONFIG.md#config-10) | B23 | done | passed | `0f3b6f8` | Create credential-bearing live files and cc-switch backups with owner-only permissions |
| 59 | [CONFIG-11](CONFIG.md#config-11) | B07 | done | passed | `535824d` | Make OpenClaw/Hermes typed writes deterministic (stop spurious rewrites and backup churn) |
| 60 | [CONFIG-13](CONFIG.md#config-13) | B06 | done | passed after reviewer fix | `5c2f425` | Make Gemini .env parsing and serialization match dotenv |
| 61 | [CONFIG-14](CONFIG.md#config-14) | B07 | done | passed | `257cba3` | Make the Codex catalog template lookup non-fatal, bounded and memoized |
| 62 | [PROXYXFORM-13](PROXYXFORM.md#proxyxform-13) | B03 | done | passed | `7d38d07` | Add an Anthropic SSE protocol-contract checker to the Anthropic-output converter tests |
| 63 | [SHELL-15](SHELL.md#shell-15) | B12 | done | passed | `a0957d2` | Remove the unused token-returning Copilot IPC commands and the unused window permission, and narrow CSP connect-src |
| 64 | [FEARCH-08](FEARCH.md#fearch-08) | B17 | done | passed | `f8343ac` | Handle failures and re-entry in the provider remove/delete confirmation flow |
| 65 | [FEARCH-10](FEARCH.md#fearch-10) | B17 | done | passed | `d9462fc` | Include the Hermes config dir in settings sanitization and live re-sync detection |
| 66 | [FEARCH-17](FEARCH.md#fearch-17) | B16 | done | passed | `e7b2694` | Share one "provider needs local routing" rule between the switch warning and the card badge (and warn for gemini_native) |
| 67 | [FEUX-06](FEUX.md#feux-06) | B19 | done | passed | `16675e7` | Require explicit confirmation before binding the local proxy to a non-loopback address, and warn while one is configured |
| 68 | [FEUX-07](FEUX.md#feux-07) | B18 | done | passed | `1b3dff4` | Fix the Sessions provider filter (missing Hermes, raw-id tooltip) and stop unhandled rejections on delete |
| 69 | [FEUX-11](FEUX.md#feux-11) | B18 | done | passed | `d89cbe5` | Add error states and dark-mode-safe loading/status colours to the usage dashboard |
| 70 | [FEUX-12](FEUX.md#feux-12) | B17 | done | passed | `7253907` | Make ConfirmDialog async-aware to prevent double-submitting destructive actions |
| 71 | [DATA-02](DATA.md#data-02) | B08 | done | passed | `50a9f8d` | Sandbox imported SQL with a SQLite authorizer (deny ATTACH/VACUUM INTO, non-allowlisted PRAGMAs, triggers/views/vtables) |
| 72 | [DATA-05](DATA.md#data-05) | B09 | done | passed | `a151ea3` | Never count an unterminated trailing JSONL line as synced |
| 73 | [DATA-11](DATA.md#data-11) | B08 | done | passed after reviewer fix | `d4cc0bf` | Stop resurrecting deleted built-in model prices |
| 74 | [DATA-13](DATA.md#data-13) | B10 | done | passed | `e4b3c27` | Harden terminal-resume command construction against shell injection |
| 75 | [PROXYCORE-06](PROXYCORE.md#proxycore-06) | B02 | done | passed | `a090b57` | Enforce the request body size limit and return 400 for malformed request JSON |
| 76 | [PROXYCORE-07](PROXYCORE.md#proxycore-07) | B02 | done | passed | `fd98814` | Cap decompressed body size in content_encoding |
| 77 | [PROXYCORE-11](PROXYCORE.md#proxycore-11) | B02 | done | passed | `8bac2a4` | Shut down client connections on ProxyServer::stop and enable header-read and peek timeouts |
| 78 | [PROXYCORE-18](PROXYCORE.md#proxycore-18) | B01 | done | passed | `51b7ef8` | Make failover hot-switches a no-op when the target is already current or a newer switch happened |
| 79 | [PROXYXFORM-06](PROXYXFORM.md#proxyxform-06) | B04 | done | passed | `072714c` | Send Gemini tool-result media as inlineData and stop hard-failing non-base64 sources |
| 80 | [PROXYXFORM-08](PROXYXFORM.md#proxyxform-08) | B22 | done | passed | `e02c4ba` | Make Chat→Anthropic tool_use output protocol-valid (stop_reason, id charset, ordered indices) |
| 81 | [SYNC-03](SYNC.md#sync-03) | B15 | done | passed after reviewer fix | `c43da2b` | Validate skill directory names and repo identifiers before filesystem and URL use |
| 82 | [SYNC-10](SYNC.md#sync-10) | B14 | done | passed | `03ef2cb`, `e5179bf` | Share one sync lock between WebDAV and S3 operations |
| 83 | [SYNC-11](SYNC.md#sync-11) | B14 | done | passed | `eba893f`, `7dd0f2a` | Encode S3 object keys per SigV4, reject dot segments, and stop panicking on bad header bytes |
| 84 | [SYNC-18](SYNC.md#sync-18) | B23 | done | passed after reviewer fix | `ca6a792` | Restrict permissions on the app data dir, live DB, DB backups, SQL exports and env backups (unix) |
| 85 | [SHELL-09](SHELL.md#shell-09) | B13 | done | passed | `eba77fd` | Run tool-version probes off the async workers and fetch npm dist-tags cheaply with a short timeout |
| 86 | [SHELL-10](SHELL.md#shell-10) | B12 | done | passed | `90cb3ec` | Run background session-usage syncs, cost backfill and periodic backups on the blocking pool |
| 87 | [FEARCH-04](FEARCH.md#fearch-04) | B17 | done | passed | `4669fc9` | Stop re-rendering the whole App every 2 s while the proxy runs; delete dead duplicate proxy hooks |
| 88 | [FEUX-09](FEUX.md#feux-09) | B24 | done | passed after reviewer fix | `8fb75c4` | Add find-in-conversation (Mod+F) to the session detail pane |
| 89 | [FEUX-15](FEUX.md#feux-15) | B19 | done | passed after reviewer fix | `6e3d689` | Guard unsaved edits in full-screen editors and add Mod+S to save |
| 90 | [PROXYXFORM-15](PROXYXFORM.md#proxyxform-15) | B22 | done | passed | `482eb7c` | Stream inline <think>…</think> content as thinking blocks on the Claude Chat path |
| 91 | [SHELL-08](SHELL.md#shell-08) | B12 | done | passed | `fedb684` | Ask the user (Retry / Use default this session / Exit) when the configured data directory is missing at startup |
| 92 | [DATA-18](DATA.md#data-18) | B09 | done | passed | `d8a0c40`, `64c548b` | Extract a shared session-usage row writer for the four session parsers |
| 93 | [PROXYCORE-12](PROXYCORE.md#proxycore-12) | B01 | done | passed | `2e9e9a9` | Deduplicate success and client-error bookkeeping in forward_with_retry_inner |
| 94 | [SHELL-16](SHELL.md#shell-16) | B13 | done | passed | `3a2ce9b` | Move provider-terminal launching out of commands/misc.rs into the child module commands/misc/terminal.rs |
| 95 | [SHELL-12](SHELL.md#shell-12) | B12 | done | passed | `164ed59` | Parse tray menu event ids into a typed action (with tests) and delete the unreachable Auto path |
| 96 | [PROXYCORE-16](PROXYCORE.md#proxycore-16) | B21 | done | passed | `fe1617a` | Add an end-to-end proxy test harness with a mock upstream (core scenarios) |
| 97 | [FEUX-13](FEUX.md#feux-13) | B24 | done | passed after reviewer fix | `f612eca` | Give icon-only controls accessible names and reveal hover-only actions on keyboard focus |
| 98 | [DEVEX-08](DEVEX.md#devex-08) | B20 | done | passed | `e15e0c4` | Pin Node and pnpm in one place, move CI off EOL Node 20, and build the renderer in CI |
| 99 | [SYNC-15](SYNC.md#sync-15) | B14 | done | passed | `e338b11` | Run snapshot build/apply on the blocking pool instead of async workers |
| 100 | [FEUX-08](FEUX.md#feux-08) | B24 | done | passed | `fe61521` | Virtualize long flat session lists and defer search filtering |
