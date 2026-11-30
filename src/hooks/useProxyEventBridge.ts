import { useEffect } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { useQueryClient } from "@tanstack/react-query";

/** Query keys that mirror backend proxy state. */
export const PROXY_STATE_QUERY_KEYS = [
  ["proxyStatus"],
  ["proxyRunning"],
  ["liveTakeoverActive"],
  ["proxyTakeoverStatus"],
  ["claudeDesktopStatus"],
  ["circuitBreakerStats"],
  ["providerHealth"],
  ["providerStatuses"],
] as const;

/** Safety-net polling interval once events drive updates (FE-09). */
export const PROXY_STATE_SAFETY_POLL_MS = 60_000;

/**
 * Refresh proxy-related queries when the backend reports a change
 * (`proxy-state-changed`, debounced 200 ms, or `provider-switched`) instead of
 * polling every few seconds (FE-09). Mount once at the app root.
 */
export function useProxyEventBridge() {
  const queryClient = useQueryClient();

  useEffect(() => {
    const unlisteners: UnlistenFn[] = [];
    let disposed = false;
    const refresh = () => {
      for (const queryKey of PROXY_STATE_QUERY_KEYS) {
        void queryClient.invalidateQueries({ queryKey: [...queryKey] });
      }
    };

    for (const event of ["proxy-state-changed", "provider-switched"]) {
      listen(event, refresh)
        .then((off) => {
          if (disposed) off();
          else unlisteners.push(off);
        })
        .catch((e) =>
          console.error(`[useProxyEventBridge] listen ${event}`, e),
        );
    }

    return () => {
      disposed = true;
      unlisteners.forEach((off) => off());
    };
  }, [queryClient]);
}
