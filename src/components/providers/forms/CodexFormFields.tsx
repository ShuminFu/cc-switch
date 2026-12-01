import { memo } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { FormLabel } from "@/components/ui/form";
import { Input } from "@/components/ui/input";
import { Download, Loader2 } from "lucide-react";
import EndpointSpeedTest from "./EndpointSpeedTest";
import { ApiKeySection, EndpointField, ModelDropdown } from "./shared";
import {
  CodexFormFieldsProps,
  useCodexFormFieldsState,
} from "./useCodexFormFieldsState";
import { CodexAdvancedOptions } from "./CodexAdvancedOptions";

function CodexFormFieldsImpl(props: CodexFormFieldsProps) {
  const {
    appId = "codex",
    providerId,
    codexApiKey,
    onApiKeyChange,
    category,
    shouldShowApiKeyLink,
    websiteUrl,
    isPartner,
    partnerPromotionKey,
    shouldShowSpeedTest,
    codexBaseUrl,
    onBaseUrlChange,
    isFullUrl,
    onFullUrlChange,
    isEndpointModalOpen,
    onEndpointModalToggle,
    onCustomEndpointsChange,
    autoSelect,
    onAutoSelectChange,
    codexModel = "",
    onModelChange,
    apiFormat,
    onApiFormatChange,
    anthropicAuthField,
    onAnthropicAuthFieldChange,
    impersonateClaudeCode,
    onImpersonateClaudeCodeChange,
    maxOutputTokens,
    onMaxOutputTokensChange,
    promptCacheRouting,
    onPromptCacheRoutingChange,
    speedTestEndpoints,
    customUserAgent,
    onCustomUserAgentChange,
    localProxyHeadersOverride,
    onLocalProxyHeadersOverrideChange,
    localProxyBodyOverride,
    onLocalProxyBodyOverrideChange,
  } = props;
  const { t } = useTranslation();
  const {
    fetchedModels,
    isFetchingModels,
    isChatFormat,
    isAnthropicFormat,
    canEditCatalog,
    canEditReasoning,
    supportsThinking,
    supportsEffort,
    advancedExpanded,
    setAdvancedExpanded,
    catalogRows,
    handleReasoningThinkingChange,
    handleReasoningEffortChange,
    handleFetchModels,
    handleAddCatalogRow,
    handleUpdateCatalogRow,
    handleRemoveCatalogRow,
    defaultModelSuggestions,
    isDefaultModelOutsideCatalog,
    handleAddDefaultModelToCatalog,
  } = useCodexFormFieldsState(props);

  return (
    <>
      {/* Codex API Key 输入框 */}
      <ApiKeySection
        id="codexApiKey"
        label="API Key"
        value={codexApiKey}
        onChange={onApiKeyChange}
        category={category}
        shouldShowLink={shouldShowApiKeyLink}
        websiteUrl={websiteUrl}
        isPartner={isPartner}
        partnerPromotionKey={partnerPromotionKey}
        placeholder={{
          official: t("providerForm.codexOfficialNoApiKey"),
          thirdParty: t("providerForm.codexApiKeyAutoFill"),
        }}
      />

      {/* Codex Base URL 输入框 */}
      {shouldShowSpeedTest && (
        <EndpointField
          id="codexBaseUrl"
          label={t("codexConfig.apiUrlLabel")}
          value={codexBaseUrl}
          onChange={onBaseUrlChange}
          placeholder={t("providerForm.codexApiEndpointPlaceholder")}
          hint={t("providerForm.codexApiHint")}
          showFullUrlToggle
          isFullUrl={isFullUrl}
          onFullUrlChange={onFullUrlChange}
          onManageClick={() => onEndpointModalToggle(true)}
        />
      )}

      {/* 默认模型 —— config.toml 顶层 model，Codex 启动时默认请求的模型。
          实时写回 TOML；留空则删行（有映射时保存回退为映射第一行）。 */}
      {category !== "official" && onModelChange && (
        <div className="space-y-1.5">
          <FormLabel htmlFor="codexDefaultModel">
            {t("codexConfig.defaultModelLabel")}
          </FormLabel>
          <div className="flex gap-1">
            <Input
              id="codexDefaultModel"
              value={codexModel}
              onChange={(event) => onModelChange(event.target.value)}
              placeholder={t("codexConfig.defaultModelPlaceholder")}
              className="flex-1"
            />
            <Button
              type="button"
              variant="outline"
              size="icon"
              onClick={handleFetchModels}
              disabled={isFetchingModels}
              className="shrink-0"
              title={t("providerForm.fetchModels")}
            >
              {isFetchingModels ? (
                <Loader2 className="h-4 w-4 animate-spin" />
              ) : (
                <Download className="h-4 w-4" />
              )}
            </Button>
            {defaultModelSuggestions.length > 0 && (
              <ModelDropdown
                models={defaultModelSuggestions}
                onSelect={(id) => onModelChange(id)}
              />
            )}
          </div>
          <p className="text-xs leading-relaxed text-muted-foreground">
            {t("codexConfig.defaultModelHint")}
          </p>
          {isDefaultModelOutsideCatalog && (
            <p className="flex flex-wrap items-center gap-x-2 text-xs leading-relaxed text-muted-foreground">
              {t("codexConfig.defaultModelNotInCatalog")}
              <Button
                type="button"
                variant="link"
                size="sm"
                className="h-auto p-0 text-xs"
                onClick={handleAddDefaultModelToCatalog}
              >
                {t("codexConfig.addToModelMapping")}
              </Button>
            </p>
          )}
        </div>
      )}

      {/* 高级选项 —— 上游格式/模型映射/思考能力/自定义 UA；预设供应商通常无需展开 */}
      <CodexAdvancedOptions
        fetchedModels={fetchedModels}
        isFetchingModels={isFetchingModels}
        isChatFormat={isChatFormat}
        isAnthropicFormat={isAnthropicFormat}
        canEditCatalog={canEditCatalog}
        canEditReasoning={canEditReasoning}
        supportsThinking={supportsThinking}
        supportsEffort={supportsEffort}
        advancedExpanded={advancedExpanded}
        setAdvancedExpanded={setAdvancedExpanded}
        catalogRows={catalogRows}
        handleReasoningThinkingChange={handleReasoningThinkingChange}
        handleReasoningEffortChange={handleReasoningEffortChange}
        handleFetchModels={handleFetchModels}
        handleAddCatalogRow={handleAddCatalogRow}
        handleUpdateCatalogRow={handleUpdateCatalogRow}
        handleRemoveCatalogRow={handleRemoveCatalogRow}
        category={category}
        shouldShowSpeedTest={shouldShowSpeedTest}
        apiFormat={apiFormat}
        onApiFormatChange={onApiFormatChange}
        anthropicAuthField={anthropicAuthField}
        onAnthropicAuthFieldChange={onAnthropicAuthFieldChange}
        impersonateClaudeCode={impersonateClaudeCode}
        onImpersonateClaudeCodeChange={onImpersonateClaudeCodeChange}
        maxOutputTokens={maxOutputTokens}
        onMaxOutputTokensChange={onMaxOutputTokensChange}
        promptCacheRouting={promptCacheRouting}
        onPromptCacheRoutingChange={onPromptCacheRoutingChange}
        customUserAgent={customUserAgent}
        onCustomUserAgentChange={onCustomUserAgentChange}
        localProxyHeadersOverride={localProxyHeadersOverride}
        onLocalProxyHeadersOverrideChange={onLocalProxyHeadersOverrideChange}
        localProxyBodyOverride={localProxyBodyOverride}
        onLocalProxyBodyOverrideChange={onLocalProxyBodyOverrideChange}
      />

      {/* 端点测速弹窗 - Codex */}
      {shouldShowSpeedTest && isEndpointModalOpen && (
        <EndpointSpeedTest
          appId={appId}
          providerId={providerId}
          value={codexBaseUrl}
          onChange={onBaseUrlChange}
          initialEndpoints={speedTestEndpoints}
          visible={isEndpointModalOpen}
          onClose={() => onEndpointModalToggle(false)}
          autoSelect={autoSelect}
          onAutoSelectChange={onAutoSelectChange}
          onCustomEndpointsChange={onCustomEndpointsChange}
        />
      )}
    </>
  );
}

// Memoized: the Grok Build form passes stable callbacks, so typing in its
// own fields (profile, context window, name) skips this subtree.
export const CodexFormFields = memo(CodexFormFieldsImpl);
