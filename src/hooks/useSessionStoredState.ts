import { useCallback, useEffect, useState } from "react";

/**
 * `useState` that survives the component unmounting (navigating away and
 * back) for the rest of the app session, via `sessionStorage`. Invalid or
 * unreadable stored values fall back to `initial`; storage failures are
 * ignored, so the state always works in memory.
 */
export function useSessionStoredState<T>(
  key: string,
  initial: T,
  isValid: (value: unknown) => value is T,
) {
  const [value, setValue] = useState<T>(() => {
    try {
      const raw = window.sessionStorage.getItem(key);
      if (raw == null) return initial;
      const parsed: unknown = JSON.parse(raw);
      return isValid(parsed) ? parsed : initial;
    } catch {
      return initial;
    }
  });

  useEffect(() => {
    try {
      if (value === undefined) window.sessionStorage.removeItem(key);
      else window.sessionStorage.setItem(key, JSON.stringify(value));
    } catch {
      // storage unavailable: keep the in-memory value
    }
  }, [key, value]);

  const set = useCallback((next: T | ((prev: T) => T)) => setValue(next), []);
  return [value, set] as const;
}
