import { useCallback, useEffect, useState } from "react";
import { findSetting, type SettingEntry } from "@/lib/settingsRegistry";
import {
  SETTINGS_FOCUS_EVENT,
  revealSetting,
  takePendingSettingsFocus,
  type SettingsFocusDetail,
} from "@/lib/settingsNavigation";

/**
 * UX-16: focus a setting inside the settings page: switch to its tab, then
 * open its section and scroll to it. Handles requests made from other views
 * (`requestSettingsFocus`) both before and after the page mounted.
 */
export function useSettingsDeepLink(setActiveTab: (tab: string) => void) {
  const [target, setTarget] = useState<SettingEntry | null>(null);

  const focusEntry = useCallback(
    (entry: SettingEntry) => {
      setActiveTab(entry.tab);
      setTarget(entry);
    },
    [setActiveTab],
  );

  // Reveal once the tab content for the target has rendered.
  useEffect(() => {
    if (!target) return;
    let cancelled = false;
    void revealSetting(target).finally(() => {
      if (!cancelled) setTarget(null);
    });
    return () => {
      cancelled = true;
    };
  }, [target]);

  useEffect(() => {
    const pendingId = takePendingSettingsFocus();
    const pendingEntry = pendingId ? findSetting(pendingId) : undefined;
    if (pendingEntry) focusEntry(pendingEntry);

    const onFocus = (event: Event) => {
      const id = (event as CustomEvent<SettingsFocusDetail>).detail?.id;
      takePendingSettingsFocus();
      const entry = id ? findSetting(id) : undefined;
      if (entry) focusEntry(entry);
    };
    window.addEventListener(SETTINGS_FOCUS_EVENT, onFocus);
    return () => window.removeEventListener(SETTINGS_FOCUS_EVENT, onFocus);
  }, [focusEntry]);

  return focusEntry;
}
