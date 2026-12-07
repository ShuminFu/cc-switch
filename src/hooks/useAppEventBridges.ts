import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { providersApi, type AppId, type ProviderSwitchEvent } from "@/lib/api";
import { invalidateAfterProfileApplied } from "@/lib/query/profiles";
import { useTauriEvent } from "./useTauriEvent";

interface SyncStatusUpdatedPayload {
  source?: string;
  status?: string;
  error?: string;
  deviceName?: string | null;
  firstOccurrence?: boolean;
}

interface UseAppEventBridgesOptions {
  activeApp: AppId;
  /** Refetches the provider list of `activeApp`. */
  refetchProviders: () => Promise<unknown>;
}

/**
 * App-wide backend events (tray / deep link / background sync) that refresh
 * caches or surface toasts in the main window.
 */
export function useAppEventBridges({
  activeApp,
  refetchProviders,
}: UseAppEventBridgesOptions) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();

  useTauriEvent<ProviderSwitchEvent | null | undefined>(
    "provider-switched",
    async (event) => {
      if (event?.appType === activeApp) {
        await refetchProviders();
      }
    },
  );

  useTauriEvent("universal-provider-synced", async () => {
    await queryClient.invalidateQueries({ queryKey: ["providers"] });
    try {
      await providersApi.updateTrayMenu();
    } catch (error) {
      console.error("[useAppEventBridges] Failed to update tray menu", error);
    }
  });

  // 应用项目后刷新相关缓存（providers 由既有 provider-switched 监听承接）
  useTauriEvent("profile-applied", async () => {
    await invalidateAfterProfileApplied(queryClient);
  });

  useTauriEvent<SyncStatusUpdatedPayload | null | undefined>(
    "webdav-sync-status-updated",
    async (payload) => {
      const statusPayload = payload ?? {};
      await queryClient.invalidateQueries({ queryKey: ["settings"] });
      if (statusPayload.source !== "auto") {
        return;
      }
      if (statusPayload.status === "conflict") {
        if (statusPayload.firstOccurrence) {
          toast.warning(
            t("settings.webdavSync.autoSyncConflictToast", {
              device: statusPayload.deviceName || t("common.unknown"),
            }),
          );
        }
        return;
      }
      if (statusPayload.status !== "error") {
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
      await queryClient.invalidateQueries({ queryKey: ["settings"] });
      if (statusPayload.source !== "auto") {
        return;
      }
      if (statusPayload.status === "conflict") {
        if (statusPayload.firstOccurrence) {
          toast.warning(
            t("settings.s3Sync.autoSyncConflictToast", {
              device: statusPayload.deviceName || t("common.unknown"),
            }),
          );
        }
        return;
      }
      if (statusPayload.status !== "error") {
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
          defaultValue: `当前供应商 ${payload.providerName} 是官方供应商，建议切换到第三方供应商后再使用代理接管`,
        }),
        { duration: 8000 },
      );
    },
  );
}
