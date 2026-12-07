# FEARCH — Frontend architecture: provider forms, App shell, hooks, API layer, queries

Reviewed tickets selected for the v3.19 development phase. Each ticket was drafted by an area auditor (carried backlog items were re-validated against the code at commit `8e8ebd9`), checked by two independent adversarial skeptics, then ruled on and amended by a design reviewer. The **Review notes** of a ticket override its proposal where they differ. Line numbers refer to `8e8ebd9`.

| Ticket | Batch | Type | Priority | Effort | Title |
|---|---|---|---|---|---|
| [FU-01](#fu-01) | C02 (wave 1) | fix | P1 | M | Make the frontend common-config merge, subset check and strip treat arrays like the backend |
| [FU-03](#fu-03) | C02 (wave 1) | fix | P2 | S | Save the Claude common-config snippet once on Save and make Cancel discard |
| [FEARCH-13](#fearch-13) | C02 (wave 1) | test | P2 | S | Add direct unit tests for the API-key, template and Codex wire_api config helpers |
| [FEARCH-15](#fearch-15) | C13 (wave 1) | refactor | P3 | S | Deduplicate provider-key field UI and validation for OpenCode/OpenClaw/Hermes |
| [FEARCH-24](#fearch-24) | C13 (wave 1) | feature | P2 | S | Suggest a provider key from the chosen preset for OpenCode, OpenClaw and Hermes |
| [FEARCH-22](#fearch-22) | C13 (wave 1) | fix | P2 | S | Mount the Edit provider form only after the live config is resolved, and handle live-load failures |
| [FEARCH-27](#fearch-27) | C13 (wave 1) | feature | P2 | M | Guard unsaved edits in the Add/Edit provider panels and support Mod+S to save |
| [FEARCH-21](#fearch-21) | C15 (wave 1) | fix | P1 | M | Save usage-script settings through a meta-only command instead of a full provider update that rewrites live |
| [FEARCH-28](#fearch-28) | C15 (wave 1) | fix | P2 | S | Refresh failover/proxy flags and the switched app's provider list on tray and backend switch events |
| [FEARCH-29](#fearch-29) | C15 (wave 1) | perf | P3 | S | Stop polling the full provider list every 10 s while the proxy runs |

---

<a id="fu-01"></a>

### FU-01: Make the frontend common-config merge, subset check and strip treat arrays like the backend
- **Origin**: follow-up FU-01
- **Type**: fix
- **Priority**: P1
- **Effort**: M
- **Files**: src/utils/providerConfigUtils.ts, src/components/providers/forms/hooks/useCommonConfigSnippet.ts, tests/utils/providerConfigUtils.json.test.ts (new), tests/hooks/useCommonConfigSnippet.test.tsx
- **Problem**: Opening and saving an opted-in Claude provider drops its own array items.
  - `src/utils/providerConfigUtils.ts`: `deepMerge` (`:13-29`) replaces every array; `deepRemove` (`:31-49`)
    deletes an array only when `isSubset` matches it whole; `isSubset` (`:51-65`) compares equal-length arrays by
    position. `updateCommonConfigSnippet` (`:92`) and `hasCommonConfigSnippet` (`:139`) are built on them.
  - Edit-mode init (`useCommonConfigSnippet.ts:125-165`): when `hasCommonConfigSnippet` (`:132`) reports the snippet
    missing for an opted-in provider (`meta.commonConfigEnabled`, `ProviderForm.tsx:712-713`), the hook calls
    `updateCommonConfigSnippet(..., true)` (`:145`) and pushes the result into the form without user action. `:340`
    re-derives the toggle with the same positional check on every config edit.
  - The backend has used multiset union, exact-first strip and atomic `notify`/`args`/`command` since CONFIG-04
    (`src-tauri/src/services/provider/live.rs`: `ATOMIC_ARRAY_KEYS` 199, `json_is_subset` 205,
    `json_array_contains_subset` 227, `json_remove_array_items` 248, `json_array_union` 267, `json_deep_merge` 282,
    `json_deep_remove` 306); save strips through `normalize_provider_common_config_for_storage` (`:1049-1084`).
  - Example: snippet `{"permissions":{"allow":["Read"]}}`, provider-only `["Bash(ls)"]`. The DB copy holds
    `["Bash(ls)"]`; live holds `["Bash(ls)","Read"]`. Either way the positional check fails, the auto-merge replaces
    the array with `["Read"]`, and any save (even a rename) submits it; backend normalization strips `"Read"` and
    `Bash(ls)` is gone from DB and live. Also: adding an item to a snippet array flips the toggle off; disabling
    cannot remove snippet items from a unioned array.
- **Proposed solution**: Port the CONFIG-04 rules into `providerConfigUtils.ts`: `ATOMIC_ARRAY_KEYS` and a stable
  deep-equal; `deepMerge` array/array → keep target order, append each snippet item without an exactly equal
  unmatched target item (multiset), atomic keys and scalars take the snippet value; `isSubset` → multiset (each
  snippet item subset-matches a distinct target item), atomic keys exact; `deepRemove` → remove the exactly equal
  item first, then fall back to a subset match, delete the key when the array empties, atomic keys only on exact
  equality.
- **Acceptance criteria**:
  - Enable on `allow ["Bash(ls)"]` with snippet `["Read"]` → `["Bash(ls)","Read"]`; applying again adds nothing.
  - `hasCommonConfigSnippet` true for `["Read","B"]` with snippet `["B"]`; an extra array item no longer turns the
    toggle off. Disable on that → `["Read"]`; a key only the snippet had is removed entirely.
  - Disjoint P and S: `update(update(P,S,true),S,false) == P`. `notify`/`args`/`command` replaced whole on enable,
    removed only on exact equality.
  - For shared table inputs the TS results equal the Rust `json_deep_merge`/`json_deep_remove` reference tests
    (`live.rs:2663`, `:2705`, `:2799`).
  - Hook/form edit test: an opted-in Claude provider stored with `["Bash(ls)"]` keeps `Bash(ls)` in the submitted
    `settingsConfig` and `meta.commonConfigEnabled` stays true.
- **Test plan**: `tests/utils/providerConfigUtils.json.test.ts` (new): table tests for merge/subset/remove plus
  `updateCommonConfigSnippet` (enable merges nested `env`; disable removes only snippet keys; invalid snippet returns
  `error`, asserting truthiness) and `hasCommonConfigSnippet` (subset, non-subset, invalid JSON).
  `tests/hooks/useCommonConfigSnippet.test.tsx` (extend): `"edit init keeps provider-only array items"`.
  `pnpm vitest run tests/utils tests/hooks/useCommonConfigSnippet.test.tsx && pnpm typecheck`
- **Risks / compat**: Changes only how the editor shows/merges snippets; the stored form is already normalized by the
  backend. The TS subset check is deliberately stricter than Rust `json_is_subset` for atomic keys so the toggle
  reports "applied" only when disabling would remove it. Blast radius is the Claude editor: every caller of the two
  helpers is in `useCommonConfigSnippet.ts` (`:132,145,184,214,258,288,297,340`).
- **Depends on**: none
- **Prior review notes**: Reproduced at 83f6c07 by bundling the module with esbuild. Same severity as CONFIG-04 (P1).
  Absorbs the `updateCommonConfigSnippet`/`hasCommonConfigSnippet` test cases FEARCH-13 used to plan.
- **Review notes**:
  - Skeptic 2 confirmed at 8e8ebd9 (no commits to `providerConfigUtils.ts` since 27ef8d7), re-walked the example by
    hand and verified every Rust reference. No changes.
  - Ordering: land before FU-03 and FEARCH-11 (same files). Assert error truthiness only; FEARCH-11 changes the
    error wording later.
- **Verdict**: ACCEPT

---

<a id="fu-03"></a>

### FU-03: Save the Claude common-config snippet once on Save and make Cancel discard
- **Origin**: follow-up FU-03
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src/components/providers/forms/CommonConfigEditor.tsx, src/components/providers/forms/ProviderForm.tsx, src/components/providers/forms/hooks/useCommonConfigSnippet.ts, tests/components/CommonConfigModalBehavior.test.tsx, tests/hooks/useCommonConfigSnippet.test.tsx
- **Problem**:
  - The Claude snippet modal's JsonEditor uses `onChange={onCommonConfigSnippetChange}` (`CommonConfigEditor.tsx:336`);
    Cancel (`:295`) and Save (`:298`) both just call `onModalClose`; ProviderForm wires them at `:2444-2454`.
  - `handleCommonConfigSnippetChange` (`useCommonConfigSnippet.ts:240-330`) calls
    `configApi.setCommonConfigSnippet("claude", value)` without await on every valid edit (`:270-279`, and
    `:248-255` for `""`) and swaps the form config. Each backend call runs `migrate_legacy_common_config_usage`,
    writes the snippet and runs `sync_current_provider_for_app` (`commands/config.rs:307-352`), which rewrites the
    current provider's live `~/.claude/settings.json`.
  - So every keystroke that yields valid JSON (`{}`, `{"env":{}}`, …) is persisted and pushed to live; Cancel does
    not cancel; un-sequenced async calls can finish out of order and leave an intermediate snippet.
  - `handleExtract` (`:347-381`) also persists immediately (`await configApi.setCommonConfigSnippet`, `:371`).
  - Codex/Gemini modals already use draft-then-save (`CodexCommonConfigModal.tsx:33` draft state, `:50-65` awaited
    `onSave` returning a boolean).
- **Proposed solution**:
  1. Give the Claude modal a draft: reset from `value` on open and on close; JsonEditor edits only the draft.
  2. Save validates and calls an async `saveCommonConfigSnippet(draft): Promise<boolean>` (the existing handler made
     awaitable: persists once, swaps the form config once); the modal closes only on `true`.
  3. Cancel/Escape/close reset the draft with no IPC.
  4. Extract fills the **draft** only (no IPC); the extracted snippet is persisted only when the user presses Save.
  5. Pass `isDirty` (draft !== saved value) and `onSave` to the modal's FullScreenPanel so the existing discard confirm
     and Mod+S apply.
- **Acceptance criteria**: Typing N characters makes 0 `setCommonConfigSnippet` calls; Save makes exactly 1 with the
  final text and swaps the form snippet once; Cancel/Escape make 0 calls and reopening shows the last saved snippet;
  Extract followed by Cancel makes 0 calls; invalid JSON shows the error and Save neither closes nor persists; saving
  an empty text persists `""` and turns the toggle off.
- **Test plan**: `tests/components/CommonConfigModalBehavior.test.tsx` (today Codex at :51/:88, Gemini at :134): add
  `"claude snippet modal persists only on Save"`, `"claude snippet modal Cancel discards draft"`,
  `"claude snippet modal keeps open on invalid JSON"`, `"extract fills the draft without persisting"` — the first
  fails on current code. `tests/hooks/useCommonConfigSnippet.test.tsx`: `"save resolves false on invalid JSON without IPC"`.
  `pnpm vitest run tests/components/CommonConfigModalBehavior.test.tsx tests/hooks/useCommonConfigSnippet.test.tsx`
- **Risks / compat**: Same persisted format. Complements CONFIG-15 (backend lock/backfill), not a duplicate.
- **Depends on**: none (land after FU-01; before or with CONFIG-15)
- **Prior review notes**: Mirror `CodexCommonConfigModal` exactly (draft reset on open and close, boolean `onSave`).
- **Review notes**:
  - Skeptic 2 showed each keystroke does more backend work than stated (legacy-usage migration + live rewrite) and
    that CONFIG-15 would add a live backfill per call, so FU-03 should land first or together with CONFIG-15.
  - Added step 4: `handleExtract` persists immediately today; in the draft model it must only fill the draft,
    otherwise "Cancel discards" is false after an extract. Added the matching acceptance criterion and test.
  - Nested panels: the snippet modal is a FullScreenPanel inside the provider panel; only the top panel handles
    Escape/Mod+S (`isTopPanel`), which FEARCH-27 relies on.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fearch-13"></a>

### FEARCH-13: Add direct unit tests for the API-key, template and Codex wire_api config helpers
- **Origin**: backlog FEARCH-13
- **Type**: test
- **Priority**: P2
- **Effort**: S
- **Files**: tests/utils/providerConfigUtils.apiKey.test.ts (new), tests/utils/providerConfigUtils.codex.test.ts, src/utils/providerConfigUtils.ts (delete `getCodexBaseUrl` only)
- **Problem**:
  - `src/utils/providerConfigUtils.ts` (1534 lines) exports save-path helpers with no direct tests:
    `getApiKeyFromConfig` (155), `applyTemplateValues` (203), `hasApiKeyField` (248), `setApiKeyInConfig` (280),
    `hasTomlCommonConfigSnippet` (352) and `isCodexChatWireApi` (709) have no test references at all;
    `extractCodexWireApi` (741) and `setCodexWireApi` (791) are covered only indirectly
    (`tests/components/buildAppSettingsConfig.test.ts:11-13,42,142`, `tests/config/codexChatProviderPresets.test.ts:147`).
  - `setCodexWireApi` runs on every non-official Codex submit (`helpers/buildAppSettingsConfig.ts:104-107`) and in
    `handleCodexApiFormatChange` (`ProviderForm.tsx:605-616`); `extractCodexWireApi` drives the API-format default on
    preset selection (`ProviderForm.tsx:1653`, `:1696`, `GrokBuildProviderForm.tsx:246`). They do JSON key surgery
    and TOML line surgery; a regression corrupts saved configs.
  - `getCodexBaseUrl` (`:1242`) has no references in `src` or `tests`.
- **Proposed solution**: Table-driven vitest suites pinning current behaviour; delete `getCodexBaseUrl`. No other
  production change; a test exposing a real bug stays as `it.todo` with a `// BUG:` note and is reported as a
  follow-up.
- **Acceptance criteria**: Each listed function has at least 3 direct cases including malformed input;
  `grep -rn getCodexBaseUrl src tests` is empty; suite green; `pnpm typecheck` passes.
- **Test plan**:
  - `tests/utils/providerConfigUtils.apiKey.test.ts` (new): `getApiKeyFromConfig` / `hasApiKeyField` /
    `setApiKeyInConfig` per app — Claude `ANTHROPIC_AUTH_TOKEN` vs `ANTHROPIC_API_KEY` via `apiKeyField`
    (`:329-335`), Gemini `env.GEMINI_API_KEY` (`:177`, `:263`, `:307-310`), Codex `env.CODEX_API_KEY` (`:183`,
    `:267`, `:319-322`), `createIfMissing` true/false, invalid JSON returns input unchanged; `applyTemplateValues`
    replaces `${VAR}` and leaves unknown placeholders.
  - `tests/utils/providerConfigUtils.codex.test.ts` (extend): `setCodexWireApi` (adds to the provider section,
    replaces an existing value, no provider section, CRLF input, idempotent); `extractCodexWireApi`;
    `isCodexChatWireApi`; `hasTomlCommonConfigSnippet`.
  - `pnpm vitest run tests/utils src/utils && pnpm typecheck`
- **Risks / compat**: Tests only plus one dead-function deletion.
- **Depends on**: none
- **Prior review notes**: Pin the Codex `env.CODEX_API_KEY` branch rather than "fixing" it.
  `updateCommonConfigSnippet`/`hasCommonConfigSnippet` cases belong to FU-01, which changes their array semantics;
  wire-API alias helpers are already covered by `src/utils/providerConfigUtils.test.ts`.
- **Review notes**:
  - Skeptic 1 corrections applied: `extractCodexWireApi`/`setCodexWireApi` have indirect coverage (now stated as
    "no direct table-driven tests"); `ProviderForm.tsx:610` is inside the `handleCodexApiFormatChange` callback, not
    an effect.
  - Do not touch `tests/utils/providerConfigUtils.json.test.ts` (FU-01's file).
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fearch-15"></a>

### FEARCH-15: Deduplicate provider-key field UI and validation for OpenCode/OpenClaw/Hermes
- **Origin**: backlog FEARCH-15
- **Type**: refactor
- **Priority**: P3
- **Effort**: S
- **Files**: src/components/providers/forms/ProviderForm.tsx, src/components/providers/forms/ProviderKeyField.tsx (new), src/components/providers/forms/helpers/validateProviderKey.ts (new), tests/components/ProviderKeyField.test.tsx (new), tests/components/validateProviderKey.test.ts (new)
- **Problem**:
  - Submit validation is triplicated: `const keyPattern = /^[a-z0-9]+(-[a-z0-9]+)*$/;` (`ProviderForm.tsx:1072`)
    then three near-identical blocks for OpenCode (`:1074-1103`, with the soft `opencode.modelsRequired` issue at
    `:1100-1102`), OpenClaw (`:1105-1129`) and Hermes (`:1131-1155`): required → invalid →
    `providerKeyStatusLoading` → duplicate (only when unlocked).
  - The key input with inline messages is copy-pasted three times (ids `opencode-key` 1865, `openclaw-key` 1931,
    `hermes-key` 1999; transform `toLowerCase().replace(/[^a-z0-9-]/g, "")` at 1869, 1935, 2003). The regex is
    re-inlined nine more times (1882, 1898, 1911, 1948, 1964, 1977, 2018, 2034, 2047). Copies differ only in i18n
    prefix, setter, Hermes `defaultValue`s and the OpenCode `!isAnyOmoCategory` gate.
- **Proposed solution**:
  1. `helpers/validateProviderKey.ts`: `PROVIDER_KEY_PATTERN`;
     `validateProviderKey(key, { existingKeys, locked, lockLoading })` → first failing code in today's order
     `"required" | "invalid" | "loading" | "duplicate"` (duplicate only when `!locked`) or `null`;
     `getProviderKeyInlineIssues(key, { existingKeys, locked })` → `{ invalid, duplicate }` (`invalid` requires a
     non-empty key).
  2. `ProviderKeyField` `{ id, value, onChange, i18n: {label, placeholder, hint, lockedHint, invalid, duplicate}, existingKeys, locked, lockLoading }`:
     label with `*`, the existing transform, `disabled={locked || lockLoading}`, destructive border, both inline
     messages possible at once, hint/locked hint otherwise.
  3. ProviderForm uses it in the three branches (same DOM ids) and replaces the three submit blocks with one loop
     over a per-app message map; `"loading"` → `providerForm.providerKeyStatusLoading`; `modelsRequired` stays
     outside the helper. `isProviderKeyLockStateLoading` (`:930`) and `isProviderKeyLocked` (`:951`) are reused.
- **Acceptance criteria**: Regex defined once; three call sites use `ProviderKeyField`; i18n keys, `defaultValue`s,
  check order and DOM ids unchanged; an empty key shows the hint, not an error.
- **Test plan**: `tests/components/validateProviderKey.test.ts` (code order, duplicate ignored when locked, invalid
  false for empty). `tests/components/ProviderKeyField.test.tsx`: `"lowercases and strips invalid chars"`,
  `"shows duplicate message when not locked"`, `"shows invalid and duplicate together"`,
  `"shows locked hint and is disabled when locked"`, `"disabled while lock state loading"`,
  `"empty value shows hint"`.
  `pnpm vitest run tests/components/ProviderKeyField.test.tsx tests/components/validateProviderKey.test.ts tests/components/ProviderForm && pnpm typecheck`
- **Risks / compat**: Pure UI refactor. FEARCH-24 adds a key suggestion through the same field; land 15 first.
- **Depends on**: none
- **Prior review notes**: `"required"` must not drive an inline error (empty shows the hint today); `"loading"` gets
  no inline message (the field is already disabled). Keep a separate inline-issues function because the UI can show
  `invalid` and `duplicate` together.
- **Review notes**:
  - Skeptic 2 verified every line reference and the inline rules exactly; the last phase did not touch this code.
    No changes.
- **Verdict**: ACCEPT

---

<a id="fearch-24"></a>

### FEARCH-24: Suggest a provider key from the chosen preset for OpenCode, OpenClaw and Hermes
- **Origin**: new
- **Type**: feature
- **Priority**: P2
- **Effort**: S
- **Files**: src/components/providers/forms/helpers/suggestProviderKey.ts (new), src/components/providers/forms/ProviderForm.tsx, tests/components/suggestProviderKey.test.ts (new), tests/components/ProviderForm.providerKeySuggestion.test.tsx (new)
- **Problem**:
  - Additive apps require a unique key matching `/^[a-z0-9]+(-[a-z0-9]+)*$/` before save (`ProviderForm.tsx:1072-1155`;
    `opencode.providerKeyRequired`, `…Invalid`, `…Duplicate`).
  - Selecting a preset clears the key: `resetOpencodeState` → `setOpencodeProviderKey("")`
    (`useOpencodeFormState.ts:206-207`), `resetOpenclawState` (`useOpenclawFormState.ts:174-175`),
    `resetHermesState` (`useHermesFormState.ts:197-199`), called from the preset branches (`ProviderForm.tsx:1743`,
    `:1769`, `:1787`). That also wipes a key the user already typed.
  - So every preset-based add stops at an empty required field (placeholder `my-provider`); the user must invent a
    slug and learns about collisions only from the inline duplicate message. No key suggestion exists anywhere.
- **Proposed solution**:
  - Pure helper `suggestProviderKey(name: string, existingKeys: string[]): string`: NFKD-normalize, strip diacritics,
    lowercase, replace runs of non-`[a-z0-9]` with `-`, trim dashes, cap at 40 chars without a trailing dash, fall
    back to `"provider"` when empty (e.g. CJK-only names), then dedupe with `-2`, `-3`, … against `existingKeys`. The
    result always matches the key pattern.
  - ProviderForm: `lastSuggestedKeyRef = useRef("")`. In the OpenCode (non-OMO), OpenClaw and Hermes preset branches
    (the preset selector renders only in add mode, `ProviderForm.tsx:1843`):
    1. Before `reset*State(config)`, read the current key (`opencodeForm.opencodeProviderKey`, …).
    2. After the reset: if the current key is non-empty and differs from `lastSuggestedKeyRef.current`, the user
       typed it → set it back unchanged.
    3. Otherwise, if the preset is "custom" or `isCustomTemplate` → leave the key empty and clear the ref.
    4. Otherwise set `suggestProviderKey(preset.name, additiveExistingProviderKeys)` and store it in the ref.
  - Use the untranslated `preset.name` (not `t(preset.nameKey)`), so the suggestion does not depend on the UI language.
- **Acceptance criteria**:
  - Picking a preset in add mode pre-fills a valid key that is not in `additiveExistingProviderKeys`
    (e.g. "Kimi For Coding" → `kimi-for-coding`, "火山Agentplan" → `agentplan`).
  - Picking another preset replaces a suggested key; a key the user typed survives preset changes (this test fails
    on current code).
  - "custom" and `isCustomTemplate` presets leave an untyped key empty.
  - Edit mode never changes the key; submit validation (required/invalid/loading/duplicate) is unchanged.
- **Test plan**:
  - `tests/components/suggestProviderKey.test.ts`: `"slugifies mixed case and spaces"`,
    `"strips diacritics and punctuation"`, `"falls back for CJK-only names"`, `"dedupes against existing keys"`,
    `"result always matches the provider key pattern"` (table over every shipped OpenCode/OpenClaw/Hermes preset name).
  - `tests/components/ProviderForm.providerKeySuggestion.test.tsx` (render harness as in
    `ProviderForm.liveSettingsConfig.test.tsx`): `"opencode preset pre-fills key"`,
    `"second preset replaces a suggested key"`, `"typed key survives a preset change"`,
    `"custom template keeps the key empty"`, `"edit mode keeps the stored key"`.
  - `pnpm vitest run tests/components/suggestProviderKey.test.ts tests/components/ProviderForm.providerKeySuggestion.test.tsx && pnpm typecheck`
- **Risks / compat**: Keys are only suggested; the stored id format is unchanged. If `existingKeys` is still loading
  when a preset is clicked, the suggestion can collide; the inline duplicate message and the submit check still block
  it. A slug can equal a provider id that OpenCode/OpenClaw/Hermes define built in (`openrouter`, `deepseek`); users
  can already type these today, and how each tool merges a custom entry with a built-in id cannot be verified here —
  note it in the PR, do not add a reserved list.
- **Depends on**: FEARCH-15
- **Review notes**:
  - Skeptic 2 found a contradiction in the plan: `reset*State` has already cleared the key, so "skip the suggestion if
    touched" could not keep a typed key. Replaced with the capture-before-reset + last-suggestion rule above, and
    added a test that fails on current code.
  - Skip "custom" and `isCustomTemplate` presets (otherwise keys like `custom-openai-compatible`).
  - Skeptic 1 suggested reusing OpenClaw's `suggestedDefaults` model-ref prefix as the key; skeptic 2 showed some are
    invalid keys (`ark_agentplan` contains `_`), and `rebaseOpenClawSuggestedDefaults`
    (`openclawProviderPresets.ts:58-84`) already rewrites model refs to the chosen key at submit. Slugify the name for
    all three apps; do not "fix" the rebase.
  - Land after FEARCH-15 (same field component).
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fearch-22"></a>

### FEARCH-22: Mount the Edit provider form only after the live config is resolved, and handle live-load failures
- **Origin**: new
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src/components/providers/EditProviderDialog.tsx, tests/components/EditProviderDialog.test.tsx
- **Problem**:
  - `EditProviderDialog` renders `ProviderForm` as soon as `initialData` exists (`EditProviderDialog.tsx:222-252`),
    i.e. with the DB `settingsConfig`, while the live config loads asynchronously (`:46-131`): OpenClaw always reads
    `openclawApi.getLiveProvider(provider.id)` (`:81-98`); Claude/Codex/Gemini/Hermes and the other exclusive apps
    read live for the current provider via `providersApi.getCurrent` (`:100-127`).
  - When live arrives, `initialData` changes and ProviderForm's `form.reset(defaultValues)` (`ProviderForm.tsx:627-629`)
    swaps `settingsConfig` to live, but `useOpenclawFormState.ts:70-104` seeds key, baseUrl, apiKey, api, models and
    User-Agent with lazy `useState` initializers and has no `useEffect` at all. The OpenClaw fields therefore show DB
    values on top of live JSON, and the next field edit writes them back: `handleOpenclawModelsChange` sets
    `config.models = models` (`:150-157`), replacing live's model list with the DB-derived one.
  - For every app that reads live, anything typed before live arrives is wiped by the reset, and Claude's one-shot
    edit-mode common-config init (`useCommonConfigSnippet.ts:125-165`) can run against the DB copy before the live
    reset. (Codex, Gemini and the Claude key/URL/model hooks do re-sync, so stale fields are OpenClaw-specific.)
  - Error paths: the exclusive branch is `try { … } finally { // no-op }` (`:101-127`) with no `catch`, so a rejected
    `providersApi.getCurrent` is an unhandled rejection from `void load()` (`:129`) and `hasLoadedLive` stays false;
    a non-object live result (`:107-110`) also never sets `hasLoadedLive`.
- **Proposed solution**:
  1. `const needsLiveRead = !isProxyTakeover && appId !== "opencode";` computed synchronously (Hermes and OpenClaw
     do read live).
  2. In `load`, set `hasLoadedLive` to true in every terminal branch: `catch` around `getCurrent` → DB fallback
     (`setLiveSettings(null)`); a null/non-object live value → DB fallback. Remove the empty `finally`.
  3. Render `ProviderForm` only when `!needsLiveRead || hasLoadedLive`; otherwise render, inside the same
     `FullScreenPanel`, a centered `Loader2` spinner with `role="status"` and `aria-label={t("common.loading")}`
     (existing key in all 4 locales; no new strings) and disable the footer Save button. ProviderForm then mounts
     once with the final `initialData`.
  4. Leave the `initialData` memo and the Codex `modelCatalog` rule unchanged.
- **Acceptance criteria**:
  - For an OpenClaw provider and for the current Claude provider, the mocked ProviderForm's first render already
    has `initialData.settingsConfig` equal to the live settings.
  - A rejected `get_current_provider` renders the form with DB settings and produces no unhandled rejection; a
    non-object live value falls back to DB.
  - Proxy-takeover and OpenCode edits render the form on the first render (no spinner frame).
  - Save is disabled while the spinner shows.
- **Test plan**: `tests/components/EditProviderDialog.test.tsx` (ProviderForm and FullScreenPanel are mocked at
  `:28-60`): `"does not render the form until openclaw live config resolves"` (deferred promise; spinner via
  `getByRole("status")`, then `findByTestId`), `"first initialData contains live settings for the current provider"`,
  `"falls back to DB when getCurrent rejects"`, `"falls back to DB when live settings are not an object"`,
  `"takeover and opencode render the form synchronously"` (synchronous `getByTestId`). Update `submitWithProviderKey`
  (`:212-241`) and the Hermes/Claude cases (`:243-264`) to `await screen.findByTestId("settings-config")` before
  clicking Save.
  `pnpm vitest run tests/components/EditProviderDialog.test.tsx`
- **Risks / compat**: A brief spinner on open for OpenClaw and for exclusive apps (local IPC, usually a few ms);
  optionally show it only after ~150 ms to avoid a flash. No data format change. FEARCH-27 edits the same dialog
  (panel props) and FEARCH-06 lazy-loads it; separate hunks.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed; skeptic 2 added the Claude common-config init race, which mounting once also removes.
  - Changes: derive `needsLiveRead` synchronously so the takeover/OpenCode paths keep rendering immediately (gating
    on `hasLoadedLive` alone would show a one-frame spinner). Skeptic 1 listed Hermes among the no-live paths; that
    is wrong — Hermes goes through `getCurrent` (`:100`), so it needs the read. Spinner label reuses `common.loading`.
  - The existing `submitWithProviderKey` tests click Save synchronously and will fail under gating unless they await
    the form; that edit is part of this ticket.
  - Gate rendering on the `open` prop as well (`open && …`) so a closing panel never flips back to the spinner
    while `useLastValidValue` keeps the provider.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fearch-27"></a>

### FEARCH-27: Guard unsaved edits in the Add/Edit provider panels and support Mod+S to save
- **Origin**: new
- **Type**: feature
- **Priority**: P2
- **Effort**: M
- **Files**: src/components/providers/forms/hooks/useFormDirtyReporter.ts (new), src/components/providers/forms/ProviderForm.tsx, src/components/providers/AddProviderDialog.tsx, src/components/providers/EditProviderDialog.tsx, tests/components/ProviderForm.dirty.test.tsx (new), tests/hooks/useFormDirtyReporter.test.tsx (new), tests/components/EditProviderDialog.test.tsx, tests/components/AddProviderDialog.test.tsx
- **Problem**:
  - FEUX-15 gave `FullScreenPanel` an unsaved-changes guard and Mod+S (`isDirty`, `onSave`, `saveDisabled`,
    `FullScreenPanel.tsx:32-36`; guard in `requestClose` `:161-171`; Mod+S `:313-324`, top panel only). Prompt,
    workspace and daily-memory editors use it (`PromptFormPanel.tsx:97`, `WorkspaceFileEditor.tsx:79`,
    `DailyMemoryPanel.tsx:306`).
  - The provider panels — the most edited forms in the app — do not: `AddProviderDialog.tsx:353-359` and
    `EditProviderDialog.tsx:226-241` pass only `isOpen`/`title`/`onClose`/`footer`. Back or Escape after editing an
    API key, model mapping or the JSON config closes immediately and drops the edits, and Mod+S does nothing.
- **Proposed solution**:
  1. Mod+S (all apps): both dialogs pass
     `onSave={() => { const f = document.getElementById("provider-form"); if (f instanceof HTMLFormElement) f.requestSubmit(); }}`
     and `saveDisabled={isFormSubmitting}`. All three forms already use `id="provider-form"` (`ProviderForm.tsx:1839`,
     `ClaudeDesktopProviderForm.tsx:742`, `GrokBuildProviderForm.tsx:398`); on the universal tab the form is not
     mounted, so Mod+S is a no-op there.
  2. `useFormDirtyReporter(snapshot: string, onDirtyChange?: (dirty: boolean) => void)` returning
     `{ onInteractCapture, resetBaseline }`:
     - the baseline is `null` until the first user interaction inside the `<form>` (`onPointerDownCapture` /
       `onKeyDownCapture` call `onInteractCapture`, which captures the snapshot of the last render, i.e. before the
       interaction's own change);
     - after that, an effect reports `dirty = snapshot !== baseline` to `onDirtyChange` only when it changes;
     - `resetBaseline()` sets the baseline back to `null`;
     - on unmount it reports `false`.
  3. ProviderFormFull (Claude, Codex, Gemini, OpenCode, OpenClaw, Hermes) builds the snapshot with a stable
     stringify of the watched form values (`name`, `notes`, `websiteUrl`, `settingsConfig`, `icon`, `iconColor`) plus
     the editor state that is not synced into `settingsConfig`: `{ codexAuth, codexConfig }` for Codex and
     `{ geminiEnv, geminiConfig }` for Gemini (`ProviderForm.tsx:977-997`, `:1306-1308`). Claude and the additive
     apps sync their hook fields into `settingsConfig`, so the form values suffice. `handlePresetChange` calls
     `resetBaseline()` in add mode.
  4. `ProviderFormProps.onDirtyChange?: (dirty: boolean) => void`; both dialogs keep `isDirty` state (reset to false
     on open) and pass it to `FullScreenPanel`. A successful submit closes via `onOpenChange(false)` as today (no
     prompt).
  5. Out of scope, documented in code and PR: Claude Desktop and Grok Build forms (their routes/mode/format live in
     component `useState`, `ClaudeDesktopProviderForm.tsx:260-309`, `GrokBuildProviderForm.tsx:88-154`), the
     universal-provider tab, and meta-only state built at submit (pricing toggles, request overrides,
     `customUserAgent`, `promptCacheRouting`). They get Mod+S but no dirty guard yet.
- **Acceptance criteria**:
  - Editing the name, the JSON config, a Claude API key, the Codex `config.toml` or the Gemini env, then pressing
    Back or Escape shows the discard confirm; "Keep editing" keeps the edits.
  - Opening Edit and closing without interaction never prompts, including providers whose init effects rewrite the
    config before the first interaction (Claude common-config merge, Codex snippet apply).
  - Reverting an edit reports clean; picking a preset in add mode does not by itself make the panel dirty.
  - Mod+S submits the provider form in both panels for every app; a successful save closes without a prompt; Mod+S
    while submitting does nothing.
- **Test plan**:
  - `tests/hooks/useFormDirtyReporter.test.tsx`: `"no report before interaction"`, `"dirty after change following
    interaction"`, `"revert reports clean"`, `"resetBaseline waits for the next interaction"`,
    `"reports false on unmount"`.
  - `tests/components/ProviderForm.dirty.test.tsx`: `"reports dirty after editing the name"`,
    `"editing the codex config marks dirty"`, `"editing the gemini env marks dirty"`,
    `"init adjustments before interaction are not dirty"`, `"preset selection re-baselines in add mode"`.
  - `tests/components/EditProviderDialog.test.tsx` (extend the FullScreenPanel mock to expose `isDirty`/`onSave`):
    `"passes isDirty from onDirtyChange to the panel"`, `"onSave submits the provider form"`. Same two cases in
    `tests/components/AddProviderDialog.test.tsx`.
  - `pnpm vitest run tests/hooks/useFormDirtyReporter.test.tsx tests/components/ProviderForm.dirty.test.tsx tests/components/EditProviderDialog.test.tsx tests/components/AddProviderDialog.test.tsx tests/components/FullScreenPanel*`
- **Risks / compat**: Pure UI; no persisted data. jsdom supports `HTMLFormElement.requestSubmit`. Async init that
  completes **after** the user's first interaction (a slow snippet load) is counted as a change and can cause one
  extra "discard?" prompt; a false prompt is acceptable, losing edits is not — document this in the hook. Nested
  panels (FU-03's snippet modal) work through `isTopPanel`. FEARCH-22 edits the same dialog; either order.
  FEUX-30 is the sibling ticket for the MCP, usage-script and pricing editors.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 showed the original reporter watched only react-hook-form values, which miss the Codex/Gemini editors
    (not synced into `settingsConfig`) and the Claude Desktop/Grok component state, so the guard would have missed
    the main edits for four apps. Fixed for Codex/Gemini by adding their editor state to the snapshot; Claude Desktop
    and Grok Build are explicitly scoped out of the dirty guard (they keep Mod+S) to stay within M — a follow-up can
    add their own snapshots.
  - Skeptic 2: universal tab not covered (now explicit), and async init after the first interaction gives false
    prompts (documented as accepted, with an init-before-interaction test).
  - Implementer pitfalls: capture the baseline in the capture-phase handler from the last rendered snapshot (a ref
    updated in an effect), not from `form.getValues()` after the event; preset clicks are interactions inside the
    form, so `resetBaseline()` must run in `handlePresetChange`.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fearch-21"></a>

### FEARCH-21: Save usage-script settings through a meta-only command instead of a full provider update that rewrites live
- **Origin**: new
- **Type**: fix
- **Priority**: P1
- **Effort**: M
- **Files**: src/hooks/useProviderActions.ts, src/lib/api/providers.ts, src-tauri/src/commands/provider.rs, src-tauri/src/services/provider/mod.rs, src-tauri/src/database/dao/providers.rs, src-tauri/src/lib.rs, tests/hooks/useProviderActions.test.tsx, tests/msw/handlers.ts, src-tauri/tests/provider_service.rs, src-tauri/src/database/tests.rs
- **Problem**: Saving the usage-query dialog overwrites the current provider's live config with the stale DB copy.
  - `saveUsageScript` (`src/hooks/useProviderActions.ts:264-305`) builds
    `{ ...provider, meta: { ...provider.meta, usage_script: script } }` from the card's provider object
    (`App.tsx:1642-1654`, `void saveUsageScript(usageProvider, script)`), which comes from `get_providers` — DB only
    (`ProviderService::list` → `get_all_providers`, `services/provider/mod.rs:2209-2214`) — and calls
    `providersApi.update(updatedProvider, activeApp)` (`:275`) → `update_provider` (`commands/provider.rs:49-59`) →
    `ProviderService::update` (`mod.rs:2283`).
  - For the current provider of an exclusive app, `update` rewrites live from that payload:
    `write_live_with_common_config` (`mod.rs:2492`) → `write_live_snapshot` → `write_json_file_private`
    (`live.rs:1160-1166`), a whole-file overwrite of `~/.claude/settings.json` (Codex/Gemini analogues); under
    takeover it rewrites the restore backup (`:2463`); for additive apps whose provider is in live it rewrites that
    provider's entry (`:2427`).
  - The DB copy learns about live edits only on switch-away (`switch_normal` backfill, `mod.rs:2775-2807`). Keys
    written to live since the last switch (`enabledPlugins`, `permissions`, `hooks`, `model` — by the user or the
    CLI) are silently reverted when the user only changes a usage-query setting, and the next switch backfills the
    truncated file, so the loss becomes permanent. The Edit dialog reads live for the current provider precisely to
    avoid this (`EditProviderDialog.tsx:100-127`); the usage dialog does not.
  - It also re-runs settings validation and common-config normalization (`mod.rs:2296-2299`) for a change that
    touches only `meta.usage_script`.
- **Proposed solution**:
  1. DAO (`database/dao/providers.rs`): `Database::update_provider_meta(app_type: &str, id: &str, meta: &ProviderMeta) -> Result<bool, AppError>`:
     clone `meta`, `prune_shadowed_extra()`, `std::mem::take` the `custom_endpoints` (they live in
     `provider_endpoints`; leave that table untouched, as `save_provider`'s update branch does),
     `UPDATE providers SET meta = ?1 WHERE id = ?2 AND app_type = ?3`, return whether a row changed (same SQL shape as
     the migration at `database/schema.rs:1171`).
  2. Service (`services/provider/mod.rs`): `ProviderService::update_usage_script(state, app_type, provider_id, script: UsageScript) -> Result<(), AppError>`:
     `get_provider_by_id` (an `AppError` naming the id if missing), set `meta.usage_script = Some(script)`, run
     `normalize_usage_script_credential_overrides` (it resolves credentials from the DB `settings_config`, the same
     input as today), then `update_provider_meta`. No live write, no `save_provider`, no lock.
  3. Command `update_provider_usage_script(app, providerId, usageScript)` in `commands/provider.rs` (sync, like
     `update_provider`, `#[allow(non_snake_case)]` params as in the endpoint commands at `:734-768`), registered next
     to `update_provider` in `lib.rs:1261`.
  4. Frontend: `providersApi.updateUsageScript(providerId, appId, script)`; `saveUsageScript` calls it instead of
     `update`, keeps the existing invalidations (`["providers", app]`, `usageKeys.script(...)`, subscription quota)
     and toasts. MSW handler in `tests/msw/handlers.ts`.
- **Acceptance criteria**:
  - Saving a usage script never calls `update_provider` and leaves every live file byte-identical.
  - Only the `meta` column changes: `settings_config`, name and `provider_endpoints` rows are unchanged.
  - `usage_script` credential overrides equal to the provider's own key/base URL are cleared exactly as `update`
    clears them today.
  - An unknown provider id returns `Err`, which the existing failure toast shows.
  - `update_provider` behaviour for every other caller is unchanged.
- **Test plan**:
  - `src-tauri/tests/provider_service.rs` (use `lock_test_mutex`, `reset_test_fs`, `create_test_state`):
    `update_usage_script_does_not_touch_live_config` (current Claude provider after `switch`; append
    `"enabledPlugins":{"x":true}` to live `settings.json`; call; assert the file bytes are unchanged and the DB meta
    holds the script), `update_usage_script_clears_api_key_override_equal_to_provider_key`,
    `update_usage_script_keeps_settings_config_and_endpoints`, `update_usage_script_missing_provider_errors`.
  - `src-tauri/src/database/tests.rs`: `update_provider_meta_only_touches_meta_column`.
  - `tests/hooks/useProviderActions.test.tsx`: rewrite the three existing `saveUsageScript` tests (`:537-620`, which
    mock and assert `providersApi.update`) to assert `providersApi.updateUsageScript(provider.id, "claude", script)`;
    add `"saveUsageScript never calls providersApi.update"`; add `updateUsageScript` to the file's
    `vi.mock("@/lib/api")`.
  - `cd src-tauri && cargo test --test provider_service update_usage_script && cargo test --lib database && cargo clippy --all-targets -- -D warnings`;
    `pnpm vitest run tests/hooks/useProviderActions.test.tsx && pnpm typecheck`.
- **Risks / compat**: New command only; the stored meta JSON shape is identical. `services/provider/mod.rs` is
  CONFIG's file and is also edited by CONFIG-15/17/26; keep the method self-contained.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the silent revert (P1/M justified).
  - Corrections: there is no `commands/endpoints.rs`; the DB-only pattern is `services/provider/endpoints.rs:35-85`
    with commands at `commands/provider.rs:734-768`. The existing `saveUsageScript` tests assert `update` and must be
    rewritten, not only extended.
  - Changed: skeptic 2 flagged a read-modify-write race (a switch backfill's `save_provider` of `settings_config`
    between this method's read and a full-row save would be lost). I replaced "save_provider" with a meta-column-only
    DAO update, which removes the race without taking the switch lock (CONFIG-17's lock is not needed here).
  - Implementer pitfalls: never call any `write_live*`, `sync_current_*` or locking helper from the new method; keep
    calling the `usageKeys.script(...)` factory (FEUX-21 moves that key's root); the CLI writing to `settings.json`
    is plausible third-party behaviour, but user hand edits alone justify the fix.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fearch-28"></a>

### FEARCH-28: Refresh failover/proxy flags and the switched app's provider list on tray and backend switch events
- **Origin**: new
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src/hooks/useProviderEventBridge.ts (new), src/hooks/useTauriEvent.ts, src/App.tsx, src/lib/api/providers.ts, tests/hooks/useProviderEventBridge.test.tsx (new), tests/hooks/useTauriEvent.test.tsx (new)
- **Problem**:
  - Clicking a provider in the tray turns auto-failover off for that app
    (`set_proxy_flags_sync(app_type_str, proxy_enabled, false)`, `src-tauri/src/tray.rs:551-555`) and emits
    `"proxy-flags-changed"` (`:575`, payload `{ appType, proxyEnabled, autoFailoverEnabled: false, providerId }`) and
    `"provider-switched"` (`:579`). Nothing in `src/` listens to `proxy-flags-changed`.
  - `["autoFailoverEnabled", app]` (`src/lib/query/failover.ts:185-192`) and `["appProxyConfig", app]`
    (`src/lib/query/proxy.ts:76-82`) do not poll, and TanStack v5 refetches only on `visibilitychange`, so in a
    visible window the FailoverToggle keeps showing "on" and `ProviderActions` stays in failover mode: the main button
    toggles queue membership instead of switching (`ProviderActions.tsx:94-95`, `:115-116`).
  - App's `provider-switched` listener (`App.tsx:359-388`) is hand-rolled via `providersApi.onSwitched`
    (`providers.ts:129-136`, its only caller), re-subscribes on every `activeApp` change and refetches only when
    `event.appType === activeApp` (other apps refetch when shown, `staleTime: 0`; invalidating by `event.appType` is
    a simplification, not a visible fix).
  - `useTauriEvent` calls `void handlerRef.current(event.payload)` (`useTauriEvent.ts:21-23`): a synchronous throw or
    a rejected promise from a handler escapes the listener. App's current handlers do not reject in practice
    (`invalidateQueries` resolves when refetches fail; tray updates are caught), so this is defensive hardening.
- **Proposed solution**:
  - `useProviderEventBridge()` on `useTauriEvent`: `provider-switched` → `invalidateQueries({ queryKey: ["providers", appType] })`
    (the active query refetches immediately); `proxy-flags-changed` → invalidate `["autoFailoverEnabled", appType]`,
    `["appProxyConfig", appType]` and `["proxyStatus"]`. App calls it once and drops the hand-rolled effect; remove
    `providersApi.onSwitched`.
  - `useTauriEvent`: `try { Promise.resolve(handlerRef.current(payload)).catch((e) => console.error(…)); } catch (e) { console.error(…); }`.
  - Do not invalidate `["settings"]` (CONFIG-03 fixed the stale-settings overwrite server-side; a refetch could reset
    an open settings form).
- **Acceptance criteria**:
  - A `proxy-flags-changed` event for `claude` invalidates `["autoFailoverEnabled","claude"]` and
    `["appProxyConfig","claude"]`; the FailoverToggle reflects "off" without a focus change.
  - A `provider-switched` event invalidates that app's providers query, for the active and for non-active apps.
  - A handler that throws synchronously or rejects is caught and logged; no unhandled rejection.
  - `providersApi.onSwitched` no longer exists; `tests/integration/App.test.tsx:240` (emits `provider-switched`)
    stays green.
- **Test plan**: `tests/hooks/useProviderEventBridge.test.tsx` with `emitTauriEvent` (`tests/msw/tauriMocks.ts:41`)
  and an `invalidateQueries` spy: `"proxy-flags-changed invalidates failover and proxy config caches"`,
  `"provider-switched invalidates the event app providers"`, `"unsubscribes on unmount"`.
  `tests/hooks/useTauriEvent.test.tsx`: `"async handler rejection is caught and logged"`,
  `"sync handler throw is caught and logged"`.
  `pnpm vitest run tests/hooks tests/integration/App.test.tsx && pnpm typecheck`
- **Risks / compat**: Event names and payloads unchanged. Extra invalidations are cheap.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the missing listener. Corrections applied: listener lines are `App.tsx:359-388`; the
    non-active-app staleness and the unhandled-rejection claims were overstated and are now described as
    simplification/hardening.
  - Coordination: FEAT-13 (failover toast) depends on this ticket and adds its toast inside `useProviderEventBridge`
    (one `provider-switched` subscription); keep the bridge's `provider-switched` handler free of awaits that could
    delay a sibling toast. FEARCH-18 no longer moves this listener.
  - SHELL-32 contract: on a failed tray switch SHELL-32 restores the previous flags and emits nothing; that is
    consistent, because the UI never saw the transient change. Do not add an emit on failure.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fearch-29"></a>

### FEARCH-29: Stop polling the full provider list every 10 s while the proxy runs
- **Origin**: new
- **Type**: perf
- **Priority**: P3
- **Effort**: S
- **Files**: src/lib/query/queries.ts, src/App.tsx, tests/lib/providersQuery.test.tsx
- **Problem**:
  - `useProvidersQuery` sets `refetchInterval: isProxyRunning ? 10000 : false` (`src/lib/query/queries.ts:66-69`),
    commented as reflecting "backend circuit breaker auto-disabling proxy targets"; App passes `isProxyRunning`
    (`App.tsx:282-284`).
  - Cost while the proxy runs (all day for takeover users): every 10 s `get_providers` + `get_current_provider`
    (~720 round trips/hour), each serializing every provider's `settings_config` and `meta`; the DAO runs one
    `provider_endpoints` query per provider (N+1, `database/dao/providers.rs:75-76`, recorded in
    `docs/roadmap/next-phase/backlog.md:319-322`), then TanStack deep-compares the result.
  - No backend path changes provider rows at runtime without an event or an explicit invalidation: the circuit
    breaker writes `provider_health` only (`proxy/provider_router.rs:158`, read by `useProviderHealth`, which polls on
    its own); `set_current_provider` runs only via `hot_switch_provider_inner`, whose callers are the switch command
    (the mutation invalidates) and failover (`failover_switch.rs:141` emits `provider-switched`); tray and profile
    paths emit too; universal sync, profile apply, failover-queue mutations and deep-link import invalidate
    explicitly; WebDAV/S3 auto-sync only uploads.
- **Proposed solution**: Remove `refetchInterval` and the `isProxyRunning` option from `useProvidersQuery` (delete the
  field from `UseProvidersQueryOptions` so it cannot be re-enabled by accident); drop the argument in App. Freshness
  comes from mutation invalidations, `provider-switched` (FEARCH-28 broadens it) and focus/visibility refetch.
- **Acceptance criteria**: With the proxy running, no `get_providers` call happens without an event, mutation or
  visibility change; `UseProvidersQueryOptions` no longer has `isProxyRunning`; `ProviderList` still receives
  `isProxyRunning` for its health badges.
- **Test plan**: `tests/lib/providersQuery.test.tsx`: `"does not poll get_providers"` (fake timers, advance 30 s, MSW
  counter stays at 1) and `"still refetches on window focus"` (default `refetchOnWindowFocus`).
  `tests/integration/App.test.tsx` stays green.
  `pnpm vitest run tests/lib/providersQuery.test.tsx tests/integration && pnpm typecheck`
- **Risks / compat**: A future backend path that mutates providers without an event would lag until focus; FEARCH-28's
  bridge is the place to add such events. Safe without FEARCH-28 (today's listener already refetches when
  `provider-switched` names the active app). FEARCH-05 and FEARCH-12 edit the same hook (separate hunks).
- **Depends on**: none
- **Review notes**:
  - Both skeptics independently enumerated the writers and confirmed the poll is redundant. Present it as removing
    pointless background work (structural sharing already prevents re-renders), hence P3.
  - Added the focus-refetch assertion and the type removal. The N+1 itself is DATA's (see Out-of-lane notes).
- **Verdict**: ACCEPT

---
