import type { Dispatch, RefObject, SetStateAction } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import type { ProviderFormValues } from "@/components/providers/forms/ProviderForm";
import type { ProviderFormData } from "@/lib/schemas/provider";
import type { CustomEndpoint, ProviderCategory, ProviderMeta } from "@/types";
import { isNonNegativeDecimalString } from "@/types/usage";
import { mergeProviderMeta } from "@/utils/providerMetaUtils";
import { APP_META_DEFAULTS } from "../adapters/submitValues";
import type { PricingModelSourceOption } from "../ProviderAdvancedConfig";
import type { ProviderFormInitialData, SectionHandle } from "./types";

/** The preset the user picked (new providers only). */
export interface ActivePreset {
  id: string;
  category?: ProviderCategory;
  isPartner?: boolean;
  partnerPromotionKey?: string;
}

export interface UseProviderFormSubmitParams {
  /** Handle of the active app's section. */
  sectionRef: RefObject<SectionHandle | null>;
  activePreset: ActivePreset | null;
  initialData: ProviderFormInitialData;
  isEditMode: boolean;
  draftCustomEndpoints: string[];
  endpointAutoSelect: boolean;
  pricingConfig: {
    enabled: boolean;
    costMultiplier?: string;
    pricingModelSource: PricingModelSourceOption;
  };
  onSubmit: (values: ProviderFormValues) => void | Promise<void>;
  setSoftIssues: Dispatch<SetStateAction<string[] | null>>;
  setPendingFormValues: Dispatch<SetStateAction<ProviderFormData | null>>;
}

/**
 * Submit path of ProviderForm (CCS-213). The active app's section supplies
 * its blocking issue, soft issues, settingsConfig, meta and provider key
 * through its form adapter; this hook adds what every app shares (pricing,
 * preset, custom endpoints) and builds the payload. It never branches on
 * the app.
 */
export function useProviderFormSubmit({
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
}: UseProviderFormSubmitParams) {
  const { t } = useTranslation();

  const collect = (values: ProviderFormData) =>
    sectionRef.current?.collectSubmitValues(values.settingsConfig.trim()) ?? {};

  const handleSubmit = async (values: ProviderFormData) => {
    const section = collect(values);
    if (section.blockingIssue) {
      toast.error(section.blockingIssue);
      return;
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

    // 软性问题（业务约束）：弹确认框让用户决定是否仍要保存
    if (section.issues?.length) {
      setSoftIssues(section.issues);
      setPendingFormValues(values);
      return;
    }

    await performSubmit(values);
  };

  const performSubmit = async (values: ProviderFormData) => {
    const section = collect(values);
    if (section.blockingIssue) {
      toast.error(section.blockingIssue);
      return;
    }

    const payload: ProviderFormValues = {
      ...values,
      name: values.name.trim(),
      websiteUrl: values.websiteUrl?.trim() ?? "",
      settingsConfig: section.settingsConfig ?? values.settingsConfig.trim(),
    };
    if (section.providerKey !== undefined) {
      payload.providerKey = section.providerKey;
    }
    if (section.presetCategory && !payload.presetCategory) {
      payload.presetCategory = section.presetCategory;
    }
    if (activePreset) {
      payload.presetId = activePreset.id;
      if (activePreset.category) {
        payload.presetCategory = activePreset.category;
      }
      if (activePreset.isPartner) {
        payload.isPartner = activePreset.isPartner;
      }
    }
    if (section.suggestedDefaults) {
      payload.suggestedDefaults = section.suggestedDefaults;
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

    // codexFastMode is only kept when the section sets it (Codex OAuth).
    const { codexFastMode: _staleFastMode, ...baseMeta } =
      payload.meta ?? initialData?.meta ?? {};

    payload.meta = {
      ...baseMeta,
      ...APP_META_DEFAULTS,
      endpointAutoSelect,
      // 编辑时沿用现有 providerType；新建的预设由 section 提供
      providerType: initialData?.meta?.providerType,
      costMultiplier: pricingConfig.enabled
        ? pricingConfig.costMultiplier
        : undefined,
      pricingModelSource:
        pricingConfig.enabled && pricingConfig.pricingModelSource !== "inherit"
          ? pricingConfig.pricingModelSource
          : undefined,
      ...section.meta,
    } satisfies ProviderMeta;

    await onSubmit(payload);
  };

  return { handleSubmit, performSubmit };
}
