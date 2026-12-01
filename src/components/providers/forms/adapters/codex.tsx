import { useCallback, useEffect, useState } from "react";
import {
  codexProviderPresets,
  type CodexProviderPreset,
} from "@/config/codexProviderPresets";
import { getCodexCustomTemplate } from "@/config/codexTemplates";
import type {
  ClaudeApiKeyField,
  CodexApiFormat,
  CodexChatReasoning,
  PromptCacheRoutingMode,
  ProviderMeta,
} from "@/types";
import {
  codexApiFormatFromWireApi,
  extractCodexWireApi,
  setCodexWireApi,
} from "@/utils/providerConfigUtils";
import CodexConfigEditor from "../CodexConfigEditor";
import { CodexFormFields } from "../CodexFormFields";
import {
  useCodexCommonConfig,
  useCodexConfigState,
  useCodexTomlValidation,
  useSpeedTestEndpoints,
} from "../hooks";
import { indexedEntries, presetFormValues } from "./presetFormValues";
import { NO_MANAGED_AUTH_SOURCE } from "./shared";
import type {
  AppFormState,
  AppStateContext,
  ProviderFormAdapter,
  ProviderFormInitialData,
} from "./types";

/** API format of an existing provider: its meta, else the wire_api in its TOML. */
function initialApiFormat(
  initialData?: ProviderFormInitialData,
): CodexApiFormat {
  const format = initialData?.meta?.apiFormat;
  if (
    format === "openai_chat" ||
    format === "anthropic" ||
    format === "openai_responses"
  ) {
    return format;
  }
  const config = initialData?.settingsConfig?.config;
  return (
    codexApiFormatFromWireApi(
      extractCodexWireApi(typeof config === "string" ? config : ""),
    ) ?? "openai_responses"
  );
}

const initialMaxOutputTokens = (meta?: ProviderMeta): string =>
  typeof meta?.maxOutputTokens === "number" && meta.maxOutputTokens > 0
    ? String(meta.maxOutputTokens)
    : "";

function useCodexAppState(ctx: AppStateContext): AppFormState {
  const { form, category, initialData, selectedPresetId, shared } = ctx;
  const meta = initialData?.meta;
  const [isEndpointModalOpen, setIsEndpointModalOpen] = useState(false);

  const [chatReasoning, setChatReasoning] = useState<CodexChatReasoning>(
    () => meta?.codexChatReasoning ?? {},
  );
  const [promptCacheRouting, setPromptCacheRouting] =
    useState<PromptCacheRoutingMode>(() => meta?.promptCacheRouting ?? "auto");
  useEffect(() => {
    setChatReasoning(initialData?.meta?.codexChatReasoning ?? {});
    setPromptCacheRouting(initialData?.meta?.promptCacheRouting ?? "auto");
  }, [initialData]);

  const {
    codexAuth,
    codexConfig,
    codexApiKey,
    codexBaseUrl,
    codexModel,
    codexCatalogModels,
    codexAuthError,
    setCodexAuth,
    setCodexConfig,
    setCodexCatalogModels,
    handleCodexApiKeyChange,
    handleCodexBaseUrlChange,
    handleCodexModelChange,
    handleCodexConfigChange: originalHandleConfigChange,
    resetCodexConfig,
  } = useCodexConfigState({ initialData });

  const [apiFormat, setApiFormat] = useState<CodexApiFormat>(() =>
    initialApiFormat(initialData),
  );
  // Auth-field choice for the Anthropic Messages upstream (defaults to the Bearer form)
  const [anthropicAuthField, setAnthropicAuthField] =
    useState<ClaudeApiKeyField>(
      meta?.apiKeyField === "ANTHROPIC_API_KEY"
        ? "ANTHROPIC_API_KEY"
        : "ANTHROPIC_AUTH_TOKEN",
    );
  // Emulate the Claude Code client: off by default, enabled only when the user explicitly turns it on (true)
  const [impersonateClaudeCode, setImpersonateClaudeCode] = useState<boolean>(
    meta?.impersonateClaudeCode === true,
  );
  // Codex → Anthropic output ceiling override (empty string = use the 8192 default).
  // Kept as a string so the numeric input can be cleared; parsed on save.
  const [maxOutputTokens, setMaxOutputTokens] = useState<string>(
    initialMaxOutputTokens(meta),
  );

  const { configError, debouncedValidate } = useCodexTomlValidation();

  const handleConfigChange = useCallback(
    (value: string) => {
      originalHandleConfigChange(value);
      debouncedValidate(value);
    },
    [originalHandleConfigChange, debouncedValidate],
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
    codexConfig,
    onConfigChange: handleConfigChange,
    initialData,
    initialEnabled: meta?.commonConfigEnabled ?? undefined,
    selectedPresetId: selectedPresetId ?? undefined,
  });

  const speedTestEndpoints = useSpeedTestEndpoints({
    appId: "codex",
    selectedPresetId,
    presetEntries: ctx.presetEntries,
    baseUrl: "",
    codexBaseUrl,
    initialData,
  });

  return {
    fields: (
      <CodexFormFields
        providerId={ctx.providerId}
        codexApiKey={codexApiKey}
        onApiKeyChange={handleCodexApiKeyChange}
        category={category}
        {...ctx.apiKeyLink}
        shouldShowSpeedTest={
          category !== "official" && category !== "cloud_provider"
        }
        codexBaseUrl={codexBaseUrl}
        onBaseUrlChange={handleCodexBaseUrlChange}
        isFullUrl={shared.isFullUrl}
        onFullUrlChange={shared.setIsFullUrl}
        isEndpointModalOpen={isEndpointModalOpen}
        onEndpointModalToggle={setIsEndpointModalOpen}
        onCustomEndpointsChange={
          ctx.isEditMode ? undefined : shared.setDraftCustomEndpoints
        }
        autoSelect={shared.endpointAutoSelect}
        onAutoSelectChange={shared.setEndpointAutoSelect}
        codexModel={codexModel}
        onModelChange={handleCodexModelChange}
        apiFormat={apiFormat}
        onApiFormatChange={handleApiFormatChange}
        anthropicAuthField={anthropicAuthField}
        onAnthropicAuthFieldChange={setAnthropicAuthField}
        impersonateClaudeCode={impersonateClaudeCode}
        onImpersonateClaudeCodeChange={setImpersonateClaudeCode}
        maxOutputTokens={maxOutputTokens}
        onMaxOutputTokensChange={setMaxOutputTokens}
        codexChatReasoning={chatReasoning}
        onCodexChatReasoningChange={setChatReasoning}
        promptCacheRouting={promptCacheRouting}
        onPromptCacheRoutingChange={setPromptCacheRouting}
        catalogModels={codexCatalogModels}
        onCatalogModelsChange={setCodexCatalogModels}
        speedTestEndpoints={speedTestEndpoints}
        customUserAgent={shared.customUserAgent}
        onCustomUserAgentChange={shared.setCustomUserAgent}
        localProxyHeadersOverride={shared.localProxyHeadersOverride}
        onLocalProxyHeadersOverrideChange={shared.setLocalProxyHeadersOverride}
        localProxyBodyOverride={shared.localProxyBodyOverride}
        onLocalProxyBodyOverrideChange={shared.setLocalProxyBodyOverride}
      />
    ),
    configEditor: (
      <>
        <CodexConfigEditor
          authValue={codexAuth}
          configValue={codexConfig}
          providerName={form.watch("name")}
          showRemoteCompaction={category !== "official"}
          isProxyTakeover={ctx.isProxyTakeover}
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
          onExtract={commonConfig.handleExtract}
          isExtracting={commonConfig.isExtracting}
        />
        {ctx.settingsConfigErrorField}
      </>
    ),
    applyPreset: (entry) => {
      const preset = entry.preset as CodexProviderPreset;
      const auth = preset.auth ?? {};
      const config = preset.config ?? "";

      resetCodexConfig(auth, config, preset.modelCatalog ?? []);
      setChatReasoning(preset.codexChatReasoning ?? {});
      setPromptCacheRouting(preset.promptCacheRouting ?? "auto");
      setApiFormat(
        preset.apiFormat ??
          codexApiFormatFromWireApi(extractCodexWireApi(config)) ??
          "openai_responses",
      );

      return presetFormValues(
        preset,
        ctx.t,
        JSON.stringify({ auth, config }, null, 2),
      );
    },
    resetForCustom: () => {
      const template = getCodexCustomTemplate();
      resetCodexConfig(template.auth, template.config);
      setChatReasoning({});
      setPromptCacheRouting("auto");
      setApiFormat(
        codexApiFormatFromWireApi(extractCodexWireApi(template.config)) ??
          "openai_responses",
      );
    },
    submit: () => ({
      checks: {
        credentials: {
          endpoint: codexBaseUrl,
          apiKey: codexApiKey,
          managedAuthExempt: false,
        },
      },
      managedAuth: NO_MANAGED_AUTH_SOURCE,
      settingsConfig: {
        kind: "codex",
        auth: codexAuth,
        config: codexConfig,
        catalogModels: codexCatalogModels,
      },
      meta: {
        kind: "codex",
        commonConfigEnabled: commonConfig.useCommonConfig,
        apiFormat,
        chatReasoning,
        promptCacheRouting,
        anthropicAuthField,
        impersonateClaudeCode,
        maxOutputTokens,
        customUserAgent: shared.customUserAgent,
      },
    }),
  };
}

/** Codex provider form (REF-19). */
export const codexAdapter: ProviderFormAdapter = {
  capabilities: {
    fullUrl: true,
    modelRouting: true,
    localProxyOverrides: true,
    advancedConfig: true,
  },
  presetEntries: () => indexedEntries("codex", codexProviderPresets),
  useAppState: useCodexAppState,
};
