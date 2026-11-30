/**
 * Screen-reader announcements (CCS-733). `announce()` can be called from
 * anywhere; the single <LiveAnnouncer /> in the app shell renders the
 * message into an ARIA live region.
 */
export type Politeness = "polite" | "assertive";

type Listener = (message: string, politeness: Politeness) => void;

const listeners = new Set<Listener>();

export function announce(message: string, politeness: Politeness = "polite") {
  if (!message) return;
  for (const listener of listeners) listener(message, politeness);
}

export function subscribeAnnouncements(listener: Listener): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}
