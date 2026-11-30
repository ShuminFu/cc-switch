import type { TFunction } from "i18next";
import {
  codexProviderPresets,
  type CodexProviderPreset,
} from "@/config/codexProviderPresets";
import { buildLocalProxyRequestOverrides } from "@/lib/requestOverrides";
import type {
  ClaudeApiKeyField,
  CodexApiFormat,
  CodexChatReasoning,
  PromptCacheRoutingMode,
  ProviderMeta,
} from "@/types";
import {
  codexApiFormatFromWireApi,
  extractCodexBaseUrl,
  extractCodexModelName,
  extractCodexWireApi,
} from "@/utils/providerConfigUtils";
import {
  parseGrokBuildConfig,
  updateGrokBuildConfig,
  validateGrokBuildConfig,
} from "@/utils/grokBuildConfig";
import type { AppFormAdapter, AppSubmitValues } from "./types";

export interface GrokBuildFormState {
  name: string;
  baseUrl: string;
  apiKey: string;
  /** API key env var declared in the raw config, if any. */
  envKey?: string;
  profile: string;
  contextWindow: string;
}

/** Everything the Grok Build form hands over on submit. */
export interface GrokBuildSubmitState extends GrokBuildFormState {
  /** Edited config.toml text. */
  rawConfig: string;
  upstreamModel: string;
  apiBackend: string;
  apiFormat: CodexApiFormat;
  anthropicAuthField: ClaudeApiKeyField;
  impersonateClaudeCode: boolean;
  maxOutputTokens: string;
  codexChatReasoning: CodexChatReasoning;
  promptCacheRouting: PromptCacheRoutingMode;
  isFullUrl: boolean;
  endpointAutoSelect: boolean;
  isPartner: boolean;
  partnerPromotionKey: string | undefined;
  customUserAgent: string;
  headersOverride: string;
  bodyOverride: string;
  /** Endpoints added while creating the provider. */
  draftCustomEndpoints: string[];
  /** Editing an existing provider: draft endpoints are not saved. */
  isEdit: boolean;
  initialMeta: ProviderMeta | undefined;
}

/** Form state a Codex-compatible preset sets. */
export interface GrokBuildPresetState {
  name: string;
  /** i18n key of the name, when the preset has one. */
  nameKey?: string;
  baseUrl: string;
  apiKey: string;
  /** Model of the preset config; the form keeps its own when absent. */
  upstreamModel: string | undefined;
  apiFormat: CodexApiFormat;
  apiBackend: string;
  endpointCandidates: string[];
}

export const grokApiBackendFromApiFormat = (format: CodexApiFormat): string => {
  if (format === "openai_chat") return "chat_completions";
  if (format === "anthropic") return "messages";
  return "responses";
};

/** Required fields and a positive context window (i18n keys). */
function validateGrokBuild(state: GrokBuildFormState): string[] {
  if (
    !state.name.trim() ||
    !state.baseUrl.trim() ||
    (!state.apiKey.trim() && !state.envKey?.trim()) ||
    !state.profile.trim()
  ) {
    return ["providerForm.requiredFields"];
  }
  const contextWindow = Number.parseInt(state.contextWindow, 10);
  if (!Number.isInteger(contextWindow) || contextWindow <= 0) {
    return ["grokBuild.contextWindowInvalid"];
  }
  return [];
}

/**
 * The final config.toml (structured fields written over the raw text) and
 * the provider meta. Unlike other apps every issue blocks saving.
 */
function collectGrokBuildSubmitValues(
  state: GrokBuildSubmitState,
  t: TFunction,
): AppSubmitValues {
  const name = state.name.trim();
  const [issue] = validateGrokBuild({
    ...state,
    name,
    envKey: parseGrokBuildConfig(state.rawConfig).envKey,
  });
  if (issue) return { blockingIssue: t(issue) };

  const finalConfig = updateGrokBuildConfig(state.rawConfig, {
    model: state.profile,
    upstreamModel: state.upstreamModel,
    baseUrl: state.baseUrl,
    name,
    apiKey: state.apiKey,
    apiBackend: state.apiBackend,
    contextWindow: Number.parseInt(state.contextWindow, 10),
  });
  const configError = validateGrokBuildConfig(finalConfig);
  if (configError) {
    return {
      blockingIssue: t("grokBuild.invalidToml", { error: configError }),
    };
  }

  const requestOverrides = buildLocalProxyRequestOverrides(
    state.headersOverride,
    state.bodyOverride,
  );
  if (requestOverrides.error) {
    return { blockingIssue: requestOverrides.error };
  }

  const parsedMaxOutputTokens = Number.parseInt(state.maxOutputTokens, 10);
  const initialMeta = { ...(state.initialMeta ?? {}) };
  delete initialMeta.custom_endpoints;
  const meta: ProviderMeta = {
    ...initialMeta,
    apiFormat: state.apiFormat,
    apiKeyField: state.anthropicAuthField,
    isFullUrl: state.isFullUrl,
    endpointAutoSelect: state.endpointAutoSelect,
    isPartner: state.isPartner,
    partnerPromotionKey: state.partnerPromotionKey,
    impersonateClaudeCode: state.impersonateClaudeCode,
    promptCacheRouting: state.promptCacheRouting,
    codexChatReasoning: state.codexChatReasoning,
    customUserAgent: state.customUserAgent.trim() || undefined,
    localProxyRequestOverrides: requestOverrides.overrides,
    maxOutputTokens:
      Number.isInteger(parsedMaxOutputTokens) && parsedMaxOutputTokens > 0
        ? parsedMaxOutputTokens
        : undefined,
  };
  if (!state.isEdit && state.draftCustomEndpoints.length > 0) {
    meta.custom_endpoints = Object.fromEntries(
      state.draftCustomEndpoints.map((url) => [
        url,
        { url, addedAt: Date.now(), lastUsed: undefined },
      ]),
    );
  }

  return {
    settingsConfig: JSON.stringify({ config: finalConfig }),
    meta,
  };
}

/**
 * Grok Build form logic (CCS-213, CCS-614). The form keeps its own layout
 * (a config.toml editor with Codex-style fields) but submits through this
 * adapter like every other app.
 */
export const grokBuildFormAdapter = {
  appId: "grokbuild" as const,
  /** Codex-compatible third-party presets (official ones need Codex auth). */
  presetEntries: () =>
    codexProviderPresets
      .map((preset, index) => ({ id: `grokbuild-${index}`, preset }))
      .filter(
        ({ preset }) => preset.category !== "official" && !preset.isOfficial,
      ),
  validate: validateGrokBuild,
  presetState: (preset: CodexProviderPreset): GrokBuildPresetState => {
    const apiFormat =
      preset.apiFormat ??
      codexApiFormatFromWireApi(extractCodexWireApi(preset.config)) ??
      "openai_responses";
    return {
      name: preset.name,
      nameKey: preset.nameKey,
      baseUrl: extractCodexBaseUrl(preset.config) ?? "",
      apiKey:
        "auth" in preset && typeof preset.auth?.OPENAI_API_KEY === "string"
          ? preset.auth.OPENAI_API_KEY
          : "",
      upstreamModel: extractCodexModelName(preset.config) ?? undefined,
      apiFormat,
      apiBackend: grokApiBackendFromApiFormat(apiFormat),
      endpointCandidates: preset.endpointCandidates ?? [],
    };
  },
  collectSubmitValues: collectGrokBuildSubmitValues,
} satisfies AppFormAdapter;
