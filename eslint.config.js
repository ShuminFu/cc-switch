// ESLint flat config (QA-01)
//
// Focus: correctness rules that TypeScript cannot catch (hook rules,
// floating promises). Style is handled by Prettier.
import js from "@eslint/js";
import globals from "globals";
import reactHooks from "eslint-plugin-react-hooks";
import jsxA11y from "eslint-plugin-jsx-a11y";
import tseslint from "typescript-eslint";

export default tseslint.config(
  {
    ignores: [
      "dist/**",
      "node_modules/**",
      "src-tauri/**",
      "src/icons/extracted/**",
      "coverage/**",
    ],
  },
  {
    files: ["src/**/*.{ts,tsx}"],
    extends: [
      js.configs.recommended,
      ...tseslint.configs.recommended,
      jsxA11y.flatConfigs.recommended,
    ],
    languageOptions: {
      ecmaVersion: 2022,
      globals: globals.browser,
      parserOptions: {
        projectService: true,
        tsconfigRootDir: import.meta.dirname,
      },
    },
    plugins: {
      "react-hooks": reactHooks,
    },
    rules: {
      "react-hooks/rules-of-hooks": "error",
      "react-hooks/exhaustive-deps": "error",
      "@typescript-eslint/no-floating-promises": [
        "error",
        { ignoreVoid: true, ignoreIIFE: true },
      ],
      "@typescript-eslint/no-explicit-any": "warn",
      "@typescript-eslint/no-unused-vars": [
        "warn",
        {
          argsIgnorePattern: "^_",
          varsIgnorePattern: "^_",
          caughtErrors: "none",
        },
      ],
      "@typescript-eslint/no-empty-object-type": "off",
      "no-empty-pattern": "off",
      // REF-18: query keys come from src/lib/query/keys.ts (or a domain
      // factory such as usageKeys), never inline array literals
      "no-restricted-syntax": [
        "error",
        {
          selector: "Property[key.name='queryKey'] > ArrayExpression",
          message:
            "Use a key from src/lib/query/keys.ts instead of a literal queryKey array.",
        },
        {
          selector:
            "CallExpression[callee.property.name=/^(get|set)Quer(y|ies)Data$|^(get|set)QueryState$/][arguments.0.type='ArrayExpression']",
          message:
            "Use a key from src/lib/query/keys.ts instead of a literal query key array.",
        },
        {
          // A literal key hidden in a const (e.g. `const KEY = ["a"] as const`).
          selector:
            "VariableDeclarator[id.name=/^([A-Z0-9]+_)*KEY$|QueryKey$/] > :matches(ArrayExpression, TSAsExpression[expression.type='ArrayExpression'])",
          message:
            "Use a key from src/lib/query/keys.ts instead of a literal query key array.",
        },
        {
          selector: "VariableDeclarator[id.name=/^queryKey$/] > ArrayExpression",
          message:
            "Use a key from src/lib/query/keys.ts instead of a literal query key array.",
        },
      ],
      // REF-19: log through src/lib/log.ts (levels + backend forwarding)
      "no-console": "error",
      // REF-18: all backend calls go through the typed wrappers in src/lib/api
      "no-restricted-imports": [
        "error",
        {
          paths: [
            {
              name: "@tauri-apps/api/core",
              importNames: ["invoke"],
              message:
                "Call backend commands through src/lib/api/* wrappers instead of raw invoke().",
            },
          ],
        },
      ],
    },
  },
  {
    // Only the API layer calls invoke directly
    files: ["src/lib/api/**"],
    rules: { "no-restricted-imports": "off" },
  },
  {
    // The query-key factory is the one place that spells out key arrays
    files: ["src/lib/query/keys.ts"],
    rules: { "no-restricted-syntax": "off" },
  },
  {
    // REF-19: the logger is the only console sink
    files: ["src/lib/log.ts"],
    rules: { "no-console": "off" },
  },
);
