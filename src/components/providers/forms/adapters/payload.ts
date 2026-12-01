import type { OpenClawSuggestedDefaults } from "@/config/openclawProviderPresets";
import type { ProviderFormData } from "@/lib/schemas/provider";
import type {
  CustomEndpoint,
  ProviderCategory,
  ProviderMeta,
  LocalProxyRequestOverrides,
} from "@/types";
import { mergeProviderMeta } from "@/utils/providerMetaUtils";
import type { PricingModelSourceOption } from "../ProviderAdvancedConfig";
import type { ProviderFormValues } from "./types";

/**
 * REF-11: the explicit mapping from react-hook-form values to the saved
 * provider payload. Form values are never spread into the payload, so any
 * extra field the form holds (meta mirrors, UI-only state, ...) cannot leak
 * into what is saved: only the fields named here reach `onSubmit`.
 */

/** The top-level keys a provider payload may carry. */
export const PROVIDER_PAYLOAD_KEYS = [
  "name",
  "websiteUrl",
  "notes",
  "settingsConfig",
  "icon",
  "iconColor",
  "presetId",
  "presetCategory",
  "isPartner",
  "meta",
  "providerKey",
  "suggestedDefaults",
] as const satisfies readonly (keyof ProviderFormValues)[];

export interface PayloadPreset {
  id: string;
  category?: ProviderCategory;
  isPartner?: boolean;
  partnerPromotionKey?: string;
  suggestedDefaults?: OpenClawSuggestedDefaults;
}

/** The shared (non-adapter) fields of a provider payload. */
export function mapFormValuesToPayload(
  values: ProviderFormData,
  settingsConfig: string,
  preset: PayloadPreset | null,
): ProviderFormValues {
  const payload: ProviderFormValues = {
    name: values.name.trim(),
    websiteUrl: values.websiteUrl?.trim() ?? "",
    notes: values.notes,
    settingsConfig,
    icon: values.icon,
    iconColor: values.iconColor,
  };

  if (preset) {
    payload.presetId = preset.id;
    if (preset.category) {
      payload.presetCategory = preset.category;
    }
    if (preset.isPartner) {
      payload.isPartner = preset.isPartner;
    }
    if (preset.suggestedDefaults) {
      payload.suggestedDefaults = preset.suggestedDefaults;
    }
  }

  return payload;
}

export interface ShellMetaInput {
  /** The edited provider's stored meta. */
  initialMeta?: ProviderMeta;
  isEditMode: boolean;
  preset: PayloadPreset | null;
  /** Custom endpoints added while creating a provider. */
  draftCustomEndpoints: string[];
  endpointAutoSelect: boolean;
  /** Parsed request overrides; `undefined` when the app has none. */
  localProxyRequestOverrides?: LocalProxyRequestOverrides;
  pricing: {
    enabled: boolean;
    costMultiplier?: string;
    limitDailyUsd?: string;
    limitMonthlyUsd?: string;
    pricingModelSource: PricingModelSourceOption;
  };
  /** The adapter's own meta fields, merged last. */
  adapterMeta: Partial<ProviderMeta>;
  now?: number;
}

/**
 * The saved `meta`: the stored meta (plus draft endpoints / partner info for
 * a new provider), with every form-owned field reset and then filled from the
 * form state.
 */
export function buildPayloadMeta({
  initialMeta,
  isEditMode,
  preset,
  draftCustomEndpoints,
  endpointAutoSelect,
  localProxyRequestOverrides,
  pricing,
  adapterMeta,
  now = Date.now(),
}: ShellMetaInput): ProviderMeta {
  let baseMeta: ProviderMeta | undefined = initialMeta
    ? { ...initialMeta }
    : undefined;

  if (!isEditMode && draftCustomEndpoints.length > 0) {
    const customEndpointsToSave: Record<string, CustomEndpoint> =
      Object.fromEntries(
        draftCustomEndpoints.map((url) => [
          url,
          { url, addedAt: now, lastUsed: undefined },
        ]),
      );

    let mergedMeta = mergeProviderMeta(initialMeta, customEndpointsToSave);
    if (preset?.isPartner) {
      mergedMeta = { ...(mergedMeta ?? {}), isPartner: true };
    }
    if (preset?.partnerPromotionKey) {
      mergedMeta = {
        ...(mergedMeta ?? {}),
        partnerPromotionKey: preset.partnerPromotionKey,
      };
    }
    if (mergedMeta !== undefined) {
      baseMeta = mergedMeta;
    }
  }

  // Fields the form owns are reset here; the adapter fills in its own.
  const nextMeta: ProviderMeta = {
    ...(baseMeta ?? {}),
    commonConfigEnabled: undefined,
    endpointAutoSelect,
    claudeDesktopMode: undefined,
    providerType: initialMeta?.providerType,
    authBinding: undefined,
    githubAccountId: undefined,
    codexFastMode: undefined,
    codexChatReasoning: undefined,
    promptCacheRouting: undefined,
    customUserAgent: undefined,
    localProxyRequestOverrides,
    costMultiplier: pricing.enabled ? pricing.costMultiplier : undefined,
    limitDailyUsd: pricing.enabled
      ? pricing.limitDailyUsd?.trim() || undefined
      : undefined,
    limitMonthlyUsd: pricing.enabled
      ? pricing.limitMonthlyUsd?.trim() || undefined
      : undefined,
    pricingModelSource:
      pricing.enabled && pricing.pricingModelSource !== "inherit"
        ? pricing.pricingModelSource
        : undefined,
    apiFormat: undefined,
    apiKeyField: undefined,
    impersonateClaudeCode: undefined,
    maxOutputTokens: undefined,
    isFullUrl: undefined,
    ...adapterMeta,
  };

  // codexFastMode is only meaningful for Codex OAuth providers.
  if (nextMeta.codexFastMode === undefined) {
    delete nextMeta.codexFastMode;
  }

  return nextMeta;
}
