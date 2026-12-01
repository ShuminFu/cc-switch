import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { History, KeyRound, Loader2, Lock, RotateCcw } from "lucide-react";
import { toast } from "sonner";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  settingsApi,
  type RemoteSnapshotHistoryEntry,
  type SyncTarget,
} from "@/lib/api/settings";
import { queryKeys } from "@/lib/query/keys";
import { invalidateAfterDataReplace } from "@/lib/query/invalidation";
import { backendErrorText } from "@/utils/errorUtils";
import { appLocale } from "@/lib/intlFormat";

/** Minimum passphrase length enforced by the backend (sync_crypto.rs). */
export const MIN_SYNC_PASSPHRASE_LENGTH = 8;

/** Encryption state shown by the badge. */
export type SyncEncryptionState = "encrypted" | "plain" | "passphraseMissing";

/**
 * Badge state: encrypted when this device has a passphrase; "passphrase
 * missing" when the newest remote snapshot is encrypted but this device
 * cannot decrypt it; otherwise not encrypted.
 */
export function syncEncryptionState(
  enabled: boolean | undefined,
  latest: RemoteSnapshotHistoryEntry | undefined,
): SyncEncryptionState {
  if (enabled) return "encrypted";
  return latest?.encrypted ? "passphraseMissing" : "plain";
}

/** Validation error (i18n key) of a passphrase + confirmation, or null. */
export function passphraseError(
  passphrase: string,
  confirm: string,
): string | null {
  if (passphrase.length < MIN_SYNC_PASSPHRASE_LENGTH) {
    return "settings.syncEncryption.errors.tooShort";
  }
  if (passphrase !== confirm) {
    return "settings.syncEncryption.errors.mismatch";
  }
  return null;
}

function formatSnapshotTime(createdAt: string): string {
  const date = new Date(createdAt);
  return Number.isNaN(date.getTime())
    ? createdAt
    : date.toLocaleString(appLocale());
}

function useRemoteSnapshots(target: SyncTarget, enabled: boolean) {
  return useQuery({
    queryKey: queryKeys.remoteSnapshots(target),
    queryFn: () => settingsApi.listRemoteSnapshots(target),
    enabled,
    retry: false,
  });
}

/**
 * End-to-end encryption of the sync data (CCS-301): set / replace / remove
 * the passphrase of this device, with the state of the remote data.
 */
export function SyncEncryptionPanel({
  target,
  canQueryRemote,
}: {
  target: SyncTarget;
  /** The target has saved settings, so its remote can be listed. */
  canQueryRemote: boolean;
}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [passphrase, setPassphrase] = useState("");
  const [confirm, setConfirm] = useState("");
  const [isSaving, setIsSaving] = useState(false);
  const [confirmClear, setConfirmClear] = useState(false);

  const { data: status } = useQuery({
    queryKey: queryKeys.syncEncryptionStatus,
    queryFn: () => settingsApi.getSyncEncryptionStatus(),
  });
  const { data: snapshots } = useRemoteSnapshots(target, canQueryRemote);
  const state = syncEncryptionState(status?.enabled, snapshots?.[0]);
  const validation =
    passphrase || confirm ? passphraseError(passphrase, confirm) : null;

  const refresh = async () => {
    await queryClient.invalidateQueries({
      queryKey: queryKeys.syncEncryptionStatus,
    });
  };

  const handleSave = async () => {
    if (passphraseError(passphrase, confirm)) return;
    setIsSaving(true);
    try {
      await settingsApi.setSyncPassphrase(passphrase);
      setPassphrase("");
      setConfirm("");
      toast.success(t("settings.syncEncryption.saved"));
      await refresh();
    } catch (error) {
      toast.error(backendErrorText(error, t));
    } finally {
      setIsSaving(false);
    }
  };

  const handleClear = async () => {
    setConfirmClear(false);
    setIsSaving(true);
    try {
      await settingsApi.clearSyncPassphrase();
      toast.success(t("settings.syncEncryption.cleared"));
      await refresh();
    } catch (error) {
      toast.error(backendErrorText(error, t));
    } finally {
      setIsSaving(false);
    }
  };

  return (
    <div
      className="space-y-3 rounded-lg border border-border bg-muted/40 p-4"
      data-testid="sync-encryption-panel"
    >
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Lock className="h-4 w-4 text-muted-foreground" />
          <h4 className="text-sm font-medium">
            {t("settings.syncEncryption.title")}
          </h4>
        </div>
        <Badge
          variant={state === "passphraseMissing" ? "destructive" : "secondary"}
          data-testid="sync-encryption-state"
        >
          {t(`settings.syncEncryption.state.${state}`)}
        </Badge>
      </div>
      <p className="text-xs text-muted-foreground">
        {t("settings.syncEncryption.description")}
      </p>
      <p className="text-xs font-medium text-amber-600 dark:text-amber-400">
        {t("settings.syncEncryption.lossWarning")}
      </p>
      {status && (
        <p className="text-xs text-muted-foreground">
          {t(`settings.syncEncryption.backend.${status.backend}`)}
        </p>
      )}

      <div className="grid gap-3 sm:grid-cols-2">
        <div className="space-y-1">
          <Label htmlFor={`sync-passphrase-${target}`} className="text-xs">
            {status?.enabled
              ? t("settings.syncEncryption.newPassphrase")
              : t("settings.syncEncryption.passphrase")}
          </Label>
          <Input
            id={`sync-passphrase-${target}`}
            type="password"
            autoComplete="new-password"
            value={passphrase}
            onChange={(event) => setPassphrase(event.target.value)}
            disabled={isSaving}
          />
        </div>
        <div className="space-y-1">
          <Label
            htmlFor={`sync-passphrase-confirm-${target}`}
            className="text-xs"
          >
            {t("settings.syncEncryption.confirmPassphrase")}
          </Label>
          <Input
            id={`sync-passphrase-confirm-${target}`}
            type="password"
            autoComplete="new-password"
            value={confirm}
            onChange={(event) => setConfirm(event.target.value)}
            disabled={isSaving}
          />
        </div>
      </div>
      {validation && (
        <p className="text-xs text-destructive" role="alert">
          {t(validation, { min: MIN_SYNC_PASSPHRASE_LENGTH })}
        </p>
      )}

      <div className="flex flex-wrap gap-2">
        <Button
          size="sm"
          onClick={() => void handleSave()}
          disabled={isSaving || !passphrase || validation !== null}
        >
          {isSaving ? (
            <Loader2 className="mr-1.5 h-3.5 w-3.5 animate-spin" />
          ) : (
            <KeyRound className="mr-1.5 h-3.5 w-3.5" />
          )}
          {status?.enabled
            ? t("settings.syncEncryption.replace")
            : t("settings.syncEncryption.enable")}
        </Button>
        {status?.enabled && (
          <Button
            size="sm"
            variant="outline"
            onClick={() => setConfirmClear(true)}
            disabled={isSaving}
          >
            {t("settings.syncEncryption.disable")}
          </Button>
        )}
      </div>

      <ConfirmDialog
        isOpen={confirmClear}
        variant="destructive"
        title={t("settings.syncEncryption.disableTitle")}
        message={t("settings.syncEncryption.disableMessage")}
        confirmText={t("settings.syncEncryption.disable")}
        onConfirm={() => void handleClear()}
        onCancel={() => setConfirmClear(false)}
      />
    </div>
  );
}

/**
 * Remote snapshot history (CCS-302): the last snapshots on the remote, with
 * device and time, each restorable after a confirmation.
 */
export function RemoteSnapshotsPanel({
  target,
  canQueryRemote,
}: {
  target: SyncTarget;
  canQueryRemote: boolean;
}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [pending, setPending] = useState<RemoteSnapshotHistoryEntry | null>(
    null,
  );
  const [restoringId, setRestoringId] = useState<string | null>(null);
  const {
    data: snapshots,
    isFetching,
    error,
    refetch,
  } = useRemoteSnapshots(target, canQueryRemote);

  const handleRestore = async (entry: RemoteSnapshotHistoryEntry) => {
    setPending(null);
    setRestoringId(entry.snapshotId);
    try {
      await settingsApi.restoreRemoteSnapshot(target, entry.snapshotId);
      toast.success(t("settings.remoteSnapshots.restoreSuccess"));
      await invalidateAfterDataReplace(queryClient);
    } catch (restoreError) {
      toast.error(
        t("settings.remoteSnapshots.restoreFailed", {
          error: backendErrorText(restoreError, t),
        }),
      );
    } finally {
      setRestoringId(null);
    }
  };

  return (
    <div
      className="space-y-3 rounded-lg border border-border bg-muted/40 p-4"
      data-testid="remote-snapshots-panel"
    >
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <History className="h-4 w-4 text-muted-foreground" />
          <h4 className="text-sm font-medium">
            {t("settings.remoteSnapshots.title")}
          </h4>
        </div>
        <Button
          size="sm"
          variant="ghost"
          onClick={() => void refetch()}
          disabled={!canQueryRemote || isFetching}
        >
          {isFetching && (
            <Loader2 className="mr-1.5 h-3.5 w-3.5 animate-spin" />
          )}
          {t("settings.remoteSnapshots.refresh")}
        </Button>
      </div>
      <p className="text-xs text-muted-foreground">
        {t("settings.remoteSnapshots.description")}
      </p>

      {!canQueryRemote ? (
        <p className="text-xs text-muted-foreground">
          {t("settings.remoteSnapshots.saveFirst")}
        </p>
      ) : error ? (
        <p className="text-xs text-destructive" role="alert">
          {t("settings.remoteSnapshots.loadFailed", {
            error: backendErrorText(error, t),
          })}
        </p>
      ) : snapshots && snapshots.length === 0 ? (
        <p className="text-xs text-muted-foreground">
          {t("settings.remoteSnapshots.empty")}
        </p>
      ) : (
        <ul className="divide-y divide-border rounded-md border border-border">
          {(snapshots ?? []).map((entry) => (
            <li
              key={entry.snapshotId}
              className="flex items-center justify-between gap-3 px-3 py-2"
              data-testid="remote-snapshot"
            >
              <div className="min-w-0 space-y-0.5">
                <p className="truncate text-sm">
                  {entry.deviceName ||
                    t("settings.remoteSnapshots.unknownDevice")}
                </p>
                <p className="text-xs text-muted-foreground">
                  {formatSnapshotTime(entry.createdAt)}
                  {entry.encrypted && (
                    <span className="ml-2 inline-flex items-center gap-1">
                      <Lock className="h-3 w-3" />
                      {t("settings.remoteSnapshots.encrypted")}
                    </span>
                  )}
                </p>
              </div>
              <Button
                size="sm"
                variant="outline"
                onClick={() => setPending(entry)}
                disabled={restoringId !== null}
              >
                {restoringId === entry.snapshotId ? (
                  <Loader2 className="mr-1.5 h-3.5 w-3.5 animate-spin" />
                ) : (
                  <RotateCcw className="mr-1.5 h-3.5 w-3.5" />
                )}
                {t("settings.remoteSnapshots.restore")}
              </Button>
            </li>
          ))}
        </ul>
      )}

      <ConfirmDialog
        isOpen={pending !== null}
        variant="destructive"
        title={t("settings.remoteSnapshots.confirmTitle")}
        message={t("settings.remoteSnapshots.confirmMessage", {
          device:
            pending?.deviceName || t("settings.remoteSnapshots.unknownDevice"),
          time: pending ? formatSnapshotTime(pending.createdAt) : "",
        })}
        confirmText={t("settings.remoteSnapshots.restore")}
        onConfirm={() => pending && void handleRestore(pending)}
        onCancel={() => setPending(null)}
      />
    </div>
  );
}
