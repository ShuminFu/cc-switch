import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Info, Sparkles, X } from "lucide-react";
import { QueryState } from "@/components/common/QueryState";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { useModelPricing } from "@/lib/query/usage";
import { useWhatIf } from "@/lib/query/usageInsights";
import { parseFiniteNumber } from "./format";
import { useMoneyFormatter } from "./useMoneyFormatter";
import type { UsageRangeSelection } from "@/types/usage";
import { cn } from "@/lib/utils";

interface ModelComparisonPanelProps {
  range: UsageRangeSelection;
  appType?: string;
  providerName?: string;
  model?: string;
  refreshIntervalMs: number;
}

const MAX_MODELS = 12;

/** What-if repricing: the range's tokens on other models (USE-F4). */
export function ModelComparisonPanel({
  range,
  appType,
  providerName,
  model,
  refreshIntervalMs,
}: ModelComparisonPanelProps) {
  const { t } = useTranslation();
  const money = useMoneyFormatter();
  const [targets, setTargets] = useState<string[]>([]);
  const { data: pricing } = useModelPricing();
  const { data, isLoading, isError, error, refetch } = useWhatIf(
    range,
    { appType, providerName, model },
    targets,
    { refetchInterval: refreshIntervalMs > 0 ? refreshIntervalMs : false },
  );

  const options = useMemo(
    () =>
      (pricing ?? [])
        .filter((p) => !targets.includes(p.modelId))
        .sort((a, b) => a.modelId.localeCompare(b.modelId)),
    [pricing, targets],
  );

  if (isLoading || isError) {
    return (
      <QueryState
        isLoading={isLoading}
        isError={isError}
        error={error}
        onRetry={() => void refetch()}
        className="h-[300px]"
      >
        {null}
      </QueryState>
    );
  }
  if (!data) return null;

  const savings = parseFiniteNumber(data.cacheSavingsUsd) ?? 0;

  return (
    <div className="space-y-4">
      <div className="grid grid-cols-1 gap-3 md:grid-cols-3">
        <Stat
          label={t("usageInsights.whatIf.actual")}
          value={money(data.actualCostUsd, 4)}
          hint={t("usageInsights.whatIf.actualHint")}
        />
        <Stat
          label={t("usageInsights.whatIf.listPrice")}
          value={money(data.currentListCostUsd, 4)}
          hint={t("usageInsights.whatIf.listPriceHint")}
        />
        <Stat
          label={t("usageInsights.whatIf.cacheSavings")}
          value={money(savings, 4)}
          hint={t("usageInsights.whatIf.cacheSavingsHint")}
          accent="text-emerald-500"
          icon={<Sparkles className="h-3.5 w-3.5 text-emerald-500" />}
        />
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <Select
          value=""
          onValueChange={(v) =>
            v && setTargets((prev) => [...prev, v].slice(0, MAX_MODELS))
          }
          disabled={targets.length >= MAX_MODELS}
        >
          <SelectTrigger
            className="h-9 w-[240px] text-xs"
            aria-label={t("usageInsights.whatIf.addModel")}
          >
            <SelectValue placeholder={t("usageInsights.whatIf.addModel")} />
          </SelectTrigger>
          <SelectContent className="max-h-[320px]">
            {options.map((p) => (
              <SelectItem key={p.modelId} value={p.modelId}>
                {p.displayName || p.modelId}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        {targets.map((m) => (
          <span
            key={m}
            className="inline-flex items-center gap-1 rounded-md border border-border/50 bg-muted/40 px-2 py-1 font-mono text-[11px]"
          >
            {m}
            <button
              type="button"
              aria-label={t("usageInsights.whatIf.remove", { model: m })}
              onClick={() => setTargets((prev) => prev.filter((x) => x !== m))}
              className="text-muted-foreground hover:text-foreground"
            >
              <X className="h-3 w-3" />
            </button>
          </span>
        ))}
      </div>

      {data.scenarios.length > 0 ? (
        <div className="rounded-lg border border-border/50 bg-card/40 overflow-hidden">
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>{t("usage.model")}</TableHead>
                <TableHead className="text-right">
                  {t("usageInsights.whatIf.wouldCost")}
                </TableHead>
                <TableHead className="text-right">
                  {t("usageInsights.whatIf.difference")}
                </TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {data.scenarios.map((s) => {
                const delta = parseFiniteNumber(s.deltaUsd);
                return (
                  <TableRow key={s.model}>
                    <TableCell className="font-mono text-sm">
                      {s.model}
                    </TableCell>
                    <TableCell className="text-right">
                      {s.priced ? (
                        money(s.costUsd, 4)
                      ) : (
                        <span className="text-muted-foreground">
                          {t("usage.unpriced")}
                        </span>
                      )}
                    </TableCell>
                    <TableCell
                      className={cn(
                        "text-right tabular-nums",
                        delta != null && delta < 0 && "text-emerald-600",
                        delta != null && delta > 0 && "text-rose-600",
                      )}
                    >
                      {delta == null
                        ? "--"
                        : `${delta > 0 ? "+" : delta < 0 ? "−" : ""}${money(Math.abs(delta), 4)}`}
                    </TableCell>
                  </TableRow>
                );
              })}
            </TableBody>
          </Table>
        </div>
      ) : (
        <p className="text-sm text-muted-foreground">
          {t("usageInsights.whatIf.empty")}
        </p>
      )}

      <p className="flex items-start gap-1.5 text-[11px] text-muted-foreground">
        <Info className="mt-0.5 h-3 w-3 shrink-0" />
        {t("usageInsights.whatIf.hint")}
        {data.unpricedTokens > 0 &&
          ` ${t("usageInsights.whatIf.unpricedTokens", {
            count: data.unpricedTokens,
          })}`}
      </p>
    </div>
  );
}

function Stat({
  label,
  value,
  hint,
  accent,
  icon,
}: {
  label: string;
  value: string;
  hint: string;
  accent?: string;
  icon?: React.ReactNode;
}) {
  return (
    <div
      className="flex flex-col gap-1 rounded-xl border border-border/40 bg-background/40 p-3"
      title={hint}
    >
      <span className="flex items-center gap-1.5 text-[11px] font-medium text-muted-foreground">
        {icon}
        {label}
      </span>
      <span className={cn("text-base font-semibold tabular-nums", accent)}>
        {value}
      </span>
    </div>
  );
}
