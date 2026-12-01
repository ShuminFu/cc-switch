// DX-03: Vite config for Ladle only (the app keeps using vite.config.ts).
import path from "node:path";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import autoprefixer from "autoprefixer";
import tailwindcss, { type Config } from "tailwindcss";
import { defineConfig } from "vite";

// The app's Tailwind theme, with story files added to the content globs.
const baseTailwind = createRequire(import.meta.url)(
  "../tailwind.config.cjs",
) as Config;

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

export default defineConfig({
  resolve: {
    alias: { "@": path.join(root, "src") },
  },
  css: {
    postcss: {
      plugins: [
        tailwindcss({
          ...baseTailwind,
          content: [
            path.join(root, "src/**/*.{ts,tsx}"),
            path.join(root, "ladle/**/*.tsx"),
            path.join(root, ".ladle/**/*.tsx"),
          ],
        }),
        autoprefixer(),
      ],
    },
  },
});
