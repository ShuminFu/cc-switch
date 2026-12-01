import { useTranslation } from "react-i18next";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { useProviderStats } from "@/lib/query/usage";
import { fmtUsd } from "./format";
import type { UsageRangeSelection } from "@/types/usage";
import { QueryError, hasBlockingError } from "@/components/common/QueryState";
import { formatNumber } from "@/lib/locale";

interface ProviderStatsTableProps {
  range: UsageRangeSelection;
  appType?: string;
  providerName?: string;
  model?: string;
  refreshIntervalMs: number;
}

export function ProviderStatsTable({
  range,
  appType,
  providerName,
  model,
  refreshIntervalMs,
}: ProviderStatsTableProps) {
  const { t } = useTranslation();
  const statsQuery = useProviderStats(
    range,
    { appType, providerName, model },
    {
      refetchInterval: refreshIntervalMs > 0 ? refreshIntervalMs : false,
    },
  );
  const { data: stats, isLoading } = statsQuery;

  if (hasBlockingError(statsQuery)) {
    return (
      <div className="rounded-lg border border-border/50 bg-card/40">
        <QueryError error={statsQuery.error} onRetry={statsQuery.refetch} />
      </div>
    );
  }

  if (isLoading) {
    return <div className="h-[400px] animate-pulse rounded-sm bg-gray-100" />;
  }

  return (
    <div className="rounded-lg border border-border/50 bg-card/40 backdrop-blur-xs overflow-hidden">
      <Table>
        <TableHeader>
          <TableRow>
            <TableHead>{t("usage.provider")}</TableHead>
            <TableHead className="text-right">{t("usage.requests")}</TableHead>
            <TableHead className="text-right">{t("usage.tokens")}</TableHead>
            <TableHead className="text-right">{t("usage.cost")}</TableHead>
            <TableHead className="text-right">
              {t("usage.successRate")}
            </TableHead>
            <TableHead className="text-right">
              {t("usage.avgLatency")}
            </TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {stats?.length === 0 ? (
            <TableRow>
              <TableCell
                colSpan={6}
                className="text-center text-muted-foreground"
              >
                {t("usage.noData")}
              </TableCell>
            </TableRow>
          ) : (
            stats?.map((stat) => (
              <TableRow key={stat.providerId}>
                <TableCell className="font-medium">
                  {stat.providerName}
                </TableCell>
                <TableCell className="text-right">
                  {formatNumber(stat.requestCount)}
                </TableCell>
                <TableCell className="text-right">
                  {formatNumber(stat.totalTokens)}
                </TableCell>
                <TableCell className="text-right">
                  {fmtUsd(stat.totalCost, 4)}
                </TableCell>
                <TableCell className="text-right">
                  {stat.successRate.toFixed(1)}%
                </TableCell>
                <TableCell className="text-right">
                  {stat.avgLatencyMs}ms
                </TableCell>
              </TableRow>
            ))
          )}
        </TableBody>
      </Table>
    </div>
  );
}
