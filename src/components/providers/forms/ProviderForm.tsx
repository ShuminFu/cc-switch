import { useCallback, useEffect, useMemo, useState } from "react";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Form, FormField, FormItem, FormMessage } from "@/components/ui/form";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import type { UniversalProviderPreset } from "@/config/universalProviderPresets";
import { useDarkMode } from "@/hooks/useDarkMode";
import { settingsApi, type AppId } from "@/lib/api";
import { useSettingsQuery } from "@/lib/query";
import { queryKeys } from "@/lib/query/keys";
import { buildLocalProxyRequestOverrides } from "@/lib/requestOverrides";
import { providerSchema, type ProviderFormData } from "@/lib/schemas/provider";
import { BasicFormFields } from "./BasicFormFields";
import { ClaudeDesktopProviderForm } from "./ClaudeDesktopProviderForm";
import { GrokBuildProviderForm } from "./GrokBuildProviderForm";
import { ModelRoutingRulesEditor } from "./ModelRoutingRulesEditor";
import { ProviderAdvancedConfig } from "./ProviderAdvancedConfig";
import { ProviderPresetSelector } from "./ProviderPresetSelector";
import {
  isFullFormApp,
  providerFormAdapters,
  type ActivePreset,
  type AppStateContext,
  type ProviderFormInitialData,
  type ProviderFormValues,
} from "./adapters";
import { defaultSettingsConfigFor } from "./adapters/perApp";
import { buildSubmitPayload } from "./helpers/buildSubmitPayload";
import {
  detectManagedAuth,
  validateProviderSubmit,
  type SubmitMessage,
} from "./helpers/validateProviderSubmit";
import { useApiKeyLink, useProviderCategory } from "./hooks";
import { usePresetCategoryLabels } from "./hooks/usePresetCategoryLabels";
import { useSharedFormState } from "./hooks/useSharedFormState";

export { normalizeCodexCatalogModelsForSave } from "./helpers/buildSettingsConfig";
export type { ProviderFormValues } from "./adapters";

type LocalProxyRequestOverridesBuildResult = ReturnType<
  typeof buildLocalProxyRequestOverrides
>;

/** A submit waiting for the user to accept its soft validation issues. */
interface PendingSubmit {
  issues: string[];
  values: ProviderFormData;
  overrides: LocalProxyRequestOverridesBuildResult;
}

export interface ProviderFormProps {
  appId: AppId;
  providerId?: string;
  submitLabel: string;
  onSubmit: (values: ProviderFormValues) => Promise<void> | void;
  onCancel: () => void;
  onUniversalPresetSelect?: (preset: UniversalProviderPreset) => void;
  onManageUniversalProviders?: () => void;
  onSubmittingChange?: (isSubmitting: boolean) => void;
  initialData?: ProviderFormInitialData;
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

  // Keyed by app: each app's adapter owns its own hooks (REF-19)
  return <ProviderFormFull key={props.appId} {...props} />;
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
  // Claude Desktop / Grok Build are routed to their own forms by ProviderForm
  if (!isFullFormApp(appId)) {
    throw new Error(`ProviderFormFull does not handle ${appId}`);
  }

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
        await settingsApi.patch({ commonConfigConfirmed: true });
        await queryClient.invalidateQueries({ queryKey: queryKeys.settings });
      }
    } catch (error) {
      console.error("Failed to save commonConfigConfirmed:", error);
    }
  };

  const [selectedPresetId, setSelectedPresetId] = useState<string | null>(
    initialData ? null : "custom",
  );
  const [activePreset, setActivePreset] = useState<ActivePreset | null>(null);
  const adapter = providerFormAdapters[appId];
  const supportsFullUrl = adapter.capabilities.fullUrl === true;
  const {
    shared,
    draftCustomEndpoints,
    pricing,
    setPricing,
    budget,
    setBudget,
    modelRoutingRules,
    setModelRoutingRules,
  } = useSharedFormState({ initialData, supportsFullUrl });

  const { category } = useProviderCategory({
    appId,
    selectedPresetId,
    isEditMode,
    initialCategory: initialData?.category,
  });

  useEffect(() => {
    setSelectedPresetId(initialData ? null : "custom");
    setActivePreset(null);
  }, [initialData]);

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
  const { isSubmitting } = form.formState;

  const handleSettingsConfigChange = useCallback(
    (config: string) => {
      form.setValue("settingsConfig", config);
    },
    [form],
  );

  // 软校验：收集"业务约束"类问题（空值/缺项），由用户决定是否仍要保存
  const [pendingSubmit, setPendingSubmit] = useState<PendingSubmit | null>(
    null,
  );
  // 确认框走的提交路径绕过了 react-hook-form 的 isSubmitting，单独追踪
  const [isConfirmSubmitting, setIsConfirmSubmitting] = useState(false);

  useEffect(() => {
    onSubmittingChange?.(isSubmitting || isConfirmSubmitting);
  }, [isSubmitting, isConfirmSubmitting, onSubmittingChange]);

  useEffect(() => {
    form.reset(defaultValues);
  }, [defaultValues, form]);

  const presetEntries = useMemo(() => adapter.presetEntries(), [adapter]);
  const categoryLabels = usePresetCategoryLabels();

  const apiKeyLink = useApiKeyLink({
    appId,
    category,
    selectedPresetId,
    presetEntries,
    formWebsiteUrl: form.watch("websiteUrl") || "",
  });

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

  // 当前应用自己的状态、字段与提交内容（REF-19：由 adapter 的 useAppState 提供）
  const appStateContext: AppStateContext = {
    t,
    form,
    setSettingsConfig: handleSettingsConfigChange,
    providerId,
    initialData,
    isEditMode,
    isProxyTakeover,
    isDarkMode,
    category,
    selectedPresetId,
    presetEntries,
    apiKeyLink,
    settingsConfigErrorField,
    setActivePreset,
    shared,
  };
  const useAppState = adapter.useAppState;
  const appState = useAppState(appStateContext);
  const showSharedSections = appState.hidesSharedSections !== true;
  // 规则路由（PRX-F1）适用于经本地代理改写请求体的应用
  const supportsModelRouting =
    showSharedSections && adapter.capabilities.modelRouting === true;
  const shouldApplyLocalProxyRequestOverrides =
    adapter.capabilities.localProxyOverrides === true &&
    category !== "official";

  const translateMessage = (message: SubmitMessage): string => {
    if (!message.options) return t(message.key);
    const options = Object.fromEntries(
      Object.entries(message.options).map(([name, value]) => [
        name,
        typeof value === "object" ? translateMessage(value) : value,
      ]),
    );
    return t(message.key, options);
  };

  const rejectInvalidOverrides = (
    overrides: LocalProxyRequestOverridesBuildResult,
  ): boolean => {
    if (!overrides.error) return false;
    toast.error(
      t("providerForm.localProxyRequestOverridesInvalid", {
        defaultValue: `本地代理请求覆盖格式错误：${overrides.error}`,
        error: overrides.error,
      }),
    );
    return true;
  };

  const managedAuthOf = (source: {
    presetProviderType?: string;
    baseUrl: string;
  }) =>
    detectManagedAuth({
      presetProviderType: source.presetProviderType,
      initialProviderType: initialData?.meta?.providerType,
      baseUrl: source.baseUrl,
    });

  const handleSubmit = async (values: ProviderFormData) => {
    const overrides = shouldApplyLocalProxyRequestOverrides
      ? buildLocalProxyRequestOverrides(
          shared.localProxyHeadersOverride,
          shared.localProxyBodyOverride,
        )
      : {};
    if (rejectInvalidOverrides(overrides)) return;

    const submit = appState.submit();
    const validation = validateProviderSubmit({
      category,
      name: values.name,
      pricing,
      managedAuth: managedAuthOf(submit.managedAuth),
      copilotAuthenticated: shared.managedAuth.isCopilotAuthenticated,
      codexOauthAuthenticated: shared.managedAuth.isCodexOauthAuthenticated,
      app: submit.checks,
    });
    if (validation.kind === "reject") {
      toast.error(translateMessage(validation.message));
      return;
    }
    // 软性问题（业务约束）：弹确认框让用户决定是否仍要保存
    const issues = validation.issues.map(translateMessage);
    if (issues.length > 0) {
      setPendingSubmit({ issues, values, overrides });
      return;
    }

    await performSubmit(values, overrides);
  };

  const performSubmit = async (
    values: ProviderFormData,
    overrides: LocalProxyRequestOverridesBuildResult,
  ) => {
    if (rejectInvalidOverrides(overrides)) return;

    const submit = appState.submit();
    const { managedAuth } = shared;
    await onSubmit(
      buildSubmitPayload({
        values,
        category,
        app: submit,
        activePreset,
        isEditMode,
        draftCustomEndpoints,
        initialMeta: initialData?.meta,
        // OAuth / 其它身份识别（与 handleSubmit 共用 detectManagedAuth）
        managedAuth: managedAuthOf(submit.managedAuth),
        managedAccounts: {
          githubAccountId: managedAuth.githubAccountId,
          codexAccountId: managedAuth.codexAccountId,
          codexFastMode: managedAuth.codexFastMode,
        },
        endpointAutoSelect: shared.endpointAutoSelect,
        localProxyRequestOverrides: shouldApplyLocalProxyRequestOverrides
          ? overrides.overrides
          : undefined,
        pricing,
        budget,
        supportsFullUrl,
        isFullUrl: shared.isFullUrl,
        modelRoutingRules: supportsModelRouting ? modelRoutingRules : undefined,
      }),
    );
  };

  const handleConfirmPendingSubmit = async () => {
    if (isConfirmSubmitting) return;
    if (!pendingSubmit) return;
    setIsConfirmSubmitting(true);
    try {
      await performSubmit(pendingSubmit.values, pendingSubmit.overrides);
      setPendingSubmit(null);
    } catch (error) {
      console.error("[ProviderForm] soft-confirm submit failed:", error);
      // 保留确认框和 pending values，让用户可以重试或取消
    } finally {
      setIsConfirmSubmitting(false);
    }
  };

  const handlePresetChange = (value: string) => {
    setSelectedPresetId(value);
    if (value === "custom") {
      setActivePreset(null);
      form.reset(defaultValues);
      // 「自定义」：当前应用的分字段状态回到空白模板
      appState.resetForCustom?.();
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

    form.reset(appState.applyPreset(entry));
  };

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
              presetCategoryLabels={categoryLabels}
              onPresetChange={handlePresetChange}
              onUniversalPresetSelect={onUniversalPresetSelect}
              onManageUniversalProviders={onManageUniversalProviders}
              category={category}
            />
          )}

          <BasicFormFields form={form} beforeNameSlot={appState.keyField} />

          {appState.fields}

          {appState.configEditor}

          {supportsModelRouting && (
            <ModelRoutingRulesEditor
              appId={appId}
              providerId={providerId}
              rules={modelRoutingRules}
              onChange={setModelRoutingRules}
            />
          )}

          {showSharedSections && adapter.capabilities.advancedConfig && (
            <ProviderAdvancedConfig
              pricingConfig={pricing}
              onPricingConfigChange={setPricing}
              budgetConfig={budget}
              onBudgetConfigChange={setBudget}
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
        isOpen={pendingSubmit !== null && pendingSubmit.issues.length > 0}
        variant="info"
        title={t("providerForm.softValidation.title", {
          defaultValue: "配置存在以下问题",
        })}
        message={
          (pendingSubmit?.issues ?? [])
            .map((issue) => `• ${issue}`)
            .join("\n") +
          "\n\n" +
          t("providerForm.softValidation.hint", {
            defaultValue:
              "仍要保存吗？保存后切换此供应商时可能失败，可以之后再补全。",
          })
        }
        confirmText={t("providerForm.softValidation.saveAnyway", {
          defaultValue: "仍要保存",
        })}
        cancelText={t("common.cancel")}
        onConfirm={handleConfirmPendingSubmit}
        onCancel={() => {
          if (isConfirmSubmitting) return;
          setPendingSubmit(null);
        }}
      />
    </>
  );
}
