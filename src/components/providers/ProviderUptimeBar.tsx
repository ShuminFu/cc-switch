import { useMemo } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import type { AppId } from "@/lib/api/types";
import { usageControlsApi } from "@/lib/api/usageControls";
import {
  UptimeBar,
  lastDates,
  type UptimeBarDay,
} from "@/components/usage/UptimeBar";

/** Days shown on the provider card (OB-07). */
export const UPTIME_DAYS = 30;

export const providerUptimeKey = (appId: AppId) =>
  ["usage", "uptime", appId] as const;

/** Uptime history of every provider of `appId` (one request per app). */
export function useProviderUptime(appId: AppId) {
  return useQuery({
    queryKey: providerUptimeKey(appId),
    queryFn: () => usageControlsApi.getProviderUptime(appId, UPTIME_DAYS),
    staleTime: 5 * 60_000,
  });
}

const formatPct = (pct: number) =>
  pct >= 99.95 ? "100" : pct.toFixed(pct >= 99 ? 2 : 1);

/** 30-day uptime bar on a provider card; hidden without proxied traffic. */
export function ProviderUptimeBar({
  appId,
  providerId,
}: {
  appId: AppId;
  providerId: string;
}) {
  const { t } = useTranslation();
  const { data } = useProviderUptime(appId);
  const history = data?.find((p) => p.providerId === providerId);
  const days = useMemo((): UptimeBarDay[] => {
    if (!history) return [];
    const byDate = new Map(history.days.map((d) => [d.date, d]));
    return lastDates(UPTIME_DAYS).map((date) => {
      const d = byDate.get(date);
      const total = d ? d.success + d.errors + d.rateLimited : 0;
      if (!d || total === 0) {
        return {
          date,
          pct: null,
          title: t("provider.uptime.noData", { date }),
        };
      }
      const pct = (d.success * 100) / total;
      return {
        date,
        pct,
        title: t("provider.uptime.day", {
          date,
          pct: formatPct(pct),
          total,
          errors: d.errors,
          rateLimited: d.rateLimited,
        }),
      };
    });
  }, [history, t]);

  if (!history || history.uptimePct === null) return null;
  const label = t("provider.uptime.label", {
    pct: formatPct(history.uptimePct),
  });
  return (
    <div
      className="flex items-center gap-2 text-[11px] text-muted-foreground"
      data-testid={`provider-uptime-${providerId}`}
    >
      <UptimeBar days={days} label={label} />
      <span>{label}</span>
    </div>
  );
}
