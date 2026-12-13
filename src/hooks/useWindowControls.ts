import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { extractErrorMessage } from "@/utils/errorUtils";

/**
 * Window state and controls for the custom (Linux) title bar: tracks the
 * maximized state, keeps native decorations in sync with the setting, and
 * exposes minimize / toggle-maximize / close handlers.
 *
 * `decorationsReady` must be false until settings have loaded, so the
 * fallback value never overrides decorations the Rust side already set.
 */
export function useWindowControls(
  useAppWindowControls: boolean,
  decorationsReady: boolean,
) {
  const { t } = useTranslation();
  const [isWindowMaximized, setIsWindowMaximized] = useState(false);

  useEffect(() => {
    let disposed = false;
    let unlistenResize: (() => void) | undefined;

    const setupWindowStateSync = async () => {
      try {
        const currentWindow = getCurrentWindow();
        const syncWindowMaximizedState = async () => {
          const maximized = await currentWindow.isMaximized();
          if (!disposed) {
            setIsWindowMaximized(maximized);
          }
        };

        await syncWindowMaximizedState();
        const off = await currentWindow.onResized(() => {
          void syncWindowMaximizedState();
        });
        // The effect may have been cleaned up while onResized was pending
        // (e.g. StrictMode's double mount); remove the listener right away.
        if (disposed) {
          off();
        } else {
          unlistenResize = off;
        }
      } catch (error) {
        console.error("[App] Failed to sync window maximized state", error);
      }
    };

    void setupWindowStateSync();
    return () => {
      disposed = true;
      unlistenResize?.();
    };
  }, []);

  useEffect(() => {
    if (!decorationsReady) return;

    const syncWindowDecorations = async () => {
      try {
        await getCurrentWindow().setDecorations(!useAppWindowControls);
      } catch (error) {
        console.error("[App] Failed to update window decorations", error);
      }
    };

    void syncWindowDecorations();
  }, [useAppWindowControls, decorationsReady]);

  const notifyWindowControlError = useCallback(
    (error: unknown) => {
      toast.error(
        t("notifications.windowControlFailed", {
          defaultValue: "窗口控制失败：{{error}}",
          error: extractErrorMessage(error),
        }),
      );
    },
    [t],
  );

  const minimize = useCallback(async () => {
    try {
      await getCurrentWindow().minimize();
    } catch (error) {
      console.error("[App] Failed to minimize window", error);
      notifyWindowControlError(error);
    }
  }, [notifyWindowControlError]);

  const toggleMaximize = useCallback(async () => {
    try {
      const currentWindow = getCurrentWindow();
      await currentWindow.toggleMaximize();
      setIsWindowMaximized(await currentWindow.isMaximized());
    } catch (error) {
      console.error("[App] Failed to toggle maximize", error);
      notifyWindowControlError(error);
    }
  }, [notifyWindowControlError]);

  const close = useCallback(async () => {
    try {
      await getCurrentWindow().close();
    } catch (error) {
      console.error("[App] Failed to close window", error);
      notifyWindowControlError(error);
    }
  }, [notifyWindowControlError]);

  return { isWindowMaximized, minimize, toggleMaximize, close };
}
