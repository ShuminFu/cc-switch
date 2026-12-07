import { useQueryClient } from "@tanstack/react-query";
import type { ProviderSwitchEvent } from "@/lib/api/providers";
import { useTauriEvent } from "@/hooks/useTauriEvent";
import { useFailoverNotifications } from "@/hooks/useFailoverNotifications";

/** Payload of the backend `proxy-flags-changed` event (tray provider click). */
export interface ProxyFlagsChangedEvent {
  appType: string;
  proxyEnabled?: boolean;
  autoFailoverEnabled?: boolean;
  providerId?: string;
}

/**
 * Bridges backend provider/proxy events into the TanStack Query cache.
 *
 * - `provider-switched` (tray, failover, profile apply, failover enable):
 *   invalidates the event app's provider list, whether or not that app is
 *   the one currently shown (the active query refetches immediately; the
 *   others refetch when shown). Failover switches also show a toast
 *   (`useFailoverNotifications`), from this same subscription.
 * - `proxy-flags-changed` (tray click turns auto-failover off): invalidates
 *   that app's failover flag and proxy config plus the proxy status, so the
 *   FailoverToggle and provider actions reflect the change without a focus
 *   change.
 *
 * Handlers stay synchronous (invalidations are fire-and-forget) so nothing
 * else hooked on the same event is delayed.
 *
 * Mount once, in App.
 */
export function useProviderEventBridge(): void {
  const queryClient = useQueryClient();
  const notifyFailover = useFailoverNotifications();

  useTauriEvent<ProviderSwitchEvent | null | undefined>(
    "provider-switched",
    (event) => {
      if (!event?.appType) return;
      void queryClient.invalidateQueries({
        queryKey: ["providers", event.appType],
      });
      notifyFailover(event);
    },
  );

  useTauriEvent<ProxyFlagsChangedEvent | null | undefined>(
    "proxy-flags-changed",
    (event) => {
      if (!event?.appType) return;
      void queryClient.invalidateQueries({
        queryKey: ["autoFailoverEnabled", event.appType],
      });
      void queryClient.invalidateQueries({
        queryKey: ["appProxyConfig", event.appType],
      });
      void queryClient.invalidateQueries({ queryKey: ["proxyStatus"] });
    },
  );
}
