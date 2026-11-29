import type { TFunction } from "i18next";
import { describe, expect, it } from "vitest";
import { formAdapters } from "@/components/providers/forms/adapters";
import {
  APP_META_DEFAULTS,
  mergeSubmitValues,
  requestOptionsSubmitValues,
  type RequestOptionsState,
} from "@/components/providers/forms/adapters/submitValues";
import { providerKeyLockState } from "@/components/providers/forms/sections/additiveShared";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { getCodexCustomTemplate } from "@/config/codexTemplates";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import { opencodeProviderPresets } from "@/config/opencodeProviderPresets";
import { openclawProviderPresets } from "@/config/openclawProviderPresets";

const t = ((key: string, options?: Record<string, unknown>) =>
  options && "error" in options
    ? `t:${key}:${String(options.error)}`
    : `t:${key}`) as unknown as TFunction;

const requestOptions = (
  overrides: Partial<RequestOptionsState> = {},
): RequestOptionsState => ({
  category: "third_party",
  customUserAgent: "",
  headersOverride: "",
  bodyOverride: "",
  isFullUrl: false,
  ...overrides,
});

const claudeState = (
  overrides: Partial<
    Parameters<typeof formAdapters.claude.collectSubmitValues>[0]
  > = {},
) => ({
  category: "third_party" as const,
  baseUrl: "https://api.example.com",
  apiKey: "sk-test",
  isCopilot: false,
  isCodexOauth: false,
  isCopilotAuthenticated: false,
  isCodexOauthAuthenticated: false,
  missingTemplateLabel: null,
  useCommonConfig: false,
  providerType: undefined,
  githubAccountId: null,
  codexAccountId: null,
  codexFastMode: false,
  apiFormat: "anthropic" as const,
  apiKeyField: "ANTHROPIC_AUTH_TOKEN" as const,
  requestOptions: requestOptions(),
  ...overrides,
});

describe("submit contributions (CCS-213)", () => {
  it("merges parts: first blocking issue wins, issues and meta combine", () => {
    expect(
      mergeSubmitValues(
        { blockingIssue: "a", issues: ["x"], meta: { apiFormat: "anthropic" } },
        { blockingIssue: "b", issues: ["y"], providerKey: "k" },
      ),
    ).toEqual({
      blockingIssue: "a",
      issues: ["x", "y"],
      meta: { apiFormat: "anthropic" },
      providerKey: "k",
    });
  });

  it("clears every app-specific meta key by default", () => {
    for (const value of Object.values(APP_META_DEFAULTS)) {
      expect(value).toBeUndefined();
    }
    expect(Object.keys(APP_META_DEFAULTS)).toContain("codexChatReasoning");
  });

  it("request options: invalid override JSON blocks saving", () => {
    expect(
      requestOptionsSubmitValues(
        requestOptions({ headersOverride: "{not json" }),
        t,
      ).blockingIssue,
    ).toMatch(/^t:providerForm\.localProxyRequestOverridesInvalid/);
  });

  it("request options are dropped for official providers", () => {
    expect(
      requestOptionsSubmitValues(
        requestOptions({
          category: "official",
          customUserAgent: "ua",
          isFullUrl: true,
        }),
        t,
      ).meta,
    ).toEqual({
      customUserAgent: undefined,
      localProxyRequestOverrides: undefined,
      isFullUrl: undefined,
    });
    expect(
      requestOptionsSubmitValues(
        requestOptions({ customUserAgent: " ua ", isFullUrl: true }),
        t,
      ).meta,
    ).toMatchObject({ customUserAgent: "ua", isFullUrl: true });
  });

  it("claude: OAuth login is required and binds the managed account", () => {
    expect(
      formAdapters.claude.collectSubmitValues(
        claudeState({ isCopilot: true }),
        t,
      ).blockingIssue,
    ).toBe("t:copilot.loginRequired");

    const values = formAdapters.claude.collectSubmitValues(
      claudeState({
        isCodexOauth: true,
        isCodexOauthAuthenticated: true,
        codexAccountId: "acct-1",
        codexFastMode: true,
        providerType: "codex_oauth",
      }),
      t,
    );
    expect(values.blockingIssue).toBeFalsy();
    expect(values.meta).toMatchObject({
      providerType: "codex_oauth",
      authBinding: {
        source: "managed_account",
        authProvider: "codex_oauth",
        accountId: "acct-1",
      },
      codexFastMode: true,
    });
  });

  it("claude: template and endpoint / key prompts are soft issues", () => {
    const values = formAdapters.claude.collectSubmitValues(
      claudeState({ baseUrl: "", apiKey: "", missingTemplateLabel: "Region" }),
      t,
    );
    expect(values.issues).toEqual([
      "t:providerForm.fillParameter",
      "t:providerForm.endpointRequired",
      "t:providerForm.apiKeyRequired",
    ]);
    expect(values.meta).not.toHaveProperty("codexFastMode");
  });

  it("codex: contributes config JSON and the format-specific meta", () => {
    const values = formAdapters.codex.collectSubmitValues(
      {
        category: "third_party",
        auth: '{"OPENAI_API_KEY":"sk"}',
        config: 'model = "m"\n',
        baseUrl: "https://api.example.com/v1",
        apiKey: "sk",
        catalogModels: [],
        useCommonConfig: true,
        apiFormat: "openai_chat",
        chatReasoning: { supportsThinking: true },
        promptCacheRouting: "enabled",
        anthropicAuthField: "ANTHROPIC_AUTH_TOKEN",
        impersonateClaudeCode: false,
        maxOutputTokens: "",
        requestOptions: requestOptions(),
      },
      t,
      "{}",
    );
    expect(values.issues ?? []).toEqual([]);
    expect(JSON.parse(values.settingsConfig ?? "")).toMatchObject({
      auth: { OPENAI_API_KEY: "sk" },
    });
    expect(values.meta).toMatchObject({
      commonConfigEnabled: true,
      apiFormat: "openai_chat",
      promptCacheRouting: "enabled",
    });
  });

  it("codex: the custom template and presets reset the section state", () => {
    const template = getCodexCustomTemplate();
    expect(formAdapters.codex.presetState(null)).toMatchObject({
      auth: template.auth,
      config: template.config,
      chatReasoning: {},
      promptCacheRouting: "auto",
      apiFormat: "openai_responses",
    });
    const preset = codexProviderPresets.find((p) => p.modelCatalog)!;
    expect(formAdapters.codex.presetState(preset)).toMatchObject({
      catalog: preset.modelCatalog,
      apiFormat: preset.apiFormat ?? "openai_responses",
    });
  });

  it("gemini: env / config objects of a preset, empty for custom", () => {
    expect(formAdapters.gemini.presetState(null)).toEqual({
      env: {},
      config: {},
    });
    const preset = geminiProviderPresets[1];
    expect(formAdapters.gemini.presetState(preset).env).toEqual(
      (preset.settingsConfig as { env: object }).env,
    );
  });

  it("opencode: OMO providers get a generated key and their category", () => {
    const keyState = providerKeyLockState({
      providerKey: "",
      providerId: undefined,
      isEditMode: false,
      storedKeys: [],
      liveKeys: [],
      isLiveKeysLoading: false,
    });
    const omoDraft = {
      omoAgents: {},
      omoCategories: {},
      omoOtherFieldsStr: "",
    };
    const values = formAdapters.opencode.collectSubmitValues(
      {
        ...keyState,
        category: "omo",
        isEditMode: false,
        modelCount: 0,
        omoDraft,
      },
      t,
      "{}",
    );
    expect(values.blockingIssue).toBeNull();
    expect(values.providerKey).toMatch(/^omo-[0-9a-f]{8}$/);
    expect(values.presetCategory).toBe("omo");

    expect(
      formAdapters.opencode.collectSubmitValues(
        {
          ...keyState,
          category: "omo-slim",
          isEditMode: true,
          modelCount: 0,
          omoDraft: { ...omoDraft, omoOtherFieldsStr: "[1]" },
        },
        t,
        "{}",
      ),
    ).toMatchObject({
      blockingIssue: "t:omo.jsonMustBeObject",
      providerKey: undefined,
    });
  });

  it("opencode: regular providers need a key and get a model prompt", () => {
    const values = formAdapters.opencode.collectSubmitValues(
      {
        ...providerKeyLockState({
          providerKey: "taken",
          providerId: undefined,
          isEditMode: false,
          storedKeys: ["taken"],
          liveKeys: [],
          isLiveKeysLoading: false,
        }),
        category: "third_party",
        isEditMode: false,
        modelCount: 0,
        omoDraft: { omoAgents: {}, omoCategories: {}, omoOtherFieldsStr: "" },
      },
      t,
      "{}",
    );
    expect(values.blockingIssue).toBe("t:opencode.providerKeyDuplicate");
    expect(values.issues).toEqual(["t:opencode.modelsRequired"]);
    expect(formAdapters.opencode.presetState(null)).toEqual({
      omo: false,
      config: undefined,
    });
    const omoPreset = opencodeProviderPresets.find((p) => p.category === "omo");
    if (omoPreset) {
      expect(formAdapters.opencode.presetState(omoPreset)).toEqual({
        omo: true,
      });
    }
  });

  it("openclaw: suggested defaults follow the submitted provider key", () => {
    const preset = openclawProviderPresets.find(
      (p) => p.suggestedDefaults?.model?.primary,
    )!;
    const { suggestedDefaults } = formAdapters.openclaw.presetState(preset);
    const values = formAdapters.openclaw.collectSubmitValues(
      {
        ...providerKeyLockState({
          providerKey: "mine",
          providerId: undefined,
          isEditMode: false,
          storedKeys: [],
          liveKeys: [],
          isLiveKeysLoading: false,
        }),
        suggestedDefaults,
      },
      t,
    );
    expect(values.blockingIssue).toBeNull();
    expect(values.providerKey).toBe("mine");
    expect(values.suggestedDefaults?.model?.primary).toMatch(/^mine\//);
  });

  it("hermes: an edited live provider keeps its key; loading blocks", () => {
    const locked = providerKeyLockState({
      providerKey: "p1",
      providerId: "p1",
      isEditMode: true,
      storedKeys: ["p1", "p2"],
      liveKeys: ["p1"],
      isLiveKeysLoading: false,
    });
    expect(locked).toEqual({
      providerKey: "p1",
      existingKeys: ["p2"],
      isLocked: true,
      isLockStateLoading: false,
    });
    expect(
      formAdapters.hermes.collectSubmitValues(
        { ...locked, isLockStateLoading: true },
        t,
      ).blockingIssue,
    ).toBe("t:providerForm.providerKeyStatusLoading");
  });
});
