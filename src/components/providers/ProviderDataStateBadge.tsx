import { useTranslation } from "react-i18next";
import type { Provider } from "@/types";

/**
 * FIX-21 / FIX-27: flags a provider whose stored row could not be read
 * (read-only, with a repair hint) or whose API key cannot be resolved on this
 * machine. Both markers are computed by the backend on read.
 */
export function ProviderDataStateBadge({ provider }: { provider: Provider }) {
  const { t } = useTranslation();
  const loadError = provider.meta?.loadError;
  if (loadError) {
    return (
      <span
        role="status"
        className="inline-flex items-center rounded-md bg-red-100 px-1.5 py-0.5 text-[10px] font-semibold text-red-700 dark:bg-red-900/40 dark:text-red-300"
        title={t("provider.dataState.corruptHint", { what: loadError })}
      >
        {t("provider.dataState.corrupt")}
      </span>
    );
  }
  if (provider.meta?.keyUnavailable) {
    return (
      <span
        role="status"
        className="inline-flex items-center rounded-md bg-amber-100 px-1.5 py-0.5 text-[10px] font-semibold text-amber-800 dark:bg-amber-900/40 dark:text-amber-300"
        title={t("provider.dataState.keyUnavailableHint")}
      >
        {t("provider.dataState.keyUnavailable")}
      </span>
    );
  }
  return null;
}
