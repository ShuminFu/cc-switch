import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { AnimatePresence, motion } from "framer-motion";
import { toast } from "@/lib/toast";
import type { Provider } from "@/types";
import { providersApi, settingsApi, type AppId } from "@/lib/api";
import type { useProviderActions } from "@/hooks/useProviderActions";
import { openclawKeys } from "@/hooks/useOpenClaw";
import { hermesKeys } from "@/hooks/useHermes";
import {
  useDisableCurrentOmo,
  useDisableCurrentOmoSlim,
} from "@/lib/query/omo";
import { extractErrorMessage } from "@/utils/errorUtils";
import { deepClone } from "@/utils/deepClone";
import { ProviderList } from "@/components/providers/ProviderList";
import { LiveChangeReviewDialog } from "@/components/ux/LiveChangeReviewDialog";
import { useSwitchReview } from "@/hooks/useSwitchReview";

/** AG-03: apps whose CLI can run with any provider without switching. */
const TERMINAL_APPS: readonly string[] = [
  "claude",
  "codex",
  "gemini",
  "grokbuild",
];

export type ProviderConfirmAction = "remove" | "delete";

type ProviderActions = ReturnType<typeof useProviderActions>;

/** Apps whose providers live additively in the app's own config file. */
export const isLiveConfigApp = (app: AppId) =>
  app === "opencode" || app === "openclaw" || app === "hermes";

export function generateUniqueProviderCopyKey(
  originalKey: string,
  existingKeys: string[],
): string {
  const baseKey = `${originalKey}-copy`;

  if (!existingKeys.includes(baseKey)) {
    return baseKey;
  }

  let counter = 2;
  while (existingKeys.includes(`${baseKey}-${counter}`)) {
    counter++;
  }
  return `${baseKey}-${counter}`;
}

export interface ProviderListViewProps {
  activeApp: AppId;
  providers: Record<string, Provider>;
  currentProviderId: string;
  isLoading: boolean;
  isProxyRunning: boolean;
  isProxyTakeover: boolean;
  activeProviderId?: string;
  actions: Pick<
    ProviderActions,
    "addProvider" | "switchProvider" | "setAsDefaultModel"
  >;
  onEdit: (provider: Provider) => void;
  onConfirm: (provider: Provider, action: ProviderConfirmAction) => void;
  onConfigureUsage: (provider: Provider) => void;
  onCreate: () => void;
}

/** The default "providers" view: the provider list and its row actions. */
export function ProviderListView({
  activeApp,
  providers,
  currentProviderId,
  isLoading,
  isProxyRunning,
  isProxyTakeover,
  activeProviderId,
  actions: { addProvider, switchProvider, setAsDefaultModel },
  onEdit,
  onConfirm,
  onConfigureUsage,
  onCreate,
}: ProviderListViewProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const review = useSwitchReview(activeApp, switchProvider);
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

  const loadLiveProviderIds = (): Promise<string[]> => {
    if (activeApp === "opencode") {
      return queryClient.ensureQueryData({
        queryKey: ["opencodeLiveProviderIds"],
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
      name: `${provider.name} copy`,
      settingsConfig: deepClone(provider.settingsConfig),
      websiteUrl: provider.websiteUrl,
      category: provider.category,
      sortIndex: newSortIndex, // original sortIndex + 1
      meta: provider.meta ? deepClone(provider.meta) : undefined,
      icon: provider.icon,
      iconColor: provider.iconColor,
    };

    if (isLiveConfigApp(activeApp)) {
      let liveProviderIds: string[] = [];
      try {
        liveProviderIds = await loadLiveProviderIds();
      } catch (error) {
        console.error(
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
          sortIndex: (p.sortIndex ?? 0) + 1,
        }));

      if (updates.length > 0) {
        try {
          await providersApi.updateSortOrder(updates, activeApp);
        } catch (error) {
          console.error("[App] Failed to update sort order", error);
          toast.error(t("provider.sortUpdateFailed"));
          return; // do not add the copy if re-sorting failed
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
      console.error("[App] Failed to open terminal", error);
      const errorMessage = extractErrorMessage(error);
      toast.error(
        t("provider.terminalOpenFailed") +
          (errorMessage ? `: ${errorMessage}` : ""),
      );
    }
  };

  return (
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
              isProxyRunning={isProxyRunning}
              isProxyTakeover={isProxyTakeover}
              activeProviderId={activeProviderId}
              onSwitch={(provider) => void review.requestSwitch(provider)}
              onEdit={onEdit}
              onDelete={(provider) => onConfirm(provider, "delete")}
              onRemoveFromConfig={
                isLiveConfigApp(activeApp)
                  ? (provider) => onConfirm(provider, "remove")
                  : undefined
              }
              onDisableOmo={
                activeApp === "opencode" ? handleDisableOmo : undefined
              }
              onDisableOmoSlim={
                activeApp === "opencode" ? handleDisableOmoSlim : undefined
              }
              onDuplicate={handleDuplicateProvider}
              onConfigureUsage={onConfigureUsage}
              onOpenWebsite={handleOpenWebsite}
              onOpenTerminal={
                TERMINAL_APPS.includes(activeApp)
                  ? handleOpenTerminal
                  : undefined
              }
              onCreate={onCreate}
              onSetAsDefault={
                activeApp === "openclaw"
                  ? setAsDefaultModel
                  : activeApp === "hermes"
                    ? switchProvider
                    : undefined
              }
              reviewBeforeSwitch={review.enabled}
              onReviewBeforeSwitchChange={review.setEnabled}
            />
          </motion.div>
        </AnimatePresence>
      </div>
      <LiveChangeReviewDialog
        open={review.pending !== null}
        title={t("ux.review.switchTitle", {
          name: review.pending?.provider.name ?? "",
        })}
        preview={review.pending?.preview ?? null}
        alwaysReview={review.enabled}
        onAlwaysReviewChange={review.setEnabled}
        onConfirm={() => void review.confirm()}
        onCancel={review.cancel}
      />
    </div>
  );
}
