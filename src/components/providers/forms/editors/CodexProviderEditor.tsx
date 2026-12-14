import {
  forwardRef,
  useCallback,
  useEffect,
  useImperativeHandle,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import type {
  ClaudeApiKeyField,
  CodexApiFormat,
  CodexChatReasoning,
  PromptCacheRoutingMode,
} from "@/types";
import type { CodexProviderPreset } from "@/config/codexProviderPresets";
import { getCodexCustomTemplate } from "@/config/codexTemplates";
import {
  codexApiFormatFromWireApi,
  extractCodexWireApi,
  setCodexWireApi,
} from "@/utils/providerConfigUtils";
import { CodexFormFields } from "../CodexFormFields";
import CodexConfigEditor from "../CodexConfigEditor";
import {
  useCodexCommonConfig,
  useCodexConfigState,
  useCodexTomlValidation,
  useSpeedTestEndpoints,
} from "../hooks";
import { buildCodexSettings } from "../helpers/buildAppSettings";
import { buildCodexMetaPatch } from "../helpers/buildProviderMeta";
import { useRequestOverridesState } from "./useRequestOverridesState";
import { SettingsConfigErrorField } from "./SettingsConfigErrorField";
import { endpointIssues } from "./endpointIssues";
import { reportEditorError } from "./reportEditorError";
import type {
  ProviderEditorHandle,
  ProviderEditorInitialData,
  ProviderEditorProps,
} from "./types";

const resolveInitialCodexApiFormat = (
  initialData?: ProviderEditorInitialData,
): CodexApiFormat => {
  const stored = initialData?.meta?.apiFormat;
  if (
    stored === "openai_chat" ||
    stored === "anthropic" ||
    stored === "openai_responses"
  ) {
    return stored;
  }
  return (
    codexApiFormatFromWireApi(
      extractCodexWireApi(
        typeof initialData?.settingsConfig?.config === "string"
          ? initialData.settingsConfig.config
          : "",
      ),
    ) ?? "openai_responses"
  );
};

export const CodexProviderEditor = forwardRef<
  ProviderEditorHandle,
  ProviderEditorProps & { isProxyTakeover: boolean }
>(function CodexProviderEditor(
  {
    appId,
    form,
    providerId,
    initialData,
    isEditMode,
    category,
    selectedPresetId,
    presetEntries,
    apiKeyLink,
    shouldShowSpeedTest,
    endpointAutoSelect,
    onEndpointAutoSelectChange,
    onDraftCustomEndpointsChange,
    renderBasicFields,
    isProxyTakeover,
  },
  ref,
) {
  const { t } = useTranslation();

  const [localIsFullUrl, setLocalIsFullUrl] = useState<boolean>(
    () => initialData?.meta?.isFullUrl ?? false,
  );
  const [isEndpointModalOpen, setIsEndpointModalOpen] = useState(false);
  const [codexChatReasoning, setCodexChatReasoning] =
    useState<CodexChatReasoning>(
      () => initialData?.meta?.codexChatReasoning ?? {},
    );
  const [promptCacheRouting, setPromptCacheRouting] =
    useState<PromptCacheRoutingMode>(
      () => initialData?.meta?.promptCacheRouting ?? "auto",
    );
  const overrides = useRequestOverridesState(initialData?.meta, category);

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
    handleCodexConfigChange: originalHandleCodexConfigChange,
    resetCodexConfig,
  } = useCodexConfigState({ initialData });

  const [localCodexApiFormat, setLocalCodexApiFormat] =
    useState<CodexApiFormat>(() => resolveInitialCodexApiFormat(initialData));

  // Auth-field choice for the Anthropic Messages upstream (defaults to the Bearer form)
  const [localAnthropicAuthField, setLocalAnthropicAuthField] =
    useState<ClaudeApiKeyField>(() =>
      initialData?.meta?.apiKeyField === "ANTHROPIC_API_KEY"
        ? "ANTHROPIC_API_KEY"
        : "ANTHROPIC_AUTH_TOKEN",
    );

  // Emulate the Claude Code client: off by default, enabled only when the user explicitly turns it on (true)
  const [localImpersonateClaudeCode, setLocalImpersonateClaudeCode] =
    useState<boolean>(initialData?.meta?.impersonateClaudeCode === true);

  // Codex → Anthropic output ceiling override (empty string = use the 8192 default).
  // Kept as a string so the numeric input can be cleared; parsed on save.
  const [localMaxOutputTokens, setLocalMaxOutputTokens] = useState<string>(
    typeof initialData?.meta?.maxOutputTokens === "number" &&
      initialData.meta.maxOutputTokens > 0
      ? String(initialData.meta.maxOutputTokens)
      : "",
  );

  const {
    configError: codexConfigError,
    debouncedValidate,
    validateToml,
  } = useCodexTomlValidation();

  const handleCodexConfigChange = useCallback(
    (value: string) => {
      originalHandleCodexConfigChange(value);
      debouncedValidate(value);
    },
    [originalHandleCodexConfigChange, debouncedValidate],
  );

  const handleCodexApiFormatChange = useCallback(
    (format: CodexApiFormat) => {
      setLocalCodexApiFormat(format);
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
    setLocalIsFullUrl(initialData?.meta?.isFullUrl ?? false);
    setCodexChatReasoning(initialData?.meta?.codexChatReasoning ?? {});
    setPromptCacheRouting(initialData?.meta?.promptCacheRouting ?? "auto");
  }, [initialData]);

  useEffect(() => {
    if (!initialData && selectedPresetId === "custom") {
      const template = getCodexCustomTemplate();
      resetCodexConfig(template.auth, template.config);
      setCodexChatReasoning({});
      setPromptCacheRouting("auto");
    }
  }, [initialData, selectedPresetId, resetCodexConfig]);

  const {
    useCommonConfig,
    commonConfigSnippet,
    commonConfigError,
    handleCommonConfigToggle,
    handleCommonConfigSnippetChange,
    isExtracting,
    handleExtract,
    clearCommonConfigError,
  } = useCodexCommonConfig({
    codexConfig,
    onConfigChange: handleCodexConfigChange,
    initialData,
    initialEnabled: initialData?.meta?.commonConfigEnabled,
    selectedPresetId: selectedPresetId ?? undefined,
    enabled: true,
  });

  const speedTestEndpoints = useSpeedTestEndpoints({
    appId,
    selectedPresetId,
    presetEntries,
    baseUrl: "",
    codexBaseUrl,
    initialData,
  });

  const buildEditorSettings = () =>
    buildCodexSettings({
      auth: codexAuth,
      config: codexConfig ?? "",
      catalogModels: codexCatalogModels,
      category,
    });

  const fileFor = (field: "auth" | "config") =>
    field === "auth" ? "auth.json" : "config.toml";

  useImperativeHandle(ref, () => ({
    validate() {
      if (!overrides.buildOverrides()) {
        return { blocked: true, leadingIssues: [], trailingIssues: [] };
      }
      // An unparseable editor is a hard error: saving would keep stale config.
      const built = buildEditorSettings();
      if (!built.ok) {
        if (built.field === "config") {
          validateToml(codexConfig ?? "");
        }
        reportEditorError(t, fileFor(built.field), built);
        return { blocked: true, leadingIssues: [], trailingIssues: [] };
      }
      return {
        blocked: false,
        leadingIssues: [],
        trailingIssues: endpointIssues(t, category, {
          missingEndpoint: !codexBaseUrl.trim(),
          missingApiKey: !codexApiKey.trim(),
        }),
      };
    },
    buildMetaPatch() {
      const result = overrides.buildOverrides();
      if (!result) return null;
      return buildCodexMetaPatch({
        category,
        useCommonConfig,
        apiFormat: localCodexApiFormat,
        chatReasoning: codexChatReasoning,
        promptCacheRouting,
        anthropicAuthField: localAnthropicAuthField,
        impersonateClaudeCode: localImpersonateClaudeCode,
        maxOutputTokens: localMaxOutputTokens,
        isFullUrl: localIsFullUrl,
        customUserAgent: overrides.customUserAgent,
        localProxyRequestOverrides: result.overrides,
      });
    },
    buildSettings() {
      // Built from the dedicated editors. A parse failure blocks the save;
      // never fall back to the (stale) form value.
      const built = buildEditorSettings();
      if (!built.ok) {
        reportEditorError(t, fileFor(built.field), built);
        return null;
      }
      return built.settingsConfig;
    },
    getProviderKey: () => undefined,
    getManagedAuthHints: () => ({ baseUrl: "" }),
    resetPresetScopedState() {
      setLocalIsFullUrl(false);
      setLocalAnthropicAuthField("ANTHROPIC_AUTH_TOKEN");
      setLocalImpersonateClaudeCode(false);
      setLocalMaxOutputTokens("");
    },
    applyPreset(preset) {
      const codexPreset = preset as CodexProviderPreset;
      const auth = codexPreset.auth ?? {};
      const config = codexPreset.config ?? "";

      resetCodexConfig(auth, config, codexPreset.modelCatalog ?? []);
      setCodexChatReasoning(codexPreset.codexChatReasoning ?? {});
      setPromptCacheRouting(codexPreset.promptCacheRouting ?? "auto");
      setLocalCodexApiFormat(
        codexPreset.apiFormat ??
          codexApiFormatFromWireApi(extractCodexWireApi(config)) ??
          "openai_responses",
      );
      return { settingsConfig: JSON.stringify({ auth, config }, null, 2) };
    },
    applyCustomPreset() {
      const template = getCodexCustomTemplate();
      resetCodexConfig(template.auth, template.config);
      setCodexChatReasoning({});
      setPromptCacheRouting("auto");
      setLocalCodexApiFormat(
        codexApiFormatFromWireApi(extractCodexWireApi(template.config)) ??
          "openai_responses",
      );
    },
  }));

  return (
    <>
      {renderBasicFields()}

      <CodexFormFields
        providerId={providerId}
        codexApiKey={codexApiKey}
        onApiKeyChange={handleCodexApiKeyChange}
        category={category}
        shouldShowApiKeyLink={apiKeyLink.shouldShowApiKeyLink}
        websiteUrl={apiKeyLink.websiteUrl}
        isPartner={apiKeyLink.isPartner}
        partnerPromotionKey={apiKeyLink.partnerPromotionKey}
        shouldShowSpeedTest={shouldShowSpeedTest}
        codexBaseUrl={codexBaseUrl}
        onBaseUrlChange={handleCodexBaseUrlChange}
        isFullUrl={localIsFullUrl}
        onFullUrlChange={setLocalIsFullUrl}
        isEndpointModalOpen={isEndpointModalOpen}
        onEndpointModalToggle={setIsEndpointModalOpen}
        onCustomEndpointsChange={
          isEditMode ? undefined : onDraftCustomEndpointsChange
        }
        autoSelect={endpointAutoSelect}
        onAutoSelectChange={onEndpointAutoSelectChange}
        codexModel={codexModel}
        onModelChange={handleCodexModelChange}
        apiFormat={localCodexApiFormat}
        onApiFormatChange={handleCodexApiFormatChange}
        anthropicAuthField={localAnthropicAuthField}
        onAnthropicAuthFieldChange={setLocalAnthropicAuthField}
        impersonateClaudeCode={localImpersonateClaudeCode}
        onImpersonateClaudeCodeChange={setLocalImpersonateClaudeCode}
        maxOutputTokens={localMaxOutputTokens}
        onMaxOutputTokensChange={setLocalMaxOutputTokens}
        codexChatReasoning={codexChatReasoning}
        onCodexChatReasoningChange={setCodexChatReasoning}
        promptCacheRouting={promptCacheRouting}
        onPromptCacheRoutingChange={setPromptCacheRouting}
        catalogModels={codexCatalogModels}
        onCatalogModelsChange={setCodexCatalogModels}
        speedTestEndpoints={speedTestEndpoints}
        customUserAgent={overrides.customUserAgent}
        onCustomUserAgentChange={overrides.setCustomUserAgent}
        localProxyHeadersOverride={overrides.headersOverride}
        onLocalProxyHeadersOverrideChange={overrides.setHeadersOverride}
        localProxyBodyOverride={overrides.bodyOverride}
        onLocalProxyBodyOverrideChange={overrides.setBodyOverride}
      />

      <CodexConfigEditor
        authValue={codexAuth}
        configValue={codexConfig}
        providerName={form.watch("name")}
        showRemoteCompaction={category !== "official"}
        isProxyTakeover={isProxyTakeover}
        onAuthChange={setCodexAuth}
        onConfigChange={handleCodexConfigChange}
        useCommonConfig={useCommonConfig}
        onCommonConfigToggle={handleCommonConfigToggle}
        commonConfigSnippet={commonConfigSnippet}
        onCommonConfigSnippetChange={handleCommonConfigSnippetChange}
        onCommonConfigErrorClear={clearCommonConfigError}
        commonConfigError={commonConfigError}
        authError={codexAuthError}
        configError={codexConfigError}
        onExtract={handleExtract}
        isExtracting={isExtracting}
      />
      <SettingsConfigErrorField form={form} />
    </>
  );
});
