import type { AppId } from "@/lib/api";
import type {
  ClaudeApiFormat,
  ClaudeApiKeyField,
  CodexApiFormat,
  CodexChatReasoning,
  ProviderCategory,
  ProviderMeta,
  PromptCacheRoutingMode,
} from "@/types";
import type {
  PricingModelSourceOption,
  ProviderBudgetConfig,
} from "../ProviderAdvancedConfig";

/**
 * 保存时规范化 Codex Chat 推理配置：未启用任何推理能力时，仅在用户显式配置过的
 * 情况下保留一个"全部关闭"的对象，否则不写入。
 */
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

/** `buildProviderMeta` 的输入：表单在提交时的全部相关状态 */
export interface ProviderMetaInput {
  appId: AppId;
  category: ProviderCategory | undefined;
  /** 已有 meta（payload.meta 或编辑前的 initialData.meta） */
  baseMeta: ProviderMeta | undefined;
  providerType: string | undefined;
  commonConfig: { claude: boolean; codex: boolean; gemini: boolean };
  endpointAutoSelect: boolean;
  copilot: { enabled: boolean; accountId: string | null };
  codexOauth: {
    enabled: boolean;
    accountId: string | null;
    fastMode: boolean;
  };
  claude: {
    apiFormat: ClaudeApiFormat;
    apiKeyField: ClaudeApiKeyField;
  };
  codex: {
    apiFormat: CodexApiFormat;
    chatReasoning: CodexChatReasoning;
    promptCacheRouting: PromptCacheRoutingMode;
    anthropicAuthField: ClaudeApiKeyField;
    impersonateClaudeCode: boolean;
    maxOutputTokens: string;
  };
  customUserAgent: string;
  /** 已校验通过的本地代理请求覆盖；不适用时为 undefined */
  localProxyRequestOverrides: ProviderMeta["localProxyRequestOverrides"];
  pricing: {
    enabled: boolean;
    costMultiplier?: string;
    pricingModelSource: PricingModelSourceOption;
  };
  budget: ProviderBudgetConfig;
  supportsFullUrl: boolean;
  isFullUrl: boolean;
}

/**
 * 根据表单状态构造保存用的 `ProviderMeta`（REF-19：从 `handleSubmit` 抽出的纯函数）。
 * 每个字段只在对应应用 / 模式下写入，其余为 `undefined`。
 */
export function buildProviderMeta(input: ProviderMetaInput): ProviderMeta {
  const { appId, category } = input;
  const custom = category !== "official";
  const isClaude = appId === "claude";
  const isCodex = appId === "codex";
  const codexChat =
    isCodex && custom && input.codex.apiFormat === "openai_chat";
  const codexAnthropic =
    isCodex && custom && input.codex.apiFormat === "anthropic";
  const dailyLimit = input.budget.limitDailyUsd?.trim();
  const monthlyLimit = input.budget.limitMonthlyUsd?.trim();
  const maxOutputTokens = input.codex.maxOutputTokens.trim();

  const meta: ProviderMeta = {
    ...(input.baseMeta ?? {}),
    commonConfigEnabled: isClaude
      ? input.commonConfig.claude
      : isCodex
        ? input.commonConfig.codex
        : appId === "gemini"
          ? input.commonConfig.gemini
          : undefined,
    endpointAutoSelect: input.endpointAutoSelect,
    claudeDesktopMode: undefined,
    // 保存 providerType（用于识别 Copilot / Codex OAuth 等特殊供应商）
    providerType: input.providerType,
    authBinding: input.copilot.enabled
      ? {
          source: "managed_account",
          authProvider: "github_copilot",
          accountId: input.copilot.accountId ?? undefined,
        }
      : input.codexOauth.enabled
        ? {
            source: "managed_account",
            authProvider: "codex_oauth",
            accountId: input.codexOauth.accountId ?? undefined,
          }
        : undefined,
    // GitHub Copilot 多账号：保存关联的账号 ID
    githubAccountId:
      input.copilot.enabled && input.copilot.accountId
        ? input.copilot.accountId
        : undefined,
    codexFastMode: input.codexOauth.enabled
      ? input.codexOauth.fastMode
      : undefined,
    codexChatReasoning: codexChat
      ? normalizeCodexChatReasoningForSave(input.codex.chatReasoning)
      : undefined,
    promptCacheRouting:
      codexChat && input.codex.promptCacheRouting !== "auto"
        ? input.codex.promptCacheRouting
        : undefined,
    customUserAgent:
      (isClaude || isCodex) && custom
        ? input.customUserAgent.trim() || undefined
        : undefined,
    localProxyRequestOverrides: input.localProxyRequestOverrides,
    costMultiplier: input.pricing.enabled
      ? input.pricing.costMultiplier
      : undefined,
    pricingModelSource:
      input.pricing.enabled && input.pricing.pricingModelSource !== "inherit"
        ? input.pricing.pricingModelSource
        : undefined,
    limitDailyUsd: dailyLimit || undefined,
    limitMonthlyUsd: monthlyLimit || undefined,
    limitPolicy:
      dailyLimit || monthlyLimit ? input.budget.limitPolicy : undefined,
    apiFormat:
      isClaude && custom
        ? input.claude.apiFormat
        : isCodex && custom
          ? input.codex.apiFormat
          : undefined,
    apiKeyField:
      isClaude && custom && input.claude.apiKeyField !== "ANTHROPIC_AUTH_TOKEN"
        ? input.claude.apiKeyField
        : codexAnthropic &&
            input.codex.anthropicAuthField !== "ANTHROPIC_AUTH_TOKEN"
          ? input.codex.anthropicAuthField
          : undefined,
    // 默认关闭；仅 codex+anthropic 且用户显式开启时写入 true
    impersonateClaudeCode:
      codexAnthropic && input.codex.impersonateClaudeCode ? true : undefined,
    // 仅 codex+anthropic 且填写了正数时写入
    maxOutputTokens:
      codexAnthropic && maxOutputTokens !== "" && Number(maxOutputTokens) > 0
        ? Number(maxOutputTokens)
        : undefined,
    isFullUrl:
      input.supportsFullUrl && custom && input.isFullUrl ? true : undefined,
  };

  if (!input.codexOauth.enabled && "codexFastMode" in meta) {
    delete meta.codexFastMode;
  }
  return meta;
}
