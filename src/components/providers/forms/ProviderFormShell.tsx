import { useEffect, useMemo, useState } from "react";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Form } from "@/components/ui/form";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { providerSchema, type ProviderFormData } from "@/lib/schemas/provider";
import { buildLocalProxyRequestOverrides } from "@/lib/requestOverrides";
import { settingsApi, type AppId } from "@/lib/api";
import { useSettingsQuery } from "@/lib/query";
import { queryKeys } from "@/lib/query/keys";
import type { CustomEndpoint, ProviderCategory, ProviderMeta } from "@/types";
import { isNonNegativeDecimalString } from "@/types/usage";
import { mergeProviderMeta } from "@/utils/providerMetaUtils";
import type { OpenClawSuggestedDefaults } from "@/config/openclawProviderPresets";
import type { UniversalProviderPreset } from "@/config/universalProviderPresets";
import { ProviderPresetSelector } from "./ProviderPresetSelector";
import { BasicFormFields } from "./BasicFormFields";
import {
  ProviderAdvancedConfig,
  type PricingModelSourceOption,
} from "./ProviderAdvancedConfig";
import { useProviderCategory } from "./hooks";
import { normalizePricingSource } from "./helpers/opencodeFormUtils";
import type {
  PresetEntry,
  ProviderFormAdapterContext,
  ProviderFormAppAdapter,
  ProviderFormInitialData,
  ProviderFormValues,
} from "./adapters/types";

type LocalProxyRequestOverridesBuildResult = ReturnType<
  typeof buildLocalProxyRequestOverrides
>;

export interface ProviderFormShellProps {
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

interface ActivePreset {
  id: string;
  category?: ProviderCategory;
  isPartner?: boolean;
  partnerPromotionKey?: string;
  suggestedDefaults?: OpenClawSuggestedDefaults;
}

function initialPricingConfig(initialData?: ProviderFormInitialData) {
  return {
    enabled:
      initialData?.meta?.costMultiplier !== undefined ||
      initialData?.meta?.pricingModelSource !== undefined,
    costMultiplier: initialData?.meta?.costMultiplier,
    pricingModelSource: normalizePricingSource(
      initialData?.meta?.pricingModelSource,
    ),
  };
}

/**
 * REF-10: the app-independent part of ProviderForm. The app slice comes from
 * `useAdapter`, which must stay the same for the component's lifetime (the
 * caller keys this component by app).
 */
export function ProviderFormShell({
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
  useAdapter,
  presetEntries,
  defaultSettingsConfig,
}: ProviderFormShellProps & {
  useAdapter: (ctx: ProviderFormAdapterContext) => ProviderFormAppAdapter;
  presetEntries: PresetEntry[];
  defaultSettingsConfig: string;
}) {
  const { t } = useTranslation();
  const isEditMode = Boolean(initialData);
  const queryClient = useQueryClient();
  const { data: settingsData } = useSettingsQuery();
  const showCommonConfigNotice =
    settingsData != null && settingsData.commonConfigConfirmed !== true;

  const handleCommonConfigConfirm = async () => {
    try {
      await settingsApi.patch({ commonConfigConfirmed: true });
      await queryClient.invalidateQueries({ queryKey: queryKeys.settings });
    } catch (error) {
      console.error("Failed to save commonConfigConfirmed:", error);
    }
  };

  const [selectedPresetId, setSelectedPresetId] = useState<string | null>(
    initialData ? null : "custom",
  );
  const [activePreset, setActivePreset] = useState<ActivePreset | null>(null);
  const [isEndpointModalOpen, setIsEndpointModalOpen] = useState(false);
  const [draftCustomEndpoints, setDraftCustomEndpoints] = useState<string[]>(
    [],
  );
  const [endpointAutoSelect, setEndpointAutoSelect] = useState<boolean>(
    () => initialData?.meta?.endpointAutoSelect ?? true,
  );
  const [pricingConfig, setPricingConfig] = useState<{
    enabled: boolean;
    costMultiplier?: string;
    pricingModelSource: PricingModelSourceOption;
  }>(() => initialPricingConfig(initialData));

  const { category } = useProviderCategory({
    appId,
    selectedPresetId,
    isEditMode,
    initialCategory: initialData?.category,
  });

  useEffect(() => {
    setSelectedPresetId(initialData ? null : "custom");
    setActivePreset(null);
    if (!initialData) {
      setDraftCustomEndpoints([]);
    }
    setEndpointAutoSelect(initialData?.meta?.endpointAutoSelect ?? true);
    setPricingConfig(initialPricingConfig(initialData));
  }, [initialData]);

  const defaultValues: ProviderFormData = useMemo(
    () => ({
      name: initialData?.name ?? "",
      websiteUrl: initialData?.websiteUrl ?? "",
      notes: initialData?.notes ?? "",
      settingsConfig: initialData?.settingsConfig
        ? JSON.stringify(initialData.settingsConfig, null, 2)
        : defaultSettingsConfig,
      icon: initialData?.icon ?? "",
      iconColor: initialData?.iconColor ?? "",
    }),
    [initialData, defaultSettingsConfig],
  );

  const form = useForm<ProviderFormData>({
    resolver: zodResolver(providerSchema),
    defaultValues,
    mode: "onSubmit",
  });
  const { isSubmitting } = form.formState;

  useEffect(() => {
    form.reset(defaultValues);
  }, [defaultValues, form]);

  // 软校验：收集"业务约束"类问题（空值/缺项），由用户决定是否仍要保存
  const [softIssues, setSoftIssues] = useState<string[] | null>(null);
  const [pendingSubmit, setPendingSubmit] = useState<{
    values: ProviderFormData;
    overridesResult: LocalProxyRequestOverridesBuildResult;
  } | null>(null);
  // 确认框走的提交路径绕过了 react-hook-form 的 isSubmitting，单独追踪
  const [isConfirmSubmitting, setIsConfirmSubmitting] = useState(false);

  useEffect(() => {
    onSubmittingChange?.(isSubmitting || isConfirmSubmitting);
  }, [isSubmitting, isConfirmSubmitting, onSubmittingChange]);

  const adapter = useAdapter({
    form,
    providerId,
    isEditMode,
    initialData,
    category,
    selectedPresetId,
    presetEntries,
    isProxyTakeover,
  });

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

  const toastOverridesError = (error: string) =>
    toast.error(t("providerForm.localProxyRequestOverridesInvalid", { error }));

  const handleSubmit = async (values: ProviderFormData) => {
    const overridesResult = adapter.requestOverrides
      ? buildLocalProxyRequestOverrides(
          adapter.requestOverrides.headers,
          adapter.requestOverrides.body,
        )
      : {};
    if (overridesResult.error) {
      toastOverridesError(overridesResult.error);
      return;
    }

    const validation = adapter.validate();

    // 软性问题（业务约束，用户可选择仍要保存）
    const issues: string[] = [...(validation.leadingIssues ?? [])];
    if (!values.name.trim()) {
      issues.push(t("providerForm.fillSupplierName"));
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

    if (validation.error) {
      toast.error(validation.error);
      return;
    }
    issues.push(...validation.issues);

    if (issues.length > 0) {
      // 弹确认框让用户决定是否仍要保存
      setSoftIssues(issues);
      setPendingSubmit({ values, overridesResult });
      return;
    }

    await performSubmit(values, overridesResult);
  };

  const performSubmit = async (
    values: ProviderFormData,
    overridesResult: LocalProxyRequestOverridesBuildResult,
  ) => {
    if (overridesResult.error) {
      toastOverridesError(overridesResult.error);
      return;
    }

    const payload: ProviderFormValues = {
      ...values,
      name: values.name.trim(),
      websiteUrl: values.websiteUrl?.trim() ?? "",
      settingsConfig: adapter.buildSettingsConfig(values.settingsConfig.trim()),
    };

    if (activePreset) {
      payload.presetId = activePreset.id;
      if (activePreset.category) {
        payload.presetCategory = activePreset.category;
      }
      if (activePreset.isPartner) {
        payload.isPartner = activePreset.isPartner;
      }
      if (activePreset.suggestedDefaults) {
        payload.suggestedDefaults = activePreset.suggestedDefaults;
      }
    }

    adapter.decoratePayload?.(payload);

    if (!isEditMode && draftCustomEndpoints.length > 0) {
      const now = Date.now();
      const customEndpointsToSave: Record<string, CustomEndpoint> =
        Object.fromEntries(
          draftCustomEndpoints.map((url) => [
            url,
            { url, addedAt: now, lastUsed: undefined },
          ]),
        );

      let mergedMeta = mergeProviderMeta(
        initialData?.meta,
        customEndpointsToSave,
      );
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

    // Fields the form owns are reset here; the adapter fills in its own.
    const nextMeta: ProviderMeta = {
      ...(baseMeta ?? {}),
      commonConfigEnabled: undefined,
      endpointAutoSelect,
      claudeDesktopMode: undefined,
      providerType: initialData?.meta?.providerType,
      authBinding: undefined,
      githubAccountId: undefined,
      codexFastMode: undefined,
      codexChatReasoning: undefined,
      promptCacheRouting: undefined,
      customUserAgent: undefined,
      localProxyRequestOverrides: adapter.requestOverrides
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
      isFullUrl: undefined,
      ...adapter.buildMeta(),
    };

    // codexFastMode is only meaningful for Codex OAuth providers.
    if (nextMeta.codexFastMode === undefined) {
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
      adapter.resetToCustom();
      return;
    }

    const entry = presetEntries.find((item) => item.id === value);
    if (!entry) {
      return;
    }

    const preset = entry.preset;
    setActivePreset({
      id: value,
      category: preset.category,
      isPartner: preset.isPartner,
      partnerPromotionKey: preset.partnerPromotionKey,
      suggestedDefaults: adapter.presetSuggestedDefaults?.(preset),
    });

    form.reset(adapter.applyPreset(preset));
  };

  const clearPendingSubmit = () => {
    setSoftIssues(null);
    setPendingSubmit(null);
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
              presetCategoryLabels={presetCategoryLabels}
              onPresetChange={handlePresetChange}
              onUniversalPresetSelect={onUniversalPresetSelect}
              onManageUniversalProviders={onManageUniversalProviders}
              category={category}
            />
          )}

          <BasicFormFields
            form={form}
            beforeNameSlot={adapter.renderBeforeName?.()}
          />

          {adapter.renderFields({
            providerId,
            isEditMode,
            shouldShowSpeedTest:
              category !== "official" && category !== "cloud_provider",
            isEndpointModalOpen,
            onEndpointModalToggle: setIsEndpointModalOpen,
            setDraftCustomEndpoints,
            autoSelect: endpointAutoSelect,
            onAutoSelectChange: setEndpointAutoSelect,
          })}

          {adapter.renderEditor()}

          {adapter.showAdvancedConfig && (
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
          if (!pendingSubmit) {
            clearPendingSubmit();
            return;
          }
          setIsConfirmSubmitting(true);
          try {
            await performSubmit(
              pendingSubmit.values,
              pendingSubmit.overridesResult,
            );
            clearPendingSubmit();
          } catch (error) {
            console.error("[ProviderForm] soft-confirm submit failed:", error);
            // 保留确认框和 pending values，让用户可以重试或取消
          } finally {
            setIsConfirmSubmitting(false);
          }
        }}
        onCancel={() => {
          if (isConfirmSubmitting) return;
          clearPendingSubmit();
        }}
      />
    </>
  );
}
