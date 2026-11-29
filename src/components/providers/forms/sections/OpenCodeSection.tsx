import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import JsonEditor from "@/components/JsonEditor";
import { Label } from "@/components/ui/label";
import type { OpenCodeProviderPreset } from "@/config/opencodeProviderPresets";
import { providersApi } from "@/lib/api";
import { queryKeys } from "@/lib/query/keys";
import { formAdapters } from "../adapters";
import {
  useOmoDraftState,
  useOmoModelSource,
  useOpencodeFormState,
} from "../hooks";
import { OmoFormFields } from "../OmoFormFields";
import { OpenCodeFormFields } from "../OpenCodeFormFields";
import {
  AdditiveConfigEditor,
  AdditiveProviderKeyField,
  providerKeyLockState,
  type AdditiveSectionProps,
} from "./additiveShared";
import { useSectionHandle } from "./types";

const CONFIG_PLACEHOLDER = `{
  "npm": "@ai-sdk/openai-compatible",
  "options": {
    "baseURL": "https://your-api-endpoint.com",
    "apiKey": "your-api-key-here"
  },
  "models": {}
}`;

/**
 * OpenCode part of ProviderForm (CCS-213): owns the OpenCode provider state
 * (provider key, npm package, endpoint, models) and the OMO / OMO Slim draft
 * (agents, categories, other fields), and contributes them on submit
 * through the OpenCode form adapter.
 */
export function OpenCodeSection({
  handleRef,
  form,
  appId,
  providerId,
  initialData,
  isEditMode,
  category,
  apiKeyLink,
  settingsConfigErrorField,
  isDarkMode,
  renderBasicFields,
}: AdditiveSectionProps) {
  const { t } = useTranslation();
  const isOmo = category === "omo" || category === "omo-slim";

  const {
    omoModelOptions,
    omoModelVariantsMap,
    omoPresetMetaMap,
    existingOpencodeKeys,
  } = useOmoModelSource({ isOmoCategory: isOmo, providerId });

  const { data: liveKeys = [], isLoading: isLiveKeysLoading } = useQuery({
    queryKey: queryKeys.opencodeLiveProviderIds,
    queryFn: () => providersApi.getOpenCodeLiveProviderIds(),
    enabled: !isOmo,
  });

  const opencodeForm = useOpencodeFormState({
    initialData,
    appId,
    providerId,
    onSettingsConfigChange: (config) => form.setValue("settingsConfig", config),
    getSettingsConfig: () => form.getValues("settingsConfig"),
  });

  const initialOmoSettings =
    initialData?.category === "omo" || initialData?.category === "omo-slim"
      ? (initialData.settingsConfig as Record<string, unknown> | undefined)
      : undefined;
  const omoDraft = useOmoDraftState({
    initialOmoSettings,
    isEditMode,
    appId,
    category,
  });

  // OMO providers have no user-chosen key (the live-key query is disabled).
  const keyState = providerKeyLockState({
    providerKey: opencodeForm.opencodeProviderKey,
    providerId,
    isEditMode,
    storedKeys: existingOpencodeKeys,
    liveKeys,
    isLiveKeysLoading,
  });

  useSectionHandle(handleRef, {
    collectSubmitValues: (fallback) =>
      formAdapters.opencode.collectSubmitValues(
        {
          ...keyState,
          category,
          isEditMode,
          modelCount: Object.keys(opencodeForm.opencodeModels).length,
          omoDraft,
        },
        t,
        fallback,
      ),
    applyPreset: (entry) => {
      if (!entry) {
        opencodeForm.resetOpencodeState();
        omoDraft.resetOmoDraftState();
        return;
      }
      const preset = entry.preset as OpenCodeProviderPreset;
      const state = formAdapters.opencode.presetState(preset);
      if (state.omo) {
        omoDraft.resetOmoDraftState();
      } else {
        opencodeForm.resetOpencodeState(state.config);
      }
      form.reset(formAdapters.opencode.presetFormValues(preset, t));
    },
  });

  return (
    <>
      {renderBasicFields(
        isOmo ? undefined : (
          <AdditiveProviderKeyField
            id="opencode-key"
            i18nPrefix="opencode."
            keyState={keyState}
            onChange={opencodeForm.setOpencodeProviderKey}
          />
        ),
      )}
      {isOmo ? (
        <>
          <OmoFormFields
            modelOptions={omoModelOptions}
            modelVariantsMap={omoModelVariantsMap}
            presetMetaMap={omoPresetMetaMap}
            agents={omoDraft.omoAgents}
            onAgentsChange={omoDraft.setOmoAgents}
            categories={category === "omo" ? omoDraft.omoCategories : undefined}
            onCategoriesChange={
              category === "omo" ? omoDraft.setOmoCategories : undefined
            }
            otherFieldsStr={omoDraft.omoOtherFieldsStr}
            onOtherFieldsStrChange={omoDraft.setOmoOtherFieldsStr}
            isSlim={category === "omo-slim"}
          />
          <div className="space-y-2">
            <Label>{t("provider.configJson")}</Label>
            <JsonEditor
              value={omoDraft.mergedOmoJsonPreview}
              onChange={() => {}}
              rows={14}
              showValidation={false}
              language="json"
              darkMode={isDarkMode}
            />
          </div>
        </>
      ) : (
        <>
          <OpenCodeFormFields
            npm={opencodeForm.opencodeNpm}
            onNpmChange={opencodeForm.handleOpencodeNpmChange}
            apiKey={opencodeForm.opencodeApiKey}
            onApiKeyChange={opencodeForm.handleOpencodeApiKeyChange}
            category={category}
            shouldShowApiKeyLink={apiKeyLink.shouldShowApiKeyLink}
            websiteUrl={apiKeyLink.websiteUrl}
            isPartner={apiKeyLink.isPartner}
            partnerPromotionKey={apiKeyLink.partnerPromotionKey}
            baseUrl={opencodeForm.opencodeBaseUrl}
            onBaseUrlChange={opencodeForm.handleOpencodeBaseUrlChange}
            headers={opencodeForm.opencodeHeaders}
            onHeadersChange={opencodeForm.handleOpencodeHeadersChange}
            models={opencodeForm.opencodeModels}
            onModelsChange={opencodeForm.handleOpencodeModelsChange}
            extraOptions={opencodeForm.opencodeExtraOptions}
            onExtraOptionsChange={opencodeForm.handleOpencodeExtraOptionsChange}
          />
          <AdditiveConfigEditor
            value={form.getValues("settingsConfig")}
            onChange={(config) => form.setValue("settingsConfig", config)}
            placeholder={CONFIG_PLACEHOLDER}
            isDarkMode={isDarkMode}
          />
          {settingsConfigErrorField}
        </>
      )}
    </>
  );
}
