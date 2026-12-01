import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useMemo,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import { m, AnimatePresence } from "framer-motion";
import { toast } from "sonner";
import type { Provider, VisibleApps } from "@/types";
import { useProvidersQuery, useSettingsQuery } from "@/lib/query";
import type { AppId } from "@/lib/api";
import { useProviderActions } from "@/hooks/useProviderActions";
import {
  bindingsDeleteNote,
  useProviderBindings,
} from "@/hooks/useProviderBindings";
import { useOpenClawHealth } from "@/hooks/useOpenClaw";
import { useOpenHermesWebUI } from "@/hooks/useHermes";
import { hermesApi } from "@/lib/api/hermes";
import { useProxyStatus } from "@/hooks/useProxyStatus";
import { useProxyEvents } from "@/hooks/useProxyEvents";
import { useUsageCacheBridge } from "@/hooks/useUsageCacheBridge";
import { useStartupChecks } from "@/hooks/useStartupChecks";
import { useAppEventBridge } from "@/hooks/useAppEventBridge";
import { useAppShortcuts } from "@/hooks/useAppShortcuts";
import { useLastValidValue } from "@/hooks/useLastValidValue";
import { useProviderListHandlers } from "@/hooks/useProviderListHandlers";
import { extractErrorMessage } from "@/utils/errorUtils";
import { isWindows, isLinux } from "@/lib/platform";
import { ProviderList } from "@/components/providers/ProviderList";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { EnvWarningBanner } from "@/components/env/EnvWarningBanner";
import { TitleBar } from "@/components/TitleBar";
import { LiveAnnouncer } from "@/components/LiveAnnouncer";
import { useShellAnnouncements } from "@/components/app/useShellAnnouncements";
import { useAppearance } from "@/components/theme-provider";
import {
  getSettingsEntry,
  parseSettingsHash,
} from "@/components/settings/settingsIndex";
import { AppHeader, type AppHeaderProps } from "@/components/app/AppHeader";
import { AppViewRouter } from "@/components/app/AppViewRouter";
import { usePanelActionRunner } from "@/components/app/usePanelActionRunner";
import type { PaletteHost, PaletteMode } from "@/components/palette/types";
import {
  getHeaderHeight,
  VIEW_STORAGE_KEY,
  getInitialView,
  type View,
} from "@/components/app/types";
import type { UnifiedMcpPanelHandle } from "@/components/mcp/UnifiedMcpPanel";
import { createQueuedHandleRef } from "@/lib/queuedHandleRef";
import type { PromptPanelHandle } from "@/components/prompts/PromptPanel";
import type {
  SkillsPageHandle,
  SkillsPageSource,
} from "@/components/skills/SkillsPage";
import type { UnifiedSkillsPanelHandle } from "@/components/skills/UnifiedSkillsPanel";
import { DeepLinkImportHost } from "@/components/DeepLinkImportHost";
import { SwitchPreviewHost } from "@/components/providers/SwitchPreviewHost";
import OpenClawHealthBanner from "@/components/openclaw/OpenClawHealthBanner";

// CCS-529: the provider forms (react-hook-form, zod, presets) are split out
// of the startup chunk; they are fetched right after the first render.
// Only opened when a provider's usage query is configured.
const UsageScriptModal = lazy(() => import("@/components/UsageScriptModal"));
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

// CCS-725: the palette (cmdk) and the cheat sheet load on first use.
const CommandPalette = lazy(
  () => import("@/components/palette/CommandPalette"),
);
const ShortcutCheatSheet = lazy(
  () => import("@/components/palette/ShortcutCheatSheet"),
);
// CCS-730: first-run wizard (replaces the welcome notice), loaded on demand.
const OnboardingWizard = lazy(
  () => import("@/components/onboarding/OnboardingWizard"),
);

const DEFAULT_DRAG_BAR_HEIGHT = isWindows() || isLinux() ? 0 : 28; // px

const STORAGE_KEY = "cc-switch-last-app";
const VALID_APPS: AppId[] = [
  "claude",
  "claude-desktop",
  "codex",
  "gemini",
  "grokbuild",
  "opencode",
  "openclaw",
  "hermes",
];

const getInitialApp = (): AppId => {
  const saved = localStorage.getItem(STORAGE_KEY) as AppId | null;
  if (saved && VALID_APPS.includes(saved)) {
    return saved;
  }
  return "claude";
};

const APP_ORDER: AppId[] = [
  "claude",
  "claude-desktop",
  "codex",
  "gemini",
  "grokbuild",
  "opencode",
  "openclaw",
  "hermes",
];

const ALL_APPS_VISIBLE: VisibleApps = {
  claude: true,
  "claude-desktop": true,
  codex: true,
  gemini: true,
  grokbuild: true,
  opencode: true,
  openclaw: true,
  hermes: true,
};

const getFirstVisibleApp = (visibleApps: VisibleApps): AppId =>
  APP_ORDER.find((app) => visibleApps[app]) ?? "claude";

function App() {
  const { t } = useTranslation();

  const [activeApp, setActiveApp] = useState<AppId>(getInitialApp);
  const sharedFeatureApp: AppId =
    activeApp === "claude-desktop" ? "claude" : activeApp;
  const [currentView, setCurrentView] = useState<View>(getInitialView);
  const [skillsDiscoverySource, setSkillsDiscoverySource] =
    useState<SkillsPageSource>("repos");
  const [settingsDefaultTab, setSettingsDefaultTab] = useState("general");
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

  // Fallback from sessions view when switching to an app without session support
  useEffect(() => {
    if (
      currentView === "sessions" &&
      sharedFeatureApp !== "claude" &&
      sharedFeatureApp !== "codex" &&
      sharedFeatureApp !== "grokbuild" &&
      sharedFeatureApp !== "opencode" &&
      sharedFeatureApp !== "openclaw" &&
      sharedFeatureApp !== "gemini" &&
      sharedFeatureApp !== "hermes"
    ) {
      setCurrentView("providers");
    }
  }, [sharedFeatureApp, currentView]);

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
  const [
    { promptPanelRef, mcpPanelRef, skillsPageRef, unifiedSkillsPanelRef },
  ] = useState(() => ({
    promptPanelRef: createQueuedHandleRef<PromptPanelHandle>(["openAdd"]),
    mcpPanelRef: createQueuedHandleRef<UnifiedMcpPanelHandle>([
      "openAdd",
      "openImport",
    ]),
    skillsPageRef: createQueuedHandleRef<SkillsPageHandle>([
      "refresh",
      "openRepoManager",
    ]),
    unifiedSkillsPanelRef: createQueuedHandleRef<UnifiedSkillsPanelHandle>([
      "openDiscovery",
      "openImport",
      "openInstallFromZip",
      "openRestoreFromBackup",
      "checkUpdates",
    ]),
  }));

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
  const hasSkillsSupport = sharedFeatureApp !== "openclaw";
  const hasSessionSupport =
    sharedFeatureApp === "claude" ||
    sharedFeatureApp === "codex" ||
    sharedFeatureApp === "grokbuild" ||
    sharedFeatureApp === "opencode" ||
    sharedFeatureApp === "openclaw" ||
    sharedFeatureApp === "gemini" ||
    sharedFeatureApp === "hermes";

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

  const [launchDashboardOpen, setLaunchDashboardOpen] = useState(false);
  const openHermesWebUI = useOpenHermesWebUI(() =>
    setLaunchDashboardOpen(true),
  );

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

  const panelRefs = useMemo(
    () => ({
      promptPanelRef,
      mcpPanelRef,
      skillsPageRef,
      unifiedSkillsPanelRef,
    }),
    [promptPanelRef, mcpPanelRef, skillsPageRef, unifiedSkillsPanelRef],
  );
  const runPanelAction = usePanelActionRunner(panelRefs, setCurrentView);

  const [settingsAnchor, setSettingsAnchor] = useState<{
    id: string;
    request: number;
  } | null>(null);
  const openSettings = useCallback((tab: string, anchor?: string) => {
    setSettingsDefaultTab(tab);
    setSettingsAnchor(
      anchor
        ? (prev) => ({ id: anchor, request: (prev?.request ?? 0) + 1 })
        : null,
    );
    setCurrentView("settings");
  }, []);

  // Deep links to a setting: #settings/<id> (CCS-736).
  useEffect(() => {
    const openFromHash = () => {
      const id = parseSettingsHash(window.location.hash);
      const entry = id ? getSettingsEntry(id) : undefined;
      if (entry) openSettings(entry.tab, entry.id);
    };
    openFromHash();
    window.addEventListener("hashchange", openFromHash);
    return () => window.removeEventListener("hashchange", openFromHash);
  }, [openSettings]);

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
      const app = sessionProviderId as AppId;
      if (VALID_APPS.includes(app) && visibleApps[app]) {
        setActiveApp(app);
      }
      setFocusSessionKey(sessionKey);
      setCurrentView("sessions");
    },
  };

  const providerListView = (
    <div className="px-6 flex flex-col flex-1 min-h-0 overflow-hidden">
      <div className="flex-1 overflow-y-auto overflow-x-hidden pb-12 px-1">
        <AnimatePresence mode="wait">
          <m.div
            key={activeApp}
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.15 }}
            className="space-y-4 compact:space-y-2"
          >
            <ProviderList
              providers={providers}
              currentProviderId={currentProviderId}
              appId={activeApp}
              isLoading={isLoading}
              isProxyRunning={isProxyRunning}
              isProxyTakeover={isProxyRunning && isCurrentAppTakeoverActive}
              activeProviderId={activeProviderId}
              onSwitch={switchProvider}
              onEdit={(provider) => {
                setFormApp(activeApp);
                setEditingProvider(provider);
              }}
              onDelete={(provider) =>
                setConfirmAction({ provider, action: "delete" })
              }
              onRemoveFromConfig={
                activeApp === "opencode" ||
                activeApp === "openclaw" ||
                activeApp === "hermes"
                  ? (provider) =>
                      setConfirmAction({ provider, action: "remove" })
                  : undefined
              }
              onDisableOmo={
                activeApp === "opencode" ? handleDisableOmo : undefined
              }
              onDisableOmoSlim={
                activeApp === "opencode" ? handleDisableOmoSlim : undefined
              }
              onDuplicate={handleDuplicateProvider}
              onConfigureUsage={setUsageProvider}
              onOpenWebsite={handleOpenWebsite}
              onOpenTerminal={
                activeApp === "claude" ||
                activeApp === "codex" ||
                activeApp === "gemini"
                  ? handleOpenTerminal
                  : undefined
              }
              onCreate={() => setIsAddOpen(true)}
              onSetAsDefault={
                activeApp === "openclaw"
                  ? setAsDefaultModel
                  : activeApp === "hermes"
                    ? switchProvider
                    : undefined
              }
            />
          </m.div>
        </AnimatePresence>
      </div>
    </div>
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
          settingsAnchor={settingsAnchor ?? undefined}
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
