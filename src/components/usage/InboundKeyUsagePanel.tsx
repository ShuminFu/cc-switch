/**
 * Usage per inbound API key (CCS-1309): a breakdown of requests, tokens and
 * cost by key for the dashboard's period and app; picking a key lists its
 * requests and exports them. Loaded lazily with its copy (feature locale
 * "keyUsage").
 */
import { useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { Button } from "@/components/ui/button";
import { Skeleton } from "@/components/ui/skeleton";
import { useInboundKeyStats } from "@/lib/query/usage";
import type {
  AppTypeFilter,
  InboundKeyStats,
  UsageRangeSelection,
} from "@/types/usage";
import { RequestLogTable } from "./RequestLogTable";
import { UsageExportMenu } from "./UsageExportMenu";
import { fmtUsd } from "./format";
import { useFormatters } from "@/hooks/useFormatters";

interface InboundKeyUsagePanelProps {
  range: UsageRangeSelection;
  rangeLabel: string;
  appType?: AppTypeFilter;
  refreshIntervalMs: number;
}

export default function InboundKeyUsagePanel({
  range,
  rangeLabel,
  appType,
  refreshIntervalMs,
}: InboundKeyUsagePanelProps) {
  const { t } = useTranslation();
  const fmt = useFormatters();
  const scopedApp = appType && appType !== "all" ? appType : undefined;
  const { data: stats, isLoading } = useInboundKeyStats(
    range,
    { appType: scopedApp },
    { refetchInterval: refreshIntervalMs > 0 ? refreshIntervalMs : false },
  );
  const [selected, setSelected] = useState<InboundKeyStats | null>(null);

  const nameOf = (stat: InboundKeyStats) =>
    stat.keyName ??
    t("usage.keyUsage.deletedKey", { id: stat.keyId.slice(0, 8) });

  if (isLoading) {
    return <Skeleton className="h-[200px] rounded" />;
  }

  return (
    <div className="space-y-4">
      <p className="text-xs text-muted-foreground">
        {t("usage.keyUsage.title")}
      </p>
      <div className="overflow-hidden rounded-lg border border-border/50 bg-card/40 backdrop-blur-sm">
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>{t("usage.keyUsage.key")}</TableHead>
              <TableHead className="text-right">
                {t("usage.requests")}
              </TableHead>
              <TableHead className="text-right">{t("usage.tokens")}</TableHead>
              <TableHead className="text-right">
                {t("usage.totalCost")}
              </TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {!stats || stats.length === 0 ? (
              <TableRow>
                <TableCell
                  colSpan={4}
                  className="text-center text-muted-foreground"
                >
                  {t("usage.keyUsage.empty")}
                </TableCell>
              </TableRow>
            ) : (
              stats.map((stat) => (
                <TableRow
                  key={stat.keyId}
                  data-state={
                    selected?.keyId === stat.keyId ? "selected" : undefined
                  }
                >
                  <TableCell>
                    <Button
                      variant="link"
                      className="h-auto p-0 text-sm"
                      aria-label={t("usage.keyUsage.showRequests", {
                        name: nameOf(stat),
                      })}
                      onClick={() => setSelected(stat)}
                    >
                      {nameOf(stat)}
                    </Button>
                  </TableCell>
                  <TableCell className="text-right">
                    {stat.requestCount.toLocaleString(fmt.locale)}
                  </TableCell>
                  <TableCell className="text-right">
                    {stat.totalTokens.toLocaleString(fmt.locale)}
                  </TableCell>
                  <TableCell className="text-right">
                    {fmtUsd(stat.totalCost, 4)}
                  </TableCell>
                </TableRow>
              ))
            )}
          </TableBody>
        </Table>
      </div>

      {selected && (
        <div className="space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <p className="text-sm font-medium">
              {t("usage.keyUsage.requestsFor", { name: nameOf(selected) })}
            </p>
            <div className="flex items-center gap-2">
              <UsageExportMenu
                range={range}
                appType={appType ?? "all"}
                inboundKeyId={selected.keyId}
              />
              <Button
                variant="ghost"
                size="sm"
                onClick={() => setSelected(null)}
              >
                {t("usage.keyUsage.clear")}
              </Button>
            </div>
          </div>
          <RequestLogTable
            range={range}
            rangeLabel={rangeLabel}
            appType={appType}
            refreshIntervalMs={refreshIntervalMs}
            inboundKeyId={selected.keyId}
          />
        </div>
      )}
    </div>
  );
}
