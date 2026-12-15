import { useState } from "react";
import { Info, KeyRound } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { Button } from "@/components/ui/button";
import { settingsApi } from "@/lib/api/settings";
import { extractErrorMessage } from "@/utils/errorUtils";

/** localStorage key remembering that the device-local notice was dismissed. */
export const DEVICE_LOCAL_NOTICE_KEY =
  "cc-switch:sync-device-local-notice-dismissed";

function readDismissed(): boolean {
  try {
    return localStorage.getItem(DEVICE_LOCAL_NOTICE_KEY) === "1";
  } catch {
    return false;
  }
}

/**
 * One-time notice that device-specific settings do not sync (CCS-024), and
 * the escape hatch that writes keychain-held sync credentials back into
 * settings.json before switching to a build without keychain support.
 */
export function SyncDeviceNotices() {
  const { t } = useTranslation();
  const [dismissed, setDismissed] = useState(readDismissed);
  const [confirming, setConfirming] = useState(false);
  const [exporting, setExporting] = useState(false);

  const dismiss = () => {
    setDismissed(true);
    try {
      localStorage.setItem(DEVICE_LOCAL_NOTICE_KEY, "1");
    } catch {
      // Storage unavailable: the notice comes back next time, which is fine.
    }
  };

  const exportCredentials = async () => {
    setExporting(true);
    try {
      const count = await settingsApi.exportSyncCredentialsToSettingsFile();
      if (count > 0) {
        toast.success(
          t("settings.webdavSync.exportCredentialsDone", { count }),
        );
      } else {
        toast.info(t("settings.webdavSync.exportCredentialsNone"));
      }
      setConfirming(false);
    } catch (error) {
      toast.error(
        t("settings.webdavSync.exportCredentialsFailed", {
          error: extractErrorMessage(error) || String(error),
        }),
      );
    } finally {
      setExporting(false);
    }
  };

  return (
    <div className="space-y-3">
      {!dismissed && (
        <div
          role="note"
          className="flex items-start gap-2 rounded-md border border-blue-500/30 bg-blue-500/5 p-3 text-sm"
        >
          <Info className="mt-0.5 h-4 w-4 shrink-0 text-blue-500" />
          <div className="flex-1 space-y-1">
            <p className="font-medium">
              {t("settings.webdavSync.deviceLocalTitle")}
            </p>
            <p className="text-xs text-muted-foreground">
              {t("settings.webdavSync.deviceLocalBody")}
            </p>
          </div>
          <Button type="button" size="sm" variant="ghost" onClick={dismiss}>
            {t("settings.webdavSync.deviceLocalDismiss")}
          </Button>
        </div>
      )}

      <div className="flex flex-col gap-2 rounded-md border border-border p-3 sm:flex-row sm:items-center">
        <p className="flex-1 text-xs text-muted-foreground">
          {t("settings.webdavSync.exportCredentialsHint")}
        </p>
        <Button
          type="button"
          size="sm"
          variant="outline"
          onClick={() => setConfirming(true)}
        >
          <KeyRound className="mr-1 h-3.5 w-3.5" />
          {t("settings.webdavSync.exportCredentials")}
        </Button>
      </div>

      <ConfirmDialog
        isOpen={confirming}
        title={t("settings.webdavSync.exportCredentialsConfirmTitle")}
        message={t("settings.webdavSync.exportCredentialsConfirmMessage")}
        confirmText={t("settings.webdavSync.exportCredentialsConfirm")}
        pending={exporting}
        onConfirm={() => void exportCredentials()}
        onCancel={() => setConfirming(false)}
      />
    </div>
  );
}
