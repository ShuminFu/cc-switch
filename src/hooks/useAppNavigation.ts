import { useCallback, useEffect, useRef, useState } from "react";
import type { AppId } from "@/lib/api/types";
import type { VisibleApps } from "@/types";
import {
  APP_CAPABILITIES,
  APP_IDS,
  isAppId,
  type AppCapabilities,
} from "@/config/appConfig";
import { isTextEditableTarget } from "@/utils/domUtils";

export const VIEWS = [
  "providers",
  "settings",
  "prompts",
  "skills",
  "skillsDiscovery",
  "mcp",
  "agents",
  "universal",
  "sessions",
  "workspace",
  "openclawEnv",
  "openclawTools",
  "openclawAgents",
  "hermesMemory",
] as const;

export type View = (typeof VIEWS)[number];

/** Written by AppSwitcher when the user picks an app. */
export const APP_STORAGE_KEY = "cc-switch-last-app";
export const VIEW_STORAGE_KEY = "cc-switch-last-view";

const isView = (value: unknown): value is View =>
  typeof value === "string" && (VIEWS as readonly string[]).includes(value);

/** Which app capability a view needs; views not listed work for every app. */
const VIEW_REQUIREMENTS: Partial<
  Record<View, (caps: AppCapabilities) => boolean>
> = {
  prompts: (caps) => caps.prompts,
  skills: (caps) => caps.skills,
  skillsDiscovery: (caps) => caps.skills,
  mcp: (caps) => caps.mcp,
  sessions: (caps) => caps.sessions,
  workspace: (caps) => caps.toolbar === "openclaw",
  openclawEnv: (caps) => caps.toolbar === "openclaw",
  openclawTools: (caps) => caps.toolbar === "openclaw",
  openclawAgents: (caps) => caps.toolbar === "openclaw",
  hermesMemory: (caps) => caps.toolbar === "hermes",
};

export const isViewAvailable = (view: View, appId: AppId): boolean =>
  VIEW_REQUIREMENTS[view]?.(APP_CAPABILITIES[appId]) ?? true;

/** Views on which the OpenClaw config-health banner is shown. */
export const HEALTH_BANNER_VIEWS: readonly View[] = [
  "providers",
  "workspace",
  "sessions",
  "openclawEnv",
  "openclawTools",
  "openclawAgents",
];

/** Where "back" (header arrow or Escape) goes from a view. */
export const parentView = (view: View): View =>
  view === "skillsDiscovery" ? "skills" : "providers";

export const firstVisibleApp = (visibleApps: VisibleApps): AppId =>
  APP_IDS.find((appId) => visibleApps[appId]) ?? "claude";

/**
 * True while a modal overlay is open: FullScreenPanel locks body scroll with
 * an inline `overflow: hidden`, Radix modal dialogs mark
 * `body[data-scroll-locked]`. The overlay handles keys itself, and switching
 * views underneath would unmount whatever it is editing.
 */
const isOverlayOpen = (): boolean =>
  document.body.style.overflow === "hidden" ||
  document.body.hasAttribute("data-scroll-locked");

type LeaveGuard = (leave: () => void) => void;

// Registered by the shown view while it holds unsaved edits (useLeaveGuard).
let activeLeaveGuard: LeaveGuard | null = null;

/** Runs `leave` now, or hands it to the shown view's guard to confirm. */
const leaveCurrentView = (leave: () => void) => {
  if (activeLeaveGuard) {
    activeLeaveGuard(leave);
  } else {
    leave();
  }
};

/**
 * Keeps navigation from silently dropping the shown view's unsaved edits:
 * while `active`, back, Escape, the toolbar and Settings hand the navigation
 * to `guard` as `leave`, which it runs once the user agrees.
 */
export function useLeaveGuard(active: boolean, guard: LeaveGuard): void {
  const guardRef = useRef(guard);
  useEffect(() => {
    guardRef.current = guard;
  });

  useEffect(() => {
    if (!active) return;
    const registered: LeaveGuard = (leave) => guardRef.current(leave);
    activeLeaveGuard = registered;
    return () => {
      if (activeLeaveGuard === registered) activeLeaveGuard = null;
    };
  }, [active]);
}

const readStoredApp = (): AppId => {
  const saved = localStorage.getItem(APP_STORAGE_KEY);
  return isAppId(saved) ? saved : "claude";
};

const readStoredView = (): View => {
  const saved = localStorage.getItem(VIEW_STORAGE_KEY);
  return isView(saved) ? saved : "providers";
};

export interface AppNavigation {
  activeApp: AppId;
  setActiveApp: (appId: AppId) => void;
  currentView: View;
  /** Switches views; a view with unsaved edits may ask first (useLeaveGuard). */
  setCurrentView: (view: View) => void;
  settingsDefaultTab: string;
  /** Open Settings on `tab` (defaults to the General tab). */
  openSettings: (tab?: string) => void;
  goBack: () => void;
}

/**
 * Active app / current view state for the app shell: persistence, fallbacks
 * when the app is hidden or cannot show the view, and the global hotkeys
 * (Ctrl/Cmd+, opens Settings, Escape goes back).
 */
export function useAppNavigation(visibleApps: VisibleApps): AppNavigation {
  const [activeApp, setActiveApp] = useState<AppId>(readStoredApp);
  const [currentView, setCurrentView] = useState<View>(readStoredView);
  const [settingsDefaultTab, setSettingsDefaultTab] = useState("general");

  useEffect(() => {
    localStorage.setItem(VIEW_STORAGE_KEY, currentView);
  }, [currentView]);

  // A hidden app cannot stay active.
  useEffect(() => {
    if (!visibleApps[activeApp]) {
      setActiveApp(firstVisibleApp(visibleApps));
    }
  }, [visibleApps, activeApp]);

  // A view the active app cannot show falls back to the provider list.
  useEffect(() => {
    if (!isViewAvailable(currentView, activeApp)) {
      setCurrentView("providers");
    }
  }, [currentView, activeApp]);

  const currentViewRef = useRef(currentView);
  currentViewRef.current = currentView;

  const navigate = useCallback((view: View) => {
    if (view === currentViewRef.current) return;
    leaveCurrentView(() => setCurrentView(view));
  }, []);

  const openSettings = useCallback((tab: string = "general") => {
    leaveCurrentView(() => {
      setSettingsDefaultTab(tab);
      setCurrentView("settings");
    });
  }, []);

  const goBack = useCallback(() => {
    leaveCurrentView(() => setCurrentView((view) => parentView(view)));
  }, []);

  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "," && (event.metaKey || event.ctrlKey)) {
        // Opening Settings would unmount an open Add/Edit provider or prompt
        // form (and its unsaved values) under the overlay.
        if (isOverlayOpen()) return;
        event.preventDefault();
        openSettings();
        return;
      }

      if (event.key !== "Escape" || event.defaultPrevented) return;

      // An open modal handles Escape itself.
      if (isOverlayOpen()) return;

      const view = currentViewRef.current;
      if (view === "providers") return;

      if (isTextEditableTarget(event.target)) return;

      event.preventDefault();
      leaveCurrentView(() => setCurrentView(parentView(view)));
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [openSettings]);

  return {
    activeApp,
    setActiveApp,
    currentView,
    setCurrentView: navigate,
    settingsDefaultTab,
    openSettings,
    goBack,
  };
}
