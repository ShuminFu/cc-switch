import type { ReactNode } from "react";
import { AlertTriangle } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { formatDate, formatDbCompatVersion } from "./syncShared";
import type { SyncBackendState } from "./useSyncBackend";

interface WarningDialogProps {
  open: boolean;
  onClose: () => void;
  onConfirm: () => void;
  title: ReactNode;
  confirmLabel: ReactNode;
  children: ReactNode;
}

/** Destructive confirmation dialog shell shared by all sync confirmations. */
export function SyncWarningDialog({
  open,
  onClose,
  onConfirm,
  title,
  confirmLabel,
  children,
}: WarningDialogProps) {
  const { t } = useTranslation();
  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next) onClose();
      }}
    >
      <DialogContent className="max-w-sm" zIndex="alert">
        <DialogHeader className="space-y-3 border-b-0 bg-transparent pb-0">
          <DialogTitle className="flex items-center gap-2 text-lg font-semibold">
            <AlertTriangle className="h-5 w-5 text-destructive" />
            {title}
          </DialogTitle>
          <DialogDescription asChild>
            <div className="space-y-3 text-sm leading-relaxed">{children}</div>
          </DialogDescription>
        </DialogHeader>
        <DialogFooter className="flex gap-2 border-t-0 bg-transparent pt-2 sm:justify-end">
          <Button variant="outline" onClick={onClose}>
            {t("common.cancel")}
          </Button>
          <Button variant="destructive" onClick={onConfirm}>
            {confirmLabel}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

interface SnapshotDialogProps {
  backend: SyncBackendState;
  /**
   * Show the remote path, DB compat version and legacy-layout notices
   * (WebDAV reports these; the S3 dialogs historically omit them).
   */
  detailed: boolean;
}

/** Confirmation before overwriting the remote snapshot. */
export function SyncUploadDialog({
  backend,
  detailed,
  remotePath,
}: SnapshotDialogProps & { remotePath: string }) {
  const { t } = useTranslation();
  const { prefix, remoteInfo } = backend;
  const dbCompatDisplay = detailed
    ? formatDbCompatVersion(remoteInfo?.dbCompatVersion)
    : null;
  const isLegacy = detailed && remoteInfo?.layout === "legacy";

  return (
    <SyncWarningDialog
      open={backend.dialogType === "upload"}
      onClose={backend.closeDialog}
      onConfirm={backend.handleUploadConfirm}
      title={t(`${prefix}.confirmUpload.title`)}
      confirmLabel={t(`${prefix}.confirmUpload.confirm`)}
    >
      <p>{t(`${prefix}.confirmUpload.content`)}</p>
      <ul className="list-disc pl-5 space-y-1 text-muted-foreground">
        <li>{t(`${prefix}.confirmUpload.dbItem`)}</li>
        <li>{t(`${prefix}.confirmUpload.skillsItem`)}</li>
      </ul>
      <p className="text-muted-foreground">
        {t(`${prefix}.confirmUpload.targetPath`)}
        {": "}
        <code className="ml-1 text-xs bg-muted px-1.5 py-0.5 rounded-sm">
          {remotePath}
        </code>
      </p>
      {remoteInfo && (
        <div className="rounded-lg border border-border bg-muted/50 p-3 space-y-2">
          <p className="text-xs font-medium text-foreground">
            {t(`${prefix}.confirmUpload.existingData`)}
          </p>
          <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1.5 text-xs text-muted-foreground">
            <dt className="font-medium text-foreground">
              {t(`${prefix}.confirmUpload.deviceName`)}
            </dt>
            <dd>
              <code className="bg-muted px-1.5 py-0.5 rounded-sm">
                {remoteInfo.deviceName}
              </code>
            </dd>
            <dt className="font-medium text-foreground">
              {t(`${prefix}.confirmUpload.createdAt`)}
            </dt>
            <dd>{formatDate(remoteInfo.createdAt)}</dd>
            {detailed && (
              <>
                <dt className="font-medium text-foreground">
                  {t(`${prefix}.confirmUpload.path`)}
                </dt>
                <dd>
                  <code className="bg-muted px-1.5 py-0.5 rounded-sm">
                    {remoteInfo.remotePath}
                  </code>
                </dd>
              </>
            )}
            {dbCompatDisplay && (
              <>
                <dt className="font-medium text-foreground">
                  {t(`${prefix}.confirmUpload.dbCompat`)}
                </dt>
                <dd>{dbCompatDisplay}</dd>
              </>
            )}
          </dl>
        </div>
      )}
      {remoteInfo && !isLegacy && (
        <p className="text-destructive font-medium">
          {t(`${prefix}.confirmUpload.warning`)}
        </p>
      )}
      {remoteInfo && isLegacy && (
        <p className="font-medium text-amber-600 dark:text-amber-400">
          {t(`${prefix}.confirmUpload.legacyNotice`)}
        </p>
      )}
    </SyncWarningDialog>
  );
}

/** Confirmation before replacing local data with the remote snapshot. */
export function SyncDownloadDialog({ backend, detailed }: SnapshotDialogProps) {
  const { t } = useTranslation();
  const { prefix, remoteInfo } = backend;
  const dbCompatDisplay = detailed
    ? formatDbCompatVersion(remoteInfo?.dbCompatVersion)
    : null;

  return (
    <SyncWarningDialog
      open={backend.dialogType === "download"}
      onClose={backend.closeDialog}
      onConfirm={backend.handleDownloadConfirm}
      title={t(`${prefix}.confirmDownload.title`)}
      confirmLabel={t(`${prefix}.confirmDownload.confirm`)}
    >
      {remoteInfo && (
        <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1.5 text-muted-foreground">
          <dt className="font-medium text-foreground">
            {t(`${prefix}.confirmDownload.deviceName`)}
          </dt>
          <dd>
            <code className="text-xs bg-muted px-1.5 py-0.5 rounded-sm">
              {remoteInfo.deviceName}
            </code>
          </dd>
          <dt className="font-medium text-foreground">
            {t(`${prefix}.confirmDownload.createdAt`)}
          </dt>
          <dd>{formatDate(remoteInfo.createdAt)}</dd>
          {detailed && (
            <>
              <dt className="font-medium text-foreground">
                {t(`${prefix}.confirmDownload.path`)}
              </dt>
              <dd>
                <code className="text-xs bg-muted px-1.5 py-0.5 rounded-sm">
                  {remoteInfo.remotePath}
                </code>
              </dd>
            </>
          )}
          {dbCompatDisplay && (
            <>
              <dt className="font-medium text-foreground">
                {t(`${prefix}.confirmDownload.dbCompat`)}
              </dt>
              <dd>{dbCompatDisplay}</dd>
            </>
          )}
          <dt className="font-medium text-foreground">
            {t(`${prefix}.confirmDownload.artifacts`)}
          </dt>
          <dd>{remoteInfo.artifacts.join(", ")}</dd>
        </dl>
      )}
      {detailed && remoteInfo?.layout === "legacy" && (
        <p className="font-medium text-amber-600 dark:text-amber-400">
          {t(`${prefix}.confirmDownload.legacyNotice`)}
        </p>
      )}
      <p className="text-destructive font-medium">
        {t(`${prefix}.confirmDownload.warning`)}
      </p>
    </SyncWarningDialog>
  );
}

/**
 * SEC-02: the remote snapshot would point existing providers at different
 * hosts. Nothing has been applied yet; the swap only happens on approval.
 */
export function SyncEndpointReviewDialog({
  backend,
}: {
  backend: SyncBackendState;
}) {
  const { t } = useTranslation();
  const review = backend.endpointReview;
  return (
    <SyncWarningDialog
      open={backend.dialogType === "endpoint_review" && review !== null}
      onClose={backend.handleEndpointReviewCancel}
      onConfirm={backend.handleEndpointReviewConfirm}
      title={t("settings.syncEndpointChanges.reviewTitle")}
      confirmLabel={t("settings.syncEndpointChanges.reviewConfirm")}
    >
      <p>
        {t("settings.syncEndpointChanges.reviewContent", {
          count: review?.changes.length ?? 0,
        })}
      </p>
      <ul className="space-y-2" data-testid="sync-endpoint-review-list">
        {review?.changes.map((c) => (
          <li
            key={`${c.appType}:${c.providerId}`}
            className="rounded-md border border-border bg-muted/50 p-2 text-xs"
          >
            <div className="font-medium text-foreground">
              {c.providerName}{" "}
              <span className="text-muted-foreground">({c.appType})</span>
            </div>
            <div className="mt-1 break-all text-muted-foreground">
              <code>{c.before.join(", ")}</code>
              {" → "}
              <code className="text-destructive">
                {c.after.join(", ") || "—"}
              </code>
            </div>
          </li>
        ))}
      </ul>
      <p className="text-muted-foreground">
        {t("settings.syncEndpointChanges.reviewHint")}
      </p>
    </SyncWarningDialog>
  );
}
