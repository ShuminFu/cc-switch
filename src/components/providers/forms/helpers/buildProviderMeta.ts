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

/**
 * The current app's own part of the meta (REF-19): each app's adapter builds
 * its variant, so `buildProviderMeta` never branches on the app id.
 */
export type AppMetaInput =
  | {
      kind: "claude";
      commonConfigEnabled: boolean;
      apiFormat: ClaudeApiFormat;
      apiKeyField: ClaudeApiKeyField;
      customUserAgent: string;
    }
  | {
      kind: "codex";
      commonConfigEnabled: boolean;
      apiFormat: CodexApiFormat;
      chatReasoning: CodexChatReasoning;
      promptCacheRouting: PromptCacheRoutingMode;
      anthropicAuthField: ClaudeApiKeyField;
      impersonateClaudeCode: boolean;
      maxOutputTokens: string;
      customUserAgent: string;
    }
  | { kind: "gemini"; commonConfigEnabled: boolean }
  /** OpenCode / OpenClaw / Hermes: no app-specific meta fields */
  | { kind: "plain" };

/** `buildProviderMeta` 的输入：表单在提交时的全部相关状态 */
export interface ProviderMetaInput {
  category: ProviderCategory | undefined;
  /** 已有 meta（payload.meta 或编辑前的 initialData.meta） */
  baseMeta: ProviderMeta | undefined;
  providerType: string | undefined;
  endpointAutoSelect: boolean;
  copilot: { enabled: boolean; accountId: string | null };
  codexOauth: {
    enabled: boolean;
    accountId: string | null;
    fastMode: boolean;
  };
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
  /** 当前应用自己的字段 */
  app: AppMetaInput;
}

/**
 * 根据表单状态构造保存用的 `ProviderMeta`（REF-19：从 `handleSubmit` 抽出的纯函数）。
 * 每个字段只在对应应用 / 模式下写入，其余为 `undefined`。
 */
export function buildProviderMeta(input: ProviderMetaInput): ProviderMeta {
  const { category, app } = input;
  const custom = category !== "official";
  const claude = app.kind === "claude" ? app : undefined;
  const codex = app.kind === "codex" ? app : undefined;
  const codexChat = codex && custom && codex.apiFormat === "openai_chat";
  const codexAnthropic = codex && custom && codex.apiFormat === "anthropic";
  const dailyLimit = input.budget.limitDailyUsd?.trim();
  const monthlyLimit = input.budget.limitMonthlyUsd?.trim();
  const maxOutputTokens = codex?.maxOutputTokens.trim() ?? "";
  const customUserAgent = (claude ?? codex)?.customUserAgent;

  const meta: ProviderMeta = {
    ...(input.baseMeta ?? {}),
    commonConfigEnabled:
      app.kind === "plain" ? undefined : app.commonConfigEnabled,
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
      ? normalizeCodexChatReasoningForSave(codex.chatReasoning)
      : undefined,
    promptCacheRouting:
      codexChat && codex.promptCacheRouting !== "auto"
        ? codex.promptCacheRouting
        : undefined,
    customUserAgent:
      customUserAgent !== undefined && custom
        ? customUserAgent.trim() || undefined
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
    apiFormat: custom ? (claude ?? codex)?.apiFormat : undefined,
    apiKeyField:
      claude && custom && claude.apiKeyField !== "ANTHROPIC_AUTH_TOKEN"
        ? claude.apiKeyField
        : codexAnthropic && codex.anthropicAuthField !== "ANTHROPIC_AUTH_TOKEN"
          ? codex.anthropicAuthField
          : undefined,
    // 默认关闭；仅 codex+anthropic 且用户显式开启时写入 true
    impersonateClaudeCode:
      codexAnthropic && codex.impersonateClaudeCode ? true : undefined,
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
