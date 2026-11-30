import { useCallback, useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import type { CodexProviderPreset } from "@/config/codexProviderPresets";
import { getCodexCustomTemplate } from "@/config/codexTemplates";
import type {
  CodexApiFormat,
  CodexCatalogModel,
  CodexChatReasoning,
  PromptCacheRoutingMode,
} from "@/types";
import { codexApiFormatFromWireApi } from "@/utils/providerConfigUtils";
import { codexTomlApi, type CodexTomlEdit } from "@/lib/api/codexToml";
import { inspectCodexToml } from "@/hooks/useCodexToml";
import CodexConfigEditor from "../CodexConfigEditor";
import { CodexFormFields } from "../CodexFormFields";
import { useApiKeyLink } from "../hooks/useApiKeyLink";
import { useCodexCommonConfig } from "../hooks/useCodexCommonConfig";
import { useCodexConfigState } from "../hooks/useCodexConfigState";
import { useCodexTomlValidation } from "../hooks/useCodexTomlValidation";
import { useSpeedTestEndpoints } from "../hooks/useSpeedTestEndpoints";
import {
  initialProxyRequestFormMeta,
  type CodexFormMeta,
  type ProviderFormMeta,
} from "./formSchema";
import {
  presetFormValues,
  SettingsConfigErrorField,
  useProxyRequestSettings,
} from "./shared";
import type {
  ProviderFormAdapterContext,
  ProviderFormAppAdapter,
  ProviderFormInitialData,
} from "./types";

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

const normalizeCodexChatReasoningForSave = (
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

function storedCodexApiFormat(
  initialData: ProviderFormInitialData | undefined,
): CodexApiFormat | undefined {
  const apiFormat = initialData?.meta?.apiFormat;
  return apiFormat === "openai_chat" ||
    apiFormat === "anthropic" ||
    apiFormat === "openai_responses"
    ? apiFormat
    : undefined;
}

/** The API format a Codex config's `wire_api` implies (read by the backend). */
async function apiFormatFromConfig(
  config: string,
): Promise<CodexApiFormat | undefined> {
  try {
    return codexApiFormatFromWireApi((await inspectCodexToml(config)).wireApi);
  } catch {
    return undefined;
  }
}

/** REF-11: the Codex `formMeta` sections, from the stored meta. */
export function initialCodexFormMeta(
  initialData: ProviderFormInitialData | undefined,
): Partial<ProviderFormMeta> {
  const meta = initialData?.meta;
  return {
    proxy: initialProxyRequestFormMeta(initialData),
    codex: {
      // Without a stored format, `useCodexFormAdapter` derives it from the
      // config's wire_api once the backend has read it.
      apiFormat: storedCodexApiFormat(initialData) ?? "openai_responses",
      // Auth-field choice for the Anthropic Messages upstream (defaults to the Bearer form)
      anthropicAuthField:
        meta?.apiKeyField === "ANTHROPIC_API_KEY"
          ? "ANTHROPIC_API_KEY"
          : "ANTHROPIC_AUTH_TOKEN",
      // Emulate the Claude Code client: off by default, enabled only when the user explicitly turns it on (true)
      impersonateClaudeCode: meta?.impersonateClaudeCode === true,
      maxOutputTokens:
        typeof meta?.maxOutputTokens === "number" && meta.maxOutputTokens > 0
          ? String(meta.maxOutputTokens)
          : "",
      chatReasoning: meta?.codexChatReasoning ?? {},
      promptCacheRouting: meta?.promptCacheRouting ?? "auto",
    },
  };
}

const DEFAULT_CODEX_FORM_META: CodexFormMeta = {
  apiFormat: "openai_responses",
  anthropicAuthField: "ANTHROPIC_AUTH_TOKEN",
  impersonateClaudeCode: false,
  maxOutputTokens: "",
  chatReasoning: {},
  promptCacheRouting: "auto",
};

/** REF-10: the Codex slice of ProviderForm. */
export function useCodexFormAdapter({
  form,
  providerId,
  isEditMode,
  initialData,
  category,
  selectedPresetId,
  presetEntries,
  isProxyTakeover,
}: ProviderFormAdapterContext): ProviderFormAppAdapter<CodexProviderPreset> {
  const { t } = useTranslation();
  const meta = initialData?.meta;
  const isOfficial = category === "official";

  const {
    codexAuth,
    codexConfig,
    codexApiKey,
    codexBaseUrl,
    codexModel,
    codexCatalogModels,
    codexAuthError,
    setCodexAuth,
    setCodexCatalogModels,
    handleCodexApiKeyChange,
    handleCodexBaseUrlChange,
    handleCodexModelChange,
    handleCodexConfigChange: originalHandleCodexConfigChange,
    resetCodexConfig,
    codexTomlEditor,
  } = useCodexConfigState({ initialData });

  const proxySettings = useProxyRequestSettings(form);

  // REF-11: the meta mirrors live in the form (`formMeta.codex`).
  const codexMeta = form.watch("formMeta.codex") ?? DEFAULT_CODEX_FORM_META;
  const setCodexMeta = useCallback(
    <K extends keyof CodexFormMeta>(key: K, value: CodexFormMeta[K]) =>
      form.setValue(`formMeta.codex.${key}`, value as never),
    [form],
  );
  const {
    apiFormat,
    anthropicAuthField,
    impersonateClaudeCode,
    maxOutputTokens,
    chatReasoning,
    promptCacheRouting,
  } = codexMeta;
  const setApiFormat = useCallback(
    (format: CodexApiFormat) => setCodexMeta("apiFormat", format),
    [setCodexMeta],
  );
  const setChatReasoning = useCallback(
    (value: CodexChatReasoning) => setCodexMeta("chatReasoning", value),
    [setCodexMeta],
  );
  const setPromptCacheRouting = useCallback(
    (mode: PromptCacheRoutingMode) => setCodexMeta("promptCacheRouting", mode),
    [setCodexMeta],
  );

  const { configError, debouncedValidate } = useCodexTomlValidation();

  // REF-17: an API format derived from a config's wire_api arrives
  // asynchronously; only the latest request (preset / reset) may apply it.
  const formatRequestRef = useRef(0);
  const deriveApiFormat = useCallback(
    (config: string, fallback: CodexApiFormat = "openai_responses") => {
      const request = ++formatRequestRef.current;
      setApiFormat(fallback);
      void apiFormatFromConfig(config).then((format) => {
        if (format && request === formatRequestRef.current) {
          setApiFormat(format);
        }
      });
    },
    [setApiFormat],
  );

  // Edit mode without a stored format: derive it from the stored wire_api.
  const initialConfigText = initialData?.settingsConfig?.config;
  const hasStoredApiFormat = storedCodexApiFormat(initialData) !== undefined;
  useEffect(() => {
    if (hasStoredApiFormat || typeof initialConfigText !== "string") return;
    deriveApiFormat(initialConfigText);
  }, [hasStoredApiFormat, initialConfigText, deriveApiFormat]);

  const handleConfigChange = useCallback(
    (value: string) => {
      originalHandleCodexConfigChange(value);
      debouncedValidate(value);
    },
    [originalHandleCodexConfigChange, debouncedValidate],
  );

  const handleApiFormatChange = useCallback(
    (format: CodexApiFormat) => {
      formatRequestRef.current += 1;
      setApiFormat(format);
      // wire_api is always "responses" for Codex; format controls proxy-layer conversion
      codexTomlEditor.apply([{ op: "setWireApi", value: "responses" }]);
    },
    [setApiFormat, codexTomlEditor],
  );

  // A new provider on the "custom" preset starts from the Codex template.
  useEffect(() => {
    if (!initialData && selectedPresetId === "custom") {
      const template = getCodexCustomTemplate();
      resetCodexConfig(template.auth, template.config);
      setChatReasoning({});
      setPromptCacheRouting("auto");
    }
  }, [
    initialData,
    selectedPresetId,
    resetCodexConfig,
    setChatReasoning,
    setPromptCacheRouting,
  ]);

  const commonConfig = useCodexCommonConfig({
    codexConfig,
    onConfigChange: handleConfigChange,
    initialData,
    initialEnabled: meta?.commonConfigEnabled,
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
    codexBaseUrl,
    initialData,
  });

  const isAnthropicUpstream = !isOfficial && apiFormat === "anthropic";
  const isChatUpstream = !isOfficial && apiFormat === "openai_chat";

  return {
    showAdvancedConfig: true,

    validate: () => {
      const issues: string[] = [];
      if (!isOfficial && category !== "cloud_provider") {
        if (!codexBaseUrl.trim()) {
          issues.push(t("providerForm.endpointRequired"));
        }
        if (!codexApiKey.trim()) {
          issues.push(t("providerForm.apiKeyRequired"));
        }
      }
      return { issues };
    },

    requestOverrides: isOfficial
      ? undefined
      : {
          headers: proxySettings.headersOverride,
          body: proxySettings.bodyOverride,
        },

    buildSettingsConfig: async (fallback) => {
      try {
        const authJson = JSON.parse(codexAuth);
        // Field edits still on their way into the TOML land first.
        let normalizedConfig = await codexTomlEditor.whenIdle();
        // 模型映射与「路由接管」解耦：对所有非官方供应商，填了就持久化
        //（Chat 生成兼容路由、原生 Responses 生成 model-catalogs.json），
        // 留空归一化为 [] 即不写。后端只看 modelCatalog.models 是否非空。
        const catalogModels = !isOfficial
          ? normalizeCodexCatalogModelsForSave(codexCatalogModels)
          : [];
        const edits: CodexTomlEdit[] = [];
        if (!isOfficial && normalizedConfig.trim()) {
          edits.push({ op: "setWireApi", value: "responses" });
        }
        // The default-model field writes the top-level `model` into the TOML
        // as the user types; only when it was left empty fall back to the
        // first catalog row so "fill mapping only" keeps its old behavior.
        if (catalogModels.length > 0) {
          const fields = await inspectCodexToml(normalizedConfig).catch(
            () => undefined,
          );
          if (fields && !fields.model) {
            edits.push({ op: "setModel", value: catalogModels[0].model });
          }
        }
        if (edits.length > 0) {
          // Invalid TOML is saved as typed (the backend validates on save).
          normalizedConfig = await codexTomlApi
            .edit(normalizedConfig, edits)
            .catch(() => normalizedConfig);
        }
        const configObj: {
          auth: unknown;
          config: string;
          modelCatalog?: { models: CodexCatalogModel[] };
        } = { auth: authJson, config: normalizedConfig };
        if (catalogModels.length > 0) {
          configObj.modelCatalog = { models: catalogModels };
        }
        return JSON.stringify(configObj);
      } catch {
        return fallback;
      }
    },

    buildMeta: () => ({
      commonConfigEnabled: commonConfig.useCommonConfig,
      codexChatReasoning: isChatUpstream
        ? normalizeCodexChatReasoningForSave(chatReasoning)
        : undefined,
      promptCacheRouting:
        isChatUpstream && promptCacheRouting !== "auto"
          ? promptCacheRouting
          : undefined,
      customUserAgent: !isOfficial
        ? proxySettings.customUserAgent.trim() || undefined
        : undefined,
      apiFormat: !isOfficial ? apiFormat : undefined,
      apiKeyField:
        isAnthropicUpstream && anthropicAuthField !== "ANTHROPIC_AUTH_TOKEN"
          ? anthropicAuthField
          : undefined,
      // Off by default; persist true only for codex+anthropic when the user explicitly enables it
      impersonateClaudeCode:
        isAnthropicUpstream && impersonateClaudeCode ? true : undefined,
      // Persist only for codex+anthropic when a positive value was entered
      maxOutputTokens:
        isAnthropicUpstream &&
        maxOutputTokens.trim() !== "" &&
        Number(maxOutputTokens) > 0
          ? Number(maxOutputTokens)
          : undefined,
      isFullUrl: !isOfficial && proxySettings.isFullUrl ? true : undefined,
    }),

    resetToCustom: () => {
      const template = getCodexCustomTemplate();
      resetCodexConfig(template.auth, template.config);
      setChatReasoning({});
      setPromptCacheRouting("auto");
      deriveApiFormat(template.config);
    },

    applyPreset: (preset) => {
      const auth = preset.auth ?? {};
      const config = preset.config ?? "";
      resetCodexConfig(auth, config, preset.modelCatalog ?? []);
      setChatReasoning(preset.codexChatReasoning ?? {});
      setPromptCacheRouting(preset.promptCacheRouting ?? "auto");
      if (preset.apiFormat) {
        formatRequestRef.current += 1;
        setApiFormat(preset.apiFormat);
      } else {
        deriveApiFormat(config);
      }
      return presetFormValues(t, preset, { auth, config });
    },

    renderFields: (shared) => (
      <CodexFormFields
        providerId={providerId}
        codexApiKey={codexApiKey}
        onApiKeyChange={handleCodexApiKeyChange}
        category={category}
        shouldShowApiKeyLink={apiKeyLink.shouldShowApiKeyLink}
        websiteUrl={apiKeyLink.websiteUrl}
        isPartner={apiKeyLink.isPartner}
        partnerPromotionKey={apiKeyLink.partnerPromotionKey}
        shouldShowSpeedTest={shared.shouldShowSpeedTest}
        codexBaseUrl={codexBaseUrl}
        onBaseUrlChange={handleCodexBaseUrlChange}
        isFullUrl={proxySettings.isFullUrl}
        onFullUrlChange={proxySettings.setIsFullUrl}
        isEndpointModalOpen={shared.isEndpointModalOpen}
        onEndpointModalToggle={shared.onEndpointModalToggle}
        onCustomEndpointsChange={
          isEditMode ? undefined : shared.setDraftCustomEndpoints
        }
        autoSelect={shared.autoSelect}
        onAutoSelectChange={shared.onAutoSelectChange}
        codexModel={codexModel}
        onModelChange={handleCodexModelChange}
        apiFormat={apiFormat}
        onApiFormatChange={handleApiFormatChange}
        anthropicAuthField={anthropicAuthField}
        onAnthropicAuthFieldChange={(field) =>
          setCodexMeta("anthropicAuthField", field)
        }
        impersonateClaudeCode={impersonateClaudeCode}
        onImpersonateClaudeCodeChange={(enabled) =>
          setCodexMeta("impersonateClaudeCode", enabled)
        }
        maxOutputTokens={maxOutputTokens}
        onMaxOutputTokensChange={(value) =>
          setCodexMeta("maxOutputTokens", value)
        }
        codexChatReasoning={chatReasoning}
        onCodexChatReasoningChange={setChatReasoning}
        promptCacheRouting={promptCacheRouting}
        onPromptCacheRoutingChange={setPromptCacheRouting}
        catalogModels={codexCatalogModels}
        onCatalogModelsChange={setCodexCatalogModels}
        speedTestEndpoints={speedTestEndpoints}
        customUserAgent={proxySettings.customUserAgent}
        onCustomUserAgentChange={proxySettings.setCustomUserAgent}
        localProxyHeadersOverride={proxySettings.headersOverride}
        onLocalProxyHeadersOverrideChange={proxySettings.setHeadersOverride}
        localProxyBodyOverride={proxySettings.bodyOverride}
        onLocalProxyBodyOverrideChange={proxySettings.setBodyOverride}
      />
    ),

    renderEditor: () => (
      <>
        <CodexConfigEditor
          authValue={codexAuth}
          configValue={codexConfig}
          providerName={form.watch("name")}
          showRemoteCompaction={!isOfficial}
          isProxyTakeover={isProxyTakeover}
          onAuthChange={setCodexAuth}
          onConfigChange={handleConfigChange}
          useCommonConfig={commonConfig.useCommonConfig}
          onCommonConfigToggle={commonConfig.handleCommonConfigToggle}
          commonConfigSnippet={commonConfig.commonConfigSnippet}
          onCommonConfigSnippetChange={
            commonConfig.handleCommonConfigSnippetChange
          }
          onCommonConfigErrorClear={commonConfig.clearCommonConfigError}
          commonConfigError={commonConfig.commonConfigError}
          authError={codexAuthError}
          configError={configError}
          tomlEditor={codexTomlEditor}
          onExtract={commonConfig.handleExtract}
          isExtracting={commonConfig.isExtracting}
        />
        <SettingsConfigErrorField />
      </>
    ),
  };
}
