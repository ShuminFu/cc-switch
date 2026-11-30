import { lazy, Suspense, useEffect, useMemo, useState, useRef } from "react";
import { useTranslation } from "react-i18next";
import { motion, AnimatePresence } from "framer-motion";
import type { Provider, VisibleApps } from "@/types";
import { useProvidersQuery, useSettingsQuery } from "@/lib/query";
import type { AppId } from "@/lib/api";
import { useProviderActions } from "@/hooks/useProviderActions";
import { useOpenClawHealth } from "@/hooks/useOpenClaw";
import { useOpenHermesWebUI } from "@/hooks/useHermes";
import { useProxyStatus } from "@/hooks/useProxyStatus";
import { useAutoCompact } from "@/hooks/useAutoCompact";
import { useUsageCacheBridge } from "@/hooks/useUsageCacheBridge";
import { useLastValidValue } from "@/hooks/useLastValidValue";
import { useScanUnmanagedSkills } from "@/hooks/useSkills";
import { ShortcutsDialog } from "@/components/ShortcutsDialog";
import { useLastCrashNotice } from "@/hooks/useLastCrashNotice";
import { useAppShortcuts } from "@/hooks/useAppShortcuts";
import { useWindowControls } from "@/hooks/useWindowControls";
import { useEnvConflicts } from "@/hooks/useEnvConflicts";
import { useMigrationNotices } from "@/hooks/useMigrationNotices";
import { useAppEventBridges } from "@/hooks/useAppEventBridges";
import { isWindows, isLinux } from "@/lib/platform";
import { ProviderList } from "@/components/providers/ProviderList";
import { AddProviderDialog } from "@/components/providers/AddProviderDialog";
import { EditProviderDialog } from "@/components/providers/EditProviderDialog";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { EnvWarningBanner } from "@/components/env/EnvWarningBanner";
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
import { AppHeader, HEADER_HEIGHT } from "@/app/AppHeader";
import {
  ProviderToolbar,
  ProxyProfileControls,
} from "@/app/ProviderHeaderControls";
import { HermesLaunchDialog } from "@/app/HermesLaunchDialog";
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

// 次要视图与弹窗按需加载，缩小首屏主包（PERF-01）
const UsageScriptModal = lazy(() => import("@/components/UsageScriptModal"));

const DEFAULT_DRAG_BAR_HEIGHT = isWindows() || isLinux() ? 0 : 28; // px

function App() {
  const { t } = useTranslation();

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

  useEffect(() => {
    persistView(currentView);
  }, [currentView]);

  // 上次运行崩溃：提示一次，并提供打开日志目录的入口（PLAT-07 / PLAT-F4）
  useLastCrashNotice();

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

  const effectiveEditingProvider = useLastValidValue(editingProvider);
  const effectiveUsageProvider = useLastValidValue(usageProvider);

  const toolbarRef = useRef<HTMLDivElement>(null);
  const isToolbarCompact = useAutoCompact(toolbarRef);

  useUsageCacheBridge();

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
    goBack: (view) =>
      setCurrentView(view === "skillsDiscovery" ? "skills" : "providers"),
  });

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
    await updateProvider(provider, originalId);
    setEditingProvider(null);
  };

  const handleOpenSkillsDiscovery = () => {
    setSkillsDiscoverySource("repos");
    setCurrentView("skillsDiscovery");
  };

  const providersView = (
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
                activeApp === "claude" ? handleOpenTerminal : undefined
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
          </motion.div>
        </AnimatePresence>
      </div>
    </div>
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

      <AddProviderDialog
        open={isAddOpen}
        onOpenChange={setIsAddOpen}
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

      <HermesLaunchDialog
        open={launchDashboardOpen}
        onClose={() => setLaunchDashboardOpen(false)}
      />

      <DeepLinkImportDialog />
      <FirstRunNoticeDialog />
      <ShortcutsDialog open={shortcutsOpen} onOpenChange={setShortcutsOpen} />
    </div>
  );
}

export default App;
