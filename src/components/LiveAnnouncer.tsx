import { useEffect, useState } from "react";
import { subscribeAnnouncements } from "@/lib/announce";

/** Clears the region before writing so repeated messages are re-read. */
const RESET_MS = 50;

/**
 * Visually hidden ARIA live regions for `announce()` (CCS-733): provider
 * and app switches, proxy state changes.
 */
export function LiveAnnouncer() {
  const [polite, setPolite] = useState("");
  const [assertive, setAssertive] = useState("");

  useEffect(() => {
    const timers = new Set<ReturnType<typeof setTimeout>>();
    const unsubscribe = subscribeAnnouncements((message, politeness) => {
      const set = politeness === "assertive" ? setAssertive : setPolite;
      set("");
      const timer = setTimeout(() => {
        timers.delete(timer);
        set(message);
      }, RESET_MS);
      timers.add(timer);
    });
    return () => {
      unsubscribe();
      timers.forEach(clearTimeout);
    };
  }, []);

  return (
    <>
      <div
        className="sr-only"
        role="status"
        aria-live="polite"
        aria-atomic="true"
        data-testid="live-region-polite"
      >
        {polite}
      </div>
      <div
        className="sr-only"
        role="alert"
        aria-live="assertive"
        aria-atomic="true"
        data-testid="live-region-assertive"
      >
        {assertive}
      </div>
    </>
  );
}
