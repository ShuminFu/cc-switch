import { useTranslation } from "react-i18next";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { useCacheSavings } from "@/lib/query/usageInsights";
import type { UsageRangeSelection } from "@/types/usage";
import { fmtUsd } from "./format";

/**
 * OB-05: what caching saved in the range: prompt-cache reads priced at the
 * input rate minus the cache-read rate, plus the cost response-cache hits
 * avoided.
 */
export function SavingsPanel({
  range,
  appType,
  refreshIntervalMs,
}: {
  range: UsageRangeSelection;
  appType?: string;
  refreshIntervalMs: number;
}) {
  const { t } = useTranslation();
  const { data, isLoading } = useCacheSavings(
    range,
    appType,
    refreshIntervalMs > 0 ? refreshIntervalMs : false,
  );

  if (isLoading) {
    return <div className="h-[200px] animate-pulse rounded bg-gray-100" />;
  }
  const rows = data?.rows ?? [];

  return (
    <div className="space-y-3" data-testid="savings-panel">
      <div className="grid gap-3 sm:grid-cols-3">
        {[
          ["usage.savings.total", data?.totalSavedUsd ?? 0],
          ["usage.savings.promptCache", data?.promptCacheSavedUsd ?? 0],
          ["usage.savings.responseCache", data?.responseCacheSavedUsd ?? 0],
        ].map(([key, value]) => (
          <div
            key={key as string}
            className="rounded-lg border border-border/50 bg-card/40 p-3"
          >
            <div className="text-xs text-muted-foreground">
              {t(key as string)}
            </div>
            <div className="text-lg font-semibold">
              {fmtUsd(value as number, 2)}
            </div>
          </div>
        ))}
      </div>
      <p className="text-xs text-muted-foreground">
        {t("usage.savings.description")}
      </p>
      <div className="rounded-lg border border-border/50 bg-card/40 overflow-hidden">
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>{t("usage.provider")}</TableHead>
              <TableHead>{t("usage.model")}</TableHead>
              <TableHead className="text-right">
                {t("usage.cacheReadTokens")}
              </TableHead>
              <TableHead className="text-right">
                {t("usage.savings.promptCache")}
              </TableHead>
              <TableHead className="text-right">
                {t("usage.savings.hits")}
              </TableHead>
              <TableHead className="text-right">
                {t("usage.savings.responseCache")}
              </TableHead>
              <TableHead className="text-right">
                {t("usage.savings.total")}
              </TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {rows.length === 0 ? (
              <TableRow>
                <TableCell
                  colSpan={7}
                  className="text-center text-muted-foreground"
                >
                  {t("usage.noData")}
                </TableCell>
              </TableRow>
            ) : (
              rows.map((r) => (
                <TableRow key={`${r.providerId}:${r.appType}:${r.model}`}>
                  <TableCell className="font-medium">
                    {r.providerName}
                  </TableCell>
                  <TableCell className="font-mono text-sm">
                    {r.model}
                    {!r.priced && (
                      <span className="ml-2 text-xs text-amber-600">
                        {t("usage.unpriced")}
                      </span>
                    )}
                  </TableCell>
                  <TableCell className="text-right">
                    {r.cacheReadTokens.toLocaleString()}
                  </TableCell>
                  <TableCell className="text-right">
                    {fmtUsd(r.promptCacheSavedUsd, 4)}
                  </TableCell>
                  <TableCell className="text-right">
                    {r.responseCacheHits.toLocaleString()}
                  </TableCell>
                  <TableCell className="text-right">
                    {fmtUsd(r.responseCacheSavedUsd, 4)}
                  </TableCell>
                  <TableCell className="text-right font-medium">
                    {fmtUsd(r.totalSavedUsd, 4)}
                  </TableCell>
                </TableRow>
              ))
            )}
          </TableBody>
        </Table>
      </div>
    </div>
  );
}
