import { useEffect, useRef, useState } from "react";
import type { AppId } from "@/lib/api";
import type { VisibleApps } from "@/types";
import { isTextEditableTarget } from "@/utils/domUtils";

export type View =
  | "providers"
  | "settings"
  | "prompts"
  | "skills"
  | "skillsDiscovery"
  | "mcp"
  | "universal"
  | "sessions"
  | "workspace"
  | "openclawEnv"
  | "openclawTools"
  | "openclawAgents"
  | "hermesMemory";

const APP_STORAGE_KEY = "cc-switch-last-app";
const VIEW_STORAGE_KEY = "cc-switch-last-view";

/** Apps in display / fallback order. */
const APP_ORDER: AppId[] = [
  "claude",
  "claude-desktop",
  "codex",
  "gemini",
  "grokbuild",
  "opencode",
  "openclaw",
  "hermes",
];

const VALID_VIEWS: View[] = [
  "providers",
  "settings",
  "prompts",
  "skills",
  "skillsDiscovery",
  "mcp",
  "universal",
  "sessions",
  "workspace",
  "openclawEnv",
  "openclawTools",
  "openclawAgents",
  "hermesMemory",
];

/** Apps whose sessions the session manager can browse. */
export const SESSION_APPS: ReadonlySet<AppId> = new Set<AppId>([
  "claude",
  "codex",
  "grokbuild",
  "opencode",
  "openclaw",
  "gemini",
  "hermes",
]);

export const DEFAULT_VISIBLE_APPS: VisibleApps = {
  claude: true,
  "claude-desktop": true,
  codex: true,
  gemini: true,
  grokbuild: true,
  opencode: true,
  openclaw: true,
  hermes: true,
};

const getInitialApp = (): AppId => {
  const saved = localStorage.getItem(APP_STORAGE_KEY) as AppId | null;
  return saved && APP_ORDER.includes(saved) ? saved : "claude";
};

const getInitialView = (): View => {
  const saved = localStorage.getItem(VIEW_STORAGE_KEY) as View | null;
  return saved && VALID_VIEWS.includes(saved) ? saved : "providers";
};

const getFirstVisibleApp = (visibleApps: VisibleApps): AppId =>
  APP_ORDER.find((app) => visibleApps[app]) ?? "claude";

/** The view Back / Escape returns to. */
export const parentView = (view: View): View =>
  view === "skillsDiscovery" ? "skills" : "providers";

/**
 * REF-14: the active app and view, their persistence, fallbacks when an app
 * is hidden or lacks a feature, and the global view shortcuts
 * (Cmd/Ctrl+, opens settings, Escape goes back).
 */
export function useAppNavigation(visibleApps: VisibleApps) {
  const [activeApp, setActiveApp] = useState<AppId>(getInitialApp);
  const [currentView, setCurrentView] = useState<View>(getInitialView);
  // Shared features (prompts, skills, sessions...) of Claude Desktop are Claude's.
  const sharedFeatureApp: AppId =
    activeApp === "claude-desktop" ? "claude" : activeApp;

  useEffect(() => {
    localStorage.setItem(VIEW_STORAGE_KEY, currentView);
  }, [currentView]);

  useEffect(() => {
    if (!visibleApps[activeApp]) {
      setActiveApp(getFirstVisibleApp(visibleApps));
    }
  }, [visibleApps, activeApp]);

  // Fallback from sessions view when switching to an app without session support
  useEffect(() => {
    if (currentView === "sessions" && !SESSION_APPS.has(sharedFeatureApp)) {
      setCurrentView("providers");
    }
  }, [sharedFeatureApp, currentView]);

  const currentViewRef = useRef(currentView);
  useEffect(() => {
    currentViewRef.current = currentView;
  }, [currentView]);

  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "," && (event.metaKey || event.ctrlKey)) {
        event.preventDefault();
        setCurrentView("settings");
        return;
      }

      if (event.key !== "Escape" || event.defaultPrevented) return;

      // FIX-17：有打开的模态框时交给对话框自身处理 Escape。
      // 直接检测 Radix 对话框的打开状态，而不是依赖 body overflow 这种副作用。
      if (
        document.querySelector(
          '[role="dialog"][data-state="open"], [role="alertdialog"][data-state="open"]',
        )
      )
        return;

      const view = currentViewRef.current;
      if (view === "providers") return;

      if (isTextEditableTarget(event.target)) return;

      event.preventDefault();
      setCurrentView(parentView(view));
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, []);

  return {
    activeApp,
    setActiveApp,
    sharedFeatureApp,
    currentView,
    setCurrentView,
  };
}
