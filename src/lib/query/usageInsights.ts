import { useQuery } from "@tanstack/react-query";
import { usageControlsApi } from "@/lib/api/usageControls";
import { resolveUsageRange } from "@/lib/usageRange";
import type { UsageRangeSelection } from "@/types/usage";

/** Query keys live under ["usage"] so usage-log events and price edits refresh them. */
const insightKey = (
  kind: string,
  range: UsageRangeSelection,
  appType?: string,
) =>
  [
    "usage",
    "insights",
    kind,
    range.preset,
    range.customStartDate ?? 0,
    range.customEndDate ?? 0,
    range.liveEndTime ?? false,
    appType ?? null,
  ] as const;

const appFilter = (appType?: string) =>
  appType && appType !== "all" ? appType : undefined;

/** OB-04: latency percentiles per provider and model. */
export function useLatencyReport(
  range: UsageRangeSelection,
  appType?: string,
  refetchInterval: number | false = false,
) {
  return useQuery({
    queryKey: insightKey("latency", range, appFilter(appType)),
    queryFn: () => {
      const { startDate, endDate } = resolveUsageRange(range);
      return usageControlsApi.getLatencyReport(
        startDate,
        endDate,
        appFilter(appType),
      );
    },
    refetchInterval,
  });
}

/** OB-05: prompt-cache and response-cache savings. */
export function useCacheSavings(
  range: UsageRangeSelection,
  appType?: string,
  refetchInterval: number | false = false,
) {
  return useQuery({
    queryKey: insightKey("savings", range, appFilter(appType)),
    queryFn: () => {
      const { startDate, endDate } = resolveUsageRange(range);
      return usageControlsApi.getCacheSavings(
        startDate,
        endDate,
        appFilter(appType),
      );
    },
    refetchInterval,
  });
}

/** OB-06: usage of models without a price. */
export function useUnpricedUsage(
  range: UsageRangeSelection,
  appType?: string,
  refetchInterval: number | false = false,
) {
  return useQuery({
    queryKey: insightKey("unpriced", range, appFilter(appType)),
    queryFn: () => {
      const { startDate, endDate } = resolveUsageRange(range);
      return usageControlsApi.getUnpricedUsage(
        startDate,
        endDate,
        appFilter(appType),
      );
    },
    refetchInterval,
  });
}
