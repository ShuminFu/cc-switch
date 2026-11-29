import type { UseFormReturn } from "react-hook-form";
import type { ProviderFormData } from "@/lib/schemas/provider";
import type { Dispatch, SetStateAction } from "react";
import type { ReactNode } from "react";
import type { AppId } from "@/lib/api";
import type { useApiKeyLink } from "../hooks";
import type { useClaudeFormSection } from "./useClaudeFormSection";
import type { TemplateValueConfig } from "@/config/claudeProviderPresets";
import type { TemplateValueMap } from "../hooks/useTemplateValues";
import type { EndpointCandidate } from "@/types";
import type {
  ProviderCategory,
  ProviderMeta,
  ClaudeApiKeyField,
} from "@/types";
import { type ProviderPreset } from "@/config/claudeProviderPresets";
import { hasApiKeyField } from "@/utils/providerConfigUtils";
import { CommonConfigEditor } from "../CommonConfigEditor";
import { ClaudeFormFields } from "../ClaudeFormFields";

export interface ClaudeSectionProps {
  apiKey: string;
  apiKeyLink: ReturnType<typeof useApiKeyLink>;
  appId: AppId;
  category: ProviderCategory | undefined;
  claude: ReturnType<typeof useClaudeFormSection>;
  commonConfigError: string;
  commonConfigSnippet: string;
  customUserAgent: string;
  endpointAutoSelect: boolean;
  form: UseFormReturn<ProviderFormData>;
  handleApiKeyChange: (key: string) => void;
  handleClaudeExtract: () => Promise<void>;
  handleCommonConfigSnippetChange: (value: string) => void;
  handleCommonConfigToggle: (checked: boolean) => void;
  handleTemplateValueChange: (key: string, value: string) => void;
  initialData:
    | {
        name?: string | undefined;
        websiteUrl?: string | undefined;
        notes?: string | undefined;
        settingsConfig?: Record<string, unknown> | undefined;
        category?: ProviderCategory | undefined;
        meta?: ProviderMeta | undefined;
        icon?: string | undefined;
        iconColor?: string | undefined;
      }
    | undefined;
  isClaudeExtracting: boolean;
  isCommonConfigModalOpen: boolean;
  isEditMode: boolean;
  isEndpointModalOpen: boolean;
  localApiKeyField: ClaudeApiKeyField;
  localIsFullUrl: boolean;
  localProxyBodyOverride: string;
  localProxyHeadersOverride: string;
  providerId: string | undefined;
  setCustomUserAgent: Dispatch<SetStateAction<string>>;
  setDraftCustomEndpoints: Dispatch<SetStateAction<string[]>>;
  setEndpointAutoSelect: Dispatch<SetStateAction<boolean>>;
  setIsCommonConfigModalOpen: Dispatch<SetStateAction<boolean>>;
  setIsEndpointModalOpen: Dispatch<SetStateAction<boolean>>;
  setLocalIsFullUrl: Dispatch<SetStateAction<boolean>>;
  setLocalProxyBodyOverride: Dispatch<SetStateAction<string>>;
  setLocalProxyHeadersOverride: Dispatch<SetStateAction<string>>;
  settingsConfigErrorField: ReactNode;
  shouldShowApiKey: (config: string, isEditMode: boolean) => boolean;
  shouldShowSpeedTest: boolean;
  speedTestEndpoints: EndpointCandidate[];
  templatePreset: ProviderPreset | null;
  templateValueEntries: [string, TemplateValueConfig][];
  templateValues: TemplateValueMap;
  useCommonConfig: boolean;
}

/**
 * Per-app fields and config editor of ProviderForm (CCS-213).
 */
export function ClaudeSection({
  apiKey,
  apiKeyLink,
  appId,
  category,
  claude,
  commonConfigError,
  commonConfigSnippet,
  customUserAgent,
  endpointAutoSelect,
  form,
  handleApiKeyChange,
  handleClaudeExtract,
  handleCommonConfigSnippetChange,
  handleCommonConfigToggle,
  handleTemplateValueChange,
  initialData,
  isClaudeExtracting,
  isCommonConfigModalOpen,
  isEditMode,
  isEndpointModalOpen,
  localApiKeyField,
  localIsFullUrl,
  localProxyBodyOverride,
  localProxyHeadersOverride,
  providerId,
  setCustomUserAgent,
  setDraftCustomEndpoints,
  setEndpointAutoSelect,
  setIsCommonConfigModalOpen,
  setIsEndpointModalOpen,
  setLocalIsFullUrl,
  setLocalProxyBodyOverride,
  setLocalProxyHeadersOverride,
  settingsConfigErrorField,
  shouldShowApiKey,
  shouldShowSpeedTest,
  speedTestEndpoints,
  templatePreset,
  templateValueEntries,
  templateValues,
  useCommonConfig,
}: ClaudeSectionProps) {
  return (
    <>
      {appId === "claude" && (
        <ClaudeFormFields
          providerId={providerId}
          shouldShowApiKey={
            (category !== "cloud_provider" ||
              hasApiKeyField(form.getValues("settingsConfig"), "claude")) &&
            shouldShowApiKey(form.getValues("settingsConfig"), isEditMode)
          }
          apiKey={apiKey}
          onApiKeyChange={handleApiKeyChange}
          category={category}
          shouldShowApiKeyLink={apiKeyLink.shouldShowApiKeyLink}
          websiteUrl={apiKeyLink.websiteUrl}
          isPartner={apiKeyLink.isPartner}
          partnerPromotionKey={apiKeyLink.partnerPromotionKey}
          isCopilotPreset={
            templatePreset?.providerType === "github_copilot" ||
            initialData?.meta?.providerType === "github_copilot" ||
            claude.baseUrl.includes("githubcopilot.com")
          }
          isCodexOauthPreset={
            templatePreset?.providerType === "codex_oauth" ||
            initialData?.meta?.providerType === "codex_oauth"
          }
          usesOAuth={
            templatePreset?.requiresOAuth === true ||
            templatePreset?.providerType === "github_copilot" ||
            initialData?.meta?.providerType === "github_copilot" ||
            claude.baseUrl.includes("githubcopilot.com") ||
            templatePreset?.providerType === "codex_oauth" ||
            initialData?.meta?.providerType === "codex_oauth"
          }
          isCopilotAuthenticated={claude.isCopilotAuthenticated}
          selectedGitHubAccountId={claude.selectedGitHubAccountId}
          onGitHubAccountSelect={claude.setSelectedGitHubAccountId}
          isCodexOauthAuthenticated={claude.isCodexOauthAuthenticated}
          selectedCodexAccountId={claude.selectedCodexAccountId}
          onCodexAccountSelect={claude.setSelectedCodexAccountId}
          codexFastMode={claude.codexFastMode}
          onCodexFastModeChange={claude.setCodexFastMode}
          templateValueEntries={templateValueEntries}
          templateValues={templateValues}
          templatePresetName={templatePreset?.name || ""}
          onTemplateValueChange={handleTemplateValueChange}
          shouldShowSpeedTest={shouldShowSpeedTest}
          baseUrl={claude.baseUrl}
          onBaseUrlChange={claude.handleClaudeBaseUrlChange}
          isEndpointModalOpen={isEndpointModalOpen}
          onEndpointModalToggle={setIsEndpointModalOpen}
          onCustomEndpointsChange={
            isEditMode ? undefined : setDraftCustomEndpoints
          }
          autoSelect={endpointAutoSelect}
          onAutoSelectChange={setEndpointAutoSelect}
          showEndpointTools
          shouldShowModelSelector={category !== "official"}
          claudeModel={claude.claudeModel}
          defaultHaikuModel={claude.defaultHaikuModel}
          defaultHaikuModelName={claude.defaultHaikuModelName}
          defaultSonnetModel={claude.defaultSonnetModel}
          defaultSonnetModelName={claude.defaultSonnetModelName}
          defaultOpusModel={claude.defaultOpusModel}
          defaultOpusModelName={claude.defaultOpusModelName}
          defaultFableModel={claude.defaultFableModel}
          defaultFableModelName={claude.defaultFableModelName}
          subagentModel={claude.subagentModel}
          onModelChange={claude.handleModelChange}
          speedTestEndpoints={speedTestEndpoints}
          apiFormat={claude.localApiFormat}
          onApiFormatChange={claude.handleApiFormatChange}
          apiKeyField={localApiKeyField}
          onApiKeyFieldChange={claude.handleApiKeyFieldChange}
          isFullUrl={localIsFullUrl}
          onFullUrlChange={setLocalIsFullUrl}
          customUserAgent={customUserAgent}
          onCustomUserAgentChange={setCustomUserAgent}
          localProxyHeadersOverride={localProxyHeadersOverride}
          onLocalProxyHeadersOverrideChange={setLocalProxyHeadersOverride}
          localProxyBodyOverride={localProxyBodyOverride}
          onLocalProxyBodyOverrideChange={setLocalProxyBodyOverride}
        />
      )}
      {appId === "claude" && (
        <>
          <>
            <CommonConfigEditor
              value={form.getValues("settingsConfig")}
              onChange={(value) => form.setValue("settingsConfig", value)}
              useCommonConfig={useCommonConfig}
              onCommonConfigToggle={handleCommonConfigToggle}
              commonConfigSnippet={commonConfigSnippet}
              onCommonConfigSnippetChange={handleCommonConfigSnippetChange}
              commonConfigError={commonConfigError}
              onEditClick={() => setIsCommonConfigModalOpen(true)}
              isModalOpen={isCommonConfigModalOpen}
              onModalClose={() => setIsCommonConfigModalOpen(false)}
              onExtract={handleClaudeExtract}
              isExtracting={isClaudeExtracting}
            />
            {settingsConfigErrorField}
          </>
        </>
      )}
    </>
  );
}
