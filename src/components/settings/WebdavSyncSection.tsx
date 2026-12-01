/**
 * Cloud sync settings: backend selector (WebDAV / S3), the selected
 * backend's card, encryption and snapshot history, and the dialogs shared
 * by both backends (conflict, re-initialise, mutual exclusion, auto-sync
 * confirmation). The per-backend flow lives in `useSyncBackend` (CCS-609).
 */
import { useCallback, useEffect, useState } from "react";
import { AlertTriangle } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { invalidateSyncSettings } from "@/lib/query/invalidation";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { settingsApi } from "@/lib/api";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { SyncConflictDialog } from "@/components/settings/SyncConflictDialog";
import { SyncReinitDialog } from "@/components/settings/SyncReinitDialog";
import { SecretStorageNotice } from "@/components/settings/SecretStorageNotice";
import { ProviderKeyStorageToggle } from "@/components/settings/ProviderKeyStorageToggle";
import type { SyncReinitReason } from "@/lib/syncConflict";
import { backendErrorText } from "@/utils/errorUtils";
import { useSyncBackend, type SyncKind } from "@/hooks/useSyncBackend";
import { SyncBackendCard } from "./SyncBackendCard";
import { S3SyncFields, WebdavSyncFields } from "./SyncBackendFields";
import {
  RemoteSnapshotsPanel,
  SyncEncryptionPanel,
} from "./SyncSecurityPanels";
import type { SettingsFormState } from "@/hooks/useSettings";
import type { S3SyncSettings, WebDavSyncSettings } from "@/types";

interface SyncConflictState {
  backend: SyncKind;
  /** Backend message without the [SYNC_CONFLICT] marker. */
  detail: string;
}

/** Pending "re-initialise remote" confirmation (CCS-403/CCS-404). */
interface SyncReinitState {
  backend: SyncKind;
  reason: SyncReinitReason;
}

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

  const [syncConflict, setSyncConflict] = useState<SyncConflictState | null>(
    null,
  );
  const [syncReinit, setSyncReinit] = useState<SyncReinitState | null>(null);
  const [showAutoSyncConfirm, setShowAutoSyncConfirm] = useState(false);

  const onConflict = useCallback(
    (backend: SyncKind, detail: string) => setSyncConflict({ backend, detail }),
    [],
  );
  const onReinit = useCallback(
    (backend: SyncKind, reason: SyncReinitReason) =>
      setSyncReinit({ backend, reason }),
    [],
  );
  const requestAutoSyncConfirm = useCallback(
    () => setShowAutoSyncConfirm(true),
    [],
  );

  const webdav = useSyncBackend("webdav", {
    config,
    autoSyncConfirmed: settings?.autoSyncConfirmed,
    onAutoSyncConfirmRequired: requestAutoSyncConfirm,
    onConflict,
    onReinit,
  });
  const s3 = useSyncBackend("s3", { config: s3Config, onConflict, onReinit });
  const backends = { webdav, s3 };

  // ─── Sync type selector ────────────────────────────────────
  const [syncType, setSyncType] = useState<SyncKind>(() =>
    s3Config?.enabled ? "s3" : "webdav",
  );
  const [pendingSyncType, setPendingSyncType] = useState<SyncKind | null>(null);

  // Follow the selector when settings load asynchronously.
  useEffect(() => {
    if (s3Config?.enabled) {
      setSyncType("s3");
    }
  }, [s3Config?.enabled]);

  const handleAutoSyncConfirm = useCallback(async () => {
    setShowAutoSyncConfirm(false);
    await onAutoSave?.({ autoSyncConfirmed: true });
    webdav.updateField("autoSync", true);
  }, [onAutoSave, webdav]);

  // ─── Sync conflict (CCS-302) / re-initialise (CCS-404) ────

  const resolveSyncConflict = async (action: "download" | "overwrite") => {
    const current = syncConflict;
    setSyncConflict(null);
    if (!current) return;
    const backend = backends[current.backend];
    if (action === "download") await backend.runDownload();
    else await backend.runUpload(true);
  };

  const confirmSyncReinit = async () => {
    const current = syncReinit;
    setSyncReinit(null);
    if (!current) return;
    await backends[current.backend].runUpload(true, true);
  };

  // ─── Sync type switching with mutual exclusion ─────────────

  const handleSyncTypeChange = (value: string) => {
    const next = value as SyncKind;
    if (next === syncType) return;
    // Only one backend may be enabled: switching away from an enabled
    // one disables it after confirmation.
    const otherEnabled =
      next === "s3"
        ? config?.enabled !== false && Boolean(config?.baseUrl?.trim())
        : s3Config?.enabled === true;
    if (otherEnabled) {
      setPendingSyncType(next);
    } else {
      setSyncType(next);
    }
  };

  const handleMutualExclusionConfirm = async () => {
    const next = pendingSyncType;
    if (!next) return;
    setPendingSyncType(null);
    try {
      if (next === "s3") {
        await settingsApi.webdavSyncSaveSettings(
          { ...config, enabled: false, autoSync: false },
          false,
        );
      } else {
        await settingsApi.s3SyncSaveSettings(
          { ...s3Config, enabled: false, autoSync: false },
          false,
        );
        s3.patchForm({ enabled: false, autoSync: false });
      }
      void invalidateSyncSettings(queryClient);
      setSyncType(next);
    } catch (error) {
      toast.error(
        t("settings.s3Sync.mutualExclusionFailed", {
          error: backendErrorText(error, t),
        }),
      );
    }
  };

  const canQueryRemote = backends[syncType].hasSavedConfig;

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

      {/* ─── Sync type selector ───────────────────────────── */}
      <div className="flex items-center gap-4">
        <label className="w-40 text-xs font-medium text-foreground shrink-0">
          {t("settings.syncType.label")}
        </label>
        <Select
          value={syncType}
          onValueChange={handleSyncTypeChange}
          disabled={webdav.isBusy || s3.isBusy}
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

      {/* Where sync passwords are stored (CCS-304) */}
      <SecretStorageNotice />
      <ProviderKeyStorageToggle />

      {syncType === "webdav" ? (
        <SyncBackendCard backend={webdav} status={config?.status}>
          <WebdavSyncFields backend={webdav} />
        </SyncBackendCard>
      ) : (
        <SyncBackendCard backend={s3} status={s3Config?.status}>
          <S3SyncFields backend={s3} />
        </SyncBackendCard>
      )}

      {/* ─── E2E encryption (CCS-301) + snapshot history (CCS-302) ─── */}
      <SyncEncryptionPanel
        key={`encryption-${syncType}`}
        target={syncType}
        canQueryRemote={canQueryRemote}
      />
      <RemoteSnapshotsPanel
        key={`snapshots-${syncType}`}
        target={syncType}
        canQueryRemote={canQueryRemote}
      />

      <SyncConflictDialog
        open={syncConflict !== null}
        detail={syncConflict?.detail}
        onDownloadRemote={() => void resolveSyncConflict("download")}
        onOverwriteRemote={() => void resolveSyncConflict("overwrite")}
        onCancel={() => setSyncConflict(null)}
      />

      <SyncReinitDialog
        open={syncReinit !== null}
        reason={syncReinit?.reason}
        onConfirm={() => void confirmSyncReinit()}
        onCancel={() => setSyncReinit(null)}
      />

      {/* ─── Mutual exclusion confirmation dialog ────────── */}
      <Dialog
        open={pendingSyncType !== null}
        onOpenChange={(open) => {
          if (!open) setPendingSyncType(null);
        }}
      >
        <DialogContent className="max-w-sm" zIndex="alert">
          <DialogHeader className="space-y-3 border-b-0 bg-transparent pb-0">
            <DialogTitle className="flex items-center gap-2 text-lg font-semibold">
              <AlertTriangle className="h-5 w-5 text-destructive" />
              {t("settings.s3Sync.mutualExclusionTitle")}
            </DialogTitle>
            <DialogDescription asChild>
              <div className="space-y-3 text-sm leading-relaxed">
                <p>{t("settings.s3Sync.mutualExclusionMessage")}</p>
              </div>
            </DialogDescription>
          </DialogHeader>
          <DialogFooter className="flex gap-2 border-t-0 bg-transparent pt-2 sm:justify-end">
            <Button variant="outline" onClick={() => setPendingSyncType(null)}>
              {t("common.cancel")}
            </Button>
            <Button
              variant="destructive"
              onClick={() => void handleMutualExclusionConfirm()}
            >
              {t("common.confirm")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      {/* ─── Auto-sync confirmation dialog ────────────────── */}
      <ConfirmDialog
        isOpen={showAutoSyncConfirm}
        variant="info"
        title={t("confirm.autoSync.title")}
        message={t("confirm.autoSync.message")}
        confirmText={t("confirm.autoSync.confirm")}
        onConfirm={() => void handleAutoSyncConfirm()}
        onCancel={() => setShowAutoSyncConfirm(false)}
      />
    </section>
  );
}
