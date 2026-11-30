import { useTranslation } from "react-i18next";
import { Check, DownloadCloud, Link2, Save, UploadCloud } from "lucide-react";
import { ActionButton } from "./ActionButton";
import type { SyncAction } from "./syncFlowReducer";

interface SyncActionsProps {
  /** i18n 前缀：WebDAV 与 S3 文案结构相同 */
  i18nPrefix: "settings.webdavSync" | "settings.s3Sync";
  lastSyncDisplay: string | null | undefined;
  showAutoSyncError: boolean;
  lastError: string | null | undefined;
  actionState: SyncAction;
  dirty: boolean;
  justSaved: boolean;
  hasSavedConfig: boolean;
  onTest: () => void;
  onSave: () => void;
  onUpload: () => void;
  onDownload: () => void;
}

/**
 * 同步区块底部的状态与操作（REF-21：WebDAV 与 S3 原先各写一份，除文案前缀与
 * 处理函数外完全相同）：上次同步时间、自动同步错误、测试 / 保存与保存状态、上传 / 下载。
 */
export function SyncActions({
  i18nPrefix: p,
  lastSyncDisplay,
  showAutoSyncError,
  lastError,
  actionState,
  dirty,
  justSaved,
  hasSavedConfig,
  onTest,
  onSave,
  onUpload,
  onDownload,
}: SyncActionsProps) {
  const { t } = useTranslation();
  const fetching = actionState === "fetching_remote";
  return (
    <>
      {/* Last sync time */}
      {lastSyncDisplay && (
        <p className="text-xs text-muted-foreground">
          {t(`${p}.lastSync`, { time: lastSyncDisplay })}
        </p>
      )}
      {showAutoSyncError && (
        <div className="rounded-lg border border-red-300/70 bg-red-50/80 px-3 py-2 text-xs text-red-900 dark:border-red-500/50 dark:bg-red-950/30 dark:text-red-200">
          <p className="font-medium">{t(`${p}.autoSyncLastErrorTitle`)}</p>
          <p className="mt-1 break-all whitespace-pre-wrap">{lastError}</p>
          <p className="mt-1 text-[11px] text-red-700/90 dark:text-red-300/80">
            {t(`${p}.autoSyncLastErrorHint`)}
          </p>
        </div>
      )}

      {/* Config buttons + save status */}
      <div className="flex flex-wrap items-center gap-3 pt-2">
        <ActionButton
          type="button"
          variant="outline"
          size="sm"
          onClick={onTest}
          actionState={actionState}
          targetState="testing"
          icon={Link2}
          activeLabel={t(`${p}.testing`)}
          idleLabel={t(`${p}.test`)}
        />
        <ActionButton
          type="button"
          variant="outline"
          size="sm"
          onClick={onSave}
          actionState={actionState}
          targetState="saving"
          icon={Save}
          activeLabel={t(`${p}.saving`)}
          idleLabel={t(`${p}.save`)}
        />

        {/* Save status indicator */}
        {dirty && (
          <span className="inline-flex items-center gap-1.5 text-xs text-amber-500 dark:text-amber-400 animate-in fade-in duration-200">
            <span className="h-1.5 w-1.5 rounded-full bg-amber-500 dark:bg-amber-400" />
            {t(`${p}.unsaved`)}
          </span>
        )}
        {!dirty && justSaved && (
          <span className="inline-flex items-center gap-1.5 text-xs text-emerald-600 dark:text-emerald-400 animate-in fade-in duration-200">
            <Check className="h-3 w-3" />
            {t(`${p}.saved`)}
          </span>
        )}
      </div>

      {/* Sync buttons */}
      <div className="flex flex-wrap items-center gap-3 border-t border-border pt-4">
        <ActionButton
          type="button"
          size="sm"
          onClick={onUpload}
          disabled={!hasSavedConfig}
          actionState={actionState}
          targetState="uploading"
          alsoActiveFor={["fetching_remote"]}
          icon={UploadCloud}
          activeLabel={
            fetching ? t(`${p}.fetchingRemote`) : t(`${p}.uploading`)
          }
          idleLabel={t(`${p}.upload`)}
        />
        <ActionButton
          type="button"
          variant="secondary"
          size="sm"
          onClick={onDownload}
          disabled={!hasSavedConfig}
          actionState={actionState}
          targetState="downloading"
          alsoActiveFor={["fetching_remote"]}
          icon={DownloadCloud}
          activeLabel={
            fetching ? t(`${p}.fetchingRemote`) : t(`${p}.downloading`)
          }
          idleLabel={t(`${p}.download`)}
        />
      </div>
      {!hasSavedConfig && (
        <p className="text-xs text-muted-foreground">
          {t(`${p}.saveBeforeSync`)}
        </p>
      )}
    </>
  );
}
