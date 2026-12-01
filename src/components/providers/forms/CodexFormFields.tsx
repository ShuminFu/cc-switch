/**
 * Codex provider fields (CCS-1211): key, endpoint, default model and the
 * advanced options, composed from the sections in `./codex`.
 */
import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, ChevronRight } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible";
import type { FetchedModel } from "@/lib/api/model-fetch";
import EndpointSpeedTest from "./EndpointSpeedTest";
import { ApiKeySection, EndpointField } from "./shared";
import { CustomUserAgentField } from "./CustomUserAgentField";
import { LocalProxyRequestOverridesField } from "./LocalProxyRequestOverridesField";
import { CodexUpstreamFormatSection } from "./codex/CodexUpstreamFormatSection";
import { CodexReasoningSection } from "./codex/CodexReasoningSection";
import { CodexModelCatalogSection } from "./codex/CodexModelCatalogSection";
import { CodexDefaultModelField } from "./codex/CodexDefaultModelField";
import { useCodexCatalogRows } from "./codex/useCodexCatalogRows";
import { useCodexModelFetch } from "./codex/useCodexModelFetch";
import { cn } from "@/lib/utils";
import type {
  ClaudeApiKeyField,
  CodexApiFormat,
  CodexCatalogModel,
  CodexChatReasoning,
  PromptCacheRoutingMode,
  ProviderCategory,
} from "@/types";
import type { AppId } from "@/lib/api";

interface EndpointCandidate {
  url: string;
}

export interface CodexFormFieldsProps {
  appId?: AppId;
  providerId?: string;
  // API Key
  codexApiKey: string;
  onApiKeyChange: (key: string) => void;
  category?: ProviderCategory;
  shouldShowApiKeyLink: boolean;
  websiteUrl: string;
  isPartner?: boolean;
  partnerPromotionKey?: string;

  // Base URL
  shouldShowSpeedTest: boolean;
  codexBaseUrl: string;
  onBaseUrlChange: (url: string) => void;
  isFullUrl: boolean;
  onFullUrlChange: (value: boolean) => void;
  isEndpointModalOpen: boolean;
  onEndpointModalToggle: (open: boolean) => void;
  onCustomEndpointsChange?: (endpoints: string[]) => void;
  autoSelect: boolean;
  onAutoSelectChange: (checked: boolean) => void;

  // Default model (config.toml top-level `model`)
  codexModel?: string;
  onModelChange?: (model: string) => void;

  // API Format
  // Note: wire_api is always "responses" for Codex; apiFormat controls proxy-layer conversion
  apiFormat: CodexApiFormat;
  onApiFormatChange: (format: CodexApiFormat) => void;
  // Auth field for the Anthropic Messages upstream (only used when apiFormat === "anthropic")
  anthropicAuthField: ClaudeApiKeyField;
  onAnthropicAuthFieldChange: (value: ClaudeApiKeyField) => void;
  // Anthropic path: whether to emulate the Claude Code client
  impersonateClaudeCode: boolean;
  onImpersonateClaudeCodeChange: (value: boolean) => void;
  // Anthropic path: output ceiling override (empty string = use default). Digits only.
  maxOutputTokens: string;
  onMaxOutputTokensChange: (value: string) => void;
  codexChatReasoning?: CodexChatReasoning;
  onCodexChatReasoningChange?: (value: CodexChatReasoning) => void;
  promptCacheRouting: PromptCacheRoutingMode;
  onPromptCacheRoutingChange: (value: PromptCacheRoutingMode) => void;

  // Model Catalog
  catalogModels?: CodexCatalogModel[];
  onCatalogModelsChange?: (models: CodexCatalogModel[]) => void;

  // Speed Test Endpoints
  speedTestEndpoints: EndpointCandidate[];

  // Local proxy User-Agent override
  customUserAgent: string;
  onCustomUserAgentChange: (value: string) => void;
  localProxyHeadersOverride: string;
  onLocalProxyHeadersOverrideChange: (value: string) => void;
  localProxyBodyOverride: string;
  onLocalProxyBodyOverrideChange: (value: string) => void;
}

export function CodexFormFields({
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
  codexChatReasoning = {},
  onCodexChatReasoningChange,
  promptCacheRouting,
  onPromptCacheRoutingChange,
  catalogModels = [],
  onCatalogModelsChange,
  speedTestEndpoints,
  customUserAgent,
  onCustomUserAgentChange,
  localProxyHeadersOverride,
  onLocalProxyHeadersOverrideChange,
  localProxyBodyOverride,
  onLocalProxyBodyOverrideChange,
}: CodexFormFieldsProps) {
  const { t } = useTranslation();
  const { fetchedModels, isFetchingModels, fetchModels } = useCodexModelFetch({
    baseUrl: codexBaseUrl,
    apiKey: codexApiKey,
    isFullUrl,
    customUserAgent,
    providerId,
  });
  const catalog = useCodexCatalogRows(catalogModels, onCatalogModelsChange);

  // Reasoning options apply to the Chat conversion only; the model mapping
  // is always shown (it only generates a catalog when filled).
  const isChatFormat = apiFormat === "openai_chat";
  const canEditCatalog = Boolean(onCatalogModelsChange);
  const showReasoning = isChatFormat && Boolean(onCodexChatReasoningChange);

  // The advanced section opens when it holds any value (only ever from
  // closed to open): user agent, request overrides, mapping, a native
  // Responses or Anthropic upstream, reasoning, cache routing, ceiling.
  const hasAnyAdvancedValue =
    !!customUserAgent ||
    Boolean(
      localProxyHeadersOverride.trim() || localProxyBodyOverride.trim(),
    ) ||
    catalogModels.length > 0 ||
    apiFormat === "openai_responses" ||
    apiFormat === "anthropic" ||
    codexChatReasoning.supportsThinking === true ||
    codexChatReasoning.supportsEffort === true ||
    promptCacheRouting !== "auto" ||
    !!maxOutputTokens;
  const [advancedExpanded, setAdvancedExpanded] = useState(hasAnyAdvancedValue);
  useEffect(() => {
    if (hasAnyAdvancedValue) setAdvancedExpanded(true);
  }, [hasAnyAdvancedValue]);

  // Default-model suggestions: the mapping's request models, then /models.
  const defaultModelSuggestions = useMemo<FetchedModel[]>(() => {
    const seen = new Set<string>();
    const suggestions: FetchedModel[] = [];
    for (const row of catalog.rows) {
      const id = row.model.trim();
      if (!id || seen.has(id)) continue;
      seen.add(id);
      suggestions.push({ id, ownedBy: t("codexConfig.modelMappingTitle") });
    }
    for (const model of fetchedModels) {
      if (seen.has(model.id)) continue;
      seen.add(model.id);
      suggestions.push(model);
    }
    return suggestions;
  }, [catalog.rows, fetchedModels, t]);

  // Only with a mapping: without one any model name is requested directly.
  const trimmedDefaultModel = codexModel.trim();
  const isDefaultModelOutsideCatalog =
    catalog.rows.length > 0 &&
    !!trimmedDefaultModel &&
    !catalog.rows.some((row) => row.model.trim() === trimmedDefaultModel);

  const sectionBorder = "border-t border-border-default pt-3";

  return (
    <>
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

      {category !== "official" && onModelChange && (
        <CodexDefaultModelField
          value={codexModel}
          onChange={onModelChange}
          suggestions={defaultModelSuggestions}
          isFetchingModels={isFetchingModels}
          onFetchModels={fetchModels}
          outsideCatalog={isDefaultModelOutsideCatalog}
          onAddToCatalog={() =>
            trimmedDefaultModel &&
            catalog.addRow({
              model: trimmedDefaultModel,
              displayName: trimmedDefaultModel,
            })
          }
        />
      )}

      {category !== "official" && (
        <Collapsible
          open={advancedExpanded}
          onOpenChange={setAdvancedExpanded}
          className="rounded-lg border border-border-default p-4"
        >
          <CollapsibleTrigger asChild>
            <Button
              type="button"
              variant={null}
              size="sm"
              className="h-8 w-full justify-start gap-1.5 px-0 text-sm font-medium text-foreground hover:opacity-70"
            >
              {advancedExpanded ? (
                <ChevronDown className="h-4 w-4" />
              ) : (
                <ChevronRight className="h-4 w-4" />
              )}
              {t("providerForm.advancedOptionsToggle")}
            </Button>
          </CollapsibleTrigger>
          {!advancedExpanded && (
            <p className="mt-1 ml-1 text-xs text-muted-foreground">
              {t("codexConfig.advancedSectionHint")}
            </p>
          )}
          <CollapsibleContent className="space-y-3 pt-3">
            {/* Gated like the endpoint: cloud providers cannot switch. */}
            {shouldShowSpeedTest && (
              <CodexUpstreamFormatSection
                apiFormat={apiFormat}
                onApiFormatChange={onApiFormatChange}
                anthropicAuthField={anthropicAuthField}
                onAnthropicAuthFieldChange={onAnthropicAuthFieldChange}
                impersonateClaudeCode={impersonateClaudeCode}
                onImpersonateClaudeCodeChange={onImpersonateClaudeCodeChange}
                maxOutputTokens={maxOutputTokens}
                onMaxOutputTokensChange={onMaxOutputTokensChange}
              />
            )}

            {showReasoning && onCodexChatReasoningChange && (
              <div
                className={cn(
                  "space-y-3",
                  shouldShowSpeedTest && sectionBorder,
                )}
              >
                <CodexReasoningSection
                  reasoning={codexChatReasoning}
                  onReasoningChange={onCodexChatReasoningChange}
                  promptCacheRouting={promptCacheRouting}
                  onPromptCacheRoutingChange={onPromptCacheRoutingChange}
                />
              </div>
            )}

            {canEditCatalog && (
              <div
                className={cn(
                  "space-y-4",
                  (shouldShowSpeedTest || showReasoning) && sectionBorder,
                )}
              >
                <CodexModelCatalogSection
                  rows={catalog.rows}
                  fetchedModels={fetchedModels}
                  isFetchingModels={isFetchingModels}
                  onFetchModels={fetchModels}
                  onAddRow={() => catalog.addRow()}
                  onUpdateRow={catalog.updateRow}
                  onRemoveRow={catalog.removeRow}
                />
              </div>
            )}

            <div
              className={cn(
                "space-y-3",
                (shouldShowSpeedTest || showReasoning || canEditCatalog) &&
                  sectionBorder,
              )}
            >
              <CustomUserAgentField
                id="codex-custom-user-agent"
                value={customUserAgent}
                onChange={onCustomUserAgentChange}
              />
              <div className={sectionBorder}>
                <LocalProxyRequestOverridesField
                  headersJson={localProxyHeadersOverride}
                  bodyJson={localProxyBodyOverride}
                  onHeadersJsonChange={onLocalProxyHeadersOverrideChange}
                  onBodyJsonChange={onLocalProxyBodyOverrideChange}
                />
              </div>
            </div>
          </CollapsibleContent>
        </Collapsible>
      )}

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
