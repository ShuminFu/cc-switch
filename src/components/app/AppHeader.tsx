import { useRef, type CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import { ArrowLeft, BarChart2, LayoutDashboard, Settings } from "lucide-react";
import type { AppId } from "@/lib/api";
import type { Settings as AppSettings } from "@/types";
import { cn } from "@/lib/utils";
import { NO_DRAG_STYLE } from "@/lib/dragRegion";
import { DRAG_REGION_ATTR, DRAG_REGION_STYLE } from "@/lib/platform";
import { useAutoCompact } from "@/hooks/useAutoCompact";
import { useScanUnmanagedSkills } from "@/hooks/useSkills";
import { Button } from "@/components/ui/button";
import { UpdateBadge } from "@/components/UpdateBadge";
import { ActivityCenter } from "@/components/activity/ActivityCenter";
import { ProfileSwitcher } from "@/components/profiles/ProfileSwitcher";
import { ProxyToggle } from "@/components/proxy/ProxyToggle";
import { ClaudeDesktopRouteToggle } from "@/components/proxy/ClaudeDesktopRouteToggle";
import { FailoverToggle } from "@/components/proxy/FailoverToggle";
import {
  AppHeaderActions,
  type AppHeaderActionsProps,
} from "./AppHeaderActions";
import { VIEW_META } from "./views";

export const HEADER_HEIGHT = 64; // px

const dragRegionStyle = DRAG_REGION_STYLE as CSSProperties;

export interface AppHeaderProps
  extends Omit<AppHeaderActionsProps, "compact" | "hasUnmanagedSkills"> {
  top: number;
  sharedFeatureApp: AppId;
  settings: AppSettings | undefined;
  isTakeoverActive: boolean;
  isProxyRunning: boolean;
  goBack: () => void;
  openSettings: (tab: string) => void;
}

/** Live-config apps manage providers additively and have no proxy controls. */
const hasProxyControls = (app: AppId) =>
  app !== "opencode" && app !== "openclaw" && app !== "hermes";

export function AppHeader(props: AppHeaderProps) {
  const { t } = useTranslation();
  const {
    top,
    currentView,
    activeApp,
    sharedFeatureApp,
    settings,
    isTakeoverActive,
    isProxyRunning,
    goBack,
    openSettings,
    navigate,
  } = props;
  const isProviders = currentView === "providers";
  const titleKey = VIEW_META[currentView].titleKey;

  const toolbarRef = useRef<HTMLDivElement>(null);
  const isToolbarCompact = useAutoCompact(toolbarRef);
  // Subscribe to the shared "unmanaged skills" cache (the scan itself runs
  // when the skills panel opens); only used for the import button's dot.
  const { data: unmanagedSkills } = useScanUnmanagedSkills();
  const hasUnmanagedSkills = (unmanagedSkills?.length ?? 0) > 0;

  return (
    <header
      className="fixed z-50 w-full transition-all duration-300 bg-background/80 backdrop-blur-md"
      {...DRAG_REGION_ATTR}
      style={{ ...dragRegionStyle, top, height: HEADER_HEIGHT }}
    >
      <div
        className="flex h-full items-center justify-between gap-2 px-6"
        {...DRAG_REGION_ATTR}
        style={dragRegionStyle}
      >
        <div className="flex items-center gap-1" style={NO_DRAG_STYLE}>
          {!isProviders ? (
            <div className="flex items-center gap-2">
              <Button
                aria-label={t("common.back")}
                variant="outline"
                size="icon"
                onClick={goBack}
                className="mr-2 rounded-lg"
              >
                <ArrowLeft className="w-4 h-4" />
              </Button>
              <h1 className="text-lg font-semibold">
                {titleKey &&
                  t(titleKey, { appName: t(`apps.${sharedFeatureApp}`) })}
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
                    isProxyRunning && isTakeoverActive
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
                onClick={() => openSettings("general")}
                aria-label={t("common.settings")}
                title={t("common.settings")}
                className="hover:bg-black/5 dark:hover:bg-white/5"
              >
                <Settings className="w-4 h-4" />
              </Button>
              <Button
                variant="ghost"
                size="icon"
                onClick={() => navigate("home")}
                aria-label={t("home.title")}
                title={t("home.title")}
                className="hover:bg-black/5 dark:hover:bg-white/5"
              >
                <LayoutDashboard className="w-4 h-4" />
              </Button>
              <ActivityCenter />
              <UpdateBadge onClick={() => openSettings("about")} />
              {isTakeoverActive && (
                <Button
                  variant="ghost"
                  size="icon"
                  onClick={() => openSettings("usage")}
                  aria-label={t("usage.title")}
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
          {isProviders && hasProxyControls(activeApp) && (
            <div
              className="flex shrink-0 items-center gap-1.5"
              style={NO_DRAG_STYLE}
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
          {isProviders && (settings?.showProfileSwitcher ?? true) && (
            <div className="flex shrink-0 items-center" style={NO_DRAG_STYLE}>
              <ProfileSwitcher activeApp={activeApp} />
            </div>
          )}
          <div
            ref={toolbarRef}
            className="flex flex-1 min-w-0 overflow-x-hidden items-center py-4 pr-2"
          >
            <div
              className="flex shrink-0 items-center gap-1.5 ml-auto"
              style={NO_DRAG_STYLE}
            >
              <AppHeaderActions
                {...props}
                compact={isToolbarCompact}
                hasUnmanagedSkills={hasUnmanagedSkills}
              />
            </div>
          </div>
        </div>
      </div>
    </header>
  );
}
