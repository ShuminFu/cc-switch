// ESLint flat config (QA-01).
// Correctness rules and `no-explicit-any` (FE-12) are errors; style/a11y
// findings are warnings, but `pnpm lint` runs with `--max-warnings 0` (NX-06)
// so any new warning fails CI too.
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
      // DX-04: standalone WebdriverIO package with its own tsconfig/deps.
      "tests/e2e-desktop/**",
      "tests/visual/**",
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
      // Every jsx-a11y recommended rule is on (including the ones the preset
      // leaves off), with the preset's own options. Warnings are fatal in CI
      // (`--max-warnings 0`, NX-06). Options matter: e.g. <input>/<textarea>
      // labels are checked by label-has-associated-control (which understands
      // wrapping <label>s) rather than control-has-associated-label.
      ...Object.fromEntries(
        Object.entries(jsxA11y.configs.recommended.rules).map(
          ([rule, value]) => [
            rule,
            Array.isArray(value) ? ["warn", ...value.slice(1)] : "warn",
          ],
        ),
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
            {
              // NX-05: commands go through the generated typed wrappers.
              name: "@/lib/tauri",
              importNames: ["invoke"],
              message:
                'Call the typed wrapper from "@/types/generated/commands" instead (add the command to src-tauri/src/ipc_bindings.rs).',
            },
            {
              // DX-09: error toasts show the backend error code.
              name: "sonner",
              importNames: ["toast"],
              message: 'Import { toast } from "@/lib/toast" instead.',
            },
          ],
        },
      ],
    },
  },
  {
    // NX-05: no raw `invoke("command")` calls outside src/lib/tauri.ts and
    // the generated bindings (which ESLint ignores).
    files: ["src/**/*.{ts,tsx}"],
    ignores: ["src/lib/tauri.ts", "src/**/*.test.{ts,tsx}"],
    rules: {
      "no-restricted-syntax": [
        "error",
        {
          selector:
            "CallExpression[callee.name='invoke'][arguments.0.type=/^(Literal|TemplateLiteral)$/]",
          message:
            'Use the typed wrapper from "@/types/generated/commands" instead of a raw invoke("…") call.',
        },
      ],
    },
  },
  {
    files: ["src/lib/tauri.ts", "src/lib/toast.tsx", "tests/**/*.{ts,tsx}"],
    rules: { "no-restricted-imports": "off" },
  },
  {
    files: ["tests/**/*.{ts,tsx}"],
    rules: { "@typescript-eslint/no-explicit-any": "off" },
  },
);
