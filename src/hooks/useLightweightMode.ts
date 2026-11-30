import { useCallback, useEffect } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { settingsApi } from "@/lib/api/settings";
import { queryKeys } from "@/lib/query/keys";
import { isMac } from "@/lib/platform";
import { extractErrorMessage } from "@/utils/errorUtils";
import { reportError } from "@/lib/log";

/** FEAT-06: keyboard shortcut that enters lightweight mode. */
export const LIGHTWEIGHT_SHORTCUT_KEY = "l";

export function lightweightShortcutLabel(): string {
  return isMac() ? "⌘⇧L" : "Ctrl+Shift+L";
}

export function isLightweightShortcut(event: KeyboardEvent): boolean {
  return (
    (event.metaKey || event.ctrlKey) &&
    event.shiftKey &&
    !event.altKey &&
    event.key.toLowerCase() === LIGHTWEIGHT_SHORTCUT_KEY
  );
}

/**
 * FEAT-06: lightweight mode state (backend `is_lightweight_mode`) plus a
 * setter that enters (closes the main window, tray keeps running) or exits it.
 */
export function useLightweightMode() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: enabled = false } = useQuery({
    queryKey: queryKeys.lightweightMode,
    queryFn: () => settingsApi.isLightweightMode(),
  });

  const setEnabled = useCallback(
    async (next: boolean) => {
      try {
        if (next) await settingsApi.enterLightweightMode();
        else await settingsApi.exitLightweightMode();
        queryClient.setQueryData(queryKeys.lightweightMode, next);
      } catch (e) {
        reportError(e, "lightweightMode");
        toast.error(
          t("settings.lightweightMode.failed", {
            error: extractErrorMessage(e),
          }),
        );
      }
    },
    [queryClient, t],
  );

  return { enabled, setEnabled };
}

/** Global Cmd/Ctrl+Shift+L handler; mount once at the app root. */
export function useLightweightModeShortcut() {
  const { setEnabled } = useLightweightMode();
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (!isLightweightShortcut(event) || event.defaultPrevented) return;
      event.preventDefault();
      void setEnabled(true);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [setEnabled]);
}
