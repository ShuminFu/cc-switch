import { toast } from "sonner";
import i18n from "i18next";
import { settingsApi } from "@/lib/api";
import { reportError } from "@/lib/api/log";

/**
 * FIX-15: open a URL in the system browser. A failure (no browser, blocked
 * scheme, ...) shows a localized toast and goes to the backend log instead of
 * becoming an unhandled rejection. Never throws.
 */
export async function openLink(url: string): Promise<void> {
  try {
    await settingsApi.openExternal(url);
  } catch (error) {
    reportError(error, "openLink");
    toast.error(i18n.t("notifications.openLinkFailed"));
  }
}
