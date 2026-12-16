// ESLint flat config (ESLint 9).
//
// Baseline: rules that the current codebase violates are set to "warn" so
// `pnpm lint` passes today; ratchet them to "error" as the warnings are fixed.
import js from "@eslint/js";
import globals from "globals";
import reactHooks from "eslint-plugin-react-hooks";
import reactRefresh from "eslint-plugin-react-refresh";
import tseslint from "typescript-eslint";

// TEST-21: a committed `it.only` silently skips the rest of the suite in CI,
// so focused tests are an error; disabled tests are also an error (fix or
// delete them).
const testSyntaxRules = [
  {
    selector:
      "CallExpression > MemberExpression.callee[object.name=/^(it|test|describe|suite)$/][property.name='only']",
    message: "Focused test (.only) committed; remove it.",
  },
  {
    selector:
      "CallExpression > MemberExpression.callee[object.name=/^(it|test|describe|suite)$/][property.name=/^(skip|todo)$/]",
    message: "Disabled test (.skip); fix or delete it.",
  },
];

// CCS-088 / TEST-12: mocking the API layer hides refetches, overlapping
// mutations and payload drift. Route invokes through tests/msw instead.
const mockApiRule = {
  selector:
    "CallExpression[callee.object.name='vi'][callee.property.name=/^(mock|doMock)$/] > Literal.arguments:first-child[value=/^@\\/lib\\/api(\\/|$)/]",
  message:
    "Do not vi.mock('@/lib/api'); use mockInvoke from tests/msw/invokeRecorder.ts or a handler in tests/msw/handlers.ts.",
};

export default tseslint.config(
  {
    ignores: [
      "dist/**",
      ".claude/**",
      "node_modules/**",
      "coverage/**",
      "src-tauri/**",
      "flatpak/**",
      "release/**",
      "src/icons/extracted/**",
    ],
  },
  {
    files: ["**/*.{ts,tsx}"],
    extends: [js.configs.recommended, ...tseslint.configs.recommended],
    languageOptions: {
      ecmaVersion: 2022,
      globals: { ...globals.browser },
    },
    plugins: {
      "react-hooks": reactHooks,
      "react-refresh": reactRefresh,
    },
    rules: {
      ...reactHooks.configs.recommended.rules,
      "react-hooks/exhaustive-deps": "warn",
      "react-refresh/only-export-components": [
        "warn",
        { allowConstantExport: true },
      ],
      // tsc (noUnusedLocals / noUnusedParameters) already enforces these.
      "@typescript-eslint/no-unused-vars": "off",
      // Baseline warnings (existing violations); promote to "error" once fixed.
      "@typescript-eslint/no-explicit-any": "warn",
      "no-empty": "warn",
      "no-empty-pattern": "warn",
      "no-control-regex": "warn",
    },
  },
  {
    // FE-ARCH-04: every TanStack Query key comes from src/lib/query/keys.ts,
    // so producers, consumers and invalidations cannot drift apart.
    files: ["src/**/*.{ts,tsx}"],
    ignores: ["src/lib/query/**"],
    rules: {
      "no-restricted-syntax": [
        "error",
        {
          selector:
            "Property[key.name='queryKey'] > ArrayExpression, Property[key.name='queryKey'] > TSAsExpression > ArrayExpression",
          message:
            "Use a key from src/lib/query/keys.ts instead of a literal queryKey array.",
        },
        {
          selector:
            "CallExpression[callee.property.name=/^(setQueryData|getQueryData|getQueryState|setQueriesData|getQueriesData|fetchQuery|prefetchQuery|ensureQueryData)$/] > ArrayExpression.arguments",
          message:
            "Use a key from src/lib/query/keys.ts instead of a literal query key array.",
        },
        {
          selector:
            "VariableDeclarator[id.name=/^(queryKey|QUERY_KEY|[a-z]\\w*QueryKey)$/] > ArrayExpression, VariableDeclarator[id.name=/^(queryKey|QUERY_KEY|[a-z]\\w*QueryKey)$/] > TSAsExpression > ArrayExpression",
          message:
            "Define query keys in src/lib/query/keys.ts instead of a local array.",
        },
      ],
    },
  },
  {
    files: ["tests/**/*.{ts,tsx}", "**/*.test.{ts,tsx}", "e2e/**/*.{ts,tsx}"],
    languageOptions: {
      globals: { ...globals.browser, ...globals.node, ...globals.vitest },
    },
    rules: {
      "no-restricted-syntax": ["error", ...testSyntaxRules, mockApiRule],
    },
  },
  {
    // CCS-088: files that mocked `@/lib/api` before the rule existed. Move
    // them to tests/msw (mockInvoke / handlers) and delete their entry; the
    // count is tracked as TEST-12 in docs/roadmap/STATUS.md.
    files: [
      "tests/components/ClaudeDesktopProviderForm.test.tsx",
      "tests/components/ClaudeFormFields.test.tsx",
      "tests/components/CloudSyncPanel.parity.test.tsx",
      "tests/components/DeepLinkImportDialog.coldStart.test.tsx",
      "tests/components/DirectorySettings.test.tsx",
      "tests/components/EditProviderDialog.test.tsx",
      "tests/components/EndpointSpeedTest.deferred.test.tsx",
      "tests/components/ModelsDevAutoSyncPanel.test.tsx",
      "tests/components/ProviderCard.usageObserver.test.tsx",
      "tests/components/SettingsDialog.test.tsx",
      "tests/components/WebdavSyncSection.test.tsx",
      "tests/components/WorkspaceEditors.test.tsx",
      "tests/components/commonConfigSource.test.ts",
      "tests/hooks/deleteSessionMutation.test.tsx",
      "tests/hooks/settingsSavePipeline.test.ts",
      "tests/hooks/useAddProviderMutation.test.tsx",
      "tests/hooks/useCommonConfigSave.test.tsx",
      "tests/hooks/useDirectorySettings.test.tsx",
      "tests/hooks/useDragSort.test.tsx",
      "tests/hooks/useDuplicateProvider.test.tsx",
      "tests/hooks/useImportExport.extra.test.tsx",
      "tests/hooks/useImportExport.test.tsx",
      "tests/hooks/useImportSkillsFromApps.test.tsx",
      "tests/hooks/useManagedAuth.test.tsx",
      "tests/hooks/useManagedAuth.unmount.test.tsx",
      "tests/hooks/useMcpBulkToggle.test.tsx",
      "tests/hooks/usePromptActions.test.tsx",
      "tests/hooks/useProviderActions.test.tsx",
      "tests/hooks/useSettings.test.tsx",
      "tests/hooks/useSettingsMetadata.test.tsx",
      "tests/hooks/useSkillsBulkToggle.test.tsx",
      "tests/hooks/useUpdateProviderMutation.test.tsx",
      "tests/lib/modelsDevAutoSync.test.ts",
      "tests/lib/mutationStringErrors.test.tsx",
      "tests/lib/proxyPolling.test.tsx",
      "tests/lib/sessionTrash.test.ts",
    ],
    rules: {
      "no-restricted-syntax": ["error", ...testSyntaxRules],
    },
  },
  {
    files: ["**/*.{js,cjs,mjs}"],
    extends: [js.configs.recommended],
    languageOptions: {
      globals: { ...globals.node },
    },
  },
  {
    // Playwright journeys: node code with `page.evaluate` callbacks that run
    // in the browser.
    files: ["e2e/**/*.{js,mjs}"],
    languageOptions: {
      globals: { ...globals.node, ...globals.browser },
    },
  },
  {
    files: ["*.config.{ts,js,cjs}"],
    languageOptions: {
      globals: { ...globals.node },
    },
  },
);
