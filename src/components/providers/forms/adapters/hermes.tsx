import {
  hermesProviderPresets,
  type HermesProviderPreset,
} from "@/config/hermesProviderPresets";
import { useHermesLiveProviderIds } from "@/hooks/useHermes";
import { HermesFormFields } from "../HermesFormFields";
import { useHermesFormState } from "../hooks/useHermesFormState";
import { useAdditiveProviderKey } from "../hooks/useAdditiveProviderKey";
import { indexedEntries, presetFormValues } from "./presetFormValues";
import { NO_MANAGED_AUTH_SOURCE, settingsJsonEditor } from "./shared";
import type {
  AppFormState,
  AppStateContext,
  ProviderFormAdapter,
} from "./types";

const PLACEHOLDER = `{
  "name": "my-provider",
  "base_url": "https://api.example.com/v1",
  "api_key": ""
}`;

function useHermesAppState(ctx: AppStateContext): AppFormState {
  const hermesForm = useHermesFormState({
    initialData: ctx.initialData,
    appId: "hermes",
    providerId: ctx.providerId,
    onSettingsConfigChange: ctx.setSettingsConfig,
    getSettingsConfig: () => ctx.form.getValues("settingsConfig"),
  });
  const { data: liveIds = [], isLoading: liveIdsLoading } =
    useHermesLiveProviderIds(true);
  const providerKey = useAdditiveProviderKey({
    app: "hermes",
    isEditMode: ctx.isEditMode,
    providerId: ctx.providerId,
    value: hermesForm.hermesProviderKey,
    onChange: hermesForm.setHermesProviderKey,
    takenKeys: hermesForm.existingHermesKeys,
    liveIds,
    liveIdsLoading,
  });

  return {
    keyField: providerKey.field,
    fields: (
      <HermesFormFields
        baseUrl={hermesForm.hermesBaseUrl}
        onBaseUrlChange={hermesForm.handleHermesBaseUrlChange}
        apiKey={hermesForm.hermesApiKey}
        onApiKeyChange={hermesForm.handleHermesApiKeyChange}
        category={ctx.category}
        {...ctx.apiKeyLink}
        apiMode={hermesForm.hermesApiMode}
        onApiModeChange={hermesForm.handleHermesApiModeChange}
        models={hermesForm.hermesModels}
        onModelsChange={hermesForm.handleHermesModelsChange}
        rateLimitDelay={hermesForm.hermesRateLimitDelay}
        onRateLimitDelayChange={hermesForm.handleHermesRateLimitDelayChange}
      />
    ),
    configEditor: settingsJsonEditor(ctx, PLACEHOLDER),
    applyPreset: (entry) => {
      const preset = entry.preset as HermesProviderPreset;
      const config = preset.settingsConfig;
      hermesForm.resetHermesState(config);
      return presetFormValues(preset, ctx.t, JSON.stringify(config, null, 2));
    },
    resetForCustom: () => hermesForm.resetHermesState(),
    submit: () => ({
      checks: { providerKey: providerKey.check() },
      managedAuth: NO_MANAGED_AUTH_SOURCE,
      settingsConfig: { kind: "editor" },
      providerKey: () => hermesForm.hermesProviderKey,
      meta: { kind: "plain" },
    }),
  };
}

/** Hermes Agent provider form (REF-19). */
export const hermesAdapter: ProviderFormAdapter = {
  capabilities: {},
  presetEntries: () => indexedEntries("hermes", hermesProviderPresets),
  useAppState: useHermesAppState,
};
