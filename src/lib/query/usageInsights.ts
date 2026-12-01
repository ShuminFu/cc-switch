import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { resolveUsageRange } from "@/lib/usageRange";
import {
  toUsageScope,
  usageInsightsApi,
  type FxConfig,
} from "@/lib/api/usageInsights";
import type { UsageRangeSelection, UsageScopeFilters } from "@/types/usage";

type InsightQueryOptions = { refetchInterval?: number | false };

/** Range + filters → a stable query-key fragment (resolved on fetch). */
function scopeKey(range: UsageRangeSelection, filters: UsageScopeFilters) {
  return [
    range.preset,
    range.customStartDate ?? 0,
    range.customEndDate ?? 0,
    range.liveEndTime ?? false,
    filters.appType && filters.appType !== "all" ? filters.appType : null,
    filters.providerName ?? null,
    filters.model ?? null,
  ] as const;
}

// Keys live under ["usage", ...] so live usage events refresh them too.
export const usageInsightKeys = {
  all: ["usage", "insights"] as const,
  forecast: (filters: UsageScopeFilters) =>
    [
      ...usageInsightKeys.all,
      "forecast",
      filters.appType && filters.appType !== "all" ? filters.appType : null,
      filters.providerName ?? null,
      filters.model ?? null,
    ] as const,
  whatIf: (
    range: UsageRangeSelection,
    filters: UsageScopeFilters,
    targets: string[],
  ) =>
    [
      ...usageInsightKeys.all,
      "what-if",
      ...scopeKey(range, filters),
      targets.join("\u0000"),
    ] as const,
  dataQuality: (range: UsageRangeSelection, filters: UsageScopeFilters) =>
    [
      ...usageInsightKeys.all,
      "data-quality",
      ...scopeKey(range, filters),
    ] as const,
  quotaWindowsAll: ["usage", "insights", "quota-windows"] as const,
  quotaWindows: (appType?: string) =>
    [
      ...usageInsightKeys.all,
      "quota-windows",
      appType && appType !== "all" ? appType : null,
    ] as const,
  projects: (range: UsageRangeSelection, filters: UsageScopeFilters) =>
    [...usageInsightKeys.all, "projects", ...scopeKey(range, filters)] as const,
};

export function useProjectStats(
  range: UsageRangeSelection,
  filters: UsageScopeFilters,
  options?: InsightQueryOptions,
) {
  return useQuery({
    queryKey: usageInsightKeys.projects(range, filters),
    queryFn: () =>
      usageInsightsApi.getProjectStats(
        toUsageScope(resolveUsageRange(range), filters),
      ),
    refetchInterval: options?.refetchInterval ?? false,
    refetchOnWindowFocus: false, // REF-03: see USAGE_FOCUS_POLICY in ./usage
  });
}

/** Month-to-date spend and month-end forecast (USE-F3); ignores the range. */
export function useMonthForecast(
  filters: UsageScopeFilters,
  options?: InsightQueryOptions,
) {
  return useQuery({
    queryKey: usageInsightKeys.forecast(filters),
    queryFn: () => usageInsightsApi.getMonthForecast(toUsageScope({}, filters)),
    refetchInterval: options?.refetchInterval ?? false,
    refetchOnWindowFocus: false, // REF-03: see USAGE_FOCUS_POLICY in ./usage
  });
}

/** The scope's tokens priced on other models, plus cache savings (USE-F4). */
export function useWhatIf(
  range: UsageRangeSelection,
  filters: UsageScopeFilters,
  targets: string[],
  options?: InsightQueryOptions,
) {
  return useQuery({
    queryKey: usageInsightKeys.whatIf(range, filters, targets),
    queryFn: () =>
      usageInsightsApi.getWhatIf(
        toUsageScope(resolveUsageRange(range), filters),
        targets,
      ),
    refetchInterval: options?.refetchInterval ?? false,
    refetchOnWindowFocus: false, // REF-03: see USAGE_FOCUS_POLICY in ./usage
  });
}

// Display-currency settings live outside ["usage"]: they never change because
// of new usage rows and must not refetch with them (USE-F5).
export const fxConfigKey = ["fxConfig"] as const;

export function useFxConfig() {
  return useQuery({
    queryKey: fxConfigKey,
    queryFn: usageInsightsApi.getFxConfig,
    staleTime: Infinity,
  });
}

export function useSaveFxConfig() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (config: FxConfig) => usageInsightsApi.saveFxConfig(config),
    onSuccess: (saved) => queryClient.setQueryData(fxConfigKey, saved),
  });
}

export function useRefreshFxRates() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: usageInsightsApi.refreshFxRates,
    onSuccess: (saved) => queryClient.setQueryData(fxConfigKey, saved),
  });
}

/** Unpriced models, dedup hits, sync errors and last sync times (USE-F6). */
export function useDataQuality(
  range: UsageRangeSelection,
  filters: UsageScopeFilters,
  options?: InsightQueryOptions & { enabled?: boolean },
) {
  return useQuery({
    queryKey: usageInsightKeys.dataQuality(range, filters),
    queryFn: () =>
      usageInsightsApi.getDataQuality(
        toUsageScope(resolveUsageRange(range), filters),
      ),
    enabled: options?.enabled ?? true,
    refetchInterval: options?.refetchInterval ?? false,
    refetchOnWindowFocus: false, // REF-03: see USAGE_FOCUS_POLICY in ./usage
  });
}

/**
 * Plan quota windows for the trend chart (USE-F7). The backend reads the
 * subscription quota already cached by the app, so this never calls a
 * vendor API (unlike the subscription quota query itself, see USE-15).
 */
export function useQuotaWindows(
  appType: string | undefined,
  options?: InsightQueryOptions,
) {
  return useQuery({
    queryKey: usageInsightKeys.quotaWindows(appType),
    queryFn: () => usageInsightsApi.getQuotaWindows(appType),
    refetchInterval: options?.refetchInterval ?? false,
    refetchOnWindowFocus: false, // REF-03: see USAGE_FOCUS_POLICY in ./usage
  });
}
