import path from "node:path";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { codeInspectorPlugin } from "code-inspector-plugin";

export default defineConfig(({ command }) => ({
  root: "src",
  plugins: [
    command === "serve" &&
      codeInspectorPlugin({
        bundler: "vite",
      }),
    react(),
  ].filter(Boolean),
  base: "./",
  build: {
    outDir: "../dist",
    emptyOutDir: true,
  },
  server: {
    port: 3000,
    strictPort: true,
  },
  resolve: {
    alias: {
      "@": path.resolve(__dirname, "./src"),
    },
  },
  clearScreen: false,
  // Tauri 2's own build variables use TAURI_ENV_. A bare "TAURI_" prefix would
  // also expose TAURI_SIGNING_PRIVATE_KEY(_PASSWORD), which the release
  // workflow sets before `pnpm tauri build` runs this build.
  envPrefix: ["VITE_", "TAURI_ENV_"],
}));
