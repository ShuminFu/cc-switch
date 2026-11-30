import { BrowserLink } from "@/components/ui/browser-link";
import { useRef } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { ArrowLeft, BarChart2, Settings } from "lucide-react";
import type { AppId } from "@/lib/api";
import type { Settings as AppSettings, VisibleApps } from "@/types";
import { cn } from "@/lib/utils";
import { DRAG_REGION_ATTR, DRAG_REGION_STYLE } from "@/lib/platform";
import { Button } from "@/components/ui/button";
import { UpdateBadge } from "@/components/UpdateBadge";
import { ProfileSwitcher } from "@/components/profiles/ProfileSwitcher";
import { ProxyToggle } from "@/components/proxy/ProxyToggle";
import { ClaudeDesktopRouteToggle } from "@/components/proxy/ClaudeDesktopRouteToggle";
import { FailoverToggle } from "@/components/proxy/FailoverToggle";
import type { SkillsPageSource } from "@/components/skills/SkillsPage";
import { useAutoCompact } from "@/hooks/useAutoCompact";
import { parentView, type View } from "@/hooks/useAppNavigation";
import { isAdditiveApp } from "@/hooks/useProviderPageActions";
import {
  HeaderViewActions,
  type HeaderViewActionRefs,
} from "./HeaderViewActions";
import { ProviderToolbar } from "./ProviderToolbar";

export const HEADER_HEIGHT = 64; // px

function viewTitle(view: View, t: TFunction, sharedFeatureApp: AppId) {
  switch (view) {
    case "settings":
      return t("settings.title");
    case "prompts":
      return t("prompts.title", { appName: t(`apps.${sharedFeatureApp}`) });
    case "skills":
    case "skillsDiscovery":
      return t("skills.title");
    case "mcp":
      return t("mcp.unifiedPanel.title");
    case "universal":
      return t("universalProvider.title");
    case "sessions":
      return t("sessionManager.title");
    case "workspace":
      return t("workspace.title");
    case "openclawEnv":
      return t("openclaw.env.title");
    case "openclawTools":
      return t("openclaw.tools.title");
    case "openclawAgents":
      return t("openclaw.agents.title");
    case "hermesMemory":
      return t("hermes.memory.title");
    default:
      return null;
  }
}

interface AppHeaderProps extends HeaderViewActionRefs {
  top: number;
  activeApp: AppId;
  sharedFeatureApp: AppId;
  onSwitchApp: (app: AppId) => void;
  visibleApps: VisibleApps;
  currentView: View;
  onNavigate: (view: View) => void;
  settings: AppSettings | undefined;
  isProxyRunning: boolean;
  isCurrentAppTakeoverActive: boolean;
  onOpenSettings: (tab: string) => void;
  onAddProvider: () => void;
  onOpenHermesWebUI: () => void;
  skillsDiscoverySource: SkillsPageSource;
  onOpenSkillsDiscovery: () => void;
}

/** REF-14: the fixed app header (brand / back + title, toggles, toolbar). */
export function AppHeader({
  top,
  activeApp,
  sharedFeatureApp,
  onSwitchApp,
  visibleApps,
  currentView,
  onNavigate,
  settings,
  isProxyRunning,
  isCurrentAppTakeoverActive,
  onOpenSettings,
  onAddProvider,
  onOpenHermesWebUI,
  skillsDiscoverySource,
  onOpenSkillsDiscovery,
  ...actionRefs
}: AppHeaderProps) {
  const { t } = useTranslation();
  const toolbarRef = useRef<HTMLDivElement>(null);
  const isToolbarCompact = useAutoCompact(toolbarRef);
  const isProvidersView = currentView === "providers";

  return (
    <header
      className="fixed z-50 w-full transition-all duration-300 bg-background/80 backdrop-blur-md"
      {...DRAG_REGION_ATTR}
      style={{ ...DRAG_REGION_STYLE, top, height: HEADER_HEIGHT }}
    >
      <div
        className="flex h-full items-center justify-between gap-2 px-6"
        {...DRAG_REGION_ATTR}
        style={DRAG_REGION_STYLE}
      >
        <div
          className="flex items-center gap-1"
          style={{ WebkitAppRegion: "no-drag" }}
        >
          {!isProvidersView ? (
            <div className="flex items-center gap-2">
              <Button
                aria-label={t("a11y.back")}
                variant="outline"
                size="icon"
                onClick={() => onNavigate(parentView(currentView))}
                className="mr-2 rounded-lg"
              >
                <ArrowLeft className="w-4 h-4" />
              </Button>
              <h1 className="text-lg font-semibold">
                {viewTitle(currentView, t, sharedFeatureApp)}
              </h1>
            </div>
          ) : (
            <div className="flex items-center gap-2">
              <div className="relative inline-flex items-center">
                <BrowserLink
                  href="https://ccswitch.io"
                  className={cn(
                    "text-xl font-semibold transition-colors",
                    isProxyRunning && isCurrentAppTakeoverActive
                      ? "text-emerald-500 hover:text-emerald-600 dark:text-emerald-400 dark:hover:text-emerald-300"
                      : "text-blue-500 hover:text-blue-600 dark:text-blue-400 dark:hover:text-blue-300",
                  )}
                >
                  CC Switch
                </BrowserLink>
              </div>
              <Button
                variant="ghost"
                size="icon"
                onClick={() => onOpenSettings("general")}
                title={t("common.settings")}
                className="hover:bg-black/5 dark:hover:bg-white/5"
              >
                <Settings className="w-4 h-4" />
              </Button>
              <UpdateBadge onClick={() => onOpenSettings("about")} />
              {isCurrentAppTakeoverActive && (
                <Button
                  variant="ghost"
                  size="icon"
                  onClick={() => onOpenSettings("usage")}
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
          {isProvidersView && !isAdditiveApp(activeApp) && (
            <div
              className="flex shrink-0 items-center gap-1.5"
              style={{ WebkitAppRegion: "no-drag" }}
            >
              {activeApp === "claude-desktop" ? (
                <ClaudeDesktopRouteToggle />
              ) : (
                settings?.enableLocalProxy && (
                  <ProxyToggle activeApp={activeApp} />
                )
              )}
              {activeApp !== "claude-desktop" &&
                settings?.enableFailoverToggle && (
                  <FailoverToggle activeApp={activeApp} />
                )}
            </div>
          )}
          {isProvidersView && (settings?.showProfileSwitcher ?? true) && (
            <div
              className="flex shrink-0 items-center"
              style={{ WebkitAppRegion: "no-drag" }}
            >
              <ProfileSwitcher activeApp={activeApp} />
            </div>
          )}
          <div
            ref={toolbarRef}
            className="flex flex-1 min-w-0 overflow-x-hidden items-center py-4 pr-2"
          >
            <div
              className="flex shrink-0 items-center gap-1.5 ml-auto"
              style={{ WebkitAppRegion: "no-drag" }}
            >
              <HeaderViewActions
                currentView={currentView}
                skillsDiscoverySource={skillsDiscoverySource}
                onOpenSkillsDiscovery={onOpenSkillsDiscovery}
                {...actionRefs}
              />
              {isProvidersView && (
                <ProviderToolbar
                  activeApp={activeApp}
                  sharedFeatureApp={sharedFeatureApp}
                  onSwitchApp={onSwitchApp}
                  visibleApps={visibleApps}
                  compact={isToolbarCompact}
                  onNavigate={onNavigate}
                  onOpenHermesWebUI={onOpenHermesWebUI}
                  onAddProvider={onAddProvider}
                />
              )}
            </div>
          </div>
        </div>
      </div>
    </header>
  );
}
