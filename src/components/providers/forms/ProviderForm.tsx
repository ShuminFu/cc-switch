import { useEffect, useMemo, useState, useCallback } from "react";
import { useForm } from "react-hook-form";
import { useDirtyGuard } from "@/hooks/useDirtyGuard";
import { zodResolver } from "@hookform/resolvers/zod";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Form, FormField, FormItem, FormMessage } from "@/components/ui/form";
import {
  createProviderSchema,
  type ProviderFormData,
} from "@/lib/schemas/provider";
import {
  buildLocalProxyRequestOverrides,
  formatRequestOverrideObject,
} from "@/lib/requestOverrides";
import { settingsApi, type AppId } from "@/lib/api";
import { useDarkMode } from "@/hooks/useDarkMode";
import type {
  ProviderCategory,
  ProviderMeta,
  CodexChatReasoning,
  PromptCacheRoutingMode,
  ClaudeApiKeyField,
} from "@/types";
import { type ProviderPreset } from "@/config/claudeProviderPresets";
import { type CodexProviderPreset } from "@/config/codexProviderPresets";
import { type GeminiProviderPreset } from "@/config/geminiProviderPresets";
import { type OpenCodeProviderPreset } from "@/config/opencodeProviderPresets";
import {
  type OpenClawProviderPreset,
  type OpenClawSuggestedDefaults,
} from "@/config/openclawProviderPresets";
import { type HermesProviderPreset } from "@/config/hermesProviderPresets";
import type { UniversalProviderPreset } from "@/config/universalProviderPresets";
import {
  codexApiFormatFromWireApi,
  extractCodexWireApi,
} from "@/utils/providerConfigUtils";
import { getCodexCustomTemplate } from "@/config/codexTemplates";
import { ProviderPresetSelector } from "./ProviderPresetSelector";
import { ProviderKeyField } from "./ProviderKeyField";
import { useProviderFormSubmit } from "./sections/useProviderFormSubmit";
import { AdditiveAppsSection } from "./sections/AdditiveAppsSection";
import { ClaudeSection } from "./sections/ClaudeSection";
import { CodexSection } from "./sections/CodexSection";
import { GeminiSection } from "./sections/GeminiSection";
import { useClaudeFormSection } from "./sections/useClaudeFormSection";
import { useCodexFormSection } from "./sections/useCodexFormSection";
import { useGeminiFormSection } from "./sections/useGeminiFormSection";
import { useAdditiveAppsState } from "./sections/useAdditiveAppsState";
import { BasicFormFields } from "./BasicFormFields";
import { ClaudeDesktopProviderForm } from "./ClaudeDesktopProviderForm";
import { GrokBuildProviderForm } from "./GrokBuildProviderForm";
import { defaultSettingsConfigFor, formAdapters } from "./adapters";
import {
  claudePresetFormValues,
  codexPresetFormValues,
  geminiPresetFormValues,
  hermesPresetFormValues,
  openclawPresetFormValues,
  opencodePresetFormValues,
} from "./adapters/presetValues";
export { normalizeCodexCatalogModelsForSave } from "./adapters";
import {
  ProviderAdvancedConfig,
  type PricingModelSourceOption,
} from "./ProviderAdvancedConfig";
import {
  useProviderCategory,
  useApiKeyState,
  useApiKeyLink,
  useTemplateValues,
  useCommonConfigSnippet,
  useSpeedTestEndpoints,
} from "./hooks";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { useSettingsQuery } from "@/lib/query";
import { normalizePricingSource } from "./helpers/opencodeFormUtils";
import { queryKeys } from "@/lib/query/keys";
import { getObject } from "@/utils/objectPath";

type PresetEntry = {
  id: string;
  preset:
    | ProviderPreset
    | CodexProviderPreset
    | GeminiProviderPreset
    | OpenCodeProviderPreset
    | OpenClawProviderPreset
    | HermesProviderPreset;
};

type LocalProxyRequestOverridesBuildResult = ReturnType<
  typeof buildLocalProxyRequestOverrides
>;

export interface ProviderFormProps {
  appId: AppId;
  providerId?: string;
  submitLabel: string;
  onSubmit: (values: ProviderFormValues) => Promise<void> | void;
  onCancel: () => void;
  onUniversalPresetSelect?: (preset: UniversalProviderPreset) => void;
  onManageUniversalProviders?: () => void;
  onSubmittingChange?: (isSubmitting: boolean) => void;
  initialData?: {
    name?: string;
    websiteUrl?: string;
    notes?: string;
    settingsConfig?: Record<string, unknown>;
    category?: ProviderCategory;
    meta?: ProviderMeta;
    icon?: string;
    iconColor?: string;
  };
  showButtons?: boolean;
  isProxyTakeover?: boolean;
}

export function ProviderForm(props: ProviderFormProps) {
  if (props.appId === "claude-desktop") {
    return <ClaudeDesktopProviderForm {...props} />;
  }
  if (props.appId === "grokbuild") {
    return <GrokBuildProviderForm {...props} />;
  }

  return <ProviderFormFull {...props} />;
}

function ProviderFormFull({
  appId,
  providerId,
  submitLabel,
  onSubmit,
  onCancel,
  onUniversalPresetSelect,
  onManageUniversalProviders,
  onSubmittingChange,
  initialData,
  showButtons = true,
  isProxyTakeover = false,
}: ProviderFormProps) {
  if (appId === "claude-desktop") {
    throw new Error("ProviderFormFull should not receive claude-desktop");
  }

  const { t } = useTranslation();
  const providerSchema = useMemo(() => createProviderSchema(t), [t]);
  const isEditMode = Boolean(initialData);
  const queryClient = useQueryClient();
  const { data: settingsData } = useSettingsQuery();
  const showCommonConfigNotice =
    settingsData != null && settingsData.commonConfigConfirmed !== true;
  const isDarkMode = useDarkMode();

  const handleCommonConfigConfirm = async () => {
    try {
      if (settingsData) {
        const { webdavSync: _, ...rest } = settingsData;
        await settingsApi.save({ ...rest, commonConfigConfirmed: true });
        await queryClient.invalidateQueries({ queryKey: queryKeys.settings });
      }
    } catch (error) {
      console.error("Failed to save commonConfigConfirmed:", error);
    }
  };

  const [selectedPresetId, setSelectedPresetId] = useState<string | null>(
    initialData ? null : "custom",
  );
  const [activePreset, setActivePreset] = useState<{
    id: string;
    category?: ProviderCategory;
    isPartner?: boolean;
    partnerPromotionKey?: string;
    suggestedDefaults?: OpenClawSuggestedDefaults;
  } | null>(null);
  const [isEndpointModalOpen, setIsEndpointModalOpen] = useState(false);
  const [isCodexEndpointModalOpen, setIsCodexEndpointModalOpen] =
    useState(false);

  const [draftCustomEndpoints, setDraftCustomEndpoints] = useState<string[]>(
    () => {
      if (initialData) return [];
      return [];
    },
  );
  const [endpointAutoSelect, setEndpointAutoSelect] = useState<boolean>(
    () => initialData?.meta?.endpointAutoSelect ?? true,
  );
  const supportsFullUrl = appId === "claude" || appId === "codex";
  const [localIsFullUrl, setLocalIsFullUrl] = useState<boolean>(() => {
    if (!supportsFullUrl) return false;
    return initialData?.meta?.isFullUrl ?? false;
  });

  const [pricingConfig, setPricingConfig] = useState<{
    enabled: boolean;
    costMultiplier?: string;
    pricingModelSource: PricingModelSourceOption;
  }>(() => ({
    enabled:
      initialData?.meta?.costMultiplier !== undefined ||
      initialData?.meta?.pricingModelSource !== undefined,
    costMultiplier: initialData?.meta?.costMultiplier,
    pricingModelSource: normalizePricingSource(
      initialData?.meta?.pricingModelSource,
    ),
  }));

  const { category } = useProviderCategory({
    appId,
    selectedPresetId,
    isEditMode,
    initialCategory: initialData?.category,
  });
  const isOmoCategory = appId === "opencode" && category === "omo";
  const isOmoSlimCategory = appId === "opencode" && category === "omo-slim";
  const isAnyOmoCategory = isOmoCategory || isOmoSlimCategory;

  useEffect(() => {
    setSelectedPresetId(initialData ? null : "custom");
    setActivePreset(null);

    if (!initialData) {
      setDraftCustomEndpoints([]);
    }
    setEndpointAutoSelect(initialData?.meta?.endpointAutoSelect ?? true);
    setLocalIsFullUrl(
      supportsFullUrl ? (initialData?.meta?.isFullUrl ?? false) : false,
    );
    setPricingConfig({
      enabled:
        initialData?.meta?.costMultiplier !== undefined ||
        initialData?.meta?.pricingModelSource !== undefined,
      costMultiplier: initialData?.meta?.costMultiplier,
      pricingModelSource: normalizePricingSource(
        initialData?.meta?.pricingModelSource,
      ),
    });
    setCodexChatReasoning(initialData?.meta?.codexChatReasoning ?? {});
    setPromptCacheRouting(initialData?.meta?.promptCacheRouting ?? "auto");
    setCustomUserAgent(initialData?.meta?.customUserAgent ?? "");
    setLocalProxyHeadersOverride(
      formatRequestOverrideObject(
        initialData?.meta?.localProxyRequestOverrides?.headers,
      ),
    );
    setLocalProxyBodyOverride(
      formatRequestOverrideObject(
        initialData?.meta?.localProxyRequestOverrides?.body,
      ),
    );
  }, [appId, initialData, supportsFullUrl]);

  const defaultValues: ProviderFormData = useMemo(
    () => ({
      name: initialData?.name ?? "",
      websiteUrl: initialData?.websiteUrl ?? "",
      notes: initialData?.notes ?? "",
      settingsConfig: initialData?.settingsConfig
        ? JSON.stringify(initialData.settingsConfig, null, 2)
        : defaultSettingsConfigFor(appId),
      icon: initialData?.icon ?? "",
      iconColor: initialData?.iconColor ?? "",
    }),
    [initialData, appId],
  );

  const form = useForm<ProviderFormData>({
    resolver: zodResolver(providerSchema),
    defaultValues,
    mode: "onSubmit",
  });
  const { isSubmitting, isDirty } = form.formState;
  // 未保存修改检测（CCS-123）：仅覆盖 react-hook-form 注册的字段
  useDirtyGuard(isDirty && !isSubmitting);

  const handleSettingsConfigChange = useCallback(
    (config: string) => {
      form.setValue("settingsConfig", config);
    },
    [form],
  );

  const [localApiKeyField, setLocalApiKeyField] = useState<ClaudeApiKeyField>(
    () => {
      if (appId !== "claude") return "ANTHROPIC_AUTH_TOKEN";
      if (initialData?.meta?.apiKeyField) return initialData.meta.apiKeyField;
      // Infer from existing config env
      const env = (initialData?.settingsConfig as Record<string, unknown>)
        ?.env as Record<string, unknown> | undefined;
      if (env?.ANTHROPIC_API_KEY !== undefined) return "ANTHROPIC_API_KEY";
      return "ANTHROPIC_AUTH_TOKEN";
    },
  );

  // 软校验：收集"业务约束"类问题（空值/缺项），由用户决定是否仍要保存
  const [softIssues, setSoftIssues] = useState<string[] | null>(null);
  const [pendingFormValues, setPendingFormValues] =
    useState<ProviderFormData | null>(null);
  const [
    pendingLocalProxyRequestOverridesResult,
    setPendingLocalProxyRequestOverridesResult,
  ] = useState<LocalProxyRequestOverridesBuildResult | null>(null);
  // 确认框走的提交路径绕过了 react-hook-form 的 isSubmitting，单独追踪
  const [isConfirmSubmitting, setIsConfirmSubmitting] = useState(false);

  useEffect(() => {
    onSubmittingChange?.(isSubmitting || isConfirmSubmitting);
  }, [isSubmitting, isConfirmSubmitting, onSubmittingChange]);

  const {
    apiKey,
    handleApiKeyChange,
    showApiKey: shouldShowApiKey,
  } = useApiKeyState({
    initialConfig: form.getValues("settingsConfig"),
    onConfigChange: handleSettingsConfigChange,
    selectedPresetId,
    category,
    appType: appId,
    apiKeyField: appId === "claude" ? localApiKeyField : undefined,
  });

  const claude = useClaudeFormSection({
    appId,
    initialData,
    category,
    form,
    handleSettingsConfigChange,
    localApiKeyField,
    setLocalApiKeyField,
  });

  const [codexChatReasoning, setCodexChatReasoning] =
    useState<CodexChatReasoning>(
      () => initialData?.meta?.codexChatReasoning ?? {},
    );
  const [promptCacheRouting, setPromptCacheRouting] =
    useState<PromptCacheRoutingMode>(
      () => initialData?.meta?.promptCacheRouting ?? "auto",
    );
  const [customUserAgent, setCustomUserAgent] = useState<string>(
    () => initialData?.meta?.customUserAgent ?? "",
  );
  const [localProxyHeadersOverride, setLocalProxyHeadersOverride] =
    useState<string>(() =>
      formatRequestOverrideObject(
        initialData?.meta?.localProxyRequestOverrides?.headers,
      ),
    );
  const [localProxyBodyOverride, setLocalProxyBodyOverride] = useState<string>(
    () =>
      formatRequestOverrideObject(
        initialData?.meta?.localProxyRequestOverrides?.body,
      ),
  );

  const codex = useCodexFormSection({
    appId,
    initialData,
    selectedPresetId,
    setCodexChatReasoning,
    setPromptCacheRouting,
  });

  useEffect(() => {
    form.reset(defaultValues);
  }, [defaultValues, form]);

  const presetCategoryLabels: Record<string, string> = useMemo(
    () => ({
      official: t("providerForm.categoryOfficial"),
      cn_official: t("providerForm.categoryCnOfficial"),
      aggregator: t("providerForm.categoryAggregation"),
      third_party: t("providerForm.categoryThirdParty"),
      omo: "OMO",
    }),
    [t],
  );

  const presetEntries = useMemo((): PresetEntry[] => {
    switch (appId) {
      case "codex":
        return formAdapters.codex.presetEntries();
      case "gemini":
        return formAdapters.gemini.presetEntries();
      case "opencode":
        return formAdapters.opencode.presetEntries();
      case "openclaw":
        return formAdapters.openclaw.presetEntries();
      case "hermes":
        return formAdapters.hermes.presetEntries();
      default:
        return formAdapters.claude.presetEntries();
    }
  }, [appId]);

  const {
    templateValues,
    templateValueEntries,
    selectedPreset: templatePreset,
    handleTemplateValueChange,
    validateTemplateValues,
  } = useTemplateValues({
    selectedPresetId: appId === "claude" ? selectedPresetId : null,
    presetEntries: appId === "claude" ? presetEntries : [],
    settingsConfig: form.getValues("settingsConfig"),
    onConfigChange: handleSettingsConfigChange,
  });

  const {
    useCommonConfig,
    commonConfigSnippet,
    commonConfigError,
    handleCommonConfigToggle,
    handleCommonConfigSnippetChange,
    isExtracting: isClaudeExtracting,
    handleExtract: handleClaudeExtract,
  } = useCommonConfigSnippet({
    settingsConfig: form.getValues("settingsConfig"),
    onConfigChange: handleSettingsConfigChange,
    initialData: appId === "claude" ? initialData : undefined,
    initialEnabled:
      appId === "claude" ? initialData?.meta?.commonConfigEnabled : undefined,
    selectedPresetId: selectedPresetId ?? undefined,
    enabled: appId === "claude",
  });

  const gemini = useGeminiFormSection({
    appId,
    initialData,
    selectedPresetId,
    form,
  });

  const additive = useAdditiveAppsState({
    appId,
    providerId,
    initialData,
    isEditMode,
    isAnyOmoCategory,
    category,
    form,
  });

  const [isCommonConfigModalOpen, setIsCommonConfigModalOpen] = useState(false);

  const shouldApplyLocalProxyRequestOverrides =
    (appId === "claude" || appId === "codex") && category !== "official";

  const { handleSubmit, performSubmit } = useProviderFormSubmit({
    activePreset,
    additive,
    apiKey,
    appId,
    category,
    claude,
    codex,
    codexChatReasoning,
    customUserAgent,
    draftCustomEndpoints,
    endpointAutoSelect,
    gemini,
    initialData,
    isAnyOmoCategory,
    isEditMode,
    localApiKeyField,
    localIsFullUrl,
    localProxyBodyOverride,
    localProxyHeadersOverride,
    onSubmit,
    pricingConfig,
    promptCacheRouting,
    setPendingFormValues,
    setPendingLocalProxyRequestOverridesResult,
    setSoftIssues,
    shouldApplyLocalProxyRequestOverrides,
    supportsFullUrl,
    templatePreset,
    templateValueEntries,
    useCommonConfig,
    validateTemplateValues,
  });

  const shouldShowSpeedTest =
    category !== "official" && category !== "cloud_provider";

  // API Key link / partner info of the selected preset (active app only)
  const apiKeyLink = useApiKeyLink({
    appId,
    category,
    selectedPresetId,
    presetEntries,
    formWebsiteUrl: form.watch("websiteUrl") || "",
  });

  // 使用端点测速候选 hook
  const speedTestEndpoints = useSpeedTestEndpoints({
    appId,
    selectedPresetId,
    presetEntries,
    baseUrl: claude.baseUrl,
    codexBaseUrl: codex.codexBaseUrl,
    initialData,
  });

  const handlePresetChange = (value: string) => {
    setSelectedPresetId(value);
    if (value === "custom") {
      setActivePreset(null);
      form.reset(defaultValues);

      if (appId === "codex") {
        const template = getCodexCustomTemplate();
        codex.resetCodexConfig(template.auth, template.config);
        setCodexChatReasoning({});
        setPromptCacheRouting("auto");
        codex.setLocalCodexApiFormat(
          codexApiFormatFromWireApi(extractCodexWireApi(template.config)) ??
            "openai_responses",
        );
      }
      if (appId === "gemini") {
        gemini.resetGeminiConfig({}, {});
      }
      if (appId === "opencode") {
        additive.opencodeForm.resetOpencodeState();
        additive.omoDraft.resetOmoDraftState();
      }
      // OpenClaw 自定义模式：重置为空配置
      if (appId === "openclaw") {
        additive.openclawForm.resetOpenclawState();
      }
      if (appId === "hermes") {
        additive.hermesForm.resetHermesState();
      }
      return;
    }

    const entry = presetEntries.find((item) => item.id === value);
    if (!entry) {
      return;
    }

    setActivePreset({
      id: value,
      category: entry.preset.category,
      isPartner: entry.preset.isPartner,
      partnerPromotionKey: entry.preset.partnerPromotionKey,
    });

    if (appId === "codex") {
      const preset = entry.preset as CodexProviderPreset;
      const auth = preset.auth ?? {};
      const config = preset.config ?? "";

      codex.resetCodexConfig(auth, config, preset.modelCatalog ?? []);
      setCodexChatReasoning(preset.codexChatReasoning ?? {});
      setPromptCacheRouting(preset.promptCacheRouting ?? "auto");
      codex.setLocalCodexApiFormat(
        preset.apiFormat ??
          codexApiFormatFromWireApi(extractCodexWireApi(config)) ??
          "openai_responses",
      );

      form.reset(codexPresetFormValues(preset, t));
      return;
    }

    if (appId === "gemini") {
      const preset = entry.preset as GeminiProviderPreset;
      const env = getObject(preset.settingsConfig, "env");
      const config = getObject(preset.settingsConfig, "config");

      gemini.resetGeminiConfig(env, config);

      form.reset(geminiPresetFormValues(preset, t));
      return;
    }

    if (appId === "opencode") {
      const preset = entry.preset as OpenCodeProviderPreset;
      const config = preset.settingsConfig;

      if (preset.category === "omo" || preset.category === "omo-slim") {
        additive.omoDraft.resetOmoDraftState();
      } else {
        additive.opencodeForm.resetOpencodeState(config);
      }
      form.reset(opencodePresetFormValues(preset, t));
      return;
    }

    // OpenClaw preset handling
    if (appId === "openclaw") {
      const preset = entry.preset as OpenClawProviderPreset;
      const config = preset.settingsConfig;

      // Update activePreset with suggestedDefaults for OpenClaw
      setActivePreset({
        id: value,
        category: preset.category,
        isPartner: preset.isPartner,
        partnerPromotionKey: preset.partnerPromotionKey,
        suggestedDefaults: preset.suggestedDefaults,
      });

      additive.openclawForm.resetOpenclawState(config);
      form.reset(openclawPresetFormValues(preset, t));
      return;
    }

    // Hermes preset handling
    if (appId === "hermes") {
      const preset = entry.preset as HermesProviderPreset;
      const config = preset.settingsConfig;

      additive.hermesForm.resetHermesState(config);
      form.reset(hermesPresetFormValues(preset, t));
      return;
    }

    const preset = entry.preset as ProviderPreset;

    if (preset.apiFormat) {
      claude.setLocalApiFormat(preset.apiFormat);
    } else {
      claude.setLocalApiFormat("anthropic");
    }

    setLocalApiKeyField(preset.apiKeyField ?? "ANTHROPIC_AUTH_TOKEN");
    setLocalIsFullUrl(false);
    form.reset(claudePresetFormValues(preset, t));
  };

  // Provider key input of the additive apps (OpenCode / OpenClaw / Hermes)
  const additiveKeyField =
    appId === "opencode" && !isAnyOmoCategory
      ? {
          id: "opencode-key",
          i18nPrefix: "opencode.",
          value: additive.opencodeForm.opencodeProviderKey,
          onChange: additive.opencodeForm.setOpencodeProviderKey,
        }
      : appId === "openclaw"
        ? {
            id: "openclaw-key",
            i18nPrefix: "openclaw.",
            value: additive.openclawForm.openclawProviderKey,
            onChange: additive.openclawForm.setOpenclawProviderKey,
          }
        : appId === "hermes"
          ? {
              id: "hermes-key",
              i18nPrefix: "hermes.form.",
              value: additive.hermesForm.hermesProviderKey,
              onChange: additive.hermesForm.setHermesProviderKey,
            }
          : null;

  const settingsConfigErrorField = (
    <FormField
      control={form.control}
      name="settingsConfig"
      render={() => (
        <FormItem className="space-y-0">
          <FormMessage />
        </FormItem>
      )}
    />
  );

  return (
    <>
      <Form {...form}>
        <form
          id="provider-form"
          onSubmit={form.handleSubmit(handleSubmit)}
          className="space-y-6 glass rounded-xl p-6 border border-white/10"
        >
          {!initialData && (
            <ProviderPresetSelector
              selectedPresetId={selectedPresetId}
              presetEntries={presetEntries}
              presetCategoryLabels={presetCategoryLabels}
              onPresetChange={handlePresetChange}
              onUniversalPresetSelect={onUniversalPresetSelect}
              onManageUniversalProviders={onManageUniversalProviders}
              category={category}
            />
          )}

          <BasicFormFields
            form={form}
            beforeNameSlot={
              additiveKeyField ? (
                <ProviderKeyField
                  {...additiveKeyField}
                  isLocked={additive.isProviderKeyLocked}
                  isLockStateLoading={additive.isProviderKeyLockStateLoading}
                  existingKeys={additive.additiveExistingProviderKeys}
                />
              ) : undefined
            }
          />

          <ClaudeSection
            apiKey={apiKey}
            apiKeyLink={apiKeyLink}
            appId={appId}
            category={category}
            claude={claude}
            commonConfigError={commonConfigError}
            commonConfigSnippet={commonConfigSnippet}
            customUserAgent={customUserAgent}
            endpointAutoSelect={endpointAutoSelect}
            form={form}
            handleApiKeyChange={handleApiKeyChange}
            handleClaudeExtract={handleClaudeExtract}
            handleCommonConfigSnippetChange={handleCommonConfigSnippetChange}
            handleCommonConfigToggle={handleCommonConfigToggle}
            handleTemplateValueChange={handleTemplateValueChange}
            initialData={initialData}
            isClaudeExtracting={isClaudeExtracting}
            isCommonConfigModalOpen={isCommonConfigModalOpen}
            isEditMode={isEditMode}
            isEndpointModalOpen={isEndpointModalOpen}
            localApiKeyField={localApiKeyField}
            localIsFullUrl={localIsFullUrl}
            localProxyBodyOverride={localProxyBodyOverride}
            localProxyHeadersOverride={localProxyHeadersOverride}
            providerId={providerId}
            setCustomUserAgent={setCustomUserAgent}
            setDraftCustomEndpoints={setDraftCustomEndpoints}
            setEndpointAutoSelect={setEndpointAutoSelect}
            setIsCommonConfigModalOpen={setIsCommonConfigModalOpen}
            setIsEndpointModalOpen={setIsEndpointModalOpen}
            setLocalIsFullUrl={setLocalIsFullUrl}
            setLocalProxyBodyOverride={setLocalProxyBodyOverride}
            setLocalProxyHeadersOverride={setLocalProxyHeadersOverride}
            settingsConfigErrorField={settingsConfigErrorField}
            shouldShowApiKey={shouldShowApiKey}
            shouldShowSpeedTest={shouldShowSpeedTest}
            speedTestEndpoints={speedTestEndpoints}
            templatePreset={templatePreset}
            templateValueEntries={templateValueEntries}
            templateValues={templateValues}
            useCommonConfig={useCommonConfig}
          />
          <CodexSection
            apiKeyLink={apiKeyLink}
            appId={appId}
            category={category}
            codex={codex}
            codexChatReasoning={codexChatReasoning}
            customUserAgent={customUserAgent}
            endpointAutoSelect={endpointAutoSelect}
            form={form}
            isCodexEndpointModalOpen={isCodexEndpointModalOpen}
            isEditMode={isEditMode}
            isProxyTakeover={isProxyTakeover}
            localIsFullUrl={localIsFullUrl}
            localProxyBodyOverride={localProxyBodyOverride}
            localProxyHeadersOverride={localProxyHeadersOverride}
            promptCacheRouting={promptCacheRouting}
            providerId={providerId}
            setCodexChatReasoning={setCodexChatReasoning}
            setCustomUserAgent={setCustomUserAgent}
            setDraftCustomEndpoints={setDraftCustomEndpoints}
            setEndpointAutoSelect={setEndpointAutoSelect}
            setIsCodexEndpointModalOpen={setIsCodexEndpointModalOpen}
            setLocalIsFullUrl={setLocalIsFullUrl}
            setLocalProxyBodyOverride={setLocalProxyBodyOverride}
            setLocalProxyHeadersOverride={setLocalProxyHeadersOverride}
            setPromptCacheRouting={setPromptCacheRouting}
            settingsConfigErrorField={settingsConfigErrorField}
            shouldShowSpeedTest={shouldShowSpeedTest}
            speedTestEndpoints={speedTestEndpoints}
          />
          <GeminiSection
            apiKeyLink={apiKeyLink}
            appId={appId}
            category={category}
            endpointAutoSelect={endpointAutoSelect}
            form={form}
            gemini={gemini}
            isEditMode={isEditMode}
            isEndpointModalOpen={isEndpointModalOpen}
            providerId={providerId}
            setDraftCustomEndpoints={setDraftCustomEndpoints}
            setEndpointAutoSelect={setEndpointAutoSelect}
            setIsEndpointModalOpen={setIsEndpointModalOpen}
            settingsConfigErrorField={settingsConfigErrorField}
            shouldShowApiKey={shouldShowApiKey}
            shouldShowSpeedTest={shouldShowSpeedTest}
            speedTestEndpoints={speedTestEndpoints}
          />
          <AdditiveAppsSection
            additive={additive}
            apiKeyLink={apiKeyLink}
            appId={appId}
            category={category}
            form={form}
            isAnyOmoCategory={isAnyOmoCategory}
            isDarkMode={isDarkMode}
            settingsConfigErrorField={settingsConfigErrorField}
          />

          {!isAnyOmoCategory &&
            appId !== "opencode" &&
            appId !== "openclaw" &&
            appId !== "hermes" && (
              <ProviderAdvancedConfig
                pricingConfig={pricingConfig}
                onPricingConfigChange={setPricingConfig}
              />
            )}

          {showButtons && (
            <div className="flex justify-end gap-2">
              <Button variant="outline" type="button" onClick={onCancel}>
                {t("common.cancel")}
              </Button>
              <Button
                type="submit"
                disabled={isSubmitting || isConfirmSubmitting}
              >
                {submitLabel}
              </Button>
            </div>
          )}
        </form>
      </Form>

      <ConfirmDialog
        isOpen={showCommonConfigNotice}
        variant="info"
        title={t("confirm.commonConfig.title")}
        message={t("confirm.commonConfig.message")}
        confirmText={t("confirm.commonConfig.confirm")}
        onConfirm={() => void handleCommonConfigConfirm()}
        onCancel={() => void handleCommonConfigConfirm()}
      />

      <ConfirmDialog
        isOpen={softIssues !== null && softIssues.length > 0}
        variant="info"
        title={t("providerForm.softValidation.title")}
        message={
          (softIssues ?? []).map((issue) => `• ${issue}`).join("\n") +
          "\n\n" +
          t("providerForm.softValidation.hint")
        }
        confirmText={t("providerForm.softValidation.saveAnyway")}
        cancelText={t("common.cancel")}
        onConfirm={async () => {
          if (isConfirmSubmitting) return;
          const values = pendingFormValues;
          const overridesResult = pendingLocalProxyRequestOverridesResult;
          if (!values || !overridesResult) {
            setSoftIssues(null);
            setPendingFormValues(null);
            setPendingLocalProxyRequestOverridesResult(null);
            return;
          }
          setIsConfirmSubmitting(true);
          try {
            await performSubmit(values, overridesResult);
            setSoftIssues(null);
            setPendingFormValues(null);
            setPendingLocalProxyRequestOverridesResult(null);
          } catch (error) {
            console.error("[ProviderForm] soft-confirm submit failed:", error);
            // 保留确认框和 pending values，让用户可以重试或取消
          } finally {
            setIsConfirmSubmitting(false);
          }
        }}
        onCancel={() => {
          if (isConfirmSubmitting) return;
          setSoftIssues(null);
          setPendingFormValues(null);
          setPendingLocalProxyRequestOverridesResult(null);
        }}
      />
    </>
  );
}

export type ProviderFormValues = ProviderFormData & {
  presetId?: string;
  presetCategory?: ProviderCategory;
  isPartner?: boolean;
  meta?: ProviderMeta;
  providerKey?: string; // OpenCode/OpenClaw: user-defined provider key
  suggestedDefaults?: OpenClawSuggestedDefaults; // OpenClaw: suggested default model configuration
};
