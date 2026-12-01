import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Laptop, Loader2, RefreshCw } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { usageSyncApi } from "@/lib/api/usageSync";
import type { DeviceUsageTotals } from "@/lib/api/bindings/sync_remote";
import { extractErrorMessage } from "@/utils/errorUtils";
import { queryKeys } from "@/lib/query/keys";

const PERIODS = [7, 30, 90] as const;

function tokens(d: DeviceUsageTotals): number {
  return (
    d.inputTokens + d.outputTokens + d.cacheReadTokens + d.cacheCreationTokens
  );
}

/**
 * Usage across every device that shares its daily totals through cloud sync
 * (SYNC-F4). Only shown once another device's totals have been downloaded or
 * this device shares its own.
 */
export function CrossDeviceUsageCard() {
  const { t, i18n } = useTranslation();
  const queryClient = useQueryClient();
  const [days, setDays] = useState<number>(30);
  const [refreshing, setRefreshing] = useState(false);
  const { data } = useQuery({
    queryKey: queryKeys.crossDeviceUsage(days),
    queryFn: () => usageSyncApi.getCrossDeviceUsage(days),
    staleTime: 30_000,
    // 切换时间范围时保留上一份数据，卡片不闪烁
    placeholderData: (previous) => previous,
  });

  if (!data) return null;
  const others = data.devices.filter((d) => !d.isThisDevice);
  if (!data.sharingEnabled && others.length === 0) return null;

  const number = new Intl.NumberFormat(i18n.language);
  const money = new Intl.NumberFormat(i18n.language, {
    style: "currency",
    currency: "USD",
    maximumFractionDigits: 2,
  });
  const total = data.devices.reduce(
    (acc, d) => ({
      requests: acc.requests + d.requests,
      tokens: acc.tokens + tokens(d),
      cost: acc.cost + d.costUsd,
    }),
    { requests: 0, tokens: 0, cost: 0 },
  );

  const refresh = async () => {
    setRefreshing(true);
    try {
      await usageSyncApi.syncRefreshRemoteUsage();
      await queryClient.invalidateQueries({
        queryKey: queryKeys.crossDeviceUsageAll,
      });
    } catch (error) {
      toast.error(
        t("crossDeviceUsage.refreshFailed", {
          error: extractErrorMessage(error),
        }),
      );
    } finally {
      setRefreshing(false);
    }
  };

  return (
    <section
      className="space-y-3 rounded-xl glass-card p-5"
      data-testid="cross-device-usage"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Laptop className="h-4 w-4 text-muted-foreground" />
          <h3 className="text-sm font-semibold">
            {t("crossDeviceUsage.title")}
          </h3>
        </div>
        <div className="flex items-center gap-2">
          <Select
            value={String(days)}
            onValueChange={(v) => setDays(Number(v))}
          >
            <SelectTrigger
              className="h-8 w-[110px] text-xs"
              aria-label={t("crossDeviceUsage.period")}
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {PERIODS.map((p) => (
                <SelectItem key={p} value={String(p)}>
                  {t("crossDeviceUsage.lastDays", { count: p })}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          <Button
            variant="outline"
            size="sm"
            className="h-8"
            disabled={refreshing}
            onClick={() => void refresh()}
          >
            {refreshing ? (
              <Loader2 className="mr-1 h-3.5 w-3.5 animate-spin" />
            ) : (
              <RefreshCw className="mr-1 h-3.5 w-3.5" />
            )}
            {t("crossDeviceUsage.refresh")}
          </Button>
        </div>
      </div>
      <table className="w-full text-xs">
        <thead>
          <tr className="text-muted-foreground">
            <th className="py-1 text-left font-medium">
              {t("crossDeviceUsage.device")}
            </th>
            <th className="py-1 text-right font-medium">
              {t("crossDeviceUsage.requests")}
            </th>
            <th className="py-1 text-right font-medium">
              {t("crossDeviceUsage.tokens")}
            </th>
            <th className="py-1 text-right font-medium">
              {t("crossDeviceUsage.cost")}
            </th>
          </tr>
        </thead>
        <tbody>
          {data.devices.map((d) => (
            <tr key={d.deviceId}>
              <td className="py-1">
                <span className="font-medium">{d.deviceName}</span>
                {d.isThisDevice ? (
                  <span className="ml-2 text-muted-foreground">
                    {t("crossDeviceUsage.thisDevice")}
                  </span>
                ) : d.updatedAt ? (
                  <span className="ml-2 text-muted-foreground">
                    {t("crossDeviceUsage.updated", {
                      time: new Date(d.updatedAt).toLocaleString(),
                    })}
                  </span>
                ) : null}
              </td>
              <td className="py-1 text-right font-mono">
                {number.format(d.requests)}
              </td>
              <td className="py-1 text-right font-mono">
                {number.format(tokens(d))}
              </td>
              <td className="py-1 text-right font-mono">
                {money.format(d.costUsd)}
              </td>
            </tr>
          ))}
          <tr className="border-t border-border/60 font-semibold">
            <td className="py-1">{t("crossDeviceUsage.total")}</td>
            <td className="py-1 text-right font-mono">
              {number.format(total.requests)}
            </td>
            <td className="py-1 text-right font-mono">
              {number.format(total.tokens)}
            </td>
            <td className="py-1 text-right font-mono">
              {money.format(total.cost)}
            </td>
          </tr>
        </tbody>
      </table>
      {!data.sharingEnabled && (
        <p className="text-xs text-amber-600 dark:text-amber-400">
          {t("crossDeviceUsage.notSharing")}
        </p>
      )}
    </section>
  );
}
