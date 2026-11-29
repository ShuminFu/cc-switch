import { useCallback } from "react";
import { useTranslation } from "react-i18next";
import type { UseFormReturn } from "react-hook-form";
import type { ProviderFormData } from "@/lib/schemas/provider";
import type { GeminiProviderPreset } from "@/config/geminiProviderPresets";
import type { ProviderCategory, ProviderMeta } from "@/types";
import { asRecord } from "@/utils/typeGuards";
import GeminiConfigEditor from "../GeminiConfigEditor";
import { GeminiFormFields } from "../GeminiFormFields";
import { useApiKeyLink } from "../hooks/useApiKeyLink";
import { useGeminiCommonConfig } from "../hooks/useGeminiCommonConfig";
import { useGeminiConfigState } from "../hooks/useGeminiConfigState";
import type { ProviderFormAppAdapter } from "./types";

type GeminiEnvField =
  | "GEMINI_API_KEY"
  | "GOOGLE_GEMINI_BASE_URL"
  | "GEMINI_MODEL";

interface UseGeminiFormAdapterOptions {
  form: UseFormReturn<ProviderFormData>;
  /** Whether Gemini is the form's app; other apps get no initial data. */
  isActive: boolean;
  initialData?: {
    settingsConfig?: Record<string, unknown>;
    meta?: ProviderMeta;
  };
  category?: ProviderCategory;
  selectedPresetId: string | null;
  presetEntries: Parameters<typeof useApiKeyLink>[0]["presetEntries"];
}

/** REF-10: the Gemini slice of ProviderForm (first app migrated to an adapter). */
export function useGeminiFormAdapter({
  form,
  isActive,
  initialData,
  category,
  selectedPresetId,
  presetEntries,
}: UseGeminiFormAdapterOptions): ProviderFormAppAdapter<GeminiProviderPreset> {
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
  } = useGeminiConfigState({
    initialData: isActive ? initialData : undefined,
  });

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
    initialData: isActive ? initialData : undefined,
    initialEnabled: isActive
      ? initialData?.meta?.commonConfigEnabled
      : undefined,
    selectedPresetId: selectedPresetId ?? undefined,
  });

  const apiKeyLink = useApiKeyLink({
    appId: "gemini",
    category,
    selectedPresetId,
    presetEntries,
    formWebsiteUrl: form.watch("websiteUrl") || "",
  });

  return {
    validate: () => {
      const issues: string[] = [];
      if (!geminiBaseUrl.trim()) {
        issues.push(
          t("providerForm.endpointRequired", {
            defaultValue: "非官方供应商请填写 API 端点",
          }),
        );
      }
      if (!geminiApiKey.trim()) {
        issues.push(
          t("providerForm.apiKeyRequired", {
            defaultValue: "非官方供应商请填写 API Key",
          }),
        );
      }
      return issues;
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

    commonConfigEnabled: commonConfig.useCommonConfig,

    resetToCustom: () => resetGeminiConfig({}, {}),

    applyPreset: (preset) => {
      const presetConfig = asRecord(preset.settingsConfig);
      resetGeminiConfig(
        asRecord(presetConfig.env),
        asRecord(presetConfig.config),
      );
    },

    renderFields: (shared) => (
      <GeminiFormFields
        providerId={shared.providerId}
        shouldShowApiKey={shared.shouldShowApiKey}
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
        onCustomEndpointsChange={shared.onCustomEndpointsChange}
        autoSelect={shared.autoSelect}
        onAutoSelectChange={shared.onAutoSelectChange}
        shouldShowModelField={true}
        model={geminiModel}
        onModelChange={handleModelChange}
        speedTestEndpoints={shared.speedTestEndpoints}
      />
    ),

    renderEditor: () => (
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
    ),
  };
}
