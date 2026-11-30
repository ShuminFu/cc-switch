import { useEffect, useRef } from "react";
import { isTextEditableTarget } from "@/utils/domUtils";
import { matchesShortcut } from "@/lib/shortcuts";

type ShortcutTarget = "settings" | "skills" | "providers";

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
        document.querySelector('[role="dialog"], [role="alertdialog"]') === null
      ) {
        event.preventDefault();
        onOpenCheatSheet();
        return;
      }

      if (!matchesShortcut(event, "navigate.back") || event.defaultPrevented)
        return;

      // 有对话框/全屏面板打开时，由其自身（Radix 对话框栈）处理 ESC
      if (
        document.querySelector('[role="dialog"], [role="alertdialog"]') !== null
      ) {
        return;
      }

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
