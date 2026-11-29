import { useCallback } from "react";
import { useTranslation } from "react-i18next";
import type { GeminiProviderPreset } from "@/config/geminiProviderPresets";
import { asRecord } from "@/utils/typeGuards";
import GeminiConfigEditor from "../GeminiConfigEditor";
import { GeminiFormFields } from "../GeminiFormFields";
import { useApiKeyLink } from "../hooks/useApiKeyLink";
import { shouldShowApiKeyInput } from "../hooks/useApiKeyState";
import { useGeminiCommonConfig } from "../hooks/useGeminiCommonConfig";
import { useGeminiConfigState } from "../hooks/useGeminiConfigState";
import { useSpeedTestEndpoints } from "../hooks/useSpeedTestEndpoints";
import { presetFormValues, SettingsConfigErrorField } from "./shared";
import type {
  ProviderFormAdapterContext,
  ProviderFormAppAdapter,
} from "./types";

type GeminiEnvField =
  | "GEMINI_API_KEY"
  | "GOOGLE_GEMINI_BASE_URL"
  | "GEMINI_MODEL";

/** Base URL as last written to the form's settingsConfig (speed-test seed). */
function formGeminiBaseUrl(settingsConfig: string): string {
  try {
    const url: unknown = JSON.parse(settingsConfig || "{}")?.env
      ?.GOOGLE_GEMINI_BASE_URL;
    return typeof url === "string" ? url.trim() : "";
  } catch {
    return "";
  }
}

/** REF-10: the Gemini slice of ProviderForm. */
export function useGeminiFormAdapter({
  form,
  providerId,
  isEditMode,
  initialData,
  category,
  selectedPresetId,
  presetEntries,
}: ProviderFormAdapterContext): ProviderFormAppAdapter<GeminiProviderPreset> {
  const { t } = useTranslation();

  const {
    geminiEnv,
    geminiConfig,
    geminiApiKey,
    geminiBaseUrl,
    geminiModel,
    envError,
    configError,
    handleGeminiApiKeyChange: setApiKeyState,
    handleGeminiBaseUrlChange: setBaseUrlState,
    handleGeminiModelChange: setModelState,
    handleGeminiEnvChange,
    handleGeminiConfigChange,
    resetGeminiConfig,
    envStringToObj,
    envObjToString,
  } = useGeminiConfigState({ initialData });

  // Mirror the quick-edit fields into the form's settingsConfig JSON.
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
        // 解析失败时保持默认值
      }
    },
    [form],
  );

  const handleApiKeyChange = useCallback(
    (key: string) => {
      setApiKeyState(key);
      updateEnvField("GEMINI_API_KEY", key.trim());
    },
    [setApiKeyState, updateEnvField],
  );

  const handleBaseUrlChange = useCallback(
    (url: string) => {
      setBaseUrlState(url);
      updateEnvField("GOOGLE_GEMINI_BASE_URL", url.trim().replace(/\/+$/, ""));
    },
    [setBaseUrlState, updateEnvField],
  );

  const handleModelChange = useCallback(
    (model: string) => {
      setModelState(model);
      updateEnvField("GEMINI_MODEL", model.trim());
    },
    [setModelState, updateEnvField],
  );

  const commonConfig = useGeminiCommonConfig({
    envValue: geminiEnv,
    onEnvChange: handleGeminiEnvChange,
    envStringToObj,
    envObjToString,
    initialData,
    initialEnabled: initialData?.meta?.commonConfigEnabled,
    selectedPresetId: selectedPresetId ?? undefined,
  });

  const apiKeyLink = useApiKeyLink({
    appId: "gemini",
    category,
    selectedPresetId,
    presetEntries,
    formWebsiteUrl: form.watch("websiteUrl") || "",
  });

  const settingsConfig = form.getValues("settingsConfig");
  const speedTestEndpoints = useSpeedTestEndpoints({
    appId: "gemini",
    selectedPresetId,
    presetEntries,
    baseUrl: category === "official" ? "" : formGeminiBaseUrl(settingsConfig),
    codexBaseUrl: "",
    initialData,
  });

  return {
    showAdvancedConfig: true,

    validate: () => {
      const issues: string[] = [];
      if (category !== "official" && category !== "cloud_provider") {
        if (!geminiBaseUrl.trim()) {
          issues.push(t("providerForm.endpointRequired"));
        }
        if (!geminiApiKey.trim()) {
          issues.push(t("providerForm.apiKeyRequired"));
        }
      }
      return { issues };
    },

    buildSettingsConfig: (fallback) => {
      try {
        const envObj = envStringToObj(geminiEnv);
        const configObj = geminiConfig.trim() ? JSON.parse(geminiConfig) : {};
        return JSON.stringify({ env: envObj, config: configObj });
      } catch {
        return fallback;
      }
    },

    buildMeta: () => ({ commonConfigEnabled: commonConfig.useCommonConfig }),

    resetToCustom: () => resetGeminiConfig({}, {}),

    applyPreset: (preset) => {
      const presetConfig = asRecord(preset.settingsConfig);
      resetGeminiConfig(
        asRecord(presetConfig.env),
        asRecord(presetConfig.config),
      );
      return presetFormValues(t, preset, preset.settingsConfig);
    },

    renderFields: (shared) => (
      <GeminiFormFields
        providerId={providerId}
        shouldShowApiKey={shouldShowApiKeyInput({
          config: settingsConfig,
          isEditMode,
          selectedPresetId,
          category,
          appType: "gemini",
        })}
        apiKey={geminiApiKey}
        onApiKeyChange={handleApiKeyChange}
        category={category}
        shouldShowApiKeyLink={apiKeyLink.shouldShowApiKeyLink}
        websiteUrl={apiKeyLink.websiteUrl}
        isPartner={apiKeyLink.isPartner}
        partnerPromotionKey={apiKeyLink.partnerPromotionKey}
        shouldShowSpeedTest={shared.shouldShowSpeedTest}
        baseUrl={geminiBaseUrl}
        onBaseUrlChange={handleBaseUrlChange}
        isEndpointModalOpen={shared.isEndpointModalOpen}
        onEndpointModalToggle={shared.onEndpointModalToggle}
        onCustomEndpointsChange={shared.setDraftCustomEndpoints}
        autoSelect={shared.autoSelect}
        onAutoSelectChange={shared.onAutoSelectChange}
        shouldShowModelField={true}
        model={geminiModel}
        onModelChange={handleModelChange}
        speedTestEndpoints={speedTestEndpoints}
      />
    ),

    renderEditor: () => (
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
        <SettingsConfigErrorField form={form} />
      </>
    ),
  };
}
