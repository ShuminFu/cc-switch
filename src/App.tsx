import { Suspense, useMemo, useRef, useState, type ReactNode } from "react";
import { motion, AnimatePresence } from "framer-motion";
import type { Provider } from "@/types";
import { useProvidersQuery, useSettingsQuery } from "@/lib/query";
import {
  useEnvConflicts,
  useStartupMigrationNotices,
} from "@/hooks/useStartupChecks";
import { useProviderActions } from "@/hooks/useProviderActions";
import { useProviderPageActions } from "@/hooks/useProviderPageActions";
import {
  DEFAULT_VISIBLE_APPS,
  useAppNavigation,
  type View,
} from "@/hooks/useAppNavigation";
import { useOpenClawHealth } from "@/hooks/useOpenClaw";
import { useOpenHermesWebUI } from "@/hooks/useHermes";
import { useProxyStatus } from "@/hooks/useProxyStatus";
import { useUsageCacheBridge } from "@/hooks/useUsageCacheBridge";
import { useLastValidValue } from "@/hooks/useLastValidValue";
import { useWindowControls } from "@/hooks/useWindowControls";
import { useAppEventBridge } from "@/hooks/useAppEventBridge";
import { useLightweightModeShortcut } from "@/hooks/useLightweightMode";
import { isWindows, isLinux } from "@/lib/platform";
import { AppHeader, HEADER_HEIGHT } from "@/components/app/AppHeader";
import { WindowTitleBar } from "@/components/app/WindowTitleBar";
import { ProvidersView } from "@/components/app/ProvidersView";
import {
  HermesDashboardLaunchDialog,
  ProviderConfirmDialog,
} from "@/components/app/AppDialogs";

import { EnvWarningBanner } from "@/components/env/EnvWarningBanner";
import type { UnifiedMcpPanelHandle } from "@/components/mcp/UnifiedMcpPanel";
import type { PromptPanelHandle } from "@/components/prompts/PromptPanel";
import type {
  SkillsPageHandle,
  SkillsPageSource,
} from "@/components/skills/SkillsPage";
import type { UnifiedSkillsPanelHandle } from "@/components/skills/UnifiedSkillsPanel";
import { DeepLinkImportDialog } from "@/components/DeepLinkImportDialog";
import { CommandPalette } from "@/components/app/CommandPalette";
import { ShortcutSheet } from "@/components/app/ShortcutSheet";
import { useGlobalShortcuts } from "@/hooks/useGlobalShortcuts";
import { APP_ORDER } from "@/config/appLabels";
import type { SettingsSearchEntry } from "@/components/settings/settingsSearchIndex";
import { FirstRunNoticeDialog } from "@/components/FirstRunNoticeDialog";
import OpenClawHealthBanner from "@/components/openclaw/OpenClawHealthBanner";
import { SIMPLE_VIEWS, UsageScriptModal } from "@/components/app/simpleViews";
import {
  AddProviderDialog,
  EditProviderDialog,
  PromptPanel,
  SettingsPage,
  SkillsPage,
  UnifiedMcpPanel,
  UnifiedSkillsPanel,
} from "@/components/app/lazyViews";

const DEFAULT_DRAG_BAR_HEIGHT = isWindows() || isLinux() ? 0 : 28; // px

/** Views of the OpenClaw app that show the OpenClaw health banner. */
const OPENCLAW_BANNER_VIEWS: ReadonlySet<View> = new Set<View>([
  "providers",
  "workspace",
  "sessions",
  "openclawEnv",
  "openclawTools",
  "openclawAgents",
]);

function App() {
  const { data: settingsData } = useSettingsQuery();
  const visibleApps = settingsData?.visibleApps ?? DEFAULT_VISIBLE_APPS;
  const {
    activeApp,
    setActiveApp,
    sharedFeatureApp,
    currentView,
    setCurrentView,
  } = useAppNavigation(visibleApps);

  const [skillsDiscoverySource, setSkillsDiscoverySource] =
    useState<SkillsPageSource>("repos");
  const [settingsDefaultTab, setSettingsDefaultTab] = useState("general");
  const [settingsDefaultSection, setSettingsDefaultSection] = useState<
    string | undefined
  >();
  // FEAT-14: command palette and shortcut sheet
  const [isPaletteOpen, setIsPaletteOpen] = useState(false);
  const [isShortcutSheetOpen, setIsShortcutSheetOpen] = useState(false);
  const [isAddOpen, setIsAddOpen] = useState(false);
  const [editingProvider, setEditingProvider] = useState<Provider | null>(null);
  // PERF-01: the provider dialogs (forms + editors) load on first open.
  const addDialogLoaded = useRef(false);
  const editDialogLoaded = useRef(false);
  if (isAddOpen) addDialogLoaded.current = true;
  if (editingProvider) editDialogLoaded.current = true;
  const [usageProvider, setUsageProvider] = useState<Provider | null>(null);
  const [launchDashboardOpen, setLaunchDashboardOpen] = useState(false);

  const useAppWindowControls =
    isLinux() && (settingsData?.useAppWindowControls ?? false);
  const dragBarHeight = useAppWindowControls ? 32 : DEFAULT_DRAG_BAR_HEIGHT;
  const windowControls = useWindowControls({
    settings: settingsData,
    useAppWindowControls,
  });

  const { envConflicts, showEnvBanner, dismissEnvBanner, recheckEnvConflicts } =
    useEnvConflicts(activeApp);
  useStartupMigrationNotices();
  useUsageCacheBridge();
  useLightweightModeShortcut();

  const effectiveEditingProvider = useLastValidValue(editingProvider);
  const effectiveUsageProvider = useLastValidValue(usageProvider);

  const promptPanelRef = useRef<PromptPanelHandle>(null);
  const mcpPanelRef = useRef<UnifiedMcpPanelHandle>(null);
  const skillsPageRef = useRef<SkillsPageHandle>(null);
  const unifiedSkillsPanelRef = useRef<UnifiedSkillsPanelHandle>(null);

  const {
    isRunning: isProxyRunning,
    takeoverStatus,
    status: proxyStatus,
  } = useProxyStatus();
  const isCurrentAppTakeoverActive = takeoverStatus?.[activeApp] || false;
  const activeProviderId = useMemo(
    () =>
      proxyStatus?.active_targets?.find((t) => t.app_type === activeApp)
        ?.provider_id,
    [proxyStatus?.active_targets, activeApp],
  );

  const { data, isLoading, refetch } = useProvidersQuery(activeApp, {
    isProxyRunning,
  });
  const providers = useMemo(() => data?.providers ?? {}, [data]);
  const currentProviderId = data?.currentProviderId ?? "";
  const isOpenClawView =
    activeApp === "openclaw" && OPENCLAW_BANNER_VIEWS.has(currentView);
  const { data: openclawHealthWarnings = [] } =
    useOpenClawHealth(isOpenClawView);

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
  const pageActions = useProviderPageActions({
    activeApp,
    providers,
    refetch,
    addProvider,
    deleteProvider,
  });

  useAppEventBridge(activeApp, refetch);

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
    await updateProvider(provider, originalId);
    setEditingProvider(null);
  };

  const handleOpenSkillsDiscovery = () => {
    setSkillsDiscoverySource("repos");
    setCurrentView("skillsDiscovery");
  };

  const handleOpenSettings = (tab: string, section?: string) => {
    setSettingsDefaultTab(tab);
    setSettingsDefaultSection(section);
    setCurrentView("settings");
  };

  const shownApps = useMemo(
    () => APP_ORDER.filter((app) => visibleApps[app]),
    [visibleApps],
  );
  const paletteProviders = useMemo(
    () =>
      Object.values(providers)
        .sort(
          (a, b) =>
            (a.sortIndex ?? Number.MAX_SAFE_INTEGER) -
            (b.sortIndex ?? Number.MAX_SAFE_INTEGER),
        )
        .map((p) => ({ id: p.id, name: p.name })),
    [providers],
  );
  useGlobalShortcuts({
    onTogglePalette: () => setIsPaletteOpen((open) => !open),
    onShowShortcuts: () => setIsShortcutSheetOpen(true),
    onSwitchAppIndex: (index) => {
      const app = shownApps[index];
      if (app) setActiveApp(app);
    },
  });
  const handlePaletteSwitchProvider = (id: string) => {
    const provider = providers[id];
    if (!provider) return;
    setCurrentView("providers");
    void switchProvider(provider);
  };

  const skillsApp =
    sharedFeatureApp === "openclaw" ? "claude" : sharedFeatureApp;

  // REF-14: one renderer per view; anything unlisted (incl. "providers")
  // falls back to the provider list.
  const viewRegistry: Partial<Record<View, () => ReactNode>> = {
    settings: () => (
      <SettingsPage
        open={true}
        onOpenChange={() => setCurrentView("providers")}
        onImportSuccess={pageActions.handleImportSuccess}
        defaultTab={settingsDefaultTab}
        defaultSection={settingsDefaultSection}
      />
    ),
    prompts: () => (
      <PromptPanel
        ref={promptPanelRef}
        open={true}
        onOpenChange={() => setCurrentView("providers")}
        appId={sharedFeatureApp}
      />
    ),
    skills: () => (
      <UnifiedSkillsPanel
        ref={unifiedSkillsPanelRef}
        onOpenDiscovery={handleOpenSkillsDiscovery}
        currentApp={skillsApp}
      />
    ),
    skillsDiscovery: () => (
      <SkillsPage
        ref={skillsPageRef}
        initialApp={skillsApp}
        onSourceChange={setSkillsDiscoverySource}
      />
    ),
    mcp: () => (
      <UnifiedMcpPanel
        ref={mcpPanelRef}
        onOpenChange={() => setCurrentView("providers")}
      />
    ),
  };

  const renderProvidersView = () => (
    <ProvidersView
      activeApp={activeApp}
      providers={providers}
      currentProviderId={currentProviderId}
      isLoading={isLoading}
      isProxyRunning={isProxyRunning}
      isProxyTakeover={isProxyRunning && isCurrentAppTakeoverActive}
      activeProviderId={activeProviderId}
      onSwitch={switchProvider}
      onEdit={setEditingProvider}
      onConfirmAction={pageActions.setConfirmAction}
      onBulkDelete={pageActions.handleBulkDelete}
      onDisableOmo={pageActions.handleDisableOmo}
      onDisableOmoSlim={pageActions.handleDisableOmoSlim}
      onDuplicate={pageActions.handleDuplicateProvider}
      onConfigureUsage={setUsageProvider}
      onOpenWebsite={pageActions.handleOpenWebsite}
      onOpenTerminal={pageActions.handleOpenTerminal}
      onCreate={() => setIsAddOpen(true)}
      onSetAsDefaultModel={setAsDefaultModel}
    />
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
        <WindowTitleBar
          height={dragBarHeight}
          showWindowControls={useAppWindowControls}
          isWindowMaximized={windowControls.isWindowMaximized}
          onMinimize={windowControls.handleWindowMinimize}
          onToggleMaximize={windowControls.handleWindowToggleMaximize}
          onClose={windowControls.handleWindowClose}
        />
      )}
      {showEnvBanner && envConflicts.length > 0 && (
        <EnvWarningBanner
          conflicts={envConflicts}
          onDismiss={dismissEnvBanner}
          onDeleted={recheckEnvConflicts}
        />
      )}

      <AppHeader
        top={dragBarHeight}
        activeApp={activeApp}
        sharedFeatureApp={sharedFeatureApp}
        onSwitchApp={setActiveApp}
        visibleApps={visibleApps}
        currentView={currentView}
        onNavigate={setCurrentView}
        settings={settingsData}
        isProxyRunning={isProxyRunning}
        isCurrentAppTakeoverActive={isCurrentAppTakeoverActive}
        onOpenSettings={handleOpenSettings}
        onAddProvider={() => setIsAddOpen(true)}
        onOpenHermesWebUI={() => void openHermesWebUI()}
        skillsDiscoverySource={skillsDiscoverySource}
        onOpenSkillsDiscovery={handleOpenSkillsDiscovery}
        promptPanelRef={promptPanelRef}
        mcpPanelRef={mcpPanelRef}
        skillsPageRef={skillsPageRef}
        unifiedSkillsPanelRef={unifiedSkillsPanelRef}
      />

      <main className="flex-1 min-h-0 flex flex-col overflow-y-auto animate-fade-in">
        {isOpenClawView && openclawHealthWarnings.length > 0 && (
          <OpenClawHealthBanner warnings={openclawHealthWarnings} />
        )}
        <Suspense fallback={null}>
          <AnimatePresence mode="wait">
            <motion.div
              key={currentView}
              className="flex-1 min-h-0"
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.2 }}
            >
              {viewRegistry[currentView]?.() ??
                SIMPLE_VIEWS[currentView]?.(sharedFeatureApp) ??
                renderProvidersView()}
            </motion.div>
          </AnimatePresence>
        </Suspense>
      </main>

      {/* Mounted on first open (then kept, so closing still animates). */}
      {addDialogLoaded.current && (
        <Suspense fallback={null}>
          <AddProviderDialog
            open={isAddOpen}
            onOpenChange={setIsAddOpen}
            appId={activeApp}
            onSubmit={addProvider}
          />
        </Suspense>
      )}

      {editDialogLoaded.current && (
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
            appId={activeApp}
            isProxyTakeover={isCurrentAppTakeoverActive}
          />
        </Suspense>
      )}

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

      <ProviderConfirmDialog
        confirmAction={pageActions.confirmAction}
        onConfirm={() => void pageActions.handleConfirmAction()}
        onCancel={() => pageActions.setConfirmAction(null)}
      />

      <HermesDashboardLaunchDialog
        open={launchDashboardOpen}
        onOpenChange={setLaunchDashboardOpen}
      />

      <CommandPalette
        open={isPaletteOpen}
        onOpenChange={setIsPaletteOpen}
        apps={shownApps}
        activeApp={activeApp}
        providers={paletteProviders}
        currentProviderId={currentProviderId}
        onSwitchApp={setActiveApp}
        onSwitchProvider={handlePaletteSwitchProvider}
        onOpenSettings={(entry: SettingsSearchEntry) =>
          handleOpenSettings(entry.tab, entry.id)
        }
        onRunHealthCheck={() => handleOpenSettings("advanced", "healthCheck")}
        onShowShortcuts={() => setIsShortcutSheetOpen(true)}
      />
      <ShortcutSheet
        open={isShortcutSheetOpen}
        onOpenChange={setIsShortcutSheetOpen}
      />

      <DeepLinkImportDialog />
      <FirstRunNoticeDialog />
    </div>
  );
}

export default App;
