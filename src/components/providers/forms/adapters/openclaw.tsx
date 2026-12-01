import {
  openclawProviderPresets,
  rebaseOpenClawSuggestedDefaults,
  type OpenClawProviderPreset,
} from "@/config/openclawProviderPresets";
import { useOpenClawLiveProviderIds } from "@/hooks/useOpenClaw";
import { OpenClawFormFields } from "../OpenClawFormFields";
import { useOpenclawFormState } from "../hooks/useOpenclawFormState";
import { useAdditiveProviderKey } from "../hooks/useAdditiveProviderKey";
import { indexedEntries, presetFormValues } from "./presetFormValues";
import { NO_MANAGED_AUTH_SOURCE, settingsJsonEditor } from "./shared";
import type {
  AppFormState,
  AppStateContext,
  ProviderFormAdapter,
} from "./types";

const PLACEHOLDER = `{
  "baseUrl": "https://api.example.com/v1",
  "apiKey": "your-api-key-here",
  "api": "openai-completions",
  "models": []
}`;

function useOpenclawAppState(ctx: AppStateContext): AppFormState {
  const openclawForm = useOpenclawFormState({
    initialData: ctx.initialData,
    appId: "openclaw",
    providerId: ctx.providerId,
    onSettingsConfigChange: ctx.setSettingsConfig,
    getSettingsConfig: () => ctx.form.getValues("settingsConfig"),
  });
  const { data: liveIds = [], isLoading: liveIdsLoading } =
    useOpenClawLiveProviderIds(true);
  const providerKey = useAdditiveProviderKey({
    app: "openclaw",
    isEditMode: ctx.isEditMode,
    providerId: ctx.providerId,
    value: openclawForm.openclawProviderKey,
    onChange: openclawForm.setOpenclawProviderKey,
    takenKeys: openclawForm.existingOpenclawKeys,
    liveIds,
    liveIdsLoading,
  });

  return {
    keyField: providerKey.field,
    fields: (
      <OpenClawFormFields
        baseUrl={openclawForm.openclawBaseUrl}
        onBaseUrlChange={openclawForm.handleOpenclawBaseUrlChange}
        apiKey={openclawForm.openclawApiKey}
        onApiKeyChange={openclawForm.handleOpenclawApiKeyChange}
        category={ctx.category}
        {...ctx.apiKeyLink}
        api={openclawForm.openclawApi}
        onApiChange={openclawForm.handleOpenclawApiChange}
        models={openclawForm.openclawModels}
        onModelsChange={openclawForm.handleOpenclawModelsChange}
        userAgent={openclawForm.openclawUserAgent}
        onUserAgentChange={openclawForm.handleOpenclawUserAgentChange}
      />
    ),
    configEditor: settingsJsonEditor(ctx, PLACEHOLDER),
    applyPreset: (entry) => {
      const preset = entry.preset as OpenClawProviderPreset;
      const config = preset.settingsConfig;

      // The active preset also carries suggestedDefaults for OpenClaw
      ctx.setActivePreset({
        id: entry.id,
        category: preset.category,
        isPartner: preset.isPartner,
        partnerPromotionKey: preset.partnerPromotionKey,
        suggestedDefaults: preset.suggestedDefaults,
      });
      openclawForm.resetOpenclawState(config);

      return presetFormValues(preset, ctx.t, JSON.stringify(config, null, 2));
    },
    resetForCustom: () => openclawForm.resetOpenclawState(),
    submit: () => ({
      checks: { providerKey: providerKey.check() },
      managedAuth: NO_MANAGED_AUTH_SOURCE,
      settingsConfig: { kind: "editor" },
      providerKey: () => openclawForm.openclawProviderKey,
      meta: { kind: "plain" },
      // Align the preset's model refs with the submitted provider key
      rebaseSuggestedDefaults: rebaseOpenClawSuggestedDefaults,
    }),
  };
}

/** OpenClaw provider form (REF-19). */
export const openclawAdapter: ProviderFormAdapter = {
  capabilities: {},
  presetEntries: () => indexedEntries("openclaw", openclawProviderPresets),
  useAppState: useOpenclawAppState,
};
