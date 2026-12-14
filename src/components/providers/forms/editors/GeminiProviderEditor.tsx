import { forwardRef, useCallback, useImperativeHandle, useState } from "react";
import { useTranslation } from "react-i18next";
import type { GeminiProviderPreset } from "@/config/geminiProviderPresets";
import { GeminiFormFields } from "../GeminiFormFields";
import GeminiConfigEditor from "../GeminiConfigEditor";
import {
  useApiKeyState,
  useGeminiCommonConfig,
  useGeminiConfigState,
  useSpeedTestEndpoints,
} from "../hooks";
import { buildGeminiSettings } from "../helpers/buildAppSettings";
import { SettingsConfigErrorField } from "./SettingsConfigErrorField";
import { endpointIssues } from "./endpointIssues";
import { reportEditorError } from "./reportEditorError";
import type { ProviderEditorHandle, ProviderEditorProps } from "./types";

type GeminiEnvKey =
  | "GEMINI_API_KEY"
  | "GOOGLE_GEMINI_BASE_URL"
  | "GEMINI_MODEL";

export const GeminiProviderEditor = forwardRef<
  ProviderEditorHandle,
  ProviderEditorProps
>(function GeminiProviderEditor(
  {
    appId,
    form,
    providerId,
    initialData,
    isEditMode,
    category,
    selectedPresetId,
    presetEntries,
    watchedSettingsConfig,
    getSettingsConfig,
    onSettingsConfigChange,
    apiKeyLink,
    shouldShowSpeedTest,
    endpointAutoSelect,
    onEndpointAutoSelectChange,
    onDraftCustomEndpointsChange,
    renderBasicFields,
  },
  ref,
) {
  const { t } = useTranslation();
  const [isEndpointModalOpen, setIsEndpointModalOpen] = useState(false);

  const { showApiKey: shouldShowApiKey } = useApiKeyState({
    initialConfig: watchedSettingsConfig,
    getSettingsConfig,
    onConfigChange: onSettingsConfigChange,
    selectedPresetId,
    category,
    appType: appId,
  });

  const {
    geminiEnv,
    geminiConfig,
    geminiApiKey,
    geminiBaseUrl,
    geminiModel,
    envError,
    configError,
    handleGeminiApiKeyChange: originalHandleGeminiApiKeyChange,
    handleGeminiBaseUrlChange: originalHandleGeminiBaseUrlChange,
    handleGeminiModelChange: originalHandleGeminiModelChange,
    handleGeminiEnvChange,
    handleGeminiConfigChange,
    resetGeminiConfig,
    envStringToObj,
    envObjToString,
  } = useGeminiConfigState({ initialData });

  const updateGeminiEnvField = useCallback(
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
      } catch {}
    },
    [form],
  );

  const handleGeminiApiKeyChange = useCallback(
    (key: string) => {
      originalHandleGeminiApiKeyChange(key);
      updateGeminiEnvField("GEMINI_API_KEY", key.trim());
    },
    [originalHandleGeminiApiKeyChange, updateGeminiEnvField],
  );

  const handleGeminiBaseUrlChange = useCallback(
    (url: string) => {
      originalHandleGeminiBaseUrlChange(url);
      updateGeminiEnvField(
        "GOOGLE_GEMINI_BASE_URL",
        url.trim().replace(/\/+$/, ""),
      );
    },
    [originalHandleGeminiBaseUrlChange, updateGeminiEnvField],
  );

  const handleGeminiModelChange = useCallback(
    (model: string) => {
      originalHandleGeminiModelChange(model);
      updateGeminiEnvField("GEMINI_MODEL", model.trim());
    },
    [originalHandleGeminiModelChange, updateGeminiEnvField],
  );

  const {
    useCommonConfig,
    commonConfigSnippet,
    commonConfigError,
    handleCommonConfigToggle,
    handleCommonConfigSnippetChange,
    isExtracting,
    handleExtract,
    clearCommonConfigError,
  } = useGeminiCommonConfig({
    envValue: geminiEnv,
    onEnvChange: handleGeminiEnvChange,
    envStringToObj,
    envObjToString,
    initialData,
    initialEnabled: initialData?.meta?.commonConfigEnabled,
    selectedPresetId: selectedPresetId ?? undefined,
    enabled: true,
  });

  const speedTestEndpoints = useSpeedTestEndpoints({
    appId,
    selectedPresetId,
    presetEntries,
    baseUrl: "",
    codexBaseUrl: "",
    initialData,
  });

  const buildEditorSettings = () =>
    buildGeminiSettings(envStringToObj(geminiEnv), geminiConfig);

  useImperativeHandle(ref, () => ({
    validate() {
      const built = buildEditorSettings();
      if (!built.ok) {
        reportEditorError(t, "config.json", built);
        return { blocked: true, leadingIssues: [], trailingIssues: [] };
      }
      return {
        blocked: false,
        leadingIssues: [],
        trailingIssues: endpointIssues(t, category, {
          missingEndpoint: !geminiBaseUrl.trim(),
          missingApiKey: !geminiApiKey.trim(),
        }),
      };
    },
    buildMetaPatch: () => ({ commonConfigEnabled: useCommonConfig }),
    buildSettings() {
      // A parse failure blocks the save; never fall back to the form value.
      const built = buildEditorSettings();
      if (!built.ok) {
        reportEditorError(t, "config.json", built);
        return null;
      }
      return built.settingsConfig;
    },
    getProviderKey: () => undefined,
    getManagedAuthHints: () => ({ baseUrl: "" }),
    resetPresetScopedState() {},
    applyPreset(preset) {
      const geminiPreset = preset as GeminiProviderPreset;
      const settings = geminiPreset.settingsConfig as {
        env?: Record<string, unknown>;
        config?: Record<string, unknown>;
      };
      resetGeminiConfig(settings?.env ?? {}, settings?.config ?? {});
      return {
        settingsConfig: JSON.stringify(geminiPreset.settingsConfig, null, 2),
      };
    },
    applyCustomPreset() {
      resetGeminiConfig({}, {});
    },
  }));

  return (
    <>
      {renderBasicFields()}

      <GeminiFormFields
        providerId={providerId}
        shouldShowApiKey={shouldShowApiKey(
          form.getValues("settingsConfig"),
          isEditMode,
        )}
        apiKey={geminiApiKey}
        onApiKeyChange={handleGeminiApiKeyChange}
        category={category}
        shouldShowApiKeyLink={apiKeyLink.shouldShowApiKeyLink}
        websiteUrl={apiKeyLink.websiteUrl}
        isPartner={apiKeyLink.isPartner}
        partnerPromotionKey={apiKeyLink.partnerPromotionKey}
        shouldShowSpeedTest={shouldShowSpeedTest}
        baseUrl={geminiBaseUrl}
        onBaseUrlChange={handleGeminiBaseUrlChange}
        isEndpointModalOpen={isEndpointModalOpen}
        onEndpointModalToggle={setIsEndpointModalOpen}
        onCustomEndpointsChange={onDraftCustomEndpointsChange}
        autoSelect={endpointAutoSelect}
        onAutoSelectChange={onEndpointAutoSelectChange}
        shouldShowModelField={true}
        model={geminiModel}
        onModelChange={handleGeminiModelChange}
        speedTestEndpoints={speedTestEndpoints}
      />

      <GeminiConfigEditor
        envValue={geminiEnv}
        configValue={geminiConfig}
        onEnvChange={handleGeminiEnvChange}
        onConfigChange={handleGeminiConfigChange}
        useCommonConfig={useCommonConfig}
        onCommonConfigToggle={handleCommonConfigToggle}
        commonConfigSnippet={commonConfigSnippet}
        onCommonConfigSnippetChange={handleCommonConfigSnippetChange}
        onCommonConfigErrorClear={clearCommonConfigError}
        commonConfigError={commonConfigError}
        envError={envError}
        configError={configError}
        onExtract={handleExtract}
        isExtracting={isExtracting}
      />
      <SettingsConfigErrorField form={form} />
    </>
  );
});
