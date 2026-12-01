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
        lines: 74,
        statements: 74,
        branches: 79,
        functions: 59,
        // The riskiest UI (QA-09 list): per-file line floors.
        "src/components/providers/ProviderCard.tsx": { lines: 97 },
        "src/components/providers/ProviderActions.tsx": { lines: 100 },
        "src/components/mcp/McpWizardModal.tsx": { lines: 99 },
        "src/components/DatabaseUpgrade.tsx": { lines: 100 },
        "src/components/usage/UsageHero.tsx": { lines: 69 },
        "src/components/usage/UsageTrendChart.tsx": { lines: 76 },
        "src/components/usage/PricingConfigPanel.tsx": { lines: 97 },
        "src/components/usage/UsageDateRangePicker.tsx": { lines: 98 },
        "src/components/settings/BackupListSection.tsx": { lines: 97 },
        "src/components/settings/HealthCheckPanel.tsx": { lines: 75 },
        "src/components/settings/tools/useToolLifecycle.ts": { lines: 75 },
        "src/components/proxy/ProxyPanel.tsx": { lines: 99 },
        "src/components/profiles/ProfileSwitcher.tsx": { lines: 98 },
        "src/components/sessions/SessionList.tsx": { lines: 98 },
        "src/components/FirstRunNoticeDialog.tsx": { lines: 80 },
        "src/lib/query/failover.ts": { lines: 100 },
      },
    },
  },
});
