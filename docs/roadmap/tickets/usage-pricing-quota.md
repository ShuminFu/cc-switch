# Usage, pricing and quota (USE-xx)

Out of scope here (already in the main roadmap): splitting `usage_stats.rs` (REF-25), the pricing seed and numeric costs (REF-05), budgets (FEAT-01), declarative quota adapters (FEAT-15), and the Grok usage parser (FEAT-11).
Line references are against `613fef7`.

**Accuracy before polish.** USE-01..04 and USE-08 change reported spend numbers. Ship them together with a release-notes entry, plus a "Recalculate history" action (USE-10) so users can rebuild old totals.

---

### USE-01 · ✅ Done · Claude parser keeps the first partial snapshot of a message
**Type** fix · **P1** · **M** · `services/session_usage.rs:~204, 328–330, 480`
- **Problem:** Claude Code writes several lines per `message.id`. When a 60 s sync pass sees the early `message_start` (output=1) and the final line arrives in the next pass, `INSERT OR IGNORE` keeps the snapshot. With the proxy off, output is undercounted. With the proxy on, the fingerprint mismatch double-counts the request.
- **Steps:** `ON CONFLICT(request_id) DO UPDATE`, keeping the row with the larger `output_tokens` or the one that has `stop_reason`. Alternatively, defer ids that have no `stop_reason` to the next pass.
- **AC:** with one message split across two syncs, there is one row holding the final tokens.

### USE-02 · ✅ Done · A half-written last line is skipped forever (Claude, Codex)
**Type** fix · **P1** · **S** · `session_usage.rs:~207–227, 372`; `session_usage_codex.rs:~422–450, 589`
- **Problem:** `line_offset` is advanced before the line is parsed, so a line caught mid-write is never parsed again. For Codex, the lost cumulative delta also corrupts the next diff.
- **Steps:** advance the saved offset only past lines that end in `\n` and parse successfully. Moving to byte offsets is USE-06.
- **AC:** truncate the last line, then complete it, and the event is imported exactly once.

### USE-03 · ✅ Done · Gemini and OpenCode re-import usage that was already rolled up and pruned, so it is counted twice
**Type** fix · **P0** · **M** · `session_usage_gemini.rs:~134–208, 302`; `session_usage_opencode.rs:~110–118, 396`; `dao/usage_rollup.rs:~180–187`
- **Problem:** resuming an old session re-inserts messages whose detail rows were pruned. The next rollup then adds them on top of the existing totals.
- **Steps:**
  1. Keep a per-file or per-session high-water mark in `session_log_sync`.
  2. Refuse session rows with `created_at` before the latest rollup cutoff.
- **AC:** resuming a 40-day-old session after a prune leaves the old days' totals unchanged.

### USE-04 · ✅ Done · Backfill double-charges cached input for `grokbuild`
**Type** fix · **P1** · **S** · `usage_stats.rs:~1821`; `proxy/usage/calculator.rs:~62`; `sql_helpers.rs:~19`
- **Steps:** add one shared `CACHE_INCLUSIVE_APP_TYPES` (or a helper function) and use it in all three places.
- **AC:** repricing a grokbuild row with TOTAL semantics gives the same result as `calculate_for_app`.

### USE-05 · ✅ Done · Usage commands are synchronous and run on the main thread
**Type** perf · **P1** · **M** · `commands/usage.rs:~11–330`
- **Steps:**
  1. Make the commands `async` and move their bodies into `spawn_blocking`.
  2. Give dashboard reads a read-only connection (after REF-04 enables WAL).
- **AC:** with 500k rows, a dashboard refresh never stalls the main thread for more than 50 ms.

### USE-06 · ✅ Done · Session scanning reads O(total bytes) every 60 s
> Step 2, skipping files whose mtime hasn't changed, was already in `sync_single_file`. Step 4 is new: `prune_missing_sync_rows` runs after every Claude sync and deletes `session_log_sync` rows for absolute paths that no longer exist; non-file keys such as `sqlite:` are left alone. Unit-tested. Step 3: the usage sync loop now shares the SESS-08 watcher (`watcher::changes()` Notify) — file changes trigger a sync (coalesced to one per 5 s) and the poll drops to a 5-minute fallback while the watcher runs (60 s if it failed to start; OpenCode's SQLite store relies on the fallback). Step 1: `session_log_sync.last_byte_offset` (schema v17) stores the position after the last complete line, and the Claude parser `seek`s straight to it, reading with `read_until` so only newline-terminated lines are committed. A file shorter than the stored offset was truncated or rewritten and is rescanned from the start (`INSERT OR IGNORE` dedupes). Rows written by older versions (line offset only) are honoured once by skipping lines, then upgraded. Tests cover appends with a partial trailing line, truncation, and legacy state. The Codex/Gemini/OpenCode parsers keep their existing state handling.

**Type** perf · **P2** · **M** · `session_usage.rs:~121, 207–213`; `lib.rs:~1095`
- **Steps:**
  1. Store a byte offset and `seek` to it.
  2. Skip files whose mtime hasn't changed since the last scan.
  3. Add an optional `notify` watcher; this pairs with SESS-08.
  4. Prune `session_log_sync` rows for files that no longer exist.
- **AC:** with 5,000 session files and no changes, a sync takes under 200 ms.

### USE-07 · ✅ Done · Cross-source dedup is computed per row at query time
> `proxy_request_logs.dedup_superseded` (schema v17) stores the decision. Session rows that a proxy row already covers were already skipped at insert time by all four session parsers. The remaining case, a proxy row arriving after its session row, is now handled when the proxy logger writes a 2xx row, and again when a session row is upgraded to final tokens: `refresh_dedup_window` re-runs the old predicate only inside the ±dedup window around that row. The v17 migration backfills the flag once for history. `effective_usage_log_filter` is now the plain `COALESCE(dedup_superseded, 0) = 0`. Tests: the end-to-end logger case, and `EXPLAIN QUERY PLAN` showing no correlated subquery. The 1M-row timing was not benchmarked. Behaviour change: a session row stays hidden after its proxy row is pruned by retention; both are rolled up together in the same window.
**Type** perf/arch · **P2** · **L** · `usage_stats.rs:~297–336`; `schema.rs:~2812`
- **Steps:**
  1. Decide duplicates once, at insert time: when a session row is inserted and when a proxy row arrives. Store the result in an `is_duplicate` or `superseded_by` column, and migrate existing rows.
  2. Filter queries with a plain predicate.
- **AC:** no correlated subqueries remain in the query plans, and a 90-day summary over 1M rows returns in under 100 ms.

### USE-08 · Dedup matches on the response model, not the request model · ✅ Done
> Both dedup predicates (the query-time `effective_usage_log_filter` and the insert-time `has_matching_proxy_usage_log`) now also match the session model against `proxy.request_model` and `proxy.pricing_model`. The unit test is in the AC: a proxy row with model glm-4.6 and request model claude-sonnet-4-5 dedupes against a claude-sonnet-4-5 session row.

**Type** fix · **P2** · **S** (verify) · `usage_stats.rs:~327–331, 402–406`
- **Steps:** also match on `proxy.request_model` and `pricing_model`.
- **AC:** a proxy row with `model=glm-4.6, request_model=claude-sonnet-4-5` dedupes against a session row with `model=claude-sonnet-4-5`.

### USE-09 · ✅ Done · Backfill rescans zero-cost rows forever and writes during reads
> `get_request_logs` and the detail view now compute missing costs for display only and never write (test `request_log_reads_compute_costs_without_writing`). Only the periodic backfill persists, and it skips rows whose computed total is 0. Costs keep at least 6 decimals without rounding away smaller digits (`format_cost`). Step 1: schema v17 adds `proxy_request_logs.cost_status`. The periodic backfill records `priced`, `free:<fp>` or `unpriced:<fp>`, where `<fp>` is a fingerprint of the whole `model_pricing` table, and skips rows whose status matches the current fingerprint. Any pricing change (seeded defaults, import, edit) re-opens those rows with no extra bookkeeping. The targeted backfill after a single price update still checks all candidates. Test `backfill_settles_free_and_unpriced_rows_until_pricing_changes` checks that a second pass makes zero writes (`total_changes()` unchanged) and that adding a price re-prices a previously unpriced row.

**Type** perf/fix · **P2** · **S** · `usage_stats.rs:~1547, 1729–1870`; `usage_rollup.rs:~82`
- **Steps:**
  1. Add a `cost_status` column (`priced` / `unpriced` / `free`).
  2. Skip rows whose computed total is 0.
  3. Store full precision instead of rounding with `{:.6}`.
  4. Remove the writes from `get_request_logs`.
- **AC:** a second backfill run updates 0 rows, and `get_request_logs` performs no writes.

### USE-10 · Editing a price doesn't reprice history · ✅ Done (detail rows)
> The new `reprice_model_history(modelId, start?, end?, apply)` command recomputes cost for every priced detail row of the model through the same pricing-scope matching as backfill. With `apply=false` it returns a preview `{rows, oldTotalUsd, newTotalUsd}`; with `apply=true` it writes changed rows in one transaction. After a price is saved, the editor shows a toast with the delta ("N past requests go from $X to $Y") and a "Recalculate history" action. Covered by the unit test `reprice_preview_then_apply_updates_history`. Rows already rolled up into `usage_daily_rollups` keep their stored totals because they have no per-row token breakdown.

**Type** feature · **P2** · **M** · `commands/usage.rs:~242, 262`
- **Steps:** add "Recalculate history for this model" with a date range and a preview of the delta. It recomputes detail rows from `pricing_model`, and rollups too where per-token counts are available.
- **AC:** after confirming, the model's totals match the new rate.

### USE-11 · ✅ Done · No long-context tiers or 1-hour cache-write pricing
> Schema v16 adds `long_context_threshold`, `long_context_{input,output}_cost_per_million` and `cache_creation_1h_cost_per_million`; `ModelPricing::effective_rates` applies the premium (cache rates scale with the input premium) and prices 1-hour cache writes separately; Claude parsers read `cache_creation.ephemeral_1h_input_tokens`. Seeded: 1h writes = 2× input for all Claude models, Sonnet 4/4.5 >200k = $6/$22.50. Per-row split: `proxy_request_logs.cache_creation_1h_tokens` (schema v17) is written by the proxy logger and the Claude session importer, and backfill/reprice price that share at the 1-hour rate (test `backfill_prices_one_hour_cache_writes_from_the_stored_split`; older rows have 0 and stay at 5-minute pricing). Editor: `get_model_pricing` returns the tier columns and `update_model_pricing` takes an optional `tiers` object (blank means the built-in default, validated server-side); the pricing editor has a "Tiered pricing" section for the 1-hour cache write, long-context threshold and long-context input/output prices (tests in `PricingEditModalTiers.test.tsx`).
**Type** fix · **P2** · **M** · `schema.rs:~236–241`; `usage_stats.rs:~2104`; `proxy/usage/parser.rs:~103, 148`
- **Steps:**
  1. Add optional `long_context_threshold`, premium-rate and `cache_creation_1h` rate columns.
  2. Parse `cache_creation.ephemeral_1h_input_tokens` and store it in a new column.
- **AC:** a Sonnet 1M request with 300k input tokens is priced at the premium rate in a unit test.

### USE-12 · Gemini tool-use prompt tokens are priced as output · ✅ Done
**Type** fix · **P3** · **S** · `parser.rs:~441, 493`
- **Steps:** compute output as candidates + thoughts, and add toolUsePrompt to input.
- **AC:** a fixture that includes `toolUsePromptTokenCount` gives correct input and output counts.

### USE-13 · Dead non-streaming parser path contradicts the stored semantics · ✅ Done
> Deleted: the whole dead `proxy/response_handler.rs` module (`NonStreamHandler`, `StreamHandler`, `ResponseDispatcher`, `ResponseType`), plus `from_codex_response_adjusted`, `from_codex_stream_events` and `from_openrouter_response` with their tests. Those were the only paths that produced "adjusted" input semantics or dropped OpenRouter cache tokens. A new test, `cache_inclusive_parsers_emit_total_input_semantics`, pins TOTAL input semantics for the live Codex and Gemini parsers.

**Type** refactor · **P3** · **S** · `proxy/response_handler.rs:~150–170`; `parser.rs:~233–241, 289–300`; `logger.rs:~74–79`
- **Steps:**
  1. Delete `NonStreamHandler` and `from_codex_response_adjusted`.
  2. Fix the OpenRouter path dropping cache tokens.
  3. Add a test asserting that every parser emits TOTAL semantics for cache-inclusive apps.

### USE-14 · The last hourly bucket is overwritten instead of summed · ✅ Done
**Type** fix · **P3** · **S** · `usage_stats.rs:~944–950`
- **Steps:** merge into the bucket instead of inserting, and align buckets to clock hours.
- **AC:** a row at `end_ts` keeps both buckets' counts.

### USE-15 · ✅ Done · Dashboard and pricing invalidations re-fire vendor quota calls
**Type** fix · **P1** · **S** · `src/lib/query/usage.ts:~148, 375, 386`; `src/hooks/useUsageEventBridge.ts:~26`; `UsageDashboard.tsx:~126`; `DataSourceBar.tsx:~47`
- **Problem:** `usageKeys.script` sits under `usageKeys.all`, so every proxied request invalidates every usage-script, balance and coding-plan query. That risks vendor 429s or account bans.
- **Steps:** move the script keys to their own root `["usageScript", …]` and invalidate only the stats keys.
- **AC:** 10 proxied requests trigger 0 usage-script invocations (spy test).

### USE-16 · Tray hover refresh ignores how fresh the cache is · ✅ Done
> `UsageCache` now records when each script result (per app and provider) and each subscription result (per app) was written. Hovering the tray skips any provider whose cached result is newer than `max(autoQueryInterval, 60 s)`, so opening it repeatedly inside 60 s sends no requests. Tray labels now append a compact age (`(15m)`, `(3h)`) once usage data is more than 10 minutes old.

**Type** fix · **P2** · **S** · `tray.rs:~1001`; `services/usage_cache.rs:~14–35`
- **Steps:**
  1. Store `fetched_at` in the cache entry.
  2. Skip the refresh while the entry is younger than `max(autoQueryInterval, 60s)`.
  3. Show the data's age in the tray.
- **AC:** opening the tray repeatedly within 60 s sends 0 extra HTTP requests.

### USE-17 · Dashboard has no error states · ✅ Done
> The shared `<QueryState>` (`src/components/common/QueryState.tsx`) handles loading, error with Retry (`refetch`) and empty. It is used by the trend chart, model stats, provider stats and request log panels, and tested in `tests/components/QueryState.test.tsx`.

**Type** ux · **P2** · **S** · `UsageTrendChart.tsx:~42–56`; `ModelStatsTable.tsx:~63`; `ProviderStatsTable.tsx:~66`
Implemented together with UX-05.
- **Steps:** add a shared `<QueryState>` component covering loading, error with Retry, and empty.
- **AC:** a mocked rejection shows an error with a Retry button in every panel.

### USE-18 · Aggregates hide unpriced usage · ✅ Done
> `UsageSummary` (both the overall and per-app queries) now includes `unpricedRequestCount`: successful detail rows that used tokens but have zero cost. UsageHero shows "≥ $X" plus "N requests unpriced" with a tooltip; i18n covers four locales with plurals. Test: `summary_reports_unpriced_requests`. `ModelStats.unpricedRequestCount` drives a "≥" marker per model in ModelStatsTable, and per-model averages now divide by priced requests only. (A deep link to the pricing panel was not added.)

**Type** ux/fix · **P2** · **S** · `src/types/usage.ts:~255`; `UsageHero.tsx:~304`; `ModelStatsTable.tsx:~85`; `usage_stats.rs:~1440`
- **Steps:**
  1. Return `unpriced_request_count` and `unpriced_tokens` with each aggregate.
  2. Render "≥ $X · N unpriced", linking to the pricing panel with the model prefilled.
  3. Exclude unpriced rows from the averages.
- **AC:** an unpriced model shows "Unpriced", not $0.0000.

### USE-19 · Session-sourced costs ignore the provider cost multiplier · ✅ Done (approximation)
> Claude and Codex session-log rows now use the app's default multiplier from `proxy_config.default_cost_multiplier` (it falls back to 1 when missing or invalid) and store it in `cost_multiplier`. This is documented in `default_cost_multiplier_on_conn` as an approximation: session logs don't record which provider served them, so provider-level multipliers can't be applied. Unit-tested.

**Type** fix · **P3** · **S** · `session_usage.rs:~440, 505`; `session_usage_codex.rs:~641`
- **Steps:** resolve the app's provider at time T (or its default multiplier) and apply it. Document that this is an approximation.

### USE-20 · ✅ Done · Provider limit check ignores numeric limits and can't use an index
**Type** fix/perf · **P3** · **S** · `usage_stats.rs:~1619–1657`
Prerequisite for FEAT-01.
- **Steps:**
  1. Accept the limit as a number or a string.
  2. Compute local day and month boundaries in Rust and filter with `created_at >= ?`.

### USE-21 · OpenCode sessions with an unfinished message are re-queried forever · ✅ Done
**Type** fix/perf · **P3** · **S** · `session_usage_opencode.rs:~143–145, 237–240`
- **Steps:** treat messages with no `completed` time that are older than 10 minutes as final, and import their tokens.

### USE-22 · ✅ Done · Rollup dates are frozen to the timezone in effect at rollup time
> Took the ticket's first option. `usage_daily_rollups.tz_offset_minutes` (schema v17) records the local UTC offset used to bucket each rollup row. `rollup_timezone_info` / `get_rollup_timezone_info` reports the offsets in use against the current one, and the usage dashboard shows a notice when they differ, e.g. "older days were grouped in UTC+08:00". Documented behaviour: a day bucket cannot be re-split after the fact, so older days keep the timezone they were rolled up in, while detailed rows in the retention window always follow the current timezone. The test injects a different offset instead of changing the process `TZ`, because mutating env vars in parallel tests is unsound and was a crash source.
**Type** fix · **P3** · **M** · `usage_rollup.rs:~144`; `usage_stats.rs:~426–465`
- **Steps:** store `tz_offset_minutes` per rollup row, or roll up by UTC hour, and document the behavior.
- **AC:** tests that change TZ.

---

## Feature tickets from this area

### USE-F1 · ✅ Done · CSV/JSON export
> status: `export_usage_data` streams rows from SQLite straight into a buffered file chosen with the save dialog ("Export" button in the usage dashboard header). Two datasets: **requests** (one row per detail row, with `pricing_model`, `data_source`, `session_id`, `cost_status` and `dedup_superseded`; superseded session rows are left out unless "Include duplicate session rows" is ticked) and **daily** (rolled-up history plus the detail window aggregated per local day × app × provider × model, with a `source` column). CSV (RFC 4180 quoting, formula-looking cells prefixed with `'`) or JSON (array). The current range and app/provider/model filters apply. Costs come from `total_cost_nanos` for daily totals; the requests dataset keeps the stored exact decimal text. `error_message` is deliberately not exported (it can quote upstream responses); bodies are never stored here. Tests: `insights::export::tests` (filters, dedup flag, JSON validity, rollup merge, CSV escaping) and `tests/components/UsageExportDialog.test.tsx`.
**P2 · S.** Stream request logs and daily rollups to a file through the save dialog. Include `pricing_model`, `data_source` and the dedup flag, and apply the current filters.

### USE-F2 · ✅ Done · Per-project cost attribution
> status: schema v20 adds `proxy_request_logs.project` (NULL = unattributed; migration `migrate_v19_to_v20_project_attribution`). It is filled by **session id**, so a session's log rows and the proxy rows of the same conversation get the same project: Claude Code uses the first `cwd` in the session JSONL (fallback: the `projects/<slug>/` folder name, a lossy encoding of the path); Codex uses `session_meta.payload.cwd` keyed by thread id; Gemini CLI uses `tmp/<hash>/.project_root` when present, else a `gemini:<hash>` label; OpenCode uses `session.directory`. Claude/Codex run a cheap pass after every sync that only opens a session file when that session still has unattributed rows (one indexed lookup per file), so history and late-arriving proxy rows are backfilled without rescanning; Gemini is attributed when a chat file changes; OpenCode does a full pass once per app start, then only updated sessions. `get_project_stats(scope)` groups the dashboard scope by project (requests, distinct sessions, tokens, cost from `total_cost_nanos`, last use), shown in a new "By project" tab; the requests export (USE-F1) gains a `project` column. Limits (also shown in the UI): proxy rows without a session id, or from clients CC Switch reads no session files for, stay "No project"; rolled-up history has no project dimension, so the table covers the detailed-log retention window only; historical Gemini rows are attributed only when their chat file next changes. Tests: `insights::projects::tests` (attribution never overwrites, cwd/slug fallback, Codex meta + file-name id, Gemini `.project_root`, OpenCode directory, grouping and cost), `migrate_v19_to_v20_adds_project_column_and_keeps_rows`, the fresh-vs-upgraded drift test, and `tests/components/ProjectStatsTable.test.tsx`.
**P2 · M.** Fill a `project` column from the Claude `projects/<slug>/` path, Codex `cwd` and the OpenCode directory, and add a "By project" table.

### USE-F3 · ✅ Done · Month-end forecast
> status: `get_month_forecast(scope)` (app/provider/model filters; dates ignored) returns month-to-date spend, the month-end projection and the run rate behind it; UsageHero shows "This month $X · ≈ $Y by month end" next to the range total, with the basis in a tooltip. Math (`insights::forecast::forecast_month`, pure, in nano-dollars): daily spend per local day comes from detail rows and rollups via `total_cost_nanos`; weekday weights = each weekday's average over the last 28 full days ÷ the overall daily average (only with ≥ 14 days of history, otherwise all 1); run rate = trailing 7 full days' spend ÷ the sum of their weights; projection = run rate × (today's weight × the unelapsed fraction of today + the weights of the remaining days). Days before the first recorded spend count as "no data", not zero, so new users aren't diluted; on the very first day it extrapolates today's spend (at least 1 h elapsed). Tests: flat spend, learned weekday pattern vs plain average, short history, first-day extrapolation, no data, month boundary, DB read with app filter; `tests/components/MonthForecast.test.tsx`.
**P3 · S.** Project the month from the trailing 7-day run rate, adjusted for weekdays, and show it next to month-to-date spend in UsageHero.

### USE-F4 · ✅ Done · What-if repricing and model comparison
> status: `get_whatif_repricing({scope, targetModels})` sums the scope's tokens per effective model (detail rows + rollups, fresh-input normalised, 1-hour cache writes kept separate where stored) and returns: the stored cost (with multipliers), the same tokens at each source model's list price (the comparison baseline), the cache-hit saving (cache reads × (input rate − cache-read rate) of each source model) and, per target model, "would cost $Y" plus the difference against the baseline. A new "Compare models" tab lets you pick up to 12 models from the pricing table. Choices made on purpose and shown in the UI: comparisons use list prices on both sides (provider multipliers left out) and base rates only (long-context premiums need per-request sizes that aggregates don't keep); tokens of unpriced source models are excluded from the baseline and reported as a count. Tests: `insights::whatif::tests` (list-rate pricing, 1-hour cache rate, cache savings, dedup of targets, unpriced targets/sources, DB sum across detail and rollups) and `tests/components/ModelComparisonPanel.test.tsx`.
**P3 · M.** "This month's tokens on model B would cost $Y." Also show the savings from cache hits.

### USE-F5 · ✅ Done · Display currency and FX
> status: display-only conversion; stored USD values are never rewritten (unit-tested). `FxConfig` (display currency, rates as units per 1 USD, per-provider billing currency keyed `"<appType>:<providerId>"`, rate source and time) lives in the settings table under `usage_fx_config` (`get_fx_config` / `save_fx_config`, validated: ISO-4217-shaped codes, positive finite rates; a manual rate edit marks the source `manual`). Rates are user-set; "Fetch latest" calls `refresh_fx_rates`, which goes through the pluggable async `FxRateSource` trait (default `OpenErApiSource`, open.er-api.com, keyless) only when the user clicks, and on any failure (offline, bad response) returns an error and leaves the saved rates untouched; fetched tables are merged only for currencies in use plus a few common ones. Frontend: a currency button in the usage dashboard header opens the settings dialog; `useMoneyFormatter` (Hero total, trend tooltip, forecast, projects, model comparison) formats via `Intl.NumberFormat` in the display currency and falls back to USD when no rate is set; `FxHint` adds "≈ $X" next to provider balances in `UsageFooter` when the balance's currency (adapter `unit`, e.g. CNY from `services/balance.rs`, or the provider's configured billing currency when the unit is not a currency) differs from the display currency. The request log table, request detail panel and provider / model stats tables format through `useMoneyFormatter` too; the trend chart converts its cost series up front with `useDisplayCurrency` (`effectiveDisplayCurrency` + `formatCurrencyAmount` in `lib/fx.ts`), so the right-hand axis scale, ticks and tooltip are in the display currency. Still USD by design: the pricing editor, because model prices are defined in USD. Tests: `insights::fx::tests` (conversion through USD, validation, USD costs untouched, offline refresh leaves config unchanged, merge policy, response parsing), `tests/lib/fx.test.ts`, `tests/components/FxHint.test.tsx`, `tests/components/RequestLogTable.test.tsx` (CNY cost cell).
**P3 · M.** Balances arrive in CNY (`services/balance.rs:~121, 197, 260`) while spend is shown in USD only. Add a display currency and a per-provider billing currency.

### USE-F6 · ✅ Done · Data-quality panel
> status: `get_usage_data_quality(scope)` feeds a "Data quality" section (accordion under the dashboard, queried only when opened). It reports: **unpriced models** (successful rows in scope with tokens and zero cost, grouped by effective model, superseded rows excluded); **dedup hits per source** (rows and `dedup_superseded` rows per `data_source`); **session sync per source** (claude / codex / gemini / opencode) with the latest run's time, error count and first 20 error messages, plus the persisted newest `session_log_sync.last_synced_at` and tracked-file count; and the time of the last proxied request. The four public `sync_*` entry points now report every run to an in-memory registry (`insights::sync_status`), so the periodic task's `SessionSyncResult.errors` are no longer discarded (manual "sync now" reports too). Limits: run status/errors are per app session (not persisted; refilled by the first sync after start); `session_log_sync` keys are assigned to a source by path (`opencode`, `/.codex/`, `/.gemini/`, else Claude), so a custom `CODEX_HOME` without `.codex` in the path counts as Claude in the "last file" line. Tests: `insights::data_quality::tests`, `insights::sync_status::tests`, `tests/components/DataQualityPanel.test.tsx`.
**P2 · S.** Show unpriced models, dedup hits per source, session sync errors, and the last sync time per source. Today the periodic task discards `SessionSyncResult.errors`.

### USE-F7 · ✅ Done · Quota-vs-spend overlay
> status: `get_quota_windows(appType?)` turns the subscription quota the app has already fetched (the in-memory `UsageCache` filled by the subscription quota commands, so no vendor request is ever made for the chart — cf. USE-15) into bands: each tier with a reset time and a length known from its name (5-hour, daily, weekly, monthly) becomes `[reset − length, reset]` with its utilization; weekly/daily/monthly tiers also get 4 previous cycles (5-hour sessions start on first use, so only the current one is drawn). Each band carries the spend recorded inside it (`total_cost_nanos`, app-folded like the dashboard). The trend chart draws them as `ReferenceArea` bands (current window highlighted and labelled with % used, history faint) mapped onto its hourly/daily buckets (`quotaBandsForChart`), with a legend line "Claude 5-hour window: 64% of quota used, $3.25 recorded". Limits: bands appear only after the quota has been queried at least once in this app session (provider card / tray), and only for Claude / Codex / Gemini subscription quotas; tiers with irregular or unknown lengths (e.g. Gemini per-model buckets) are skipped. Tests: `insights::quota_windows::tests` (tier → band mapping, history cycles, failed quota, spend inside a window incl. claude-desktop folding), `tests/components/quotaBands.test.ts`, `tests/components/UsageTrendChartQuota.test.tsx`.
**P3 · S.** Draw the plan quota reset windows as bands on the trend chart.
