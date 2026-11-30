import { useEffect, useState, type CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Maximize2, Minimize2, Minus, X } from "lucide-react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Button } from "@/components/ui/button";
import { extractErrorMessage } from "@/utils/errorUtils";
import { logError } from "@/lib/log";

interface TitleBarProps {
  /** Height of the draggable strip at the top of the window (0 = none). */
  dragBarHeight: number;
  /** Draw our own minimize/maximize/close buttons (window decorations off). */
  useAppWindowControls: boolean;
  /**
   * Whether settings have loaded. Window decorations are only synced once
   * they have, so the fallback value never overrides the Rust-side state.
   */
  settingsLoaded: boolean;
}

/**
 * Window drag strip and custom window controls (extracted from App.tsx,
 * CCS-213). Also keeps the native window decorations in sync with the
 * "use app window controls" setting.
 */
export function TitleBar({
  dragBarHeight,
  useAppWindowControls,
  settingsLoaded,
}: TitleBarProps) {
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
        unlistenResize = await currentWindow.onResized(() => {
          void syncWindowMaximizedState();
        });
      } catch (error) {
        logError("[App] Failed to sync window maximized state", error);
      }
    };

    void setupWindowStateSync();
    return () => {
      active = false;
      unlistenResize?.();
    };
  }, []);

  useEffect(() => {
    // settingsData 未加载时跳过，避免用 fallback false 覆盖 Rust 侧已设好的装饰状态
    if (!settingsLoaded) return;

    const syncWindowDecorations = async () => {
      try {
        await getCurrentWindow().setDecorations(!useAppWindowControls);
      } catch (error) {
        logError("[App] Failed to update window decorations", error);
      }
    };

    void syncWindowDecorations();
  }, [useAppWindowControls, settingsLoaded]);

  const notifyWindowControlError = (error: unknown) => {
    toast.error(
      t("notifications.windowControlFailed", {
        error: extractErrorMessage(error),
      }),
    );
  };

  const handleWindowMinimize = async () => {
    try {
      await getCurrentWindow().minimize();
    } catch (error) {
      logError("[App] Failed to minimize window", error);
      notifyWindowControlError(error);
    }
  };

  const handleWindowToggleMaximize = async () => {
    try {
      const currentWindow = getCurrentWindow();
      await currentWindow.toggleMaximize();
      setIsWindowMaximized(await currentWindow.isMaximized());
    } catch (error) {
      logError("[App] Failed to toggle maximize", error);
      notifyWindowControlError(error);
    }
  };

  const handleWindowClose = async () => {
    try {
      await getCurrentWindow().close();
    } catch (error) {
      logError("[App] Failed to close window", error);
      notifyWindowControlError(error);
    }
  };

  if (!(dragBarHeight > 0 || useAppWindowControls)) {
    return null;
  }

  return (
    <div
      className="fixed top-0 left-0 right-0 z-[70] flex items-center justify-end px-2"
      data-tauri-drag-region
      style={
        { WebkitAppRegion: "drag", height: dragBarHeight } as CSSProperties
      }
    >
      {useAppWindowControls && (
        <div
          className="flex items-center gap-1"
          style={{ WebkitAppRegion: "no-drag" } as CSSProperties}
        >
          <Button
            variant="ghost"
            size="icon"
            onClick={() => void handleWindowMinimize()}
            title={t("header.windowMinimize")}
            className="h-7 w-7"
          >
            <Minus className="w-4 h-4" />
          </Button>
          <Button
            variant="ghost"
            size="icon"
            onClick={() => void handleWindowToggleMaximize()}
            title={
              isWindowMaximized
                ? t("header.windowRestore")
                : t("header.windowMaximize")
            }
            className="h-7 w-7"
          >
            {isWindowMaximized ? (
              <Minimize2 className="w-4 h-4" />
            ) : (
              <Maximize2 className="w-4 h-4" />
            )}
          </Button>
          <Button
            variant="ghost"
            size="icon"
            onClick={() => void handleWindowClose()}
            title={t("header.windowClose")}
            className="h-7 w-7 hover:bg-red-500/15 hover:text-red-500"
          >
            <X className="w-4 h-4" />
          </Button>
        </div>
      )}
    </div>
  );
}
