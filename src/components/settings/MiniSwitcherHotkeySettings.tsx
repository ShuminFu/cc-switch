import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Keyboard } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  eventToAccelerator,
  findHotkeyConflict,
  type HotkeyConflict,
} from "@/lib/hotkey";
import { quickSwitchApi } from "@/lib/api/quickSwitch";
import { getShortcut } from "@/lib/shortcuts";
import { extractErrorMessage } from "@/utils/errorUtils";

interface MiniSwitcherHotkeySettingsProps {
  /** Saved hotkey (settings.miniSwitcherHotkey). */
  value: string | undefined;
  /** Called with the saved value after the backend accepted it. */
  onSaved: (value: string | undefined) => void;
}

type BackendConflict =
  | { kind: "invalid" | "needsModifier" }
  | { kind: "app" | "reserved"; hotkey: string }
  | { kind: "inUse"; message: string };

function parseBackendConflict(error: unknown): BackendConflict | null {
  try {
    const parsed = JSON.parse(extractErrorMessage(error));
    return parsed && typeof parsed.kind === "string" ? parsed : null;
  } catch {
    return null;
  }
}

/**
 * Global hotkey that opens the mini switcher window (CCS-729). The combo is
 * recorded from a key press, checked against the app's shortcut registry
 * and reserved system combos here, then registered by the backend, which
 * also reports a combo held by another application.
 */
export function MiniSwitcherHotkeySettings({
  value,
  onSaved,
}: MiniSwitcherHotkeySettingsProps) {
  const { t } = useTranslation();
  const [recording, setRecording] = useState(false);
  const [draft, setDraft] = useState<string | undefined>(value);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => setDraft(value), [value]);

  const describe = (conflict: HotkeyConflict | BackendConflict): string => {
    switch (conflict.kind) {
      case "invalid":
        return t("settings.miniSwitcher.errorInvalid");
      case "needsModifier":
        return t("settings.miniSwitcher.errorModifier");
      case "app":
        return "shortcutId" in conflict
          ? t("settings.miniSwitcher.errorApp", {
              name: t(getShortcut(conflict.shortcutId).labelKey),
            })
          : t("settings.miniSwitcher.errorApp", { name: conflict.hotkey });
      case "reserved":
        return t("settings.miniSwitcher.errorReserved");
      case "inUse":
        return t("settings.miniSwitcher.errorInUse");
    }
  };

  const save = async (hotkey: string | null) => {
    setError(null);
    if (hotkey) {
      const conflict = findHotkeyConflict(hotkey);
      if (conflict) {
        setError(describe(conflict));
        return;
      }
    }
    setSaving(true);
    try {
      const saved = await quickSwitchApi.setHotkey(hotkey);
      setDraft(saved ?? undefined);
      onSaved(saved ?? undefined);
    } catch (e) {
      const conflict = parseBackendConflict(e);
      setError(conflict ? describe(conflict) : extractErrorMessage(e));
      setDraft(value);
    } finally {
      setSaving(false);
    }
  };

  const onKeyDown = (event: React.KeyboardEvent<HTMLButtonElement>) => {
    if (!recording) return;
    event.preventDefault();
    event.stopPropagation();
    if (event.key === "Escape") {
      setRecording(false);
      setDraft(value);
      return;
    }
    const accelerator = eventToAccelerator(event.nativeEvent);
    if (!accelerator) return; // only modifiers so far
    setRecording(false);
    setDraft(accelerator);
    void save(accelerator);
  };

  return (
    <section className="space-y-3" data-settings-anchor="miniSwitcherHotkey">
      <div className="flex items-center gap-2 pb-2 border-b border-border/40">
        <Keyboard className="h-4 w-4 text-primary" />
        <h3 className="text-sm font-medium">
          {t("settings.miniSwitcher.title")}
        </h3>
      </div>
      <p className="text-xs text-muted-foreground">
        {t("settings.miniSwitcher.description")}
      </p>
      <div className="flex flex-wrap items-center gap-2">
        <Button
          type="button"
          variant="outline"
          size="sm"
          className="min-w-[180px] font-mono"
          aria-label={t("settings.miniSwitcher.record")}
          data-testid="mini-switcher-hotkey"
          onClick={() => {
            setError(null);
            setRecording(true);
          }}
          onBlur={() => setRecording(false)}
          onKeyDown={onKeyDown}
          disabled={saving}
        >
          {recording
            ? t("settings.miniSwitcher.recording")
            : (draft ?? t("settings.miniSwitcher.none"))}
        </Button>
        {value && (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            onClick={() => void save(null)}
            disabled={saving}
          >
            {t("settings.miniSwitcher.clear")}
          </Button>
        )}
        <Button
          type="button"
          variant="ghost"
          size="sm"
          onClick={() =>
            void quickSwitchApi
              .showWindow()
              .catch((e) => setError(extractErrorMessage(e)))
          }
        >
          {t("settings.miniSwitcher.open")}
        </Button>
      </div>
      {error && (
        <p className="text-xs text-destructive" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}
