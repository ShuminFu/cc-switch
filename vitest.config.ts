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
    environment: "jsdom",
    setupFiles: ["./tests/setupGlobals.ts", "./tests/setupTests.ts"],
    globals: true,
    // CCS-1402: one per-test budget instead of per-test overrides.
    testTimeout: 15000,
    // CCS-1418: small machines set VITEST_MAX_WORKERS (pnpm gate documents
    // it); vitest refuses maxWorkers below minWorkers, so both are set.
    ...(process.env.VITEST_MAX_WORKERS
      ? {
          maxWorkers: Number(process.env.VITEST_MAX_WORKERS),
          minWorkers: 1,
        }
      : {}),
    // Local agent worktrees live under .claude/ and must not be collected.
    // e2e/ is the tauri-driver suite (pnpm test:e2e), not a vitest suite.
    exclude: [...configDefaults.exclude, ".claude/**", "e2e/**"],
    // CCS-805: `pnpm test:coverage`; json-summary feeds the PR report
    // (scripts/frontend-metrics.mjs).
    coverage: {
      provider: "v8",
      reporter: ["text-summary", "json-summary", "lcov"],
      reportsDirectory: "coverage",
      include: ["src/**/*.{ts,tsx}"],
      exclude: [
        "src/**/*.d.ts",
        "src/**/*.test.{ts,tsx}",
        "src/i18n/locales/**",
      ],
    },
  },
});
