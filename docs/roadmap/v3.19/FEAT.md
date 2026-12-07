# FEAT — Cross-area product features

Reviewed tickets selected for the v3.19 development phase. Each ticket was drafted by an area auditor (carried backlog items were re-validated against the code at commit `8e8ebd9`), checked by two independent adversarial skeptics, then ruled on and amended by a design reviewer. The **Review notes** of a ticket override its proposal where they differ. Line numbers refer to `8e8ebd9`.

| Ticket | Batch | Type | Priority | Effort | Title |
|---|---|---|---|---|---|
| [FEAT-09](#feat-09) | C14 (wave 1) | feature | P2 | S | Make provider search match the endpoint URL and model ids shown or configured for each app |
| [FEAT-01](#feat-01) | C14 (wave 1) | feature | P2 | M | Add a "Check all" connectivity action and show each provider's last check result on its card |
| [FEAT-02](#feat-02) | C14 (wave 1) | feature | P2 | M | Let users set per-provider daily/monthly spend limits and show spend against them on the provider card |
| [FEAT-13](#feat-13) | C15 (wave 1) | feature | P2 | S | Tell the user when auto-failover switches provider |
| [FEAT-14](#feat-14) | C16 (wave 1) | feature | P2 | M | Import several MCP servers at once from a pasted mcpServers/servers JSON, reusing the deep-link batch import |
| [FEAT-12](#feat-12) | C19 (wave 1) | feature | P2 | M | Resume sessions in a terminal on Linux through the user's shell, and validate the resume command |
| [FEAT-06](#feat-06) | C20 (wave 1) | feature | P2 | S | Add the promised "Import existing" action to the Prompts panel and stop naming imported/backup prompts in Chinese only |
| [FEAT-11](#feat-11) | C20 (wave 1) | feature | P2 | M | Extend project profiles to Gemini CLI |
| [FEAT-08](#feat-08) | C21 (wave 1) | feature | P2 | M | Add a "Copy diagnostics" button that copies a redacted environment report for bug reports |

---

<a id="feat-09"></a>

### FEAT-09: Make provider search match the endpoint URL and model ids shown or configured for each app
- **Origin**: new
- **Type**: feature
- **Priority**: P2
- **Effort**: S
- **Files**: [owner: FEARCH] src/utils/providerSearch.ts (new), src/components/providers/ProviderList.tsx, src/components/providers/ProviderCard.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/utils/providerSearch.test.ts (new), tests/components/ProviderList.test.tsx
- **Problem**:
  - Ctrl/⌘+F search matches only `[provider.name, provider.notes, provider.websiteUrl]`
    (`ProviderList.tsx:286-295`).
  - When there are no notes and no website, the card shows the endpoint (`ProviderCard.tsx:104-133`, `extractApiUrl`
    → `env.ANTHROPIC_BASE_URL` / `GOOGLE_GEMINI_BASE_URL` / Codex `base_url`). So typing the URL visible on a card
    can return "No providers match your search".
  - The UI already promises URL matching: placeholder "Search name, notes, or URL..." (`en.json:148`) and hint
    "Matches provider name, notes, and URL." (`en.json:150`). This is a bug-grade gap.
  - Users also cannot find "which provider uses `glm-5.2`".
- **Proposed solution**:
  1. In `src/utils/providerSearch.ts`:
     - `getProviderEndpoint(provider): string | undefined`, moved from the config part of `extractApiUrl`. The card
       uses it, so the card and the search cannot drift.
     - `getProviderSearchFields(provider, appId): string[]` returns:
       - name, notes, websiteUrl, and the keys of `meta.custom_endpoints`, for every app;
       - Claude and Claude Desktop (both store `env.ANTHROPIC_BASE_URL`, `ClaudeDesktopProviderForm.tsx:265-266`):
         that URL; `env.ANTHROPIC_MODEL`; `ANTHROPIC_DEFAULT_{HAIKU,SONNET,OPUS,FABLE}_MODEL`;
         `ANTHROPIC_SMALL_FAST_MODEL`; for Claude Desktop also `meta.claudeDesktopModelRoutes` keys and `.model`;
       - Gemini: `env.GOOGLE_GEMINI_BASE_URL`, `env.GEMINI_MODEL`;
       - Codex: `extractCodexBaseUrl(config)` (`providerConfigUtils.ts:1064`) and `extractCodexModelName(config)`
         (`:1395`);
       - Grok Build: `parseGrokBuildConfig(settingsConfig.config)` (`grokBuildConfig.ts:28`) → `baseUrl`, `model`,
         `upstreamModel`;
       - OpenCode: `options.baseURL` and the keys of `models`;
       - OpenClaw: `baseUrl` and `models[].id`;
       - Hermes: `base_url` and `models[].id` (`hermesProviderPresets.ts:47-54,119-129`; Hermes has no `model`
         field).
  2. Never return API keys, tokens, `api_key`/`apiKey`, auth headers, or env values other than the ones listed.
     Every read is defensive: `settingsConfig` can be any shape.
  3. `ProviderList`: build `Map<id, lowercased joined fields>` once per `sortedProviders`/`appId` change in a
     `useMemo`, and filter with `includes`.
  4. Update `provider.searchPlaceholder` and `provider.searchScopeHint` in all four locales, e.g. "Matches name,
     notes, website, endpoint URL and model."
- **Acceptance criteria**:
  - Searching part of a Claude `ANTHROPIC_BASE_URL`, a Codex `base_url`, a Grok Build `base_url`, an OpenCode
    `options.baseURL` or a Hermes `base_url` finds that provider.
  - Searching a configured model id finds the provider.
  - Searching a substring of an API key finds nothing, for every app shape (asserted).
  - The card's displayed endpoint is unchanged (same fallback order: notes, websiteUrl, endpoint).
  - Name, notes and website search behave as before.
- **Test plan**:
  - Vitest, new `tests/utils/providerSearch.test.ts`: one case per app (claude, claude-desktop, codex, gemini,
    grokbuild, opencode, openclaw, hermes), malformed configs (no throw), and "never exposes api keys" per app.
  - Vitest, `tests/components/ProviderList.test.tsx`: "search matches the endpoint shown on the card".
  - Run `pnpm test:unit`, `pnpm typecheck`.
- **Risks / compat**:
  - Frontend only. Grok Build parses TOML once per provider per memo, which is cheap.
  - Model matching broadens results: "sonnet" matches most Claude relays. That is acceptable for a filter, so note
    it in the PR.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the gap.
  - Corrections from the review:
    - Hermes uses `models[].id`, not `model`.
    - Grok Build is added (`parseGrokBuildConfig`).
    - Claude Desktop is covered through its env shape and model routes.
    - The card's endpoint extraction is shared so it cannot drift from the search.
  - Implementer pitfall: keep `extractApiUrl`'s notes and website precedence in the card. Only the config branch moves
    into the shared helper.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="feat-01"></a>

### FEAT-01: Add a "Check all" connectivity action and show each provider's last check result on its card
- **Origin**: new
- **Type**: feature
- **Priority**: P2
- **Effort**: M
- **Files**: [owner: FEARCH] src/components/providers/ProviderList.tsx, src/components/providers/ProviderCard.tsx, src/hooks/useStreamCheck.ts, src/lib/api/connectivity-check.ts, src/lib/query/streamCheck.ts (new), src-tauri/src/commands/stream_check.rs, src-tauri/src/database/dao/stream_check.rs, src-tauri/src/lib.rs, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/ProviderList.test.tsx, tests/components/ProviderCard.connectivity.test.tsx (new)
- **Problem**:
  - Only one provider can be checked at a time, and the result is shown only as a toast. `useStreamCheck.ts:31-66`
    (`toast.success(t("streamCheck.reachable", …))` / `toast.warning(…)` / `toast.error(…)`) stores nothing. Once the
    toast closes, the card shows no result. Users with 10–20 relay providers must click each card and remember the
    outcome.
  - A batch command already exists and is unused. `stream_check_all_providers` is at
    `commands/stream_check.rs:47-112` (fn at `:49`) and is registered at `lib.rs:1480`. Its wrapper
    `streamCheckAllProviders` is at `src/lib/api/connectivity-check.ts:43-48`. Nothing in `src/` or `tests/` calls
    either.
  - Every check is written to `stream_check_logs` (`dao/stream_check.rs:9-41`) and cleaned after 7 days
    (`database/mod.rs:167`). The table has the index `ON stream_check_logs(app_type, provider_id, tested_at DESC)`
    (`schema.rs:260-261`), but no code reads it.
  - The batch runs strictly in sequence (`for (id, provider) in providers`, `:74`). The default config is 8 s with 1
    retry (`services/stream_check.rs:55-58`), and only timeout/abort failures are retried (`should_retry`, `:266`).
    Ten black-holing endpoints therefore take up to about 160 s. DNS and connection-refused failures return at once.
- **Proposed solution**:
  1. DAO: `Database::get_latest_stream_checks(app_type: &str) -> Result<Vec<StreamCheckLogEntry>, AppError>`. It
     returns the newest row per provider, through a correlated subquery
     (`… WHERE l.id = (SELECT s.id FROM stream_check_logs s WHERE s.app_type = l.app_type AND s.provider_id =
     l.provider_id ORDER BY s.tested_at DESC, s.id DESC LIMIT 1)`). `StreamCheckLogEntry { provider_id, status,
     success, message, response_time_ms, http_status, tested_at }` uses `serde(rename_all = "camelCase")`. `status`
     is the stored lowercase string (`operational` / `degraded` / `failed`, written as
     `format!("{:?}", status).to_lowercase()`).
  2. Command: `get_latest_stream_checks(app_type: AppType)`. It runs the read on the blocking pool
     (`tauri::async_runtime::spawn_blocking`, following `commands/usage.rs` `run_db`) and is registered in `lib.rs`.
  3. Batch command:
     - First collect the candidates with today's filters: skip official providers (`:78-80`) and apply the
       `proxy_targets_only` id set.
     - Then run them through `async fn run_bounded<T, R, F, Fut>(items: Vec<T>, limit: usize, f: F) -> Vec<R>`,
       implemented as `futures::stream::iter(items).map(f).buffered(limit).collect().await`. `buffered` keeps input
       order, so no re-sort is needed. `futures = "0.3"` is already a dependency (`Cargo.toml:52`).
     - Use limit 4.
     - Each future resolves the Copilot override, runs `check_with_retry`, maps `Err` to a `Failed` result as today,
       and saves the log row.
     - Make `resolve_copilot_base_url_override` return `Option<String>` (it can never fail: `get_api_endpoint` and
       `get_default_api_endpoint` return `String`, `copilot_auth.rs:971,1006`), and drop the dead `?` at `:88` and
       in the single check (`:33`).
  4. Frontend data:
     - `getLatestStreamChecks(appType)` in `connectivity-check.ts`.
     - `useLatestStreamChecks(appId)` with query key `["streamChecks", appId]`, in the new
       `src/lib/query/streamCheck.ts`.
     - `useStreamCheck.checkProvider` invalidates that key in its `finally`.
     - `useCheckAllProviders(appId)` mutation: it calls `streamCheckAllProviders(appId, false)`, shows exactly one
       summary toast (`streamCheck.allSummary`: "{{ok}} reachable, {{slow}} slow, {{failed}} unreachable") and
       invalidates the key.
  5. UI:
     - `ProviderList` gets a slim row above the cards with a "Check all" ghost button (`streamCheck.checkAll`). It
       shows a spinner and is disabled while the mutation is pending.
       - Render the row only when at least one provider would expose the card's test action (non-official, same
         rule as `ProviderCard.tsx:553-561`).
     - `ProviderCard` gets an optional `lastCheck?: StreamCheckLogEntry` prop and renders a small status dot next to
       the name: green for operational, amber for degraded, red for failed.
       - The dot has `title` and `aria-label`, e.g. "Reachable · 230 ms · &lt;local date-time>". The time is
         `new Date(testedAt * 1000).toLocaleString(i18n.language)`. A failure shows the stored message instead.
       - No dot for official providers or for providers with no stored row.
- **Acceptance criteria**:
  - "Check all" makes exactly one `stream_check_all_providers` call with `proxyTargetsOnly: false` and shows exactly
    one summary toast. Afterwards every checked card shows a dot that matches its result.
  - A single-provider check updates that card's dot without a manual reload.
  - After a restart, the dots show the last stored result (up to 7 days old).
  - The batch never runs more than 4 checks at once. The returned vector follows the `get_all_providers` order
    (`sort_index, created_at, id`, `dao/providers.rs:20-29`).
  - Official providers are never probed and never show a dot.
  - The new strings exist in en, zh, zh-TW and ja.
- **Test plan**:
  - Rust, `database/dao/stream_check.rs` `#[cfg(test)]` (with `Database::memory()`):
    - `latest_stream_checks_returns_newest_row_per_provider`: two providers, three rows, and a `tested_at` tie broken
      by id.
    - `latest_stream_checks_is_scoped_by_app_type`.
  - Rust, `commands/stream_check.rs` `#[tokio::test]`s for `run_bounded`:
    - `run_bounded_preserves_input_order`: items sleep for decreasing durations.
    - `run_bounded_never_exceeds_limit`: an `AtomicUsize` in-flight counter tracks the maximum, which must be ≤ 4.
    - `run_bounded_handles_empty_input`.
  - Vitest:
    - `tests/components/ProviderList.test.tsx`: "check all calls the batch command once and shows one summary
      toast".
    - New `tests/components/ProviderCard.connectivity.test.tsx`: operational, degraded, failed, no row, and an
      official provider (no dot).
  - Run `cargo test stream_check`, `pnpm test:unit`, `pnpm typecheck`.
- **Risks / compat**:
  - One indexed query per provider view. No schema change.
  - Concurrent probes could trip a relay's rate limit, which is why concurrency is capped at 4.
  - The dot must look different from the circuit-breaker `ProviderHealthBadge`, which only shows while the proxy
    runs. Use a dot with a tooltip, not a pill.
  - Providers whose base URL cannot be resolved get a red dot from the batch, because the batch maps `Err` to
    `Failed`. The single check returns `Err` for them and writes no row, so their dot keeps the previous result.
    This is pre-existing behaviour; document it rather than change it.
- **Depends on**: SHELL-13 (soft: same `dao/stream_check.rs`; it clamps `max_retries`/`timeout_secs`, which bounds
  how long "Check all" can run. Land SHELL-13 first if both are selected.)
- **Review notes**:
  - Skeptic 1 showed that the Copilot `?` can never abort the batch: `resolve_copilot_base_url_override` returns `Ok`
    on every path. Skeptic 2 repeated the original claim without checking it, and I confirmed skeptic 1 in the code.
    I removed the "record a failed entry on Copilot override failure" step and its acceptance criterion. What
    remains is a no-op cleanup that makes the resolver infallible.
  - I corrected the timing claim: worst case about 160 s, and only for timeouts.
  - I replaced `buffer_unordered` plus a re-sort with the order-preserving `buffered(4)`.
  - I simplified the tooltip time to a localized absolute time. A relative-time formatter is not needed.
  - I kept one M ticket and did not split it in two (skeptic 2 offered both options). Implement it as two commits:
    (a) DAO, command, query and dot; (b) bounded batch and the "Check all" button.
  - Implementer pitfalls:
    - Do not reset circuit breakers, and do not touch the failover queue from the batch. The single check
      deliberately does not do either (`useStreamCheck.ts:11-16`).
    - Keep `proxyTargetsOnly` semantics unchanged for any future caller.
    - The batch futures borrow `State<'_, …>`. Do not `tokio::spawn` them; poll them through the stream inside the
      command.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="feat-02"></a>

### FEAT-02: Let users set per-provider daily/monthly spend limits and show spend against them on the provider card
- **Origin**: new
- **Type**: feature
- **Priority**: P2
- **Effort**: M
- **Files**: [owner: FEARCH] src/types.ts, src/components/providers/forms/ProviderAdvancedConfig.tsx, src/components/providers/forms/ProviderForm.tsx, src/components/providers/ProviderCard.tsx, src/components/providers/ProviderSpendBadge.tsx (new), src/utils/spendLimit.ts (new), src/lib/query/usage.ts, src-tauri/src/services/usage_stats.rs, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/utils/spendLimit.test.ts (new), tests/components/ProviderForm.spendLimits.test.tsx (new), tests/components/ProviderCard.spendBadge.test.tsx (new)
- **Problem**:
  - The backend supports spend limits, but nothing in the UI can reach them:
    - `ProviderMeta.limit_daily_usd` / `limit_monthly_usd` with serde names `limitDailyUsd` / `limitMonthlyUsd`
      (`src-tauri/src/provider.rs:452-456`).
    - `check_provider_limits` (`commands/usage.rs:291-300` → `services/usage_stats.rs:1599-1685`) sums today's and
      this month's cost for one provider and returns `daily_exceeded` / `monthly_exceeded`.
    - The frontend has `usageApi.checkProviderLimits` (`src/lib/api/usage.ts:171-176`) and `useProviderLimits`
      (`src/lib/query/usage.ts:349-355`). Neither has a caller.
    - The TS `ProviderMeta` (`src/types.ts:172-233`) lacks the two fields, no form writes them
      (`grep -rn limitDaily src/` finds nothing), and no component reads them.
  - The backend function has three defects that matter once it is polled:
    - Non-sargable date predicates, evaluated per row:
      `date(datetime(created_at,'unixepoch','localtime')) = date('now','localtime')` (`:1638`) and
      `strftime('%Y-%m', …)` (`:1657`).
    - Query errors are swallowed with `.unwrap_or(0.0)`, so a failure reads as "$0 spent".
    - `"NaN"`, `"inf"`, `"0"` and negative strings parse as limits, so a limit of 0 or below is always "exceeded".
  - Scope: the sums read `proxy_request_logs` and `usage_daily_rollups` rows with this provider's id.
    Session-imported rows use placeholder ids (`session_usage_store.rs:50-77`), so the limits measure only traffic
    routed through the local proxy. Request logs are not synced (`database/backup.rs:25` `SYNC_SKIP_TABLES`), so they
    also measure only this device. Provider meta (and so the limit) is synced.
- **Proposed solution**:
  1. Add `limitDailyUsd?: string; limitMonthlyUsd?: string` to the TS `ProviderMeta`.
  2. `ProviderAdvancedConfig`: add a collapsible "Spend limits" block next to the pricing block. It does not depend on
     the pricing switch. It has two USD inputs (empty means no limit) and the hint "Informational only: counts
     requests routed through the local proxy on this device. Requests are not blocked."
     - It is rendered wherever `ProviderAdvancedConfig` is rendered (`ProviderForm.tsx:2462-2470`). That covers
       Claude, Codex and Gemini.
     - Claude Desktop and Grok Build use their own forms (`ProviderForm.tsx:208,211`). OpenCode, OpenClaw and Hermes
       are excluded. Leave all five out of scope.
  3. Wire the limits through `ProviderForm`:
     - Initial values come from `initialData.meta`, and the reset effect at `:308-330` resets them.
     - On submit, a non-empty value must pass `isNonNegativeDecimalString(v) && Number(v) > 0`
       (`src/types/usage.ts:229`). Otherwise show a localized error toast and do not submit.
     - In the `nextMeta` literal (`:1439-1537`), write `limitDailyUsd: v.trim() || undefined` and likewise for the
       monthly limit. Writing the key as `undefined` explicitly is what removes it, because `baseMeta` spreads the old
       meta.
  4. Pure helper `summarizeSpendLimit(status: ProviderLimitStatus, meta: Pick&lt;ProviderMeta, "limitDailyUsd" |
     "limitMonthlyUsd">)` in `src/utils/spendLimit.ts`:
     - Returns `{ period: "day" | "month", used: number, limit: number, ratio: number, level: "ok" | "warn" |
       "exceeded" } | null`.
     - Picks the period with the highest ratio. `warn` means ≥ 80 %. `exceeded` follows the backend flags.
     - Takes the limit text from `meta` (the backend rounds it to 2 decimals).
  5. `useProviderLimits(providerId, appType, options?: { refetchInterval?: number | false; enabled?: boolean })`.
     The signature change is additive.
  6. New `ProviderSpendBadge`. `ProviderCard` renders it only when `meta.limitDailyUsd || meta.limitMonthlyUsd` is
     set.
     - It calls `useProviderLimits(provider.id, appId, { refetchInterval: isProxyRunning ? 60_000 : false })`.
     - It shows text such as "$1.20 / $5 today". It turns amber at `warn` and red at `exceeded`, and its `title`
       lists both periods.
  7. Backend (`check_provider_limits`):
     - Ignore limits that are not finite or are ≤ 0 (`.filter(|v| v.is_finite() && *v > 0.0)`).
     - Propagate query errors as `AppError::Database` instead of `unwrap_or(0.0)`.
     - Replace the per-row date functions with range predicates computed in Rust.
       - Detail rows: `created_at >= ?day_start_ts` and `created_at >= ?month_start_ts`, using local midnight as a
         Unix timestamp.
       - Rollups: `date >= ?` with `'YYYY-MM-DD'` strings.
       - Put the computation in an inner `fn check_provider_limits_at(&self, provider_id, app_type, now:
         DateTime&lt;Local>)` so tests can pin the clock.
       - For a local midnight that falls in a DST gap (`LocalResult::None`), step forward to the first valid instant.
         If DATA-24 has landed, reuse its helper.
- **Acceptance criteria**:
  - Saving a provider with daily limit "5" and monthly limit "100" stores `meta.limitDailyUsd = "5"` and
    `meta.limitMonthlyUsd = "100"`. Reopening the form shows both values, and clearing a field removes the key.
  - "0", "-1", "abc", "NaN" and "inf" are rejected with a localized error, and the provider is not saved.
  - A provider whose proxied cost today is greater than or equal to its daily limit shows a red badge.
  - Providers without limits make no `check_provider_limits` calls.
  - The backend returns `daily_exceeded = false` for a stored limit of "0" or "NaN".
  - The backend SQL contains no `datetime(created_at` or `strftime(` in this function.
  - The UI hint says the limits are informational and count proxied traffic on this device.
  - The new strings exist in all four locales.
- **Test plan**:
  - Rust, `services/usage_stats.rs` tests (with `Database::memory()` and a fixed `now`):
    - `provider_limits_sum_today_and_month_for_provider`: rows for this provider today and earlier this month, rows
      for another provider, and rows from the previous month. Assert both sums and both flags.
    - `provider_limits_ignore_non_positive_and_non_finite_limits`.
    - `provider_limits_month_start_boundary`: a row 1 s before local month start is excluded, and a row at month
      start is included.
  - Vitest:
    - `tests/utils/spendLimit.test.ts`: period choice, 80 % warn, exceeded, no limits.
    - `tests/components/ProviderForm.spendLimits.test.tsx`: save, clear, invalid values.
    - `tests/components/ProviderCard.spendBadge.test.tsx`: mock `check_provider_limits`, and check that there is no
      call without limits.
  - Run `cargo test provider_limits`, `pnpm test:unit`, `pnpm typecheck`.
- **Risks / compat**:
  - Only providers with limits trigger queries. Each query is bounded by `idx_request_logs_provider (provider_id,
    app_type)` (`schema.rs:218`) plus a `created_at` range.
  - The meta keys already exist in the Rust struct, and unknown meta keys are preserved, so older builds keep the
    values.
  - The limits are not enforced in the proxy. That would be a separate PROXYCORE decision.
- **Depends on**: none (coordinate with FEARCH-14: if it lands first, add the two keys to its `buildProviderMeta`
  helper instead of the inline literal)
- **Review notes**:
  - Both skeptics confirmed the gap.
  - Added from the reviews:
    - the sargable SQL and the error-propagation fix (skeptic 2), because this ticket turns a dead function into a
      polled one;
    - the `useProviderLimits` options parameter;
    - the "on this device" wording (skeptic 1, `SYNC_SKIP_TABLES`);
    - limit text taken from meta (the backend rounds it to 2 decimals).
  - I corrected the scope of the form: Claude Desktop and Grok Build render their own forms, so the limits UI covers
    Claude, Codex and Gemini.
  - Implementer pitfalls:
    - Never read or write the vestigial `providers.limit_daily_usd` / `limit_monthly_usd` columns
      (`schema.rs:608-609`, v1→v2 migration, unused). Only `meta` is authoritative.
    - Keep the exact `app_type` comparison in this function. The comment at `usage_stats.rs:240-246` forbids
      `folded_app_type_sql` here.
    - Do not add `effective_usage_log_filter`. Session rows never carry real provider ids, and that is a separate DATA
      note.
    - Do not hard-code the month boundary from `Local::now()` inside tests; use the injected clock.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="feat-13"></a>

### FEAT-13: Tell the user when auto-failover switches provider
- **Origin**: new
- **Type**: feature
- **Priority**: P2
- **Effort**: S
- **Files**: [owner: FEARCH] src/hooks/useFailoverNotifications.ts (new), src/App.tsx, src/lib/api/providers.ts, src-tauri/src/proxy/failover_switch.rs, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/hooks/useFailoverNotifications.test.tsx (new)
- **Problem**:
  - When failover moves an app to another provider, the backend emits `provider-switched` with
    `"source": "failover"` (`proxy/failover_switch.rs:134-142`).
  - The frontend type drops `source`: `ProviderSwitchEvent { appType; providerId }` (`src/lib/api/providers.ts:15-18`).
  - The only listener refetches the active app's list (`App.tsx:359-388`). Nothing tells the user. Requests silently
    start going to, and being billed by, a different relay. A grep finds no failover toast anywhere.
  - The list is not the problem. Other tabs refetch when shown (global `staleTime: 0`), and FEARCH-28 invalidates the
    event's app. The missing piece is the notification.
- **Proposed solution**:
  1. Backend:
     - Build the payload in the pure `fn failover_event_payload(app_type, provider_id, provider_name,
       previous: Option<&str>) -> serde_json::Value`.
     - Add `providerName` (already in scope in `do_switch`, `:83-90`).
     - Add `previousProviderId` only when `expected_current` is non-empty. It can be `""` (`:113`).
     - The keys are additive.
  2. Frontend:
     - Extend `ProviderSwitchEvent` with `source?: string; providerName?: string; previousProviderId?: string`.
     - New hook `useFailoverNotifications()` built on `useTauriEvent("provider-switched", …)`, mounted once in
       `App.tsx`. For `source === "failover"` only, it calls `toast.warning(t("failover.switchedToast", { app:
       t(\`apps.${appType}\`), name: providerName ?? providerId }), { id: \`failover-${appType}\`, duration: 8000 })`.
     - The toast id makes repeated switches replace the previous toast instead of stacking.
     - The hook does **not** invalidate queries; that is FEARCH-28's job, or the existing App listener's.
     - If FEARCH-28 has landed, call the same pure `failoverToastArgs(event, t)` helper from its
       `useProviderEventBridge` instead of adding a second subscription.
  3. Other sources (manual, tray, profile, `failoverEnabled`) stay silent.
- **Acceptance criteria**:
  - A failover event for Codex while the Claude tab is open shows one toast naming Codex and the new provider.
  - Three rapid failover events for the same app leave one visible toast.
  - Events without `source`, or with `"failoverEnabled"`, show no toast.
  - The Rust payload has no `previousProviderId` when the expected current id is empty.
  - The new string exists in all four locales.
- **Test plan**:
  - Rust, `proxy/failover_switch.rs`: `failover_event_payload_contains_source_name_and_previous` and
    `failover_event_payload_omits_empty_previous`.
  - Vitest, new `tests/hooks/useFailoverNotifications.test.tsx` using `emitTauriEvent` (`tests/msw/tauriMocks.ts:41`):
    - a failover event calls `toast.warning` once with "Relay B" and id `failover-codex`;
    - an event without `source` shows no toast;
    - two events for the same app use the same id.
  - Run `cargo test failover_event_payload`, `pnpm test:unit`.
- **Risks / compat**:
  - The payload change is additive, and existing listeners ignore the extra keys.
  - No OS-level notification: `tauri-plugin-notification` is not a dependency. A user with a hidden window sees the
    toast when they reopen it.
  - Toast noise is bounded. A switch happens only after a request succeeds on a non-current provider and
    `logical_target_changed` is set (`failover_switch.rs:113-123`), and the toast id dedupes.
- **Depends on**: FEARCH-28 (soft: same `provider-switched` listener region in App.tsx; land after it if both are
  selected, and add the toast inside its bridge)
- **Review notes**:
  - Both skeptics confirmed the gap.
  - Changes from the review:
    - I dropped the invalidation from this ticket. Skeptic 2 showed that the "not even refreshed" claim is mostly
      wrong, and FEARCH-28 owns per-app invalidation.
    - Empty `expected_current` is now handled.
    - The single-listener coordination with FEARCH-28 / FEARCH-18 is spelled out.
  - Implementer pitfall: `useTauriEvent` calls handlers as `void handler(payload)`. Keep this handler synchronous.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="feat-14"></a>

### FEAT-14: Import several MCP servers at once from a pasted mcpServers/servers JSON, reusing the deep-link batch import
- **Origin**: new
- **Type**: feature
- **Priority**: P2
- **Effort**: M
- **Files**: [owner: FEUX + SYNC] src-tauri/src/deeplink/mcp.rs, src-tauri/src/commands/mcp.rs, src-tauri/src/lib.rs, src/lib/api/mcp.ts, src/utils/mcpBundle.ts (new), src/components/mcp/mcpSpecRules.ts (new), src/components/mcp/useMcpValidation.ts, src/components/mcp/McpBulkImportDialog.tsx (new), src/components/mcp/UnifiedMcpPanel.tsx, src/App.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/utils/mcpBundle.test.ts (new), tests/components/McpBulkImportDialog.test.tsx (new)
- **Problem**:
  - MCP READMEs and other clients share configs as `{"mcpServers": {"a": {…}, "b": {…}}}`. VS Code uses
    `{"servers": {…}, "inputs": […]}`.
  - The MCP header offers only "Import existing" (from the installed apps' live files) and "Add"
    (`App.tsx:1339-1358`).
  - The form's paste parser unwraps only single-key objects (`src/utils/formatters.ts:26-61`). FU-04 (FEUX) fixes the
    single-entry wrapper but rejects multi-entry pastes with `singleServerObjectRequired`. A user with five servers
    must split the JSON and paste five times.
  - The backend already has a batch importer for exactly this format, `import_mcp_from_deeplink`
    (`deeplink/mcp.rs:71-208`). It provides:
    - id validation (`validate_deeplink_mcp_id`: non-empty, no surrounding whitespace, ≤ 128 chars, no control
      characters);
    - `validate_server_spec` for new entries;
    - per-entry `failed` reporting;
    - defined semantics for existing ids: merge the app flags and keep the stored spec.
    It is reachable only through `ccswitch://` deep links.
- **Proposed solution**:
  1. Backend (SYNC-owned file):
     - Move the loop of `import_mcp_from_deeplink` verbatim into `pub(crate) fn import_mcp_server_map(state:
       &AppState, servers: &serde_json::Map&lt;String, Value>, target_apps: &McpApps, store_only: bool) ->
       Result&lt;McpImportResult, AppError>`.
     - `import_mcp_from_deeplink` calls it after its own parsing.
     - New command `import_mcp_servers_json(servers: Map&lt;String, Value>, apps: McpApps) -> Result&lt;McpImportResult,
       String>` in `commands/mcp.rs`:
       - rejects an empty map and maps with more than 100 entries;
       - sets `store_only = apps has no enabled app`;
       - runs on the blocking pool;
       - is registered in `lib.rs`.
  2. Pure rules: extract the structure checks of `validateJsonConfig` (`useMcpValidation.ts:60-95`) into
     `mcpSpecRules.ts` as `checkMcpSpecShape(spec): "commandRequired" | "urlRequired" | "invalidType" | null`. The
     hook keeps translating the result; its behaviour is unchanged.
  3. `src/utils/mcpBundle.ts`, `parseMcpServersBundle(text)` returns `{ servers: Array<{ id, spec, issue?:
     SpecIssue | "invalidId", hasInputPlaceholder: boolean }>, error?: "invalidJson" | "notObject" | "noServers" }`.
     - Accepted inputs:
       - `{"mcpServers": {…}}`;
       - `{"servers": {…}}` (top-level `inputs` ignored);
       - a bare map of id → object, where every value has `command`, `url` or `type`;
       - a single `"id": {…}` fragment.
     - Ids are checked with the same rules as `validate_deeplink_mcp_id`.
     - `hasInputPlaceholder` flags `${input:` strings.
  4. `McpBulkImportDialog`, opened by a new "Import JSON" header button through
     `UnifiedMcpPanelHandle.openBulkImport()`:
     - JSON input.
     - Preview rows with checkboxes. Valid new ids are checked by default; rows with an issue are disabled and show
       the localized reason.
     - Existing ids are labelled "Already exists — will be enabled for the selected apps; its config is kept"
       (merge semantics, no overwrite).
     - Per-app target toggles, with the same defaults as the add form.
     - "Import N" makes one `mcpApi.importServersJson(selectedMap, apps)` call.
     - One summary toast ("{{ok}} imported, {{failed}} failed"), listing the failed ids with their errors.
     - Invalidates the same MCP queries as `import_mcp_from_apps` does.
- **Acceptance criteria**:
  - Pasting a three-server `mcpServers` block shows three rows. Importing creates three servers, enabled for the
    selected apps, in one backend call.
  - The VS Code `servers` form (with `inputs`) and a bare map work the same way.
  - An existing id keeps its stored spec and gains the selected apps. No app that was previously enabled is disabled.
  - An entry with an invalid id or spec is reported, either in the preview or in `failed`, and does not block the
    valid ones.
  - Invalid JSON shows an inline error and makes no backend call.
  - The deep-link import behaves exactly as before (its tests in `deeplink/tests.rs:850-975` pass unchanged).
  - The strings exist in all four locales.
- **Test plan**:
  - Rust:
    - `deeplink/mcp.rs` or `commands/mcp.rs` tests with an in-memory `AppState` (as in `deeplink/tests.rs`):
      `import_server_map_merges_apps_for_existing_ids_and_keeps_spec`,
      `import_server_map_reports_invalid_ids_and_specs_per_entry`,
      `import_server_map_store_only_when_no_apps`.
    - Existing deep-link tests must pass unchanged.
  - Vitest:
    - `tests/utils/mcpBundle.test.ts`: the wrapper, the VS Code form with `inputs`, a bare map, a fragment, invalid
      JSON, an array, an empty map, an invalid id, mixed valid and invalid entries, and the `${input:` flag.
    - `tests/components/McpBulkImportDialog.test.tsx`: existing ids are labelled; only checked rows are sent; one
      backend call; the partial-failure summary toast.
    - The existing `tests/hooks/useMcpValidation.test.tsx` stays green.
  - Run `cargo test import_server_map`, `cargo test --test deeplink_import`, `pnpm test:unit`, `pnpm typecheck`.
- **Risks / compat**:
  - New command; the deep-link behaviour is unchanged.
  - Each server is still upserted individually, so there is one live-config write per server. SYNC-13 (backlog)
    batches those writes; until then the cost is fine for a handful of servers.
  - FU-04's multi-entry message can later point to "Import JSON".
- **Depends on**: none (coordinate with FU-04 on `formatters.ts` / MCP form, and with SYNC-13 on `services/mcp.rs`)
- **Review notes**:
  - Both skeptics found the existing backend batch importer. The frontend-only design would have created a second
    pipeline that:
    - skips id validation (`upsert_mcp_server` does not validate ids, and pasted ids become keys in
      `~/.claude.json` and Codex `[mcp_servers.<id>]`);
    - overwrites existing specs;
    - can disable previously enabled apps, because `upsert_server` removes the server from apps that are unchecked
      now (`services/mcp.rs:35-53`).
  - I rewrote the ticket to reuse the deep-link core with merge semantics. I also added the pure-rule extraction from
    the hook, and the handling of VS Code `inputs` and `${input:` placeholders.
  - Correction to skeptic 1: reusing the deep-link loop does **not** give "one live-config pass". It still calls
    `upsert_server` per entry.
  - Implementer pitfalls:
    - Move the loop verbatim. Do not change the deep-link `enabled=false` semantics.
    - Do not trim ids on the frontend. The backend rejects surrounding whitespace on purpose.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="feat-12"></a>

### FEAT-12: Resume sessions in a terminal on Linux through the user's shell, and validate the resume command
- **Origin**: new
- **Type**: feature
- **Priority**: P2
- **Effort**: M
- **Files**: [owner: SHELL] src-tauri/src/commands/session_manager.rs, src-tauri/src/session_manager/terminal/mod.rs, src-tauri/src/commands/misc/terminal.rs, src/components/sessions/SessionManagerPage.tsx, tests/components/SessionManagerPage.test.tsx
- **Problem**:
  - Session resume works only on macOS:
    - `launch_terminal` returns `Err("Terminal resume is only supported on macOS")` on every other OS
      (`session_manager/terminal/mod.rs:13-15`);
    - the frontend gates on `isMac()` (`SessionManagerPage.tsx:596`, `:1714`) and otherwise only copies the command.
  - Linux already has everything needed to launch a terminal:
    `pub(crate) fn launch_terminal_running(command_line, label)` (`commands/misc/terminal.rs:898-1069`, used by
    `commands/hermes.rs:139`) opens the user's preferred terminal on macOS, Linux and Windows. It runs a private,
    self-deleting script that ends with "Press Enter to close".
  - A terminal spawned from the GUI inherits the desktop PATH. That is why the provider launcher runs its command
    through the user's interactive shell (`build_provider_command_line` / `provider_command_flag_for_shell`,
    `terminal.rs:78-106`: `-ic`, or `-lic` for zsh). Running `claude --resume …` directly under `sh` often fails
    for nvm, volta or `~/.local/bin` installs.
  - `launch_session_terminal` executes a frontend-supplied `command` (`commands/session_manager.rs:28-58`).
    `launch_terminal_running` documents that its input must be trusted. Legitimate resume commands come from five
    backend templates, each guarded by `is_safe_session_id` (`providers/utils.rs:257`):
    - `claude --resume <id>`
    - `codex resume <id>`
    - `gemini --resume <id>`
    - `grok --resume <id>`
    - `opencode -s <id>`
- **Proposed solution**:
  1. In `session_manager/terminal/mod.rs`, add the pure `pub(crate) fn validate_resume_command(command: &str) ->
     Result<(), String>`.
     - It accepts exactly the five templates above: single spaces, nothing trailing, and an id that passes
       `is_safe_session_id`.
     - Call it at the start of `launch_session_terminal` on every platform, before any dispatch. Legitimate calls
       always pass it.
  2. In `commands/misc/terminal.rs`:
     - Make `get_user_shell` and `shell_single_quote` `pub(crate)`.
     - Add the pure `pub(crate) fn build_user_shell_command_line(shell: &str, inner: &str) -> String`, which returns
       `'<shell>' <provider_command_flag_for_shell(shell)> '<inner>'`.
     - Refactor `build_provider_command_line` to use it, keeping its output byte-identical.
  3. In `commands/session_manager.rs`, add a `#[cfg(target_os = "linux")]` branch:
     - Build `inner = build_shell_command(&command, cwd)?`. This is the existing `cd '<cwd>' && <command>`, with the
       `quote_cwd_for_shell` refusal (make it `pub(crate)`).
     - Then `line = build_user_shell_command_line(&get_user_shell(), &inner)`.
     - Then call `crate::commands::misc::launch_terminal_running(&line, "session_resume")` inside `spawn_blocking`.
     - The macOS path is unchanged. Windows keeps returning the error, so the frontend copy fallback still applies.
  4. Frontend:
     - `const canLaunchResume = isMac() || isLinux();` gates both `handleResume` (`:596`) and the Resume button
       (`:1714`).
     - On error, Linux uses the existing fallback: copy the command, then show the error toast.
- **Acceptance criteria**:
  - `validate_resume_command` accepts each of the five templates with a UUID id. It rejects extra tokens
    (`claude --resume abc; rm -rf ~`, `… && x`), an unknown binary, a leading `-` id, and quotes or `$(`.
  - On Linux, the generated command line runs the resume command through `$SHELL -ic`, or `-lic` for zsh, after
    `cd`-ing into the single-quoted project dir. An unquotable dir (newline, backslash) is refused with the existing
    error.
  - `build_provider_command_line`'s output is unchanged (its existing tests pass).
  - On Linux the Resume button is visible and calls `launch_session_terminal`. When the call is rejected, the command
    is copied and the error toast is shown.
  - macOS behaviour is unchanged apart from the validation. Windows still copies the command.
- **Test plan**:
  - Rust, `session_manager/terminal/mod.rs`: `validate_resume_command_accepts_every_provider_template` (one case per
    provider template; note in a comment that new templates must be added here) and
    `validate_resume_command_rejects_injection_and_unknown_commands`.
  - Rust, `commands/misc/terminal.rs`: `user_shell_command_line_uses_interactive_flag` (bash → `-ic`, zsh → `-lic`,
    sh → `-c`) and `user_shell_command_line_quotes_inner_cd_and_command` (cwd with a space and a `'`).
  - Vitest, `tests/components/SessionManagerPage.test.tsx`: mock `@/lib/platform` (`isLinux` true, `isMac` false).
    Resume is visible and calls `launch_session_terminal`; when the call is rejected, the command is copied.
  - Run `cargo test validate_resume_command user_shell_command_line`, `pnpm test:unit`.
- **Risks / compat**:
  - The terminal spawn itself cannot be verified in CI; only the pure builders and the validator are tested. Say so
    in the PR.
  - After the agent CLI exits, the window shows "Press Enter to close" instead of staying in a shell. That is
    acceptable for a resume action.
  - The validator is new on macOS too. It only rejects commands that no backend template produces.
- **Depends on**: none (SHELL-27 refactors the Linux internals of `launch_terminal_running`; this ticket only calls
  it, so the order is free and only a rebase may be needed. SHELL-23 extends the same table.)
- **Review notes**:
  - Both skeptics confirmed the gap and found two design flaws:
    - the resume command ran under plain `sh`, so it misses the user's PATH;
    - step 1 duplicated SHELL-27.
  - Skeptic 2 also pointed to the existing `launch_terminal_running`. Reusing it removes the candidate-list refactor
    and the script writer from this ticket, so it no longer depends on SHELL-27.
  - Added from skeptic 2: the IPC command validation. Extending a launcher that runs a frontend-supplied string to
    Linux widens that surface.
  - Implementer pitfalls:
    - Do not add a third Linux candidate table.
    - Do not pass the session label from the frontend. It is used in a temp-file name and an `echo`; use the constant
      `"session_resume"`.
    - Take only the flag logic from `provider_command_flag_for_shell`. Do not reuse `build_exec_line` /
      `build_final_shell_cd_command`: they build the provider launcher's trailing interactive shell, which
      `launch_terminal_running`'s "Press Enter to close" ending replaces.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="feat-06"></a>

### FEAT-06: Add the promised "Import existing" action to the Prompts panel and stop naming imported/backup prompts in Chinese only
- **Origin**: new
- **Type**: feature
- **Priority**: P2
- **Effort**: S
- **Files**: [owner: FEUX] src/components/prompts/PromptPanel.tsx, src/components/prompts/PromptFormPanel.tsx, src/components/prompts/promptFiles.ts (new), src/hooks/usePromptActions.ts, src/App.tsx, src-tauri/src/services/prompt.rs, src-tauri/src/tray.rs (expose the language detector), src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/PromptPanel.import.test.tsx (new), src-tauri/tests/prompt_service.rs
- **Problem**:
  - The Prompts empty state says "Click the button above to add or import prompts" (`en.json:1929`, key
    `prompts.emptyDescription`), and `prompts.import` ("Import Existing", `en.json:1920`) exists. But the header has
    only Add (`App.tsx:1322-1332`), and `PromptPanelHandle` exposes only `openAdd` (`PromptPanel.tsx:17-19`).
  - The whole import path is unreachable:
    - the command `import_prompt_from_file` (`commands/prompt.rs:52-58`);
    - `PromptService::import_from_file` (`services/prompt.rs:209-236`);
    - `promptsApi.importFromFile` (`src/lib/api/prompts.ts:31`);
    - `usePromptActions.importFromFile` (`:129-139`), which `PromptPanel.tsx:35-42` never destructures.
  - Hand edits to the live file are not lost: `enable_prompt` backfills them into the enabled prompt or into a backup
    prompt (`services/prompt.rs:159-183`), and disabling backfills too (`:56-88`). What is missing is the explicit,
    named, de-duplicated import that the UI promises.
  - The backend hard-codes Chinese text in two places that every user reaches:
    - import: `format!("导入的提示词 {}", …)` / `"从现有配置文件导入"` (`services/prompt.rs:224,228`);
    - the automatic backup prompt in `save_live_backup_prompt`: `"原始提示词 {}"` / `"自动备份的原始提示词"`
      (`:133,137`). This one is created on ordinary enable/disable switches.
    The first-launch import uses English (`:285-291`). English, Japanese and zh-TW users get Chinese entries in their
    prompt list.
- **Proposed solution**:
  1. Backend labels:
     - Add `fn prompt_labels(language: &str) -> PromptLabels { imported_name, imported_description, backup_name,
       backup_description }` in `services/prompt.rs`, with en/zh/zh-TW/ja entries and English as the default. This
       follows the tray precedent `TrayTexts::from_language`.
     - The effective language is `settings.language`, or, when that is unset, the system language. Expose
       `tray::detect_system_tray_language` (`tray.rs:89`) as `pub(crate)` (or move it to a shared helper) and reuse
       it.
     - Use the labels in `import_from_file` and `save_live_backup_prompt`. The name keeps the
       `"<label> YYYY-MM-DD HH:MM"` shape.
     - The command signature does not change.
  2. Backend robustness in `import_from_file`:
     - Return `AppError::InvalidInput` for a whitespace-only file.
     - Make the id unique with a suffix loop, as `save_live_backup_prompt` already does, so two imports within one
       second cannot overwrite each other.
  3. Shared filename helper: move `filenameMap` out of `PromptFormPanel.tsx:29-38` into
     `src/components/prompts/promptFiles.ts` as `promptFileName(appId)`, and use it in both places. Do not create a
     second mirror.
  4. `PromptPanel.openImport()`:
     - Fetch the live content on demand with `promptsApi.getCurrentFileContent(appId)`. Do not use the hook's
       `currentFileContent` state, which FEUX-26 removes.
     - If the result is `null` or whitespace only, show `prompts.importNoFile` ("No {{filename}} found") and stop.
     - If an existing prompt has the same trimmed content, show `prompts.importAlreadyExists` ("Already imported as
       {{name}}") and stop.
     - Otherwise call `importFromFile` and reload.
     - Add `openImport` to `PromptPanelHandle`.
  5. `App.tsx` prompts header: add an "Import Existing" ghost button (`prompts.import`, `Download` icon) before Add.
     It calls `promptPanelRef.current?.openImport()`. The empty-state text then becomes true.
- **Acceptance criteria**:
  - On the Claude prompts view, "Import Existing" creates one disabled prompt whose content equals the current
    CLAUDE.md. With language `en`, its name starts with the English label.
  - Importing the same file again creates nothing and shows the "already imported" notice.
  - A missing or whitespace-only file shows the localized "No … found" message and makes no import call.
  - With language `en`, `ja` or `zh-TW`, a backup prompt created by `enable_prompt` has a name in that language.
  - An import never writes the live prompt file. This already holds by construction: a disabled upsert of a new id
    only saves the row (`services/prompt.rs:58-62`).
  - The new keys exist in all four locales.
- **Test plan**:
  - Rust:
    - `services/prompt.rs` unit test `prompt_labels_cover_all_languages_and_default_to_english`.
    - `src-tauri/tests/prompt_service.rs`: `import_from_file_rejects_whitespace_only_file`,
      `import_from_file_twice_in_same_second_creates_two_ids`, and
      `backup_prompt_uses_language_labels_from_settings` (set `language = "en"` in the test settings; assert that the
      name contains no CJK characters).
    - The existing `import_from_file_does_not_clear_live_file` (`:173`) must still pass.
  - Vitest, new `tests/components/PromptPanel.import.test.tsx`: the import calls `import_prompt_from_file`;
    duplicate content is skipped; a missing file and a whitespace-only file are skipped without an import call; the
    header button calls `openImport`.
  - Run `pnpm test:unit`, `cargo test --test prompt_service`, `cargo test prompt_labels`.
- **Risks / compat**:
  - No IPC change. Existing prompts keep their stored names.
  - Prompts that SYNC-05 backfills on disable are unaffected.
  - `PromptPanel.tsx` and `usePromptActions.ts` are also edited by FEUX-26 and FEAT-07; put them in one batch, or
    rebase.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the dead import path and the hard-coded names.
  - Changes from the review:
    - The problem statement now reflects the existing backfill.
    - `openImport` fetches on demand, which resolves the conflict with FEUX-26.
    - The backup-prompt names are fixed here too. Both skeptics asked for this, and it is the more frequent path.
    - Empty files are treated as missing.
    - The existing `filenameMap` is reused.
  - I moved localization to a backend label table instead of passing names over IPC. One table serves both import and
    backup, and backup prompts are created from backend paths (tray/profile `enable_prompt`) where no frontend label
    exists.
  - Implementer pitfall: tests that set the language must use the existing test-home/settings guard. Do not mutate
    global settings without `#[serial]`.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="feat-11"></a>

### FEAT-11: Extend project profiles to Gemini CLI
- **Origin**: new
- **Type**: feature
- **Priority**: P2
- **Effort**: M
- **Files**: [owner: CONFIG] src-tauri/src/services/profile.rs, src-tauri/src/commands/profile.rs, src-tauri/src/tray.rs, src-tauri/tests/profile_roundtrip.rs, src/lib/api/profiles.ts, src/lib/query/profiles.ts, src/components/profiles/scope.ts, src/components/profiles/ProfileSwitcher.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json
- **Problem**:
  - Project profiles (v3.17.0) snapshot a provider, MCP, Skills and the active prompt for each scope. Gemini CLI has
    all four dimensions: its providers, `McpApps.gemini`, `SkillApps.gemini` and GEMINI.md (`prompt_files.rs:24`).
    Yet it has no scope.
  - The scope is hard-wired to three values in these places:
    - `enum ProfileScope { Claude, ClaudeDesktop, Codex }`, `ALL: [ProfileScope; 3]`, `as_str`, `parse`
      (`services/profile.rs:31-66`);
    - `apps` / `for_app` (`:68-85`);
    - `PerApp<T>` and `get` / `get_mut` (`:88-114`);
    - `CurrentProfileIds` (`commands/profile.rs:43-49`) and its fill-in (`:101-115`);
    - the tray scope label match (`tray.rs:741-745`);
    - `APP_PROFILE_SCOPE` / `SCOPE_SLOT_KEYS` (`scope.ts:9-21`);
    - the TS types (`src/lib/api/profiles.ts:9-54`);
    - `CURRENT_ID_KEY` (`ProfileSwitcher.tsx:46-50`);
    - `useApplyProfileMutation`'s provider invalidations (`src/lib/query/profiles.ts:123-129`: claude,
      claude-desktop and codex only).
  - So `ProfileSwitcher` renders nothing on the Gemini tab (`ProfileSwitcher.tsx:78-80`).
- **Proposed solution**:
  1. Backend:
     - Add `ProfileScope::Gemini` (`"gemini"`) to the enum, `ALL`, `as_str`, `parse`, `apps` (`&[AppType::Gemini]`)
       and `for_app`.
     - Add `pub gemini: T` to `PerApp<T>`, with `get` / `get_mut` arms. Struct-level `#[serde(default)]` makes old
       payloads deserialize with `gemini: None`.
     - Update every `PerApp { … }` literal; the compiler lists them (about 8 in `src-tauri/src` and
       `src-tauri/tests`).
     - Add `gemini` to `CurrentProfileIds` and fill it in `list_profiles`.
     - Add the tray scope label `ProfileScope::Gemini => "Gemini CLI"`.
  2. Snapshot, apply and autosave are generic over `scope.apps()`: takeover disable, provider switch, MCP/Skills
     `plan_toggles`, `enable_prompt` (`services/profile.rs:192-460`). No Gemini-specific logic is expected; the tests
     below verify that.
  3. Frontend:
     - `"gemini"` in `ProfileScope`, `PerApp`, `CurrentProfileIds`, `APP_PROFILE_SCOPE`, `SCOPE_SLOT_KEYS` and
       `CURRENT_ID_KEY`.
     - In `useApplyProfileMutation`, replace the three hard-coded provider invalidations with a loop over the applied
       scope's apps (export a `scopeApps(scope)` helper from `scope.ts`).
     - Add `profiles.switcherTooltip.gemini` and `profiles.createDescription.gemini` in all four locales.
- **Acceptance criteria**:
  - On the Gemini tab, the project switcher appears. "Create from current" saves only the Gemini slots; Claude,
    Claude Desktop and Codex slots stay `null`.
  - Applying that project on the Gemini tab restores the Gemini provider, its enabled MCP servers and Skills, and the
    active GEMINI.md prompt. The other scopes' configs and `current_profile_id_*` markers are untouched. The Gemini
    provider list refreshes without a manual reload.
  - Profiles saved by 3.17/3.18, which have no `gemini` key, load without error, and the frontend sees
    `gemini: null`.
  - The tray Projects menu shows a "Gemini CLI" submenu when Gemini is visible, and `profile_gemini_<uuid>` parses to
    `ApplyProfile(Gemini, …)`.
  - The strings exist in all four locales.
- **Test plan**:
  - Rust, `services/profile.rs` tests: `gemini_scope_parse_as_str_apps_for_app_roundtrip`,
    `payload_without_gemini_key_deserializes_to_none`, `snapshot_current_gemini_only_fills_gemini_slots`.
  - Rust, `src-tauri/tests/profile_roundtrip.rs`: `gemini_profile_create_and_apply_restores_gemini_only`.
  - Rust, `tray.rs` parser test next to the existing ones (`tray.rs:1153-1161`).
  - Vitest:
    - `ProfileSwitcher` renders on the Gemini tab;
    - `hasScopeSnapshot(profile, "gemini")`;
    - applying with scope `gemini` invalidates `["providers","gemini"]`.
  - Run `cargo test profile`, `cargo test --test profile_roundtrip`, `pnpm test:unit`, `pnpm typecheck`.
- **Risks / compat**:
  - Older builds that sync the same DB ignore the `gemini` key. If such a build re-snapshots a profile, it drops the
    Gemini slot (`update` → re-serialize). Document this in the CHANGELOG.
  - No migration: the payload is JSON, and `current_profile_id_gemini` is a new settings key.
- **Depends on**: none (if FU-21's `satisfies Record<ProfileScope, true>` i18n guard lands first, extend it; it
  will fail typecheck until `gemini` is added)
- **Review notes**:
  - Both skeptics confirmed this, and the compat note is correct.
  - Added from the review:
    - `src/lib/query/profiles.ts`: without it the Gemini list does not refresh after an apply;
    - the explicit TS type edits;
    - the `switcherTooltip.gemini` key;
    - the `PerApp` literal churn;
    - coordination with FU-21's guard.
  - Implementer pitfall: keep `ProfileDto::from` re-serializing the parsed payload (`commands/profile.rs:20-40`), so
    old rows reach the frontend as `null`, not `undefined`. `hasScopeSnapshot` relies on `!== null`.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="feat-08"></a>

### FEAT-08: Add a "Copy diagnostics" button that copies a redacted environment report for bug reports
- **Origin**: new
- **Type**: feature
- **Priority**: P2
- **Effort**: M
- **Files**: [owner: SHELL] src-tauri/src/commands/diagnostics.rs (new), src-tauri/src/commands/mod.rs, src-tauri/src/lib.rs, src-tauri/src/panic_hook.rs (make `get_system_info` pub(crate)), src-tauri/src/database/mod.rs (public `user_version()` wrapper if needed), src/lib/api/settings.ts, src/components/settings/AboutSection.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/AboutSection.diagnostics.test.tsx (new), tests/msw/handlers.ts
- **Problem**:
  - The bug template asks for the version, OS and affected app, and says logs help
    (`.github/ISSUE_TEMPLATE/bug_report.yml:20-63`). Users collect this from several screens, and some facts are not
    shown anywhere:
    - the version is in About;
    - the proxy state is in the proxy panel;
    - custom config dirs are in Settings;
    - the DB schema version (`SCHEMA_VERSION = 15`, `database/mod.rs:56`, versus the stored `user_version`) and
      portable mode appear nowhere.
  - The log is deleted at every start (`lib.rs:346-348`), so state that is not captured before a restart is lost.
  - Opening the log folder is SHELL-21's job and is out of scope here.
- **Proposed solution**:
  1. New `commands/diagnostics.rs`:
     - `pub struct DiagnosticsInfo { app_version, os_arch, portable, config_dir, db_user_version, schema_version,
       language, visible_apps, apps: Vec&lt;AppDiag>, proxy: ProxyDiag, log_enabled, log_level, log_file_bytes }`.
     - `AppDiag { app, custom_dir_set: bool, provider_count, current_category: Option<String> }`, where the category
       is `official` / third-party / `custom` / none.
     - `ProxyDiag { running, listen: Option<String>, per_app: Vec<(app, takeover, auto_failover)> }`.
  2. Split the collector so the redaction test needs no Tauri runtime:
     - `fn collect_app_summaries(db: &Database, settings: &AppSettings) -> Result<Vec<AppDiag>, AppError>`. It reads
       only counts, categories and booleans.
     - `fn render_diagnostics(info: &DiagnosticsInfo, home: Option<&Path>) -> String`. It is pure and outputs a fenced
       plain-text block. Paths under `home` are rewritten to `~/…`.
     - `#[tauri::command] async fn get_diagnostics_report(app: AppHandle, state: State<'_, AppState>) ->
       Result&lt;String, String>` gathers the inputs from these sources:
       - `app.package_info().version`;
       - `panic_hook::get_system_info()` (`panic_hook.rs:47`, made `pub(crate)`);
       - the `portable.ini` check (`commands/misc.rs:78-85`; extract a sync helper);
       - `get_app_config_dir()`;
       - the stored `user_version` (`schema.rs:2803` `get_user_version`, via a small public `Database` wrapper);
       - `crate::settings::get_settings()`;
       - `state.proxy_service.get_status().await` and the per-app proxy config;
       - `db.get_log_config()` (`dao/settings.rs:313`);
       - `fs::metadata(get_log_dir().join("cc-switch.log"))`.
       It then calls the two helpers.
     - Register it in `lib.rs`.
  3. Never include API keys, tokens, provider names, base URLs, `custom_endpoints`, header values, env values or
     custom config dir paths (custom dirs are booleans only).
  4. Frontend: `settingsApi.getDiagnosticsReport()`. `AboutSection` gets a "Copy diagnostics" outline button that
     writes the report with `navigator.clipboard.writeText` and shows the toast `settings.diagnosticsCopied`
     ("Diagnostics copied — paste them into your bug report"). On failure it shows `settings.diagnosticsFailed`.
- **Acceptance criteria**:
  - The report contains every field listed in step 1. Home paths appear as `~/…`.
  - A provider with `ANTHROPIC_AUTH_TOKEN`, `ANTHROPIC_BASE_URL`, a distinctive name and a `custom_endpoints` URL
    produces a report that contains none of those four strings (asserted).
  - Clicking the button copies the command's output and shows the toast.
  - The strings exist in all four locales.
- **Test plan**:
  - Rust, `commands/diagnostics.rs` tests:
    - `render_diagnostics_replaces_home_with_tilde`.
    - `render_diagnostics_lists_required_sections`.
    - `collect_app_summaries_never_contains_secrets`: `Database::memory()`, insert the provider above, render, and
      assert the four strings are absent.
    - `collect_app_summaries_reports_custom_dir_as_bool_only`.
  - Vitest, `tests/components/AboutSection.diagnostics.test.tsx`: calls the command, writes to a stubbed clipboard,
    and shows the toast.
  - Run `cargo test diagnostics`, `pnpm test:unit`.
- **Risks / compat**:
  - New command only. The report is plain text for humans, so its format can change freely.
  - A config dir outside `$HOME`, as in portable mode, appears verbatim. Users see the text before they paste it.
- **Depends on**: none
- **Review notes**:
  - Both skeptics found that the "Open log folder" half duplicates SHELL-21, so I removed it.
  - Following skeptic 1, the collector takes `&Database` plus a settings snapshot, so the redaction test runs without
    an `AppHandle`. Skeptic 2 asked to extend the redaction assertion to `custom_endpoints`; done.
  - Coordinate with DEVEX-27 ("Report a bug" in About, which pre-fills version, OS, portable mode and language into
    a URL):
    - If both are selected, put "Copy diagnostics" in the same About row as "Report a bug".
    - In DEVEX-27's new `environment` textarea description, ask users to paste the copied diagnostics.
    - Do not stuff the full report into the issue URL (length limit).
  - Also note SHELL-14, which keeps the previous session's log and complements this ticket.
  - Implementer pitfalls:
    - The proxy calls are async. Keep the DB reads outside `.await` points while holding no locks.
    - Print `listen` as-is. It is the user's own proxy config, usually `127.0.0.1:<port>`, and contains no
      secrets.
- **Verdict**: ACCEPT_WITH_CHANGES

---
