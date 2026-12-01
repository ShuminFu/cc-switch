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
    // Heavy form tests can exceed the 5 s default under coverage on CI.
    testTimeout: 15000,
    // Agent/git worktrees live under .claude/ and must not be collected.
    exclude: [
      ...configDefaults.exclude,
      "**/.claude/**",
      // integrations/vscode has its own package and node:test suite (PL-03).
      "integrations/**",
      // DX-04: WebdriverIO specs run with wdio, not vitest.
      "tests/e2e-desktop/**",
      "tests/visual/**",
    ],
    coverage: {
      provider: "v8",
      reporter: ["text-summary", "lcov", "json-summary", "html"],
      reportsDirectory: "./coverage",
      include: ["src/**/*.{ts,tsx}"],
      exclude: [
        "src/**/*.d.ts",
        "src/**/*.test.{ts,tsx}",
        "src/types/generated/**",
        "src/i18n/locales/**",
        "src/main.tsx",
      ],
      // NX-07: thresholds sit just below the measured numbers
      // (lines/statements 70.6%, branches 77.2%, functions 70.0%). CI also
      // fails a PR that drops more than 0.5 points below main's baseline
      // (scripts/check-coverage-baseline.mjs). Ratchet up as coverage grows.
      thresholds: {
        lines: 70,
        statements: 70,
        functions: 65,
        branches: 75,
      },
    },
  },
});
