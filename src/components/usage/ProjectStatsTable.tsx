import { useTranslation } from "react-i18next";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { useProjectStats } from "@/lib/query/usageControls";
import type { UsageRangeSelection } from "@/types/usage";
import { fmtUsd } from "./format";

interface ProjectStatsTableProps {
  range: UsageRangeSelection;
  appType?: string;
  refreshIntervalMs: number;
}

/** CO-04: usage broken down by project profile / session directory. */
export function ProjectStatsTable({
  range,
  appType,
  refreshIntervalMs,
}: ProjectStatsTableProps) {
  const { t } = useTranslation();
  const { data: stats = [], isLoading } = useProjectStats(
    range,
    appType === "all" ? undefined : appType,
    refreshIntervalMs > 0 ? refreshIntervalMs : false,
  );

  if (isLoading) {
    return <div className="h-[200px] animate-pulse rounded bg-gray-100" />;
  }

  return (
    <div className="rounded-lg border border-border/50 bg-card/40 backdrop-blur-sm overflow-hidden">
      <Table>
        <TableHeader>
          <TableRow>
            <TableHead>{t("usage.projects.project")}</TableHead>
            <TableHead className="text-right">{t("usage.requests")}</TableHead>
            <TableHead className="text-right">
              {t("usage.projects.tokens")}
            </TableHead>
            <TableHead className="text-right">{t("usage.cost")}</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {stats.length === 0 ? (
            <TableRow>
              <TableCell
                colSpan={4}
                className="text-center text-muted-foreground"
              >
                {t("usage.noData")}
              </TableCell>
            </TableRow>
          ) : (
            stats.map((s) => (
              <TableRow key={s.projectId || "none"}>
                <TableCell className="font-medium" title={s.projectId}>
                  {s.projectId === ""
                    ? t("usage.projects.none")
                    : s.projectName || s.projectId}
                </TableCell>
                <TableCell className="text-right">
                  {s.requestCount.toLocaleString()}
                </TableCell>
                <TableCell className="text-right">
                  {s.totalTokens.toLocaleString()}
                </TableCell>
                <TableCell className="text-right">
                  {fmtUsd(s.totalCost, 4)}
                </TableCell>
              </TableRow>
            ))
          )}
        </TableBody>
      </Table>
    </div>
  );
}
