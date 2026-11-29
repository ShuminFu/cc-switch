import { useEffect, useMemo, useState, useCallback } from "react";
import { useForm } from "react-hook-form";
import { useDirtyGuard } from "@/hooks/useDirtyGuard";
import { zodResolver } from "@hookform/resolvers/zod";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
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
  rebaseOpenClawSuggestedDefaults,
  type OpenClawProviderPreset,
  type OpenClawSuggestedDefaults,
} from "@/config/openclawProviderPresets";
import { type HermesProviderPreset } from "@/config/hermesProviderPresets";
import { OpenCodeFormFields } from "./OpenCodeFormFields";
import { OpenClawFormFields } from "./OpenClawFormFields";
import { HermesFormFields } from "./HermesFormFields";
import type { UniversalProviderPreset } from "@/config/universalProviderPresets";
import { hasApiKeyField } from "@/utils/providerConfigUtils";
import { mergeProviderMeta } from "@/utils/providerMetaUtils";
import {
  codexApiFormatFromWireApi,
  extractCodexWireApi,
} from "@/utils/providerConfigUtils";
import { isNonNegativeDecimalString } from "@/types/usage";
import { getCodexCustomTemplate } from "@/config/codexTemplates";
import CodexConfigEditor from "./CodexConfigEditor";
import { CommonConfigEditor } from "./CommonConfigEditor";
import GeminiConfigEditor from "./GeminiConfigEditor";
import JsonEditor from "@/components/JsonEditor";
import { Label } from "@/components/ui/label";
import { ProviderPresetSelector } from "./ProviderPresetSelector";
import { ProviderKeyField } from "./ProviderKeyField";
import { useClaudeFormSection } from "./sections/useClaudeFormSection";
import { useCodexFormSection } from "./sections/useCodexFormSection";
import { useGeminiFormSection } from "./sections/useGeminiFormSection";
import { useAdditiveAppsState } from "./sections/useAdditiveAppsState";
import { BasicFormFields } from "./BasicFormFields";
import { ClaudeFormFields } from "./ClaudeFormFields";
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
import { CodexFormFields } from "./CodexFormFields";
import { GeminiFormFields } from "./GeminiFormFields";
import { OmoFormFields } from "./OmoFormFields";
import { parseOmoOtherFieldsObject } from "@/types/omo";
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

  const handleSubmit = async (values: ProviderFormData) => {
    const overridesResult = shouldApplyLocalProxyRequestOverrides
      ? buildLocalProxyRequestOverrides(
          localProxyHeadersOverride,
          localProxyBodyOverride,
        )
      : {};
    if (overridesResult.error) {
      toast.error(
        t("providerForm.localProxyRequestOverridesInvalid", {
          error: overridesResult.error,
        }),
      );
      return;
    }

    // 软性问题（业务约束，用户可选择仍要保存）
    const issues: string[] = [];

    // 模板变量未填：A 类（空值）
    if (appId === "claude" && templateValueEntries.length > 0) {
      const validation = validateTemplateValues();
      if (!validation.isValid && validation.missingField) {
        issues.push(
          t("providerForm.fillParameter", {
            label: validation.missingField.label,
          }),
        );
      }
    }

    // 供应商名为空已由 schema 硬性拦截（CCS-124）

    const costMultiplier = pricingConfig.costMultiplier?.trim();
    if (
      pricingConfig.enabled &&
      costMultiplier &&
      !isNonNegativeDecimalString(costMultiplier)
    ) {
      toast.error(t("settings.globalProxy.defaultCostMultiplierInvalid"));
      return;
    }

    // opencode / openclaw / hermes：providerKey 是主键，空 / 格式不合法 /
    // 重复 / 状态加载中都硬拒绝（mutations 层也会 throw，软化只会更晦涩）
    const additiveKey =
      appId === "opencode" && !isAnyOmoCategory
        ? additive.opencodeForm.opencodeProviderKey
        : appId === "openclaw"
          ? additive.openclawForm.openclawProviderKey
          : appId === "hermes"
            ? additive.hermesForm.hermesProviderKey
            : null;
    if (additiveKey !== null) {
      const keyState = {
        providerKey: additiveKey,
        isLocked: additive.isProviderKeyLocked,
        isLockStateLoading: additive.isProviderKeyLockStateLoading,
        existingKeys: additive.additiveExistingProviderKeys,
      };
      const keyError =
        appId === "opencode"
          ? formAdapters.opencode.blockingIssue(keyState)
          : appId === "openclaw"
            ? formAdapters.openclaw.blockingIssue(keyState)
            : formAdapters.hermes.blockingIssue(keyState);
      if (keyError) {
        toast.error(t(keyError));
        return;
      }
      if (appId === "opencode") {
        issues.push(
          ...formAdapters.opencode
            .validate({
              ...keyState,
              modelCount: Object.keys(additive.opencodeForm.opencodeModels)
                .length,
            })
            .map((key) => t(key)),
        );
      }
    }

    // OAuth 未登录：B 类（token 根本不存在，保存了也没法建立）
    const isCopilotProvider =
      templatePreset?.providerType === "github_copilot" ||
      initialData?.meta?.providerType === "github_copilot" ||
      claude.baseUrl.includes("githubcopilot.com");
    const isCodexOauthProvider =
      templatePreset?.providerType === "codex_oauth" ||
      initialData?.meta?.providerType === "codex_oauth";
    if (isCopilotProvider && !claude.isCopilotAuthenticated) {
      toast.error(t("copilot.loginRequired"));
      return;
    }
    if (isCodexOauthProvider && !claude.isCodexOauthAuthenticated) {
      toast.error(t("codexOauth.loginRequired"));
      return;
    }

    // OMO Other Fields JSON：B 类（格式错了保存下去数据就坏了）
    if (
      appId === "opencode" &&
      isAnyOmoCategory &&
      additive.omoDraft.omoOtherFieldsStr.trim()
    ) {
      try {
        const otherFields = parseOmoOtherFieldsObject(
          additive.omoDraft.omoOtherFieldsStr,
        );
        if (!otherFields) {
          toast.error(
            t("omo.jsonMustBeObject", {
              field: t("omo.otherFields", {
                defaultValue: "Other Config",
              }),
              defaultValue: "{{field}} must be a JSON object",
            }),
          );
          return;
        }
      } catch {
        toast.error(
          t("omo.invalidJson", {
            defaultValue: "Other Fields contains invalid JSON",
          }),
        );
        return;
      }
    }

    // 非官方供应商端点 / API Key 空：A 类
    // cloud_provider（如 Bedrock）通过模板变量处理认证，跳过通用校验
    if (category !== "official" && category !== "cloud_provider") {
      if (appId === "claude") {
        issues.push(
          ...formAdapters.claude
            .validate({
              baseUrl: claude.baseUrl,
              apiKey,
              isCopilot: isCopilotProvider,
              isCodexOauth: isCodexOauthProvider,
            })
            .map((key) => t(key)),
        );
      } else if (appId === "codex") {
        issues.push(
          ...formAdapters.codex
            .validate({
              baseUrl: codex.codexBaseUrl,
              apiKey: codex.codexApiKey,
            })
            .map((key) => t(key)),
        );
      } else if (appId === "gemini") {
        issues.push(
          ...formAdapters.gemini
            .validate({
              env: gemini.geminiEnv,
              config: gemini.geminiConfig,
              baseUrl: gemini.geminiBaseUrl,
              apiKey: gemini.geminiApiKey,
            })
            .map((key) => t(key)),
        );
      }
    }

    if (issues.length > 0) {
      // 弹确认框让用户决定是否仍要保存
      setSoftIssues(issues);
      setPendingFormValues(values);
      setPendingLocalProxyRequestOverridesResult(overridesResult);
      return;
    }

    await performSubmit(values, overridesResult);
  };

  const performSubmit = async (
    values: ProviderFormData,
    overridesResult: LocalProxyRequestOverridesBuildResult,
  ) => {
    if (overridesResult.error) {
      toast.error(
        t("providerForm.localProxyRequestOverridesInvalid", {
          error: overridesResult.error,
        }),
      );
      return;
    }

    // OAuth / 其它身份识别（与 handleSubmit 保持一致）
    const isCopilotProvider =
      templatePreset?.providerType === "github_copilot" ||
      initialData?.meta?.providerType === "github_copilot" ||
      claude.baseUrl.includes("githubcopilot.com");
    const isCodexOauthProvider =
      templatePreset?.providerType === "codex_oauth" ||
      initialData?.meta?.providerType === "codex_oauth";

    let settingsConfig: string;

    if (appId === "codex") {
      settingsConfig = formAdapters.codex.toSettingsConfig(
        {
          category,
          auth: codex.codexAuth,
          config: codex.codexConfig,
          baseUrl: codex.codexBaseUrl,
          apiKey: codex.codexApiKey,
          catalogModels: codex.codexCatalogModels,
        },
        values.settingsConfig.trim(),
      );
    } else if (appId === "gemini") {
      settingsConfig = formAdapters.gemini.toSettingsConfig(
        {
          env: gemini.geminiEnv,
          config: gemini.geminiConfig,
          baseUrl: gemini.geminiBaseUrl,
          apiKey: gemini.geminiApiKey,
        },
        values.settingsConfig.trim(),
      );
    } else if (
      appId === "opencode" &&
      (category === "omo" || category === "omo-slim")
    ) {
      settingsConfig = formAdapters.opencode.toSettingsConfig(
        { category, omoDraft: additive.omoDraft },
        values.settingsConfig.trim(),
      );
    } else {
      settingsConfig = values.settingsConfig.trim();
    }

    const payload: ProviderFormValues = {
      ...values,
      name: values.name.trim(),
      websiteUrl: values.websiteUrl?.trim() ?? "",
      settingsConfig,
    };

    if (appId === "opencode") {
      if (isAnyOmoCategory) {
        if (!isEditMode) {
          const prefix = category === "omo" ? "omo" : "omo-slim";
          payload.providerKey = `${prefix}-${crypto.randomUUID().slice(0, 8)}`;
        }
      } else {
        payload.providerKey = additive.opencodeForm.opencodeProviderKey;
      }
    } else if (appId === "openclaw") {
      payload.providerKey = additive.openclawForm.openclawProviderKey;
    } else if (appId === "hermes") {
      payload.providerKey = additive.hermesForm.hermesProviderKey;
    }

    if (isAnyOmoCategory && !payload.presetCategory) {
      payload.presetCategory = category;
    }

    if (activePreset) {
      payload.presetId = activePreset.id;
      if (activePreset.category) {
        payload.presetCategory = activePreset.category;
      }
      if (activePreset.isPartner) {
        payload.isPartner = activePreset.isPartner;
      }
      // OpenClaw: align preset model refs with the actual submitted provider key.
      if (activePreset.suggestedDefaults) {
        payload.suggestedDefaults =
          appId === "openclaw" && payload.providerKey
            ? rebaseOpenClawSuggestedDefaults(
                activePreset.suggestedDefaults,
                payload.providerKey,
              )
            : activePreset.suggestedDefaults;
      }
    }

    if (!isEditMode && draftCustomEndpoints.length > 0) {
      const customEndpointsToSave: Record<
        string,
        import("@/types").CustomEndpoint
      > = draftCustomEndpoints.reduce(
        (acc, url) => {
          const now = Date.now();
          acc[url] = { url, addedAt: now, lastUsed: undefined };
          return acc;
        },
        {} as Record<string, import("@/types").CustomEndpoint>,
      );

      const hadEndpoints =
        initialData?.meta?.custom_endpoints &&
        Object.keys(initialData.meta.custom_endpoints).length > 0;
      const needsClearEndpoints =
        hadEndpoints && draftCustomEndpoints.length === 0;

      let mergedMeta = needsClearEndpoints
        ? mergeProviderMeta(initialData?.meta, {})
        : mergeProviderMeta(initialData?.meta, customEndpointsToSave);

      if (activePreset?.isPartner) {
        mergedMeta = {
          ...(mergedMeta ?? {}),
          isPartner: true,
        };
      }

      if (activePreset?.partnerPromotionKey) {
        mergedMeta = {
          ...(mergedMeta ?? {}),
          partnerPromotionKey: activePreset.partnerPromotionKey,
        };
      }

      if (mergedMeta !== undefined) {
        payload.meta = mergedMeta;
      }
    }

    const baseMeta: ProviderMeta | undefined =
      payload.meta ?? (initialData?.meta ? { ...initialData.meta } : undefined);

    // 确定 providerType（新建时从预设获取，编辑时从现有数据获取）
    const providerType =
      templatePreset?.providerType || initialData?.meta?.providerType;

    const nextMeta: ProviderMeta = {
      ...(baseMeta ?? {}),
      commonConfigEnabled:
        appId === "claude"
          ? useCommonConfig
          : appId === "codex"
            ? codex.useCodexCommonConfigFlag
            : appId === "gemini"
              ? gemini.useGeminiCommonConfigFlag
              : undefined,
      endpointAutoSelect,
      claudeDesktopMode: undefined,
      // 保存 providerType（用于识别 Copilot / Codex OAuth 等特殊供应商）
      providerType,
      authBinding: isCopilotProvider
        ? {
            source: "managed_account",
            authProvider: "github_copilot",
            accountId: claude.selectedGitHubAccountId ?? undefined,
          }
        : isCodexOauthProvider
          ? {
              source: "managed_account",
              authProvider: "codex_oauth",
              accountId: claude.selectedCodexAccountId ?? undefined,
            }
          : undefined,
      // GitHub Copilot 多账号：保存关联的账号 ID
      githubAccountId:
        isCopilotProvider && claude.selectedGitHubAccountId
          ? claude.selectedGitHubAccountId
          : undefined,
      codexFastMode: isCodexOauthProvider ? claude.codexFastMode : undefined,
      codexChatReasoning: undefined,
      promptCacheRouting: undefined,
      customUserAgent:
        (appId === "claude" || appId === "codex") && category !== "official"
          ? customUserAgent.trim() || undefined
          : undefined,
      localProxyRequestOverrides: shouldApplyLocalProxyRequestOverrides
        ? overridesResult.overrides
        : undefined,
      costMultiplier: pricingConfig.enabled
        ? pricingConfig.costMultiplier
        : undefined,
      pricingModelSource:
        pricingConfig.enabled && pricingConfig.pricingModelSource !== "inherit"
          ? pricingConfig.pricingModelSource
          : undefined,
      apiFormat: undefined,
      apiKeyField: undefined,
      impersonateClaudeCode: undefined,
      maxOutputTokens: undefined,
      // App-specific meta from the form adapters (CCS-213)
      ...(appId === "claude"
        ? formAdapters.claude.metaFields({
            category,
            apiFormat: claude.localApiFormat,
            apiKeyField: localApiKeyField,
          })
        : appId === "codex"
          ? formAdapters.codex.metaFields({
              category,
              apiFormat: codex.localCodexApiFormat,
              chatReasoning: codexChatReasoning,
              promptCacheRouting,
              anthropicAuthField: codex.localCodexAnthropicAuthField,
              impersonateClaudeCode: codex.localCodexImpersonateClaudeCode,
              maxOutputTokens: codex.localCodexMaxOutputTokens,
            })
          : {}),
      isFullUrl:
        supportsFullUrl && category !== "official" && localIsFullUrl
          ? true
          : undefined,
    };

    if (!isCodexOauthProvider && "codexFastMode" in nextMeta) {
      delete nextMeta.codexFastMode;
    }

    payload.meta = nextMeta;

    await onSubmit(payload);
  };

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
              onBaseUrlChange={
                additive.opencodeForm.handleOpencodeBaseUrlChange
              }
              headers={additive.opencodeForm.opencodeHeaders}
              onHeadersChange={
                additive.opencodeForm.handleOpencodeHeadersChange
              }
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
                  category === "omo"
                    ? additive.omoDraft.omoCategories
                    : undefined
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
              onBaseUrlChange={
                additive.openclawForm.handleOpenclawBaseUrlChange
              }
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

          {/* 配置编辑器：Codex、Claude、Gemini 分别使用不同的编辑器 */}
          {appId === "codex" ? (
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
          ) : appId === "gemini" ? (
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
          ) : appId === "opencode" &&
            (category === "omo" || category === "omo-slim") ? (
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
          ) : appId === "opencode" &&
            category !== "omo" &&
            category !== "omo-slim" ? (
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
          ) : appId === "openclaw" || appId === "hermes" ? (
            <>
              <div className="space-y-2">
                <Label htmlFor="settingsConfig">
                  {t("provider.configJson")}
                </Label>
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
          ) : (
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
          )}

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
