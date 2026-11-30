import type { Provider, VisibleApps } from "@/types";
import type { AppId } from "@/lib/api";
import type { AppPanelRefs, View } from "@/components/app/types";

/**
 * What the command palette (CCS-725) can see and do in the app shell. Built
 * by App.tsx; kept in a type-only module so the shell does not import the
 * palette chunk.
 */
export interface PaletteHost {
  activeApp: AppId;
  visibleApps: VisibleApps;
  currentView: View;
  hasSkillsSupport: boolean;
  hasSessionSupport: boolean;
  /** Providers of the active app. */
  providers: Record<string, Provider>;
  currentProviderId: string;
  enableLocalProxy: boolean;
  setActiveApp: (app: AppId) => void;
  navigate: (view: View) => void;
  /** Opens settings on a tab, optionally scrolled to a setting (CCS-736). */
  openSettings: (tab: string, anchor?: string) => void;
  switchProvider: (provider: Provider) => void | Promise<void>;
  openAddProvider: () => void;
  /** Navigates to `view` and runs `action` once its panel has mounted. */
  runPanelAction: (view: View, action: (refs: AppPanelRefs) => void) => void;
  openCheatSheet: () => void;
  /** Re-opens the first-run setup wizard (CCS-730). */
  openOnboarding?: () => void;
  /** Opens the session manager with this session selected (CCS-726). */
  openSession: (sessionKey: string, sessionProviderId: string) => void;
}

export type PaletteMode = "commands" | "search";
