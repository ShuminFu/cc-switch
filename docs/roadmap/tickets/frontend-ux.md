# Frontend UX (UX-xx)

Out of scope here (already in the main roadmap): the component decompositions (REF-19..23), the vendor registry (REF-18), the query-key factory (REF-03), typed settings (REF-24), tauri-specta (REF-02), the i18n/ESLint items (FIX-01/02/06, INFRA-01/02), icon a11y (A11Y-01), code-splitting and virtualization (PERF-01..04), and FIX-04/05.
Line references are against `613fef7`. Every fix ticket adds an RTL + MSW regression test (UX-26).

---

## A. Errors, toasts and feedback

### UX-01 · ✅ Done · Error toasts drop the backend message when Tauri rejects with a string
**Type** fix · **P1** · **M**
- **Evidence:**
  - `ProviderList.tsx:~243` calls `toast.error(error.message)`, which is undefined when the rejection is a string.
  - `RepoManagerPanel.tsx:~74` and `UpdateContext.tsx:~94` show the message only when `instanceof Error` holds.
  - `usePromptActions.ts:~28–69`, `WorkspaceFileEditor.tsx:~61`, `SettingsPage.tsx:~203` and `useDragSort.ts:~105` show generic text and drop the error.
- **Steps:**
  1. Add `notifyError(title, error, opts?)` in `src/lib/errors/`. It wraps `extractErrorMessage` (`utils/errorUtils.ts:~6`), shows the error for 6 s, and adds a Copy action, following the pattern in `mutations.ts:~316–333`.
  2. Replace every call site listed above.
- **AC:** grepping `src/components` for `toast.error(error.message` and `instanceof Error ? e.message` returns nothing.

### UX-02 · ✅ Done · The 2 s default toast duration is too short for errors
**Type** ux · **P1** · **S** · `src/components/ui/sonner.tsx:~17`
- **Steps:** success toasts stay at 2–3 s. Errors and warnings get 6 s plus a close button, via `toastOptions` per type or the `notifyError` helper from UX-01.
- **AC:** an error toast stays at least 6 s and can be dismissed.

### UX-03 · ✅ Done · ConfirmDialog has no async/pending support, so it double-submits and fails silently
**Type** fix · **P1** · **S** · `ConfirmDialog.tsx:~91–97`; `App.tsx:~656–691`
- **Steps:**
  1. Let `onConfirm` return a Promise.
  2. Track `isPending` inside the dialog, disabling the buttons and showing a spinner.
  3. Catch rejections and report them with `notifyError`.
- **AC:** double-clicking Delete fires once. A failure shows a toast and leaves the dialog usable.

### UX-04 · ✅ Done · The takeover "broken" state looks healthy
**Type** fix · **P1** · **S** · `ProxyToggle.tsx:~46–82`
- **Problem:** when takeover is on but the proxy isn't running, the icon still pulses emerald. The broken state is mentioned only in the tooltip.
- **Steps:** in that state, show an amber/red icon with a "!" badge. Clicking it offers "Start proxy" or "Restore config".
- **AC:** the broken state is visible without hovering and has a one-click fix.

### UX-05 · Usage tables treat query errors as "no data" · ✅ Done
> Done with USE-17 via `<QueryState>`.

**Type** fix · **P2** · **S** · `src/components/usage/*.tsx`
Paired with USE-17.
- **Steps:** add an error card with Retry (`refetch`) to every usage panel.

### UX-06 · Skeletons are light grey in dark mode · ✅ Done
> Usage skeletons now use the theme-aware `bg-muted` token; ProviderList already used `bg-muted/40`.

**Type** fix · **P2** · **S** · `RequestLogTable.tsx:~150`, `ModelStatsTable.tsx:~39`, `ProviderStatsTable.tsx:~39`, `RequestDetailPanel.tsx:~35`, `ProviderList.tsx:~348`
- **Steps:** add a shared `ui/skeleton.tsx` using `bg-muted animate-pulse` and use it in those places.
- **AC:** `bg-gray-100` no longer appears anywhere in components.

## B. Data safety and unsaved changes

### UX-07 · ✅ Done · Unsaved Advanced-tab directory edits get committed by an unrelated autosave
**Type** fix · **P1** · **M** · `SettingsPage.tsx:~524–541`; `useDirectorySettings.ts:~245–279`; `useSettings.ts:~182–222, 433–455`
- **Problem:** autosave sends the whole settings object, so it also saves directory edits the user never confirmed. It also skips `syncCurrentProvidersLiveSafe`.
- **Steps:** either autosave only the changed keys (patch API, UX-13), or keep directory edits in a separate draft that autosave leaves out.
- **AC:** test: an unsaved directory edit followed by a language change leaves the directory unchanged in the backend.

### UX-08 · ✅ Done · Hermes config dir is not sanitized and doesn't trigger a live re-sync
**Type** fix · **P2** · **S** · `useSettings.ts:~116, 188–211, 320–352, 433–446`
- **Steps:** handle `hermesConfigDir` the same way as the other dirs in the sanitize, payload and changed-check steps.
- **AC:** `useSettings.test.tsx` gets a test that changing the Hermes dir trims it and triggers a re-sync.

### UX-09 · ✅ Done · Full-screen editors discard edits without warning
**Type** ux · **P1** · **M** · `FullScreenPanel.tsx:~60–82`; `PromptFormPanel.tsx:~100`; `WorkspaceFileEditor.tsx:~71`; `McpFormModal.tsx`; provider dialogs
- **Steps:**
  1. Add an `isDirty` prop or a `useUnsavedGuard` hook. When dirty, Esc or Back opens a "Discard changes?" confirm.
  2. Wire it into the prompt, workspace, MCP, provider and universal-provider forms.
- **AC:** Esc on an edited form asks for confirmation. A pristine form closes immediately.

### UX-10 · Removing a skill repo is instant, with no confirmation · ✅ Done
**Type** ux · **P2** · **S** · `RepoManagerPanel.tsx:~182`; `SkillsPage.tsx:~309–319`
- **Steps:** add a ConfirmDialog that names the repo.

### UX-11 · The add-repo form clears its input even when adding fails · ✅ Done
**Type** fix · **P2** · **S** · `SkillsPage.tsx:~302–306`; `RepoManagerPanel.tsx:~62–71`
- **Steps:** rethrow the error (or return a boolean), and clear the fields only on success.
- **AC:** after a failure the inputs keep their values and an inline error is shown.

### UX-12 · Undo for destructive deletes · ✅ Done
> `useDeleteProviderMutation` captures the full provider from the query cache in `onMutate`. The success toast has an 8-second "Undo" action that re-adds that same object through `providersApi.add`, keeping id, name, sortIndex and settingsConfig. Tested in `tests/hooks/useDeleteProviderUndo.test.tsx`. MCP server deletes (via the unified upsert) and prompt deletes (re-created disabled) now offer the same Undo action. Universal-provider deletes also offer Undo (re-upsert, then re-sync to the apps).

**Type** feature · **P2** · **M** · `App.tsx:~688`, `UnifiedMcpPanel.tsx:~121`, `usePromptActions.ts:~53`, `UniversalProviderPanel`
- **Steps:** capture the entity before deleting it, then show a toast with an "Undo" action (8 s) that re-adds it through the existing APIs.
- **AC:** undoing a provider delete restores the same id, name, sort index and settingsConfig.

### UX-13 · Components save whole settings snapshots, so concurrent updates get lost · ✅ Done
> A new backend `patch_settings` merges the given top-level keys into the current settings. It refuses `webdavSync`, `s3Sync`, `localMigrations` and `unifyCodexSessionHistory`, and has unit tests. `settingsApi.patch` is the frontend side. ProviderForm, UsageScriptModal and FirstRunNoticeDialog now patch only their own flag; the only `settingsApi.save(` left is the `useSettings` mutation.

**Type** refactor · **P2** · **M** · `FirstRunNoticeDialog.tsx:~29`; `ProviderForm.tsx:~282`; `UsageScriptModal.tsx:~468`; `commands/settings.rs:~13–50`
- **Steps:**
  1. Add a backend `patch_settings(partial)` and a `settingsApi.patch` on the frontend.
  2. Migrate these three call sites to it.
- **AC:** `settingsApi.save(` is no longer called outside `useSettings`.

## C. Providers list and failover

### UX-14 · ✅ Done · Closing provider search leaves the filter applied, with nothing on screen to show it
**Type** fix · **P1** · **S** · `ProviderList.tsx:~191, 252, 262, 280–289, 501`
- **Steps:**
  1. Clear the term when the search closes, or show a persistent "Filtered: 'x' ✕" chip.
  2. Add a search icon button. Today search opens only with Ctrl/Cmd+F.
- **AC:** providers never disappear without an indicator, and search can be opened with the mouse.

### UX-15 · Drag-to-sort snaps back until the refetch arrives · ✅ Done
> `useDragSort` cancels in-flight fetches, writes the new `sortIndex` values to the cache straight away, and restores the snapshot plus an error toast if saving fails. The per-drop success toast is gone. Tested in `tests/hooks/useDragSort.test.tsx`.

**Type** ux · **P2** · **S** · `useDragSort.ts:~76–102`
- **Steps:** apply an optimistic `setQueryData` with rollback on error, and drop the success toast that fires on every drop.
- **AC:** no visual jump after a drop. A failure restores the old order and shows an error toast.

### UX-16 · Every provider card polls health every 5 s, even with the proxy off · ✅ Done
**Type** perf · **P2** · **S** · `src/lib/query/failover.ts:~12–20`; `ProviderCard.tsx:~176, 442`
- **Steps:** enable the query only when the proxy is running and the provider is in the queue, or batch it into a single `getAllHealth(appId)` query at list level.
- **AC:** with the proxy stopped, `get_provider_health` is never invoked.

### UX-17 · The failover queue can't be reordered where it is managed · ✅ Done
> FailoverQueueManager has up/down buttons. They move the provider across its neighbouring queue member within the full provider order (sorted the same way as the backend queue), renumber `sortIndex`, and invalidate both the providers and failoverQueue queries, so the home list shows the change too. Tested in `tests/components/FailoverQueueManager.test.tsx`.

**Type** ux · **P2** · **M** · `FailoverQueueManager.tsx:~6, 155–163, 229–238`
- **Steps:** add drag handles or up/down buttons that call `updateSortOrder` for queued providers only.
- **AC:** the order can be changed from the Proxy tab and the change shows on the home list.

### UX-18 · The empty-state Import button has no pending state · ✅ Done
**Type** ux · **P3** · **S** · `ProviderEmptyState.tsx:~37–46`; `ProviderList.tsx:~363`
- **Steps:** pass `isImporting`, then disable the button and show a spinner while it is true.

### UX-19 · Header proxy/failover toggles hard-code app labels and fall back to the wrong app · ✅ Done
> `PROXY_TAKEOVER_APPS`, `isProxyTakeoverApp` and `getAppLabel` live in `src/config/appConfig.tsx` and are used by ProxyToggle, FailoverToggle, ProxyPanel (queue groups now render from a map) and the App.tsx header condition. The wrong "OpenCode" fallback label is gone.

**Type** refactor · **P3** · **S** · `ProxyToggle.tsx:~35–45`; `FailoverToggle.tsx:~36–42`; `ProxyPanel.tsx:~434–470`; `App.tsx:~1249`
- **Steps:**
  1. Derive labels from `src/config/appConfig.ts`.
  2. Add a `PROXY_TAKEOVER_APPS` constant and use it in all four places.

## D. Consistency and polish

### UX-20 · Proxy and takeover terminology is inconsistent · ✅ Done
> `docs/glossary.md` fixes one term per concept (Local routing, Takeover, Failover, Routing strategy, Outbound proxy, Live/Stored config); 14 English strings were normalised to it ("proxy takeover" → "routing takeover", "local proxy"/"proxy server" → "local routing"). A glossary-consistency pass over zh / zh-TW / ja fixed 27 values across 10 keys. "Local routing" had still been rendered as 本地代理 / 代理服务 / ローカルプロキシ, and Japanese "takeover" mixed テイクオーバー (and one Chinese 接管) with the majority 引き継ぎ. They now use 本地路由 / ローカルルーティング and 路由接管 / 引き継ぎ. Second pass: strings added after the glossary (takeover wizard, command palette, Doctor `takeoverBroken`, activity log, live-config preview, request-replay confirm, keychain hint) had brought back "proxy takeover" / "local proxy" in English and 代理接管 / 本地代理 / 本機代理 / プロキシ引き継ぎ / テイクオーバー in translation; 24 keys were fixed (15 of them in English as well), and the Japanese outbound-proxy "saved" toast, which said ルーティング設定, now says プロキシ設定. `docs/glossary.md` gained a translation table (zh / zh-TW / ja per term, with the forms to avoid), and `tests/lib/glossaryTerms.test.ts` fails if an avoided local-routing / takeover term reappears in any locale (outbound-proxy settings keys exempt). Not covered by this ticket: a native-speaker review of overall wording and tone; the Gemini Native URL hints still say "the proxy" for local routing in every locale.
**Type** ux · **P2** · **M** · `src/i18n/locales/en.json:~683, 1271, 2675`
- **Steps:**
  1. Write a glossary (`docs/glossary.md`) with one term per concept: Local Proxy (the server), Takeover (per-app redirection) and Failover (the queue).
  2. Rename the keys and strings in all 4 locales to match.
- **AC:** each concept uses a single English term.

### UX-21 · MCP form validation mixes inline errors and toasts · ✅ Done
> Validation errors no longer use toasts. They are shown inline: an empty or duplicate ID sets `aria-invalid` on the ID field with a `role=alert` message and focuses the field. Config, TOML, JSON, missing-command and missing-URL errors go to the inline config error (`role=alert`), which is scrolled into view and focused. Toasts are kept only for backend save errors. Covered by the updated McpFormModal tests.

**Type** ux · **P2** · **M** · `McpFormModal.tsx:~293, 349, 356, 492, 727`
- **Steps:** show every field error inline with `aria-invalid`, focus the first invalid field, and keep toasts for backend errors only.
- **AC:** submitting an empty form highlights the fields and shows no toast.

### UX-22 · Keyboard shortcuts assume macOS and can't be discovered · ✅ Done
> `isModKey`/`modLabel` in `lib/platform.ts` used by every shortcut handler; hints interpolate the platform modifier; "?" opens `ShortcutsDialog`.
**Type** ux · **P3** · **S** · `McpWizardModal.tsx:~168`; `en.json:~1979`; `App.tsx:~602`; `ProviderList.tsx:~252`
- **Steps:**
  1. Add `isModKey(e)` and `modLabel` helpers in `lib/platform.ts`.
  2. Add a "?" shortcut that opens a shortcuts sheet.
- **AC:** Ctrl+Enter submits the wizard on Linux, and hints show the right modifier for the platform.

### UX-23 · ✅ Done · Remove dead UI code
**Type** refactor · **P3** · **S**
- **Delete** these files, none of which has an importer:
  - `providers/HealthStatusIndicator.tsx`
  - `mode-toggle.tsx`
  - `skills/RepoManager.tsx` (same as SKILL-08)
  - `hooks/useDebouncedValue.ts`
- **Remove** the unreachable `"agents"` view (`App.tsx:~106, 152, 944`; `AgentsPanel.tsx`) from `VALID_VIEWS`.
- **AC:** a stale `cc-switch-last-view=agents` value falls back to the providers view.

### UX-24 · PromptToggle re-implements Switch · ✅ Done
> `PromptListItem` now uses `ui/switch` (Radix, with keyboard and focus handling), and its `aria-label` is the prompt name. `PromptToggle.tsx` was deleted.

**Type** refactor · **P3** · **S** · `prompts/PromptToggle.tsx:~18–37`
- **Steps:** replace it with `ui/switch`.

### UX-25 · Provider test results only appear in a 2 s toast · ✅ Done
> `useStreamCheck` stores each result in React Query under `streamCheckResult/app/provider`. `<LastCheckBadge>` on ProviderCard shows status, latency and a relative age (for example "✓ 412 ms · 1 minute ago"), refreshed every 30 s. Tested in `tests/components/LastCheckBadge.test.tsx`.

**Type** ux · **P2** · **M** · `useStreamCheck.ts:~31–76`
- **Steps:** cache the last result per provider (status, latency, timestamp) in React Query and show it as a badge or tooltip on ProviderCard.
- **AC:** after a test, the card shows "✓ 412 ms · 1 m ago".

### UX-26 · ✅ Done · Tests for the untested proxy and confirm UI
> New regression tests cover ConfirmDialog (async pending disables both buttons, double-click ignored, checkbox value passed only when shown), ProxyToggle (broken takeover shows Start proxy, switch requests takeover), FailoverQueueManager (reorder), QueryState, LastCheckBadge, SessionMessageItem, McpImportConflictsDialog, and the MCP form inline errors. `RepoManagerPanel` is now covered (remove confirmation, inputs kept on failure, invalid URL). Now also covered: FailoverToggle (takeover required to enable, off always allowed, disabled while saving), ProxyTabContent (first-start and first-failover confirmations, cancel, per-app queue disabled state), UnifiedMcpPanel (delete confirm + undo restores the definition, failed delete/toggle toasts, import conflicts, edit/add) and PromptPanel (reload on open and on matching deep-link import, confirm-before-delete, dialog kept on failure, edit/add/toggle).

**Type** test · **P2** · **M**
- **Scope:** FailoverQueueManager, ProxyToggle, FailoverToggle, ProxyTabContent, ConfirmDialog, UnifiedMcpPanel, PromptPanel and RepoManagerPanel.
- **AC:** each UX fix above has a regression test.

---

## Feature tickets from this area

### UX-F1 · ✅ Done · Guided takeover wizard
**P1 · M.** Today, enabling takeover means: proxy toggle → confirm → per-app takeover → failover toggle → build the queue. Replace that with a 3-step wizard (start the proxy, pick the apps, pick the failover providers), a status checklist, and a "Restore everything" exit.
> `TakeoverWizard` opens from "Guided setup" at the top of Settings → Proxy. Steps: start the proxy (records `proxyConfirmed`), pick Claude/Codex/Gemini (takes over or restores each), pick the failover providers and auto failover per app, then a checklist re-read from the proxy status, takeover status and queues. "Restore everything" calls `stop_proxy_with_restore`. Only existing commands are used. The individual toggles stay (the wizard is an alternative path); Grok Build and the additive apps are not in the wizard.

### UX-F2 · Command palette (Ctrl/Cmd+K) · ✅ Done
> status: Ctrl/Cmd+K (`useAppShortcuts`, also listed in the "?" sheet) toggles `AppCommandPalette`, a cmdk palette in a labelled dialog (arrow keys + Enter, Esc / click outside closes, fuzzy search over titles, app names, notes and URLs). Commands: go to the providers view, the active app's tool views (same list as the header buttons, incl. Hermes WebUI) and each settings tab (general / proxy / auth / advanced / usage / about); switch to any visible app; switch the provider of **any** visible app (other apps' lists load through the shared `queryKeys.providers` cache only while the palette is open; picking one moves to that app and then runs its normal `switchProvider` flow); test the current provider (reachability check); turn proxy takeover on/off, start a stopped proxy for a broken takeover, turn failover on/off (same hooks as the header toggles, honouring the enable-proxy / enable-failover settings); apply another project to the active app; add a provider; open the shortcuts sheet. No backend changes. Tests: `tests/app/AppCommandPalette.test.tsx`, `tests/hooks/useAppShortcuts.test.tsx`.
**P2 · M.** `ui/command.tsx` (cmdk) is already in the repo. Actions: switch the provider for any app, jump to a view, toggle takeover or failover, test the current provider, open a settings section.

### UX-F3 · ✅ Done · Live provider health badges
**P2 · S · UX-16 + UX-25.** A coloured dot and latency on every card, plus "Test all" and "Sort by health".
> Every card has a dot (`LiveHealthDot`) combining the running proxy's breaker/cooldown snapshot (one shared `get_breaker_dashboard` query per app, from PRX-F4) with the last connectivity check (UX-25 cache); its latency is the first-byte EWMA from real traffic, while the check's latency stays on the UX-25 badge. The list has "Test all" (connectivity checks, 3 at a time, one summary toast) and "Sort by health" (healthy → slow → untested → failing, then latency; drag-to-sort is paused while on). Not wired to the Doctor/health-monitor work, which was not in this base.

### UX-F4 · Bulk operations · ✅ Done
> status: a "Select" toggle on the provider filter bar shows a checkbox (labelled with the provider name) before each card and a `ProviderBulkActionBar` toolbar: select all shown / clear, add to / remove from the failover queue (failover apps), add to config (OpenCode, OpenClaw) / remove from config (OpenCode, OpenClaw, Hermes, confirmed), copy as JSON (warns that keys are included) and delete. Delete is confirmed, lists the names, skips providers the single-item flow can't delete (current provider in switch-mode apps, Hermes read-only entries) and gives one 8 s Undo that re-adds every deleted provider unchanged (same as UX-12). Partial failures are reported with the failed names. Uses only the existing single-item commands (`useBulkProviderActions`). Tests: `tests/hooks/useBulkProviderActions.test.tsx`, `tests/components/ProviderListBulk.test.tsx`. MCP and skills lists: a "Select" toggle (`aria-pressed`) next to the app counts shows a checkbox per row and the shared `common/BulkListActionBar`: select all / clear, an app picker with Enable / Disable (items already in that state are skipped; "already enabled/disabled" info when nothing changes) and Delete (confirmed, lists the names). MCP delete gives one 8 s Undo that upserts every deleted definition unchanged; skills are uninstalled through the normal uninstall path, which keeps a backup of each (no Undo; the message points to "Restore From Backup"). `useBulkListActions` / `useBulkSelection` (`hooks/useBulkListActions.ts`, selection drops ids that leave the list) chain the existing single-item mutations through the shared `lib/runEach.ts` (moved out of `useBulkProviderActions`); no new backend command. Export is not offered for MCP/skills: MCP definitions can carry secrets, and skills are directories, not JSON. Tests: `tests/hooks/useBulkListActions.test.tsx`, bulk cases in `tests/components/UnifiedMcpPanel.test.tsx`.
**P3 · M · depends on UX-12.** Multi-select on the provider, MCP and skills lists for delete, add to failover queue, enable/disable per app, and export.

### UX-F5 · Persistent filter bar · ✅ Done
> status: `ProviderFilterBar` above the provider list filters by category (only categories present), in-config state (OpenCode / OpenClaw / Hermes) and failover-queue membership (failover apps with a non-empty queue). Chips are toggle buttons (`aria-pressed`) in labelled groups; "Clear filters" and an "N of M" count appear while a filter is active. The choice is kept per app in localStorage (`cc-switch.filters.providers.<app>`, via `usePersistentState`, try/catch-wrapped); groups that are not shown are ignored so a stale value can't hide everything. Composes with the Ctrl/Cmd+F search. Tests: `tests/components/providerFilters.test.ts`, `tests/hooks/usePersistentState.test.tsx`, `tests/components/ProviderListFilters.test.tsx`.
**P3 · S.** Filter inline by category, in-config state and failover membership.

### UX-F6 · Doctor panel · ✅ Done
> status: Settings → Doctor (`src/components/doctor/DoctorPanel.tsx`) shows one list of checks from `run_doctor` (`src-tauri/src/services/doctor/`): broken takeover (proxy stopped while an app is taken over), Claude Desktop profile drift (proxy stopped, stale model names, missing routes, gateway token, base-URL mismatch), OpenClaw health warnings, env conflicts, unhealthy providers (circuit breaker), session-scan failures, config-file problems (LIVE-F4) and the startup self-check (PLAT-F6). Each check carries its fixes: backend ones go through `apply_doctor_fix` (chmod 600, strip BOM / CRLF with a `.doctor-backup` copy, open file / folder, re-register auto-launch, move the window back), UI ones reuse existing commands (start proxy, remove env vars with backup, re-apply the current provider, show the app). Rewriting fixes ask for confirmation; file fixes are only accepted for the live files the Doctor itself inspects. Tests: `services/doctor` unit tests, `tests/components/DoctorPanel.test.tsx`.
**P2 · M · overlaps with PLAT-F3 and LIVE-F4.** Bring together the scattered status signals (Claude Desktop status, OpenClaw health, env warnings, broken takeover), each with a one-click fix.

### UX-F7 · Activity log with revert · ✅ Done
**P3 · M.** A timeline of switches, deletes and settings changes, with "restore to before this" built on the backup snapshots.
> status: `services::activity_log` records provider switch (command and tray), add/edit/delete, proxy takeover on/off, project apply, MCP per-app toggles, live backup restores and external-edit discards in a device-local `<app config dir>/activity-log.json` (0600, newest 200, no secrets: names, paths, hashes). Each entry carries the live files written during the action (from the write journal of `write_live_file`, with the pre-write snapshot of each) and an inverse operation where one exists: switch back, takeover toggle back, MCP toggle back, otherwise restore the files. Revert (Settings → Advanced → Activity log, confirmed) goes through the normal paths (`ProviderService::switch`, `set_takeover_for_app`, `McpService::toggle_app`, `write_live_file`); a file restore refuses with `conflict` when a file changed after the action and needs a second confirmation to overwrite, files the action created are left in place, and the revert is logged itself. Not logged: app settings changes, deep-link and CLI switches. The log is a JSON file rather than a DB table because it references local snapshot files and must not sync.
