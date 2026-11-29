import type { UseFormReturn } from "react-hook-form";
import type { ProviderFormData } from "@/lib/schemas/provider";
import type { Dispatch, SetStateAction } from "react";
import type { ReactNode } from "react";
import type { AppId } from "@/lib/api";
import type { useApiKeyLink } from "../hooks";
import type { useCodexFormSection } from "./useCodexFormSection";
import type { EndpointCandidate } from "@/types";
import type {
  ProviderCategory,
  CodexChatReasoning,
  PromptCacheRoutingMode,
} from "@/types";
import CodexConfigEditor from "../CodexConfigEditor";
import { CodexFormFields } from "../CodexFormFields";

export interface CodexSectionProps {
  apiKeyLink: ReturnType<typeof useApiKeyLink>;
  appId: AppId;
  category: ProviderCategory | undefined;
  codex: ReturnType<typeof useCodexFormSection>;
  codexChatReasoning: CodexChatReasoning;
  customUserAgent: string;
  endpointAutoSelect: boolean;
  form: UseFormReturn<ProviderFormData>;
  isCodexEndpointModalOpen: boolean;
  isEditMode: boolean;
  isProxyTakeover: boolean;
  localIsFullUrl: boolean;
  localProxyBodyOverride: string;
  localProxyHeadersOverride: string;
  promptCacheRouting: PromptCacheRoutingMode;
  providerId: string | undefined;
  setCodexChatReasoning: Dispatch<SetStateAction<CodexChatReasoning>>;
  setCustomUserAgent: Dispatch<SetStateAction<string>>;
  setDraftCustomEndpoints: Dispatch<SetStateAction<string[]>>;
  setEndpointAutoSelect: Dispatch<SetStateAction<boolean>>;
  setIsCodexEndpointModalOpen: Dispatch<SetStateAction<boolean>>;
  setLocalIsFullUrl: Dispatch<SetStateAction<boolean>>;
  setLocalProxyBodyOverride: Dispatch<SetStateAction<string>>;
  setLocalProxyHeadersOverride: Dispatch<SetStateAction<string>>;
  setPromptCacheRouting: Dispatch<SetStateAction<PromptCacheRoutingMode>>;
  settingsConfigErrorField: ReactNode;
  shouldShowSpeedTest: boolean;
  speedTestEndpoints: EndpointCandidate[];
}

/**
 * Per-app fields and config editor of ProviderForm (CCS-213).
 */
export function CodexSection({
  apiKeyLink,
  appId,
  category,
  codex,
  codexChatReasoning,
  customUserAgent,
  endpointAutoSelect,
  form,
  isCodexEndpointModalOpen,
  isEditMode,
  isProxyTakeover,
  localIsFullUrl,
  localProxyBodyOverride,
  localProxyHeadersOverride,
  promptCacheRouting,
  providerId,
  setCodexChatReasoning,
  setCustomUserAgent,
  setDraftCustomEndpoints,
  setEndpointAutoSelect,
  setIsCodexEndpointModalOpen,
  setLocalIsFullUrl,
  setLocalProxyBodyOverride,
  setLocalProxyHeadersOverride,
  setPromptCacheRouting,
  settingsConfigErrorField,
  shouldShowSpeedTest,
  speedTestEndpoints,
}: CodexSectionProps) {
  return (
    <>
      {appId === "codex" && (
        <CodexFormFields
          providerId={providerId}
          codexApiKey={codex.codexApiKey}
          onApiKeyChange={codex.handleCodexApiKeyChange}
          category={category}
          shouldShowApiKeyLink={apiKeyLink.shouldShowApiKeyLink}
          websiteUrl={apiKeyLink.websiteUrl}
          isPartner={apiKeyLink.isPartner}
          partnerPromotionKey={apiKeyLink.partnerPromotionKey}
          shouldShowSpeedTest={shouldShowSpeedTest}
          codexBaseUrl={codex.codexBaseUrl}
          onBaseUrlChange={codex.handleCodexBaseUrlChange}
          isFullUrl={localIsFullUrl}
          onFullUrlChange={setLocalIsFullUrl}
          isEndpointModalOpen={isCodexEndpointModalOpen}
          onEndpointModalToggle={setIsCodexEndpointModalOpen}
          onCustomEndpointsChange={
            isEditMode ? undefined : setDraftCustomEndpoints
          }
          autoSelect={endpointAutoSelect}
          onAutoSelectChange={setEndpointAutoSelect}
          codexModel={codex.codexModel}
          onModelChange={codex.handleCodexModelChange}
          apiFormat={codex.localCodexApiFormat}
          onApiFormatChange={codex.handleCodexApiFormatChange}
          anthropicAuthField={codex.localCodexAnthropicAuthField}
          onAnthropicAuthFieldChange={codex.setLocalCodexAnthropicAuthField}
          impersonateClaudeCode={codex.localCodexImpersonateClaudeCode}
          onImpersonateClaudeCodeChange={
            codex.setLocalCodexImpersonateClaudeCode
          }
          maxOutputTokens={codex.localCodexMaxOutputTokens}
          onMaxOutputTokensChange={codex.setLocalCodexMaxOutputTokens}
          codexChatReasoning={codexChatReasoning}
          onCodexChatReasoningChange={setCodexChatReasoning}
          promptCacheRouting={promptCacheRouting}
          onPromptCacheRoutingChange={setPromptCacheRouting}
          catalogModels={codex.codexCatalogModels}
          onCatalogModelsChange={codex.setCodexCatalogModels}
          speedTestEndpoints={speedTestEndpoints}
          customUserAgent={customUserAgent}
          onCustomUserAgentChange={setCustomUserAgent}
          localProxyHeadersOverride={localProxyHeadersOverride}
          onLocalProxyHeadersOverrideChange={setLocalProxyHeadersOverride}
          localProxyBodyOverride={localProxyBodyOverride}
          onLocalProxyBodyOverrideChange={setLocalProxyBodyOverride}
        />
      )}
      {appId === "codex" && (
        <>
          <>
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
              onCommonConfigSnippetChange={
                codex.handleCodexCommonConfigSnippetChange
              }
              onCommonConfigErrorClear={codex.clearCodexCommonConfigError}
              commonConfigError={codex.codexCommonConfigError}
              authError={codex.codexAuthError}
              configError={codex.codexConfigError}
              onExtract={codex.handleCodexExtract}
              isExtracting={codex.isCodexExtracting}
            />
            {settingsConfigErrorField}
          </>
        </>
      )}
    </>
  );
}
