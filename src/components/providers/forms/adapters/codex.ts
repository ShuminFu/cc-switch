import type { TFunction } from "i18next";
import {
  codexProviderPresets,
  type CodexProviderPreset,
} from "@/config/codexProviderPresets";
import { getCodexCustomTemplate } from "@/config/codexTemplates";
import type {
  ClaudeApiKeyField,
  CodexApiFormat,
  CodexCatalogModel,
  CodexChatReasoning,
  PromptCacheRoutingMode,
  ProviderCategory,
  ProviderMeta,
} from "@/types";
import {
  codexApiFormatFromWireApi,
  extractCodexWireApi,
  extractCodexModelName,
  setCodexModelName as setCodexModelNameInConfig,
  setCodexWireApi,
} from "@/utils/providerConfigUtils";
import { CODEX_DEFAULT_CONFIG } from "../helpers/opencodeFormUtils";
import { codexPresetFormValues } from "./presetValues";
import {
  mergeSubmitValues,
  requestOptionsSubmitValues,
  wantsEndpointAndKey,
  type RequestOptionsState,
} from "./submitValues";
import type { AppFormAdapter, AppSubmitValues } from "./types";

export const normalizeCodexCatalogModelsForSave = (
  models: CodexCatalogModel[],
): CodexCatalogModel[] => {
  const seen = new Set<string>();
  const normalized: CodexCatalogModel[] = [];

  for (const item of models) {
    const model = item.model.trim();
    if (!model || seen.has(model)) continue;
    seen.add(model);

    const displayName = item.displayName?.trim();
    const rawContextWindow = String(item.contextWindow ?? "").replace(
      /[^\d]/g,
      "",
    );
    const contextWindow = rawContextWindow
      ? Number.parseInt(rawContextWindow, 10)
      : undefined;

    const inputModalities = item.inputModalities?.filter(
      (m) => typeof m === "string" && m.trim(),
    );

    const baseInstructions = item.baseInstructions?.trim();

    normalized.push({
      model,
      ...(displayName ? { displayName } : {}),
      ...(contextWindow && contextWindow > 0 ? { contextWindow } : {}),
      // Native Responses profile overrides (ignored by the chat/proxy profile).
      ...(typeof item.supportsParallelToolCalls === "boolean"
        ? { supportsParallelToolCalls: item.supportsParallelToolCalls }
        : {}),
      ...(inputModalities && inputModalities.length > 0
        ? { inputModalities }
        : {}),
      ...(baseInstructions ? { baseInstructions } : {}),
    });
  }

  return normalized;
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

export interface CodexFormState {
  category: ProviderCategory | undefined;
  /** auth.json text. */
  auth: string;
  /** config.toml text. */
  config: string;
  baseUrl: string;
  apiKey: string;
  catalogModels: CodexCatalogModel[];
}

export interface CodexMetaState {
  category: ProviderCategory | undefined;
  apiFormat: CodexApiFormat;
  chatReasoning: CodexChatReasoning;
  promptCacheRouting: PromptCacheRoutingMode;
  anthropicAuthField: ClaudeApiKeyField;
  impersonateClaudeCode: boolean;
  /** Raw input; empty string means "use the default". */
  maxOutputTokens: string;
}

/** Everything the Codex section hands over on submit. */
export interface CodexSubmitState extends CodexFormState, CodexMetaState {
  requestOptions: RequestOptionsState;
  useCommonConfig: boolean;
}

/** The Codex state a preset (or the custom template) starts from. */
export interface CodexPresetState {
  auth: Record<string, unknown>;
  config: string;
  catalog?: CodexCatalogModel[];
  chatReasoning: CodexChatReasoning;
  promptCacheRouting: PromptCacheRoutingMode;
  apiFormat: CodexApiFormat;
}

export const codexFormAdapter = {
  appId: "codex" as const,
  defaultConfig: CODEX_DEFAULT_CONFIG,
  presetEntries: () =>
    codexProviderPresets.map((preset, index) => ({
      id: `codex-${index}`,
      preset,
    })),
  validate: (state: Pick<CodexFormState, "baseUrl" | "apiKey">) => {
    const issues: string[] = [];
    if (!state.baseUrl.trim()) issues.push("providerForm.endpointRequired");
    if (!state.apiKey.trim()) issues.push("providerForm.apiKeyRequired");
    return issues;
  },
  /**
   * `{ auth, config, modelCatalog? }`. Non-official providers are written
   * with wire_api = "responses"; a filled model mapping is persisted and,
   * when the TOML has no default model, its first row becomes the default.
   */
  toSettingsConfig: (state: CodexFormState, fallback: string) => {
    try {
      const authJson = JSON.parse(state.auth);
      const isOfficial = state.category === "official";
      let config =
        !isOfficial && (state.config ?? "").trim()
          ? setCodexWireApi(state.config ?? "", "responses")
          : (state.config ?? "");
      const catalogModels = !isOfficial
        ? normalizeCodexCatalogModelsForSave(state.catalogModels)
        : [];
      if (catalogModels.length > 0 && !extractCodexModelName(config)) {
        config = setCodexModelNameInConfig(config, catalogModels[0].model);
      }
      const configObj: {
        auth: unknown;
        config: string;
        modelCatalog?: { models: CodexCatalogModel[] };
      } = { auth: authJson, config };
      if (catalogModels.length > 0) {
        configObj.modelCatalog = { models: catalogModels };
      }
      return JSON.stringify(configObj);
    } catch {
      return fallback;
    }
  },
  /** Codex-specific provider meta (undefined fields are not persisted). */
  metaFields: (state: CodexMetaState): Partial<ProviderMeta> => {
    const custom = state.category !== "official";
    const chat = custom && state.apiFormat === "openai_chat";
    const anthropic = custom && state.apiFormat === "anthropic";
    return {
      codexChatReasoning: chat
        ? normalizeCodexChatReasoningForSave(state.chatReasoning)
        : undefined,
      promptCacheRouting:
        chat && state.promptCacheRouting !== "auto"
          ? state.promptCacheRouting
          : undefined,
      apiFormat: custom ? state.apiFormat : undefined,
      apiKeyField:
        anthropic && state.anthropicAuthField !== "ANTHROPIC_AUTH_TOKEN"
          ? state.anthropicAuthField
          : undefined,
      impersonateClaudeCode:
        anthropic && state.impersonateClaudeCode ? true : undefined,
      maxOutputTokens:
        anthropic &&
        state.maxOutputTokens.trim() !== "" &&
        Number(state.maxOutputTokens) > 0
          ? Number(state.maxOutputTokens)
          : undefined,
    };
  },
  presetFormValues: codexPresetFormValues,
  /** auth / config / catalog / reasoning a preset (or `null`: custom) sets. */
  presetState: (preset: CodexProviderPreset | null): CodexPresetState => {
    if (!preset) {
      const template = getCodexCustomTemplate();
      return {
        auth: template.auth,
        config: template.config,
        chatReasoning: {},
        promptCacheRouting: "auto",
        apiFormat:
          codexApiFormatFromWireApi(extractCodexWireApi(template.config)) ??
          "openai_responses",
      };
    }
    const config = preset.config ?? "";
    return {
      auth: preset.auth ?? {},
      config,
      catalog: preset.modelCatalog ?? [],
      chatReasoning: preset.codexChatReasoning ?? {},
      promptCacheRouting: preset.promptCacheRouting ?? "auto",
      apiFormat:
        preset.apiFormat ??
        codexApiFormatFromWireApi(extractCodexWireApi(config)) ??
        "openai_responses",
    };
  },
  /**
   * Request options, the endpoint / key prompts, the auth + config.toml
   * settingsConfig and the Codex meta (common config, upstream format and
   * its options).
   */
  collectSubmitValues: (
    state: CodexSubmitState,
    t: TFunction,
    fallback: string,
  ): AppSubmitValues =>
    mergeSubmitValues(requestOptionsSubmitValues(state.requestOptions, t), {
      issues: wantsEndpointAndKey(state.category)
        ? codexFormAdapter.validate(state).map((key) => t(key))
        : [],
      settingsConfig: codexFormAdapter.toSettingsConfig(state, fallback),
      meta: {
        commonConfigEnabled: state.useCommonConfig,
        ...codexFormAdapter.metaFields(state),
      },
    }),
} satisfies AppFormAdapter;
