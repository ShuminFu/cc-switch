# FEARCH — Frontend architecture & provider forms

Reviewed tickets selected for the next phase. Each ticket was drafted by an area auditor, then checked by two independent adversarial skeptics against the code at commit `c06bf59`, then ruled on and amended by a design reviewer. **Review notes** override the original proposal wherever they disagree.

| Ticket | Batch | Type | Priority | Effort | Title |
|---|---|---|---|---|---|
| [FEARCH-01](#fearch-01) | B16 (wave 1) | fix | P1 | M | Read the live settingsConfig in the Claude form hooks so JSON-editor edits are not reverted |
| [FEARCH-02](#fearch-02) | B16 (wave 1) | fix | P1 | S | Block Codex/Gemini submit on invalid auth.json / config JSON instead of silently saving the stale config |
| [FEARCH-03](#fearch-03) | B16 (wave 1) | perf | P2 | S | Only poll provider health for cards that display it (proxy running and in failover queue) |
| [FEARCH-04](#fearch-04) | B17 (wave 1) | perf | P2 | S | Stop re-rendering the whole App every 2 s while the proxy runs; delete dead duplicate proxy hooks |
| [FEARCH-07](#fearch-07) | B17 (wave 1) | fix | P2 | S | Surface provider-list load failures instead of rendering an empty list |
| [FEARCH-08](#fearch-08) | B17 (wave 1) | fix | P2 | S | Handle failures and re-entry in the provider remove/delete confirmation flow |
| [FEARCH-09](#fearch-09) | B16 (wave 1) | fix | P2 | S | Honor the Hermes provider-key rename in EditProviderDialog |
| [FEARCH-10](#fearch-10) | B17 (wave 1) | fix | P2 | S | Include the Hermes config dir in settings sanitization and live re-sync detection |
| [FEARCH-17](#fearch-17) | B16 (wave 1) | fix | P2 | S | Share one "provider needs local routing" rule between the switch warning and the card badge (and warn for gemini_native) |

---

<a id="fearch-01"></a>

### FEARCH-01: Read the live settingsConfig in the Claude form hooks so JSON-editor edits are not reverted
- **Type**: fix
- **Priority**: P1
- **Effort**: M
- **Files**: `src/components/providers/forms/ProviderForm.tsx`, `src/components/providers/forms/hooks/useApiKeyState.ts`, `src/components/providers/forms/hooks/useBaseUrlState.ts`, `src/components/providers/forms/hooks/useModelState.ts`, `src/components/providers/forms/hooks/useTemplateValues.ts`, `src/components/providers/forms/hooks/useCommonConfigSnippet.ts`, `tests/hooks/useApiKeyState.test.tsx`, `tests/hooks/useModelState.test.tsx`, `tests/hooks/useBaseUrlState.test.tsx` (new), `tests/hooks/useCommonConfigSnippet.test.tsx` (new)
- **Problem**:
  - **Snapshots**: ProviderForm hands render-time snapshots of the form value to the Claude helper hooks:
    `form.getValues("settingsConfig")` at `ProviderForm.tsx:449` (useApiKeyState), `:460` (useBaseUrlState),
    `:479` (useModelState), `:716` (useTemplateValues) and `:729` (useCommonConfigSnippet).
  - **Editor writes do not re-render ProviderForm**:
    - The Claude JSON editor writes with a plain `form.setValue` (`ProviderForm.tsx:2466-2467`,
      `<CommonConfigEditor value={form.getValues("settingsConfig")} onChange={(value) => form.setValue("settingsConfig", value)} />`).
    - In RHF 7.65, `setValue` re-renders the `useForm` host only for watched names. `settingsConfig` is never
      watched; only `websiteUrl` and `name` are.
  - **The editor knows**: CommonConfigEditor documents this and mirrors the prop into local state
    (`CommonConfigEditor.tsx:56-62`):
    ```ts
    // Mirror value prop to local state so checkbox toggles and JsonEditor stay in sync
    // (parent uses form.getValues which doesn't trigger re-renders)
    const [localValue, setLocalValue] = useState(value);
    useEffect(() => { setLocalValue(value); }, [value]);
    ```
  - **Stale handlers**: the hooks' mutating handlers rebuild the whole JSON from the stale snapshot:
    - `useApiKeyState.ts:55-82`: `setApiKeyInConfig(initialConfig || "{}", ...)`.
    - `useBaseUrlState.ts:91-110`: `JSON.parse(settingsConfig || "{}")`.
    - `useModelState.ts:150`: `latestConfigRef.current = settingsConfig`, assigned at render.
    - `useTemplateValues.ts:216-254` and `useCommonConfigSnippet.ts:203-227` (toggle) and `:230-290` (snippet
      change).
  - **Repro**:
    1. Hand-edit the Claude JSON, for example add an `env` var.
    2. Type in the API key, base URL, any model field or a template field, or toggle common config.
    3. The handler writes JSON built from the pre-edit value, and CommonConfigEditor re-syncs to it. The manual
       edit is lost silently.
  - **Derived fields**: the API key, base URL and model inputs do not follow JSON edits until some unrelated
    re-render.
  - **Already-correct sibling hooks**: OpenCode/OpenClaw/Hermes already use the correct pattern
    (`getSettingsConfig: () => form.getValues("settingsConfig")`, `ProviderForm.tsx:865,886,898`). Their editors
    at `:2406-2407` and `:2431-2432` are not affected.
  - **Gemini is not affected**: its handlers go through `updateGeminiEnvField`, which reads live (`:776-812`).
    `useBaseUrlState.handleGeminiBaseUrlChange` has no caller.
- **Proposed solution**:
  1. **Getter (the data-loss fix)**:
     - Add optional `getSettingsConfig?: () => string` to `useApiKeyState`, `useBaseUrlState`, `useModelState`,
       `useTemplateValues` and `useCommonConfigSnippet`.
     - Every handler that builds a new config reads `getSettingsConfig?.() ?? <prop>` at call time:
       - `handleApiKeyChange` and `handleClaudeBaseUrlChange`;
       - `handleModelChange`: replace the `latestConfigRef` read;
       - `handleTemplateValueChange`;
       - `handleCommonConfigToggle` and both branches of `handleCommonConfigSnippetChange`;
       - the one-shot edit-mode and new-mode init effects of `useCommonConfigSnippet`.
     - ProviderForm passes one memoized `getSettingsConfig = useCallback(() => form.getValues("settingsConfig"), [form])`.
  2. **Display**:
     - Add `const watchedSettingsConfig = useWatch({ control: form.control, name: "settingsConfig" }) ?? ""`.
     - Pass it, instead of the `getValues` snapshots, as `initialConfig`/`settingsConfig` to those five hooks
       and as CommonConfigEditor's `value`.
     - Also use it for the render-time reads at `:2093-2094` and `:2223`.
  3. **Guard against transient invalid JSON**: in `useModelState`'s sync effect (`:155-178`), return early,
     without touching `lastConfigRef`, when `JSON.parse(settingsConfig)` throws. This mirrors
     `useApiKeyState.ts:41-45`.
  4. Keep the `isUpdatingRef` / `isUserEditingRef` / `isUpdatingFromCommonConfig` guards unchanged.
- **Acceptance criteria**:
  - In the Claude form, a JSON-editor edit followed by an API key, base URL, model field or template value change,
    or a common-config toggle, produces a config that contains both the manual edit and the field change.
  - After editing `env.ANTHROPIC_BASE_URL` in the JSON editor, the Base URL input shows the new value.
  - Typing a transiently invalid JSON does not clear the model inputs.
  - ProviderForm passes no `form.getValues("settingsConfig")` value as a hook argument. Getter callbacks are
    allowed.
  - `pnpm typecheck` and `pnpm test:unit` pass.
- **Test plan**:
  - `tests/hooks/useApiKeyState.test.tsx`: `"handleApiKeyChange merges into the latest config returned by getSettingsConfig"`.
    1. Render with config A.
    2. Point the getter at config B (an extra env key) without rerendering.
    3. Call `handleApiKeyChange("k")`.
    4. Assert the `onConfigChange` payload contains both the extra key and the token.
  - `tests/hooks/useBaseUrlState.test.tsx` (new):
    - `"handleClaudeBaseUrlChange uses getSettingsConfig"`;
    - `"syncs baseUrl when settingsConfig prop changes"`;
    - `"ignores invalid JSON prop"`.
  - `tests/hooks/useModelState.test.tsx`:
    - `"handleModelChange preserves keys added after last render"`;
    - `"does not clear model fields when settingsConfig is transiently invalid"`.
  - `tests/hooks/useCommonConfigSnippet.test.tsx` (new): mock `@/lib/api` `configApi`.
    `"handleCommonConfigToggle merges the snippet into the getter's config"`.
  - Run `pnpm vitest run tests/hooks` and `pnpm typecheck`.
- **Risks / compat**:
  - `useWatch` re-renders ProviderForm (about 2.6k lines) on every JSON keystroke.
  - If typing lag is noticeable, feed a debounced copy of the watched value (150 ms) to the display-only props.
    The handlers keep using the getter, so correctness does not depend on render timing.
  - No persisted-data change.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 confirmed the bug by reading RHF 7.65's `setValue` and re-render logic.
  - The scope is corrected to Claude only. Gemini uses live reads via `updateGeminiEnvField`. The editors at
    `:2407`/`:2432` are OpenCode/OpenClaw/Hermes and already use the getter pattern.
  - Dropped the `handleGeminiBaseUrlChange` test. The handler has no caller. Leave it untouched or add the getter
    for symmetry, but do not spend time testing it.
  - Added the `useModelState` JSON-validity guard. Without it, `useWatch` would make all model inputs flash empty
    while the user types JSON.
  - Implementer pitfalls:
    - The getter is the required part. Do not drop step 1 or 3 to save time: step 1 is the visible half of the
      fix, and step 3 is mandatory once step 1 is in.
    - Keep the old prop parameters, so the existing hook tests stay valid without the getter.
    - Do not write to refs during render in new code.
    - **FEUX-03** stops JsonEditor from echoing external value changes. This ticket must not depend on that echo.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B16 `fe-provider-forms` (wave 1)

<a id="fearch-02"></a>

### FEARCH-02: Block Codex/Gemini submit on invalid auth.json / config JSON instead of silently saving the stale config
- **Type**: fix
- **Priority**: P1
- **Effort**: S
- **Files**: `src/components/providers/forms/ProviderForm.tsx`, `src/components/providers/forms/helpers/buildAppSettingsConfig.ts` (new), `src/i18n/locales/{en,zh,zh-TW,ja}.json`, `tests/components/buildAppSettingsConfig.test.ts` (new), `tests/components/ProviderForm.codexCatalog.test.ts`
- **Problem**:
  - In `performSubmit` (`ProviderForm.tsx:1284-1336`), both the Codex and Gemini branches catch any parse error
    and fall back to `values.settingsConfig.trim()`:
    ```ts
    if (appId === "codex") {
      try { const authJson = JSON.parse(codexAuth); ... settingsConfig = JSON.stringify(configObj); }
      catch (err) { settingsConfig = values.settingsConfig.trim(); }
    } else if (appId === "gemini") {
      try { ... geminiConfig.trim() ? JSON.parse(geminiConfig) : {} ... }
      catch (err) { settingsConfig = values.settingsConfig.trim(); }
    ```
  - For Codex, the form's `settingsConfig` is only ever set by `form.reset`, to the default
    `{auth:{},config:""}` or to the preset. The editors live in `useCodexConfigState` and are never written back.
    The fallback therefore saves the initial or preset config and drops every TOML, base URL, model and catalog
    edit.
  - For Gemini, only the env key, base URL and model are synced back (`updateGeminiEnvField`), so `config` edits
    and manual env edits are lost.
  - `codexAuthError` is only displayed (`:565`, `:2355`), never checked on submit.
  - `validateCodexAuth` treats empty auth as valid (`useCodexConfigState.ts:172-173`), but `JSON.parse("")`
    throws.
  - Result: a Codex user with an empty or typo'd auth.json saves the old config and gets a success toast.
  - An array Gemini config parses and would be stored as `config: [...]`.
  - The backend requires `auth` to be an object (`src-tauri/src/services/provider/mod.rs:3451-3467`).
- **Proposed solution**:
  1. **Helper module**: create `forms/helpers/buildAppSettingsConfig.ts` with two pure functions.
     - `buildCodexSettingsConfig({ codexAuth, codexConfig, category, catalogModels })` returns
       `{ ok: true; value: string } | { ok: false; error: "authInvalid" | "authNotObject" }`.
       - Empty or whitespace auth becomes `{}`.
       - Valid JSON that is not a plain object (array, null, primitive) gives `authNotObject`.
       - The body is moved verbatim from today's try-block: `setCodexWireApi(..., "responses")` for non-official
         with a non-empty config, `normalizeCodexCatalogModelsForSave`, the default-model fallback, and
         `modelCatalog`.
     - `buildGeminiSettingsConfig({ env, geminiConfig })` returns
       `{ ok: true; value } | { ok: false; error: "configInvalid" | "configNotObject" }`.
       - `env` is the already-parsed object; the caller passes `envStringToObj(geminiEnv)`.
       - An empty config becomes `{}`.
  2. **Move the normalizer**: move `normalizeCodexCatalogModelsForSave` (`ProviderForm.tsx:137`) into the helper
     module and re-export it from ProviderForm.tsx. The helper must not import ProviderForm, which would create a
     cycle, and the existing `ProviderForm.codexCatalog.test.ts` import keeps working.
  3. **Validate early**: in `handleSubmit`, after the existing hard gates and before the soft-issue dialog, run the
     builder for codex/gemini. On `ok: false`, show a toast and `return`:
     - `authInvalid` → `t("providerForm.authJsonError")`.
     - `authNotObject` → `t("providerForm.authJsonRequired")`. Both keys already exist in all 4 locales and are
       unused today.
     - Gemini → new key `providerForm.geminiConfigInvalid`, "Gemini config must be a valid JSON object", in all 4
       locales.
  4. **Rebuild on save**: `performSubmit` rebuilds through the same builders and keeps the same `ok: false`
     guard. It is also reached from the soft-issue confirm path. Delete both `catch → values.settingsConfig` fallbacks.
- **Acceptance criteria**:
  - Codex submit with non-JSON, array or `null` auth does not call `onSubmit` and shows the matching error toast.
  - Codex submit with empty auth saves `auth: {}` plus the edited TOML.
  - Gemini submit with invalid or array config does not call `onSubmit`.
  - No codex/gemini code path in `performSubmit` falls back to `values.settingsConfig`.
  - For valid input, the saved string is byte-identical to today's.
- **Test plan**: `tests/components/buildAppSettingsConfig.test.ts` (new):
  - Codex auth:
    - `"codex: invalid auth json → authInvalid"`;
    - `"codex: array auth → authNotObject"`;
    - `"codex: null auth → authNotObject"`;
    - `"codex: empty auth → {} and keeps edited config"`.
  - Codex config:
    - `"codex: non-official forces wire_api=responses"`;
    - `"codex: official leaves config untouched"`;
    - `"codex: catalog models fill missing model"`;
    - `"codex: output matches the legacy JSON.stringify shape"`.
  - Gemini:
    - `"gemini: invalid config → configInvalid"`;
    - `"gemini: array config → configNotObject"`;
    - `"gemini: env object and empty config → {env, config:{}}"`.
  - Keep `tests/components/ProviderForm.codexCatalog.test.ts` green.
  - Run `pnpm vitest run tests/components/buildAppSettingsConfig.test.ts tests/components/ProviderForm.codexCatalog.test.ts && pnpm typecheck`.
- **Risks / compat**:
  - Users who saved with broken auth will now be asked to fix it. That is intended.
  - Empty auth becoming `{}` is a semantic change:
    - Today, clearing auth accidentally kept the old auth and dropped the TOML edits.
    - After the change, a third-party provider stores `auth: {}`. When `preserve_codex_official_auth_on_switch`
      is off, the next switch writes `{}` to live `auth.json` (`codex_config.rs:1715-1723`).
    - This is what the user typed, and the soft issue `providerForm.apiKeyRequired` already warns. Official
      providers are unaffected.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 confirmed the bug and the root cause (the Codex form value is never synced from the editors).
  - Changes from the original:
    - Reuse the existing, unused `providerForm.authJsonError`/`authJsonRequired` keys instead of adding Codex
      keys.
    - Reject non-object Gemini config, matching `validateGeminiConfig` in `useGeminiConfigState.ts:122-133`.
    - Validate in `handleSubmit` and rebuild in `performSubmit`. Do not pass a pre-built value through extra
      state.
    - Pass the parsed env object into the Gemini builder, because `envStringToObj` is a hook callback.
  - Do not change `envStringToObj` parsing here. Aligning it with dotenv is a separate CONFIG-13 follow-up.
  - Call out the empty-auth semantics in the commit body.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B16 `fe-provider-forms` (wave 1)

<a id="fearch-03"></a>

### FEARCH-03: Only poll provider health for cards that display it (proxy running and in failover queue)
- **Type**: perf
- **Priority**: P2
- **Effort**: S
- **Files**: `src/lib/query/failover.ts`, `src/components/providers/ProviderCard.tsx`, `tests/lib/failover.test.tsx` (new)
- **Problem**:
  - Every rendered ProviderCard starts a 5 s `get_provider_health` poll unconditionally (`src/lib/query/failover.ts:12-20`):
    ```ts
    export function useProviderHealth(providerId: string, appType: string) {
      return useQuery({
        queryKey: ["providerHealth", providerId, appType],
        queryFn: () => failoverApi.getProviderHealth(providerId, appType),
        enabled: !!providerId && !!appType,
        refetchInterval: 5000,
    ```
  - The card subscribes at `ProviderCard.tsx:176`, but `health` is only used behind
    `isProxyRunning && isInFailoverQueue && health` (`:442`).
  - With 30 providers, that is 6 IPC calls plus SQLite reads per second while the window is visible, even with the
    proxy off.
  - `useCircuitBreakerStats` (`failover.ts:83`, same 5 s poll) has no callers.
- **Proposed solution**:
  - Change the signature to `useProviderHealth(providerId, appType, options?: { enabled?: boolean })`, with
    `enabled: (options?.enabled ?? true) && !!providerId && !!appType`.
  - ProviderCard passes `{ enabled: !!isProxyRunning && isInFailoverQueue }`. `ProxyPanel.tsx:719` keeps the
    default.
  - Delete the dead `useCircuitBreakerStats` hook. Keep `failoverApi.getCircuitBreakerStats` and the
    `removeQueries(["circuitBreakerStats"])` call in `useProxyStatus`, which is harmless.
- **Acceptance criteria**:
  - With `isProxyRunning=false` or the card not in the failover queue, the card issues no `get_provider_health`
    request.
  - The health badge still renders when the proxy is running and the card is in the queue.
  - `grep -rn useCircuitBreakerStats src` is empty.
- **Test plan**: `tests/lib/failover.test.tsx` (new):
  - Override the MSW handler (`tests/msw/handlers.ts:370`) with a call counter. Use `createTestQueryClient()`.
  - Cases:
    - `"useProviderHealth does not fetch when enabled=false"`: flush a few ticks, then expect 0 calls;
    - `"fetches when enabled is omitted"`;
    - `"starts fetching when enabled flips to true"`: use `rerender`.
  - Run `pnpm vitest run tests/lib/failover.test.tsx && pnpm typecheck`.
- **Risks / compat**:
  - Health appears one fetch after a provider joins the queue. Enabling triggers an immediate fetch.
  - No data change.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 confirmed the waste but corrected the impact:
    - With TanStack v5 tracked props and structural sharing, an unchanged response does not re-render the card.
    - Polling pauses while the window is hidden (`refetchIntervalInBackground` defaults to false).
    - Downgraded P1 → P2.
  - Dropped the optional ProviderList test extension. `ProviderList.test.tsx` mocks both ProviderCard and
    `@/lib/query/failover`, so it cannot observe anything.
  - Replaced "add the option to `useCircuitBreakerStats`" with deleting it, because it is dead.
  - **FEUX-17** also edits `failover.ts` (it deletes `useCircuitBreakerConfig`/`useUpdateCircuitBreakerConfig`).
    Rebase trivially.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B16 `fe-provider-forms` (wave 1)

<a id="fearch-04"></a>

### FEARCH-04: Stop re-rendering the whole App every 2 s while the proxy runs; delete dead duplicate proxy hooks
- **Type**: perf
- **Priority**: P2
- **Effort**: S
- **Files**: `src/hooks/useProxyStatus.ts`, `src/App.tsx`, `src/lib/query/proxy.ts`, `tests/hooks/useProxyStatus.test.tsx`
- **Problem**:
  1. **Polling re-renders App**:
     - `useProxyStatus` polls `get_proxy_status` every 2 s while running (`src/hooks/useProxyStatus.ts:24-31`).
     - `ProxyStatus` carries `uptime_seconds` and the request counters (`src/types/proxy.ts:14-30`), so `data`
       changes on every poll.
     - App reads `status` only to derive `activeProviderId` (`App.tsx:266-277`):
       ```ts
       const { isRunning: isProxyRunning, takeoverStatus, status: proxyStatus } = useProxyStatus();
       const activeProviderId = useMemo(() => {
         const target = proxyStatus?.active_targets?.find((t) => t.app_type === activeApp);
         return target?.provider_id;
       }, [proxyStatus?.active_targets, activeApp]);
       ```
     - App re-renders every 2 s, and so do the non-memoized ProviderList and every ProviderCard.
  2. **Dead duplicate hooks**:
     - `src/lib/query/proxy.ts`, re-exported by `src/lib/query/index.ts`, defines a second, same-named
       `useProxyStatus` (key `["proxyStatus"]`, 5 s, `:12`).
     - The other dead hooks in that file are `useIsProxyRunning` (`:23`), `useIsLiveTakeoverActive` (`:34`),
       `useStartProxyServer` (`:58`), `useStopProxyServer` (`:75`), `useSwitchProxyProvider` (`:108`) and
       `useProxyConfig` (`:137`). The last one has the same name as `src/hooks/useProxyConfig.ts`.
     - All of them have zero consumers.
- **Proposed solution**:
  1. **Shared options**: in `src/hooks/useProxyStatus.ts`, extract `proxyStatusQueryOptions`:
     key `["proxyStatus"]`, `queryFn` `invoke("get_proxy_status")`, and
     `refetchInterval: (q) => (q.state.data?.running ? 2000 : false)`. Extract `proxyTakeoverStatusQueryOptions`
     the same way (no interval). `useProxyStatus` uses both, so the definitions cannot drift.
  2. **Summary hook**:
     `useProxyRuntimeSummary(appId)` = `useQuery({ ...proxyStatusQueryOptions, select })`.
     - `select` is memoized on `appId` and returns
       `{ isRunning: !!s?.running, activeProviderId: s?.active_targets?.find(t => t.app_type === appId)?.provider_id }`.
     - Structural sharing of the selected value means consumers re-render only when these change.
     - Keep the dynamic `refetchInterval`, computed from `query.state.data`, not from the selected value.
  3. **Takeover hook**: `useProxyTakeoverStatusQuery()` returns `data` only, with no polling.
  4. **App**: use these two hooks instead of `useProxyStatus()`. The header toggles keep `useProxyStatus`.
  5. **Delete** the seven dead hooks listed above from `src/lib/query/proxy.ts`. Keep `useProxyTakeoverStatus`,
     `useSetProxyTakeoverForApp`, `useGlobalProxyConfig`, `useUpdateGlobalProxyConfig`, `useAppProxyConfig` and
     `useUpdateAppProxyConfig`; ProxyPanel and AutoFailoverConfigPanel use them.
- **Acceptance criteria**:
  - A test shows the summary hook's consumer does not re-render when only `uptime_seconds`/`total_requests` change,
    and does re-render when `active_targets` changes.
  - `App.tsx` no longer calls `useProxyStatus`.
  - `src/lib/query/proxy.ts` no longer exports the seven hooks.
  - `pnpm typecheck` passes.
- **Test plan**: `tests/hooks/useProxyStatus.test.tsx` (uses `invokeMock`):
  - `"useProxyRuntimeSummary ignores uptime-only changes"`:
    1. `invokeMock` returns `running: true`, the same `active_targets` and an incrementing `uptime_seconds`.
    2. Count renders in the `renderHook` callback.
    3. Run `await act(() => queryClient.refetchQueries({ queryKey: ["proxyStatus"] }))` twice.
    4. Expect no extra renders, and `result.current` stays the same reference.
  - `"useProxyRuntimeSummary updates when active target changes"`.
  - `"useProxyRuntimeSummary keeps polling while running"`: use fake timers. Assert the second call after 2 s.
  - Run `pnpm vitest run tests/hooks/useProxyStatus.test.tsx tests/integration/App.test.tsx && pnpm typecheck`.
- **Risks / compat**:
  - ProxyPanel and ProxyTabContent still need the full status; `useProxyStatus` keeps its API.
  - The kept `useProxyTakeoverStatus` (ProxyPanel) polls the shared `["proxyTakeoverStatus"]` key every 2 s while
    mounted. That is harmless. Do not move App to a different key.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 confirmed part 1 and the dead hooks, and found the missed dead `useProxyConfig`.
  - Dropped part 2 (destructuring `mutateAsync` in `useProviderActions`). No consumer is memoized, so it gives no
    measurable gain. The effort drops to S.
  - "A wrong auto-import silently changes polling" was overstated: `tsc` flags most misuses. The deletion is
    justified as dead code.
  - Pitfall: the `select` function must not compute `isRunning` from a value that drives `refetchInterval`.
    Polling must continue even when App is the only observer of `["proxyStatus"]`.
  - `proxyApi.isProxyRunning`/`isLiveTakeoverActive` in `lib/api/proxy.ts` may become unused. Leave the API layer
    alone; SHELL-15 owns command pruning.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B17 `fe-app-shell` (wave 1)

<a id="fearch-07"></a>

### FEARCH-07: Surface provider-list load failures instead of rendering an empty list
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: `src/lib/query/queries.ts`, `src/components/providers/ProviderList.tsx`, `src/App.tsx`, `src/i18n/locales/{en,zh,zh-TW,ja}.json`, `tests/components/ProviderList.test.tsx`, `tests/lib/providersQuery.test.tsx` (new), `tests/integration/App.test.tsx`
- **Problem**:
  - `useProvidersQuery` swallows backend errors and resolves with an empty map (`src/lib/query/queries.ts:69-84`):
    ```ts
    try { providers = await providersApi.getAll(appId); }
    catch (error) { console.error("获取供应商列表失败:", error); }
    try { currentProviderId = await providersApi.getCurrent(appId); } catch (error) { ... }
    return { providers: sortProviders(providers), currentProviderId };
    ```
  - **The query always succeeds**:
    - The client's `retry: 1` never applies.
    - TanStack's keep-last-data-on-error behaviour is bypassed.
    - `placeholderData: keepPreviousData` only covers key changes.
  - **Transient errors wipe the list**: while the proxy runs, the query refetches every 10 s
    (`refetchInterval: isProxyRunning ? 10000 : false`). One transient DB/IPC failure replaces the list and the
    current-provider highlight with nothing.
  - **The empty state is dangerous here**:
    - ProviderList then renders `ProviderEmptyState` (`ProviderList.tsx:361-369`).
    - Its CTA calls `importMutation.mutate()`, an import from live config.
    - Clicking it during a DB hiccup can import a duplicate default provider into a non-empty DB.
- **Proposed solution**:
  1. **Query function**:
     - `getAll` errors propagate (throw).
     - `getCurrent` stays best-effort: on error, `console.warn` and fall back to the cached
       `queryClient.getQueryData<ProvidersQueryData>(["providers", appId])?.currentProviderId ?? ""`. Capture
       `useQueryClient()` in the hook.
  2. **ProviderList**: add the optional props `loadError?: unknown` and `onRetry?: () => void`.
     - When `loadError` is set and there are no providers, render an error panel instead of `ProviderEmptyState`:
       `provider.loadFailed` "Failed to load providers: {{error}}" with `extractErrorMessage`, and a Retry button
       (`common.retry`; add it only if absent).
     - It also gets `role="alert"`.
  3. **App**: destructure `isError, error` and pass `loadError={isError && !data ? error : undefined}` and
     `onRetry={() => void refetch()}`.
     - When a refetch fails but data exists, TanStack keeps the data, and the list stays visible.
- **Acceptance criteria**:
  - A `get_providers` failure on first load shows the error panel with Retry. The empty-state import CTA is not
    rendered.
  - A successful load followed by a failed refetch keeps the previously loaded providers.
  - Retry re-invokes `get_providers`.
  - The other `useProvidersQuery` consumers keep working with `data === undefined`. They use `data?.providers`:
    `useOpenclawFormState`, `useHermesFormState`, `useOmoModelSource` and `useOpenClawModelOptions`.
- **Test plan**:
  - `tests/lib/providersQuery.test.tsx`, with `createTestQueryClient()` (retry off):
    - `"rejects when get_providers fails"`;
    - `"keeps last data when refetch fails"`: MSW success, then a 500 override, then `refetch`;
    - `"falls back to cached currentProviderId when get_current_provider fails"`.
  - `tests/components/ProviderList.test.tsx`:
    - `"renders error state instead of empty state when loadError is set"`;
    - `"Retry calls onRetry"`.
  - `tests/integration/App.test.tsx`:
    1. Switch the test to `createTestQueryClient()`. App.test builds `new QueryClient()` with the default retry of
       3, which would add about 7 s of backoff.
    2. Extend the ProviderList mock to render a `data-testid="load-error"` element when `loadError` is set.
    3. Add `"passes load error to ProviderList when get_providers fails"`.
  - Run `pnpm vitest run tests/lib/providersQuery.test.tsx tests/components/ProviderList.test.tsx tests/integration/App.test.tsx`.
- **Risks / compat**:
  - The backend `get_providers` is a plain DB read, and every frontend `AppId` parses on the backend, so normal
    flows do not newly error.
  - In the app, `retry: 1` delays the error panel by about 1 s. That is acceptable.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 confirmed the bug and raised its value: the empty-state import CTA can create a duplicate provider.
  - Decided where the panel lives: in ProviderList (unit-tested), with App only passing props. The App.test mock
    must be extended for the pass-through assertion.
  - Pitfall: after an error, TanStack does not show `placeholderData` (status `error`), so `isError && !data`
    correctly identifies a first-load failure. Do not use `isPlaceholderData` for this.
  - FEARCH-05 and FEARCH-12 edit the same function. Land this first.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B17 `fe-app-shell` (wave 1)

<a id="fearch-08"></a>

### FEARCH-08: Handle failures and re-entry in the provider remove/delete confirmation flow
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: `src/App.tsx`, `src/i18n/locales/{en,zh,zh-TW,ja}.json`, `tests/integration/App.test.tsx`, `tests/msw/handlers.ts`
- **Problem**:
  - `handleConfirmAction` has no error handling and is fired with `void` (`App.tsx:656-691`, `:1641`):
    ```ts
    if (action === "remove") {
      await providersApi.removeFromLiveConfig(provider.id, activeApp);
      ...
      toast.success(t("notifications.removeFromConfigSuccess", ...));
    } else {
      await deleteProvider(provider.id);
    }
    setConfirmAction(null);
    ...
    onConfirm={() => void handleConfirmAction()}
    ```
  - **Remove failure**: if `remove_provider_from_live_config` fails (for example an unwritable OpenCode, OpenClaw or
    Hermes config):
    - there is no toast;
    - the dialog stays open;
    - the rejection is unhandled. There is no global `unhandledrejection` handler.
  - **Delete failure**: `deleteProvider` rethrows from `mutateAsync` (`useProviderActions.ts:321-325`) after the
    mutation's own `notifications.deleteFailed` toast. The dialog stays open, with another unhandled rejection.
  - **Double click**: `ConfirmDialog` has no pending state, so a double click runs the operation twice.
  - **Missing key**: `notifications.removeFromConfigFailed` does not exist.
- **Proposed solution**:
  - **Re-entry guard**: `const confirmPendingRef = useRef(false)`.
  - **Handler**:
    1. If `confirmPendingRef.current`, return; otherwise set it.
    2. `try { …existing logic… }`.
    3. `catch (e)`:
       - for `remove`: `toast.error(t("notifications.removeFromConfigFailed", { error: extractErrorMessage(e), defaultValue: … }))`;
       - for `delete`: only `console.error`, because the mutation already toasted.
    4. `finally { confirmPendingRef.current = false; setConfirmAction(null); }`.
  - **i18n**: add `notifications.removeFromConfigFailed` ("Failed to remove from config: {{error}}") to all 4
    locales.
  - **Leave `ConfirmDialog.tsx` untouched**; **FEUX-12** owns it.
    - Keep `onConfirm={() => void handleConfirmAction()}`. The handler no longer rejects.
    - If FEUX-12 has already landed, use `onConfirm={() => handleConfirmAction()}` instead, so the dialog disables
      its buttons while the promise is pending.
- **Acceptance criteria**:
  - A remove failure shows an error toast, closes the dialog, and produces no unhandled rejection.
  - A delete failure closes the dialog without an unhandled rejection.
  - Clicking confirm twice quickly issues one backend call.
- **Test plan**:
  - `tests/msw/handlers.ts`: add a default success handler for `remove_provider_from_live_config`.
  - `tests/integration/App.test.tsx`: extend the ProviderList mock with `delete` and `remove-from-config` buttons
    that call `onDelete(provider)` / `onRemoveFromConfig?.(provider)`. Remove is only wired for opencode, openclaw
    and hermes, so switch the app through the AppSwitcher mock.
  - Cases:
    - `"remove-from-config failure shows error toast and closes dialog"`: MSW 500 override; assert `toastErrorMock`
      and that `confirm-dialog` is gone;
    - `"delete failure closes dialog"`: `delete_provider` 500 override;
    - `"double confirm only calls backend once"`: a counter in the handler. Click `confirm-delete` twice before
      awaiting.
  - Vitest fails the run on an unhandled rejection, which covers that criterion.
  - Run `pnpm vitest run tests/integration/App.test.tsx`.
- **Risks / compat**: The dialog now closes on failure, and the toast explains what happened. This is intended.
- **Depends on**: none (see FEUX-12 note)
- **Review notes**:
  - Skeptic 1 confirmed every claim and noted the test harness gaps (the ProviderList mock lacks
    `onDelete`/`onRemoveFromConfig`, and there is no MSW handler).
  - Changed to use a `useRef` guard, not state.
  - Removed the "pass to ConfirmDialog if it supports a disabled prop" step, because FEUX-12 implements exactly that.
  - Pitfall: there are two ConfirmDialogs in App (provider confirm and Hermes launch). The mock renders a
    `confirm-delete` button per open dialog, and only one is open at a time.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B17 `fe-app-shell` (wave 1)

<a id="fearch-09"></a>

### FEARCH-09: Honor the Hermes provider-key rename in EditProviderDialog
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: `src/components/providers/EditProviderDialog.tsx`, `src/components/providers/AddProviderDialog.tsx`, `src/utils/providerCapabilities.ts`, `tests/components/EditProviderDialog.test.tsx`, `tests/utils/providerCapabilities.test.ts` (new)
- **Problem**:
  - **The form allows and emits a rename**:
    - ProviderForm lets users edit the Hermes provider key when the provider is not in live config. The input is
      disabled only when locked or loading (`ProviderForm.tsx:979-981`, `:2031`).
    - It emits the key: `payload.providerKey = hermesForm.hermesProviderKey` (`:1383-1384`).
  - **The backend supports it**:
    - `AppType::is_additive_mode` includes Hermes, and `ProviderService::update` allows an id change for additive
      apps (`src-tauri/src/services/provider/mod.rs:2138-2222`).
    - The mutation already invalidates both ids' usage keys and the Hermes caches.
  - **The dialog drops it** (`EditProviderDialog.tsx:191-195`):
    ```ts
    const nextProviderId =
      (appId === "opencode" || appId === "openclaw") && values.providerKey?.trim()
        ? values.providerKey.trim()
        : provider.id;
    ```
  - AddProviderDialog already includes hermes (`AddProviderDialog.tsx:152-158`).
  - The rename is silently dropped, although the UI showed the key as editable.
- **Proposed solution**:
  - Add `isAdditiveProviderApp(appId: AppId): boolean` (opencode/openclaw/hermes) to
    `src/utils/providerCapabilities.ts`.
  - Use it in both EditProviderDialog (`nextProviderId`) and AddProviderDialog (the `providerKey` pass-through).
  - Leave the other call sites (`App.tsx` `onRemoveFromConfig`, `mutations.ts`) unchanged, to avoid conflicts.
- **Acceptance criteria**:
  - Editing a Hermes provider with a new key calls `onSubmit` with `provider.id === newKey` and
    `originalId === oldId`.
  - A blank key keeps the old id.
  - Claude/Codex ignore `providerKey`.
- **Test plan**:
  - `tests/components/EditProviderDialog.test.tsx`: extend the ProviderForm mock (lines 41-80) so a test can set
    the submitted `providerKey`. Cases:
    - `"hermes: uses providerKey as next id"`;
    - `"hermes: blank providerKey keeps id"`;
    - `"claude: ignores providerKey"`.
  - `tests/utils/providerCapabilities.test.ts`: a table over all `AppId`s.
  - Run `pnpm vitest run tests/components/EditProviderDialog.test.tsx tests/utils/providerCapabilities.test.ts`.
- **Risks / compat**:
  - The backend rejects a rename when the original id is in live config, or when the new id already exists. That
    path already surfaces through the mutation's error toast.
  - No data migration.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 confirmed the frontend bug and the backend support.
  - Corrections:
    - `originalId` is already passed for every app, so the real assertion is `provider.id === newKey`.
    - The out-of-lane note was wrong that the backend rename updates live config. Rename is rejected when the
      original is in live config (`mod.rs:2186-2198`). Otherwise only the DB rows and the current-id setting
      change. Any follow-up Rust test should assert that.
  - Put the helper in the existing `providerCapabilities.ts`, not a new `lib/providerApps.ts`.
  - FEARCH-16 later extracts the AddProviderDialog block, so land this first.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B16 `fe-provider-forms` (wave 1)

<a id="fearch-10"></a>

### FEARCH-10: Include the Hermes config dir in settings sanitization and live re-sync detection
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: `src/utils/settingsDirs.ts` (new), `src/hooks/useSettings.ts`, `src/hooks/useSettingsForm.ts`, `src/hooks/useDirectorySettings.ts`, `tests/hooks/useSettings.test.tsx`, `tests/hooks/useSettingsForm.test.tsx`
- **Problem**:
  - Hermes was added to the directory reset (`useSettings.ts:110-116`, `hermes: sanitizeDir(data?.hermesConfigDir)`)
    but not to the save paths.
  - `autoSaveSettings` (`useSettings.ts:182-212`) and `saveSettings` (`:315-352`) each sanitize only six dirs.
  - The change detection omits Hermes (`useSettings.ts:431-446`):
    ```ts
    const opencodeDirChanged = sanitizedOpencodeDir !== previousOpencodeDir;
    const openclawDirChanged = sanitizedOpenclawDir !== previousOpenclawDir;
    if (!pluginSynced && (claudeDirChanged || codexDirChanged || geminiDirChanged ||
          grokDirChanged || opencodeDirChanged || openclawDirChanged)) {
      const syncResult = await syncCurrentProvidersLiveSafe();
    ```
  - The backend `save_settings` never re-syncs live config itself. Changing only the Hermes directory, which users
    can do in `DirectorySettings.tsx:164`, therefore does not write the current Hermes providers into the new
    location. Other apps do get re-synced.
  - `useSettingsForm.ts:121-127` also sanitizes six dirs, not `hermesConfigDir`.
  - A fourth hand-written list exists: `DIRECTORY_KEY_TO_SETTINGS_FIELD` (`useDirectorySettings.ts:45-55`, all
    seven).
- **Proposed solution**:
  1. **Shared module** `src/utils/settingsDirs.ts`:
     - Move `DIRECTORY_KEY_TO_SETTINGS_FIELD` here and export it.
     - Export `CONFIG_DIR_FIELDS = Object.values(...)` and a shared `sanitizeDir`.
     - `useDirectorySettings.ts` imports the map from here.
  2. **Loops**: sanitize every field in `CONFIG_DIR_FIELDS` in `autoSaveSettings`, `saveSettings` and
     `useSettingsForm`.
  3. **Change detection**: in `saveSettings`, compute
     `anyDirChanged = CONFIG_DIR_FIELDS.some(f => sanitizeDir(merged[f]) !== sanitizeDir(data?.[f]))`.
  4. **Comment**: fix the stale comment at `:431`, which lists five apps.
- **Acceptance criteria**:
  - Saving with only `hermesConfigDir` changed calls `syncCurrentProvidersLive` once.
  - Saving with only `language` changed does not call it.
  - The payload carries `hermesConfigDir: undefined` for `"  "`.
  - `useSettingsForm` returns a sanitized `hermesConfigDir`.
  - Adding a future app directory needs one edit, in `settingsDirs.ts`.
- **Test plan**:
  - `tests/hooks/useSettings.test.tsx` (it already has `syncCurrentProvidersLiveMock`):
    - `"syncs live providers when only hermes dir changes"`;
    - `"does not sync when only language changes"`;
    - `"sanitizes blank hermes dir in payload"`.
  - `tests/hooks/useSettingsForm.test.tsx`: `"sanitizes hermesConfigDir on load"`.
  - Run `pnpm vitest run tests/hooks/useSettings.test.tsx tests/hooks/useSettingsForm.test.tsx tests/hooks/useDirectorySettings.test.tsx && pnpm typecheck`.
- **Risks / compat**:
  - The backend `normalize_paths` (`settings.rs:610`) already trims, so persisted data is unchanged. The frontend
    sanitize step is cosmetic; the real fix is the missing re-sync.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed both paths and the missing re-sync.
  - Corrected the line attribution: `:182-212` is `autoSaveSettings`, and `saveSettings` is `:315-352`.
  - Corrected the claim that a raw blank value is persisted: the backend trims it.
  - Changed the plan to reuse the existing map, not add a third list.
  - **Pitfall**: `tests/hooks/useSettings.test.tsx` mocks `@/hooks/useDirectorySettings` and
    `@/hooks/useSettingsForm` wholesale. A constant exported from either module would be `undefined` inside
    `useSettings` under test. That is why the shared list lives in a new non-hook module.
  - Type-only imports from those modules are fine.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B17 `fe-app-shell` (wave 1)

<a id="fearch-17"></a>

### FEARCH-17: Share one "provider needs local routing" rule between the switch warning and the card badge (and warn for gemini_native)
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: `src/utils/proxyRequirement.ts` (new), `src/hooks/useProviderActions.ts`, `src/components/providers/ProviderCard.tsx`, `src/i18n/locales/{en,zh,zh-TW,ja}.json`, `tests/utils/proxyRequirement.test.ts` (new), `tests/hooks/useProviderActions.test.tsx`
- **Problem**:
  - **The switch guard** (`useProviderActions.ts:155-241`) computes why a provider needs the proxy:
    - claude: Copilot, `openai_chat`, `openai_responses`;
    - codex and grokbuild: chat or anthropic format, by `meta.apiFormat` or `wire_api`;
    - claude-desktop: proxy mode;
    - claude, codex and grokbuild: `isFullUrl`.
    - It shows `toast.warning` and proceeds; it does **not** block.
  - **ProviderCard** has three separate badge rules:
    - claude-desktop proxy mode (`ProviderCard.tsx:382-390`);
    - claude with any `apiFormat !== "anthropic"` (`:392-402`);
    - codex only, via `codexNeedsRouting` (`:230-248`, `:404-410`).
  - **Divergences**:
    - A **real bug**: a Claude provider with `apiFormat: "gemini_native"` (a built-in preset,
      `claudeProviderPresets.ts:335`; "needs format conversion", `src/types.ts:243-251`) shows a "Needs Routing"
      badge, but switching to it with the proxy stopped gives **no warning**.
    - Grok Build chat/anthropic providers get a warning but no badge.
    - Copilot and `isFullUrl` providers get a warning but no badge.
  - The rules will keep drifting as formats are added.
- **Proposed solution**:
  1. **Pure rule**: `getProxyRequirement(appId, provider): ProxyRequirementReason | null` in
     `src/utils/proxyRequirement.ts`.
     - Reasons: `"copilot" | "openaiChat" | "openaiResponses" | "geminiNative" | "anthropicMessages" | "claudeDesktopProxy" | "fullUrl"`.
     - It returns `null` for `category === "official"`.
     - It keeps today's precedence: copilot → claude openai_chat → claude openai_responses → **claude
       gemini_native** → codex/grokbuild chat → codex/grokbuild anthropic → claude-desktop proxy → fullUrl
       (claude/codex/grokbuild).
     - Use an exhaustive switch over `ClaudeApiFormat`, so a new format fails `tsc` until it is classified.
  2. **Switch guard**: `useProviderActions.switchProvider` uses `!isProxyRunning ? getProxyRequirement(...) : null`
     and maps each reason to its existing `notifications.proxyReason*` key.
     - Add the new key `notifications.proxyReasonGeminiNative`, "uses Gemini Native API format", to all 4 locales.
  3. **Card badge**: ProviderCard shows the routing badge when `getProxyRequirement(appId, provider) !== null`.
     - Keep the per-app text: claude → `claudeCode.needsRouting`; codex and grokbuild → `codex.needsRouting`;
       claude-desktop → `claudeDesktop.modeProxy`.
     - Delete `codexNeedsRouting` and the inline claude condition.
- **Acceptance criteria**:
  - `switchProvider` and ProviderCard both call `getProxyRequirement`.
  - Switching to a Claude `gemini_native` provider with the proxy stopped shows the warning, with the new reason.
  - Grok Build chat and anthropic providers, Copilot providers and full-URL providers show the routing badge.
  - Official providers never show it.
  - Existing `useProviderActions` tests pass.
- **Test plan**:
  - `tests/utils/proxyRequirement.test.ts`: a table of `(appId, provider) → reason` for every branch, including
    the precedence (Copilot with `openai_chat` → `copilot`), official → null, and `wire_api` detection from a
    TOML string.
  - `tests/hooks/useProviderActions.test.tsx`: `"warns for claude gemini_native when proxy stopped"`.
  - Run `pnpm vitest run tests/utils/proxyRequirement.test.ts tests/hooks/useProviderActions.test.tsx && pnpm typecheck`.
- **Risks / compat**:
  - New badges appear on Grok Build, Copilot and full-URL cards. This is intended: the badge now states exactly
    what the switch warning states.
  - No data change.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed the duplication and found the missed `gemini_native` bug.
  - Corrected two claims:
    - The guard warns; it does not block.
    - ProviderCard is not codex-only; it has claude and claude-desktop badges too.
  - Decided the open product question: show the badge for **every** non-null reason, including Copilot and full
    URL, so the badge and the warning cannot diverge. Mention it in the commit body.
  - **DEVEX-03** adds `notifications.proxyReasonClaudeDesktop` next to the same JSON keys. Expect a trivial
    rebase.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B16 `fe-provider-forms` (wave 1)

