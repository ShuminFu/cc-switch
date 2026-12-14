import { lazy, Suspense, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { motion, AnimatePresence } from "framer-motion";
import { toast } from "sonner";
import { useQueryClient, type QueryClient } from "@tanstack/react-query";
import {
  BarChart2,
  Book,
  Brain,
  Cpu,
  FolderOpen,
  History,
  KeyRound,
  LayoutDashboard,
  Plus,
  Settings,
  Shield,
  Wrench,
  type LucideIcon,
} from "lucide-react";
import type { Provider } from "@/types";
import { piApi, providersApi, settingsApi, type AppId } from "@/lib/api";
import { hermesApi } from "@/lib/api/hermes";
import { useProvidersQuery, useSettingsQuery } from "@/lib/query";
import { liveProviderIdsKey, queryKeys } from "@/lib/query/keys";
import {
  useDisableCurrentOmo,
  useDisableCurrentOmoSlim,
} from "@/lib/query/omo";
import { APP_REGISTRY, appHas, type AppToolbarFeature } from "@/config/apps";
import { isProxyAppId } from "@/config/appConfig";
import { invalidatePiProviderCaches, usePiCurrentState } from "@/lib/query/pi";
import { useProviderActions } from "@/hooks/useProviderActions";
import { useOpenHermesWebUI } from "@/hooks/useHermes";
import { useProxyStatus } from "@/hooks/useProxyStatus";
import { useLastValidValue } from "@/hooks/useLastValidValue";
import {
  extractErrorMessage,
  translatePiProviderMutationError,
} from "@/utils/errorUtils";
import { deepClone } from "@/utils/deepClone";
import { Button } from "@/components/ui/button";
import { McpIcon } from "@/components/BrandIcons";
import { AppSwitcher } from "@/components/AppSwitcher";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { UpdateBadge } from "@/components/UpdateBadge";
import { ProfileSwitcher } from "@/components/profiles/ProfileSwitcher";
import { ProviderList } from "@/components/providers/ProviderList";
import { ProxyToggle } from "@/components/proxy/ProxyToggle";
import { ClaudeDesktopRouteToggle } from "@/components/proxy/ClaudeDesktopRouteToggle";
import { FailoverToggle } from "@/components/proxy/FailoverToggle";
import { RoutingActivationBrand } from "@/components/proxy/RoutingActivationBrand";
import {
  HeaderToolbar,
  NO_DRAG_STYLE,
  PageHeaderActions,
  PageHeaderStart,
} from "@/app/PageHeader";
import { useNavigation, type ViewId } from "@/app/navigation";
import {
  ProvidersErrorState,
  shouldShowProvidersError,
} from "@/app/ProvidersErrorState";

// The provider dialogs pull in the form stack (CodeMirror, presets); load
// them on first open instead of with the providers page (PERF-15).
const AddProviderDialog = lazy(() =>
  import("@/components/providers/AddProviderDialog").then((m) => ({
    default: m.AddProviderDialog,
  })),
);
const EditProviderDialog = lazy(() =>
  import("@/components/providers/EditProviderDialog").then((m) => ({
    default: m.EditProviderDialog,
  })),
);
const UsageScriptModal = lazy(() => import("@/components/UsageScriptModal"));

const ADD_BUTTON_CLASS =
  "bg-orange-500 hover:bg-orange-600 dark:bg-orange-500 dark:hover:bg-orange-600 text-white shadow-lg shadow-orange-500/30 dark:shadow-orange-500/40 rounded-full w-8 h-8";
const TOOLBAR_BUTTON_CLASS =
  "text-muted-foreground hover:text-foreground hover:bg-black/5 dark:hover:bg-white/5 w-8 px-2";

interface ToolbarItem {
  titleKey: string;
  icon: LucideIcon | "mcp";
  /** Page to open, or a custom action id. */
  target: ViewId | "hermesWebUI";
}

/** Toolbar shortcut per registry feature id. */
const TOOLBAR_ITEMS: Record<AppToolbarFeature, ToolbarItem> = {
  skills: { titleKey: "skills.manage", icon: Wrench, target: "skills" },
  prompts: { titleKey: "prompts.manage", icon: Book, target: "prompts" },
  sessions: {
    titleKey: "sessionManager.title",
    icon: History,
    target: "sessions",
  },
  mcp: { titleKey: "mcp.title", icon: "mcp", target: "mcp" },
  workspace: {
    titleKey: "workspace.manage",
    icon: FolderOpen,
    target: "workspace",
  },
  openclawEnv: {
    titleKey: "openclaw.env.title",
    icon: KeyRound,
    target: "openclawEnv",
  },
  openclawTools: {
    titleKey: "openclaw.tools.title",
    icon: Shield,
    target: "openclawTools",
  },
  openclawAgents: {
    titleKey: "openclaw.agents.title",
    icon: Cpu,
    target: "openclawAgents",
  },
  hermesMemory: {
    titleKey: "hermes.memory.title",
    icon: Brain,
    target: "hermesMemory",
  },
  hermesWebUI: {
    titleKey: "hermes.webui.open",
    icon: LayoutDashboard,
    target: "hermesWebUI",
  },
};

const generateUniqueProviderCopyKey = (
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

const liveProviderIdsFetcher = (appId: AppId) => {
  switch (appId) {
    case "opencode":
      return () => providersApi.getOpenCodeLiveProviderIds();
    case "openclaw":
      return () => providersApi.getOpenClawLiveProviderIds();
    case "hermes":
      return () => providersApi.getHermesLiveProviderIds();
    default:
      return null;
  }
};

/**
 * Provider keys already present in an additive app's live config, read
 * through the shared query cache; `null` for apps that replace the live config.
 */
const loadLiveProviderIds = async (
  queryClient: QueryClient,
  appId: AppId,
): Promise<string[] | null> => {
  if (!appHas(appId, "additiveLiveConfig")) return null;
  if (appId === "pi") {
    // Pi's enabled providers are part of its current state (upstream #6064).
    const state = await queryClient.ensureQueryData({
      queryKey: queryKeys.pi.currentState,
      queryFn: () => piApi.getCurrentState(),
    });
    return state.enabledProviderIds;
  }
  const liveKey = liveProviderIdsKey(appId);
  const liveFetcher = liveProviderIdsFetcher(appId);
  if (!liveKey || !liveFetcher) return null;
  return queryClient.ensureQueryData({
    queryKey: liveKey,
    queryFn: liveFetcher,
  });
};

/** Root page: the provider list of the active app. */
export default function ProvidersPage() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { activeApp, setActiveApp, navigate } = useNavigation();
  const app = APP_REGISTRY[activeApp];

  const { data: settingsData } = useSettingsQuery();
  const visibleApps = settingsData?.visibleApps;

  const {
    isRunning: isProxyRunning,
    takeoverStatus,
    status: proxyStatus,
  } = useProxyStatus();
  // Only apps with a local gateway (and Claude Desktop's route) use the proxy;
  // Pi, OpenCode, OpenClaw and Hermes never do (upstream #6064).
  const proxyAppId = isProxyAppId(activeApp) ? activeApp : null;
  const currentAppUsesProxy =
    proxyAppId !== null || app.capabilities.desktopRoute;
  const appProxyRunning = currentAppUsesProxy && isProxyRunning;
  const isCurrentAppTakeoverActive = proxyAppId
    ? takeoverStatus?.[proxyAppId] || false
    : false;
  const activeProviderId = useMemo(() => {
    if (!proxyAppId) return undefined;
    const target = proxyStatus?.active_targets?.find(
      (target) => target.app_type === proxyAppId,
    );
    return target?.provider_id;
  }, [proxyStatus?.active_targets, proxyAppId]);

  const providersQuery = useProvidersQuery(activeApp, {
    isProxyRunning: appProxyRunning,
  });
  const { data: piCurrentState } = usePiCurrentState(activeApp === "pi");
  const { data, isLoading, refetch } = providersQuery;
  const showProvidersError = shouldShowProvidersError(providersQuery);
  const providers = useMemo(() => data?.providers ?? {}, [data]);
  const currentProviderId = data?.currentProviderId ?? "";

  const {
    addProvider,
    updateProvider,
    switchProvider,
    deleteProvider,
    saveUsageScript,
    setAsDefaultModel,
    isLoading: isProviderActionPending,
  } = useProviderActions(
    activeApp,
    appProxyRunning,
    isProxyRunning && isCurrentAppTakeoverActive,
  );

  // Pi: "switch" enables the provider in Pi's models file (upstream #6064).
  const handleEnablePiProvider = async (provider: Provider) => {
    try {
      await providersApi.switch(provider.id, "pi");
      await invalidatePiProviderCaches(queryClient);
      await providersApi.updateTrayMenu().catch((error) => {
        console.error(
          "Failed to update tray menu after enabling Pi provider",
          error,
        );
      });
      toast.success(
        t("pi.provider.enabled", {
          defaultValue: "已在 Pi 中启用",
        }),
        { closeButton: true },
      );
    } catch (error) {
      const detail = extractErrorMessage(error);
      toast.error(
        t("pi.provider.enableFailed", {
          defaultValue: "无法在 Pi 中启用此供应商",
        }),
        {
          description:
            translatePiProviderMutationError(detail, t) || detail || undefined,
          closeButton: true,
        },
      );
    }
  };

  const [isAddOpen, setIsAddOpen] = useState(false);
  const [addDialogLoaded, setAddDialogLoaded] = useState(false);
  const openAddDialog = () => {
    setAddDialogLoaded(true);
    setIsAddOpen(true);
  };
  const [editingProvider, setEditingProvider] = useState<Provider | null>(null);
  const [usageProvider, setUsageProvider] = useState<Provider | null>(null);
  const [confirmAction, setConfirmAction] = useState<{
    provider: Provider;
    action: "remove" | "delete";
  } | null>(null);
  const effectiveEditingProvider = useLastValidValue(editingProvider);
  const effectiveUsageProvider = useLastValidValue(usageProvider);

  const [launchDashboardOpen, setLaunchDashboardOpen] = useState(false);
  const openHermesWebUI = useOpenHermesWebUI(() =>
    setLaunchDashboardOpen(true),
  );

  const disableOmoMutation = useDisableCurrentOmo();
  const disableOmoSlimMutation = useDisableCurrentOmoSlim();
  const omoCallbacks = {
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
    disableOmoMutation.mutate(undefined, omoCallbacks);
  const handleDisableOmoSlim = () =>
    disableOmoSlimMutation.mutate(undefined, omoCallbacks);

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
    if (!confirmAction) return;
    const { provider, action } = confirmAction;

    if (action === "remove") {
      // Remove from live config only (additive-mode apps); the provider
      // stays in the database and the list.
      try {
        await providersApi.removeFromLiveConfig(provider.id, activeApp);
      } catch (error) {
        const detail = extractErrorMessage(error);
        const description =
          activeApp === "pi"
            ? translatePiProviderMutationError(detail, t) || detail
            : detail;
        if (activeApp === "pi") {
          void invalidatePiProviderCaches(queryClient).catch(() => undefined);
        }
        toast.error(t("notifications.removeFromConfigFailed"), {
          description: description || t("common.unknown"),
          closeButton: true,
        });
        return;
      }
      const liveKey = liveProviderIdsKey(activeApp);
      await Promise.all([
        liveKey ? queryClient.invalidateQueries({ queryKey: liveKey }) : null,
        appHas(activeApp, "healthBanner")
          ? queryClient.invalidateQueries({
              queryKey: queryKeys.openclaw.health,
            })
          : null,
        activeApp === "pi" ? invalidatePiProviderCaches(queryClient) : null,
      ]);
      toast.success(
        activeApp === "pi"
          ? t("pi.provider.removed", {
              defaultValue: "已从 Pi 移除",
            })
          : t("notifications.removeFromConfigSuccess", {
              defaultValue: "已从配置移除",
            }),
        { closeButton: true },
      );
    } else {
      await deleteProvider(provider.id);
    }
    setConfirmAction(null);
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
      sortIndex: newSortIndex, // 复制原 sortIndex + 1
      meta: provider.meta ? deepClone(provider.meta) : undefined,
      icon: provider.icon,
      iconColor: provider.iconColor,
    };

    if (appHas(activeApp, "additiveLiveConfig")) {
      let liveProviderIds: string[] = [];
      try {
        liveProviderIds =
          (await loadLiveProviderIds(queryClient, activeApp)) ?? [];
      } catch (error) {
        console.error(
          "[App] Failed to load live provider IDs for duplication",
          error,
        );
        const errorMessage = extractErrorMessage(error);
        toast.error(
          t("provider.duplicateLiveIdsLoadFailed", {
            defaultValue:
              "Failed to read provider keys from the config. Fix the config and try again",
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

  const confirmActionMessage = useMemo(() => {
    if (!confirmAction) return "";

    const message =
      confirmAction.action === "remove"
        ? t("confirm.removeProviderMessage", {
            name: confirmAction.provider.name,
          })
        : t("confirm.deleteProviderMessage", {
            name: confirmAction.provider.name,
          });
    const isPiGlobalDefault =
      activeApp === "pi" &&
      piCurrentState?.defaultProviderId === confirmAction.provider.id;

    return isPiGlobalDefault
      ? `${message}\n\n${t("confirm.piDefaultProviderWarning")}`
      : message;
  }, [activeApp, confirmAction, piCurrentState?.defaultProviderId, t]);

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

  const runToolbarItem = (item: ToolbarItem) => {
    if (item.target === "hermesWebUI") {
      void openHermesWebUI();
    } else {
      navigate(item.target);
    }
  };

  const showProxyControls = app.capabilities.headerProxyControls;

  return (
    <>
      <PageHeaderStart>
        <div className="flex items-center gap-2">
          <RoutingActivationBrand
            active={isProxyRunning && isCurrentAppTakeoverActive}
            contextKey={activeApp}
            ready={proxyStatus !== undefined && takeoverStatus !== undefined}
          />
          <Button
            variant="ghost"
            size="icon"
            onClick={() => navigate("settings", { tab: "general" })}
            title={t("common.settings")}
            aria-label={t("common.settings")}
            className="hover:bg-black/5 dark:hover:bg-white/5"
          >
            <Settings className="w-4 h-4" />
          </Button>
          <UpdateBadge onClick={() => navigate("settings", { tab: "about" })} />
          {isCurrentAppTakeoverActive && (
            <Button
              variant="ghost"
              size="icon"
              onClick={() => navigate("settings", { tab: "usage" })}
              title={t("usage.title", { defaultValue: "使用统计" })}
              aria-label={t("usage.title", { defaultValue: "使用统计" })}
              className="hover:bg-black/5 dark:hover:bg-white/5"
            >
              <BarChart2 className="w-4 h-4" />
            </Button>
          )}
        </div>
      </PageHeaderStart>

      <PageHeaderActions>
        {showProxyControls && (
          <div
            className="flex shrink-0 items-center gap-1.5"
            style={NO_DRAG_STYLE}
          >
            {app.capabilities.desktopRoute ? (
              <ClaudeDesktopRouteToggle />
            ) : proxyAppId ? (
              <>
                {settingsData?.enableLocalProxy && (
                  <ProxyToggle activeApp={proxyAppId} />
                )}
                {app.capabilities.failover &&
                  settingsData?.enableFailoverToggle && (
                    <FailoverToggle activeApp={proxyAppId} />
                  )}
              </>
            ) : null}
          </div>
        )}
        {(settingsData?.showProfileSwitcher ?? true) && (
          <div className="flex shrink-0 items-center" style={NO_DRAG_STYLE}>
            <ProfileSwitcher activeApp={activeApp} />
          </div>
        )}
        <HeaderToolbar
          middle={
            <AppSwitcher
              activeApp={activeApp}
              onSwitch={setActiveApp}
              visibleApps={visibleApps}
            />
          }
        >
          {
            <>
              <div className="flex items-center gap-1 p-1 bg-muted rounded-xl">
                <AnimatePresence mode="wait">
                  <motion.div
                    key={app.toolbar.join(",")}
                    className="flex items-center gap-1"
                    initial={{ opacity: 0 }}
                    animate={{ opacity: 1 }}
                    exit={{ opacity: 0 }}
                    transition={{ duration: 0.15 }}
                  >
                    {app.toolbar.map((feature) => {
                      const item = TOOLBAR_ITEMS[feature];
                      const Icon = item.icon;
                      return (
                        <Button
                          key={feature}
                          variant="ghost"
                          size="sm"
                          onClick={() => runToolbarItem(item)}
                          className={TOOLBAR_BUTTON_CLASS}
                          title={t(item.titleKey)}
                          aria-label={t(item.titleKey)}
                        >
                          {Icon === "mcp" ? (
                            <McpIcon size={16} />
                          ) : (
                            <Icon className="flex-shrink-0 w-4 h-4" />
                          )}
                        </Button>
                      );
                    })}
                  </motion.div>
                </AnimatePresence>
              </div>

              <Button
                onClick={openAddDialog}
                size="icon"
                className={`ml-2 ${ADD_BUTTON_CLASS}`}
                title={t("provider.addNewProvider")}
                aria-label={t("provider.addNewProvider")}
              >
                <Plus className="w-5 h-5" />
              </Button>
            </>
          }
        </HeaderToolbar>
      </PageHeaderActions>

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
              {showProvidersError ? (
                <ProvidersErrorState
                  error={providersQuery.error}
                  onRetry={() => void refetch()}
                  isRetrying={providersQuery.isFetching}
                />
              ) : (
                <ProviderList
                  providers={providers}
                  currentProviderId={currentProviderId}
                  appId={activeApp}
                  isLoading={isLoading}
                  isActionPending={isProviderActionPending}
                  isProxyRunning={appProxyRunning}
                  isProxyTakeover={isProxyRunning && isCurrentAppTakeoverActive}
                  activeProviderId={activeProviderId}
                  onSwitch={
                    activeApp === "pi" ? handleEnablePiProvider : switchProvider
                  }
                  onEdit={setEditingProvider}
                  onDelete={(provider) =>
                    setConfirmAction({ provider, action: "delete" })
                  }
                  onRemoveFromConfig={
                    app.capabilities.additiveLiveConfig
                      ? (provider) =>
                          setConfirmAction({ provider, action: "remove" })
                      : undefined
                  }
                  onDisableOmo={
                    app.capabilities.omo ? handleDisableOmo : undefined
                  }
                  onDisableOmoSlim={
                    app.capabilities.omo ? handleDisableOmoSlim : undefined
                  }
                  onDuplicate={handleDuplicateProvider}
                  onConfigureUsage={setUsageProvider}
                  onOpenWebsite={handleOpenWebsite}
                  onOpenTerminal={
                    app.capabilities.terminal ? handleOpenTerminal : undefined
                  }
                  onCreate={openAddDialog}
                  onSetAsDefault={
                    app.setAsDefault === "model"
                      ? setAsDefaultModel
                      : app.setAsDefault === "switch"
                        ? switchProvider
                        : undefined
                  }
                />
              )}
            </motion.div>
          </AnimatePresence>
        </div>
      </div>

      <Suspense fallback={null}>
        {addDialogLoaded && (
          <AddProviderDialog
            open={isAddOpen}
            onOpenChange={setIsAddOpen}
            appId={activeApp}
            onSubmit={addProvider}
          />
        )}

        {effectiveEditingProvider && (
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
        )}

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
      </Suspense>

      <ConfirmDialog
        isOpen={Boolean(confirmAction)}
        title={
          confirmAction?.action === "remove"
            ? t("confirm.removeProvider")
            : t("confirm.deleteProvider")
        }
        message={confirmActionMessage}
        onConfirm={() => void handleConfirmAction()}
        onCancel={() => setConfirmAction(null)}
      />

      <ConfirmDialog
        isOpen={launchDashboardOpen}
        title={t("hermes.webui.launchConfirmTitle")}
        message={t("hermes.webui.launchConfirmMessage")}
        confirmText={t("hermes.webui.launchConfirmAction")}
        variant="info"
        onConfirm={() => {
          setLaunchDashboardOpen(false);
          void (async () => {
            try {
              await hermesApi.launchDashboard();
              toast.success(t("hermes.webui.launching"));
            } catch (error) {
              toast.error(t("hermes.webui.launchFailed"), {
                description: extractErrorMessage(error) || undefined,
              });
            }
          })();
        }}
        onCancel={() => setLaunchDashboardOpen(false)}
      />
    </>
  );
}
