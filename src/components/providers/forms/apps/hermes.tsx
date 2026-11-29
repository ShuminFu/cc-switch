import { useHermesLiveProviderIds } from "@/hooks/useHermes";
import {
  hermesProviderPresets,
  type HermesProviderPreset,
} from "@/config/hermesProviderPresets";
import { HermesFormFields } from "../HermesFormFields";
import { useApiKeyLink, useHermesFormState } from "../hooks";
import { HERMES_DEFAULT_CONFIG } from "../hooks/useHermesFormState";
import {
  categoryOf,
  JsonSettingsEditor,
  presetFormValues,
  ProviderKeyField,
  stringField,
  useProviderKeyGuard,
  validateProviderKey,
} from "./shared";
import {
  defineStrategy,
  type StrategyContext,
  type StrategyViewProps,
} from "./types";

const HERMES_CONFIG_PLACEHOLDER = `{
  "name": "my-provider",
  "base_url": "https://api.example.com/v1",
  "api_key": ""
}`;

function useHermesState(ctx: StrategyContext) {
  const { form, initialData, providerId, category } = ctx;

  const hermesForm = useHermesFormState({
    initialData,
    appId: "hermes",
    providerId,
    onSettingsConfigChange: (config) => form.setValue("settingsConfig", config),
    getSettingsConfig: () => form.getValues("settingsConfig"),
  });

  const { data: liveIds = [], isLoading: isLiveIdsLoading } =
    useHermesLiveProviderIds(true);

  const keyGuard = useProviderKeyGuard({
    ctx,
    existingKeys: hermesForm.existingHermesKeys,
    liveIds,
    isLiveIdsLoading,
  });

  const apiKeyLink = useApiKeyLink({
    appId: "hermes",
    category,
    selectedPresetId: ctx.selectedPresetId,
    presetEntries: ctx.presetEntries,
    formWebsiteUrl: form.watch("websiteUrl") || "",
  });

  return { hermesForm, keyGuard, apiKeyLink };
}

type HermesState = ReturnType<typeof useHermesState>;

function HermesKeyField({ state }: StrategyViewProps<HermesState>) {
  return (
    <ProviderKeyField
      id="hermes-key"
      ns="hermes.form"
      value={state.hermesForm.hermesProviderKey}
      onChange={state.hermesForm.setHermesProviderKey}
      guard={state.keyGuard}
    />
  );
}

function HermesFields({ state, ctx }: StrategyViewProps<HermesState>) {
  const { hermesForm, apiKeyLink } = state;
  return (
    <>
      <HermesFormFields
        baseUrl={hermesForm.hermesBaseUrl}
        onBaseUrlChange={hermesForm.handleHermesBaseUrlChange}
        apiKey={hermesForm.hermesApiKey}
        onApiKeyChange={hermesForm.handleHermesApiKeyChange}
        category={ctx.category}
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
      <JsonSettingsEditor ctx={ctx} placeholder={HERMES_CONFIG_PLACEHOLDER} />
    </>
  );
}

export const hermesStrategy = defineStrategy<HermesState>({
  kind: "form",
  appId: "hermes",
  presets: hermesProviderPresets,
  presetCategory: categoryOf,
  defaultSettings: HERMES_DEFAULT_CONFIG,
  showPricingConfig: false,
  useAppState: useHermesState,

  resetToCustom(state) {
    state.hermesForm.resetHermesState();
  },

  applyPreset(rawPreset, state, _ctx, t) {
    const preset = rawPreset as HermesProviderPreset;
    state.hermesForm.resetHermesState(preset.settingsConfig);
    return { values: presetFormValues(preset, preset.settingsConfig, t) };
  },

  validate(state, ctx) {
    const error = validateProviderKey(
      state.hermesForm.hermesProviderKey,
      state.keyGuard,
      "hermes.form",
      ctx.t,
    );
    return error ? { error } : {};
  },

  payloadExtras: (state) => ({
    providerKey: state.hermesForm.hermesProviderKey,
  }),

  KeyField: HermesKeyField,
  Fields: HermesFields,

  configEndpoints: (settingsConfig) => stringField(settingsConfig, "base_url"),
});
