import { useCallback, useEffect, useRef, useState } from "react";
import {
  DEFAULT_VIEW,
  getParentView,
  isView,
  type View,
} from "@/components/app/views";
import { isTextEditableTarget } from "@/utils/domUtils";
import { readStartView } from "@/lib/startView";

export const VIEW_STORAGE_KEY = "cc-switch-last-view";

/**
 * Reads the last saved view. Unknown values (e.g. a view that was removed or
 * renamed in a newer version) and storage failures fall back to the default
 * view instead of breaking the app shell.
 */
export function readSavedView(): View {
  // AX-05: "open the overview on start" wins over the last view.
  if (readStartView() === "home") return "home";
  try {
    const saved = localStorage.getItem(VIEW_STORAGE_KEY);
    return isView(saved) ? saved : DEFAULT_VIEW;
  } catch {
    return DEFAULT_VIEW;
  }
}

function persistView(view: View) {
  try {
    localStorage.setItem(VIEW_STORAGE_KEY, view);
  } catch {
    // Storage may be unavailable (private mode, quota); navigation still works.
  }
}

export interface ViewNavigation {
  currentView: View;
  isDefaultView: boolean;
  navigate: (view: View) => void;
  goBack: () => void;
}

/**
 * Current view state for the app shell: restores and persists the last view,
 * and handles the global shortcuts (Cmd/Ctrl+, opens settings, Escape goes
 * back one level).
 */
export function useViewNavigation(): ViewNavigation {
  const [currentView, setCurrentView] = useState<View>(readSavedView);
  const currentViewRef = useRef(currentView);

  useEffect(() => {
    currentViewRef.current = currentView;
    persistView(currentView);
  }, [currentView]);

  const navigate = useCallback((view: View) => setCurrentView(view), []);
  const goBack = useCallback(
    () => setCurrentView((view) => getParentView(view)),
    [],
  );

  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "," && (event.metaKey || event.ctrlKey)) {
        event.preventDefault();
        setCurrentView("settings");
        return;
      }

      if (event.key !== "Escape" || event.defaultPrevented) return;

      // A modal dialog is open (it locks body scroll) and owns Escape.
      if (document.body.style.overflow === "hidden") return;

      const view = currentViewRef.current;
      if (view === DEFAULT_VIEW) return;

      if (isTextEditableTarget(event.target)) return;

      event.preventDefault();
      setCurrentView(getParentView(view));
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, []);

  return {
    currentView,
    isDefaultView: currentView === DEFAULT_VIEW,
    navigate,
    goBack,
  };
}
