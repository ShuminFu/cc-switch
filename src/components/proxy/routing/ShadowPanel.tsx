import type { AppId } from "@/lib/api/types";
import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAppMutation } from "@/lib/query/useAppMutation";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { routingApi } from "@/lib/api/routing";
import { queryKeys } from "@/lib/query/keys";
import type { ShadowCandidateReport, TrafficShare } from "@/types/routing";
import { appPolicy, useRoutingPolicy } from "./usePolicy";

type ShareKind = "shadow" | "split";

/** Shares with a provider and a percentage in 0–100 (others dropped). */
export function cleanShares(shares: TrafficShare[]): TrafficShare[] {
  return shares
    .filter((s) => s.providerId && Number.isFinite(s.percent))
    .map((s) => ({
      providerId: s.providerId,
      percent: Math.min(100, Math.max(0, s.percent)),
    }))
    .filter((s) => s.percent > 0);
}

/** Total percentage of a share list. */
export function totalPercent(shares: TrafficShare[]): number {
  return shares.reduce((sum, s) => sum + s.percent, 0);
}

function ShareList({
  kind,
  shares,
  providers,
  onChange,
}: {
  kind: ShareKind;
  shares: TrafficShare[];
  providers: { id: string; name: string }[];
  onChange: (next: TrafficShare[]) => void;
}) {
  const { t } = useTranslation();
  return (
    <div className="space-y-1.5">
      <div className="font-medium">{t(`routing.shadow.${kind}.title`)}</div>
      <p className="text-muted-foreground">
        {t(`routing.shadow.${kind}.help`)}
      </p>
      {shares.map((share, i) => (
        <div key={i} className="flex items-center gap-2">
          <select
            className="h-7 flex-1 rounded-md border bg-background px-1 text-xs"
            aria-label={t("routing.shadow.candidate")}
            value={share.providerId}
            onChange={(e) =>
              onChange(
                shares.map((s, j) =>
                  j === i ? { ...s, providerId: e.target.value } : s,
                ),
              )
            }
          >
            <option value="">{t("routing.shadow.pickProvider")}</option>
            {providers.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </select>
          <Input
            className="h-7 w-20 text-xs"
            inputMode="decimal"
            aria-label={t("routing.shadow.percent")}
            value={String(share.percent)}
            onChange={(e) =>
              onChange(
                shares.map((s, j) =>
                  j === i ? { ...s, percent: Number(e.target.value) || 0 } : s,
                ),
              )
            }
          />
          <span>%</span>
          <Button
            size="sm"
            variant="ghost"
            onClick={() => onChange(shares.filter((_, j) => j !== i))}
          >
            {t("routing.shadow.remove")}
          </Button>
        </div>
      ))}
      <Button
        size="sm"
        variant="outline"
        onClick={() => onChange([...shares, { providerId: "", percent: 10 }])}
      >
        {t(`routing.shadow.${kind}.add`)}
      </Button>
    </div>
  );
}

function ReportTable({
  reports,
  names,
}: {
  reports: ShadowCandidateReport[];
  names: Record<string, string>;
}) {
  const { t } = useTranslation();
  const ms = (value?: number | null) =>
    value == null ? "–" : String(Math.round(value));
  if (reports.length === 0) {
    return <p className="text-muted-foreground">{t("routing.shadow.empty")}</p>;
  }
  return (
    <div className="overflow-x-auto">
      <table className="w-full border-collapse">
        <thead className="text-left text-muted-foreground">
          <tr>
            <th className="py-1 pr-2 font-normal">
              {t("routing.shadow.candidate")}
            </th>
            <th className="py-1 pr-2 font-normal">
              {t("routing.shadow.samples")}
            </th>
            <th className="py-1 pr-2 font-normal">
              {t("routing.shadow.latency")}
            </th>
            <th className="py-1 pr-2 font-normal">
              {t("routing.shadow.cost")}
            </th>
            <th className="py-1 pr-2 font-normal">
              {t("routing.shadow.similarity")}
            </th>
          </tr>
        </thead>
        <tbody>
          {reports.map((r) => (
            <tr
              key={r.providerId}
              className="border-t"
              data-testid="shadow-row"
            >
              <td className="py-1 pr-2">
                {names[r.providerId] ?? r.providerId}
              </td>
              <td className="py-1 pr-2">
                {t("routing.shadow.sampleCounts", {
                  samples: r.samples,
                  errors: r.errors,
                  skipped: r.skipped,
                })}
              </td>
              <td className="py-1 pr-2">
                {t("routing.shadow.versus", {
                  candidate: ms(r.avgShadowLatencyMs),
                  primary: ms(r.avgPrimaryLatencyMs),
                })}
              </td>
              <td className="py-1 pr-2">
                {r.costedSamples > 0
                  ? t("routing.shadow.versus", {
                      candidate: `$${r.shadowCostUsd.toFixed(4)}`,
                      primary: `$${r.primaryCostUsd.toFixed(4)}`,
                    })
                  : "–"}
              </td>
              <td className="py-1 pr-2">
                {r.avgSimilarity == null
                  ? "–"
                  : `${Math.round(r.avgSimilarity * 100)}%`}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

/**
 * Shadow and A/B routing of an app (CCS-712): mirror a share of requests
 * (streaming ones too, CCS-1311) to a candidate in the background, or route
 * a share of live traffic to it first, and compare latency, cost, errors and
 * answer similarity per candidate. The report comes from the stored samples
 * (CCS-1310), so it is shown with the proxy stopped too and can be exported
 * as CSV. Lazy-loaded by the routing panel.
 */
export default function ShadowPanel({
  appType,
  providers,
  proxyRunning,
}: {
  appType: AppId;
  providers: { id: string; name: string }[];
  proxyRunning: boolean;
}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { policy, saveApp, isSaving } = useRoutingPolicy();
  const [shadow, setShadow] = useState<TrafficShare[]>([]);
  const [split, setSplit] = useState<TrafficShare[]>([]);
  const { data: reports = [] } = useQuery({
    queryKey: queryKeys.routing.shadow(appType),
    queryFn: () => routingApi.getShadowReport(appType),
    refetchInterval: proxyRunning ? 5_000 : false,
    refetchIntervalInBackground: false,
  });
  const clear = useAppMutation({
    mutationFn: () => routingApi.clearShadowReport(appType),
    onSuccess: () =>
      queryClient.invalidateQueries({
        queryKey: queryKeys.routing.shadow(appType),
      }),
  });

  const exportCsv = useAppMutation({
    mutationFn: () => routingApi.exportShadowSamples(appType),
    onSuccess: (path) => {
      if (path) toast.success(t("routing.shadow.exported", { path }));
    },
  });

  useEffect(() => {
    const stored = appPolicy(policy, appType);
    setShadow(stored.shadow ?? []);
    setSplit(stored.split ?? []);
  }, [policy, appType]);

  const names = Object.fromEntries(providers.map((p) => [p.id, p.name]));
  const overLimit =
    totalPercent(cleanShares(shadow)) > 100 ||
    totalPercent(cleanShares(split)) > 100;

  const onSave = () =>
    void saveApp(appType, (current) => ({
      ...current,
      shadow: cleanShares(shadow),
      split: cleanShares(split),
    }));

  return (
    <div className="space-y-4 text-xs">
      <ShareList
        kind="shadow"
        shares={shadow}
        providers={providers}
        onChange={setShadow}
      />
      <ShareList
        kind="split"
        shares={split}
        providers={providers}
        onChange={setSplit}
      />
      {overLimit && (
        <p className="text-red-500">{t("routing.shadow.overLimit")}</p>
      )}
      <Button size="sm" onClick={onSave} disabled={isSaving || overLimit}>
        {t("routing.save")}
      </Button>
      <div className="space-y-1.5">
        <div className="flex items-center justify-between">
          <span className="font-medium">{t("routing.shadow.report")}</span>
          <div className="flex gap-1">
            <Button
              size="sm"
              variant="ghost"
              disabled={reports.length === 0 || exportCsv.isPending}
              onClick={() => exportCsv.mutate()}
            >
              {t("routing.shadow.export")}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              disabled={reports.length === 0 || clear.isPending}
              onClick={() => clear.mutate()}
            >
              {t("routing.shadow.clear")}
            </Button>
          </div>
        </div>
        <ReportTable reports={reports} names={names} />
      </div>
    </div>
  );
}
