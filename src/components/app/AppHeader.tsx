import { useRef, type CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import { motion, AnimatePresence } from "framer-motion";
import {
  Plus,
  Settings,
  ArrowLeft,
  Book,
  Brain,
  Wrench,
  History,
  BarChart2,
  Download,
  FolderArchive,
  Search,
  FolderOpen,
  KeyRound,
  Shield,
  Cpu,
  LayoutDashboard,
  Command as CommandIcon,
} from "lucide-react";
import type { Settings as AppSettings, VisibleApps } from "@/types";
import type { AppId } from "@/lib/api";
import { useAutoCompact } from "@/hooks/useAutoCompact";
import { useScanUnmanagedSkills } from "@/hooks/useSkills";
import { cn } from "@/lib/utils";
import { DRAG_REGION_ATTR, DRAG_REGION_STYLE } from "@/lib/platform";
import { AppSwitcher } from "@/components/AppSwitcher";
import { ProfileSwitcher } from "@/components/profiles/ProfileSwitcher";
import { UpdateBadge } from "@/components/UpdateBadge";
import { ProxyToggle } from "@/components/proxy/ProxyToggle";
import { ClaudeDesktopRouteToggle } from "@/components/proxy/ClaudeDesktopRouteToggle";
import { FailoverToggle } from "@/components/proxy/FailoverToggle";
import {
  getSkillsPageHeaderActions,
  type SkillsPageSource,
} from "@/components/skills/skillsPageHeader";
import { McpIcon } from "@/components/BrandIcons";
import { Button } from "@/components/ui/button";
import { formatShortcut, getShortcut } from "@/lib/shortcuts";
import { HEADER_HEIGHT, type AppPanelRefs, type View } from "./types";

const addActionButtonClass =
  "bg-orange-500 hover:bg-orange-600 dark:bg-orange-500 dark:hover:bg-orange-600 text-white shadow-lg shadow-orange-500/30 dark:shadow-orange-500/40 rounded-full w-8 h-8";

export interface AppHeaderProps {
  dragBarHeight: number;
  currentView: View;
  setCurrentView: (view: View) => void;
  activeApp: AppId;
  setActiveApp: (app: AppId) => void;
  sharedFeatureApp: AppId;
  visibleApps: VisibleApps;
  settingsData: AppSettings | undefined;
  isProxyRunning: boolean;
  isCurrentAppTakeoverActive: boolean;
  hasSkillsSupport: boolean;
  hasSessionSupport: boolean;
  skillsDiscoverySource: SkillsPageSource;
  panelRefs: AppPanelRefs;
  setSettingsDefaultTab: (tab: string) => void;
  handleOpenSkillsDiscovery: () => void;
  openHermesWebUI: () => unknown;
  setIsAddOpen: (open: boolean) => void;
  /** Opens the command palette (CCS-725). */
  onOpenPalette?: () => void;
}

/**
 * Main header: title / back navigation, proxy toggles, app switcher and the
 * per-view toolbar actions (extracted from App.tsx, CCS-213).
 */
export function AppHeader({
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
  panelRefs: {
    promptPanelRef,
    mcpPanelRef,
    skillsPageRef,
    unifiedSkillsPanelRef,
  },
  setSettingsDefaultTab,
  handleOpenSkillsDiscovery,
  openHermesWebUI,
  setIsAddOpen,
  onOpenPalette,
}: AppHeaderProps) {
  const { t } = useTranslation();
  const toolbarRef = useRef<HTMLDivElement>(null);
  const isToolbarCompact = useAutoCompact(toolbarRef);

  // 订阅未管理 Skill 的共享缓存（实际扫描由 UnifiedSkillsPanel 进入页面时触发）。
  // 这里 enabled 默认 false，仅用于「导入」按钮的绿点提示，不主动发起扫描。
  const { data: unmanagedSkills } = useScanUnmanagedSkills();
  const hasUnmanagedSkills = (unmanagedSkills?.length ?? 0) > 0;

  return (
    <header
      className="fixed z-50 w-full transition-all duration-300 bg-background/80 backdrop-blur-md"
      {...DRAG_REGION_ATTR}
      style={
        {
          ...DRAG_REGION_STYLE,
          top: dragBarHeight,
          height: HEADER_HEIGHT,
        } as CSSProperties
      }
    >
      <div
        className="flex h-full items-center justify-between gap-2 px-6"
        {...DRAG_REGION_ATTR}
        style={{ ...DRAG_REGION_STYLE } as CSSProperties}
      >
        <div
          className="flex items-center gap-1"
          style={{ WebkitAppRegion: "no-drag" } as CSSProperties}
        >
          {currentView !== "providers" ? (
            <div className="flex items-center gap-2">
              <Button
                aria-label={t("common.back")}
                variant="outline"
                size="icon"
                onClick={() =>
                  setCurrentView(
                    currentView === "skillsDiscovery" ? "skills" : "providers",
                  )
                }
                className="mr-2 rounded-lg"
              >
                <ArrowLeft className="w-4 h-4" />
              </Button>
              <h1 className="text-lg font-semibold">
                {currentView === "settings" && t("settings.title")}
                {currentView === "prompts" &&
                  t("prompts.title", {
                    appName: t(`apps.${sharedFeatureApp}`),
                  })}
                {currentView === "skills" && t("skills.title")}
                {currentView === "skillsDiscovery" && t("skills.title")}
                {currentView === "mcp" && t("mcp.unifiedPanel.title")}
                {currentView === "universal" && t("universalProvider.title")}
                {currentView === "sessions" && t("sessionManager.title")}
                {currentView === "workspace" && t("workspace.title")}
                {currentView === "openclawEnv" && t("openclaw.env.title")}
                {currentView === "openclawTools" && t("openclaw.tools.title")}
                {currentView === "openclawAgents" && t("openclaw.agents.title")}
                {currentView === "hermesMemory" && t("hermes.memory.title")}
              </h1>
            </div>
          ) : (
            <div className="flex items-center gap-2">
              <div className="relative inline-flex items-center">
                <a
                  href="https://ccswitch.io"
                  target="_blank"
                  rel="noreferrer"
                  className={cn(
                    "text-xl font-semibold transition-colors",
                    isProxyRunning && isCurrentAppTakeoverActive
                      ? "text-emerald-500 hover:text-emerald-600 dark:text-emerald-400 dark:hover:text-emerald-300"
                      : "text-blue-500 hover:text-blue-600 dark:text-blue-400 dark:hover:text-blue-300",
                  )}
                >
                  CC Switch
                </a>
              </div>
              <Button
                variant="ghost"
                size="icon"
                onClick={() => {
                  setSettingsDefaultTab("general");
                  setCurrentView("settings");
                }}
                title={t("common.settings")}
                className="hover:bg-black/5 dark:hover:bg-white/5"
              >
                <Settings className="w-4 h-4" />
              </Button>
              {onOpenPalette && (
                <Button
                  variant="ghost"
                  size="icon"
                  onClick={onOpenPalette}
                  title={`${t("palette.title")} (${formatShortcut(getShortcut("palette.open").keys[0])})`}
                  aria-label={t("palette.title")}
                  className="hover:bg-black/5 dark:hover:bg-white/5"
                >
                  <CommandIcon className="w-4 h-4" />
                </Button>
              )}
              <UpdateBadge
                onClick={() => {
                  setSettingsDefaultTab("about");
                  setCurrentView("settings");
                }}
              />
              {isCurrentAppTakeoverActive && (
                <Button
                  variant="ghost"
                  size="icon"
                  onClick={() => {
                    setSettingsDefaultTab("usage");
                    setCurrentView("settings");
                  }}
                  title={t("usage.title")}
                  className="hover:bg-black/5 dark:hover:bg-white/5"
                >
                  <BarChart2 className="w-4 h-4" />
                </Button>
              )}
            </div>
          )}
        </div>

        <div className="flex flex-1 min-w-0 items-center justify-end gap-1.5">
          {currentView === "providers" &&
            activeApp !== "opencode" &&
            activeApp !== "openclaw" &&
            activeApp !== "hermes" && (
              <div
                className="flex shrink-0 items-center gap-1.5"
                style={{ WebkitAppRegion: "no-drag" } as CSSProperties}
              >
                {activeApp === "claude-desktop" ? (
                  <ClaudeDesktopRouteToggle />
                ) : (
                  settingsData?.enableLocalProxy && (
                    <ProxyToggle activeApp={activeApp} />
                  )
                )}
                {activeApp !== "claude-desktop" &&
                  settingsData?.enableFailoverToggle && (
                    <FailoverToggle activeApp={activeApp} />
                  )}
              </div>
            )}
          {currentView === "providers" &&
            (settingsData?.showProfileSwitcher ?? true) && (
              <div
                className="flex shrink-0 items-center"
                style={{ WebkitAppRegion: "no-drag" } as CSSProperties}
              >
                <ProfileSwitcher activeApp={activeApp} />
              </div>
            )}
          <div
            ref={toolbarRef}
            className="flex flex-1 min-w-0 overflow-x-auto [scrollbar-width:none] [&::-webkit-scrollbar]:hidden items-center py-4 pr-2"
          >
            <div
              className="flex shrink-0 items-center gap-1.5 ml-auto"
              style={{ WebkitAppRegion: "no-drag" } as CSSProperties}
            >
              {currentView === "prompts" && (
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() => promptPanelRef.current?.openAdd()}
                  className="hover:bg-black/5 dark:hover:bg-white/5"
                >
                  <Plus className="w-4 h-4 mr-2" />
                  {t("prompts.add")}
                </Button>
              )}
              {currentView === "mcp" && (
                <>
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={() => mcpPanelRef.current?.openImport()}
                    className="hover:bg-black/5 dark:hover:bg-white/5"
                  >
                    <Download className="w-4 h-4 mr-2" />
                    {t("mcp.importExisting")}
                  </Button>
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={() => mcpPanelRef.current?.openAdd()}
                    className="hover:bg-black/5 dark:hover:bg-white/5"
                  >
                    <Plus className="w-4 h-4 mr-2" />
                    {t("mcp.addMcp")}
                  </Button>
                </>
              )}
              {currentView === "skills" && (
                <>
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={() =>
                      unifiedSkillsPanelRef.current?.openRestoreFromBackup()
                    }
                    className="hover:bg-black/5 dark:hover:bg-white/5"
                  >
                    <History className="w-4 h-4 mr-2" />
                    {t("skills.restoreFromBackup.button")}
                  </Button>
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={() =>
                      unifiedSkillsPanelRef.current?.openInstallFromZip()
                    }
                    className="hover:bg-black/5 dark:hover:bg-white/5"
                  >
                    <FolderArchive className="w-4 h-4 mr-2" />
                    {t("skills.installFromZip.button")}
                  </Button>
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={() => unifiedSkillsPanelRef.current?.openImport()}
                    className="relative hover:bg-black/5 dark:hover:bg-white/5"
                    title={
                      hasUnmanagedSkills
                        ? t("skills.unmanagedAvailable")
                        : undefined
                    }
                  >
                    <Download className="w-4 h-4 mr-2" />
                    {t("skills.import")}
                    {hasUnmanagedSkills && (
                      <span
                        className="absolute top-1 right-1 h-2 w-2 rounded-full bg-green-500"
                        aria-hidden="true"
                      />
                    )}
                  </Button>
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={handleOpenSkillsDiscovery}
                    className="hover:bg-black/5 dark:hover:bg-white/5"
                  >
                    <Search className="w-4 h-4 mr-2" />
                    {t("skills.discover")}
                  </Button>
                </>
              )}
              {currentView === "skillsDiscovery" && (
                <>
                  {getSkillsPageHeaderActions(skillsDiscoverySource).map(
                    ({ key, labelKey, Icon, execute }) => (
                      <Button
                        key={key}
                        variant="ghost"
                        size="sm"
                        onClick={() => execute(skillsPageRef.current)}
                        className="hover:bg-black/5 dark:hover:bg-white/5"
                      >
                        <Icon className="w-4 h-4 mr-2" />
                        {t(labelKey)}
                      </Button>
                    ),
                  )}
                </>
              )}
              {currentView === "providers" && (
                <>
                  <AppSwitcher
                    activeApp={activeApp}
                    onSwitch={setActiveApp}
                    visibleApps={visibleApps}
                    compact={isToolbarCompact}
                  />

                  <div className="flex items-center gap-1 p-1 bg-muted rounded-xl">
                    <AnimatePresence mode="wait">
                      <motion.div
                        key={
                          activeApp === "openclaw"
                            ? "openclaw"
                            : activeApp === "hermes"
                              ? "hermes"
                              : activeApp === "grokbuild"
                                ? "grokbuild"
                                : "default"
                        }
                        className="flex items-center gap-1"
                        initial={{ opacity: 0 }}
                        animate={{ opacity: 1 }}
                        exit={{ opacity: 0 }}
                        transition={{ duration: 0.15 }}
                      >
                        {activeApp === "hermes" ? (
                          <>
                            <Button
                              variant="ghost"
                              size="sm"
                              onClick={() => setCurrentView("skills")}
                              className="text-muted-foreground hover:text-foreground hover:bg-black/5 dark:hover:bg-white/5 w-8 px-2"
                              title={t("skills.manage")}
                            >
                              <Wrench className="w-4 h-4" />
                            </Button>
                            <Button
                              variant="ghost"
                              size="sm"
                              onClick={() => setCurrentView("hermesMemory")}
                              className="text-muted-foreground hover:text-foreground hover:bg-black/5 dark:hover:bg-white/5 w-8 px-2"
                              title={t("hermes.memory.title")}
                            >
                              <Brain className="w-4 h-4" />
                            </Button>
                            <Button
                              variant="ghost"
                              size="sm"
                              onClick={() => void openHermesWebUI()}
                              className="text-muted-foreground hover:text-foreground hover:bg-black/5 dark:hover:bg-white/5 w-8 px-2"
                              title={t("hermes.webui.open")}
                            >
                              <LayoutDashboard className="w-4 h-4" />
                            </Button>
                            <Button
                              variant="ghost"
                              size="sm"
                              onClick={() => setCurrentView("mcp")}
                              className="text-muted-foreground hover:text-foreground hover:bg-black/5 dark:hover:bg-white/5 w-8 px-2"
                              title={t("mcp.title")}
                            >
                              <McpIcon size={16} />
                            </Button>
                          </>
                        ) : activeApp === "openclaw" ? (
                          <>
                            <Button
                              variant="ghost"
                              size="sm"
                              onClick={() => setCurrentView("workspace")}
                              className="text-muted-foreground hover:text-foreground hover:bg-black/5 dark:hover:bg-white/5 w-8 px-2"
                              title={t("workspace.manage")}
                            >
                              <FolderOpen className="w-4 h-4" />
                            </Button>
                            <Button
                              variant="ghost"
                              size="sm"
                              onClick={() => setCurrentView("openclawEnv")}
                              className="text-muted-foreground hover:text-foreground hover:bg-black/5 dark:hover:bg-white/5 w-8 px-2"
                              title={t("openclaw.env.title")}
                            >
                              <KeyRound className="w-4 h-4" />
                            </Button>
                            <Button
                              variant="ghost"
                              size="sm"
                              onClick={() => setCurrentView("openclawTools")}
                              className="text-muted-foreground hover:text-foreground hover:bg-black/5 dark:hover:bg-white/5 w-8 px-2"
                              title={t("openclaw.tools.title")}
                            >
                              <Shield className="w-4 h-4" />
                            </Button>
                            <Button
                              variant="ghost"
                              size="sm"
                              onClick={() => setCurrentView("openclawAgents")}
                              className="text-muted-foreground hover:text-foreground hover:bg-black/5 dark:hover:bg-white/5 w-8 px-2"
                              title={t("openclaw.agents.title")}
                            >
                              <Cpu className="w-4 h-4" />
                            </Button>
                            <Button
                              variant="ghost"
                              size="sm"
                              onClick={() => setCurrentView("sessions")}
                              className="text-muted-foreground hover:text-foreground hover:bg-black/5 dark:hover:bg-white/5 w-8 px-2"
                              title={t("sessionManager.title")}
                            >
                              <History className="w-4 h-4" />
                            </Button>
                          </>
                        ) : (
                          <>
                            <Button
                              variant="ghost"
                              size="sm"
                              onClick={() => setCurrentView("skills")}
                              className={cn(
                                "text-muted-foreground hover:text-foreground hover:bg-black/5 dark:hover:bg-white/5",
                                "transition-all duration-200 ease-in-out overflow-hidden",
                                hasSkillsSupport
                                  ? "opacity-100 w-8 scale-100 px-2"
                                  : "opacity-0 w-0 scale-75 pointer-events-none px-0 -ml-1",
                              )}
                              title={t("skills.manage")}
                            >
                              <Wrench className="flex-shrink-0 w-4 h-4" />
                            </Button>
                            <Button
                              variant="ghost"
                              size="sm"
                              onClick={() => setCurrentView("prompts")}
                              className="text-muted-foreground hover:text-foreground hover:bg-black/5 dark:hover:bg-white/5 w-8 px-2"
                              title={t("prompts.manage")}
                            >
                              <Book className="w-4 h-4" />
                            </Button>
                            <Button
                              variant="ghost"
                              size="sm"
                              onClick={() => setCurrentView("sessions")}
                              className={cn(
                                "text-muted-foreground hover:text-foreground hover:bg-black/5 dark:hover:bg-white/5",
                                "transition-all duration-200 ease-in-out overflow-hidden",
                                hasSessionSupport
                                  ? "opacity-100 w-8 scale-100 px-2"
                                  : "opacity-0 w-0 scale-75 pointer-events-none px-0 -ml-1",
                              )}
                              title={t("sessionManager.title")}
                            >
                              <History className="flex-shrink-0 w-4 h-4" />
                            </Button>
                            <Button
                              variant="ghost"
                              size="sm"
                              onClick={() => setCurrentView("mcp")}
                              className="text-muted-foreground hover:text-foreground hover:bg-black/5 dark:hover:bg-white/5 w-8 px-2"
                              title={t("mcp.title")}
                            >
                              <McpIcon size={16} />
                            </Button>
                          </>
                        )}
                      </motion.div>
                    </AnimatePresence>
                  </div>
                </>
              )}
            </div>
          </div>
          {currentView === "providers" && (
            // Outside the scrollable toolbar so it stays reachable at the
            // minimum window width, however many apps are visible.
            <div
              className="flex shrink-0 items-center py-4 pr-2"
              style={{ WebkitAppRegion: "no-drag" } as CSSProperties}
            >
              <Button
                aria-label={t("common.add")}
                onClick={() => setIsAddOpen(true)}
                size="icon"
                className={`ml-2 ${addActionButtonClass}`}
              >
                <Plus className="w-5 h-5" />
              </Button>
            </div>
          )}
        </div>
      </div>
    </header>
  );
}
