import { useCallback, useRef } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useTauriEvent } from "@/hooks/useTauriEvent";
import { PALETTE_HOTKEY_EVENT, type PaletteHotkeyPayload } from "@/lib/api";

/**
 * AX-03: the global palette shortcut. The backend shows the window and emits
 * `palette-hotkey`; this opens the palette and, when the window was hidden
 * before, hides it again once a quick action (switch provider, toggle the
 * proxy, activate a project) has run.
 */
export function usePaletteHotkey(openPalette: () => void) {
  const hideAfterAction = useRef(false);

  useTauriEvent<PaletteHotkeyPayload>(PALETTE_HOTKEY_EVENT, (payload) => {
    hideAfterAction.current = !payload?.wasVisible;
    openPalette();
  });

  const onQuickActionDone = useCallback(() => {
    if (!hideAfterAction.current) return;
    hideAfterAction.current = false;
    void getCurrentWindow()
      .hide()
      .catch((error: unknown) =>
        console.warn("[palette-hotkey] hiding the window failed", error),
      );
  }, []);

  /** The palette was opened some other way (Ctrl/Cmd+K): never hide. */
  const onOpenedInApp = useCallback(() => {
    hideAfterAction.current = false;
  }, []);

  return { onQuickActionDone, onOpenedInApp };
}
