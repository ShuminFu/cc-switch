import { useTranslation } from "react-i18next";
import type { HermesProviderPreset } from "@/config/hermesProviderPresets";
import { useHermesLiveProviderIds } from "@/hooks/useHermes";
import { HermesFormFields } from "../HermesFormFields";
import { useApiKeyLink } from "../hooks/useApiKeyLink";
import { useHermesFormState } from "../hooks/useHermesFormState";
import {
  JsonSettingsEditor,
  presetFormValues,
  ProviderKeyField,
  useProviderKeyGuard,
  type ProviderKeyMessages,
} from "./shared";
import type {
  ProviderFormAdapterContext,
  ProviderFormAppAdapter,
} from "./types";

const HERMES_CONFIG_PLACEHOLDER = `{
  "name": "my-provider",
  "base_url": "https://api.example.com/v1",
  "api_key": ""
}`;

/** REF-10: the Hermes slice of ProviderForm. */
export function useHermesFormAdapter({
  form,
  providerId,
  isEditMode,
  initialData,
  category,
  selectedPresetId,
  presetEntries,
}: ProviderFormAdapterContext): ProviderFormAppAdapter<HermesProviderPreset> {
  const { t } = useTranslation();

  const hermesForm = useHermesFormState({
    initialData,
    appId: "hermes",
    providerId,
    onSettingsConfigChange: (config) => form.setValue("settingsConfig", config),
    getSettingsConfig: () => form.getValues("settingsConfig"),
  });
  const { data: liveProviderIds = [], isLoading: isLiveProviderIdsLoading } =
    useHermesLiveProviderIds(true);

  const keyGuard = useProviderKeyGuard({
    providerKey: hermesForm.hermesProviderKey,
    providerId,
    isEditMode,
    existingKeys: hermesForm.existingHermesKeys,
    liveProviderIds,
    isLiveProviderIdsLoading,
  });

  const apiKeyLink = useApiKeyLink({
    appId: "hermes",
    category,
    selectedPresetId,
    presetEntries,
    formWebsiteUrl: form.watch("websiteUrl") || "",
  });

  const keyMessages: ProviderKeyMessages = {
    label: t("hermes.form.providerKey"),
    placeholder: t("hermes.form.providerKeyPlaceholder"),
    required: t("hermes.form.providerKeyRequired"),
    invalid: t("hermes.form.providerKeyInvalid"),
    duplicate: t("hermes.form.providerKeyDuplicate"),
    hint: t("hermes.form.providerKeyHint"),
    lockedHint: t("hermes.form.providerKeyLockedHint"),
  };

  return {
    showAdvancedConfig: false,

    validate: () => ({
      error: keyGuard.validate(
        keyMessages,
        t("providerForm.providerKeyStatusLoading"),
      ),
      issues: [],
    }),

    buildSettingsConfig: (fallback) => fallback,

    buildMeta: () => ({}),

    decoratePayload: (payload) => {
      payload.providerKey = hermesForm.hermesProviderKey;
    },

    resetToCustom: () => hermesForm.resetHermesState(),

    applyPreset: (preset) => {
      hermesForm.resetHermesState(preset.settingsConfig);
      return presetFormValues(t, preset, preset.settingsConfig);
    },

    renderBeforeName: () => (
      <ProviderKeyField
        id="hermes-key"
        value={hermesForm.hermesProviderKey}
        onChange={hermesForm.setHermesProviderKey}
        guard={keyGuard}
        messages={keyMessages}
      />
    ),

    renderFields: () => (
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
    ),

    renderEditor: () => (
      <JsonSettingsEditor form={form} placeholder={HERMES_CONFIG_PLACEHOLDER} />
    ),
  };
}
