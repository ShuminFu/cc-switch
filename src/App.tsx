import { useMemo, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import type { VisibleApps } from "@/types";
import { useProvidersQuery, useSettingsQuery } from "@/lib/query";
import { providersApi } from "@/lib/api";
import { providerKeys } from "@/lib/query/keys";
import { APP_CAPABILITIES } from "@/config/appConfig";
import { isLinux, isWindows } from "@/lib/platform";
import {
  HEALTH_BANNER_VIEWS,
  useAppNavigation,
} from "@/hooks/useAppNavigation";
import { useAppEventBridges } from "@/hooks/useAppEventBridges";
import { useStartupChecks } from "@/hooks/useStartupChecks";
import { useWindowControls } from "@/hooks/useWindowControls";
import { useOpenClawHealth } from "@/hooks/useOpenClaw";
import { useProxyStatus } from "@/hooks/useProxyStatus";
import { useAutoCompact } from "@/hooks/useAutoCompact";
import { useUsageCacheBridge } from "@/hooks/useUsageCacheBridge";
import { AppWindowBar } from "@/components/app/AppWindowBar";
import { AppHeader, HEADER_HEIGHT } from "@/components/app/AppHeader";
import { AppToolbar } from "@/components/app/AppToolbar";
import {
  AppViewContent,
  useAppPanelRefs,
} from "@/components/app/AppViewContent";
import { ProvidersView } from "@/components/app/ProvidersView";
import type { SkillsPageSource } from "@/components/skills/SkillsPage";
import { EnvWarningBanner } from "@/components/env/EnvWarningBanner";
import OpenClawHealthBanner from "@/components/openclaw/OpenClawHealthBanner";
import { DeepLinkImportDialog } from "@/components/DeepLinkImportDialog";
import { FirstRunNoticeDialog } from "@/components/FirstRunNoticeDialog";

const DEFAULT_DRAG_BAR_HEIGHT = isWindows() || isLinux() ? 0 : 28; // px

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

function App() {
  const queryClient = useQueryClient();

  const { data: settingsData } = useSettingsQuery();
  const useAppWindowControls =
    isLinux() && (settingsData?.useAppWindowControls ?? false);
  const dragBarHeight = useAppWindowControls ? 32 : DEFAULT_DRAG_BAR_HEIGHT;
  const contentTopOffset = dragBarHeight + HEADER_HEIGHT;
  const visibleApps = settingsData?.visibleApps ?? ALL_APPS_VISIBLE;

  const {
    activeApp,
    setActiveApp,
    currentView,
    setCurrentView,
    settingsDefaultTab,
    openSettings,
    goBack,
  } = useAppNavigation(visibleApps);
  const capabilities = APP_CAPABILITIES[activeApp];

  const [skillsDiscoverySource, setSkillsDiscoverySource] =
    useState<SkillsPageSource>("repos");
  const [isAddOpen, setIsAddOpen] = useState(false);

  const toolbarRef = useRef<HTMLDivElement>(null);
  const isToolbarCompact = useAutoCompact(toolbarRef);
  const panelRefs = useAppPanelRefs();

  useUsageCacheBridge();

  const windowControls = useWindowControls(
    useAppWindowControls,
    Boolean(settingsData),
  );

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

  const {
    data,
    isLoading,
    isError: isProvidersError,
    error: providersError,
    isFetching: isProvidersFetching,
    refetch,
  } = useProvidersQuery(activeApp, {
    isProxyRunning,
  });
  const providers = useMemo(() => data?.providers ?? {}, [data]);
  const currentProviderId = data?.currentProviderId ?? "";

  const showHealthBanner =
    capabilities.healthBanner && HEALTH_BANNER_VIEWS.includes(currentView);
  const { data: openclawHealthWarnings = [] } =
    useOpenClawHealth(showHealthBanner);

  useAppEventBridges(activeApp, refetch);
  const { envConflicts, showEnvBanner, dismissEnvBanner, recheckEnvConflicts } =
    useStartupChecks(activeApp);

  const handleOpenSkillsDiscovery = () => {
    setSkillsDiscoverySource("repos");
    setCurrentView("skillsDiscovery");
  };

  const handleImportSuccess = async () => {
    try {
      // refetchType "all" also refetches inactive provider lists, so no
      // separate refetchQueries pass is needed.
      await queryClient.invalidateQueries({
        queryKey: providerKeys.all,
        refetchType: "all",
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

  return (
    <div
      className="flex flex-col h-screen overflow-hidden bg-background text-foreground selection:bg-primary/30 pb-4"
      style={{ overflowX: "hidden", paddingTop: contentTopOffset }}
    >
      {(dragBarHeight > 0 || useAppWindowControls) && (
        <AppWindowBar
          height={dragBarHeight}
          showControls={useAppWindowControls}
          isMaximized={windowControls.isWindowMaximized}
          onMinimize={() => void windowControls.minimize()}
          onToggleMaximize={() => void windowControls.toggleMaximize()}
          onClose={() => void windowControls.close()}
        />
      )}
      {showEnvBanner && (
        <EnvWarningBanner
          conflicts={envConflicts}
          onDismiss={dismissEnvBanner}
          onDeleted={recheckEnvConflicts}
        />
      )}

      <AppHeader
        top={dragBarHeight}
        currentView={currentView}
        activeApp={activeApp}
        isProxyRunning={isProxyRunning}
        isCurrentAppTakeoverActive={isCurrentAppTakeoverActive}
        enableLocalProxy={Boolean(settingsData?.enableLocalProxy)}
        enableFailoverToggle={Boolean(settingsData?.enableFailoverToggle)}
        showProfileSwitcher={settingsData?.showProfileSwitcher ?? true}
        toolbarRef={toolbarRef}
        onBack={goBack}
        onOpenSettings={openSettings}
        toolbar={
          <AppToolbar
            currentView={currentView}
            activeApp={activeApp}
            visibleApps={visibleApps}
            compact={isToolbarCompact}
            panelRefs={panelRefs}
            skillsDiscoverySource={skillsDiscoverySource}
            onSwitchApp={setActiveApp}
            onNavigate={setCurrentView}
            onOpenSkillsDiscovery={handleOpenSkillsDiscovery}
            onAddProvider={() => setIsAddOpen(true)}
          />
        }
      />

      <main className="flex-1 min-h-0 flex flex-col overflow-y-auto animate-fade-in">
        {showHealthBanner && openclawHealthWarnings.length > 0 && (
          <OpenClawHealthBanner warnings={openclawHealthWarnings} />
        )}
        <AppViewContent
          currentView={currentView}
          activeApp={activeApp}
          panelRefs={panelRefs}
          settingsDefaultTab={settingsDefaultTab}
          onClose={() => setCurrentView("providers")}
          onImportSuccess={handleImportSuccess}
          onOpenSkillsDiscovery={handleOpenSkillsDiscovery}
          onSkillsDiscoverySourceChange={setSkillsDiscoverySource}
          providersView={
            <ProvidersView
              activeApp={activeApp}
              providers={providers}
              currentProviderId={currentProviderId}
              isLoading={isLoading}
              loadError={isProvidersError ? providersError : null}
              onRetryLoad={() => void refetch()}
              isRetryingLoad={isProvidersFetching}
              isProxyRunning={isProxyRunning}
              isCurrentAppTakeoverActive={isCurrentAppTakeoverActive}
              activeProviderId={activeProviderId}
              isAddOpen={isAddOpen}
              onAddOpenChange={setIsAddOpen}
            />
          }
        />
      </main>

      <DeepLinkImportDialog />
      <FirstRunNoticeDialog />
    </div>
  );
}

export default App;
