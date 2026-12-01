// ESLint flat config (CCS-131).
//
// Goals:
// - `react-hooks/rules-of-hooks` is an error from day one.
// - `jsx-a11y` recommended rules are enforced (CCS-127).
// - Raw `invoke` from `@tauri-apps/api/core` is only allowed inside
//   `src/lib/api/commands/index.ts` (typedInvoke); everything else goes through
//   the typed command map (CCS-214).
// - No warnings are baselined: hooks deps, `any` and unused vars are errors.
import js from "@eslint/js";
import tseslint from "typescript-eslint";
import reactHooks from "eslint-plugin-react-hooks";
import jsxA11y from "eslint-plugin-jsx-a11y";
import globals from "globals";
import noCommentedOutCode from "./scripts/eslint-rules/no-commented-out-code.js";

// CCS-1422: the one exception to no-commented-out-code. The maintainer keeps
// the hidden Codex 1M-context UI (CCS-812) in CodexConfigSections.tsx to
// restore it later: its JSX block plus the import and hook blocks that the
// JSX block's restore notes point to. The hashes pin those exact blocks
// (tests/lint/noCommentedOutCode.test.ts); any other commented-out code in
// the file is reported, and the exception goes once the maintainer removes
// or restores the blocks.
const CODEX_1M_CONTEXT_EXCEPTION = {
  file: "src/components/providers/forms/CodexConfigSections.tsx",
  // SHA-256 of each block's trimmed lines (see blockHash in the rule).
  blocks: [
    "1072c725806e28bb2abecb767a3087857a7ca2df32bc30cfc158e110b40dce8d",
    "698dad51f5b3c4a16efdafdd452b1a3de8609e0b98d74bdce464c7fe88a0fbb1",
    "c68fb382beed6d04818eb7d9c00b40ee4b2fef217e9478396ad68375b64e025d",
  ],
  reason: "hidden Codex 1M-context UI kept by the maintainer (CCS-812)",
};

const RAW_INVOKE_MESSAGE =
  "Call Tauri commands through typedInvoke (src/lib/api/commands/index.ts) instead of importing `invoke` directly.";

// CCS-1025: useAppMutation silences the global error toast for mutations
// that report failures in their own onError.
const RAW_USE_MUTATION_RESTRICTION = {
  name: "@tanstack/react-query",
  importNames: ["useMutation"],
  message:
    "Use useAppMutation from @/lib/query/useAppMutation so a failure shows exactly one toast.",
};

// CCS-1030: a raw listen() rejects outside Tauri (or when the IPC bridge
// fails) and its cleanup turns that into unhandled rejections.
const RAW_LISTEN_RESTRICTION = {
  name: "@tauri-apps/api/event",
  importNames: ["listen", "once"],
  message:
    "Subscribe with useTauriEvent (@/hooks/useTauriEvent) or typedListen (@/lib/safeListen), which type the payload from the generated event map and handle a failed subscription.",
};

// CCS-1102: the app renders inside <LazyMotion features={domAnimation}
// strict>; the full `motion` component pulls the projection and drag code
// into the bundle (and throws under `strict`).
const FULL_MOTION_RESTRICTION = {
  name: "framer-motion",
  importNames: ["motion"],
  message:
    "Use the `m` component (LazyMotion with domAnimation, see theme-provider.tsx) instead of `motion` (CCS-1102).",
};

const RESTRICTED_SYNTAX = [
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
  // CCS-1025: a mutateAsync rejection nobody awaits becomes an unhandled
  // rejection, i.e. a second (generic) error toast. Use mutate(), or await
  // mutateAsync inside try/catch.
  {
    selector:
      "UnaryExpression[operator='void'] > CallExpression[callee.property.name='mutateAsync']",
    message:
      "Do not discard a mutateAsync promise; call mutate() or await it in try/catch (CCS-1025).",
  },
  {
    selector:
      "JSXAttribute[name.name=/^on[A-Z]/] > JSXExpressionContainer > :matches(ArrowFunctionExpression[body.callee.property.name='mutateAsync'], MemberExpression[property.name='mutateAsync'])",
    message:
      "An event handler drops the mutateAsync promise; call mutate() instead (CCS-1025).",
  },
  // CCS-1037: refetching every query (providers, usage, quotas, health)
  // after a local change is never needed.
  {
    selector:
      "CallExpression[callee.property.name=/^(invalidateQueries|refetchQueries|resetQueries)$/][arguments.length=0]",
    message:
      "Pass a query key (or use invalidateAfterDataReplace from @/lib/query/invalidation) instead of invalidating every query (CCS-1037).",
  },
  // CCS-904: the provider list key has exactly one definition
  // (providersListOptions); this holds even in the legacy files below.
  {
    selector:
      "CallExpression[callee.name=/^use(Suspense)?(Infinite)?Quer(y|ies)$/] Property[key.name='queryKey'] > CallExpression[callee.object.object.name='queryKeys'][callee.object.property.name='providers']",
    message:
      "Use providersListOptions(app) / useProvidersQuery(app) from src/lib/query/queries.ts for the provider list.",
  },
];

// CCS-904: a query key is bound to its query function (and so to one
// result shape) by a queryOptions() factory in src/lib/query. Components
// call useQuery(fooOptions(...)) instead of defining the key inline.
const QUERY_DEFINITION_MESSAGE =
  "Define queries in src/lib/query with queryOptions() and call useQuery(fooOptions(...)); an inline queryKey can cache a second shape under the same key.";
const QUERY_DEFINITION_SYNTAX = [
  {
    selector:
      "CallExpression[callee.name=/^use(Suspense)?(Infinite)?Quer(y|ies)$/] Property[key.name='queryKey']",
    message: QUERY_DEFINITION_MESSAGE,
  },
  {
    selector:
      "CallExpression[callee.property.name=/^(fetchQuery|prefetchQuery|ensureQueryData|fetchInfiniteQuery|prefetchInfiniteQuery)$/] Property[key.name='queryKey']",
    message: QUERY_DEFINITION_MESSAGE,
  },
];
// Files that still define queries inline. Remove a file once its queries
// move to src/lib/query. Do not add files.
const LEGACY_INLINE_QUERY_FILES = [
  "src/components/mcp/McpHealth.tsx",
  "src/components/miniSwitcher/MiniSwitcher.tsx",
  "src/components/onboarding/OnboardingWizard.tsx",
  "src/components/packs/PackGallerySection.tsx",
  "src/components/packs/PackImportPanel.tsx",
  "src/components/palette/useGlobalSearch.ts",
  "src/components/providers/ManagedSettingsBadge.tsx",
  "src/components/providers/SwitchPreviewDialog.tsx",
  "src/components/providers/forms/ClaudeDesktopProviderForm.tsx",
  "src/components/providers/forms/hooks/useManagedAuth.ts",
  "src/components/proxy/InboundKeysPanel.tsx",
  "src/components/proxy/ProxyMetricsCard.tsx",
  "src/components/proxy/ProxyPanel.tsx",
  "src/components/proxy/RequestInspector.tsx",
  "src/components/proxy/routing/BudgetPanel.tsx",
  "src/components/proxy/routing/BudgetProgress.tsx",
  "src/components/proxy/routing/LimitsPanel.tsx",
  "src/components/proxy/routing/ProviderCooldowns.tsx",
  "src/components/proxy/routing/RateLimitHeaders.tsx",
  "src/components/proxy/routing/RoutingJournal.tsx",
  "src/components/proxy/routing/ShadowPanel.tsx",
  "src/components/proxy/routing/usePolicy.ts",
  "src/components/sessions/SessionManagerPage.tsx",
  "src/components/sessions/SessionSettingsDialog.tsx",
  "src/components/sessions/SessionTrashButton.tsx",
  "src/components/sessions/useSessionFilter.ts",
  "src/components/settings/BackupScheduleSection.tsx",
  "src/components/settings/ProjectBindingsSection.tsx",
  "src/components/settings/ProviderKeyStorageToggle.tsx",
  "src/components/settings/SecretStorageNotice.tsx",
  "src/components/settings/SwitchHistoryTimeline.tsx",
  "src/components/settings/SyncSecurityPanels.tsx",
  "src/components/settings/TeamBundlesSection.tsx",
  "src/components/settings/about/useToolVersions.ts",
  "src/components/usage/DataSourceBar.tsx",
  "src/components/usage/ModelsDevPickerDialog.tsx",
  "src/config/packPresets.ts",
  "src/hooks/useBackupManager.ts",
  "src/hooks/useGlobalProxy.ts",
  "src/hooks/useHermes.ts",
  "src/hooks/useMcp.ts",
  "src/hooks/useOpenClaw.ts",
  "src/hooks/useProviderListHandlers.ts",
  "src/hooks/useProxyConfig.ts",
  "src/hooks/useProxyStatus.ts",
  "src/hooks/useSkills.ts",
];

// CCS-812: raw palette colours (gray-*, white, black) ignore the theme; use
// the design tokens (bg-background, text-foreground, text-muted-foreground,
// bg-muted, border-border, bg-primary / text-primary-foreground, ...).
const RAW_COLOR_PATTERN =
  "/(^|[\\s:])(bg|text|border|ring|divide|from|to|via|fill|stroke|outline|placeholder|shadow|decoration|caret|accent)-(gray-[0-9]+|white|black)(?![-\\w])/";
const RAW_COLOR_MESSAGE =
  "Use a theme token (bg-background, text-foreground, text-muted-foreground, bg-muted, border-border, ...) instead of raw gray-*/white/black classes.";
const RAW_COLOR_SYNTAX = [
  {
    selector: `Literal[value=${RAW_COLOR_PATTERN}]`,
    message: RAW_COLOR_MESSAGE,
  },
  {
    selector: `TemplateElement[value.raw=${RAW_COLOR_PATTERN}]`,
    message: RAW_COLOR_MESSAGE,
  },
];

// CCS-126: navigator.clipboard fails in the Linux webview
const CLIPBOARD_RESTRICTION = [
  {
    object: "navigator",
    property: "clipboard",
    message: "Use copyText from @/lib/clipboard instead.",
  },
];

// CCS-1402: tests are linted for flaky-assertion patterns only.
const TEST_SYNTAX = [
  {
    // A toast fired after an awaited call is not there yet when another
    // condition's waitFor resolves; assert it inside its own waitFor.
    selector:
      "ExpressionStatement[expression.type='AwaitExpression'][expression.argument.callee.name='waitFor'] ~ ExpressionStatement > CallExpression > MemberExpression.callee > CallExpression.object[callee.name='expect']:matches([arguments.0.name=/[Tt]oast/], [arguments.0.object.name=/[Tt]oast/])",
    message:
      "Assert toasts inside waitFor: a synchronous toast assertion right after waiting for another condition is flaky (CCS-1401).",
  },
];

const SRC_FILES = ["src/**/*.{ts,tsx}"];
const scopeToSrc = (config) => ({ ...config, files: SRC_FILES });

// CCS-1419: tests, scripts, e2e and the build configs are linted too.
const TEST_TS_FILES = ["tests/**/*.{ts,tsx}"];
const NODE_JS_FILES = [
  "scripts/**/*.{js,mjs,cjs}",
  "e2e/**/*.{js,mjs}",
  "tests/**/*.{js,mjs}",
  "*.config.{js,cjs,mjs}",
];
const CONFIG_TS_FILES = ["scripts/**/*.ts", "*.config.ts"];
const scopeTo = (files) => (config) => ({ ...config, files });
const UNUSED_VARS = [
  "error",
  {
    argsIgnorePattern: "^_",
    varsIgnorePattern: "^_",
    caughtErrors: "none",
    ignoreRestSiblings: true,
  },
];

export default tseslint.config(
  {
    ignores: [
      "dist/**",
      "src-tauri/**",
      "node_modules/**",
      "coverage/**",
      ".claude/**",
      "**/*.d.ts",
    ],
  },
  scopeToSrc(js.configs.recommended),
  ...tseslint.configs.recommended.map(scopeToSrc),
  scopeToSrc(jsxA11y.flatConfigs.recommended),
  scopeTo([...TEST_TS_FILES, ...NODE_JS_FILES, ...CONFIG_TS_FILES])(
    js.configs.recommended,
  ),
  ...tseslint.configs.recommended.map(
    scopeTo([...TEST_TS_FILES, ...CONFIG_TS_FILES]),
  ),
  {
    files: TEST_TS_FILES,
    languageOptions: {
      ecmaVersion: 2022,
      sourceType: "module",
      globals: { ...globals.browser, ...globals.node, ...globals.vitest },
    },
    linterOptions: { reportUnusedDisableDirectives: "off" },
    rules: {
      "no-restricted-syntax": ["error", ...TEST_SYNTAX],
      // Mocks and fixtures stand in for loosely typed IPC payloads.
      "@typescript-eslint/no-explicit-any": "off",
      "@typescript-eslint/no-unused-vars": UNUSED_VARS,
    },
  },
  // Node globals for scripts, e2e and configs.
  {
    files: [...NODE_JS_FILES, ...CONFIG_TS_FILES],
    languageOptions: {
      ecmaVersion: 2022,
      sourceType: "module",
      globals: { ...globals.node },
    },
  },
  {
    files: NODE_JS_FILES,
    rules: { "no-unused-vars": UNUSED_VARS },
  },
  {
    files: CONFIG_TS_FILES,
    rules: { "@typescript-eslint/no-unused-vars": UNUSED_VARS },
  },
  {
    files: ["tests/**/*.{js,mjs}"],
    languageOptions: { globals: { ...globals.node, ...globals.vitest } },
  },
  {
    files: ["**/*.cjs"],
    languageOptions: { sourceType: "commonjs" },
  },
  // CCS-1422: no commented-out code anywhere we lint.
  {
    files: [
      ...SRC_FILES,
      ...TEST_TS_FILES,
      ...NODE_JS_FILES,
      ...CONFIG_TS_FILES,
    ],
    plugins: {
      local: { rules: { "no-commented-out-code": noCommentedOutCode } },
    },
    rules: {
      "local/no-commented-out-code": [
        "error",
        { exceptions: [CODEX_1M_CONTEXT_EXCEPTION] },
      ],
    },
  },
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

      "no-restricted-properties": ["error", ...CLIPBOARD_RESTRICTION],
      // CCS-121: query keys must come from src/lib/query/keys.ts
      // CCS-127: icon-only buttons need an accessible name
      "no-restricted-syntax": [
        "error",
        ...RESTRICTED_SYNTAX,
        ...QUERY_DEFINITION_SYNTAX,
        ...RAW_COLOR_SYNTAX,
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
            RAW_USE_MUTATION_RESTRICTION,
            RAW_LISTEN_RESTRICTION,
            FULL_MOTION_RESTRICTION,
          ],
        },
      ],
    },
  },
  // CCS-1025: src/lib/query defines mutations with explicit meta.
  {
    files: ["src/lib/query/**/*.{ts,tsx}"],
    rules: {
      "no-restricted-imports": [
        "error",
        {
          paths: [
            {
              name: "@tauri-apps/api/core",
              importNames: ["invoke"],
              message: RAW_INVOKE_MESSAGE,
            },
            RAW_LISTEN_RESTRICTION,
          ],
        },
      ],
    },
  },
  // CCS-1030: the subscription helpers and the API layer may call listen().
  {
    files: [
      "src/lib/safeListen.ts",
      "src/hooks/useTauriEvent.ts",
      "src/lib/api/**/*.{ts,tsx}",
    ],
    rules: {
      "no-restricted-imports": [
        "error",
        {
          paths: [
            {
              name: "@tauri-apps/api/core",
              importNames: ["invoke"],
              message: RAW_INVOKE_MESSAGE,
            },
            RAW_USE_MUTATION_RESTRICTION,
          ],
        },
      ],
    },
  },
  // CCS-812: files that still use raw gray-*/white/black classes. The rule
  // is on everywhere else; remove a file from this list once it uses theme
  // tokens. Do not add files.
  {
    files: [
      "src/components/CopilotQuotaFooter.tsx",
      "src/components/DatabaseUpgrade.tsx",
      "src/components/DeepLinkImportDialog.tsx",
      "src/components/JsonEditorImpl.tsx",
      "src/components/MarkdownEditorImpl.tsx",
      "src/components/SubscriptionQuotaFooter.tsx",
      "src/components/UsageFooter.tsx",
      "src/components/app/AppHeader.tsx",
      "src/components/common/AppCountBar.tsx",
      "src/components/env/EnvWarningBanner.tsx",
      "src/components/mcp/McpFormModal.tsx",
      "src/components/mcp/McpWizardModal.tsx",
      "src/components/profiles/ProfileSwitcher.tsx",
      "src/components/prompts/PromptFormPanel.tsx",
      "src/components/prompts/PromptPanel.tsx",
      "src/components/prompts/PromptToggle.tsx",
      "src/components/providers/ProviderActions.tsx",
      "src/components/providers/ProviderCard.tsx",
      "src/components/providers/ProviderList.tsx",
      "src/components/providers/forms/CodexConfigSections.tsx",
      "src/components/providers/forms/CommonConfigEditor.tsx",
      "src/components/providers/forms/EndpointSpeedTest.tsx",
      "src/components/providers/forms/GeminiConfigSections.tsx",
      "src/components/providers/forms/ProviderForm.tsx",
      "src/components/providers/forms/ProviderPresetSelector.tsx",
      "src/components/proxy/AutoFailoverConfigPanel.tsx",
      "src/components/settings/ImportExportSection.tsx",
      "src/components/skills/RepoManagerPanel.tsx",
      "src/components/skills/SkillCard.tsx",
      "src/components/skills/UnifiedSkillsPanel.tsx",
      "src/components/ui/button.tsx",
      "src/components/ui/dialog.tsx",
      "src/components/ui/switch.tsx",
      "src/components/ui/tabs.tsx",
    ],
    rules: {
      "no-restricted-syntax": [
        "error",
        ...RESTRICTED_SYNTAX,
        ...QUERY_DEFINITION_SYNTAX,
      ],
    },
  },
  // CCS-904: query definitions live in src/lib/query (plus the legacy list).
  {
    files: ["src/lib/query/**/*.{ts,tsx}", ...LEGACY_INLINE_QUERY_FILES],
    rules: {
      "no-restricted-syntax": [
        "error",
        ...RESTRICTED_SYNTAX,
        ...RAW_COLOR_SYNTAX,
      ],
    },
  },
  // CCS-615: components show failures to the user (toast, inline error or
  // the global mutation error policy); technical details go to logError.
  {
    files: ["src/components/**/*.{ts,tsx}"],
    rules: {
      "no-restricted-properties": [
        "error",
        ...CLIPBOARD_RESTRICTION,
        {
          object: "console",
          property: "error",
          message:
            "Show the failure to the user and record details with logError from @/lib/log.",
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
    files: ["src/lib/api/commands/index.ts"],
    rules: {
      "no-restricted-imports": "off",
    },
  },
);
