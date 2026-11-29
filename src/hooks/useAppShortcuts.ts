import { useEffect, useRef } from "react";
import { isTextEditableTarget } from "@/utils/domUtils";

type ShortcutTarget = "settings" | "skills" | "providers";

/**
 * Global keyboard shortcuts (extracted from App.tsx, CCS-213):
 * - Cmd/Ctrl+, opens settings
 * - Escape returns to the provider list (or from skills discovery to
 *   skills) unless a dialog/panel or a text field handles it.
 */
export function useAppShortcuts(
  currentView: string,
  setCurrentView: (view: ShortcutTarget) => void,
) {
  const currentViewRef = useRef(currentView);
  const setCurrentViewRef = useRef(setCurrentView);

  useEffect(() => {
    currentViewRef.current = currentView;
    setCurrentViewRef.current = setCurrentView;
  }, [currentView, setCurrentView]);

  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "," && (event.metaKey || event.ctrlKey)) {
        event.preventDefault();
        setCurrentViewRef.current("settings");
        return;
      }

      if (event.key !== "Escape" || event.defaultPrevented) return;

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
