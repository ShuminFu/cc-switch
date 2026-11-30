/**
 * "An update is available" signal from UpdateProvider to the notification
 * hook (CCS-727), as a window event so the hook does not depend on the
 * update context being mounted.
 */
export const UPDATE_AVAILABLE_EVENT = "cc-switch:update-available";

let lastAnnounced: string | null = null;

export function announceUpdateAvailable(version: string): void {
  lastAnnounced = version;
  window.dispatchEvent(
    new CustomEvent<string>(UPDATE_AVAILABLE_EVENT, { detail: version }),
  );
}

/** The last announced version, for listeners that mount afterwards. */
export function lastAnnouncedUpdate(): string | null {
  return lastAnnounced;
}

/** Test helper. */
export function resetUpdateAnnouncement(): void {
  lastAnnounced = null;
}
