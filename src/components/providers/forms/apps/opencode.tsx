import { useQuery } from "@tanstack/react-query";
import { providersApi } from "@/lib/api";
import JsonEditor from "@/components/JsonEditor";
import { Label } from "@/components/ui/label";
import {
  opencodeProviderPresets,
  type OpenCodeProviderPreset,
} from "@/config/opencodeProviderPresets";
import { parseOmoOtherFieldsObject } from "@/types/omo";
import type { ProviderCategory } from "@/types";
import { OmoFormFields } from "../OmoFormFields";
import { OpenCodeFormFields } from "../OpenCodeFormFields";
import { OPENCODE_DEFAULT_CONFIG } from "../helpers/opencodeFormUtils";
import {
  useApiKeyLink,
  useOmoDraftState,
  useOmoModelSource,
  useOpencodeFormState,
} from "../hooks";
import {
  categoryOf,
  JsonSettingsEditor,
  presetFormValues,
  ProviderKeyField,
  stringField,
  useProviderKeyGuard,
  validateProviderKey,
} from "./shared";
import {
  defineStrategy,
  type StrategyContext,
  type StrategyViewProps,
} from "./types";

const isOmo = (category: ProviderCategory | undefined) =>
  category === "omo" || category === "omo-slim";

const OPENCODE_CONFIG_PLACEHOLDER = `{
  "npm": "@ai-sdk/openai-compatible",
  "options": {
    "baseURL": "https://your-api-endpoint.com",
    "apiKey": "your-api-key-here"
  },
  "models": {}
}`;

function useOpencodeState(ctx: StrategyContext) {
  const { form, initialData, category, providerId, isEditMode } = ctx;
  const isAnyOmoCategory = isOmo(category);

  const omoSource = useOmoModelSource({
    isOmoCategory: isAnyOmoCategory,
    providerId,
  });

  const { data: liveIds = [], isLoading: isLiveIdsLoading } = useQuery({
    queryKey: ["opencodeLiveProviderIds"],
    queryFn: () => providersApi.getOpenCodeLiveProviderIds(),
    enabled: !isAnyOmoCategory,
  });

  const opencodeForm = useOpencodeFormState({
    initialData,
    appId: "opencode",
    providerId,
    onSettingsConfigChange: (config) => form.setValue("settingsConfig", config),
    getSettingsConfig: () => form.getValues("settingsConfig"),
  });

  const initialOmoSettings = isOmo(initialData?.category)
    ? initialData?.settingsConfig
    : undefined;

  const omoDraft = useOmoDraftState({
    initialOmoSettings,
    isEditMode,
    appId: "opencode",
    category,
  });

  const keyGuard = useProviderKeyGuard({
    ctx,
    existingKeys: omoSource.existingOpencodeKeys,
    liveIds,
    isLiveIdsLoading,
    active: !isAnyOmoCategory,
  });

  const apiKeyLink = useApiKeyLink({
    appId: "opencode",
    category,
    selectedPresetId: ctx.selectedPresetId,
    presetEntries: ctx.presetEntries,
    formWebsiteUrl: form.watch("websiteUrl") || "",
  });

  return {
    isAnyOmoCategory,
    omoSource,
    opencodeForm,
    omoDraft,
    keyGuard,
    apiKeyLink,
  };
}

type OpencodeState = ReturnType<typeof useOpencodeState>;

function OpencodeKeyField({ state }: StrategyViewProps<OpencodeState>) {
  if (state.isAnyOmoCategory) return null;
  return (
    <ProviderKeyField
      id="opencode-key"
      ns="opencode"
      value={state.opencodeForm.opencodeProviderKey}
      onChange={state.opencodeForm.setOpencodeProviderKey}
      guard={state.keyGuard}
    />
  );
}

function OpencodeFields({ state, ctx }: StrategyViewProps<OpencodeState>) {
  const { category, isDarkMode, t } = ctx;
  const { opencodeForm, omoDraft, omoSource, apiKeyLink } = state;

  if (state.isAnyOmoCategory) {
    return (
      <>
        <OmoFormFields
          modelOptions={omoSource.omoModelOptions}
          modelVariantsMap={omoSource.omoModelVariantsMap}
          presetMetaMap={omoSource.omoPresetMetaMap}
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
    );
  }

  return (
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
      <JsonSettingsEditor ctx={ctx} placeholder={OPENCODE_CONFIG_PLACEHOLDER} />
    </>
  );
}

export const opencodeStrategy = defineStrategy<OpencodeState>({
  kind: "form",
  appId: "opencode",
  presets: opencodeProviderPresets,
  presetCategory: categoryOf,
  defaultSettings: OPENCODE_DEFAULT_CONFIG,
  showPricingConfig: false,
  useAppState: useOpencodeState,

  resetToCustom(state) {
    state.opencodeForm.resetOpencodeState();
    state.omoDraft.resetOmoDraftState();
  },

  applyPreset(rawPreset, state, _ctx, t) {
    const preset = rawPreset as OpenCodeProviderPreset;
    if (isOmo(preset.category)) {
      state.omoDraft.resetOmoDraftState();
      return {
        values: {
          ...presetFormValues(preset, {}, t),
          name: preset.category === "omo" ? "OMO" : "OMO Slim",
        },
      };
    }
    state.opencodeForm.resetOpencodeState(preset.settingsConfig);
    return { values: presetFormValues(preset, preset.settingsConfig, t) };
  },

  validate(state, ctx) {
    const { t } = ctx;
    if (!state.isAnyOmoCategory) {
      // providerKey 是主键 ID，空或格式不合法都属于完整性约束，保留硬拒绝
      const error = validateProviderKey(
        state.opencodeForm.opencodeProviderKey,
        state.keyGuard,
        "opencode",
        t,
      );
      if (error) return { error };
      return Object.keys(state.opencodeForm.opencodeModels).length === 0
        ? { issues: [t("opencode.modelsRequired")] }
        : {};
    }

    // OMO Other Fields JSON：B 类（格式错了保存下去数据就坏了）
    if (state.omoDraft.omoOtherFieldsStr.trim()) {
      try {
        if (!parseOmoOtherFieldsObject(state.omoDraft.omoOtherFieldsStr)) {
          return {
            error: t("omo.jsonMustBeObject", {
              field: t("omo.otherFields"),
            }),
          };
        }
      } catch {
        return { error: t("omo.invalidJson") };
      }
    }
    return {};
  },

  buildSettingsConfig(state, ctx, values) {
    if (!state.isAnyOmoCategory) return values.settingsConfig.trim();
    const { omoDraft } = state;
    const omoConfig: Record<string, unknown> = {};
    if (Object.keys(omoDraft.omoAgents).length > 0) {
      omoConfig.agents = omoDraft.omoAgents;
    }
    if (
      ctx.category === "omo" &&
      Object.keys(omoDraft.omoCategories).length > 0
    ) {
      omoConfig.categories = omoDraft.omoCategories;
    }
    if (omoDraft.omoOtherFieldsStr.trim()) {
      // 格式已在 validate 中验证过，此处可以安全解析
      const otherFields = parseOmoOtherFieldsObject(omoDraft.omoOtherFieldsStr);
      if (otherFields) {
        omoConfig.otherFields = otherFields;
      }
    }
    return JSON.stringify(omoConfig);
  },

  payloadExtras(state, ctx) {
    if (!state.isAnyOmoCategory) {
      return { providerKey: state.opencodeForm.opencodeProviderKey };
    }
    const prefix = ctx.category === "omo" ? "omo" : "omo-slim";
    return {
      providerKey: ctx.isEditMode
        ? undefined
        : `${prefix}-${crypto.randomUUID().slice(0, 8)}`,
      presetCategory: ctx.category,
    };
  },

  KeyField: OpencodeKeyField,
  Fields: OpencodeFields,

  configEndpoints: (settingsConfig) => {
    const options = settingsConfig.options;
    return options && typeof options === "object"
      ? stringField(options as Record<string, unknown>, "baseURL")
      : [];
  },
});
