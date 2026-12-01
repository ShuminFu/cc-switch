# CC Switch — Phase-3 Roadmap (post CCS-401…812)

> Baseline: branch `claude/great-fermat-29wq27` @ `b7b0efea`, after all 111 tickets of
> [`phase-2-roadmap.md`](phase-2-roadmap.md) landed (see its §10 for what was met differently or only
> partly). Paths are relative to `src-tauri/src/` (backend) or `src/` (frontend) unless stated
> otherwise. Line numbers drift — use the symbol names as the stable anchor. Nothing here repeats a
> CCS-4xx…8xx ticket; where a phase-2 ticket left a gap, the ticket below says which.

## 0. How this roadmap was built

A fresh four-track read-only audit of the code after phase 2, with extra attention to the seams
between features that were built in parallel:

| Track                          | Scope                                                                                          | Findings |
| ------------------------------ | ---------------------------------------------------------------------------------------------- | -------- |
| Proxy, routing & usage         | `proxy/**` (routing, forwarder, usage, metrics, OTel, inbound keys, shadow), quota sources     | 36       |
| Configs, sync, sessions & data | switching, history, preview, project bindings, sync & merge, bundles, packs, backups, CLI, MCP | 34       |
| Frontend, UX & a11y            | `src/**`, startup bundle, react-query usage, i18n, IPC types, tests                            | 40       |
| CI, release, DX & docs         | `.github/workflows/**`, `scripts/**`, `e2e/`, build config, docs                               | 32       |

Duplicates were merged (142 → 146 tickets after splitting two broad findings). Every ticket cites
code. The high-risk claims were re-checked by hand: the `retry-after: inf` panic
(`proxy/routing/cooldown.rs`, `Duration::from_secs_f64` on an unbounded `f64`), accounting that only
runs after a request-log write (`proxy/usage/recorder.rs`, early return when logging is off),
unapproved MCP servers projected into CLI configs (`services/mcp.rs` `sync_server_to_apps` has no
approval check), and `providers.is_current` being a synced column (`database/sync_tables.rs`
`DEVICE_LOCAL_COLUMNS` lists only `proxy_config`). Findings marked **(conf: M)** were read but not
reproduced; the first step of those tickets is a failing test that proves the bug.

### What phase 2 left behind, in one paragraph

Phase 2 added a lot of _policy_ — routing rules, budgets, limits, inbound keys, sync merge, switch
history, team bundles — and most of it works on its own. The risk now sits in the **seams**: a
hostile header can **panic the request task**; turning off request logging **silently disables every
budget**; MCP servers "awaiting approval" are **already written into the CLIs' configs**; every
provider switch **creates a sync conflict**; a team-bundle import **blanks API keys**; switch
history, previews and backups hold **plaintext keys** even in keychain mode; and several writers
(sync apply, revert, imports, the CLI's direct mode) **bypass the switch pipeline**. On the release
side, the pipeline has **never run end to end**, and three steps would fail open on the first real
tag. The frontend has **~14 KB of startup budget left** and a handful of state bugs (a shared query
key with two result shapes, stale autosave snapshots, duplicate error toasts). Feature-wise, the
obvious next steps are **CLI parity**, **undo everywhere**, **dry-run for every writer**,
**persisted routing evidence**, and **inbound keys that can be rate-limited and expired**.

---

## 1. Ticket index

ID scheme continues phase 2: `CCS-9xx` = P0 and security (incl. release blockers), `CCS-10xx` =
reliability & correctness, `CCS-11xx` = performance, `CCS-12xx` = refactors, `CCS-13xx` = features,
UX & accessibility, `CCS-14xx` = tests, CI, DX & docs. Sizes: **S** ≤ 1 day, **M** 2–5 days,
**L** 1–3 weeks.

| ID                               | Title                                                                           | Type     | Pri | Size |
| -------------------------------- | ------------------------------------------------------------------------------- | -------- | --- | ---- |
| **P0 & security**                |                                                                                 |          |     |      |
| CCS-901                          | Upstream rate-limit headers must not panic the request task                     | bug      | P0  | S    |
| CCS-902                          | Budgets, key budgets, TPM correction and latency stats work with logging off    | bug      | P0  | M    |
| CCS-903                          | MCP servers awaiting approval are not written into CLI configs                  | security | P0  | S    |
| CCS-904                          | One result shape per query key (provider list)                                  | bug      | P0  | S    |
| CCS-905                          | Switching providers must not create sync conflicts                              | bug      | P0  | M    |
| CCS-906                          | Team-bundle import keeps local keys, updates live files, is atomic              | bug      | P0  | M    |
| CCS-907                          | No plaintext keys in switch history, live backups or preview/history diffs      | security | P1  | M    |
| CCS-908                          | Project-local mode must not put API keys into git                               | security | P1  | S    |
| CCS-909                          | Keep device-local settings (gateway token, MRU, current profile) out of sync    | security | P1  | S    |
| CCS-910                          | Claude Desktop gateway on network binds                                         | security | P1  | S    |
| CCS-911                          | Key-exempt routes (`/metrics`) closed to DNS rebinding on network binds         | security | P1  | S    |
| CCS-912                          | LAN hardening: body deadline, connection caps, auth backoff, optional TLS       | security | P1  | M    |
| CCS-913                          | Bounded OTLP export queue, cached client, collector auth headers                | security | P1  | S    |
| CCS-914                          | Sync transport and KDF minimums                                                 | security | P2  | S    |
| CCS-915                          | Session trash: path containment, broader masking, size cap                      | security | P2  | S    |
| CCS-916                          | MCP health probe kills the whole process tree                                   | security | P2  | S    |
| CCS-917                          | Inbound-key model allowlist checks the effective model                          | security | P2  | S    |
| CCS-918                          | Updater signing key never handed to unpinned tooling                            | security | P1  | S    |
| CCS-919                          | Release-job secret hygiene                                                      | security | P1  | S    |
| CCS-920                          | Signing-key rotation plan and multi-key verification                            | security | P2  | M    |
| CCS-921                          | Pin every tool that runs in the release gate                                    | security | P2  | S    |
| CCS-922                          | npm advisories and licenses enforced; nightly advisory run                      | security | P1  | S    |
| CCS-923                          | One e2e run per tag; the release gate cannot be cancelled                       | release  | P0  | S    |
| CCS-924                          | Fail the release when any updater platform is missing                           | release  | P0  | S    |
| CCS-925                          | Channel manifests fail closed when the current manifest can't be read           | release  | P0  | S    |
| CCS-926                          | Release dry-run workflow                                                        | release  | P0  | M    |
| **Reliability & correctness**    |                                                                                 |          |     |      |
| CCS-1001                         | `count_tokens` must not change routing state; apply aliases                     | bug      | P1  | S    |
| CCS-1002                         | Cooldown metric reads the cooldown registry                                     | bug      | P1  | S    |
| CCS-1003                         | Deleting a provider clears all in-memory routing state                          | bug      | P1  | S    |
| CCS-1004                         | Price 1-hour prompt-cache writes correctly                                      | bug      | P1  | S    |
| CCS-1005                         | Context estimate ignores base64 image and document data                         | bug      | P1  | S    |
| CCS-1006                         | Serve the last good routing snapshot when a rebuild fails                       | bug      | P1  | S    |
| CCS-1007                         | Reserve budget at admission so concurrent requests can't overshoot              | bug      | P2  | M    |
| CCS-1008                         | `least_latency`: separate stream/non-stream, decay, exploration                 | bug      | P2  | S    |
| CCS-1009                         | Consistent model labels in metrics; decaying top-N                              | bug      | P2  | S    |
| CCS-1010                         | Shadow traffic counted in budgets and priced by the calculator                  | bug      | P2  | S    |
| CCS-1011                         | Budget-exhausted responses carry `retry-after` and one status code              | bug      | P2  | S    |
| CCS-1012                         | Per-key attribution survives the 30-day rollup                                  | bug      | P2  | M    |
| CCS-1013                         | Bounded usage-writer queue with backpressure                                    | bug      | P2  | S    |
| CCS-1014                         | A corrupt or newer `history.json` must not wipe switch history                  | bug      | P1  | S    |
| CCS-1015                         | Revert goes through the switch pipeline                                         | bug      | P1  | M    |
| CCS-1016                         | Every live-file writer is recorded in history, with its source                  | bug      | P1  | M    |
| CCS-1017                         | Serialize sync apply and post-import live writes with switches                  | bug      | P1  | M    |
| CCS-1018                         | Upload-time merges re-sync live files and the UI                                | bug      | P1  | S    |
| CCS-1019                         | Auto-sync triggers derived from the sync classification                         | bug      | P2  | S    |
| CCS-1020                         | Project bindings follow provider edits and deletes                              | bug      | P2  | S    |
| CCS-1021                         | Backups by kind with separate retention, copied off the main lock               | bug      | P1  | M    |
| CCS-1022                         | Cross-process lock between the app and `cc-switch --direct`                     | bug      | P2  | M    |
| CCS-1023                         | CLI `export` resolves relative paths against the shell                          | bug      | P2  | S    |
| CCS-1024                         | "Open terminal with provider" works for Codex and Gemini                        | bug      | P2  | S    |
| CCS-1025                         | One error toast per failed action; no unhandled rejections                      | bug      | P1  | S    |
| CCS-1026                         | Routing drafts survive other saves; policy saves don't overwrite each other     | bug      | P1  | M    |
| CCS-1027                         | Hermes config dir handled like the other apps' dirs                             | bug      | P1  | S    |
| CCS-1028                         | Settings autosave sends a patch, not a stale snapshot                           | bug      | P1  | M    |
| CCS-1029                         | GrokBuild form never discards a hand-edited `config.toml`                       | bug      | P1  | S    |
| CCS-1030                         | Every Tauri event subscription handles failure                                  | bug      | P2  | S    |
| CCS-1031                         | Switches for another app refresh that app's list and history                    | bug      | P2  | S    |
| CCS-1032                         | Mini switcher reports failures and has an error boundary                        | bug      | P2  | S    |
| CCS-1033                         | Mini switcher follows language and theme changes                                | bug      | P2  | S    |
| CCS-1034                         | Lazy-feature copy re-renders after a language switch                            | bug      | P2  | S    |
| CCS-1035                         | Switch preview always resolves                                                  | bug      | P2  | S    |
| CCS-1036                         | Health dashboard: live countdown without whole-table re-renders; retry on error | bug      | P2  | S    |
| CCS-1037                         | Targeted query invalidation instead of refetching everything                    | perf     | P2  | S    |
| CCS-1038                         | Global shortcuts don't fire behind dialogs; edits save to their own app         | bug      | P2  | S    |
| CCS-1039                         | Number and date formatting follow the app language; no raw ids                  | i18n     | P2  | S    |
| CCS-1040                         | Older-line hotfixes don't become "latest"                                       | release  | P1  | S    |
| CCS-1041                         | Tag and version consistency check before any build                              | release  | P1  | S    |
| CCS-1042                         | Release builds use the pinned toolchain                                         | release  | P1  | S    |
| CCS-1043                         | Secrets preflight and one documented location for every secret                  | release  | P1  | S    |
| CCS-1044                         | Bad-release runbook: yank, roll forward, downgrade and the database             | docs     | P1  | S    |
| CCS-1045                         | Keep the previous session's log; cap log size                                   | bug      | P1  | S    |
| CCS-1046                         | Symbolicated crash reports; bounded `crash.log`                                 | bug      | P1  | S    |
| CCS-1047                         | Diagnostics bundle with redaction                                               | feature  | P2  | M    |
| **Performance**                  |                                                                                 |          |     |      |
| CCS-1101                         | Startup: no English fallback when locales are complete                          | perf     | P1  | S    |
| CCS-1102                         | Startup: `LazyMotion` with `domAnimation`                                       | perf     | P1  | M    |
| CCS-1103                         | Startup: move lazy-view copy out of the main locale                             | perf     | P1  | L    |
| CCS-1104                         | Startup: evict leaked modules and forbid them in the initial chunk              | perf     | P2  | S    |
| CCS-1105                         | Split the Settings and provider-form chunks                                     | perf     | P2  | M    |
| CCS-1106                         | GrokBuild form: no TOML round trip per keystroke                                | perf     | P3  | S    |
| CCS-1107                         | Request path: compute features once, cache OTel config, precompute capabilities | perf     | P2  | M    |
| CCS-1108                         | Remove global locks from the request hot path                                   | perf     | P3  | M    |
| CCS-1109                         | Release jobs: only needed bundles, retry only notarization, job timeouts        | perf     | P3  | S    |
| **Refactors**                    |                                                                                 |          |     |      |
| CCS-1201                         | One post-switch hook for every entry point                                      | refactor | P1  | M    |
| CCS-1202                         | Split `services/provider/live.rs`; per-app import/remove on `AppAdapter`        | refactor | P2  | M    |
| CCS-1203                         | `sync_engine`: tests out, one `ApplyTransaction`                                | refactor | P3  | S    |
| CCS-1204                         | One trust store for bundles and packs                                           | refactor | P2  | S    |
| CCS-1205                         | Split `commands.ts` by domain and generate the command map                      | refactor | P2  | L    |
| CCS-1206                         | Typed, generated Tauri event map                                                | refactor | P2  | M    |
| CCS-1207                         | Finish IPC type generation                                                      | refactor | P2  | M    |
| CCS-1208                         | One common-config hook with format adapters                                     | refactor | P2  | M    |
| CCS-1209                         | Split `SettingsPage` and `TeamBundlesSection`                                   | refactor | P3  | M    |
| CCS-1210                         | One frontend app registry                                                       | refactor | P3  | S    |
| CCS-1211                         | Break up the oversized provider form-field components                           | refactor | P3  | M    |
| CCS-1212                         | Inbound key id as an explicit field, not a task-local                           | refactor | P2  | S    |
| CCS-1213                         | One pricing engine for routing, shadow and billing                              | refactor | P2  | M    |
| CCS-1214                         | Composite actions for duplicated workflow fragments                             | refactor | P3  | M    |
| **Features, UX & accessibility** |                                                                                 |          |     |      |
| CCS-1301                         | CLI parity: preview, history, revert, bind, sync, backup, MCP health            | feature  | P1  | M    |
| CCS-1302                         | Shell hook for per-directory providers                                          | feature  | P2  | M    |
| CCS-1303                         | Dry run for every writer                                                        | feature  | P2  | M    |
| CCS-1304                         | Grouped history entries; undo a whole operation                                 | feature  | P2  | S    |
| CCS-1305                         | Undo a switch from the toast, palette and mini switcher                         | feature  | P2  | M    |
| CCS-1306                         | Store the routing explanation with each request                                 | feature  | P2  | S    |
| CCS-1307                         | Background quota polling; balance thresholds in routing                         | feature  | P2  | M    |
| CCS-1308                         | Inbound keys: rate limits, expiry, app scoping, last used, rotation             | feature  | P2  | M    |
| CCS-1309                         | Per-key usage in stats, filters and export                                      | feature  | P2  | S    |
| CCS-1310                         | Persist the shadow comparison report                                            | feature  | P3  | S    |
| CCS-1311                         | Shadow mirroring for streaming requests                                         | feature  | P2  | M    |
| CCS-1312                         | Calibrate the `count_tokens` estimator from real usage                          | feature  | P3  | S    |
| CCS-1313                         | More Prometheus metrics (budgets, limits, shadow, keys)                         | feature  | P3  | S    |
| CCS-1314                         | Fair, prioritized limit queue                                                   | feature  | P3  | S    |
| CCS-1315                         | Hot-reload body limit; keep router state across listener changes                | feature  | P3  | M    |
| CCS-1316                         | Capabilities learned per provider and persisted                                 | feature  | P3  | S    |
| CCS-1317                         | Encrypted team bundles; pack downgrade guard; pack script updates               | feature  | P3  | M    |
| CCS-1318                         | Complete backups: keychain keys and `settings.json`                             | feature  | P2  | M    |
| CCS-1319                         | Health dashboard: sort, filter, switch to provider, CSV                         | feature  | P2  | M    |
| CCS-1320                         | Batch actions on the provider list                                              | feature  | P3  | M    |
| CCS-1321                         | Mini switcher: keyboard pinning without nested buttons                          | a11y     | P2  | S    |
| CCS-1322                         | Shared segmented control that exposes its selection                             | a11y     | P2  | S    |
| CCS-1323                         | Unique labels and real meters in the health dashboard and routing panel         | a11y     | P2  | S    |
| **Tests, CI, DX & docs**         |                                                                                 |          |     |      |
| CCS-1401                         | Fix the six flaky tests at their root cause                                     | test     | P1  | S    |
| CCS-1402                         | Test harness fails on unmocked IPC; global async timeouts                       | test     | P1  | S    |
| CCS-1403                         | Routing feature-combination e2e and header property tests                       | test     | P1  | M    |
| CCS-1404                         | Auto-switch watcher, tray and hotkey tests in a mock Tauri runtime              | test     | P1  | M    |
| CCS-1405                         | Seam tests across sync, import, switch and revert                               | test     | P1  | M    |
| CCS-1406                         | Component tests for untested phase-2 UI and large components                    | test     | P2  | M    |
| CCS-1407                         | End-to-end scenarios for phase-2 features, with axe in the real WebView         | test     | P1  | L    |
| CCS-1408                         | E2E isolation, condition waits, smoke-test the release artifacts                | test     | P2  | M    |
| CCS-1409                         | Fuzz and property tests for parsers and merge                                   | test     | P2  | M    |
| CCS-1410                         | Migration upgrade tests from shipped databases                                  | test     | P1  | S    |
| CCS-1411                         | Run ignored tests nightly; monthly mutation report                              | test     | P3  | S    |
| CCS-1412                         | Run `promtool` on `/metrics` output in CI                                       | ci       | P2  | S    |
| CCS-1413                         | Aggregate required checks; e2e follows the changes filter                       | ci       | P1  | S    |
| CCS-1414                         | Fix CI caches                                                                   | ci       | P2  | S    |
| CCS-1415                         | Run vitest once per PR                                                          | ci       | P2  | S    |
| CCS-1416                         | Backend CI: OS-independent steps once; nextest with retries and partitions      | ci       | P2  | M    |
| CCS-1417                         | Verify the declared MSRV                                                        | ci       | P2  | S    |
| CCS-1418                         | One `pnpm gate` that mirrors CI                                                 | dx       | P1  | S    |
| CCS-1419                         | Lint and format tests, scripts and e2e                                          | dx       | P2  | S    |
| CCS-1420                         | Tested check scripts; ratchets that go both ways                                | dx       | P2  | S    |
| CCS-1421                         | Faster Rust builds                                                              | dx       | P2  | M    |
| CCS-1422                         | Remove the dead JSX (CCS-812) and ban commented-out code                        | dx       | P3  | S    |
| CCS-1423                         | CONTRIBUTING matches the repository                                             | docs     | P1  | S    |
| CCS-1424                         | README toolchain versions checked                                               | docs     | P2  | S    |
| CCS-1425                         | User manual for phase-2 features                                                | docs     | P1  | L    |
| CCS-1426                         | CHANGELOG, SECURITY and install-verification docs                               | docs     | P2  | S    |
| CCS-1427                         | Provenance attested in the build jobs; channel manifests covered                | release  | P2  | M    |

**Totals:** 146 tickets — 26 P0/security, 47 reliability, 9 performance, 14 refactors, 23 features
and UX, 27 tests/CI/DX/docs. By priority: 10 P0, 50 P1, 68 P2, 18 P3.

---

## 2. P0 & security

### CCS-901 · Upstream rate-limit headers must not panic the request task

`bug` · **P0** · S · `area:proxy`

**Problem.** `proxy/routing/cooldown.rs` `parse_retry_after` parses the header as `f64` and calls
`Duration::from_secs_f64(secs)` when it is non-negative; `"inf"` and `"1e400"` parse as infinity and
panic. `rate_limit_cooldown` does the same for `retry-after-ms` (`inf` survives `.max(0.0)`), and
`parse_go_duration` overflows on `"99999999999999999999h"`. The clamp to `MAX_COOLDOWN` only happens
later in `CooldownRegistry::set`. `exhausted_window` runs on every **successful** response
(`provider_router.rs` via `forwarder/attempt.rs`), so any upstream or man-in-the-middle can crash
request tasks.

**Design.** One `secs_to_duration(f64) -> Option<Duration>` that rejects non-finite values and clamps
to `MAX_COOLDOWN` before converting (or `Duration::try_from_secs_f64` plus clamp); use it for every
header in `cooldown.rs`. Saturating arithmetic in the Go-duration parser.

**AC.** [ ] A property test over random header strings never panics. [ ] `retry-after: inf` →
`MAX_COOLDOWN`; `retry-after: 1e400` → `MAX_COOLDOWN` or ignored.

### CCS-902 · Budgets, key budgets, TPM correction and latency stats work with logging off

`bug` · **P0** · M · `area:proxy` `area:usage`

**Problem.** `proxy/usage/recorder.rs` `spawn_record` and `record` return before `write()` when
`enable_logging` is false. Every accounting hook lives in the writer's `on_written` callback
(`usage/writer.rs`): `SpendCounters::add` (`provider_router.rs` `on_usage_written`),
`inbound_keys::add_spend`, `LimitRegistry::correct`, `LatencyTracker::record` and the Prometheus cost
counter. With logging off, budgets never trip (CCS-701), key budgets never trip (CCS-711), TPM charges
stay at the raw estimate (CCS-705), `least_latency` has no samples (CCS-703) and the cost metric
stays at 0 — with no hint in the UI.

**Design.** Split "account" from "persist": price the record in memory (calculator + pricing cache),
run the accounting hooks unconditionally, and only persist the row when logging is on. If that is not
possible for some hook, refuse to turn logging off while budgets or limits exist and say why.

**AC.** With `enable_logging = false`: [ ] a provider over its daily budget is skipped; [ ] an
inbound key over budget is refused; [ ] `LimitUsage.estimate_ratio` moves off 1.0; [ ]
`ccswitch_cost_usd_total` > 0.

### CCS-903 · MCP servers awaiting approval are not written into CLI configs

`security` · **P0** · S · `area:mcp` `area:deeplink`

**Problem.** Deep-link and team-bundle imports tag MCP servers `UNAPPROVED_TAG`
(`deeplink/mcp.rs`, `services/team_bundle.rs`), but the tag only stops health probes
(`services/mcp_health.rs`). `McpService::upsert_server` (`services/mcp.rs`) calls
`sync_server_to_apps` straight away, which projects the server into every enabled app with no
approval check — so Claude Code, Codex and the other CLIs **run the imported command on their next
start**, before anyone approves it. This defeats the review that CCS-407/CCS-720 were meant to
provide.

**Design.** `sync_server_to_app` skips servers carrying the unapproved tag; `approve_mcp_server`
(`commands/mcp_health.rs`) removes the tag and projects. The MCP list shows "pending approval" with
Approve / Remove. Existing unapproved servers already projected are removed from live configs on
first start after the upgrade.

**AC.** [ ] After a deep-link import, `~/.claude.json` and Codex `config.toml` have no entry for the
server; after approval they do. [ ] Upgrade test: a previously projected unapproved server is
removed from live configs.

### CCS-904 · One result shape per query key (provider list)

`bug` · **P0** · S · `area:ui`

**Problem.** `queryKeys.providers.list(app)` caches two different shapes. `useProvidersQuery`
(`lib/query/queries.ts`) stores `{ providers, currentProviderId }`; `TeamBundlesSection.tsx`,
`ProjectBindingsSection.tsx` and `PackGallerySection.tsx` store the raw `Record<string, Provider>`
from `providersApi.getAll(app)` under the same key. Opening Settings → Team bundles for the active app
overwrites the main list's cache: `data.providers` and `currentProviderId` become `undefined` until
the next refetch. The reverse breaks the bundle checklist. `useDesktopNotifications` also reads the
wrapped shape.

**Design.** `queryOptions()` factories in `lib/query` bind each key to its query function
(`providersListOptions(app)`); the three sections use `useProvidersQuery(app).data?.providers`. An
ESLint `no-restricted-syntax` rule allows `queryKey: queryKeys.*` only inside `lib/query/**`.

**AC.** [ ] Test: App with Team bundles open for the same app still renders the provider list, and
the bundle checklist lists provider names. [ ] The lint rule fails on an inline `queryKey` elsewhere.

### CCS-905 · Switching providers must not create sync conflicts

`bug` · **P0** · M · `area:sync`

**Problem.** `set_current_provider` (`database/dao/providers.rs`) runs
`UPDATE providers SET is_current = 0 WHERE app_type = ?`, which fires the sync-metadata trigger for
**every** provider of the app (`database/sync_merge.rs`; the trigger has no "value changed" guard).
`is_current` is part of the merge row hash, and `providers.is_current` is not in
`DEVICE_LOCAL_COLUMNS` (`database/sync_tables.rs` lists only `proxy_config`). Two devices that each
switched between syncs therefore produce a same-row conflict; the strict merge fails and auto-sync
pauses with a conflict state. `quick_switch_recent` in the synced `settings` table conflicts the same
way on every tray switch.

**Design.** Make `providers.is_current` (and `in_failover_queue`, if it is per device) device-local
columns and exclude device-local columns from `row_hash`. Guard the triggers with
`WHEN OLD.<cols> IS NOT NEW.<cols>`. Device-local settings keys follow CCS-909.

**AC.** [ ] Two devices switch different providers and both auto-sync with no conflict. [ ] An
`UPDATE` that changes nothing leaves `sync_row_meta.updated_at` unchanged.

### CCS-906 · Team-bundle import keeps local keys, updates live files, is atomic

`bug` · **P0** · M · `area:bundles`

**Problem.** `team_bundle::apply` (`services/team_bundle.rs`) calls `db.save_provider` with the
bundle's id. A bundle exported without secrets (`strip_provider_secrets`) replaces an existing
provider of the same id and **blanks its API key**. If that provider is current, live files are not
rewritten, and the next switch's backfill reverts the bundle's settings from the stale live file.
Routing, providers, MCP servers and prompts are saved one by one with `?`, so a failure leaves a
partial import; no database backup is taken first.

**Design.** Merge semantics: keep the local secret when the incoming one is empty and the bundle says
`secrets_included = false`. One transaction plus `backup_database_file()` first. Call
`sync_current_provider_for_app` for affected current providers and record the import in history
(CCS-1016, source `Import`).

**AC.** [ ] Importing a stripped bundle over an existing provider keeps its key. [ ] Importing over
the current provider updates `settings.json`. [ ] An injected failure leaves the database unchanged.

### CCS-907 · No plaintext keys in switch history, live backups or preview/history diffs

`security` · **P1** · M · `area:providers` `area:ui`

**Problem.** `FilesState::capture` (`services/switch_history.rs`) stores whole live files — keys
included — as blobs; `BackupStore::live` (`services/backup_store.rs`) does the same. With keychain
storage on (`database/provider_keys.rs`), these 0600 copies defeat it. `get_switch_history_diff`
(`commands/switch_history.rs`) and `preview_file` (`services/provider/preview.rs`) send full before
and after text to the webview, and `SwitchPreviewDialog.tsx` / `SwitchHistoryTimeline.tsx` render it
verbatim — keys end up on screen and in screenshots.

**Design.** Encrypt history and live-backup blobs with a key held in the OS keychain (XChaCha20, as
`sync_crypto` does). In diff and preview DTOs, replace values at `provider_keys::secret_fields` and
known TOML/env secret paths with `sk-…abcd`; raw bytes stay available only to restore. A "Reveal
secrets" toggle refetches with `reveal: true` after a confirmation.

**AC.** [ ] Grepping `~/.cc-switch/switch-history` for a planted key finds nothing. [ ] Diff and
preview output contain no planted key by default. [ ] Revert stays byte-identical.

### CCS-908 · Project-local mode must not put API keys into git

`security` · **P1** · S · `area:providers`

**Problem.** Project-local bindings (CCS-717, `services/project_providers.rs`) write
`ANTHROPIC_AUTH_TOKEN` into `<project>/.claude/settings.local.json`, `experimental_bearer_token` into
`<project>/.codex/config.toml` and the key into `<project>/.gemini/.env`, with no check that those
files are ignored by git.

**Design.** Detect a git work tree; run `git check-ignore`. If a target is not ignored, add it to
`.git/info/exclude` with the user's consent, or refuse. For Codex, prefer an `env_key` reference over
an inline token where the CLI supports it.

**AC.** [ ] Binding in a git repository leaves `git status` clean. [ ] Binding into a non-ignored path
without consent fails with an explanation.

### CCS-909 · Keep device-local settings out of sync

`security` · **P1** · S · `area:sync`

**Problem.** The whole `settings` table is synced (`database/sync_tables.rs`). It holds
`claude_desktop_gateway_token` — the local proxy credential (`claude_desktop_config.rs`) — which then
travels in clear when sync is unencrypted and, on import, replaces the other device's token and
breaks its Claude Desktop authentication. It also holds `quick_switch_recent`, `quick_switch_pinned`
and `current_profile_id_*` (`database/dao/profiles.rs`), which are per device.

**Design.** A `DEVICE_LOCAL_SETTING_KEYS` list handled like device-local columns (filtered on export,
restored on import), plus a classification test like the table-exhaustiveness test.

**AC.** [ ] After a sync import, the gateway token, MRU list and current profile keep their local
values. [ ] A new settings key without a classification fails the test.

### CCS-910 · Claude Desktop gateway on network binds

`security` · **P1** · S · `area:proxy`

**Problem.** `/claude-desktop/*` is exempt from inbound keys (`proxy/ingress.rs`).
`validate_claude_desktop_gateway_auth` (`proxy/handlers.rs`) compares with `token != expected` (not
constant time; `cli/ipc.rs` already has `constant_time_eq`) and reads the database on every request.
On a `0.0.0.0` bind the gateway is reachable from the LAN with no attribution, budget or allowlist.

**Design.** Constant-time compare; cache the token, invalidated on rotation. On non-loopback binds,
accept the gateway token only from loopback peers or additionally require an inbound key. Add
"Rotate gateway token".

**AC.** [ ] A LAN peer with a valid gateway token but no key gets 401 on a network bind. [ ] Unit test
for the constant-time compare and the cached token.

### CCS-911 · Key-exempt routes closed to DNS rebinding on network binds

`security` · **P1** · S · `area:proxy`

**Problem.** With `allow_remote_hosts`, `ingress::check` skips the Host check
(`proxy/ingress.rs`). `/metrics` is key-exempt and only checks `peer_is_loopback`
(`proxy/handlers.rs`). A web page using DNS rebinding (a same-origin `GET` sends no `Origin`) reaches
it from a loopback peer and can read provider names, spend and models.

**Design.** Exempt routes additionally require `host_is_local`, or an inbound key; optional bearer
token for `/metrics`.

**AC.** [ ] With policy for `0.0.0.0`, a loopback peer and `Host: evil.example`, `/metrics` returns 403.

### CCS-912 · LAN hardening: body deadline, connection caps, auth backoff, optional TLS

`security` · **P1** · M · `area:proxy`

**Problem.** The server has a header-read timeout only (`proxy/server.rs`); `read_limited_body`
(`proxy/ingress.rs`) has no body-read deadline; the accept loop has no cap on connections or
in-flight requests; failed key attempts are not throttled and each logs a WARN (log flooding);
`Disabled` and `Unknown` keys get different messages, revealing whether a key exists; keys travel in
plain HTTP on the LAN.

**Design.** Body-read deadline (60 s default). Global and per-peer connection caps (semaphore in the
accept loop). Per-peer failed-auth backoff with a rate-limited log line. Identical 401 text for
unknown and disabled keys. Optional TLS for network binds: self-signed certificate generated on first
use, fingerprint shown in the UI and the inbound-keys panel.

**AC.** [ ] A slow-body client is cut off at the deadline. [ ] The connection beyond the cap is
refused or queued. [ ] 100 bad keys from one peer produce at most N log lines. [ ] With TLS on, a
client pinned to the shown fingerprint connects.

### CCS-913 · Bounded OTLP export queue, cached client, collector auth headers

`security` · **P1** · S · `area:proxy` `area:observability`

**Problem.** `proxy/otel.rs` uses an `unbounded_channel`; the export loop sends batches one at a time
with a 5 s timeout. With a slow or dead collector, spans accumulate without limit (memory DoS).
`export_client(url)` builds a new `reqwest::Client` per send. There is no way to send authentication
headers, so hosted collectors cannot be used.

**Design.** Bounded channel with `try_send`, dropping with a counter (exported as a metric). Cache the
client per URL. `proxy_otel_headers` stored as a secret (masked in the UI). gzip; one retry.

**AC.** [ ] With a collector that never answers, RSS stays flat over 100k requests and dropped spans
are counted. [ ] Export works against a stub that requires an `Authorization` header.

### CCS-914 · Sync transport and KDF minimums

`security` · **P2** · S · `area:sync` (conf: M)

**Problem.** `services/webdav.rs` accepts `http://`. Without a passphrase the bundle travels in clear,
and without keychain storage the provider keys inside are plaintext. `derive_key`
(`services/sync_crypto.rs`) caps KDF costs but enforces no minimum, while the parameters come from
the remote manifest — a tampered manifest can lower them.

**Design.** Refuse `http` to non-loopback hosts unless the user explicitly overrides. Default new
remotes to end-to-end encryption. Enforce minimum `m_cost`/`t_cost`.

**AC.** [ ] Saving a WebDAV config with `http` and a public host fails without the override. [ ] A
manifest with `m_cost = 8` is rejected.

### CCS-915 · Session trash: path containment, broader masking, size cap

`security` · **P2** · S · `area:sessions`

**Problem.** `restore_in` (`session_manager/trash.rs`) checks the target with a lexical
`starts_with`; a tampered `entry.json` with `<root>/../../x` passes, and with an empty `roots` list
(unknown provider) there is no check. A multi-item restore that fails half-way leaves files partly
moved. `mask_secrets` (`session_manager/mask.rs`) handles only `sk-` and `Bearer` (it misses
`AIza…`, `ghp_`/`github_pat_`, `xai-`, `AKIA…`, bare JWTs and the actual keys of configured
providers). The trash is bounded by age only.

**Design.** Reject `..` components and refuse an empty `roots`; canonicalize. Restore into a staging
location, then rename. Mask by a regex set plus exact matches of known provider keys. Add
`sessionTrashMaxMb`.

**AC.** [ ] Tests for `..` and an empty root. [ ] A masking corpus test. [ ] Size-based pruning test.

### CCS-916 · MCP health probe kills the whole process tree

`security` · **P2** · S · `area:mcp`

**Problem.** `probe_stdio` (`services/mcp_health.rs`) spawns `cmd /C …` or the command directly, and
`child.kill()` kills only the direct child; the `node` processes started by `npx`/`uvx` survive every
periodic check. On Windows there is no `CREATE_NO_WINDOW` (used elsewhere, `tool_lifecycle/mod.rs`),
so each probe can flash a console.

**Design.** Unix: `process_group(0)` and `killpg`. Windows: a Job Object with `KILL_ON_JOB_CLOSE`
plus `CREATE_NO_WINDOW`.

**AC.** [ ] A test that spawns a grandchild sleeper finds no surviving process after the deadline.

### CCS-917 · Inbound-key model allowlist checks the effective model

`security` · **P2** · S · `area:proxy`

**Problem.** `identity.allows_model(&ctx.request_model)` (`proxy/handlers.rs`) runs before alias and
rule rewrites, so a key limited to `cheap-*` reaches an expensive model through an alias or a rule's
model override. Shadow mirrors also reach providers the key may not be meant to use.

**Design.** Check the allowlist against both the request model and the effective outbound model;
optional per-key provider allowlist (with CCS-1308).

**AC.** [ ] With alias `cheap-x → expensive-1`, a key allowed only `cheap-*` gets 403.

### CCS-918 · Updater signing key never handed to unpinned tooling

`security` · **P1** · S · `area:release`

**Problem.** `release.yml` (`publish-pricing`) runs
`TAURI_PRIVATE_KEY=… npx --yes @tauri-apps/cli@2 signer sign --password "$KEY_PASSWORD"`: whatever
2.x CLI is newest at release time receives the private key, and the password is on the command line.
The same key signs updates, `pricing.json` and (CCS-735) preset packs.

**Design.** Install with `pnpm install --frozen-lockfile` and run the lockfile-pinned
`pnpm tauri signer sign`, with the password in `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Or sign
`pricing.json` in the release job, which already holds the key.

**AC.** [ ] No `npx --yes` in workflows. [ ] The signer version comes from `pnpm-lock.yaml`. [ ]
zizmor and actionlint stay clean.

### CCS-919 · Release-job secret hygiene

`security` · **P1** · S · `area:release`

**Problem.** In `release.yml`, secrets are interpolated directly into `run:` scripts; the first 10
characters of the private key are printed on a format error; the derived `KEY_B64` and the password
are written to `GITHUB_ENV` without `::add-mask::`, so every later step — third-party actions
included — can read them.

**Design.** Pass secrets through `env:` only; mask derived values; drop the prefix echo; set the key
only in the build steps' `env:`.

**AC.** [ ] No `${{ secrets.` inside `run:` bodies. [ ] zizmor passes without an ignore for this.

### CCS-920 · Signing-key rotation plan and multi-key verification

`security` · **P2** · M · `area:release`

**Problem.** One minisign public key is embedded in `tauri.conf.json` and read by
`services/pricing_update.rs`; it is also the trusted pack publisher (CCS-735). The Tauri updater
accepts one key. A leaked key cannot be rotated without stranding installed clients.

**Design.** Runbook: ship release N with the new public key while N is still signed with the old key,
then switch the signer. Pricing and pack verification accept a list (`[current, next]`) and honour a
revocation marker.

**AC.** [ ] A unit test verifies a pricing signature under either key and rejects a revoked one. [ ]
`RELEASING.md` has a "Key rotation" section.

### CCS-921 · Pin every tool that runs in the release gate

`security` · **P2** · S · `area:ci`

**Problem.** `e2e.yml` runs `cargo install --git …/msedgedriver-tool` with no `--rev` and installs
`tauri-driver` without a version; `release.yml` runs an unpinned `brew install create-dmg`; the
Windows signing client is pinned by version but not by hash (`scripts/windows-sign.ps1`). All of this
runs inside the release or its e2e gate.

**Design.** `cargo install --locked --version X tauri-driver`; `--git … --rev <sha> --locked`;
create-dmg from a pinned tarball with a SHA-256 check; SHA-256 check of the signing package.

**AC.** [ ] No `cargo install --git` without `--rev` and no unversioned `brew install` in workflows.

### CCS-922 · npm advisories and licenses enforced; nightly advisory run

`security` · **P1** · S · `area:ci`

**Problem.** `pnpm audit --prod` is advisory only (`continue-on-error`, `ci.yml`). There is no npm
license check; `cargo-deny` covers Rust only (`deny.toml`). Advisories run only on PRs and main
pushes, so a new advisory breaks unrelated PRs while a quiet main never alerts. The ignored RustSec
advisory in `deny.toml` has no review date.

**Design.** `pnpm audit --prod --audit-level high` with an allowlist that carries expiry dates; a
license check against the `deny.toml` allow set; a scheduled nightly advisory job that opens an issue
on failure; review-by dates on every ignore.

**AC.** [ ] Adding a GPL npm dependency fails CI. [ ] The nightly job runs on a schedule.

### CCS-923 · One e2e run per tag; the release gate cannot be cancelled

`release` · **P0** · S · `area:ci` (conf: M)

**Problem.** `e2e.yml`'s `push:` trigger has `paths:` but no `branches`/`tags` filter, and GitHub does
not apply path filters to tag pushes, so every `v*` tag also starts a standalone e2e run.
`release.yml` calls the same workflow; both share `group: e2e-${{ github.ref }}` with
`cancel-in-progress: true`. Whichever starts second cancels the other; if the release's copy is
cancelled, `release` (`needs: [ci, e2e]`) fails.

**Design.** Add `branches: ['**']` to the e2e push trigger, or make the concurrency group include the
caller (`github.workflow_ref`), or disable `cancel-in-progress` for tag refs.

**AC.** [ ] Pushing a test tag to a fork starts exactly one e2e run, and it is never cancelled.

### CCS-924 · Fail the release when any updater platform is missing

`release` · **P0** · S · `area:release`

**Problem.** When an updater artifact is missing, the release job only warns (macOS `.sig`, Windows
x64 MSI/`.sig`, Linux AppImage). `scripts/updater-manifest.mjs` fails only when **zero** platforms
are found, so a channel can move while one platform is absent, and clients on it get "platform not
found" errors.

**Design.** `--expect darwin-aarch64,darwin-x86_64,windows-x86_64,windows-aarch64,linux-x86_64,linux-aarch64`
on `updater-manifest.mjs`, failing on any gap; turn the warnings into errors.

**AC.** [ ] A unit test with five of six signatures exits non-zero. [ ] No warning-only fallback for
updater artifacts remains in `release.yml`.

### CCS-925 · Channel manifests fail closed when the current manifest can't be read

`release` · **P0** · S · `area:release`

**Problem.** `release.yml` downloads the current `latest.json`/`beta.json` with
`2>/dev/null || echo "not published yet"`. Any transient `gh` failure leaves `current/` empty;
`channelUpdates` then treats the channel as unpublished, so a hotfix (v4.0.2) overwrites a stable
channel that serves 4.1.0 — defeating the "never move backwards" rule that the phase-2 dry run
verified only with readable manifests.

**Design.** List the `updater` release's assets first (`gh release view updater --json assets`). If
an asset exists, its download must succeed; only a genuinely absent asset counts as a first publish.

**AC.** [ ] A simulated failed download of an existing manifest fails the job. [ ] The first publish
still works.

### CCS-926 · Release dry-run workflow

`release` · **P0** · M · `area:ci` `area:release`

**Problem.** Phase-2 §10 records that SBOM generation, Sigstore attestations, Windows signing and the
published channel endpoints (CCS-801/802/803) never ran; `release.yml` runs only on `v*` tags, so
CCS-923–925 and CCS-1040–1043 would also first meet reality on a public release.

**Design.** `release-dryrun.yml`, on manual dispatch and on PRs that touch `release.yml`,
`scripts/updater-manifest.mjs`, `release-notes.mjs` or `windows-sign.ps1`: one unsigned build per OS;
both SBOM steps and the component check; `updater-manifest.mjs` over synthetic `.sig` files with
`--expect`; `SHA256SUMS` and `sha256sum -c`; an attestation of a scratch subject; publish to a draft
`dryrun-*` release, then delete it.

**AC.** [ ] A green run produces two non-empty CycloneDX files, a verified attestation and a manifest
with all six platforms. [ ] Breaking `updater-manifest.mjs` in a PR fails the dry run.

---

## 3. Reliability & correctness

### Proxy & usage

#### CCS-1001 · `count_tokens` must not change routing state; apply aliases

`bug` · **P1** · S · `area:proxy`

**Problem.** `run_count_tokens` (`proxy/handlers.rs`) builds a full `RequestContext`, which calls
`ProviderRouter::select` with `dry_run = false`: it advances weighted round robin and rolls the live
A/B split, and Claude Code calls `count_tokens` very often. The alias rewrite only happens in
`run_pipeline`, so the raw alias goes upstream, 4xx's, and silently falls back to the estimate.
`forward_single` claims "no breaker bookkeeping", but `forward()` still calls `record_rate_limit` and
`observe_quota_headers` (`forwarder/attempt.rs`), so a 429 on `count_tokens` puts the provider in
cooldown for live traffic.

**Design.** Route `count_tokens` with `RouteRequest { dry_run: true }`; apply
`selection.alias_model` to the body; a `bookkeeping: bool` flag on `forward()` skips cooldown and
quota updates.

**AC.** [ ] 100 `count_tokens` calls leave the WRR sequence unchanged. [ ] An alias reaches upstream
as the mapped model. [ ] A `count_tokens` 429 creates no cooldown.

#### CCS-1002 · Cooldown metric reads the cooldown registry

`bug` · **P1** · S · `area:proxy` `area:observability`

**Problem.** `metrics/prometheus.rs` exports `ccswitch_provider_cooldown` as
`state == Open && open_reason == RateLimited`. Since CCS-704 a 429 never opens the breaker; cooldowns
live in `CooldownRegistry`. The gauge is therefore ~always 0 during real cooldowns, and quota
demotions (CCS-714) are not exported at all.

**Design.** Build samples from `router.list_cooldowns(app)`, with a `kind` label
(`rate_limited` | `quota_exhausted`), plus `ccswitch_provider_cooldown_remaining_seconds`.

**AC.** [ ] e2e: an upstream 429 with `retry-after: 30` → the gauge is 1 with
`kind="rate_limited"` and remaining ≤ 30.

#### CCS-1003 · Deleting a provider clears all in-memory routing state

`bug` · **P1** · S · `area:proxy`

**Problem.** `ProviderRouter::remove_provider_breakers` clears breakers, cooldowns and written health
only. Left behind: `rate_limit_headers`, `LatencyTracker`, round-robin state, `LimitRegistry` state,
`SpendCounters` and its alert set, the global `QuotaRegistry`, Prometheus `LabelledMetrics.series`
(deleted providers are exported forever and hold model-label slots), the shadow store and learned
model capabilities.

**Design.** `forget_provider(app, id)` on each registry, called from one router method on the IPC
delete path (`commands/provider.rs`, `services/proxy`).

**AC.** [ ] A test creates state for provider X in every registry, deletes X, and every accessor
(`list_cooldowns`, `limits.usage`, `rate_limit_headers`, shadow `report`, labelled series) no longer
mentions X.

#### CCS-1004 · Price 1-hour prompt-cache writes correctly

`bug` · **P1** · S · `area:usage`

**Problem.** CCS-710 lets providers request `ttl: "1h"` (`proxy/cache_injector.rs`); those writes are
billed at roughly 2× input versus 1.25× for 5 m and are reported in
`usage.cache_creation.{ephemeral_5m_input_tokens, ephemeral_1h_input_tokens}`. The parser reads only
`cache_creation_input_tokens` (`proxy/usage/parser.rs`) and `calculator.rs` applies one cache-write
price, so cost, budgets and key spend are under-reported when 1 h caching is on.

**Design.** `cache_creation_1h_tokens` in `TokenUsage`, parsed for streaming and non-streaming; a
pricing column or multiplier (default 2× input); included in rollups.

**AC.** [ ] A golden usage body with 1,000 1-hour tokens is priced at the 1-hour rate. [ ] A mixed
5 m / 1 h body is split correctly.

#### CCS-1005 · Context estimate ignores base64 image and document data

`bug` · **P1** · S · `area:proxy`

**Problem.** `features_of` (`proxy/routing/rules.rs`) adds `s.len()` for every string, including
base64 image and document data, then divides by 4: one 1 MB screenshot counts as ~330k context
tokens. Capability routing (CCS-713) then skips small-context providers, context-size rules misfire,
and the TPM charge (`limits.rs` `estimate_request_tokens`) is ~1000× too high.
`token_estimate.rs` already counts an image as a fixed cost.

**Design.** Derive `context_tokens` from `token_estimate::estimate_input_tokens` (format-aware for
OpenAI and Gemini bodies), or skip `data`, `image_url.url` data URLs and `inlineData.data` when
walking.

**AC.** [ ] A request with a 1 MB base64 image and 100 words estimates under 5k tokens. [ ] A
long-context rule does not match it.

#### CCS-1006 · Serve the last good routing snapshot when a rebuild fails

`bug` · **P1** · S · `area:proxy`

**Problem.** `SnapshotStore::load` (`proxy/routing/snapshot.rs`) propagates a build error, so every
request fails in `RequestContext::new` with a database error even though a good snapshot is still in
the `ArcSwap`. A transient SQLite busy during a settings write takes the whole proxy down.

**Design.** On a build error, log once, keep serving the stale snapshot and retry the build with
backoff (not on every request).

**AC.** [ ] With a fault-injected `build()` error, requests are served from the last snapshot and one
warning is logged.

#### CCS-1007 · Reserve budget at admission so concurrent requests can't overshoot

`bug` · **P2** · M · `area:proxy`

**Problem.** Budgets are admit-then-charge: `inbound_keys::check_budget` runs at ingress and
`add_spend` after the row is stored; `apply_budgets` (`provider_router.rs`) reads counters that are
updated only after usage is written. N parallel long streams are all admitted at 99 % of the budget.
Seeding (`inbound_keys.rs` `current_spend`) can also race with `add_spend`.

**Design.** Reserve an estimated cost at admission (token estimate × snapshot price), keyed by trace
id, and reconcile when usage is written (like `LimitRegistry::correct`); release on error or client
abort. Seed under the same lock as `add_spend`.

**AC.** [ ] 20 concurrent requests against a $1 key with a $0.10 estimate each → at most 10 admitted.
[ ] The reservation is released on abort.

#### CCS-1008 · `least_latency`: separate stream/non-stream, decay, exploration

`bug` · **P2** · S · `area:proxy`

**Problem.** `provider_router.rs` records `first_token_ms.unwrap_or(latency_ms)`, so TTFT and full
non-streaming latency share one EWMA. A provider with one slow sample is never picked first again, so
its EWMA never updates; values never decay.

**Design.** Separate EWMAs for streaming and non-streaming; time decay toward "unknown" (e.g. 10 min
half-life); ε-exploration (~5 % to the least recently sampled provider).

**AC.** [ ] Deterministic test: B is slow once then fast; within N requests B is chosen again.

#### CCS-1009 · Consistent model labels in metrics; decaying top-N

`bug` · **P2** · S · `area:observability`

**Problem.** Successes are labelled with the upstream or attributed model
(`usage/recorder.rs`), errors with the client's requested model (`handlers.rs`), so per-model error
rate cannot be computed. Junk models from failed requests occupy the 20 global label slots for the
life of the process (`metrics.rs`; the "first 20 seen" cap noted for CCS-707).

**Design.** Label both paths with the outbound model; replace "first 20" with a decaying top-N per
app; never admit labels from requests that did not reach an upstream.

**AC.** [ ] A 503 and a 200 for the same request share the `model` label. [ ] 30 failed bogus models
do not evict real ones.

#### CCS-1010 · Shadow traffic counted in budgets and priced by the calculator

`bug` · **P2** · S · `area:proxy`

**Problem.** Shadow mirrors (CCS-712) are spent for real but run in a plain `tokio::spawn` outside the
trace (`forwarder/shadow.rs`): no usage row, no spend counters, no key spend. `cost_of`
(`routing/shadow.rs`) ignores cache tokens and uses f64 prices, so the reported cost differs from
billing. Mirrors also call `record_rate_limit` / `observe_quota_headers` on the shared router.

**Design.** Write shadow rows with `data_source = 'shadow'` (hidden from dashboards, counted in
budgets); price with the calculator (CCS-1213); make "shadow 429 cools the candidate" an explicit
setting.

**AC.** [ ] With shadow at 100 %, the global spend counter includes mirror cost. [ ] Shadow cost with
cache tokens equals calculator output.

#### CCS-1011 · Budget-exhausted responses carry `retry-after` and one status code

`bug` · **P2** · S · `area:proxy` (conf: M)

**Problem.** `apply_budgets` returns 429 with no `retry_after_secs`, and the CLIs retry 429s with
backoff until midnight. The inbound-key budget returns 403 `permission_error`
(`proxy/ingress.rs`) — inconsistent.

**Design.** One error for both: 429 with `retry-after` = seconds until the next local day or month
boundary (`budget::period_starts`), plus `x-cc-switch-budget: <scope>`.

**AC.** [ ] An exhausted daily budget returns `retry-after` equal to the seconds until local
midnight, for router and key budgets alike.

#### CCS-1012 · Per-key attribution survives the 30-day rollup

`bug` · **P2** · M · `area:usage`

**Problem.** `rollup_and_prune(30)` (`database/backup.rs`, `dao/usage_rollup.rs`) aggregates rows
without `inbound_key_id`, while `inbound_key_spend_since` reads raw logs only. On day 31, day-1
spend is pruned: the monthly key budget resets early and per-key history disappears.

**Design.** Add `inbound_key_id` to the daily-rollup key (migration) and `UNION` rollups into the key
spend query — or keep 32+ days of raw rows while any key has a monthly budget.

**AC.** [ ] A 31-day-old keyed row is rolled up and the key's monthly spend is unchanged.

#### CCS-1013 · Bounded usage-writer queue with backpressure

`bug` · **P2** · S · `area:usage`

**Problem.** `DbWriter` uses an unbounded `std::sync::mpsc::channel` (`usage/writer.rs`). While
something holds the main connection — the health dashboard's `load_samples`
(`services/provider_health.rs`), migrations, restore — rows and callbacks pile up in memory.

**Design.** `sync_channel` with a capacity; when full, drop health rows first; a queue-depth gauge;
move dashboard reads to the read pool.

**AC.** [ ] With the connection held for 10 s under load, memory stays bounded and
`ccswitch_writer_queue_depth` is visible.

### Switching, history, sync & data

#### CCS-1014 · A corrupt or newer `history.json` must not wipe switch history

`bug` · **P1** · S · `area:providers`

**Problem.** `SwitchHistory::load` (`services/switch_history.rs`) returns `[]` on any parse error —
including an unknown `SwitchHistoryKind` written by a newer version. `record` then saves only the new
entry, and `collect_garbage` deletes every blob that is no longer referenced: the whole history and
its snapshots are gone.

**Design.** `load` returns `Result`; on a parse error, rename to `history.json.corrupt-<ts>` (as
`settings.rs` already does for settings) and skip garbage collection. `#[serde(other)] Unknown` on
`SwitchHistoryKind`, keeping unknown fields; such entries are shown read-only.

**AC.** [ ] Corrupting `history.json`, then switching, keeps all old blobs and the corrupt file. [ ]
An index with an unknown kind loads.

#### CCS-1015 · Revert goes through the switch pipeline

`bug` · **P1** · M · `area:providers`

**Problem.** `switch_history::revert` writes files byte for byte with `atomic_write`: no backfill of
the outgoing provider (live edits since that point are lost, while `switch_normal` saves them), no
MCP re-projection (an old Codex `[mcp_servers]` table overwrites current MCP state), no shared-file
change check, and `commands/switch_history.rs` emits `provider-switched` but never refreshes the
tray.

**Design.** Revert = backfill → restore → re-project MCP → record → the post-switch hook (CCS-1201).
Warn when a target file changed since the entry's `after` state.

**AC.** [ ] Codex revert: an MCP server enabled after the entry is still in `config.toml`. [ ] Live
edits are backfilled into the outgoing provider. [ ] The tray refreshes.

#### CCS-1016 · Every live-file writer is recorded in history, with its source

`bug` · **P1** · M · `area:providers`

**Problem.** CCS-715 records switches made through `ProviderService::switch`, which covers the UI,
tray, CLI, auto-switch, deep links and profiles. Not recorded: OMO switches (return early), Claude
Desktop (its adapter has no `live_paths()`), hot switches and failover
(`proxy/failover_switch.rs`), `sync_current_to_live` after a sync or import
(`services/provider/live.rs`), `sync_current_provider_for_app` after editing the current provider,
and team-bundle imports. `SwitchHistoryEntry` has no `source`.

**Design.** `source: Manual | Tray | Cli | AutoSwitch | Failover | Profile | Revert | SyncApply |
Import | Edit`; pointer-only entries for hot switches; OMO files and Claude Desktop paths in
`live_paths()`.

**AC.** [ ] A table-driven test runs every entry point and asserts exactly one entry with the right
`source`.

#### CCS-1017 · Serialize sync apply and post-import live writes with switches

`bug` · **P1** · M · `area:sync` (conf: M)

**Problem.** `import_sync_bundle` snapshots the database to memory (`database/sync_bundle.rs`), builds
a temporary database and copies it over the main connection; writes in between are lost —
device-local `proxy_request_logs` restored from the stale snapshot, a concurrent switch's backfill or
`is_current` update. `sync_apply_lock` only serializes sync operations, and `sync_current_to_live`
never takes `lock_switch_for_app`, so it interleaves with tray or auto-switch writes.

**Design.** Hold every per-app switch lock across import + live sync; re-read device-local tables
under the connection lock immediately before the backup step.

**AC.** [ ] A stress test of 50 switches concurrent with a merge download loses no `is_current`
update, tears no live file and keeps the request-log count.

#### CCS-1018 · Upload-time merges re-sync live files and the UI

`bug` · **P1** · S · `area:sync`

**Problem.** `upload_with` merges remote rows into the local database (`services/sync_engine.rs`,
`ApplyMode::MergeStrict`), but the upload command (`commands/sync_backend.rs`) and
`run_auto_sync_upload` (`services/sync_auto.rs`) never call `run_post_import_sync` and emit no
data-changed event. Device B's edit lands in A's database while A's live file and UI show the old
values; A's next switch then backfills the stale live file over B's edit.

**Design.** `upload_with` returns `merged_remote: bool`; when true, run `run_post_import_sync` and
emit the data-changed event.

**AC.** [ ] Two-device test: after A's auto-sync merges B's edit to the current provider, A's
`settings.json` contains B's value.

#### CCS-1019 · Auto-sync triggers derived from the sync classification

`bug` · **P2** · S · `area:sync`

**Problem.** `should_trigger_for_table` (`services/sync_auto.rs`) is a hand-written list that misses
`profiles` and `model_pricing`, both `Synced` in `TABLE_SYNC_CLASSES`.

**Design.** Derive it from `class_of(table) == Synced`, minus `sync_row_meta`.

**AC.** [ ] A test asserts every synced table triggers an upload. [ ] Saving a profile schedules one.

#### CCS-1020 · Project bindings follow provider edits and deletes

`bug` · **P2** · S · `area:providers`

**Problem.** Project-local files are written only in `bind` (`services/project_providers.rs`).
Rotating a provider's key or base URL leaves old values in every bound project; deleting the provider
leaves orphan bindings, and every new session in an auto-switch directory fails with only a log
warning.

**Design.** On provider update, rewrite the managed keys of matching project-local bindings. On
delete, refuse or unbind with confirmation; surface stale bindings in the UI.

**AC.** [ ] Editing the token updates `<project>/.claude/settings.local.json`. [ ] Deleting the
provider removes or flags its bindings.

#### CCS-1021 · Backups by kind with separate retention, copied off the main lock

`bug` · **P1** · M · `area:data`

**Problem.** Every caller of `backup_database_file` (`database/backup.rs`) — pre-migration, every
sync import, scheduled, manual, restore — shares one `db_backup_<ts>` naming and one count-based
retention, so frequent auto-merges push the **pre-migration** safety copy out within hours. The copy
runs `Backup::step(-1)` under the global connection lock, including large `proxy_request_logs`.

**Design.** Name backups by kind (`pre-migration`, `pre-sync`, `scheduled`, `manual`) with retention
per kind; always keep the latest pre-migration backup. Copy incrementally (`step(256)` releasing the
lock between steps) or `VACUUM INTO` from a read-pool connection.

**AC.** [ ] 20 sync imports leave the pre-migration backup in place. [ ] Backing up a 200 MB database
never blocks `get_all_providers` for more than 100 ms.

#### CCS-1022 · Cross-process lock between the app and `cc-switch --direct`

`bug` · **P2** · M · `area:cli` (conf: M)

**Problem.** The CLI falls back to `open_direct()` whenever IPC says the app is not running, and
always with `--direct` (`cli/mod.rs`). Every lock is in-process (`SwitchLockManager`, the history
lock, `sync_apply_lock`, the settings `RwLock`). The GUI later writes its stale in-memory
`AppSettings`, undoing the CLI's `current_provider_*` change, and concurrent history records can
garbage-collect each other's blobs.

**Design.** An advisory file lock (`~/.cc-switch/.lock`, e.g. `fs4`) held for switch and settings
mutations; `--direct` refuses while a live app holds it; the GUI reloads `settings.json` when its
mtime changed before mutating.

**AC.** [ ] An integration test with a second process: direct mode fails clearly while the app holds
the lock, and the GUI's settings are not clobbered.

#### CCS-1023 · CLI `export` resolves relative paths against the shell

`bug` · **P2** · S · `area:cli`

**Problem.** `Request::Export { path }` carries the raw argument (`cli/mod.rs`); in IPC mode the
running app exports relative to **its own** working directory (`cli/ops.rs`), often `/` on macOS.

**Design.** Canonicalize against the CLI's `current_dir()` before sending; reject relative paths on
the server side.

**AC.** [ ] `cd /tmp && cc-switch export x.sql` with the app running creates `/tmp/x.sql`.

#### CCS-1024 · "Open terminal with provider" works for Codex and Gemini

`bug` · **P2** · S · `area:providers`

**Problem.** `extract_env_vars_from_config` (`services/terminal/provider_launch.rs`) reads `auth` as a
string, but Codex `auth` is an object, so no key is exported; the Codex base URL and
`model_provider` live in TOML and are never applied; Gemini reads a non-existent top-level
`api_key`; the base-URL variable is pushed twice.

**Design.** Codex: write a temporary `CODEX_HOME` (generated `config.toml` and `auth.json`, 0600,
removed by the launcher script) and export it; use `codex_config::extract_codex_api_key`. Gemini:
read the env block.

**AC.** [ ] A unit test with a Codex provider produces a `CODEX_HOME` whose files contain the
provider's base URL and key.

### Frontend

#### CCS-1025 · One error toast per failed action; no unhandled rejections

`bug` · **P1** · S · `area:ui`

**Problem.** The global `MutationCache` toasts every failed mutation unless its meta is silent
(`lib/query/mutationErrors.ts`). About 30 mutations also toast in their own `onError` without
`meta: SILENT_MUTATION` — e.g. `usePolicy.ts`, `RulesEditor.tsx`, `TeamBundlesSection.tsx`,
`BackupScheduleSection.tsx`, `PackGallerySection.tsx`, `InboundKeysPanel.tsx`,
`SwitchHistoryTimeline.tsx`, `OnboardingWizard.tsx`, `useManagedAuth.ts`,
`ProjectBindingsSection.tsx`, `SessionTrashButton.tsx`, `McpHealth.tsx` — so users see the same error
twice. Some callers also leave `mutateAsync` rejections unhandled (`RulesEditor.tsx` `void save()`,
`useSessionDeletion.ts`), producing a third toast from `globalErrorHandlers.ts`.

**Design.** A `useAppMutation` wrapper that sets `meta.silent` whenever `onError` is given; a lint
rule against `void x.mutateAsync(` and unguarded `mutateAsync` in event handlers.

**AC.** [ ] A parameterised test: a failing routing save, session delete and bundle import each
produce exactly one `toast.error` and no `unhandledrejection`.

#### CCS-1026 · Routing drafts survive other saves; policy saves don't overwrite each other

`bug` · **P1** · M · `area:ui` `area:proxy`

**Problem.** `RulesEditor.tsx` re-seeds local rules and aliases whenever `policy` changes, so saving
the budget, strategy or limits panel in the same `RoutingPanel` throws away unsaved rule edits.
`saveApp` (`usePolicy.ts`) does a client-side read-modify-write of the whole policy from a possibly
stale snapshot, so two panels saving close together lose one update. Rows are keyed by index.

**Design.** Track `isDirty`; re-seed only when clean, otherwise show "policy changed elsewhere —
reload?". Stable rule ids. A backend `set_app_routing_policy(appType, policy)` or compare-and-set on a
`revision`. `useDirtyGuard` on the panel.

**AC.** [ ] Edit a rule, save the budget: the rule draft remains. [ ] Two overlapping saves both
persist. [ ] Move up/down keeps focus on the moved row.

#### CCS-1027 · Hermes config dir handled like the other apps' dirs

`bug` · **P1** · S · `area:ui`

**Problem.** `useSettings.ts` sanitizes six app directories but not `hermesConfigDir`, and its
change detection omits Hermes, so changing the Hermes directory never re-syncs live config and
whitespace-only values are saved.

**Design.** Drive sanitizing and diffing from `DIRECTORY_KEY_TO_SETTINGS_FIELD`
(`useDirectorySettings.ts`) instead of hand-written lists.

**AC.** [ ] Changing the Hermes dir sanitizes the payload and calls
`syncCurrentProvidersLiveSafe`. [ ] `"   "` is saved as unset.

#### CCS-1028 · Settings autosave sends a patch, not a stale snapshot

`bug` · **P1** · M · `area:ui` (conf: M)

**Problem.** `autoSaveSettings` (`useSettings.ts`, from `SettingsPage.tsx`) sends
`{ ...settingsFromForm, ...updates }` through a full save. Values changed meanwhile by the tray, the
onboarding wizard, acknowledge flags or the backend are reverted — the class of bug CCS-528 fixed for
acknowledge flags. `settingsApi.patch` already exists.

**Design.** Autosave calls `settingsApi.patch(updates)`; side-effect diffing (launch on startup,
plugins, onboarding) runs on the patched keys only.

**AC.** [ ] MSW test: an external patch to `firstRunNoticeConfirmed` survives toggling an unrelated
setting. [ ] The request body contains only the toggled key.

#### CCS-1029 · GrokBuild form never discards a hand-edited `config.toml`

`bug` · **P1** · S · `area:ui`

**Problem.** `updateGrokBuildConfig` (`utils/grokBuildConfig.ts`) replaces the config with `{}` when
the raw TOML does not parse, and `GrokBuildProviderForm.tsx` calls it on every keystroke in a
structured field. A user whose raw config is temporarily invalid loses every custom section by typing
an API key.

**Design.** When validation of the raw config fails, never rewrite it; disable the structured fields
with "fix config.toml first".

**AC.** [ ] With invalid TOML containing a custom table, typing an API key leaves the raw text
unchanged and the error visible.

#### CCS-1030 · Every Tauri event subscription handles failure

`bug` · **P2** · S · `area:ui`

**Problem.** `DeepLinkImportDialog.tsx` calls `listen()` with no `.catch`, and its cleanup turns a
failed subscription into two unhandled rejections; `useUsageEventBridge.ts` awaits `listen` with no
try; `McpHealth.tsx` and `lib/api/providers.ts` use raw `listen`.

**Design.** Use `useTauriEvent` / `safeListen` everywhere; ESLint `no-restricted-imports` for
`@tauri-apps/api/event` outside those helpers and `lib/api/**`; unsubscribe-on-unmount tests via
`tauriListenerCount`.

**AC.** [ ] With a rejecting `listen`, no `unhandledrejection` fires. [ ] The lint rule is in place.

#### CCS-1031 · Switches for another app refresh that app's list and history

`bug` · **P2** · S · `area:ui`

**Problem.** `useAppEventBridge.ts` refetches only when `event.appType === activeApp`, so a tray or
mini-switcher switch for another app leaves that app's list stale (and `keepPreviousData` shows the
old current provider on tab change). Nothing invalidates switch history after a switch (only revert
does). The listener is torn down and re-registered on every app change, with a window where events
are missed.

**Design.** Register `provider-switched` once; invalidate `providers.list(event.appType)`,
`switchHistory.all`, `quickSwitch.entries` and the health dashboard.

**AC.** [ ] A codex switch event while claude is active invalidates the codex list and history. [ ]
Subscribe is called once across app changes.

#### CCS-1032 · Mini switcher reports failures and has an error boundary

`bug` · **P2** · S · `area:ui`

**Problem.** `MiniSwitcher.tsx` `run` hides the window, then only logs errors, so a failed switch,
profile apply or proxy toggle is invisible. The mini root (`main.tsx`) has no toaster and no error
boundary.

**Design.** Await the action; on error keep the window open with an inline `role="alert"` message, or
route it through the notification service (`switchFailed`). Error boundary on the mini root.

**AC.** [ ] When the switch rejects, the alert is visible and the window is not hidden.

#### CCS-1033 · Mini switcher follows language and theme changes

`bug` · **P2** · S · `area:ui` (conf: M)

**Problem.** The mini window reads language once from localStorage (`i18n/index.ts`) and the theme
provider uses `cc-switch-theme`; nothing listens for changes, so the persistent mini window keeps the
old language and theme after a change in the main window.

**Design.** Listen to `storage` events for `language` and `cc-switch-theme` in the mini root (or a
backend `settings-changed` event) and apply them.

**AC.** [ ] Dispatching a `storage` event for `language` switches the mini switcher's strings.

#### CCS-1034 · Lazy-feature copy re-renders after a language switch

`bug` · **P2** · S · `area:i18n` (conf: M)

**Problem.** `featureLocales.ts` adds feature bundles asynchronously after `languageChanged` has
already re-rendered, and `i18n/index.ts` does not set `react.bindI18nStore: "added"`, so open lazy
views (health dashboard, switch preview, routing panel) keep the fallback text until something else
re-renders.

**Design.** Set `bindI18nStore: "added"`, or have language changes await `loadFeatureLocale` for the
loaded features first.

**AC.** [ ] A component using a feature key shows the Japanese text right after switching to ja.

#### CCS-1035 · Switch preview always resolves

`bug` · **P2** · S · `area:ui` (conf: M)

**Problem.** If `SwitchPreviewHost.tsx` unmounts (error-boundary reset) or its lazy chunk fails to
load, `confirmSwitch` (`switchPreviewGate.ts`) never resolves and the switch hangs. `resolve(false)`
runs inside a `setState` updater, which runs twice under StrictMode.

**Design.** Resolve pending requests with `false` in effect cleanup; a local error boundary around the
lazy dialog that resolves `false` and toasts; move side effects out of updaters.

**AC.** [ ] Unmounting the host resolves `false`. [ ] A failing dynamic import resolves `false` with
an error toast.

#### CCS-1036 · Health dashboard: live countdown without whole-table re-renders; retry on error

`bug` · **P2** · S · `area:ui`

**Problem.** `ProviderHealthDashboard.tsx` shows a static `nextRetryInSecs` next to ticking cooldown
chips; the one-second interval re-renders the whole table while any cooldown exists; the error state
has no retry.

**Design.** A `<Countdown untilMs>` leaf with its own timer (`fetchedAt + nextRetryInSecs`); a Retry
button calling `refetch`.

**AC.** [ ] Fake timers: the retry text decreases while a row render counter stays constant. [ ] The
error state's Retry refetches.

#### CCS-1037 · Targeted query invalidation instead of refetching everything

`perf` · **P2** · S · `area:ui`

**Problem.** `queryClient.invalidateQueries()` with no key runs in `useSyncBackend.ts`,
`WebdavSyncSection.tsx`, `SyncSecurityPanels.tsx`, `SessionManagerPage.tsx` and
`useBackupManager.ts`: saving WebDAV settings refetches every provider, usage, quota and health
query, and is awaited before testing starts.

**Design.** Targeted keys; after a download or restore, an `invalidateAfterDataReplace()` helper with
the documented list of roots; a lint rule against argument-less `invalidateQueries`.

**AC.** [ ] A spy test: saving invalidates only the listed keys. [ ] The lint rule is in place.

#### CCS-1038 · Global shortcuts don't fire behind dialogs; edits save to their own app

`bug` · **P2** · S · `area:ui` `area:a11y`

**Problem.** `useAppShortcuts.ts` gates `?` and Esc on open dialogs, but not Cmd/Ctrl+, and
Cmd/Ctrl+K. With the edit panel open, Cmd+K can switch the active app; `handleEditProvider`
(`App.tsx`) then saves through `useProviderActions(activeApp)` — into the **new** app. The palette
also stacks on top of modal focus traps.

**Design.** Ignore navigation shortcuts while a `[role=dialog]` is open (or route them through the
dirty guard); capture the app when an edit or add flow opens and save to it.

**AC.** [ ] With Edit open, Ctrl+K does not open the palette. [ ] Saving always targets the original
app.

#### CCS-1039 · Number and date formatting follow the app language; no raw ids

`i18n` · **P2** · S · `area:i18n`

**Problem.** 31 `toLocaleString()` / `toLocaleDateString()` calls pass no locale (e.g.
`UsageHero.tsx`, `RequestDetailPanel.tsx`, `ModelStatsTable.tsx`, `ProviderStatsTable.tsx`,
`SkillCard.tsx`, `SyncBackendCard.tsx`, `lib/format.ts`), so formatting follows the OS, not the app
language. `RequestLogTable.tsx` has a hard-coded `Raw:`; budget alerts show a raw app id
(`useAppEventBridge.ts`, `useDesktopNotifications.ts`).

**Design.** `useFormatters()` bound to `intlLocale(i18n.language)`; `t(\`apps.${app}\`)`for scopes;
a`check:i18n`rule against argument-less`toLocale\*String()`.

**AC.** [ ] The rule passes. [ ] A German snapshot groups `1.234`. [ ] The budget toast says
"Claude Code", not "claude".

### Release & app observability

#### CCS-1040 · Older-line hotfixes don't become "latest"

`release` · **P1** · S · `area:release`

**Problem.** `make_latest: ${{ !contains(github.ref_name, '-') }}` (`release.yml`) marks every stable
tag as latest, including v4.0.2 after v4.1.0. That moves `/releases/latest/download/latest.json`
backwards for clients older than CCS-801 and for the stable fallback endpoint, and moves
`pricing.json` to the older line. The phase-2 dry run covered the channel manifests only.

**Design.** Before publishing, compare the tag with `/releases/latest` using `compareVersions` from
`updater-manifest.mjs`; `make_latest = true` only when newer; skip the latest-endpoint check for
older-line hotfixes.

**AC.** [ ] A test over v4.1.0 then v4.0.2 keeps "latest" on v4.1.0.

#### CCS-1041 · Tag and version consistency check before any build

`release` · **P1** · S · `area:release`

**Problem.** `RELEASING.md` asks for a manual bump of `package.json`, `Cargo.toml` and
`tauri.conf.json`; `release.yml` never compares them with the tag. A mismatch makes the updater serve
a manifest version different from the binary's, and clients loop on updates.

**Design.** A first `verify-version` job: tag without `v` equals all three versions, and stable tags
have a `## [x.y.z]` CHANGELOG heading; `release` depends on it.

**AC.** [ ] Tagging `v9.9.9` on the current tree fails within a minute, before any build.

#### CCS-1042 · Release builds use the pinned toolchain

`release` · **P1** · S · `area:release` (conf: M)

**Problem.** `release.yml` installs `dtolnay/rust-toolchain@… # stable`, while CI and e2e use
`rust-toolchain.toml` (1.95); the toolchain file has no `targets`, so `rustup target add` relies on
implicit behaviour. `check-toolchain.mjs` checks only Node and pnpm.

**Design.** `targets = [...]` in `rust-toolchain.toml` (or per job), `rustup toolchain install` in
`release.yml`, and `check-toolchain.mjs` rejects `dtolnay/rust-toolchain` and literal `toolchain:`.

**AC.** [ ] The `rustc -V` line is identical in CI and release. [ ] Reintroducing dtolnay fails
`pnpm check:toolchain`.

#### CCS-1043 · Secrets preflight and one documented location for every secret

`release` · **P1** · S · `area:release` (conf: M)

**Problem.** Only the matrix `release` job has `environment: release`; `publish-pricing` reads
`secrets.TAURI_SIGNING_PRIVATE_KEY` without an environment, while `RELEASING.md` says secrets may live
in the environment "or at repository level". A key stored only in the environment fails
`publish-pricing` **after** the GitHub release is public, leaving a half-published release.

**Design.** Give every job that reads a secret the same environment, document one location, and add
a preflight job that checks all required secrets and variables before any build.

**AC.** [ ] `RELEASING.md` has one table of secrets with their scope. [ ] The preflight fails fast
when one is missing.

#### CCS-1044 · Bad-release runbook: yank, roll forward, downgrade and the database

`docs` · **P1** · S · `area:release`

**Problem.** `RELEASING.md` covers pulling a bad beta and re-uploading a manifest, but not yanking a
stable release, that the updater never downgrades, or that a downgraded app refuses a newer database
(`database/schema.rs`, schema now v20) — a beta user who reinstalls stable is locked out unless they
restore the pre-migration backup.

**Design.** A "Bad release" runbook: roll forward with a patch tag; emergency re-upload of the
previous manifests; mark the release pre-release or remove assets; where the pre-migration backup is
and how to restore it (also in the user manual FAQ).

**AC.** [ ] The runbook has been walked through on a fork. [ ] The backup path is in the FAQ in all
three manual languages.

#### CCS-1045 · Keep the previous session's log; cap log size

`bug` · **P1** · S · `area:observability`

**Problem.** `bootstrap.rs` deletes `cc-switch.log` at startup, so after "it broke, I restarted" the
evidence is gone; the size cap is 1 GiB with `KeepSome(2)`.

**Design.** Rename the previous log to `cc-switch.prev.log` on start (or keep N files); cap each file
at 10–20 MB.

**AC.** [ ] After two launches the previous log exists and total log size is bounded (test).

#### CCS-1046 · Symbolicated crash reports; bounded `crash.log`

`bug` · **P1** · S · `area:observability`

**Problem.** The release profile sets `strip = "symbols"` (`Cargo.toml`), so the backtraces the panic
hook captures (`panic_hook.rs`, `force_capture`) have no function names; `crash.log` is opened in
append mode with no cap.

**Design.** `strip = "debuginfo"` (keeps symbol names) or `split-debuginfo` with symbol files uploaded
as private workflow artifacts; rotate `crash.log` to the last N entries or ~1 MB.

**AC.** [ ] A deliberate release-build panic produces a backtrace with symbol names. [ ] `crash.log`
stays within its cap.

#### CCS-1047 · Diagnostics bundle with redaction

`feature` · **P2** · M · `area:observability`

**Problem.** The only diagnostics are the frontend error boundary's "copy diagnostics"
(`ErrorBoundary.tsx`, a 20-entry IPC ring buffer in `lib/diagnostics.ts`). Nothing gathers logs,
`crash.log`, app/OS/WebView versions, the schema version, redacted settings, proxy status or recent
switch history.

**Design.** An `export_diagnostics` command writing a zip, filtered by a Rust port of
`redactSecrets` that shares test vectors with the frontend; a Settings → About button; the issue
template asks for it.

**AC.** [ ] The zip has a manifest listing every file. [ ] A golden test shows a seeded API key never
appears in the bundle.

---

## 4. Performance

Startup JS is 1.19 MB of the 1.20 MB budget (entry graph ~867 KB, plus the English fallback ~163 KB
and the largest other locale ~213 KB). CCS-1101–1104 together should bring it to roughly
0.8–0.9 MB.

### CCS-1101 · Startup: no English fallback when locales are complete

`perf` · **P1** · S · `area:ui` `area:i18n`

**Problem.** `i18n/index.ts` always loads `en` as the fallback, and the budget
(`bundle-report-plugin.ts`) counts English plus the largest other locale. `check:i18n` already
enforces key parity and no untranslated values, so for non-English users the fallback is dead weight.

**Design.** `fallbackLng: false` at init; a `missingKeyHandler` that lazily loads English and
re-renders as a safety net; the budget formula becomes entry + the largest single locale.

**AC.** [ ] A Japanese startup fetches only the Japanese locale chunk. [ ] Reported startup JS drops
by ~170 KB.

### CCS-1102 · Startup: `LazyMotion` with `domAnimation`

`perf` · **P1** · M · `area:ui` (conf: M)

**Problem.** Startup views use full `motion` (`App.tsx`, `AppViewRouter.tsx`, `ProviderList.tsx`,
`theme-provider.tsx`) for fades and slides only, yet the entry chunk includes the projection node
(68 KB), drag controls (20 KB) and `VisualElement` (12 KB).

**Design.** `<LazyMotion features={domAnimation} strict>` with `m.*` components; lazy views that need
more load `domMax` themselves.

**AC.** [ ] The entry graph drops by ≥ 80 KB and the projection and drag modules leave the initial
chunks. [ ] Accessibility and reduced-motion tests pass.

### CCS-1103 · Startup: move lazy-view copy out of the main locale

`perf` · **P1** · L · `area:ui` `area:i18n`

**Problem.** About 118 KB of the English main locale's 166 KB (71 %) is under keys only lazy views use
— `settings` 36 KB, `providerForm` 14 KB, `omo` 9 KB, `codexConfig` 6 KB, `skills` 7 KB, `usage`
7 KB, `mcp` 5 KB, `openclaw` 5 KB, `sessionManager` 5 KB, `usageScript` 5 KB and more. Phase 2 moved
only the routing, lifecycle, health and proxy-access copy.

**Design.** A script collects literal `t()` keys reachable from the entry chunk (from the Rollup
module graph) and moves every other key group into `src/i18n/features/<name>/`, wired through
`withFeatureLocale` in each `lazy()` (`AppViewRouter.tsx`, `App.tsx`). Keys used at startup stay.

**AC.** [ ] English main locale ≤ 70 KB. [ ] With CCS-1101, ≥ 150 KB of startup headroom. [ ]
Opening each view shows no raw keys (a11y suite).

### CCS-1104 · Startup: evict leaked modules and forbid them in the initial chunk

`perf` · **P2** · S · `area:ui`

**Problem.** `ProviderCard.tsx` imports all of `hermesProviderPresets.ts` (11.7 KB) for an 8-line
helper; `ProviderIcon.tsx` pulls the 15 KB icon metadata although icons are lazy; `ProfileSwitcher`
pulls `cmdk`; `App.tsx` imports the 820-line `DeepLinkImportDialog` eagerly; the usage and
subscription footers (28 KB) render only for providers that have them.

**Design.** Move `isHermesReadOnlyProvider` to `config/hermesProviderMarkers.ts`; move icon metadata
into the lazy icon module; lazy popover content; a `DeepLinkImportHost` plus lazy dialog (keeping the
listener eager, since the backend does not buffer the event); lazy footers;
`check-bundle-budget.mjs --forbid <module ids>` fails if they return to the initial chunk.

**AC.** [ ] None of these modules is in an initial chunk. [ ] The forbid list fails CI when one
returns. [ ] The entry graph drops by ~80 KB.

### CCS-1105 · Split the Settings and provider-form chunks

`perf` · **P2** · M · `area:ui`

**Problem.** The Settings chunk is 599 KB (recharts, redux-toolkit, two copies of immer, decimal.js,
d3-time-format, the proxy panels); only one section is lazy (`SettingsPage.tsx`). The provider-form
chunk (367 KB) bundles every app's fields and preset lists.

**Design.** Lazy-load each Settings tab's content; split form fields per app via `lazy()` keyed on
the app id.

**AC.** [ ] The general tab's chunk is ≤ 200 KB. [ ] Opening a Claude form fetches no OMO or OpenCode
chunk (bundle-report test).

### CCS-1106 · GrokBuild form: no TOML round trip per keystroke

`perf` · **P3** · S · `area:ui`

**Problem.** Every keystroke in a GrokBuild field parses and re-stringifies TOML
(`GrokBuildProviderForm.tsx`), and validation re-parses the raw config on every render; this also
explains the slow flaky test in CCS-1401.

**Design.** Structured values are the source of truth; derive raw TOML with `useMemo` and a 150 ms
debounce; memoize validation.

**AC.** [ ] Typing a 10-character key causes ≤ 2 TOML stringify calls (spy test).

### CCS-1107 · Request path: compute features once, cache OTel config, precompute capabilities

`perf` · **P2** · M · `area:proxy`

**Problem.** Each request walks the body several times (`RouteRequest::from_body`,
`estimate_request_tokens`, OTel recording, shadow `plan` which clones body and headers before knowing
whether a slot is free); `otel::config()` clones the whole `AppSettings` per request;
`capability::check` runs on every request and parses provider settings per candidate.

**Design.** Compute `RequestFeatures` and the token estimate once into `RequestContext`; cache the OTel
config behind a settings generation counter; precompute declared capabilities in the routing
snapshot; take the shadow slot before cloning.

**AC.** [ ] `forwarder/alloc_tests.rs` shows fewer body walks and allocations per request. [ ] A
criterion benchmark on a 1 MB body.

### CCS-1108 · Remove global locks from the request hot path

`perf` · **P3** · M · `area:proxy` (conf: M)

**Problem.** `ActiveConnectionGuard::acquire` and `forward_with_retry` take the global status
`RwLock` for writing several times per request, plus a spawned task on drop; rule matching locks a
global regex cache and clears it at 512 entries (`rules.rs`); `least_cost` scans every pricing row
with a `format!` per candidate (`snapshot.rs`); `LabelledMetrics` has one mutex for all series.

**Design.** Atomics for counters; rule regexes compiled into the snapshot; a prefix index for prices;
sharded metrics.

**AC.** [ ] A 64-concurrency load test shows no lock among the top 10 entries of a profile.

### CCS-1109 · Release jobs: only needed bundles, retry only notarization, job timeouts

`perf` · **P3** · S · `area:release`

**Problem.** Windows x64 runs `pnpm tauri build` with `targets: "all"`, building and signing an NSIS
installer that is thrown away; the macOS notarization retry rebuilds the app up to three times; no
release job sets `timeout-minutes` (default 360).

**Design.** `--bundles msi` on x64; retry only `notarytool`; timeouts (≈90 min builds, 20 min
publish).

**AC.** [ ] No NSIS installer is built. [ ] Every release job has a timeout.

---

## 5. Refactors

### CCS-1201 · One post-switch hook for every entry point

`refactor` · **P1** · M · `area:providers`

**Problem.** Side effects after a switch are scattered: recent providers are recorded only in
`commands/provider.rs` and `failover.rs`; the tray refreshes in `cli/mod.rs`, `commands/profile.rs`
and `failover_switch.rs` but not after a revert or an auto-switch; the `provider-switched` payload
differs between `project_providers.rs` and `tray.rs`.

**Design.** `ProviderService::switch(state, app, id, SwitchSource)` returns an outcome, and one
`after_switch(app_handle, outcome)` handles history (CCS-1016), recent providers, the tray, the event,
the desktop notification and the auto-sync signal.

**AC.** [ ] A test per entry point (UI, tray, CLI, auto-switch, failover, revert, profile, deep link)
asserts the same set of effects. [ ] No `emit("provider-switched"` outside the hook.

### CCS-1202 · Split `services/provider/live.rs`; per-app import/remove on `AppAdapter`

`refactor` · **P2** · M · `area:providers`

**Problem.** `live.rs` (2,381 lines, ~1,740 production) mixes generic JSON/TOML deep merge, the
common-config machinery (duplicating `provider/common_config.rs`), vendor defaults, the Gemini
transactional write, and per-app import/remove for OpenCode, OpenClaw and Hermes, which belong on
`AppAdapter`.

**Design.** `live/merge.rs`, `live/common_config.rs`, `live/vendor_defaults.rs`, `live/sync.rs`;
`AppAdapter::import_from_live` / `remove_from_live`; tests in `live/tests.rs`.

**AC.** [ ] No file over 800 production lines. [ ] Existing tests pass unchanged. [ ] `adapters.rs`
owns every per-app import.

### CCS-1203 · `sync_engine`: tests out, one `ApplyTransaction`

`refactor` · **P3** · S · `area:sync`

**Problem.** `services/sync_engine.rs` (1,779 lines) carries ~850 lines of inline tests; apply logic
is split across `download_and_apply_inner`, `apply_bundle_snapshot_merging` (`sync_protocol.rs`) and
`apply_snapshot`, each rolling back skills on its own.

**Design.** Tests to `sync_engine/tests.rs`; an `ApplyTransaction` that owns the skills backup, the
database import and the post-apply hook (CCS-1018).

**AC.** [ ] One rollback path. [ ] Files under the size budget.

### CCS-1204 · One trust store for bundles and packs

`refactor` · **P2** · S · `area:bundles`

**Problem.** Pack keys live in `packs/trusted-keys.json` (plain `std::fs::write`), bundle keys in
`settings.json` `trusted_bundle_keys`, with different key-id code (`packs::key_id` vs
`team_bundle::key_id_of`) and two UIs.

**Design.** `trust::KeyStore` with a purpose per key (`bundle`, `pack`), one minisign verification
path and 0600 storage; one settings section.

**AC.** [ ] One section lists keys for both purposes. [ ] Removing a key revokes it for both.

### CCS-1205 · Split `commands.ts` by domain and generate the command map

`refactor` · **P2** · L · `area:ui` `area:ipc`

**Problem.** `lib/api/commands.ts` is 2,202 lines: one `Commands` interface plus a hand-maintained
`COMMAND_NAMES` array used only by a test that checks names, not argument names or optionality — a
merge-conflict hotspot for every feature. CCS-616 generated the types, not the command signatures.

**Design.** `lib/api/commands/{providers,proxy,routing,sync,skills,sessions,mcp,usage,settings}.ts`,
each exporting its interface and a `satisfies`-checked name list; `index.ts` intersects them. Then
generate the map from `generate_handler!` (tauri-specta or an extension of the ts-rs step).

**AC.** [ ] No commands file over 400 lines. [ ] Renaming a Rust command argument fails
`pnpm check:ipc-types`.

### CCS-1206 · Typed, generated Tauri event map

`refactor` · **P2** · M · `area:ui` `area:ipc`

**Problem.** Event payloads are hand-typed or cast: `ProviderSwitchEvent` (`event.payload as …`),
`SyncStatusUpdatedPayload`, a `ConfigLoadErrorPayload` duplicating the generated `InitErrorPayload`,
an inline `tray-switch-failed` type, `DownloadProgress`, `DeeplinkError`.

**Design.** Export payloads with ts-rs; an `Events` map with `typedListen<E>` /
`useTauriEvent<E extends EventName>` mirroring `typedInvoke`; a test that event names match the Rust
`emit` sites.

**AC.** [ ] No `payload as` casts left in `src/`. [ ] Handlers type-check against generated payloads.

### CCS-1207 · Finish IPC type generation

`refactor` · **P2** · M · `area:ipc`

**Problem.** `OmoLocalFileData` disagrees with its generated type (`?:` vs `| null`);
`OpenClawProviderConfig` is defined twice; `RemoteSnapshotInfo`, `ConfigTransferResult`,
`WebDavTestResult`, `WebDavSyncResult` and `DeleteSessionOptions` are hand-written; `commands.ts` has
34 `appType: string` arguments and 18 `result: unknown`.

**Design.** `#[derive(TS)]` where missing; `Refine<…, { appType: AppId }>`; real result types.

**AC.** [ ] ≤ 3 justified `result: unknown` remain. [ ] A script rejects duplicate type names between
`src/types*` and `generated/ipc.ts`.

### CCS-1208 · One common-config hook with format adapters

`refactor` · **P2** · M · `area:ui` (conf: M)

**Problem.** `useCodexCommonConfig.ts` (546 lines), `useGeminiCommonConfig.ts` (543) and
`useCommonConfigSnippet.ts` (377) implement the same state machine; bugs get fixed three times.

**Design.** A generic `useCommonConfig(adapter)` (`parse`, `merge`, `strip`, `extract`, `storageKey`,
`validate` for TOML, JSON and env), following the `useSyncBackend` adapter pattern from CCS-609.

**AC.** [ ] Each hook ≤ 120 lines plus its adapter. [ ] Existing common-config tests pass unchanged;
a new adapter-parameterised suite.

### CCS-1209 · Split `SettingsPage` and `TeamBundlesSection`

`refactor` · **P3** · M · `area:ui`

**Problem.** `SettingsPage.tsx` (828 lines) inlines every tab; `TeamBundlesSection.tsx` (671) mixes
export, import review and trusted keys.

**Design.** One file per Settings tab (enables CCS-1105); `BundleExportPanel`, `BundleImportReview`,
`TrustedKeysList`.

**AC.** [ ] No file in `components/settings` over 400 lines. [ ] Tests and the a11y suite pass.

### CCS-1210 · One frontend app registry

`refactor` · **P3** · S · `area:ui`

**Problem.** `App.tsx` defines `VALID_APPS`, `APP_ORDER` and `ALL_APPS_VISIBLE` as three copies of
one list; the session-support list appears twice and one effect is dead code; similar per-app tables
live in `useDirectorySettings.ts` and `lib/api/usage.ts`.

**Design.** `config/appRegistry.ts`: per `AppId`, `{ order, capabilities, defaultDir,
settingsDirField }`; derive every list from it.

**AC.** [ ] Adding an app = one registry entry plus types. [ ] `App.tsx` < 550 lines; the dead effect
is gone.

### CCS-1211 · Break up the oversized provider form-field components

`refactor` · **P3** · M · `area:ui`

**Problem.** `OmoFormFields.tsx` (1,272 lines), `OpenCodeFormFields.tsx` (1,009),
`ClaudeFormFields.tsx` (995), `CodexFormFields.tsx` (903, no tests), `UnifiedSkillsPanel.tsx` (931),
`DeepLinkImportDialog.tsx` (820).

**Design.** Section components (auth, models, endpoints, advanced) and per-form state hooks, like
`forms/hooks/*`; start with Codex.

**AC.** [ ] Each file ≤ 450 lines. [ ] `CodexFormFields` coverage ≥ 60 %.

### CCS-1212 · Inbound key id as an explicit field, not a task-local

`refactor` · **P2** · S · `area:proxy`

**Problem.** `inbound_key_id` reaches the INSERT through a task-local scope
(`inbound_keys::sync_scope`, `current_key_id()`, used in `usage/logger.rs` and `writer.rs`). Any new
write path that skips the scope — backfill, replay, shadow rows (CCS-1010) — silently drops
attribution and budget seeding.

**Design.** `inbound_key_id: Option<String>` on `RequestLog`, bound explicitly; delete the
task-local.

**AC.** [ ] No key-id task-local remains. [ ] A test writes through `insert_request_log` directly
with a key and it is attributed.

### CCS-1213 · One pricing engine for routing, shadow and billing

`refactor` · **P2** · M · `area:usage` `area:proxy`

**Problem.** Three cost models: the Decimal calculator with cache tiers (`usage/calculator.rs`); f64
`ModelPrices` with input and output only (`routing/snapshot.rs`), used by `least_cost` and shadow; and
a prefix fallback that picks the shortest dated variant (so `gpt-4` may resolve to `gpt-4-32k`
prices). `least_cost` ignores cache discounts and misranks providers for cache-heavy agent traffic.

**Design.** Expose the calculator's resolved pricing on the snapshot; `least_cost` uses expected cost
per request with each provider's observed cache-hit ratio; delete `ModelPrices`.

**AC.** [ ] Shadow cost equals logged cost for the same usage. [ ] With cache-heavy usage,
`least_cost` picks the cheaper effective provider.

### CCS-1214 · Composite actions for duplicated workflow fragments

`refactor` · **P3** · M · `area:ci`

**Problem.** The Linux apt dependency list is copied five times and has already diverged (the 4.0
fallbacks exist only in `ci.yml` and `release.yml`); minisign key normalization is duplicated within
`release.yml`; pnpm setup and caching are repeated everywhere.

**Design.** `.github/actions/setup-linux-deps`, `setup-node-pnpm` and `prepare-tauri-key` composite
actions, SHA-pinned internally.

**AC.** [ ] Each apt package list exists once. [ ] actionlint and zizmor pass.

---

## 6. Features, UX & accessibility

### CCS-1301 · CLI parity: preview, history, revert, bind, sync, backup, MCP health

`feature` · **P1** · M · `area:cli`

**Problem.** The CLI companion (CCS-718, `cli/ops.rs`) has list, use, status, proxy, profile and
export only. Phase-2 features have no command-line surface.

**Design.** `use --dry-run` (`preview_switch`), `history [--app]`, `revert <id> [--before]`,
`bind <path> --app --provider --mode`, `sync push|pull|status`, `backup now|list`, `mcp health`; all
with `--json`.

**AC.** [ ] A golden-output test per command in `tests/cli_socket.rs`.

### CCS-1302 · Shell hook for per-directory providers

`feature` · **P2** · M · `area:cli` `area:providers`

**Problem.** Auto-switch (CCS-717) fires only after a session file appears, i.e. after that session
already started with the old provider (`services/project_providers.rs`), and the watcher runs a full
`scan_sessions()` every 20 s.

**Design.** `cc-switch hook zsh|bash|fish|pwsh` prints a `chpwd` / `PROMPT_COMMAND` snippet that
calls `cc-switch env --cwd "$PWD"` (per-shell environment, reusing CCS-1024's launcher env) or `use`
over IPC. Keep the watcher as a fallback with an incremental index read.

**AC.** [ ] After `cd` into a bound directory, the first session uses the bound provider.

### CCS-1303 · Dry run for every writer

`feature` · **P2** · M · `area:providers`

**Problem.** `dry_run::capture` is used only by `preview_switch`. Profile apply (which also silently
disables proxy takeover, `services/profile.rs`), team-bundle import, sync download, backup restore and
project binding cannot be previewed.

**Design.** A generic `preview(op)` command runs the operation inside `capture` against
`db.preview_clone()` and returns file diffs plus a database row diff; used by each review dialog.

**AC.** [ ] A profile-apply preview lists every file it would write and writes nothing.

### CCS-1304 · Grouped history entries; undo a whole operation

`feature` · **P2** · S · `area:providers`

**Problem.** A profile apply or team import over N apps creates N unrelated history entries with no
single undo.

**Design.** `group_id` on `SwitchHistoryEntry`; reverting a group reverts all entries in reverse
order under all relevant switch locks.

**AC.** [ ] A three-app profile apply is undone in one action with byte-identical files.

### CCS-1305 · Undo a switch from the toast, palette and mini switcher

`feature` · **P2** · M · `area:ui`

**Problem.** Revert exists only deep in Settings (`SwitchHistoryTimeline.tsx`); a mistaken switch
from the tray, palette or mini switcher has no quick undo.

**Design.** An "Undo" action on the success toast (8 s) calling revert of the latest entry; a palette
command "Undo last switch"; a mini-switcher entry.

**AC.** [ ] Switch → Undo calls revert with the latest id and invalidates the list and history.

### CCS-1306 · Store the routing explanation with each request

`feature` · **P2** · S · `area:proxy` `area:usage`

**Problem.** The decision journal is in memory, capped at 500 (`routing/decision.rs`); phase-2 §9
risk 4 asked for decisions "explained in the request log", but `proxy_request_logs` has no column for
it, so "why did yesterday's request go to B?" cannot be answered.

**Design.** A `routing_explanation TEXT` column (≤ 1 KB) or a side table keyed by trace id, written by
the batched writer; shown in the request-log detail.

**AC.** [ ] The explanation is visible for a request after a restart.

### CCS-1307 · Background quota polling; balance thresholds in routing

`feature` · **P2** · M · `area:proxy` `area:usage`

**Problem.** `QuotaRegistry::report` is called only from IPC commands (`commands/provider.rs`), so
with the window closed an exhausted plan is never noticed (CCS-714). Prepaid balances
(`services/balance/*`) are never used for routing.

**Design.** A proxy-owned poller (per-vendor interval, skipped while the provider is idle) feeding
`QuotaRegistry`; a "balance below $X → demote or block" policy; low-balance alert events.

**AC.** [ ] With no window open, a 100 % plan demotes the provider within one poll interval. [ ] A
balance under the threshold demotes the provider.

### CCS-1308 · Inbound keys: rate limits, expiry, app scoping, last used, rotation

`feature` · **P2** · M · `area:proxy`

**Problem.** `InboundKeyRecord` has name, budgets, model allowlist and enabled only; one LAN user can
saturate the shared limit registry, and keys never expire.

**Design.** Per-key `ProviderLimits` (RPM/TPM/concurrency) in `LimitRegistry` under `key:<id>`;
`expires_at`, `allowed_apps`, `last_used_at` (batched update); "rotate" keeps the old hash valid for N
minutes.

**AC.** [ ] A key with `rpm = 2` gets 429 on the third request in a minute. [ ] An expired key gets 401.

### CCS-1309 · Per-key usage in stats, filters and export

`feature` · **P2** · S · `area:usage`

**Problem.** `inbound_key_id` is stored but absent from `services/usage_stats/queries/*`,
`LogFilters` and the export columns; per-key usage exists only as today/month on the keys page.

**Design.** A key filter and per-key breakdown; an export column; a `key` label on cost and request
metrics, bounded by key count.

**AC.** [ ] The per-key breakdown matches a SQL sum. [ ] The CSV has an `inboundKey` column.

### CCS-1310 · Persist the shadow comparison report

`feature` · **P3** · S · `area:proxy`

**Problem.** The shadow store is in memory with 20 recent samples per candidate
(`routing/shadow.rs`); phase-2 §10 notes the report resets on restart, so long A/B experiments cannot
be judged.

**Design.** A `shadow_samples` table with a retention cap, written by the batched writer; the report
aggregates from SQL; CSV export.

**AC.** [ ] The report survives a restart. [ ] Retention prunes old samples.

### CCS-1311 · Shadow mirroring for streaming requests

`feature` · **P2** · M · `area:proxy`

**Problem.** `plan` returns `None` for streaming requests (`forwarder/shadow.rs`); Claude Code and
Codex stream almost everything, so shadow rarely fires.

**Design.** Mirror streams as non-streaming (`stream: false`) or consume the mirror SSE through the
codec's collector; compare against the text and usage gathered from the client stream.

**AC.** [ ] With a streaming client, samples are recorded and client TTFT is unaffected (extend the
existing latency test).

### CCS-1312 · Calibrate the `count_tokens` estimator from real usage

`feature` · **P3** · S · `area:proxy`

**Problem.** `token_estimate.rs` uses fixed chars-per-token tables; ±10 % is not guaranteed
(phase-2 §10, CCS-709), while `LimitRegistry` already learns an actual/estimate ratio per provider.

**Design.** A per-(provider, model family) EWMA of `usage.input_tokens / estimate`, shared with TPM;
apply it to estimates; report `x-cc-switch-token-count: estimated;ratio=…`.

**AC.** [ ] After 20 requests with a known ratio, the replay error is under 5 %.

### CCS-1313 · More Prometheus metrics (budgets, limits, shadow, keys)

`feature` · **P3** · S · `area:observability`

**Problem.** No gauges for budget spend vs limit, limit in-flight/queued/rejected, shadow similarity
or cost, quota demotions or inbound-key spend; users must poll IPC.

**Design.** `ccswitch_budget_spent_usd{scope,period}`, `ccswitch_budget_limit_usd`,
`ccswitch_provider_inflight`, `ccswitch_provider_queue_rejected_total`,
`ccswitch_inbound_key_spend_usd{key}`; validated with the existing exposition validator and promtool
(CCS-1412).

**AC.** [ ] Each family appears in the e2e scrape and validates.

### CCS-1314 · Fair, prioritized limit queue

`feature` · **P3** · S · `area:proxy`

**Problem.** `LimitRegistry::acquire` wakes every waiter with `notify_waiters` (`routing/limits.rs`):
not FIFO, and long requests can starve. There is no priority between interactive and background
traffic.

**Design.** A per-key FIFO ticket queue; optional priority classes set by routing rules
(`priority: low`).

**AC.** [ ] Ten queued requests are served in arrival order. [ ] Low priority never runs ahead of
high.

### CCS-1315 · Hot-reload body limit; keep router state across listener changes

`feature` · **P3** · M · `area:proxy` (conf: M)

**Problem.** `max_request_body_bytes` is captured once in `ProxyServer::new`, so changing it needs a
restart; changing the listen address rebuilds `ProxyServer` with a new `ProviderRouter`, dropping
breakers, cooldowns, limits, latency, round-robin state and the spend seed.

**Design.** Read the body limit from `ProxyState.config` per request; reuse the
`Arc<ProviderRouter>` across restarts.

**AC.** [ ] Changing the body limit applies without a restart. [ ] Changing the port keeps active
cooldowns.

### CCS-1316 · Capabilities learned per provider and persisted

`feature` · **P3** · S · `area:proxy` (conf: M)

**Problem.** `record_fetched` (`model_capabilities.rs`) stores runtime capabilities keyed by model id
only, in memory, uncapped. The same id can have different context windows on different gateways, and
everything is lost on restart.

**Design.** Key by (provider id, model) with a model-only fallback; persist to a small table with a
TTL; cap the size.

**AC.** [ ] Two providers with different windows for one id are routed by their own values. [ ]
Values survive a restart.

### CCS-1317 · Encrypted team bundles; pack downgrade guard; pack script updates

`feature` · **P3** · M · `area:bundles` (conf: M)

**Problem.** Bundles exported with secrets are signed but not encrypted (`services/team_bundle.rs`);
pack install does not refuse a downgrade although it computes `installed_version`
(`services/packs/mod.rs`); a usage script attached from a pack loses its provenance, so pack updates
never reach it.

**Design.** A passphrase (or age) envelope for bundles with secrets; confirm before installing a lower
version; store `pack_id@version` on attached scripts and offer "update attached scripts".

**AC.** [ ] A bundle with secrets is unreadable without the passphrase. [ ] A downgrade asks first.
[ ] A pack update reaches attached scripts.

### CCS-1318 · Complete backups: keychain keys and `settings.json`

`feature` · **P2** · M · `area:data` (conf: M)

**Problem.** With keychain storage on, database backups and the encrypted remote backup
(`services/backup_schedule.rs`) contain only `keyring:` references, so restoring on a new machine —
or after a provider was deleted — loses the keys. `settings.json` (project bindings, trusted keys,
sync configuration, current providers) is backed up nowhere.

**Design.** Remote backups (always encrypted) resolve provider keys; a "full export" archive with the
database, `settings.json` minus sync secrets, the switch-history index and packs; on restore, report
unresolved references and offer to re-enter keys.

**AC.** [ ] Restoring a remote backup into an empty profile with an empty keychain gives working keys
and the project bindings back.

### CCS-1319 · Health dashboard: sort, filter, switch to provider, CSV

`feature` · **P2** · M · `area:ui`

**Problem.** `ProviderHealthDashboard.tsx` offers an app filter, "Test all" and breaker reset only —
no sorting, no state filter, no "use this provider", no export — although all data arrives in one
call.

**Design.** Sortable headers with `aria-sort` (latency, TTFT, error rate); state filter chips (open,
half-open, cooldown); a row action "Use this provider" through `confirmSwitch`; "Copy as CSV"; sort
persisted locally.

**AC.** [ ] Tests for sort order and `aria-sort`, the filter, the switch action going through the
preview gate, and CSV content.

### CCS-1320 · Batch actions on the provider list

`feature` · **P3** · M · `area:ui`

**Problem.** Sessions have batch selection (`SessionBatchBar.tsx`, `useSessionSelection.ts`);
providers — which bundles, health and routing now act on — can only be managed one at a time.

**Design.** Selection mode in `ProviderList` with Delete, Test endpoints (batched, as the dashboard
does) and "Add to team bundle" (pre-fills the bundle selection).

**AC.** [ ] Selecting 3 → Delete asks once and deletes 3. [ ] "Add to bundle" opens Team bundles with
the 3 checked.

### CCS-1321 · Mini switcher: keyboard pinning without nested buttons

`a11y` · **P2** · S · `area:ui` `area:a11y`

**Problem.** `MiniSwitcher.tsx` renders a pin `<button>` inside a cmdk option (`role="option"`):
nested interactive content, unreachable by arrow-key navigation. The mini window is not in the axe
suite.

**Design.** Remove the inner button; pin the highlighted item with Ctrl/Cmd+P (hint in the footer);
expose pinned state as text; add the view to `tests/a11y/views.a11y.test.tsx`.

**AC.** [ ] axe reports no serious issues on the mini switcher. [ ] A keyboard test pins an entry.

### CCS-1322 · Shared segmented control that exposes its selection

`a11y` · **P2** · S · `area:ui` `area:a11y`

**Problem.** `ThemeButton` (`ThemeSettings.tsx`, used for theme, density and font size),
`SkillSyncMethodSettings.tsx` and `SkillStorageLocationSettings.tsx` show selection visually only;
`LanguageSettings.tsx` already sets `aria-pressed`.

**Design.** A shared `SegmentedControl` (radiogroup with roving tabindex, or toggle buttons with
`aria-pressed`); migrate all four.

**AC.** [ ] The selected option exposes `aria-checked`/`aria-pressed`. [ ] Arrow keys move the
selection.

### CCS-1323 · Unique labels and real meters in the health dashboard and routing panel

`a11y` · **P2** · S · `area:ui` `area:a11y`

**Problem.** Every health row's reset button is labelled "Reset"; budget bars and state chips are
colour-only with no progressbar semantics; `BudgetProgress.tsx` puts `aria-label` on a role-less
div; rule rows reuse identical labels ("Name", "Move up") in `RulesEditor.tsx`.

**Design.** Include the provider or rule in labels (`resetFor`, "rule {n}: …"); a shared `<Meter>`
with `role="progressbar"` and text; `role="group"` with a label for the budget grid.

**AC.** [ ] axe passes on a health view with data. [ ] Reset button names are unique.

---

## 7. Tests, CI, DX & docs

### CCS-1401 · Fix the six flaky tests at their root cause

`test` · **P1** · S · `area:tests`

**Problem.** Six tests fail intermittently under load; each has an identified cause:

- `GrokBuildProviderForm` "maps Chat Completions presets": `user.type` into a form that
  re-serializes TOML per keystroke (CCS-1106) can exceed the timeout, and the `onSubmit` assertion is
  synchronous after an async submit.
- `CommonConfigNotice` cancel: the Cancel query also matches the form's own Cancel until Radix hides
  outside content in a passive effect.
- `SessionManagerPage` delete: the success toast fires after `await invalidateQueries`, but the
  assertion is synchronous.
- `WebdavSyncSection` save: the toast follows `await api.test`; the assertion is synchronous after a
  `waitFor` on the call.
- a11y `skillsDiscovery`: three commands have no MSW handler, so real network requests run, and a
  fixed 300 ms sleep precedes axe.
- `SettingsDialog` "loads default settings": the input exists with `""` while eight IPC calls are in
  flight; the value is asserted synchronously.

**Design.** `paste` / `fireEvent.change` plus `waitFor` on submit; `within(dialog)` queries; assert
toasts inside `waitFor` (and toast before awaiting the refetch in the product); add the missing
handlers and wait for the spinner to disappear instead of sleeping; `waitFor(() =>
expect(input).toHaveValue(…))`.

**AC.** [ ] Each test passes 200/200 under `vitest --repeat` with 16 threads next to a CPU-stress
process.

### CCS-1402 · Test harness fails on unmocked IPC; global async timeouts

`test` · **P1** · S · `area:tests`

**Problem.** `setupTests.ts` uses `onUnhandledRequest: "warn"`, so unmocked IPC becomes real network
calls with network-dependent timing; there is no global `asyncUtilTimeout` or `testTimeout`, and
tests compensate with ad-hoc timeouts.

**Design.** A catch-all handler for `http://tauri.local/*` that throws `unmocked IPC: <cmd>`;
`onUnhandledRequest: "error"`; `asyncUtilTimeout: 3000`, `testTimeout: 15000`; a lint rule against
synchronous toast assertions right after `waitFor` on another condition.

**AC.** [ ] The full suite makes zero real network requests (asserted by an msw listener).

### CCS-1403 · Routing feature-combination e2e and header property tests

`test` · **P1** · M · `area:proxy`

**Problem.** Each routing feature has its own tests (`routing/e2e_tests.rs`, `provider_router.rs`),
but not their combinations: rule + budget + cooldown + limit + split on one request; the limit permit
held across a stream and released on client abort; accounting with logging off (CCS-902);
`count_tokens` side effects (CCS-1001); provider-delete cleanup (CCS-1003).

**Design.** A table-driven harness over the mock upstream (reuse `routing/e2e_tests.rs::Harness`);
`proptest` for `rate_limit_cooldown` and `exhausted_window`.

**AC.** [ ] ~10 new e2e cases green in CI. [ ] Property tests for both header parsers.

### CCS-1404 · Auto-switch watcher, tray and hotkey tests in a mock Tauri runtime

`test` · **P1** · M · `area:tests`

**Problem.** Phase-2 §10: the CCS-717 watcher pass that performs the switch has no automated test,
and the tray, global hotkey and mini switcher (CCS-728/729) are unit-tested only.

**Design.** Extract `watch_tick(clock, scanner)` from `services/project_providers.rs` and test
`auto_switch_pass` against a temporary home with fake sessions (deepest binding wins, sessions before
`since` ignored, deleted provider does not panic, current provider not re-switched). Use
`tauri::test::mock_builder()` to dispatch tray menu events and assert the database, history, tray
rebuild and rollback on failure. Run a hotkey-registration smoke test in nightly e2e.

**AC.** [ ] The watcher test fails if the switch call is removed. [ ] A tray-menu event test
switches the provider. [ ] Runs in CI on Linux.

### CCS-1405 · Seam tests across sync, import, switch and revert

`test` · **P1** · M · `area:tests`

**Problem.** The data-seam bugs in §3 (CCS-905, 906, 1015, 1017, 1018) have no tests because each
feature was tested alone.

**Design.** `tests/seams.rs` with a two-database harness on the in-memory transport
(`services/sync_engine.rs`).

**AC.** [ ] Each listed bug has a regression test that failed before its fix.

### CCS-1406 · Component tests for untested phase-2 UI and large components

`test` · **P2** · M · `area:tests`

**Problem.** No test references `SwitchHistoryTimeline`, `ProjectBindingsSection`,
`SwitchPreviewDialog`, `SwitchPreviewHost`, `RoutingPanel`, `StrategyPanel` or `useAppEventBridge`,
nor `CodexFormFields`, `UniversalProviderFormModal`, `DailyMemoryPanel`, `SessionDetail`,
`SubscriptionQuotaFooter`, `ProviderActions` or `useToolLifecycle`.

**Design.** MSW-backed tests: history list, revert and diff; binding create/delete; preview states
and the host lifecycle (CCS-1035); event-bridge invalidations (CCS-1031); smoke plus key interactions
for the large components.

**AC.** [ ] Each listed file is referenced by a test. [ ] Frontend coverage rises by ≥ 3 points.

### CCS-1407 · End-to-end scenarios for phase-2 features, with axe in the real WebView

`test` · **P1** · L · `area:tests`

**Problem.** `e2e/smoke.test.mjs` has 11 scenarios (first run, cold start, add/edit/switch, proxy,
MCP, settings, export/import, sessions, dark mode). Nothing covers routing rules, inbound keys
(401 vs 200 through the proxy), team-bundle import and signature rejection, budgets, session
trash/restore, the CLI, the palette, preview and revert, the health dashboard or onboarding; phase-2
§10 lists CCS-725/730 as component-tested only. `color-contrast` is disabled in jsdom.

**Design.** tauri-driver scenarios: proxy calls with and without a key; signed and tampered bundle
fixtures; trash and restore a seeded session; `cc-switch list|use|status` against the temporary home
while the UI runs; Ctrl+K switch; preview → confirm → history → revert; dashboard breaker reset; a
routing rule with its preview; an axe pass inside the WebView.

**AC.** [ ] ≥ 10 new scenarios pass on Linux and Windows within the existing time budget.

### CCS-1408 · E2E isolation, condition waits, smoke-test the release artifacts

`test` · **P2** · M · `area:tests` `area:release`

**Problem.** All e2e cases share one app session, so one failure cascades; waits are fixed sleeps;
the gate tests the debug build, never the LTO/stripped release artifacts; the macOS start check greps
Chinese log strings (`e2e.yml`), which breaks when a log line is translated.

**Design.** One home directory and app session per test group; condition polling; screenshot and DOM
dump on failure; each release leg runs the packaged binary in CLI mode (`--version` / `status`); a
structured `CC_SWITCH_READY` readiness marker.

**AC.** [ ] Each release leg runs its built artifact. [ ] No CJK string matching in e2e checks.

### CCS-1409 · Fuzz and property tests for parsers and merge

`test` · **P2** · M · `area:tests`

**Problem.** There is no `fuzz/` directory and no proptest or fast-check dependency, while untrusted
input reaches the SSE aggregators and codecs, deep links, bundle and pack decoding, the sync merge
with tombstones, TOML/JSON5 live configs and inbound HTTP bodies.

**Design.** `cargo-fuzz` targets for the SSE parser, deep link, bundle decode and Codex TOML merge,
run nightly for 5 minutes each with a stored corpus; proptest for codec round trips and the sync merge
(commutative, idempotent, tombstones never resurrect); fast-check for `compareVersions` against
node-semver.

**AC.** [ ] The nightly fuzz job runs. [ ] Any crash becomes a minimized regression test.

### CCS-1410 · Migration upgrade tests from shipped databases

`test` · **P1** · S · `area:data`

**Problem.** `database/schema/tests.rs` has step tests for several migrations but not v15→16 or
v18→19, and no fixture database from a shipped release (3.17.0 is schema v13) migrated to v20 with
assertions on the data.

**Design.** Commit seeded SQLite fixtures from 3.16.x and 3.17.0; migrate each to the current schema;
assert row counts, key fields and the pre-migration backup; add the two missing step tests.

**AC.** [ ] The fixture upgrade test passes and fails if any migration step is removed.

### CCS-1411 · Run ignored tests nightly; monthly mutation report

`test` · **P3** · S · `area:tests`

**Problem.** The ignored keychain test, the S3 tests and the `bench_10k_sessions` acceptance
benchmark run in no workflow; there is no mutation testing on core logic.

**Design.** Nightly: S3 tests against a MinIO service container and the benchmark in release mode
with a threshold. Monthly: `cargo-mutants` on the proxy codecs and `sync_merge` as a report (not a
gate).

**AC.** [ ] A nightly job runs them with `--ignored`. [ ] The mutation report is uploaded as an
artifact.

### CCS-1412 · Run `promtool` on `/metrics` output in CI

`ci` · **P2** · S · `area:observability`

**Problem.** Phase-2 §10 (CCS-707): the exposition format is checked only by an in-repo validator;
`promtool` was never run.

**Design.** A test writes sample `/metrics` output (including more models than the label cap) to
`target/metrics.prom`; a CI step downloads a SHA-pinned `promtool` and runs
`promtool check metrics`.

**AC.** [ ] The step fails on a deliberately malformed label and passes on main.

### CCS-1413 · Aggregate required checks; e2e follows the changes filter

`ci` · **P1** · S · `area:ci`

**Problem.** Branch protection must list matrix job names one by one, so renaming an OS silently drops
a check; `e2e.yml` filters paths at the workflow level, so requiring its Linux job leaves docs-only
PRs pending forever.

**Design.** A `ci-ok` job with `needs:` on every CI job and `if: always()` that fails on any failure or
cancellation; move the Linux UI e2e job behind the `changes` output (or give `e2e.yml` the same
`changes` job).

**AC.** [ ] Branch protection requires only `ci-ok` (and `e2e-ok`). [ ] A docs-only PR merges with no
pending checks.

### CCS-1414 · Fix CI caches

`ci` · **P2** · S · `area:ci`

**Problem.** The release restores an arch-specific pnpm key that nothing saves, so every release is a
cache miss; e2e caches `target/` and `tauri-driver` keyed only on `Cargo.lock`, so an exact hit never
re-saves and the cache drifts stale; e2e has no pnpm cache, and macOS e2e no cargo cache.

**Design.** One pnpm key format across workflows; `Swatinem/rust-cache` with
`save-if: github.ref == 'refs/heads/main'` in e2e; `tauri-driver` cached under a versioned key.

**AC.** [ ] The release log shows a pnpm cache hit. [ ] A second e2e run on main restores a cache
saved by the previous commit.

### CCS-1415 · Run vitest once per PR

`ci` · **P2** · S · `area:ci`

**Problem.** `ci.yml` runs `pnpm test:unit` and `frontend-report.yml` runs `pnpm test:coverage` on the
same PRs — two full runs of ~1,086 tests and two renderer builds.

**Design.** Run `test:coverage` once in CI, upload `coverage/` and `dist/bundle-report.json`, and let
the report workflow only render the comment (`workflow_run` or a dependent job).

**AC.** [ ] One vitest invocation per PR. [ ] The sticky comment still shows deltas.

### CCS-1416 · Backend CI: OS-independent steps once; nextest with retries and partitions

`ci` · **P2** · M · `area:ci`

**Problem.** `cargo fmt`, the grep guards and the IPC-type check run on all three OSes, and the IPC
tests run twice; no nextest, partitioning, flaky retry or JUnit output; ~290 `#[serial]` tests
serialize execution; no job timeouts.

**Design.** A Linux-only `backend-static` job; `cargo nextest run --profile ci` with
`.config/nextest.toml` (`retries = 2`, flaky reporting, JUnit, `slow-timeout`) and
`--partition count:N/2` on Linux; timeouts on every job.

**AC.** [ ] Backend wall time drops measurably (before/after recorded). [ ] A flaky test is reported
as FLAKY instead of failing the run.

### CCS-1417 · Verify the declared MSRV

`ci` · **P2** · S · `area:ci` (conf: M)

**Problem.** `Cargo.toml` declares `rust-version = "1.85.0"`, but every job builds with 1.95
(`rust-toolchain.toml`); CONTRIBUTING and the READMEs advertise "Rust 1.85+". Dependency bumps may
already need newer rustc.

**Design.** Either bump `rust-version` to the pinned toolchain and fix the docs, or add a weekly
`cargo +1.85.0 check --locked` job.

**AC.** [ ] The declared MSRV is checked by CI or equals the pinned toolchain; docs match.

### CCS-1418 · One `pnpm gate` that mirrors CI

`dx` · **P1** · S · `area:dx`

**Problem.** CONTRIBUTING lists only some checks (no lint, `check:i18n`, `check:toolchain`,
`check:docs`, `check:comments`, bundle budget, the shell guards or `cargo deny`; clippy without
`-D warnings --all-targets`). The full gate takes ~40 minutes, and small machines must pass vitest
worker flags by hand (`--maxWorkers=2` needs `--minWorkers=1`).

**Design.** `scripts/gate.mjs` (`pnpm gate`) with `--fast`, `--rust`, `--web` and a timing summary,
mirroring `ci.yml` step for step; `vitest.config.ts` reads `VITEST_MAX_WORKERS`; CONTRIBUTING and the
PR template point at it.

**AC.** [ ] `pnpm gate --fast` runs in < 5 minutes. [ ] A test checks that every `ci.yml` `run:`
command appears in the gate.

### CCS-1419 · Lint and format tests, scripts and e2e

`dx` · **P2** · S · `area:dx`

**Problem.** `lint`, `format` and `format:check` target `src/**` only; `tests/`, `scripts/*.mjs`,
`e2e/` and the build configs are never linted or formatted, though `tsconfig.json` type-checks tests.

**Design.** Widen the globs to `{src,tests,scripts,e2e}/**` plus configs; a Node-globals override for
scripts and e2e; reformat once in a dedicated commit.

**AC.** [ ] `pnpm lint` and `pnpm format:check` cover tests, scripts and e2e; CI is green.

### CCS-1420 · Tested check scripts; ratchets that go both ways

`dx` · **P2** · S · `area:dx`

**Problem.** Only 5 scripts have tests; `check-i18n.mjs` (422 lines), `check-toolchain.mjs`,
`ipc-types.mjs`, `check-bundle-budget.mjs` and the four shell guards have none.
`check-block-on.sh` only fails above a hard-coded baseline, so removed call sites never lower it.

**Design.** Fixture tests for the `.mjs` scripts; rewrite the guards as one tested Node script; fail
when the count is below the baseline too ("lower the baseline to N").

**AC.** [ ] Each check script has a passing and a failing fixture. [ ] Reducing `block_on` usage forces
a baseline update.

### CCS-1421 · Faster Rust builds

`dx` · **P2** · M · `area:dx` (conf: M)

**Problem.** `src-tauri/tests` has 15 integration-test files, each linked as a separate binary
against the whole crate; `crate-type = ["staticlib", "cdylib", "rlib"]` builds mobile-only artifacts
on every desktop build and test; no linker or split-debuginfo configuration.

**Design.** Consolidate into `tests/it/main.rs` with modules; drop `staticlib`/`cdylib` unless mobile
is planned; an opt-in `.cargo/config.toml.example` with mold/lld and `split-debuginfo = "unpacked"`.

**AC.** [ ] Warm `cargo test --no-run` is ≥ 25 % faster (before/after recorded).

### CCS-1422 · Remove the dead JSX (CCS-812) and ban commented-out code

`dx` · **P3** · S · `area:ui`

**Problem.** `CodexConfigSections.tsx` still holds the commented-out JSX block left from CCS-812
(phase-2 §10); nothing prevents new commented-out code.

**Design.** Delete the block (maintainer action, per phase 2); add an error-level
"no commented-out code" ESLint rule (e.g. `sonarjs/no-commented-code`).

**AC.** [ ] The rule flags a reintroduced commented JSX block.

### CCS-1423 · CONTRIBUTING matches the repository

`docs` · **P1** · S · `area:docs`

**Problem.** CONTRIBUTING points to `src/locales/{en,zh,ja}/translation.json`, which does not exist
(locales are `src/i18n/locales/{en,zh,zh-TW,ja,de}.json` plus `src/i18n/features/`); it says
"three languages" in one place and "four locale files" in another (there are five); it advertises
Rust 1.85+; its PR checklist omits lint, tests, the i18n check and `cargo test`.

**Design.** Fix paths, locale count (and how to add feature-locale copy), toolchain, and point at
`pnpm gate`; `check-docs.mjs` verifies that paths mentioned in CONTRIBUTING exist.

**AC.** [ ] Every path in CONTRIBUTING resolves. [ ] The English and Chinese sections match.

### CCS-1424 · README toolchain versions checked

`docs` · **P2** · S · `area:docs`

**Problem.** All four READMEs say "Node.js 18+, pnpm 8+, Rust 1.85+", while `package.json` requires
Node ≥ 22.12 and pnpm 10.

**Design.** Correct the versions and link to CONTRIBUTING; `check-toolchain.mjs` compares README
versions with `.nvmrc` and `package.json`.

**AC.** [ ] `pnpm check:toolchain` fails when a README's Node version is stale.

### CCS-1425 · User manual for phase-2 features

`docs` · **P1** · L · `area:docs`

**Problem.** The 26-page manual (`docs/user-manual/en`) never mentions inbound keys, team bundles,
budgets, OTLP, update channels, the CLI, auto-switch or per-project providers; routing rules get one
line. `check-docs.mjs` checks only that en/zh/ja have the same files.

**Design.** New or updated pages in en/zh/ja: routing rules, aliases, strategies, retries and limits
(CCS-702–706); budgets and quotas (CCS-701, 714); inbound keys and LAN sharing (CCS-711); metrics and
OpenTelemetry (CCS-707/708); per-project providers and auto-switch (CCS-717); team bundles and packs
(CCS-723/735); the CLI (CCS-718); tray, hotkey and command palette (CCS-725/729); trash and restore
(CCS-722); update channels (CCS-801). A feature-to-page map that `check-docs` enforces.

**AC.** [ ] Every listed ticket maps to an existing page in all three languages, enforced by
`check:docs`.

### CCS-1426 · CHANGELOG, SECURITY and install-verification docs

`docs` · **P2** · S · `area:docs`

**Problem.** CHANGELOG's newest entry is 3.17.0 and mentions no phase-2 work (schema v13 → v20
unreleased); SECURITY.md supports "Latest 3.x" only; the installation page does not explain
`SHA256SUMS`, `gh attestation verify`, the beta channel or unsigned Windows builds and SmartScreen.

**Design.** An `## [Unreleased]` section (or have `release:notes --scaffold` draft it); update the
SECURITY support table; "Verify your download" and "Release channels" sections in the installation
guide, in all three languages.

**AC.** [ ] The version check (CCS-1041) requires a matching CHANGELOG heading. [ ] The installation
page shows the verification commands.

### CCS-1427 · Provenance attested in the build jobs; channel manifests covered

`release` · **P2** · M · `area:release` (conf: M)

**Problem.** `attest-build-provenance` runs in a separate job over files re-downloaded from the
published release, so attestations name that job, not the build; the `updater` release's
`latest.json`/`beta.json` — what clients actually fetch — are in neither `SHA256SUMS` nor any
attestation.

**Design.** Attest in each matrix leg right after its assets are prepared; attest the channel
manifests in `assemble-latest-json`; keep the final `gh attestation verify` sweep.

**AC.** [ ] `gh attestation verify` passes for the channel manifests. [ ] Each asset's attestation
names its matrix build job.

---

## 8. Dependencies

```
CCS-926 (release dry run) ──► verifies CCS-923, 924, 925, 1040, 1041, 1042, 1043, 1427
CCS-902 (accounting with logging off) ──► CCS-1007 (reservations), CCS-1010 (shadow spend)
CCS-1213 (one pricing engine) ──► CCS-1010, CCS-1312
CCS-1201 (post-switch hook) ──► CCS-1015 (revert), CCS-1016 (history sources), CCS-1305 (undo)
CCS-1016 ──► CCS-1304 (grouped history) ──► CCS-1305
CCS-905 + CCS-909 (device-local columns/keys) ──► CCS-1405 (seam tests)
CCS-907 (redaction) ──► CCS-1047 (diagnostics bundle shares the redactor)
CCS-1212 (explicit key id) ──► CCS-1309 (per-key stats), CCS-1308 (key limits)
CCS-1101 ──► CCS-1103 (budget formula first, then the copy move)
CCS-1402 (fail on unmocked IPC) ──► CCS-1401, CCS-1406
CCS-1418 (pnpm gate) ──► CCS-1423 (CONTRIBUTING points at it)
CCS-1303 (dry run for every writer) ──► uses CCS-907's redacted diffs
```

## 9. Suggested sprint plan

| Sprint | Theme                          | Tickets                                                                                       |
| ------ | ------------------------------ | --------------------------------------------------------------------------------------------- |
| 1      | Stop the bleeding              | CCS-901, 902, 903, 904, 905, 906, 909, 1014, 1401, 1402                                       |
| 2      | Release can ship               | CCS-923, 924, 925, 926, 918, 919, 1040, 1041, 1042, 1043, 1044, 922                           |
| 3      | Secrets & LAN                  | CCS-907, 908, 910, 911, 912, 913, 917, 914, 915, 916                                          |
| 4      | One switch pipeline            | CCS-1201, 1015, 1016, 1017, 1018, 1019, 1020, 1405, 1404                                      |
| 5      | Proxy correctness              | CCS-1001–1006, 1213, 1010, 1403                                                               |
| 6      | Startup headroom & UI state    | CCS-1101, 1102, 1104, 1025, 1026, 1027, 1028, 1029, 1031, 1037                                |
| 7      | Observability & DX             | CCS-1045, 1046, 1047, 1412, 1413, 1418, 1423, 1410                                            |
| 8      | CLI & undo                     | CCS-1301, 1302, 1303, 1304, 1305, 1022, 1023, 1024                                            |
| 9      | Keys, quotas & routing insight | CCS-1212, 1308, 1309, 1307, 1306, 1007, 1011, 1012                                            |
| 10+    | Remaining P2/P3                | refactors (12xx), CCS-1103/1105, shadow/metrics features, a11y, CI speed-ups, docs (CCS-1425) |

## 10. Risks & open questions

1. **Logging off vs accounting (CCS-902).** Pricing in memory without persisting changes what
   "logging off" means; some users turn it off for privacy. Decide whether in-memory accounting is
   acceptable, or whether logging becomes mandatory while budgets exist.
2. **Device-local columns (CCS-905/909)** change the merge row hash; the first sync after the upgrade
   must not report every provider as conflicting. Ship a one-time re-hash on upgrade.
3. **Revert through the switch pipeline (CCS-1015)** changes "byte-identical revert" (a CCS-715 AC):
   backfill and MCP re-projection mean a revert restores the provider, not necessarily the exact
   bytes. Decide which guarantee the UI promises. _Decided:_ when the live files are still as the
   entry left them, the restored files are byte-identical (the CCS-715 AC still holds for that
   case); when they changed since, the revert warns and restores the provider of that point
   through the normal switch path. The timeline's confirm text and result toast say which one
   happened (`RevertResult.byteIdentical`).
4. **Encrypting history and backup blobs (CCS-907)** ties them to the OS keychain; losing the keychain
   loses history. Offer an export with a passphrase.
5. **Startup budget (CCS-1101/1103).** Dropping the English fallback assumes `check:i18n` parity
   always holds; the lazy safety net must be tested, or a missing key shows a raw key at startup.
6. **Release dry run (CCS-926)** needs `id-token` and `attestations: write` on PR workflows from
   forks — run it only on the main repository's branches, or on manual dispatch.
7. **TLS for LAN binds (CCS-912)** adds certificate management to a desktop app; it may be better as
   documentation for a reverse proxy. Decide before building it.
8. **Windows signing identity** is still the open decision from phase 2 (§9 there); CCS-926 can
   verify everything else first.

## 11. Implementation status

Every ticket above has landed on the development branch with tests and passed the full gate
(typecheck, lint, format, i18n, docs, toolchain, unit tests, startup-bundle budget, rustfmt, clippy
`-D warnings`, the full Rust suite, the guard scripts and the generated-IPC check). The database
schema is now **v24**. Startup JS is **0.69 MB** of the 1.20 MB budget (it was 1.19 MB). Frontend line
coverage went from 71.0 % to 76.5 %.

Decisions taken where §10 left a question open:

- **Logging off (CCS-902):** requests are priced and accounted in memory whether or not logging is on;
  only storing the row depends on the setting.
- **Revert (CCS-1015):** revert goes through the switch pipeline. When the live files are unchanged
  since the entry, the restored files are byte-identical; otherwise it warns and restores the provider
  of that point.
- **LAN TLS (CCS-912):** no certificate generator is among the dependencies, so TLS is a documented
  reverse-proxy setup (proxy guide, en/zh/ja) rather than built in.
- **Keychain-held history (CCS-907):** the encrypted full backup (CCS-1318) carries decrypted history,
  so history survives a lost keychain.

The table lists only tickets met differently from the text, partly, or verifiable only on GitHub.

| Ticket                                         | Status              | Notes                                                                                                                                                                                                            |
| ---------------------------------------------- | ------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| CCS-912                                        | Done, deviation     | Body deadline, connection caps, auth backoff and identical 401s are built; TLS is a documented reverse proxy (see above).                                                                                        |
| CCS-913                                        | Done                | The queue is bounded and drops are counted; RSS over 100k requests was not measured.                                                                                                                             |
| CCS-1012, CCS-1010                             | Done                | Shadow spend survives the rollup in a separate table that dashboards never read.                                                                                                                                 |
| CCS-1108                                       | Done, partial       | Counters are atomics, rule regexes are compiled into the snapshot, metrics are sharded; error paths still take the status write lock, and "no lock in the top 10 of a profile" is not checked by a test.         |
| CCS-1404                                       | Done                | The hotkey smoke test runs only in the nightly workflow.                                                                                                                                                         |
| CCS-1409, CCS-1411                             | Written, unverified | Fuzz, MinIO, mutation and release-mode benchmark jobs live in `nightly.yml` and have not run on GitHub yet; tool versions there may need a fix-up on the first run.                                              |
| CCS-1410                                       | Done, deviation     | Upgrade fixtures are generated from the schema code of the shipped v3.16.5 and v3.17.0 commits, not taken from real user databases.                                                                              |
| CCS-1412                                       | Written, unverified | `promtool check metrics` runs in CI only; it was never run locally.                                                                                                                                              |
| CCS-1416, CCS-1414, CCS-1413                   | Written, unverified | nextest partitions and retries, cache keys and the `ci-ok` / `e2e-ok` aggregators need a GitHub run; branch protection must be switched to the aggregators by hand.                                              |
| CCS-1407                                       | Written, unverified | 21 new tauri-driver steps (proxy keys, bundles, trash, CLI, palette → preview → undo, dashboard, routing, axe with contrast) are linted and syntax-checked; the first CI run may surface real contrast issues.   |
| CCS-1421                                       | Partial             | Integration tests are consolidated and mobile crate types dropped; warm `cargo test --no-run` CPU time fell ~18 %, short of the 25 % target.                                                                     |
| CCS-1422                                       | Partial             | The no-commented-out-code rule is in place; the commented-out blocks in `CodexConfigSections.tsx` (JSX, imports, hooks) are exempted by content hash and left for a maintainer.                                  |
| CCS-923–926, CCS-1040–1043, CCS-1427, CCS-1109 | Written, unverified | Release and dry-run workflow logic is unit-tested and linted (actionlint, zizmor); a real tag or a dry-run dispatch is the first end-to-end run. Windows signing still needs the organisation identity decision. |

Behaviour changes worth noting in release notes: an inbound key over budget gets **429** with
`retry-after` (was 403); the metrics `model` label is the model sent upstream; session-log rows no
longer count toward app or global budgets on restart; MCP servers imported by deep link or team
bundle are written into CLI configs only after approval; team bundles with secrets and new sync
remotes require a passphrase (with an explicit opt-out for sync).
