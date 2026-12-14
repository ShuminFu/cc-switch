import { describe, expect, it } from "vitest";
import {
  EMPTY_EDITOR_META_PATCH,
  buildClaudeMetaPatch,
  buildCodexMetaPatch,
  buildProviderMeta,
  normalizeCodexChatReasoningForSave,
  resolveManagedProviderFlags,
  type CodexMetaInput,
  type ProviderMetaInput,
} from "@/components/providers/forms/helpers/buildProviderMeta";

/** CCS-098: the submit meta builders are pure and unit-testable. */

const codexInput = (
  overrides: Partial<CodexMetaInput> = {},
): CodexMetaInput => ({
  category: "third_party",
  useCommonConfig: true,
  apiFormat: "anthropic",
  chatReasoning: {},
  promptCacheRouting: "auto",
  anthropicAuthField: "ANTHROPIC_API_KEY",
  impersonateClaudeCode: true,
  maxOutputTokens: "4096",
  isFullUrl: true,
  customUserAgent: " ua ",
  localProxyRequestOverrides: { headers: { a: "1" } },
  ...overrides,
});

const metaInput = (
  overrides: Partial<ProviderMetaInput> = {},
): ProviderMetaInput => ({
  baseMeta: {
    notes: "x",
    codexFastMode: true,
  } as ProviderMetaInput["baseMeta"],
  activePreset: null,
  endpointAutoSelect: true,
  flags: { isCopilotProvider: false, isCodexOauthProvider: false },
  selectedGitHubAccountId: null,
  selectedCodexAccountId: null,
  codexFastMode: false,
  pricing: { enabled: false, pricingModelSource: "inherit" },
  editorPatch: {},
  ...overrides,
});

describe("buildClaudeMetaPatch", () => {
  it("keeps custom-provider options for non-official categories", () => {
    expect(
      buildClaudeMetaPatch({
        category: "third_party",
        useCommonConfig: false,
        apiFormat: "openai_chat",
        apiKeyField: "ANTHROPIC_API_KEY",
        isFullUrl: true,
        customUserAgent: "  ",
        localProxyRequestOverrides: { body: { x: 1 } },
      }),
    ).toEqual({
      commonConfigEnabled: false,
      customUserAgent: undefined,
      localProxyRequestOverrides: { body: { x: 1 } },
      apiFormat: "openai_chat",
      apiKeyField: "ANTHROPIC_API_KEY",
      isFullUrl: true,
    });
  });

  it("drops them for official providers and stores the default key field as unset", () => {
    expect(
      buildClaudeMetaPatch({
        category: "official",
        useCommonConfig: true,
        apiFormat: "openai_chat",
        apiKeyField: "ANTHROPIC_AUTH_TOKEN",
        isFullUrl: true,
        customUserAgent: "ua",
      }),
    ).toEqual({
      commonConfigEnabled: true,
      customUserAgent: undefined,
      localProxyRequestOverrides: undefined,
      apiFormat: undefined,
      apiKeyField: undefined,
      isFullUrl: undefined,
    });
  });
});

describe("buildCodexMetaPatch", () => {
  it("persists anthropic-upstream options only for the anthropic format", () => {
    const patch = buildCodexMetaPatch(codexInput());
    expect(patch).toMatchObject({
      apiFormat: "anthropic",
      apiKeyField: "ANTHROPIC_API_KEY",
      impersonateClaudeCode: true,
      maxOutputTokens: 4096,
      customUserAgent: "ua",
      codexChatReasoning: undefined,
      promptCacheRouting: undefined,
    });

    const chat = buildCodexMetaPatch(
      codexInput({
        apiFormat: "openai_chat",
        chatReasoning: { supportsEffort: true },
        promptCacheRouting: "disabled",
      }),
    );
    expect(chat).toMatchObject({
      apiFormat: "openai_chat",
      apiKeyField: undefined,
      impersonateClaudeCode: undefined,
      maxOutputTokens: undefined,
      promptCacheRouting: "disabled",
      codexChatReasoning: normalizeCodexChatReasoningForSave({
        supportsEffort: true,
      }),
    });
  });

  it("ignores a non-positive output ceiling", () => {
    expect(
      buildCodexMetaPatch(codexInput({ maxOutputTokens: "0" })).maxOutputTokens,
    ).toBeUndefined();
  });
});

describe("resolveManagedProviderFlags", () => {
  it("detects Copilot by preset, stored type or endpoint", () => {
    expect(
      resolveManagedProviderFlags({
        baseUrl: "https://api.githubcopilot.com",
      }).isCopilotProvider,
    ).toBe(true);
    expect(
      resolveManagedProviderFlags({
        storedProviderType: "codex_oauth",
        baseUrl: "",
      }),
    ).toEqual({ isCopilotProvider: false, isCodexOauthProvider: true });
  });
});

describe("buildProviderMeta", () => {
  it("always carries every editor-owned key and drops codexFastMode for non-OAuth providers", () => {
    const meta = buildProviderMeta(metaInput());
    for (const key of Object.keys(EMPTY_EDITOR_META_PATCH)) {
      expect(meta).toHaveProperty(key);
    }
    expect(meta).not.toHaveProperty("codexFastMode");
    expect((meta as Record<string, unknown>).notes).toBe("x");
  });

  it("binds the managed account and keeps fast mode for Codex OAuth", () => {
    const meta = buildProviderMeta(
      metaInput({
        flags: { isCopilotProvider: false, isCodexOauthProvider: true },
        selectedCodexAccountId: "acc",
        codexFastMode: true,
      }),
    );
    expect(meta.authBinding).toEqual({
      source: "managed_account",
      authProvider: "codex_oauth",
      accountId: "acc",
    });
    expect(meta.codexFastMode).toBe(true);
  });

  it("takes partner metadata from the preset and pricing only when enabled", () => {
    const meta = buildProviderMeta(
      metaInput({
        activePreset: { isPartner: true, partnerPromotionKey: "p" },
        pricing: {
          enabled: true,
          costMultiplier: "2",
          pricingModelSource: "inherit",
        },
        editorPatch: { apiFormat: "anthropic" },
      }),
    );
    expect(meta).toMatchObject({
      isPartner: true,
      partnerPromotionKey: "p",
      costMultiplier: "2",
      pricingModelSource: undefined,
      apiFormat: "anthropic",
    });
  });
});

describe("buildProviderMeta full payloads (CCS-194)", () => {
  it("Claude official: no custom-provider fields", () => {
    const meta = buildProviderMeta(
      metaInput({
        baseMeta: undefined,
        editorPatch: buildClaudeMetaPatch({
          category: "official",
          useCommonConfig: false,
          apiFormat: "anthropic",
          apiKeyField: "ANTHROPIC_AUTH_TOKEN",
          isFullUrl: false,
          customUserAgent: "",
        }),
      }),
    );
    expect(JSON.parse(JSON.stringify(meta))).toEqual({
      endpointAutoSelect: true,
      commonConfigEnabled: false,
    });
  });

  it("edit mode keeps meta fields the editor does not own", () => {
    const meta = buildProviderMeta(
      metaInput({
        baseMeta: {
          notes: "x",
          someFutureField: { nested: true },
        } as unknown as ProviderMetaInput["baseMeta"],
      }),
    );
    expect(meta).toMatchObject({
      notes: "x",
      someFutureField: { nested: true },
    });
  });
});
