import { useQuery } from "@tanstack/react-query";
import { healthApi } from "@/lib/api/health";
import { queryKeys } from "@/lib/query/keys";

/**
 * The provider health dashboard (CCS-728) as one query: a single IPC call
 * for the whole providers × apps table. It lives under
 * `queryKeys.providerHealth.all`, so the app-wide `useProxyEvents`
 * subscription (`provider-health-changed`, `proxy-state-changed`,
 * `budget-alert`) refreshes it; there is no per-row request and no polling
 * interval.
 */
export function useProviderHealthDashboard() {
  return useQuery({
    queryKey: queryKeys.providerHealth.dashboard,
    queryFn: () => healthApi.getDashboard(),
    refetchInterval: false,
    retry: false,
  });
}
