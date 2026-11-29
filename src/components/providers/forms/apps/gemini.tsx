import { useCallback, useState } from "react";
import {
  geminiProviderPresets,
  type GeminiProviderPreset,
} from "@/config/geminiProviderPresets";
import GeminiConfigEditor from "../GeminiConfigEditor";
import { GeminiFormFields } from "../GeminiFormFields";
import { GEMINI_DEFAULT_CONFIG } from "../helpers/opencodeFormUtils";
import {
  useApiKeyLink,
  useApiKeyState,
  useBaseUrlState,
  useGeminiCommonConfig,
  useGeminiConfigState,
  useSpeedTestEndpoints,
} from "../hooks";
import {
  categoryOf,
  envField,
  presetEndpointCandidates,
  presetFormValues,
  SettingsConfigErrorField,
} from "./shared";
import {
  defineStrategy,
  type StrategyContext,
  type StrategyViewProps,
} from "./types";

type GeminiEnvKey =
  | "GEMINI_API_KEY"
  | "GOOGLE_GEMINI_BASE_URL"
  | "GEMINI_MODEL";

function useGeminiState(ctx: StrategyContext) {
  const { form, initialData, category, selectedPresetId, presetEntries } = ctx;
  const settingsConfig = form.getValues("settingsConfig");

  const handleSettingsConfigChange = useCallback(
    (config: string) => {
      form.setValue("settingsConfig", config);
    },
    [form],
  );

  // Only used for `showApiKey`; the Gemini key itself lives in the env editor.
  const { showApiKey } = useApiKeyState({
    initialConfig: settingsConfig,
    onConfigChange: handleSettingsConfigChange,
    selectedPresetId,
    category,
    appType: "gemini",
  });

  // Mirrors GOOGLE_GEMINI_BASE_URL for the speed test and Copilot detection.
  const { baseUrl } = useBaseUrlState({
    appType: "gemini",
    category,
    settingsConfig,
    codexConfig: "",
    onSettingsConfigChange: handleSettingsConfigChange,
    onCodexConfigChange: () => {},
  });

  const configState = useGeminiConfigState({ initialData });
  const {
    handleGeminiApiKeyChange: originalHandleApiKeyChange,
    handleGeminiBaseUrlChange: originalHandleBaseUrlChange,
    handleGeminiModelChange: originalHandleModelChange,
  } = configState;

  const updateEnvField = useCallback(
    (key: GeminiEnvKey, value: string) => {
      try {
        const config = JSON.parse(form.getValues("settingsConfig") || "{}") as {
          env?: Record<string, unknown>;
        };
        if (!config.env || typeof config.env !== "object") {
          config.env = {};
        }
        config.env[key] = value;
        form.setValue("settingsConfig", JSON.stringify(config, null, 2));
      } catch {
        // settingsConfig is not valid JSON yet; the user is still editing it
      }
    },
    [form],
  );

  const handleApiKeyChange = useCallback(
    (key: string) => {
      originalHandleApiKeyChange(key);
      updateEnvField("GEMINI_API_KEY", key.trim());
    },
    [originalHandleApiKeyChange, updateEnvField],
  );

  const handleBaseUrlChange = useCallback(
    (url: string) => {
      originalHandleBaseUrlChange(url);
      updateEnvField("GOOGLE_GEMINI_BASE_URL", url.trim().replace(/\/+$/, ""));
    },
    [originalHandleBaseUrlChange, updateEnvField],
  );

  const handleModelChange = useCallback(
    (model: string) => {
      originalHandleModelChange(model);
      updateEnvField("GEMINI_MODEL", model.trim());
    },
    [originalHandleModelChange, updateEnvField],
  );

  const commonConfig = useGeminiCommonConfig({
    envValue: configState.geminiEnv,
    onEnvChange: configState.handleGeminiEnvChange,
    envStringToObj: configState.envStringToObj,
    envObjToString: configState.envObjToString,
    initialData,
    initialEnabled: initialData?.meta?.commonConfigEnabled,
    selectedPresetId: selectedPresetId ?? undefined,
  });

  const [isEndpointModalOpen, setIsEndpointModalOpen] = useState(false);

  const apiKeyLink = useApiKeyLink({
    appId: "gemini",
    category,
    selectedPresetId,
    presetEntries,
    formWebsiteUrl: form.watch("websiteUrl") || "",
  });

  const speedTestEndpoints = useSpeedTestEndpoints({
    appId: "gemini",
    selectedPresetId,
    presetEntries,
    baseUrl,
    codexBaseUrl: "",
    initialData,
  });

  return {
    showApiKey,
    baseUrl,
    configState,
    handleApiKeyChange,
    handleBaseUrlChange,
    handleModelChange,
    commonConfig,
    apiKeyLink,
    speedTestEndpoints,
    isEndpointModalOpen,
    setIsEndpointModalOpen,
  };
}

type GeminiState = ReturnType<typeof useGeminiState>;

function GeminiFields({ state, ctx }: StrategyViewProps<GeminiState>) {
  const { form, category, providerId, isEditMode } = ctx;
  const { configState, commonConfig, apiKeyLink } = state;

  return (
    <>
      <GeminiFormFields
        providerId={providerId}
        shouldShowApiKey={state.showApiKey(
          form.getValues("settingsConfig"),
          isEditMode,
        )}
        apiKey={configState.geminiApiKey}
        onApiKeyChange={state.handleApiKeyChange}
        category={category}
        shouldShowApiKeyLink={apiKeyLink.shouldShowApiKeyLink}
        websiteUrl={apiKeyLink.websiteUrl}
        isPartner={apiKeyLink.isPartner}
        partnerPromotionKey={apiKeyLink.partnerPromotionKey}
        shouldShowSpeedTest={
          category !== "official" && category !== "cloud_provider"
        }
        baseUrl={configState.geminiBaseUrl}
        onBaseUrlChange={state.handleBaseUrlChange}
        isEndpointModalOpen={state.isEndpointModalOpen}
        onEndpointModalToggle={state.setIsEndpointModalOpen}
        onCustomEndpointsChange={ctx.setDraftCustomEndpoints}
        autoSelect={ctx.endpointAutoSelect}
        onAutoSelectChange={ctx.setEndpointAutoSelect}
        shouldShowModelField={true}
        model={configState.geminiModel}
        onModelChange={state.handleModelChange}
        speedTestEndpoints={state.speedTestEndpoints}
      />

      <GeminiConfigEditor
        envValue={configState.geminiEnv}
        configValue={configState.geminiConfig}
        onEnvChange={configState.handleGeminiEnvChange}
        onConfigChange={configState.handleGeminiConfigChange}
        useCommonConfig={commonConfig.useCommonConfig}
        onCommonConfigToggle={commonConfig.handleCommonConfigToggle}
        commonConfigSnippet={commonConfig.commonConfigSnippet}
        onCommonConfigSnippetChange={
          commonConfig.handleCommonConfigSnippetChange
        }
        onCommonConfigErrorClear={commonConfig.clearCommonConfigError}
        commonConfigError={commonConfig.commonConfigError}
        envError={configState.envError}
        configError={configState.configError}
        onExtract={commonConfig.handleExtract}
        isExtracting={commonConfig.isExtracting}
      />
      <SettingsConfigErrorField form={form} />
    </>
  );
}

function presetSection(
  settingsConfig: object,
  key: "env" | "config",
): Record<string, unknown> {
  const value = (settingsConfig as Record<string, unknown>)[key];
  return value && typeof value === "object"
    ? (value as Record<string, unknown>)
    : {};
}

export const geminiStrategy = defineStrategy<GeminiState>({
  kind: "form",
  appId: "gemini",
  presets: geminiProviderPresets,
  presetCategory: categoryOf,
  defaultSettings: GEMINI_DEFAULT_CONFIG,
  showPricingConfig: true,
  useAppState: useGeminiState,

  authHints: (state) => ({ baseUrl: state.baseUrl }),

  resetToCustom(state) {
    state.configState.resetGeminiConfig({}, {});
  },

  applyPreset(rawPreset, state, _ctx, t) {
    const preset = rawPreset as GeminiProviderPreset;
    state.configState.resetGeminiConfig(
      presetSection(preset.settingsConfig, "env"),
      presetSection(preset.settingsConfig, "config"),
    );
    return { values: presetFormValues(preset, preset.settingsConfig, t) };
  },

  validate(state, ctx) {
    const { t, category } = ctx;
    const issues: string[] = [];
    if (category !== "official" && category !== "cloud_provider") {
      if (!state.configState.geminiBaseUrl.trim()) {
        issues.push(t("providerForm.endpointRequired"));
      }
      if (!state.configState.geminiApiKey.trim()) {
        issues.push(t("providerForm.apiKeyRequired"));
      }
    }
    return { issues };
  },

  buildSettingsConfig(state, _ctx, values) {
    const { geminiEnv, geminiConfig, envStringToObj } = state.configState;
    try {
      const envObj = envStringToObj(geminiEnv);
      const configObj = geminiConfig.trim() ? JSON.parse(geminiConfig) : {};
      return JSON.stringify({ env: envObj, config: configObj });
    } catch {
      return values.settingsConfig.trim();
    }
  },

  buildMeta: (state) => ({
    commonConfigEnabled: state.commonConfig.useCommonConfig,
  }),

  Fields: GeminiFields,

  endpointCandidates: (presetId) =>
    presetEndpointCandidates("gemini", geminiProviderPresets, presetId),
  configEndpoints: (settingsConfig) =>
    envField(settingsConfig, "GOOGLE_GEMINI_BASE_URL"),
});
