import { useTranslation } from "react-i18next";
import { FormLabel } from "@/components/ui/form";
import { Input } from "@/components/ui/input";
import EndpointSpeedTest from "./EndpointSpeedTest";
import { ApiKeySection, EndpointField } from "./shared";
import { CopilotAuthSection } from "./CopilotAuthSection";
import { CodexOAuthSection } from "./CodexOAuthSection";
import {
  ClaudeFormFieldsProps,
  useClaudeFormFieldsState,
} from "./useClaudeFormFieldsState";
import { ClaudeModelSelector } from "./ClaudeModelSelector";

export function ClaudeFormFields(props: ClaudeFormFieldsProps) {
  const {
    providerId,
    shouldShowApiKey,
    apiKey,
    onApiKeyChange,
    category,
    shouldShowApiKeyLink,
    websiteUrl,
    isPartner,
    partnerPromotionKey,
    isCopilotPreset,
    usesOAuth,
    isCodexOauthPreset,
    templateValueEntries,
    templateValues,
    templatePresetName,
    onTemplateValueChange,
    shouldShowSpeedTest,
    baseUrl,
    onBaseUrlChange,
    isEndpointModalOpen,
    onEndpointModalToggle,
    onCustomEndpointsChange,
    showEndpointTools = true,
    shouldShowModelSelector,
    claudeModel,
    defaultHaikuModel,
    defaultSonnetModel,
    defaultOpusModel,
    defaultFableModel,
    subagentModel,
    onModelChange,
    speedTestEndpoints,
    onApiKeyFieldChange,
  } = props;
  const { t } = useTranslation();
  const {
    apiFormat,
    onApiFormatChange,
    apiKeyField,
    selectedGitHubAccountId,
    onGitHubAccountSelect,
    selectedCodexAccountId,
    onCodexAccountSelect,
    codexFastMode,
    onCodexFastModeChange,
    autoSelect,
    onAutoSelectChange,
    isFullUrl,
    onFullUrlChange,
    customUserAgent,
    onCustomUserAgentChange,
    localProxyHeadersOverride,
    onLocalProxyHeadersOverrideChange,
    localProxyBodyOverride,
    onLocalProxyBodyOverrideChange,
    advancedExpanded,
    setAdvancedExpanded,
    copilotModels,
    modelsLoading,
    codexOauthModels,
    codexOauthModelsLoading,
    fallbackUsesOneM,
    fetchedModels,
    isFetchingModels,
    modelFetchLoading,
    handleModelFetchClick,
    modelRoleRows,
    handleRoleModelChange,
    handleRoleOneMChange,
  } = useClaudeFormFieldsState(props);

  return (
    <>
      {/* GitHub Copilot OAuth 认证 */}
      {isCopilotPreset && (
        <CopilotAuthSection
          selectedAccountId={selectedGitHubAccountId}
          onAccountSelect={onGitHubAccountSelect}
        />
      )}

      {/* Codex OAuth 认证 (ChatGPT Plus/Pro) */}
      {isCodexOauthPreset && (
        <CodexOAuthSection
          selectedAccountId={selectedCodexAccountId}
          onAccountSelect={onCodexAccountSelect}
          fastModeEnabled={codexFastMode}
          onFastModeChange={onCodexFastModeChange}
        />
      )}

      {/* API Key 输入框（非 OAuth 预设时显示） */}
      {shouldShowApiKey && !usesOAuth && (
        <ApiKeySection
          value={apiKey}
          onChange={onApiKeyChange}
          category={category}
          shouldShowLink={shouldShowApiKeyLink}
          websiteUrl={websiteUrl}
          isPartner={isPartner}
          partnerPromotionKey={partnerPromotionKey}
        />
      )}

      {/* 模板变量输入 */}
      {templateValueEntries.length > 0 && (
        <div className="space-y-3">
          <FormLabel>
            {t("providerForm.parameterConfig", {
              name: templatePresetName,
            })}
          </FormLabel>
          <div className="space-y-4">
            {templateValueEntries.map(([key, config]) => (
              <div key={key} className="space-y-2">
                <FormLabel htmlFor={`template-${key}`}>
                  {config.label}
                </FormLabel>
                <Input
                  id={`template-${key}`}
                  type="text"
                  required
                  value={
                    templateValues[key]?.editorValue ??
                    config.editorValue ??
                    config.defaultValue ??
                    ""
                  }
                  onChange={(e) => onTemplateValueChange(key, e.target.value)}
                  placeholder={config.placeholder || config.label}
                  autoComplete="off"
                />
              </div>
            ))}
          </div>
        </div>
      )}

      {/* Base URL 输入框 */}
      {shouldShowSpeedTest && (
        <EndpointField
          id="baseUrl"
          label={t("providerForm.apiEndpoint")}
          value={baseUrl}
          onChange={onBaseUrlChange}
          placeholder={t("providerForm.apiEndpointPlaceholder")}
          hint={
            apiFormat === "openai_responses"
              ? t("providerForm.apiHintResponses")
              : apiFormat === "openai_chat"
                ? t("providerForm.apiHintOAI")
                : apiFormat === "gemini_native"
                  ? t("providerForm.apiHintGeminiNative")
                  : t("providerForm.apiHint")
          }
          fullUrlHint={
            apiFormat === "gemini_native"
              ? t("providerForm.fullUrlHintGeminiNative")
              : undefined
          }
          showManageButton={showEndpointTools}
          onManageClick={
            showEndpointTools ? () => onEndpointModalToggle(true) : undefined
          }
          showFullUrlToggle={showEndpointTools}
          isFullUrl={isFullUrl}
          onFullUrlChange={onFullUrlChange}
        />
      )}

      {/* 端点测速弹窗 */}
      {shouldShowSpeedTest && showEndpointTools && isEndpointModalOpen && (
        <EndpointSpeedTest
          appId="claude"
          providerId={providerId}
          value={baseUrl}
          onChange={onBaseUrlChange}
          initialEndpoints={speedTestEndpoints}
          visible={isEndpointModalOpen}
          onClose={() => onEndpointModalToggle(false)}
          autoSelect={autoSelect}
          onAutoSelectChange={onAutoSelectChange}
          onCustomEndpointsChange={onCustomEndpointsChange}
        />
      )}

      <ClaudeModelSelector
        apiFormat={apiFormat}
        onApiFormatChange={onApiFormatChange}
        apiKeyField={apiKeyField}
        customUserAgent={customUserAgent}
        onCustomUserAgentChange={onCustomUserAgentChange}
        localProxyHeadersOverride={localProxyHeadersOverride}
        onLocalProxyHeadersOverrideChange={onLocalProxyHeadersOverrideChange}
        localProxyBodyOverride={localProxyBodyOverride}
        onLocalProxyBodyOverrideChange={onLocalProxyBodyOverrideChange}
        advancedExpanded={advancedExpanded}
        setAdvancedExpanded={setAdvancedExpanded}
        copilotModels={copilotModels}
        modelsLoading={modelsLoading}
        codexOauthModels={codexOauthModels}
        codexOauthModelsLoading={codexOauthModelsLoading}
        fallbackUsesOneM={fallbackUsesOneM}
        fetchedModels={fetchedModels}
        isFetchingModels={isFetchingModels}
        modelFetchLoading={modelFetchLoading}
        handleModelFetchClick={handleModelFetchClick}
        modelRoleRows={modelRoleRows}
        handleRoleModelChange={handleRoleModelChange}
        handleRoleOneMChange={handleRoleOneMChange}
        category={category}
        isCopilotPreset={isCopilotPreset}
        isCodexOauthPreset={isCodexOauthPreset}
        shouldShowModelSelector={shouldShowModelSelector}
        claudeModel={claudeModel}
        defaultHaikuModel={defaultHaikuModel}
        defaultSonnetModel={defaultSonnetModel}
        defaultOpusModel={defaultOpusModel}
        defaultFableModel={defaultFableModel}
        subagentModel={subagentModel}
        onModelChange={onModelChange}
        onApiKeyFieldChange={onApiKeyFieldChange}
      />
    </>
  );
}
