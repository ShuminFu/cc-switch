import { Suspense, useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { lazyView } from "@/i18n/lazyView";
import type { Provider, VisibleApps } from "@/types";
import { useProvidersQuery, useSettingsQuery } from "@/lib/query";
import type { AppId } from "@/lib/api";
import { useProviderActions } from "@/hooks/useProviderActions";
import {
  bindingsDeleteNote,
  useProviderBindings,
} from "@/hooks/useProviderBindings";
import { useOpenClawHealth } from "@/hooks/useOpenClaw";
import { useProxyStatus } from "@/hooks/useProxyStatus";
import { useProxyEvents } from "@/hooks/useProxyEvents";
import { useUsageCacheBridge } from "@/hooks/useUsageCacheBridge";
import { useStartupChecks } from "@/hooks/useStartupChecks";
import { useAppEventBridge } from "@/hooks/useAppEventBridge";
import { useAppShortcuts } from "@/hooks/useAppShortcuts";
import { useLastValidValue } from "@/hooks/useLastValidValue";
import { useProviderListHandlers } from "@/hooks/useProviderListHandlers";
import { isWindows, isLinux } from "@/lib/platform";
import {
  ALL_APPS_VISIBLE,
  APP_ORDER,
  appHas,
  featureAppOf,
  isAppId,
} from "@/config/appRegistry";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { EnvWarningBanner } from "@/components/env/EnvWarningBanner";
import { TitleBar } from "@/components/TitleBar";
import { LiveAnnouncer } from "@/components/LiveAnnouncer";
import { useShellAnnouncements } from "@/components/app/useShellAnnouncements";
import { useAppearance } from "@/components/theme-provider";
import { AppHeader, type AppHeaderProps } from "@/components/app/AppHeader";
import { AppViewRouter } from "@/components/app/AppViewRouter";
import { ProviderListView } from "@/components/app/ProviderListView";
import { useHermesLaunch } from "@/components/app/useHermesLaunch";
import { useSettingsNavigation } from "@/components/app/useSettingsNavigation";
import {
  createPanelRefs,
  usePanelActionRunner,
} from "@/components/app/usePanelActionRunner";
import type { PaletteHost, PaletteMode } from "@/components/palette/types";
import {
  getHeaderHeight,
  VIEW_STORAGE_KEY,
  getInitialView,
  type View,
} from "@/components/app/types";
import type { SkillsPageSource } from "@/components/skills/SkillsPage";
import { DeepLinkImportHost } from "@/components/DeepLinkImportHost";
import { SwitchPreviewHost } from "@/components/providers/SwitchPreviewHost";
import OpenClawHealthBanner from "@/components/openclaw/OpenClawHealthBanner";

// CCS-529: the provider forms (react-hook-form, zod, presets) are split out
// of the startup chunk; they are fetched right after the first render.
// Only opened when a provider's usage query is configured.
const UsageScriptModal = lazyView(
  () => import("@/components/UsageScriptModal"),
);
const AddProviderDialog = lazyView(() =>
  import("@/components/providers/AddProviderDialog").then((m) => ({
    default: m.AddProviderDialog,
  })),
);
const EditProviderDialog = lazyView(() =>
  import("@/components/providers/EditProviderDialog").then((m) => ({
    default: m.EditProviderDialog,
  })),
);

// CCS-725: the palette (cmdk) and the cheat sheet load on first use.
const CommandPalette = lazyView(
  () => import("@/components/palette/CommandPalette"),
);
const ShortcutCheatSheet = lazyView(
  () => import("@/components/palette/ShortcutCheatSheet"),
);
// CCS-730: first-run wizard (replaces the welcome notice), loaded on demand.
const OnboardingWizard = lazyView(
  () => import("@/components/onboarding/OnboardingWizard"),
);

const DEFAULT_DRAG_BAR_HEIGHT = isWindows() || isLinux() ? 0 : 28; // px

const STORAGE_KEY = "cc-switch-last-app";

const getInitialApp = (): AppId => {
  const saved = localStorage.getItem(STORAGE_KEY);
  return isAppId(saved) ? saved : "claude";
};

const getFirstVisibleApp = (visibleApps: VisibleApps): AppId =>
  APP_ORDER.find((app) => visibleApps[app]) ?? "claude";

function App() {
  const { t } = useTranslation();

  const [activeApp, setActiveApp] = useState<AppId>(getInitialApp);
  const sharedFeatureApp = featureAppOf(activeApp);
  const [currentView, setCurrentView] = useState<View>(getInitialView);
  const [skillsDiscoverySource, setSkillsDiscoverySource] =
    useState<SkillsPageSource>("repos");
  const [isAddOpen, setAddOpenState] = useState(false);
  // The app a provider form was opened for (CCS-1038): saving goes to it
  // even if the active app changes while the form is open.
  const [formApp, setFormApp] = useState<AppId>(activeApp);
  const setIsAddOpen = useCallback(
    (open: boolean) => {
      if (open) setFormApp(activeApp);
      setAddOpenState(open);
    },
    [activeApp],
  );

  useEffect(() => {
    localStorage.setItem(VIEW_STORAGE_KEY, currentView);
  }, [currentView]);
  const {
    settingsDefaultTab,
    setSettingsDefaultTab,
    settingsAnchor,
    openSettings,
  } = useSettingsNavigation(setCurrentView);

  const { data: settingsData } = useSettingsQuery();
  const useAppWindowControls =
    isLinux() && (settingsData?.useAppWindowControls ?? false);
  const dragBarHeight = useAppWindowControls ? 32 : DEFAULT_DRAG_BAR_HEIGHT;
  const { density } = useAppearance();
  const contentTopOffset = dragBarHeight + getHeaderHeight(density);
  const visibleApps: VisibleApps =
    settingsData?.visibleApps ?? ALL_APPS_VISIBLE;

  useEffect(() => {
    if (!visibleApps[activeApp]) {
      setActiveApp(getFirstVisibleApp(visibleApps));
    }
  }, [visibleApps, activeApp]);

  const [editingProvider, setEditingProvider] = useState<Provider | null>(null);
  const [usageProvider, setUsageProvider] = useState<Provider | null>(null);
  const [confirmAction, setConfirmAction] = useState<{
    provider: Provider;
    action: "remove" | "delete";
  } | null>(null);
  // CCS-1020: deleting a provider also removes its project bindings.
  const deleteBindings = useProviderBindings(
    activeApp,
    confirmAction?.action === "delete" ? confirmAction.provider.id : undefined,
  );

  const effectiveEditingProvider = useLastValidValue(editingProvider);
  const effectiveUsageProvider = useLastValidValue(usageProvider);

  useUsageCacheBridge();

  // Lazily loaded panels: header actions clicked while a panel's chunk is
  // still loading are replayed once it mounts instead of being dropped.
  const [panelRefs] = useState(createPanelRefs);

  // Backend proxy/health events → query invalidation (CCS-527)
  useProxyEvents();
  const {
    isRunning: isProxyRunning,
    takeoverStatus,
    status: proxyStatus,
  } = useProxyStatus();
  const isCurrentAppTakeoverActive = takeoverStatus?.[activeApp] || false;
  const activeProviderId = useMemo(() => {
    const target = proxyStatus?.active_targets?.find(
      (t) => t.app_type === activeApp,
    );
    return target?.provider_id;
  }, [proxyStatus?.active_targets, activeApp]);

  const { data, isLoading, isPlaceholderData, refetch } = useProvidersQuery(
    activeApp,
    {
      isProxyRunning,
    },
  );
  const providers = useMemo(() => data?.providers ?? {}, [data]);
  const currentProviderId = data?.currentProviderId ?? "";
  useShellAnnouncements({
    activeApp,
    providers,
    currentProviderId,
    providersReady: !isLoading && !isPlaceholderData,
    isProxyRunning,
    takeoverEnabled: isCurrentAppTakeoverActive,
  });
  const isOpenClawView =
    activeApp === "openclaw" &&
    (currentView === "providers" ||
      currentView === "workspace" ||
      currentView === "sessions" ||
      currentView === "openclawEnv" ||
      currentView === "openclawTools" ||
      currentView === "openclawAgents");
  const { data: openclawHealthWarnings = [] } =
    useOpenClawHealth(isOpenClawView);
  const hasSkillsSupport = appHas(sharedFeatureApp, "skills");
  const hasSessionSupport = appHas(sharedFeatureApp, "sessions");

  const {
    addProvider,
    switchProvider,
    deleteProvider,
    saveUsageScript,
    setAsDefaultModel,
  } = useProviderActions(
    activeApp,
    isProxyRunning,
    isProxyRunning && isCurrentAppTakeoverActive,
  );
  // Add and edit save through the app captured when the form opened.
  const formActions = useProviderActions(
    formApp,
    isProxyRunning,
    isProxyRunning && isCurrentAppTakeoverActive,
  );

  useAppEventBridge();

  const { envConflicts, showEnvBanner, dismissEnvBanner, recheckEnvConflicts } =
    useStartupChecks(activeApp);

  const [paletteOpen, setPaletteOpen] = useState(false);
  const [paletteMode, setPaletteMode] = useState<PaletteMode>("commands");
  const [focusSessionKey, setFocusSessionKey] = useState<string | undefined>();
  const [cheatSheetOpen, setCheatSheetOpen] = useState(false);
  // null: follow the first-run flag; true/false: opened/closed this session.
  const [onboardingOpen, setOnboardingOpen] = useState<boolean | null>(null);
  const showOnboarding =
    onboardingOpen ??
    (settingsData != null && settingsData.firstRunNoticeConfirmed !== true);
  const shortcutHandlers = useMemo(
    () => ({
      onOpenPalette: () => {
        setPaletteMode("commands");
        setPaletteOpen(true);
      },
      onOpenSearch: () => {
        setPaletteMode("search");
        setPaletteOpen(true);
      },
      onOpenCheatSheet: () => setCheatSheetOpen(true),
    }),
    [],
  );
  useAppShortcuts(currentView, setCurrentView, shortcutHandlers);

  const { openHermesWebUI, dialog: hermesLaunchDialog } = useHermesLaunch();

  const handleEditProvider = async ({
    provider,
    originalId,
  }: {
    provider: Provider;
    originalId?: string;
  }) => {
    await formActions.updateProvider(provider, originalId);
    setEditingProvider(null);
  };

  const {
    handleDisableOmo,
    handleDisableOmoSlim,
    handleOpenWebsite,
    confirmProviderAction,
    handleDuplicateProvider,
    handleOpenTerminal,
    handleImportSuccess,
  } = useProviderListHandlers({
    activeApp,
    providers,
    addProvider,
    deleteProvider,
    refetch,
  });

  const handleConfirmAction = async () => {
    if (!confirmAction) return;
    await confirmProviderAction(confirmAction.provider, confirmAction.action);
    setConfirmAction(null);
  };

  const handleOpenSkillsDiscovery = () => {
    setSkillsDiscoverySource("repos");
    setCurrentView("skillsDiscovery");
  };

  const runPanelAction = usePanelActionRunner(panelRefs, setCurrentView);

  const paletteHost: PaletteHost = {
    activeApp,
    visibleApps,
    currentView,
    hasSkillsSupport,
    hasSessionSupport,
    providers,
    currentProviderId,
    enableLocalProxy: settingsData?.enableLocalProxy ?? false,
    setActiveApp,
    navigate: setCurrentView,
    openSettings,
    switchProvider: (provider) => switchProvider(provider),
    openAddProvider: () => setIsAddOpen(true),
    runPanelAction,
    openCheatSheet: () => setCheatSheetOpen(true),
    openOnboarding: () => setOnboardingOpen(true),
    openSession: (sessionKey, sessionProviderId) => {
      const app = sessionProviderId;
      if (isAppId(app) && visibleApps[app]) {
        setActiveApp(app);
      }
      setFocusSessionKey(sessionKey);
      setCurrentView("sessions");
    },
  };

  const providerListView = (
    <ProviderListView
      activeApp={activeApp}
      providers={providers}
      currentProviderId={currentProviderId}
      isLoading={isLoading}
      isProxyRunning={isProxyRunning}
      isProxyTakeover={isProxyRunning && isCurrentAppTakeoverActive}
      activeProviderId={activeProviderId}
      onSwitch={switchProvider}
      onEdit={(provider) => {
        setFormApp(activeApp);
        setEditingProvider(provider);
      }}
      onConfirm={(provider, action) => setConfirmAction({ provider, action })}
      onDisableOmo={handleDisableOmo}
      onDisableOmoSlim={handleDisableOmoSlim}
      onDuplicate={handleDuplicateProvider}
      onConfigureUsage={setUsageProvider}
      onOpenWebsite={handleOpenWebsite}
      onOpenTerminal={handleOpenTerminal}
      onCreate={() => setIsAddOpen(true)}
      onSetAsDefaultModel={setAsDefaultModel}
      onAddToBundle={() => openSettings("advanced", "teamBundles")}
    />
  );

  const headerProps: AppHeaderProps = {
    dragBarHeight,
    currentView,
    setCurrentView,
    activeApp,
    setActiveApp,
    sharedFeatureApp,
    visibleApps,
    settingsData,
    isProxyRunning,
    isCurrentAppTakeoverActive,
    hasSkillsSupport,
    hasSessionSupport,
    skillsDiscoverySource,
    panelRefs,
    setSettingsDefaultTab,
    handleOpenSkillsDiscovery,
    openHermesWebUI,
    setIsAddOpen,
    onOpenPalette: () => {
      setPaletteMode("commands");
      setPaletteOpen(true);
    },
  };

  return (
    <div
      className="flex flex-col h-screen overflow-hidden bg-background text-foreground selection:bg-primary/30 pb-4"
      style={{ overflowX: "hidden", paddingTop: contentTopOffset }}
    >
      <a href="#main-content" className="skip-link">
        {t("a11y.skipToContent")}
      </a>
      <TitleBar
        dragBarHeight={dragBarHeight}
        useAppWindowControls={useAppWindowControls}
        settingsLoaded={!!settingsData}
      />
      {showEnvBanner && envConflicts.length > 0 && (
        <EnvWarningBanner
          conflicts={envConflicts}
          onDismiss={dismissEnvBanner}
          onDeleted={recheckEnvConflicts}
        />
      )}

      <AppHeader {...headerProps} />

      <main
        id="main-content"
        tabIndex={-1}
        className="flex-1 min-h-0 flex flex-col overflow-y-auto animate-fade-in focus:outline-none"
      >
        {isOpenClawView && openclawHealthWarnings.length > 0 && (
          <OpenClawHealthBanner warnings={openclawHealthWarnings} />
        )}
        <AppViewRouter
          currentView={currentView}
          setCurrentView={setCurrentView}
          sharedFeatureApp={sharedFeatureApp}
          settingsDefaultTab={settingsDefaultTab}
          settingsAnchor={settingsAnchor}
          focusSessionKey={focusSessionKey}
          panelRefs={headerProps.panelRefs}
          handleImportSuccess={handleImportSuccess}
          handleOpenSkillsDiscovery={handleOpenSkillsDiscovery}
          setSkillsDiscoverySource={setSkillsDiscoverySource}
          providerList={providerListView}
        />
      </main>

      <Suspense fallback={null}>
        <AddProviderDialog
          open={isAddOpen}
          onOpenChange={setIsAddOpen}
          appId={formApp}
          onSubmit={formActions.addProvider}
        />
      </Suspense>

      <Suspense fallback={null}>
        <EditProviderDialog
          open={Boolean(editingProvider)}
          provider={effectiveEditingProvider}
          onOpenChange={(open) => {
            if (!open) {
              setEditingProvider(null);
            }
          }}
          onSubmit={handleEditProvider}
          appId={formApp}
          isProxyTakeover={isCurrentAppTakeoverActive}
        />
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
                }) + bindingsDeleteNote(deleteBindings, t)
            : ""
        }
        onConfirm={() => void handleConfirmAction()}
        onCancel={() => setConfirmAction(null)}
      />

      {hermesLaunchDialog}

      {paletteOpen && (
        <Suspense fallback={null}>
          <CommandPalette
            open={paletteOpen}
            onOpenChange={setPaletteOpen}
            host={paletteHost}
            mode={paletteMode}
          />
        </Suspense>
      )}
      {cheatSheetOpen && (
        <Suspense fallback={null}>
          <ShortcutCheatSheet
            open={cheatSheetOpen}
            onOpenChange={setCheatSheetOpen}
          />
        </Suspense>
      )}

      <LiveAnnouncer />
      <DeepLinkImportHost />
      <SwitchPreviewHost />
      {showOnboarding && (
        <Suspense fallback={null}>
          <OnboardingWizard
            open={showOnboarding}
            onClose={() => setOnboardingOpen(false)}
            openSettings={openSettings}
          />
        </Suspense>
      )}
    </div>
  );
}

export default App;
