import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { AlertTriangle, Keyboard } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { toast } from "@/lib/toast";
import { isMac } from "@/lib/platform";
import { paletteHotkeyApi, type PaletteHotkeyStatus } from "@/lib/api";
import {
  DEFAULT_PALETTE_HOTKEY,
  acceleratorFromEvent,
  formatAccelerator,
} from "@/lib/hotkeyAccelerator";
import { extractErrorMessage } from "@/utils/errorUtils";

export const paletteHotkeyKey = ["paletteHotkey"] as const;

/**
 * AX-03: optional system-wide shortcut that opens the command palette.
 * Off by default; a shortcut the OS refuses (another app owns it) is shown
 * as an error and the previous one stays active.
 */
export function PaletteHotkeySettings() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const mac = isMac();
  const [recording, setRecording] = useState(false);
  const { data: status } = useQuery({
    queryKey: paletteHotkeyKey,
    queryFn: () => paletteHotkeyApi.getStatus(),
  });
  const [error, setError] = useState<string | null>(null);

  const save = useMutation({
    mutationFn: (shortcut: string | null) => paletteHotkeyApi.set(shortcut),
    onSuccess: (next: PaletteHotkeyStatus) => {
      setError(null);
      queryClient.setQueryData(paletteHotkeyKey, next);
      toast.success(
        next.shortcut
          ? t("settings.paletteHotkey.saved", {
              shortcut: formatAccelerator(next.shortcut, mac),
            })
          : t("settings.paletteHotkey.disabled"),
      );
    },
    onError: (e: unknown) => {
      setError(extractErrorMessage(e));
      void queryClient.invalidateQueries({ queryKey: paletteHotkeyKey });
    },
  });

  const enabled = Boolean(status?.shortcut);
  const shownError = error ?? status?.error ?? null;

  return (
    <section className="space-y-3" data-setting-id="paletteHotkey">
      <div className="flex items-center justify-between gap-3">
        <div className="flex items-start gap-2">
          <Keyboard className="mt-0.5 h-4 w-4 text-primary" />
          <div>
            <div className="text-sm font-medium">
              {t("settings.paletteHotkey.title")}
            </div>
            <p className="text-xs text-muted-foreground">
              {t("settings.paletteHotkey.description")}
            </p>
          </div>
        </div>
        <Switch
          aria-label={t("settings.paletteHotkey.title")}
          checked={enabled}
          disabled={save.isPending}
          onCheckedChange={(on) =>
            save.mutate(on ? DEFAULT_PALETTE_HOTKEY : null)
          }
        />
      </div>
      {(enabled || shownError) && (
        <div className="flex flex-wrap items-center gap-2 pl-6">
          {status?.shortcut && (
            <kbd className="rounded border border-border bg-muted px-2 py-0.5 font-mono text-xs">
              {formatAccelerator(status.shortcut, mac)}
            </kbd>
          )}
          {recording ? (
            <input
              ref={(el) => el?.focus()}
              readOnly
              aria-label={t("settings.paletteHotkey.recordPrompt")}
              placeholder={t("settings.paletteHotkey.recordPrompt")}
              className="h-8 w-56 rounded-md border border-primary bg-background px-2 text-xs"
              onBlur={() => setRecording(false)}
              onKeyDown={(event) => {
                event.preventDefault();
                event.stopPropagation();
                if (event.key === "Escape") {
                  setRecording(false);
                  return;
                }
                const accelerator = acceleratorFromEvent(event, mac);
                if (!accelerator) return;
                setRecording(false);
                save.mutate(accelerator);
              }}
            />
          ) : (
            <Button
              type="button"
              size="sm"
              variant="outline"
              disabled={save.isPending}
              onClick={() => setRecording(true)}
            >
              {t("settings.paletteHotkey.change")}
            </Button>
          )}
        </div>
      )}
      {shownError && (
        <p
          role="alert"
          className="flex items-start gap-1.5 pl-6 text-xs text-amber-700 dark:text-amber-300"
        >
          <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
          {t("settings.paletteHotkey.conflict", { detail: shownError })}
        </p>
      )}
    </section>
  );
}
