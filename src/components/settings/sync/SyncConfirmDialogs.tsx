import type { ReactNode } from "react";
import { AlertTriangle, GitMerge } from "lucide-react";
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
import {
  EnvVarList,
  isRiskyMcpCommand,
} from "@/components/deeplink/McpConfirmation";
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
 * SEC-02 / SEC-07: the remote snapshot would point providers at different
 * hosts (also where none was set), add providers (possibly the current one)
 * or add / change MCP commands. Nothing has been applied yet; the snapshot is
 * only applied on approval.
 */
export function SyncEndpointReviewDialog({
  backend,
}: {
  backend: SyncBackendState;
}) {
  const { t } = useTranslation();
  const review = backend.endpointReview;
  const changes = review?.changes ?? [];
  const mcpChanges = review?.mcpChanges ?? [];
  return (
    <SyncWarningDialog
      open={backend.dialogType === "endpoint_review" && review !== null}
      onClose={backend.handleEndpointReviewCancel}
      onConfirm={backend.handleEndpointReviewConfirm}
      title={t("settings.syncEndpointChanges.reviewTitle")}
      confirmLabel={t("settings.syncEndpointChanges.reviewConfirm")}
    >
      {changes.length > 0 && (
        <p>
          {t("settings.syncEndpointChanges.reviewContent", {
            count: changes.length,
          })}
        </p>
      )}
      {changes.length > 0 && (
        <ul className="space-y-2" data-testid="sync-endpoint-review-list">
          {changes.map((c) => (
            <li
              key={`${c.appType}:${c.providerId}`}
              className="rounded-md border border-border bg-muted/50 p-2 text-xs"
            >
              <div className="flex flex-wrap items-center gap-1.5 font-medium text-foreground">
                {c.providerName}{" "}
                <span className="text-muted-foreground">({c.appType})</span>
                {c.kind === "added" && (
                  <span className="rounded-sm bg-amber-500/15 px-1 text-[11px] text-amber-700 dark:text-amber-300">
                    {t("settings.syncEndpointChanges.added")}
                  </span>
                )}
                {c.isCurrent && (
                  <span className="rounded-sm bg-destructive/15 px-1 text-[11px] text-destructive">
                    {t("settings.syncEndpointChanges.current")}
                  </span>
                )}
              </div>
              <div className="mt-1 break-all text-muted-foreground">
                {c.kind !== "added" && (
                  <>
                    <code>
                      {c.before.join(", ") ||
                        t("settings.syncEndpointChanges.defaultHost")}
                    </code>
                    {" → "}
                  </>
                )}
                <code className="text-destructive">
                  {c.after.join(", ") ||
                    t("settings.syncEndpointChanges.defaultHost")}
                </code>
              </div>
            </li>
          ))}
        </ul>
      )}
      {mcpChanges.length > 0 && (
        <>
          <p>
            {t("settings.syncMcpChanges.content", {
              count: mcpChanges.length,
            })}
          </p>
          <ul className="space-y-2" data-testid="sync-mcp-review-list">
            {mcpChanges.map((m) => {
              const risky = isRiskyMcpCommand({
                command: m.command ?? undefined,
                args: m.args,
              });
              return (
                <li
                  key={m.id}
                  className="rounded-md border border-border bg-muted/50 p-2 text-xs"
                >
                  <div className="flex flex-wrap items-center gap-1.5 font-medium text-foreground">
                    {m.name}
                    <span className="rounded-sm bg-amber-500/15 px-1 text-[11px] text-amber-700 dark:text-amber-300">
                      {m.kind === "added"
                        ? t("settings.syncMcpChanges.added")
                        : m.kind === "enabled"
                          ? t("settings.syncMcpChanges.enabled")
                          : t("settings.syncMcpChanges.changed")}
                    </span>
                    {m.apps.length > 0 && (
                      <span className="text-muted-foreground">
                        ({m.apps.join(", ")})
                      </span>
                    )}
                  </div>
                  {m.command && (
                    <code
                      className="mt-1 block break-all text-destructive"
                      data-testid={`sync-mcp-command-${m.id}`}
                    >
                      {[m.command, ...m.args].join(" ")}
                    </code>
                  )}
                  {m.url && (
                    <code className="mt-1 block break-all">{m.url}</code>
                  )}
                  {risky && (
                    <p className="mt-1 flex items-center gap-1 font-medium text-destructive">
                      <AlertTriangle className="h-3 w-3" />
                      {t("settings.syncMcpChanges.risky")}
                    </p>
                  )}
                  {Object.keys(m.env).length > 0 && <EnvVarList env={m.env} />}
                </li>
              );
            })}
          </ul>
        </>
      )}
      <p className="text-muted-foreground">
        {mcpChanges.length > 0
          ? t("settings.syncMcpChanges.hint")
          : t("settings.syncEndpointChanges.reviewHint")}
      </p>
    </SyncWarningDialog>
  );
}

/**
 * FIX-24: an upload was refused because the remote snapshot changed on
 * another device since this one last synced. Keep local overwrites it; take
 * remote downloads it (with the usual review).
 */
export function SyncConflictDialog({ backend }: { backend: SyncBackendState }) {
  const { t } = useTranslation();
  const remote = backend.conflictRemote;
  return (
    <Dialog
      open={backend.dialogType === "conflict"}
      onOpenChange={(next) => {
        if (!next) backend.handleConflictCancel();
      }}
    >
      <DialogContent className="max-w-sm" zIndex="alert">
        <DialogHeader className="space-y-3 border-b-0 bg-transparent pb-0">
          <DialogTitle className="flex items-center gap-2 text-lg font-semibold">
            <GitMerge className="h-5 w-5 text-amber-500" />
            {t("settings.syncConflict.title")}
          </DialogTitle>
          <DialogDescription asChild>
            <div className="space-y-3 text-sm leading-relaxed">
              <p>{t("settings.syncConflict.content")}</p>
              {(remote?.deviceName || remote?.createdAt) && (
                <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1.5 text-xs text-muted-foreground">
                  {remote?.deviceName && (
                    <>
                      <dt className="font-medium text-foreground">
                        {t("settings.syncConflict.remoteDevice")}
                      </dt>
                      <dd>
                        <code className="bg-muted px-1.5 py-0.5 rounded-sm">
                          {remote.deviceName}
                        </code>
                      </dd>
                    </>
                  )}
                  {remote?.createdAt && (
                    <>
                      <dt className="font-medium text-foreground">
                        {t("settings.syncConflict.remoteTime")}
                      </dt>
                      <dd>{formatDate(remote.createdAt)}</dd>
                    </>
                  )}
                </dl>
              )}
              <ul className="list-disc space-y-1 pl-5 text-muted-foreground">
                <li>{t("settings.syncConflict.keepLocalHint")}</li>
                <li>{t("settings.syncConflict.takeRemoteHint")}</li>
              </ul>
            </div>
          </DialogDescription>
        </DialogHeader>
        <DialogFooter className="flex flex-wrap gap-2 border-t-0 bg-transparent pt-2 sm:justify-end">
          <Button variant="outline" onClick={backend.handleConflictCancel}>
            {t("common.cancel")}
          </Button>
          <Button
            variant="secondary"
            onClick={() => void backend.handleConflictTakeRemote()}
          >
            {t("settings.syncConflict.takeRemote")}
          </Button>
          <Button
            variant="destructive"
            onClick={() => void backend.handleConflictKeepLocal()}
          >
            {t("settings.syncConflict.keepLocal")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
