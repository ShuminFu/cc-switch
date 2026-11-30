import { toast } from "sonner";
import i18n from "i18next";
import { redactSecrets } from "@/lib/diagnostics";

/**
 * Global handlers for errors that never reach an error boundary (CCS-526):
 * unhandled promise rejections and uncaught errors in event handlers/timers.
 * Each one is logged and surfaced as a toast instead of failing silently.
 */
let installed = false;

function describe(reason: unknown): string {
  if (reason instanceof Error) return reason.message;
  if (typeof reason === "string") return reason;
  try {
    return JSON.stringify(reason);
  } catch {
    return String(reason);
  }
}

export function reportUnexpectedError(kind: string, reason: unknown) {
  console.error(`[${kind}]`, reason);
  toast.error(i18n.t("errorBoundary.unexpectedError"), {
    description: redactSecrets(describe(reason)).slice(0, 300),
  });
}

export function installGlobalErrorHandlers(target: Window = window) {
  if (installed) return;
  installed = true;
  target.addEventListener("unhandledrejection", (event) => {
    reportUnexpectedError("unhandledrejection", event.reason);
  });
  target.addEventListener("error", (event) => {
    // Resource load errors (img/script) have no `error`; ignore them.
    if (event.error === undefined && !event.message) return;
    reportUnexpectedError("error", event.error ?? event.message);
  });
}

/** Test helper. */
export function resetGlobalErrorHandlersForTest() {
  installed = false;
}
