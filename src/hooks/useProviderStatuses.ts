import { useMemo } from "react";
import { useQuery } from "@tanstack/react-query";
import { uxApi, type AppId, type ProviderRuntimeStatus } from "@/lib/api";

/** Query key; listed in `PROXY_STATE_QUERY_KEYS` so it refreshes on events. */
export const PROVIDER_STATUSES_KEY = "providerStatuses";

/**
 * Status dot data for every provider of an app (UX-04). There is no polling:
 * `useProxyEventBridge` invalidates the query on `proxy-state-changed`.
 */
export function useProviderStatuses(appId: AppId) {
  const query = useQuery({
    queryKey: [PROVIDER_STATUSES_KEY, appId],
    queryFn: () => uxApi.getProviderStatuses(appId),
    refetchInterval: false,
    retry: false,
  });
  const byId = useMemo(() => {
    const map: Record<string, ProviderRuntimeStatus> = {};
    for (const status of query.data ?? []) map[status.providerId] = status;
    return map;
  }, [query.data]);
  return byId;
}
