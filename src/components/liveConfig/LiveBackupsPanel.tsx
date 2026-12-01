import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Loader2 } from "lucide-react";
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
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import {
  liveConfigApi,
  type LiveFileDiff,
  type LiveBackupEntry,
} from "@/lib/api/liveConfig";
import type { AppId } from "@/lib/api";
import { extractErrorMessage } from "@/utils/errorUtils";
import { DiffView, fileName } from "./DiffView";
import { queryKeys } from "@/lib/query/keys";

export const BACKUP_APPS: AppId[] = [
  "claude",
  "codex",
  "gemini",
  "grokbuild",
  "opencode",
  "openclaw",
  "hermes",
];

export function formatBytes(size: number): string {
  if (size < 1024) return `${size} B`;
  return `${(size / 1024).toFixed(1)} KB`;
}

interface Selected {
  path: string;
  backup: LiveBackupEntry;
}

/**
 * LIVE-F3: per app and file, the snapshots taken before each overwrite, with
 * a diff against the current file and confirmed one-click restore.
 */
export function LiveBackupsPanel() {
  const { t, i18n } = useTranslation();
  const queryClient = useQueryClient();
  const [appId, setAppId] = useState<AppId>("claude");
  const [diff, setDiff] = useState<LiveFileDiff | null>(null);
  const [restoreTarget, setRestoreTarget] = useState<Selected | null>(null);
  const [loadingDiff, setLoadingDiff] = useState<string | null>(null);

  const queryKey = queryKeys.liveConfigBackups(appId);
  const { data: files = [], isLoading } = useQuery({
    queryKey,
    queryFn: () => liveConfigApi.listBackups(appId),
  });

  const showDiff = async ({ path, backup }: Selected) => {
    setLoadingDiff(backup.id);
    try {
      setDiff(await liveConfigApi.diffBackup(appId, path, backup.id));
    } catch (error) {
      toast.error(extractErrorMessage(error));
    } finally {
      setLoadingDiff(null);
    }
  };

  const restore = async () => {
    if (!restoreTarget) return;
    const { path, backup } = restoreTarget;
    try {
      await liveConfigApi.restoreBackup(appId, path, backup.id);
      toast.success(t("liveConfig.backups.restored", { file: fileName(path) }));
    } catch (error) {
      toast.error(extractErrorMessage(error));
    } finally {
      setRestoreTarget(null);
      await queryClient.invalidateQueries({
        queryKey: queryKeys.liveConfigAll,
      });
    }
  };

  const formatTime = (ms: number) =>
    new Date(ms).toLocaleString(i18n.language || undefined);

  return (
    <div className="space-y-3">
      <div className="flex items-center justify-between gap-3">
        <p className="text-sm text-muted-foreground">
          {t("liveConfig.backups.description")}
        </p>
        <Select value={appId} onValueChange={(v) => setAppId(v as AppId)}>
          <SelectTrigger
            className="w-40"
            aria-label={t("liveConfig.backups.app")}
          >
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {BACKUP_APPS.map((app) => (
              <SelectItem key={app} value={app}>
                {t(`apps.${app}`)}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </div>

      {isLoading && <Loader2 className="h-4 w-4 animate-spin" />}
      {files.map((file) => (
        <div key={file.path} className="rounded-lg border border-border">
          <div
            className="px-3 py-2 text-xs font-mono truncate bg-muted/40"
            title={file.path}
          >
            {file.path}
            {!file.exists && (
              <span className="ml-2 text-amber-600">
                {t("liveConfig.backups.missingFile")}
              </span>
            )}
          </div>
          {file.backups.length === 0 ? (
            <p className="px-3 py-2 text-xs text-muted-foreground">
              {t("liveConfig.backups.none")}
            </p>
          ) : (
            <ul className="divide-y divide-border">
              {file.backups.map((backup) => (
                <li
                  key={backup.id}
                  className="flex items-center justify-between gap-2 px-3 py-1.5 text-sm"
                >
                  <span>
                    {formatTime(backup.createdAt)}
                    <span className="ml-2 text-xs text-muted-foreground">
                      {formatBytes(backup.size)}
                    </span>
                  </span>
                  <span className="flex gap-1">
                    <Button
                      size="sm"
                      variant="ghost"
                      disabled={loadingDiff === backup.id}
                      onClick={() => void showDiff({ path: file.path, backup })}
                    >
                      {t("liveConfig.backups.viewDiff")}
                    </Button>
                    <Button
                      size="sm"
                      variant="outline"
                      onClick={() =>
                        setRestoreTarget({ path: file.path, backup })
                      }
                    >
                      {t("liveConfig.backups.restore")}
                    </Button>
                  </span>
                </li>
              ))}
            </ul>
          )}
        </div>
      ))}

      <Dialog open={diff !== null} onOpenChange={(o) => !o && setDiff(null)}>
        <DialogContent className="max-w-3xl" zIndex="nested">
          <DialogHeader>
            <DialogTitle>{t("liveConfig.backups.diffTitle")}</DialogTitle>
          </DialogHeader>
          <div className="max-h-[60vh] overflow-y-auto px-6 py-4">
            {diff && <DiffView diff={diff} />}
          </div>
          <DialogFooter>
            <Button variant="outline" onClick={() => setDiff(null)}>
              {t("common.close")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <ConfirmDialog
        isOpen={restoreTarget !== null}
        title={t("liveConfig.backups.restoreTitle")}
        message={t("liveConfig.backups.restoreMessage", {
          file: restoreTarget ? fileName(restoreTarget.path) : "",
          time: restoreTarget ? formatTime(restoreTarget.backup.createdAt) : "",
        })}
        confirmText={t("liveConfig.backups.restore")}
        onConfirm={restore}
        onCancel={() => setRestoreTarget(null)}
      />
    </div>
  );
}
