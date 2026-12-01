import { useCallback, useEffect, useRef, useState } from "react";
import { extractErrorMessage } from "@/utils/errorUtils";

export type AutoSaveStatus = "idle" | "pending" | "saving" | "saved" | "error";

/** Returned by a save to say "nothing to save" (unchanged or invalid input). */
export const SKIP_SAVE = Symbol("skip-save");

/**
 * UX-08: auto-save for settings forms without a Save button.
 *
 * - `schedule()` debounces a save after an edit; `commit()` saves at once
 *   (blur / Enter, for settings that should not be saved mid-typing).
 * - A pending save is flushed when the form unmounts (tab switch, closing
 *   the dialog or collapsing its section).
 * - `save` is read through a ref, so it sees the latest render's values. It
 *   returns `SKIP_SAVE` when the input is invalid or unchanged — validation
 *   errors block the save — and throws when the save fails.
 * - `status` drives `<AutoSaveStatus>`.
 */
export function useAutoSave(
  save: () => Promise<unknown> | unknown,
  delayMs = 800,
) {
  const [status, setStatus] = useState<AutoSaveStatus>("idle");
  const [error, setError] = useState<string | null>(null);
  const saveRef = useRef(save);
  saveRef.current = save;
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);

  const run = useCallback(async () => {
    timer.current = null;
    setStatus("saving");
    try {
      const result = await saveRef.current();
      setStatus(result === SKIP_SAVE ? "idle" : "saved");
      setError(null);
    } catch (e) {
      setStatus("error");
      setError(extractErrorMessage(e) || String(e));
    }
  }, []);

  const cancel = useCallback(() => {
    if (timer.current) clearTimeout(timer.current);
    timer.current = null;
    setStatus((s) => (s === "pending" ? "idle" : s));
  }, []);

  const schedule = useCallback(() => {
    if (timer.current) clearTimeout(timer.current);
    setStatus("pending");
    timer.current = setTimeout(() => void run(), delayMs);
  }, [delayMs, run]);

  const commit = useCallback(() => {
    if (timer.current) clearTimeout(timer.current);
    return run();
  }, [run]);

  const flush = useCallback(() => {
    if (!timer.current) return;
    clearTimeout(timer.current);
    void run();
  }, [run]);

  useEffect(() => () => flush(), [flush]);

  return { status, error, schedule, commit, flush, cancel };
}
