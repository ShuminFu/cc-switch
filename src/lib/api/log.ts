import { invoke } from "@tauri-apps/api/core";

function describe(error: unknown): string {
  if (error instanceof Error) {
    return error.stack ? `${error.message}\n${error.stack}` : error.message;
  }
  if (typeof error === "string") return error;
  try {
    return JSON.stringify(error);
  } catch {
    return String(error);
  }
}

/**
 * FIX-15: report an error to the console and the backend log (best effort;
 * never throws).
 */
export function reportError(error: unknown, context = "frontend"): void {
  console.error(`[${context}]`, error);
  try {
    void invoke("log_frontend_error", {
      message: describe(error),
      context,
    }).catch(() => {});
  } catch {
    // Not running inside Tauri (tests / plain browser).
  }
}
