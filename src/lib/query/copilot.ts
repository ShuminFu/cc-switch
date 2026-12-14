import { useQuery } from "@tanstack/react-query";
import { copilotGetUsage, copilotGetUsageForAccount } from "@/lib/api/copilot";
import type { SubscriptionQuota } from "@/types/subscription";
import { copilotKeys } from "@/lib/query/keys";
import { useQuotaKeepLastGood } from "@/lib/query/subscription";

const REFETCH_INTERVAL = 5 * 60 * 1000; // 5 minutes

/** Copilot quota in the shared SubscriptionQuota shape, plus plan details. */
export interface CopilotQuota extends SubscriptionQuota {
  plan?: string | null;
  resetDate?: string | null;
}

export interface UseCopilotQuotaOptions {
  enabled?: boolean;
  /** 是否启用自动轮询（5 分钟）与窗口 focus 重取 */
  autoQuery?: boolean;
}

/**
 * Copilot quota query. Rejections go through the same keep-last-good policy
 * as the other subscription footers: a stale success is shown only within
 * the keep window, otherwise a failure placeholder (with the error text)
 * replaces it so the footer can render the error and a refresh button.
 */
export function useCopilotQuota(
  accountId: string | null,
  options: UseCopilotQuotaOptions = {},
) {
  const { enabled = true, autoQuery = false } = options;
  const query = useQuery<CopilotQuota>({
    queryKey: copilotKeys.quota(accountId),
    queryFn: async (): Promise<CopilotQuota> => {
      const usage = accountId
        ? await copilotGetUsageForAccount(accountId)
        : await copilotGetUsage();

      const premium = usage.quota_snapshots.premium_interactions;
      const utilization =
        premium.entitlement > 0
          ? ((premium.entitlement - premium.remaining) / premium.entitlement) *
            100
          : 0;

      return {
        tool: "copilot",
        credentialStatus: "valid",
        credentialMessage: null,
        success: true,
        plan: usage.copilot_plan,
        resetDate: usage.quota_reset_date,
        tiers: [
          {
            name: "premium",
            utilization,
            resetsAt: usage.quota_reset_date,
          },
        ],
        extraUsage: null,
        error: null,
        queriedAt: Date.now(),
      };
    },
    enabled,
    refetchInterval: autoQuery ? REFETCH_INTERVAL : false,
    refetchIntervalInBackground: autoQuery,
    refetchOnWindowFocus: autoQuery,
    staleTime: REFETCH_INTERVAL,
    retry: 1,
  });

  return useQuotaKeepLastGood(query, accountId ?? "default");
}
