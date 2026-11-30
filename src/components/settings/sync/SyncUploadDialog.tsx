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

interface SyncUploadDialogProps {
  i18nPrefix: "settings.webdavSync" | "settings.s3Sync";
  open: boolean;
  onClose: () => void;
  onConfirm: () => void;
  /** 本次上传的目标路径 */
  targetPath: string;
  /** 远端已有快照（无则为 null） */
  remoteInfo: RemoteSnapshotInfo | null;
  /**
   * 额外展示远端路径与数据库兼容版本（WebDAV 提供；S3 不展示）。
   * `dbCompat` 为 null 时省略该行。
   */
  remoteDetails?: { dbCompat: string | null };
  /** 远端为旧版布局：以提示替代覆盖警告（仅 WebDAV） */
  isLegacy?: boolean;
}

/**
 * 上传前的确认框（REF-21：WebDAV 与 S3 原先各写一份，文案前缀与 WebDAV 独有的
 * 远端路径 / 兼容版本 / 旧版布局提示之外完全相同）。
 */
export function SyncUploadDialog({
  i18nPrefix: p,
  open,
  onClose,
  onConfirm,
  targetPath,
  remoteInfo,
  remoteDetails,
  isLegacy = false,
}: SyncUploadDialogProps) {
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
            {t(`${p}.confirmUpload.title`)}
          </DialogTitle>
          <DialogDescription asChild>
            <div className="space-y-3 text-sm leading-relaxed">
              <p>{t(`${p}.confirmUpload.content`)}</p>
              <ul className="list-disc pl-5 space-y-1 text-muted-foreground">
                <li>{t(`${p}.confirmUpload.dbItem`)}</li>
                <li>{t(`${p}.confirmUpload.skillsItem`)}</li>
              </ul>
              <p className="text-muted-foreground">
                {t(`${p}.confirmUpload.targetPath`)}
                {": "}
                <code className="ml-1 text-xs bg-muted px-1.5 py-0.5 rounded">
                  {targetPath}
                </code>
              </p>
              {remoteInfo && (
                <div className="rounded-lg border border-border bg-muted/50 p-3 space-y-2">
                  <p className="text-xs font-medium text-foreground">
                    {t(`${p}.confirmUpload.existingData`)}
                  </p>
                  <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1.5 text-xs text-muted-foreground">
                    <dt className="font-medium text-foreground">
                      {t(`${p}.confirmUpload.deviceName`)}
                    </dt>
                    <dd>
                      <code className="bg-muted px-1.5 py-0.5 rounded">
                        {remoteInfo.deviceName}
                      </code>
                    </dd>
                    <dt className="font-medium text-foreground">
                      {t(`${p}.confirmUpload.createdAt`)}
                    </dt>
                    <dd>{formatDate(remoteInfo.createdAt)}</dd>
                    {remoteDetails && (
                      <>
                        <dt className="font-medium text-foreground">
                          {t(`${p}.confirmUpload.path`)}
                        </dt>
                        <dd>
                          <code className="bg-muted px-1.5 py-0.5 rounded">
                            {remoteInfo.remotePath}
                          </code>
                        </dd>
                        {remoteDetails.dbCompat && (
                          <>
                            <dt className="font-medium text-foreground">
                              {t(`${p}.confirmUpload.dbCompat`)}
                            </dt>
                            <dd>{remoteDetails.dbCompat}</dd>
                          </>
                        )}
                      </>
                    )}
                  </dl>
                </div>
              )}
              {remoteInfo && !isLegacy && (
                <p className="text-destructive font-medium">
                  {t(`${p}.confirmUpload.warning`)}
                </p>
              )}
              {remoteInfo && isLegacy && (
                <p className="font-medium text-amber-600 dark:text-amber-400">
                  {t(`${p}.confirmUpload.legacyNotice`)}
                </p>
              )}
            </div>
          </DialogDescription>
        </DialogHeader>
        <DialogFooter className="flex gap-2 border-t-0 bg-transparent pt-2 sm:justify-end">
          <Button variant="outline" onClick={onClose}>
            {t("common.cancel")}
          </Button>
          <Button variant="destructive" onClick={onConfirm}>
            {t(`${p}.confirmUpload.confirm`)}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
