/**
 * Quick switching (CCS-729): the tray / mini switcher provider list with
 * pinned and recent providers first, pins, "apply a profile to all apps"
 * and the mini switcher's global hotkey. Mirrors
 * src-tauri/src/commands/quick_switch.rs.
 */
import { typedInvoke } from "./commands";
import type { AppId } from "./types";
import type * as G from "@/types/generated/ipc";
import type { Refine } from "@/types/refine";

export type { HealthDot, QuickSection } from "@/types/generated/ipc";

export type QuickSwitchEntry = Refine<G.QuickSwitchEntry, { appType: AppId }>;

export type QuickSwitchApp = Refine<
  G.QuickSwitchApp,
  { appType: AppId; entries: QuickSwitchEntry[] }
>;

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
