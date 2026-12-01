import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Loader2, RefreshCw } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { settingsApi, type StorageStats } from "@/lib/api/settings";
import { notifyError } from "@/lib/errors/notify";

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024)
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

interface StorageSectionProps {
  requestLogRetainDays?: number;
  streamCheckRetainDays?: number;
  rollupRetainMonths?: number;
  backupExcludeLogs?: boolean;
  onSettingsChange: (updates: {
    backupExcludeLogs?: boolean;
    requestLogRetainDays?: number;
    streamCheckRetainDays?: number;
    rollupRetainMonths?: number;
  }) => void;
}

const STORAGE_KEY = ["storageStats"] as const;

/** 数据库占用、保留期与手动压缩（DB-05 / DB-F2） */
export function StorageSection({
  requestLogRetainDays,
  streamCheckRetainDays,
  rollupRetainMonths,
  backupExcludeLogs,
  onSettingsChange,
}: StorageSectionProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [compacting, setCompacting] = useState(false);
  const [cleaning, setCleaning] = useState(false);
  const { data: stats, refetch } = useQuery<StorageStats>({
    queryKey: STORAGE_KEY,
    queryFn: () => settingsApi.getStorageStats(),
    staleTime: 30_000,
  });

  const handleCompact = async () => {
    setCompacting(true);
    try {
      const before = stats?.dbBytes ?? 0;
      const after = await settingsApi.compactDatabase();
      queryClient.setQueryData(STORAGE_KEY, after);
      toast.success(
        t("settings.storage.compactSuccess", {
          saved: formatBytes(Math.max(0, before - after.dbBytes)),
        }),
        { closeButton: true },
      );
    } catch (error) {
      notifyError(t("settings.storage.compactFailed"), error);
    } finally {
      setCompacting(false);
    }
  };

  const handleCleanup = async () => {
    setCleaning(true);
    try {
      const report = await settingsApi.runStorageMaintenance();
      queryClient.setQueryData(STORAGE_KEY, report.stats);
      if (report.reclaimedRows > 0) {
        toast.success(
          t("settings.storage.runNowSuccess", {
            count: report.reclaimedRows,
          }),
          { closeButton: true },
        );
      } else {
        toast.info(t("settings.storage.runNowNothing"));
      }
    } catch (error) {
      notifyError(t("settings.storage.runNowFailed"), error);
    } finally {
      setCleaning(false);
    }
  };

  const busy = compacting || cleaning;

  return (
    <div className="space-y-3 rounded-lg border border-border/60 p-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h4 className="text-sm font-medium">{t("settings.storage.title")}</h4>
        <div className="flex items-center gap-1.5">
          <Button
            variant="ghost"
            size="icon"
            className="h-7 w-7"
            aria-label={t("settings.storage.refresh")}
            title={t("settings.storage.refresh")}
            disabled={busy}
            onClick={() => void refetch()}
          >
            <RefreshCw className="h-3.5 w-3.5" />
          </Button>
          <Button
            variant="outline"
            size="sm"
            className="h-7 px-2 text-xs"
            disabled={busy}
            onClick={() => void handleCleanup()}
          >
            {cleaning ? (
              <Loader2 className="mr-1 h-3.5 w-3.5 animate-spin" />
            ) : null}
            {t("settings.storage.runNow")}
          </Button>
          <Button
            variant="outline"
            size="sm"
            className="h-7 px-2 text-xs"
            disabled={busy}
            onClick={() => void handleCompact()}
          >
            {compacting ? (
              <Loader2 className="mr-1 h-3.5 w-3.5 animate-spin" />
            ) : null}
            {t("settings.storage.compact")}
          </Button>
        </div>
      </div>
      {stats ? (
        <dl className="grid grid-cols-2 gap-x-4 gap-y-1 text-xs text-muted-foreground">
          <dt>{t("settings.storage.database")}</dt>
          <dd className="text-right font-mono">{formatBytes(stats.dbBytes)}</dd>
          <dt>{t("settings.storage.wal")}</dt>
          <dd className="text-right font-mono">
            {formatBytes(stats.walBytes)}
          </dd>
          <dt>{t("settings.storage.backups")}</dt>
          <dd className="text-right font-mono">
            {formatBytes(stats.backupsBytes)} ({stats.backupCount})
          </dd>
          <dt>{t("settings.storage.requestLogs")}</dt>
          <dd className="text-right font-mono">
            {stats.requestLogRows.toLocaleString()}
          </dd>
          <dt>{t("settings.storage.oldestLog")}</dt>
          <dd className="text-right font-mono">
            {stats.oldestRequestLogAt
              ? new Date(stats.oldestRequestLogAt * 1000).toLocaleDateString()
              : t("settings.storage.none")}
          </dd>
          <dt>{t("settings.storage.streamChecks")}</dt>
          <dd className="text-right font-mono">
            {stats.streamCheckRows.toLocaleString()}
          </dd>
          <dt>{t("settings.storage.rollups")}</dt>
          <dd className="text-right font-mono">
            {stats.rollupRows.toLocaleString()}
          </dd>
        </dl>
      ) : null}
      <div className="grid grid-cols-2 gap-3">
        <div className="space-y-1">
          <Label className="text-xs">
            {t("settings.storage.requestLogRetain")}
          </Label>
          <Select
            value={String(requestLogRetainDays ?? 30)}
            onValueChange={(v) =>
              onSettingsChange({ requestLogRetainDays: Number(v) })
            }
          >
            <SelectTrigger className="h-8">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {[7, 14, 30, 60, 90, 180, 365].map((d) => (
                <SelectItem key={d} value={String(d)}>
                  {t("settings.storage.days", { count: d })}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
        <div className="space-y-1">
          <Label className="text-xs">
            {t("settings.storage.streamCheckRetain")}
          </Label>
          <Select
            value={String(streamCheckRetainDays ?? 7)}
            onValueChange={(v) =>
              onSettingsChange({ streamCheckRetainDays: Number(v) })
            }
          >
            <SelectTrigger className="h-8">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {[1, 3, 7, 14, 30].map((d) => (
                <SelectItem key={d} value={String(d)}>
                  {t("settings.storage.days", { count: d })}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
        <div className="space-y-1">
          <Label className="text-xs">
            {t("settings.storage.rollupRetain")}
          </Label>
          <Select
            value={String(rollupRetainMonths ?? 0)}
            onValueChange={(v) =>
              onSettingsChange({ rollupRetainMonths: Number(v) })
            }
          >
            <SelectTrigger className="h-8">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="0">{t("settings.storage.forever")}</SelectItem>
              {[6, 12, 24, 36].map((m) => (
                <SelectItem key={m} value={String(m)}>
                  {t("settings.storage.months", { count: m })}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
      </div>
      <div className="flex items-center justify-between gap-3">
        <Label htmlFor="backup-exclude-logs" className="text-xs">
          {t("settings.storage.backupExcludeLogs")}
        </Label>
        <Switch
          id="backup-exclude-logs"
          checked={backupExcludeLogs ?? false}
          onCheckedChange={(checked) =>
            onSettingsChange({ backupExcludeLogs: checked })
          }
        />
      </div>
      <p className="text-[11px] text-muted-foreground">
        {t("settings.storage.retainHint")}
      </p>
    </div>
  );
}
