/** Upload / download confirmations of a cloud sync backend (CCS-609). */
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
import { formatDbCompatVersion } from "@/hooks/useSyncBackend";
import type { RemoteSnapshotInfo } from "@/types";
import { appLocale } from "@/lib/intlFormat";

/** Format an RFC 3339 date string for display; falls back to raw string. */
function formatDate(rfc3339: string): string {
  const d = new Date(rfc3339);
  return Number.isNaN(d.getTime()) ? rfc3339 : d.toLocaleString(appLocale());
}

interface ConfirmShellProps {
  open: boolean;
  /** i18n prefix holding `title` and `confirm`. */
  prefix: string;
  onCancel: () => void;
  onConfirm: () => void;
  children: ReactNode;
}

function ConfirmShell({
  open,
  prefix,
  onCancel,
  onConfirm,
  children,
}: ConfirmShellProps) {
  const { t } = useTranslation();
  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next) onCancel();
      }}
    >
      <DialogContent className="max-w-sm" zIndex="alert">
        <DialogHeader className="space-y-3 border-b-0 bg-transparent pb-0">
          <DialogTitle className="flex items-center gap-2 text-lg font-semibold">
            <AlertTriangle className="h-5 w-5 text-destructive" />
            {t(`${prefix}.title`)}
          </DialogTitle>
          <DialogDescription asChild>
            <div className="space-y-3 text-sm leading-relaxed">{children}</div>
          </DialogDescription>
        </DialogHeader>
        <DialogFooter className="flex gap-2 border-t-0 bg-transparent pt-2 sm:justify-end">
          <Button variant="outline" onClick={onCancel}>
            {t("common.cancel")}
          </Button>
          <Button variant="destructive" onClick={onConfirm}>
            {t(`${prefix}.confirm`)}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

interface RemoteInfoListProps {
  /** i18n prefix of the dialog (`<ns>.confirmUpload` / `<ns>.confirmDownload`). */
  prefix: string;
  info: RemoteSnapshotInfo;
  /** Include the remote path and database version. */
  detailed: boolean;
  /** Include the artifact list. */
  artifacts: boolean;
  className: string;
  codeClassName: string;
}

function RemoteInfoList({
  prefix,
  info,
  detailed,
  artifacts,
  className,
  codeClassName,
}: RemoteInfoListProps) {
  const { t } = useTranslation();
  const dbCompat = detailed
    ? formatDbCompatVersion(info.dbCompatVersion)
    : null;
  const term = (key: string) => (
    <dt className="font-medium text-foreground">{t(`${prefix}.${key}`)}</dt>
  );
  return (
    <dl className={className}>
      {term("deviceName")}
      <dd>
        <code className={codeClassName}>{info.deviceName}</code>
      </dd>
      {term("createdAt")}
      <dd>{formatDate(info.createdAt)}</dd>
      {detailed && (
        <>
          {term("path")}
          <dd>
            <code className={codeClassName}>{info.remotePath}</code>
          </dd>
        </>
      )}
      {dbCompat && (
        <>
          {term("dbCompat")}
          <dd>{dbCompat}</dd>
        </>
      )}
      {artifacts && (
        <>
          {term("artifacts")}
          <dd>{info.artifacts.join(", ")}</dd>
        </>
      )}
    </dl>
  );
}

interface SyncConfirmDialogProps {
  open: boolean;
  /** i18n namespace of the backend. */
  ns: string;
  /** Show remote path, database version and legacy-layout notices. */
  detailed: boolean;
  remoteInfo: RemoteSnapshotInfo | null;
  onCancel: () => void;
  onConfirm: () => void;
}

export function SyncUploadConfirmDialog({
  open,
  ns,
  detailed,
  targetPath,
  remoteInfo,
  onCancel,
  onConfirm,
}: SyncConfirmDialogProps & { targetPath: string }) {
  const { t } = useTranslation();
  const prefix = `${ns}.confirmUpload`;
  const legacy = detailed && remoteInfo?.layout === "legacy";
  return (
    <ConfirmShell
      open={open}
      prefix={prefix}
      onCancel={onCancel}
      onConfirm={onConfirm}
    >
      <p>{t(`${prefix}.content`)}</p>
      <ul className="list-disc pl-5 space-y-1 text-muted-foreground">
        <li>{t(`${prefix}.dbItem`)}</li>
        <li>{t(`${prefix}.skillsItem`)}</li>
      </ul>
      <p className="text-muted-foreground">
        {t(`${prefix}.targetPath`)}
        {": "}
        <code className="ml-1 text-xs bg-muted px-1.5 py-0.5 rounded">
          {targetPath}
        </code>
      </p>
      {remoteInfo && (
        <div className="rounded-lg border border-border bg-muted/50 p-3 space-y-2">
          <p className="text-xs font-medium text-foreground">
            {t(`${prefix}.existingData`)}
          </p>
          <RemoteInfoList
            prefix={prefix}
            info={remoteInfo}
            detailed={detailed}
            artifacts={false}
            className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1.5 text-xs text-muted-foreground"
            codeClassName="bg-muted px-1.5 py-0.5 rounded"
          />
        </div>
      )}
      {remoteInfo && !legacy && (
        <p className="text-destructive font-medium">{t(`${prefix}.warning`)}</p>
      )}
      {remoteInfo && legacy && (
        <p className="font-medium text-amber-600 dark:text-amber-400">
          {t(`${prefix}.legacyNotice`)}
        </p>
      )}
    </ConfirmShell>
  );
}

export function SyncDownloadConfirmDialog({
  open,
  ns,
  detailed,
  remoteInfo,
  onCancel,
  onConfirm,
}: SyncConfirmDialogProps) {
  const { t } = useTranslation();
  const prefix = `${ns}.confirmDownload`;
  return (
    <ConfirmShell
      open={open}
      prefix={prefix}
      onCancel={onCancel}
      onConfirm={onConfirm}
    >
      {remoteInfo && (
        <RemoteInfoList
          prefix={prefix}
          info={remoteInfo}
          detailed={detailed}
          artifacts
          className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1.5 text-muted-foreground"
          codeClassName="text-xs bg-muted px-1.5 py-0.5 rounded"
        />
      )}
      {detailed && remoteInfo?.layout === "legacy" && (
        <p className="font-medium text-amber-600 dark:text-amber-400">
          {t(`${prefix}.legacyNotice`)}
        </p>
      )}
      <p className="text-destructive font-medium">{t(`${prefix}.warning`)}</p>
    </ConfirmShell>
  );
}
