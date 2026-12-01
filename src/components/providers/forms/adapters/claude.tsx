import { useCallback, useState } from "react";
import {
  providerPresets,
  type ProviderPreset,
} from "@/config/claudeProviderPresets";
import type { ClaudeApiFormat, ClaudeApiKeyField } from "@/types";
import { settingsOf } from "@/types/providerSettings";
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
import { indexedEntries, presetFormValues } from "./presetFormValues";
import type {
  AppFormState,
  AppStateContext,
  ProviderFormAdapter,
  ProviderFormInitialData,
} from "./types";

/** Key field of an existing provider: its meta, else the key present in its env. */
function initialApiKeyField(
  initialData?: ProviderFormInitialData,
): ClaudeApiKeyField {
  if (initialData?.meta?.apiKeyField) return initialData.meta.apiKeyField;
  const env = settingsOf(initialData?.settingsConfig, "claude").env;
  if (env?.ANTHROPIC_API_KEY !== undefined) return "ANTHROPIC_API_KEY";
  return "ANTHROPIC_AUTH_TOKEN";
}

function useClaudeAppState(ctx: AppStateContext): AppFormState {
  const { form, category, initialData, selectedPresetId, shared } = ctx;
  const { setSettingsConfig } = ctx;
  const { managedAuth } = shared;
  const settingsConfig = form.getValues("settingsConfig");
  const [isEndpointModalOpen, setIsEndpointModalOpen] = useState(false);
  const [isCommonConfigModalOpen, setIsCommonConfigModalOpen] = useState(false);

  const [apiKeyField, setApiKeyField] = useState<ClaudeApiKeyField>(() =>
    initialApiKeyField(initialData),
  );

  const { apiKey, handleApiKeyChange, showApiKey } = useApiKeyState({
    initialConfig: settingsConfig,
    onConfigChange: ctx.setSettingsConfig,
    selectedPresetId,
    category,
    appType: "claude",
    apiKeyField,
  });

  const { baseUrl, handleClaudeBaseUrlChange } = useBaseUrlState({
    appType: "claude",
    category,
    settingsConfig,
    codexConfig: "",
    onSettingsConfigChange: ctx.setSettingsConfig,
    onCodexConfigChange: () => {},
  });

  const models = useModelState({
    settingsConfig,
    onConfigChange: ctx.setSettingsConfig,
  });

  const [apiFormat, setApiFormat] = useState<ClaudeApiFormat>(
    () => initialData?.meta?.apiFormat ?? "anthropic",
  );

  const handleApiKeyFieldChange = useCallback(
    (field: ClaudeApiKeyField) => {
      const prev = apiKeyField;
      setApiKeyField(field);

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
          setSettingsConfig(updated);
        }
      } catch {
        // ignore parse errors during editing
      }
    },
    [apiKeyField, form, setSettingsConfig],
  );

  const {
    templateValues,
    templateValueEntries,
    selectedPreset: templatePreset,
    handleTemplateValueChange,
    validateTemplateValues,
  } = useTemplateValues({
    selectedPresetId,
    presetEntries: ctx.presetEntries,
    settingsConfig,
    onConfigChange: ctx.setSettingsConfig,
  });

  const commonConfig = useCommonConfigSnippet({
    settingsConfig,
    onConfigChange: ctx.setSettingsConfig,
    initialData,
    initialEnabled: initialData?.meta?.commonConfigEnabled ?? undefined,
    selectedPresetId: selectedPresetId ?? undefined,
    enabled: true,
  });

  const speedTestEndpoints = useSpeedTestEndpoints({
    appId: "claude",
    selectedPresetId,
    presetEntries: ctx.presetEntries,
    baseUrl,
    codexBaseUrl: "",
    initialData,
  });

  const providerType = initialData?.meta?.providerType;
  const isCopilot =
    templatePreset?.providerType === "github_copilot" ||
    providerType === "github_copilot" ||
    baseUrl.includes("githubcopilot.com");
  const isCodexOauth =
    templatePreset?.providerType === "codex_oauth" ||
    providerType === "codex_oauth";

  return {
    fields: (
      <ClaudeFormFields
        providerId={ctx.providerId}
        shouldShowApiKey={
          (category !== "cloud_provider" ||
            hasApiKeyField(settingsConfig, "claude")) &&
          showApiKey(settingsConfig, ctx.isEditMode)
        }
        apiKey={apiKey}
        onApiKeyChange={handleApiKeyChange}
        category={category}
        {...ctx.apiKeyLink}
        isCopilotPreset={isCopilot}
        isCodexOauthPreset={isCodexOauth}
        usesOAuth={
          templatePreset?.requiresOAuth === true || isCopilot || isCodexOauth
        }
        isCopilotAuthenticated={managedAuth.isCopilotAuthenticated}
        selectedGitHubAccountId={managedAuth.githubAccountId}
        onGitHubAccountSelect={managedAuth.setGithubAccountId}
        isCodexOauthAuthenticated={managedAuth.isCodexOauthAuthenticated}
        selectedCodexAccountId={managedAuth.codexAccountId}
        onCodexAccountSelect={managedAuth.setCodexAccountId}
        codexFastMode={managedAuth.codexFastMode}
        onCodexFastModeChange={managedAuth.setCodexFastMode}
        templateValueEntries={templateValueEntries}
        templateValues={templateValues}
        templatePresetName={templatePreset?.name || ""}
        onTemplateValueChange={handleTemplateValueChange}
        shouldShowSpeedTest={
          category !== "official" && category !== "cloud_provider"
        }
        baseUrl={baseUrl}
        onBaseUrlChange={handleClaudeBaseUrlChange}
        isEndpointModalOpen={isEndpointModalOpen}
        onEndpointModalToggle={setIsEndpointModalOpen}
        onCustomEndpointsChange={
          ctx.isEditMode ? undefined : shared.setDraftCustomEndpoints
        }
        autoSelect={shared.endpointAutoSelect}
        onAutoSelectChange={shared.setEndpointAutoSelect}
        showEndpointTools
        shouldShowModelSelector={category !== "official"}
        claudeModel={models.claudeModel}
        defaultHaikuModel={models.defaultHaikuModel}
        defaultHaikuModelName={models.defaultHaikuModelName}
        defaultSonnetModel={models.defaultSonnetModel}
        defaultSonnetModelName={models.defaultSonnetModelName}
        defaultOpusModel={models.defaultOpusModel}
        defaultOpusModelName={models.defaultOpusModelName}
        defaultFableModel={models.defaultFableModel}
        defaultFableModelName={models.defaultFableModelName}
        subagentModel={models.subagentModel}
        onModelChange={models.handleModelChange}
        speedTestEndpoints={speedTestEndpoints}
        apiFormat={apiFormat}
        onApiFormatChange={setApiFormat}
        apiKeyField={apiKeyField}
        onApiKeyFieldChange={handleApiKeyFieldChange}
        isFullUrl={shared.isFullUrl}
        onFullUrlChange={shared.setIsFullUrl}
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
        <CommonConfigEditor
          value={settingsConfig}
          onChange={(value) => form.setValue("settingsConfig", value)}
          useCommonConfig={commonConfig.useCommonConfig}
          onCommonConfigToggle={commonConfig.handleCommonConfigToggle}
          commonConfigSnippet={commonConfig.commonConfigSnippet}
          onCommonConfigSnippetChange={
            commonConfig.handleCommonConfigSnippetChange
          }
          commonConfigError={commonConfig.commonConfigError}
          onEditClick={() => setIsCommonConfigModalOpen(true)}
          isModalOpen={isCommonConfigModalOpen}
          onModalClose={() => setIsCommonConfigModalOpen(false)}
          onExtract={commonConfig.handleExtract}
          isExtracting={commonConfig.isExtracting}
        />
        {ctx.settingsConfigErrorField}
      </>
    ),
    applyPreset: (entry) => {
      const preset = entry.preset as ProviderPreset;
      const config = applyTemplateValues(
        preset.settingsConfig,
        preset.templateValues,
      );
      setApiFormat(preset.apiFormat ?? "anthropic");
      setApiKeyField(preset.apiKeyField ?? "ANTHROPIC_AUTH_TOKEN");
      shared.setIsFullUrl(false);
      return presetFormValues(preset, ctx.t, JSON.stringify(config, null, 2));
    },
    submit: () => {
      // Template variables of the selected preset that were left empty
      const templateValidation =
        templateValueEntries.length > 0 ? validateTemplateValues() : undefined;
      return {
        checks: {
          missingTemplateLabel:
            templateValidation &&
            !templateValidation.isValid &&
            templateValidation.missingField
              ? templateValidation.missingField.label
              : undefined,
          credentials: { endpoint: baseUrl, apiKey, managedAuthExempt: true },
        },
        managedAuth: {
          presetProviderType: templatePreset?.providerType,
          baseUrl,
        },
        settingsConfig: { kind: "editor" },
        meta: {
          kind: "claude",
          commonConfigEnabled: commonConfig.useCommonConfig,
          apiFormat,
          apiKeyField,
          customUserAgent: shared.customUserAgent,
        },
      };
    },
  };
}

/** Claude Code provider form (REF-19). */
export const claudeAdapter: ProviderFormAdapter = {
  capabilities: {
    fullUrl: true,
    modelRouting: true,
    localProxyOverrides: true,
    advancedConfig: true,
  },
  presetEntries: () =>
    indexedEntries(
      "claude",
      providerPresets.filter((p) => !p.hidden),
    ),
  useAppState: useClaudeAppState,
};
