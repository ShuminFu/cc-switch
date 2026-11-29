import { useCallback, useEffect, useState } from "react";
import type {
  ClaudeApiKeyField,
  CodexApiFormat,
  CodexCatalogModel,
  CodexChatReasoning,
  PromptCacheRoutingMode,
} from "@/types";
import {
  codexProviderPresets,
  type CodexProviderPreset,
} from "@/config/codexProviderPresets";
import { getCodexCustomTemplate } from "@/config/codexTemplates";
import {
  codexApiFormatFromWireApi,
  extractCodexBaseUrl,
  extractCodexModelName,
  extractCodexWireApi,
  setCodexModelName,
  setCodexWireApi,
} from "@/utils/providerConfigUtils";
import {
  normalizeCodexCatalogModelsForSave,
  normalizeCodexChatReasoningForSave,
} from "@/utils/codexCatalogUtils";
import CodexConfigEditor from "../CodexConfigEditor";
import { CodexFormFields } from "../CodexFormFields";
import { CODEX_DEFAULT_CONFIG } from "../helpers/opencodeFormUtils";
import {
  useApiKeyLink,
  useCodexCommonConfig,
  useCodexConfigState,
  useCodexTomlValidation,
  useSpeedTestEndpoints,
} from "../hooks";
import {
  buildExtrasOverrides,
  categoryOrOfficial,
  extrasFieldProps,
  extrasMeta,
  presetEndpointCandidates,
  presetFormValues,
  SettingsConfigErrorField,
  useLocalProxyExtras,
} from "./shared";
import {
  defineStrategy,
  type ProviderFormInitialData,
  type StrategyContext,
  type StrategyViewProps,
} from "./types";

function initialCodexApiFormat(
  initialData: ProviderFormInitialData | undefined,
): CodexApiFormat {
  const apiFormat = initialData?.meta?.apiFormat;
  if (
    apiFormat === "openai_chat" ||
    apiFormat === "anthropic" ||
    apiFormat === "openai_responses"
  ) {
    return apiFormat;
  }
  const config = initialData?.settingsConfig?.config;
  return (
    codexApiFormatFromWireApi(
      extractCodexWireApi(typeof config === "string" ? config : ""),
    ) ?? "openai_responses"
  );
}

function useCodexState(ctx: StrategyContext) {
  const { form, initialData, category, selectedPresetId, presetEntries } = ctx;

  const [chatReasoning, setChatReasoning] = useState<CodexChatReasoning>(
    () => initialData?.meta?.codexChatReasoning ?? {},
  );
  const [promptCacheRouting, setPromptCacheRouting] =
    useState<PromptCacheRoutingMode>(
      () => initialData?.meta?.promptCacheRouting ?? "auto",
    );
  useEffect(() => {
    setChatReasoning(initialData?.meta?.codexChatReasoning ?? {});
    setPromptCacheRouting(initialData?.meta?.promptCacheRouting ?? "auto");
  }, [initialData]);

  const extras = useLocalProxyExtras(initialData);
  const configState = useCodexConfigState({ initialData });
  const {
    setCodexConfig,
    handleCodexConfigChange: originalHandleCodexConfigChange,
    resetCodexConfig,
  } = configState;

  const [apiFormat, setApiFormat] = useState<CodexApiFormat>(() =>
    initialCodexApiFormat(initialData),
  );

  // Auth-field choice for the Anthropic Messages upstream (defaults to the Bearer form)
  const [anthropicAuthField, setAnthropicAuthField] =
    useState<ClaudeApiKeyField>(
      initialData?.meta?.apiKeyField === "ANTHROPIC_API_KEY"
        ? "ANTHROPIC_API_KEY"
        : "ANTHROPIC_AUTH_TOKEN",
    );

  // Emulate the Claude Code client: off by default, enabled only when the user explicitly turns it on (true)
  const [impersonateClaudeCode, setImpersonateClaudeCode] = useState<boolean>(
    initialData?.meta?.impersonateClaudeCode === true,
  );

  // Codex → Anthropic output ceiling override (empty string = use the 8192 default).
  // Kept as a string so the numeric input can be cleared; parsed on save.
  const [maxOutputTokens, setMaxOutputTokens] = useState<string>(
    typeof initialData?.meta?.maxOutputTokens === "number" &&
      initialData.meta.maxOutputTokens > 0
      ? String(initialData.meta.maxOutputTokens)
      : "",
  );

  const [isEndpointModalOpen, setIsEndpointModalOpen] = useState(false);

  const { configError, debouncedValidate } = useCodexTomlValidation();

  const handleCodexConfigChange = useCallback(
    (value: string) => {
      originalHandleCodexConfigChange(value);
      debouncedValidate(value);
    },
    [originalHandleCodexConfigChange, debouncedValidate],
  );

  const handleApiFormatChange = useCallback(
    (format: CodexApiFormat) => {
      setApiFormat(format);
      // wire_api is always "responses" for Codex; format controls proxy-layer conversion
      setCodexConfig((prev) => {
        const updated = setCodexWireApi(prev, "responses");
        debouncedValidate(updated);
        return updated;
      });
    },
    [setCodexConfig, debouncedValidate],
  );

  useEffect(() => {
    if (!initialData && selectedPresetId === "custom") {
      const template = getCodexCustomTemplate();
      resetCodexConfig(template.auth, template.config);
      setChatReasoning({});
      setPromptCacheRouting("auto");
    }
  }, [initialData, selectedPresetId, resetCodexConfig]);

  const commonConfig = useCodexCommonConfig({
    codexConfig: configState.codexConfig,
    onConfigChange: handleCodexConfigChange,
    initialData,
    initialEnabled: initialData?.meta?.commonConfigEnabled,
    selectedPresetId: selectedPresetId ?? undefined,
  });

  const apiKeyLink = useApiKeyLink({
    appId: "codex",
    category,
    selectedPresetId,
    presetEntries,
    formWebsiteUrl: form.watch("websiteUrl") || "",
  });

  const speedTestEndpoints = useSpeedTestEndpoints({
    appId: "codex",
    selectedPresetId,
    presetEntries,
    baseUrl: "",
    codexBaseUrl: configState.codexBaseUrl,
    initialData,
  });

  return {
    configState,
    handleCodexConfigChange,
    configError,
    apiFormat,
    setApiFormat,
    handleApiFormatChange,
    anthropicAuthField,
    setAnthropicAuthField,
    impersonateClaudeCode,
    setImpersonateClaudeCode,
    maxOutputTokens,
    setMaxOutputTokens,
    chatReasoning,
    setChatReasoning,
    promptCacheRouting,
    setPromptCacheRouting,
    extras,
    commonConfig,
    apiKeyLink,
    speedTestEndpoints,
    isEndpointModalOpen,
    setIsEndpointModalOpen,
  };
}

type CodexState = ReturnType<typeof useCodexState>;

function CodexFields({ state, ctx }: StrategyViewProps<CodexState>) {
  const { form, category, providerId, isEditMode } = ctx;
  const { configState, commonConfig, apiKeyLink } = state;

  return (
    <>
      <CodexFormFields
        providerId={providerId}
        codexApiKey={configState.codexApiKey}
        onApiKeyChange={configState.handleCodexApiKeyChange}
        category={category}
        shouldShowApiKeyLink={apiKeyLink.shouldShowApiKeyLink}
        websiteUrl={apiKeyLink.websiteUrl}
        isPartner={apiKeyLink.isPartner}
        partnerPromotionKey={apiKeyLink.partnerPromotionKey}
        shouldShowSpeedTest={
          category !== "official" && category !== "cloud_provider"
        }
        codexBaseUrl={configState.codexBaseUrl}
        onBaseUrlChange={configState.handleCodexBaseUrlChange}
        isEndpointModalOpen={state.isEndpointModalOpen}
        onEndpointModalToggle={state.setIsEndpointModalOpen}
        onCustomEndpointsChange={
          isEditMode ? undefined : ctx.setDraftCustomEndpoints
        }
        autoSelect={ctx.endpointAutoSelect}
        onAutoSelectChange={ctx.setEndpointAutoSelect}
        codexModel={configState.codexModel}
        onModelChange={configState.handleCodexModelChange}
        apiFormat={state.apiFormat}
        onApiFormatChange={state.handleApiFormatChange}
        anthropicAuthField={state.anthropicAuthField}
        onAnthropicAuthFieldChange={state.setAnthropicAuthField}
        impersonateClaudeCode={state.impersonateClaudeCode}
        onImpersonateClaudeCodeChange={state.setImpersonateClaudeCode}
        maxOutputTokens={state.maxOutputTokens}
        onMaxOutputTokensChange={state.setMaxOutputTokens}
        codexChatReasoning={state.chatReasoning}
        onCodexChatReasoningChange={state.setChatReasoning}
        promptCacheRouting={state.promptCacheRouting}
        onPromptCacheRoutingChange={state.setPromptCacheRouting}
        catalogModels={configState.codexCatalogModels}
        onCatalogModelsChange={configState.setCodexCatalogModels}
        speedTestEndpoints={state.speedTestEndpoints}
        {...extrasFieldProps(state.extras)}
      />

      <CodexConfigEditor
        authValue={configState.codexAuth}
        configValue={configState.codexConfig}
        providerName={form.watch("name")}
        showRemoteCompaction={category !== "official"}
        isProxyTakeover={ctx.isProxyTakeover}
        onAuthChange={configState.setCodexAuth}
        onConfigChange={state.handleCodexConfigChange}
        useCommonConfig={commonConfig.useCommonConfig}
        onCommonConfigToggle={commonConfig.handleCommonConfigToggle}
        commonConfigSnippet={commonConfig.commonConfigSnippet}
        onCommonConfigSnippetChange={
          commonConfig.handleCommonConfigSnippetChange
        }
        onCommonConfigErrorClear={commonConfig.clearCommonConfigError}
        commonConfigError={commonConfig.commonConfigError}
        authError={configState.codexAuthError}
        configError={state.configError}
        onExtract={commonConfig.handleExtract}
        isExtracting={commonConfig.isExtracting}
      />
      <SettingsConfigErrorField form={form} />
    </>
  );
}

/** Codex `settingsConfig`: `{ auth, config, modelCatalog? }`. */
function buildCodexSettingsConfig(
  state: CodexState,
  ctx: StrategyContext,
  fallback: string,
): string {
  const { codexAuth, codexConfig, codexCatalogModels } = state.configState;
  const nonOfficial = ctx.category !== "official";
  try {
    const authJson = JSON.parse(codexAuth);
    let normalizedCodexConfig =
      nonOfficial && (codexConfig ?? "").trim()
        ? setCodexWireApi(codexConfig ?? "", "responses")
        : (codexConfig ?? "");
    // 模型映射与「路由接管」解耦：对所有非官方供应商，填了就持久化
    //（Chat 生成兼容路由、原生 Responses 生成 model-catalogs.json），
    // 留空归一化为 [] 即不写。后端只看 modelCatalog.models 是否非空。
    const normalizedCatalogModels = nonOfficial
      ? normalizeCodexCatalogModelsForSave(codexCatalogModels)
      : [];
    // The default-model field writes the top-level `model` into the TOML
    // as the user types; only when it was left empty fall back to the
    // first catalog row so "fill mapping only" keeps its old behavior.
    if (
      normalizedCatalogModels.length > 0 &&
      !extractCodexModelName(normalizedCodexConfig)
    ) {
      normalizedCodexConfig = setCodexModelName(
        normalizedCodexConfig,
        normalizedCatalogModels[0].model,
      );
    }
    const configObj: {
      auth: unknown;
      config: string;
      modelCatalog?: { models: CodexCatalogModel[] };
    } = {
      auth: authJson,
      config: normalizedCodexConfig,
    };
    if (normalizedCatalogModels.length > 0) {
      configObj.modelCatalog = { models: normalizedCatalogModels };
    }
    return JSON.stringify(configObj);
  } catch {
    return fallback;
  }
}

export const codexStrategy = defineStrategy<CodexState>({
  kind: "form",
  appId: "codex",
  presets: codexProviderPresets,
  presetCategory: categoryOrOfficial,
  defaultSettings: CODEX_DEFAULT_CONFIG,
  showPricingConfig: true,
  useAppState: useCodexState,

  resetToCustom(state) {
    const template = getCodexCustomTemplate();
    state.configState.resetCodexConfig(template.auth, template.config);
    state.setChatReasoning({});
    state.setPromptCacheRouting("auto");
    state.setApiFormat(
      codexApiFormatFromWireApi(extractCodexWireApi(template.config)) ??
        "openai_responses",
    );
  },

  applyPreset(rawPreset, state, _ctx, t) {
    const preset = rawPreset as CodexProviderPreset;
    const auth = preset.auth ?? {};
    const config = preset.config ?? "";

    state.configState.resetCodexConfig(auth, config, preset.modelCatalog ?? []);
    state.setChatReasoning(preset.codexChatReasoning ?? {});
    state.setPromptCacheRouting(preset.promptCacheRouting ?? "auto");
    state.setApiFormat(
      preset.apiFormat ??
        codexApiFormatFromWireApi(extractCodexWireApi(config)) ??
        "openai_responses",
    );
    return { values: presetFormValues(preset, { auth, config }, t) };
  },

  buildRequestOverrides: (state, ctx) =>
    buildExtrasOverrides(state.extras, ctx.category),

  validate(state, ctx) {
    const { t, category } = ctx;
    const issues: string[] = [];
    if (category !== "official" && category !== "cloud_provider") {
      if (!state.configState.codexBaseUrl.trim()) {
        issues.push(t("providerForm.endpointRequired"));
      }
      if (!state.configState.codexApiKey.trim()) {
        issues.push(t("providerForm.apiKeyRequired"));
      }
    }
    return { issues };
  },

  buildSettingsConfig: (state, ctx, values) =>
    buildCodexSettingsConfig(state, ctx, values.settingsConfig.trim()),

  buildMeta(state, ctx, overrides) {
    const nonOfficial = ctx.category !== "official";
    const isChat = nonOfficial && state.apiFormat === "openai_chat";
    const isAnthropic = nonOfficial && state.apiFormat === "anthropic";
    return {
      commonConfigEnabled: state.commonConfig.useCommonConfig,
      codexChatReasoning: isChat
        ? normalizeCodexChatReasoningForSave(state.chatReasoning)
        : undefined,
      promptCacheRouting:
        isChat && state.promptCacheRouting !== "auto"
          ? state.promptCacheRouting
          : undefined,
      ...extrasMeta(state.extras, ctx.category, overrides),
      apiFormat: nonOfficial ? state.apiFormat : undefined,
      apiKeyField:
        isAnthropic && state.anthropicAuthField !== "ANTHROPIC_AUTH_TOKEN"
          ? state.anthropicAuthField
          : undefined,
      // Off by default; persist true only for codex+anthropic when the user explicitly enables it
      impersonateClaudeCode:
        isAnthropic && state.impersonateClaudeCode ? true : undefined,
      // Persist only for codex+anthropic when a positive value was entered
      maxOutputTokens:
        isAnthropic &&
        state.maxOutputTokens.trim() !== "" &&
        Number(state.maxOutputTokens) > 0
          ? Number(state.maxOutputTokens)
          : undefined,
    };
  },

  Fields: CodexFields,

  endpointCandidates: (presetId) =>
    presetEndpointCandidates("codex", codexProviderPresets, presetId),
  configEndpoints: (settingsConfig) => {
    const config = settingsConfig.config;
    const url =
      typeof config === "string" && config ? extractCodexBaseUrl(config) : "";
    return url ? [url] : [];
  },
});
