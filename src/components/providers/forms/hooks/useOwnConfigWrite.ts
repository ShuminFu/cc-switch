import { useCallback, useRef } from "react";

/**
 * Tracks a config write made by a form hook so its "derive UI state from the
 * config text" effect can tell its own write apart from an external change
 * (CCS-213). Replaces the old `isUpdatingRef = true; …; setTimeout(() =>
 * isUpdatingRef = false, 0)` pattern, which depended on timer ordering.
 *
 * - `markOwnWrite(from, to)` right before writing `to` (derived from `from`).
 * - `isOwnWrite(current)` inside the effect:
 *   - `current === from`: the parent has not propagated the write yet (stale
 *     prop) → skip, keep waiting;
 *   - `current === to`: our own write landed → skip once, stop tracking;
 *   - anything else: an external change → stop tracking, derive normally.
 */
export function useOwnConfigWrite() {
  const pendingRef = useRef<{ from: string; to: string } | null>(null);

  const markOwnWrite = useCallback((from: string, to: string) => {
    pendingRef.current = from === to ? null : { from, to };
  }, []);

  const isOwnWrite = useCallback((current: string) => {
    const pending = pendingRef.current;
    if (!pending) return false;
    if (current === pending.from) return true;
    pendingRef.current = null;
    return current === pending.to;
  }, []);

  return { markOwnWrite, isOwnWrite };
}
