import {
  forwardRef,
  useCallback,
  useEffect,
  useImperativeHandle,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import type { ClaudeApiFormat, ClaudeApiKeyField } from "@/types";
import type { ProviderPreset } from "@/config/claudeProviderPresets";
import {
  applyTemplateValues,
  hasApiKeyField,
} from "@/utils/providerConfigUtils";
import { ClaudeFormFields } from "../ClaudeFormFields";
import { CommonConfigEditor } from "../CommonConfigEditor";
import {
  useApiKeyState,
  useBaseUrlState,
  useCommonConfigSnippet,
  useModelState,
  useSpeedTestEndpoints,
  useTemplateValues,
} from "../hooks";
import {
  buildClaudeMetaPatch,
  resolveManagedProviderFlags,
} from "../helpers/buildProviderMeta";
import { useRequestOverridesState } from "./useRequestOverridesState";
import { SettingsConfigErrorField } from "./SettingsConfigErrorField";
import { endpointIssues } from "./endpointIssues";
import type { ProviderEditorHandle, ProviderEditorProps } from "./types";

/** Managed-account (Copilot / Codex OAuth) state owned by the shell. */
export interface ManagedAuthProps {
  isCopilotAuthenticated: boolean;
  selectedGitHubAccountId: string | null;
  onGitHubAccountSelect: (id: string | null) => void;
  isCodexOauthAuthenticated: boolean;
  selectedCodexAccountId: string | null;
  onCodexAccountSelect: (id: string | null) => void;
  codexFastMode: boolean;
  onCodexFastModeChange: (value: boolean) => void;
}

const inferApiKeyField = (
  initialData: ProviderEditorProps["initialData"],
): ClaudeApiKeyField => {
  if (initialData?.meta?.apiKeyField) return initialData.meta.apiKeyField;
  // Infer from existing config env
  const env = (initialData?.settingsConfig as Record<string, unknown>)?.env as
    | Record<string, unknown>
    | undefined;
  if (env?.ANTHROPIC_API_KEY !== undefined) return "ANTHROPIC_API_KEY";
  return "ANTHROPIC_AUTH_TOKEN";
};

export const ClaudeProviderEditor = forwardRef<
  ProviderEditorHandle,
  ProviderEditorProps & { managedAuth: ManagedAuthProps }
>(function ClaudeProviderEditor(
  {
    appId,
    form,
    providerId,
    initialData,
    isEditMode,
    category,
    selectedPresetId,
    presetEntries,
    watchedSettingsConfig,
    getSettingsConfig,
    onSettingsConfigChange,
    apiKeyLink,
    shouldShowSpeedTest,
    endpointAutoSelect,
    onEndpointAutoSelectChange,
    onDraftCustomEndpointsChange,
    renderBasicFields,
    managedAuth,
  },
  ref,
) {
  const { t } = useTranslation();

  const [localApiKeyField, setLocalApiKeyField] = useState<ClaudeApiKeyField>(
    () => inferApiKeyField(initialData),
  );
  const [localApiFormat, setLocalApiFormat] = useState<ClaudeApiFormat>(
    () => initialData?.meta?.apiFormat ?? "anthropic",
  );
  const [localIsFullUrl, setLocalIsFullUrl] = useState<boolean>(
    () => initialData?.meta?.isFullUrl ?? false,
  );
  const [isEndpointModalOpen, setIsEndpointModalOpen] = useState(false);
  const [isCommonConfigModalOpen, setIsCommonConfigModalOpen] = useState(false);
  const overrides = useRequestOverridesState(initialData?.meta, category);

  useEffect(() => {
    setLocalIsFullUrl(initialData?.meta?.isFullUrl ?? false);
  }, [initialData]);

  const {
    apiKey,
    handleApiKeyChange,
    showApiKey: shouldShowApiKey,
  } = useApiKeyState({
    initialConfig: watchedSettingsConfig,
    getSettingsConfig,
    onConfigChange: onSettingsConfigChange,
    selectedPresetId,
    category,
    appType: appId,
    apiKeyField: localApiKeyField,
  });

  const { baseUrl, handleClaudeBaseUrlChange } = useBaseUrlState({
    appType: appId,
    category,
    settingsConfig: watchedSettingsConfig,
    getSettingsConfig,
    codexConfig: "",
    onSettingsConfigChange,
    onCodexConfigChange: () => {},
  });

  const {
    claudeModel,
    defaultHaikuModel,
    defaultHaikuModelName,
    defaultSonnetModel,
    defaultSonnetModelName,
    defaultOpusModel,
    defaultOpusModelName,
    defaultFableModel,
    defaultFableModelName,
    subagentModel,
    handleModelChange,
  } = useModelState({
    settingsConfig: watchedSettingsConfig,
    getSettingsConfig,
    onConfigChange: onSettingsConfigChange,
  });

  const handleApiKeyFieldChange = useCallback(
    (field: ClaudeApiKeyField) => {
      const prev = localApiKeyField;
      setLocalApiKeyField(field);

      // Swap the env key name in settingsConfig
      try {
        const raw = form.getValues("settingsConfig");
        const config = JSON.parse(raw || "{}");
        if (config?.env && prev in config.env) {
          const value = config.env[prev];
          delete config.env[prev];
          config.env[field] = value;
          const updated = JSON.stringify(config, null, 2);
          form.setValue("settingsConfig", updated);
          onSettingsConfigChange(updated);
        }
      } catch {
        // ignore parse errors during editing
      }
    },
    [localApiKeyField, form, onSettingsConfigChange],
  );

  const {
    templateValues,
    templateValueEntries,
    selectedPreset: templatePreset,
    templateConfigError,
    handleTemplateValueChange,
    validateTemplateValues,
  } = useTemplateValues({
    selectedPresetId,
    presetEntries,
    settingsConfig: watchedSettingsConfig,
    getSettingsConfig,
    onConfigChange: onSettingsConfigChange,
  });

  const {
    useCommonConfig,
    commonConfigSnippet,
    commonConfigError,
    handleCommonConfigToggle,
    handleCommonConfigSnippetChange,
    isExtracting,
    handleExtract,
    clearCommonConfigError,
  } = useCommonConfigSnippet({
    settingsConfig: watchedSettingsConfig,
    getSettingsConfig,
    onConfigChange: onSettingsConfigChange,
    initialData,
    initialEnabled: initialData?.meta?.commonConfigEnabled,
    selectedPresetId: selectedPresetId ?? undefined,
    enabled: true,
  });

  const speedTestEndpoints = useSpeedTestEndpoints({
    appId,
    selectedPresetId,
    presetEntries,
    baseUrl,
    codexBaseUrl: "",
    initialData,
  });

  const { isCopilotProvider, isCodexOauthProvider } =
    resolveManagedProviderFlags({
      templateProviderType: templatePreset?.providerType,
      storedProviderType: initialData?.meta?.providerType,
      baseUrl,
    });

  useImperativeHandle(ref, () => ({
    validate() {
      if (!overrides.buildOverrides()) {
        return { blocked: true, leadingIssues: [], trailingIssues: [] };
      }
      const leadingIssues: string[] = [];
      if (templateValueEntries.length > 0) {
        const validation = validateTemplateValues();
        if (!validation.isValid && validation.missingField) {
          leadingIssues.push(
            t("providerForm.fillParameter", {
              label: validation.missingField.label,
              defaultValue: `请填写 ${validation.missingField.label}`,
            }),
          );
        }
      }
      return {
        blocked: false,
        leadingIssues,
        trailingIssues: endpointIssues(t, category, {
          missingEndpoint: !isCodexOauthProvider && !baseUrl.trim(),
          missingApiKey:
            !isCopilotProvider && !isCodexOauthProvider && !apiKey.trim(),
        }),
      };
    },
    buildMetaPatch() {
      const result = overrides.buildOverrides();
      if (!result) return null;
      return buildClaudeMetaPatch({
        category,
        useCommonConfig,
        apiFormat: localApiFormat,
        apiKeyField: localApiKeyField,
        isFullUrl: localIsFullUrl,
        customUserAgent: overrides.customUserAgent,
        localProxyRequestOverrides: result.overrides,
      });
    },
    buildSettings: (values) => values.settingsConfig.trim(),
    getProviderKey: () => undefined,
    getManagedAuthHints: () => ({
      templateProviderType: templatePreset?.providerType,
      baseUrl,
    }),
    resetPresetScopedState(preset) {
      const claudePreset = preset as ProviderPreset | null;
      setLocalApiFormat(claudePreset?.apiFormat ?? "anthropic");
      setLocalApiKeyField(claudePreset?.apiKeyField ?? "ANTHROPIC_AUTH_TOKEN");
      setLocalIsFullUrl(false);
    },
    applyPreset(preset) {
      const claudePreset = preset as ProviderPreset;
      const config = applyTemplateValues(
        claudePreset.settingsConfig,
        claudePreset.templateValues,
      );
      return { settingsConfig: JSON.stringify(config, null, 2) };
    },
    applyCustomPreset() {},
  }));

  return (
    <>
      {renderBasicFields()}

      <ClaudeFormFields
        providerId={providerId}
        shouldShowApiKey={
          (category !== "cloud_provider" ||
            hasApiKeyField(watchedSettingsConfig, "claude")) &&
          shouldShowApiKey(watchedSettingsConfig, isEditMode)
        }
        apiKey={apiKey}
        onApiKeyChange={handleApiKeyChange}
        category={category}
        shouldShowApiKeyLink={apiKeyLink.shouldShowApiKeyLink}
        websiteUrl={apiKeyLink.websiteUrl}
        isPartner={apiKeyLink.isPartner}
        partnerPromotionKey={apiKeyLink.partnerPromotionKey}
        isCopilotPreset={isCopilotProvider}
        isCodexOauthPreset={isCodexOauthProvider}
        usesOAuth={
          templatePreset?.requiresOAuth === true ||
          isCopilotProvider ||
          isCodexOauthProvider
        }
        isCopilotAuthenticated={managedAuth.isCopilotAuthenticated}
        selectedGitHubAccountId={managedAuth.selectedGitHubAccountId}
        onGitHubAccountSelect={managedAuth.onGitHubAccountSelect}
        isCodexOauthAuthenticated={managedAuth.isCodexOauthAuthenticated}
        selectedCodexAccountId={managedAuth.selectedCodexAccountId}
        onCodexAccountSelect={managedAuth.onCodexAccountSelect}
        codexFastMode={managedAuth.codexFastMode}
        onCodexFastModeChange={managedAuth.onCodexFastModeChange}
        templateValueEntries={templateValueEntries}
        templateValues={templateValues}
        templatePresetName={templatePreset?.name || ""}
        onTemplateValueChange={handleTemplateValueChange}
        templateValueError={
          templateConfigError
            ? t("providerForm.templateConfigInvalidJson", {
                defaultValue:
                  "The config JSON is invalid. Fix it before editing parameters.",
              })
            : undefined
        }
        shouldShowSpeedTest={shouldShowSpeedTest}
        baseUrl={baseUrl}
        onBaseUrlChange={handleClaudeBaseUrlChange}
        isEndpointModalOpen={isEndpointModalOpen}
        onEndpointModalToggle={setIsEndpointModalOpen}
        onCustomEndpointsChange={
          isEditMode ? undefined : onDraftCustomEndpointsChange
        }
        autoSelect={endpointAutoSelect}
        onAutoSelectChange={onEndpointAutoSelectChange}
        showEndpointTools
        shouldShowModelSelector={category !== "official"}
        claudeModel={claudeModel}
        defaultHaikuModel={defaultHaikuModel}
        defaultHaikuModelName={defaultHaikuModelName}
        defaultSonnetModel={defaultSonnetModel}
        defaultSonnetModelName={defaultSonnetModelName}
        defaultOpusModel={defaultOpusModel}
        defaultOpusModelName={defaultOpusModelName}
        defaultFableModel={defaultFableModel}
        defaultFableModelName={defaultFableModelName}
        subagentModel={subagentModel}
        onModelChange={handleModelChange}
        speedTestEndpoints={speedTestEndpoints}
        apiFormat={localApiFormat}
        onApiFormatChange={setLocalApiFormat}
        apiKeyField={localApiKeyField}
        onApiKeyFieldChange={handleApiKeyFieldChange}
        isFullUrl={localIsFullUrl}
        onFullUrlChange={setLocalIsFullUrl}
        customUserAgent={overrides.customUserAgent}
        onCustomUserAgentChange={overrides.setCustomUserAgent}
        localProxyHeadersOverride={overrides.headersOverride}
        onLocalProxyHeadersOverrideChange={overrides.setHeadersOverride}
        localProxyBodyOverride={overrides.bodyOverride}
        onLocalProxyBodyOverrideChange={overrides.setBodyOverride}
      />

      <CommonConfigEditor
        value={watchedSettingsConfig}
        onChange={(value) => form.setValue("settingsConfig", value)}
        useCommonConfig={useCommonConfig}
        onCommonConfigToggle={handleCommonConfigToggle}
        commonConfigSnippet={commonConfigSnippet}
        onCommonConfigSnippetChange={handleCommonConfigSnippetChange}
        commonConfigError={commonConfigError}
        onCommonConfigErrorClear={clearCommonConfigError}
        onEditClick={() => setIsCommonConfigModalOpen(true)}
        isModalOpen={isCommonConfigModalOpen}
        onModalClose={() => setIsCommonConfigModalOpen(false)}
        onExtract={handleExtract}
        isExtracting={isExtracting}
      />
      <SettingsConfigErrorField form={form} />
    </>
  );
});
