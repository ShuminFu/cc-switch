import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import type { Provider } from "@/types";
import type { AppId } from "@/lib/api";
import { announce } from "@/lib/announce";

interface ShellState {
  activeApp: AppId;
  providers: Record<string, Provider>;
  currentProviderId: string;
  /** False while the list still shows the previous app's placeholder data. */
  providersReady: boolean;
  isProxyRunning: boolean;
  takeoverEnabled: boolean;
}

/**
 * Announces app switches, provider switches (from the UI, the tray or a
 * failover) and proxy state changes in the live region (CCS-733).
 */
export function useShellAnnouncements({
  activeApp,
  providers,
  currentProviderId,
  providersReady,
  isProxyRunning,
  takeoverEnabled,
}: ShellState) {
  const { t } = useTranslation();
  const prev = useRef<{
    app: AppId;
    providerId: string | null;
    proxy: boolean;
    takeover: boolean;
  } | null>(null);

  useEffect(() => {
    const appName = t(`apps.${activeApp}`);
    const before = prev.current;
    const providerId =
      providersReady && currentProviderId ? currentProviderId : null;
    if (before) {
      if (before.app !== activeApp) {
        announce(t("a11y.appChanged", { app: appName }));
      } else if (
        providerId &&
        before.providerId &&
        providerId !== before.providerId
      ) {
        announce(
          t("a11y.providerActive", {
            name: providers[providerId]?.name ?? providerId,
            app: appName,
          }),
        );
      }
      if (before.proxy !== isProxyRunning) {
        announce(
          isProxyRunning ? t("a11y.proxyStarted") : t("a11y.proxyStopped"),
        );
      } else if (
        before.app === activeApp &&
        before.takeover !== takeoverEnabled
      ) {
        announce(
          takeoverEnabled
            ? t("a11y.takeoverOn", { app: appName })
            : t("a11y.takeoverOff", { app: appName }),
        );
      }
    }
    prev.current = {
      app: activeApp,
      // Keep the last known provider while the new list loads.
      providerId:
        providerId ?? (before?.app === activeApp ? before.providerId : null),
      proxy: isProxyRunning,
      takeover: takeoverEnabled,
    };
  }, [
    t,
    activeApp,
    providers,
    currentProviderId,
    providersReady,
    isProxyRunning,
    takeoverEnabled,
  ]);
}
