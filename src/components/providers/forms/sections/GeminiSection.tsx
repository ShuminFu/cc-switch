import { useCallback, useState } from "react";
import { useTranslation } from "react-i18next";
import type { GeminiProviderPreset } from "@/config/geminiProviderPresets";
import { formAdapters } from "../adapters";
import { wantsEndpointAndKey } from "../adapters/submitValues";
import GeminiConfigEditor from "../GeminiConfigEditor";
import { GeminiFormFields } from "../GeminiFormFields";
import { useApiKeyState, useSpeedTestEndpoints } from "../hooks";
import { useSectionHandle, type ProviderFormSectionProps } from "./types";
import { useGeminiFormSection } from "./useGeminiFormSection";

/**
 * Gemini CLI part of ProviderForm (CCS-213): owns the Gemini form state
 * (.env / settings.json, API key, base URL, model, common config) and
 * contributes it on submit through the Gemini form adapter.
 */
export function GeminiSection({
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
  const gemini = useGeminiFormSection({
    appId,
    initialData,
    selectedPresetId,
    form,
  });

  const handleSettingsConfigChange = useCallback(
    (config: string) => form.setValue("settingsConfig", config),
    [form],
  );
  const { showApiKey: shouldShowApiKey } = useApiKeyState({
    initialConfig: form.getValues("settingsConfig"),
    onConfigChange: handleSettingsConfigChange,
    selectedPresetId,
    category,
    appType: appId,
  });

  const speedTestEndpoints = useSpeedTestEndpoints({
    appId,
    selectedPresetId,
    presetEntries,
    baseUrl: gemini.geminiBaseUrl,
    codexBaseUrl: "",
    initialData,
  });

  useSectionHandle(handleRef, {
    collectSubmitValues: (fallback) =>
      formAdapters.gemini.collectSubmitValues(
        {
          category,
          env: gemini.geminiEnv,
          config: gemini.geminiConfig,
          baseUrl: gemini.geminiBaseUrl,
          apiKey: gemini.geminiApiKey,
          useCommonConfig: gemini.useGeminiCommonConfigFlag,
        },
        t,
        fallback,
      ),
    applyPreset: (entry) => {
      const preset = entry ? (entry.preset as GeminiProviderPreset) : null;
      const state = formAdapters.gemini.presetState(preset);
      gemini.resetGeminiConfig(state.env, state.config);
      if (preset) form.reset(formAdapters.gemini.presetFormValues(preset, t));
    },
  });

  return (
    <>
      <GeminiFormFields
        providerId={providerId}
        shouldShowApiKey={shouldShowApiKey(
          form.getValues("settingsConfig"),
          isEditMode,
        )}
        apiKey={gemini.geminiApiKey}
        onApiKeyChange={gemini.handleGeminiApiKeyChange}
        category={category}
        shouldShowApiKeyLink={apiKeyLink.shouldShowApiKeyLink}
        websiteUrl={apiKeyLink.websiteUrl}
        isPartner={apiKeyLink.isPartner}
        partnerPromotionKey={apiKeyLink.partnerPromotionKey}
        shouldShowSpeedTest={wantsEndpointAndKey(category)}
        baseUrl={gemini.geminiBaseUrl}
        onBaseUrlChange={gemini.handleGeminiBaseUrlChange}
        isEndpointModalOpen={isEndpointModalOpen}
        onEndpointModalToggle={setIsEndpointModalOpen}
        onCustomEndpointsChange={endpoints.onCustomEndpointsChange}
        autoSelect={endpoints.autoSelect}
        onAutoSelectChange={endpoints.onAutoSelectChange}
        shouldShowModelField={true}
        model={gemini.geminiModel}
        onModelChange={gemini.handleGeminiModelChange}
        speedTestEndpoints={speedTestEndpoints}
      />
      <GeminiConfigEditor
        envValue={gemini.geminiEnv}
        configValue={gemini.geminiConfig}
        onEnvChange={gemini.handleGeminiEnvChange}
        onConfigChange={gemini.handleGeminiConfigChange}
        useCommonConfig={gemini.useGeminiCommonConfigFlag}
        onCommonConfigToggle={gemini.handleGeminiCommonConfigToggle}
        commonConfigSnippet={gemini.geminiCommonConfigSnippet}
        onCommonConfigSnippetChange={
          gemini.handleGeminiCommonConfigSnippetChange
        }
        onCommonConfigErrorClear={gemini.clearGeminiCommonConfigError}
        commonConfigError={gemini.geminiCommonConfigError}
        envError={gemini.envError}
        configError={gemini.geminiConfigError}
        onExtract={gemini.handleGeminiExtract}
        isExtracting={gemini.isGeminiExtracting}
      />
      {settingsConfigErrorField}
    </>
  );
}
