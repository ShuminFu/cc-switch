import { useCallback, useState } from "react";
import type { ClaudeApiFormat, ClaudeApiKeyField } from "@/types";
import {
  providerPresets,
  type ProviderPreset,
} from "@/config/claudeProviderPresets";
import {
  applyTemplateValues,
  hasApiKeyField,
} from "@/utils/providerConfigUtils";
import { ClaudeFormFields } from "../ClaudeFormFields";
import { CommonConfigEditor } from "../CommonConfigEditor";
import { CLAUDE_DEFAULT_CONFIG } from "../helpers/opencodeFormUtils";
import {
  useApiKeyLink,
  useApiKeyState,
  useBaseUrlState,
  useCommonConfigSnippet,
  useModelState,
  useSpeedTestEndpoints,
  useTemplateValues,
} from "../hooks";
import {
  buildExtrasOverrides,
  categoryOrOfficial,
  envField,
  extrasFieldProps,
  extrasMeta,
  presetEndpointCandidates,
  presetFormValues,
  SettingsConfigErrorField,
  useLocalProxyExtras,
} from "./shared";
import {
  defineStrategy,
  type StrategyContext,
  type StrategyValidation,
  type StrategyViewProps,
} from "./types";

function initialApiKeyField(ctx: StrategyContext): ClaudeApiKeyField {
  const { initialData } = ctx;
  if (initialData?.meta?.apiKeyField) return initialData.meta.apiKeyField;
  // Infer from existing config env
  const env = initialData?.settingsConfig?.env as
    | Record<string, unknown>
    | undefined;
  if (env?.ANTHROPIC_API_KEY !== undefined) return "ANTHROPIC_API_KEY";
  return "ANTHROPIC_AUTH_TOKEN";
}

function useClaudeState(ctx: StrategyContext) {
  const {
    form,
    initialData,
    category,
    selectedPresetId,
    presetEntries,
    isEditMode,
  } = ctx;
  const settingsConfig = form.getValues("settingsConfig");

  const handleSettingsConfigChange = useCallback(
    (config: string) => {
      form.setValue("settingsConfig", config);
    },
    [form],
  );

  const [apiKeyField, setApiKeyField] = useState<ClaudeApiKeyField>(() =>
    initialApiKeyField(ctx),
  );
  const [apiFormat, setApiFormat] = useState<ClaudeApiFormat>(
    () => initialData?.meta?.apiFormat ?? "anthropic",
  );
  const [isEndpointModalOpen, setIsEndpointModalOpen] = useState(false);
  const [isCommonConfigModalOpen, setIsCommonConfigModalOpen] = useState(false);

  const apiKeyState = useApiKeyState({
    initialConfig: settingsConfig,
    onConfigChange: handleSettingsConfigChange,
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
    onSettingsConfigChange: handleSettingsConfigChange,
    onCodexConfigChange: () => {},
  });

  const models = useModelState({
    settingsConfig,
    onConfigChange: handleSettingsConfigChange,
  });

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
          handleSettingsConfigChange(updated);
        }
      } catch {
        // ignore parse errors during editing
      }
    },
    [apiKeyField, form, handleSettingsConfigChange],
  );

  const extras = useLocalProxyExtras(initialData);

  const templates = useTemplateValues({
    selectedPresetId,
    presetEntries,
    settingsConfig,
    onConfigChange: handleSettingsConfigChange,
  });

  const commonConfig = useCommonConfigSnippet({
    settingsConfig,
    onConfigChange: handleSettingsConfigChange,
    initialData,
    initialEnabled: initialData?.meta?.commonConfigEnabled,
    selectedPresetId: selectedPresetId ?? undefined,
    enabled: true,
  });

  const apiKeyLink = useApiKeyLink({
    appId: "claude",
    category,
    selectedPresetId,
    presetEntries,
    formWebsiteUrl: form.watch("websiteUrl") || "",
  });

  const speedTestEndpoints = useSpeedTestEndpoints({
    appId: "claude",
    selectedPresetId,
    presetEntries,
    baseUrl,
    codexBaseUrl: "",
    initialData,
  });

  return {
    apiKeyState,
    apiKeyField,
    setApiKeyField,
    handleApiKeyFieldChange,
    apiFormat,
    setApiFormat,
    baseUrl,
    handleClaudeBaseUrlChange,
    models,
    extras,
    templates,
    commonConfig,
    apiKeyLink,
    speedTestEndpoints,
    isEndpointModalOpen,
    setIsEndpointModalOpen,
    isCommonConfigModalOpen,
    setIsCommonConfigModalOpen,
    isEditMode,
  };
}

type ClaudeState = ReturnType<typeof useClaudeState>;

function ClaudeFields({ state, ctx }: StrategyViewProps<ClaudeState>) {
  const { form, category, providerId, isEditMode, auth, managedAuth } = ctx;
  const { models, templates, commonConfig, apiKeyLink } = state;
  const settingsConfig = form.getValues("settingsConfig");

  return (
    <>
      <ClaudeFormFields
        providerId={providerId}
        shouldShowApiKey={
          (category !== "cloud_provider" ||
            hasApiKeyField(settingsConfig, "claude")) &&
          state.apiKeyState.showApiKey(settingsConfig, isEditMode)
        }
        apiKey={state.apiKeyState.apiKey}
        onApiKeyChange={state.apiKeyState.handleApiKeyChange}
        category={category}
        shouldShowApiKeyLink={apiKeyLink.shouldShowApiKeyLink}
        websiteUrl={apiKeyLink.websiteUrl}
        isPartner={apiKeyLink.isPartner}
        partnerPromotionKey={apiKeyLink.partnerPromotionKey}
        isCopilotPreset={auth.isCopilotProvider}
        isCodexOauthPreset={auth.isCodexOauthProvider}
        usesOAuth={auth.usesOAuth}
        isCopilotAuthenticated={managedAuth.isCopilotAuthenticated}
        selectedGitHubAccountId={managedAuth.selectedGitHubAccountId}
        onGitHubAccountSelect={managedAuth.setSelectedGitHubAccountId}
        isCodexOauthAuthenticated={managedAuth.isCodexOauthAuthenticated}
        selectedCodexAccountId={managedAuth.selectedCodexAccountId}
        onCodexAccountSelect={managedAuth.setSelectedCodexAccountId}
        codexFastMode={managedAuth.codexFastMode}
        onCodexFastModeChange={managedAuth.setCodexFastMode}
        templateValueEntries={templates.templateValueEntries}
        templateValues={templates.templateValues}
        templatePresetName={templates.selectedPreset?.name || ""}
        onTemplateValueChange={templates.handleTemplateValueChange}
        shouldShowSpeedTest={
          category !== "official" && category !== "cloud_provider"
        }
        baseUrl={state.baseUrl}
        onBaseUrlChange={state.handleClaudeBaseUrlChange}
        isEndpointModalOpen={state.isEndpointModalOpen}
        onEndpointModalToggle={state.setIsEndpointModalOpen}
        onCustomEndpointsChange={
          isEditMode ? undefined : ctx.setDraftCustomEndpoints
        }
        autoSelect={ctx.endpointAutoSelect}
        onAutoSelectChange={ctx.setEndpointAutoSelect}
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
        speedTestEndpoints={state.speedTestEndpoints}
        apiFormat={state.apiFormat}
        onApiFormatChange={state.setApiFormat}
        apiKeyField={state.apiKeyField}
        onApiKeyFieldChange={state.handleApiKeyFieldChange}
        {...extrasFieldProps(state.extras)}
      />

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
        onEditClick={() => state.setIsCommonConfigModalOpen(true)}
        isModalOpen={state.isCommonConfigModalOpen}
        onModalClose={() => state.setIsCommonConfigModalOpen(false)}
        onExtract={commonConfig.handleExtract}
        isExtracting={commonConfig.isExtracting}
      />
      <SettingsConfigErrorField form={form} />
    </>
  );
}

export const claudeStrategy = defineStrategy<ClaudeState>({
  kind: "form",
  appId: "claude",
  presets: providerPresets,
  isPresetHidden: (preset) => (preset as ProviderPreset).hidden === true,
  presetCategory: categoryOrOfficial,
  defaultSettings: CLAUDE_DEFAULT_CONFIG,
  showPricingConfig: true,
  useAppState: useClaudeState,

  authHints: (state) => ({
    presetProviderType: state.templates.selectedPreset?.providerType,
    presetRequiresOAuth: state.templates.selectedPreset?.requiresOAuth,
    baseUrl: state.baseUrl,
  }),

  applyPreset(rawPreset, state, _ctx, t) {
    const preset = rawPreset as ProviderPreset;
    const config = applyTemplateValues(
      preset.settingsConfig,
      preset.templateValues,
    );
    state.setApiFormat(preset.apiFormat ?? "anthropic");
    state.setApiKeyField(preset.apiKeyField ?? "ANTHROPIC_AUTH_TOKEN");
    state.extras.setIsFullUrl(false);
    return { values: presetFormValues(preset, config, t) };
  },

  buildRequestOverrides: (state, ctx) =>
    buildExtrasOverrides(state.extras, ctx.category),

  validate(state, ctx): StrategyValidation {
    const { t, category, auth } = ctx;
    const leadingIssues: string[] = [];
    if (state.templates.templateValueEntries.length > 0) {
      const validation = state.templates.validateTemplateValues();
      if (!validation.isValid && validation.missingField) {
        leadingIssues.push(
          t("providerForm.fillParameter", {
            label: validation.missingField.label,
          }),
        );
      }
    }

    const issues: string[] = [];
    // cloud_provider（如 Bedrock）通过模板变量处理认证，跳过通用校验
    if (category !== "official" && category !== "cloud_provider") {
      if (!auth.isCodexOauthProvider && !state.baseUrl.trim()) {
        issues.push(t("providerForm.endpointRequired"));
      }
      if (
        !auth.isCopilotProvider &&
        !auth.isCodexOauthProvider &&
        !state.apiKeyState.apiKey.trim()
      ) {
        issues.push(t("providerForm.apiKeyRequired"));
      }
    }
    return { leadingIssues, issues };
  },

  buildMeta(state, ctx, overrides) {
    const nonOfficial = ctx.category !== "official";
    return {
      commonConfigEnabled: state.commonConfig.useCommonConfig,
      ...extrasMeta(state.extras, ctx.category, overrides),
      apiFormat: nonOfficial ? state.apiFormat : undefined,
      apiKeyField:
        nonOfficial && state.apiKeyField !== "ANTHROPIC_AUTH_TOKEN"
          ? state.apiKeyField
          : undefined,
    };
  },

  Fields: ClaudeFields,

  endpointCandidates: (presetId) =>
    presetEndpointCandidates("claude", providerPresets, presetId),
  configEndpoints: (settingsConfig) =>
    envField(settingsConfig, "ANTHROPIC_BASE_URL"),
});
