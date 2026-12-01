import { commands } from "@/types/generated/commands";
import type { HomeAppSummary } from "@/types/generated/HomeAppSummary";
import type { HomeOverview } from "@/types/generated/HomeOverview";
import type { HomeProviderAlert } from "@/types/generated/HomeProviderAlert";
import type { HomeProxySummary } from "@/types/generated/HomeProxySummary";
import type { PaletteHotkeyStatus } from "@/types/generated/PaletteHotkeyStatus";

export type {
  HomeAppSummary,
  HomeOverview,
  HomeProviderAlert,
  HomeProxySummary,
  PaletteHotkeyStatus,
};

/** AX-03: event the backend emits when the global palette shortcut fires. */
export const PALETTE_HOTKEY_EVENT = "palette-hotkey";

export interface PaletteHotkeyPayload {
  wasVisible: boolean;
}

/** AX-05: the home overview, in one round trip. */
export const homeApi = {
  getOverview: () => commands.getHomeOverview(),
};

/** AX-03: the optional system-wide command-palette shortcut. */
export const paletteHotkeyApi = {
  getStatus: () => commands.getPaletteHotkeyStatus(),
  set: (shortcut: string | null) => commands.setPaletteHotkey(shortcut),
};
