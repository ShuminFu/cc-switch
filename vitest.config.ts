import path from "node:path";
import { configDefaults, defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  resolve: {
    alias: {
      "@": path.resolve(__dirname, "./src"),
    },
  },
  test: {
    // Heavy form tests (CodeMirror) exceed the 5 s default on shared CI
    // runners under coverage instrumentation.
    testTimeout: 20000,
    environment: "jsdom",
    setupFiles: ["./tests/setupGlobals.ts", "./tests/setupTests.ts"],
    globals: true,
    // Agent worktrees live under .claude/ and must not be picked up
    exclude: [...configDefaults.exclude, ".claude/**"],
    coverage: {
      provider: "v8",
      reporter: ["text-summary", "lcov"],
      include: ["src/**/*.{ts,tsx}"],
      exclude: ["src/icons/extracted/**", "src/**/*.d.ts", "src/main.tsx"],
      // QA-09 coverage ratchet: `pnpm test:coverage` (CI) fails when coverage
      // drops below these. They are the achieved numbers, rounded down; raise
      // them when coverage goes up, never lower them to land a change.
      thresholds: {
        lines: 80,
        statements: 80,
        branches: 81,
        functions: 65,
        // The riskiest UI (QA-09 list): per-file line floors.
        "src/components/providers/ProviderCard.tsx": { lines: 97 },
        // REF-26: the parts split out of ProviderCard / ProxyPanel / SessionList
        // keep the floors of the file they came from (achieved, rounded down).
        "src/components/providers/ProviderCardBadges.tsx": { lines: 94 },
        "src/components/proxy/ProxyPanelParts.tsx": { lines: 100 },
        "src/components/proxy/useProxyPanelState.ts": { lines: 99 },
        "src/components/sessions/SessionListHeader.tsx": { lines: 99 },
        "src/components/sessions/useSessionListView.ts": { lines: 99 },
        "src/components/providers/ProviderActions.tsx": { lines: 100 },
        "src/components/mcp/McpWizardModal.tsx": { lines: 99 },
        "src/components/DatabaseUpgrade.tsx": { lines: 100 },
        "src/components/usage/UsageHero.tsx": { lines: 69 },
        "src/components/usage/UsageTrendChart.tsx": { lines: 76 },
        "src/components/usage/PricingConfigPanel.tsx": { lines: 98 },
        "src/components/usage/UsageDateRangePicker.tsx": { lines: 98 },
        "src/components/settings/BackupListSection.tsx": { lines: 97 },
        "src/components/settings/HealthCheckPanel.tsx": { lines: 75 },
        "src/components/settings/tools/useToolLifecycle.ts": { lines: 75 },
        "src/components/proxy/ProxyPanel.tsx": { lines: 99 },
        "src/components/profiles/ProfileSwitcher.tsx": { lines: 98 },
        "src/components/sessions/SessionList.tsx": { lines: 98 },
        "src/components/FirstRunNoticeDialog.tsx": { lines: 80 },
        "src/lib/query/failover.ts": { lines: 100 },
        // REF-26: components split after their behaviour was pinned by tests.
        "src/components/DeepLinkImportDialog.tsx": { lines: 95 },
        "src/components/useDeepLinkImport.ts": { lines: 94 },
        "src/components/skills/SkillsPage.tsx": { lines: 92 },
        "src/components/skills/useSkillsPageState.ts": { lines: 93 },
        "src/components/skills/UnifiedSkillsPanel.tsx": { lines: 87 },
        "src/components/skills/SkillsPanelDialogs.tsx": { lines: 80 },
        "src/components/providers/forms/OmoFormFields.tsx": { lines: 96 },
        "src/components/providers/forms/OmoFormParts.tsx": { lines: 97 },
        "src/components/providers/forms/useOmoFormFieldsState.ts": {
          lines: 87,
        },
        "src/components/providers/forms/OpenCodeFormFields.tsx": { lines: 98 },
        "src/components/providers/forms/useOpenCodeFormFieldsState.ts": {
          lines: 93,
        },
        "src/components/providers/forms/ClaudeModelSelector.tsx": { lines: 94 },
        "src/components/providers/forms/useClaudeFormFieldsState.ts": {
          lines: 97,
        },
        "src/components/providers/forms/ClaudeDesktopProviderForm.tsx": {
          lines: 85,
        },
        "src/components/providers/forms/useClaudeDesktopFormState.ts": {
          lines: 82,
        },
        // UX-07 / UX-08 / I18N-05: new files and rewritten panels (achieved).
        "src/components/providers/ProviderBulkActions.tsx": { lines: 100 },
        "src/components/providers/ProviderList.tsx": { lines: 93 },
        "src/components/common/AutoSaveStatus.tsx": { lines: 100 },
        "src/hooks/useAutoSave.ts": { lines: 100 },
        "src/utils/parseIntInRange.ts": { lines: 100 },
        "src/components/usage/ConnectivityCheckConfigPanel.tsx": { lines: 100 },
        "src/components/proxy/AutoFailoverConfigPanel.tsx": { lines: 100 },
        "src/components/settings/GlobalProxySettings.tsx": { lines: 79 },
        "src/components/providers/forms/groupModelsByVendor.ts": {
          lines: 100,
        },
      },
    },
  },
});
