import { useTranslation } from "react-i18next";
import {
  rebaseOpenClawSuggestedDefaults,
  type OpenClawProviderPreset,
} from "@/config/openclawProviderPresets";
import { useOpenClawLiveProviderIds } from "@/hooks/useOpenClaw";
import { OpenClawFormFields } from "../OpenClawFormFields";
import { useApiKeyLink } from "../hooks/useApiKeyLink";
import { useOpenclawFormState } from "../hooks/useOpenclawFormState";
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

const OPENCLAW_CONFIG_PLACEHOLDER = `{
  "baseUrl": "https://api.example.com/v1",
  "apiKey": "your-api-key-here",
  "api": "openai-completions",
  "models": []
}`;

/** REF-10: the OpenClaw slice of ProviderForm. */
export function useOpenClawFormAdapter({
  form,
  providerId,
  isEditMode,
  initialData,
  category,
  selectedPresetId,
  presetEntries,
}: ProviderFormAdapterContext): ProviderFormAppAdapter<OpenClawProviderPreset> {
  const { t } = useTranslation();

  const openclawForm = useOpenclawFormState({
    initialData,
    appId: "openclaw",
    providerId,
    onSettingsConfigChange: (config) => form.setValue("settingsConfig", config),
    getSettingsConfig: () => form.getValues("settingsConfig"),
  });
  const { data: liveProviderIds = [], isLoading: isLiveProviderIdsLoading } =
    useOpenClawLiveProviderIds(true);

  const keyGuard = useProviderKeyGuard({
    providerKey: openclawForm.openclawProviderKey,
    providerId,
    isEditMode,
    existingKeys: openclawForm.existingOpenclawKeys,
    liveProviderIds,
    isLiveProviderIdsLoading,
  });

  const apiKeyLink = useApiKeyLink({
    appId: "openclaw",
    category,
    selectedPresetId,
    presetEntries,
    formWebsiteUrl: form.watch("websiteUrl") || "",
  });

  const keyMessages: ProviderKeyMessages = {
    label: t("openclaw.providerKey"),
    placeholder: t("openclaw.providerKeyPlaceholder"),
    required: t("openclaw.providerKeyRequired"),
    invalid: t("openclaw.providerKeyInvalid"),
    duplicate: t("openclaw.providerKeyDuplicate"),
    hint: t("openclaw.providerKeyHint"),
    lockedHint: t("openclaw.providerKeyLockedHint"),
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
      payload.providerKey = openclawForm.openclawProviderKey;
      // Align preset model refs with the actual submitted provider key.
      if (payload.suggestedDefaults && payload.providerKey) {
        payload.suggestedDefaults = rebaseOpenClawSuggestedDefaults(
          payload.suggestedDefaults,
          payload.providerKey,
        );
      }
    },

    resetToCustom: () => openclawForm.resetOpenclawState(),

    applyPreset: (preset) => {
      openclawForm.resetOpenclawState(preset.settingsConfig);
      return presetFormValues(t, preset, preset.settingsConfig);
    },

    presetSuggestedDefaults: (preset) => preset.suggestedDefaults,

    renderBeforeName: () => (
      <ProviderKeyField
        id="openclaw-key"
        value={openclawForm.openclawProviderKey}
        onChange={openclawForm.setOpenclawProviderKey}
        guard={keyGuard}
        messages={keyMessages}
      />
    ),

    renderFields: () => (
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
    ),

    renderEditor: () => (
      <JsonSettingsEditor
        form={form}
        placeholder={OPENCLAW_CONFIG_PLACEHOLDER}
      />
    ),
  };
}
