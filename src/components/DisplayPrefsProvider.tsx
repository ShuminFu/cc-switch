import {
  createContext,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import { MotionConfig } from "framer-motion";
import {
  REDUCED_MOTION_QUERY,
  ZOOM_DEFAULT,
  clampZoom,
  isMotionReduced,
  readMotionPreference,
  readZoom,
  stepZoom,
  systemPrefersReducedMotion,
  writeMotionPreference,
  writeZoom,
  zoomKeyAction,
  type MotionPreference,
} from "@/lib/displayPrefs";
import { applyUiZoom } from "@/lib/uiZoom";

interface DisplayPrefsValue {
  /** AX-01: in-app override of the OS "reduce motion" setting. */
  motion: MotionPreference;
  setMotion: (pref: MotionPreference) => void;
  /** Effective: the override, or the OS setting for `system`. */
  reducedMotion: boolean;
  /** AX-02: interface scale, 0.9 – 1.5. */
  zoom: number;
  setZoom: (zoom: number) => void;
}

const DisplayPrefsContext = createContext<DisplayPrefsValue | null>(null);

/** Class on `<html>` while motion is reduced (see index.css, tailwind). */
export const REDUCE_MOTION_CLASS = "reduce-motion";

/**
 * AX-01 / AX-02: applies the motion preference (framer-motion's
 * `MotionConfig`, plus the `reduce-motion` class that stops CSS animations
 * and transitions) and the interface zoom, with Ctrl/Cmd +, − and 0.
 */
export function DisplayPrefsProvider({ children }: { children: ReactNode }) {
  const [motion, setMotionState] =
    useState<MotionPreference>(readMotionPreference);
  const [systemReduced, setSystemReduced] = useState(
    systemPrefersReducedMotion,
  );
  const [zoom, setZoomState] = useState<number>(readZoom);
  const reducedMotion = isMotionReduced(motion, systemReduced);

  useEffect(() => {
    if (typeof window.matchMedia !== "function") return;
    const query = window.matchMedia(REDUCED_MOTION_QUERY);
    const onChange = () => setSystemReduced(query.matches);
    onChange();
    query.addEventListener?.("change", onChange);
    return () => query.removeEventListener?.("change", onChange);
  }, []);

  useEffect(() => {
    document.documentElement.classList.toggle(
      REDUCE_MOTION_CLASS,
      reducedMotion,
    );
  }, [reducedMotion]);

  useEffect(() => {
    void applyUiZoom(zoom);
  }, [zoom]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const action = zoomKeyAction(event);
      if (!action) return;
      event.preventDefault();
      setZoomState((current) => {
        const next =
          action === "reset"
            ? ZOOM_DEFAULT
            : stepZoom(current, action === "in" ? 1 : -1);
        writeZoom(next);
        return next;
      });
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const value = useMemo<DisplayPrefsValue>(
    () => ({
      motion,
      setMotion: (pref) => {
        writeMotionPreference(pref);
        setMotionState(pref);
      },
      reducedMotion,
      zoom,
      setZoom: (next) => {
        const clamped = clampZoom(next);
        writeZoom(clamped);
        setZoomState(clamped);
      },
    }),
    [motion, reducedMotion, zoom],
  );

  return (
    <DisplayPrefsContext.Provider value={value}>
      <MotionConfig reducedMotion={reducedMotion ? "always" : "never"}>
        {children}
      </MotionConfig>
    </DisplayPrefsContext.Provider>
  );
}

const FALLBACK: DisplayPrefsValue = {
  motion: "system",
  setMotion: () => undefined,
  reducedMotion: false,
  zoom: ZOOM_DEFAULT,
  setZoom: () => undefined,
};

/** Display preferences; defaults outside the provider (isolated tests). */
export function useDisplayPrefs(): DisplayPrefsValue {
  return useContext(DisplayPrefsContext) ?? FALLBACK;
}
