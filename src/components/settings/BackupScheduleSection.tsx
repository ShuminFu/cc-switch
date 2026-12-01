/**
 * Scheduled / remote backups (CCS-721): remote upload toggle, last-backup
 * status, "back up now" and import of a downloaded encrypted remote copy.
 * Rendered inside the backup accordion (settings chunk, not startup).
 */
import { lazy, Suspense } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAppMutation } from "@/lib/query/useAppMutation";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { CloudUpload, FileLock2, PlayCircle } from "lucide-react";
import { Button } from "@/components/ui/button";
import { ToggleRow } from "@/components/ui/toggle-row";
import { backupScheduleApi } from "@/lib/api/backupSchedule";
import { queryKeys } from "@/lib/query/keys";
import { extractErrorMessage } from "@/utils/errorUtils";
import { appLocale } from "@/lib/intlFormat";
import { withFeatureLocale } from "@/i18n/featureLocales";

// CCS-1318: full export / restore, lazy with its feature locale.
const FullBackupSection = lazy(
  withFeatureLocale("fullBackup", () =>
    import("./FullBackupSection").then((m) => ({
      default: m.FullBackupSection,
    })),
  ),
);

interface BackupScheduleSectionProps {
  remoteUpload: boolean;
  onRemoteUploadChange: (value: boolean) => void;
}

function formatTime(iso?: string): string | null {
  if (!iso) return null;
  const date = new Date(iso);
  return Number.isNaN(date.getTime()) ? iso : date.toLocaleString(appLocale());
}

export function BackupScheduleSection({
  remoteUpload,
  onRemoteUploadChange,
}: BackupScheduleSectionProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: status } = useQuery({
    queryKey: queryKeys.backupScheduleStatus,
    queryFn: () => backupScheduleApi.status(),
    refetchInterval: 60_000,
  });

  const refresh = async () => {
    await queryClient.invalidateQueries({
      queryKey: queryKeys.backupScheduleStatus,
    });
    await queryClient.invalidateQueries({ queryKey: queryKeys.dbBackups });
  };

  const runNow = useAppMutation({
    mutationFn: () => backupScheduleApi.runNow(),
    onSuccess: async (next) => {
      await refresh();
      if (next.lastRemoteError && remoteUpload) {
        toast.warning(t("settings.backupSchedule.remoteFailed"), {
          description: next.lastRemoteError,
        });
      } else {
        toast.success(t("settings.backupManager.createSuccess"));
      }
    },
    onError: (error) => toast.error(extractErrorMessage(error)),
  });

  const importEncrypted = useAppMutation({
    mutationFn: () => backupScheduleApi.importEncrypted(),
    onSuccess: async (name) => {
      if (!name) return;
      await refresh();
      toast.success(t("settings.backupSchedule.importSuccess", { name }));
    },
    onError: (error) => toast.error(extractErrorMessage(error)),
  });

  const lastBackup = formatTime(status?.lastBackupAt);
  const nextDue = formatTime(status?.nextDueAt);
  const lastRemote = formatTime(status?.lastRemoteAt);

  return (
    <div className="space-y-3" data-testid="backup-schedule-section">
      <ToggleRow
        anchor="backupRemoteUpload"
        icon={<CloudUpload className="h-4 w-4 text-primary" />}
        title={t("settings.backupSchedule.remoteUpload")}
        description={t("settings.backupSchedule.remoteUploadHint")}
        checked={remoteUpload}
        onCheckedChange={onRemoteUploadChange}
      />
      <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-xs">
        <dt className="text-muted-foreground">
          {t("settings.backupSchedule.lastBackup")}
        </dt>
        <dd data-testid="backup-last">
          {lastBackup ?? t("settings.backupSchedule.never")}
        </dd>
        {nextDue && (
          <>
            <dt className="text-muted-foreground">
              {t("settings.backupSchedule.nextDue")}
            </dt>
            <dd>{nextDue}</dd>
          </>
        )}
        {status?.lastError && (
          <>
            <dt className="text-destructive">
              {t("settings.backupSchedule.lastError")}
            </dt>
            <dd className="text-destructive break-all">{status.lastError}</dd>
          </>
        )}
        {remoteUpload && (
          <>
            <dt className="text-muted-foreground">
              {t("settings.backupSchedule.lastRemote")}
            </dt>
            <dd data-testid="backup-last-remote">
              {lastRemote
                ? `${lastRemote} (${status?.lastRemoteTarget ?? ""})`
                : t("settings.backupSchedule.never")}
            </dd>
          </>
        )}
        {remoteUpload && status?.lastRemoteError && (
          <>
            <dt className="text-destructive">
              {t("settings.backupSchedule.remoteError")}
            </dt>
            <dd className="text-destructive break-all">
              {status.lastRemoteError}
            </dd>
          </>
        )}
      </dl>
      <div className="flex flex-wrap gap-2">
        <Button
          variant="outline"
          size="sm"
          className="h-7 px-2 text-xs"
          disabled={runNow.isPending}
          onClick={() => runNow.mutate()}
        >
          <PlayCircle className="mr-1 h-3 w-3" />
          {t("settings.backupSchedule.runNow")}
        </Button>
        <Button
          variant="outline"
          size="sm"
          className="h-7 px-2 text-xs"
          disabled={importEncrypted.isPending}
          onClick={() => importEncrypted.mutate()}
        >
          <FileLock2 className="mr-1 h-3 w-3" />
          {t("settings.backupSchedule.importEncrypted")}
        </Button>
      </div>
      <Suspense fallback={null}>
        <FullBackupSection />
      </Suspense>
    </div>
  );
}
