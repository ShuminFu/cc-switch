import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { useForm } from "react-hook-form";
import { useDirtyGuard } from "@/hooks/useDirtyGuard";
import { zodResolver } from "@hookform/resolvers/zod";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Form, FormField, FormItem, FormMessage } from "@/components/ui/form";
import {
  createProviderSchema,
  type ProviderFormData,
} from "@/lib/schemas/provider";
import type { AppId } from "@/lib/api";
import { useDarkMode } from "@/hooks/useDarkMode";
import { useAcknowledgeFlag } from "@/hooks/useAcknowledgeFlag";
import { toast } from "sonner";
import { extractErrorMessage } from "@/utils/errorUtils";
import type { ProviderCategory, ProviderMeta } from "@/types";
import type { OpenClawSuggestedDefaults } from "@/config/openclawProviderPresets";
import type { UniversalProviderPreset } from "@/config/universalProviderPresets";
import { ProviderPresetSelector } from "./ProviderPresetSelector";
import { usePackPresetEntries } from "@/config/packPresets";
import {
  useProviderFormSubmit,
  type ActivePreset,
} from "./sections/useProviderFormSubmit";
import type {
  PresetEntry,
  ProviderFormInitialData,
  ProviderFormSectionProps,
  SectionHandle,
} from "./sections/types";
import { ClaudeSection } from "./sections/ClaudeSection";
import { CodexSection } from "./sections/CodexSection";
import { GeminiSection } from "./sections/GeminiSection";
import { HermesSection } from "./sections/HermesSection";
import { OpenClawSection } from "./sections/OpenClawSection";
import { OpenCodeSection } from "./sections/OpenCodeSection";
import { BasicFormFields } from "./BasicFormFields";
import { ClaudeDesktopProviderForm } from "./ClaudeDesktopProviderForm";
import { GrokBuildProviderForm } from "./GrokBuildProviderForm";
import { defaultSettingsConfigFor, formAdapters } from "./adapters";
export { normalizeCodexCatalogModelsForSave } from "./adapters";
import {
  ProviderAdvancedConfig,
  type PricingModelSourceOption,
} from "./ProviderAdvancedConfig";
import { useProviderCategory, useApiKeyLink } from "./hooks";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { useSettingsQuery } from "@/lib/query";
import { normalizePricingSource } from "./helpers/opencodeFormUtils";
import { logError } from "@/lib/log";

export interface ProviderFormProps {
  appId: AppId;
  providerId?: string;
  submitLabel: string;
  onSubmit: (values: ProviderFormValues) => Promise<void> | void;
  onCancel: () => void;
  onUniversalPresetSelect?: (preset: UniversalProviderPreset) => void;
  onManageUniversalProviders?: () => void;
  onSubmittingChange?: (isSubmitting: boolean) => void;
  initialData?: NonNullable<ProviderFormInitialData>;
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

function initialPricingConfig(meta: ProviderMeta | undefined) {
  return {
    enabled:
      meta?.costMultiplier !== undefined ||
      meta?.pricingModelSource !== undefined,
    costMultiplier: meta?.costMultiplier,
    pricingModelSource: normalizePricingSource(meta?.pricingModelSource),
  };
}

/**
 * The provider form shell (CCS-213): preset picker, basic fields, the
 * active app's section, pricing and the submit / soft-confirm flow. Every
 * app-specific step lives in the app's section and form adapter.
 */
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
  const { t } = useTranslation();
  const providerSchema = useMemo(() => createProviderSchema(t), [t]);
  const isEditMode = Boolean(initialData);
  const { data: settingsData } = useSettingsQuery();
  const showCommonConfigNotice =
    settingsData != null && settingsData.commonConfigConfirmed !== true;
  const isDarkMode = useDarkMode();

  const acknowledgeCommonConfig = useAcknowledgeFlag("commonConfigConfirmed");
  // CCS-530: Cancel only hides the notice for now; only Confirm records that
  // it was read. A failed save is reported instead of only logged.
  const [commonConfigNoticeDismissed, setCommonConfigNoticeDismissed] =
    useState(false);
  const handleCommonConfigConfirm = async () => {
    setCommonConfigNoticeDismissed(true);
    try {
      await acknowledgeCommonConfig();
    } catch (error) {
      logError("Failed to save commonConfigConfirmed:", error);
      toast.error(
        t("confirm.commonConfig.saveFailed", {
          error: extractErrorMessage(error) || t("common.unknown"),
        }),
      );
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
  const [pricingConfig, setPricingConfig] = useState<{
    enabled: boolean;
    costMultiplier?: string;
    pricingModelSource: PricingModelSourceOption;
  }>(() => initialPricingConfig(initialData?.meta));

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
    setPricingConfig(initialPricingConfig(initialData?.meta));
  }, [appId, initialData]);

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

  useEffect(() => {
    form.reset(defaultValues);
  }, [defaultValues, form]);

  // 软校验：收集"业务约束"类问题（空值/缺项），由用户决定是否仍要保存
  const [softIssues, setSoftIssues] = useState<string[] | null>(null);
  const [pendingFormValues, setPendingFormValues] =
    useState<ProviderFormData | null>(null);
  // 确认框走的提交路径绕过了 react-hook-form 的 isSubmitting，单独追踪
  const [isConfirmSubmitting, setIsConfirmSubmitting] = useState(false);

  useEffect(() => {
    onSubmittingChange?.(isSubmitting || isConfirmSubmitting);
  }, [isSubmitting, isConfirmSubmitting, onSubmittingChange]);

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

  const builtinPresetEntries = useMemo((): PresetEntry[] => {
    switch (appId) {
      case "codex":
      case "gemini":
      case "opencode":
      case "openclaw":
      case "hermes":
        return formAdapters[appId].presetEntries();
      default:
        return formAdapters.claude.presetEntries();
    }
  }, [appId]);
  // Presets from installed signed packs (CCS-735), after the built-in ones.
  const packPresetEntries = usePackPresetEntries(appId);
  const presetEntries = useMemo(
    () =>
      packPresetEntries.length > 0
        ? [...builtinPresetEntries, ...packPresetEntries]
        : builtinPresetEntries,
    [builtinPresetEntries, packPresetEntries],
  );

  // API Key link / partner info of the selected preset (active app only)
  const apiKeyLink = useApiKeyLink({
    appId,
    category,
    selectedPresetId,
    presetEntries,
    formWebsiteUrl: form.watch("websiteUrl") || "",
  });

  const sectionRef = useRef<SectionHandle>(null);
  const { handleSubmit, performSubmit } = useProviderFormSubmit({
    sectionRef,
    activePreset,
    initialData,
    isEditMode,
    draftCustomEndpoints,
    endpointAutoSelect,
    pricingConfig,
    onSubmit,
    setSoftIssues,
    setPendingFormValues,
  });

  const handlePresetChange = (value: string) => {
    setSelectedPresetId(value);
    if (value === "custom") {
      setActivePreset(null);
      form.reset(defaultValues);
      sectionRef.current?.applyPreset(null);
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
    sectionRef.current?.applyPreset(entry);
  };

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

  const sectionProps: ProviderFormSectionProps = {
    handleRef: sectionRef,
    form,
    appId,
    providerId,
    initialData,
    isEditMode,
    category,
    selectedPresetId,
    presetEntries,
    apiKeyLink,
    endpoints: {
      autoSelect: endpointAutoSelect,
      onAutoSelectChange: setEndpointAutoSelect,
      onCustomEndpointsChange: setDraftCustomEndpoints,
    },
    settingsConfigErrorField,
  };
  const renderBasicFields = (beforeNameSlot?: ReactNode) => (
    <BasicFormFields form={form} beforeNameSlot={beforeNameSlot} />
  );
  const additiveProps = { ...sectionProps, isDarkMode, renderBasicFields };

  // Additive apps (provider-key based) render the basic fields themselves,
  // with the key input in front of the name, and have no pricing panel.
  let appSection: ReactNode;
  switch (appId) {
    case "opencode":
      appSection = <OpenCodeSection {...additiveProps} />;
      break;
    case "openclaw":
      appSection = <OpenClawSection {...additiveProps} />;
      break;
    case "hermes":
      appSection = <HermesSection {...additiveProps} />;
      break;
    case "codex":
      appSection = (
        <CodexSection {...sectionProps} isProxyTakeover={isProxyTakeover} />
      );
      break;
    case "gemini":
      appSection = <GeminiSection {...sectionProps} />;
      break;
    default:
      appSection = <ClaudeSection {...sectionProps} />;
  }
  const isAdditiveApp =
    appId === "opencode" || appId === "openclaw" || appId === "hermes";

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

          {!isAdditiveApp && renderBasicFields()}
          {appSection}

          {!isAdditiveApp && (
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
        isOpen={showCommonConfigNotice && !commonConfigNoticeDismissed}
        variant="info"
        title={t("confirm.commonConfig.title")}
        message={t("confirm.commonConfig.message")}
        confirmText={t("confirm.commonConfig.confirm")}
        onConfirm={() => void handleCommonConfigConfirm()}
        onCancel={() => setCommonConfigNoticeDismissed(true)}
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
          if (!values) {
            setSoftIssues(null);
            return;
          }
          setIsConfirmSubmitting(true);
          try {
            await performSubmit(values);
            setSoftIssues(null);
            setPendingFormValues(null);
          } catch (error) {
            logError("[ProviderForm] soft-confirm submit failed:", error);
            // 保留确认框和 pending values，让用户可以重试或取消
          } finally {
            setIsConfirmSubmitting(false);
          }
        }}
        onCancel={() => {
          if (isConfirmSubmitting) return;
          setSoftIssues(null);
          setPendingFormValues(null);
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
