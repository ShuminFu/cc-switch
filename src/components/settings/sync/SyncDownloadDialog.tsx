import { useTranslation } from "react-i18next";
import { AlertTriangle } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import type { RemoteSnapshotInfo } from "@/types";
import { formatDate } from "./format";

interface SyncDownloadDialogProps {
  i18nPrefix: "settings.webdavSync" | "settings.s3Sync";
  open: boolean;
  onClose: () => void;
  onConfirm: () => void;
  /** 将要下载的远端快照（无则不展示详情） */
  remoteInfo: RemoteSnapshotInfo | null;
  /**
   * 额外展示远端路径、数据库兼容版本与旧版布局提示（WebDAV 提供；S3 不展示）。
   * `dbCompat` 为 null 时省略该行。
   */
  remoteDetails?: { dbCompat: string | null };
}

/** 下载（覆盖本地）前的确认框（REF-21：WebDAV / S3 共用）。 */
export function SyncDownloadDialog({
  i18nPrefix: p,
  open,
  onClose,
  onConfirm,
  remoteInfo,
  remoteDetails,
}: SyncDownloadDialogProps) {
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
            {t(`${p}.confirmDownload.title`)}
          </DialogTitle>
          <DialogDescription asChild>
            <div className="space-y-3 text-sm leading-relaxed">
              {remoteInfo && (
                <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1.5 text-muted-foreground">
                  <dt className="font-medium text-foreground">
                    {t(`${p}.confirmDownload.deviceName`)}
                  </dt>
                  <dd>
                    <code className="text-xs bg-muted px-1.5 py-0.5 rounded">
                      {remoteInfo.deviceName}
                    </code>
                  </dd>
                  <dt className="font-medium text-foreground">
                    {t(`${p}.confirmDownload.createdAt`)}
                  </dt>
                  <dd>{formatDate(remoteInfo.createdAt)}</dd>
                  {remoteDetails && (
                    <>
                      <dt className="font-medium text-foreground">
                        {t(`${p}.confirmDownload.path`)}
                      </dt>
                      <dd>
                        <code className="text-xs bg-muted px-1.5 py-0.5 rounded">
                          {remoteInfo.remotePath}
                        </code>
                      </dd>
                      {remoteDetails.dbCompat && (
                        <>
                          <dt className="font-medium text-foreground">
                            {t(`${p}.confirmDownload.dbCompat`)}
                          </dt>
                          <dd>{remoteDetails.dbCompat}</dd>
                        </>
                      )}
                    </>
                  )}
                  <dt className="font-medium text-foreground">
                    {t(`${p}.confirmDownload.artifacts`)}
                  </dt>
                  <dd>{remoteInfo.artifacts.join(", ")}</dd>
                </dl>
              )}
              {remoteDetails && remoteInfo?.layout === "legacy" && (
                <p className="font-medium text-amber-600 dark:text-amber-400">
                  {t(`${p}.confirmDownload.legacyNotice`)}
                </p>
              )}
              <p className="text-destructive font-medium">
                {t(`${p}.confirmDownload.warning`)}
              </p>
            </div>
          </DialogDescription>
        </DialogHeader>
        <DialogFooter className="flex gap-2 border-t-0 bg-transparent pt-2 sm:justify-end">
          <Button variant="outline" onClick={onClose}>
            {t("common.cancel")}
          </Button>
          <Button variant="destructive" onClick={onConfirm}>
            {t(`${p}.confirmDownload.confirm`)}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
