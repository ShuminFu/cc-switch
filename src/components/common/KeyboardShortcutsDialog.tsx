import { lazy, Suspense, useState } from "react";
import { useTranslation } from "react-i18next";
import { useShortcut } from "@/lib/shortcuts";

const LazyKeyboardShortcutsList = lazy(() =>
  import("./KeyboardShortcutsList").then((module) => ({
    default: module.KeyboardShortcutsList,
  })),
);

/**
 * "?" opens the list of registered keyboard shortcuts (FE-UI-38). Only the
 * shortcut lives in the startup bundle; the list loads on first use
 * (CCS-094).
 */
export function KeyboardShortcutsDialog() {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [loaded, setLoaded] = useState(false);

  useShortcut(
    {
      id: "shell.shortcuts",
      keys: "shift+?",
      label: t("shortcuts.show", { defaultValue: "Show keyboard shortcuts" }),
      // The help overlay changes nothing behind an open panel.
      allowInPanels: true,
    },
    () => {
      setLoaded(true);
      setOpen((value) => !value);
    },
  );

  if (!loaded) return null;
  return (
    <Suspense fallback={null}>
      <LazyKeyboardShortcutsList open={open} setOpen={setOpen} />
    </Suspense>
  );
}
