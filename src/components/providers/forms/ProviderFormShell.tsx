import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useForm, type FieldErrors } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Form } from "@/components/ui/form";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { buildLocalProxyRequestOverrides } from "@/lib/requestOverrides";
import { settingsApi, type AppId } from "@/lib/api";
import { useSettingsQuery } from "@/lib/query";
import { queryKeys } from "@/lib/query/keys";
import type { UniversalProviderPreset } from "@/config/universalProviderPresets";
import { ProviderPresetSelector } from "./ProviderPresetSelector";
import { BasicFormFields } from "./BasicFormFields";
import { ProviderAdvancedConfig } from "./ProviderAdvancedConfig";
import { useProviderCategory } from "./hooks";
import {
  COST_MULTIPLIER_INVALID_KEY,
  SPEND_LIMIT_INVALID_KEY,
  initialShellFormMeta,
  providerFormSchema,
  type ProviderFormMeta,
  type ProviderFormState,
} from "./adapters/formSchema";
import {
  buildPayloadMeta,
  mapFormValuesToPayload,
  type PayloadPreset,
} from "./adapters/payload";
import type {
  PresetEntry,
  ProviderFormAdapterContext,
  ProviderFormAppAdapter,
  ProviderFormInitialData,
  ProviderFormValues,
} from "./adapters/types";
import { logger } from "@/lib/log";
import { useRhfDirtyTracker } from "@/hooks/useFormDirtyTracker";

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
  onDirtyChange?: (dirty: boolean) => void;
  initialData?: ProviderFormInitialData;
  showButtons?: boolean;
  isProxyTakeover?: boolean;
}

type ActivePreset = PayloadPreset;

/**
 * REF-10: the app-independent part of ProviderForm. The app slice comes from
 * `useAdapter`, which must stay the same for the component's lifetime.
 *
 * REF-11: all state (react-hook-form values, the adapter's meta mirrors,
 * presets, endpoints, pricing) is initialised from `initialData` exactly
 * once. ProviderForm keys this component by app and by the initialData
 * object, so editing another provider remounts it instead of relying on
 * per-field reset effects.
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
  onDirtyChange,
  initialData,
  showButtons = true,
  isProxyTakeover = false,
  useAdapter,
  presetEntries,
  defaultSettingsConfig,
  initialFormMeta,
}: ProviderFormShellProps & {
  useAdapter: (ctx: ProviderFormAdapterContext) => ProviderFormAppAdapter;
  presetEntries: PresetEntry[];
  defaultSettingsConfig: string;
  initialFormMeta?: (
    initialData: ProviderFormInitialData | undefined,
  ) => Partial<ProviderFormMeta>;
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
      logger.error("Failed to save commonConfigConfirmed:", error);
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

  const { category } = useProviderCategory({
    appId,
    selectedPresetId,
    isEditMode,
    initialCategory: initialData?.category,
  });

  const defaultValues: ProviderFormState = useMemo(
    () => ({
      name: initialData?.name ?? "",
      websiteUrl: initialData?.websiteUrl ?? "",
      notes: initialData?.notes ?? "",
      settingsConfig: initialData?.settingsConfig
        ? JSON.stringify(initialData.settingsConfig, null, 2)
        : defaultSettingsConfig,
      icon: initialData?.icon ?? "",
      iconColor: initialData?.iconColor ?? "",
      formMeta: {
        ...initialShellFormMeta(initialData),
        ...initialFormMeta?.(initialData),
      },
    }),
    [initialData, defaultSettingsConfig, initialFormMeta],
  );

  const form = useForm<ProviderFormState>({
    resolver: zodResolver(providerFormSchema),
    defaultValues,
    mode: "onSubmit",
  });
  const { isSubmitting } = form.formState;
  const endpointAutoSelect = form.watch("formMeta.endpointAutoSelect");
  const pricingConfig = form.watch("formMeta.pricing");

  // 软校验：收集"业务约束"类问题（空值/缺项），由用户决定是否仍要保存
  const [softIssues, setSoftIssues] = useState<string[] | null>(null);
  const [pendingSubmit, setPendingSubmit] = useState<{
    values: ProviderFormState;
    overridesResult: LocalProxyRequestOverridesBuildResult;
  } | null>(null);
  // 确认框走的提交路径绕过了 react-hook-form 的 isSubmitting，单独追踪
  const [isConfirmSubmitting, setIsConfirmSubmitting] = useState(false);

  useEffect(() => {
    onSubmittingChange?.(isSubmitting || isConfirmSubmitting);
  }, [isSubmitting, isConfirmSubmitting, onSubmittingChange]);

  const dirtyTrackerProps = useRhfDirtyTracker(
    form,
    onDirtyChange,
    draftCustomEndpoints,
  );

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

  // zod errors of fields without an inline message (REF-11: validation
  // moved from handleSubmit into the schema) are reported as toasts.
  const handleInvalid = (errors: FieldErrors<ProviderFormState>) => {
    if (
      errors.formMeta?.pricing?.costMultiplier?.message ===
      COST_MULTIPLIER_INVALID_KEY
    ) {
      toast.error(t(COST_MULTIPLIER_INVALID_KEY));
    }
    const pricingErrors = errors.formMeta?.pricing;
    if (
      pricingErrors?.limitDailyUsd?.message === SPEND_LIMIT_INVALID_KEY ||
      pricingErrors?.limitMonthlyUsd?.message === SPEND_LIMIT_INVALID_KEY
    ) {
      toast.error(t(SPEND_LIMIT_INVALID_KEY));
    }
  };

  const handleSubmit = async (values: ProviderFormState) => {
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
    values: ProviderFormState,
    overridesResult: LocalProxyRequestOverridesBuildResult,
  ) => {
    if (overridesResult.error) {
      toastOverridesError(overridesResult.error);
      return;
    }

    // REF-11: the payload is built from named fields only, never by
    // spreading the form values.
    const payload = mapFormValuesToPayload(
      values,
      await adapter.buildSettingsConfig(values.settingsConfig.trim()),
      activePreset,
    );

    adapter.decoratePayload?.(payload);

    payload.meta = buildPayloadMeta({
      initialMeta: initialData?.meta,
      isEditMode,
      preset: activePreset,
      draftCustomEndpoints,
      endpointAutoSelect: values.formMeta.endpointAutoSelect,
      localProxyRequestOverrides: adapter.requestOverrides
        ? overridesResult.overrides
        : undefined,
      pricing: values.formMeta.pricing,
      adapterMeta: adapter.buildMeta(),
    });

    await onSubmit(payload);
  };

  const applyPresetChange = (value: string) => {
    setSelectedPresetId(value);
    if (value === "custom") {
      setActivePreset(null);
      // The form-owned meta state survives a preset change; the adapter
      // resets what a preset owns.
      form.reset({ ...defaultValues, formMeta: form.getValues("formMeta") });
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

    const presetValues = adapter.applyPreset(preset);
    form.reset({ ...presetValues, formMeta: form.getValues("formMeta") });
  };
  // Stable identity for the memoized preset grid, so typing in a field does
  // not re-render it; the latest adapter is reached through the ref.
  const applyPresetChangeRef = useRef(applyPresetChange);
  applyPresetChangeRef.current = applyPresetChange;
  const handlePresetChange = useCallback(
    (value: string) => applyPresetChangeRef.current(value),
    [],
  );

  const clearPendingSubmit = () => {
    setSoftIssues(null);
    setPendingSubmit(null);
  };

  return (
    <>
      <Form {...form}>
        <form
          id="provider-form"
          {...dirtyTrackerProps}
          onSubmit={form.handleSubmit(handleSubmit, handleInvalid)}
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

          <BasicFormFields beforeNameSlot={adapter.renderBeforeName?.()} />

          {adapter.renderFields({
            providerId,
            isEditMode,
            shouldShowSpeedTest:
              category !== "official" && category !== "cloud_provider",
            isEndpointModalOpen,
            onEndpointModalToggle: setIsEndpointModalOpen,
            setDraftCustomEndpoints,
            autoSelect: endpointAutoSelect,
            onAutoSelectChange: (checked) =>
              form.setValue("formMeta.endpointAutoSelect", checked),
          })}

          {adapter.renderEditor()}

          {adapter.showAdvancedConfig && (
            <ProviderAdvancedConfig
              pricingConfig={pricingConfig}
              onPricingConfigChange={(config) =>
                form.setValue("formMeta.pricing", config)
              }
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
            logger.error("[ProviderForm] soft-confirm submit failed:", error);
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
