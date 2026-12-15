import { createElement, useEffect, useRef } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { toast } from "sonner";
import {
  providersApi,
  proxyApi,
  type AppId,
  type ProviderSwitchEvent,
} from "@/lib/api";
import type { TakeoverRestoreFailure } from "@/types/proxy";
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

interface SyncStatusUpdatedPayload {
  source?: string;
  status?: string;
  error?: string;
}

/** Whether the main window is on screen; true when that cannot be read. */
async function isWindowVisible(): Promise<boolean> {
  try {
    return await getCurrentWindow().isVisible();
  } catch {
    return true;
  }
}

/** Call `onFocus` each time the main window gains focus. */
async function onWindowFocus(onFocus: () => void): Promise<UnlistenFn> {
  return getCurrentWindow().onFocusChanged(({ payload: focused }) => {
    if (focused) onFocus();
  });
}

/**
 * Backend → frontend event listeners for the app shell: provider switches
 * from the tray, universal-provider sync, profile application, cloud-sync
 * status and proxy warnings. All but the launch restore failures go through
 * useTauriEvent, which removes a listener that resolves after unmount.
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
          count: warnings.length,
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

  // Launch could not take apps over again. A server that did not start, or an
  // IO error, keeps their takeover on (the next launch retries); a broken live
  // config turned that app's takeover off. The backend keeps the failures until
  // they are taken, because launch can report them before this listener exists;
  // the event is only a hint to take them, so each is shown once. A toast shown
  // while the window is hidden (silent startup) would time out unseen, so they
  // are only taken while it is visible, else the next time it gains focus.
  const tRef = useRef(t);
  tRef.current = t;
  useEffect(() => {
    let disposed = false;
    let waitingForWindow = false;
    const showRestoreFailures = async () => {
      if (!(await isWindowVisible())) {
        waitingForWindow = true;
        return;
      }
      waitingForWindow = false;
      let failures: TakeoverRestoreFailure[];
      try {
        failures = await proxyApi.takeTakeoverRestoreFailures();
      } catch (error) {
        console.error("Failed to take takeover restore failures", error);
        return;
      }
      if (failures.length === 0) return;
      await queryClient.invalidateQueries({ queryKey: proxyKeys.status });
      await queryClient.invalidateQueries({
        queryKey: proxyKeys.takeoverStatus,
      });
      const translate = tRef.current;
      const apps = failures
        .map(({ appType }) =>
          isAppId(appType) ? getAppLabel(appType) : appType,
        )
        .join(", ");
      const reason = [
        ...new Set(
          failures.map((f) =>
            translate(`notifications.proxyTakeoverRestoreReason.${f.code}`, {
              defaultValue: f.error,
            }),
          ),
        ),
      ].join("; ");
      const kept = failures.some((f) => f.enabledKept)
        ? translate("notifications.proxyTakeoverRestoreKept")
        : undefined;
      // One element per line: a "\n" in the description renders as a space.
      const lines = [kept, ...new Set(failures.map((f) => f.error))].filter(
        (line): line is string => Boolean(line),
      );
      toast.error(
        translate("notifications.proxyTakeoverRestoreFailed", { apps, reason }),
        {
          id: "proxy-takeover-restore-failed",
          description:
            lines.length > 0
              ? createElement(
                  "div",
                  null,
                  ...lines.map((line) => createElement("div", null, line)),
                )
              : undefined,
          duration: 10000,
        },
      );
    };
    const offFocus: Promise<UnlistenFn> = onWindowFocus(() => {
      if (!disposed && waitingForWindow) void showRestoreFailures();
    }).catch((error) => {
      console.error("Failed to subscribe to window focus", error);
      return () => undefined;
    });
    const unlisten = listen("proxy-takeover-restore-failed", () => {
      if (!disposed) void showRestoreFailures();
    });
    // Take once the listener is in place, so nothing falls in between.
    void unlisten.then(
      () => {
        if (!disposed) void showRestoreFailures();
      },
      (error) => {
        console.error(
          "Failed to subscribe proxy-takeover-restore-failed",
          error,
        );
        if (!disposed) void showRestoreFailures();
      },
    );
    return () => {
      disposed = true;
      for (const subscription of [unlisten, offFocus]) {
        void subscription.then(
          (off) => off(),
          () => undefined,
        );
      }
    };
  }, [queryClient]);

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
