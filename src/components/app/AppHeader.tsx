import type { CSSProperties, ReactNode } from "react";
import { useTranslation } from "react-i18next";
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
  Activity,
} from "lucide-react";
import type { Settings as AppSettings, VisibleApps } from "@/types";
import type { AppId } from "@/lib/api";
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
import { getHeaderHeight, type AppPanelRefs, type View } from "./types";
import { PriorityToolbar, type ToolbarAction } from "./PriorityToolbar";
import { useAppearance } from "@/components/theme-provider";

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
  const { density } = useAppearance();
  const headerHeight = getHeaderHeight(density);

  // 订阅未管理 Skill 的共享缓存（实际扫描由 UnifiedSkillsPanel 进入页面时触发）。
  // 这里 enabled 默认 false，仅用于「导入」按钮的绿点提示，不主动发起扫描。
  const { data: unmanagedSkills } = useScanUnmanagedSkills();
  const hasUnmanagedSkills = (unmanagedSkills?.length ?? 0) > 0;

  const featureGroup =
    activeApp === "openclaw" || activeApp === "hermes" ? activeApp : "default";

  // Icon-only buttons of the provider view (inside the muted pill).
  const featureAction = (
    id: string,
    priority: number,
    label: string,
    icon: ReactNode,
    onSelect: () => void,
  ): ToolbarAction => ({
    id,
    priority,
    label,
    icon,
    onSelect,
    render: () => (
      <Button
        variant="ghost"
        size="sm"
        onClick={onSelect}
        className="text-muted-foreground hover:text-foreground hover:bg-black/5 dark:hover:bg-white/5 w-8 px-2"
        title={label}
        aria-label={label}
      >
        {icon}
      </Button>
    ),
  });
  const iconClass = "w-4 h-4";
  const labelIcon = (Icon: typeof Plus) => <Icon className="w-4 h-4 mr-2" />;

  // Lower priority numbers stay visible longer (CCS-731).
  const toolbarActions: ToolbarAction[] = (() => {
    switch (currentView) {
      case "prompts":
        return [
          {
            id: "prompts.add",
            priority: 1,
            label: t("prompts.add"),
            icon: labelIcon(Plus),
            onSelect: () => promptPanelRef.current?.openAdd(),
          },
        ];
      case "mcp":
        return [
          {
            id: "mcp.import",
            priority: 2,
            label: t("mcp.importExisting"),
            icon: labelIcon(Download),
            onSelect: () => mcpPanelRef.current?.openImport(),
          },
          {
            id: "mcp.add",
            priority: 1,
            label: t("mcp.addMcp"),
            icon: labelIcon(Plus),
            onSelect: () => mcpPanelRef.current?.openAdd(),
          },
        ];
      case "skills":
        return [
          {
            id: "skills.restore",
            priority: 4,
            label: t("skills.restoreFromBackup.button"),
            icon: labelIcon(History),
            onSelect: () =>
              unifiedSkillsPanelRef.current?.openRestoreFromBackup(),
          },
          {
            id: "skills.zip",
            priority: 3,
            label: t("skills.installFromZip.button"),
            icon: labelIcon(FolderArchive),
            onSelect: () => unifiedSkillsPanelRef.current?.openInstallFromZip(),
          },
          {
            id: "skills.import",
            priority: 2,
            label: t("skills.import"),
            icon: labelIcon(Download),
            badge: hasUnmanagedSkills,
            title: hasUnmanagedSkills
              ? t("skills.unmanagedAvailable")
              : undefined,
            onSelect: () => unifiedSkillsPanelRef.current?.openImport(),
          },
          {
            id: "skills.discover",
            priority: 1,
            label: t("skills.discover"),
            icon: labelIcon(Search),
            onSelect: handleOpenSkillsDiscovery,
          },
        ];
      case "skillsDiscovery":
        return getSkillsPageHeaderActions(skillsDiscoverySource).map(
          ({ key, labelKey, Icon, execute }, index) => ({
            id: `discovery.${key}`,
            priority: index + 1,
            label: t(labelKey),
            icon: labelIcon(Icon),
            onSelect: () => execute(skillsPageRef.current),
          }),
        );
      case "providers":
        if (activeApp === "hermes") {
          return [
            featureAction(
              "hermes.skills",
              1,
              t("skills.manage"),
              <Wrench className={iconClass} />,
              () => setCurrentView("skills"),
            ),
            featureAction(
              "hermes.memory",
              2,
              t("hermes.memory.title"),
              <Brain className={iconClass} />,
              () => setCurrentView("hermesMemory"),
            ),
            featureAction(
              "hermes.webui",
              4,
              t("hermes.webui.open"),
              <LayoutDashboard className={iconClass} />,
              () => void openHermesWebUI(),
            ),
            featureAction(
              "hermes.mcp",
              3,
              t("mcp.title"),
              <McpIcon size={16} />,
              () => setCurrentView("mcp"),
            ),
          ];
        }
        if (activeApp === "openclaw") {
          return [
            featureAction(
              "openclaw.workspace",
              1,
              t("workspace.manage"),
              <FolderOpen className={iconClass} />,
              () => setCurrentView("workspace"),
            ),
            featureAction(
              "openclaw.env",
              2,
              t("openclaw.env.title"),
              <KeyRound className={iconClass} />,
              () => setCurrentView("openclawEnv"),
            ),
            featureAction(
              "openclaw.tools",
              3,
              t("openclaw.tools.title"),
              <Shield className={iconClass} />,
              () => setCurrentView("openclawTools"),
            ),
            featureAction(
              "openclaw.agents",
              4,
              t("openclaw.agents.title"),
              <Cpu className={iconClass} />,
              () => setCurrentView("openclawAgents"),
            ),
            featureAction(
              "openclaw.sessions",
              5,
              t("sessionManager.title"),
              <History className={iconClass} />,
              () => setCurrentView("sessions"),
            ),
          ];
        }
        return [
          ...(hasSkillsSupport
            ? [
                featureAction(
                  "skills",
                  3,
                  t("skills.manage"),
                  <Wrench className={iconClass} />,
                  () => setCurrentView("skills"),
                ),
              ]
            : []),
          featureAction(
            "prompts",
            1,
            t("prompts.manage"),
            <Book className={iconClass} />,
            () => setCurrentView("prompts"),
          ),
          ...(hasSessionSupport
            ? [
                featureAction(
                  "sessions",
                  4,
                  t("sessionManager.title"),
                  <History className={iconClass} />,
                  () => setCurrentView("sessions"),
                ),
              ]
            : []),
          featureAction("mcp", 2, t("mcp.title"), <McpIcon size={16} />, () =>
            setCurrentView("mcp"),
          ),
        ];
      default:
        return [];
    }
  })();

  return (
    <header
      className="fixed z-50 w-full transition-all duration-300 bg-background/80 backdrop-blur-md"
      {...DRAG_REGION_ATTR}
      style={
        {
          ...DRAG_REGION_STYLE,
          top: dragBarHeight,
          height: headerHeight,
        } as CSSProperties
      }
    >
      <div
        className="flex h-full items-center justify-between gap-2 px-6 compact:px-4"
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
                {currentView === "health" && t("healthDashboard.title")}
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
                aria-label={t("common.settings")}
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
              {settingsData?.enableLocalProxy && (
                <Button
                  variant="ghost"
                  size="icon"
                  onClick={() => setCurrentView("health")}
                  title={t("healthDashboard.title")}
                  aria-label={t("healthDashboard.title")}
                  className="hover:bg-black/5 dark:hover:bg-white/5"
                >
                  <Activity className="w-4 h-4" />
                </Button>
              )}
              {isCurrentAppTakeoverActive && (
                <Button
                  variant="ghost"
                  size="icon"
                  onClick={() => {
                    setSettingsDefaultTab("usage");
                    setCurrentView("settings");
                  }}
                  title={t("usage.title")}
                  aria-label={t("usage.title")}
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
            className="flex flex-1 min-w-0 items-center py-2 pr-2 compact:py-1"
            style={{ WebkitAppRegion: "no-drag" } as CSSProperties}
          >
            {currentView === "providers" ? (
              <PriorityToolbar
                key={`providers:${featureGroup}`}
                actions={toolbarActions}
                actionsClassName="gap-1 p-1 bg-muted rounded-xl"
                lead={(compact) => (
                  <AppSwitcher
                    activeApp={activeApp}
                    onSwitch={setActiveApp}
                    visibleApps={visibleApps}
                    compact={compact}
                  />
                )}
              />
            ) : (
              <PriorityToolbar key={currentView} actions={toolbarActions} />
            )}
          </div>
          {currentView === "providers" && (
            // Outside the toolbar so it never overflows, however many apps
            // are visible.
            <div
              className="flex shrink-0 items-center py-2 pr-2"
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
