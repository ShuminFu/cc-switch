import type { ProviderFormData } from "@/lib/schemas/provider";
import type { ModelRoutingRule } from "@/lib/api/proxyFeatures";
import type { CustomEndpoint, ProviderCategory, ProviderMeta } from "@/types";
import { mergeProviderMeta } from "@/utils/providerMetaUtils";
import { normalizeRulesForSave } from "../ModelRoutingRulesEditor";
import { selectSettingsConfig } from "../adapters/submitPayload";
import type {
  ActivePreset,
  AppSubmit,
  ProviderFormValues,
} from "../adapters/types";
import { buildProviderMeta, type ProviderMetaInput } from "./buildProviderMeta";

/** Everything the submitted provider is built from, read at submit time. */
export interface SubmitPayloadInput {
  values: ProviderFormData;
  category: ProviderCategory | undefined;
  /** The current app's contribution (its adapter's `submit()`). */
  app: AppSubmit;
  activePreset: ActivePreset | null;
  isEditMode: boolean;
  /** Custom endpoints picked before the provider existed (create only). */
  draftCustomEndpoints: string[];
  initialMeta: ProviderMeta | undefined;
  managedAuth: { isCopilot: boolean; isCodexOauth: boolean };
  managedAccounts: {
    githubAccountId: string | null;
    codexAccountId: string | null;
    codexFastMode: boolean;
  };
  endpointAutoSelect: boolean;
  localProxyRequestOverrides: ProviderMeta["localProxyRequestOverrides"];
  pricing: ProviderMetaInput["pricing"];
  budget: ProviderMetaInput["budget"];
  supportsFullUrl: boolean;
  isFullUrl: boolean;
  /** Routing rules to save; undefined keeps whatever the meta already has. */
  modelRoutingRules: ModelRoutingRule[] | undefined;
  now?: () => number;
}

/** Meta of a new provider carrying the speed-test endpoints and partner info. */
function draftEndpointsMeta(
  input: SubmitPayloadInput,
): ProviderMeta | undefined {
  const now = input.now ?? Date.now;
  const customEndpoints = input.draftCustomEndpoints.reduce(
    (acc, url) => {
      acc[url] = { url, addedAt: now(), lastUsed: undefined };
      return acc;
    },
    {} as Record<string, CustomEndpoint>,
  );

  let meta = mergeProviderMeta(input.initialMeta, customEndpoints);
  if (input.activePreset?.isPartner) {
    meta = { ...(meta ?? {}), isPartner: true };
  }
  if (input.activePreset?.partnerPromotionKey) {
    meta = {
      ...(meta ?? {}),
      partnerPromotionKey: input.activePreset.partnerPromotionKey,
    };
  }
  return meta;
}

/**
 * The provider handed to `onSubmit` (REF-19: from ProviderForm.performSubmit).
 * App-specific parts come from the app's adapter; everything else is shared.
 */
export function buildSubmitPayload(
  input: SubmitPayloadInput,
): ProviderFormValues {
  const { values, app, activePreset } = input;
  const payload: ProviderFormValues = {
    ...values,
    name: values.name.trim(),
    websiteUrl: values.websiteUrl?.trim() ?? "",
    settingsConfig: selectSettingsConfig(
      values.settingsConfig,
      input.category,
      app.settingsConfig,
    ),
  };

  const providerKey = app.providerKey?.();
  if (providerKey !== undefined) payload.providerKey = providerKey;

  if (app.presetCategory !== undefined && !payload.presetCategory) {
    payload.presetCategory = app.presetCategory;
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
        app.rebaseSuggestedDefaults && payload.providerKey
          ? app.rebaseSuggestedDefaults(
              activePreset.suggestedDefaults,
              payload.providerKey,
            )
          : activePreset.suggestedDefaults;
    }
  }

  if (!input.isEditMode && input.draftCustomEndpoints.length > 0) {
    const meta = draftEndpointsMeta(input);
    if (meta !== undefined) payload.meta = meta;
  }

  const baseMeta: ProviderMeta | undefined =
    payload.meta ?? (input.initialMeta ? { ...input.initialMeta } : undefined);

  const meta = buildProviderMeta({
    category: input.category,
    baseMeta,
    // 新建时从预设获取，编辑时从现有数据获取
    providerType:
      (app.managedAuth.presetProviderType || input.initialMeta?.providerType) ??
      undefined,
    endpointAutoSelect: input.endpointAutoSelect,
    copilot: {
      enabled: input.managedAuth.isCopilot,
      accountId: input.managedAccounts.githubAccountId,
    },
    codexOauth: {
      enabled: input.managedAuth.isCodexOauth,
      accountId: input.managedAccounts.codexAccountId,
      fastMode: input.managedAccounts.codexFastMode,
    },
    localProxyRequestOverrides: input.localProxyRequestOverrides,
    pricing: input.pricing,
    budget: input.budget,
    supportsFullUrl: input.supportsFullUrl,
    isFullUrl: input.isFullUrl,
    app: app.meta,
  });

  // 模型路由规则（PRX-F1）：只对走本地代理改写的应用生效
  meta.modelRoutingRules =
    input.modelRoutingRules !== undefined
      ? normalizeRulesForSave(input.modelRoutingRules)
      : meta.modelRoutingRules;
  payload.meta = meta;
  return payload;
}
