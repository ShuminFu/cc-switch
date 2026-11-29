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

interface SyncConflictDialogProps {
  open: boolean;
  /** Backend message (marker already stripped), shown as detail. */
  detail?: string;
  busy?: boolean;
  onDownloadRemote: () => void;
  onOverwriteRemote: () => void;
  onCancel: () => void;
}

/**
 * Shown when an upload was refused because the remote snapshot changed on
 * another device (CCS-302).
 */
export function SyncConflictDialog({
  open,
  detail,
  busy = false,
  onDownloadRemote,
  onOverwriteRemote,
  onCancel,
}: SyncConflictDialogProps) {
  const { t } = useTranslation();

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
            {t("settings.syncConflict.title")}
          </DialogTitle>
          <DialogDescription asChild>
            <div className="space-y-2 text-sm leading-relaxed">
              <p>{t("settings.syncConflict.description")}</p>
              {detail ? (
                <p className="text-xs text-muted-foreground break-words whitespace-pre-wrap">
                  {detail}
                </p>
              ) : null}
            </div>
          </DialogDescription>
        </DialogHeader>
        <DialogFooter className="flex gap-2 border-t-0 bg-transparent pt-2 sm:justify-end">
          <Button variant="outline" onClick={onCancel} disabled={busy}>
            {t("common.cancel")}
          </Button>
          <Button
            variant="destructive"
            onClick={onOverwriteRemote}
            disabled={busy}
          >
            {t("settings.syncConflict.overwriteRemote")}
          </Button>
          <Button onClick={onDownloadRemote} disabled={busy}>
            {t("settings.syncConflict.downloadRemote")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
