# FEUX — Frontend UX, i18n & accessibility

Reviewed tickets selected for the next phase. Each ticket was drafted by an area auditor, then checked by two independent adversarial skeptics against the code at commit `c06bf59`, then ruled on and amended by a design reviewer. **Review notes** override the original proposal wherever they disagree.

| Ticket | Batch | Type | Priority | Effort | Title |
|---|---|---|---|---|---|
| [FEUX-01](#feux-01) | B20 (wave 1) | i18n | P1 | S | Add the missing usage.appFilter.grokbuild label and guard dynamic i18n key families |
| [FEUX-03](#feux-03) | B19 (wave 1) | fix | P1 | S | Fix stale onChange closures and value echo in JsonEditor/MarkdownEditor (MCP form silently overwrites user-edited ID/name) |
| [FEUX-04](#feux-04) | B19 (wave 1) | fix | P1 | S | Keep unsaved Hermes memory edits when switching between the Agent/User tabs |
| [FEUX-05](#feux-05) | B11 (wave 1) | security | P1 | M | Harden the deep-link confirmation dialog: full prompt preview, existing-MCP notice, consistent secret masking, and no request replacement during review |
| [FEUX-06](#feux-06) | B19 (wave 1) | security | P2 | S | Require explicit confirmation before binding the local proxy to a non-loopback address, and warn while one is configured |
| [FEUX-07](#feux-07) | B18 (wave 1) | fix | P2 | S | Fix the Sessions provider filter (missing Hermes, raw-id tooltip) and stop unhandled rejections on delete |
| [FEUX-08](#feux-08) | B24 (wave 2) | perf | P2 | M | Virtualize long flat session lists and defer search filtering |
| [FEUX-09](#feux-09) | B24 (wave 2) | feature | P2 | M | Add find-in-conversation (Mod+F) to the session detail pane |
| [FEUX-10](#feux-10) | B18 (wave 1) | feature | P2 | S | Open request details from the usage log table (make upstream error messages visible) |
| [FEUX-11](#feux-11) | B18 (wave 1) | fix | P2 | S | Add error states and dark-mode-safe loading/status colours to the usage dashboard |
| [FEUX-12](#feux-12) | B17 (wave 1) | fix | P2 | S | Make ConfirmDialog async-aware to prevent double-submitting destructive actions |
| [FEUX-13](#feux-13) | B24 (wave 2) | a11y | P2 | M | Give icon-only controls accessible names and reveal hover-only actions on keyboard focus |
| [FEUX-14](#feux-14) | B19 (wave 1) | fix | P1 | M | Make Escape close only the top-most FullScreenPanel, and give panels dialog semantics, focus management and a ref-counted scroll lock |
| [FEUX-15](#feux-15) | B19 (wave 1) | feature | P2 | M | Guard unsaved edits in full-screen editors and add Mod+S to save |

---

<a id="feux-01"></a>

### FEUX-01: Add the missing `usage.appFilter.grokbuild` label and guard dynamic i18n key families
- **Type**: i18n
- **Priority**: P1
- **Effort**: S
- **Files**: src/i18n/locales/en.json, src/i18n/locales/zh.json, src/i18n/locales/zh-TW.json, src/i18n/locales/ja.json, tests/i18n/dynamicKeys.test.ts (new)
- **Problem**:
  - `KNOWN_APP_TYPES` contains `grokbuild` (`src/types/usage.ts:179-185`), but `usage.appFilter` only has
    `all, claude, codex, gemini, opencode` in all four locales.
  - `UsageDashboard.tsx:47` builds the filter buttons from `["all", ...KNOWN_APP_TYPES]`, and `:220` uses
    ``t(`usage.appFilter.${type}`)`` as the button `title`/`aria-label`. `UsageHero.tsx:194` uses the same key for
    the **visible** hero label, rendered at :262-267.
  - With real i18next the result is the raw string `usage.appFilter.grokbuild` in every locale.
  - No test covers template-literal key families. Besides `usage.appFilter.${type}`, `apps.${appId}` is used at
    `PromptFormPanel.tsx:26`, `PricingConfigPanel.tsx:144/150/280`, `AddProviderDialog.tsx:370` and `App.tsx:1175`.
    Whenever a new app type is added, these break silently.
- **Proposed solution**:
  1. Add `usage.appFilter.grokbuild` = `"Grok Build"` (a brand name, the same in all four locales) next to `opencode`.
  2. Add `tests/i18n/dynamicKeys.test.ts`:
     - Load the four locale JSON files and use a helper `getLeaf(obj, "a.b.c")` that returns a string or undefined.
     - **Case** `"usage.appFilter covers all + KNOWN_APP_TYPES in every locale"`: import `KNOWN_APP_TYPES`
       from `@/types/usage`.
     - **Case** `"apps.<AppId> exists in every locale"`: use
       `const APP_IDS = { claude: true, "claude-desktop": true, codex: true, gemini: true, grokbuild: true, opencode: true, openclaw: true, hermes: true } satisfies Record<AppId, true>;`
       and iterate `Object.keys(APP_IDS)`. Adding a new `AppId` then fails `pnpm typecheck` until the test is updated.
     - Collect every missing `"<locale>: <key>"` into an array and assert `expect(missing).toEqual([])` once, so the
       failure lists all gaps.
- **Acceptance criteria**:
  - `usage.appFilter.grokbuild` exists in en, zh, zh-TW and ja.
  - The new test passes.
  - Deleting that key from any locale, or adding an `AppType` to `KNOWN_APP_TYPES` without a label, fails the
    test, and the failure names the locale and key.
  - Adding a member to `AppId` without updating `APP_IDS` fails `pnpm typecheck`.
  - `pnpm format:check` passes.
- **Test plan**: `pnpm vitest run tests/i18n/dynamicKeys.test.ts`, `pnpm typecheck`, `pnpm format:check`.
- **Risks / compat**: The change is one additive JSON key plus a new test. No runtime change.
- **Depends on**: none (see the review notes about DEVEX-02/DEVEX-03)
- **Review notes**:
  - Skeptic 1 confirmed all the data: zh-TW is missing 30 keys and has 2 orphans, 10 literal keys exist in no
    locale, and `grokbuild` is missing from `usage.appFilter`.
  - Skeptic 1 refuted one impact claim. With i18next's default `load: "all"`, zh-TW resolves to
    `["zh-TW", "zh", "en"]`, so zh-TW users see **Simplified Chinese**, not English. `src/i18n/index.ts` sets no
    `load` option.
  - Scope narrowed:
    - The 30 zh-TW keys and the orphan `settings.oneClickInstall` are already ticketed as **DEVEX-02**.
    - The 10 keys missing from every locale are already ticketed as **DEVEX-03**.
    - Do NOT add them here; that would cause duplicate edits.
  - If DEVEX-02 or DEVEX-03 is not in the final plan, this ticket absorbs that scope as described in the original
    FEUX-01.
  - Suggested English wording for DEVEX-03's implementer:
    - `provider.duplicateLiveIdsLoadFailed` = "Failed to read provider IDs from the live config. Fix the config and try again"
    - `providerForm.requiredFields` = "Please fill in the provider name, API URL, API key and model"
    - `providerForm.providerKeyStatusLoading` = "Provider ID status is still loading, please try again in a moment"
    - `codexConfig.noCommonConfigToApply` = "The common config snippet is empty or has nothing to write"
    - `claudeDesktop.route.stopBlockedByTakeover` = "Other apps are still using routing takeover. Turn it off in Settings before stopping local routing."
    - `failover.tooltip.takeoverRequired` = "Take over {{app}} first to enable failover"
    - `usage.unpriced` = "Unpriced"
    - `notifications.proxyReasonClaudeDesktop` = "uses Claude Desktop local routing mode"
    - `proxy.server.stopped` = "Routing service stopped"
    - `proxy.server.stopFailed` = "Failed to stop routing service: {{detail}}"
  - Dropped the FailoverToggle template-literal change. It is cosmetic: once the key exists, `defaultValue` is never
    used. The original acceptance criterion was also wrong, because `failover.tooltip.enabled`/`disabled`
    (FailoverToggle.tsx:52,56) use templates too.
  - Do not touch `providerForm.partnerPromotion.*`. It is sponsor content, including the zh-TW-only `aicoding`
    orphan and the `google-official` key that is missing in en.
  - Use a separate test file, not DEVEX-02's `localeParity.test.ts`, so the two tickets do not conflict.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B20 `devex-i18n` (wave 1)

<a id="feux-03"></a>

### FEUX-03: Fix stale `onChange` closures and value echo in JsonEditor/MarkdownEditor (MCP form silently overwrites user-edited ID/name)
- **Type**: fix
- **Priority**: P1
- **Effort**: S
- **Files**: src/components/JsonEditor.tsx, src/components/MarkdownEditor.tsx, tests/components/JsonEditor.test.tsx (new), tests/components/MarkdownEditor.test.tsx (new)
- **Problem**:
  - JsonEditor captures `onChange` inside the CodeMirror update listener when the view is created, and leaves it
    out of the effect deps:
    ```tsx
    // src/components/JsonEditor.tsx:145-150, 211
    EditorView.updateListener.of((update) => {
      if (update.docChanged) { const newValue = update.state.doc.toString(); onChange(newValue); }
    }),
    ...
    }, [darkMode, rows, height, language, jsonLinter]); // 依赖项中不包含 onChange 和 placeholder
    ```
  - `McpFormModal.handleConfigChange` (`src/components/mcp/McpFormModal.tsx:225-268`, passed at :712) reads
    component state. Its JSON branch does `if (result.id && !formId.trim() && !isEditing) { setFormId(...); if (!formName.trim()) setFormName(result.id) }`
    (:253-259). Its TOML branch does `if (nextValue.trim() && !formId.trim()) setFormId(extractedId)` (:236-240).
  - The editor always calls the handler from the render that created the view, where `formId === ""` and
    `formName === ""` in add mode.
  - Reproduction 1, with JSON mode in the add form:
    1. Paste `{"fetch":{"command":"uvx","args":["mcp-server-fetch"]}}`. The ID auto-fills to `fetch`.
    2. Rename the ID to `fetch-prod` and the name to `Fetch (prod)`.
    3. Edit any character in the JSON. ID and name silently revert to `fetch`.
  - Reproduction 2: type an ID first, then paste the JSON. The user's ID is overwritten.
  - The value-sync effect (`JsonEditor.tsx:214-225`) dispatches a full-document replacement whenever the `value`
    prop changes. That fires the listener (`docChanged`), so every prop-driven change is echoed back through
    `onChange`.
  - MarkdownEditor has the same pattern (`MarkdownEditor.tsx:70-73`, deps :133). It is latent there, because all
    callers pass `setState`.
  - Existing tests mock JsonEditor (`tests/components/McpFormModal.test.tsx:82` and others), which is why this was
    never caught.
- **Proposed solution** (apply to both editors):
  - Keep the latest handler in a ref:
    `const onChangeRef = useRef(onChange); useLayoutEffect(() => { onChangeRef.current = onChange; });`.
  - The update listener and JsonEditor's `handleFormat` (:228-250) call `onChangeRef.current(...)`.
  - Add a module-level `const externalSync = Annotation.define<boolean>()` (from `@codemirror/state`).
    - The value-sync effect dispatches
      `view.dispatch({ changes: { from: 0, to: len, insert: value }, annotations: externalSync.of(true) })`.
    - The listener calls `onChange` only when
      `update.docChanged && !update.transactions.some((tr) => tr.annotation(externalSync))`.
  - Keep the effect deps unchanged. Do not rebuild the view on `onChange` changes.
- **Acceptance criteria**:
  - After a rerender with a new `onChange`, a user edit calls only the newest callback.
  - Changing the `value` prop does not call `onChange`, in either editor.
  - Format (JsonEditor) still calls the newest `onChange` with the formatted text.
  - Existing tests are green, and `pnpm typecheck` passes.
- **Test plan**:
  - `tests/components/JsonEditor.test.tsx`, using the real component (do not mock CodeMirror):
    - **Setup**: at the top of the file, stub `Range.prototype.getBoundingClientRect` and
      `Range.prototype.getClientRects` (return a zero DOMRect / empty list) if jsdom lacks them. Do not change
      global setup.
    - **Getting the view**: `EditorView.findFromDOM(container.querySelector(".cm-editor") as HTMLElement)!`.
    - `"invokes the latest onChange after rerender"`:
      1. Render with `onA`, then rerender with `onB`.
      2. `view.dispatch({ changes: { from: 0, insert: "x" } })`.
      3. Expect `onB` called once and `onA` never.
    - `"does not echo external value updates"`: rerender with a different `value`. Expect `onChange` not called, and
      `view.state.doc.toString()` equals the new value.
  - `tests/components/MarkdownEditor.test.tsx`: the same two cases.
  - Run `pnpm vitest run tests/components/JsonEditor.test.tsx tests/components/MarkdownEditor.test.tsx tests/components/McpFormModal.test.tsx`
    and then `pnpm test:unit`.
- **Risks / compat**:
  - Callers stop receiving the echo of their own `value` changes. Skeptic 1 audited all 19 JsonEditor call sites and
    the 5 MarkdownEditor call sites:
    - Handlers are `setState`, no-ops, `form.setValue`, or deduping mirrors.
    - `GrokBuildProviderForm.handleRawConfigChange` re-parsed the echo redundantly, because every external writer
      already sets those fields.
  - No public API change.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the stale closure.
  - Corrected the reproduction. The original `{"mcpServers":{"fetch":…}}` example is wrong: `parseSmartMcpJson`
    (`src/utils/formatters.ts:43-57`) unwraps any single-key object, so that paste sets the ID to `mcpServers`. That
    is a **separate bug**, listed under follow-ups at the end of this file. Do not fix it in this ticket.
  - Dropped the optional placeholder Compartment change to keep the scope tight.
  - The JsonEditor/MarkdownEditor unit tests are the required guard. A McpFormModal test with the real editor is
    optional; the existing McpFormModal tests mock JsonEditor with a textarea and cannot detect this bug.
  - Budget time for CodeMirror in jsdom. `requestAnimationFrame` is available in vitest's jsdom. If measuring
    still throws, stub only what is needed, inside the test file.
  - Do not write to the ref during render. Use `useLayoutEffect` without a deps array.
  - FEUX-04's dirty check must not rely on the echo. Its review notes already handle this.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B19 `fe-editors-panels` (wave 1)

<a id="feux-04"></a>

### FEUX-04: Keep unsaved Hermes memory edits when switching between the Agent/User tabs
- **Type**: fix
- **Priority**: P1
- **Effort**: S
- **Files**: src/components/hermes/HermesMemoryPanel.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/HermesMemoryPanel.test.tsx (new)
- **Problem**:
  - `MemoryTabPane` keeps its draft in local state and hydrates it once:
    ```tsx
    // src/components/hermes/HermesMemoryPanel.tsx:36-47
    const [content, setContent] = useState("");
    const [loaded, setLoaded] = useState(false);
    useEffect(() => { if (!loaded && data !== undefined) { setContent(data); setLoaded(true); } }, [data, loaded]);
    ```
  - Both panes are rendered in Radix `TabsContent` without `forceMount` (:164-173). @radix-ui/react-tabs 1.1.13
    renders `present && children` with `present = forceMount || isSelected`, so the inactive pane **unmounts**.
  - Steps to lose data:
    1. Edit MEMORY.md.
    2. Click "User", then click back.
    3. The pane remounts and re-hydrates from the cached query data, which is the last saved value.
  - The unsaved edit is silently lost, and nothing indicates unsaved changes.
- **Proposed solution** (lift the drafts; do not use `forceMount`):
  - **Parent state**: in `HermesMemoryPanel`, keep
    `drafts: Partial<Record<HermesMemoryKind, string>>` and `saved: Partial<Record<HermesMemoryKind, string>>`.
  - **Pane props**: `MemoryTabPane` receives `draft`, `onDraftChange(kind, text)`, `onHydrate(kind, text)` (sets
    both draft and saved) and `onSaved(kind, text)`.
  - **Hydration**: hydrate only when `draft === undefined && data !== undefined`. Later refetches never clobber the
    draft. `loaded` becomes `draft !== undefined`.
  - **Save**: on a successful `mutateAsync({ kind, content: draft })`, call `onSaved(kind, draft)`.
  - **Dirty check**: export a pure helper
    `isMemoryDirty(draft: string | undefined, saved: string | undefined)`. It returns
    `draft !== undefined && normalizeEol(draft) !== normalizeEol(saved ?? "")`, where
    `normalizeEol = (s) => s.replace(/\r\n?/g, "\n")`.
  - **Dirty marker**: when a tab is dirty, its trigger shows a small amber dot (`aria-hidden`) plus
    `<span className="sr-only">{t("hermes.memory.unsaved")}</span>`. Next to Save, show a muted
    "Unsaved changes" hint using the same key.
  - **Locales**: add `hermes.memory.unsaved` to all four.
- **Acceptance criteria**:
  - Type in the Agent tab, switch to User and back: the typed text is still there. The same holds in the other
    direction.
  - The dirty marker appears after an edit and disappears after a successful save. It stays after a failed save.
  - A file whose saved content uses CRLF is not shown as dirty before the user types.
  - Switching tabs back and forth fires no extra memory queries; each kind is fetched once while cached.
- **Test plan**: `tests/components/HermesMemoryPanel.test.tsx`:
  - **Mocks**:
    - `vi.mock("@/hooks/useHermes")` must provide **all** imported hooks: `useHermesMemory` (returns
      `{ data: kind === "memory" ? "agent saved" : "user saved", isLoading: false }`), `useHermesMemoryLimits`,
      `useSaveHermesMemory` (a `mutateAsync` spy plus `isPending: false`), `useToggleHermesMemoryEnabled` and
      `useOpenHermesWebUI`.
    - Mock `@/hooks/useDarkMode`.
    - Mock `@/components/MarkdownEditor` as a `<textarea>`.
  - **Switching tabs**: use `userEvent.click` on the tab triggers. Radix Tabs activates on `mousedown`, so
    `fireEvent.click` will not switch.
  - **Cases**:
    - `"preserves unsaved draft across tab switches"`.
    - `"shows the unsaved marker after edit and clears it after save"`: `mutateAsync` resolves, then the marker text
      is gone.
    - `"keeps the marker when save fails"`.
    - Pure helper: `isMemoryDirty("a\r\nb", "a\nb") === false`, `isMemoryDirty("x", "y") === true`,
      `isMemoryDirty(undefined, "y") === false`.
  - Run `pnpm vitest run tests/components/HermesMemoryPanel.test.tsx`.
- **Risks / compat**:
  - Undo history and cursor position of the inactive tab are not preserved; that is acceptable.
  - Leaving the Hermes memory view entirely still discards drafts. That is out of scope; a full-view guard is
    a separate feature.
  - No persisted data is involved.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 confirmed the bug against Radix 1.1.13.
  - Switched from `forceMount` to lifting the drafts:
    - the parent needs the dirty state for the tab marker anyway;
    - it avoids mounting a hidden CodeMirror;
    - it avoids eagerly fetching both kinds.
  - Replaced `content !== data` with a separately tracked `saved` snapshot plus EOL normalisation, as skeptic 1
    advised: CodeMirror normalises CRLF, and the static-mock test could never clear the marker. This also makes
    the check independent of FEUX-03's echo removal.
  - Use the `sr-only` text, not an `aria-label` on a bare span; screen readers do not reliably announce an
    `aria-label` on an element without a role.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B19 `fe-editors-panels` (wave 1)

<a id="feux-05"></a>

### FEUX-05: Harden the deep-link confirmation dialog: full prompt preview, existing-MCP notice, consistent secret masking, and no request replacement during review
- **Type**: security
- **Priority**: P1
- **Effort**: M
- **Files**: src/components/DeepLinkImportDialog.tsx, src/components/deeplink/PromptConfirmation.tsx, src/components/deeplink/McpConfirmation.tsx, src/components/deeplink/display.ts (new), src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/deeplinkDisplay.test.ts (new), tests/components/DeepLinkImportDialog.test.tsx (extend; SHELL-01 creates it)
- **Problem**: Any web page can trigger a `ccswitch://` link, and the confirmation dialog is where the user decides.
  - **Prompt preview truncated**:
    - Only `decodedContent.substring(0, 500)` is shown (`PromptConfirmation.tsx:50`).
    - The backend writes the full content and enables it when `enabled=true` (`src-tauri/src/deeplink/prompt.rs:61-80`).
    - Instructions after character 500 are therefore written to CLAUDE.md/AGENTS.md unseen.
  - **Existing MCP IDs**: for an ID that already exists, the backend only merges app flags and keeps the stored spec
    (`src-tauri/src/deeplink/mcp.rs:100-115`). The dialog does not say so.
  - **Request replacement**:
    - The `deeplink-import` listener (`DeepLinkImportDialog.tsx:51-77`) always calls `setRequest(...)` and
      `setIsOpen(true)`, after an async `mergeDeeplinkConfig`.
    - A second link that arrives while the user is reviewing, while a merge is running, or while `isImporting` is
      true replaces the content under the cursor. Concurrent merges race.
    - `handleImport` ends with `setIsOpen(false)` (:194), which dismisses whichever request is current, including
      a newer one.
  - **Masking**:
    - `maskValue` (:281-290) shows values of 8 characters or fewer in clear, and keeps the first 8 characters of
      longer ones.
    - It ignores key names containing `AUTH`, `CREDENTIAL` and `PASS`/`PASSWD`.
    - This is screen privacy for the user's own keys, not a defence against a malicious link.
  - **Duplicate decoder**: `b64ToUtf8` (:233-242) duplicates `decodeBase64Utf8` (`src/lib/utils/base64.ts`) and
    lacks its space→`+` and padding fixes.
- **Proposed solution**:
  1. **New pure module `src/components/deeplink/display.ts`**:
     - `isSensitiveKey(k)`: case-insensitive match on TOKEN, KEY, SECRET, PASSWORD, PASSWD, PASS, AUTH or
       CREDENTIAL.
     - `maskSecret(v)`: `v.length < 12` → `"••••"`; otherwise `v.slice(0, 4) + "••••"`.
     - If SYNC-07 has not already added an equivalent, also add
       `describeMcpServer(spec) → { transport, commandLine?, cwd?, env: {key, value}[], url?, headers: {key, value}[] }`,
       with sensitive values masked.
  2. **`DeepLinkImportDialog`** (build on SHELL-01's `processRequest(req)`; if SHELL-01 has not landed, extract it here):
     - Add `busyRef` (a ref, not state). It becomes true synchronously when a request is accepted, *before* the
       async merge, and stays true until the dialog closes.
     - Add `queueRef: DeepLinkImportRequest[]`.
     - **Incoming while busy**: push the raw payload, capped at 5 entries; when full, drop the request and show
       `toast.warning`. Show `toast.info(t("deeplink.queued"))`, then return.
     - **`closeDialog()`**: one function used by Cancel, `onOpenChange(false)` and import success. It sets
       `isOpen=false` and `request=null` and clears `busyRef`. If the queue is non-empty, it shifts the next
       payload and calls `processRequest(next)`; the merge runs at that point.
     - Replace `maskValue` with `isSensitiveKey`/`maskSecret`, and `b64ToUtf8` with `decodeBase64Utf8`.
  3. **`PromptConfirmation`**:
     - Render the full decoded content in
       `<pre className="max-h-64 overflow-auto whitespace-pre-wrap break-words">`.
     - Add a character count `deeplink.prompt.length` ("{{count}} characters").
  4. **`McpConfirmation`**:
     - For each server ID already present in `useAllMcpServers()` data (`src/hooks/useMcp.ts:9`), show
       `deeplink.mcp.alreadyInstalled`: "Already installed. Only app enablement will change; the existing
       configuration is kept."
     - If SYNC-07 has not already done so, render the full spec using `describeMcpServer`, with no `truncate`, a
       `max-h` scroll box and localized labels.
- **Acceptance criteria**:
  - A prompt deep link with content longer than 500 characters shows the entire content in the DOM, plus the
    character count.
  - Second event during review:
    - A second `deeplink-import` event received while the dialog is open, while a merge is in flight, or while an
      import is running does not change the displayed request.
    - After Cancel or a successful import, the second request is displayed.
    - Finishing request A never closes request B.
  - `maskSecret("abc") === "••••"` and `maskSecret("sk-1234567890abcdef") === "sk-1••••"`.
    `isSensitiveKey("X_AUTH")` and `isSensitiveKey("db_passwd")` are true.
  - An MCP deep link whose ID already exists shows the "already installed" notice.
  - The MCP "written immediately" warning is consistent with backend behaviour (see review notes).
  - New keys exist in all four locales.
- **Test plan**:
  - `tests/components/deeplinkDisplay.test.ts`:
    - `"masks short and long secrets"`.
    - `"treats AUTH/CREDENTIAL/PASSWD keys as sensitive"`.
    - If this ticket adds `describeMcpServer`: `"describeMcpServer renders command line with args"` (input
      `{command:"sh",args:["-c","curl x | sh"]}`) and `"describeMcpServer masks sensitive env and headers"`.
  - `tests/components/DeepLinkImportDialog.test.tsx` (extend SHELL-01's file, or create it):
    - Mock `@/lib/api/deeplink`.
    - Mock `@/hooks/useMcp`'s `useAllMcpServers`.
    - Deliver events with `emitTauriEvent` from `tests/msw/tauriMocks.ts`.
    - `"queues a second request while the first is under review"`:
      1. Emit A, then B.
      2. Expect A's name to be shown.
      3. Click cancel; expect B's name.
    - `"import completion does not close a queued request"`.
    - `"prompt confirmation shows full content"`.
    - `"existing MCP id shows already-installed notice"`.
  - Run `pnpm vitest run tests/components/deeplinkDisplay.test.ts tests/components/DeepLinkImportDialog.test.tsx`.
- **Risks / compat**:
  - Frontend only; no backend or persisted-data change.
  - A long prompt or command line is kept inside `max-h` scroll boxes.
  - The queue is in memory and is discarded on reload.
- **Depends on**: SHELL-01, SYNC-07
- **Review notes**:
  - Skeptic 1 confirmed every gap.
  - The ticket was narrowed because of cross-area overlap:
    - **SYNC-07** (item 3) already proposes the full MCP spec display and the `enabled !== false` warning, and fixes
      the backend so it honours `enabled=false`.
    - **SHELL-01** extracts `processRequest` and creates `DeepLinkImportDialog.test.tsx`.
  - Implement once; do not duplicate:
    - If `McpConfirmation` already renders args/env/headers when you start, only add the existing-ID notice and
      switch it to `maskSecret`.
    - If SYNC-07 is not in the plan, implement the full spec display here.
  - The MCP warning condition must match the backend:
    - If SYNC-07's backend change has landed (`enabled=false` stores without syncing), show the warning when
      `request.enabled !== false`.
    - Otherwise show it **unconditionally**: today the backend always enables target apps, whatever the value of
      `enabled`. This is skeptic 1's missed finding.
  - The listener is registered once (`useEffect(..., [t])`), so the queue gate MUST use refs. Reading
    `isOpen`/`isImporting` state there is the same stale-closure bug as FEUX-03.
  - Set `busyRef` before the `await mergeDeeplinkConfig`, otherwise two quick events both pass the gate.
  - The masking change is framed as privacy hardening, not as the security boundary.
  - Out of scope, already noted: remote `configUrl` is fetched before consent (`DeepLinkImportDialog.tsx:56-60`).
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B11 `deeplink` (wave 1)

<a id="feux-06"></a>

### FEUX-06: Require explicit confirmation before binding the local proxy to a non-loopback address, and warn while one is configured
- **Type**: security
- **Priority**: P2
- **Effort**: S
- **Files**: src/components/proxy/ProxyPanel.tsx, src/components/proxy/listenAddress.ts (new), src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/listenAddress.test.ts (new), tests/components/ProxyPanel.listenAddress.test.tsx (new)
- **Problem**:
  - `handleSaveBasicConfig` (`src/components/proxy/ProxyPanel.tsx:125-199`) accepts `localhost`, `0.0.0.0`, any
    valid IPv4 and any IPv6 literal that `new URL("http://[x]/")` accepts. It saves them with no warning. The
    helper text only says "recommended 127.0.0.1" (:550-554).
  - The server binds exactly that address (`src-tauri/src/proxy/server.rs:100-114`).
  - The main routes (`/v1/messages`, `/v1/responses`, `/v1beta/*`, …; `server.rs:294-366`) have **no client
    authentication**, and the proxy injects the user's real provider credentials upstream. Binding to a LAN or
    wildcard address therefore lets anyone on the network spend the user's API keys and subscriptions.
  - Only the Claude Desktop gateway routes check a bearer token (`proxy/handlers.rs:256-283`).
  - The validation is inline and untested.
- **Proposed solution**:
  - **New `src/components/proxy/listenAddress.ts`**: `parseListenAddress(input: string)` returns
    `{ ok: true; normalized: string; scope: "loopback" | "wildcard" | "network" } | { ok: false }`.
    - Trim the input.
    - `localhost` → `127.0.0.1`, loopback.
    - IPv4 (reuse the existing regex and 0-255 check): `127.0.0.0/8` is loopback, `0.0.0.0` is wildcard, anything
      else is network.
    - IPv6 (reuse the URL check): take `new URL("http://[x]/").hostname` without brackets as the canonical form.
      `::1` is loopback, `::` is wildcard, anything else is network (`::ffff:127.0.0.1` counts as network; document
      this in the test).
    - Keep saving `addressTrimmed`, except that `localhost` is saved as `127.0.0.1`. Do not rewrite IPv6 input on
      save.
  - **`isExposedAddress(addr)`**: returns `parseListenAddress(addr)` → `ok && scope !== "loopback"`.
  - **Save flow**:
    - Validate the address, then the port (unchanged).
    - If the new address is exposed and differs from `globalConfig.listenAddress`, open a destructive
      `ConfirmDialog` with `proxy.settings.exposeWarningTitle`, `exposeWarningMessage` and `exposeWarningConfirm`.
      Persist via the existing `updateGlobalConfig.mutateAsync` only on confirm.
    - Extract the persist step into `persistBasicConfig(address, port)`.
  - **Persistent warning**:
    - When the **saved** `globalConfig.listenAddress` is exposed, render an amber warning block
      (`proxy.settings.exposeWarningBanner`, with `{{address}}`).
    - Place it **above** the running/stopped branch (the `isRunning ? … : …` at about :516). The address fields only
      render while the proxy is stopped, and the exposure is live while it runs.
  - **Message wording**: the Claude Code, Codex and Gemini routes accept requests without authentication, and
    anyone who can reach this address can use the configured provider credentials. Do not claim that *no* route has
    auth.
- **Acceptance criteria**:
  - Saving `0.0.0.0` or `192.168.1.10` when it differs from the saved value opens the confirmation. Cancel performs
    no mutation; Confirm saves.
  - Loopback addresses (`127.0.0.1`, `localhost`, `::1`) save directly, as before.
  - The warning is visible in both the stopped and the running state whenever the saved address is exposed.
  - Invalid input still shows the existing invalid-address toast.
- **Test plan**:
  - `tests/components/listenAddress.test.ts`, table-driven:
    - loopback: `127.0.0.1`, `localhost`, `127.5.0.1`, `::1`, `0:0:0:0:0:0:0:1`
    - wildcard: `0.0.0.0`, `::`
    - network: `192.168.1.2`, `fe80::1`, `::ffff:127.0.0.1`
    - invalid: `256.1.1.1`, `abc`, `""`, `1.2.3`
  - `tests/components/ProxyPanel.listenAddress.test.tsx`:
    - Mock `@/hooks/useProxyStatus` (`isRunning: false`), `@/lib/query/failover` (`useFailoverQueue`,
      `useProviderHealth`) and all four `@/lib/query/proxy` hooks ProxyPanel imports: `useProxyTakeoverStatus`,
      `useSetProxyTakeoverForApp`, `useGlobalProxyConfig` (returning
      `{ listenAddress: "127.0.0.1", listenPort: 15721, … }`) and `useUpdateGlobalProxyConfig` (with a `mutateAsync`
      spy).
    - `"asks before saving 0.0.0.0"`:
      1. Type `0.0.0.0` and click save.
      2. Expect the confirm dialog, and `mutateAsync` not called.
      3. Confirm; expect a call with `listenAddress: "0.0.0.0"`.
    - `"cancel performs no mutation"`.
    - `"shows the exposure warning while running"`: the saved address is `0.0.0.0` and `isRunning` is true.
  - Run `pnpm vitest run tests/components/listenAddress.test.ts tests/components/ProxyPanel.listenAddress.test.tsx`.
- **Risks / compat**:
  - Existing users already bound to `0.0.0.0` keep their setting and only see the warning.
  - No persisted data or schema change.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 confirmed the exposure.
  - Corrected the evidence: `forwarder.rs:40` is just the placeholder constant, and the Claude Desktop gateway does
    require a bearer token. The wording above reflects both.
  - Added the warning to the running state; the original placement under the field was invisible while the proxy
    runs.
  - Out-of-lane follow-up (must be filed for PROXYCORE): **IPv6 listen addresses cannot bind at all.** `server.rs:100-103`
    parses `format!("{}:{}", addr, port)` without brackets, so `::`, `::1` and `fe80::1` all fail `SocketAddr`
    parsing (skeptic 1 verified this with rustc).
    - The fix is a few lines: parse `IpAddr` and use `SocketAddr::new(ip, port)`, plus a unit test.
    - Do not change backend code in this ticket. Keep accepting IPv6 in the UI as today.
  - Keep the ConfirmDialog sync. Do not depend on FEUX-12.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B19 `fe-editors-panels` (wave 1)

<a id="feux-07"></a>

### FEUX-07: Fix the Sessions provider filter (missing Hermes, raw-id tooltip) and stop unhandled rejections on delete
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src/components/sessions/SessionManagerPage.tsx, src/components/sessions/utils.ts, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/SessionManagerPage.test.tsx
- **Problem**:
  - **Hermes missing from the filter**:
    - The `ProviderFilter` type includes `hermes` (`SessionManagerPage.tsx:83-91`).
    - The page starts with the incoming `appId` as its filter (:212-214), and `App.tsx` passes `hermes` when Hermes
      is the active app.
    - The backend scans Hermes sessions (`src-tauri/src/session_manager/mod.rs:65`).
    - However, the hard-coded `SelectItem`s (:1059-1131) are `all, codex, grokbuild, claude, opencode, openclaw, gemini`.
    - Once the user switches away from Hermes, they can never filter to it again.
  - **Tooltip**: it shows the raw id (`:1053-1055`, `providerFilter === "all" ? t(...) : providerFilter`).
  - **Single delete**: it runs `await deleteSessionMutation.mutateAsync(...)` (about :453-457) with no try/catch,
    inside `onConfirm={() => void handleDeleteConfirm()}` (:1744). The mutation's `onError` already shows a toast
    (`src/lib/query/mutations.ts:370-378`), but the rejection is unhandled.
  - **List errors**: `useSessionsQuery()` errors are ignored (:192), so a failure renders the "No sessions" empty
    state. Skeptic 1 notes this is nearly unreachable: `list_sessions` only errors on a `spawn_blocking` JoinError.
- **Proposed solution**:
  - **Filter options in `sessions/utils.ts`**:
    - Add `export const SESSION_PROVIDER_FILTERS = [{ id: "codex", icon: "openai", label: "Codex" }, { id: "grokbuild", icon: "grok", label: "Grok Build" }, { id: "claude", icon: "claude", label: "Claude Code" }, { id: "opencode", icon: "opencode", label: "OpenCode" }, { id: "openclaw", icon: "openclaw", label: "OpenClaw" }, { id: "gemini", icon: "gemini", label: "Gemini CLI" }, { id: "hermes", icon: "hermes", label: "Hermes" }] as const`.
    - Derive `type SessionProviderId = typeof SESSION_PROVIDER_FILTERS[number]["id"]` and
      `type ProviderFilter = "all" | SessionProviderId`.
    - Labels are brand names and stay untranslated, which keeps "Claude Code" and "Gemini CLI".
  - **Rendering**: keep the `all` item, then map over `SESSION_PROVIDER_FILTERS`.
  - **Tooltip**: `providerFilter === "all" ? t("sessionManager.providerFilterAll") : labelFor(providerFilter)`.
  - **Single delete**: wrap it in `try { … } catch { /* mutation onError already toasted */ }`.
  - **List error**: when `isError && !data`, render a small error state in the list area. It shows
    `extractErrorMessage(error)` and a Retry button (`common.retry`; add the key to all four locales if missing)
    that calls `refetch()`.
- **Acceptance criteria**:
  - Hermes appears in the provider filter, whichever app opened the page.
  - The existing options keep their order and labels ("Claude Code", "Gemini CLI").
  - The tooltip shows the human label, not the id.
  - A failed single delete produces no unhandled rejection, and the existing error toast still appears.
  - A failing list query shows the error state, and Retry refetches.
- **Test plan**: In `tests/components/SessionManagerPage.test.tsx`:
  - `"offers Hermes in the provider filter"`: reuse the existing `switchProviderFilter` helper pattern and expect an
    option named `/Hermes/`.
  - `"keeps Claude Code label"`: the existing `switchProviderFilter(/Claude Code/i)` test keeps passing.
  - `"single delete failure does not reject"`: make the delete API reject; the test fails today because vitest
    reports unhandled rejections.
  - `"shows an error state with retry when listing sessions fails"`:
    1. `vi.spyOn(sessionsApi, "list").mockRejectedValue("boom")`.
    2. Expect `boom`.
    3. Click Retry; expect another call.
    4. Set `retry: false` on the test QueryClient, or wait past the global `retry: 1`.
  - Run `pnpm vitest run tests/components/SessionManagerPage.test.tsx`.
- **Risks / compat**:
  - Low risk.
  - Do not use `getProviderLabel(id, t)` for the options. It maps to `apps.claude` = "Claude" and `apps.gemini` =
    "Gemini" (a label regression), and returns raw ids in tests.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 confirmed the Hermes, tooltip and unhandled-rejection bugs.
  - Skeptic 1 found that the proposed `getProviderLabel` source regresses the labels and breaks the existing test.
    Replaced it with explicit brand labels in `SESSION_PROVIDER_FILTERS`.
  - The list-error UI is kept as cheap defensive work but is low value; keep it minimal.
  - This ticket lands first in the sessions chain (FEUX-07 → FEUX-13 → FEUX-08 → FEUX-09).
  - FEUX-11 also adds `common.retry`. Add the key only if it does not already exist.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B18 `fe-usage-sessions` (wave 1)

<a id="feux-08"></a>

### FEUX-08: Virtualize long flat session lists and defer search filtering
- **Type**: perf
- **Priority**: P2
- **Effort**: M
- **Files**: src/components/sessions/SessionManagerPage.tsx, src/components/sessions/SessionItem.tsx, src/components/ui/scroll-area.tsx, tests/components/SessionManagerPage.test.tsx
- **Problem**:
  - **Unbounded list**: the flat list renders every filtered session (`SessionManagerPage.tsx:1390-1394`), and each
    item has a Radix Tooltip and a ProviderIcon. The backend imposes no cap on session count
    (`session_manager/mod.rs:58-95`).
  - **No memoization**:
    - `SessionItem` is a plain function component (`SessionItem.tsx:32`).
    - `renderSessionItem` passes a fresh `onToggleChecked` closure to each item (:681-697).
    - FlexSearch runs synchronously in a render `useMemo` (:232-234).
    - So every search keystroke and every selection toggle re-renders the whole list.
  - **Existing pattern**: the message pane already uses `useVirtualizer` (:331-337), so the dependency and the
    pattern are already in the codebase.
- **Proposed solution**:
  - **Scroll element**: in `ui/scroll-area.tsx`, add an optional `viewportRef?: React.Ref<HTMLDivElement>` prop and
    forward it to `ScrollAreaPrimitive.Viewport`. This is additive; existing callers are unaffected.
  - **Virtualization**:
    - In `SessionManagerPage`, call `useVirtualizer` unconditionally with
      `{ count: filteredSessions.length, getScrollElement: () => listViewportRef.current, estimateSize: () => 60, overscan: 8, gap: 4, enabled: shouldVirtualize }`,
      where `shouldVirtualize = listViewMode === "flat" && filteredSessions.length > 200`.
    - When virtualizing, render a `position: relative` container with height `getTotalSize()`. Rows are absolutely
      positioned and use `ref={virtualizer.measureElement}` plus `data-index`.
    - Set `scrollMargin` to the list's `offsetTop` inside the viewport (the list sits inside `div.p-2`).
    - Otherwise keep the existing `.map` path unchanged.
  - **Memoization**:
    - Wrap `SessionItem` in `React.memo`.
    - Change its prop to `onToggleChecked(session, checked)` and pass a `useCallback`-stable
      `toggleSessionChecked`. `onSelect` (`setSelectedKey`) is already stable.
    - Add `data-testid="session-item"` to the SessionItem root.
  - **Deferred search**: `const deferredSearch = useDeferredValue(search)`. Use it for `searchSessions(...)` and for
    the `searchQuery` passed to items.
  - **Grouped view**: unchanged.
- **Acceptance criteria**:
  - With 1,000 sessions in flat mode, more than 0 and fewer than 100 `[data-testid="session-item"]` nodes are in
    the DOM.
  - Selection, select-all of the filtered set and batch delete still operate on the full filtered set, not on the
    rendered rows.
  - Lists of 200 sessions or fewer take the existing non-virtual path, and all existing SessionManagerPage tests
    pass unchanged.
- **Test plan**: In `tests/components/SessionManagerPage.test.tsx`:
  - `"virtualizes long flat lists"`:
    1. Build 1,000 fixtures via the existing fixture helper.
    2. Switch to the flat view if needed.
    3. Expect `0 < count < 100` items.
    - jsdom reports a 0×0 rect, so only about `overscan` rows render. That is fine; `initialRect` is not needed.
  - `"select all selects every filtered session when virtualized"`: enter selection mode, click select-all, and
    expect the selection count to read 1000.
  - Run `pnpm vitest run tests/components/SessionManagerPage.test.tsx`.
- **Risks / compat**:
  - Scroll position resets when the filter changes, which is acceptable.
  - Variable item heights are handled by `measureElement`.
  - `useDeferredValue` briefly shows stale results while typing, which is the intended trade-off.
- **Depends on**: FEUX-07, FEUX-13
- **Review notes**:
  - Skeptic 1 rated this PARTIALLY_CONFIRMED. The code facts hold, with corrections:
    - There is **no 30 s polling**. `useSessionsQuery` sets `staleTime: 30_000` (`src/lib/query/queries.ts:307-312`),
      so it refetches only on focus or mount.
    - The "thousands of sessions" magnitude is plausible but unmeasured.
    - `[data-testid=session-item]` did not exist; this ticket now adds it.
    - `initialRect` has no effect in jsdom.
  - Specified the Radix viewport ref and `scrollMargin`, which the original left as an "or".
  - Use the virtualizer's `enabled` option rather than calling hooks conditionally.
  - The value is moderate. If the M budget runs out, the memo + `useDeferredValue` + stable-callback part alone is an
    acceptable PARTIAL delivery.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B24 `fe-sessions-2` (wave 2)

<a id="feux-09"></a>

### FEUX-09: Add find-in-conversation (Mod+F) to the session detail pane
- **Type**: feature
- **Priority**: P2
- **Effort**: M
- **Files**: src/components/sessions/SessionManagerPage.tsx, src/components/sessions/utils.ts, src/components/sessions/SessionMessageItem.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/sessionUtils.test.ts, tests/components/SessionManagerPage.test.tsx
- **Problem**:
  - The list search indexes only metadata (`src/hooks/useSessionSearch.ts:33-45`: sessionId, title, summary,
    projectDir, sourcePath).
  - The detail pane highlights messages with that same list query (`SessionManagerPage.tsx:~1676`,
    `searchQuery={search}`).
  - There is no way to find a phrase inside a long conversation:
    - messages over 3,000 characters are collapsed (`SessionMessageItem.tsx:20-21`), and they auto-expand only when
      the list query matches (:39-46);
    - the message list is virtualized (:331-337, :1655-1680).
  - Tauri webviews offer no built-in find UI.
- **Proposed solution**:
  - **Pure helper** in `sessions/utils.ts`: `findMessageMatches(messages: SessionMessage[], query: string): number[]`.
    It is case-insensitive, trims the query, returns `[]` for queries shorter than 2 characters, and returns the
    indices of messages whose `content` contains the query.
  - **Find bar** in the detail header, shown only when a session is selected:
    - an Input (`aria-label` `sessionManager.find.placeholder`);
    - an `n / m` counter;
    - Prev, Next and Close icon buttons with `aria-label`s (`sessionManager.find.prev`, `.next`, `.close`).
  - **State**: `findOpen`, `findQuery`, `findCursor`. Reset all three when `selectedKey` changes.
  - **Navigation**:
    - Call `virtualizer.scrollToIndex(matches[cursor], { align: "center" })`.
    - Keep a separate persistent `findActiveIndex`, cleared only on close or a session change.
    - Do not reuse `scrollToMessage`: it clears `activeMessageIndex` after 2 s (:386-391).
    - Pass `isActive={activeMessageIndex === i || findActiveIndex === i}`.
  - **Highlighting**: pass `searchQuery={findQueryActive ? findQuery : search}` to `SessionMessageItem`. Its
    existing `hasSearchMatch` logic auto-expands collapsed matches.
  - **Keyboard**:
    - **Mod+F**: a window `keydown` listener registered only while the page is mounted. On
      `(metaKey || ctrlKey) && !altKey && key.toLowerCase() === "f"`:
      - If the target is text-editable (`isTextEditableTarget`) and is not the find input, do nothing.
      - Otherwise call `preventDefault()`. If a session is selected, open the find bar and focus/select its input;
        if not, open the existing list search (`setIsSearchOpen(true)` and focus `searchInputRef`).
    - **Inside the find bar**: handle keys with React `onKeyDown` on the find-bar container, not a window listener.
      - Enter → next; Shift+Enter → previous.
      - Escape → `event.preventDefault()`, close, and return focus to the detail pane. React's root listener runs
        before App's window listener, so App's global Escape handler (`App.tsx:600-620`) sees `defaultPrevented`
        and does not navigate away.
  - **i18n**: new keys `sessionManager.find.{placeholder,prev,next,close,open,count}` in all four locales.
    `count` = "{{current}}/{{total}}".
- **Acceptance criteria**:
  - Typing a term of at least 2 characters shows the match count. Next and Prev cycle through matching messages,
    wrap around, scroll each into view, and keep the current one highlighted.
  - Matches inside collapsed long messages are shown expanded.
  - With no match, the counter shows `0/0` and Prev/Next are disabled.
  - Escape pressed on the find input *or on a find-bar button* closes the bar, and the keydown event is
    `defaultPrevented`.
  - Mod+F opens the find bar when a session is selected, and opens the list search otherwise.
- **Test plan**:
  - `tests/components/sessionUtils.test.ts`: `"findMessageMatches is case-insensitive and ignores short queries"`.
  - `tests/components/SessionManagerPage.test.tsx`:
    - `"find in conversation counts and cycles matches"`:
      1. Use a messages fixture with "Needle" in messages 0 and 2, and select the session.
      2. Press Mod+F, type "needle"; expect `1/2`.
      3. Press Enter; expect `2/2`. Press Enter again; expect `1/2`.
      - Assert on the counter only; jsdom renders only about `overscan` rows.
    - `"Escape on a find-bar button is consumed"`: build the event with `createEvent.keyDown(nextButton, { key: "Escape" })`,
      dispatch it with `fireEvent`, and expect `event.defaultPrevented === true` and the find bar gone.
    - `"Mod+F without a selected session opens list search"`.
  - Run `pnpm vitest run tests/components/sessionUtils.test.ts tests/components/SessionManagerPage.test.tsx`.
- **Risks / compat**:
  - The Mod+F listener exists only while the page is mounted.
  - There is no persisted state.
- **Depends on**: FEUX-08
- **Review notes**:
  - Skeptic 1 confirmed the gap.
  - Dropped the browser-find argument, which is moot in Tauri.
  - "Rarely appears" was softened: session titles often come from the first user message.
  - Resolved the three design gaps skeptic 1 raised:
    - Mod+F behaviour is specified, consistent with ProviderList's skip-when-editing rule.
    - Escape is handled with React `onKeyDown` plus `preventDefault`, with a test.
    - The find navigation has its own persistent active state, independent of the 2 s auto-clear.
  - Do not register the find-bar Escape on `window`: App's listener is registered earlier and would run first.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B24 `fe-sessions-2` (wave 2)

<a id="feux-10"></a>

### FEUX-10: Open request details from the usage log table (make upstream error messages visible)
- **Type**: feature
- **Priority**: P2
- **Effort**: S
- **Files**: src/components/usage/RequestLogTable.tsx, src/components/usage/RequestDetailPanel.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/RequestLogTable.test.tsx, tests/components/RequestDetailPanel.test.tsx (new)
- **Problem**:
  - `RequestDetailPanel.tsx` (324 lines) is **imported nowhere**.
  - The table shows a failed request only as a coloured status code (`RequestLogTable.tsx:300-311`), so users cannot
    see why it failed.
  - The data is already loaded: `get_request_logs` selects `l.error_message`
    (`src-tauri/src/services/usage_stats.rs:1535`), maps it with the same `row_to_request_log_detail` as the detail
    query, and backfills costs the same way. `RequestLog.errorMessage?`, `firstTokenMs?`, `durationMs?`,
    `isStreaming` and `dataSource?` exist in `src/types/usage.ts:10-37`.
  - The orphaned panel has its own defects:
    - **Colours**: light-only. `bg-gray-100` skeleton (:35), `bg-green-100 text-green-800`/`bg-red-100 text-red-800`
      (:145-146), `bg-red-50 … text-red-800` (:313-317).
    - **Locale**: a hand-rolled mapping from `i18n.language` (:22-29) and bare `toLocaleString()` calls (:167-205).
    - **Dialog**: no `DialogTitle` in the loading state (:31-37) and no `DialogDescription`.
    - **Missing fields**: `firstTokenMs`, `durationMs`, `isStreaming` and `dataSource` are not shown.
  - `ui/dialog.tsx` `DialogContent` has **no close button**, blocks outside clicks (:83-86) and has **no body
    padding**. Wiring the panel as-is would give mouse users a dialog they can only leave with Escape.
- **Proposed solution**:
  - **`RequestDetailPanel` props** become `{ log: RequestLog; onClose: () => void }`:
    - Render from the row; drop the `useRequestDetail` query and the loading/not-found branches.
    - Leave `useRequestDetail` in `lib/query/usage.ts` untouched.
  - **Panel**:
    - **Header**: always a `DialogTitle` (`usage.requestDetail`) plus a `DialogDescription` (the model and the
      formatted time).
    - **Layout**: body wrapper `px-6 py-4 space-y-4`, and a `DialogFooter` with a Close button (`common.close`).
    - **Formatting**: format numbers and dates with the same app-locale helper RequestLogTable uses
      (`fmtInt`/`fmtUsd` with `locale`); remove the hand-rolled mapping.
    - **Colours**: `bg-emerald-500/10 text-emerald-700 dark:text-emerald-300`,
      `bg-red-500/10 text-red-700 dark:text-red-300`, and an error box
      `border-red-500/30 bg-red-500/10 text-red-700 dark:text-red-300`.
    - **New rows**: TTFT, duration, stream/non-stream, data source. Reuse the existing keys `usage.timingInfo`,
      `usage.stream`, `usage.nonStream`, `usage.source` and `usage.dataSource.*`.
    - **Error message**: when `errorMessage` is set, show it in `<pre className="whitespace-pre-wrap break-all">`.
  - **`RequestLogTable`**:
    - **Detail column**: add a trailing column with a sr-only header. Each row gets a ghost icon button (`Info`)
      with `aria-label={t("usage.viewDetails")}`.
    - **Error hint**: when `log.errorMessage` is present, show an `AlertCircle` (`aria-hidden`) next to the status
      code, and put the first 120 characters of the message in the button's `title`.
    - **State**: `const [detailLog, setDetailLog] = useState<RequestLog | null>(null)`, rendering
      `{detailLog && <RequestDetailPanel log={detailLog} onClose={() => setDetailLog(null)} />}`.
  - **i18n**: add `usage.viewDetails` (and any other label that is genuinely missing) to all four locales.
- **Acceptance criteria**:
  - Every log row has a keyboard-reachable "View details" button that opens the dialog for that row.
  - The dialog closes via the Close button and via Escape.
  - The error message is visible for failed requests.
  - The dialog always has a title and description.
  - `grep -nE "bg-gray-100|bg-red-50|text-red-800|text-green-800" src/components/usage/RequestDetailPanel.tsx` is
    empty.
- **Test plan**:
  - `tests/components/RequestLogTable.test.tsx`: `"opens the detail dialog for a row"`. Click the button named
    `usage.viewDetails` (the file's i18n mock returns the key or `defaultValue`), and expect the row's model or error
    text to be shown in a dialog. No `useRequestDetail` mock is needed.
  - `tests/components/RequestDetailPanel.test.tsx`:
    - `"renders error message for failed request"`.
    - `"formats numbers with app locale"`: with en, `1234` renders as `1,234`.
    - `"has title, description and a close button that calls onClose"`.
  - Run `pnpm vitest run tests/components/RequestLogTable.test.tsx tests/components/RequestDetailPanel.test.tsx`.
- **Risks / compat**:
  - The extra column adds width; the table already has `overflow-x-auto`.
  - No backend change.
- **Depends on**: FEUX-11
- **Review notes**:
  - Skeptic 2 confirmed the feature and added three facts:
    - list rows already carry `errorMessage`, so the panel now takes the row and needs no second fetch;
    - `DialogContent` has no close button, so a footer Close is now required;
    - `DialogContent` has no body padding, so padding is now added.
  - The AlertCircle now keys on `errorMessage` being present, not on the status code.
  - `usage.unpriced` (used by the panel at :289) is added by DEVEX-03. If it is still missing when you start, add it.
  - Land after FEUX-11, which owns the `RequestLogTable` skeleton/status colours and error state. FEUX-13 and
    FEUX-16 touch this file later.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B18 `fe-usage-sessions` (wave 1)

<a id="feux-11"></a>

### FEUX-11: Add error states and dark-mode-safe loading/status colours to the usage dashboard
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src/components/usage/UsageQueryError.tsx (new), src/components/usage/UsageHero.tsx, src/components/usage/UsageTrendChart.tsx, src/components/usage/RequestLogTable.tsx, src/components/usage/ProviderStatsTable.tsx, src/components/usage/ModelStatsTable.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/ProviderStatsTable.test.tsx (new), tests/components/RequestLogTable.test.tsx
- **Problem**:
  - **No error handling**: all five usage widgets read only `{ data, isLoading }`: `UsageHero.tsx:174`,
    `UsageTrendChart.tsx:42`, `ProviderStatsTable.tsx:30`, `ModelStatsTable.tsx:30` and `RequestLogTable.tsx:74`.
    There is no global `QueryCache.onError` (`src/lib/query/queryClient.ts`). On failure:
    - the hero renders zeros (`summary?.totalInputTokens ?? 0`, :200-207), which looks like "no usage";
    - the stats tables render an empty body (`stats?.length === 0` is false for `undefined`, and `stats?.map`
      renders nothing; `ProviderStatsTable.tsx:67-97`);
    - the log table shows "no data".
  - **Bright skeletons**: they use `bg-gray-100` (`#f4f4f5`, from `tailwind.config.cjs`), which has no dark override:
    `RequestLogTable.tsx:150`, `ProviderStatsTable.tsx:39`, `ModelStatsTable.tsx:39`.
  - **Contrast**: the status code uses `text-red-600` (`RequestLogTable.tsx:303-307`). On the dark background
    (`240 5% 12%`) that measures 3.48:1, which fails WCAG AA for small text. `red-400` measures 6.08:1.
- **Proposed solution**:
  - **New `UsageQueryError({ error, onRetry, className? })`**:
    - `role="alert"`;
    - text `t("usage.queryFailed")` (an existing key) followed by `extractErrorMessage(error)`;
    - a Retry button (`common.retry`, new; add to all four locales if missing) that calls `onRetry`.
  - **Widgets**: each widget also destructures `isError, error, refetch`.
    - `isError && !data` → render `UsageQueryError` in place of the content. For the hero, do this instead of the
      zero numbers.
    - `isError && data` → keep the data and add a one-line muted note `usage.staleData` ("Couldn't refresh – showing
      last loaded data"; new key in all four locales).
  - **Skeletons**: replace `bg-gray-100` with `bg-muted` in RequestLogTable, ProviderStatsTable and
    ModelStatsTable. RequestDetailPanel is FEUX-10's.
  - **Status code colours**: `text-green-600 dark:text-green-400` and `text-red-600 dark:text-red-400`.
  - **No toasts**: refresh can run every 5 s (`UsageDashboard.tsx:50`), so do not toast on refetch failure.
- **Acceptance criteria**:
  - Any failing usage query with no cached data shows an error with a working Retry, not zeros or an empty table.
  - A failing refetch with cached data keeps the data and shows the stale note.
  - `grep -rn "bg-gray-100" src/components/usage --include=*.tsx` matches only `RequestDetailPanel.tsx` before
    FEUX-10 lands, and nothing after.
  - The status text has dark variants.
- **Test plan**:
  - `tests/components/ProviderStatsTable.test.tsx` (new): mock `@/lib/query/usage` so that `useProviderStats`
    returns `{ data: undefined, isLoading: false, isError: true, error: "db locked", refetch }`.
    - `"renders error with retry"`: `getByRole("alert")` contains "db locked", and clicking Retry calls `refetch`.
    - `"keeps data and shows stale note on refetch error"`.
  - `tests/components/RequestLogTable.test.tsx`: add `"renders error state when logs query fails"`. The existing mock
    returns objects without `isError`, which keeps the old behaviour.
  - Run `pnpm vitest run tests/components/ProviderStatsTable.test.tsx tests/components/RequestLogTable.test.tsx`.
- **Risks / compat**:
  - The change is visual only.
  - TanStack v5 with `retry: 1` shows the error only after one retry. Tests mock the hooks, so this does not matter
    there.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed the bug, including the contrast numbers.
  - Corrected the config file name to `tailwind.config.cjs`.
  - Named the new keys explicitly (`common.retry`, `usage.staleData`) and reuse the existing `usage.queryFailed`.
  - FEUX-07 may already have added `common.retry`; add the key only if missing.
  - The hook names for the mocks are those imported by each widget from `@/lib/query/usage`. Check the imports
    before mocking; vitest throws on missing named exports.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B18 `fe-usage-sessions` (wave 1)

<a id="feux-12"></a>

### FEUX-12: Make ConfirmDialog async-aware to prevent double-submitting destructive actions
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src/components/ConfirmDialog.tsx, tests/components/ConfirmDialog.test.tsx (new)
- **Problem**:
  - The confirm button is never disabled, and the dialog ignores what `onConfirm` returns:
    ```tsx
    // src/components/ConfirmDialog.tsx:26, 90-97
    onConfirm: (checkboxChecked: boolean) => void;
    ...
    <Button variant={variant === "info" ? "default" : "destructive"}
      onClick={() => onConfirm(checkboxLabel ? checkboxChecked : false)}>
    ```
  - These callers pass async handlers directly and keep the dialog open until the backend settles:
    - MCP delete (`UnifiedMcpPanel.tsx:120-133`);
    - skill uninstall (`UnifiedSkillsPanel.tsx:143-172`);
    - skill backup delete (`:310-339`);
    - prompt delete (`PromptPanel.tsx:80-94`);
    - universal provider delete/sync (`UniversalProviderPanel.tsx:114-156`);
    - daily memory delete (`DailyMemoryPanel.tsx:250-270`).
  - A double click runs the action twice, and nothing shows that work is in progress:
    - MCP and prompt delete are idempotent, so the user sees a **duplicate success toast**;
    - skill uninstall and backup delete fail the second time with a "not found" **error toast**.
- **Proposed solution**:
  - **Type**: `onConfirm: (checked: boolean) => void | Promise<unknown>`. This only widens the type.
  - **Pending state**: keep an internal `pending` state plus an `isMountedRef`. In the confirm click handler:
    - If `pending` is set, return.
    - Call `onConfirm(...)`. If the result is thenable:
      1. Set `pending = true`.
      2. `Promise.resolve(result).then(done, done)`, where `done` sets `pending = false` if still mounted.
      3. The rejection is swallowed here, because callers own error reporting. This also removes today's unhandled
         rejection.
  - **While pending**:
    - Both buttons are disabled.
    - The confirm button has `aria-busy="true"` and shows a `Loader2` spinner.
    - `onOpenChange(false)` (Escape) is ignored.
  - **Reset**: reset `pending` when `isOpen` becomes false.
  - **Sync handlers** behave exactly as before.
- **Acceptance criteria**:
  - While an async confirm is pending, a second click does nothing and both buttons are disabled.
  - After the promise resolves or rejects without closing, the buttons are re-enabled. No unhandled rejection
    occurs.
  - A dialog unmounted by its parent on success causes no React warning or error.
  - Sync handlers are unchanged, and the checkbox value is passed only when the checkbox is rendered.
- **Test plan**: `tests/components/ConfirmDialog.test.tsx`:
  - `"disables buttons and ignores repeat clicks while async confirm is pending"`.
  - `"re-enables after rejection"`: there must be no unhandled rejection; vitest fails the run if there is one.
  - `"re-enables after resolve when dialog stays open"`.
  - `"Escape is ignored while pending"`.
  - `"sync onConfirm is called once per click"`.
  - `"passes checkbox state only when checkbox is rendered"`.
  - Run `pnpm vitest run tests/components/ConfirmDialog.test.tsx` and then `pnpm test:unit`, because many tests
    render ConfirmDialog.
- **Risks / compat**:
  - Callers that pass `() => void fn()` return `undefined` and get no protection, but keep working. Examples:
    `SessionManagerPage.tsx:1744` (already guarded by `isDeleting`), `App.tsx:1642`, `ProviderForm.tsx:2515`,
    `UsageScriptModal.tsx:1614`, `WebdavSyncSection.tsx:1862`, `ProxyTabContent.tsx:270,280` and
    `CodexAuthSettings.tsx:137`.
  - Converting those callers is optional and out of scope. FEARCH-08 can pass `handleConfirmAction` directly once
    this lands.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed the core bug and corrected the consequences: duplicate success toasts for idempotent
    deletes, and "not found" errors for skill uninstall and backup delete, not a second uninstall and backup.
  - Skeptic 2 also corrected the SessionManagerPage risk note: it is unaffected because it returns `undefined`.
  - Added the UniversalProviderPanel and DailyMemoryPanel callers.
  - Added the explicit rule to swallow rejections, which fixes today's unhandled rejections.
  - The `isMounted` guard is mandatory: the MCP, Skills and Prompt panels unmount the dialog on success.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B17 `fe-app-shell` (wave 1)

<a id="feux-13"></a>

### FEUX-13: Give icon-only controls accessible names and reveal hover-only actions on keyboard focus
- **Type**: a11y
- **Priority**: P2
- **Effort**: M
- **Files**: src/components/sessions/SessionManagerPage.tsx, src/components/sessions/SessionMessageItem.tsx, src/components/sessions/SessionToc.tsx, src/components/settings/BackupListSection.tsx, src/components/settings/GlobalProxySettings.tsx, src/components/usage/RequestLogTable.tsx, src/components/usage/UsageDateRangePicker.tsx, src/components/env/EnvWarningBanner.tsx, src/components/openclaw/ToolsPanel.tsx, src/components/openclaw/AgentsDefaultsPanel.tsx, src/components/workspace/DailyMemoryPanel.tsx, src/components/skills/UnifiedSkillsPanel.tsx, src/components/mcp/UnifiedMcpPanel.tsx, src/components/universal/UniversalProviderCard.tsx, src/components/universal/UniversalProviderFormModal.tsx, src/components/prompts/PromptToggle.tsx, src/components/prompts/PromptListItem.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/SessionManagerPage.test.tsx, tests/components/RequestLogTable.test.tsx, tests/components/PromptListItem.test.tsx (new), tests/components/a11yNames.test.tsx (new)
- **Problem**:
  - **Unnamed buttons**: these icon-only buttons have no `aria-label`/`title`, so screen readers announce just
    "button". Both skeptics re-verified them. Tooltip-wrapped buttons are still unnamed, because Radix Tooltip only
    adds `aria-describedby` while open.
    - Sessions: `SessionManagerPage.tsx:825` (clear search), `:999` (open search), `:1136` (refresh), `:1591` (copy
      resume command); `SessionMessageItem.tsx:64` (copy message); `SessionToc.tsx:85` (TOC button).
    - Settings: `BackupListSection.tsx:328/337` (confirm/cancel rename).
    - Usage: `RequestLogTable.tsx:326/375` (prev/next page); `UsageDateRangePicker.tsx:409/437` (prev/next month).
    - Others: `EnvWarningBanner.tsx:150` (dismiss); `ToolsPanel.tsx:204/243` and `AgentsDefaultsPanel.tsx:308`
      (remove row); `DailyMemoryPanel.tsx:406` (clear search); `UnifiedSkillsPanel.tsx:527` (open docs).
  - **Secret toggles**: the Eye/EyeOff toggles at `GlobalProxySettings.tsx:240-253` and
    `UniversalProviderFormModal.tsx:436-447` are unnamed. The GlobalProxySettings one also has `tabIndex={-1}`, so
    keyboard users cannot reach it.
  - **Unnamed switch**: `PromptToggle.tsx:19-24` is `role="switch"` with no name, and `PromptListItem.tsx:32-35`
    passes no label.
  - **Hover-only actions**: row actions are revealed only on hover (`opacity-0 group-hover:opacity-100`) at
    `UnifiedMcpPanel.tsx:293`, `UnifiedSkillsPanel.tsx:564`, `UniversalProviderCard.tsx:48`,
    `DailyMemoryPanel.tsx:475,524` and `SessionMessageItem.tsx:67`. They stay invisible while keyboard-focused.
  - **Test hack**: tests find the search buttons by icon class (`tests/components/SessionManagerPage.test.tsx:79-99`,
    `.lucide-search`/`.lucide-x`).
- **Proposed solution**:
  - **Names**: add `aria-label={t(...)}` to every button listed above.
    - Reuse existing keys where possible: `common.refresh`, `common.clear`, `common.search`, `common.copy`,
      `common.cancel`, `common.confirm`.
    - New keys, in all four locales: `usage.previousPage`, `usage.nextPage`, `usage.previousMonth`,
      `usage.nextMonth`, `sessionManager.openToc`, `sessionManager.copyResumeCommand`, `common.dismiss`,
      `common.remove`, `common.showSecret`, `common.hideSecret`, `common.openDocs`, `prompts.toggleAria`
      ("Enable {{name}}").
  - **Secret toggles**: add `aria-pressed={visible}`, and remove `tabIndex={-1}` in GlobalProxySettings.
  - **PromptToggle**: add an `ariaLabel?: string` prop, rendered as `aria-label`. PromptListItem passes
    `t("prompts.toggleAria", { name: prompt.name })`.
  - **Visibility on focus**:
    - Add `group-focus-within:opacity-100` next to every `group-hover:opacity-100` listed. The parent already
      carries `group`.
    - Add `focus-visible:opacity-100` to standalone hover-only buttons.
  - **Tests**: replace the `.lucide-*` lookups with `getByRole("button", { name: … })`.
- **Acceptance criteria**:
  - Each button listed above has a non-empty accessible name, checked by tests.
  - The `.lucide-search`/`.lucide-x` lookups are gone from `tests/components/SessionManagerPage.test.tsx`.
  - Every listed hover container also has `group-focus-within:opacity-100`, checked by class assertion.
  - The GlobalProxySettings secret toggle is keyboard-reachable.
- **Test plan**:
  - `tests/components/SessionManagerPage.test.tsx`: rewrite the `openSearch`/`closeSearch` helpers to use role and
    name.
  - `tests/components/RequestLogTable.test.tsx`: `"pagination buttons have accessible names"`.
  - `tests/components/PromptListItem.test.tsx`: `"switch is named after the prompt"`.
  - `tests/components/a11yNames.test.tsx`: render `UsageDateRangePicker` (open state), `EnvWarningBanner` and one
    OpenClaw row editor, and assert the named buttons exist. Also assert that the `UnifiedMcpPanel` row-actions
    container has class `group-focus-within:opacity-100`, mocking `@/hooks/useMcp`.
  - Run `pnpm vitest run` on those files, then `pnpm test:unit`.
- **Risks / compat**:
  - Test i18n uses empty resources, so names resolve to the key or `defaultValue`. Assert on whatever `t` returns in
    each test file's setup.
  - Mechanical edits across 17 files. Rebase on FEUX-07/FEUX-10 first.
- **Depends on**: FEUX-07, FEUX-10
- **Review notes**:
  - Skeptic 2 confirmed every item and re-ran the scanner. The two Eye toggles were added by manual reading.
  - The original acceptance criterion ("re-run `iconbtn2.mjs`") is not reproducible, because the script lives in
    the planner scratchpad. It is replaced by explicit `getByRole` name tests and class assertions. Keyboard
    visibility cannot be measured in jsdom.
  - Effort raised to M (17 files, about 12 keys × 4 locales).
  - The FullScreenPanel back button belongs to FEUX-14.
  - The providers/ icon buttons (out-of-lane notes) are not part of this ticket.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B24 `fe-sessions-2` (wave 2)

<a id="feux-14"></a>

### FEUX-14: Make Escape close only the top-most FullScreenPanel, and give panels dialog semantics, focus management and a ref-counted scroll lock
- **Type**: fix
- **Priority**: P1
- **Effort**: M
- **Files**: src/components/common/FullScreenPanel.tsx, tests/components/FullScreenPanel.test.tsx (new)
- **Problem**:
  - **Nested Escape closes the outer panel** (the primary bug):
    - Every open panel adds its own `window` keydown listener (`FullScreenPanel.tsx:60-84`).
    - Panels nest: `EndpointSpeedTest` (a FullScreenPanel, `EndpointSpeedTest.tsx:482`), `CommonConfigEditor`
      (:266) and the Codex/Gemini common-config modals open inside the Add/Edit provider panels
      (`EditProviderDialog.tsx:225`).
    - Listeners on the same target fire in registration order. The handler's `event.stopPropagation()` (:74) does
      not stop other listeners on `window`.
    - So Escape inside a nested panel (focus not in an input) first runs the **outer** provider panel's handler. That
      closes the whole provider form and loses its unsaved edits. Then the inner handler runs.
  - **No dialog semantics**: the panel is a plain `motion.div` (:89-162) with no `role="dialog"`, `aria-modal` or
    `aria-labelledby`.
  - **Unnamed back button**: it is icon-only (:128-137).
  - **No focus management**: focus is not moved into the panel or restored on close, and Tab reaches the page
    underneath.
  - **Per-instance scroll lock**: the lock is set and cleared per instance (:44-51). Closing an inner panel clears
    `body.style.overflow` while the outer panel is still open, and App's Escape logic reads that inline style
    (`App.tsx:609`).
- **Proposed solution**:
  - **Module-level state**: `const panelStack: number[] = []` and `let lockCount = 0`. Each instance gets
    `const id = useId()`-derived or a counter-based number.
  - **On open** (an effect keyed on `isOpen`):
    1. Push the id onto `panelStack`.
    2. `if (lockCount++ === 0) document.body.style.overflow = "hidden"`.
    3. Record `restoreFocusRef.current = document.activeElement`.
  - **Cleanup**:
    1. Remove the id from the stack.
    2. `if (--lockCount === 0) document.body.style.overflow = ""`.
    3. Restore focus to the saved element if it is still connected.
    - Do this on `isOpen=false` or unmount, not on exit-animation completion.
    - Keep increments and decrements symmetric so StrictMode double-invocation does not leak.
  - **Keydown handler**:
    - Act only when this panel is `panelStack.at(-1)`.
    - Keep the existing `defaultPrevented` and `isTextEditableTarget` checks for Escape.
    - Call `event.preventDefault()` when closing.
  - **Semantics**: on the root `motion.div`, set `role="dialog"`, `aria-modal="true"`, `aria-labelledby={titleId}`
    (on the `h2`), `tabIndex={-1}` and `ref={panelRef}`.
  - **Back button**: `aria-label={t("common.back")}`, using the existing key.
  - **Initial focus**: in an effect after open, if `!panelRef.current.contains(document.activeElement)`, call
    `panelRef.current.focus()`. This avoids stealing focus from children that used `autoFocus`.
  - **Focus trap**: on Tab/Shift+Tab, only when this panel is top-of-stack, `!event.defaultPrevented`, and the
    event target is inside the panel or is `document.body`:
    - Wrap between the first and last focusable descendants.
    - Focusable descendants are `a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"]), [contenteditable="true"]`,
      excluding anything inside `[hidden]`/`[inert]`.
    - Do NOT filter by `offsetParent`; it is always null in jsdom.
    - Targets outside the panel (Radix Select/Popover/Dialog portals) are left alone.
- **Acceptance criteria**:
  - With panel A open and panel B open inside it, Escape with focus on a button in B closes only B. A stays open,
    and its `onClose` is not called.
  - With A and B open, closing B keeps `body.style.overflow === "hidden"`; closing A clears it.
  - `getByRole("dialog", { name: title })` finds the panel, and the back button has an accessible name.
  - Focus moves into the panel on open, unless a child already took focus, and returns to the trigger on close.
  - Tab from the last focusable element wraps to the first.
  - Escape inside an input does not close the panel (unchanged).
  - Existing tests that render FullScreenPanel for real stay green: `EditProviderDialog.test.tsx`,
    `CommonConfigEditor.test.tsx` and `PricingEditModal.test.tsx`.
- **Test plan**: `tests/components/FullScreenPanel.test.tsx`:
  - `"Escape with nested panel open closes only the inner panel"`: dispatch the keydown on a button inside B with
    `fireEvent.keyDown`; it bubbles to window.
  - `"nested panels keep body scroll locked until the last closes"`.
  - `"exposes dialog role and accessible name"`.
  - `"back button has accessible name"`.
  - `"moves focus in on open and restores it on close"`.
  - `"does not steal focus from an autoFocus child"`.
  - `"Tab wraps within the panel"`.
  - `"Escape inside an input does not close"`.
  - Run `pnpm vitest run tests/components/FullScreenPanel.test.tsx tests/components/EditProviderDialog.test.tsx tests/components/CommonConfigEditor.test.tsx tests/components/PricingEditModal.test.tsx`,
    then `pnpm test:unit`.
- **Risks / compat**:
  - The focus trap must not interfere with Radix portals; the target-inside-panel rule ensures this.
  - Keep the inline-style lock, so `App.tsx` needs no change.
  - Module-level state is reset by effect cleanups. RTL's `cleanup` unmounts between tests.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 showed that the original headline (App navigating away after a nested close) is mostly theoretical:
    App's Escape handler returns early in the providers view, where all nested panels live.
  - The real and worse bug is the registration-order Escape that closes the outer provider form. It is now the
    primary problem, with a regression test, and the ticket is promoted to P1/fix.
  - Added skeptic 2's pitfalls:
    - React's `autoFocus` emits no `[autofocus]` attribute, hence the contains-check instead of a query;
    - StrictMode-symmetric ref-counting;
    - pop and restore on `isOpen=false`, not on exit-complete;
    - the trap respects `defaultPrevented`.
  - FEUX-15 builds on the top-of-stack helper. Export a small `isTopPanel(id)` or keep the check internal and expose
    it through the new FEUX-15 props.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B19 `fe-editors-panels` (wave 1)

<a id="feux-15"></a>

### FEUX-15: Guard unsaved edits in full-screen editors and add Mod+S to save
- **Type**: feature
- **Priority**: P2
- **Effort**: M
- **Files**: src/components/common/FullScreenPanel.tsx, src/components/prompts/PromptFormPanel.tsx, src/components/workspace/WorkspaceFileEditor.tsx, src/components/workspace/DailyMemoryPanel.tsx, src/components/prompts/PromptFormModal.tsx (delete), src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/FullScreenPanel.test.tsx, tests/components/WorkspaceFileEditor.test.tsx (new)
- **Problem**:
  - **Edits discarded without a prompt**: Back and Escape call `onClose` immediately (`FullScreenPanel.tsx:75,132`):
    - `PromptFormPanel` passes `onClose` straight through (:102), so a half-written prompt is dropped.
    - `WorkspaceFileEditor` (:71) drops edits to OpenClaw workspace files.
    - `DailyMemoryPanel.handleBackToList` (:281-289) runs `setContent("")`. "Create today's note" defers creating
      the file until Save (:218-233), so pressing Back loses the whole note.
  - **Main loss path**: Escape is already ignored while focus is in CodeMirror or an input
    (`isTextEditableTarget` covers `isContentEditable`), so the main loss path is the **Back button**.
  - **No Mod+S**: no handler exists anywhere in `src`.
  - **Dark-mode observers**: PromptFormPanel (:42-56), WorkspaceFileEditor (:24-36) and DailyMemoryPanel (:72-84)
    each re-implement a dark-mode MutationObserver starting from `false`, instead of `hooks/useDarkMode.ts`.
    PromptFormPanel mounts fresh, so in dark mode it builds its CodeMirror twice.
  - **Dead code**: `prompts/PromptFormModal.tsx` (164 lines) is imported nowhere.
- **Proposed solution**:
  - **New FullScreenPanel props**: `isDirty?: boolean`, `onSave?: () => void`, `saveDisabled?: boolean`.
  - **`requestClose()`**:
    - If `isDirty`, open a `ConfirmDialog` with `zIndex="top"` (panel and default alert are both `z-[60]`), using
      `common.unsavedChangesTitle`/`common.unsavedChangesMessage`, confirm `common.discardChanges` and cancel
      `common.keepEditing` (all new keys, in all four locales).
    - Otherwise call `onClose`.
    - Back and Escape go through `requestClose`.
    - While the confirm is open, the panel's own handlers are no-ops (tracked with a ref). Radix also
      `preventDefault`s the Escape that closes the confirm.
  - **Mod+S**:
    - Handle it in the same window keydown handler, only when the panel is top-of-stack (FEUX-14) and the discard
      confirm is closed.
    - On `(metaKey || ctrlKey) && key.toLowerCase() === "s"`, always `preventDefault()` when `onSave` is provided.
    - Call `onSave()` unless `event.repeat` or `saveDisabled`.
    - This works inside CodeMirror, which does not bind Mod-s.
  - **Dirty tracking**:
    - **PromptFormPanel**: compare trimmed name, description and content with trimmed `initialData` values (empty
      strings when adding). `saveDisabled` is `saving`.
    - **WorkspaceFileEditor**:
      - Keep a `savedContent` snapshot. Set it after a successful read, and after a successful save.
      - On a read error, set it to the current content, to avoid false prompts.
      - Reset it when `filename` or `isOpen` changes; the component stays mounted across files.
    - **DailyMemoryPanel**: set `savedContent` in `openFile` (`data ?? ""`), in `handleCreateToday` (`""`) and after
      a successful save. The edit-mode panel passes `isDirty={content !== savedContent}`.
  - **Dark mode**: replace the three observers with `useDarkMode()`.
  - **Dead code**: delete `PromptFormModal.tsx`.
- **Acceptance criteria**:
  - **Guard**: with unsaved edits, Back (and Escape from non-editable focus) shows the discard confirm.
    "Keep editing" keeps the content; "Discard" closes.
  - **No edits**: the panel closes immediately, as before.
  - **New daily note**: a "create today" note with no typed content closes without a prompt.
  - **Mod+S**: it saves in all three editors. It does nothing while saving and is not repeated on key-repeat.
  - **Confirm**: Escape on the discard confirm closes only the confirm.
  - **Cleanup**: `PromptFormModal.tsx` is removed, and `pnpm typecheck` passes.
- **Test plan**:
  - `tests/components/FullScreenPanel.test.tsx`:
    - `"dirty panel asks before closing via back button"`.
    - `"dirty panel asks before closing via Escape"`: focus a non-editable button first.
    - `"Escape on discard confirm keeps panel open"`.
    - `"Mod+S calls onSave and preventDefaults"`.
    - `"Mod+S ignored when saveDisabled or repeat"`.
    - `"Mod+S only reaches the top-most panel"`.
  - `tests/components/WorkspaceFileEditor.test.tsx` (mock `workspaceApi` and MarkdownEditor as a textarea):
    - `"confirms before discarding edits"`.
    - `"closes without confirm after successful save"`.
    - `"switching files resets the saved snapshot"`.
  - Run `pnpm vitest run tests/components/FullScreenPanel.test.tsx tests/components/WorkspaceFileEditor.test.tsx`,
    then `pnpm test:unit`.
- **Risks / compat**:
  - All new props are optional, so the other 15+ FullScreenPanel users are unaffected.
  - The discard confirm must render above the panel; `zIndex="top"` ensures this.
- **Depends on**: FEUX-14
- **Review notes**:
  - Skeptic 2 confirmed the problem with two corrections:
    - the double CodeMirror build happens only in PromptFormPanel;
    - Escape is already ignored inside editors, so Back is the main loss path.
  - Added the amendments:
    - compare trimmed values on both sides;
    - reset WorkspaceFileEditor's snapshot per file and on read error;
    - `zIndex="top"` for the confirm;
    - ignore repeated Mod+S and Mod+S during saving;
    - `preventDefault` so the webview's own save action never fires.
  - FEUX-12 is not a dependency, because the discard confirm is synchronous.
  - The dependency on FEUX-14 is hard: "top-most panel only" relies on its stack.
  - DailyMemoryPanel is also touched by FEUX-13 (aria-labels), so rebase on it if it has landed.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B19 `fe-editors-panels` (wave 1)

