import { useCallback } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import type { ProviderSwitchEvent } from "@/lib/api/providers";

type Translate = (key: string, options?: Record<string, unknown>) => string;

export const FAILOVER_TOAST_DURATION_MS = 8000;

export interface FailoverToastOptions {
  /** One id per app: repeated switches replace the toast instead of stacking. */
  id: string;
  duration: number;
}

/**
 * Toast arguments for a `provider-switched` event, or `null` when the event
 * must stay silent. Only `source === "failover"` notifies; manual, tray,
 * profile and `failoverEnabled` switches are initiated by the user.
 */
export function failoverToastArgs(
  event: ProviderSwitchEvent | null | undefined,
  t: Translate,
): [message: string, options: FailoverToastOptions] | null {
  if (!event || event.source !== "failover" || !event.appType) {
    return null;
  }
  const { appType } = event;
  const message = t("failover.switchedToast", {
    app: t(`apps.${appType}`, { defaultValue: appType }),
    name: event.providerName || event.providerId,
  });
  return [
    message,
    { id: `failover-${appType}`, duration: FAILOVER_TOAST_DURATION_MS },
  ];
}

/**
 * Returns a synchronous notifier that shows a warning toast when auto-failover
 * moved an app to another provider (requests now go to, and are billed by, a
 * different relay).
 *
 * It does not subscribe to anything itself: `useProviderEventBridge` owns the
 * single `provider-switched` subscription and calls the notifier from there.
 */
export function useFailoverNotifications(): (
  event: ProviderSwitchEvent | null | undefined,
) => void {
  const { t } = useTranslation();
  return useCallback(
    (event) => {
      const args = failoverToastArgs(event, t as Translate);
      if (args) {
        toast.warning(...args);
      }
    },
    [t],
  );
}
