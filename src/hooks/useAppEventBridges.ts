import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { providersApi, type AppId, type ProviderSwitchEvent } from "@/lib/api";
import { useTauriEvent } from "@/hooks/useTauriEvent";
import { getAppLabel, isAppId } from "@/config/appConfig";
import {
  invalidateSettings,
  mcpKeys,
  profileKeys,
  providerKeys,
  proxyKeys,
  skillKeys,
} from "@/lib/query/keys";

interface McpProjectionSkip {
  app: string;
  id: string;
  reason: string;
}

interface TakeoverRestoreFailure {
  appType: string;
  error: string;
  enabledKept: boolean;
}

interface SyncStatusUpdatedPayload {
  source?: string;
  status?: string;
  error?: string;
}

/**
 * Backend → frontend event listeners for the app shell: provider switches
 * from the tray, universal-provider sync, profile application, cloud-sync
 * status and proxy warnings. All go through useTauriEvent, which removes a
 * listener that resolves after unmount.
 */
export function useAppEventBridges(
  activeApp: AppId,
  refetchProviders: () => Promise<unknown>,
) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();

  useTauriEvent<ProviderSwitchEvent>("provider-switched", async (event) => {
    // The switch also rewrote currentProvider* in settings; keep the cached
    // settings fresh (open forms keep pending edits, see useSettingsForm).
    await invalidateSettings(queryClient);
    if (event.appType === activeApp) {
      await refetchProviders();
    }
  });

  useTauriEvent("universal-provider-synced", async () => {
    await queryClient.invalidateQueries({ queryKey: providerKeys.all });
    try {
      await providersApi.updateTrayMenu();
    } catch (error) {
      console.error("[App] Failed to update tray menu", error);
    }
  });

  // 应用项目后刷新相关缓存（providers 由既有 provider-switched 监听承接；
  // proxy 状态由后端直接改 DB，不走 mutation，必须显式刷新）
  useTauriEvent("profile-applied", async () => {
    await queryClient.invalidateQueries({ queryKey: profileKeys.all });
    await queryClient.invalidateQueries({ queryKey: mcpKeys.list });
    await queryClient.invalidateQueries({ queryKey: skillKeys.all });
    await queryClient.invalidateQueries({ queryKey: proxyKeys.takeoverStatus });
    await queryClient.invalidateQueries({ queryKey: proxyKeys.status });
    await queryClient.invalidateQueries({
      queryKey: providerKeys.list("claude-desktop"),
    });
  });

  const handleSyncStatus =
    (failedToastKey: string, conflictToastId: string) =>
    async (payload: SyncStatusUpdatedPayload | null | undefined) => {
      const statusPayload = payload ?? {};
      await invalidateSettings(queryClient);
      if (
        statusPayload.source === "auto" &&
        statusPayload.status === "conflict"
      ) {
        // The backend emits one conflict event per episode and then pauses
        // auto upload; a stable id also collapses any racing duplicates into
        // a single toast.
        toast.warning(t("settings.syncConflict.toast"), {
          id: conflictToastId,
          duration: 8000,
        });
        return;
      }
      if (statusPayload.source !== "auto" || statusPayload.status !== "error") {
        return;
      }
      toast.error(
        t(failedToastKey, {
          error: statusPayload.error || t("common.unknown"),
        }),
      );
    };

  useTauriEvent<SyncStatusUpdatedPayload | null | undefined>(
    "webdav-sync-status-updated",
    handleSyncStatus(
      "settings.webdavSync.autoSyncFailedToast",
      "webdav-sync-conflict",
    ),
  );

  useTauriEvent<SyncStatusUpdatedPayload | null | undefined>(
    "s3-sync-status-updated",
    handleSyncStatus("settings.s3Sync.autoSyncFailedToast", "s3-sync-conflict"),
  );

  // A tray switch/Auto click or project click (`scope`) failed: the backend
  // already resynced the tray menu; tell the user, since the click itself
  // gives no feedback.
  useTauriEvent<{ appType?: string; scope?: string; message: string }>(
    "tray-action-failed",
    async (payload) => {
      await invalidateSettings(queryClient);
      await queryClient.invalidateQueries({ queryKey: providerKeys.all });
      await queryClient.invalidateQueries({ queryKey: proxyKeys.status });
      await queryClient.invalidateQueries({
        queryKey: proxyKeys.takeoverStatus,
      });
      if (payload?.scope) {
        await queryClient.invalidateQueries({ queryKey: profileKeys.all });
      }
      toast.error(
        t("notifications.trayActionFailed", {
          error: payload?.message || t("common.unknown"),
        }),
        { duration: 8000 },
      );
    },
  );

  // A project applied from the tray only partly applied (skipped providers,
  // failed toggles): list the warnings, as an apply from the window does.
  useTauriEvent<{ warnings?: string[] } | null | undefined>(
    "tray-profile-warnings",
    (payload) => {
      const warnings = payload?.warnings ?? [];
      if (warnings.length === 0) return;
      toast.warning(
        t("profiles.applyWarnings", {
          warningCount: warnings.length,
          details: warnings.join("\n"),
        }),
        { closeButton: true, duration: 10000 },
      );
    },
  );

  // Servers whose stored definition is invalid are skipped when the backend
  // writes an app's live MCP config; tell the user instead of only logging.
  useTauriEvent<McpProjectionSkip[] | null | undefined>(
    "mcp-projection-skipped",
    (skips) => {
      if (!Array.isArray(skips) || skips.length === 0) return;
      const message =
        skips.length === 1
          ? t("mcp.msg.projectionSkipped", { ...skips[0] })
          : t("mcp.msg.projectionSkippedMany", {
              count: skips.length,
              list: skips.map((s) => `${s.id} (${s.app})`).join(", "),
            });
      toast.warning(message, { id: "mcp-projection-skipped", duration: 8000 });
    },
  );

  // Launch could not take apps over again. A server that did not start keeps
  // their takeover on (the next launch retries); a broken live config turned
  // that app's takeover off.
  useTauriEvent<{ failures?: TakeoverRestoreFailure[] } | null | undefined>(
    "proxy-takeover-restore-failed",
    async (payload) => {
      const failures = payload?.failures ?? [];
      if (failures.length === 0) return;
      await queryClient.invalidateQueries({ queryKey: proxyKeys.status });
      await queryClient.invalidateQueries({
        queryKey: proxyKeys.takeoverStatus,
      });
      const apps = failures
        .map(({ appType }) =>
          isAppId(appType) ? getAppLabel(appType) : appType,
        )
        .join(", ");
      const error = [...new Set(failures.map((f) => f.error))].join("; ");
      toast.error(
        t("notifications.proxyTakeoverRestoreFailed", { apps, error }),
        {
          id: "proxy-takeover-restore-failed",
          description: failures.some((f) => f.enabledKept)
            ? t("notifications.proxyTakeoverRestoreKept")
            : undefined,
          duration: 10000,
        },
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
