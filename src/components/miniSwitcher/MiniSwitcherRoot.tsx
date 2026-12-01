/**
 * Root of the mini switcher window (CCS-1032/1033): an error boundary and a
 * toaster around the switcher, and the language and theme followed from
 * the main window. The mini window is persistent and shares localStorage
 * with the main window, so a change there arrives as a `storage` event.
 */
import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { ErrorBoundary } from "@/components/ErrorBoundary";
import { useTheme } from "@/components/theme-provider";
import { Toaster } from "@/components/ui/sonner";
import { matchLanguage } from "@/i18n/languages";
import { logError } from "@/lib/log";
import { MiniSwitcher } from "./MiniSwitcher";

export const LANGUAGE_STORAGE_KEY = "language";
export const THEME_STORAGE_KEY = "cc-switch-theme";

/** Applies language and theme changes made in another window. */
export function useCrossWindowPreferences() {
  const { i18n } = useTranslation();
  const { setTheme } = useTheme();

  useEffect(() => {
    const onStorage = (event: StorageEvent) => {
      if (event.key === LANGUAGE_STORAGE_KEY) {
        const language = matchLanguage(event.newValue);
        if (language && language !== i18n.language) {
          // The feature copy follows (featureLocales, CCS-1034).
          i18n
            .changeLanguage(language)
            .catch((e: unknown) =>
              logError("[MiniSwitcher] language change failed", e),
            );
        }
      } else if (event.key === THEME_STORAGE_KEY) {
        const theme = event.newValue;
        if (theme === "light" || theme === "dark" || theme === "system") {
          setTheme(theme);
        }
      }
    };
    window.addEventListener("storage", onStorage);
    return () => window.removeEventListener("storage", onStorage);
  }, [i18n, setTheme]);
}

export function MiniSwitcherRoot() {
  useCrossWindowPreferences();
  return (
    <>
      <ErrorBoundary scope="app" name="mini-switcher">
        <MiniSwitcher />
      </ErrorBoundary>
      <Toaster />
    </>
  );
}

export default MiniSwitcherRoot;
