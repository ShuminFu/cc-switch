import { useEffect, useRef } from "react";
import { isTextEditableTarget } from "@/utils/domUtils";

export interface GlobalShortcutHandlers {
  /** Ctrl/Cmd+K */
  onTogglePalette: () => void;
  /** "?" outside text fields */
  onShowShortcuts: () => void;
  /** Ctrl/Cmd+1…9: zero-based index of the visible app */
  onSwitchAppIndex: (index: number) => void;
}

/**
 * FEAT-14: app-wide shortcuts. Handlers are read through a ref, so callers
 * can pass inline functions without re-binding the listener.
 */
export function useGlobalShortcuts(handlers: GlobalShortcutHandlers) {
  const ref = useRef(handlers);
  ref.current = handlers;

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.isComposing) return;
      const mod = event.metaKey || event.ctrlKey;

      if (mod && !event.shiftKey && !event.altKey) {
        if (event.key.toLowerCase() === "k") {
          event.preventDefault();
          ref.current.onTogglePalette();
          return;
        }
        if (/^[1-9]$/.test(event.key)) {
          event.preventDefault();
          ref.current.onSwitchAppIndex(Number(event.key) - 1);
          return;
        }
      }

      if (
        event.key === "?" &&
        !mod &&
        !event.altKey &&
        !isTextEditableTarget(event.target) &&
        !document.querySelector(
          '[role="dialog"][data-state="open"], [role="alertdialog"][data-state="open"]',
        )
      ) {
        event.preventDefault();
        ref.current.onShowShortcuts();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);
}

/** Shown in the "?" sheet; `mod` renders as ⌘ on macOS and Ctrl elsewhere. */
export const SHORTCUTS: { keys: string[]; labelKey: string }[] = [
  { keys: ["mod", "K"], labelKey: "shortcuts.palette" },
  { keys: ["?"], labelKey: "shortcuts.sheet" },
  { keys: ["mod", "1…9"], labelKey: "shortcuts.switchApp" },
  { keys: ["mod", ","], labelKey: "shortcuts.settings" },
  { keys: ["mod", "F"], labelKey: "shortcuts.find" },
  { keys: ["mod", "Shift", "L"], labelKey: "shortcuts.lightweight" },
  { keys: ["Esc"], labelKey: "shortcuts.back" },
];
