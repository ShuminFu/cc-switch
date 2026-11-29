import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { CodexProviderPreset } from "@/config/codexProviderPresets";
import { formAdapters } from "../adapters";
import { wantsEndpointAndKey } from "../adapters/submitValues";
import CodexConfigEditor from "../CodexConfigEditor";
import { CodexFormFields } from "../CodexFormFields";
import { useSpeedTestEndpoints } from "../hooks";
import { useSectionHandle, type ProviderFormSectionProps } from "./types";
import { useCodexFormSection } from "./useCodexFormSection";
import { useRequestOptionsState } from "./useRequestOptionsState";

export interface CodexSectionProps extends ProviderFormSectionProps {
  isProxyTakeover: boolean;
}

/**
 * Codex part of ProviderForm (CCS-213): owns the Codex form state (auth /
 * config.toml, base URL, model catalog, upstream format and reasoning,
 * common config, request options) and contributes it on submit through the
 * Codex form adapter.
 */
export function CodexSection({
  handleRef,
  form,
  appId,
  providerId,
  initialData,
  isEditMode,
  category,
  selectedPresetId,
  presetEntries,
  apiKeyLink,
  endpoints,
  settingsConfigErrorField,
  isProxyTakeover,
}: CodexSectionProps) {
  const { t } = useTranslation();
  const [isEndpointModalOpen, setIsEndpointModalOpen] = useState(false);
  const codex = useCodexFormSection({ appId, initialData, selectedPresetId });
  const requestOptions = useRequestOptionsState(initialData);

  const speedTestEndpoints = useSpeedTestEndpoints({
    appId,
    selectedPresetId,
    presetEntries,
    baseUrl: "",
    codexBaseUrl: codex.codexBaseUrl,
    initialData,
  });

  useSectionHandle(handleRef, {
    collectSubmitValues: (fallback) =>
      formAdapters.codex.collectSubmitValues(
        {
          category,
          auth: codex.codexAuth,
          config: codex.codexConfig,
          baseUrl: codex.codexBaseUrl,
          apiKey: codex.codexApiKey,
          catalogModels: codex.codexCatalogModels,
          useCommonConfig: codex.useCodexCommonConfigFlag,
          apiFormat: codex.localCodexApiFormat,
          chatReasoning: codex.codexChatReasoning,
          promptCacheRouting: codex.promptCacheRouting,
          anthropicAuthField: codex.localCodexAnthropicAuthField,
          impersonateClaudeCode: codex.localCodexImpersonateClaudeCode,
          maxOutputTokens: codex.localCodexMaxOutputTokens,
          requestOptions: requestOptions.submitState(category),
        },
        t,
        fallback,
      ),
    applyPreset: (entry) => {
      const preset = entry ? (entry.preset as CodexProviderPreset) : null;
      const state = formAdapters.codex.presetState(preset);
      codex.resetCodexConfig(state.auth, state.config, state.catalog);
      codex.setCodexChatReasoning(state.chatReasoning);
      codex.setPromptCacheRouting(state.promptCacheRouting);
      codex.setLocalCodexApiFormat(state.apiFormat);
      if (preset) form.reset(formAdapters.codex.presetFormValues(preset, t));
    },
  });

  return (
    <>
      <CodexFormFields
        providerId={providerId}
        codexApiKey={codex.codexApiKey}
        onApiKeyChange={codex.handleCodexApiKeyChange}
        category={category}
        shouldShowApiKeyLink={apiKeyLink.shouldShowApiKeyLink}
        websiteUrl={apiKeyLink.websiteUrl}
        isPartner={apiKeyLink.isPartner}
        partnerPromotionKey={apiKeyLink.partnerPromotionKey}
        shouldShowSpeedTest={wantsEndpointAndKey(category)}
        codexBaseUrl={codex.codexBaseUrl}
        onBaseUrlChange={codex.handleCodexBaseUrlChange}
        isFullUrl={requestOptions.isFullUrl}
        onFullUrlChange={requestOptions.setIsFullUrl}
        isEndpointModalOpen={isEndpointModalOpen}
        onEndpointModalToggle={setIsEndpointModalOpen}
        onCustomEndpointsChange={
          isEditMode ? undefined : endpoints.onCustomEndpointsChange
        }
        autoSelect={endpoints.autoSelect}
        onAutoSelectChange={endpoints.onAutoSelectChange}
        codexModel={codex.codexModel}
        onModelChange={codex.handleCodexModelChange}
        apiFormat={codex.localCodexApiFormat}
        onApiFormatChange={codex.handleCodexApiFormatChange}
        anthropicAuthField={codex.localCodexAnthropicAuthField}
        onAnthropicAuthFieldChange={codex.setLocalCodexAnthropicAuthField}
        impersonateClaudeCode={codex.localCodexImpersonateClaudeCode}
        onImpersonateClaudeCodeChange={codex.setLocalCodexImpersonateClaudeCode}
        maxOutputTokens={codex.localCodexMaxOutputTokens}
        onMaxOutputTokensChange={codex.setLocalCodexMaxOutputTokens}
        codexChatReasoning={codex.codexChatReasoning}
        onCodexChatReasoningChange={codex.setCodexChatReasoning}
        promptCacheRouting={codex.promptCacheRouting}
        onPromptCacheRoutingChange={codex.setPromptCacheRouting}
        catalogModels={codex.codexCatalogModels}
        onCatalogModelsChange={codex.setCodexCatalogModels}
        speedTestEndpoints={speedTestEndpoints}
        customUserAgent={requestOptions.customUserAgent}
        onCustomUserAgentChange={requestOptions.setCustomUserAgent}
        localProxyHeadersOverride={requestOptions.headersOverride}
        onLocalProxyHeadersOverrideChange={requestOptions.setHeadersOverride}
        localProxyBodyOverride={requestOptions.bodyOverride}
        onLocalProxyBodyOverrideChange={requestOptions.setBodyOverride}
      />
      <CodexConfigEditor
        authValue={codex.codexAuth}
        configValue={codex.codexConfig}
        providerName={form.watch("name")}
        showRemoteCompaction={category !== "official"}
        isProxyTakeover={isProxyTakeover}
        onAuthChange={codex.setCodexAuth}
        onConfigChange={codex.handleCodexConfigChange}
        useCommonConfig={codex.useCodexCommonConfigFlag}
        onCommonConfigToggle={codex.handleCodexCommonConfigToggle}
        commonConfigSnippet={codex.codexCommonConfigSnippet}
        onCommonConfigSnippetChange={codex.handleCodexCommonConfigSnippetChange}
        onCommonConfigErrorClear={codex.clearCodexCommonConfigError}
        commonConfigError={codex.codexCommonConfigError}
        authError={codex.codexAuthError}
        configError={codex.codexConfigError}
        onExtract={codex.handleCodexExtract}
        isExtracting={codex.isCodexExtracting}
      />
      {settingsConfigErrorField}
    </>
  );
}
