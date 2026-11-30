import { useEffect } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { useQueryClient, type QueryClient } from "@tanstack/react-query";
import { queryKeys } from "@/lib/query/keys";

/** Emitted by the backend when the proxy starts/stops or takeover changes. */
export const PROXY_STATE_CHANGED_EVENT = "proxy-state-changed";
/** Emitted (debounced) by the backend when provider health is recorded. */
export const PROVIDER_HEALTH_CHANGED_EVENT = "provider-health-changed";
/** Emitted when a spend budget crosses 80 % / 100 % (CCS-701). */
export const BUDGET_ALERT_EVENT = "budget-alert";

export function invalidateProxyState(queryClient: QueryClient) {
  for (const queryKey of [
    queryKeys.proxy.status,
    queryKeys.proxy.running,
    queryKeys.proxy.takeoverStatus,
    queryKeys.proxy.liveTakeoverActive,
    queryKeys.providerHealth.all,
  ]) {
    void queryClient.invalidateQueries({ queryKey });
  }
}

export function invalidateProviderHealth(queryClient: QueryClient) {
  void queryClient.invalidateQueries({
    queryKey: queryKeys.providerHealth.all,
  });
  void queryClient.invalidateQueries({
    queryKey: queryKeys.circuitBreaker.statsAll,
  });
}

/**
 * Turns backend proxy/health events into query invalidations (CCS-527), so
 * the UI updates right after a change instead of polling every 2–5 s.
 * Mount once (App).
 */
export function useProxyEvents() {
  const queryClient = useQueryClient();

  useEffect(() => {
    let disposed = false;
    const unlisteners: UnlistenFn[] = [];
    const subscribe = (event: string, handler: () => void) => {
      listen(event, handler)
        .then((unlisten) => {
          if (disposed) unlisten();
          else unlisteners.push(unlisten);
        })
        .catch((e) => console.error(`Failed to subscribe to ${event}`, e));
    };

    subscribe(PROXY_STATE_CHANGED_EVENT, () =>
      invalidateProxyState(queryClient),
    );
    subscribe(PROVIDER_HEALTH_CHANGED_EVENT, () =>
      invalidateProviderHealth(queryClient),
    );
    // The health dashboard shows budget spend per provider.
    subscribe(BUDGET_ALERT_EVENT, () =>
      queryClient.invalidateQueries({
        queryKey: queryKeys.providerHealth.all,
      }),
    );

    return () => {
      disposed = true;
      unlisteners.forEach((unlisten) => unlisten());
    };
  }, [queryClient]);
}
