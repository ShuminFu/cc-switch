import { useOpenClawLiveProviderIds } from "@/hooks/useOpenClaw";
import {
  openclawProviderPresets,
  rebaseOpenClawSuggestedDefaults,
  type OpenClawProviderPreset,
} from "@/config/openclawProviderPresets";
import { OpenClawFormFields } from "../OpenClawFormFields";
import { OPENCLAW_DEFAULT_CONFIG } from "../helpers/opencodeFormUtils";
import { useApiKeyLink, useOpenclawFormState } from "../hooks";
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

const OPENCLAW_CONFIG_PLACEHOLDER = `{
  "baseUrl": "https://api.example.com/v1",
  "apiKey": "your-api-key-here",
  "api": "openai-completions",
  "models": []
}`;

function useOpenclawState(ctx: StrategyContext) {
  const { form, initialData, providerId, category } = ctx;

  const openclawForm = useOpenclawFormState({
    initialData,
    appId: "openclaw",
    providerId,
    onSettingsConfigChange: (config) => form.setValue("settingsConfig", config),
    getSettingsConfig: () => form.getValues("settingsConfig"),
  });

  const { data: liveIds = [], isLoading: isLiveIdsLoading } =
    useOpenClawLiveProviderIds(true);

  const keyGuard = useProviderKeyGuard({
    ctx,
    existingKeys: openclawForm.existingOpenclawKeys,
    liveIds,
    isLiveIdsLoading,
  });

  const apiKeyLink = useApiKeyLink({
    appId: "openclaw",
    category,
    selectedPresetId: ctx.selectedPresetId,
    presetEntries: ctx.presetEntries,
    formWebsiteUrl: form.watch("websiteUrl") || "",
  });

  return { openclawForm, keyGuard, apiKeyLink };
}

type OpenclawState = ReturnType<typeof useOpenclawState>;

function OpenclawKeyField({ state }: StrategyViewProps<OpenclawState>) {
  return (
    <ProviderKeyField
      id="openclaw-key"
      ns="openclaw"
      value={state.openclawForm.openclawProviderKey}
      onChange={state.openclawForm.setOpenclawProviderKey}
      guard={state.keyGuard}
    />
  );
}

function OpenclawFields({ state, ctx }: StrategyViewProps<OpenclawState>) {
  const { openclawForm, apiKeyLink } = state;
  return (
    <>
      <OpenClawFormFields
        baseUrl={openclawForm.openclawBaseUrl}
        onBaseUrlChange={openclawForm.handleOpenclawBaseUrlChange}
        apiKey={openclawForm.openclawApiKey}
        onApiKeyChange={openclawForm.handleOpenclawApiKeyChange}
        category={ctx.category}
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
      <JsonSettingsEditor ctx={ctx} placeholder={OPENCLAW_CONFIG_PLACEHOLDER} />
    </>
  );
}

export const openclawStrategy = defineStrategy<OpenclawState>({
  kind: "form",
  appId: "openclaw",
  presets: openclawProviderPresets,
  presetCategory: categoryOf,
  defaultSettings: OPENCLAW_DEFAULT_CONFIG,
  showPricingConfig: false,
  useAppState: useOpenclawState,

  resetToCustom(state) {
    state.openclawForm.resetOpenclawState();
  },

  applyPreset(rawPreset, state, _ctx, t) {
    const preset = rawPreset as OpenClawProviderPreset;
    state.openclawForm.resetOpenclawState(preset.settingsConfig);
    return {
      values: presetFormValues(preset, preset.settingsConfig, t),
      suggestedDefaults: preset.suggestedDefaults,
    };
  },

  validate(state, ctx) {
    const error = validateProviderKey(
      state.openclawForm.openclawProviderKey,
      state.keyGuard,
      "openclaw",
      ctx.t,
    );
    return error ? { error } : {};
  },

  payloadExtras: (state) => ({
    providerKey: state.openclawForm.openclawProviderKey,
  }),

  // Align preset model refs with the actual submitted provider key.
  rebaseSuggestedDefaults: rebaseOpenClawSuggestedDefaults,

  KeyField: OpenclawKeyField,
  Fields: OpenclawFields,

  configEndpoints: (settingsConfig) => stringField(settingsConfig, "baseUrl"),
});
