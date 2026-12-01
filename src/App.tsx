import { lazy, Suspense, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { useQueryClient } from "@tanstack/react-query";
import type { Provider, VisibleApps } from "@/types";
import { useProvidersQuery, useSettingsQuery } from "@/lib/query";
import { providersApi, type AppId } from "@/lib/api";
import { hermesApi } from "@/lib/api/hermes";
import { APP_IDS, SESSIONS_APP_IDS } from "@/config/appIds";
import { useProviderActions } from "@/hooks/useProviderActions";
import { openclawKeys, useOpenClawHealth } from "@/hooks/useOpenClaw";
import { hermesKeys, useOpenHermesWebUI } from "@/hooks/useHermes";
import { useProxyStatus } from "@/hooks/useProxyStatus";
import { useLastValidValue } from "@/hooks/useLastValidValue";
import { useViewNavigation } from "@/hooks/useViewNavigation";
import { useAppEventBridges } from "@/hooks/useAppEventBridges";
import { useEnvConflicts } from "@/hooks/useEnvConflicts";
import { useWindowControls } from "@/hooks/useWindowControls";
import { extractErrorMessage } from "@/utils/errorUtils";
import { USAGE_FOCUS_EVENT, requestUsageFocus } from "@/lib/usageFocus";
import { useTauriEvent } from "@/hooks/useTauriEvent";
import { SETTINGS_FOCUS_EVENT } from "@/lib/settingsNavigation";
import { findSetting } from "@/lib/settingsRegistry";
import { isLinux, isWindows } from "@/lib/platform";
import type { PromptPanelHandle } from "@/components/prompts/PromptPanel";
import type { UnifiedMcpPanelHandle } from "@/components/mcp/UnifiedMcpPanel";
import type { UnifiedSkillsPanelHandle } from "@/components/skills/UnifiedSkillsPanel";
import type {
  SkillsPageHandle,
  SkillsPageSource,
} from "@/components/skills/SkillsPage";
import { AppHeader, HEADER_HEIGHT } from "@/components/app/AppHeader";
import { WindowDragBar } from "@/components/app/WindowDragBar";
import { ViewTransition } from "@/components/app/ViewTransition";
import {
  ProviderListView,
  type ProviderConfirmAction,
} from "@/components/app/ProviderListView";
import {
  VIEW_RENDERERS,
  ViewLoadingFallback,
  type ViewPanelRefs,
  type ViewRenderContext,
} from "@/components/app/viewRegistry";
import { isViewAvailable, type View } from "@/components/app/views";
import { CommandPalette } from "@/components/ux/CommandPalette";
import { GlobalSearchDialog } from "@/components/ux/GlobalSearchDialog";
import { LiveDriftBanner } from "@/components/ux/LiveDriftBanner";
import {
  OnboardingWizard,
  openOnboarding,
} from "@/components/ux/OnboardingWizard";
import { useCommandPaletteShortcut } from "@/hooks/useCommandPaletteShortcut";
import { usePaletteHotkey } from "@/hooks/usePaletteHotkey";
import type { SearchItem } from "@/lib/globalSearch";
// FE-03: the provider forms (presets, zod schemas, editors) are only loaded
// when a dialog is first opened, keeping them out of the startup chunk.
const loadAddProviderDialog = () =>
  import("@/components/providers/AddProviderDialog");
const loadEditProviderDialog = () =>
  import("@/components/providers/EditProviderDialog");
const AddProviderDialog = lazy(() =>
  loadAddProviderDialog().then((m) => ({ default: m.AddProviderDialog })),
);
const EditProviderDialog = lazy(() =>
  loadEditProviderDialog().then((m) => ({ default: m.EditProviderDialog })),
);
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { EnvWarningBanner } from "@/components/env/EnvWarningBanner";
import { DeepLinkImportDialog } from "@/components/DeepLinkImportDialog";
import { TeamJoinDialog } from "@/components/settings/team/TeamJoinDialog";
import { DatabaseIntegrityDialog } from "@/components/DatabaseIntegrityDialog";
import OpenClawHealthBanner from "@/components/openclaw/OpenClawHealthBanner";

const UsageScriptModal = lazy(() => import("@/components/UsageScriptModal"));

const DEFAULT_DRAG_BAR_HEIGHT = isWindows() || isLinux() ? 0 : 28; // px

const APP_STORAGE_KEY = "cc-switch-last-app";

const getInitialApp = (): AppId => {
  const saved = localStorage.getItem(APP_STORAGE_KEY) as AppId | null;
  return saved && APP_IDS.includes(saved) ? saved : "claude";
};

const ALL_APPS_VISIBLE: VisibleApps = APP_IDS.reduce(
  (acc, id) => ({ ...acc, [id]: true }),
  {} as VisibleApps,
);

/** Views that show the OpenClaw health banner while OpenClaw is active. */
const OPENCLAW_HEALTH_VIEWS: View[] = [
  "providers",
  "workspace",
  "sessions",
  "openclawEnv",
  "openclawTools",
  "openclawAgents",
];

function App() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();

  const [activeApp, setActiveApp] = useState<AppId>(getInitialApp);
  const sharedFeatureApp: AppId =
    activeApp === "claude-desktop" ? "claude" : activeApp;
  const { currentView, navigate, goBack } = useViewNavigation();
  const [skillsDiscoverySource, setSkillsDiscoverySource] =
    useState<SkillsPageSource>("repos");
  const [settingsDefaultTab, setSettingsDefaultTab] = useState("general");
  const [isAddOpen, setIsAddOpen] = useState(false);
  // Prefetch the provider dialogs once the app is idle, then keep them
  // mounted so open/close animations behave as before.
  const [providerDialogsLoaded, setProviderDialogsLoaded] = useState(false);
  useEffect(() => {
    const timer = window.setTimeout(() => {
      void Promise.all([loadAddProviderDialog(), loadEditProviderDialog()])
        .then(() => setProviderDialogsLoaded(true))
        .catch(() => undefined);
    }, 1500);
    return () => window.clearTimeout(timer);
  }, []);
  const [editingProvider, setEditingProvider] = useState<Provider | null>(null);
  const [usageProvider, setUsageProvider] = useState<Provider | null>(null);
  const [confirmAction, setConfirmAction] = useState<{
    provider: Provider;
    action: ProviderConfirmAction;
  } | null>(null);
  const [launchDashboardOpen, setLaunchDashboardOpen] = useState(false);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [searchOpen, setSearchOpen] = useState(false);
  const paletteHotkey = usePaletteHotkey(() => setPaletteOpen(true));
  useCommandPaletteShortcut({
    onPalette: () => {
      paletteHotkey.onOpenedInApp();
      setPaletteOpen((open) => !open);
    },
    onSearch: () => setSearchOpen(true),
  });

  const effectiveEditingProvider = useLastValidValue(editingProvider);
  const effectiveUsageProvider = useLastValidValue(usageProvider);

  const { data: settingsData } = useSettingsQuery();
  const useAppWindowControls =
    isLinux() && (settingsData?.useAppWindowControls ?? false);
  const dragBarHeight = useAppWindowControls ? 32 : DEFAULT_DRAG_BAR_HEIGHT;
  const visibleApps: VisibleApps =
    settingsData?.visibleApps ?? ALL_APPS_VISIBLE;

  useEffect(() => {
    if (!visibleApps[activeApp]) {
      setActiveApp(APP_IDS.find((id) => visibleApps[id]) ?? "claude");
    }
  }, [visibleApps, activeApp]);

  const hasSkillsSupport = sharedFeatureApp !== "openclaw";
  const hasSessionSupport = SESSIONS_APP_IDS.includes(sharedFeatureApp);

  // Leave the sessions view when switching to an app without session support.
  useEffect(() => {
    if (currentView === "sessions" && !hasSessionSupport) {
      navigate("providers");
    }
  }, [hasSessionSupport, currentView, navigate]);

  const windowControls = useWindowControls({
    useAppWindowControls,
    settingsLoaded: Boolean(settingsData),
  });
  const env = useEnvConflicts(activeApp);

  const {
    isRunning: isProxyRunning,
    takeoverStatus,
    status: proxyStatus,
    startProxyServer,
    stopWithRestore,
  } = useProxyStatus();
  const isCurrentAppTakeoverActive = takeoverStatus?.[activeApp] || false;
  const activeProviderId = useMemo(() => {
    const target = proxyStatus?.active_targets?.find(
      (t) => t.app_type === activeApp,
    );
    return target?.provider_id;
  }, [proxyStatus?.active_targets, activeApp]);

  const { data, isLoading, refetch } = useProvidersQuery(activeApp, {
    isProxyRunning,
  });
  const providers = useMemo(() => data?.providers ?? {}, [data]);
  const currentProviderId = data?.currentProviderId ?? "";
  const isOpenClawView =
    activeApp === "openclaw" && OPENCLAW_HEALTH_VIEWS.includes(currentView);
  const { data: openclawHealthWarnings = [] } =
    useOpenClawHealth(isOpenClawView);

  const providerActions = useProviderActions(
    activeApp,
    isProxyRunning,
    isProxyRunning && isCurrentAppTakeoverActive,
  );
  const { updateProvider, deleteProvider, saveUsageScript } = providerActions;

  useAppEventBridges({ activeApp, refetchProviders: refetch });

  const openHermesWebUI = useOpenHermesWebUI(() =>
    setLaunchDashboardOpen(true),
  );

  const panelRefs: ViewPanelRefs = {
    prompt: useRef<PromptPanelHandle>(null),
    mcp: useRef<UnifiedMcpPanelHandle>(null),
    skillsPage: useRef<SkillsPageHandle>(null),
    unifiedSkills: useRef<UnifiedSkillsPanelHandle>(null),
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
      // Remove from the live config only (additive-mode apps such as
      // OpenCode/OpenClaw); the provider stays in the database and the list.
      await providersApi.removeFromLiveConfig(provider.id, activeApp);
      // Refresh the isInConfig state.
      if (activeApp === "opencode") {
        await queryClient.invalidateQueries({
          queryKey: ["opencodeLiveProviderIds"],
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
      await deleteProvider(provider.id);
    }
    setConfirmAction(null);
  };

  const handleImportSuccess = async () => {
    try {
      await queryClient.invalidateQueries({
        queryKey: ["providers"],
        refetchType: "all",
      });
      await queryClient.refetchQueries({
        queryKey: ["providers"],
        type: "all",
      });
    } catch (error) {
      console.error("[App] Failed to refresh providers after import", error);
      await refetch();
    }
    try {
      await providersApi.updateTrayMenu();
    } catch (error) {
      console.error("[App] Failed to refresh tray menu", error);
    }
  };

  const handleOpenSkillsDiscovery = () => {
    setSkillsDiscoverySource("repos");
    navigate("skillsDiscovery");
  };

  const openSettings = (tab: string) => {
    setSettingsDefaultTab(tab);
    navigate("settings");
  };

  // CO-09: activity events link to the usage inspector.
  const openSettingsRef = useRef(openSettings);
  openSettingsRef.current = openSettings;
  // UX-16: deep links to a setting from any view.
  useEffect(() => {
    const onFocusSetting = (event: Event) => {
      const id = (event as CustomEvent<{ id: string }>).detail?.id;
      const entry = id ? findSetting(id) : undefined;
      if (entry) openSettingsRef.current(entry.tab);
    };
    window.addEventListener(SETTINGS_FOCUS_EVENT, onFocusSetting);
    return () =>
      window.removeEventListener(SETTINGS_FOCUS_EVENT, onFocusSetting);
  }, []);
  // UX-09: "Open request inspector" in the tray menu.
  useTauriEvent("tray-open-inspector", () => {
    requestUsageFocus(undefined, "live");
  });
  useEffect(() => {
    const onOpenUsage = () => openSettingsRef.current("usage");
    window.addEventListener(USAGE_FOCUS_EVENT, onOpenUsage);
    return () => window.removeEventListener(USAGE_FOCUS_EVENT, onOpenUsage);
  }, []);

  const handleOpenSearchItem = (item: SearchItem) => {
    if (item.kind === "provider" || item.kind === "prompt") {
      const app = item.app as AppId | undefined;
      if (app && APP_IDS.includes(app)) setActiveApp(app);
      navigate(item.kind === "provider" ? "providers" : "prompts");
    } else if (item.kind === "agent" || item.kind === "command") {
      // AG-06 / AG-07: the libraries live on the agent settings page.
      const app = item.app as AppId | undefined;
      if (app && APP_IDS.includes(app)) setActiveApp(app);
      navigate("agentConfig");
    } else {
      navigate(item.kind === "mcp" ? "mcp" : "skills");
    }
  };

  const viewContext: ViewRenderContext = {
    sharedFeatureApp,
    settingsDefaultTab,
    refs: panelRefs,
    goHome: () => navigate("providers"),
    navigate,
    openSettings,
    switchApp: setActiveApp,
    visibleApps,
    onImportSuccess: handleImportSuccess,
    onOpenSkillsDiscovery: handleOpenSkillsDiscovery,
    onSkillsDiscoverySourceChange: setSkillsDiscoverySource,
  };

  const content =
    currentView === "providers" ? (
      <ProviderListView
        activeApp={activeApp}
        providers={providers}
        currentProviderId={currentProviderId}
        isLoading={isLoading}
        isProxyRunning={isProxyRunning}
        isProxyTakeover={isProxyRunning && isCurrentAppTakeoverActive}
        activeProviderId={activeProviderId}
        actions={providerActions}
        onEdit={setEditingProvider}
        onConfirm={(provider, action) => setConfirmAction({ provider, action })}
        onConfigureUsage={setUsageProvider}
        onCreate={() => setIsAddOpen(true)}
      />
    ) : (
      VIEW_RENDERERS[currentView](viewContext)
    );

  return (
    <div
      className="flex flex-col h-screen overflow-hidden bg-background text-foreground selection:bg-primary/30 pb-4"
      style={{
        overflowX: "hidden",
        paddingTop: dragBarHeight + HEADER_HEIGHT,
      }}
    >
      {(dragBarHeight > 0 || useAppWindowControls) && (
        <WindowDragBar
          height={dragBarHeight}
          showControls={useAppWindowControls}
          isMaximized={windowControls.isMaximized}
          onMinimize={() => void windowControls.minimize()}
          onToggleMaximize={() => void windowControls.toggleMaximize()}
          onClose={() => void windowControls.close()}
        />
      )}
      {env.showBanner && (
        <EnvWarningBanner
          conflicts={env.conflicts}
          onDismiss={env.dismiss}
          onDeleted={env.recheck}
        />
      )}

      <AppHeader
        top={dragBarHeight}
        currentView={currentView}
        navigate={navigate}
        goBack={goBack}
        refs={panelRefs}
        activeApp={activeApp}
        onSwitchApp={setActiveApp}
        sharedFeatureApp={sharedFeatureApp}
        visibleApps={visibleApps}
        settings={settingsData}
        isProxyRunning={isProxyRunning}
        isTakeoverActive={isCurrentAppTakeoverActive}
        hasSkillsSupport={hasSkillsSupport}
        hasSessionSupport={hasSessionSupport}
        skillsDiscoverySource={skillsDiscoverySource}
        onOpenSkillsDiscovery={handleOpenSkillsDiscovery}
        onOpenHermesWebUI={() => void openHermesWebUI()}
        onAddProvider={() => setIsAddOpen(true)}
        openSettings={openSettings}
      />

      <main className="flex-1 min-h-0 flex flex-col overflow-y-auto animate-fade-in motion-reduce:animate-none">
        <LiveDriftBanner />
        {isOpenClawView && openclawHealthWarnings.length > 0 && (
          <OpenClawHealthBanner warnings={openclawHealthWarnings} />
        )}
        <Suspense fallback={<ViewLoadingFallback />}>
          <ViewTransition viewKey={currentView}>{content}</ViewTransition>
        </Suspense>
      </main>

      <Suspense fallback={null}>
        {(isAddOpen || providerDialogsLoaded) && (
          <AddProviderDialog
            open={isAddOpen}
            onOpenChange={setIsAddOpen}
            appId={activeApp}
            onSubmit={providerActions.addProvider}
          />
        )}

        {(Boolean(editingProvider) || providerDialogsLoaded) && (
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
      </Suspense>

      {effectiveUsageProvider && (
        <Suspense fallback={null}>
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
        </Suspense>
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

      <DeepLinkImportDialog />
      <TeamJoinDialog />
      <DatabaseIntegrityDialog />
      <OnboardingWizard />
      <CommandPalette
        open={paletteOpen}
        onOpenChange={setPaletteOpen}
        activeApp={activeApp}
        visibleApps={visibleApps}
        providers={providers}
        currentProviderId={currentProviderId}
        isViewAvailable={(view) =>
          isViewAvailable(view, {
            activeApp,
            hasSkillsSupport,
            hasSessionSupport,
          })
        }
        isProxyRunning={isProxyRunning}
        onNavigate={navigate}
        onSwitchApp={setActiveApp}
        onSwitchProvider={(provider) =>
          void providerActions.switchProvider(provider)
        }
        onAddProvider={() => setIsAddOpen(true)}
        onToggleProxy={() =>
          void (isProxyRunning ? stopWithRestore() : startProxyServer())
        }
        onOpenSearch={() => setSearchOpen(true)}
        onRunOnboarding={openOnboarding}
        onQuickActionDone={paletteHotkey.onQuickActionDone}
      />
      <GlobalSearchDialog
        open={searchOpen}
        onOpenChange={setSearchOpen}
        onOpenItem={handleOpenSearchItem}
      />
    </div>
  );
}

export default App;
