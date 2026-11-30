import React, {
  createContext,
  useContext,
  useEffect,
  useMemo,
  useState,
} from "react";
import { commands } from "@/types/generated/commands";
import {
  BASE_BACKGROUND,
  THEME_TOKENS,
  themeVariables,
} from "@/lib/theme/highContrast";

type Theme = "light" | "dark" | "system";

interface ThemeProviderProps {
  children: React.ReactNode;
  defaultTheme?: Theme;
  storageKey?: string;
}

interface ThemeContextValue {
  theme: Theme;
  setTheme: (theme: Theme) => void;
  /** UX-10: high-contrast palette (7:1 text contrast). */
  highContrast: boolean;
  setHighContrast: (on: boolean) => void;
  /** UX-10: accent colour as `#rrggbb`, or null for the default blue. */
  accent: string | null;
  setAccent: (accent: string | null) => void;
}

const ThemeProviderContext = createContext<ThemeContextValue | undefined>(
  undefined,
);

export const HIGH_CONTRAST_STORAGE_KEY = "cc-switch-high-contrast";
export const ACCENT_STORAGE_KEY = "cc-switch-accent";

const readStorage = (key: string): string | null => {
  try {
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
};

const writeStorage = (key: string, value: string | null) => {
  try {
    if (value === null) window.localStorage.removeItem(key);
    else window.localStorage.setItem(key, value);
  } catch {
    // Storage may be unavailable; the choice still applies for this session.
  }
};

const prefersDark = () =>
  typeof window !== "undefined" &&
  typeof window.matchMedia === "function" &&
  window.matchMedia("(prefers-color-scheme: dark)").matches;

export function ThemeProvider({
  children,
  defaultTheme = "system",
  storageKey = "cc-switch-theme",
}: ThemeProviderProps) {
  const getInitialTheme = () => {
    if (typeof window === "undefined") {
      return defaultTheme;
    }

    const stored = readStorage(storageKey) as Theme | null;
    if (stored === "light" || stored === "dark" || stored === "system") {
      return stored;
    }

    return defaultTheme;
  };

  const [theme, setThemeState] = useState<Theme>(getInitialTheme);
  const [highContrast, setHighContrastState] = useState<boolean>(
    () => readStorage(HIGH_CONTRAST_STORAGE_KEY) === "1",
  );
  const [accent, setAccentState] = useState<string | null>(() => {
    const stored = readStorage(ACCENT_STORAGE_KEY);
    return stored && /^#[0-9a-f]{6}$/i.test(stored) ? stored : null;
  });
  const [systemDark, setSystemDark] = useState<boolean>(prefersDark);
  const dark = theme === "dark" || (theme === "system" && systemDark);

  useEffect(() => {
    if (typeof window === "undefined") {
      return;
    }

    writeStorage(storageKey, theme);
  }, [theme, storageKey]);

  useEffect(() => {
    if (typeof window === "undefined") {
      return;
    }

    const root = window.document.documentElement;
    root.classList.remove("light", "dark");
    root.classList.add(dark ? "dark" : "light");
  }, [dark]);

  useEffect(() => {
    if (
      typeof window === "undefined" ||
      typeof window.matchMedia !== "function"
    ) {
      return;
    }

    const mediaQuery = window.matchMedia("(prefers-color-scheme: dark)");
    const handleChange = () => setSystemDark(mediaQuery.matches);
    handleChange();
    mediaQuery.addEventListener("change", handleChange);
    return () => mediaQuery.removeEventListener("change", handleChange);
  }, [theme]);

  // UX-10: high-contrast palette and accent colour as CSS variables.
  useEffect(() => {
    if (typeof window === "undefined") {
      return;
    }
    const root = window.document.documentElement;
    root.classList.toggle("high-contrast", highContrast);
    const vars = themeVariables({
      dark,
      highContrast,
      accent,
      baseBackground: dark ? BASE_BACKGROUND.dark : BASE_BACKGROUND.light,
    });
    for (const token of THEME_TOKENS) {
      const value = vars[token];
      if (value) root.style.setProperty(`--${token}`, value);
      else root.style.removeProperty(`--${token}`);
    }
  }, [dark, highContrast, accent]);

  // Sync native window theme (Windows/macOS title bar)
  useEffect(() => {
    if (typeof window === "undefined") {
      return;
    }

    let isCancelled = false;

    const updateNativeTheme = async (nativeTheme: string) => {
      if (isCancelled) return;
      try {
        await commands.setWindowTheme({ theme: nativeTheme });
      } catch (e) {
        // Ignore errors (e.g., when not running in Tauri)
        console.debug("Failed to set native window theme:", e);
      }
    };

    // When "system", pass "system" so Tauri uses None (follows OS theme natively).
    // This keeps the WebView's prefers-color-scheme in sync with the real OS theme,
    // allowing the media query listener above to fire on system theme changes.
    updateNativeTheme(theme);

    return () => {
      isCancelled = true;
    };
  }, [theme]);

  const value = useMemo<ThemeContextValue>(
    () => ({
      theme,
      setTheme: (nextTheme: Theme) => {
        if (nextTheme === theme) return;
        setThemeState(nextTheme);
      },
      highContrast,
      setHighContrast: (on: boolean) => {
        writeStorage(HIGH_CONTRAST_STORAGE_KEY, on ? "1" : null);
        setHighContrastState(on);
      },
      accent,
      setAccent: (next: string | null) => {
        const valid = next && /^#[0-9a-f]{6}$/i.test(next) ? next : null;
        writeStorage(ACCENT_STORAGE_KEY, valid);
        setAccentState(valid);
      },
    }),
    [theme, highContrast, accent],
  );

  return (
    <ThemeProviderContext.Provider value={value}>
      {children}
    </ThemeProviderContext.Provider>
  );
}

export function useTheme() {
  const context = useContext(ThemeProviderContext);
  if (context === undefined) {
    throw new Error("useTheme must be used within a ThemeProvider");
  }
  return context;
}
