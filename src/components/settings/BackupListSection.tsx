import { useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import {
  Pencil,
  Pin,
  RotateCcw,
  Check,
  X,
  Download,
  Trash2,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { useBackupManager } from "@/hooks/useBackupManager";
import { BackupScheduleSection } from "./BackupScheduleSection";
import { BackupPolicyFields } from "./BackupPolicyFields";
import { LazyOperationPreview } from "@/components/preview/LazyOperationPreview";
import {
  BackupDeleteDialog,
  BackupRestoreDialog,
} from "./BackupConfirmDialogs";
import { extractErrorMessage, translateBackendError } from "@/utils/errorUtils";
import { appLocale } from "@/lib/intlFormat";

interface BackupListSectionProps {
  backupIntervalHours?: number;
  backupRetainCount?: number;
  backupRemoteUpload?: boolean;
  onSettingsChange: (updates: {
    backupIntervalHours?: number;
    backupRetainCount?: number;
    backupRemoteUpload?: boolean;
  }) => void;
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function formatBackupDate(isoString: string): string {
  try {
    const date = new Date(isoString);
    return date.toLocaleString(appLocale());
  } catch {
    return isoString;
  }
}

/** Parse display name from backup filename */
function getDisplayName(filename: string): string {
  // Try to parse db_backup_YYYYMMDD_HHMMSS format
  const match = filename.match(
    /^db_backup_(\d{4})(\d{2})(\d{2})_(\d{2})(\d{2})(\d{2})(?:_\d+)?\.db$/,
  );
  if (match) {
    const [, y, m, d, hh, mm, ss] = match;
    return `${y}-${m}-${d} ${hh}:${mm}:${ss}`;
  }
  // Otherwise show filename without .db suffix
  return filename.replace(/\.db$/, "");
}

export function BackupListSection({
  backupIntervalHours,
  backupRetainCount,
  backupRemoteUpload,
  onSettingsChange,
}: BackupListSectionProps) {
  const { t } = useTranslation();
  const {
    backups,
    isLoading,
    create,
    isCreating,
    restore,
    isRestoring,
    rename,
    isRenaming,
    remove,
    isDeleting,
  } = useBackupManager();
  const [confirmFilename, setConfirmFilename] = useState<string | null>(null);
  const [deleteFilename, setDeleteFilename] = useState<string | null>(null);
  const [editingFilename, setEditingFilename] = useState<string | null>(null);
  const [editValue, setEditValue] = useState("");

  const handleRestore = async () => {
    if (!confirmFilename) return;
    try {
      const safetyId = await restore(confirmFilename);
      setConfirmFilename(null);
      toast.success(t("settings.backupManager.restoreSuccess"), {
        description: safetyId
          ? `${t("settings.backupManager.safetyBackupId")}: ${safetyId}`
          : undefined,
        duration: 6000,
        closeButton: true,
      });
    } catch (error) {
      const detail =
        extractErrorMessage(error) || t("settings.backupManager.restoreFailed");
      toast.error(detail);
    }
  };

  const handleStartRename = (filename: string) => {
    setEditingFilename(filename);
    setEditValue(getDisplayName(filename));
  };

  const handleCancelRename = () => {
    setEditingFilename(null);
    setEditValue("");
  };

  const handleDelete = async () => {
    if (!deleteFilename) return;
    try {
      await remove(deleteFilename);
      setDeleteFilename(null);
      toast.success(t("settings.backupManager.deleteSuccess"));
    } catch (error) {
      const detail =
        extractErrorMessage(error) || t("settings.backupManager.deleteFailed");
      toast.error(detail);
    }
  };

  const handleConfirmRename = async () => {
    if (!editingFilename || !editValue.trim()) return;
    try {
      await rename({ oldFilename: editingFilename, newName: editValue.trim() });
      setEditingFilename(null);
      setEditValue("");
      toast.success(t("settings.backupManager.renameSuccess"));
    } catch (error) {
      const detail =
        translateBackendError(error, t) ||
        extractErrorMessage(error) ||
        t("settings.backupManager.renameFailed");
      toast.error(detail);
    }
  };

  return (
    <div className="space-y-4">
      <BackupPolicyFields
        backupIntervalHours={backupIntervalHours}
        backupRetainCount={backupRetainCount}
        onChange={onSettingsChange}
      />

      <BackupScheduleSection
        remoteUpload={backupRemoteUpload ?? false}
        onRemoteUploadChange={(value) =>
          onSettingsChange({ backupRemoteUpload: value })
        }
      />

      {/* Backup list */}
      <div>
        <div className="flex items-center justify-between mb-2">
          <h4 className="text-sm font-medium">
            {t("settings.backupManager.title")}
          </h4>
          <Button
            variant="outline"
            size="sm"
            className="h-7 px-2 text-xs"
            disabled={isCreating || isRestoring}
            onClick={async () => {
              try {
                await create();
                toast.success(t("settings.backupManager.createSuccess"));
              } catch (error) {
                const detail =
                  extractErrorMessage(error) ||
                  t("settings.backupManager.createFailed");
                toast.error(detail);
              }
            }}
          >
            <Download className="h-3 w-3 mr-1" />
            {isCreating
              ? t("settings.backupManager.creating")
              : t("settings.backupManager.createBackup")}
          </Button>
        </div>

        {isLoading ? (
          <div className="text-sm text-muted-foreground py-2">
            {t("common.loading")}
          </div>
        ) : backups.length === 0 ? (
          <div className="text-sm text-muted-foreground py-2">
            {t("settings.backupManager.empty")}
          </div>
        ) : (
          <div className="space-y-1.5 max-h-48 overflow-y-auto">
            {backups.map((backup) => (
              <div
                key={backup.filename}
                className="flex items-center justify-between gap-2 px-3 py-2 rounded-lg bg-muted/30 hover:bg-muted/50 transition-colors text-sm"
              >
                <div className="flex-1 min-w-0">
                  {editingFilename === backup.filename ? (
                    <div className="flex items-center gap-1.5">
                      <Input
                        value={editValue}
                        onChange={(e) => setEditValue(e.target.value)}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") handleConfirmRename();
                          if (e.key === "Escape") handleCancelRename();
                        }}
                        className="h-7 text-xs"
                        placeholder={t(
                          "settings.backupManager.namePlaceholder",
                        )}
                        autoFocus
                        disabled={isRenaming}
                      />
                      <Button
                        aria-label={t("common.confirm")}
                        variant="ghost"
                        size="icon"
                        className="h-6 w-6 shrink-0"
                        onClick={handleConfirmRename}
                        disabled={isRenaming || !editValue.trim()}
                      >
                        <Check className="h-3.5 w-3.5" />
                      </Button>
                      <Button
                        aria-label={t("common.cancel")}
                        variant="ghost"
                        size="icon"
                        className="h-6 w-6 shrink-0"
                        onClick={handleCancelRename}
                        disabled={isRenaming}
                      >
                        <X className="h-3.5 w-3.5" />
                      </Button>
                    </div>
                  ) : (
                    <>
                      <div className="flex items-center gap-1 font-mono text-xs">
                        <span className="truncate">
                          {getDisplayName(backup.filename)}
                        </span>
                        {backup.pinned ? (
                          <span
                            className="shrink-0"
                            title={t("settings.backupManager.pinnedHint")}
                          >
                            <Pin
                              className="h-3 w-3 text-muted-foreground"
                              aria-label={t(
                                "settings.backupManager.pinnedHint",
                              )}
                            />
                          </span>
                        ) : null}
                      </div>
                      <div className="text-xs text-muted-foreground">
                        {formatBackupDate(backup.createdAt)} &middot;{" "}
                        {formatBytes(backup.sizeBytes)}
                      </div>
                    </>
                  )}
                </div>
                {editingFilename !== backup.filename && (
                  <div className="flex items-center gap-1 shrink-0">
                    <Button
                      variant="ghost"
                      size="icon"
                      className="h-7 w-7"
                      onClick={() => handleStartRename(backup.filename)}
                      disabled={isRestoring || isRenaming || isDeleting}
                      title={t("settings.backupManager.rename")}
                    >
                      <Pencil className="h-3 w-3" />
                    </Button>
                    <Button
                      variant="ghost"
                      size="icon"
                      className="h-7 w-7 text-destructive hover:text-destructive"
                      onClick={() => setDeleteFilename(backup.filename)}
                      disabled={isRestoring || isDeleting}
                      title={t("settings.backupManager.delete")}
                    >
                      <Trash2 className="h-3 w-3" />
                    </Button>
                    <Button
                      variant="ghost"
                      size="sm"
                      className="h-7 px-2 text-xs"
                      disabled={isRestoring || isDeleting}
                      onClick={() => setConfirmFilename(backup.filename)}
                    >
                      <RotateCcw className="h-3 w-3 mr-1" />
                      {isRestoring
                        ? t("settings.backupManager.restoring")
                        : t("settings.backupManager.restore")}
                    </Button>
                  </div>
                )}
              </div>
            ))}
          </div>
        )}
      </div>

      <BackupRestoreDialog
        filename={confirmFilename}
        isRestoring={isRestoring}
        onConfirm={handleRestore}
        onCancel={() => setConfirmFilename(null)}
        preview={
          confirmFilename ? (
            <div className="px-6">
              <LazyOperationPreview
                op={{ kind: "backupRestore", filename: confirmFilename }}
              />
            </div>
          ) : undefined
        }
      />
      <BackupDeleteDialog
        filename={deleteFilename}
        isDeleting={isDeleting}
        onConfirm={handleDelete}
        onCancel={() => setDeleteFilename(null)}
      />
    </div>
  );
}
