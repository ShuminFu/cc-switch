import { useEffect } from "react";
import { extractErrorCode } from "@/utils/errorUtils";

/**
 * A Gemini switch stops with `gemini.settings.invalid` when
 * `~/.gemini/settings.json` cannot be parsed (CCS-411). Instead of a toast the
 * user gets the "fix or reset" dialog (GeminiSettingsRepairDialog), which is
 * opened through this event so the mutation layer does not render UI.
 */
export const GEMINI_SETTINGS_INVALID_CODE = "gemini.settings.invalid";

const EVENT_NAME = "cc-switch:gemini-settings-invalid";

export const isGeminiSettingsInvalidError = (error: unknown): boolean =>
  extractErrorCode(error) === GEMINI_SETTINGS_INVALID_CODE;

/** Asks the mounted repair dialog to open. Returns false when none listens. */
export function requestGeminiSettingsRepair(): boolean {
  if (typeof window === "undefined") return false;
  const event = new CustomEvent(EVENT_NAME, { cancelable: true });
  // A listener calls preventDefault() to signal that it handled the request.
  return !window.dispatchEvent(event);
}

/** Subscribes the repair dialog to open requests. */
export function useGeminiSettingsRepairRequests(onRequest: () => void): void {
  useEffect(() => {
    const listener = (event: Event) => {
      event.preventDefault();
      onRequest();
    };
    window.addEventListener(EVENT_NAME, listener);
    return () => window.removeEventListener(EVENT_NAME, listener);
  }, [onRequest]);
}
