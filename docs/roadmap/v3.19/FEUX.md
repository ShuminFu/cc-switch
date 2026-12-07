# FEUX — Frontend UX: usage, sessions, MCP, skills, prompts, settings panels, i18n, a11y, editors

Reviewed tickets selected for the v3.19 development phase. Each ticket was drafted by an area auditor (carried backlog items were re-validated against the code at commit `8e8ebd9`), checked by two independent adversarial skeptics, then ruled on and amended by a design reviewer. The **Review notes** of a ticket override its proposal where they differ. Line numbers refer to `8e8ebd9`.

| Ticket | Batch | Type | Priority | Effort | Title |
|---|---|---|---|---|---|
| [FEUX-25](#feux-25) | C08 (wave 1) | fix | P2 | S | Keep unsaved WebDAV/S3 settings edits when the Cloud Sync section is collapsed or the Settings tab changes |
| [FEUX-33](#feux-33) | C08 (wave 1) | refactor | P3 | M | Share one upload/download flow between WebDAV and S3 sync settings (and fix the S3 incompatible-version message) |
| [FEUX-17](#feux-17) | C15 (wave 1) | fix | P2 | S | Validate auto-failover settings with a tested pure validator (idle timeout 0 or 60–600 s) and delete the dead CircuitBreakerConfigPanel |
| [FU-04](#fu-04) | C16 (wave 1) | fix | P2 | S | Unwrap a pasted {"mcpServers":{…}} wrapper in the MCP form into id + spec instead of using "mcpServers" as the server id |
| [FEUX-30](#feux-30) | C16 (wave 1) | feature | P2 | M | Guard unsaved edits and add Mod+S in the MCP server form, the usage-script editor and the pricing editor |
| [FEUX-28](#feux-28) | C17 (wave 1) | feature | P2 | M | Filter the request log by status class (errors, 4xx, 5xx) and keep the previous page visible while the next one loads |
| [FEUX-21](#feux-21) | C18 (wave 1) | perf | P2 | S | Narrow and throttle the usage dashboard's live invalidation, and move usage-script queries out of the "usage" key namespace |
| [FEUX-22](#feux-22) | C19 (wave 1) | perf | P3 | S | Build the session search index lazily once per session list, and highlight messages with the deferred, trimmed query |

---

<a id="feux-25"></a>

### FEUX-25: Keep unsaved WebDAV/S3 settings edits when the Cloud Sync section is collapsed or the Settings tab changes
- **Origin**: new (backlog "Follow-ups surfaced by review" item 5, not ticketed)
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src/components/settings/SettingsPage.tsx, src/components/ui/accordion.tsx, tests/components/SettingsPage.keepMounted.test.tsx (new)
- **Problem**:
  - **The edits exist only in local state.** WebDAV and S3 credentials stay in `WebdavSyncSection`'s local state
    until an explicit Save: `WebdavSyncSection.tsx:264-294` ("credentials are only persisted on explicit Save"), with
    the dirty flags at `:243,293`.
  - **Radix unmounts the section.**
    - The section is inside an uncontrolled accordion item (`SettingsPage.tsx:323-327`
      `<Accordion type="multiple" defaultValue={[]}>`; the cloud sync item is at `:431-456`), which sits in the
      Advanced `TabsContent` (`:315`).
    - Radix unmounts closed accordion content (Collapsible 1.1.12: `children: isOpen && children`) and inactive tab
      content (Tabs 1.1.13: `present && children`).
    - So collapsing "Cloud Sync", or switching to another Settings tab (e.g. to look something up in Usage), silently
      discards a half-typed WebDAV URL, user name, password or S3 keys.
    - On remount, `:337-373` re-initialises the form from the saved config.
    - A tab switch also resets which accordion sections are expanded.
  - The root cause is the same as FEUX-04's (Hermes tabs).
- **Proposed solution**:
  - **Accordion wrapper** (`ui/accordion.tsx:42-53`): when `forceMount` is passed, add `data-[state=closed]:hidden`
    to the outer element. With `forceMount`, Radix keeps the content mounted and never sets `hidden`
    (`isOpen = context.open || isPresent`, `hidden: !isOpen`).
  - **Cloud sync item**: mount its `AccordionContent` with `forceMount`.
  - **Advanced tab**:
    - keep it mounted after its first visit: track `visitedTabs` in SettingsPage;
    - once the tab has been visited, pass `forceMount` and `className="… data-[state=inactive]:hidden"` to its
      `TabsContent`. Radix Tabs sets `hidden: !present`, which is never true with `forceMount`.
- **Acceptance criteria**:
  - Type a WebDAV URL, collapse and re-open Cloud Sync: the value and the "unsaved" marker are still there.
  - Type it, switch to the Usage tab and back to Advanced: same result.
  - A closed Cloud Sync section and an inactive, visited Advanced tab carry the `hidden` class. jsdom cannot check
    visibility or tab order, so the class is what the test asserts.
  - The Advanced tab's panels do not mount before the tab is first opened.
- **Test plan**:
  - New `tests/components/SettingsPage.keepMounted.test.tsx`. Do **not** extend `SettingsDialog.test.tsx`: it mocks
    `ui/tabs` (`:163-185`; its `TabsContent` returns null when inactive and ignores `forceMount`) and mocks
    `WebdavSyncSection` as a static div (`:240-244`).
  - In the new file:
    - use the real `ui/tabs` and `ui/accordion`;
    - mock `WebdavSyncSection` with a **stateful** stub: an `<input aria-label="webdav url">` backed by its own
      `useState`;
    - mock the settings hooks as `SettingsDialog.test.tsx` does;
    - switch tabs with `userEvent` or `fireEvent.mouseDown`, because Radix Tabs activates on mousedown.
  - Cases:
    - `"keeps unsaved webdav edits across accordion collapse"`;
    - `"keeps unsaved webdav edits across tab switches"`;
    - `"does not mount advanced panels before the tab is opened"`.
  - Run `pnpm vitest run tests/components/SettingsPage.keepMounted.test.tsx tests/components/SettingsDialog.test.tsx tests/components/WebdavSyncSection.test.tsx`.
- **Risks / compat**:
  - Hidden content stays mounted, so its effects keep running. `WebdavSyncSection` has no polling or listeners, so
    this is harmless.
  - The accordion close animation does not play for the force-mounted item, because it is hidden at once. That is
    cosmetic.
  - Leaving the Settings view entirely still discards edits (the same class as FU-25).
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the bug and the Radix mechanics in `node_modules`.
  - **Replaced the test plan**: the original cases in `SettingsDialog.test.tsx` would test the mocks; they could
    neither fail before the fix nor pass after it.
  - **Why `forceMount` here, and lifted state in FEUX-04**: lifting would mean moving about 25 `useState`s (WebDAV and
    S3 forms, dirty flags) out of `WebdavSyncSection`, which is a larger and riskier change. FEUX-04 lifted state
    because its parent already needed the dirty flags.
  - **Ordering**: FEUX-33 and SYNC-31 also edit `WebdavSyncSection.tsx` and its tests. This ticket barely touches that
    file and lands first.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="feux-33"></a>

### FEUX-33: Share one upload/download flow between WebDAV and S3 sync settings (and fix the S3 incompatible-version message)
- **Origin**: new
- **Type**: refactor
- **Priority**: P3
- **Effort**: M
- **Files**: src/components/settings/WebdavSyncSection.tsx, src/hooks/useRemoteSyncActions.ts (new), src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/hooks/useRemoteSyncActions.test.tsx (new), tests/components/WebdavSyncSection.test.tsx
- **Problem**:
  - **The same flow exists twice.** `WebdavSyncSection.tsx` (1,867 lines) contains two copies of one four-step flow:
    - WebDAV `handleUploadClick/Confirm` and `handleDownloadClick/Confirm` (`:545-650`);
    - S3 `handleS3UploadClick/Confirm` and `handleS3DownloadClick/Confirm` (`:763-861`).

    Each copy has its own `actionState`, `dialogType`, `remoteInfo` and `closeDialog` (`:242,314-322` vs
    `:298-300,323-326`).
  - **The copies have drifted.**
    - On an incompatible remote snapshot, WebDAV reports
      `incompatibleVersion { protocolVersion, dbCompatVersion }` (`:607-612`), while S3 passes
      `{ version: info.version }` (`:820-824`) to a different string in all four locales: en "Remote data is
      incompatible (version {{version}})".
    - When the protocol matches but the DB compat version differs (the common case after a schema bump), S3 users see
      "version 2" and cannot tell why the data is incompatible.
    - `RemoteSnapshotInfo` already carries `protocolVersion` and `dbCompatVersion` (`src/types.ts:328-339`).
  - **S3 has no tests.** `tests/components/WebdavSyncSection.test.tsx` covers the WebDAV flow (`:357-535`) but has no
    S3 test at all (`grep -ci s3` → 0).
  - **An upload refetches the whole app.** After an **upload**, both copies call `queryClient.invalidateQueries()` with
    no filter (`:580,796`), which refetches every active query. An upload changes only the sync status in settings
    (`commands/webdav_sync.rs:114-122`, `s3_sync.rs:106-114`).
- **Proposed solution**:
  - **New hook `useRemoteSyncActions({ api: { fetchRemoteInfo, upload, download }, i18nPrefix, dirty })`**, with
    `i18nPrefix` `"settings.webdavSync"` or `"settings.s3Sync"`.
    - It returns
      `{ actionState, dialogType, remoteInfo, closeDialog, onUploadClick, onUploadConfirm, onDownloadClick, onDownloadConfirm }`.
    - It keeps today's WebDAV behaviour: the dirty block, fetching the remote info, the compatibility check and the
      toasts.
    - It reads `dirty` **at click and confirm time**, from a ref updated on every render. The existing tests "blocks …
      if form changes after dialog opens" (`:414`, `:466`) depend on this.
    - It keeps the asymmetry for an empty remote: on upload, no remote is fine (`remoteInfo = null`); on download, it
      shows the `noRemoteData` toast.
  - **Use the hook twice** in `WebdavSyncSection`, and delete both hand-written copies.
  - **Message**: both transports use the `{ protocolVersion, dbCompatVersion }` message. Change
    `settings.s3Sync.incompatibleVersion` in all four locales to the WebDAV text and placeholders; that text is
    transport-neutral.
  - **Invalidation**: after an upload, invalidate only `["settings"]`. After a download, keep the full invalidation.
- **Acceptance criteria**:
  - `WebdavSyncSection.tsx` shrinks by at least 150 lines, and no `handleS3UploadClick`-style duplicates remain.
  - All existing WebDAV tests pass unchanged, and the same scenarios pass for S3 through the hook.
  - An incompatible S3 snapshot with `dbCompatVersion: 7` shows the protocol and database versions.
  - After an upload, only `["settings"]` is invalidated.
- **Test plan**:
  - New `tests/hooks/useRemoteSyncActions.test.tsx`, table-driven over both transports:
    - dirty block, and dirty set after the dialog opens;
    - empty remote on upload, and on download;
    - incompatible remote;
    - upload confirm success and failure;
    - download confirm success and failure;
    - upload invalidation scope.
  - Add one S3 smoke test to `tests/components/WebdavSyncSection.test.tsx`.
  - Run both files, then `pnpm test:unit`.
- **Risks / compat**:
  - A pure frontend refactor; the Tauri commands are the same.
  - The locale strings also hard-code "protocol v2 / db-v6" (see the out-of-lane notes).
- **Depends on**: FEUX-25 (ordering only)
- **Review notes**:
  - Both skeptics confirmed the ticket. Skeptic 1 confirmed the line savings (about 205 duplicated lines), and that
    narrowing to `["settings"]` is safe.
  - **Added**:
    - the ref-based `dirty` read;
    - the empty-remote asymmetry;
    - reusing the WebDAV wording for S3. Prefer changing the S3 strings over deleting the key, so the
      usedKeys/localeParity baselines need no change.
  - **Sequencing**: FEUX-25 first. SYNC-31 (S3 addressing style) also edits this file and its test, so rebase onto it.
    SYNC-33 refactors the backend counterpart and does not conflict.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="feux-17"></a>

### FEUX-17: Validate auto-failover settings with a tested pure validator (idle timeout 0 or 60–600 s) and delete the dead CircuitBreakerConfigPanel
- **Origin**: backlog FEUX-17
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src/components/proxy/AutoFailoverConfigPanel.tsx, src/components/proxy/failoverValidation.ts (new), src/components/proxy/CircuitBreakerConfigPanel.tsx (delete), src/lib/query/failover.ts, src/lib/query/proxy.ts, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/failoverValidation.test.ts (new), tests/components/AutoFailoverConfigPanel.test.tsx (new)
- **Problem**:
  - **The accepted range contradicts the hint and the manual.** `AutoFailoverConfigPanel.tsx:71`
    `streamingIdleTimeout: { min: 0, max: 600 }` accepts 1–59. The hint at `:347-352`
    (`proxy.autoFailover.streamingIdleHint`, en.json:2707: "range 60-600s, 0 to disable") and
    `docs/user-manual/en/4-proxy/4.3-failover.md:124` ("60-600 (0 to disable)") say otherwise.
  - **The backend does not validate.** `commands/proxy.rs:131-148` (`update_proxy_config_for_app`) passes the value
    to `dao/proxy.rs:287` (`streaming_idle_timeout = ?6`) unchanged.
  - **The effect is real.** When failover is on:
    - `handler_context.rs:266-279` returns the configured idle timeout;
    - `proxy/response_processor.rs:700-713` applies it per chunk.

    A value of 5 aborts any stream that pauses for 5 s.
  - **Errors appear only as one toast.** `:152-158` joins all range errors into one toast, and the inputs are never
    marked invalid.
  - **The circuit-breaker panel is dead code.**
    - `CircuitBreakerConfigPanel.tsx` (356 lines) is imported nowhere and duplicates the parse/range logic.
    - Its hooks `useCircuitBreakerConfig`/`useUpdateCircuitBreakerConfig` (`lib/query/failover.ts:67,77`) are used only
      by it.
    - The `["circuitBreakerConfig"]` invalidation in `useUpdateAppProxyConfig` (`lib/query/proxy.ts:104`) is then
      orphaned.
- **Proposed solution**:
  - **New `failoverValidation.ts`**: `validateFailoverForm(form)` returns
    `{ ok: boolean; values: FailoverValues; errors: Partial<Record<FailoverField, { min: number; max: number; allowZero?: boolean }>> }`.
    - Keep the `^-?\d+$` parsing and the existing ranges (`:67-78`).
    - The idle rule becomes `0 || 60..600`.
  - **Component**:
    - Use the validator in `handleSave`.
    - Mark each invalid input with `aria-invalid="true"` and an inline message linked by `aria-describedby`, next to the
      hint id.
    - The messages are `proxy.autoFailover.rangeError` ("Must be between {{min}} and {{max}}") and `rangeErrorOrZero`
      ("Must be 0 or between {{min}} and {{max}}"), new in all four locales.
    - Keep the summary toast, and do not call the mutation while invalid.
  - **Delete**:
    - `CircuitBreakerConfigPanel.tsx`;
    - the two hooks only it uses (`lib/query/failover.ts:64-86`);
    - the orphaned `["circuitBreakerConfig"]` invalidation at `lib/query/proxy.ts:104`.

    Keep the `failoverApi` functions (`lib/api/failover.ts:43,48`), because the Tauri commands stay.
- **Acceptance criteria**:
  - Saving idle timeout 30 is rejected inline and no mutation is called. 0, 60 and 600 are accepted.
  - The validator has table tests.
  - `grep -rn "CircuitBreakerConfigPanel\|useCircuitBreakerConfig\|useUpdateCircuitBreakerConfig\|\"circuitBreakerConfig\"" src`
    is empty, and typecheck passes.
- **Test plan**:
  - `tests/components/failoverValidation.test.ts`:
    - idle: 0 ok, 30 error, 59 error, 60 ok, 600 ok, 601 error;
    - `"abc"` and `"-1"` are errors;
    - firstByte: 0 error, 1 ok;
    - maxRetries: 10 ok, 11 error;
    - errorRate: 100 ok.
  - `tests/components/AutoFailoverConfigPanel.test.tsx`:
    - mock `@/lib/query/proxy` (`useAppProxyConfig`, `useUpdateAppProxyConfig`);
    - `"rejects idle timeout below 60 inline"` expects `aria-invalid="true"` and `mutateAsync` not called;
    - `"saves a valid form"`.
  - Run `pnpm vitest run tests/components/failoverValidation.test.ts tests/components/AutoFailoverConfigPanel.test.tsx tests/lib/failover.test.tsx`,
    then `pnpm typecheck`.
- **Risks / compat**:
  - A user who stored 1–59 keeps the value until they next save a failover field. Then the inline error asks them to
    fix it. Stored data is never rewritten automatically.
  - `tests/lib/failover.test.tsx` imports only `useProviderHealth`, so the deletion breaks no test.
- **Depends on**: none
- **Prior review notes**:
  - The live timeout is in `response_processor.rs`, not in the dead `response_handler.rs`.
  - The justification rests on the UI contradicting its hint and the manual.
  - Out-of-lane follow-up: a backend clamp in `update_proxy_config_for_app` (backlog "Follow-ups surfaced by review"
    item 3; PROXYCORE.md out-of-lane note).
- **Review notes**:
  - Skeptic 1 confirmed the ticket (0.92), including the backend path and the dead panel.
  - Added the orphaned invalidation at `lib/query/proxy.ts:104` to the deletion list (skeptic 1's amendment).
  - The input's `min="0"` stays, because 0 is valid.
  - **Optional**: a test that the en hint strings mention the validator's bounds. Do not block on it.
  - **Out of scope**: stored values of 1–59 still take effect at runtime. A runtime clamp in
    `handler_context.rs::streaming_timeout_config` (treat 1–59 as 60) belongs to PROXYCORE and is noted at the end of
    this file.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-04"></a>

### FU-04: Unwrap a pasted {"mcpServers":{…}} wrapper in the MCP form into id + spec instead of using "mcpServers" as the server id
- **Origin**: follow-up FU-04
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src/utils/formatters.ts, src/components/mcp/McpFormModal.tsx, tests/utils/formatters.test.ts (new), tests/components/McpFormModal.test.tsx
- **Problem**:
  - **The parser unwraps the wrong key.** `src/utils/formatters.ts:43-58`: `parseSmartMcpJson` unwraps any single-key
    object whose value is a non-array object. So `{"mcpServers":{"fetch":{…}}}` returns `id: "mcpServers"` and
    `config: {"fetch":{…}}`.
  - **The modal uses the result as is.** `McpFormModal.tsx:243-262` validates the unwrapped config and auto-fills ID
    and name with `result.id` ("mcpServers"). `:337-338` then saves `result.config` as the spec.
  - **The existing guard never fires.**
    - `useMcpValidation.ts:69-71` returns `mcp.error.singleServerObjectRequired` only when the validated object itself
      has `mcpServers`, and the unwrap has already removed it.
    - The inner `{"fetch":{…}}` has no `type`, so the pre-save checks (`McpFormModal.tsx:348-358`) do not fire either.
  - **The backend then rejects it.** `validate_server_spec` (`src-tauri/src/mcp/validation.rs:14-28`) treats a spec
    without `type` as stdio and rejects it for a missing `command`. `errorUtils.ts:83` maps that to
    `mcp.error.commandRequired`.
  - **Result**: pasting the format most MCP READMEs show gives:
    - ID and name "mcpServers";
    - no inline error;
    - a "command is required" toast on save, although the pasted config has a command.

    With several servers, the intended `singleServerObjectRequired` hint never appears. `formatters.ts` has no tests.
- **Proposed solution**:
  - **Detect the wrapper first.** In `parseSmartMcpJson`, before the generic single-key unwrap, check whether `parsed`
    is a plain object with a key `mcpServers` whose value is a plain object. This applies **whatever the sibling
    keys are**; siblings are ignored.
    - Exactly one entry: return `{ id: thatKey, config: thatValue, formattedConfig }`.
    - Zero or several entries: return `{ config: parsed, formattedConfig, wrapperError: "notSingleServer" }`. This is
      a typed flag, not a throw, because the modal needs the text to stay editable.
  - **The modal** maps `wrapperError` to `mcp.error.singleServerObjectRequired`, both inline (`handleConfigChange`)
    and at submit, where it blocks `upsert`.
  - **Keep the existing single-key unwrap** for `"fetch": {…}` fragments and for `{"fetch":{…}}`.
- **Acceptance criteria**:
  - `parseSmartMcpJson('{"mcpServers":{"fetch":{"command":"uvx"}}}')` returns id `"fetch"` and config
    `{command:"uvx"}`.
  - In the modal, pasting that text auto-fills ID `fetch`, and submit calls `upsert` with the **inner** spec
    (`{command:"uvx", …}`) under id `fetch`.
  - With two entries, or zero, under `mcpServers`, the modal shows `singleServerObjectRequired` and `upsert` is never
    called.
  - `{"mcpServers":{"fetch":{…}},"inputs":[]}` unwraps to `fetch`.
  - `'"fetch": {"command":"uvx"}'` and `'{"fetch":{"command":"uvx"}}'` behave as before.
- **Test plan**:
  - New `tests/utils/formatters.test.ts`:
    - wrapper with one entry, with two entries, with zero entries, and with a sibling key;
    - key fragment, single-key object, plain spec;
    - empty string;
    - invalid JSON throws.
  - `tests/components/McpFormModal.test.tsx`:
    - `"pasting an mcpServers wrapper fills id fetch and saves the inner spec"` (assert the `upsert` arguments);
    - `"mcpServers with two servers blocks submit"`.
  - Run `pnpm vitest run tests/utils/formatters.test.ts tests/components/McpFormModal.test.tsx tests/hooks/useMcpValidation.test.tsx`,
    then `pnpm typecheck`.
- **Risks / compat**: a server genuinely named `mcpServers` can no longer be pasted as `{"mcpServers":{…spec…}}`; its
  spec has to be pasted alone. That is acceptable, because the backend config files use `mcpServers` as the
  container key.
- **Depends on**: none
- **Prior review notes**:
  - Found during the B19 implementation (FEUX-03 review notes); backlog "Follow-ups surfaced by review" item 2.
  - Unchanged at 8e8ebd9.
- **Review notes**:
  - Skeptic 1 confirmed the ticket (0.92).
  - Applied skeptic 1's two amendments: defined behaviour with sibling keys (they are ignored), and the test now
    asserts the **inner** spec reaches `upsert`, not just that the ID is filled.
  - **Relation to FEAT-14 (bulk import)**: it is complementary, not a duplicate. Land FU-04 first; it is S and
    self-contained. When FEAT-14 lands, the `singleServerObjectRequired` message may point to the bulk-import
    action. Do not handle the VS Code `{"servers":{…}}` form here; FEAT-14 owns it.
  - FEUX-30 and FEUX-34 also edit `McpFormModal.tsx`; this ticket lands first.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="feux-30"></a>

### FEUX-30: Guard unsaved edits and add Mod+S in the MCP server form, the usage-script editor and the pricing editor
- **Origin**: new
- **Type**: feature
- **Priority**: P2
- **Effort**: M
- **Files**: src/components/mcp/McpFormModal.tsx, src/components/UsageScriptModal.tsx, src/components/usage/PricingEditModal.tsx, src/App.tsx, tests/components/McpFormModal.test.tsx, tests/components/PricingEditModal.test.tsx, tests/components/UsageScriptModal.dirty.test.tsx (new)
- **Problem**:
  - **The guard exists but three editors do not use it.**
    - FEUX-15 added `isDirty`, `onSave` and `saveDisabled` to `FullScreenPanel` (`common/FullScreenPanel.tsx:23-36`).
      Back and Escape go through a discard confirm when `isDirty` is true, and Mod+S calls `onSave`.
    - Only the prompt, workspace-file and daily-memory editors use it.
    - Three other full-screen editors pass only `onClose`, so Back, or Escape with focus outside an input, discards
      everything without a prompt, and Mod+S does nothing:
      - `McpFormModal.tsx:423-427`: ID, name, description, tags, URLs, the JSON/TOML config and the per-app toggles;
      - `UsageScriptModal.tsx:862-867`: the whole usage-script/template configuration (`script` state, `:313`;
        `selectedTemplate`, `:412`);
      - `PricingEditModal.tsx:89-97`: model pricing (`formData`, `:32-39`).
  - **"Discard" does not discard in the usage-script editor.**
    - `UsageScriptModal` stays mounted after it closes. It is rendered as
      `{effectiveUsageProvider && <UsageScriptModal key={effectiveUsageProvider.id} isOpen={Boolean(usageProvider)} …>}`
      (`App.tsx:1642-1648`), and `effectiveUsageProvider = useLastValidValue(usageProvider)` (`:251`) keeps the last
      provider after close.
    - So closing does not reset its state: edits that were closed away reappear the next time that provider's editor
      opens.
    - A snapshot taken at mount would also be stale on the second open.
- **Proposed solution**:
  - **McpFormModal**:
    - mounts conditionally (`UnifiedMcpPanel.tsx:187`), so capture the snapshot once:
      `useState(() => snapshot)` of `{formId, formName, formDescription, formHomepage, formDocs, formTags, enabledApps, formConfig}`;
    - `isDirty` is true when any field differs. Compare `formConfig` with `isTextDirty` (`utils/textNormalization.ts:33`,
      CRLF-safe); in TOML mode, normalise both sides with the same `normalizeTomlText` that `handleConfigChange`
      applies;
    - pass `isDirty`, `onSave={handleSubmit}` and `saveDisabled={saving || (!isEditing && !!idError)}`, exactly the
      footer's condition (`:432`).
  - **UsageScriptModal**:
    - in `App.tsx`, re-key the modal per open: add `usageOpenSeq` state, incremented when `onConfigureUsage` opens a
      provider (`:1051`), and use `key={`${effectiveUsageProvider.id}:${usageOpenSeq}`}`. Each open then starts from
      the saved provider, and "Discard" really discards;
    - inside, snapshot `{ script, selectedTemplate }` at mount, compute `isDirty` with a stable `JSON.stringify`
      comparison, and pass `onSave={handleSave}` (`:478`).
  - **PricingEditModal**:
    - snapshot `formData` and compute `isDirty` with a shallow compare;
    - `onSave` calls `formRef.current?.requestSubmit()` (the form is `id="pricing-form"`);
    - `saveDisabled={updatePricing.isPending}`.
- **Acceptance criteria**:
  - In each editor, change a field and press Back: the discard confirm opens. "Keep editing" keeps the edit;
    "Discard" closes. With no changes, Back closes immediately.
  - Mod+S in each editor runs the same save path as the footer button. For MCP, `upsertMcpServer` is called once. Mod+S
    does nothing while the footer button would be disabled.
  - Reverting an edit, including the CRLF→LF normalisation in the config editor, clears the dirty state.
  - Usage script: edit, Back, Discard, then reopen the same provider: the saved script is shown. Save, then reopen:
    not dirty.
- **Test plan**:
  - `tests/components/McpFormModal.test.tsx`: `"asks before discarding a changed form"`, `"Mod+S saves"`,
    `"Mod+S is blocked by a duplicate id"`.
  - `tests/components/PricingEditModal.test.tsx` mocks `FullScreenPanel` (`:28-41`), so make the mock record its props.
    Case: `"reports dirty after editing a price and onSave submits"`: `isDirty` becomes true, and calling the
    recorded `onSave` triggers `mutateAsync`.
  - New `tests/components/UsageScriptModal.dirty.test.tsx`:
    - setup: real `FullScreenPanel`, mocked settings query and `usageApi`, and a tiny harness that reproduces App's
      keyed rendering;
    - `"asks before discarding a changed script"`;
    - `"discard then reopen shows the saved script"`.
  - Run the three files, then `pnpm test:unit`.
- **Risks / compat**:
  - Applying an MCP preset or the wizard counts as an edit, which is intended.
  - Re-keying the usage modal resets transient state (e.g. test results) between opens, which is also intended.
  - Other tickets edit `UsageScriptModal.tsx`: FEARCH-21 (save path) and DATA-14 (extracts the provider lists). Rebase
    onto them.
- **Depends on**: FU-04 (ordering only, same file)
- **Review notes**:
  - **Skeptic 2: PARTIALLY_CONFIRMED.** A mount-time snapshot is wrong for `UsageScriptModal`, which stays mounted
    across closes. Fixed by re-keying per open in `App.tsx`, which also makes "Discard" real. Added the
    discard-then-reopen test.
  - **Skeptic 1's amendments, all applied**:
    - `saveDisabled` mirrors the footer's duplicate-id guard;
    - TOML normalisation;
    - the PricingEditModal test asserts the props the mocked panel receives.
  - **FEARCH-27** builds a react-hook-form dirty reporter for the provider panels. These three editors use plain
    `useState`, so no shared helper is required. Do not block on FEARCH-27.
  - `McpFormModal` has no state-initialising effects, apart from the dark-mode observer that FEUX-34 replaces, so its
    mount snapshot is safe.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="feux-28"></a>

### FEUX-28: Filter the request log by status class (errors, 4xx, 5xx) and keep the previous page visible while the next one loads
- **Origin**: new (supersedes FEAT-04)
- **Type**: feature
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/services/usage_stats.rs, src/types/usage.ts, src/lib/query/usage.ts, src/components/usage/RequestLogTable.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/RequestLogTable.test.tsx, tests/lib/useRequestLogs.test.tsx (new)
- **Problem**:
  - **Failed requests cannot be listed.**
    - The only status filter is an exact-code select with five hard-coded codes (`RequestLogTable.tsx:150-155`: all,
      200, 400, 401, 429, 500), backed by `l.status_code = ?` (`usage_stats.rs:1493-1496`).
    - The proxy itself logs its failures as 502 (forward failed), 503 (no provider, breakers open, retries exhausted)
      and 504 (timeout) (`handlers.rs` `log_forward_error`, `error_mapper.rs:20-50`). None of these can be selected,
      nor can 403, 404 or Anthropic's 529.
    - Users debugging failover or a flaky relay cannot list "all failed requests".
  - **The table jumps on every change.** Every page, filter or range change shows the 400 px skeleton (`:169`
    `isLoading ? (`), because `useRequestLogs` (`usage.ts:305-331`) uses a new key per page and has no
    `placeholderData`.
- **Proposed solution**:
  - **Backend**:
    - Add `#[serde(default)] pub status_class: Option<String>` to `LogFilters` (`usage_stats.rs:101-111`).
    - In `get_request_logs`, map:
      - `"success"` → `l.status_code BETWEEN 200 AND 299`;
      - `"error"` → `l.status_code NOT BETWEEN 200 AND 299`;
      - `"4xx"` → `BETWEEN 400 AND 499`;
      - `"5xx"` → `BETWEEN 500 AND 599`.
    - Any other value returns `AppError::InvalidInput`. If both `status_code` and `status_class` are set, both
      conditions apply (AND).
    - The condition goes into the shared `where_clause`, so the count and page queries agree. If FEAT-03/DATA-30 has
      extracted `build_request_log_filter`, put it there, so the CSV export honours it too.
  - **TS**: add `statusClass?: "success" | "error" | "4xx" | "5xx"` to `LogFilters` (`src/types/usage.ts:116-123`), to
    `RequestLogsKey` and to `usageKeys.logs`. It must be part of the cache key.
  - **UI**:
    - Rebuild the select with prefixed values so they cannot collide:
      - All;
      - `class:success`, `class:error`, `class:4xx`, `class:5xx`;
      - a `SelectSeparator`;
      - `code:200`, `400`, `401`, `403`, `404`, `429`, `500`, `502`, `503`, `504`, `529`.
    - A pure `parseStatusFilter(value)` returns `{ statusCode?, statusClass? }`, so a class and a code are never sent
      together. Selecting resets the page to 0.
    - New keys `usage.statusFilter.{success,errors,clientErrors,serverErrors}` in all four locales.
    - Widen the trigger from `w-[100px]` (`:146`) to fit the localized labels (e.g. `min-w-[120px] w-auto`).
  - **`useRequestLogs`**:
    - set `placeholderData: keepPreviousData`;
    - the table shows the skeleton only when there is no data at all;
    - while `isPlaceholderData`, it dims the body and sets `aria-busy="true"`.
- **Acceptance criteria**:
  - **Rust**: with rows of status 200, 404, 429, 500 and 529:
    - `status_class = "error"` returns 4 rows (total 4), `"4xx"` 2, `"5xx"` 2 and `"success"` 1;
    - `"bogus"` returns `InvalidInput`;
    - `status_code` alone behaves as before.
  - **UI**: selecting "Errors" calls `getRequestLogs` with `statusClass: "error"` and no `statusCode`, and resets to
    page 1.
  - **Paging**: while page 2 loads, page-1 rows stay rendered with `aria-busy`, and no skeleton appears.
- **Test plan**:
  - Rust: `test_get_request_logs_status_class_filters` and `test_get_request_logs_rejects_unknown_status_class` in the
    `usage_stats.rs` test module; run `cd src-tauri && cargo test --lib usage_stats`.
  - `tests/components/RequestLogTable.test.tsx`, which mocks `useRequestLogs` and `ui/select`:
    - add unit cases for `parseStatusFilter`;
    - change the `ui/select` mock to a native `<select>` that forwards `onValueChange`, with `SelectItem` rendering
      `<option>`. Then add `"errors filter sends statusClass"`, asserting the mock's arguments;
    - add `"renders previous rows dimmed while placeholder data"`, where the mock returns
      `{ data, isPlaceholderData: true }`.
  - New `tests/lib/useRequestLogs.test.tsx`: the real hook with a mocked `usageApi.getRequestLogs` and a deferred
    promise for page 2. Case: `"keeps previous page data while the next page loads"`.
  - Run `pnpm vitest run tests/components/RequestLogTable.test.tsx tests/lib/useRequestLogs.test.tsx`, then
    `pnpm typecheck`.
- **Risks / compat**:
  - The new filter field is optional and additive on the IPC payload, so old callers are unaffected.
  - With `keepPreviousData`, a *filter* change also shows the old rows dimmed until the new ones arrive. That is
    intended and marked with `aria-busy`.
  - Session-imported rows always have status 200, so "Errors" never lists them. That is correct.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the ticket.
  - **Changes**:
    - `5xx` is now `BETWEEN 500 AND 599`.
    - Unknown classes are rejected, not ignored. This is FEAT-04's policy, which both FEAT skeptics preferred:
      ignoring would silently return all rows.
    - The option values are prefixed.
    - The trigger is widened.
    - The test plan is fixed: the existing file mocks both `useRequestLogs` and `ui/select`, so neither the
      placeholder behaviour nor `onValueChange` can be exercised there without the changes above.
  - **FEAT-04 is a full duplicate** (both FEAT skeptics agree). This ticket is the superset and owns the feature, so
    FEAT-04 should be rejected.
  - **Overlaps**:
    - FEAT-03/DATA-30 (CSV export) touch the same filter code and the same toolbar.
    - FU-21 and FEUX-16 edit other lines of `RequestLogTable.tsx`.

    Rebase onto whichever lands first.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Notes from merged duplicates** (apply them here):
  - From FEAT-04 (rejected by the FEAT editor as a duplicate of FEUX-28):
    Keep FEUX-28 and settle the conflicts there (for the FEUX editor):
    1. Reject an unknown `statusClass` with `AppError::InvalidInput`. Do not ignore it, because ignoring it silently
    returns all rows.
    2. Pick one naming. FEUX-28's `success|error|4xx|5xx` is fine.
    3. Namespace the select values (`class:<x>` / `code:<n>`) so the codes and classes cannot collide.
    4. Widen the `w-[100px]` trigger (`RequestLogTable.tsx:146`) for the ja/zh labels.
    5. `SelectGroup` and `SelectSeparator` already exist (`ui/select.tsx:112-120`).
    6. Session-imported rows always have `status_code = 200`, so "error" correctly never matches them.
    7. If DATA-30 extracts a shared WHERE builder, put the class predicate there so CSV export honours it.

---

<a id="feux-21"></a>

### FEUX-21: Narrow and throttle the usage dashboard's live invalidation, and move usage-script queries out of the "usage" key namespace
- **Origin**: new (supersedes the frontend half of DATA-26)
- **Type**: perf
- **Priority**: P2
- **Effort**: S
- **Files**: src/lib/query/usage.ts, src/hooks/useUsageEventBridge.ts, src/components/usage/UsageDashboard.tsx, src/components/UsageScriptModal.tsx, tests/hooks/useUsageEventBridge.test.tsx (new), tests/lib/usageKeys.test.ts (new)
- **Problem**:
  - **Usage scripts share the dashboard's key namespace.** `usageKeys.script(providerId, appType)` is
    `[...usageKeys.all, providerId, appType]` (`src/lib/query/usage.ts:148-149`), and `limits` is too (`:146-147`).
    - So every `invalidateQueries({ queryKey: usageKeys.all })` also marks every provider's usage-script query
      invalidated. The callers are the event bridge (`useUsageEventBridge.ts:23-27`), the dashboard's refresh-interval
      change (`UsageDashboard.tsx:126`) and pricing save/delete (`usage.ts:378,389`).
    - The provider list is unmounted while Settings (and the dashboard) is shown (`App.tsx:928-936` vs the default
      branch).
    - When the user returns, every card with a usage script re-runs it (`useUsageQuery`, `queries.ts:255-279`), and
      each run is a third-party HTTP request. This defeats the 5-minute `staleTime`.
  - **Every log row triggers a dashboard refetch round.**
    - The bridge invalidates the whole namespace on every `usage-log-recorded` event.
    - The backend coalesces emits to at most one per 200 ms (`src-tauri/src/usage_events.rs:22-23,46-71`), and a
      session import notifies once per row (`session_usage_store.rs:304-306`). Bursts therefore reach about 5 events
      per second.
    - Each event refetches the active dashboard queries. In the default Logs tab there are about 5: summary-by-app,
      trends, provider-stats and model-stats as filter options, and logs. Pricing is added when its accordion is open.
    - `invalidateQueries` defaults to `cancelRefetch: true`, and Tauri `invoke` cannot be aborted. Superseded aggregate
      queries therefore keep running in the backend under the DB mutex.
  - **The script cache uses a duplicated literal key.** `UsageScriptModal.tsx:552,601,631,673` write it with
    `["usage", provider.id, appId]` instead of `usageKeys.script`.
- **Proposed solution**:
  - **Move the per-provider keys to their own roots**:
    - `script: (p, a) => ["usageScript", p, a] as const`;
    - `limits: (p, a) => ["usageLimits", p, a] as const`.

    Replace the four literals in `UsageScriptModal.tsx` with `usageKeys.script(provider.id, appId)`.
    `useUsageCacheBridge`, `mutations.ts:161,165` and `useProviderActions.ts:282` already use `usageKeys.script` and
    need no change.
  - **Add `invalidateUsageStats(queryClient)`** in `usage.ts`: `invalidateQueries({ predicate })`, where the predicate
    matches `queryKey[0] === "usage"` and `queryKey[1]` not in `{"pricing","detail"}`. This is an **exclusion** list,
    so a future stats family is never silently left out.
    - Use it in the event bridge and in the dashboard's refresh-interval change.
    - Pricing mutations keep invalidating `usageKeys.all`, because costs change the stats; after the key move that no
      longer touches the scripts.
  - **Throttle the bridge**:
    - leading plus trailing, at most one `invalidateUsageStats` per 1000 ms (`USAGE_EVENT_THROTTLE_MS`);
    - clear the timer on unmount.
- **Acceptance criteria**:
  - 10 `usage-log-recorded` events within 300 ms cause exactly 2 invalidation rounds (leading and trailing).
  - After an event, `["usage","pricing"]`, `usageKeys.detail("r1")` and `usageKeys.script("p1","claude")` are not
    invalidated (`getQueryState(key)?.isInvalidated === false`), while summary, trends, provider-stats and logs keys
    are.
  - `invalidateQueries({ queryKey: usageKeys.all })` no longer invalidates a usage-script query.
  - `grep -rn '\["usage", provider' src` is empty, and `tests/hooks/useUpdateProviderMutation.test.tsx` passes.
- **Test plan**:
  - New `tests/hooks/useUsageEventBridge.test.tsx`:
    - setup: `vi.useFakeTimers()`, render the hook in a QueryClient wrapper seeded with one query per key family, and
      fire events with `emitTauriEvent` from `tests/msw/tauriMocks.ts`;
    - `"throttles bursts to leading and trailing invalidation"`;
    - `"does not invalidate pricing, detail or usage scripts"`;
    - `"clears the pending trailing call on unmount"`.
  - New `tests/lib/usageKeys.test.ts`: `"usage script and limits keys are outside usageKeys.all"`.
  - Run `pnpm vitest run tests/hooks/useUsageEventBridge.test.tsx tests/lib/usageKeys.test.ts tests/hooks/useUpdateProviderMutation.test.tsx tests/hooks/useProviderActions.test.tsx`,
    then `pnpm test:unit`.
- **Risks / compat**:
  - Query keys are in memory only (no persister), so renaming them is safe.
  - During bursts, live updates arrive at most 1 s late.
- **Depends on**: none
- **Review notes**:
  - **Both skeptics: PARTIALLY_CONFIRMED.** The script-cache invalidation is real and is the main user-visible cost
    (third-party HTTP calls on return). The refetch count was overstated.
  - **Changes**:
    - Removed every `DataSourceBar` element (`usageKeys.dataSources()`, the `data-sources` predicate entry, the
      session-sync path). The component is dead code.
    - Corrected the cost to about 5 active queries per event.
    - Replaced the hard-coded family list with an exclusion predicate (skeptic 1).
    - Added the `cancelRefetch` argument, which supports the throttle.
  - **Duplicate with DATA-26**: this ticket owns the frontend.
    - DATA-26 should be rejected, or reduced to a backend-only follow-up that does not add a second throttle; two
      stacked throttles delay updates by up to about 2 s.
    - Both DATA skeptics recommended this resolution.
  - **Ordering**:
    - FEARCH-18(e) rewrites `useUsageEventBridge` on `useTauriEvent`. Whichever lands second keeps the throttle and the
      predicate.
    - FEARCH-21 changes `saveUsageScript`. Its invalidation must use `usageKeys.script(...)`, never a literal key.
  - Leave the default `cancelRefetch` in place; the throttle bounds the restarts.
  - `useProviderLimits` has no caller. Moving its key is enough; do not delete it here.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Notes from merged duplicates** (apply them here):
  - From DATA-26 (rejected by the DATA editor as a duplicate of FEUX-21):
    - Both skeptics: the problem is real, but the frontend half duplicates **FEUX-21**. FEUX-21 does predicate
    invalidation, moves the script and limits keys out of the `usage` namespace, fixes the four literal keys in
    UsageScriptModal.tsx, and adds a 1 s leading+trailing throttle.
    - Once FEUX-21's frontend throttle exists, a backend emit throttle has marginal value: an emit is a cheap IPC event
    and the cost is the refetch fan-out. DATA-06 already cuts session-import notifies to one per file.
    - Rejected in favour of FEUX-21 + DATA-06. If profiling later shows the emit thread per debounce window
    (usage_events.rs:59-70) matters, file a separate small backend ticket.

---

<a id="feux-22"></a>

### FEUX-22: Build the session search index lazily once per session list, and highlight messages with the deferred, trimmed query
- **Origin**: new (merged FEUX-23)
- **Type**: perf
- **Priority**: P3
- **Effort**: S
- **Files**: src/hooks/useSessionSearch.ts, src/components/sessions/SessionManagerPage.tsx, tests/hooks/useSessionSearch.test.ts (new), tests/components/SessionManagerPage.test.tsx
- **Problem**:
  - **The index is rebuilt on every filter change.**
    - `useSessionSearch.ts:22-25` derives `filteredByProvider` from `providerFilter`, and the FlexSearch index memo
      (`:27-48`) depends on it: `new FlexSearch.Index({ tokenize: "full", resolution: 9 })` plus one `add()` per session
      (id, title, summary, project dir, source path).
    - So every provider-chip click, and every sessions refetch that returns changed data, rebuilds the whole index
      synchronously on the main thread.
    - The index is built even when the search box is empty, which is the common case.
    - Measured with the repo's flexsearch 0.8.212: building a `"full"` index for 3,000 synthetic sessions takes about
      240–720 ms depending on the machine (`"forward"`: about 110–140 ms). Switching "All" → "Claude" → "All" costs two
      rebuilds.
  - **The message pane highlights with the raw query** (formerly FEUX-23).
    - The list uses the deferred query (`SessionManagerPage.tsx:241` `useDeferredValue(search)`, used at `:266,876`).
    - The message pane gets `searchQuery={findQueryActive ? findNeedle : search}` (`:1958-1960`): raw and untrimmed.
    - `highlightText` escapes the query verbatim (`utils.ts:284-287`). So `"foo "` highlights only "foo" followed by a
      space, while the list (trimmed, `useSessionSearch.ts:52`) matches every "foo".
- **Proposed solution**:
  - **Index**:
    - Build the index lazily from `sessions` (ids = indexes into `sessions`), memoised on `sessions` only, through a
      lazy getter:
      `const getIndex = useMemo(() => { let idx: Index | null = null; return () => (idx ??= buildIndex(sessions)); }, [sessions]);`.
    - Nothing is built until the first non-empty query.
  - **`search(query)`**:
    - Non-empty query: `getIndex().search(needle, { limit: sessions.length })`, map the ids to sessions, then filter
      by `providerFilter`.
    - Empty query: return a memoised, recency-sorted list filtered by provider (memo on `sessions` and
      `providerFilter`).
  - Keep the public API (`{ search }`) and the result ordering.
  - **Highlight**: pass `findQueryActive ? findNeedle : deferredSearch.trim()` to `SessionMessageItem`.
- **Acceptance criteria**:
  - Opening the page and changing `providerFilter` with an empty query construct no `FlexSearch.Index`.
  - The first non-empty query constructs exactly one. Changing the provider filter afterwards constructs none, and a
    new `sessions` array leads to one more on the next query.
  - For a fixture of mixed providers, `search(q)` returns the same sessions in the same order as the current
    implementation, both for "all" and for a single provider; `search("")` keeps recency order.
  - Typing `"hello "` in the session search highlights "hello" in the message pane.
- **Test plan**:
  - New `tests/hooks/useSessionSearch.test.ts`:
    - wrap the **real** library:
      `vi.mock("flexsearch", async (orig) => { const actual = await orig(); const Index = vi.fn((o) => new actual.default.Index(o)); return { default: { ...actual.default, Index } }; })`.
      Counting works and the ordering stays real.
    - `renderHook` with `rerender({ providerFilter })`;
    - `"does not build an index until a query is entered"`;
    - `"does not rebuild the index when the provider filter changes"`;
    - `"filters search hits by provider in index order"`: compare with a per-provider index built in the test;
    - `"empty query returns provider sessions by recency"`.
  - `tests/components/SessionManagerPage.test.tsx`: `"message highlight uses the trimmed search query"`. The existing
    find tests (`:721-834`) show that the pane renders in jsdom.
  - Run `pnpm vitest run tests/hooks/useSessionSearch.test.ts tests/components/SessionManagerPage.test.tsx`.
- **Risks / compat**:
  - The first search now indexes all sessions, not only the current provider's. A user with many other-provider
    sessions pays this once per sessions list, instead of on every chip switch.
  - Opening the page no longer builds any index.
  - The message highlight now lags typing by one deferred render, like the list.
- **Depends on**: none
- **Review notes**:
  - **Both skeptics confirmed the cost.** Skeptic 2 measured 625–720 ms, more than the ticket's 340 ms.
  - Skeptic 1 noted that the page opens with `providerFilter = appId` (`SessionManagerPage.tsx:242-244`), so an
    always-full eager index would make the first open slower. Switched to the lazy build.
  - Ordering equivalence holds because FlexSearch ties fall back to insertion order. It must be tested with the real
    library (skeptic 2).
  - **FEUX-23 merged here**: both skeptics narrowed it to the one-line trimmed and deferred highlight fix.
  - Dropped from FEUX-23: the `lowerContents` memo, the `findMessageMatches` signature change and the `forceExpanded`
    lift. Messages are virtualized, and lowercasing costs only about 5–10 ms on a 15 MB conversation, while the memo
    would double the conversation's memory. Do not reintroduce them.
  - FEUX-16, FEUX-29 and DATA-29 edit `SessionManagerPage.tsx`; rebase onto them.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Notes from merged duplicates** (apply them here):
  - From FEUX-23 (rejected by the FEUX editor as a duplicate of FEUX-22):
    - Both skeptics: PARTIALLY_CONFIRMED.
    - The valid one-line fix and its test are merged into FEUX-22, which edits the same search flow. The perf part is
    rejected.

---
