import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { useQueryClient } from "@tanstack/react-query";
import { providersApi, type AppId, type ProviderSwitchEvent } from "@/lib/api";
import { useTauriEvent } from "@/hooks/useTauriEvent";
import { queryKeys } from "@/lib/query/keys";
import type { SkillUpdateInfo } from "@/lib/api/skills";
import { openSyncConflict } from "@/lib/syncConflict";

interface SyncStatusUpdatedPayload {
  source?: string;
  status?: string;
  error?: string;
}

/**
 * App 级后端事件桥（REF-20：自 App.tsx 拆出）：
 * - `provider-switched`：当前应用的供应商被切换（托盘 / 深链 / CLI）时重新拉取列表；
 * - `universal-provider-synced`：刷新所有供应商与托盘菜单；
 * - `profile-applied`：刷新项目、MCP、技能、代理接管状态等；
 * - `proxy-flags-changed`：托盘 Auto / 供应商点击改了代理开关、接管或自动故障转移，
 *   刷新这些状态（它们不在窗口聚焦时重取，REF-03）；
 * - `webdav-sync-status-updated` / `s3-sync-status-updated`：刷新设置，自动同步失败时提示；
 * - `proxy-official-warning`：代理接管官方供应商时的警告。
 */
export function useAppEventBridges(
  activeApp: AppId,
  refetch: () => Promise<unknown>,
): void {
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
        console.error("[App] Failed to subscribe provider switch event", error);
      }
    };

    void setupListener();
    return () => {
      active = false;
      unsubscribe?.();
    };
  }, [activeApp, refetch]);

  useTauriEvent("universal-provider-synced", async () => {
    await queryClient.invalidateQueries({ queryKey: queryKeys.providersAll });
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
    await queryClient.invalidateQueries({ queryKey: queryKeys.mcpAll });
    await queryClient.invalidateQueries({ queryKey: queryKeys.skills });
    await queryClient.invalidateQueries({
      queryKey: queryKeys.proxyTakeoverStatus,
    });
    await queryClient.invalidateQueries({ queryKey: queryKeys.proxyStatus });
    await queryClient.invalidateQueries({
      queryKey: queryKeys.providers("claude-desktop"),
    });
  });

  // 托盘的 Auto 模式会启动代理、接管并开启自动故障转移；点击供应商会关闭
  // 自动故障转移。这些查询不随窗口聚焦重取（REF-03），由此事件刷新。
  useTauriEvent("proxy-flags-changed", async () => {
    await Promise.all([
      queryClient.invalidateQueries({ queryKey: queryKeys.proxyStatus }),
      queryClient.invalidateQueries({
        queryKey: queryKeys.proxyTakeoverStatus,
      }),
      queryClient.invalidateQueries({
        queryKey: queryKeys.autoFailoverEnabledAll,
      }),
    ]);
  });

  useTauriEvent<SyncStatusUpdatedPayload | null | undefined>(
    "webdav-sync-status-updated",
    async (payload) => {
      const statusPayload = payload ?? {};
      await queryClient.invalidateQueries({ queryKey: queryKeys.settings });
      if (
        statusPayload.source === "auto" &&
        statusPayload.status === "conflict"
      ) {
        // 远端被其他设备更新，自动上传已停止（SYNC-F1）：提供解决入口
        toast.warning(t("syncConflict.autoSyncStopped"), {
          duration: 15000,
          action: {
            label: t("syncConflict.resolve"),
            onClick: () => openSyncConflict({ transport: "webdav" }),
          },
        });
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
      if (
        statusPayload.source === "auto" &&
        statusPayload.status === "conflict"
      ) {
        // 远端被其他设备更新，自动上传已停止（SYNC-F1）：提供解决入口
        toast.warning(t("syncConflict.autoSyncStopped"), {
          duration: 15000,
          action: {
            label: t("syncConflict.resolve"),
            onClick: () => openSyncConflict({ transport: "s3" }),
          },
        });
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
          defaultValue: `当前供应商 ${payload.providerName} 是官方供应商，建议切换到第三方供应商后再使用代理接管`,
        }),
        { duration: 8000 },
      );
    },
  );

  // 定时检查发现 Skill 更新（SKILL-F1）：写入更新缓存，技能页随即显示“全部更新”
  useTauriEvent<SkillUpdateInfo[]>("skill-updates-available", (updates) => {
    if (!Array.isArray(updates) || updates.length === 0) return;
    queryClient.setQueryData(queryKeys.skillsUpdates, updates);
    toast.info(t("skills.autoCheck.found", { count: updates.length }), {
      closeButton: true,
    });
  });
}
