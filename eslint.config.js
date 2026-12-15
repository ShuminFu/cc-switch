import js from "@eslint/js";
import globals from "globals";
import reactHooks from "eslint-plugin-react-hooks";
import tseslint from "typescript-eslint";

export default tseslint.config(
  {
    ignores: [
      "dist/**",
      "coverage/**",
      "node_modules/**",
      "src-tauri/**",
      "scripts/**",
      "flatpak/**",
    ],
  },
  {
    files: ["src/**/*.{ts,tsx}", "tests/**/*.{ts,tsx}", "*.config.ts"],
    extends: [js.configs.recommended, ...tseslint.configs.recommended],
    languageOptions: {
      ecmaVersion: 2022,
      sourceType: "module",
      globals: { ...globals.browser, ...globals.node },
    },
    plugins: { "react-hooks": reactHooks },
    rules: {
      // react-hooks/rules-of-hooks is an error, exhaustive-deps a warning.
      ...reactHooks.configs.recommended.rules,
      // Baseline: the codebase has ~230 explicit `any`s. Re-enable once they
      // are burned down.
      "@typescript-eslint/no-explicit-any": "off",
      // tsc (noUnusedLocals/noUnusedParameters) already reports unused code;
      // here only flag what tsc misses, and allow the `_name` convention.
      "@typescript-eslint/no-unused-vars": [
        "error",
        {
          argsIgnorePattern: "^_",
          varsIgnorePattern: "^_",
          caughtErrors: "none",
          ignoreRestSiblings: true,
        },
      ],
      "no-empty": ["error", { allowEmptyCatch: true }],
      "no-empty-pattern": ["error", { allowObjectPatternsAsParameters: true }],
    },
  },
  {
    // A raw Enter check also fires on the Enter that commits an IME candidate
    // (CJK input), submitting a half-typed value (CCS-277).
    files: ["src/components/**/*.{ts,tsx}"],
    rules: {
      "no-restricted-syntax": [
        "error",
        {
          selector:
            "BinaryExpression > Literal[value='Enter'], SwitchCase > Literal[value='Enter']",
          message:
            'Use isSubmitEnter(event) from "@/utils/domUtils" so Enter during IME composition does not submit.',
        },
      ],
    },
  },
);
