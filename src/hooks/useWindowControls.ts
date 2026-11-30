import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { extractErrorMessage } from "@/utils/errorUtils";

interface UseWindowControlsOptions {
  /** 是否使用应用自绘的窗口控制（关闭系统装饰） */
  useAppWindowControls: boolean;
  /** 设置已加载：未加载时不改装饰，避免用默认值覆盖 Rust 侧已设好的状态 */
  settingsLoaded: boolean;
}

/**
 * 窗口最大化状态同步、系统装饰开关与最小化 / 最大化 / 关闭操作。
 * 自 App.tsx 拆出（REF-20）。
 */
export function useWindowControls({
  useAppWindowControls,
  settingsLoaded,
}: UseWindowControlsOptions) {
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

  const notifyError = useCallback(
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
      notifyError(error);
    }
  }, [notifyError]);

  const toggleMaximize = useCallback(async () => {
    try {
      const currentWindow = getCurrentWindow();
      await currentWindow.toggleMaximize();
      setIsWindowMaximized(await currentWindow.isMaximized());
    } catch (error) {
      console.error("[App] Failed to toggle maximize", error);
      notifyError(error);
    }
  }, [notifyError]);

  const close = useCallback(async () => {
    try {
      await getCurrentWindow().close();
    } catch (error) {
      console.error("[App] Failed to close window", error);
      notifyError(error);
    }
  }, [notifyError]);

  return { isWindowMaximized, minimize, toggleMaximize, close };
}
