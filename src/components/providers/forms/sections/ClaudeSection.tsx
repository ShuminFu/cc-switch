import { lazy, Suspense, useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { ProviderPreset } from "@/config/claudeProviderPresets";
import { hasApiKeyField } from "@/utils/providerConfigUtils";
import type { PromptCachingConfig } from "@/types";
import { formAdapters } from "../adapters";
import {
  mergeSubmitValues,
  wantsEndpointAndKey,
} from "../adapters/submitValues";
import { ClaudeFormFields } from "../ClaudeFormFields";
import { CommonConfigEditor } from "../CommonConfigEditor";
import {
  useApiKeyState,
  useCommonConfigSnippet,
  useSpeedTestEndpoints,
  useTemplateValues,
} from "../hooks";
import { useSectionHandle, type ProviderFormSectionProps } from "./types";
import { useClaudeFormSection } from "./useClaudeFormSection";
import { useRequestOptionsState } from "./useRequestOptionsState";

// CCS-710: the prompt-caching field and its copy (feature locale
// "proxyAccess") load on demand.
const PromptCachingField = lazy(() =>
  import("@/i18n/featureLocales")
    .then(({ withFeatureLocale }) =>
      withFeatureLocale("proxyAccess", () => import("../PromptCachingField"))(),
    )
    .then((module) => ({ default: module.PromptCachingField })),
);

/**
 * Claude Code part of ProviderForm (CCS-213): owns the Claude form state
 * (base URL, models, API key / format, OAuth accounts, template values,
 * common config, request options) and contributes it on submit through
 * the Claude form adapter.
 */
export function ClaudeSection({
  handleRef,
  form,
  appId,
  providerId,
  initialData,
  isEditMode,
  category,
  selectedPresetId,
  presetEntries,
  apiKeyLink,
  endpoints,
  settingsConfigErrorField,
}: ProviderFormSectionProps) {
  const { t } = useTranslation();
  const [isEndpointModalOpen, setIsEndpointModalOpen] = useState(false);
  const [isCommonConfigModalOpen, setIsCommonConfigModalOpen] = useState(false);

  const handleSettingsConfigChange = useCallback(
    (config: string) => form.setValue("settingsConfig", config),
    [form],
  );

  const claude = useClaudeFormSection({
    appId,
    initialData,
    category,
    form,
    handleSettingsConfigChange,
  });
  const requestOptions = useRequestOptionsState(initialData);
  const [promptCaching, setPromptCaching] = useState<
    PromptCachingConfig | undefined
  >(() => initialData?.meta?.promptCaching);
  useEffect(
    () => setPromptCaching(initialData?.meta?.promptCaching),
    [initialData],
  );
  // CCS-710: only Anthropic-format upstreams understand cache_control.
  const showPromptCaching =
    category !== "official" && claude.localApiFormat === "anthropic";

  const {
    apiKey,
    handleApiKeyChange,
    showApiKey: shouldShowApiKey,
  } = useApiKeyState({
    initialConfig: form.getValues("settingsConfig"),
    onConfigChange: handleSettingsConfigChange,
    selectedPresetId,
    category,
    appType: appId,
    apiKeyField: claude.localApiKeyField,
  });

  const {
    templateValues,
    templateValueEntries,
    selectedPreset: templatePreset,
    handleTemplateValueChange,
    validateTemplateValues,
  } = useTemplateValues({
    selectedPresetId,
    presetEntries: presetEntries as Array<{
      id: string;
      preset: ProviderPreset;
    }>,
    settingsConfig: form.getValues("settingsConfig"),
    onConfigChange: handleSettingsConfigChange,
  });

  const {
    useCommonConfig,
    commonConfigSnippet,
    commonConfigError,
    handleCommonConfigToggle,
    handleCommonConfigSnippetChange,
    isExtracting,
    handleExtract,
  } = useCommonConfigSnippet({
    settingsConfig: form.getValues("settingsConfig"),
    onConfigChange: handleSettingsConfigChange,
    initialData,
    initialEnabled: initialData?.meta?.commonConfigEnabled,
    selectedPresetId: selectedPresetId ?? undefined,
  });

  const speedTestEndpoints = useSpeedTestEndpoints({
    appId,
    selectedPresetId,
    presetEntries,
    baseUrl: claude.baseUrl,
    codexBaseUrl: "",
    initialData,
  });

  // 新建时从预设获取，编辑时从现有数据获取
  const providerType =
    templatePreset?.providerType || initialData?.meta?.providerType;
  const isCopilot =
    templatePreset?.providerType === "github_copilot" ||
    initialData?.meta?.providerType === "github_copilot" ||
    claude.baseUrl.includes("githubcopilot.com");
  const isCodexOauth =
    templatePreset?.providerType === "codex_oauth" ||
    initialData?.meta?.providerType === "codex_oauth";

  useSectionHandle(handleRef, {
    collectSubmitValues: () => {
      const validation =
        templateValueEntries.length > 0
          ? validateTemplateValues()
          : { isValid: true };
      const base = formAdapters.claude.collectSubmitValues(
        {
          category,
          baseUrl: claude.baseUrl,
          apiKey,
          isCopilot,
          isCodexOauth,
          isCopilotAuthenticated: claude.isCopilotAuthenticated,
          isCodexOauthAuthenticated: claude.isCodexOauthAuthenticated,
          missingTemplateLabel:
            !validation.isValid && validation.missingField
              ? validation.missingField.label
              : null,
          useCommonConfig,
          providerType,
          githubAccountId: claude.selectedGitHubAccountId,
          codexAccountId: claude.selectedCodexAccountId,
          codexFastMode: claude.codexFastMode,
          apiFormat: claude.localApiFormat,
          apiKeyField: claude.localApiKeyField,
          requestOptions: requestOptions.submitState(category),
        },
        t,
      );
      return mergeSubmitValues(base, {
        meta: {
          promptCaching:
            showPromptCaching && promptCaching?.enabled
              ? promptCaching
              : undefined,
        },
      });
    },
    applyPreset: (entry) => {
      if (!entry) return;
      const preset = entry.preset as ProviderPreset;
      const state = formAdapters.claude.presetState(preset);
      claude.setLocalApiFormat(state.apiFormat);
      claude.setLocalApiKeyField(state.apiKeyField);
      requestOptions.setIsFullUrl(false);
      form.reset(formAdapters.claude.presetFormValues(preset, t));
    },
  });

  return (
    <>
      <ClaudeFormFields
        providerId={providerId}
        shouldShowApiKey={
          (category !== "cloud_provider" ||
            hasApiKeyField(form.getValues("settingsConfig"), "claude")) &&
          shouldShowApiKey(form.getValues("settingsConfig"), isEditMode)
        }
        apiKey={apiKey}
        onApiKeyChange={handleApiKeyChange}
        category={category}
        shouldShowApiKeyLink={apiKeyLink.shouldShowApiKeyLink}
        websiteUrl={apiKeyLink.websiteUrl}
        isPartner={apiKeyLink.isPartner}
        partnerPromotionKey={apiKeyLink.partnerPromotionKey}
        isCopilotPreset={isCopilot}
        isCodexOauthPreset={isCodexOauth}
        usesOAuth={
          templatePreset?.requiresOAuth === true || isCopilot || isCodexOauth
        }
        isCopilotAuthenticated={claude.isCopilotAuthenticated}
        selectedGitHubAccountId={claude.selectedGitHubAccountId}
        onGitHubAccountSelect={claude.setSelectedGitHubAccountId}
        isCodexOauthAuthenticated={claude.isCodexOauthAuthenticated}
        selectedCodexAccountId={claude.selectedCodexAccountId}
        onCodexAccountSelect={claude.setSelectedCodexAccountId}
        codexFastMode={claude.codexFastMode}
        onCodexFastModeChange={claude.setCodexFastMode}
        templateValueEntries={templateValueEntries}
        templateValues={templateValues}
        templatePresetName={templatePreset?.name || ""}
        onTemplateValueChange={handleTemplateValueChange}
        shouldShowSpeedTest={wantsEndpointAndKey(category)}
        baseUrl={claude.baseUrl}
        onBaseUrlChange={claude.handleClaudeBaseUrlChange}
        isEndpointModalOpen={isEndpointModalOpen}
        onEndpointModalToggle={setIsEndpointModalOpen}
        onCustomEndpointsChange={
          isEditMode ? undefined : endpoints.onCustomEndpointsChange
        }
        autoSelect={endpoints.autoSelect}
        onAutoSelectChange={endpoints.onAutoSelectChange}
        showEndpointTools
        shouldShowModelSelector={category !== "official"}
        claudeModel={claude.claudeModel}
        defaultHaikuModel={claude.defaultHaikuModel}
        defaultHaikuModelName={claude.defaultHaikuModelName}
        defaultSonnetModel={claude.defaultSonnetModel}
        defaultSonnetModelName={claude.defaultSonnetModelName}
        defaultOpusModel={claude.defaultOpusModel}
        defaultOpusModelName={claude.defaultOpusModelName}
        defaultFableModel={claude.defaultFableModel}
        defaultFableModelName={claude.defaultFableModelName}
        subagentModel={claude.subagentModel}
        onModelChange={claude.handleModelChange}
        speedTestEndpoints={speedTestEndpoints}
        apiFormat={claude.localApiFormat}
        onApiFormatChange={claude.handleApiFormatChange}
        apiKeyField={claude.localApiKeyField}
        onApiKeyFieldChange={claude.handleApiKeyFieldChange}
        isFullUrl={requestOptions.isFullUrl}
        onFullUrlChange={requestOptions.setIsFullUrl}
        customUserAgent={requestOptions.customUserAgent}
        onCustomUserAgentChange={requestOptions.setCustomUserAgent}
        localProxyHeadersOverride={requestOptions.headersOverride}
        onLocalProxyHeadersOverrideChange={requestOptions.setHeadersOverride}
        localProxyBodyOverride={requestOptions.bodyOverride}
        onLocalProxyBodyOverrideChange={requestOptions.setBodyOverride}
      />
      {showPromptCaching && (
        <Suspense fallback={null}>
          <PromptCachingField
            value={promptCaching}
            onChange={setPromptCaching}
          />
        </Suspense>
      )}
      <CommonConfigEditor
        value={form.getValues("settingsConfig")}
        onChange={(value) => form.setValue("settingsConfig", value)}
        useCommonConfig={useCommonConfig}
        onCommonConfigToggle={handleCommonConfigToggle}
        commonConfigSnippet={commonConfigSnippet}
        onCommonConfigSnippetChange={handleCommonConfigSnippetChange}
        commonConfigError={commonConfigError}
        onEditClick={() => setIsCommonConfigModalOpen(true)}
        isModalOpen={isCommonConfigModalOpen}
        onModalClose={() => setIsCommonConfigModalOpen(false)}
        onExtract={handleExtract}
        isExtracting={isExtracting}
      />
      {settingsConfigErrorField}
    </>
  );
}
