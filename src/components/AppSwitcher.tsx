import { useRef, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";
import type { AppId } from "@/lib/api";
import type { VisibleApps } from "@/types";
import { ProviderIcon } from "@/components/ProviderIcon";
import { cn } from "@/lib/utils";
import { Monitor, Terminal } from "lucide-react";
import { APP_ORDER, APP_PRODUCT_NAMES } from "@/config/appLabels";

const APP_BADGE_ICON: Partial<
  Record<AppId, { icon: typeof Terminal; offsetY?: number }>
> = {
  claude: { icon: Terminal },
  "claude-desktop": { icon: Monitor, offsetY: 0.5 },
};

interface AppSwitcherProps {
  activeApp: AppId;
  onSwitch: (app: AppId) => void;
  visibleApps?: VisibleApps;
  compact?: boolean;
}

const ALL_APPS = APP_ORDER;
const STORAGE_KEY = "cc-switch-last-app";

export function AppSwitcher({
  activeApp,
  onSwitch,
  visibleApps,
  compact,
}: AppSwitcherProps) {
  const { t } = useTranslation();
  const buttonRefs = useRef<Map<AppId, HTMLButtonElement>>(new Map());
  const handleSwitch = (app: AppId) => {
    if (app === activeApp) return;
    localStorage.setItem(STORAGE_KEY, app);
    onSwitch(app);
  };
  const iconSize = 20;
  const appIconName: Record<AppId, string> = {
    claude: "claude",
    "claude-desktop": "claude",
    codex: "openai",
    gemini: "gemini",
    grokbuild: "grok",
    opencode: "opencode",
    openclaw: "openclaw",
    hermes: "hermes",
  };
  const appDisplayName = APP_PRODUCT_NAMES;

  // Filter apps based on visibility settings (default all visible)
  const appsToShow = ALL_APPS.filter((app) => {
    if (!visibleApps) return true;
    return visibleApps[app];
  });

  // A11Y-04: one tab stop for the whole switcher (roving tabindex); arrow
  // keys, Home and End move between apps, Enter / Space switch.
  const tabStop = appsToShow.includes(activeApp) ? activeApp : appsToShow[0];
  const handleKeyDown = (
    event: KeyboardEvent<HTMLButtonElement>,
    app: AppId,
  ) => {
    const index = appsToShow.indexOf(app);
    let next: number | null = null;
    switch (event.key) {
      case "ArrowRight":
      case "ArrowDown":
        next = (index + 1) % appsToShow.length;
        break;
      case "ArrowLeft":
      case "ArrowUp":
        next = (index - 1 + appsToShow.length) % appsToShow.length;
        break;
      case "Home":
        next = 0;
        break;
      case "End":
        next = appsToShow.length - 1;
        break;
      default:
        return;
    }
    event.preventDefault();
    buttonRefs.current.get(appsToShow[next])?.focus();
  };

  return (
    <div
      role="toolbar"
      aria-label={t("a11y.appSwitcher")}
      aria-orientation="horizontal"
      className="inline-flex bg-muted rounded-xl p-1 gap-1"
    >
      {appsToShow.map((app) => {
        const badgeConfig = APP_BADGE_ICON[app];
        const BadgeIcon = badgeConfig?.icon;
        const isActive = activeApp === app;
        return (
          <button
            key={app}
            ref={(el) => {
              if (el) buttonRefs.current.set(app, el);
              else buttonRefs.current.delete(app);
            }}
            type="button"
            aria-pressed={isActive}
            aria-label={appDisplayName[app]}
            tabIndex={app === tabStop ? 0 : -1}
            onKeyDown={(event) => handleKeyDown(event, app)}
            onClick={() => handleSwitch(app)}
            className={cn(
              "group inline-flex items-center px-3 h-8 rounded-md text-sm font-medium transition-all duration-200",
              isActive
                ? "bg-background text-foreground shadow-xs"
                : "text-muted-foreground hover:text-foreground hover:bg-background/50",
            )}
          >
            <span className="relative inline-flex shrink-0">
              <ProviderIcon
                icon={appIconName[app]}
                name={appDisplayName[app]}
                size={iconSize}
              />
              {BadgeIcon && (
                <span
                  className={cn(
                    "absolute -bottom-0.5 -right-0.5 flex items-center justify-center rounded-[3px] border h-[11px] w-[11px]",
                    isActive
                      ? "bg-background border-border text-foreground"
                      : "bg-muted border-background text-muted-foreground group-hover:bg-background group-hover:text-foreground",
                  )}
                  aria-hidden="true"
                >
                  <BadgeIcon
                    className="h-[8px] w-[8px]"
                    strokeWidth={2.5}
                    style={
                      badgeConfig?.offsetY
                        ? { transform: `translateY(${badgeConfig.offsetY}px)` }
                        : undefined
                    }
                  />
                </span>
              )}
            </span>
            <span
              className={cn(
                "transition-all duration-200 whitespace-nowrap overflow-hidden",
                compact
                  ? "max-w-0 opacity-0 ml-0"
                  : "max-w-[120px] opacity-100 ml-2",
              )}
            >
              {appDisplayName[app]}
            </span>
          </button>
        );
      })}
    </div>
  );
}
