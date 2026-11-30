import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { PROXY_TOOL_APPS, proxyToolsApi } from "@/lib/api/proxyTools";
import { fmtInt, fmtUsd, parseFiniteNumber } from "./format";

const selectClass =
  "h-9 rounded-md border border-input bg-background px-2 text-sm";

/** PX-05: primary vs shadow traffic (shadow cost shown separately). */
export function ShadowComparisonPanel({
  appType,
  since,
}: {
  appType?: string;
  since?: number;
}) {
  const { t } = useTranslation();
  const [app, setApp] = useState<string>(
    appType && (PROXY_TOOL_APPS as readonly string[]).includes(appType)
      ? appType
      : "claude",
  );
  const { data: rows = [] } = useQuery({
    queryKey: ["proxyTools", "shadowComparison", app, since ?? null],
    queryFn: () => proxyToolsApi.getShadowComparison(app, since),
  });
  const shadowCost = rows
    .filter((r) => r.role === "shadow")
    .reduce((sum, r) => sum + (parseFiniteNumber(r.totalCostUsd) ?? 0), 0);

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center gap-3">
        <select
          className={selectClass}
          aria-label={t("usage.shadow.app")}
          value={app}
          onChange={(e) => setApp(e.target.value)}
        >
          {PROXY_TOOL_APPS.map((a) => (
            <option key={a} value={a}>
              {t(`apps.${a}`)}
            </option>
          ))}
        </select>
        <span className="text-sm" data-testid="shadow-cost">
          {t("usage.shadow.shadowCost", { cost: fmtUsd(shadowCost, 4) })}
        </span>
      </div>
      <p className="text-xs text-muted-foreground">
        {t("usage.shadow.description")}
      </p>
      <div className="rounded-lg border border-border/50 overflow-x-auto">
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>{t("usage.shadow.role")}</TableHead>
              <TableHead>{t("usage.live.provider")}</TableHead>
              <TableHead>{t("usage.shadow.requests")}</TableHead>
              <TableHead>{t("usage.shadow.errorRate")}</TableHead>
              <TableHead>{t("usage.shadow.avgLatency")}</TableHead>
              <TableHead>{t("usage.live.tokens")}</TableHead>
              <TableHead>{t("usage.live.cost")}</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {rows.length === 0 ? (
              <TableRow>
                <TableCell
                  colSpan={7}
                  className="text-center text-sm text-muted-foreground"
                >
                  {t("usage.shadow.empty")}
                </TableCell>
              </TableRow>
            ) : (
              rows.map((row) => (
                <TableRow key={`${row.role}-${row.providerId}`}>
                  <TableCell className="text-xs">
                    {row.role === "shadow"
                      ? t("usage.shadow.shadow")
                      : t("usage.shadow.primary")}
                  </TableCell>
                  <TableCell className="text-xs">
                    {row.providerName ?? row.providerId}
                  </TableCell>
                  <TableCell className="text-xs">
                    {fmtInt(row.requests)}
                  </TableCell>
                  <TableCell className="text-xs">
                    {row.requests > 0
                      ? `${((row.errors / row.requests) * 100).toFixed(1)}%`
                      : "—"}
                  </TableCell>
                  <TableCell className="text-xs">
                    {fmtInt(row.avgLatencyMs)} ms
                  </TableCell>
                  <TableCell className="text-xs">
                    {fmtInt(row.inputTokens)}/{fmtInt(row.outputTokens)}
                  </TableCell>
                  <TableCell className="text-xs">
                    {fmtUsd(row.totalCostUsd, 4)}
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
