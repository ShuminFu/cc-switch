import { forwardRef, useImperativeHandle, useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import JsonEditor from "@/components/JsonEditor";
import { Label } from "@/components/ui/label";
import { providersApi } from "@/lib/api";
import { opencodeKeys } from "@/lib/query/keys";
import { useOpenClawLiveProviderIds } from "@/hooks/useOpenClaw";
import { useHermesLiveProviderIds } from "@/hooks/useHermes";
import { parseOmoOtherFieldsObject } from "@/types/omo";
import type { OpenCodeProviderPreset } from "@/config/opencodeProviderPresets";
import type { OpenClawProviderPreset } from "@/config/openclawProviderPresets";
import type { HermesProviderPreset } from "@/config/hermesProviderPresets";
import { ProviderKeyField } from "../ProviderKeyField";
import { OpenCodeFormFields } from "../OpenCodeFormFields";
import { OpenClawFormFields } from "../OpenClawFormFields";
import { HermesFormFields } from "../HermesFormFields";
import { OmoFormFields } from "../OmoFormFields";
import {
  providerKeyIssueMessage,
  validateProviderKey,
  type AdditiveAppId,
} from "../helpers/providerKey";
import {
  MODEL_LIST_ISSUE_I18N_KEY,
  firstModelListIssue,
  parseConfigModels,
} from "../helpers/modelRows";
import {
  useHermesFormState,
  useOmoDraftState,
  useOmoModelSource,
  useOpenclawFormState,
  useOpencodeFormState,
} from "../hooks";
import { SettingsConfigErrorField } from "./SettingsConfigErrorField";
import {
  EDITOR_OK,
  type ProviderEditorHandle,
  type ProviderEditorProps,
} from "./types";
import { generateUUID } from "@/utils/uuid";

const OPENCODE_PLACEHOLDER = `{
  "npm": "@ai-sdk/openai-compatible",
  "options": {
    "baseURL": "https://your-api-endpoint.com",
    "apiKey": "your-api-key-here"
  },
  "models": {}
}`;

const HERMES_PLACEHOLDER = `{
  "name": "my-provider",
  "base_url": "https://api.example.com/v1",
  "api_key": ""
}`;

const OPENCLAW_PLACEHOLDER = `{
  "baseUrl": "https://api.example.com/v1",
  "apiKey": "your-api-key-here",
  "api": "openai-completions",
  "models": []
}`;

const uniqueOtherKeys = (keys: string[], providerId?: string) =>
  Array.from(new Set(keys.filter((key) => key !== providerId)));

/**
 * Editor for the additive apps (OpenCode incl. OMO / OMO Slim, OpenClaw,
 * Hermes): providers are keyed by a user-chosen provider key and edited as
 * JSON plus app-specific fields.
 */
export const AdditiveProviderEditor = forwardRef<
  ProviderEditorHandle,
  ProviderEditorProps
>(function AdditiveProviderEditor(
  {
    appId,
    form,
    providerId,
    initialData,
    isEditMode,
    category,
    apiKeyLink,
    isDarkMode,
    renderBasicFields,
  },
  ref,
) {
  const { t } = useTranslation();
  const isOmoCategory = appId === "opencode" && category === "omo";
  const isOmoSlimCategory = appId === "opencode" && category === "omo-slim";
  const isAnyOmoCategory = isOmoCategory || isOmoSlimCategory;

  const {
    omoModelOptions,
    omoModelVariantsMap,
    omoPresetMetaMap,
    existingOpencodeKeys,
  } = useOmoModelSource({
    isOmoCategory: isAnyOmoCategory,
    providerId,
    enabled: appId === "opencode",
  });

  const {
    data: opencodeLiveProviderIds = [],
    isLoading: isOpencodeLiveProviderIdsLoading,
  } = useQuery({
    queryKey: opencodeKeys.liveProviderIds,
    queryFn: () => providersApi.getOpenCodeLiveProviderIds(),
    enabled: appId === "opencode" && !isAnyOmoCategory,
  });

  const opencodeForm = useOpencodeFormState({
    initialData,
    appId,
    providerId,
    onSettingsConfigChange: (config) => form.setValue("settingsConfig", config),
    getSettingsConfig: () => form.getValues("settingsConfig"),
  });

  const initialOmoSettings =
    appId === "opencode" &&
    (initialData?.category === "omo" || initialData?.category === "omo-slim")
      ? (initialData.settingsConfig as Record<string, unknown> | undefined)
      : undefined;

  const omoDraft = useOmoDraftState({
    initialOmoSettings,
    isEditMode,
    appId,
    category,
  });

  const openclawForm = useOpenclawFormState({
    initialData,
    appId,
    providerId,
    onSettingsConfigChange: (config) => form.setValue("settingsConfig", config),
    getSettingsConfig: () => form.getValues("settingsConfig"),
  });
  const {
    data: openclawLiveProviderIds = [],
    isLoading: isOpenclawLiveProviderIdsLoading,
  } = useOpenClawLiveProviderIds(appId === "openclaw");

  const hermesForm = useHermesFormState({
    initialData,
    appId,
    providerId,
    onSettingsConfigChange: (config) => form.setValue("settingsConfig", config),
    getSettingsConfig: () => form.getValues("settingsConfig"),
  });
  const {
    data: hermesLiveProviderIds = [],
    isLoading: isHermesLiveProviderIdsLoading,
  } = useHermesLiveProviderIds(appId === "hermes");

  // The provider key being edited (OpenCode non-OMO, OpenClaw, Hermes) with
  // the keys it must not collide with and whether it is locked (already live).
  const providerKey = useMemo((): {
    appId: AdditiveAppId;
    value: string;
    onChange: (value: string) => void;
    existingKeys: string[];
    liveIds: string[];
    isLiveIdsLoading: boolean;
  } | null => {
    if (appId === "opencode" && !isAnyOmoCategory) {
      return {
        appId,
        value: opencodeForm.opencodeProviderKey,
        onChange: opencodeForm.setOpencodeProviderKey,
        existingKeys: uniqueOtherKeys(
          [...existingOpencodeKeys, ...opencodeLiveProviderIds],
          providerId,
        ),
        liveIds: opencodeLiveProviderIds,
        isLiveIdsLoading: isOpencodeLiveProviderIdsLoading,
      };
    }
    if (appId === "openclaw") {
      return {
        appId,
        value: openclawForm.openclawProviderKey,
        onChange: openclawForm.setOpenclawProviderKey,
        existingKeys: uniqueOtherKeys(
          [...openclawForm.existingOpenclawKeys, ...openclawLiveProviderIds],
          providerId,
        ),
        liveIds: openclawLiveProviderIds,
        isLiveIdsLoading: isOpenclawLiveProviderIdsLoading,
      };
    }
    if (appId === "hermes") {
      return {
        appId,
        value: hermesForm.hermesProviderKey,
        onChange: hermesForm.setHermesProviderKey,
        existingKeys: uniqueOtherKeys(
          [...hermesForm.existingHermesKeys, ...hermesLiveProviderIds],
          providerId,
        ),
        liveIds: hermesLiveProviderIds,
        isLiveIdsLoading: isHermesLiveProviderIdsLoading,
      };
    }
    return null;
  }, [
    appId,
    existingOpencodeKeys,
    hermesForm.existingHermesKeys,
    hermesForm.hermesProviderKey,
    hermesForm.setHermesProviderKey,
    hermesLiveProviderIds,
    isAnyOmoCategory,
    isHermesLiveProviderIdsLoading,
    isOpenclawLiveProviderIdsLoading,
    isOpencodeLiveProviderIdsLoading,
    openclawForm.existingOpenclawKeys,
    openclawForm.openclawProviderKey,
    openclawForm.setOpenclawProviderKey,
    openclawLiveProviderIds,
    opencodeForm.opencodeProviderKey,
    opencodeForm.setOpencodeProviderKey,
    opencodeLiveProviderIds,
    providerId,
  ]);

  const isProviderKeyLockStateLoading =
    isEditMode && (providerKey?.isLiveIdsLoading ?? false);
  const isProviderKeyLocked =
    isEditMode && !!providerId && !!providerKey?.liveIds.includes(providerId);

  // Hermes / OpenClaw models: the config JSON is what gets saved, and the raw
  // JSON editor changes it without the rows, so the JSON is what is checked.
  // The rows only highlight their own errors once a save was blocked.
  const [showModelErrors, setShowModelErrors] = useState(false);
  const findModelIssue = () => {
    if (appId !== "hermes" && appId !== "openclaw") return null;
    const checkCost = appId === "openclaw";
    const issue = firstModelListIssue(
      parseConfigModels(form.getValues("settingsConfig")),
      checkCost,
    );
    if (!issue) return null;
    const rows =
      appId === "hermes"
        ? hermesForm.hermesModels
        : openclawForm.openclawModels;
    return { issue, inRows: firstModelListIssue(rows, checkCost) !== null };
  };

  useImperativeHandle(ref, () => ({
    validate() {
      // providerKey is the primary key: empty / malformed / duplicate / still
      // loading are hard errors (the mutation layer would throw anyway).
      if (providerKey) {
        const keyIssue = validateProviderKey({
          key: providerKey.value,
          existingKeys: providerKey.existingKeys,
          isLocked: isProviderKeyLocked,
          isLockStateLoading: isProviderKeyLockStateLoading,
        });
        if (keyIssue) {
          toast.error(providerKeyIssueMessage(t, providerKey.appId, keyIssue));
          return { blocked: true, leadingIssues: [], trailingIssues: [] };
        }
      }

      // Blank or duplicate model ids are dropped or merged when written, and
      // OpenClaw cannot read a cost without both prices.
      const modelIssue = findModelIssue();
      if (modelIssue) {
        setShowModelErrors(true);
        if (modelIssue.inRows) {
          toast.error(t("providerForm.modelRowsInvalid"));
        } else {
          // Only the config JSON has it, so no row is highlighted.
          toast.error(t("providerForm.modelJsonInvalid"), {
            description: t(MODEL_LIST_ISSUE_I18N_KEY[modelIssue.issue]),
          });
        }
        return { blocked: true, leadingIssues: [], trailingIssues: [] };
      }

      // OMO Other Fields JSON: a malformed value would corrupt saved data.
      if (isAnyOmoCategory && omoDraft.omoOtherFieldsStr.trim()) {
        try {
          if (!parseOmoOtherFieldsObject(omoDraft.omoOtherFieldsStr)) {
            toast.error(
              t("omo.jsonMustBeObject", {
                field: t("omo.otherFields", {
                  defaultValue: "Other Config",
                }),
                defaultValue: "{{field}} must be a JSON object",
              }),
            );
            return { blocked: true, leadingIssues: [], trailingIssues: [] };
          }
        } catch {
          toast.error(
            t("omo.invalidJson", {
              defaultValue: "Other Fields contains invalid JSON",
            }),
          );
          return { blocked: true, leadingIssues: [], trailingIssues: [] };
        }
      }

      if (
        appId === "opencode" &&
        !isAnyOmoCategory &&
        Object.keys(opencodeForm.opencodeModels).length === 0
      ) {
        return { ...EDITOR_OK, trailingIssues: [t("opencode.modelsRequired")] };
      }
      return EDITOR_OK;
    },
    buildMetaPatch: () => ({}),
    buildSettings(values) {
      if (!isAnyOmoCategory) {
        return values.settingsConfig.trim();
      }
      const omoConfig: Record<string, unknown> = {};
      if (Object.keys(omoDraft.omoAgents).length > 0) {
        omoConfig.agents = omoDraft.omoAgents;
      }
      if (isOmoCategory && Object.keys(omoDraft.omoCategories).length > 0) {
        omoConfig.categories = omoDraft.omoCategories;
      }
      if (omoDraft.omoOtherFieldsStr.trim()) {
        // Already validated in validate(); safe to parse here.
        const otherFields = parseOmoOtherFieldsObject(
          omoDraft.omoOtherFieldsStr,
        );
        if (otherFields) {
          omoConfig.otherFields = otherFields;
        }
      }
      return JSON.stringify(omoConfig);
    },
    getProviderKey() {
      if (isAnyOmoCategory) {
        if (isEditMode) return undefined;
        const prefix = isOmoCategory ? "omo" : "omo-slim";
        return `${prefix}-${generateUUID().slice(0, 8)}`;
      }
      return providerKey?.value;
    },
    getManagedAuthHints: () => ({ baseUrl: "" }),
    resetPresetScopedState() {},
    applyPreset(preset) {
      if (appId === "opencode") {
        const opencodePreset = preset as OpenCodeProviderPreset;
        if (
          opencodePreset.category === "omo" ||
          opencodePreset.category === "omo-slim"
        ) {
          omoDraft.resetOmoDraftState();
          return {
            name: opencodePreset.category === "omo" ? "OMO" : "OMO Slim",
            settingsConfig: JSON.stringify({}, null, 2),
          };
        }
        opencodeForm.resetOpencodeState(opencodePreset.settingsConfig);
        return {
          settingsConfig: JSON.stringify(
            opencodePreset.settingsConfig,
            null,
            2,
          ),
        };
      }
      if (appId === "openclaw") {
        const config = (preset as OpenClawProviderPreset).settingsConfig;
        openclawForm.resetOpenclawState(config);
        return { settingsConfig: JSON.stringify(config, null, 2) };
      }
      const config = (preset as HermesProviderPreset).settingsConfig;
      hermesForm.resetHermesState(config);
      return { settingsConfig: JSON.stringify(config, null, 2) };
    },
    applyCustomPreset() {
      if (appId === "opencode") {
        opencodeForm.resetOpencodeState();
        omoDraft.resetOmoDraftState();
      } else if (appId === "openclaw") {
        openclawForm.resetOpenclawState();
      } else if (appId === "hermes") {
        hermesForm.resetHermesState();
      }
    },
  }));

  const linkProps = {
    category,
    shouldShowApiKeyLink: apiKeyLink.shouldShowApiKeyLink,
    websiteUrl: apiKeyLink.websiteUrl,
    isPartner: apiKeyLink.isPartner,
    partnerPromotionKey: apiKeyLink.partnerPromotionKey,
  };

  return (
    <>
      {renderBasicFields(
        providerKey ? (
          <ProviderKeyField
            appId={providerKey.appId}
            value={providerKey.value}
            onChange={providerKey.onChange}
            existingKeys={providerKey.existingKeys}
            isLocked={isProviderKeyLocked}
            isLockStateLoading={isProviderKeyLockStateLoading}
          />
        ) : undefined,
      )}

      {appId === "opencode" && !isAnyOmoCategory && (
        <OpenCodeFormFields
          npm={opencodeForm.opencodeNpm}
          onNpmChange={opencodeForm.handleOpencodeNpmChange}
          apiKey={opencodeForm.opencodeApiKey}
          onApiKeyChange={opencodeForm.handleOpencodeApiKeyChange}
          {...linkProps}
          baseUrl={opencodeForm.opencodeBaseUrl}
          onBaseUrlChange={opencodeForm.handleOpencodeBaseUrlChange}
          headers={opencodeForm.opencodeHeaders}
          onHeadersChange={opencodeForm.handleOpencodeHeadersChange}
          models={opencodeForm.opencodeModels}
          onModelsChange={opencodeForm.handleOpencodeModelsChange}
          extraOptions={opencodeForm.opencodeExtraOptions}
          onExtraOptionsChange={opencodeForm.handleOpencodeExtraOptionsChange}
        />
      )}

      {isAnyOmoCategory && (
        <OmoFormFields
          modelOptions={omoModelOptions}
          modelVariantsMap={omoModelVariantsMap}
          presetMetaMap={omoPresetMetaMap}
          agents={omoDraft.omoAgents}
          onAgentsChange={omoDraft.setOmoAgents}
          categories={isOmoCategory ? omoDraft.omoCategories : undefined}
          onCategoriesChange={
            isOmoCategory ? omoDraft.setOmoCategories : undefined
          }
          otherFieldsStr={omoDraft.omoOtherFieldsStr}
          onOtherFieldsStrChange={omoDraft.setOmoOtherFieldsStr}
          isSlim={isOmoSlimCategory}
        />
      )}

      {appId === "openclaw" && (
        <OpenClawFormFields
          baseUrl={openclawForm.openclawBaseUrl}
          onBaseUrlChange={openclawForm.handleOpenclawBaseUrlChange}
          apiKey={openclawForm.openclawApiKey}
          onApiKeyChange={openclawForm.handleOpenclawApiKeyChange}
          {...linkProps}
          api={openclawForm.openclawApi}
          onApiChange={openclawForm.handleOpenclawApiChange}
          models={openclawForm.openclawModels}
          onModelsChange={openclawForm.handleOpenclawModelsChange}
          userAgent={openclawForm.openclawUserAgent}
          onUserAgentChange={openclawForm.handleOpenclawUserAgentChange}
          showModelErrors={showModelErrors}
        />
      )}

      {appId === "hermes" && (
        <HermesFormFields
          baseUrl={hermesForm.hermesBaseUrl}
          onBaseUrlChange={hermesForm.handleHermesBaseUrlChange}
          apiKey={hermesForm.hermesApiKey}
          onApiKeyChange={hermesForm.handleHermesApiKeyChange}
          {...linkProps}
          apiMode={hermesForm.hermesApiMode}
          onApiModeChange={hermesForm.handleHermesApiModeChange}
          models={hermesForm.hermesModels}
          onModelsChange={hermesForm.handleHermesModelsChange}
          rateLimitDelay={hermesForm.hermesRateLimitDelay}
          onRateLimitDelayChange={hermesForm.handleHermesRateLimitDelayChange}
          showModelErrors={showModelErrors}
        />
      )}

      {isAnyOmoCategory ? (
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
        <>
          <div className="space-y-2">
            <Label htmlFor="settingsConfig">{t("provider.configJson")}</Label>
            <JsonEditor
              value={form.getValues("settingsConfig")}
              onChange={(config) => form.setValue("settingsConfig", config)}
              placeholder={
                appId === "opencode"
                  ? OPENCODE_PLACEHOLDER
                  : appId === "hermes"
                    ? HERMES_PLACEHOLDER
                    : OPENCLAW_PLACEHOLDER
              }
              rows={14}
              showValidation={true}
              language="json"
              darkMode={isDarkMode}
            />
          </div>
          <SettingsConfigErrorField form={form} />
        </>
      )}
    </>
  );
});
