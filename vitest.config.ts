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
    // Integration tests render the whole app; the 5s default is too tight on
    // loaded CI runners and makes them flaky.
    testTimeout: 15000,
    // Never pick up test copies from nested git worktrees (e.g. .claude/worktrees).
    exclude: [...configDefaults.exclude, ".claude/**"],
    setupFiles: ["./tests/setupGlobals.ts", "./tests/setupTests.ts"],
    globals: true,
    coverage: {
      reporter: ["text", "lcov"],
    },
  },
});
