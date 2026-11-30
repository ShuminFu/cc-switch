// ESLint flat config (INFRA-01)
//
// Errors: correctness rules that must never regress (hooks rules, raw Tauri
// invoke outside the API layer). Everything else starts as a warning so the
// existing codebase passes; ratchet warnings down over time.
import js from "@eslint/js";
import tseslint from "typescript-eslint";
import reactHooks from "eslint-plugin-react-hooks";
import jsxA11y from "eslint-plugin-jsx-a11y";
import globals from "globals";

export default tseslint.config(
  {
    ignores: [
      "dist/**",
      "src-tauri/**",
      "node_modules/**",
      "src/icons/extracted/**",
      "coverage/**",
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
      // a11y 推荐规则全部降级为 warn；推荐配置中本就关闭的规则（含已废弃的
      // label-has-for，由 label-has-associated-control 取代）保持关闭（DEP-04）
      ...Object.fromEntries(
        Object.entries(jsxA11y.configs.recommended.rules)
          .filter(([, level]) => {
            const severity = Array.isArray(level) ? level[0] : level;
            return severity !== "off" && severity !== 0;
          })
          .map(([rule]) => [rule, "warn"]),
      ),
      "@typescript-eslint/no-explicit-any": "warn",
      "@typescript-eslint/no-unused-vars": [
        "warn",
        { argsIgnorePattern: "^_", varsIgnorePattern: "^_" },
      ],
      "@typescript-eslint/no-empty-object-type": "warn",
      "@typescript-eslint/no-require-imports": "warn",
      "@typescript-eslint/ban-ts-comment": "warn",
      "@typescript-eslint/no-unused-expressions": "warn",
      "no-empty": "warn",
      "no-useless-escape": "warn",
      "no-control-regex": "warn",
      "prefer-const": "warn",
      "no-case-declarations": "warn",
      "no-prototype-builtins": "warn",
      "no-async-promise-executor": "warn",
      "no-fallthrough": "warn",
      "no-misleading-character-class": "warn",
      "no-useless-catch": "warn",
      "no-cond-assign": "warn",
      "no-irregular-whitespace": "warn",
      "no-empty-pattern": "warn",
      "@typescript-eslint/no-this-alias": "warn",
      "@typescript-eslint/no-unsafe-function-type": "warn",
    },
  },
  {
    // Components must go through src/lib/api (typed wrappers) instead of
    // calling Tauri commands directly (REF-03).
    files: ["src/**/*.{ts,tsx}"],
    ignores: ["src/lib/api/**", "src/main.tsx", "src/lib/updater.ts"],
    rules: {
      // 违规已清零（REF-03），升级为 error 防止回退
      "no-restricted-imports": [
        "error",
        {
          paths: [
            {
              name: "@tauri-apps/api/core",
              importNames: ["invoke"],
              message:
                "Call Tauri commands through src/lib/api/* instead of raw invoke().",
            },
          ],
        },
      ],
    },
  },
  {
    files: ["tests/**/*.{ts,tsx}"],
    rules: {
      "@typescript-eslint/no-explicit-any": "off",
      "no-restricted-imports": "off",
    },
  },
);
