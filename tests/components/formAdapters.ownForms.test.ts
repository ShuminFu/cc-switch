import type { TFunction } from "i18next";
import { parse as parseToml } from "smol-toml";
import { describe, expect, it } from "vitest";
import {
  claudeDesktopFormAdapter,
  formAdapters,
  grokBuildFormAdapter,
  type ClaudeDesktopSubmitState,
  type GrokBuildSubmitState,
} from "@/components/providers/forms/adapters";
import { createRouteRow } from "@/components/providers/forms/helpers/claudeDesktopRoutes";
import { claudeDesktopProviderPresets } from "@/config/claudeDesktopProviderPresets";

const t = ((key: string, options?: Record<string, unknown>) =>
  options?.error ? `${key}:${options.error}` : key) as unknown as TFunction;

const desktopState = (
  patch: Partial<ClaudeDesktopSubmitState> = {},
): ClaudeDesktopSubmitState => ({
  name: "Relay",
  isOfficial: false,
  usesManagedOAuth: false,
  baseUrl: "https://relay.example.com/",
  apiKey: " sk-1 ",
  apiKeyField: "ANTHROPIC_AUTH_TOKEN",
  mode: "direct",
  apiFormat: "openai_chat",
  routes: [],
  providerType: undefined,
  githubAccountId: null,
  codexAccountId: null,
  codexFastMode: false,
  presetCategory: undefined,
  initialSettingsConfig: undefined,
  initialMeta: undefined,
  ...patch,
});

const row = (
  route: string,
  model = "",
  labelOverride = "",
  supports1m = false,
) => createRouteRow({ route, model, labelOverride, supports1m });

describe("Claude Desktop adapter (CCS-614)", () => {
  it("is registered with the other apps", () => {
    expect(formAdapters["claude-desktop"]).toBe(claudeDesktopFormAdapter);
    expect(claudeDesktopFormAdapter.presetEntries()).toHaveLength(
      claudeDesktopProviderPresets.length,
    );
  });

  it("blocks on missing name, endpoint and key in that order", () => {
    const collect = (patch: Partial<ClaudeDesktopSubmitState>) =>
      claudeDesktopFormAdapter.collectSubmitValues(desktopState(patch), t)
        .blockingIssue;
    expect(collect({ name: " " })).toBe("providerForm.fillSupplierName");
    expect(collect({ baseUrl: "" })).toBe(
      "providerForm.fetchModelsNeedEndpoint",
    );
    expect(collect({ apiKey: "" })).toBe("providerForm.fetchModelsNeedApiKey");
    expect(collect({ apiKey: "", usesManagedOAuth: true })).toBeUndefined();
  });

  it("writes the trimmed endpoint and key under the chosen field", () => {
    const result = claudeDesktopFormAdapter.collectSubmitValues(
      desktopState({
        apiKeyField: "ANTHROPIC_API_KEY",
        initialSettingsConfig: {
          env: { ANTHROPIC_AUTH_TOKEN: "old", KEEP: "1" },
        },
        routes: [row("claude-sonnet-4-6"), row("  ")],
      }),
      t,
    );
    expect(JSON.parse(result.settingsConfig!)).toEqual({
      env: {
        KEEP: "1",
        ANTHROPIC_BASE_URL: "https://relay.example.com",
        ANTHROPIC_API_KEY: "sk-1",
      },
    });
    expect(result.meta).toMatchObject({
      claudeDesktopMode: "direct",
      apiFormat: "anthropic",
      claudeDesktopModelRoutes: {
        "claude-sonnet-4-6": { model: "claude-sonnet-4-6" },
      },
    });
  });

  it("fills empty proxy tiers from the first configured one", () => {
    const result = claudeDesktopFormAdapter.collectSubmitValues(
      desktopState({
        mode: "proxy",
        routes: [
          row("claude-sonnet-x", "up-1", "", true),
          row("claude-opus-x", ""),
        ],
      }),
      t,
    );
    expect(result.meta?.apiFormat).toBe("openai_chat");
    expect(result.meta?.claudeDesktopModelRoutes).toEqual({
      "claude-sonnet-x": {
        model: "up-1",
        labelOverride: "up-1",
        supports1m: true,
      },
      "claude-opus-x": {
        model: "up-1",
        labelOverride: "up-1",
        supports1m: true,
      },
    });
    expect(
      claudeDesktopFormAdapter.collectSubmitValues(
        desktopState({ mode: "proxy", routes: [row("claude-sonnet-x")] }),
        t,
      ).blockingIssue,
    ).toBe("claudeDesktop.routesRequired");
  });

  it("binds Codex OAuth accounts and keeps fast mode", () => {
    const result = claudeDesktopFormAdapter.collectSubmitValues(
      desktopState({
        usesManagedOAuth: true,
        apiKey: "",
        providerType: "codex_oauth",
        codexAccountId: "acc-1",
        codexFastMode: true,
        presetCategory: "third_party",
        initialMeta: { isFullUrl: true },
      }),
      t,
    );
    expect(result.meta).toMatchObject({
      providerType: "codex_oauth",
      authBinding: {
        source: "managed_account",
        authProvider: "codex_oauth",
        accountId: "acc-1",
      },
      codexFastMode: true,
    });
    expect(result.meta).not.toHaveProperty("isFullUrl");
    expect(result.presetCategory).toBe("third_party");
  });

  it("resets to the custom state and applies proxy presets as four tiers", () => {
    expect(claudeDesktopFormAdapter.presetState(null)).toEqual({
      baseUrl: "",
      apiKey: "",
      apiKeyField: "ANTHROPIC_AUTH_TOKEN",
      apiFormat: "anthropic",
      mode: "direct",
      routes: [],
    });
    const proxyPreset = claudeDesktopProviderPresets.find(
      (preset) => preset.mode === "proxy" && preset.modelRoutes?.length,
    )!;
    const state = claudeDesktopFormAdapter.presetState(proxyPreset);
    expect(state.mode).toBe("proxy");
    expect(state.routes).toHaveLength(4);
    expect(state.baseUrl).toBe(proxyPreset.baseUrl);
  });
});

const grokState = (
  patch: Partial<GrokBuildSubmitState> = {},
): GrokBuildSubmitState => ({
  name: " Relay ",
  baseUrl: "https://relay.example.com/v1",
  apiKey: "sk",
  profile: "grok-4.5",
  contextWindow: "500000",
  rawConfig: "",
  upstreamModel: "grok-4.5",
  apiBackend: "responses",
  apiFormat: "openai_responses",
  anthropicAuthField: "ANTHROPIC_AUTH_TOKEN",
  impersonateClaudeCode: false,
  maxOutputTokens: "",
  codexChatReasoning: {},
  promptCacheRouting: "auto",
  isFullUrl: false,
  endpointAutoSelect: true,
  isPartner: false,
  partnerPromotionKey: undefined,
  customUserAgent: "  ",
  headersOverride: "",
  bodyOverride: "",
  draftCustomEndpoints: [],
  isEdit: false,
  initialMeta: undefined,
  ...patch,
});

describe("Grok Build adapter (CCS-614)", () => {
  it("builds config.toml and meta", () => {
    const result = grokBuildFormAdapter.collectSubmitValues(
      grokState({
        maxOutputTokens: "4096",
        draftCustomEndpoints: ["https://alt.example.com/v1"],
      }),
      t,
    );
    expect(result.blockingIssue).toBeUndefined();
    const config = parseToml(
      JSON.parse(result.settingsConfig!).config,
    ) as Record<string, Record<string, Record<string, unknown>>>;
    expect(config.model["grok-4.5"]).toMatchObject({
      base_url: "https://relay.example.com/v1",
      name: "Relay",
      context_window: 500000,
    });
    expect(result.meta).toMatchObject({
      maxOutputTokens: 4096,
      customUserAgent: undefined,
      custom_endpoints: {
        "https://alt.example.com/v1": { url: "https://alt.example.com/v1" },
      },
    });
  });

  it("blocks on validation and bad request overrides", () => {
    const collect = (patch: Partial<GrokBuildSubmitState>) =>
      grokBuildFormAdapter.collectSubmitValues(grokState(patch), t)
        .blockingIssue;
    expect(collect({ profile: "" })).toBe("providerForm.requiredFields");
    expect(collect({ contextWindow: "0" })).toBe(
      "grokBuild.contextWindowInvalid",
    );
    expect(collect({ headersOverride: "{" })).toBeTruthy();
  });

  it("does not save draft endpoints when editing", () => {
    const result = grokBuildFormAdapter.collectSubmitValues(
      grokState({
        isEdit: true,
        draftCustomEndpoints: ["https://alt.example.com/v1"],
        initialMeta: {
          custom_endpoints: { x: { url: "x", addedAt: 1 } },
        },
      }),
      t,
    );
    expect(result.meta?.custom_endpoints).toBeUndefined();
  });

  it("maps a preset's API format onto the Grok backend", () => {
    const entries = grokBuildFormAdapter.presetEntries();
    expect(entries.every(({ id }) => id.startsWith("grokbuild-"))).toBe(true);
    for (const { preset } of entries) {
      const state = grokBuildFormAdapter.presetState(preset);
      expect(state.apiBackend).toBe(
        state.apiFormat === "openai_chat"
          ? "chat_completions"
          : state.apiFormat === "anthropic"
            ? "messages"
            : "responses",
      );
    }
  });
});
