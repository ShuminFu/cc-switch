import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "@/lib/toast";
import { invoke } from "@/lib/tauri";
import { providersApi, type AppId, type ProviderSwitchEvent } from "@/lib/api";
import { useTauriEvent } from "@/hooks/useTauriEvent";
import { useUsageCacheBridge } from "@/hooks/useUsageCacheBridge";
import { useProxyEventBridge } from "@/hooks/useProxyEventBridge";

interface SyncStatusUpdatedPayload {
  source?: string;
  status?: string;
  error?: string;
}

interface SkillsMigrationResult {
  count: number;
  error?: string;
}

export interface AppEventBridgesOptions {
  activeApp: AppId;
  /** Refetches the active app's providers. */
  refetchProviders: () => Promise<unknown>;
}

/**
 * Global backend → UI bridges for the app shell (FE-03): Tauri event
 * listeners that refresh caches or show toasts, plus the one-shot startup
 * migration notices.
 */
export function useAppEventBridges({
  activeApp,
  refetchProviders,
}: AppEventBridgesOptions): void {
  const { t } = useTranslation();
  const queryClient = useQueryClient();

  useUsageCacheBridge();
  useProxyEventBridge();

  useEffect(() => {
    let unsubscribe: (() => void) | undefined;
    let active = true;

    const setupListener = async () => {
      try {
        const off = await providersApi.onSwitched(
          async (event: ProviderSwitchEvent) => {
            if (event.appType === activeApp) {
              await refetchProviders();
            }
          },
        );
        if (!active) {
          off();
          return;
        }
        unsubscribe = off;
      } catch (error) {
        console.error("[App] Failed to subscribe provider switch event", error);
      }
    };

    void setupListener();
    return () => {
      active = false;
      unsubscribe?.();
    };
  }, [activeApp, refetchProviders]);

  useTauriEvent("universal-provider-synced", async () => {
    await queryClient.invalidateQueries({ queryKey: ["providers"] });
    try {
      await providersApi.updateTrayMenu();
    } catch (error) {
      console.error("[App] Failed to update tray menu", error);
    }
  });

  // After a profile is applied, refresh the affected caches. Providers are
  // covered by the provider-switched listener; the proxy state is written to
  // the DB by the backend directly (not via a mutation), so refresh it here.
  useTauriEvent("profile-applied", async () => {
    await queryClient.invalidateQueries({ queryKey: ["profiles"] });
    await queryClient.invalidateQueries({ queryKey: ["mcp", "all"] });
    await queryClient.invalidateQueries({ queryKey: ["skills"] });
    await queryClient.invalidateQueries({ queryKey: ["proxyTakeoverStatus"] });
    await queryClient.invalidateQueries({ queryKey: ["proxyStatus"] });
    await queryClient.invalidateQueries({
      queryKey: ["providers", "claude-desktop"],
    });
  });

  const handleSyncStatus = async (
    payload: SyncStatusUpdatedPayload | null | undefined,
    toastKey: string,
  ) => {
    const statusPayload = payload ?? {};
    await queryClient.invalidateQueries({ queryKey: ["settings"] });
    if (statusPayload.source !== "auto" || statusPayload.status !== "error") {
      return;
    }
    toast.error(
      t(toastKey, {
        error: statusPayload.error || t("common.unknown"),
      }),
    );
  };

  useTauriEvent<SyncStatusUpdatedPayload | null | undefined>(
    "webdav-sync-status-updated",
    (payload) =>
      handleSyncStatus(payload, "settings.webdavSync.autoSyncFailedToast"),
  );

  useTauriEvent<SyncStatusUpdatedPayload | null | undefined>(
    "s3-sync-status-updated",
    (payload) =>
      handleSyncStatus(payload, "settings.s3Sync.autoSyncFailedToast"),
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

  useEffect(() => {
    const checkMigration = async () => {
      try {
        const migrated = await invoke<boolean>("get_migration_result");
        if (migrated) {
          toast.success(t("migration.success"), { closeButton: true });
        }
      } catch (error) {
        console.error("[App] Failed to check migration result:", error);
      }
    };

    void checkMigration();
  }, [t]);

  useEffect(() => {
    const checkSkillsMigration = async () => {
      try {
        const result = await invoke<SkillsMigrationResult | null>(
          "get_skills_migration_result",
        );
        if (result?.error) {
          toast.error(t("migration.skillsFailed"), {
            description: t("migration.skillsFailedDescription"),
            closeButton: true,
          });
          console.error("[App] Skills SSOT migration failed:", result.error);
          return;
        }
        if (result && result.count > 0) {
          toast.success(t("migration.skillsSuccess", { count: result.count }), {
            closeButton: true,
          });
          await queryClient.invalidateQueries({ queryKey: ["skills"] });
        }
      } catch (error) {
        console.error("[App] Failed to check skills migration result:", error);
      }
    };

    void checkSkillsMigration();
  }, [t, queryClient]);
}
