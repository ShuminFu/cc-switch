import { useTranslation } from "react-i18next";
import type { Dispatch, SetStateAction } from "react";
import type { AppId } from "@/lib/api";
import type { useClaudeFormSection } from "./useClaudeFormSection";
import type { useCodexFormSection } from "./useCodexFormSection";
import type { useGeminiFormSection } from "./useGeminiFormSection";
import type { useAdditiveAppsState } from "./useAdditiveAppsState";
import type { TemplateValueConfig } from "@/config/claudeProviderPresets";
import type { LocalProxyRequestOverrides } from "@/types";
import type { ProviderFormValues } from "@/components/providers/forms/ProviderForm";
import { toast } from "sonner";
import type { ProviderFormData } from "@/lib/schemas/provider";
import { buildLocalProxyRequestOverrides } from "@/lib/requestOverrides";
import type {
  ProviderCategory,
  ProviderMeta,
  CodexChatReasoning,
  PromptCacheRoutingMode,
  ClaudeApiKeyField,
} from "@/types";
import { type ProviderPreset } from "@/config/claudeProviderPresets";
import {
  rebaseOpenClawSuggestedDefaults,
  type OpenClawSuggestedDefaults,
} from "@/config/openclawProviderPresets";
import { mergeProviderMeta } from "@/utils/providerMetaUtils";
import { isNonNegativeDecimalString } from "@/types/usage";
import { formAdapters } from "../adapters";
import { parseOmoOtherFieldsObject } from "@/types/omo";
import { type PricingModelSourceOption } from "../ProviderAdvancedConfig";

type LocalProxyRequestOverridesBuildResult = ReturnType<
  typeof buildLocalProxyRequestOverrides
>;

export interface UseProviderFormSubmitParams {
  activePreset: {
    id: string;
    category?: ProviderCategory | undefined;
    isPartner?: boolean | undefined;
    partnerPromotionKey?: string | undefined;
    suggestedDefaults?: OpenClawSuggestedDefaults | undefined;
  } | null;
  additive: ReturnType<typeof useAdditiveAppsState>;
  apiKey: string;
  appId: AppId;
  category: ProviderCategory | undefined;
  claude: ReturnType<typeof useClaudeFormSection>;
  codex: ReturnType<typeof useCodexFormSection>;
  codexChatReasoning: CodexChatReasoning;
  customUserAgent: string;
  draftCustomEndpoints: string[];
  endpointAutoSelect: boolean;
  gemini: ReturnType<typeof useGeminiFormSection>;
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
  isAnyOmoCategory: boolean;
  isEditMode: boolean;
  localApiKeyField: ClaudeApiKeyField;
  localIsFullUrl: boolean;
  localProxyBodyOverride: string;
  localProxyHeadersOverride: string;
  onSubmit: (values: ProviderFormValues) => void | Promise<void>;
  pricingConfig: {
    enabled: boolean;
    costMultiplier?: string | undefined;
    pricingModelSource: PricingModelSourceOption;
  };
  promptCacheRouting: PromptCacheRoutingMode;
  setPendingFormValues: Dispatch<
    SetStateAction<{
      name: string;
      settingsConfig: string;
      websiteUrl?: string | undefined;
      notes?: string | undefined;
      icon?: string | undefined;
      iconColor?: string | undefined;
    } | null>
  >;
  setPendingLocalProxyRequestOverridesResult: Dispatch<
    SetStateAction<{
      overrides?: LocalProxyRequestOverrides | undefined;
      error?: string | undefined;
    } | null>
  >;
  setSoftIssues: Dispatch<SetStateAction<string[] | null>>;
  shouldApplyLocalProxyRequestOverrides: boolean;
  supportsFullUrl: boolean;
  templatePreset: ProviderPreset | null;
  templateValueEntries: [string, TemplateValueConfig][];
  useCommonConfig: boolean;
  validateTemplateValues: () => {
    isValid: boolean;
    missingField?: { key: string; label: string } | undefined;
  };
}

/**
 * Submit path of ProviderForm (CCS-213): hard validation (provider keys, OAuth login, OMO fields), soft issues for the confirm dialog, and building the payload — settingsConfig and meta — from every app's state via its form adapter.
 */
export function useProviderFormSubmit({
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
}: UseProviderFormSubmitParams) {
  const { t } = useTranslation();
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

  return { handleSubmit, performSubmit };
}
