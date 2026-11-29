import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type {
  OpenClawProviderPreset,
  OpenClawSuggestedDefaults,
} from "@/config/openclawProviderPresets";
import { useOpenClawLiveProviderIds } from "@/hooks/useOpenClaw";
import { formAdapters } from "../adapters";
import { useOpenclawFormState } from "../hooks";
import { OpenClawFormFields } from "../OpenClawFormFields";
import {
  AdditiveConfigEditor,
  AdditiveProviderKeyField,
  providerKeyLockState,
  type AdditiveSectionProps,
} from "./additiveShared";
import { useSectionHandle } from "./types";

const CONFIG_PLACEHOLDER = `{
  "baseUrl": "https://api.example.com/v1",
  "apiKey": "your-api-key-here",
  "api": "openai-completions",
  "models": []
}`;

/**
 * OpenClaw part of ProviderForm (CCS-213): owns the OpenClaw provider state
 * (provider key, endpoint, API protocol, models) and the chosen preset's
 * suggested default models, and contributes them on submit through the
 * OpenClaw form adapter.
 */
export function OpenClawSection({
  handleRef,
  form,
  appId,
  providerId,
  initialData,
  isEditMode,
  category,
  apiKeyLink,
  settingsConfigErrorField,
  isDarkMode,
  renderBasicFields,
}: AdditiveSectionProps) {
  const { t } = useTranslation();
  const openclawForm = useOpenclawFormState({
    initialData,
    appId,
    providerId,
    onSettingsConfigChange: (config) => form.setValue("settingsConfig", config),
    getSettingsConfig: () => form.getValues("settingsConfig"),
  });
  const { data: liveKeys = [], isLoading: isLiveKeysLoading } =
    useOpenClawLiveProviderIds(true);
  const keyState = providerKeyLockState({
    providerKey: openclawForm.openclawProviderKey,
    providerId,
    isEditMode,
    storedKeys: openclawForm.existingOpenclawKeys,
    liveKeys,
    isLiveKeysLoading,
  });

  // Suggested default models of the chosen preset (none for custom / edit).
  const [suggestedDefaults, setSuggestedDefaults] = useState<
    OpenClawSuggestedDefaults | undefined
  >(undefined);
  useEffect(() => setSuggestedDefaults(undefined), [initialData]);

  useSectionHandle(handleRef, {
    collectSubmitValues: () =>
      formAdapters.openclaw.collectSubmitValues(
        { ...keyState, suggestedDefaults },
        t,
      ),
    applyPreset: (entry) => {
      const preset = entry ? (entry.preset as OpenClawProviderPreset) : null;
      const state = formAdapters.openclaw.presetState(preset);
      setSuggestedDefaults(state.suggestedDefaults);
      openclawForm.resetOpenclawState(state.config);
      if (preset) form.reset(formAdapters.openclaw.presetFormValues(preset, t));
    },
  });

  return (
    <>
      {renderBasicFields(
        <AdditiveProviderKeyField
          id="openclaw-key"
          i18nPrefix="openclaw."
          keyState={keyState}
          onChange={openclawForm.setOpenclawProviderKey}
        />,
      )}
      <OpenClawFormFields
        baseUrl={openclawForm.openclawBaseUrl}
        onBaseUrlChange={openclawForm.handleOpenclawBaseUrlChange}
        apiKey={openclawForm.openclawApiKey}
        onApiKeyChange={openclawForm.handleOpenclawApiKeyChange}
        category={category}
        shouldShowApiKeyLink={apiKeyLink.shouldShowApiKeyLink}
        websiteUrl={apiKeyLink.websiteUrl}
        isPartner={apiKeyLink.isPartner}
        partnerPromotionKey={apiKeyLink.partnerPromotionKey}
        api={openclawForm.openclawApi}
        onApiChange={openclawForm.handleOpenclawApiChange}
        models={openclawForm.openclawModels}
        onModelsChange={openclawForm.handleOpenclawModelsChange}
        userAgent={openclawForm.openclawUserAgent}
        onUserAgentChange={openclawForm.handleOpenclawUserAgentChange}
      />
      <AdditiveConfigEditor
        value={form.getValues("settingsConfig")}
        onChange={(config) => form.setValue("settingsConfig", config)}
        placeholder={CONFIG_PLACEHOLDER}
        isDarkMode={isDarkMode}
      />
      {settingsConfigErrorField}
    </>
  );
}
