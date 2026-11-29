import { Check, DownloadCloud, Link2, Save, UploadCloud } from "lucide-react";
import { useTranslation } from "react-i18next";
import { ActionButton } from "./syncShared";
import type { SyncBackendState } from "./useSyncBackend";

interface SyncStatusProps {
  backend: SyncBackendState;
  lastSyncDisplay: string | null;
  showAutoSyncError: boolean;
  lastError?: string;
}

/** Last sync time and the last auto-sync error, if any. */
export function SyncStatus({
  backend,
  lastSyncDisplay,
  showAutoSyncError,
  lastError,
}: SyncStatusProps) {
  const { t } = useTranslation();
  const { prefix } = backend;
  return (
    <>
      {lastSyncDisplay && (
        <p className="text-xs text-muted-foreground">
          {t(`${prefix}.lastSync`, { time: lastSyncDisplay })}
        </p>
      )}
      {showAutoSyncError && (
        <div className="rounded-lg border border-red-300/70 bg-red-50/80 px-3 py-2 text-xs text-red-900 dark:border-red-500/50 dark:bg-red-950/30 dark:text-red-200">
          <p className="font-medium">{t(`${prefix}.autoSyncLastErrorTitle`)}</p>
          <p className="mt-1 break-all whitespace-pre-wrap">{lastError}</p>
          <p className="mt-1 text-[11px] text-red-700/90 dark:text-red-300/80">
            {t(`${prefix}.autoSyncLastErrorHint`)}
          </p>
        </div>
      )}
    </>
  );
}

interface SyncActionsProps {
  backend: SyncBackendState;
  hasSavedConfig: boolean;
}

/** Test / save buttons with save status, then upload / download buttons. */
export function SyncActions({ backend, hasSavedConfig }: SyncActionsProps) {
  const { t } = useTranslation();
  const { prefix, actionState, dirty, justSaved } = backend;
  return (
    <>
      {/* Config buttons + save status */}
      <div className="flex flex-wrap items-center gap-3 pt-2">
        <ActionButton
          type="button"
          variant="outline"
          size="sm"
          onClick={backend.handleTest}
          actionState={actionState}
          targetState="testing"
          icon={Link2}
          activeLabel={t(`${prefix}.testing`)}
          idleLabel={t(`${prefix}.test`)}
        />
        <ActionButton
          type="button"
          variant="outline"
          size="sm"
          onClick={backend.handleSave}
          actionState={actionState}
          targetState="saving"
          icon={Save}
          activeLabel={t(`${prefix}.saving`)}
          idleLabel={t(`${prefix}.save`)}
        />

        {/* Save status indicator */}
        {dirty && (
          <span className="inline-flex items-center gap-1.5 text-xs text-amber-500 dark:text-amber-400 animate-in fade-in duration-200">
            <span className="h-1.5 w-1.5 rounded-full bg-amber-500 dark:bg-amber-400" />
            {t(`${prefix}.unsaved`)}
          </span>
        )}
        {!dirty && justSaved && (
          <span className="inline-flex items-center gap-1.5 text-xs text-emerald-600 dark:text-emerald-400 animate-in fade-in duration-200">
            <Check className="h-3 w-3" />
            {t(`${prefix}.saved`)}
          </span>
        )}
      </div>

      {/* Sync buttons */}
      <div className="flex flex-wrap items-center gap-3 border-t border-border pt-4">
        <ActionButton
          type="button"
          size="sm"
          onClick={backend.handleUploadClick}
          disabled={!hasSavedConfig}
          actionState={actionState}
          targetState="uploading"
          alsoActiveFor={["fetching_remote"]}
          icon={UploadCloud}
          activeLabel={
            actionState === "fetching_remote"
              ? t(`${prefix}.fetchingRemote`)
              : t(`${prefix}.uploading`)
          }
          idleLabel={t(`${prefix}.upload`)}
        />
        <ActionButton
          type="button"
          variant="secondary"
          size="sm"
          onClick={backend.handleDownloadClick}
          disabled={!hasSavedConfig}
          actionState={actionState}
          targetState="downloading"
          alsoActiveFor={["fetching_remote"]}
          icon={DownloadCloud}
          activeLabel={
            actionState === "fetching_remote"
              ? t(`${prefix}.fetchingRemote`)
              : t(`${prefix}.downloading`)
          }
          idleLabel={t(`${prefix}.download`)}
        />
      </div>
      {!hasSavedConfig && (
        <p className="text-xs text-muted-foreground">
          {t(`${prefix}.saveBeforeSync`)}
        </p>
      )}
    </>
  );
}
