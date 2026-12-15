import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { motion, AnimatePresence } from "framer-motion";
import { toast } from "sonner";
import { useQueryClient } from "@tanstack/react-query";
import type { Provider } from "@/types";
import { providersApi, settingsApi, type AppId } from "@/lib/api";
import { APP_CAPABILITIES } from "@/config/appConfig";
import { useProviderActions } from "@/hooks/useProviderActions";
import { useLastValidValue } from "@/hooks/useLastValidValue";
import {
  useDisableCurrentOmo,
  useDisableCurrentOmoSlim,
} from "@/lib/query/omo";
import {
  invalidateAfterProviderChange,
  liveProviderIdsKey,
  type LiveProviderIdsAppId,
} from "@/lib/query/keys";
import { extractErrorMessage } from "@/utils/errorUtils";
import { deepClone } from "@/utils/deepClone";
import { ProviderList } from "@/components/providers/ProviderList";
import { AddProviderDialog } from "@/components/providers/AddProviderDialog";
import { EditProviderDialog } from "@/components/providers/EditProviderDialog";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import UsageScriptModal from "@/components/UsageScriptModal";

const LIVE_PROVIDER_IDS_FETCHERS: Record<
  LiveProviderIdsAppId,
  () => Promise<string[]>
> = {
  opencode: () => providersApi.getOpenCodeLiveProviderIds(),
  openclaw: () => providersApi.getOpenClawLiveProviderIds(),
  hermes: () => providersApi.getHermesLiveProviderIds(),
};

const hasLiveProviderIds = (appId: AppId): appId is LiveProviderIdsAppId =>
  appId in LIVE_PROVIDER_IDS_FETCHERS;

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

interface ProvidersViewProps {
  activeApp: AppId;
  providers: Record<string, Provider>;
  currentProviderId: string;
  isLoading: boolean;
  /** Error of the last provider-list load, or null (CCS-264). */
  loadError?: unknown;
  onRetryLoad?: () => void;
  isRetryingLoad?: boolean;
  isProxyRunning: boolean;
  isCurrentAppTakeoverActive: boolean;
  activeProviderId?: string;
  isAddOpen: boolean;
  onAddOpenChange: (open: boolean) => void;
}

/** Provider list of the active app plus its add/edit/usage/confirm dialogs. */
export function ProvidersView({
  activeApp,
  providers,
  currentProviderId,
  isLoading,
  loadError,
  onRetryLoad,
  isRetryingLoad,
  isProxyRunning,
  isCurrentAppTakeoverActive,
  activeProviderId,
  isAddOpen,
  onAddOpenChange,
}: ProvidersViewProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const capabilities = APP_CAPABILITIES[activeApp];

  const [editingProvider, setEditingProvider] = useState<Provider | null>(null);
  const [usageProvider, setUsageProvider] = useState<Provider | null>(null);
  const [confirmAction, setConfirmAction] = useState<{
    provider: Provider;
    action: "remove" | "delete";
  } | null>(null);
  const [confirmPending, setConfirmPending] = useState(false);
  const confirmPendingRef = useRef(false);

  const effectiveEditingProvider = useLastValidValue(editingProvider);
  const effectiveUsageProvider = useLastValidValue(usageProvider);

  const {
    addProvider,
    updateProvider,
    switchProvider,
    deleteProvider,
    saveUsageScript,
    setAsDefaultModel,
  } = useProviderActions(
    activeApp,
    isProxyRunning,
    isProxyRunning && isCurrentAppTakeoverActive,
  );

  const disableOmoMutation = useDisableCurrentOmo();
  const disableOmoSlimMutation = useDisableCurrentOmoSlim();
  const disableOmoCallbacks = {
    onSuccess: () => {
      toast.success(t("omo.disabled", { defaultValue: "OMO 已停用" }));
    },
    onError: (error: Error) => {
      toast.error(
        t("omo.disableFailed", {
          defaultValue: "停用 OMO 失败: {{error}}",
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
        extractErrorMessage(error) ||
        t("notifications.openLinkFailed", {
          defaultValue: "链接打开失败",
        });
      toast.error(detail);
    }
  };

  const handleEditProvider = async ({
    provider,
    originalId,
  }: {
    provider: Provider;
    originalId?: string;
  }) => {
    await updateProvider(provider, originalId);
    setEditingProvider(null);
  };

  const handleConfirmAction = async () => {
    if (!confirmAction || confirmPendingRef.current) return;
    const { provider, action } = confirmAction;

    confirmPendingRef.current = true;
    setConfirmPending(true);
    try {
      if (action === "remove") {
        // Remove from live config only (additive-mode apps).
        // Does NOT delete from database - provider remains in the list
        try {
          await providersApi.removeFromLiveConfig(provider.id, activeApp);
        } catch (error) {
          toast.error(
            t("notifications.removeFromConfigFailed", {
              defaultValue: "从配置移除失败: {{error}}",
              error: extractErrorMessage(error),
            }),
          );
          return;
        }
        // Invalidate queries to refresh the isInConfig state. The removal
        // already succeeded, so a failed refresh must not become an
        // unhandled rejection or hide the success toast.
        try {
          await invalidateAfterProviderChange(queryClient, activeApp);
        } catch (error) {
          console.error("Failed to refresh providers after removal:", error);
        }
        toast.success(
          t("notifications.removeFromConfigSuccess", {
            defaultValue: "已从配置移除",
          }),
          { closeButton: true },
        );
      } else {
        try {
          await deleteProvider(provider.id);
        } catch {
          // The delete mutation's onError already shows the error toast.
        }
      }
    } finally {
      confirmPendingRef.current = false;
      setConfirmPending(false);
      setConfirmAction(null);
    }
  };

  const handleDuplicateProvider = async (provider: Provider) => {
    const newSortIndex =
      provider.sortIndex !== undefined ? provider.sortIndex + 1 : undefined;

    const duplicatedProvider: Omit<Provider, "id" | "createdAt"> & {
      providerKey?: string;
      addToLive?: boolean;
    } = {
      name: t("common.copyName", { name: provider.name }),
      settingsConfig: deepClone(provider.settingsConfig),
      websiteUrl: provider.websiteUrl,
      category: provider.category,
      sortIndex: newSortIndex, // 复制原 sortIndex + 1
      meta: provider.meta ? deepClone(provider.meta) : undefined,
      icon: provider.icon,
      iconColor: provider.iconColor,
    };

    if (capabilities.additive && hasLiveProviderIds(activeApp)) {
      let liveProviderIds: string[] = [];
      try {
        liveProviderIds = await queryClient.ensureQueryData({
          queryKey: liveProviderIdsKey(activeApp),
          queryFn: LIVE_PROVIDER_IDS_FETCHERS[activeApp],
        });
      } catch (error) {
        console.error(
          "[App] Failed to load live provider IDs for duplication",
          error,
        );
        const errorMessage = extractErrorMessage(error);
        toast.error(
          t("provider.duplicateLiveIdsLoadFailed", {
            defaultValue: "读取配置中的供应商标识失败，请先修复配置后再试",
          }) + (errorMessage ? `: ${errorMessage}` : ""),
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

    if (provider.sortIndex !== undefined) {
      const updates = Object.values(providers)
        .filter(
          (p) =>
            p.sortIndex !== undefined &&
            p.sortIndex >= newSortIndex! &&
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
          console.error("[App] Failed to update sort order", error);
          toast.error(
            t("provider.sortUpdateFailed", {
              defaultValue: "排序更新失败",
            }),
          );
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
      toast.success(
        t("provider.terminalOpened", {
          defaultValue: "终端已打开",
        }),
      );
    } catch (error) {
      console.error("[App] Failed to open terminal", error);
      const errorMessage = extractErrorMessage(error);
      toast.error(
        t("provider.terminalOpenFailed", {
          defaultValue: "打开终端失败",
        }) + (errorMessage ? `: ${errorMessage}` : ""),
      );
    }
  };

  const setAsDefaultHandlers = {
    defaultModel: setAsDefaultModel,
    switch: switchProvider,
  };

  return (
    <>
      <div className="px-6 flex flex-col flex-1 min-h-0 overflow-hidden">
        <div className="flex-1 overflow-y-auto overflow-x-hidden pb-12 px-1">
          <AnimatePresence mode="wait">
            <motion.div
              key={activeApp}
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.15 }}
              className="space-y-4"
            >
              <ProviderList
                providers={providers}
                currentProviderId={currentProviderId}
                appId={activeApp}
                isLoading={isLoading}
                loadError={loadError}
                onRetryLoad={onRetryLoad}
                isRetryingLoad={isRetryingLoad}
                isProxyRunning={isProxyRunning}
                isProxyTakeover={isProxyRunning && isCurrentAppTakeoverActive}
                activeProviderId={activeProviderId}
                onSwitch={switchProvider}
                onEdit={(provider) => {
                  setEditingProvider(provider);
                }}
                onDelete={(provider) =>
                  setConfirmAction({ provider, action: "delete" })
                }
                onRemoveFromConfig={
                  capabilities.additive
                    ? (provider) =>
                        setConfirmAction({ provider, action: "remove" })
                    : undefined
                }
                onDisableOmo={capabilities.omo ? handleDisableOmo : undefined}
                onDisableOmoSlim={
                  capabilities.omo ? handleDisableOmoSlim : undefined
                }
                onDuplicate={handleDuplicateProvider}
                onConfigureUsage={setUsageProvider}
                onOpenWebsite={handleOpenWebsite}
                onOpenTerminal={
                  capabilities.openTerminal ? handleOpenTerminal : undefined
                }
                onCreate={() => onAddOpenChange(true)}
                onSetAsDefault={
                  capabilities.setAsDefault
                    ? setAsDefaultHandlers[capabilities.setAsDefault]
                    : undefined
                }
              />
            </motion.div>
          </AnimatePresence>
        </div>
      </div>

      <AddProviderDialog
        open={isAddOpen}
        onOpenChange={onAddOpenChange}
        appId={activeApp}
        onSubmit={addProvider}
      />

      <EditProviderDialog
        open={Boolean(editingProvider)}
        provider={effectiveEditingProvider}
        onOpenChange={(open) => {
          if (!open) {
            setEditingProvider(null);
          }
        }}
        onSubmit={handleEditProvider}
        appId={activeApp}
        isProxyTakeover={isCurrentAppTakeoverActive}
      />

      {effectiveUsageProvider && (
        <UsageScriptModal
          key={effectiveUsageProvider.id}
          provider={effectiveUsageProvider}
          appId={activeApp}
          isOpen={Boolean(usageProvider)}
          onClose={() => setUsageProvider(null)}
          onSave={(script) => {
            if (usageProvider) {
              void saveUsageScript(usageProvider, script);
            }
          }}
        />
      )}

      <ConfirmDialog
        isOpen={Boolean(confirmAction)}
        title={
          confirmAction?.action === "remove"
            ? t("confirm.removeProvider")
            : t("confirm.deleteProvider")
        }
        message={
          confirmAction
            ? confirmAction.action === "remove"
              ? t("confirm.removeProviderMessage", {
                  name: confirmAction.provider.name,
                })
              : t("confirm.deleteProviderMessage", {
                  name: confirmAction.provider.name,
                })
            : ""
        }
        pending={confirmPending}
        onConfirm={() => void handleConfirmAction()}
        onCancel={() => setConfirmAction(null)}
      />
    </>
  );
}
