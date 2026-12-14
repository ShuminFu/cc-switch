import type {
  ClaudeApiFormat,
  ClaudeApiKeyField,
  CodexApiFormat,
  CodexChatReasoning,
  LocalProxyRequestOverrides,
  PromptCacheRoutingMode,
  ProviderCategory,
  ProviderMeta,
} from "@/types";
import type { PricingModelSourceOption } from "../ProviderAdvancedConfig";

/**
 * Pure builders for the `meta` a provider editor submits. The shell owns the
 * app-independent fields (partner, endpoints, managed-account binding,
 * pricing); each per-app editor contributes an {@link EditorMetaPatch}.
 */

/** Meta fields owned by the per-app editors. */
export type EditorMetaPatch = Pick<
  ProviderMeta,
  | "commonConfigEnabled"
  | "codexChatReasoning"
  | "promptCacheRouting"
  | "customUserAgent"
  | "localProxyRequestOverrides"
  | "apiFormat"
  | "apiKeyField"
  | "impersonateClaudeCode"
  | "maxOutputTokens"
  | "isFullUrl"
>;

/**
 * Every editor-owned field explicitly unset: the submitted meta always carries
 * these keys so a value stored earlier is cleared when it no longer applies.
 */
export const EMPTY_EDITOR_META_PATCH: {
  [K in keyof Required<EditorMetaPatch>]: undefined;
} = {
  commonConfigEnabled: undefined,
  codexChatReasoning: undefined,
  promptCacheRouting: undefined,
  customUserAgent: undefined,
  localProxyRequestOverrides: undefined,
  apiFormat: undefined,
  apiKeyField: undefined,
  impersonateClaudeCode: undefined,
  maxOutputTokens: undefined,
  isFullUrl: undefined,
};

export const normalizeCodexChatReasoningForSave = (
  value?: CodexChatReasoning,
): CodexChatReasoning | undefined => {
  const supportsEffort = value?.supportsEffort === true;
  const supportsThinking = value?.supportsThinking === true || supportsEffort;
  const hasExplicitConfig = value && Object.keys(value).length > 0;

  if (!supportsThinking && !supportsEffort) {
    return hasExplicitConfig
      ? {
          supportsThinking: false,
          supportsEffort: false,
          thinkingParam: "none",
          effortParam: "none",
          outputFormat: value?.outputFormat ?? "auto",
        }
      : undefined;
  }

  return {
    supportsThinking,
    supportsEffort,
    thinkingParam: supportsThinking
      ? (value?.thinkingParam ?? "thinking")
      : "none",
    effortParam: supportsEffort
      ? (value?.effortParam ?? "reasoning_effort")
      : "none",
    effortValueMode: supportsEffort
      ? (value?.effortValueMode ?? "passthrough")
      : undefined,
    outputFormat: value?.outputFormat ?? "auto",
  };
};

export interface ClaudeMetaInput {
  category?: ProviderCategory;
  useCommonConfig: boolean;
  apiFormat: ClaudeApiFormat;
  apiKeyField: ClaudeApiKeyField;
  isFullUrl: boolean;
  customUserAgent: string;
  localProxyRequestOverrides?: LocalProxyRequestOverrides;
}

export function buildClaudeMetaPatch(input: ClaudeMetaInput): EditorMetaPatch {
  const custom = input.category !== "official";
  return {
    commonConfigEnabled: input.useCommonConfig,
    customUserAgent: custom
      ? input.customUserAgent.trim() || undefined
      : undefined,
    localProxyRequestOverrides: custom
      ? input.localProxyRequestOverrides
      : undefined,
    apiFormat: custom ? input.apiFormat : undefined,
    apiKeyField:
      custom && input.apiKeyField !== "ANTHROPIC_AUTH_TOKEN"
        ? input.apiKeyField
        : undefined,
    isFullUrl: custom && input.isFullUrl ? true : undefined,
  };
}

export interface CodexMetaInput {
  category?: ProviderCategory;
  useCommonConfig: boolean;
  apiFormat: CodexApiFormat;
  chatReasoning: CodexChatReasoning;
  promptCacheRouting: PromptCacheRoutingMode;
  anthropicAuthField: ClaudeApiKeyField;
  impersonateClaudeCode: boolean;
  /** Raw numeric input; empty string means "use the default". */
  maxOutputTokens: string;
  isFullUrl: boolean;
  customUserAgent: string;
  localProxyRequestOverrides?: LocalProxyRequestOverrides;
}

export function buildCodexMetaPatch(input: CodexMetaInput): EditorMetaPatch {
  const custom = input.category !== "official";
  const chat = custom && input.apiFormat === "openai_chat";
  const anthropic = custom && input.apiFormat === "anthropic";
  return {
    commonConfigEnabled: input.useCommonConfig,
    codexChatReasoning: chat
      ? normalizeCodexChatReasoningForSave(input.chatReasoning)
      : undefined,
    promptCacheRouting:
      chat && input.promptCacheRouting !== "auto"
        ? input.promptCacheRouting
        : undefined,
    customUserAgent: custom
      ? input.customUserAgent.trim() || undefined
      : undefined,
    localProxyRequestOverrides: custom
      ? input.localProxyRequestOverrides
      : undefined,
    apiFormat: custom ? input.apiFormat : undefined,
    apiKeyField:
      anthropic && input.anthropicAuthField !== "ANTHROPIC_AUTH_TOKEN"
        ? input.anthropicAuthField
        : undefined,
    // Off by default; persist true only when the user explicitly enables it.
    impersonateClaudeCode:
      anthropic && input.impersonateClaudeCode ? true : undefined,
    // Persist only when a positive value was entered.
    maxOutputTokens:
      anthropic &&
      input.maxOutputTokens.trim() !== "" &&
      Number(input.maxOutputTokens) > 0
        ? Number(input.maxOutputTokens)
        : undefined,
    isFullUrl: custom && input.isFullUrl ? true : undefined,
  };
}

/** Whether a provider authenticates through a managed (OAuth) account. */
export interface ManagedProviderFlags {
  isCopilotProvider: boolean;
  isCodexOauthProvider: boolean;
}

export function resolveManagedProviderFlags(input: {
  templateProviderType?: string;
  storedProviderType?: string;
  baseUrl: string;
}): ManagedProviderFlags {
  return {
    isCopilotProvider:
      input.templateProviderType === "github_copilot" ||
      input.storedProviderType === "github_copilot" ||
      input.baseUrl.includes("githubcopilot.com"),
    isCodexOauthProvider:
      input.templateProviderType === "codex_oauth" ||
      input.storedProviderType === "codex_oauth",
  };
}

export interface ProviderMetaInput {
  /** Stored meta (or stored meta merged with draft custom endpoints). */
  baseMeta?: ProviderMeta;
  activePreset: { isPartner?: boolean; partnerPromotionKey?: string } | null;
  endpointAutoSelect: boolean;
  providerType?: string;
  flags: ManagedProviderFlags;
  selectedGitHubAccountId: string | null;
  selectedCodexAccountId: string | null;
  codexFastMode: boolean;
  pricing: {
    enabled: boolean;
    costMultiplier?: string;
    pricingModelSource: PricingModelSourceOption;
  };
  editorPatch: EditorMetaPatch;
}

export function buildProviderMeta(input: ProviderMetaInput): ProviderMeta {
  const { baseMeta, activePreset, flags, pricing } = input;
  const meta: ProviderMeta = {
    ...(baseMeta ?? {}),
    // Partner metadata comes from the preset for new providers, independent
    // of draft endpoints; editing keeps whatever is already stored.
    isPartner: activePreset?.isPartner ? true : baseMeta?.isPartner,
    partnerPromotionKey:
      activePreset?.partnerPromotionKey ?? baseMeta?.partnerPromotionKey,
    endpointAutoSelect: input.endpointAutoSelect,
    claudeDesktopMode: undefined,
    // providerType identifies Copilot / Codex OAuth and similar providers
    providerType: input.providerType,
    authBinding: flags.isCopilotProvider
      ? {
          source: "managed_account",
          authProvider: "github_copilot",
          accountId: input.selectedGitHubAccountId ?? undefined,
        }
      : flags.isCodexOauthProvider
        ? {
            source: "managed_account",
            authProvider: "codex_oauth",
            accountId: input.selectedCodexAccountId ?? undefined,
          }
        : undefined,
    githubAccountId:
      flags.isCopilotProvider && input.selectedGitHubAccountId
        ? input.selectedGitHubAccountId
        : undefined,
    codexFastMode: flags.isCodexOauthProvider ? input.codexFastMode : undefined,
    costMultiplier: pricing.enabled ? pricing.costMultiplier : undefined,
    pricingModelSource:
      pricing.enabled && pricing.pricingModelSource !== "inherit"
        ? pricing.pricingModelSource
        : undefined,
    ...EMPTY_EDITOR_META_PATCH,
    ...input.editorPatch,
  };

  if (!flags.isCodexOauthProvider && "codexFastMode" in meta) {
    delete meta.codexFastMode;
  }
  return meta;
}
