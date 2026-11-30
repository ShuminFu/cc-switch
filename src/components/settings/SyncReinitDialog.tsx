import { useTranslation } from "react-i18next";
import { AlertTriangle } from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import type { SyncReinitReason } from "@/lib/syncConflict";

interface SyncReinitDialogProps {
  open: boolean;
  reason?: SyncReinitReason;
  busy?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}

/**
 * Explicit "re-initialise remote" (CCS-403/CCS-404). Shown when the local
 * passphrase does not unlock the remote, or the remote is unencrypted while
 * a passphrase is set. Names the consequences before anything is re-keyed.
 */
export function SyncReinitDialog({
  open,
  reason,
  busy = false,
  onConfirm,
  onCancel,
}: SyncReinitDialogProps) {
  const { t } = useTranslation();
  const cause =
    reason === "sync.remote_unencrypted"
      ? t("settings.syncReinit.causeUnencrypted")
      : t("settings.syncReinit.causeMismatch");

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next) onCancel();
      }}
    >
      <DialogContent className="max-w-md" zIndex="alert">
        <DialogHeader className="space-y-3 border-b-0 bg-transparent pb-0">
          <DialogTitle className="flex items-center gap-2 text-lg font-semibold">
            <AlertTriangle
              className="h-5 w-5 text-amber-500"
              aria-hidden="true"
            />
            {t("settings.syncReinit.title")}
          </DialogTitle>
          <DialogDescription asChild>
            <div className="space-y-2 text-sm leading-relaxed">
              <p>{cause}</p>
              <p>{t("settings.syncReinit.consequencesIntro")}</p>
              <ul className="list-disc space-y-1 pl-5">
                <li>{t("settings.syncReinit.consequenceReplace")}</li>
                <li>{t("settings.syncReinit.consequenceDevices")}</li>
                <li>{t("settings.syncReinit.consequenceHistory")}</li>
              </ul>
            </div>
          </DialogDescription>
        </DialogHeader>
        <DialogFooter className="flex gap-2 border-t-0 bg-transparent pt-2 sm:justify-end">
          <Button variant="outline" onClick={onCancel} disabled={busy}>
            {t("common.cancel")}
          </Button>
          <Button variant="destructive" onClick={onConfirm} disabled={busy}>
            {t("settings.syncReinit.confirm")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
