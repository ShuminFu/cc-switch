# Accessibility (WCAG 2.2 AA)

UX-03. What is checked automatically, and the manual pass to repeat before a release that changes the UI.

## Automated

| Check | Where | Fails the build on |
|---|---|---|
| `eslint-plugin-jsx-a11y` (recommended rules) | `pnpm lint` | currently warnings; the count is **0**, keep it there |
| axe-core in component tests | `tests/utils/axe.ts` → `expectNoSeriousA11yViolations()` | any `serious` / `critical` violation |

axe runs on:

* the real app shell with the provider list, Settings, MCP, Prompts and Skills views (`tests/a11y/mainPanels.a11y.test.tsx`, reached through the command palette);
* the command palette, global search, onboarding wizard (every step), change-review dialog, drift banner, provider status dot and the bulk-action toolbar (their own tests in `tests/components/`).

`color-contrast` is disabled in jsdom (no layout engine). CA-10 checks it in a real engine instead: the `visual` CI job runs axe with `color-contrast` on every Ladle story in light and dark Chromium (`tests/visual/`, [testing.md](testing.md#visual-snapshots-and-contrast-ca-10)). Screens without a story stay on the manual checklist below. When you add a panel or dialog, call `expectNoSeriousA11yViolations()` in its test, and add a story for reusable components.

**Known contrast debt** (`tests/visual/known-violations.json`, measured when the check was added; the job fails on anything new and on entries that disappear): white text on the brand blue `#0a84ff` / `bg-blue-500` buttons (3.64:1) and on `bg-red-500` (3.76:1), `bg-primary` / `bg-destructive` badges (3.3–3.6:1), `text-blue-500` links on white (3.64:1), inactive tab triggers (2.2:1 light, 2.9:1 dark) and the muted provider-card avatar initials (4.39:1). All are below 4.5:1 for normal-size text; the high-contrast palette (UX-10) is the workaround until the default palette is changed.

### Conventions

* Every control has an accessible name: visible `<Label htmlFor>`, or `aria-label` for icon-only buttons and for native inputs nested in a `<label>` with a `t()` text (jsx-a11y cannot see through the expression).
* No `autoFocus`: use `focusOnMount` from `@/lib/a11y` for inputs that appear after a user action, or focus from an effect.
* `role="combobox"` triggers set `aria-expanded` and `aria-controls` (pointing at the popover `id`).
* Non-interactive elements get no mouse/keyboard handlers; use `buttonLikeProps()` from `@/lib/a11y` if something must act as a button.
* Status that is shown by colour (provider status dot, diff lines) also has text: `aria-label`/`title`, or `sr-only` text.
* Dialogs have a `DialogTitle` (use `className="sr-only"` if it should not be visible) and a `DialogDescription`.

## Keyboard

| Shortcut | Action |
|---|---|
| Ctrl/Cmd+K | Command palette: every view, switch provider/app, activate a project, start/stop the proxy, copy the shell hook, run the setup wizard |
| Ctrl/Cmd+Shift+F | Global search (providers, MCP, skills, prompts; `#tag` filters) |
| Ctrl/Cmd+F | Search the provider list |
| Ctrl/Cmd+, | Settings |
| Escape | Close the dialog, or go back one view |

## Manual checklist

Run with VoiceOver (macOS, Safari engine = the Tauri WebView) and NVDA (Windows, WebView2). Record the date, OS, screen reader and result in the table at the end.

### Flows

- [ ] **Switch provider**: Tab to a provider card, its name and status (dot label, e.g. "Rate limited · until 14:05") are announced; activate *Enable*; the success toast is announced.
- [ ] **Switch via palette**: Ctrl/Cmd+K, type part of the provider name, the active option is announced while moving with arrow keys, Enter switches.
- [ ] **Add provider**: open with the + button; preset list and every field are announced with their label; validation errors are announced; Escape closes and focus returns to the + button.
- [ ] **Proxy toggle**: Settings → Proxy; the switch announces its name and on/off state; the running status text is reachable.
- [ ] **Review changes** (toggle above the provider list): the dialog title, file paths and "added/removed" lines are announced; the *Always review* checkbox and *Apply* are reachable.
- [ ] **Bulk actions**: *Select* → each card has a labelled checkbox; the toolbar is announced as "Bulk actions"; the selected count updates (`aria-live`); delete asks for confirmation; *Undo* in the toast is reachable.
- [ ] **Drift banner**: editing `~/.claude/settings.json` by hand announces the alert; *Keep mine* / *Restore* / *Dismiss* are reachable.
- [ ] **Onboarding**: Settings → General → *Run setup wizard*; step title and "Step n of 4" are announced; every step is completable with the keyboard only; *Skip setup* works from any step.

### Focus and visibility

- [ ] Focus order follows the visual order in the header, provider list, dialogs and Settings tabs.
- [ ] Every focusable element shows a visible focus ring in light and dark themes.
- [ ] Opening a dialog moves focus into it; closing returns focus to the trigger; focus never lands behind a modal.
- [ ] Nothing is reachable only by mouse (drag-and-drop sorting also has keyboard sorting via dnd-kit's keyboard sensor).

### Contrast (both themes)

- [ ] Body text and muted text ≥ 4.5:1; large text and icons that convey meaning ≥ 3:1 (check with the browser devtools contrast picker).
- [ ] Status dots: colour is never the only signal (label/tooltip present).
- [ ] Diff colours in the review dialog keep text ≥ 4.5:1 on the tinted background.

### Zoom and motion

- [ ] 200 % zoom: no clipped controls or horizontal scrolling in the main views.
- [ ] With "reduce motion" on, view transitions do not hinder use.

Automated (M5): the in-app scale (Settings → General → *Interface size*, 90–150 %, Ctrl/Cmd +/−/0, AX-02) is checked at 150 % by `tests/e2e-desktop/specs/04-zoom.e2e.ts` (no horizontal overflow in the main views, screenshots uploaded by the Desktop E2E workflow). Reduced motion (AX-01) follows the OS setting or the *Motion* override in Settings → General: `DisplayPrefsProvider` sets framer-motion's `MotionConfig` and the `reduce-motion` class on `<html>` (CSS animations and transitions finish at once; Tailwind's `motion-reduce:` / `motion-safe:` variants follow the same class), view changes render without a transition and toasts do not slide (`tests/components/ReducedMotion.test.tsx`).

## Running the manual pass (CA-08)

The checklist above is expanded into a step-by-step script per screen (every view in `src/components/app/views.ts`, the dialogs, the palette and the flows above) in [`screen-reader/script.json`](screen-reader/script.json):

1. `node scripts/a11y-manual.mjs checklist --os macos --out voiceover.md` (or `--os windows` for NVDA): the script with the reader's keys, a setup line per screen and the expected announcement for every check.
2. `node scripts/a11y-manual.mjs template --os macos --out voiceover-results.csv`: the results sheet. Fill `result` (pass / fail / na) for every row; for a failure also `severity` (critical, serious, moderate, minor) and in `notes` what was actually announced.
3. `node scripts/a11y-manual.mjs record --os macos --results voiceover-results.csv --tester <handle> --version <app version> --issues-dir a11y-issues --dry-run` checks the sheet and lists the findings; without `--dry-run` it writes one issue draft per finding (with the `gh issue create` command) and replaces the macOS row below. Re-run with `--issue-refs "#123,#124"` once the issues exist, so the row links them.
4. Fix the serious and critical findings, re-check them with the screen reader and record again.

`tests/scripts/a11yManual.test.ts` fails when a view has no screen in the script, or a flow of the checklist above has no check.

## Results

| Date | Version | OS | Screen reader | Result / issues |
|---|---|---|---|---|
| _pending_ | | macOS | VoiceOver | Manual pass not yet recorded |
| _pending_ | | Windows | NVDA | Manual pass not yet recorded |
