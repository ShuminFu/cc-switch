/**
 * One cloud sync backend: its form fields (children), status callouts,
 * test/save and upload/download actions with their confirmations (CCS-609).
 */
import type { ReactNode } from "react";
import {
  Check,
  DownloadCloud,
  Link2,
  Loader2,
  Save,
  UploadCloud,
} from "lucide-react";
import type { LucideIcon } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import {
  SYNC_CONFLICT_ERROR_SOURCE,
  stripSyncConflictMarker,
} from "@/lib/syncConflict";
import type { SyncActionState, SyncBackendState } from "@/hooks/useSyncBackend";
import type { WebDavSyncStatus } from "@/types";
import {
  SyncDownloadConfirmDialog,
  SyncUploadConfirmDialog,
} from "./SyncConfirmDialogs";
import { NewRemoteEncryptionDialog } from "./NewRemoteEncryptionDialog";
import { useFormatters } from "@/hooks/useFormatters";

/** Button with a loading spinner while its action runs. */
function ActionButton({
  actionState,
  targetState,
  alsoActiveFor,
  icon: Icon,
  activeLabel,
  idleLabel,
  disabled,
  ...props
}: {
  actionState: SyncActionState;
  targetState: SyncActionState;
  alsoActiveFor?: SyncActionState[];
  icon: LucideIcon;
  activeLabel: ReactNode;
  idleLabel: ReactNode;
} & Omit<React.ComponentPropsWithoutRef<typeof Button>, "children">) {
  const isActive =
    actionState === targetState ||
    (alsoActiveFor?.includes(actionState) ?? false);
  return (
    <Button {...props} disabled={actionState !== "idle" || disabled}>
      <span className="inline-flex items-center gap-2">
        {isActive ? (
          <Loader2 className="h-3.5 w-3.5 animate-spin" />
        ) : (
          <Icon className="h-3.5 w-3.5" />
        )}
        {isActive ? activeLabel : idleLabel}
      </span>
    </Button>
  );
}

interface SyncBackendCardProps {
  backend: SyncBackendState;
  /** Saved status of the backend. */
  status?: WebDavSyncStatus;
  /** The backend's form fields. */
  children: ReactNode;
}

export function SyncBackendCard({
  backend,
  status,
  children,
}: SyncBackendCardProps) {
  const { t } = useTranslation();
  const fmt = useFormatters();
  const { ns, actionState } = backend;

  const lastSyncAt = status?.lastSyncAt;
  const lastSyncDisplay = lastSyncAt
    ? new Date(lastSyncAt * 1000).toLocaleString(fmt.locale)
    : null;
  const lastError = status?.lastError?.trim();
  const showAutoSyncError = !!lastError && status?.lastErrorSource === "auto";
  const pausedByConflict =
    status?.lastErrorSource === SYNC_CONFLICT_ERROR_SOURCE;
  const conflictDetail = stripSyncConflictMarker(lastError);
  const fetchingRemote = actionState === "fetching_remote";

  return (
    <>
      <div className="space-y-4 rounded-lg border border-border bg-muted/40 p-6">
        <div className="space-y-3">{children}</div>

        {lastSyncDisplay && (
          <p className="text-xs text-muted-foreground">
            {t(`${ns}.lastSync`, { time: lastSyncDisplay })}
          </p>
        )}
        {showAutoSyncError && (
          <div className="rounded-lg border border-red-300/70 bg-red-50/80 px-3 py-2 text-xs text-red-900 dark:border-red-500/50 dark:bg-red-950/30 dark:text-red-200">
            <p className="font-medium">{t(`${ns}.autoSyncLastErrorTitle`)}</p>
            <p className="mt-1 break-all whitespace-pre-wrap">{lastError}</p>
            <p className="mt-1 text-[11px] text-red-700/90 dark:text-red-300/80">
              {t(`${ns}.autoSyncLastErrorHint`)}
            </p>
          </div>
        )}
        {pausedByConflict && (
          <div
            role="status"
            className="rounded-lg border border-amber-300/70 bg-amber-50/80 px-3 py-2 text-xs text-amber-900 dark:border-amber-500/50 dark:bg-amber-950/30 dark:text-amber-200"
          >
            <p className="font-medium">
              {t("settings.syncConflict.autoSyncPausedTitle")}
            </p>
            {conflictDetail && (
              <p className="mt-1 break-all whitespace-pre-wrap">
                {conflictDetail}
              </p>
            )}
            <p className="mt-1 text-[11px] text-amber-700/90 dark:text-amber-300/80">
              {t("settings.syncConflict.autoSyncPausedHint")}
            </p>
          </div>
        )}

        {/* Config buttons + save status */}
        <div className="flex flex-wrap items-center gap-3 pt-2">
          <ActionButton
            type="button"
            variant="outline"
            size="sm"
            onClick={backend.test}
            actionState={actionState}
            targetState="testing"
            icon={Link2}
            activeLabel={t(`${ns}.testing`)}
            idleLabel={t(`${ns}.test`)}
          />
          <ActionButton
            type="button"
            variant="outline"
            size="sm"
            onClick={() => void backend.save()}
            actionState={actionState}
            targetState="saving"
            icon={Save}
            activeLabel={t(`${ns}.saving`)}
            idleLabel={t(`${ns}.save`)}
          />
          {backend.dirty && (
            <span className="inline-flex items-center gap-1.5 text-xs text-amber-500 dark:text-amber-400 animate-in fade-in duration-200">
              <span className="h-1.5 w-1.5 rounded-full bg-amber-500 dark:bg-amber-400" />
              {t(`${ns}.unsaved`)}
            </span>
          )}
          {!backend.dirty && backend.justSaved && (
            <span className="inline-flex items-center gap-1.5 text-xs text-emerald-600 dark:text-emerald-400 animate-in fade-in duration-200">
              <Check className="h-3 w-3" />
              {t(`${ns}.saved`)}
            </span>
          )}
        </div>

        {/* Sync buttons */}
        <div className="flex flex-wrap items-center gap-3 border-t border-border pt-4">
          <ActionButton
            type="button"
            size="sm"
            onClick={backend.requestUpload}
            disabled={!backend.hasSavedConfig}
            actionState={actionState}
            targetState="uploading"
            alsoActiveFor={["fetching_remote"]}
            icon={UploadCloud}
            activeLabel={
              fetchingRemote ? t(`${ns}.fetchingRemote`) : t(`${ns}.uploading`)
            }
            idleLabel={t(`${ns}.upload`)}
          />
          <ActionButton
            type="button"
            variant="secondary"
            size="sm"
            onClick={backend.requestDownload}
            disabled={!backend.hasSavedConfig}
            actionState={actionState}
            targetState="downloading"
            alsoActiveFor={["fetching_remote"]}
            icon={DownloadCloud}
            activeLabel={
              fetchingRemote
                ? t(`${ns}.fetchingRemote`)
                : t(`${ns}.downloading`)
            }
            idleLabel={t(`${ns}.download`)}
          />
        </div>
        {!backend.hasSavedConfig && (
          <p className="text-xs text-muted-foreground">
            {t(`${ns}.saveBeforeSync`)}
          </p>
        )}
      </div>

      <SyncUploadConfirmDialog
        open={backend.dialog === "upload"}
        ns={ns}
        detailed={backend.detailedRemoteInfo}
        targetPath={backend.remotePath}
        remoteInfo={backend.remoteInfo}
        onCancel={backend.closeDialog}
        onConfirm={backend.confirmUpload}
      />
      <SyncDownloadConfirmDialog
        open={backend.dialog === "download"}
        ns={ns}
        detailed={backend.detailedRemoteInfo}
        remoteInfo={backend.remoteInfo}
        onCancel={backend.closeDialog}
        onConfirm={backend.confirmDownload}
      />
      <NewRemoteEncryptionDialog
        open={backend.encryptionPrompt}
        busy={backend.isBusy}
        onEncrypt={(passphrase) => void backend.saveWithPassphrase(passphrase)}
        onOptOut={() => void backend.saveWithoutEncryption()}
        onCancel={backend.closeEncryptionPrompt}
      />
    </>
  );
}
