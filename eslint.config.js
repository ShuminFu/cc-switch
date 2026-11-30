// ESLint flat config (CCS-131).
//
// Goals:
// - `react-hooks/rules-of-hooks` is an error from day one.
// - `jsx-a11y` recommended rules are enforced (CCS-127).
// - Raw `invoke` from `@tauri-apps/api/core` is only allowed inside
//   `src/lib/api/commands.ts` (typedInvoke); everything else goes through
//   the typed command map (CCS-214).
// - No warnings are baselined: hooks deps, `any` and unused vars are errors.
import js from "@eslint/js";
import tseslint from "typescript-eslint";
import reactHooks from "eslint-plugin-react-hooks";
import jsxA11y from "eslint-plugin-jsx-a11y";
import globals from "globals";

const RAW_INVOKE_MESSAGE =
  "Call Tauri commands through typedInvoke (src/lib/api/commands.ts) instead of importing `invoke` directly.";

export default tseslint.config(
  {
    ignores: ["dist/**", "src-tauri/**", "node_modules/**", "**/*.d.ts"],
  },
  js.configs.recommended,
  ...tseslint.configs.recommended,
  jsxA11y.flatConfigs.recommended,
  {
    files: ["src/**/*.{ts,tsx}"],
    languageOptions: {
      ecmaVersion: 2022,
      sourceType: "module",
      globals: { ...globals.browser },
    },
    plugins: {
      "react-hooks": reactHooks,
    },
    rules: {
      "react-hooks/rules-of-hooks": "error",
      "react-hooks/exhaustive-deps": "error",

      // CCS-214: `any` eliminated; keep it that way.
      "@typescript-eslint/no-explicit-any": "error",
      "@typescript-eslint/no-unused-vars": [
        "error",
        {
          argsIgnorePattern: "^_",
          varsIgnorePattern: "^_",
          ignoreRestSiblings: true,
        },
      ],
      "@typescript-eslint/no-empty-object-type": "off",
      "no-empty": ["error", { allowEmptyCatch: true }],
      "no-useless-escape": "error",
      "prefer-const": "error",

      // CCS-126: navigator.clipboard fails in the Linux webview
      "no-restricted-properties": [
        "error",
        {
          object: "navigator",
          property: "clipboard",
          message: "Use copyText from @/lib/clipboard instead.",
        },
      ],
      // CCS-121: query keys must come from src/lib/query/keys.ts
      // CCS-127: icon-only buttons need an accessible name
      "no-restricted-syntax": [
        "error",
        {
          selector:
            "JSXOpeningElement[name.name='Button']:has(JSXAttribute[name.name='size'][value.value=/^icon/]):not(:has(JSXAttribute[name.name=/^(aria-label|aria-labelledby|title)$/])):not(:has(JSXSpreadAttribute))",
          message:
            'Icon-only <Button size="icon"> needs an aria-label (or title) for screen readers.',
        },
        {
          selector: "Property[key.name='queryKey'] > ArrayExpression",
          message:
            "Use a key from queryKeys (src/lib/query/keys.ts) instead of a raw array literal.",
        },
        {
          selector:
            "CallExpression[callee.property.name=/^(setQueryData|getQueryData|setQueriesData|getQueriesData)$/] > ArrayExpression.arguments:first-child",
          message:
            "Use a key from queryKeys (src/lib/query/keys.ts) instead of a raw array literal.",
        },
        // CCS-528: never write a (possibly stale) cached settings snapshot back
        {
          selector:
            "CallExpression[callee.object.name='settingsApi'][callee.property.name='save'] > ObjectExpression > SpreadElement",
          message:
            "Do not spread a settings object into settingsApi.save(); use settingsApi.patch({ key: value }) or useAcknowledgeFlag(key).",
        },
      ],
      // autoFocus is only used on inputs revealed by an explicit user action
      // (inline rename, search toggles); allow it on component props.
      "jsx-a11y/no-autofocus": ["error", { ignoreNonDOM: true }],
      "no-restricted-imports": [
        "error",
        {
          paths: [
            {
              name: "@tauri-apps/api/core",
              importNames: ["invoke"],
              message: RAW_INVOKE_MESSAGE,
            },
          ],
        },
      ],
    },
  },
  {
    files: ["src/lib/clipboard.ts"],
    rules: {
      "no-restricted-properties": "off",
    },
  },
  {
    files: ["src/lib/api/commands.ts"],
    rules: {
      "no-restricted-imports": "off",
    },
  },
);
