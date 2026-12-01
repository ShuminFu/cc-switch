import { useEffect, useMemo, useState, useRef } from "react";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { Button } from "@/components/ui/button";
import { Form } from "@/components/ui/form";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { providerSchema, type ProviderFormData } from "@/lib/schemas/provider";
import { settingsApi } from "@/lib/api";
import { useSettingsQuery } from "@/lib/query";
import { buildPresetIds } from "@/config/presetIds";
import type { OpenClawSuggestedDefaults } from "@/config/openclawProviderPresets";
import { useCatalogPresets } from "@/hooks/useCatalogPresets";
import { useDarkMode } from "@/hooks/useDarkMode";
import type { CustomEndpoint, ProviderCategory, ProviderMeta } from "@/types";
import { isNonNegativeDecimalString } from "@/types/usage";
import { resolveManagedAccountId } from "@/lib/authBinding";
import { mergeProviderMeta } from "@/utils/providerMetaUtils";
import { ProviderPresetSelector } from "./ProviderPresetSelector";
import { BasicFormFields } from "./BasicFormFields";
import {
  ProviderAdvancedConfig,
  type PricingModelSourceOption,
} from "./ProviderAdvancedConfig";
import {
  ProviderNetworkConfig,
  networkFromMeta,
  networkToMeta,
  type ProviderNetworkSettings,
} from "./ProviderNetworkConfig";
import { useCodexOauth, useCopilotAuth, useProviderCategory } from "./hooks";
import { normalizePricingSource } from "./helpers/opencodeFormUtils";
import { getProviderFormStrategy } from "./apps/registry";
import { CLEARED_APP_META, resolveManagedAuth } from "./apps/shared";
import type {
  LocalProxyRequestOverridesBuildResult,
  ManagedAuthState,
  PresetEntry,
  ProviderFormProps,
  ProviderFormStrategy,
  ProviderFormValues,
  StrategyContext,
  StrategyRuntime,
} from "./apps/types";

export type { ProviderFormProps, ProviderFormValues } from "./apps/types";

interface ActivePreset {
  id: string;
  category?: ProviderCategory;
  isPartner?: boolean;
  partnerPromotionKey?: string;
  suggestedDefaults?: OpenClawSuggestedDefaults;
}

interface PricingConfig {
  enabled: boolean;
  costMultiplier?: string;
  pricingModelSource: PricingModelSourceOption;
}

const pricingFromMeta = (meta: ProviderMeta | undefined): PricingConfig => ({
  enabled:
    meta?.costMultiplier !== undefined ||
    meta?.pricingModelSource !== undefined,
  costMultiplier: meta?.costMultiplier,
  pricingModelSource: normalizePricingSource(meta?.pricingModelSource),
});

/**
 * Provider add/edit form. App-specific behavior lives in per-app strategies
 * under `./apps` (FE-01); apps with a standalone form render it directly.
 */
export function ProviderForm(props: ProviderFormProps) {
  const strategy = getProviderFormStrategy(props.appId);
  if (strategy.kind === "standalone") {
    const StandaloneForm = strategy.Form;
    return <StandaloneForm {...props} />;
  }
  // Keyed by app so a strategy's hooks never change between renders.
  return <ProviderFormShell key={props.appId} {...props} strategy={strategy} />;
}

function ProviderFormShell({
  strategy,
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
}: ProviderFormProps & { strategy: ProviderFormStrategy<unknown> }) {
  const { t } = useTranslation();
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
        await queryClient.invalidateQueries({ queryKey: ["settings"] });
      }
    } catch (error) {
      console.error("Failed to save commonConfigConfirmed:", error);
    }
  };

  const [selectedPresetId, setSelectedPresetId] = useState<string | null>(
    initialData ? null : "custom",
  );
  const [activePreset, setActivePreset] = useState<ActivePreset | null>(null);
  const [draftCustomEndpoints, setDraftCustomEndpoints] = useState<string[]>(
    [],
  );
  const [endpointAutoSelect, setEndpointAutoSelect] = useState<boolean>(
    () => initialData?.meta?.endpointAutoSelect ?? true,
  );
  const [pricingConfig, setPricingConfig] = useState<PricingConfig>(() =>
    pricingFromMeta(initialData?.meta),
  );
  // RT-04 / RT-07: outbound proxy, CA bundle and context window.
  const [networkConfig, setNetworkConfig] = useState<ProviderNetworkSettings>(
    () => networkFromMeta(initialData?.meta),
  );

  useEffect(() => {
    setSelectedPresetId(initialData ? null : "custom");
    setActivePreset(null);
    if (!initialData) {
      setDraftCustomEndpoints([]);
    }
    setEndpointAutoSelect(initialData?.meta?.endpointAutoSelect ?? true);
    setPricingConfig(pricingFromMeta(initialData?.meta));
    setNetworkConfig(networkFromMeta(initialData?.meta));
  }, [initialData]);

  // FE-02: stable, name-derived preset ids (not array indexes). Ids come
  // from the full list so hidden presets don't shift them.
  const bundledPresetEntries = useMemo<PresetEntry[]>(() => {
    const ids = buildPresetIds(appId, strategy.presets);
    return strategy.presets
      .map((preset, index) => ({ id: ids[index], preset }))
      .filter((entry) => !strategy.isPresetHidden?.(entry.preset));
  }, [appId, strategy]);

  // FEAT-08: presets shipped through the signed remote catalog are appended
  // after the bundled ones (bundled names win).
  const bundledPresetNames = useMemo(
    () => bundledPresetEntries.map((entry) => entry.preset.name),
    [bundledPresetEntries],
  );
  const catalogPresetEntries = useCatalogPresets<PresetEntry["preset"]>(
    appId,
    bundledPresetNames,
  );
  const presetEntries = useMemo<PresetEntry[]>(
    () => [...bundledPresetEntries, ...catalogPresetEntries],
    [bundledPresetEntries, catalogPresetEntries],
  );

  const { category } = useProviderCategory({
    selectedPresetId,
    isEditMode,
    initialCategory: initialData?.category,
    presetEntries,
    resolveCategory: strategy.presetCategory,
  });

  const defaultValues: ProviderFormData = useMemo(
    () => ({
      name: initialData?.name ?? "",
      websiteUrl: initialData?.websiteUrl ?? "",
      notes: initialData?.notes ?? "",
      settingsConfig: initialData?.settingsConfig
        ? JSON.stringify(initialData.settingsConfig, null, 2)
        : strategy.defaultSettings,
      icon: initialData?.icon ?? "",
      iconColor: initialData?.iconColor ?? "",
    }),
    [initialData, strategy],
  );

  const form = useForm<ProviderFormData>({
    resolver: zodResolver(providerSchema),
    defaultValues,
    mode: "onSubmit",
  });
  const { isSubmitting } = form.formState;

  // 软校验：收集"业务约束"类问题（空值/缺项），由用户决定是否仍要保存
  const [softIssues, setSoftIssues] = useState<string[] | null>(null);
  const [pendingSubmit, setPendingSubmit] = useState<{
    values: ProviderFormData;
    overrides: LocalProxyRequestOverridesBuildResult;
  } | null>(null);
  // 确认框走的提交路径绕过了 react-hook-form 的 isSubmitting，单独追踪
  const [isConfirmSubmitting, setIsConfirmSubmitting] = useState(false);

  useEffect(() => {
    onSubmittingChange?.(isSubmitting || isConfirmSubmitting);
  }, [isSubmitting, isConfirmSubmitting, onSubmittingChange]);

  // Managed accounts (GitHub Copilot / ChatGPT OAuth); multi-account support.
  const { isAuthenticated: isCopilotAuthenticated } = useCopilotAuth();
  const { isAuthenticated: isCodexOauthAuthenticated } = useCodexOauth();
  const [selectedGitHubAccountId, setSelectedGitHubAccountId] = useState<
    string | null
  >(() => resolveManagedAccountId(initialData?.meta, "github_copilot"));
  const [selectedCodexAccountId, setSelectedCodexAccountId] = useState<
    string | null
  >(() => resolveManagedAccountId(initialData?.meta, "codex_oauth"));
  const [codexFastMode, setCodexFastMode] = useState<boolean>(
    () => initialData?.meta?.codexFastMode ?? false,
  );
  const managedAuth: ManagedAuthState = {
    isCopilotAuthenticated,
    isCodexOauthAuthenticated,
    selectedGitHubAccountId,
    setSelectedGitHubAccountId,
    selectedCodexAccountId,
    setSelectedCodexAccountId,
    codexFastMode,
    setCodexFastMode,
  };

  const ctx: StrategyContext = {
    appId,
    providerId,
    initialData,
    isEditMode,
    isProxyTakeover,
    category,
    selectedPresetId,
    presetEntries,
    form,
    isDarkMode,
    setDraftCustomEndpoints,
    endpointAutoSelect,
    setEndpointAutoSelect,
    managedAuth,
  };
  const state = strategy.useAppState(ctx);
  const auth = resolveManagedAuth(
    strategy.authHints?.(state) ?? {},
    initialData,
  );
  const runtime: StrategyRuntime = { ...ctx, auth, t };

  // FE-06: only reset when the defaults actually change *and* the user has no
  // unsaved edits — a background refetch can produce a new (but equal)
  // `initialData` object, which previously wiped what the user was typing.
  const lastResetKeyRef = useRef<string | null>(null);
  useEffect(() => {
    const key = JSON.stringify(defaultValues);
    if (lastResetKeyRef.current === key) return;
    if (lastResetKeyRef.current !== null && form.formState.isDirty) return;
    lastResetKeyRef.current = key;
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

  const toastOverridesError = (error: string) => {
    toast.error(t("providerForm.localProxyRequestOverridesInvalid", { error }));
  };

  const handleSubmit = async (values: ProviderFormData) => {
    const overrides = strategy.buildRequestOverrides?.(state, runtime) ?? {};
    if (overrides.error) {
      toastOverridesError(overrides.error);
      return;
    }

    const costMultiplier = pricingConfig.costMultiplier?.trim();
    if (
      pricingConfig.enabled &&
      costMultiplier &&
      !isNonNegativeDecimalString(costMultiplier)
    ) {
      toast.error(t("settings.globalProxy.defaultCostMultiplierInvalid"));
      return;
    }

    // B 类（硬拒绝）：providerKey 不合法 / OMO JSON 损坏等
    const validation = strategy.validate?.(state, runtime, values) ?? {};
    if (validation.error) {
      toast.error(validation.error);
      return;
    }

    // OAuth 未登录：B 类（token 根本不存在，保存了也没法建立）
    if (auth.isCopilotProvider && !isCopilotAuthenticated) {
      toast.error(t("copilot.loginRequired"));
      return;
    }
    if (auth.isCodexOauthProvider && !isCodexOauthAuthenticated) {
      toast.error(t("codexOauth.loginRequired"));
      return;
    }

    // 软性问题（A 类：空值，用户可选择仍要保存）
    const issues = [
      ...(validation.leadingIssues ?? []),
      ...(values.name.trim() ? [] : [t("providerForm.fillSupplierName")]),
      ...(validation.issues ?? []),
    ];
    if (issues.length > 0) {
      setSoftIssues(issues);
      setPendingSubmit({ values, overrides });
      return;
    }

    await performSubmit(values, overrides);
  };

  const performSubmit = async (
    values: ProviderFormData,
    overrides: LocalProxyRequestOverridesBuildResult,
  ) => {
    if (overrides.error) {
      toastOverridesError(overrides.error);
      return;
    }

    const payload: ProviderFormValues = {
      ...values,
      name: values.name.trim(),
      websiteUrl: values.websiteUrl?.trim() ?? "",
      settingsConfig: strategy.buildSettingsConfig
        ? strategy.buildSettingsConfig(state, runtime, values)
        : values.settingsConfig.trim(),
    };

    const extras = strategy.payloadExtras?.(state, runtime) ?? {};
    if (extras.providerKey !== undefined) {
      payload.providerKey = extras.providerKey;
    }
    if (extras.presetCategory && !payload.presetCategory) {
      payload.presetCategory = extras.presetCategory;
    }

    if (activePreset) {
      payload.presetId = activePreset.id;
      if (activePreset.category) {
        payload.presetCategory = activePreset.category;
      }
      if (activePreset.isPartner) {
        payload.isPartner = activePreset.isPartner;
      }
      if (activePreset.suggestedDefaults) {
        payload.suggestedDefaults =
          strategy.rebaseSuggestedDefaults && payload.providerKey
            ? strategy.rebaseSuggestedDefaults(
                activePreset.suggestedDefaults,
                payload.providerKey,
              )
            : activePreset.suggestedDefaults;
      }
    }

    if (!isEditMode && draftCustomEndpoints.length > 0) {
      const now = Date.now();
      const customEndpoints: Record<string, CustomEndpoint> = {};
      for (const url of draftCustomEndpoints) {
        customEndpoints[url] = { url, addedAt: now, lastUsed: undefined };
      }
      let mergedMeta = mergeProviderMeta(initialData?.meta, customEndpoints);
      if (activePreset?.isPartner) {
        mergedMeta = { ...(mergedMeta ?? {}), isPartner: true };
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

    const nextMeta: ProviderMeta = {
      ...(baseMeta ?? {}),
      ...CLEARED_APP_META,
      endpointAutoSelect,
      claudeDesktopMode: undefined,
      // 保存 providerType（用于识别 Copilot / Codex OAuth 等特殊供应商）
      providerType: auth.providerType,
      authBinding: auth.isCopilotProvider
        ? {
            source: "managed_account",
            authProvider: "github_copilot",
            accountId: selectedGitHubAccountId ?? undefined,
          }
        : auth.isCodexOauthProvider
          ? {
              source: "managed_account",
              authProvider: "codex_oauth",
              accountId: selectedCodexAccountId ?? undefined,
            }
          : undefined,
      // GitHub Copilot 多账号：保存关联的账号 ID
      githubAccountId:
        auth.isCopilotProvider && selectedGitHubAccountId
          ? selectedGitHubAccountId
          : undefined,
      codexFastMode: auth.isCodexOauthProvider ? codexFastMode : undefined,
      costMultiplier: pricingConfig.enabled
        ? pricingConfig.costMultiplier
        : undefined,
      pricingModelSource:
        pricingConfig.enabled && pricingConfig.pricingModelSource !== "inherit"
          ? pricingConfig.pricingModelSource
          : undefined,
      ...(strategy.showPricingConfig ? networkToMeta(networkConfig) : {}),
      ...strategy.buildMeta?.(state, runtime, overrides),
    };

    if (!auth.isCodexOauthProvider && "codexFastMode" in nextMeta) {
      delete nextMeta.codexFastMode;
    }

    payload.meta = nextMeta;

    await onSubmit(payload);
  };

  const handlePresetChange = (value: string) => {
    setSelectedPresetId(value);
    if (value === "custom") {
      setActivePreset(null);
      form.reset(defaultValues);
      strategy.resetToCustom?.(state, ctx);
      return;
    }

    const entry = presetEntries.find((item) => item.id === value);
    if (!entry) {
      return;
    }

    const applied = strategy.applyPreset(entry.preset, state, ctx, t);
    setActivePreset({
      id: value,
      category: entry.preset.category,
      isPartner: entry.preset.isPartner,
      partnerPromotionKey: entry.preset.partnerPromotionKey,
      suggestedDefaults: applied.suggestedDefaults,
    });
    form.reset(applied.values);
  };

  const clearPendingSubmit = () => {
    setSoftIssues(null);
    setPendingSubmit(null);
  };

  const handleSoftConfirm = async () => {
    if (isConfirmSubmitting) return;
    if (!pendingSubmit) {
      clearPendingSubmit();
      return;
    }
    setIsConfirmSubmitting(true);
    try {
      await performSubmit(pendingSubmit.values, pendingSubmit.overrides);
      clearPendingSubmit();
    } catch (error) {
      console.error("[ProviderForm] soft-confirm submit failed:", error);
      // 保留确认框和 pending values，让用户可以重试或取消
    } finally {
      setIsConfirmSubmitting(false);
    }
  };

  const { KeyField, Fields } = strategy;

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
              KeyField ? <KeyField state={state} ctx={runtime} /> : undefined
            }
          />

          <Fields state={state} ctx={runtime} />

          {strategy.showPricingConfig && (
            <ProviderAdvancedConfig
              pricingConfig={pricingConfig}
              onPricingConfigChange={setPricingConfig}
            />
          )}

          {strategy.showPricingConfig && (
            <ProviderNetworkConfig
              value={networkConfig}
              onChange={setNetworkConfig}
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
        onConfirm={handleSoftConfirm}
        onCancel={() => {
          if (isConfirmSubmitting) return;
          clearPendingSubmit();
        }}
      />
    </>
  );
}
