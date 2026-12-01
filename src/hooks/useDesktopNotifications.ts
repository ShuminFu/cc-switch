import { useEffect, useMemo, useRef } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { useQueryClient, type QueryClient } from "@tanstack/react-query";
import { failoverApi } from "@/lib/api/failover";
import { providersListOptions, useSettingsQuery } from "@/lib/query";
import type { AppId } from "@/lib/api";
import { useTauriEvent } from "@/hooks/useTauriEvent";
import {
  NotificationService,
  isNotificationEnabled,
  type Notifier,
} from "@/lib/notifications/service";
import {
  createDesktopNotifier,
  toastNotifier,
} from "@/lib/notifications/notifiers";
import {
  healthSnapshot,
  isSyncConflictStatus,
  nearLimitTier,
  newlyOpenedBreakers,
} from "@/lib/notifications/detectors";
import {
  UPDATE_AVAILABLE_EVENT,
  lastAnnouncedUpdate,
} from "@/lib/notifications/updateAnnouncement";
import { BudgetAlertLedger, budgetAlertKey } from "@/lib/notifications/budget";
import type { NotificationSettings } from "@/types";
import type { BudgetAlert } from "@/types/routing";
import {
  LOW_BALANCE_EVENT,
  lowBalanceKey,
  lowBalanceMessage,
  type LowBalanceAlert,
} from "@/lib/notifications/lowBalance";

/** Apps whose providers sit behind the proxy's circuit breaker. */
const BREAKER_APPS = ["claude", "codex", "gemini"] as const;

/** Query keys (first element) of quota / usage results the footers show. */
const QUOTA_QUERY_ROOTS = new Set([
  "subscription",
  "copilot",
  "codex_oauth",
  "usage",
]);

const providerName = (
  queryClient: QueryClient,
  appType: string,
  providerId: string,
): string => {
  const data = queryClient.getQueryData(
    providersListOptions(appType as AppId).queryKey,
  );
  return data?.providers?.[providerId]?.name ?? providerId;
};

/**
 * Display name of a budget scope (CCS-1039): "All apps", the app's product
 * name ("Claude Code", not "claude") or the provider's name.
 */
export function budgetScopeLabel(
  scope: BudgetAlert["usage"]["scope"],
  t: TFunction,
  queryClient: QueryClient,
): string {
  switch (scope.kind) {
    case "global":
      return t("routing.budget.global");
    case "app":
      return t(`apps.${scope.app}`);
    default:
      return providerName(queryClient, scope.app, scope.providerId);
  }
}

/**
 * Turns backend events into desktop notifications (CCS-727): failover
 * switches, breakers opening, quotas near their limit, sync conflicts,
 * available updates, failed tray switches and spend budgets crossing
 * 80 % / 100 %. Each event can be switched off in Settings → Notifications.
 */
export function useDesktopNotifications(notifier?: Notifier) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: settings } = useSettingsQuery();
  const settingsRef = useRef<NotificationSettings | undefined>(undefined);
  settingsRef.current = settings?.notifications;

  const service = useMemo(
    () =>
      new NotificationService({
        notifier: notifier ?? createDesktopNotifier(),
        fallback: toastNotifier,
        getSettings: () => settingsRef.current,
      }),
    [notifier],
  );

  // ----- failover switch -------------------------------------------------
  useTauriEvent<{ appType: string; providerId: string; source?: string }>(
    "provider-switched",
    (payload) => {
      if (payload?.source !== "failover") return;
      void service.notify("failoverSwitch", {
        title: t("notifications.desktop.failoverSwitchTitle"),
        body: t("notifications.desktop.failoverSwitchBody", {
          app: payload.appType,
          provider: providerName(
            queryClient,
            payload.appType,
            payload.providerId,
          ),
        }),
      });
    },
  );

  // ----- circuit breaker opened -----------------------------------------
  const healthRef = useRef(new Map<string, Map<string, boolean>>());
  useEffect(() => {
    let active = true;
    for (const app of BREAKER_APPS) {
      failoverApi
        .getAllProviderHealth(app)
        .then((list) => {
          if (active) healthRef.current.set(app, healthSnapshot(list));
        })
        .catch(() => {
          if (active) healthRef.current.set(app, new Map());
        });
    }
    return () => {
      active = false;
    };
  }, []);

  useTauriEvent("provider-health-changed", async () => {
    if (!isNotificationEnabled(settingsRef.current, "breakerOpen")) return;
    for (const app of BREAKER_APPS) {
      let list;
      try {
        list = await failoverApi.getAllProviderHealth(app);
      } catch {
        continue;
      }
      const opened = newlyOpenedBreakers(healthRef.current.get(app), list);
      healthRef.current.set(app, healthSnapshot(list));
      for (const health of opened) {
        void service.notify(
          "breakerOpen",
          {
            title: t("notifications.desktop.breakerOpenTitle"),
            body: t("notifications.desktop.breakerOpenBody", {
              app,
              provider: providerName(queryClient, app, health.provider_id),
            }),
          },
          { key: `${app}:${health.provider_id}` },
        );
      }
    }
  });

  // ----- quota near its limit (results the footers already fetch) --------
  useEffect(() => {
    const nearLimit = new Set<string>();
    return queryClient.getQueryCache().subscribe((event) => {
      if (event.type !== "updated" || event.action.type !== "success") return;
      const { queryKey, queryHash } = event.query;
      if (!QUOTA_QUERY_ROOTS.has(String(queryKey[0]))) return;
      const tier = nearLimitTier(event.query.state.data);
      if (!tier) {
        nearLimit.delete(queryHash);
        return;
      }
      // Once per crossing: again only after it dropped below the limit.
      if (nearLimit.has(queryHash)) return;
      nearLimit.add(queryHash);
      const [root, first, second] = queryKey as string[];
      const subject =
        root === "usage"
          ? providerName(queryClient, second, first)
          : String(second ?? root);
      void service.notify(
        "quotaNearLimit",
        {
          title: t("notifications.desktop.quotaNearLimitTitle"),
          body: t("notifications.desktop.quotaNearLimitBody", {
            name: subject,
            tier: tier.name,
            percent: tier.percent,
          }),
        },
        { key: queryHash },
      );
    });
  }, [queryClient, service, t]);

  // ----- sync conflict (auto-sync paused) --------------------------------
  const notifySyncConflict = (payload: unknown) => {
    if (!isSyncConflictStatus(payload)) return;
    void service.notify(
      "syncConflict",
      {
        title: t("notifications.desktop.syncConflictTitle"),
        body: t("notifications.desktop.syncConflictBody"),
      },
      // The settings page shows the conflict in-app.
      { fallback: false },
    );
  };
  useTauriEvent("webdav-sync-status-updated", notifySyncConflict);
  useTauriEvent("s3-sync-status-updated", notifySyncConflict);

  // ----- update available -------------------------------------------------
  useEffect(() => {
    const notifyUpdate = (version: string) =>
      void service.notify(
        "updateAvailable",
        {
          title: t("notifications.desktop.updateAvailableTitle"),
          body: t("notifications.desktop.updateAvailableBody", { version }),
        },
        // The header shows the update badge in-app.
        { key: version, fallback: false },
      );
    const pending = lastAnnouncedUpdate();
    if (pending) notifyUpdate(pending);
    const onUpdate = (event: Event) =>
      notifyUpdate((event as CustomEvent<string>).detail);
    window.addEventListener(UPDATE_AVAILABLE_EVENT, onUpdate);
    return () => window.removeEventListener(UPDATE_AVAILABLE_EVENT, onUpdate);
  }, [service, t]);

  // ----- spend budget crossed 80 % / 100 % (CCS-701) ----------------------
  const budgetLedger = useRef<BudgetAlertLedger | null>(null);
  useTauriEvent<BudgetAlert>("budget-alert", (alert) => {
    if (!alert?.usage) return;
    if (!isNotificationEnabled(settingsRef.current, "budgetAlert")) return;
    budgetLedger.current ??= new BudgetAlertLedger();
    // Once per crossing and calendar period, across restarts.
    const now = new Date();
    if (!budgetLedger.current.claim(alert, now)) return;
    const { usage, threshold } = alert;
    const scope = budgetScopeLabel(usage.scope, t, queryClient);
    const exhausted = threshold >= 100;
    void service.notify(
      "budgetAlert",
      {
        title: t(
          exhausted
            ? "notifications.desktop.budgetExhaustedTitle"
            : "notifications.desktop.budgetWarningTitle",
        ),
        body: t(
          exhausted
            ? "routing.budget.alertExhausted"
            : "routing.budget.alertWarning",
          {
            scope,
            period: t(`routing.budget.period.${usage.period}`),
            spent: usage.spentUsd.toFixed(2),
            limit: usage.limitUsd.toFixed(2),
          },
        ),
      },
      // useAppEventBridge already shows the alert as a toast.
      { key: budgetAlertKey(alert, now), fallback: false },
    );
  });

  // ----- balance below the routing threshold (CCS-1307) ------------------
  useTauriEvent<LowBalanceAlert>(LOW_BALANCE_EVENT, (alert) => {
    if (!alert?.providerId) return;
    if (!isNotificationEnabled(settingsRef.current, "lowBalance")) return;
    void service.notify("lowBalance", lowBalanceMessage(alert, t), {
      key: lowBalanceKey(alert),
      // useAppEventBridge already shows the alert as a toast.
      fallback: false,
    });
  });

  // ----- tray switch failed ----------------------------------------------
  useTauriEvent<{ appType: string; providerId: string; error: string }>(
    "tray-switch-failed",
    (payload) => {
      void service.notify(
        "switchFailed",
        {
          title: t("notifications.traySwitchFailed"),
          body: payload?.error,
        },
        // useAppEventBridge already shows the failure as a toast.
        { fallback: false },
      );
    },
  );
}
