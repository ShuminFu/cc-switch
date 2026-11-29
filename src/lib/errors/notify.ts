import { toast, type ExternalToast } from "sonner";
import i18n from "i18next";
import { extractErrorMessage } from "@/utils/errorUtils";

/** Errors and warnings must stay on screen long enough to be read (UX-02). */
export const ERROR_TOAST_DURATION_MS = 6000;

let installed = false;

/**
 * Give error / warning toasts a longer default duration and a close button.
 *
 * The global Toaster uses a 2 s duration, which suits success messages but
 * makes most error messages unreadable. Individual calls can still override
 * these defaults by passing their own options.
 */
export function installToastDefaults(): void {
  if (installed) return;
  installed = true;
  const withDefaults =
    (fn: typeof toast.error) =>
    (message: Parameters<typeof toast.error>[0], data?: ExternalToast) =>
      fn(message, {
        duration: ERROR_TOAST_DURATION_MS,
        closeButton: true,
        ...data,
      });
  toast.error = withDefaults(toast.error.bind(toast));
  toast.warning = withDefaults(toast.warning.bind(toast));
}

/**
 * Show an error toast that always includes the backend's message (UX-01).
 *
 * Tauri `invoke` rejects with a plain string, so `error.message` is usually
 * undefined; `extractErrorMessage` handles strings, Error objects and
 * `{ message | error | detail | payload }` shapes. A Copy action makes the
 * detail easy to paste into a bug report.
 */
export function notifyError(
  title: string,
  error: unknown,
  opts: ExternalToast = {},
): string | number {
  const detail =
    extractErrorMessage(error) ||
    i18n.t("common.unknown", { defaultValue: "Unknown error" });
  return toast.error(title, {
    description: detail,
    duration: ERROR_TOAST_DURATION_MS,
    closeButton: true,
    action: {
      label: i18n.t("common.copy", { defaultValue: "Copy" }),
      onClick: () => {
        navigator.clipboard?.writeText(detail).catch(() => undefined);
      },
    },
    ...opts,
  });
}
