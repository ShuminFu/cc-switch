import type { TFunction } from "i18next";
import {
  providerPresets,
  type ProviderPreset,
} from "@/config/claudeProviderPresets";
import type {
  ClaudeApiFormat,
  ClaudeApiKeyField,
  ProviderCategory,
  ProviderMeta,
} from "@/types";
import { CLAUDE_DEFAULT_CONFIG } from "../helpers/opencodeFormUtils";
import { claudePresetFormValues } from "./presetValues";
import {
  mergeSubmitValues,
  requestOptionsSubmitValues,
  wantsEndpointAndKey,
  type RequestOptionsState,
} from "./submitValues";
import type { AppFormAdapter, AppSubmitValues } from "./types";

export interface ClaudeFormState {
  baseUrl: string;
  apiKey: string;
  /** GitHub Copilot providers authenticate with OAuth, not an API key. */
  isCopilot: boolean;
  /** ChatGPT (Codex OAuth) providers need neither base URL nor API key. */
  isCodexOauth: boolean;
}

export interface ClaudeMetaState {
  category: ProviderCategory | undefined;
  apiFormat: ClaudeApiFormat;
  apiKeyField: ClaudeApiKeyField;
}

/** Everything the Claude section hands over on submit. */
export interface ClaudeSubmitState extends ClaudeFormState, ClaudeMetaState {
  requestOptions: RequestOptionsState;
  /** Label of the first unfilled preset template value, if any. */
  missingTemplateLabel: string | null;
  isCopilotAuthenticated: boolean;
  isCodexOauthAuthenticated: boolean;
  useCommonConfig: boolean;
  /** Provider type of the preset, else of the edited provider. */
  providerType: ProviderMeta["providerType"];
  githubAccountId: string | null;
  codexAccountId: string | null;
  codexFastMode: boolean;
}

/** Validation of the Claude endpoint / key fields (i18n keys). */
function validateClaude(state: ClaudeFormState): string[] {
  const issues: string[] = [];
  if (!state.isCodexOauth && !state.baseUrl.trim()) {
    issues.push("providerForm.endpointRequired");
  }
  if (!state.isCopilot && !state.isCodexOauth && !state.apiKey.trim()) {
    issues.push("providerForm.apiKeyRequired");
  }
  return issues;
}

/** Claude-specific provider meta (undefined fields are not persisted). */
function claudeMetaFields(state: ClaudeMetaState): Partial<ProviderMeta> {
  const custom = state.category !== "official";
  return {
    apiFormat: custom ? state.apiFormat : undefined,
    apiKeyField:
      custom && state.apiKeyField !== "ANTHROPIC_AUTH_TOKEN"
        ? state.apiKeyField
        : undefined,
  };
}

export const claudeFormAdapter = {
  appId: "claude" as const,
  defaultConfig: CLAUDE_DEFAULT_CONFIG,
  /** Hidden presets stay out of the picker; ids use the visible index. */
  presetEntries: () =>
    providerPresets
      .filter((preset) => !preset.hidden)
      .map((preset, index) => ({ id: `claude-${index}`, preset })),
  validate: validateClaude,
  metaFields: claudeMetaFields,
  presetFormValues: claudePresetFormValues,
  /** API format and key field a preset selects. */
  presetState: (preset: ProviderPreset) => ({
    apiFormat: preset.apiFormat ?? ("anthropic" as ClaudeApiFormat),
    apiKeyField:
      preset.apiKeyField ?? ("ANTHROPIC_AUTH_TOKEN" as ClaudeApiKeyField),
  }),
  /**
   * Request options, OAuth login checks, the template-value and
   * endpoint / key prompts, and the Claude meta (common config, provider
   * type, managed-account binding, API format / key field).
   */
  collectSubmitValues: (
    state: ClaudeSubmitState,
    t: TFunction,
  ): AppSubmitValues => {
    const own: AppSubmitValues = { issues: [] };
    if (state.missingTemplateLabel !== null) {
      own.issues?.push(
        t("providerForm.fillParameter", { label: state.missingTemplateLabel }),
      );
    }
    // OAuth 未登录：token 根本不存在，保存了也没法建立
    if (state.isCopilot && !state.isCopilotAuthenticated) {
      own.blockingIssue = t("copilot.loginRequired");
    } else if (state.isCodexOauth && !state.isCodexOauthAuthenticated) {
      own.blockingIssue = t("codexOauth.loginRequired");
    }
    if (wantsEndpointAndKey(state.category)) {
      own.issues?.push(...validateClaude(state).map((key) => t(key)));
    }
    own.meta = {
      commonConfigEnabled: state.useCommonConfig,
      providerType: state.providerType,
      authBinding: state.isCopilot
        ? {
            source: "managed_account",
            authProvider: "github_copilot",
            accountId: state.githubAccountId ?? undefined,
          }
        : state.isCodexOauth
          ? {
              source: "managed_account",
              authProvider: "codex_oauth",
              accountId: state.codexAccountId ?? undefined,
            }
          : undefined,
      // GitHub Copilot 多账号：保存关联的账号 ID
      githubAccountId:
        state.isCopilot && state.githubAccountId
          ? state.githubAccountId
          : undefined,
      ...(state.isCodexOauth ? { codexFastMode: state.codexFastMode } : {}),
      ...claudeMetaFields(state),
    };
    return mergeSubmitValues(
      requestOptionsSubmitValues(state.requestOptions, t),
      own,
    );
  },
} satisfies AppFormAdapter;
