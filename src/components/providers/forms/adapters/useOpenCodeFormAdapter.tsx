import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import JsonEditor from "@/components/JsonEditor";
import { Label } from "@/components/ui/label";
import type { OpenCodeProviderPreset } from "@/config/opencodeProviderPresets";
import { useDarkMode } from "@/hooks/useDarkMode";
import { providersApi } from "@/lib/api";
import { queryKeys } from "@/lib/query/keys";
import { parseOmoOtherFieldsObject } from "@/types/omo";
import { OmoFormFields } from "../OmoFormFields";
import { OpenCodeFormFields } from "../OpenCodeFormFields";
import { useApiKeyLink } from "../hooks/useApiKeyLink";
import { useOmoDraftState } from "../hooks/useOmoDraftState";
import { useOmoModelSource } from "../hooks/useOmoModelSource";
import { useOpencodeFormState } from "../hooks/useOpencodeFormState";
import {
  JsonSettingsEditor,
  presetFormValues,
  ProviderKeyField,
  useProviderKeyGuard,
  type ProviderKeyMessages,
} from "./shared";
import type {
  ProviderFormAdapterContext,
  ProviderFormAppAdapter,
} from "./types";

const OPENCODE_CONFIG_PLACEHOLDER = `{
  "npm": "@ai-sdk/openai-compatible",
  "options": {
    "baseURL": "https://your-api-endpoint.com",
    "apiKey": "your-api-key-here"
  },
  "models": {}
}`;

/**
 * REF-10: the OpenCode slice of ProviderForm, including the OMO / OMO Slim
 * profile categories (agents + categories + other fields instead of a
 * provider entry).
 */
export function useOpenCodeFormAdapter({
  form,
  providerId,
  isEditMode,
  initialData,
  category,
  selectedPresetId,
  presetEntries,
}: ProviderFormAdapterContext): ProviderFormAppAdapter<OpenCodeProviderPreset> {
  const { t } = useTranslation();
  const isDarkMode = useDarkMode();
  const isOmo = category === "omo";
  const isOmoSlim = category === "omo-slim";
  const isAnyOmo = isOmo || isOmoSlim;

  const {
    omoModelOptions,
    omoModelVariantsMap,
    omoPresetMetaMap,
    existingOpencodeKeys,
  } = useOmoModelSource({ isOmoCategory: isAnyOmo, providerId });

  const { data: liveProviderIds = [], isLoading: isLiveProviderIdsLoading } =
    useQuery({
      queryKey: queryKeys.opencodeLiveProviderIds,
      queryFn: () => providersApi.getOpenCodeLiveProviderIds(),
      enabled: !isAnyOmo,
    });

  const opencodeForm = useOpencodeFormState({
    initialData,
    appId: "opencode",
    providerId,
    onSettingsConfigChange: (config) => form.setValue("settingsConfig", config),
    getSettingsConfig: () => form.getValues("settingsConfig"),
  });

  const initialIsOmo =
    initialData?.category === "omo" || initialData?.category === "omo-slim";
  const omoDraft = useOmoDraftState({
    initialOmoSettings: initialIsOmo
      ? (initialData?.settingsConfig as Record<string, unknown> | undefined)
      : undefined,
    isEditMode,
    appId: "opencode",
    category,
  });

  const keyGuard = useProviderKeyGuard({
    providerKey: opencodeForm.opencodeProviderKey,
    providerId,
    isEditMode,
    existingKeys: existingOpencodeKeys,
    liveProviderIds,
    isLiveProviderIdsLoading,
  });

  const apiKeyLink = useApiKeyLink({
    appId: "opencode",
    category,
    selectedPresetId,
    presetEntries,
    formWebsiteUrl: form.watch("websiteUrl") || "",
  });

  const keyMessages: ProviderKeyMessages = {
    label: t("opencode.providerKey"),
    placeholder: t("opencode.providerKeyPlaceholder"),
    required: t("opencode.providerKeyRequired"),
    invalid: t("opencode.providerKeyInvalid"),
    duplicate: t("opencode.providerKeyDuplicate"),
    hint: t("opencode.providerKeyHint"),
    lockedHint: t("opencode.providerKeyLockedHint"),
  };

  const validateOmoOtherFields = (): string | undefined => {
    if (!omoDraft.omoOtherFieldsStr.trim()) return undefined;
    try {
      if (!parseOmoOtherFieldsObject(omoDraft.omoOtherFieldsStr)) {
        return t("omo.jsonMustBeObject", { field: t("omo.otherFields") });
      }
    } catch {
      return t("omo.invalidJson");
    }
    return undefined;
  };

  return {
    showAdvancedConfig: false,

    validate: () => {
      if (isAnyOmo) {
        // OMO Other Fields JSON：B 类（格式错了保存下去数据就坏了）
        return { error: validateOmoOtherFields(), issues: [] };
      }
      // providerKey 是主键 ID，空或格式不合法都属于完整性约束，保留硬拒绝
      const error = keyGuard.validate(
        keyMessages,
        t("providerForm.providerKeyStatusLoading"),
      );
      const issues =
        Object.keys(opencodeForm.opencodeModels).length === 0
          ? [t("opencode.modelsRequired")]
          : [];
      return { error, issues };
    },

    buildSettingsConfig: (fallback) => {
      if (!isAnyOmo) return fallback;
      const omoConfig: Record<string, unknown> = {};
      if (Object.keys(omoDraft.omoAgents).length > 0) {
        omoConfig.agents = omoDraft.omoAgents;
      }
      if (isOmo && Object.keys(omoDraft.omoCategories).length > 0) {
        omoConfig.categories = omoDraft.omoCategories;
      }
      if (omoDraft.omoOtherFieldsStr.trim()) {
        // 格式已在提交前置校验中验证过，此处可以安全解析
        const otherFields = parseOmoOtherFieldsObject(
          omoDraft.omoOtherFieldsStr,
        );
        if (otherFields) {
          omoConfig.otherFields = otherFields;
        }
      }
      return JSON.stringify(omoConfig);
    },

    buildMeta: () => ({}),

    decoratePayload: (payload) => {
      if (!isAnyOmo) {
        payload.providerKey = opencodeForm.opencodeProviderKey;
        return;
      }
      if (!isEditMode) {
        const prefix = isOmo ? "omo" : "omo-slim";
        payload.providerKey = `${prefix}-${crypto.randomUUID().slice(0, 8)}`;
      }
      if (!payload.presetCategory) {
        payload.presetCategory = category;
      }
    },

    resetToCustom: () => {
      opencodeForm.resetOpencodeState();
      omoDraft.resetOmoDraftState();
    },

    applyPreset: (preset) => {
      if (preset.category === "omo" || preset.category === "omo-slim") {
        omoDraft.resetOmoDraftState();
        return {
          ...presetFormValues(t, preset, {}),
          name: preset.category === "omo" ? "OMO" : "OMO Slim",
        };
      }
      opencodeForm.resetOpencodeState(preset.settingsConfig);
      return presetFormValues(t, preset, preset.settingsConfig);
    },

    renderBeforeName: () =>
      isAnyOmo ? undefined : (
        <ProviderKeyField
          id="opencode-key"
          value={opencodeForm.opencodeProviderKey}
          onChange={opencodeForm.setOpencodeProviderKey}
          guard={keyGuard}
          messages={keyMessages}
        />
      ),

    renderFields: () =>
      isAnyOmo ? (
        <OmoFormFields
          modelOptions={omoModelOptions}
          modelVariantsMap={omoModelVariantsMap}
          presetMetaMap={omoPresetMetaMap}
          agents={omoDraft.omoAgents}
          onAgentsChange={omoDraft.setOmoAgents}
          categories={isOmo ? omoDraft.omoCategories : undefined}
          onCategoriesChange={isOmo ? omoDraft.setOmoCategories : undefined}
          otherFieldsStr={omoDraft.omoOtherFieldsStr}
          onOtherFieldsStrChange={omoDraft.setOmoOtherFieldsStr}
          isSlim={isOmoSlim}
        />
      ) : (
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
      ),

    renderEditor: () =>
      isAnyOmo ? (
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
      ) : (
        <JsonSettingsEditor
          form={form}
          placeholder={OPENCODE_CONFIG_PLACEHOLDER}
        />
      ),
  };
}
