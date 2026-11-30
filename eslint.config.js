// ESLint flat config (QA-01).
// Correctness rules and `no-explicit-any` (FE-12) are errors; style/a11y
// findings are warnings so they can be burned down incrementally (FE-08).
import js from "@eslint/js";
import globals from "globals";
import tseslint from "typescript-eslint";
import reactHooks from "eslint-plugin-react-hooks";
import jsxA11y from "eslint-plugin-jsx-a11y";

export default tseslint.config(
  {
    ignores: [
      "dist/**",
      "src-tauri/**",
      "src/types/generated/**",
      "node_modules/**",
    ],
  },
  js.configs.recommended,
  ...tseslint.configs.recommended,
  {
    files: ["src/**/*.{ts,tsx}", "tests/**/*.{ts,tsx}"],
    languageOptions: {
      ecmaVersion: 2022,
      sourceType: "module",
      globals: { ...globals.browser, ...globals.node },
    },
    plugins: {
      "react-hooks": reactHooks,
      "jsx-a11y": jsxA11y,
    },
    rules: {
      "react-hooks/rules-of-hooks": "error",
      "react-hooks/exhaustive-deps": "warn",
      ...Object.fromEntries(
        Object.keys(jsxA11y.configs.recommended.rules).map((rule) => [
          rule,
          "warn",
        ]),
      ),
      // Control characters are stripped on purpose in a few sanitizers.
      "no-control-regex": "off",
      // deprecated in favour of label-has-associated-control
      "jsx-a11y/label-has-for": "off",
      // FE-12: use `unknown` / JSON value types instead. The few justified
      // escapes carry an inline eslint-disable with the reason.
      "@typescript-eslint/no-explicit-any": "error",
      "@typescript-eslint/no-unused-vars": [
        "error",
        {
          argsIgnorePattern: "^_",
          varsIgnorePattern: "^_",
          caughtErrors: "none",
          ignoreRestSiblings: true,
        },
      ],
      // FE-04: every Tauri command goes through src/lib/tauri.ts.
      "no-restricted-imports": [
        "error",
        {
          paths: [
            {
              name: "@tauri-apps/api/core",
              importNames: ["invoke"],
              message: 'Import { invoke } from "@/lib/tauri" instead.',
            },
          ],
        },
      ],
    },
  },
  {
    files: ["src/lib/tauri.ts", "tests/**/*.{ts,tsx}"],
    rules: { "no-restricted-imports": "off" },
  },
  {
    files: ["tests/**/*.{ts,tsx}"],
    rules: { "@typescript-eslint/no-explicit-any": "off" },
  },
  {
    // Temporary: these files are being reworked by separate tickets (the
    // ProviderForm split and the preset catalog typing) and still hold 4
    // `any`s between them. Drop this override once those land.
    files: [
      "src/components/providers/forms/ProviderForm.tsx",
      "src/config/codexProviderPresets.ts",
    ],
    rules: { "@typescript-eslint/no-explicit-any": "warn" },
  },
);
