import { useEffect, useRef } from "react";
import { isTextEditableTarget } from "@/utils/domUtils";
import { matchesShortcut } from "@/lib/shortcuts";

type ShortcutTarget = "settings" | "skills" | "providers";

const isDialogOpen = () =>
  document.querySelector('[role="dialog"], [role="alertdialog"]') !== null;

export interface AppShortcutHandlers {
  /** Cmd/Ctrl+K (CCS-725). */
  onOpenPalette?: () => void;
  /** Cmd/Ctrl+Shift+F: palette in global search mode (CCS-726). */
  onOpenSearch?: () => void;
  /** `?` outside text fields: shortcut cheat sheet (CCS-725). */
  onOpenCheatSheet?: () => void;
}

/**
 * Global keyboard shortcuts (extracted from App.tsx, CCS-213; keys come from
 * the shortcut registry in lib/shortcuts.ts, CCS-725):
 * - Cmd/Ctrl+, opens settings
 * - Cmd/Ctrl+K opens the command palette, Cmd/Ctrl+Shift+F global search
 * - `?` opens the shortcut cheat sheet
 * - Escape returns to the provider list (or from skills discovery to
 *   skills) unless a dialog/panel or a text field handles it.
 * None of them fires while a dialog or panel is open (CCS-1038).
 */
export function useAppShortcuts(
  currentView: string,
  setCurrentView: (view: ShortcutTarget) => void,
  handlers: AppShortcutHandlers = {},
) {
  const currentViewRef = useRef(currentView);
  const setCurrentViewRef = useRef(setCurrentView);
  const handlersRef = useRef(handlers);

  useEffect(() => {
    currentViewRef.current = currentView;
    setCurrentViewRef.current = setCurrentView;
    handlersRef.current = handlers;
  }, [currentView, setCurrentView, handlers]);

  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      // CCS-1038: with a dialog or panel open, navigation shortcuts would
      // act behind it (and stack the palette on its focus trap).
      if (
        isDialogOpen() &&
        (matchesShortcut(event, "settings.open") ||
          matchesShortcut(event, "palette.open") ||
          matchesShortcut(event, "search.open"))
      ) {
        return;
      }
      if (matchesShortcut(event, "settings.open")) {
        event.preventDefault();
        setCurrentViewRef.current("settings");
        return;
      }

      const { onOpenPalette, onOpenSearch, onOpenCheatSheet } =
        handlersRef.current;
      if (onOpenPalette && matchesShortcut(event, "palette.open")) {
        event.preventDefault();
        onOpenPalette();
        return;
      }
      if (onOpenSearch && matchesShortcut(event, "search.open")) {
        event.preventDefault();
        onOpenSearch();
        return;
      }
      if (
        onOpenCheatSheet &&
        matchesShortcut(event, "cheatSheet.open") &&
        !isTextEditableTarget(event.target) &&
        !isDialogOpen()
      ) {
        event.preventDefault();
        onOpenCheatSheet();
        return;
      }

      if (!matchesShortcut(event, "navigate.back") || event.defaultPrevented)
        return;

      // 有对话框/全屏面板打开时，由其自身（Radix 对话框栈）处理 ESC
      if (isDialogOpen()) return;

      const view = currentViewRef.current;
      if (view === "providers") return;

      if (isTextEditableTarget(event.target)) return;

      event.preventDefault();
      setCurrentViewRef.current(
        view === "skillsDiscovery" ? "skills" : "providers",
      );
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, []);
}
