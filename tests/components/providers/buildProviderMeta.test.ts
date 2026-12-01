import { describe, expect, it } from "vitest";
import {
  buildProviderMeta,
  normalizeCodexChatReasoningForSave,
  type ProviderMetaInput,
} from "@/components/providers/forms/helpers/buildProviderMeta";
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
} from "@/components/providers/forms/ProviderAdvancedConfig";

/** The flat input of the pre-adapter implementation (all apps' state at once). */
interface LegacyInput {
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

/** What each app's adapter now passes: only its own part of the flat state. */
function toInput(i: LegacyInput): ProviderMetaInput {
  const { appId, commonConfig, claude, codex, customUserAgent, ...shared } = i;
  const app: ProviderMetaInput["app"] =
    appId === "claude"
      ? {
          kind: "claude",
          commonConfigEnabled: commonConfig.claude,
          ...claude,
          customUserAgent,
        }
      : appId === "codex"
        ? {
            kind: "codex",
            commonConfigEnabled: commonConfig.codex,
            ...codex,
            customUserAgent,
          }
        : appId === "gemini"
          ? { kind: "gemini", commonConfigEnabled: commonConfig.gemini }
          : { kind: "plain" };
  return { ...shared, app };
}

/**
 * 旧实现的逐字副本（REF-19 抽取前 `ProviderForm.handleSubmit` 内联的 nextMeta 构造），
 * 用于差分测试：在输入网格上新旧结果必须完全一致。
 */
function legacyBuild(i: LegacyInput): ProviderMeta {
  const appId = i.appId;
  const category = i.category;
  const localCodexApiFormat = i.codex.apiFormat;
  const nextMeta: ProviderMeta = {
    ...(i.baseMeta ?? {}),
    commonConfigEnabled:
      appId === "claude"
        ? i.commonConfig.claude
        : appId === "codex"
          ? i.commonConfig.codex
          : appId === "gemini"
            ? i.commonConfig.gemini
            : undefined,
    endpointAutoSelect: i.endpointAutoSelect,
    claudeDesktopMode: undefined,
    providerType: i.providerType,
    authBinding: i.copilot.enabled
      ? {
          source: "managed_account",
          authProvider: "github_copilot",
          accountId: i.copilot.accountId ?? undefined,
        }
      : i.codexOauth.enabled
        ? {
            source: "managed_account",
            authProvider: "codex_oauth",
            accountId: i.codexOauth.accountId ?? undefined,
          }
        : undefined,
    githubAccountId:
      i.copilot.enabled && i.copilot.accountId
        ? i.copilot.accountId
        : undefined,
    codexFastMode: i.codexOauth.enabled ? i.codexOauth.fastMode : undefined,
    codexChatReasoning:
      appId === "codex" &&
      category !== "official" &&
      localCodexApiFormat === "openai_chat"
        ? normalizeCodexChatReasoningForSave(i.codex.chatReasoning)
        : undefined,
    promptCacheRouting:
      appId === "codex" &&
      category !== "official" &&
      localCodexApiFormat === "openai_chat" &&
      i.codex.promptCacheRouting !== "auto"
        ? i.codex.promptCacheRouting
        : undefined,
    customUserAgent:
      (appId === "claude" || appId === "codex") && category !== "official"
        ? i.customUserAgent.trim() || undefined
        : undefined,
    localProxyRequestOverrides: i.localProxyRequestOverrides,
    costMultiplier: i.pricing.enabled ? i.pricing.costMultiplier : undefined,
    pricingModelSource:
      i.pricing.enabled && i.pricing.pricingModelSource !== "inherit"
        ? i.pricing.pricingModelSource
        : undefined,
    limitDailyUsd: i.budget.limitDailyUsd?.trim() || undefined,
    limitMonthlyUsd: i.budget.limitMonthlyUsd?.trim() || undefined,
    limitPolicy:
      i.budget.limitDailyUsd?.trim() || i.budget.limitMonthlyUsd?.trim()
        ? i.budget.limitPolicy
        : undefined,
    apiFormat:
      appId === "claude" && category !== "official"
        ? i.claude.apiFormat
        : appId === "codex" && category !== "official"
          ? localCodexApiFormat
          : undefined,
    apiKeyField:
      appId === "claude" &&
      category !== "official" &&
      i.claude.apiKeyField !== "ANTHROPIC_AUTH_TOKEN"
        ? i.claude.apiKeyField
        : appId === "codex" &&
            category !== "official" &&
            localCodexApiFormat === "anthropic" &&
            i.codex.anthropicAuthField !== "ANTHROPIC_AUTH_TOKEN"
          ? i.codex.anthropicAuthField
          : undefined,
    impersonateClaudeCode:
      appId === "codex" &&
      category !== "official" &&
      localCodexApiFormat === "anthropic" &&
      i.codex.impersonateClaudeCode
        ? true
        : undefined,
    maxOutputTokens:
      appId === "codex" &&
      category !== "official" &&
      localCodexApiFormat === "anthropic" &&
      i.codex.maxOutputTokens.trim() !== "" &&
      Number(i.codex.maxOutputTokens) > 0
        ? Number(i.codex.maxOutputTokens)
        : undefined,
    isFullUrl:
      i.supportsFullUrl && category !== "official" && i.isFullUrl
        ? true
        : undefined,
  };
  if (!i.codexOauth.enabled && "codexFastMode" in nextMeta) {
    delete nextMeta.codexFastMode;
  }
  return nextMeta;
}

const base: LegacyInput = {
  appId: "claude",
  category: "custom",
  baseMeta: { endpointAutoSelect: false, costMultiplier: "9" },
  providerType: undefined,
  commonConfig: { claude: true, codex: false, gemini: true },
  endpointAutoSelect: true,
  copilot: { enabled: false, accountId: null },
  codexOauth: { enabled: false, accountId: null, fastMode: true },
  claude: { apiFormat: "anthropic", apiKeyField: "ANTHROPIC_API_KEY" },
  codex: {
    apiFormat: "openai_responses",
    chatReasoning: { supportsEffort: true },
    promptCacheRouting: "auto",
    anthropicAuthField: "ANTHROPIC_API_KEY",
    impersonateClaudeCode: true,
    maxOutputTokens: " 4096 ",
  },
  customUserAgent: "  my-agent/1.0 ",
  localProxyRequestOverrides: undefined,
  pricing: {
    enabled: true,
    costMultiplier: "1.5",
    pricingModelSource: "request",
  },
  budget: { limitDailyUsd: " 5 ", limitMonthlyUsd: "", limitPolicy: "block" },
  supportsFullUrl: true,
  isFullUrl: true,
};

function* grid(): Generator<LegacyInput> {
  const apps = [
    "claude",
    "codex",
    "gemini",
    "grokbuild",
    "opencode",
    "openclaw",
    "hermes",
    "claude-desktop",
  ] as const;
  const categories = ["custom", "official", undefined] as const;
  const codexFormats = [
    "openai_responses",
    "openai_chat",
    "anthropic",
  ] as const;
  for (const appId of apps)
    for (const category of categories)
      for (const apiFormat of codexFormats)
        for (const oauth of [false, true])
          for (const copilot of [false, true])
            for (const variant of [0, 1]) {
              yield {
                ...base,
                appId,
                category,
                providerType: variant ? "github_copilot" : undefined,
                baseMeta: variant ? undefined : base.baseMeta,
                copilot: {
                  enabled: copilot,
                  accountId: variant ? null : "gh-1",
                },
                codexOauth: {
                  enabled: oauth,
                  accountId: variant ? "cx-1" : null,
                  fastMode: variant === 0,
                },
                claude: {
                  apiFormat: variant ? "openai_chat" : "anthropic",
                  apiKeyField: variant
                    ? "ANTHROPIC_AUTH_TOKEN"
                    : "ANTHROPIC_API_KEY",
                },
                codex: {
                  ...base.codex,
                  apiFormat,
                  chatReasoning: variant ? {} : { supportsThinking: true },
                  promptCacheRouting: variant ? "auto" : "session",
                  anthropicAuthField: variant
                    ? "ANTHROPIC_AUTH_TOKEN"
                    : "ANTHROPIC_API_KEY",
                  impersonateClaudeCode: variant === 0,
                  maxOutputTokens: variant ? "0" : "8192",
                },
                customUserAgent: variant ? "   " : "ua",
                pricing: variant
                  ? { enabled: false, pricingModelSource: "inherit" }
                  : base.pricing,
                budget: variant
                  ? {
                      limitDailyUsd: "",
                      limitMonthlyUsd: " 20",
                      limitPolicy: "warn",
                    }
                  : base.budget,
                supportsFullUrl: appId === "claude" || appId === "codex",
                isFullUrl: variant === 0,
              } as LegacyInput;
            }
}

describe("buildProviderMeta (REF-19)", () => {
  it("matches the legacy inline implementation on the whole input grid", () => {
    let n = 0;
    for (const input of grid()) {
      expect(buildProviderMeta(toInput(input))).toStrictEqual(
        legacyBuild(input),
      );
      n++;
    }
    expect(n).toBe(8 * 3 * 3 * 2 * 2 * 2);
  });

  it("writes codex+anthropic overrides only for custom codex providers", () => {
    const meta = buildProviderMeta(
      toInput({
        ...base,
        appId: "codex",
        codex: { ...base.codex, apiFormat: "anthropic" },
      }),
    );
    expect(meta.apiFormat).toBe("anthropic");
    expect(meta.apiKeyField).toBe("ANTHROPIC_API_KEY");
    expect(meta.impersonateClaudeCode).toBe(true);
    expect(meta.maxOutputTokens).toBe(4096);
    expect(meta.customUserAgent).toBe("my-agent/1.0");

    const official = buildProviderMeta(
      toInput({
        ...base,
        appId: "codex",
        category: "official",
        codex: { ...base.codex, apiFormat: "anthropic" },
      }),
    );
    expect(official.apiFormat).toBeUndefined();
    expect(official.impersonateClaudeCode).toBeUndefined();
    expect(official.customUserAgent).toBeUndefined();
  });

  it("drops codexFastMode unless the provider uses Codex OAuth", () => {
    expect("codexFastMode" in buildProviderMeta(toInput(base))).toBe(false);
    const oauth = buildProviderMeta(
      toInput({
        ...base,
        codexOauth: { enabled: true, accountId: "a", fastMode: true },
      }),
    );
    expect(oauth.codexFastMode).toBe(true);
    expect(oauth.authBinding).toEqual({
      source: "managed_account",
      authProvider: "codex_oauth",
      accountId: "a",
    });
  });

  it("normalizes codex chat reasoning", () => {
    expect(normalizeCodexChatReasoningForSave(undefined)).toBeUndefined();
    expect(normalizeCodexChatReasoningForSave({})).toBeUndefined();
    expect(
      normalizeCodexChatReasoningForSave({ supportsEffort: true }),
    ).toEqual({
      supportsThinking: true,
      supportsEffort: true,
      thinkingParam: "thinking",
      effortParam: "reasoning_effort",
      effortValueMode: "passthrough",
      outputFormat: "auto",
    });
  });
});
