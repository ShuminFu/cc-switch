import { useEffect, useState } from "react";
import type { ModelRoutingRule } from "@/lib/api/proxyFeatures";
import { resolveManagedAccountId } from "@/lib/authBinding";
import { formatRequestOverrideObject } from "@/lib/requestOverrides";
import type { ProviderMeta } from "@/types";
import type { SharedFieldState } from "../adapters/types";
import { normalizePricingSource } from "../helpers/opencodeFormUtils";
import type {
  PricingModelSourceOption,
  ProviderBudgetConfig,
} from "../ProviderAdvancedConfig";
import { useCodexOauth } from "./useCodexOauth";
import { useCopilotAuth } from "./useCopilotAuth";

export interface PricingConfig {
  enabled: boolean;
  costMultiplier?: string;
  pricingModelSource: PricingModelSourceOption;
}

const initialPricing = (meta?: ProviderMeta): PricingConfig => ({
  enabled:
    meta?.costMultiplier !== undefined ||
    meta?.pricingModelSource !== undefined,
  costMultiplier: meta?.costMultiplier ?? undefined,
  pricingModelSource: normalizePricingSource(
    meta?.pricingModelSource ?? undefined,
  ),
});

const initialBudget = (meta?: ProviderMeta): ProviderBudgetConfig => ({
  limitDailyUsd: meta?.limitDailyUsd ?? undefined,
  limitMonthlyUsd: meta?.limitMonthlyUsd ?? undefined,
  limitPolicy: meta?.limitPolicy ?? "warn",
});

/**
 * Form state that is not specific to one app (REF-19): endpoint choices,
 * full URL, custom user agent, local proxy overrides, managed-account
 * selection, pricing, budget and model routing rules. All of it is reset
 * when the edited provider changes.
 */
export function useSharedFormState({
  initialData,
  supportsFullUrl,
}: {
  initialData?: { meta?: ProviderMeta };
  supportsFullUrl: boolean;
}) {
  const meta = initialData?.meta;
  const [draftCustomEndpoints, setDraftCustomEndpoints] = useState<string[]>(
    [],
  );
  const [endpointAutoSelect, setEndpointAutoSelect] = useState<boolean>(
    () => meta?.endpointAutoSelect ?? true,
  );
  const [isFullUrl, setIsFullUrl] = useState<boolean>(() =>
    supportsFullUrl ? (meta?.isFullUrl ?? false) : false,
  );
  const [pricing, setPricing] = useState<PricingConfig>(() =>
    initialPricing(meta),
  );
  const [budget, setBudget] = useState<ProviderBudgetConfig>(() =>
    initialBudget(meta),
  );
  const [customUserAgent, setCustomUserAgent] = useState<string>(
    () => meta?.customUserAgent ?? "",
  );
  // 模型路由规则（PRX-F1）
  const [modelRoutingRules, setModelRoutingRules] = useState<
    ModelRoutingRule[]
  >(() => meta?.modelRoutingRules ?? []);
  const [localProxyHeadersOverride, setLocalProxyHeadersOverride] =
    useState<string>(() =>
      formatRequestOverrideObject(meta?.localProxyRequestOverrides?.headers),
    );
  const [localProxyBodyOverride, setLocalProxyBodyOverride] = useState<string>(
    () => formatRequestOverrideObject(meta?.localProxyRequestOverrides?.body),
  );

  // Copilot / Codex OAuth login state and the chosen accounts
  const { isAuthenticated: isCopilotAuthenticated } = useCopilotAuth();
  const { isAuthenticated: isCodexOauthAuthenticated } = useCodexOauth();
  const [githubAccountId, setGithubAccountId] = useState<string | null>(() =>
    resolveManagedAccountId(meta, "github_copilot"),
  );
  const [codexAccountId, setCodexAccountId] = useState<string | null>(() =>
    resolveManagedAccountId(meta, "codex_oauth"),
  );
  const [codexFastMode, setCodexFastMode] = useState<boolean>(
    () => meta?.codexFastMode ?? false,
  );

  useEffect(() => {
    const meta = initialData?.meta;
    if (!initialData) {
      setDraftCustomEndpoints([]);
    }
    setEndpointAutoSelect(meta?.endpointAutoSelect ?? true);
    setIsFullUrl(supportsFullUrl ? (meta?.isFullUrl ?? false) : false);
    setPricing(initialPricing(meta));
    setBudget(initialBudget(meta));
    setCustomUserAgent(meta?.customUserAgent ?? "");
    setModelRoutingRules(meta?.modelRoutingRules ?? []);
    setLocalProxyHeadersOverride(
      formatRequestOverrideObject(meta?.localProxyRequestOverrides?.headers),
    );
    setLocalProxyBodyOverride(
      formatRequestOverrideObject(meta?.localProxyRequestOverrides?.body),
    );
  }, [initialData, supportsFullUrl]);

  const shared: SharedFieldState = {
    endpointAutoSelect,
    setEndpointAutoSelect,
    setDraftCustomEndpoints,
    isFullUrl,
    setIsFullUrl,
    customUserAgent,
    setCustomUserAgent,
    localProxyHeadersOverride,
    setLocalProxyHeadersOverride,
    localProxyBodyOverride,
    setLocalProxyBodyOverride,
    managedAuth: {
      isCopilotAuthenticated,
      isCodexOauthAuthenticated,
      githubAccountId,
      setGithubAccountId,
      codexAccountId,
      setCodexAccountId,
      codexFastMode,
      setCodexFastMode,
    },
  };

  return {
    shared,
    draftCustomEndpoints,
    pricing,
    setPricing,
    budget,
    setBudget,
    modelRoutingRules,
    setModelRoutingRules,
  };
}
