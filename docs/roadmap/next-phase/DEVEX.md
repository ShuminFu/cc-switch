# DEVEX — Tooling, CI, release & build config

Reviewed tickets selected for the next phase. Each ticket was drafted by an area auditor, then checked by two independent adversarial skeptics against the code at commit `c06bf59`, then ruled on and amended by a design reviewer. **Review notes** override the original proposal wherever they disagree.

| Ticket | Batch | Type | Priority | Effort | Title |
|---|---|---|---|---|---|
| [DEVEX-01](#devex-01) | B12 (wave 1) | fix | P2 | S | Grant process:allow-exit so the DB-recovery "Quit" button works |
| [DEVEX-02](#devex-02) | B20 (wave 1) | i18n | P2 | S | Add a locale-parity test and fill the 30 missing zh-TW keys |
| [DEVEX-03](#devex-03) | B20 (wave 1) | i18n | P1 | S | Fail CI on t("…") keys missing from en.json and add the 10 missing keys |
| [DEVEX-04](#devex-04) | B20 (wave 1) | perf | P2 | S | Stop building unused staticlib/cdylib artifacts (about 1.85 GB per debug build) |
| [DEVEX-08](#devex-08) | B20 (wave 1) | devex | P2 | S | Pin Node and pnpm in one place, move CI off EOL Node 20, and build the renderer in CI |
| [DEVEX-12](#devex-12) | B20 (wave 1) | devex | P2 | S | Gate releases on version consistency and drop work the release never uses |

---

<a id="devex-01"></a>

### DEVEX-01: Grant `process:allow-exit` so the DB-recovery "Quit" button works
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: `src-tauri/capabilities/default.json`, `tests/config/tauriCapabilities.test.ts` (new)
- **Problem**:
  - `src-tauri/capabilities/default.json:19` `"process:allow-restart",` is the only `process:*` grant.
    - tauri-plugin-process 2.3.1 registers `exit` and `restart` as plugin commands, and Tauri 2 rejects a plugin
      command unless a matching permission is granted.
    - In the plugin ACL, `process:default = [allow-exit, allow-restart]`.
  - `src/components/DatabaseUpgrade.tsx:292` `onClick={() => void exit(0)}`:
    - This screen appears when the DB is newer than the app (`src-tauri/src/lib.rs:429-444`).
    - The IPC call is rejected and `void` swallows the rejection, so the "Quit / 退出" button does nothing.
  - Impact is limited. In recovery mode the native close button still exits (`lib.rs:281-287`,
    `in_db_recovery → api.prevent_close(); app_handle().exit(0)`), and window decorations stay on, so users are
    not stuck.
  - `src/main.tsx:63` `await exit(1)` cannot be reached today.
    - Nothing in the backend emits `configLoadError`.
    - The only `set_init_error` call (`lib.rs:429`) always sets `kind: "db_version_too_new"`, which
      `main.tsx:80-91` handles earlier.
    - That path has the same latent bug.
  - `process:allow-restart` is unused. There is no `relaunch` import in `src/`, and restarts go through the
    backend `restart_app` (`src-tauri/src/commands/settings.rs:175`, `src/lib/api/settings.ts:53`).
- **Proposed solution**:
  1. In `default.json`, replace `"process:allow-restart"` with `"process:allow-exit"` (least privilege).
  2. Add `tests/config/tauriCapabilities.test.ts` (`// @vitest-environment node`):
     - Read `default.json` with `node:fs` and `path.resolve(__dirname, …)`.
     - Scan `src/**/*.{ts,tsx}` (excluding `*.test.*`) for static `from "@tauri-apps/plugin-<name>"` imports
       (capturing the named imports) and dynamic `import("@tauri-apps/plugin-<name>")`.
     - Assert (a): every imported plugin `<name>` has at least one permission that starts with `<name>:`.
     - Assert (b): for `plugin-process`, an `exit` import requires `process:allow-exit` or `process:default`,
       and a `relaunch` import requires `process:allow-restart` or `process:default`.
     - Do not model `core:window:*` permissions.
- **Acceptance criteria**:
  - `default.json` contains `process:allow-exit` and does not contain `process:allow-restart`.
  - The new test passes.
  - Removing `process:allow-exit` makes the test fail. Adding a `relaunch` import without a restart permission
    also makes it fail. Check both by temporary local edits.
  - `cargo check --manifest-path src-tauri/Cargo.toml` passes; tauri-build validates permission identifiers.
- **Test plan**:
  - Cases: "plugin-process APIs used in src are permitted", "every imported @tauri-apps plugin has a capability
    entry".
  - Run `pnpm vitest run tests/config/tauriCapabilities.test.ts`, `pnpm typecheck` and `cargo check`.
- **Risks / compat**:
  - The webview gains only `exit`, which the UI already calls, and loses an unused grant. No user data is
    involved.
  - SHELL-15 edits the same file (it removes `core:window:allow-set-skip-taskbar`). That is a textual conflict
    only.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 confirmed the Quit-button bug. It showed that the `main.tsx` `exit(1)` path is currently dead code
    and that the native close button still exits in recovery mode, so P1→P2.
  - I re-checked `main.tsx:73-102`, `lib.rs:281-287` and `lib.rs:429-444`. The only other `set_init_error` call
    is a unit test (`init_status.rs:119`).
  - Changes from the original:
    - Dropped the `DatabaseUpgrade` component test. It mocks `exit`, so it can never catch a capability
      regression.
    - Scoped the static test to plugin imports plus the plugin-process map. A hand-written window-API map is
      brittle, and `core:default` plus the explicit grants already cover the window APIs.
  - Implementer pitfalls:
    - Do not assert on `core:window:*` entries; SHELL-15 changes them.
    - Do not re-add `process:default`. Least privilege is the point.
    - `src-tauri/gen/schemas` is gitignored, so the test must not read it.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B12 `shell-startup` (wave 1)

<a id="devex-02"></a>

### DEVEX-02: Add a locale-parity test and fill the 30 missing zh-TW keys
- **Type**: i18n
- **Priority**: P2
- **Effort**: S
- **Files**: `tests/i18n/localeParity.test.ts` (new), `src/i18n/locales/zh-TW.json`
- **Problem**:
  - No test enforces the rule that every string exists in all four locales. Flattened key counts:
    - en, zh and ja: 2583 each.
    - **zh-TW: 2555**.
  - zh-TW is missing 30 `settings.*` keys from the Settings/About "tools" panel:
    - Version and install: `currentVersion`, `latestVersion`, `manualInstallCommands`, `installedNotRunnable`,
      `updateAllTools`, `updateAvailableShort`.
    - Tool actions: `toolActionDone`, `toolActionFailed`, `toolActionInstalledNotRunnable`,
      `toolActionPartial`, `toolActionVersionUnchanged(Title)`.
    - Conflicts: `toolConflictDefault`, `toolConflictHint`, `toolConflictNotRunnable`, `toolConflictTitle`.
    - Diagnosis: `toolCheckEnv`, `toolDiagnose`, `toolDiagnoseFailed`, `toolDiagnoseNoConflict`,
      `toolDiagnosing`.
    - Status: `toolInstall`, `toolNotRunnable`, `toolReady`, `toolUpdate`.
    - Upgrade: `toolUpgradeConfirmBtn`, `toolUpgradeConfirmHint`, `toolUpgradeConfirmTitle`,
      `toolUpgradeUnanchoredHint`, `toolUpgradeWillRun`.
  - These keys are used, for example `src/components/settings/ToolUpgradeConfirmDialog.tsx:48`.
  - `src/i18n/index.ts` sets no `load` option, so i18next's default `load: "all"` resolves `zh-TW` →
    `["zh-TW", "zh", "en"]`. zh-TW users therefore see **Simplified Chinese** in that panel, which is a
    cosmetic gap.
  - zh-TW also has 2 extra keys:
    - `settings.oneClickInstall`: unused; only `oneClickInstallHint` is referenced.
    - `providerForm.partnerPromotion.aicoding`: sponsor namespace; do not touch.
  - A strict test is viable today: 0 placeholder mismatches, 0 duplicate keys, 0 non-string leaves and no plural
    keys.
- **Proposed solution**:
  1. Add `tests/i18n/localeParity.test.ts` (`// @vitest-environment node`):
     - Load the four JSON files with `node:fs` and `path.resolve(__dirname, "../../src/i18n/locales")`, following
       `tests/components/SelectContentScroll.test.ts`, and flatten them to dotted keys.
     - **Plural normalisation**: map a key ending in `_(zero|one|two|few|many|other)` to its base key. en-only
       `_one` variants must stay legal for the planned English-plural follow-up (FEUX review).
     - For each non-en locale, check:
       - (a) No base keys missing compared with en.
       - (b) No extra base keys compared with en, except under `providerForm.partnerPromotion.*`.
       - (c) Every leaf is a string.
       - (d) For each base key, the set of `{{name}}` placeholders (with any `, format` part removed) equals
         en's. Take the union over plural variants.
     - Collect every problem as `"<locale>: <key>: <reason>"` and assert once:
       `expect(problems).toEqual([])`.
  2. In `zh-TW.json`:
     - Add the 30 keys in Traditional Chinese with Taiwan wording, converted from the zh strings (for example
       `手动安装命令` → `手動安裝命令`). Insert each next to its zh siblings so the key order matches zh.
     - Delete `settings.oneClickInstall`.
- **Acceptance criteria**:
  - The parity test passes.
  - Deleting any key from any locale makes it fail and name the locale and key.
  - Changing a `{{var}}` in one locale also makes it fail.
  - Nothing under `providerForm.partnerPromotion` changes.
  - `pnpm format:check` passes.
- **Test plan**:
  - Run `pnpm vitest run tests/i18n/localeParity.test.ts`.
  - Then run `pnpm test:unit` and `pnpm format:check`.
- **Risks / compat**:
  - Only locale JSON changes.
  - After merge, any branch from another area that forgot a locale will fail this test. That is intended.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 reproduced every count. It refuted the "zh-TW users see English" claim: i18next returns the zh
    string. So P1→P2.
  - Added plural-suffix normalisation, as the FEUX review asked.
  - Keep the flatten helper **inline** in this file, not in a shared module. DEVEX-03 can then be implemented in
    parallel without a conflict. Dedupe later if wanted.
  - FEUX-01 adds its own `tests/i18n/dynamicKeys.test.ts`. Do not merge the two files.
  - Do not edit sponsor text, and keep the zh-TW-only `aicoding` orphan.
  - Translations must be real Traditional Chinese, not copies of the zh strings.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B20 `devex-i18n` (wave 1)

<a id="devex-03"></a>

### DEVEX-03: Fail CI on `t("…")` keys missing from en.json and add the 10 missing keys
- **Type**: i18n
- **Priority**: P1
- **Effort**: S
- **Files**: `tests/i18n/usedKeys.test.ts` (new), `src/i18n/locales/{en,zh,zh-TW,ja}.json`
- **Problem**:
  - A scan of the 2456 literal `t("…")` / `i18n.t("…")` calls in `src/` (1893 unique keys) finds exactly 10 keys
    that exist in **no** locale.
  - Each call has a Chinese `defaultValue`, so en users (hierarchy `[en]`) and ja users (`[ja, en]`) see Chinese:
    - `src/hooks/useProxyStatus.ts:72` `proxy.server.stopped`
    - `src/hooks/useProxyStatus.ts:84` `proxy.server.stopFailed`. It passes `detail`, with default
      `` `停止代理服务失败: ${detail}` ``.
    - `src/components/usage/RequestLogTable.tsx:280` and `src/components/usage/RequestDetailPanel.tsx:289`
      `usage.unpriced`
    - `src/components/proxy/FailoverToggle.tsx:46` `failover.tooltip.takeoverRequired`. It passes `app`.
    - `src/components/proxy/ClaudeDesktopRouteToggle.tsx:45` `claudeDesktop.route.stopBlockedByTakeover`
    - `src/hooks/useProviderActions.ts:218` `notifications.proxyReasonClaudeDesktop`
    - `src/App.tsx:757` `provider.duplicateLiveIdsLoadFailed`
    - `src/components/providers/forms/ProviderForm.tsx:1071,1100,1126` `providerForm.providerKeyStatusLoading`
    - `src/components/providers/forms/GrokBuildProviderForm.tsx:304` `providerForm.requiredFields`
    - `src/components/providers/forms/hooks/useCodexCommonConfig.ts:324` `codexConfig.noCommonConfigToApply`
  - `tests/setupTests.ts:12-21` initialises i18n with empty resources, so component tests cannot catch missing
    keys.
- **Proposed solution**:
  1. Add `tests/i18n/usedKeys.test.ts` (node env):
     - Walk `src/**/*.{ts,tsx}`, skipping `*.test.*`.
     - Extract keys with `/(?<![\w.$])(?:t|i18n\.t|i18next\.t)\(\s*["']([^"'\n]+)["']/g`, plus `labelKey: "…"`
       literals (e.g. `src/components/providers/HealthStatusIndicator.tsx:15`).
     - Assert that each key resolves to a **string leaf** in the flattened `en.json`. Report misses as
       `file:line key` in one aggregated assertion.
     - Template-literal keys are out of scope here; FEUX-01 covers the `usage.appFilter.*` and `apps.*` families.
  2. In the same file, check every `partnerPromotionKey: "…"` value in `src/config/*.ts`:
     - It must exist as `providerForm.partnerPromotion.<key>` in all four locales.
     - Exempt an explicit allow-list `["google-official"]`, with a comment. That value
       (`src/config/geminiProviderPresets.ts:45`) is an OAuth-mode flag read by `GeminiFormFields.tsx:107-108`,
       not promotion text.
     - There are 37 distinct values today, and the other 36 resolve in all four locales.
  3. Add the 10 keys to en, zh, zh-TW and ja, next to their siblings:
     - zh: the existing Chinese default.
     - zh-TW: Traditional Chinese.
     - en: the wording suggested in FEUX.final (FEUX-01 review notes), which matches the existing "routing
       service" terminology.
     - ja: a real translation.
     - Use i18next placeholders, never JS template text: `failover.tooltip.takeoverRequired` uses `{{app}}` and
       `proxy.server.stopFailed` uses `{{detail}}`.
     - Leave the `defaultValue`s in the code unchanged.
- **Acceptance criteria**:
  - The test passes.
  - Removing any of the 10 keys from en makes it fail and name `file:line`.
  - Adding a preset with a new `partnerPromotionKey` and no locale entry makes it fail.
  - DEVEX-02's parity test, if present, still passes: all four locales have the same keys and placeholder sets.
- **Test plan**:
  - Run `pnpm vitest run tests/i18n`, then `pnpm test:unit` and `pnpm format:check`.
  - Negative check: temporarily add `t("nope.missing")` to a component and confirm the test fails.
- **Risks / compat**:
  - The static regex can miss unusual call shapes. The current tree produces zero false positives.
  - Changes are additive JSON keys only.
- **Depends on**: none. Preferably land after DEVEX-02 to reduce conflicts in `zh-TW.json`.
- **Review notes**:
  - Skeptic 1 confirmed all 10 keys and found the third `ProviderForm.tsx` site (:1126). It also showed that the
    proposed partner-key assertion fails on today's tree: there are 37 values, not 36, and `google-official`
    exists in no locale. Fixed with an explicit allow-list.
  - Do **not** add sponsor text for `google-official`, and do not edit anything under
    `providerForm.partnerPromotion`.
  - Placeholders must be `{{app}}` and `{{detail}}`, or DEVEX-02's placeholder check fails.
  - Cross-area: FEARCH-11 parts 1 and 4 (same keys, narrower guard) are duplicates. This ticket owns them, and
    FEARCH-11 should keep only its zod-message and dead-schema parts.
  - Keep the flatten helper inline (see DEVEX-02).
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B20 `devex-i18n` (wave 1)

<a id="devex-04"></a>

### DEVEX-04: Stop building unused `staticlib`/`cdylib` artifacts (about 1.85 GB per debug build)
- **Type**: perf
- **Priority**: P2
- **Effort**: S
- **Files**: `src-tauri/Cargo.toml`
- **Problem**:
  - `src-tauri/Cargo.toml:15` `crate-type = ["staticlib", "cdylib", "rlib"]` is the Tauri mobile template
    default.
  - The app is desktop-only:
    - `src-tauri/gen/` contains only `schemas`.
    - `lib.rs:226` is the only `cfg(mobile)` hook.
    - `main.rs` and `src-tauri/tests/*.rs` need only the rlib.
  - Every build and test links two unused artifacts. In this container's debug build:
    - `libcc_switch_lib.a`: 1.45 GB
    - `libcc_switch_lib.so`: 407 MB
    - `libcc_switch_lib.rlib`: 567 MB
  - CI caches `src-tauri/target` on 3 OSes (`.github/workflows/ci.yml:84-92`).
  - In release builds (`lto = "thin"`, `codegen-units = 1`), the cdylib adds another full LTO link.
- **Proposed solution**:
  - Set `crate-type = ["rlib"]` and keep `name = "cc_switch_lib"`.
  - Add a comment: `# Desktop only. Mobile targets need "staticlib" and "cdylib" re-added.`
- **Acceptance criteria**:
  - `cargo metadata --no-deps --format-version 1 --manifest-path src-tauri/Cargo.toml` reports
    `crate_types == ["rlib"]` for target `cc_switch_lib`.
  - `cargo build`, `cargo clippy --all-targets -- -D warnings` and `cargo test` succeed.
- **Test plan**:
  - Run the `cargo metadata` check (pipe it through `python3 -c` or `jq`).
  - Run `cargo build --manifest-path src-tauri/Cargo.toml`, then `cargo test`.
  - Optionally, `cargo build -v` shows no `--crate-type staticlib` or `--crate-type cdylib` for `cc_switch_lib`.
- **Risks / compat**:
  - Re-adding mobile support later needs this line restored (the comment says so). No runtime change.
  - Whether tauri-cli inspects `crate-type` on desktop could not be verified offline. No such check is known
    outside `tauri android|ios`, and the release CI matrix is the final check.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the facts and sizes.
  - Dropped the optional `[profile.dev] debug = "line-tables-only"` / `package."*" debug = false` change. It
    degrades local debugging for every contributor, so it is a policy choice for a separate ticket.
  - The acceptance check no longer relies on files being absent from `target/`. The batch uses a **shared**
    `CARGO_TARGET_DIR`, where the old `.a`/`.so` files remain, and other worktrees on the old `Cargo.toml` will
    keep rebuilding them.
  - Do not delete them from the shared target during the batch.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B20 `devex-i18n` (wave 1)

<a id="devex-08"></a>

### DEVEX-08: Pin Node and pnpm in one place, move CI off EOL Node 20, and build the renderer in CI
- **Type**: devex
- **Priority**: P2
- **Effort**: S
- **Files**: `package.json`, `.node-version`, `.github/workflows/ci.yml`, `.github/workflows/release.yml`
- **Problem**:
  - `.node-version` says `22.12.0`, but CI and release use `node-version: "20"` (`ci.yml:24`, `release.yml:38`).
    - Node 20 reached end-of-life on 2026-04-30.
    - Vite 7 requires `"node": "^20.19.0 || >=22.12.0"`.
  - pnpm `10.12.3` is hard-coded three times (`ci.yml:29`, `release.yml:89`, `release.yml:98`).
  - `package.json` has no `packageManager` or `engines` field.
  - The CI frontend job never runs `vite build` (`ci.yml:44-54`). A Rollup-only failure would first appear inside
    the 5-OS release matrix at tag time.
- **Proposed solution**:
  1. In `package.json`, add `"packageManager": "pnpm@10.12.3"` (the version CI uses today) and
     `"engines": { "node": "^20.19.0 || >=22.12.0" }`.
  2. Bump `.node-version` to a current Node 22 LTS patch, **at least 22.14.0**. Using the container's
     `node --version` is fine if it is 22.x.
  3. In both workflows:
     - Use `actions/setup-node@v6` with `node-version-file: .node-version`.
     - Remove `version:` from `pnpm/action-setup`, so it reads `packageManager`. The action errors if both are
       set and differ.
     - In the Windows ARM64 step (`release.yml:92-100`), replace `corepack prepare pnpm@10.12.3 --activate` with
       `corepack enable` and `corepack install` (which reads `packageManager`), then keep `pnpm --version`.
  4. Add a `Build renderer` step to the CI frontend job after the unit tests: `run: pnpm build:renderer`.
- **Acceptance criteria**:
  - `grep -nE 'node-version: *"?[0-9]|10\.12\.3' .github/workflows/*.yml` finds nothing.
  - `.node-version` is ≥ 22.14.0.
  - `pnpm --version` inside the repo prints `10.12.3`, via pnpm's auto-switch.
  - `pnpm build:renderer` succeeds locally.
  - Both workflows parse as YAML.
- **Test plan**:
  - Run `pnpm --version` and `pnpm build:renderer`.
  - Run the YAML parse from DEVEX-06 and the grep above.
- **Risks / compat**:
  - pnpm 10 auto-downloads the `packageManager` version on first use (`manage-package-manager-versions`). The
    registry is reachable here.
  - No runtime change.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 confirmed the facts and flagged a likely regression in the original plan. `node-version-file`
    would install exactly Node 22.12.0, whose bundled corepack predates the npm signing-key rotation (fixed in
    corepack 0.31, shipped with Node ≥ 22.14). The Windows ARM64 leg, which uses corepack, would then fail with
    "Cannot find matching keyid". Bumping `.node-version` fixes this and also picks up the 2025–2026 security
    releases.
  - Dropped the `@types/node ^22` bump. It needs an install and is unrelated.
  - If pnpm's auto-switch download fails in the implementation environment, stop and report. Do not remove the
    `packageManager` field to work around it.
  - `vite build` writes `dist/`, which is gitignored.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B20 `devex-i18n` (wave 1)

<a id="devex-12"></a>

### DEVEX-12: Gate releases on version consistency and drop work the release never uses
- **Type**: devex
- **Priority**: P2
- **Effort**: S
- **Files**: `tests/config/versionConsistency.test.ts` (new), `.github/workflows/release.yml`
- **Problem**:
  - The app version lives in 4 places that must agree. Release commit `c154d30` bumped them all by hand, and
    nothing checks them:
    - `package.json:3`
    - `src-tauri/Cargo.toml:3`
    - `src-tauri/tauri.conf.json:4` (the source of the installer and updater version)
    - the `cc-switch` entry in `src-tauri/Cargo.lock` (:760-761)
  - The release builds whatever is on the tag, but `latest.json`'s `version` comes from the tag
    (`release.yml:663`). A mismatch ships binaries whose own version differs from the manifest, which causes
    update loops.
  - `release.yml:69-70` apt-installs `flatpak` and `flatpak-builder` on both Linux runners, and no step uses
    them.
  - The Windows x64 build is wasteful:
    - It runs a bare `pnpm tauri build` (`:270`), and `tauri.conf.json:38` has `"targets": "all"`, so NSIS
      installers are built and signed.
    - Only `*.msi` is then collected (`:452-475`).
    - ARM64 already passes `--bundles msi` (`:268`). The portable exe is still produced with `--bundles msi`.
- **Proposed solution**:
  1. Add `tests/config/versionConsistency.test.ts` (node env):
     - Parse `Cargo.toml` and `Cargo.lock` with the existing dependency `smol-toml`, and the two JSON files with
       `JSON.parse`.
     - Assert that `package.version`, `[package].version`, `tauri.conf.json.version` and the `cc-switch` lock
       entry are equal and valid semver.
  2. Add a `verify-version` job to `release.yml` (`ubuntu-22.04`, checkout only). In bash with
     `set -euo pipefail`, compare `${GITHUB_REF_NAME#v}` with:
     - `node -p "require('./package.json').version"`
     - `node -p "require('./src-tauri/tauri.conf.json').version"`
     - the first `^version = "…"` in `src-tauri/Cargo.toml`

     Fail with a clear message on any mismatch. Set `needs: verify-version` on `release`.
  3. Remove `flatpak` and `flatpak-builder` from the apt list. Change the Windows x64 build to
     `pnpm tauri build --bundles msi`.
- **Acceptance criteria**:
  - The test passes today (all values are `3.17.0`) and fails if any one file is bumped alone.
  - `release.yml` parses as YAML and `release` has `needs: verify-version`.
  - `grep -n "flatpak" .github/workflows/release.yml` finds nothing.
  - `grep -nE "pnpm tauri build$" .github/workflows/release.yml` finds nothing.
- **Test plan**:
  - Run `pnpm vitest run tests/config/versionConsistency.test.ts`.
  - Negative check: set `tauri.conf.json` to 3.17.1 locally, confirm the failure, then revert.
  - YAML-parse `release.yml`.
- **Risks / compat**:
  - If an NSIS installer is ever wanted, add `nsis` explicitly.
  - Nobody can be using NSIS builds today, because they are never uploaded.
- **Depends on**: none
- **Review notes**:
  - Skeptic 2 confirmed everything, including that `node -p` works under `"type": "module"`.
  - Small clarifications only:
    - Use `smol-toml` instead of regex in the test.
    - The verify job also checks `Cargo.toml`.
    - Compare the full string after `v`, so a future `-beta.N` tag must match exactly.
  - Follow-up, not in scope: macOS also builds a Tauri DMG that is thrown away in favour of `create-dmg`
    (`:245`, `:322-347`). `--bundles app` would skip it, but that needs a macOS run to verify.
  - This ticket is first in the `release.yml` chain.
- **Verdict**: ACCEPT
- **Batch**: B20 `devex-i18n` (wave 1)

