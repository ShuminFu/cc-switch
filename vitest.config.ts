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
    // Local agent worktrees live under .claude/ and must not be collected.
    // e2e/ is the tauri-driver suite (pnpm test:e2e), not a vitest suite.
    exclude: [...configDefaults.exclude, ".claude/**", "e2e/**"],
    coverage: {
      reporter: ["text", "lcov"],
    },
  },
});
