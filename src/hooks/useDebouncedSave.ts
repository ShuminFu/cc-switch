import { useCallback, useEffect, useRef } from "react";

/**
 * UX-08: debounce a save triggered by user edits (e.g. typing a directory
 * path), and never lose a pending one — `flush()` runs it immediately
 * (on tab switch / close) and unmounting flushes too.
 *
 * `save` is read through a ref when the timer fires, so it sees the state of
 * the latest render rather than the one that scheduled it.
 */
export function useDebouncedSave(
  save: () => Promise<unknown> | void,
  delayMs = 800,
) {
  const saveRef = useRef(save);
  saveRef.current = save;
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);

  const run = useCallback(() => {
    timer.current = null;
    void saveRef.current();
  }, []);

  const schedule = useCallback(() => {
    if (timer.current) clearTimeout(timer.current);
    timer.current = setTimeout(run, delayMs);
  }, [delayMs, run]);

  const flush = useCallback(() => {
    if (!timer.current) return;
    clearTimeout(timer.current);
    run();
  }, [run]);

  useEffect(() => () => flush(), [flush]);

  return { schedule, flush, isPending: () => timer.current !== null };
}
