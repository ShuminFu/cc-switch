import { useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { useQueryClient } from "@tanstack/react-query";
import type { Provider } from "@/types";
import { providersApi, settingsApi, type AppId } from "@/lib/api";
import { queryKeys } from "@/lib/query/keys";
import {
  useDisableCurrentOmo,
  useDisableCurrentOmoSlim,
} from "@/lib/query/omo";
import { openclawKeys } from "@/hooks/useOpenClaw";
import { hermesKeys } from "@/hooks/useHermes";
import { extractErrorMessage } from "@/utils/errorUtils";
import { deepClone } from "@/utils/deepClone";
import { logger } from "@/lib/log";
import {
  providerDeleteScope,
  scheduleUndoableBulkDelete,
  scheduleUndoableDelete,
} from "@/lib/undoableDelete";

export type ProviderConfirmAction = {
  provider: Provider;
  action: "remove" | "delete";
};

/** Apps whose providers are added to the live config one by one. */
const ADDITIVE_APPS: ReadonlySet<AppId> = new Set<AppId>([
  "opencode",
  "openclaw",
  "hermes",
]);

export const isAdditiveApp = (appId: AppId) => ADDITIVE_APPS.has(appId);

export const generateUniqueProviderCopyKey = (
  originalKey: string,
  existingKeys: string[],
): string => {
  const baseKey = `${originalKey}-copy`;

  if (!existingKeys.includes(baseKey)) {
    return baseKey;
  }

  let counter = 2;
  while (existingKeys.includes(`${baseKey}-${counter}`)) {
    counter++;
  }
  return `${baseKey}-${counter}`;
};

interface UseProviderPageActionsOptions {
  activeApp: AppId;
  providers: Record<string, Provider>;
  refetch: () => Promise<unknown>;
  addProvider: (
    provider: Omit<Provider, "id" | "createdAt"> & {
      providerKey?: string;
      addToLive?: boolean;
    },
  ) => Promise<unknown>;
  deleteProvider: (id: string) => Promise<unknown>;
}

/**
 * REF-14: the provider page's UI actions on top of useProviderActions —
 * remove-from-config / delete confirmation, duplicate, open terminal /
 * website, OMO disable and the post-import refresh.
 */
export function useProviderPageActions({
  activeApp,
  providers,
  refetch,
  addProvider,
  deleteProvider,
}: UseProviderPageActionsOptions) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [confirmAction, setConfirmAction] =
    useState<ProviderConfirmAction | null>(null);

  const disableOmoMutation = useDisableCurrentOmo();
  const disableOmoSlimMutation = useDisableCurrentOmoSlim();
  const disableOmoCallbacks = {
    onSuccess: () => {
      toast.success(t("omo.disabled"));
    },
    onError: (error: Error) => {
      toast.error(
        t("omo.disableFailed", {
          error: extractErrorMessage(error),
        }),
      );
    },
  };
  const handleDisableOmo = () =>
    disableOmoMutation.mutate(undefined, disableOmoCallbacks);
  const handleDisableOmoSlim = () =>
    disableOmoSlimMutation.mutate(undefined, disableOmoCallbacks);

  const handleOpenWebsite = async (url: string) => {
    try {
      await settingsApi.openExternal(url);
    } catch (error) {
      const detail =
        extractErrorMessage(error) || t("notifications.openLinkFailed");
      toast.error(detail);
    }
  };

  const handleConfirmAction = async () => {
    if (!confirmAction) return;
    const { provider, action } = confirmAction;

    try {
      if (action === "remove") {
        // Remove from live config only (for additive mode apps like OpenCode/OpenClaw)
        // Does NOT delete from database - provider remains in the list
        await providersApi.removeFromLiveConfig(provider.id, activeApp);
        // Invalidate queries to refresh the isInConfig state
        if (activeApp === "opencode") {
          await queryClient.invalidateQueries({
            queryKey: queryKeys.opencodeLiveProviderIds,
          });
        } else if (activeApp === "openclaw") {
          await queryClient.invalidateQueries({
            queryKey: openclawKeys.liveProviderIds,
          });
          await queryClient.invalidateQueries({
            queryKey: openclawKeys.health,
          });
        } else if (activeApp === "hermes") {
          await queryClient.invalidateQueries({
            queryKey: hermesKeys.liveProviderIds,
          });
        }
        toast.success(t("notifications.removeFromConfigSuccess"), {
          closeButton: true,
        });
      } else {
        // UX-05: soft delete — hidden now, committed after the undo window
        scheduleUndoableDelete({
          scope: providerDeleteScope(activeApp),
          id: provider.id,
          name: provider.name,
          commit: () => deleteProvider(provider.id),
        });
      }
      setConfirmAction(null);
    } catch (error) {
      // FIX-15：deleteProvider 已在 mutation 内部提示错误；这里兜底 removeFromLiveConfig
      // 等未提示的失败，避免出现未处理的 promise rejection
      logger.error("[App] confirm action failed", error);
      if (action === "remove") {
        toast.error(
          t("notifications.removeFromConfigFailed", {
            error: extractErrorMessage(error),
          }),
        );
      }
    }
  };

  /** UX-07: the list's bulk delete — one undo toast for all of them. */
  const handleBulkDelete = (selected: Provider[]) =>
    scheduleUndoableBulkDelete({
      scope: providerDeleteScope(activeApp),
      items: selected.map((provider) => ({
        id: provider.id,
        commit: () => deleteProvider(provider.id),
      })),
    });

  const loadLiveProviderIds = (): Promise<string[]> => {
    if (activeApp === "opencode") {
      return queryClient.ensureQueryData({
        queryKey: queryKeys.opencodeLiveProviderIds,
        queryFn: () => providersApi.getOpenCodeLiveProviderIds(),
      });
    }
    if (activeApp === "openclaw") {
      return queryClient.ensureQueryData({
        queryKey: openclawKeys.liveProviderIds,
        queryFn: () => providersApi.getOpenClawLiveProviderIds(),
      });
    }
    return queryClient.ensureQueryData({
      queryKey: hermesKeys.liveProviderIds,
      queryFn: () => providersApi.getHermesLiveProviderIds(),
    });
  };

  const handleDuplicateProvider = async (provider: Provider) => {
    const newSortIndex =
      provider.sortIndex !== undefined ? provider.sortIndex + 1 : undefined;

    const duplicatedProvider: Omit<Provider, "id" | "createdAt"> & {
      providerKey?: string;
      addToLive?: boolean;
    } = {
      name: t("provider.duplicateName", {
        name: provider.name,
      }),
      settingsConfig: deepClone(provider.settingsConfig),
      websiteUrl: provider.websiteUrl,
      category: provider.category,
      sortIndex: newSortIndex, // 复制原 sortIndex + 1
      meta: provider.meta ? deepClone(provider.meta) : undefined,
      icon: provider.icon,
      iconColor: provider.iconColor,
    };

    if (isAdditiveApp(activeApp)) {
      let liveProviderIds: string[] = [];
      try {
        liveProviderIds = await loadLiveProviderIds();
      } catch (error) {
        logger.error(
          "[App] Failed to load live provider IDs for duplication",
          error,
        );
        const errorMessage = extractErrorMessage(error);
        toast.error(
          t("provider.duplicateLiveIdsLoadFailed") +
            (errorMessage ? `: ${errorMessage}` : ""),
        );
        return;
      }
      const existingKeys = Array.from(
        new Set([...Object.keys(providers), ...liveProviderIds]),
      );
      duplicatedProvider.providerKey = generateUniqueProviderCopyKey(
        provider.id,
        existingKeys,
      );
      duplicatedProvider.addToLive = false;
    }

    if (newSortIndex !== undefined) {
      const updates = Object.values(providers)
        .filter(
          (p) =>
            p.sortIndex !== undefined &&
            p.sortIndex >= newSortIndex &&
            p.id !== provider.id,
        )
        .map((p) => ({
          id: p.id,
          sortIndex: p.sortIndex! + 1,
        }));

      if (updates.length > 0) {
        try {
          await providersApi.updateSortOrder(updates, activeApp);
        } catch (error) {
          logger.error("[App] Failed to update sort order", error);
          toast.error(t("provider.sortUpdateFailed"));
          return; // 如果排序更新失败，不继续添加
        }
      }
    }

    await addProvider(duplicatedProvider);
  };

  const handleOpenTerminal = async (provider: Provider) => {
    try {
      const selectedDir = await settingsApi.pickDirectory();
      if (!selectedDir) {
        return;
      }

      await providersApi.openTerminal(provider.id, activeApp, {
        cwd: selectedDir,
      });
      toast.success(t("provider.terminalOpened"));
    } catch (error) {
      logger.error("[App] Failed to open terminal", error);
      const errorMessage = extractErrorMessage(error);
      toast.error(
        t("provider.terminalOpenFailed") +
          (errorMessage ? `: ${errorMessage}` : ""),
      );
    }
  };

  const handleImportSuccess = async () => {
    try {
      await queryClient.invalidateQueries({
        queryKey: queryKeys.providers.all,
        refetchType: "all",
      });
      await queryClient.refetchQueries({
        queryKey: queryKeys.providers.all,
        type: "all",
      });
    } catch (error) {
      logger.error("[App] Failed to refresh providers after import", error);
      await refetch();
    }
    try {
      await providersApi.updateTrayMenu();
    } catch (error) {
      logger.error("[App] Failed to refresh tray menu", error);
    }
  };

  return {
    confirmAction,
    setConfirmAction,
    handleConfirmAction,
    handleBulkDelete,
    handleDisableOmo,
    handleDisableOmoSlim,
    handleOpenWebsite,
    handleDuplicateProvider,
    handleOpenTerminal,
    handleImportSuccess,
  };
}
