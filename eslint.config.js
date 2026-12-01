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

export default tseslint.config(
  {
    ignores: ["dist/**", "src-tauri/**", "node_modules/**", "**/*.d.ts"],
  },
  scopeToSrc(js.configs.recommended),
  ...tseslint.configs.recommended.map(scopeToSrc),
  scopeToSrc(jsxA11y.flatConfigs.recommended),
  {
    files: ["tests/**/*.{ts,tsx}"],
    languageOptions: {
      parser: tseslint.parser,
      ecmaVersion: 2022,
      sourceType: "module",
    },
    linterOptions: { reportUnusedDisableDirectives: "off" },
    rules: {
      "no-restricted-syntax": ["error", ...TEST_SYNTAX],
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
      "no-restricted-syntax": ["error", ...RESTRICTED_SYNTAX],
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
    files: ["src/lib/api/commands.ts"],
    rules: {
      "no-restricted-imports": "off",
    },
  },
);
