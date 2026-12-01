import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { SyncEncryptionCard } from "@/components/settings/SyncEncryptionCard";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { settingsApi } from "@/lib/api";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import type { SettingsFormState } from "@/hooks/useSettings";
import type { S3SyncSettings, WebDavSyncSettings } from "@/types";
import { errorMessage, type SyncType } from "./sync/syncShared";
import { useWebdavSyncState } from "./sync/useWebdavSyncState";
import { useS3SyncState } from "./sync/useS3SyncState";
import { WebdavForm } from "./sync/WebdavForm";
import { S3Form } from "./sync/S3Form";
import {
  SyncConflictDialog,
  SyncDownloadDialog,
  SyncEndpointReviewDialog,
  SyncUploadDialog,
  SyncWarningDialog,
} from "./sync/SyncConfirmDialogs";

export { detectS3Preset } from "./sync/syncPresets";

interface WebdavSyncSectionProps {
  config?: WebDavSyncSettings;
  s3Config?: S3SyncSettings;
  settings?: SettingsFormState;
  onAutoSave?: (updates: Partial<SettingsFormState>) => Promise<unknown>;
}

export function WebdavSyncSection({
  config,
  s3Config,
  settings,
  onAutoSave,
}: WebdavSyncSectionProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();

  // Both backends keep their state while the other one is shown, so switching
  // the selector back and forth never loses unsaved edits.
  const webdav = useWebdavSyncState({ config, settings, onAutoSave });
  const s3 = useS3SyncState({ s3Config });

  // ─── Sync type selector ────────────────────────────────────
  const [syncType, setSyncType] = useState<SyncType>(() =>
    s3Config?.enabled ? "s3" : "webdav",
  );
  const [pendingSyncType, setPendingSyncType] = useState<SyncType | null>(null);

  // Sync the selector when settings load asynchronously
  useEffect(() => {
    if (s3Config?.enabled) {
      setSyncType("s3");
    }
  }, [s3Config?.enabled]);

  // ─── Sync type switching with mutual exclusion ─────────────
  const { setDialogType: setWebdavDialogType, closeDialog: closeWebdavDialog } =
    webdav.backend;
  const { markDisabled: markS3Disabled } = s3;

  const handleSyncTypeChange = useCallback(
    (value: string) => {
      const next = value as SyncType;
      if (next === syncType) return;

      // Check if the "other" type is currently enabled
      const otherEnabled =
        next === "s3"
          ? config?.enabled !== false && Boolean(config?.baseUrl?.trim())
          : s3Config?.enabled === true;

      if (otherEnabled) {
        setPendingSyncType(next);
        setWebdavDialogType("mutual_exclusion");
      } else {
        setSyncType(next);
      }
    },
    [syncType, config, s3Config, setWebdavDialogType],
  );

  const handleMutualExclusionConfirm = useCallback(async () => {
    if (!pendingSyncType) return;
    closeWebdavDialog();
    try {
      if (pendingSyncType === "s3") {
        // Disable WebDAV
        const disabledWebdav: WebDavSyncSettings = {
          ...config,
          enabled: false,
          autoSync: false,
        };
        await settingsApi.webdavSyncSaveSettings(disabledWebdav, false);
      } else {
        // Disable S3
        const disabledS3: S3SyncSettings = {
          ...s3Config,
          enabled: false,
          autoSync: false,
        };
        await settingsApi.s3SyncSaveSettings(disabledS3, false);
        markS3Disabled();
      }
      await queryClient.invalidateQueries();
      setSyncType(pendingSyncType);
    } catch (error) {
      toast.error(
        t("settings.s3Sync.mutualExclusionFailed", {
          error: errorMessage(error),
        }),
      );
    }
    setPendingSyncType(null);
  }, [
    pendingSyncType,
    closeWebdavDialog,
    config,
    s3Config,
    markS3Disabled,
    queryClient,
    t,
  ]);

  const handleMutualExclusionCancel = useCallback(() => {
    closeWebdavDialog();
    setPendingSyncType(null);
  }, [closeWebdavDialog]);

  // ─── Render ─────────────────────────────────────────────

  return (
    <section className="space-y-4">
      <header className="space-y-2">
        <h3 className="text-base font-semibold text-foreground">
          {t("settings.webdavSync.title")}
        </h3>
        <p className="text-sm text-muted-foreground">
          {t("settings.webdavSync.description")}
        </p>
      </header>

      <SyncEncryptionCard />

      {/* ─── Sync type selector ───────────────────────────── */}
      <div className="flex items-center gap-4">
        <label className="w-40 text-xs font-medium text-foreground shrink-0">
          {t("settings.syncType.label")}
        </label>
        <Select
          value={syncType}
          onValueChange={handleSyncTypeChange}
          disabled={webdav.backend.isLoading || s3.backend.isLoading}
        >
          <SelectTrigger
            aria-label={t("settings.syncType.label")}
            className="text-xs flex-1"
          >
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="webdav">
              {t("settings.syncType.webdav")}
            </SelectItem>
            <SelectItem value="s3">{t("settings.syncType.s3")}</SelectItem>
          </SelectContent>
        </Select>
      </div>

      {syncType === "webdav" && <WebdavForm state={webdav} />}
      {syncType === "s3" && <S3Form state={s3} />}

      <SyncUploadDialog
        backend={webdav.backend}
        detailed
        remotePath={webdav.remotePath}
      />
      <SyncDownloadDialog backend={webdav.backend} detailed />
      <SyncEndpointReviewDialog backend={webdav.backend} />
      <SyncConflictDialog backend={webdav.backend} />
      <SyncUploadDialog
        backend={s3.backend}
        detailed={false}
        remotePath={s3.remotePath}
      />
      <SyncDownloadDialog backend={s3.backend} detailed={false} />
      <SyncEndpointReviewDialog backend={s3.backend} />
      <SyncConflictDialog backend={s3.backend} />

      {/* ─── Mutual exclusion confirmation dialog ────────── */}
      <SyncWarningDialog
        open={webdav.backend.dialogType === "mutual_exclusion"}
        onClose={handleMutualExclusionCancel}
        onConfirm={handleMutualExclusionConfirm}
        title={t("settings.s3Sync.mutualExclusionTitle")}
        confirmLabel={t("common.confirm")}
      >
        <p>{t("settings.s3Sync.mutualExclusionMessage")}</p>
      </SyncWarningDialog>

      {/* ─── Auto-sync confirmation dialog ────────────────── */}
      <ConfirmDialog
        isOpen={webdav.showAutoSyncConfirm}
        variant="info"
        title={t("confirm.autoSync.title")}
        message={t("confirm.autoSync.message")}
        confirmText={t("confirm.autoSync.confirm")}
        onConfirm={() => void webdav.handleAutoSyncConfirm()}
        onCancel={webdav.cancelAutoSyncConfirm}
      />
    </section>
  );
}
