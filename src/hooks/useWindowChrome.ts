import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { extractErrorMessage } from "@/utils/errorUtils";

interface UseWindowChromeOptions {
  /** Draw the in-app title bar controls instead of the native decorations. */
  useAppWindowControls: boolean;
  /**
   * Settings have loaded. Until then the decorations Rust applied at startup
   * stay, instead of being overwritten from the fallback `false`.
   */
  settingsLoaded: boolean;
}

/**
 * Window chrome of the main window: tracks the maximized state, keeps the
 * native decorations in sync with the in-app controls setting and provides
 * the minimize / maximize / close handlers for those controls.
 */
export function useWindowChrome({
  useAppWindowControls,
  settingsLoaded,
}: UseWindowChromeOptions) {
  const { t } = useTranslation();
  const [isWindowMaximized, setIsWindowMaximized] = useState(false);

  useEffect(() => {
    let active = true;
    let unlistenResize: (() => void) | undefined;

    const setupWindowStateSync = async () => {
      try {
        const currentWindow = getCurrentWindow();
        const syncWindowMaximizedState = async () => {
          const maximized = await currentWindow.isMaximized();
          if (active) {
            setIsWindowMaximized(maximized);
          }
        };

        await syncWindowMaximizedState();
        if (!active) return;
        const off = await currentWindow.onResized(() => {
          void syncWindowMaximizedState();
        });
        // Unmounted (or re-run by StrictMode) while the listener registered.
        if (!active) {
          off();
          return;
        }
        unlistenResize = off;
      } catch (error) {
        console.error(
          "[useWindowChrome] Failed to sync window maximized state",
          error,
        );
      }
    };

    void setupWindowStateSync();
    return () => {
      active = false;
      unlistenResize?.();
    };
  }, []);

  useEffect(() => {
    if (!settingsLoaded) return;

    const syncWindowDecorations = async () => {
      try {
        await getCurrentWindow().setDecorations(!useAppWindowControls);
      } catch (error) {
        console.error(
          "[useWindowChrome] Failed to update window decorations",
          error,
        );
      }
    };

    void syncWindowDecorations();
  }, [useAppWindowControls, settingsLoaded]);

  const notifyWindowControlError = (error: unknown) => {
    toast.error(
      t("notifications.windowControlFailed", {
        defaultValue: "窗口控制失败：{{error}}",
        error: extractErrorMessage(error),
      }),
    );
  };

  const handleWindowMinimize = async () => {
    try {
      await getCurrentWindow().minimize();
    } catch (error) {
      console.error("[useWindowChrome] Failed to minimize window", error);
      notifyWindowControlError(error);
    }
  };

  const handleWindowToggleMaximize = async () => {
    try {
      const currentWindow = getCurrentWindow();
      await currentWindow.toggleMaximize();
      setIsWindowMaximized(await currentWindow.isMaximized());
    } catch (error) {
      console.error("[useWindowChrome] Failed to toggle maximize", error);
      notifyWindowControlError(error);
    }
  };

  const handleWindowClose = async () => {
    try {
      await getCurrentWindow().close();
    } catch (error) {
      console.error("[useWindowChrome] Failed to close window", error);
      notifyWindowControlError(error);
    }
  };

  return {
    isWindowMaximized,
    handleWindowMinimize,
    handleWindowToggleMaximize,
    handleWindowClose,
  };
}
