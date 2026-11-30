// DX-03: Ladle component workshop (`pnpm ladle`, `pnpm ladle:build`).
// Stories live in ladle/stories/, outside src/, so they never reach the app
// bundle, `tsc` for the app, ESLint (`src tests`) or the size checks; they
// are type-checked on their own by `pnpm ladle:typecheck`.
/** @type {import('@ladle/react').UserConfig} */
export default {
  stories: "ladle/stories/**/*.stories.tsx",
  viteConfig: ".ladle/vite.config.ts",
  outDir: "dist-ladle",
  addons: {
    // The ThemeProvider decorator owns light/dark/high-contrast.
    theme: { enabled: false },
    width: { enabled: true },
    a11y: { enabled: true },
  },
};
