import { useTranslation } from "react-i18next";
import type { UseFormReturn } from "react-hook-form";
import type { ProviderFormData } from "@/lib/schemas/provider";
import type { ReactNode } from "react";
import type { AppId } from "@/lib/api";
import type { useApiKeyLink } from "../hooks";
import type { useAdditiveAppsState } from "./useAdditiveAppsState";
import { FormField, FormItem, FormMessage } from "@/components/ui/form";
import type { ProviderCategory } from "@/types";
import { OpenCodeFormFields } from "../OpenCodeFormFields";
import { OpenClawFormFields } from "../OpenClawFormFields";
import { HermesFormFields } from "../HermesFormFields";
import JsonEditor from "@/components/JsonEditor";
import { Label } from "@/components/ui/label";
import { OmoFormFields } from "../OmoFormFields";

export interface AdditiveAppsSectionProps {
  additive: ReturnType<typeof useAdditiveAppsState>;
  apiKeyLink: ReturnType<typeof useApiKeyLink>;
  appId: AppId;
  category: ProviderCategory | undefined;
  form: UseFormReturn<ProviderFormData>;
  isAnyOmoCategory: boolean;
  isDarkMode: boolean;
  settingsConfigErrorField: ReactNode;
}

/**
 * Per-app fields and config editor of ProviderForm (CCS-213).
 */
export function AdditiveAppsSection({
  additive,
  apiKeyLink,
  appId,
  category,
  form,
  isAnyOmoCategory,
  isDarkMode,
  settingsConfigErrorField,
}: AdditiveAppsSectionProps) {
  const { t } = useTranslation();
  return (
    <>
      {appId === "opencode" && !isAnyOmoCategory && (
        <OpenCodeFormFields
          npm={additive.opencodeForm.opencodeNpm}
          onNpmChange={additive.opencodeForm.handleOpencodeNpmChange}
          apiKey={additive.opencodeForm.opencodeApiKey}
          onApiKeyChange={additive.opencodeForm.handleOpencodeApiKeyChange}
          category={category}
          shouldShowApiKeyLink={apiKeyLink.shouldShowApiKeyLink}
          websiteUrl={apiKeyLink.websiteUrl}
          isPartner={apiKeyLink.isPartner}
          partnerPromotionKey={apiKeyLink.partnerPromotionKey}
          baseUrl={additive.opencodeForm.opencodeBaseUrl}
          onBaseUrlChange={additive.opencodeForm.handleOpencodeBaseUrlChange}
          headers={additive.opencodeForm.opencodeHeaders}
          onHeadersChange={additive.opencodeForm.handleOpencodeHeadersChange}
          models={additive.opencodeForm.opencodeModels}
          onModelsChange={additive.opencodeForm.handleOpencodeModelsChange}
          extraOptions={additive.opencodeForm.opencodeExtraOptions}
          onExtraOptionsChange={
            additive.opencodeForm.handleOpencodeExtraOptionsChange
          }
        />
      )}
      {appId === "opencode" &&
        (category === "omo" || category === "omo-slim") && (
          <OmoFormFields
            modelOptions={additive.omoModelOptions}
            modelVariantsMap={additive.omoModelVariantsMap}
            presetMetaMap={additive.omoPresetMetaMap}
            agents={additive.omoDraft.omoAgents}
            onAgentsChange={additive.omoDraft.setOmoAgents}
            categories={
              category === "omo" ? additive.omoDraft.omoCategories : undefined
            }
            onCategoriesChange={
              category === "omo"
                ? additive.omoDraft.setOmoCategories
                : undefined
            }
            otherFieldsStr={additive.omoDraft.omoOtherFieldsStr}
            onOtherFieldsStrChange={additive.omoDraft.setOmoOtherFieldsStr}
            isSlim={category === "omo-slim"}
          />
        )}
      {/* OpenClaw 专属字段 */}
      {appId === "openclaw" && (
        <OpenClawFormFields
          baseUrl={additive.openclawForm.openclawBaseUrl}
          onBaseUrlChange={additive.openclawForm.handleOpenclawBaseUrlChange}
          apiKey={additive.openclawForm.openclawApiKey}
          onApiKeyChange={additive.openclawForm.handleOpenclawApiKeyChange}
          category={category}
          shouldShowApiKeyLink={apiKeyLink.shouldShowApiKeyLink}
          websiteUrl={apiKeyLink.websiteUrl}
          isPartner={apiKeyLink.isPartner}
          partnerPromotionKey={apiKeyLink.partnerPromotionKey}
          api={additive.openclawForm.openclawApi}
          onApiChange={additive.openclawForm.handleOpenclawApiChange}
          models={additive.openclawForm.openclawModels}
          onModelsChange={additive.openclawForm.handleOpenclawModelsChange}
          userAgent={additive.openclawForm.openclawUserAgent}
          onUserAgentChange={
            additive.openclawForm.handleOpenclawUserAgentChange
          }
        />
      )}
      {/* Hermes 专属字段 */}
      {appId === "hermes" && (
        <HermesFormFields
          baseUrl={additive.hermesForm.hermesBaseUrl}
          onBaseUrlChange={additive.hermesForm.handleHermesBaseUrlChange}
          apiKey={additive.hermesForm.hermesApiKey}
          onApiKeyChange={additive.hermesForm.handleHermesApiKeyChange}
          category={category}
          shouldShowApiKeyLink={apiKeyLink.shouldShowApiKeyLink}
          websiteUrl={apiKeyLink.websiteUrl}
          isPartner={apiKeyLink.isPartner}
          partnerPromotionKey={apiKeyLink.partnerPromotionKey}
          apiMode={additive.hermesForm.hermesApiMode}
          onApiModeChange={additive.hermesForm.handleHermesApiModeChange}
          models={additive.hermesForm.hermesModels}
          onModelsChange={additive.hermesForm.handleHermesModelsChange}
          rateLimitDelay={additive.hermesForm.hermesRateLimitDelay}
          onRateLimitDelayChange={
            additive.hermesForm.handleHermesRateLimitDelayChange
          }
        />
      )}
      {appId === "opencode" &&
        (category === "omo" || category === "omo-slim") && (
          <>
            <div className="space-y-2">
              <Label>{t("provider.configJson")}</Label>
              <JsonEditor
                value={additive.omoDraft.mergedOmoJsonPreview}
                onChange={() => {}}
                rows={14}
                showValidation={false}
                language="json"
                darkMode={isDarkMode}
              />
            </div>
          </>
        )}
      {appId === "opencode" &&
        category !== "omo" &&
        category !== "omo-slim" && (
          <>
            <>
              <div className="space-y-2">
                <Label htmlFor="settingsConfig">
                  {t("provider.configJson")}
                </Label>
                <JsonEditor
                  value={form.getValues("settingsConfig")}
                  onChange={(config) => form.setValue("settingsConfig", config)}
                  placeholder={`{
  "npm": "@ai-sdk/openai-compatible",
  "options": {
    "baseURL": "https://your-api-endpoint.com",
    "apiKey": "your-api-key-here"
  },
  "models": {}
}`}
                  rows={14}
                  showValidation={true}
                  language="json"
                  darkMode={isDarkMode}
                />
              </div>
              {settingsConfigErrorField}
            </>
          </>
        )}
      {(appId === "openclaw" || appId === "hermes") && (
        <>
          <>
            <div className="space-y-2">
              <Label htmlFor="settingsConfig">{t("provider.configJson")}</Label>
              <JsonEditor
                value={form.getValues("settingsConfig")}
                onChange={(config) => form.setValue("settingsConfig", config)}
                placeholder={
                  appId === "hermes"
                    ? `{
  "name": "my-provider",
  "base_url": "https://api.example.com/v1",
  "api_key": ""
}`
                    : `{
  "baseUrl": "https://api.example.com/v1",
  "apiKey": "your-api-key-here",
  "api": "openai-completions",
  "models": []
}`
                }
                rows={14}
                showValidation={true}
                language="json"
                darkMode={isDarkMode}
              />
            </div>
            <FormField
              control={form.control}
              name="settingsConfig"
              render={() => (
                <FormItem className="space-y-0">
                  <FormMessage />
                </FormItem>
              )}
            />
          </>
        </>
      )}
    </>
  );
}
