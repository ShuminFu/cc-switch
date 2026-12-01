/** Restore and delete confirmations of the backup list. */
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";

function ConfirmBackupDialog({
  open,
  title,
  message,
  busy,
  confirmLabel,
  destructive,
  wide,
  children,
  onConfirm,
  onCancel,
}: {
  open: boolean;
  title: string;
  message: string;
  busy: boolean;
  confirmLabel: string;
  destructive?: boolean;
  wide?: boolean;
  children?: ReactNode;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  return (
    <Dialog open={open} onOpenChange={(next) => !next && onCancel()}>
      <DialogContent className={wide ? "max-w-3xl" : "max-w-md"} zIndex="alert">
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
          <DialogDescription>{message}</DialogDescription>
        </DialogHeader>
        {children}
        <DialogFooter>
          <Button variant="outline" onClick={onCancel} disabled={busy}>
            {t("common.cancel")}
          </Button>
          <Button
            variant={destructive ? "destructive" : "default"}
            onClick={onConfirm}
            disabled={busy}
          >
            {confirmLabel}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export function BackupRestoreDialog({
  filename,
  isRestoring,
  onConfirm,
  onCancel,
  preview,
}: {
  filename: string | null;
  isRestoring: boolean;
  onConfirm: () => void;
  onCancel: () => void;
  /** What the restore would change (CCS-1303). */
  preview?: ReactNode;
}) {
  const { t } = useTranslation();
  return (
    <ConfirmBackupDialog
      open={!!filename}
      title={t("settings.backupManager.confirmTitle")}
      message={t("settings.backupManager.confirmMessage")}
      busy={isRestoring}
      confirmLabel={
        isRestoring
          ? t("settings.backupManager.restoring")
          : t("settings.backupManager.restore")
      }
      wide={!!preview}
      onConfirm={onConfirm}
      onCancel={onCancel}
    >
      {preview}
    </ConfirmBackupDialog>
  );
}

export function BackupDeleteDialog({
  filename,
  isDeleting,
  onConfirm,
  onCancel,
}: {
  filename: string | null;
  isDeleting: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  return (
    <ConfirmBackupDialog
      open={!!filename}
      title={t("settings.backupManager.deleteConfirmTitle")}
      message={t("settings.backupManager.deleteConfirmMessage")}
      busy={isDeleting}
      confirmLabel={
        isDeleting
          ? t("settings.backupManager.deleting")
          : t("settings.backupManager.delete")
      }
      destructive
      onConfirm={onConfirm}
      onCancel={onCancel}
    />
  );
}
