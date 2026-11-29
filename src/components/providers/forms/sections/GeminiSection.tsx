import type { UseFormReturn } from "react-hook-form";
import type { ProviderFormData } from "@/lib/schemas/provider";
import type { Dispatch, SetStateAction } from "react";
import type { ReactNode } from "react";
import type { AppId } from "@/lib/api";
import type { useApiKeyLink } from "../hooks";
import type { useGeminiFormSection } from "./useGeminiFormSection";
import type { EndpointCandidate } from "@/types";
import type { ProviderCategory } from "@/types";
import GeminiConfigEditor from "../GeminiConfigEditor";
import { GeminiFormFields } from "../GeminiFormFields";

export interface GeminiSectionProps {
  apiKeyLink: ReturnType<typeof useApiKeyLink>;
  appId: AppId;
  category: ProviderCategory | undefined;
  endpointAutoSelect: boolean;
  form: UseFormReturn<ProviderFormData>;
  gemini: ReturnType<typeof useGeminiFormSection>;
  isEditMode: boolean;
  isEndpointModalOpen: boolean;
  providerId: string | undefined;
  setDraftCustomEndpoints: Dispatch<SetStateAction<string[]>>;
  setEndpointAutoSelect: Dispatch<SetStateAction<boolean>>;
  setIsEndpointModalOpen: Dispatch<SetStateAction<boolean>>;
  settingsConfigErrorField: ReactNode;
  shouldShowApiKey: (config: string, isEditMode: boolean) => boolean;
  shouldShowSpeedTest: boolean;
  speedTestEndpoints: EndpointCandidate[];
}

/**
 * Per-app fields and config editor of ProviderForm (CCS-213).
 */
export function GeminiSection({
  apiKeyLink,
  appId,
  category,
  endpointAutoSelect,
  form,
  gemini,
  isEditMode,
  isEndpointModalOpen,
  providerId,
  setDraftCustomEndpoints,
  setEndpointAutoSelect,
  setIsEndpointModalOpen,
  settingsConfigErrorField,
  shouldShowApiKey,
  shouldShowSpeedTest,
  speedTestEndpoints,
}: GeminiSectionProps) {
  return (
    <>
      {appId === "gemini" && (
        <GeminiFormFields
          providerId={providerId}
          shouldShowApiKey={shouldShowApiKey(
            form.getValues("settingsConfig"),
            isEditMode,
          )}
          apiKey={gemini.geminiApiKey}
          onApiKeyChange={gemini.handleGeminiApiKeyChange}
          category={category}
          shouldShowApiKeyLink={apiKeyLink.shouldShowApiKeyLink}
          websiteUrl={apiKeyLink.websiteUrl}
          isPartner={apiKeyLink.isPartner}
          partnerPromotionKey={apiKeyLink.partnerPromotionKey}
          shouldShowSpeedTest={shouldShowSpeedTest}
          baseUrl={gemini.geminiBaseUrl}
          onBaseUrlChange={gemini.handleGeminiBaseUrlChange}
          isEndpointModalOpen={isEndpointModalOpen}
          onEndpointModalToggle={setIsEndpointModalOpen}
          onCustomEndpointsChange={setDraftCustomEndpoints}
          autoSelect={endpointAutoSelect}
          onAutoSelectChange={setEndpointAutoSelect}
          shouldShowModelField={true}
          model={gemini.geminiModel}
          onModelChange={gemini.handleGeminiModelChange}
          speedTestEndpoints={speedTestEndpoints}
        />
      )}
      {appId === "gemini" && (
        <>
          <>
            <GeminiConfigEditor
              envValue={gemini.geminiEnv}
              configValue={gemini.geminiConfig}
              onEnvChange={gemini.handleGeminiEnvChange}
              onConfigChange={gemini.handleGeminiConfigChange}
              useCommonConfig={gemini.useGeminiCommonConfigFlag}
              onCommonConfigToggle={gemini.handleGeminiCommonConfigToggle}
              commonConfigSnippet={gemini.geminiCommonConfigSnippet}
              onCommonConfigSnippetChange={
                gemini.handleGeminiCommonConfigSnippetChange
              }
              onCommonConfigErrorClear={gemini.clearGeminiCommonConfigError}
              commonConfigError={gemini.geminiCommonConfigError}
              envError={gemini.envError}
              configError={gemini.geminiConfigError}
              onExtract={gemini.handleGeminiExtract}
              isExtracting={gemini.isGeminiExtracting}
            />
            {settingsConfigErrorField}
          </>
        </>
      )}
    </>
  );
}
