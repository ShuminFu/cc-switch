/**
 * Quick switching (CCS-729): the tray / mini switcher provider list with
 * pinned and recent providers first, pins, "apply a profile to all apps"
 * and the mini switcher's global hotkey. Mirrors
 * src-tauri/src/commands/quick_switch.rs.
 */
import { typedInvoke } from "./commands";
import type { AppId } from "./types";

export type QuickSection = "pinned" | "recent" | "other";
export type HealthDot = "healthy" | "degraded" | "down";

export interface QuickSwitchEntry {
  appType: AppId;
  providerId: string;
  name: string;
  isCurrent: boolean;
  section: QuickSection;
  pinned: boolean;
  /** Null while the proxy is off. */
  health: HealthDot | null;
}

export interface QuickSwitchApp {
  appType: AppId;
  entries: QuickSwitchEntry[];
}

export const quickSwitchApi = {
  getEntries(): Promise<QuickSwitchApp[]> {
    return typedInvoke("get_quick_switch_entries");
  },
  switchProvider(app: AppId, providerId: string): Promise<void> {
    return typedInvoke("quick_switch_provider", { app, providerId });
  },
  setPinned(
    app: AppId,
    providerId: string,
    pinned: boolean,
  ): Promise<string[]> {
    return typedInvoke("set_provider_pinned", { app, providerId, pinned });
  },
  applyProfileToAllApps(profileId: string): Promise<string[]> {
    return typedInvoke("apply_profile_to_all_apps", { profileId });
  },
  /** Saves (or with null, clears) the hotkey; rejects with the conflict. */
  setHotkey(hotkey: string | null): Promise<string | null> {
    return typedInvoke("set_mini_switcher_hotkey", { hotkey });
  },
  hideWindow(): Promise<void> {
    return typedInvoke("hide_mini_switcher");
  },
  showWindow(): Promise<void> {
    return typedInvoke("show_mini_switcher");
  },
};
