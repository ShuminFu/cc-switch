/**
 * AX-01 / AX-02: per-device display preferences (motion and interface
 * zoom), kept in localStorage like the theme. The provider that applies them
 * is `@/components/DisplayPrefsProvider`.
 */

/** `system` follows the OS "reduce motion" setting. */
export type MotionPreference = "system" | "reduce" | "full";

export const MOTION_STORAGE_KEY = "cc-switch-motion";
export const ZOOM_STORAGE_KEY = "cc-switch-ui-zoom";

/** Interface scale: 90 % – 150 % in 10 % steps. */
export const ZOOM_MIN = 0.9;
export const ZOOM_MAX = 1.5;
export const ZOOM_STEP = 0.1;
export const ZOOM_DEFAULT = 1;
export const ZOOM_LEVELS = [0.9, 1, 1.1, 1.2, 1.3, 1.4, 1.5] as const;

export const REDUCED_MOTION_QUERY = "(prefers-reduced-motion: reduce)";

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

export function isMotionPreference(value: unknown): value is MotionPreference {
  return value === "system" || value === "reduce" || value === "full";
}

export function readMotionPreference(): MotionPreference {
  const stored = readStorage(MOTION_STORAGE_KEY);
  return isMotionPreference(stored) ? stored : "system";
}

export function writeMotionPreference(pref: MotionPreference) {
  writeStorage(MOTION_STORAGE_KEY, pref === "system" ? null : pref);
}

/** Round to a 10 % step inside [ZOOM_MIN, ZOOM_MAX]; junk → 100 %. */
export function clampZoom(value: number): number {
  if (!Number.isFinite(value)) return ZOOM_DEFAULT;
  const stepped = Math.round(value * 10) / 10;
  return Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, stepped));
}

/** The next zoom level up (`+1`) or down (`-1`). */
export function stepZoom(current: number, direction: 1 | -1): number {
  return clampZoom(clampZoom(current) + direction * ZOOM_STEP);
}

export function readZoom(): number {
  const stored = readStorage(ZOOM_STORAGE_KEY);
  return stored === null ? ZOOM_DEFAULT : clampZoom(Number(stored));
}

export function writeZoom(zoom: number) {
  const value = clampZoom(zoom);
  writeStorage(ZOOM_STORAGE_KEY, value === ZOOM_DEFAULT ? null : String(value));
}

export function systemPrefersReducedMotion(): boolean {
  return (
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia(REDUCED_MOTION_QUERY).matches
  );
}

/** Whether motion is reduced for a preference and the OS setting. */
export function isMotionReduced(
  pref: MotionPreference,
  systemReduced: boolean,
): boolean {
  return pref === "reduce" || (pref === "system" && systemReduced);
}

/**
 * Keyboard zoom action for a keydown: Ctrl/Cmd + `=`/`+` (in), `-` (out),
 * `0` (reset). Alt or Shift-only chords are not zoom keys (Shift is allowed
 * because `+` needs it on most layouts).
 */
export function zoomKeyAction(event: {
  key: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
}): "in" | "out" | "reset" | null {
  if (!(event.ctrlKey || event.metaKey) || event.altKey) return null;
  switch (event.key) {
    case "=":
    case "+":
      return "in";
    case "-":
    case "_":
      return "out";
    case "0":
      return "reset";
    default:
      return null;
  }
}
