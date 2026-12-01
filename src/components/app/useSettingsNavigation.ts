import { useCallback, useEffect, useState } from "react";
import {
  getSettingsEntry,
  parseSettingsHash,
} from "@/components/settings/settingsIndex";
import type { View } from "./types";

/**
 * Settings tab and anchor state, `openSettings(tab, anchor?)`, and deep
 * links to a setting via `#settings/<id>` (CCS-736).
 */
export function useSettingsNavigation(setCurrentView: (view: View) => void) {
  const [settingsDefaultTab, setSettingsDefaultTab] = useState("general");
  const [settingsAnchor, setSettingsAnchor] = useState<{
    id: string;
    request: number;
  } | null>(null);

  const openSettings = useCallback(
    (tab: string, anchor?: string) => {
      setSettingsDefaultTab(tab);
      setSettingsAnchor(
        anchor
          ? (prev) => ({ id: anchor, request: (prev?.request ?? 0) + 1 })
          : null,
      );
      setCurrentView("settings");
    },
    [setCurrentView],
  );

  useEffect(() => {
    const openFromHash = () => {
      const id = parseSettingsHash(window.location.hash);
      const entry = id ? getSettingsEntry(id) : undefined;
      if (entry) openSettings(entry.tab, entry.id);
    };
    openFromHash();
    window.addEventListener("hashchange", openFromHash);
    return () => window.removeEventListener("hashchange", openFromHash);
  }, [openSettings]);

  return {
    settingsDefaultTab,
    setSettingsDefaultTab,
    settingsAnchor: settingsAnchor ?? undefined,
    openSettings,
  };
}
