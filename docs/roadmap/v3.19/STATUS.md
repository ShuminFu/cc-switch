# v3.19 status

Implementation record for the 80 tickets in [README.md](README.md). Code state: `58aa20e` on
`claude/friendly-fermi-uw3tzu` (base: `cf642f9`, the commit that added this plan).

## Summary

- **80 of 80 tickets implemented**, one or more commits per ticket, each tagged with the ticket ID
  (109 ticket commits, including 23 reviewer fix commits, plus one FU-42 follow-up commit in C03, `88aa661`).
- **Every ticket independently reviewed** against its acceptance criteria and Review notes: 58 passed as
  written, 22 passed after the reviewer fixed a defect it found (the fix is a separate commit in the same batch).
- **All 22 batches merged** (`git log --first-parent cf642f9..58aa20e`), followed by **8 post-merge
  integration audits** that found 17 distinct candidate defects (cross-batch and in new code); 16 were confirmed and fixed, 1 was
  refuted (details below). One audit reviewer also fixed a pre-existing defect next to its audit fix, and another added a
  missing test.
- Code diff since the plan commit: `src/` and `src-tauri/` 191 files, +30,173 / −5,857 lines; with `tests/` 265 files,
  +43,340 / −5,977.
- Open items that came up along the way are in [backlog.md](backlog.md#follow-ups-found-during-implementation)
  ("Follow-ups found during implementation"), next to the 139 deferred tickets: 33 items, FU-46..FU-78
  (P2 4, P3 29). Each was re-checked against `58aa20e`, second-read for wrongly dropped notes, independently verified, and
  merged across areas where several groups found the same issue.

## Gates at `58aa20e`

| Gate | Result |
|---|---|
| `pnpm typecheck` | pass |
| `pnpm format:check` | pass |
| `pnpm test:unit` | pass: 168 files, 1,546 tests |
| `cargo fmt --check` | pass |
| `cargo clippy --locked --all-targets -- -D warnings` | pass (no warnings) |
| `cargo test --locked` | pass: 3,074 tests in 15 test binaries (lib: 2,907), 0 failed, 2 ignored (the pre-existing live S3 tests, which need credentials) |

The gates were also run on every batch branch before it merged. Checkpoint runs on the merged tree:

- **Full gates**: `68e5cef` (C01), `b892ffd` (C11, the first full run that includes the C08 and C07 conflict merges),
  `6cfb510` (C19), `5bc1620` (C22), `e9bac1d` (C21), `3268965` (C20), `cc93094` (C17), `d99f403` (C18), `80b05da` (C03,
  the last batch), `66ab144` (after six of the audit-fix merges) and `58aa20e` (final).
- **Backend only**: `a7de210` (C04), `560e335` (C12's MSRV bump; clippy and tests) and `fb4c7fa` (C10).

All of these runs were green. Two earlier frontend runs are not counted: they were taken in the main checkout around the C14
merge while the next batch was being merged into it (one hit a vitest pool-option error and ran no tests; one ran while C05's
files were changing underneath it). From then on, gates ran in a separate worktree checked out at the merge commit.

## How each batch was done

1. An implementer worked in its own git worktree on the batch branch. It took the tickets in the batch order, made at least one
   commit per ticket (six tickets have a second implementer commit), and ran the full gates.
2. A separate reviewer re-read each ticket (with its Review notes) and the diff, checked the acceptance criteria and that the
   tests can fail. It then either passed the ticket or fixed what it found in a separate commit and re-ran the gates.
3. The batch was merged into the development branch with a `--no-ff` merge commit. Merges that resolved conflicts or touched a
   shared test got targeted test runs right away (for example App and env tests after C08, and the IPC contract test after C17
   and C18). The full gates ran at the checkpoints listed above.

### Merge notes

Merge order (`git log --first-parent`):

1. C02, C15, C04, C09, C12, C13, C14, C05, C01, C08, C10, C07, C11, C16 (wave 1).
2. C06 (wave 2). It was cut once C05 had merged and went in early.
3. C19, C22, C21, C20, C17, C18 (the rest of wave 1).
4. C03 (wave 2, last).
5. The audit fixes: SYNC, USAGE, PXCORE, MCPSKILL, PXFORM, FEUI, CONFIG.

The README's ordering constraints held:
- C12 before C11. Cargo.lock auto-merged and was verified with `cargo metadata --locked --offline`.
- C09 before C10.
- C02, then C13, then C14 (ProviderForm.tsx).
- C22 before C03.

Deviations from its suggested merge order:
- **C14** was merged before C17 and C18, not after them. Its usage-stack hunks are separate, and nothing conflicted.
- **C16** was merged before C18, not after it. `UsageScriptModal.tsx` auto-merged.
- **C21** was merged after C14–C16 but before C17 and C18. The IPC contract test was re-run green on the C17 and C18 merges,
  which add their commands.
- **C06**, a wave-2 batch, was merged before the last six wave-1 batches, not at the end.

Conflicts were all in shared hot spots and were resolved by keeping both sides:

- C01: `src-tauri/tests/provider_service.rs`. Both C01 and C15 appended tests; the merge kept C01's file plus C15's tests.
- C08: `src/App.tsx` imports. C15 dropped `ProviderSwitchEvent` and C08 dropped the env imports; the merge took the union of the removals.
- C07: `src/App.tsx` hook imports (union).
- C18: `src-tauri/src/lib.rs` `generate_handler!` (C17's `export_request_logs_csv` and C18's `get_session_usage`) and
  `src/lib/query/usage.ts` imports (`keepPreviousData` and `import type { QueryClient, QueryKey }`). Both were resolved as a union.

C10 auto-merged with C09 in `streaming_gemini.rs`. C20's prompts "Import Existing" button and C16's MCP "Import JSON" button were
expected to conflict as adjacent hunks, but both auto-merged.

## Post-merge integration audits

After the merges, each area was audited for defects in the combined code, both in how the batches interact and in the new
code paths themselves:
- Two auditors per area looked for defects from different angles: cross-batch interactions and merge resolution, and correctness
  of the new code paths, including whether their tests can fail.
- An independent verifier tried to refute each finding in a throwaway worktree.
- A fixer fixed the confirmed findings, with a regression test for every fix that changes behaviour. Two were not behaviour
  changes: a corrected comment (`b5e0649`, pinned by a test of the existing behaviour) and a helper dedupe (`3b2db9f`).
- A reviewer checked each fix and, for the behaviour fixes, that the regression test fails without it.

Seven audits ran at `d99f403` (all batches except the wave-2 C03); the CONFIG audit ran at `80b05da`, after C03 merged.

| Audit | Scope | Candidates | Confirmed | Refuted | Fix commits | Fix review |
|---|---|---|---|---|---|---|
| App shell, platform and dev tooling (SHELL) | C06 SHELL parts, C12, SHELL-13, C19, FU-35/FU-09/FEAT-11 (C20), C21 | 0 | 0 | 0 | none | n/a |
| Sync, backup and restore (SYNC) | C07, C08, FU-42/DATA-08 (C22), DATA-23/DATA-21 (C01) | 1 | 1 | 0 | `c565dec` | passed |
| Usage data and dashboard (USAGE) | C04, C17, C18, FEAT-02, FU-02, FU-16 | 2 | 2 | 0 | `b5e0649` `f1623ad` | passed |
| Proxy core (PXCORE) | C11, backend parts of C15, FEAT-01 (stream-check DAO), proxy e2e tests | 1 | 1 | 0 | `015630e` | passed |
| MCP, skills, prompts, deep-link import (MCPSKILL) | C05, SYNC-28 (C06), C16, SYNC-13 (C22), FEAT-06 | 3 | 3 | 0 | `0cedac5` `1baa7ca` `0783869` | passed |
| Protocol translation (PXFORM) | C09, C10 | 2 (3 findings, two of them the same issue) | 2 | 0 | `d53a124` `b6ca0c9` | passed after reviewer test (`58ad145`) |
| Provider UI and frontend shell (FEUI) | frontend parts of C02, C08, C13, C14, C15 | 3 | 2 | 1 | `835e2ef` `06c4cf1` | passed after reviewer fix (`17a00e2`) |
| Config writers, switch locks, universal providers (CONFIG, at `80b05da`) | C01, C02, C03, C22 | 5 | 5 | 0 | `72bbea1` `1b861df` `ac89fa4` `3b2db9f` `2c0a729` | passed |

Confirmed and fixed:

- **SYNC** (FU-10 with FEUX-25):
  - The "Open Cloud Sync" action on an auto-sync error toast did nothing when Settings was already open on another tab.
    Settings now listens for a tab request id.
- **USAGE**:
  - A DATA-14 comment wrongly claimed the TypeScript and Rust ZenMux detection match. The comment is corrected and a test
    pins the deliberate difference.
  - DATA-29's session usage tooltip trigger was a span keyboard users could not focus. It is now a focusable button.
- **PXCORE** (FEAT-01):
  - "Check all" ran its checks through `buffered(4)`, so one slow provider at the head of the queue stopped new checks from
    starting. It now uses `buffer_unordered` and sorts the results back into list order.
- **MCPSKILL**:
  - SYNC-16 with SYNC-21: a skill update swapped the new content into the SSOT before classifying app entries, so unedited,
    unmarked copies made by older builds were backed up as foreign. With "Update all", those extra backups could push real
    backups past the retention limit of 20. Unmarked copies are now compared with the pre-update hash.
  - The new copy-then-swap helper dropped the OS reason from skill copy and backup error toasts.
  - The new `APP_ENTRY_BACKUP_FAILED` error showed as raw JSON in the profile-apply warning toast.
- **PXFORM**:
  - PROXYXFORM-22's stream merger could merge two parallel calls without ids from a later chunk into one, losing a call.
    Indexes touched by the current chunk are now excluded.
  - FU-06's replay of a Gemini JSON body applied the stream EOF rule, so a complete body without `finishReason` ended as
    `max_tokens`. It now ends as `end_turn`, as the Chat replay and the non-stream converter do.
  - Reviewer: a test for the same-chunk guard on the real-id upgrade path.
- **FEUI**:
  - The App integration test emitted `provider-switched` but asserted nothing about it. Since FEARCH-28/29 removed App's
    own listener and the polling, `useProviderEventBridge` is the only refresh path; App tests now cover it.
  - A tray provider click refetched the failover config and wiped unsaved edits in the open auto-failover panel. The panel
    now re-seeds per field and keeps edited fields.
  - Reviewer, pre-existing: saving the auto-failover panel wrote back stale `enabled` / `autoFailoverEnabled` flags, which
    turned off auto-failover or takeover switched on next to it. Those toggles now refresh the panel's config.
- **CONFIG**:
  - (medium) CONFIG-21 with CONFIG-15: universal "Save & Sync" rewrote the current child's live file without first saving
    external live edits (Claude plugins and permissions, Codex `[projects]` trust entries, Gemini `.env` keys). The next
    switch-away then made the loss permanent. The sync now uses the same live-edit backfill as the snippet save, under one
    switch lock per app, and merges Codex TOML with `toml_edit`.
  - FEAT-14's bulk MCP import bypassed CONFIG-12's `LiveBackupBatch`. Hermes took one backup per server, which evicted
    the pre-import snapshot.
  - The async `save_settings` (and `set_common_config_snippet`) blocked a tokio worker on the Codex switch lock. Both now run
    on the blocking pool.
  - FU-42 and its C03 follow-up left two copies of the best-effort backups-dir helper. They are now one.
  - `UniversalProviderPanel` showed stale data after a Save & Sync that saved but then failed to sync.

Refuted:

- **FEUI**: a Rust comment in `commands/profile.rs` still says App.tsx listens for `provider-switched`. This was refuted as a defect:
  App still owns the single subscription through `useProviderEventBridge`, so the comment does not mislead.

## Behaviour changes to note in the release CHANGELOG

`CHANGELOG.md` has an `[Unreleased]` section with FEAT-11's compatibility note (Gemini project profiles and older builds).
Reviewers flagged these other user-visible behaviour changes for the release notes:

- SYNC-13 (MCP projection into Claude and Gemini live files):
  - Unmanaged Gemini entries and timeout-only managed specs keep their `timeout`.
  - Unmanaged Claude entries are no longer wrapped in `cmd /c` on Windows.
  - An unmanaged entry that is not an object no longer stops the projection.
  - `mcpServers` key order is stable.
- FU-42: a SQL export to a target where `chmod` fails now succeeds, with a logged warning.
- CONFIG-23: comment banners above Hermes `config.yaml` sections are kept.
- CONFIG-17: while the proxy runs with takeover, the common-config snippet save and the Codex unified-session reapply also
  refresh the proxy-safe live labels, as the spec says.
- FU-03: when the main config is invalid JSON and common config is on, the Claude snippet editor now refuses to save instead of
  saving without applying the snippet.
- DATA-06: deterministic per-row errors in OpenCode session imports are logged instead of reported as import errors.
- DATA-14: the TypeScript MiniMax coding-plan detection rule no longer matches `api.minimax.com`. No preset uses that host, and the Rust rule
  never matched it.
- SHELL-27: Linux terminal detection skips non-executable files and directories, and an empty preference counts as none.
- Audit fixes:
  - Universal provider sync keeps live edits of the current child. A Codex child's `config` is now merged as TOML instead of
    replaced.
  - A replayed Gemini JSON body without `finishReason` ends as `end_turn`.
  - "Check all" checks no longer wait behind a slow provider.

## Ticket status

Every ticket's implementation is done. "Passed after reviewer fix" means the reviewer found and fixed a defect in the implementation
before the batch was merged. The Commits column lists the ticket's own commits, reviewer fixes included.

| # | Ticket | Batch | Implementation | Review | Commits | Title |
|---|---|---|---|---|---|---|
| 1 | [PROXYXFORM-21](PROXYXFORM.md#proxyxform-21) | C09 | done | passed | `3b550dc` | Validate Gemini shadow-turn matches before replacing assistant history, and stop recording shadow turns for generated session ids |
| 2 | [CONFIG-21](CONFIG.md#config-21) | C01 | done | passed after reviewer fix | `055506c`, `9d2fe28` | Refresh live when a universal-provider sync changes the current child, keep child-owned state, and never delete a current child |
| 3 | [CONFIG-22](CONFIG.md#config-22) | C02 | done | passed | `edf46ad` | Strip credentials and model/endpoint keys from the Gemini common config extractor |
| 4 | [DATA-21](DATA.md#data-21) | C01 | done | passed | `8f50b43` | Re-sync live configs after restoring a database backup and report partial failures |
| 5 | [SYNC-21](SYNC.md#sync-21) | C05 | done | passed after reviewer fix | `f56101e`, `ed3fbf0`, `f108278` | Never delete or overwrite a user-modified or foreign skill directory in app skill folders |
| 6 | [FEARCH-21](FEARCH.md#fearch-21) | C15 | done | passed | `0803472` | Save usage-script settings through a meta-only command instead of a full provider update that rewrites live |
| 7 | [FU-01](FEARCH.md#fu-01) | C02 | done | passed | `5f150ca` | Make the frontend common-config merge, subset check and strip treat arrays like the backend |
| 8 | [PROXYCORE-22](PROXYCORE.md#proxycore-22) | C11 | done | passed after reviewer fix | `5c4788d`, `487650d` | Fix the raw CONNECT tunnel: decode proxy credentials, handle IPv6 hosts, parse the status code, never bypass the proxy |
| 9 | [PROXYCORE-32](PROXYCORE.md#proxycore-32) | C11 | done | passed | `bca9160` | Cover the same-provider rectifier and media retry flows in forward_with_retry_inner with scripted-upstream tests |
| 10 | [FU-06](PROXYXFORM.md#fu-06) | C10 | done | passed | `42c8c00` | Convert a 200 JSON body returned for a streaming Claude request into Anthropic SSE (Chat and Gemini converters) |
| 11 | [FU-07](PROXYXFORM.md#fu-07) | C10 | done | passed | `0809ae6` | Codex Chat→Responses stream: ignore placeholder error fields, fail on finish_reason "error", parse a final unterminated event (same placeholder rule for Gemini) |
| 12 | [PROXYXFORM-12](PROXYXFORM.md#proxyxform-12) | C09 | done | passed | `a045a70` | Unify Gemini finish-reason mapping and surface tool-call failure reasons (MALFORMED_FUNCTION_CALL) |
| 13 | [PROXYXFORM-22](PROXYXFORM.md#proxyxform-22) | C10 | done | passed after reviewer fix | `235949e`, `94986a9` | Stop later no-id Gemini function calls from overwriting earlier ones in the stream merger |
| 14 | [PROXYXFORM-23](PROXYXFORM.md#proxyxform-23) | C09 | done | passed | `1f1d32b` | Route Gemini tool schemas with non-string enums, uncommon formats or boolean subschemas to parametersJsonSchema |
| 15 | [PROXYXFORM-26](PROXYXFORM.md#proxyxform-26) | C09 | done | passed | `62267fe` | Map Anthropic thinking / effort to Gemini thinkingConfig |
| 16 | [PROXYXFORM-29](PROXYXFORM.md#proxyxform-29) | C10 | done | passed | `117ad84` | Request reasoning summaries on Codex OAuth so Claude Code shows thinking |
| 17 | [CONFIG-15](CONFIG.md#config-15) | C03 | done | passed after reviewer fix | `736057b`, `4ca6792`, `355ab86` | Backfill external live edits before rewriting live when the common config snippet changes |
| 18 | [CONFIG-17](CONFIG.md#config-17) | C01 | done | passed after reviewer fix | `2911ed6`, `7200a4d` | Serialize update/sync live writes with the per-app switch lock, share the lock across AppState instances and dedupe takeover checks |
| 19 | [CONFIG-23](CONFIG.md#config-23) | C22 | done | passed after reviewer fix | `db34838`, `30b374b` | Keep comments and blank lines that precede the next Hermes top-level section when replacing a section |
| 20 | [CONFIG-33](CONFIG.md#config-33) | C03 | done | passed | `1fa718a` | Cover additive-app delete and remove-from-live paths (OpenCode, OpenClaw, Hermes, OMO) with service tests |
| 21 | [DATA-06](DATA.md#data-06) | C04 | done | passed after reviewer fix | `b0a18a0`, `e2adddf` | Write each file's session-usage rows in chunked transactions and keep the sync state on transient DB errors |
| 22 | [DATA-08](DATA.md#data-08) | C22 | done | passed | `c4bfbc7` | Restore preserved local tables in one transaction with a reused statement during sync import |
| 23 | [DATA-16](DATA.md#data-16) | C04 | done | passed | `f1cd9ea` | Add unit tests for subscription credential parsing and expiry logic |
| 24 | [DATA-17](DATA.md#data-17) | C04 | done | passed | `d0904bd` | Add schema parity and idempotency tests for the migration chain |
| 25 | [DATA-27](DATA.md#data-27) | C17 | done | passed | `a40bac4` | Cache pricing misses and reuse prepared statements in the usage-cost backfill |
| 26 | [DATA-29](DATA.md#data-29) | C18 | done | passed | `885d477` | Show per-session token usage and cost for Claude Code and Codex sessions in the session manager |
| 27 | [DATA-30](DATA.md#data-30) | C17 | done | passed | `d03534b` | Export the filtered request log to CSV (paged backend export plus an "Export CSV" button) |
| 28 | [FU-02](DATA.md#fu-02) | C12 | done | passed after reviewer fix | `99aaa3d`, `c8351a1` | Make the usage-script time limit cover regex backtracking by upgrading rquickjs to 0.11 |
| 29 | [FU-10](SYNC.md#fu-10) | C07 | done | passed after reviewer fix | `392d1e2`, `6395ed7` | Show one readable, localized toast per auto-sync failure episode instead of one per local change |
| 30 | [FU-11](SYNC.md#fu-11) | C08 | done | passed after reviewer fix | `1f58c82`, `9b9f250` | Re-check env conflicts after a failed delete, prune the selection, and localize the stale-line error |
| 31 | [FU-42](SYNC.md#fu-42) | C22 | done | passed after reviewer fix | `b28f3df`, `95319a5` | Do not fail SQL export, SQL import or sync download when the file system rejects chmod |
| 32 | [SYNC-13](SYNC.md#sync-13) | C22 | done | passed after reviewer fix | `4d026e8`, `0167f5c` | Batch Claude/Gemini MCP projection into one read-modify-write per file, preserving order and unmanaged entries |
| 33 | [SYNC-14](SYNC.md#sync-14) | C05 | done | passed after reviewer fix | `48848f0`, `1780abb` | Make skills.zip building tolerant of symlinks (logical entry names, ancestor-chain cycle detection) |
| 34 | [SYNC-16](SYNC.md#sync-16) | C05 | done | passed | `86a18dd` | Fix leaked temp dirs and partial skill install/update copies |
| 35 | [SYNC-26](SYNC.md#sync-26) | C07 | done | passed after reviewer fix | `30c8d8a`, `9a73506` | Cut auto-sync upload round trips: skip WebDAV directory checks when the manifest is reachable, and skip an unchanged skills.zip only after a remote ETag check |
| 36 | [SYNC-28](SYNC.md#sync-28) | C06 | done | passed after reviewer fix | `67cf709`, `62512a8` | Move skill archive extraction, copying and hashing off the async workers and the main thread |
| 37 | [SYNC-29](SYNC.md#sync-29) | C08 | done | passed | `67bf87a` | Offer Undo after deleting conflicting environment variables |
| 38 | [FU-09](SHELL.md#fu-09) | C20 | done | passed | `b4225fb` | Restore the taskbar button when the single-instance callback shows the main window, using one shared show_main_window helper |
| 39 | [SHELL-06](SHELL.md#shell-06) | C06 | done | passed | `a25930a` | Take only a shared lock in the Copilot/Codex device-flow poll commands so logins don't stall proxied traffic |
| 40 | [SHELL-13](SHELL.md#shell-13) | C14 | done | passed | `1b2fce6` | Clamp and leniently load the connectivity-check config (timeout 0, unbounded retries, corrupt JSON) |
| 41 | [SHELL-14](SHELL.md#shell-14) | C21 | done | passed | `cec33b3` | Keep the previous session's log, bound log and crash.log size, and stop setting RUST_BACKTRACE process-wide |
| 42 | [SHELL-29](SHELL.md#shell-29) | C06 | done | passed | `5e11869` | Keep launchOnStartup in sync with the OS when enabling or disabling autostart fails |
| 43 | [FEARCH-13](FEARCH.md#fearch-13) | C02 | done | passed | `7b74979` | Add direct unit tests for the API-key, template and Codex wire_api config helpers |
| 44 | [FEARCH-22](FEARCH.md#fearch-22) | C13 | done | passed after reviewer fix | `222be16`, `f54fe0e`, `59daa42` | Mount the Edit provider form only after the live config is resolved, and handle live-load failures |
| 45 | [FEARCH-24](FEARCH.md#fearch-24) | C13 | done | passed | `3d92450` | Suggest a provider key from the chosen preset for OpenCode, OpenClaw and Hermes |
| 46 | [FEARCH-27](FEARCH.md#fearch-27) | C13 | done | passed | `7c6dc93` | Guard unsaved edits in the Add/Edit provider panels and support Mod+S to save |
| 47 | [FEARCH-28](FEARCH.md#fearch-28) | C15 | done | passed | `f4d569d` | Refresh failover/proxy flags and the switched app's provider list on tray and backend switch events |
| 48 | [FU-03](FEARCH.md#fu-03) | C02 | done | passed | `1484dad`, `6cd910d` | Save the Claude common-config snippet once on Save and make Cancel discard |
| 49 | [FEUX-17](FEUX.md#feux-17) | C15 | done | passed | `b69d919` | Validate auto-failover settings with a tested pure validator (idle timeout 0 or 60–600 s) and delete the dead CircuitBreakerConfigPanel |
| 50 | [FEUX-21](FEUX.md#feux-21) | C18 | done | passed after reviewer fix | `6a68a88`, `399b89e` | Narrow and throttle the usage dashboard's live invalidation, and move usage-script queries out of the "usage" key namespace |
| 51 | [FEUX-25](FEUX.md#feux-25) | C08 | done | passed | `d0b5db2` | Keep unsaved WebDAV/S3 settings edits when the Cloud Sync section is collapsed or the Settings tab changes |
| 52 | [FEUX-28](FEUX.md#feux-28) | C17 | done | passed | `d271201` | Filter the request log by status class (errors, 4xx, 5xx) and keep the previous page visible while the next one loads |
| 53 | [FEUX-30](FEUX.md#feux-30) | C16 | done | passed after reviewer fix | `9cf290c`, `767f037`, `00ef985` | Guard unsaved edits and add Mod+S in the MCP server form, the usage-script editor and the pricing editor |
| 54 | [FU-04](FEUX.md#fu-04) | C16 | done | passed | `27792d5` | Unwrap a pasted {"mcpServers":{…}} wrapper in the MCP form into id + spec instead of using "mcpServers" as the server id |
| 55 | [DEVEX-05](DEVEX.md#devex-05) | C12 | done | passed | `23b401e` | Remove unused Rust crates and deduplicate the major versions our manifest causes |
| 56 | [DEVEX-06](DEVEX.md#devex-06) | C12 | done | passed | `ebe7b47` | Make the declared MSRV true and run CI on the pinned toolchain with --locked and --all-targets |
| 57 | [DEVEX-13](DEVEX.md#devex-13) | C12 | done | passed after reviewer fix | `8d45047`, `a8382a4` | Close secret-exposure gaps in the Vite config, the workflows' tokens and secrets, and the unused asset protocol |
| 58 | [DEVEX-21](DEVEX.md#devex-21) | C21 | done | passed | `55e6924` | Add an IPC contract test between invoke() calls, Rust command signatures and MSW handlers |
| 59 | [DEVEX-31](DEVEX.md#devex-31) | C12 | done | passed | `88d3249` | Pin third-party GitHub Actions to commit SHAs |
| 60 | [FEAT-01](FEAT.md#feat-01) | C14 | done | passed | `f71a171`, `17cc517` | Add a "Check all" connectivity action and show each provider's last check result on its card |
| 61 | [FEAT-02](FEAT.md#feat-02) | C14 | done | passed after reviewer fix | `ff4b365`, `a2bf3e6` | Let users set per-provider daily/monthly spend limits and show spend against them on the provider card |
| 62 | [FEAT-06](FEAT.md#feat-06) | C20 | done | passed | `92c279b` | Add the promised "Import existing" action to the Prompts panel and stop naming imported/backup prompts in Chinese only |
| 63 | [FEAT-08](FEAT.md#feat-08) | C21 | done | passed | `76b1383` | Add a "Copy diagnostics" button that copies a redacted environment report for bug reports |
| 64 | [FEAT-09](FEAT.md#feat-09) | C14 | done | passed | `8e2ddbc` | Make provider search match the endpoint URL and model ids shown or configured for each app |
| 65 | [FEAT-11](FEAT.md#feat-11) | C20 | done | passed | `a349adf` | Extend project profiles to Gemini CLI |
| 66 | [FEAT-12](FEAT.md#feat-12) | C19 | done | passed after reviewer fix | `5459a16`, `0d8d710` | Resume sessions in a terminal on Linux through the user's shell, and validate the resume command |
| 67 | [FEAT-13](FEAT.md#feat-13) | C15 | done | passed | `9ebe9da` | Tell the user when auto-failover switches provider |
| 68 | [FEAT-14](FEAT.md#feat-14) | C16 | done | passed | `d51748e`, `6e3f27c` | Import several MCP servers at once from a pasted mcpServers/servers JSON, reusing the deep-link batch import |
| 69 | [PROXYCORE-17](PROXYCORE.md#proxycore-17) | C11 | done | passed | `20e7f43` | Remove dead proxy modules and re-exports |
| 70 | [CONFIG-12](CONFIG.md#config-12) | C03 | done | passed | `4290c33` | Take at most one OpenClaw/Hermes backup per file during a bulk live sync, so the pre-sync snapshot survives |
| 71 | [DATA-14](DATA.md#data-14) | C18 | done | passed | `7ac4726` | Detect balance / coding-plan providers by URL host, not substring |
| 72 | [DATA-23](DATA.md#data-23) | C01 | done | passed | `e87198e` | Validate backup filenames with one helper that rejects drive prefixes and Windows-invalid new names |
| 73 | [FU-16](DATA.md#fu-16) | C20 | done | passed | `9c613a5` | Stop showing Simplified Chinese usage-script errors to Japanese users and to first-run users whose language is not set |
| 74 | [SYNC-33](SYNC.md#sync-33) | C07 | done | passed | `352da03` | Share the upload orchestration between WebDAV and S3 behind a remote-store trait, with fake-remote tests |
| 75 | [FU-35](SHELL.md#fu-35) | C20 | done | passed | `d4fec58` | Choose the native startup dialogs' language from settings.language or the system locale, and add zh-TW and ja texts |
| 76 | [SHELL-27](SHELL.md#shell-27) | C19 | done | passed | `529ebb9` | Share one Linux terminal candidate table and spawn loop, and resolve terminal executables in-process instead of spawning which |
| 77 | [FEARCH-15](FEARCH.md#fearch-15) | C13 | done | passed | `457e0aa` | Deduplicate provider-key field UI and validation for OpenCode/OpenClaw/Hermes |
| 78 | [FEARCH-29](FEARCH.md#fearch-29) | C15 | done | passed | `9fa4c60` | Stop polling the full provider list every 10 s while the proxy runs |
| 79 | [FEUX-22](FEUX.md#feux-22) | C19 | done | passed | `418e0a2` | Build the session search index lazily once per session list, and highlight messages with the deferred, trimmed query |
| 80 | [FEUX-33](FEUX.md#feux-33) | C08 | done | passed | `3795807` | Share one upload/download flow between WebDAV and S3 sync settings (and fix the S3 incompatible-version message) |
