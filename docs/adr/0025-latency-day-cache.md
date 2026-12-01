# ADR-0025: Exact latency percentiles from a per-day cache of the log

- **Status:** Accepted
- **Date:** 2026-12-01
- **Tickets:** QA-07 (follow-up of OB-04)

## Context

OB-04's latency report (p50 / p95 of latency and time to first token per provider and model, plus a 12-point sparkline) needs every value in the range: percentiles do not compose from sums. Over 30 days of 1M logged requests it took ~590 ms on the bench VM against a 200 ms budget. SQLite alone needs ~350 ms to read 1M wide rows through the `created_at` index (~220 ms as a table scan, ~155 ms through a narrow covering index), before any grouping. `docs/dev/performance.md` listed two ways out:

1. **A covering index** on `(created_at, provider_id, app_type, model, latency_ms, first_token_ms, …)`. Every logged request pays an extra B-tree insert, the index adds tens of MB per million rows, and the scan alone (~155 ms) leaves too little of the budget for grouping, so the report would still be close to or over 200 ms.
2. **Per-day latency histograms** maintained on insert. Fast, but approximate (bucket resolution), and it moves work into the proxy's logging path, which other work changes in parallel.

## Decision

A third option: keep the percentiles exact and move the cost of *reading* the log to the first report that needs a day.

- **`latency_day_cache` (schema v35).** For every closed UTC day, one row per provider / app / model holds the report's input for that group as a blob of 12-byte entries (latency, time to first token or 0, seconds into the day). A marker row (`row_count = 0`, empty keys) says the day is filled, also when it had no eligible rows. `WITHOUT ROWID`, primary key `(day, provider_id, app_type, model)`.
- **Filled on demand.** `services/usage_stats/latency_cache.rs`: a report splits its range into the closed whole UTC days inside it and the partial days at the edges (always including today). Missing days are filled in one range scan per contiguous run of missing days, with the same row filter the report uses (successful proxied requests, no cache hits, app not filtered so one fill serves every app). The edges are read from the log as before. The report then feeds the decoded entries and the edge rows into the same accumulators, so percentiles and sparkline buckets are computed exactly as before (the sparkline needs the seconds-into-day offset, hence 12 bytes rather than 8).
- **Invalidated by triggers, not by the writers.** Three triggers on `proxy_request_logs` delete a day's cache rows when a row of that day is inserted, deleted, or updated in a column the report reads (`created_at`, `provider_id`, `app_type`, `model`, `pricing_model`, `latency_ms`, `first_token_ms`, `status_code`, `request_tag`, `data_source`). Nothing in the proxy, the retention job, imports or sync has to know about the cache; a late row for yesterday, a prune of old days or a re-pricing just drops the affected days, and the next report refills them. For today's rows (the proxy's normal inserts) the trigger is an index probe on a key that never exists.
- **Not synced, not trusted.** The table is in `SYNC_SKIP_TABLES` / `SYNC_PRESERVE_TABLES` like the other derived tables. If the table is missing or a cache operation fails, the report logs a warning and reads the log directly.
- **Equivalence is tested**, not assumed: `day_cache_gives_the_same_report_as_the_log` compares the cached report with the log-only report (table dropped in a savepoint) over several ranges and apps, and again after an insert into a cached day, a delete and a latency update.

## Consequences

- The 30-day / 1M-row report takes 44 ms with the cache warm (was 583 ms; bench `latency_percentiles/1m_rows`, `docs/dev/performance.md`). The first report after the upgrade (or after a bulk change to old rows) pays a full read of the range plus writing the cache, ~700 ms once (`latency_percentiles/1m_rows_cold`); later days are filled one day at a time.
- Measuring this showed that the edge scans were slow for another reason: SQLite chose the `status_code` index for the report's filter and walked every successful row. The filter now writes `+l.status_code` / `+l.latency_ms` so only the `created_at` index applies.
- Storage: 12 bytes per eligible request (~12 MB per million) plus the row keys, less than a covering index.
- Writes to `proxy_request_logs` pay one indexed delete on a small table per row. Bulk deletes or re-pricing of many old rows fire the trigger per row (SQLite has no statement-level triggers); measured as negligible against the delete itself.
- Days are UTC days. Ranges aligned to local midnight (the dashboard's) leave up to two partial UTC days at the edges, which are read from the log; with 1M rows over 30 days that is ~33k rows each.
- Rebuilding `proxy_request_logs` (a future migration that recreates the table) drops the triggers with it; such a migration must call `create_latency_day_cache` again (idempotent). The function skips creation while the log table lacks a watched column, so it is safe to call from `create_tables` on old databases before their migrations ran.
