import type { ReactNode, RefObject } from "react";
import { useTranslation } from "react-i18next";
import { ArrowLeft, BarChart2, Settings } from "lucide-react";
import type { AppId } from "@/lib/api";
import { APP_CAPABILITIES } from "@/config/appConfig";
import type { View } from "@/hooks/useAppNavigation";
import { cn } from "@/lib/utils";
import { DRAG_REGION_ATTR, DRAG_REGION_STYLE } from "@/lib/platform";
import { Button } from "@/components/ui/button";
import { UpdateBadge } from "@/components/UpdateBadge";
import { ProfileSwitcher } from "@/components/profiles/ProfileSwitcher";
import { ProxyToggle } from "@/components/proxy/ProxyToggle";
import { ClaudeDesktopRouteToggle } from "@/components/proxy/ClaudeDesktopRouteToggle";
import { FailoverToggle } from "@/components/proxy/FailoverToggle";

export const HEADER_HEIGHT = 64; // px

/** i18n key of each non-provider view's header title. */
const VIEW_TITLE_KEYS: Record<Exclude<View, "providers">, string> = {
  settings: "settings.title",
  prompts: "prompts.title",
  skills: "skills.title",
  skillsDiscovery: "skills.title",
  mcp: "mcp.unifiedPanel.title",
  agents: "agents.title",
  universal: "universalProvider.title",
  sessions: "sessionManager.title",
  workspace: "workspace.title",
  openclawEnv: "openclaw.env.title",
  openclawTools: "openclaw.tools.title",
  openclawAgents: "openclaw.agents.title",
  hermesMemory: "hermes.memory.title",
};

interface AppHeaderProps {
  top: number;
  currentView: View;
  activeApp: AppId;
  isProxyRunning: boolean;
  isCurrentAppTakeoverActive: boolean;
  enableLocalProxy: boolean;
  enableFailoverToggle: boolean;
  showProfileSwitcher: boolean;
  toolbarRef: RefObject<HTMLDivElement>;
  onBack: () => void;
  onOpenSettings: (tab?: string) => void;
  /** Right-hand toolbar (view actions). */
  toolbar: ReactNode;
}

export function AppHeader({
  top,
  currentView,
  activeApp,
  isProxyRunning,
  isCurrentAppTakeoverActive,
  enableLocalProxy,
  enableFailoverToggle,
  showProfileSwitcher,
  toolbarRef,
  onBack,
  onOpenSettings,
  toolbar,
}: AppHeaderProps) {
  const { t } = useTranslation();
  const capabilities = APP_CAPABILITIES[activeApp];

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
          {currentView !== "providers" ? (
            <div className="flex items-center gap-2">
              <Button
                variant="outline"
                size="icon"
                onClick={onBack}
                className="mr-2 rounded-lg"
              >
                <ArrowLeft className="w-4 h-4" />
              </Button>
              <h1 className="text-lg font-semibold">
                {t(VIEW_TITLE_KEYS[currentView], {
                  appName: t(`apps.${capabilities.sharedFeatureApp}`),
                  defaultValue:
                    currentView === "universal" ? "统一供应商" : undefined,
                })}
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
                  title={t("usage.title", {
                    defaultValue: "使用统计",
                  })}
                  className="hover:bg-black/5 dark:hover:bg-white/5"
                >
                  <BarChart2 className="w-4 h-4" />
                </Button>
              )}
            </div>
          )}
        </div>

        <div className="flex flex-1 min-w-0 items-center justify-end gap-1.5">
          {currentView === "providers" && !capabilities.additive && (
            <div
              className="flex shrink-0 items-center gap-1.5"
              style={{ WebkitAppRegion: "no-drag" }}
            >
              {capabilities.claudeDesktopRoute ? (
                <ClaudeDesktopRouteToggle />
              ) : (
                capabilities.proxyTakeover &&
                enableLocalProxy && <ProxyToggle activeApp={activeApp} />
              )}
              {capabilities.failover && enableFailoverToggle && (
                <FailoverToggle activeApp={activeApp} />
              )}
            </div>
          )}
          {currentView === "providers" && showProfileSwitcher && (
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
            {toolbar}
          </div>
        </div>
      </div>
    </header>
  );
}
