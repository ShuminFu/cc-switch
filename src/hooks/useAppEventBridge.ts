import { useTranslation } from "react-i18next";
import { useQueryClient, type QueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { providersApi, type ProviderSwitchEvent } from "@/lib/api";
import { queryKeys } from "@/lib/query/keys";
import { invalidateAfterDataReplace } from "@/lib/query/invalidation";
import { useTauriEvent } from "@/hooks/useTauriEvent";
import {
  budgetScopeLabel,
  useDesktopNotifications,
} from "@/hooks/useDesktopNotifications";
import type { BudgetAlert } from "@/types/routing";
import {
  LOW_BALANCE_EVENT,
  lowBalanceMessage,
  type LowBalanceAlert,
} from "@/lib/notifications/lowBalance";

interface SyncStatusUpdatedPayload {
  source?: string;
  status?: string;
  error?: string;
}

/**
 * Everything a provider switch can change (CCS-1031): the switched app's
 * list (whichever app is active; the tray and mini switcher switch any app),
 * the switch history, the quick-switch entries and the health dashboard.
 */
export function invalidateAfterSwitch(
  queryClient: QueryClient,
  event: ProviderSwitchEvent,
): Promise<unknown> {
  return Promise.all(
    [
      queryKeys.providers.list(event.appType),
      queryKeys.switchHistory.all,
      queryKeys.quickSwitch.entries,
      queryKeys.providerHealth.dashboard,
    ].map((queryKey) => queryClient.invalidateQueries({ queryKey })),
  );
}

/**
 * Bridges backend (Tauri) events into the query cache and toasts
 * (extracted from App.tsx, CCS-213). Every subscription is registered once
 * for the window's lifetime, so no event is missed while the active app
 * changes.
 */
export function useAppEventBridge() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  // Desktop notifications for the same events (CCS-727).
  useDesktopNotifications();

  useTauriEvent<ProviderSwitchEvent>("provider-switched", (event) =>
    invalidateAfterSwitch(queryClient, event).then(() => undefined),
  );

  // CCS-701: a spend budget crossed 80 % / 100 %.
  useTauriEvent<BudgetAlert>("budget-alert", (alert) => {
    const { usage, threshold } = alert;
    const scope = budgetScopeLabel(usage.scope, t, queryClient);
    const message = t(
      threshold >= 100
        ? "routing.budget.alertExhausted"
        : "routing.budget.alertWarning",
      {
        scope,
        period: t(`routing.budget.period.${usage.period}`),
        spent: usage.spentUsd.toFixed(2),
        limit: usage.limitUsd.toFixed(2),
      },
    );
    if (threshold >= 100) {
      toast.error(message);
    } else {
      toast.warning(message);
    }
    void queryClient.invalidateQueries({ queryKey: queryKeys.routing.all });
  });

  // CCS-1307: a provider's balance fell below its routing threshold.
  useTauriEvent<LowBalanceAlert>(LOW_BALANCE_EVENT, (alert) => {
    if (!alert?.providerId) return;
    const { title, body } = lowBalanceMessage(alert, t);
    toast.warning(title, { description: body });
  });

  useTauriEvent("universal-provider-synced", async () => {
    await queryClient.invalidateQueries({ queryKey: queryKeys.providers.all });
    try {
      await providersApi.updateTrayMenu();
    } catch (error) {
      console.error("[App] Failed to update tray menu", error);
    }
  });

  // 应用项目后刷新相关缓存（providers 由既有 provider-switched 监听承接；
  // proxy 状态由后端直接改 DB，不走 mutation，必须显式刷新）
  useTauriEvent("profile-applied", async () => {
    await queryClient.invalidateQueries({ queryKey: queryKeys.profiles });
    await queryClient.invalidateQueries({ queryKey: queryKeys.mcp.all });
    await queryClient.invalidateQueries({ queryKey: queryKeys.skills.all });
    await queryClient.invalidateQueries({
      queryKey: queryKeys.proxy.takeoverStatus,
    });
    await queryClient.invalidateQueries({ queryKey: queryKeys.proxy.status });
    await queryClient.invalidateQueries({
      queryKey: queryKeys.providers.list("claude-desktop"),
    });
  });

  useTauriEvent<SyncStatusUpdatedPayload | null | undefined>(
    "webdav-sync-status-updated",
    async (payload) => {
      const statusPayload = payload ?? {};
      await queryClient.invalidateQueries({ queryKey: queryKeys.settings });
      if (statusPayload.source !== "auto" || statusPayload.status !== "error") {
        return;
      }
      toast.error(
        t("settings.webdavSync.autoSyncFailedToast", {
          error: statusPayload.error || t("common.unknown"),
        }),
      );
    },
  );

  useTauriEvent<SyncStatusUpdatedPayload | null | undefined>(
    "s3-sync-status-updated",
    async (payload) => {
      const statusPayload = payload ?? {};
      await queryClient.invalidateQueries({ queryKey: queryKeys.settings });
      if (statusPayload.source !== "auto" || statusPayload.status !== "error") {
        return;
      }
      toast.error(
        t("settings.s3Sync.autoSyncFailedToast", {
          error: statusPayload.error || t("common.unknown"),
        }),
      );
    },
  );

  // CCS-1018: an upload merged another device's rows into the database and
  // re-synced the live files; everything shown may be stale.
  useTauriEvent("sync-remote-merged", async () => {
    await invalidateAfterDataReplace(queryClient);
  });

  // Tray switches have no window to report into (CCS-524).
  useTauriEvent<{ appType: string; providerId: string; error: string }>(
    "tray-switch-failed",
    (payload) => {
      toast.error(t("notifications.traySwitchFailed"), {
        description: payload.error,
        duration: 8000,
      });
    },
  );

  useTauriEvent<{ appType: string; providerId: string; warnings: string[] }>(
    "tray-switch-warnings",
    (payload) => {
      toast.warning(t("notifications.traySwitchWarnings"), {
        description: payload.warnings.join("\n"),
        duration: 8000,
      });
    },
  );

  useTauriEvent<{ appType: string; providerName: string }>(
    "proxy-official-warning",
    (payload) => {
      toast.warning(
        t("notifications.proxyOfficialWarning", {
          name: payload.providerName,
        }),
        { duration: 8000 },
      );
    },
  );
}
