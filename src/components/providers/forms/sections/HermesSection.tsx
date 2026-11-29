import { useTranslation } from "react-i18next";
import type { HermesProviderPreset } from "@/config/hermesProviderPresets";
import { useHermesLiveProviderIds } from "@/hooks/useHermes";
import { formAdapters } from "../adapters";
import { HermesFormFields } from "../HermesFormFields";
import { useHermesFormState } from "../hooks";
import {
  AdditiveConfigEditor,
  AdditiveProviderKeyField,
  providerKeyLockState,
  type AdditiveSectionProps,
} from "./additiveShared";
import { useSectionHandle } from "./types";

const CONFIG_PLACEHOLDER = `{
  "name": "my-provider",
  "base_url": "https://api.example.com/v1",
  "api_key": ""
}`;

/**
 * Hermes part of ProviderForm (CCS-213): owns the Hermes custom-provider
 * state (provider key, endpoint, API mode, models, rate limit) and
 * contributes it on submit through the Hermes form adapter.
 */
export function HermesSection({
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
  const hermesForm = useHermesFormState({
    initialData,
    appId,
    providerId,
    onSettingsConfigChange: (config) => form.setValue("settingsConfig", config),
    getSettingsConfig: () => form.getValues("settingsConfig"),
  });
  const { data: liveKeys = [], isLoading: isLiveKeysLoading } =
    useHermesLiveProviderIds(true);
  const keyState = providerKeyLockState({
    providerKey: hermesForm.hermesProviderKey,
    providerId,
    isEditMode,
    storedKeys: hermesForm.existingHermesKeys,
    liveKeys,
    isLiveKeysLoading,
  });

  useSectionHandle(handleRef, {
    collectSubmitValues: () =>
      formAdapters.hermes.collectSubmitValues(keyState, t),
    applyPreset: (entry) => {
      const preset = entry ? (entry.preset as HermesProviderPreset) : null;
      hermesForm.resetHermesState(
        formAdapters.hermes.presetState(preset).config,
      );
      if (preset) form.reset(formAdapters.hermes.presetFormValues(preset, t));
    },
  });

  return (
    <>
      {renderBasicFields(
        <AdditiveProviderKeyField
          id="hermes-key"
          i18nPrefix="hermes.form."
          keyState={keyState}
          onChange={hermesForm.setHermesProviderKey}
        />,
      )}
      <HermesFormFields
        baseUrl={hermesForm.hermesBaseUrl}
        onBaseUrlChange={hermesForm.handleHermesBaseUrlChange}
        apiKey={hermesForm.hermesApiKey}
        onApiKeyChange={hermesForm.handleHermesApiKeyChange}
        category={category}
        shouldShowApiKeyLink={apiKeyLink.shouldShowApiKeyLink}
        websiteUrl={apiKeyLink.websiteUrl}
        isPartner={apiKeyLink.isPartner}
        partnerPromotionKey={apiKeyLink.partnerPromotionKey}
        apiMode={hermesForm.hermesApiMode}
        onApiModeChange={hermesForm.handleHermesApiModeChange}
        models={hermesForm.hermesModels}
        onModelsChange={hermesForm.handleHermesModelsChange}
        rateLimitDelay={hermesForm.hermesRateLimitDelay}
        onRateLimitDelayChange={hermesForm.handleHermesRateLimitDelayChange}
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
