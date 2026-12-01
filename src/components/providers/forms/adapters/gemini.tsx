import { useCallback, useState } from "react";
import {
  geminiProviderPresets,
  type GeminiProviderPreset,
} from "@/config/geminiProviderPresets";
import { settingsOf } from "@/types/providerSettings";
import GeminiConfigEditor from "../GeminiConfigEditor";
import { GeminiFormFields } from "../GeminiFormFields";
import {
  useApiKeyState,
  useBaseUrlState,
  useGeminiCommonConfig,
  useGeminiConfigState,
  useSpeedTestEndpoints,
} from "../hooks";
import { indexedEntries, presetFormValues } from "./presetFormValues";
import type {
  AppFormState,
  AppStateContext,
  ProviderFormAdapter,
} from "./types";

type GeminiEnvField =
  | "GEMINI_API_KEY"
  | "GOOGLE_GEMINI_BASE_URL"
  | "GEMINI_MODEL";

function useGeminiAppState(ctx: AppStateContext): AppFormState {
  const { form, category, initialData, shared } = ctx;
  const settingsConfig = form.getValues("settingsConfig");
  const [isEndpointModalOpen, setIsEndpointModalOpen] = useState(false);

  const { showApiKey } = useApiKeyState({
    initialConfig: settingsConfig,
    onConfigChange: ctx.setSettingsConfig,
    selectedPresetId: ctx.selectedPresetId,
    category,
    appType: "gemini",
  });
  // The env base URL also drives speed-test candidates and Copilot detection
  const { baseUrl } = useBaseUrlState({
    appType: "gemini",
    category,
    settingsConfig,
    codexConfig: "",
    onSettingsConfigChange: ctx.setSettingsConfig,
    onCodexConfigChange: () => {},
  });

  const {
    geminiEnv,
    geminiConfig,
    geminiApiKey,
    geminiBaseUrl,
    geminiModel,
    envError,
    configError,
    handleGeminiApiKeyChange,
    handleGeminiBaseUrlChange,
    handleGeminiModelChange,
    handleGeminiEnvChange,
    handleGeminiConfigChange,
    resetGeminiConfig,
    envStringToObj,
    envObjToString,
  } = useGeminiConfigState({ initialData });

  // Field edits also update the env in the JSON editor text
  const updateEnvField = useCallback(
    (key: GeminiEnvField, value: string) => {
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
        // 有意忽略
      }
    },
    [form],
  );
  const onApiKeyChange = useCallback(
    (key: string) => {
      handleGeminiApiKeyChange(key);
      updateEnvField("GEMINI_API_KEY", key.trim());
    },
    [handleGeminiApiKeyChange, updateEnvField],
  );
  const onBaseUrlChange = useCallback(
    (url: string) => {
      handleGeminiBaseUrlChange(url);
      updateEnvField("GOOGLE_GEMINI_BASE_URL", url.trim().replace(/\/+$/, ""));
    },
    [handleGeminiBaseUrlChange, updateEnvField],
  );
  const onModelChange = useCallback(
    (model: string) => {
      handleGeminiModelChange(model);
      updateEnvField("GEMINI_MODEL", model.trim());
    },
    [handleGeminiModelChange, updateEnvField],
  );

  const commonConfig = useGeminiCommonConfig({
    envValue: geminiEnv,
    onEnvChange: handleGeminiEnvChange,
    envStringToObj,
    envObjToString,
    initialData,
    initialEnabled: initialData?.meta?.commonConfigEnabled ?? undefined,
    selectedPresetId: ctx.selectedPresetId ?? undefined,
  });

  const speedTestEndpoints = useSpeedTestEndpoints({
    appId: "gemini",
    selectedPresetId: ctx.selectedPresetId,
    presetEntries: ctx.presetEntries,
    baseUrl,
    codexBaseUrl: "",
    initialData,
  });

  return {
    fields: (
      <GeminiFormFields
        providerId={ctx.providerId}
        shouldShowApiKey={showApiKey(settingsConfig, ctx.isEditMode)}
        apiKey={geminiApiKey}
        onApiKeyChange={onApiKeyChange}
        category={category}
        {...ctx.apiKeyLink}
        shouldShowSpeedTest={
          category !== "official" && category !== "cloud_provider"
        }
        baseUrl={geminiBaseUrl}
        onBaseUrlChange={onBaseUrlChange}
        isEndpointModalOpen={isEndpointModalOpen}
        onEndpointModalToggle={setIsEndpointModalOpen}
        onCustomEndpointsChange={shared.setDraftCustomEndpoints}
        autoSelect={shared.endpointAutoSelect}
        onAutoSelectChange={shared.setEndpointAutoSelect}
        shouldShowModelField={true}
        model={geminiModel}
        onModelChange={onModelChange}
        speedTestEndpoints={speedTestEndpoints}
      />
    ),
    configEditor: (
      <>
        <GeminiConfigEditor
          envValue={geminiEnv}
          configValue={geminiConfig}
          onEnvChange={handleGeminiEnvChange}
          onConfigChange={handleGeminiConfigChange}
          useCommonConfig={commonConfig.useCommonConfig}
          onCommonConfigToggle={commonConfig.handleCommonConfigToggle}
          commonConfigSnippet={commonConfig.commonConfigSnippet}
          onCommonConfigSnippetChange={
            commonConfig.handleCommonConfigSnippetChange
          }
          onCommonConfigErrorClear={commonConfig.clearCommonConfigError}
          commonConfigError={commonConfig.commonConfigError}
          envError={envError}
          configError={configError}
          onExtract={commonConfig.handleExtract}
          isExtracting={commonConfig.isExtracting}
        />
        {ctx.settingsConfigErrorField}
      </>
    ),
    applyPreset: (entry) => {
      const preset = entry.preset as GeminiProviderPreset;
      const geminiSettings = settingsOf(preset.settingsConfig, "gemini");
      const rawConfig = geminiSettings.config;
      resetGeminiConfig(
        geminiSettings.env ?? {},
        rawConfig && typeof rawConfig === "object" && !Array.isArray(rawConfig)
          ? (rawConfig as Record<string, unknown>)
          : {},
      );
      return presetFormValues(
        preset,
        ctx.t,
        JSON.stringify(preset.settingsConfig, null, 2),
      );
    },
    resetForCustom: () => resetGeminiConfig({}, {}),
    submit: () => ({
      checks: {
        credentials: {
          endpoint: geminiBaseUrl,
          apiKey: geminiApiKey,
          managedAuthExempt: false,
        },
      },
      managedAuth: { presetProviderType: undefined, baseUrl },
      settingsConfig: {
        kind: "gemini",
        env: geminiEnv,
        config: geminiConfig,
        parseEnv: envStringToObj,
      },
      meta: {
        kind: "gemini",
        commonConfigEnabled: commonConfig.useCommonConfig,
      },
    }),
  };
}

/** Gemini CLI provider form (REF-19). */
export const geminiAdapter: ProviderFormAdapter = {
  capabilities: { advancedConfig: true },
  presetEntries: () => indexedEntries("gemini", geminiProviderPresets),
  useAppState: useGeminiAppState,
};
