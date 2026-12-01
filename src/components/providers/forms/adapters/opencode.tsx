import { useQuery } from "@tanstack/react-query";
import JsonEditor from "@/components/JsonEditor";
import { Label } from "@/components/ui/label";
import {
  opencodeProviderPresets,
  type OpenCodeProviderPreset,
} from "@/config/opencodeProviderPresets";
import { providersApi } from "@/lib/api";
import { queryKeys } from "@/lib/query/keys";
import { OmoFormFields } from "../OmoFormFields";
import { OpenCodeFormFields } from "../OpenCodeFormFields";
import { useAdditiveProviderKey } from "../hooks/useAdditiveProviderKey";
import { useOmoDraftState } from "../hooks/useOmoDraftState";
import { useOmoModelSource } from "../hooks/useOmoModelSource";
import { useOpencodeFormState } from "../hooks/useOpencodeFormState";
import { resolveOpencodeProviderKey } from "./submitPayload";
import { indexedEntries, presetFormValues } from "./presetFormValues";
import { NO_MANAGED_AUTH_SOURCE, settingsJsonEditor } from "./shared";
import type {
  AppFormState,
  AppStateContext,
  ProviderFormAdapter,
} from "./types";

const PLACEHOLDER = `{
          "npm": "@ai-sdk/openai-compatible",
          "options": {
            "baseURL": "https://your-api-endpoint.com",
            "apiKey": "your-api-key-here"
          },
          "models": {}
        }`;

const isOmo = (category: string | undefined): category is "omo" | "omo-slim" =>
  category === "omo" || category === "omo-slim";

/**
 * OpenCode, including the OMO / OMO Slim categories, which edit agent and
 * category drafts instead of a provider entry and have no provider key.
 */
function useOpencodeAppState(ctx: AppStateContext): AppFormState {
  const { category } = ctx;
  const omoCategory = isOmo(category) ? category : undefined;

  const {
    omoModelOptions,
    omoModelVariantsMap,
    omoPresetMetaMap,
    existingOpencodeKeys,
  } = useOmoModelSource({
    isOmoCategory: omoCategory !== undefined,
    providerId: ctx.providerId,
  });

  const { data: liveIds = [], isLoading: liveIdsLoading } = useQuery({
    queryKey: queryKeys.opencodeLiveProviderIds,
    queryFn: () => providersApi.getOpenCodeLiveProviderIds(),
    enabled: omoCategory === undefined,
  });

  const opencodeForm = useOpencodeFormState({
    initialData: ctx.initialData,
    appId: "opencode",
    providerId: ctx.providerId,
    onSettingsConfigChange: ctx.setSettingsConfig,
    getSettingsConfig: () => ctx.form.getValues("settingsConfig"),
  });

  const omoDraft = useOmoDraftState({
    initialOmoSettings: isOmo(ctx.initialData?.category)
      ? ctx.initialData.settingsConfig
      : undefined,
    isEditMode: ctx.isEditMode,
    appId: "opencode",
    category,
  });

  const providerKey = useAdditiveProviderKey({
    app: "opencode",
    isEditMode: ctx.isEditMode,
    providerId: ctx.providerId,
    value: opencodeForm.opencodeProviderKey,
    onChange: opencodeForm.setOpencodeProviderKey,
    takenKeys: existingOpencodeKeys,
    liveIds,
    liveIdsLoading,
  });

  return {
    keyField: omoCategory ? undefined : providerKey.field,
    hidesSharedSections: omoCategory !== undefined,
    fields: omoCategory ? (
      <OmoFormFields
        modelOptions={omoModelOptions}
        modelVariantsMap={omoModelVariantsMap}
        presetMetaMap={omoPresetMetaMap}
        agents={omoDraft.omoAgents}
        onAgentsChange={omoDraft.setOmoAgents}
        categories={omoCategory === "omo" ? omoDraft.omoCategories : undefined}
        onCategoriesChange={
          omoCategory === "omo" ? omoDraft.setOmoCategories : undefined
        }
        otherFieldsStr={omoDraft.omoOtherFieldsStr}
        onOtherFieldsStrChange={omoDraft.setOmoOtherFieldsStr}
        isSlim={omoCategory === "omo-slim"}
      />
    ) : (
      <OpenCodeFormFields
        npm={opencodeForm.opencodeNpm}
        onNpmChange={opencodeForm.handleOpencodeNpmChange}
        apiKey={opencodeForm.opencodeApiKey}
        onApiKeyChange={opencodeForm.handleOpencodeApiKeyChange}
        category={category}
        {...ctx.apiKeyLink}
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
    configEditor: omoCategory ? (
      <div className="space-y-2">
        <Label>{ctx.t("provider.configJson")}</Label>
        <JsonEditor
          value={omoDraft.mergedOmoJsonPreview}
          onChange={() => {}}
          rows={14}
          showValidation={false}
          language="json"
          darkMode={ctx.isDarkMode}
        />
      </div>
    ) : (
      settingsJsonEditor(ctx, PLACEHOLDER)
    ),
    applyPreset: (entry) => {
      const preset = entry.preset as OpenCodeProviderPreset;
      const config = preset.settingsConfig;

      if (isOmo(preset.category)) {
        omoDraft.resetOmoDraftState();
        return {
          name: preset.category === "omo" ? "OMO" : "OMO Slim",
          websiteUrl: preset.websiteUrl ?? "",
          settingsConfig: JSON.stringify({}, null, 2),
          icon: preset.icon ?? "",
          iconColor: preset.iconColor ?? "",
        };
      }

      opencodeForm.resetOpencodeState(config);
      return presetFormValues(preset, ctx.t, JSON.stringify(config, null, 2));
    },
    resetForCustom: () => {
      opencodeForm.resetOpencodeState();
      omoDraft.resetOmoDraftState();
    },
    submit: () => ({
      checks: omoCategory
        ? { omoOtherFieldsStr: omoDraft.omoOtherFieldsStr }
        : {
            providerKey: providerKey.check(
              Object.keys(opencodeForm.opencodeModels).length,
            ),
          },
      managedAuth: NO_MANAGED_AUTH_SOURCE,
      settingsConfig: omoCategory
        ? {
            kind: "omo",
            category: omoCategory,
            agents: omoDraft.omoAgents,
            categories: omoDraft.omoCategories,
            otherFieldsStr: omoDraft.omoOtherFieldsStr,
          }
        : { kind: "editor" },
      providerKey: () =>
        resolveOpencodeProviderKey({
          key: opencodeForm.opencodeProviderKey,
          category,
          isEditMode: ctx.isEditMode,
        }),
      presetCategory: omoCategory,
      meta: { kind: "plain" },
    }),
  };
}

/** OpenCode provider form, including the OMO / OMO Slim categories (REF-19). */
export const opencodeAdapter: ProviderFormAdapter = {
  capabilities: {},
  presetEntries: () => indexedEntries("opencode", opencodeProviderPresets),
  useAppState: useOpencodeAppState,
};
