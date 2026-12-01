import React, {
  createContext,
  useContext,
  useEffect,
  useMemo,
  useState,
} from "react";
import { LazyMotion, MotionConfig } from "framer-motion";
import { systemApi } from "@/lib/api/system";
import { accentTokens } from "@/lib/theme/accent";

type Theme = "light" | "dark" | "system";

/** CCS-1102: the animation features load in their own chunk. */
const loadMotionFeatures = () =>
  import("@/lib/theme/motionFeatures").then((mod) => mod.default);

/** List / header density (CCS-731). */
export type Density = "comfortable" | "compact";

const DENSITY_STORAGE_KEY = "cc-switch-density";
const APPEARANCE_STORAGE_KEY = "cc-switch-appearance";

/** Font size scale applied to the root font size (CCS-732). */
export const FONT_SCALES = [0.875, 1, 1.125, 1.25] as const;
export type FontScale = (typeof FONT_SCALES)[number];

/** "system" follows prefers-reduced-motion (CCS-732). */
export type ReducedMotion = "system" | "always" | "never";

export interface AppearancePrefs {
  /** Hex accent colour; null keeps the theme's primary colour. */
  accent: string | null;
  highContrast: boolean;
  fontScale: FontScale;
  reducedMotion: ReducedMotion;
}

export const DEFAULT_APPEARANCE_PREFS: AppearancePrefs = {
  accent: null,
  highContrast: false,
  fontScale: 1,
  reducedMotion: "system",
};

const readAppearance = (): AppearancePrefs => {
  try {
    const raw = readStored(APPEARANCE_STORAGE_KEY);
    if (!raw) return DEFAULT_APPEARANCE_PREFS;
    const parsed = JSON.parse(raw) as Partial<AppearancePrefs>;
    return {
      accent:
        typeof parsed.accent === "string" && accentTokens(parsed.accent)
          ? parsed.accent
          : null,
      highContrast: parsed.highContrast === true,
      fontScale: FONT_SCALES.includes(parsed.fontScale as FontScale)
        ? (parsed.fontScale as FontScale)
        : 1,
      reducedMotion:
        parsed.reducedMotion === "always" || parsed.reducedMotion === "never"
          ? parsed.reducedMotion
          : "system",
    };
  } catch {
    return DEFAULT_APPEARANCE_PREFS;
  }
};

const ACCENT_PROPERTIES = ["--primary", "--ring", "--primary-foreground"];

/** Applies accent, contrast, font scale and motion to <html>. */
export function applyAppearance(root: HTMLElement, prefs: AppearancePrefs) {
  root.classList.toggle("high-contrast", prefs.highContrast);
  // The high-contrast palette has its own primary; an accent would undo it.
  const tokens =
    prefs.accent && !prefs.highContrast ? accentTokens(prefs.accent) : null;
  if (tokens) {
    root.style.setProperty("--primary", tokens.primary);
    root.style.setProperty("--ring", tokens.primary);
    root.style.setProperty("--primary-foreground", tokens.primaryForeground);
  } else {
    ACCENT_PROPERTIES.forEach((p) => root.style.removeProperty(p));
  }
  root.style.fontSize =
    prefs.fontScale === 1 ? "" : `${prefs.fontScale * 100}%`;
  root.dataset.reducedMotion = prefs.reducedMotion;
}

const readStored = (key: string): string | null => {
  try {
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
};

const writeStored = (key: string, value: string) => {
  try {
    window.localStorage.setItem(key, value);
  } catch {
    // Storage unavailable (private mode); the preference is session-only.
  }
};

interface ThemeProviderProps {
  children: React.ReactNode;
  defaultTheme?: Theme;
  storageKey?: string;
}

interface ThemeContextValue {
  theme: Theme;
  setTheme: (theme: Theme) => void;
  density: Density;
  setDensity: (density: Density) => void;
  appearance: AppearancePrefs;
  setAppearance: (update: Partial<AppearancePrefs>) => void;
}

const ThemeProviderContext = createContext<ThemeContextValue | undefined>(
  undefined,
);

export function ThemeProvider({
  children,
  defaultTheme = "system",
  storageKey = "cc-switch-theme",
}: ThemeProviderProps) {
  const getInitialTheme = () => {
    if (typeof window === "undefined") {
      return defaultTheme;
    }

    const stored = window.localStorage.getItem(storageKey) as Theme | null;
    if (stored === "light" || stored === "dark" || stored === "system") {
      return stored;
    }

    return defaultTheme;
  };

  const [theme, setThemeState] = useState<Theme>(getInitialTheme);
  const [density, setDensity] = useState<Density>(() =>
    typeof window !== "undefined" &&
    readStored(DENSITY_STORAGE_KEY) === "compact"
      ? "compact"
      : "comfortable",
  );

  const [appearance, setAppearanceState] = useState<AppearancePrefs>(() =>
    typeof window === "undefined" ? DEFAULT_APPEARANCE_PREFS : readAppearance(),
  );

  useEffect(() => {
    if (typeof window === "undefined") return;
    writeStored(APPEARANCE_STORAGE_KEY, JSON.stringify(appearance));
    applyAppearance(window.document.documentElement, appearance);
  }, [appearance]);

  useEffect(() => {
    if (typeof window === "undefined") return;
    writeStored(DENSITY_STORAGE_KEY, density);
    window.document.documentElement.dataset.density = density;
  }, [density]);

  useEffect(() => {
    if (typeof window === "undefined") {
      return;
    }

    window.localStorage.setItem(storageKey, theme);
  }, [theme, storageKey]);

  useEffect(() => {
    if (typeof window === "undefined") {
      return;
    }

    const root = window.document.documentElement;
    root.classList.remove("light", "dark");

    if (theme === "system") {
      const isDark =
        typeof window.matchMedia === "function" &&
        window.matchMedia("(prefers-color-scheme: dark)").matches;
      root.classList.add(isDark ? "dark" : "light");
      return;
    }

    root.classList.add(theme);
  }, [theme]);

  useEffect(() => {
    if (
      typeof window === "undefined" ||
      typeof window.matchMedia !== "function"
    ) {
      return;
    }

    const mediaQuery = window.matchMedia("(prefers-color-scheme: dark)");
    const handleChange = () => {
      if (theme !== "system") {
        return;
      }

      const root = window.document.documentElement;
      root.classList.toggle("dark", mediaQuery.matches);
      root.classList.toggle("light", !mediaQuery.matches);
    };

    if (theme === "system") {
      handleChange();
    }

    mediaQuery.addEventListener("change", handleChange);
    return () => mediaQuery.removeEventListener("change", handleChange);
  }, [theme]);

  // Sync native window theme (Windows/macOS title bar)
  useEffect(() => {
    if (typeof window === "undefined") {
      return;
    }

    let isCancelled = false;

    const updateNativeTheme = async (nativeTheme: string) => {
      if (isCancelled) return;
      try {
        await systemApi.setWindowTheme(nativeTheme);
      } catch (e) {
        // Ignore errors (e.g., when not running in Tauri)
        console.debug("Failed to set native window theme:", e);
      }
    };

    // When "system", pass "system" so Tauri uses None (follows OS theme natively).
    // This keeps the WebView's prefers-color-scheme in sync with the real OS theme,
    // allowing effect #3's media query listener to fire on system theme changes.
    if (theme === "system") {
      updateNativeTheme("system");
    } else {
      updateNativeTheme(theme);
    }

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
      density,
      setDensity,
      appearance,
      setAppearance: (update: Partial<AppearancePrefs>) =>
        setAppearanceState((prev) => ({ ...prev, ...update })),
    }),
    [theme, density, appearance],
  );

  return (
    <ThemeProviderContext.Provider value={value}>
      {/* CCS-1102: only the fade/slide feature set (no layout projection or
          drag), loaded after the first render; components use `m.*`, and
          `strict` throws on a stray full `motion.*` component. */}
      <LazyMotion features={loadMotionFeatures} strict>
        <MotionConfig
          reducedMotion={
            appearance.reducedMotion === "system"
              ? "user"
              : appearance.reducedMotion
          }
        >
          {children}
        </MotionConfig>
      </LazyMotion>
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

const DEFAULT_APPEARANCE: ThemeContextValue = {
  theme: "system",
  setTheme: () => {},
  density: "comfortable",
  setDensity: () => {},
  appearance: DEFAULT_APPEARANCE_PREFS,
  setAppearance: () => {},
};

/**
 * Appearance preferences without requiring a provider (falls back to the
 * defaults), for shell components that also render in isolation.
 */
export function useAppearance(): ThemeContextValue {
  return useContext(ThemeProviderContext) ?? DEFAULT_APPEARANCE;
}
