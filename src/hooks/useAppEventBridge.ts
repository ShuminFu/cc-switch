import { useEffect } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { providersApi, type AppId, type ProviderSwitchEvent } from "@/lib/api";
import { queryKeys } from "@/lib/query/keys";
import { useTauriEvent } from "@/hooks/useTauriEvent";
import { logger } from "@/lib/log";

interface SyncStatusUpdatedPayload {
  source?: string;
  status?: string;
  error?: string;
}

/**
 * Backend → frontend event bridge (REF-14, extracted from App.tsx):
 * refreshes caches and shows toasts for provider switches, universal-provider
 * syncs, profile applications, sync status updates and proxy warnings.
 */
export function useAppEventBridge(
  activeApp: AppId,
  refetch: () => Promise<unknown>,
) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();

  useEffect(() => {
    let unsubscribe: (() => void) | undefined;
    let active = true;

    const setupListener = async () => {
      try {
        const off = await providersApi.onSwitched(
          async (event: ProviderSwitchEvent) => {
            if (event.appType === activeApp) {
              await refetch();
            }
          },
        );
        if (!active) {
          off();
          return;
        }
        unsubscribe = off;
      } catch (error) {
        logger.error("[App] Failed to subscribe provider switch event", error);
      }
    };

    void setupListener();
    return () => {
      active = false;
      unsubscribe?.();
    };
  }, [activeApp, refetch]);

  useTauriEvent("universal-provider-synced", async () => {
    await queryClient.invalidateQueries({ queryKey: queryKeys.providers.all });
    try {
      await providersApi.updateTrayMenu();
    } catch (error) {
      logger.error("[App] Failed to update tray menu", error);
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
      queryKey: queryKeys.providers.byApp("claude-desktop"),
    });
  });

  useTauriEvent<SyncStatusUpdatedPayload | null | undefined>(
    "webdav-sync-status-updated",
    async (payload) => {
      const statusPayload = payload ?? {};
      await queryClient.invalidateQueries({ queryKey: queryKeys.settings });
      // FIX-24: auto-sync paused on a conflict; the sync card offers the fix.
      if (statusPayload.status === "conflict") {
        toast.warning(t("settings.syncConflict.bannerTitle"));
        return;
      }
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
      // FIX-24: auto-sync paused on a conflict; the sync card offers the fix.
      if (statusPayload.status === "conflict") {
        toast.warning(t("settings.syncConflict.bannerTitle"));
        return;
      }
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
