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
    // Agent/git worktrees live under .claude/ and must not be collected.
    exclude: [...configDefaults.exclude, "**/.claude/**"],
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
      // QA-06: thresholds sit slightly below the measured baseline
      // (lines/statements 56.7%, branches 72.3%, functions 49.9%) so a
      // regression fails CI. Ratchet them up as coverage improves.
      thresholds: {
        lines: 56,
        statements: 56,
        functions: 49,
        branches: 71,
      },
    },
  },
});
