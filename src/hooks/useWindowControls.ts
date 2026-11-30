import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { extractErrorMessage } from "@/utils/errorUtils";

export interface WindowControlsOptions {
  /** Whether the app draws its own window controls (Linux option). */
  useAppWindowControls: boolean;
  /** False until settings are loaded; decorations are left alone until then. */
  settingsLoaded: boolean;
}

/**
 * Native window state for the custom title bar: tracks the maximized state,
 * keeps OS decorations in sync with the "app window controls" setting and
 * exposes minimize / maximize / close actions.
 */
export function useWindowControls({
  useAppWindowControls,
  settingsLoaded,
}: WindowControlsOptions) {
  const { t } = useTranslation();
  const [isMaximized, setIsMaximized] = useState(false);

  useEffect(() => {
    let active = true;
    let unlistenResize: (() => void) | undefined;

    const setupWindowStateSync = async () => {
      try {
        const currentWindow = getCurrentWindow();
        const syncWindowMaximizedState = async () => {
          const maximized = await currentWindow.isMaximized();
          if (active) {
            setIsMaximized(maximized);
          }
        };

        await syncWindowMaximizedState();
        unlistenResize = await currentWindow.onResized(() => {
          void syncWindowMaximizedState();
        });
      } catch (error) {
        console.error("[App] Failed to sync window maximized state", error);
      }
    };

    void setupWindowStateSync();
    return () => {
      active = false;
      unlistenResize?.();
    };
  }, []);

  useEffect(() => {
    // Skip until settings load so the fallback `false` does not override the
    // decorations the Rust side already set up.
    if (!settingsLoaded) return;

    const syncWindowDecorations = async () => {
      try {
        await getCurrentWindow().setDecorations(!useAppWindowControls);
      } catch (error) {
        console.error("[App] Failed to update window decorations", error);
      }
    };

    void syncWindowDecorations();
  }, [useAppWindowControls, settingsLoaded]);

  const notifyError = (error: unknown) => {
    toast.error(
      t("notifications.windowControlFailed", {
        error: extractErrorMessage(error),
      }),
    );
  };

  const minimize = async () => {
    try {
      await getCurrentWindow().minimize();
    } catch (error) {
      console.error("[App] Failed to minimize window", error);
      notifyError(error);
    }
  };

  const toggleMaximize = async () => {
    try {
      const currentWindow = getCurrentWindow();
      await currentWindow.toggleMaximize();
      setIsMaximized(await currentWindow.isMaximized());
    } catch (error) {
      console.error("[App] Failed to toggle maximize", error);
      notifyError(error);
    }
  };

  const close = async () => {
    try {
      await getCurrentWindow().close();
    } catch (error) {
      console.error("[App] Failed to close window", error);
      notifyError(error);
    }
  };

  return { isMaximized, minimize, toggleMaximize, close };
}
