import { Suspense, useEffect, useMemo, useState, useRef } from "react";
import type { Provider, VisibleApps } from "@/types";
import { useProvidersQuery, useSettingsQuery } from "@/lib/query";
import type { AppId } from "@/lib/api";
import { useProviderActions } from "@/hooks/useProviderActions";
import { useOpenClawHealth } from "@/hooks/useOpenClaw";
import { useOpenHermesWebUI } from "@/hooks/useHermes";
import { useProxyStatus } from "@/hooks/useProxyStatus";
import { useAutoCompact } from "@/hooks/useAutoCompact";
import { useUsageCacheBridge } from "@/hooks/useUsageCacheBridge";
import { usePresetFeedBridge } from "@/hooks/usePresetFeed";
import { useScanUnmanagedSkills } from "@/hooks/useSkills";
import { ShortcutsDialog } from "@/components/ShortcutsDialog";
import { useLastCrashNotice } from "@/hooks/useLastCrashNotice";
import { useHealthMonitor } from "@/hooks/useHealthMonitor";
import { useTauriEvent } from "@/hooks/useTauriEvent";
import { CrashRecoveryDialog } from "@/components/doctor/CrashRecoveryDialog";
import { OPEN_APP_EVENT } from "@/lib/health";
import { useAppShortcuts } from "@/hooks/useAppShortcuts";
import { useWindowControls } from "@/hooks/useWindowControls";
import { useEnvConflicts } from "@/hooks/useEnvConflicts";
import { useMigrationNotices } from "@/hooks/useMigrationNotices";
import { useAppEventBridges } from "@/hooks/useAppEventBridges";
import { SyncConflictHost } from "@/components/settings/sync/SyncConflictHost";
import { isWindows, isLinux } from "@/lib/platform";
import { EnvWarningBanner } from "@/components/env/EnvWarningBanner";
import { LiveExternalEditsBanner } from "@/components/liveConfig/LiveExternalEditsBanner";
import { useSwitchWithPreview } from "@/components/liveConfig/useSwitchWithPreview";
import type {
  SkillsPageHandle,
  SkillsPageSource,
} from "@/components/skills/SkillsPage";
import type { PromptPanelHandle } from "@/components/prompts/PromptPanel";
import type { UnifiedMcpPanelHandle } from "@/components/mcp/UnifiedMcpPanel";
import type { UnifiedSkillsPanelHandle } from "@/components/skills/UnifiedSkillsPanel";
import { DeepLinkImportDialog } from "@/components/DeepLinkImportDialog";
import { FirstRunNoticeDialog } from "@/components/FirstRunNoticeDialog";
import OpenClawHealthBanner from "@/components/openclaw/OpenClawHealthBanner";
import { showsOpenClawHealth, type View } from "@/app/views";
import { WindowDragBar } from "@/app/WindowDragBar";
import { HeaderTitle, type SettingsTab } from "@/app/HeaderTitle";
import { ViewToolbarActions } from "@/app/ViewToolbarActions";
import { ViewRouter } from "@/app/ViewRouter";
import { ProviderDialogs } from "@/app/ProviderDialogs";
import { ProvidersView } from "@/app/ProvidersView";
import { AppHeader, HEADER_HEIGHT } from "@/app/AppHeader";
import {
  ProviderToolbar,
  ProxyProfileControls,
} from "@/app/ProviderHeaderControls";
import { HermesLaunchDialog } from "@/app/HermesLaunchDialog";
import { AppCommandPalette } from "@/app/AppCommandPalette";
import {
  DEFAULT_VISIBLE_APPS,
  fallbackVisibleApp,
  persistView,
  readInitialApp,
  readInitialView,
  supportsSessions,
} from "@/app/appState";
import {
  useProviderListActions,
  type ProviderConfirmAction,
} from "@/app/useProviderListActions";

const DEFAULT_DRAG_BAR_HEIGHT = isWindows() || isLinux() ? 0 : 28; // px

function App() {
  const [activeApp, setActiveApp] = useState<AppId>(readInitialApp);
  const sharedFeatureApp: AppId =
    activeApp === "claude-desktop" ? "claude" : activeApp;
  const [currentView, setCurrentView] = useState<View>(readInitialView);
  const [skillsDiscoverySource, setSkillsDiscoverySource] =
    useState<SkillsPageSource>("repos");
  const [settingsDefaultTab, setSettingsDefaultTab] =
    useState<SettingsTab>("general");
  const [isAddOpen, setIsAddOpen] = useState(false);
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  const [paletteOpen, setPaletteOpen] = useState(false);

  useEffect(() => {
    persistView(currentView);
  }, [currentView]);

  // 上次运行崩溃：显示崩溃恢复对话框（PLAT-07 / PLAT-F4）
  const { crashSummary, dismissCrash } = useLastCrashNotice();

  // Doctor（UX-F6）：托盘健康项 / 启动自检提示 / 工具更新提示都会打开设置页对应标签
  const openSettingsTab = (tab: SettingsTab) => {
    setSettingsDefaultTab(tab);
    setCurrentView("settings");
  };
  useHealthMonitor({
    onOpenDoctor: () => openSettingsTab("doctor"),
    onOpenAbout: () => openSettingsTab("about"),
  });
  useTauriEvent("open-doctor", () => openSettingsTab("doctor"));
  useEffect(() => {
    const onOpenApp = (event: Event) => {
      const app = (event as CustomEvent<string | null>).detail;
      if (app) setActiveApp(app as AppId);
      setCurrentView("providers");
    };
    window.addEventListener(OPEN_APP_EVENT, onOpenApp);
    return () => window.removeEventListener(OPEN_APP_EVENT, onOpenApp);
  }, []);

  const { data: settingsData } = useSettingsQuery();
  const useAppWindowControls =
    isLinux() && (settingsData?.useAppWindowControls ?? false);
  const dragBarHeight = useAppWindowControls ? 32 : DEFAULT_DRAG_BAR_HEIGHT;
  const contentTopOffset = dragBarHeight + HEADER_HEIGHT;
  // 默认值必须是稳定引用：内联对象每次渲染都是新值，会让下面的 effect 每次渲染都执行
  const visibleApps: VisibleApps =
    settingsData?.visibleApps ?? DEFAULT_VISIBLE_APPS;

  useEffect(() => {
    const fallback = fallbackVisibleApp(visibleApps, activeApp);
    if (fallback) setActiveApp(fallback);
  }, [visibleApps, activeApp]);

  // Fallback from sessions view when switching to an app without session support
  useEffect(() => {
    if (currentView === "sessions" && !supportsSessions(sharedFeatureApp)) {
      setCurrentView("providers");
    }
  }, [sharedFeatureApp, currentView]);

  const [editingProvider, setEditingProvider] = useState<Provider | null>(null);
  const [usageProvider, setUsageProvider] = useState<Provider | null>(null);
  const [confirmAction, setConfirmAction] =
    useState<ProviderConfirmAction | null>(null);

  const toolbarRef = useRef<HTMLDivElement>(null);
  const isToolbarCompact = useAutoCompact(toolbarRef);

  useUsageCacheBridge();
  usePresetFeedBridge();

  const promptPanelRef = useRef<PromptPanelHandle>(null);
  const mcpPanelRef = useRef<UnifiedMcpPanelHandle>(null);
  const skillsPageRef = useRef<SkillsPageHandle>(null);
  const unifiedSkillsPanelRef = useRef<UnifiedSkillsPanelHandle>(null);
  // 订阅未管理 Skill 的共享缓存（实际扫描由 UnifiedSkillsPanel 进入页面时触发）。
  // 这里 enabled 默认 false，仅用于「导入」按钮的绿点提示，不主动发起扫描。
  const { data: unmanagedSkills } = useScanUnmanagedSkills();
  const hasUnmanagedSkills = (unmanagedSkills?.length ?? 0) > 0;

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

  const { data, isLoading, refetch } = useProvidersQuery(activeApp, {
    isProxyRunning,
  });
  const providers = useMemo(() => data?.providers ?? {}, [data]);
  const currentProviderId = data?.currentProviderId ?? "";
  const isOpenClawView =
    activeApp === "openclaw" && showsOpenClawHealth(currentView);
  const { data: openclawHealthWarnings = [] } =
    useOpenClawHealth(isOpenClawView);
  const hasSkillsSupport = sharedFeatureApp !== "openclaw";
  const hasSessionSupport = supportsSessions(sharedFeatureApp);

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

  // LIVE-F1: optional dry-run preview before switching
  const { handleSwitch, dialog: switchPreviewDialog } = useSwitchWithPreview(
    activeApp,
    settingsData?.previewLiveChanges ?? false,
    switchProvider,
  );

  const {
    disableOmo: handleDisableOmo,
    disableOmoSlim: handleDisableOmoSlim,
    openWebsite: handleOpenWebsite,
    confirmProviderAction,
    duplicateProvider: handleDuplicateProvider,
    openTerminal: handleOpenTerminal,
    refreshAfterImport: handleImportSuccess,
  } = useProviderListActions({
    activeApp,
    providers,
    addProvider,
    deleteProvider,
    refetch,
  });

  const handleConfirmAction = async () => {
    if (!confirmAction) return;
    await confirmProviderAction(confirmAction);
    setConfirmAction(null);
  };

  // 后端事件 → 缓存刷新 / 提示（供应商切换、通用供应商同步、项目应用、同步状态、官方供应商警告）
  useAppEventBridges(activeApp, refetch);

  // 自绘窗口控制（Linux 可选）：最大化状态同步、装饰开关与最小化/最大化/关闭（REF-20 拆出）
  const {
    isWindowMaximized,
    minimize: handleWindowMinimize,
    toggleMaximize: handleWindowToggleMaximize,
    close: handleWindowClose,
  } = useWindowControls({
    useAppWindowControls,
    settingsLoaded: Boolean(settingsData),
  });

  // 环境变量冲突：启动时全量检查、切换应用时增量检查（REF-20 拆出）
  const { envConflicts, showEnvBanner, dismissEnvBanner, recheckEnvConflicts } =
    useEnvConflicts(activeApp);

  // 启动时的迁移结果提示（配置迁移 / Skills SSOT 迁移）
  useMigrationNotices();

  // 全局快捷键：⌘/Ctrl+, 设置、? 速查表、Esc 返回（UX-22，REF-20 拆出）
  useAppShortcuts({
    currentView,
    openSettings: () => setCurrentView("settings"),
    openShortcutsHelp: () => setShortcutsOpen(true),
    toggleCommandPalette: () => setPaletteOpen((open) => !open),
    goBack: (view) =>
      setCurrentView(view === "skillsDiscovery" ? "skills" : "providers"),
  });

  const [launchDashboardOpen, setLaunchDashboardOpen] = useState(false);
  const openHermesWebUI = useOpenHermesWebUI(() =>
    setLaunchDashboardOpen(true),
  );

  const handleOpenSkillsDiscovery = () => {
    setSkillsDiscoverySource("repos");
    setCurrentView("skillsDiscovery");
  };

  const providersView = (
    <ProvidersView
      appId={activeApp}
      providers={providers}
      currentProviderId={currentProviderId}
      isLoading={isLoading}
      isProxyRunning={isProxyRunning}
      isProxyTakeover={isProxyRunning && isCurrentAppTakeoverActive}
      activeProviderId={activeProviderId}
      onSwitch={handleSwitch}
      onEdit={setEditingProvider}
      onDelete={(provider) => setConfirmAction({ provider, action: "delete" })}
      onRemoveFromConfig={(provider) =>
        setConfirmAction({ provider, action: "remove" })
      }
      onDisableOmo={handleDisableOmo}
      onDisableOmoSlim={handleDisableOmoSlim}
      onDuplicate={handleDuplicateProvider}
      onConfigureUsage={setUsageProvider}
      onOpenWebsite={handleOpenWebsite}
      onOpenTerminal={handleOpenTerminal}
      onCreate={() => setIsAddOpen(true)}
      onSetDefaultModel={setAsDefaultModel}
    />
  );

  return (
    <div
      className="flex flex-col h-screen overflow-hidden bg-background text-foreground selection:bg-primary/30 pb-4"
      style={{ overflowX: "hidden", paddingTop: contentTopOffset }}
    >
      {(dragBarHeight > 0 || useAppWindowControls) && (
        <WindowDragBar
          height={dragBarHeight}
          showControls={useAppWindowControls}
          isMaximized={isWindowMaximized}
          onMinimize={() => void handleWindowMinimize()}
          onToggleMaximize={() => void handleWindowToggleMaximize()}
          onClose={() => void handleWindowClose()}
        />
      )}
      <SyncConflictHost />
      {showEnvBanner && envConflicts.length > 0 && (
        <EnvWarningBanner
          conflicts={envConflicts}
          onDismiss={dismissEnvBanner}
          onDeleted={recheckEnvConflicts}
        />
      )}

      <AppHeader
        top={dragBarHeight}
        toolbarRef={toolbarRef}
        title={
          <HeaderTitle
            currentView={currentView}
            sharedFeatureApp={sharedFeatureApp}
            takeoverActive={isCurrentAppTakeoverActive}
            proxyRunning={isProxyRunning}
            onNavigate={setCurrentView}
            onOpenSettings={(tab) => {
              setSettingsDefaultTab(tab);
              setCurrentView("settings");
            }}
          />
        }
        controls={
          currentView === "providers" && (
            <ProxyProfileControls
              activeApp={activeApp}
              enableLocalProxy={Boolean(settingsData?.enableLocalProxy)}
              enableFailoverToggle={Boolean(settingsData?.enableFailoverToggle)}
              showProfileSwitcher={settingsData?.showProfileSwitcher ?? true}
            />
          )
        }
        toolbar={
          <>
            <ViewToolbarActions
              currentView={currentView}
              promptPanelRef={promptPanelRef}
              mcpPanelRef={mcpPanelRef}
              unifiedSkillsPanelRef={unifiedSkillsPanelRef}
              skillsPageRef={skillsPageRef}
              skillsDiscoverySource={skillsDiscoverySource}
              hasUnmanagedSkills={hasUnmanagedSkills}
              onOpenSkillsDiscovery={handleOpenSkillsDiscovery}
            />
            {currentView === "providers" && (
              <ProviderToolbar
                activeApp={activeApp}
                visibleApps={visibleApps}
                compact={isToolbarCompact}
                hasSkillsSupport={hasSkillsSupport}
                hasSessionSupport={hasSessionSupport}
                onSwitchApp={setActiveApp}
                onNavigate={setCurrentView}
                onOpenHermesWebUI={() => void openHermesWebUI()}
                onAdd={() => setIsAddOpen(true)}
              />
            )}
          </>
        }
      />

      <main className="flex-1 min-h-0 flex flex-col overflow-y-auto animate-fade-in">
        {currentView === "providers" && (
          <LiveExternalEditsBanner appId={activeApp} />
        )}
        {isOpenClawView && openclawHealthWarnings.length > 0 && (
          <OpenClawHealthBanner warnings={openclawHealthWarnings} />
        )}
        <Suspense fallback={null}>
          <ViewRouter
            currentView={currentView}
            sharedFeatureApp={sharedFeatureApp}
            settingsDefaultTab={settingsDefaultTab}
            promptPanelRef={promptPanelRef}
            mcpPanelRef={mcpPanelRef}
            unifiedSkillsPanelRef={unifiedSkillsPanelRef}
            skillsPageRef={skillsPageRef}
            onClose={() => setCurrentView("providers")}
            onImportSuccess={handleImportSuccess}
            onOpenSkillsDiscovery={handleOpenSkillsDiscovery}
            onSkillsSourceChange={setSkillsDiscoverySource}
            providersView={providersView}
          />
        </Suspense>
      </main>

      {switchPreviewDialog}

      <ProviderDialogs
        appId={activeApp}
        isProxyTakeover={isCurrentAppTakeoverActive}
        addOpen={isAddOpen}
        onAddOpenChange={setIsAddOpen}
        addProvider={addProvider}
        editingProvider={editingProvider}
        onEditClose={() => setEditingProvider(null)}
        updateProvider={updateProvider}
        usageProvider={usageProvider}
        onUsageClose={() => setUsageProvider(null)}
        saveUsageScript={saveUsageScript}
        confirmAction={confirmAction}
        onConfirm={() => void handleConfirmAction()}
        onConfirmCancel={() => setConfirmAction(null)}
      />

      <HermesLaunchDialog
        open={launchDashboardOpen}
        onClose={() => setLaunchDashboardOpen(false)}
      />

      <DeepLinkImportDialog />
      <FirstRunNoticeDialog />
      <ShortcutsDialog open={shortcutsOpen} onOpenChange={setShortcutsOpen} />
      <CrashRecoveryDialog summary={crashSummary} onClose={dismissCrash} />
      <AppCommandPalette
        open={paletteOpen}
        onOpenChange={setPaletteOpen}
        activeApp={activeApp}
        visibleApps={visibleApps}
        currentView={currentView}
        hasSkillsSupport={hasSkillsSupport}
        hasSessionSupport={hasSessionSupport}
        providers={providers}
        currentProviderId={currentProviderId}
        switchProvider={switchProvider}
        enableLocalProxy={Boolean(settingsData?.enableLocalProxy)}
        enableFailoverToggle={Boolean(settingsData?.enableFailoverToggle)}
        onNavigate={setCurrentView}
        onSwitchApp={setActiveApp}
        onOpenSettings={(tab) => {
          setSettingsDefaultTab(tab);
          setCurrentView("settings");
        }}
        onAddProvider={() => {
          setCurrentView("providers");
          setIsAddOpen(true);
        }}
        onOpenShortcuts={() => setShortcutsOpen(true)}
        onOpenHermesWebUI={() => void openHermesWebUI()}
      />
    </div>
  );
}

export default App;
