import { useTranslation } from "react-i18next";
import { Info } from "lucide-react";
import { QueryState } from "@/components/common/QueryState";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { useProjectStats } from "@/lib/query/usageInsights";
import { useMoneyFormatter } from "./useMoneyFormatter";
import type { UsageRangeSelection } from "@/types/usage";

interface ProjectStatsTableProps {
  range: UsageRangeSelection;
  appType?: string;
  providerName?: string;
  model?: string;
  refreshIntervalMs: number;
}

/** Cost per project / working directory (USE-F2). */
export function ProjectStatsTable({
  range,
  appType,
  providerName,
  model,
  refreshIntervalMs,
}: ProjectStatsTableProps) {
  const { t, i18n } = useTranslation();
  const money = useMoneyFormatter();
  const { data, isLoading, isError, error, refetch } = useProjectStats(
    range,
    { appType, providerName, model },
    { refetchInterval: refreshIntervalMs > 0 ? refreshIntervalMs : false },
  );

  if (isLoading || isError) {
    return (
      <QueryState
        isLoading={isLoading}
        isError={isError}
        error={error}
        onRetry={() => void refetch()}
        className="h-[400px]"
      >
        {null}
      </QueryState>
    );
  }

  const locale = i18n.resolvedLanguage || i18n.language || "en";
  const stats = data ?? [];

  return (
    <div className="space-y-2">
      <div className="rounded-lg border border-border/50 bg-card/40 backdrop-blur-sm overflow-hidden">
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>{t("usageInsights.projects.project")}</TableHead>
              <TableHead className="text-right">
                {t("usageInsights.projects.sessions")}
              </TableHead>
              <TableHead className="text-right">
                {t("usage.requests")}
              </TableHead>
              <TableHead className="text-right">{t("usage.tokens")}</TableHead>
              <TableHead className="text-right">
                {t("usage.totalCost")}
              </TableHead>
              <TableHead className="text-right">
                {t("usageInsights.projects.lastUsed")}
              </TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {stats.length === 0 ? (
              <TableRow>
                <TableCell
                  colSpan={6}
                  className="text-center text-muted-foreground"
                >
                  {t("usage.noData")}
                </TableCell>
              </TableRow>
            ) : (
              stats.map((row) => (
                <TableRow key={row.project ?? "__unattributed__"}>
                  <TableCell
                    className="max-w-[320px] truncate"
                    title={row.project ?? undefined}
                  >
                    {row.project ? (
                      <span className="font-medium">{row.displayName}</span>
                    ) : (
                      <span className="text-muted-foreground italic">
                        {t("usageInsights.projects.unattributed")}
                      </span>
                    )}
                    {row.project && row.project !== row.displayName && (
                      <span className="ml-2 font-mono text-[11px] text-muted-foreground">
                        {row.project}
                      </span>
                    )}
                  </TableCell>
                  <TableCell className="text-right">
                    {row.sessionCount.toLocaleString(locale)}
                  </TableCell>
                  <TableCell className="text-right">
                    {row.requestCount.toLocaleString(locale)}
                  </TableCell>
                  <TableCell className="text-right">
                    {row.totalTokens.toLocaleString(locale)}
                  </TableCell>
                  <TableCell className="text-right">
                    {money(row.totalCost, 4)}
                  </TableCell>
                  <TableCell className="text-right text-muted-foreground">
                    {row.lastUsedAt > 0
                      ? new Date(row.lastUsedAt * 1000).toLocaleString(locale)
                      : "--"}
                  </TableCell>
                </TableRow>
              ))
            )}
          </TableBody>
        </Table>
      </div>
      <p className="flex items-start gap-1.5 text-[11px] text-muted-foreground">
        <Info className="mt-0.5 h-3 w-3 shrink-0" />
        {t("usageInsights.projects.hint")}
      </p>
    </div>
  );
}
