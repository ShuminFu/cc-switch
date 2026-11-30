import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import {
  useRetention,
  useSaveRetention,
  useStorageInfo,
  useVacuum,
} from "@/lib/query/usageControls";

export const MIN_RETENTION_DAYS = 7;
export const MAX_RETENTION_DAYS = 3650;

/** Human-readable byte size (B, KB, MB, GB). */
export function formatBytes(bytes: number): string {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${unit === 0 ? value : value.toFixed(1)} ${units[unit]}`;
}

/** CO-10: raw-log retention, table sizes and VACUUM. */
export function StoragePanel() {
  const { t, i18n } = useTranslation();
  const { data: retention } = useRetention();
  const saveRetention = useSaveRetention();
  const { data: info } = useStorageInfo();
  const vacuum = useVacuum();
  const [days, setDays] = useState("");

  useEffect(() => {
    if (retention) setDays(String(retention.rawLogDays));
  }, [retention]);

  const parsed = Number(days);
  const valid =
    Number.isInteger(parsed) &&
    parsed >= MIN_RETENTION_DAYS &&
    parsed <= MAX_RETENTION_DAYS;

  const apply = () =>
    saveRetention.mutate(
      { rawLogDays: parsed },
      {
        onSuccess: (pruned) =>
          toast.success(t("usage.storage.retentionSaved", { count: pruned })),
      },
    );

  const runVacuum = () =>
    vacuum.mutate(undefined, {
      onSuccess: (freed) =>
        toast.success(
          t("usage.storage.vacuumDone", { size: formatBytes(freed) }),
        ),
    });

  return (
    <div className="space-y-4" data-testid="storage-panel">
      <div className="flex flex-wrap items-end gap-2">
        <label className="space-y-1 text-xs">
          <span>{t("usage.storage.retentionDays")}</span>
          <Input
            type="number"
            min={MIN_RETENTION_DAYS}
            max={MAX_RETENTION_DAYS}
            className="w-32"
            value={days}
            onChange={(e) => setDays(e.target.value)}
          />
        </label>
        <Button
          size="sm"
          onClick={apply}
          disabled={
            !valid ||
            saveRetention.isPending ||
            parsed === retention?.rawLogDays
          }
        >
          {t("usage.storage.applyRetention")}
        </Button>
      </div>
      <p className="text-xs text-muted-foreground">
        {t("usage.storage.retentionHelp", {
          min: MIN_RETENTION_DAYS,
          max: MAX_RETENTION_DAYS,
        })}
      </p>

      {info && (
        <>
          <div className="flex flex-wrap items-center gap-4 text-sm">
            <span>
              {t("usage.storage.total", { size: formatBytes(info.totalBytes) })}
            </span>
            <span className="text-muted-foreground">
              {t("usage.storage.free", { size: formatBytes(info.freeBytes) })}
            </span>
            {info.oldestLogAt != null && (
              <span className="text-muted-foreground">
                {t("usage.storage.oldest", {
                  date: new Date(info.oldestLogAt * 1000).toLocaleDateString(
                    i18n.language,
                  ),
                })}
              </span>
            )}
            <Button
              variant="outline"
              size="sm"
              onClick={runVacuum}
              disabled={vacuum.isPending}
            >
              {vacuum.isPending
                ? t("usage.storage.vacuuming")
                : t("usage.storage.vacuum")}
            </Button>
          </div>
          <div className="rounded-lg border border-border/50 overflow-hidden">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>{t("usage.storage.table")}</TableHead>
                  <TableHead className="text-right">
                    {t("usage.storage.rows")}
                  </TableHead>
                  <TableHead className="text-right">
                    {t("usage.storage.size")}
                  </TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {info.tables.map((table) => (
                  <TableRow key={table.name}>
                    <TableCell className="font-mono text-xs">
                      {table.name}
                    </TableCell>
                    <TableCell className="text-right">
                      {table.rows.toLocaleString()}
                    </TableCell>
                    <TableCell className="text-right">
                      {formatBytes(table.bytes)}
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </div>
        </>
      )}
    </div>
  );
}
