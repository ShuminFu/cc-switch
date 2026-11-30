import { invoke } from "@tauri-apps/api/core";

/**
 * Raw wrapper for the `log_frontend_error` command. Best effort: never throws
 * and swallows the command's own failure (e.g. outside Tauri in tests).
 * Use `logger.error` / `reportError` from `@/lib/log` instead of calling this.
 */
export function logFrontendError(message: string, context: string): void {
  try {
    void invoke("log_frontend_error", { message, context }).catch(() => {});
  } catch {
    // Not running inside Tauri (tests / plain browser).
  }
}
