import type { TFunction } from "i18next";
import type { WebDavSyncResult } from "@/lib/api/settings";

export type SyncProviderKey = "webdavSync" | "s3Sync";

export interface SyncResultToast {
  level: "success" | "warning";
  message: string;
}

/**
 * Picks the toast for a finished cloud download. The backend still reports
 * success when the restored data could not be written to the live app
 * configs, but attaches a `warning`; that case must not read as a clean restore.
 */
export function describeDownloadResult(
  result: WebDavSyncResult | undefined,
  provider: SyncProviderKey,
  t: TFunction,
): SyncResultToast {
  const warning = result?.warning;
  if (typeof warning === "string" && warning.trim() !== "") {
    return {
      level: "warning",
      message: t(`settings.${provider}.downloadPartialSuccess`, { warning }),
    };
  }
  return {
    level: "success",
    message: t(`settings.${provider}.downloadSuccess`),
  };
}
