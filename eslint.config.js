// ESLint flat config (QA-01)
//
// Focus: correctness rules that TypeScript cannot catch (hook rules,
// floating promises). Style is handled by Prettier.
import js from "@eslint/js";
import globals from "globals";
import reactHooks from "eslint-plugin-react-hooks";
import jsxA11y from "eslint-plugin-jsx-a11y";
import tseslint from "typescript-eslint";

// REF-18: query keys come from src/lib/query/keys.ts (or a domain factory
// such as usageKeys), never inline array literals
const queryKeySelectors = [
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
];

// REF-10: per-app facts are read from src/config/appCapabilities.ts,
// src/config/appTraits.ts or the provider-form adapters, never from
// `appId === "…"` / `appType === "…"` comparisons
const appIdComparisonSelectors = ["appId", "appType"].flatMap((name) =>
  ["left", "right"].flatMap((side) => {
    const other = side === "left" ? "right" : "left";
    const operand = [
      `[${side}.name='${name}']`,
      `[${side}.property.name='${name}']`,
    ];
    return operand.map((match) => ({
      // "all" is a filter sentinel, not an app name
      selector: `BinaryExpression[operator=/^[!=]==?$/]${match}[${other}.type='Literal'][${other}.value!='all']`,
      message: `Read a per-app trait (src/config/appCapabilities.ts, src/config/appTraits.ts or forms/adapters/appTraits.ts) instead of comparing ${name} with an app name.`,
    }));
  }),
);

// I18N-05: format numbers/dates in the UI language (src/lib/locale.ts,
// useAppLocale), never the OS locale, and don't hard-code a collation
const localeSelectors = [
  {
    selector:
      "CallExpression[callee.property.name=/^toLocale(Date|Time)?String$/][arguments.length=0]",
    message:
      "Bare toLocaleString() uses the OS locale; use useAppLocale() / formatNumber / formatDateTime from src/lib/locale.ts.",
  },
  {
    selector:
      "CallExpression[callee.property.name='localeCompare'][arguments.1.type='Literal']",
    message:
      "Don't hard-code a collation locale; use compareStrings() / useAppLocale().compare.",
  },
];

// A11Y-05: an 11 px text floor, and no muted text fainter than /70
const textStylePattern =
  "/text-\\[(?:[0-9]|10)(?:\\.\\d+)?px\\]|text-muted-foreground.(?:[0-6]?[0-9])(?![0-9])/";
const textStyleMessage =
  "A11Y-05: use at least text-[11px], and no text-muted-foreground opacity below /70.";
const textStyleSelectors = [
  { selector: `Literal[value=${textStylePattern}]`, message: textStyleMessage },
  {
    selector: `TemplateElement[value.raw=${textStylePattern}]`,
    message: textStyleMessage,
  },
];

const baseSyntaxSelectors = [
  ...queryKeySelectors,
  ...localeSelectors,
  ...textStyleSelectors,
];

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
      "no-restricted-syntax": ["error", ...baseSyntaxSelectors],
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
    // REF-10: no per-app branching in the provider UI
    // REF-27: nor in the proxy UI, the query layer and the hooks
    files: [
      "src/components/providers/**/*.{ts,tsx}",
      "src/components/proxy/**/*.{ts,tsx}",
      "src/lib/query/**/*.{ts,tsx}",
      "src/hooks/**/*.{ts,tsx}",
    ],
    rules: {
      "no-restricted-syntax": [
        "error",
        ...baseSyntaxSelectors,
        ...appIdComparisonSelectors,
      ],
    },
  },
  {
    // The adapter registry and app-trait tables are where per-app facts live
    files: ["src/components/providers/forms/adapters/**/*.{ts,tsx}"],
    rules: { "no-restricted-syntax": ["error", ...baseSyntaxSelectors] },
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
