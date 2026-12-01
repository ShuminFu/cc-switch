import { useTranslation } from "react-i18next";
import { AlertTriangle, CheckCircle2, Copy, Layers, Tag } from "lucide-react";
import { QueryState } from "@/components/common/QueryState";
import { useDataQuality } from "@/lib/query/usageInsights";
import type { UsageRangeSelection } from "@/types/usage";
import { cn } from "@/lib/utils";

interface DataQualityPanelProps {
  range: UsageRangeSelection;
  appType?: string;
  providerName?: string;
  model?: string;
  refreshIntervalMs: number;
}

function useTimeFormatter() {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage || i18n.language || "en";
  return (ts: number | null | undefined) =>
    ts ? new Date(ts * 1000).toLocaleString(locale) : t("usage.never");
}

/**
 * Data-quality panel (USE-F6): what makes the numbers above incomplete or
 * doubtful — unpriced models, rows hidden as duplicates, failing session
 * imports and stale sources.
 */
export function DataQualityPanel({
  range,
  appType,
  providerName,
  model,
  refreshIntervalMs,
}: DataQualityPanelProps) {
  const { t } = useTranslation();
  const fmtTime = useTimeFormatter();
  const { data, isLoading, isError, error, refetch } = useDataQuality(
    range,
    { appType, providerName, model },
    { refetchInterval: refreshIntervalMs > 0 ? refreshIntervalMs : false },
  );

  if (isLoading || isError || !data) {
    return (
      <QueryState
        isLoading={isLoading}
        isError={isError}
        error={error}
        onRetry={() => void refetch()}
        className="h-[200px]"
      >
        {null}
      </QueryState>
    );
  }

  return (
    <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
      <Section
        icon={<Tag className="h-4 w-4 text-amber-500" />}
        title={t("usageInsights.quality.unpriced")}
        hint={t("usageInsights.quality.unpricedHint")}
      >
        {data.unpricedModels.length === 0 ? (
          <Ok text={t("usageInsights.quality.allPriced")} />
        ) : (
          <ul className="space-y-1 text-xs">
            {data.unpricedModels.map((m) => (
              <li
                key={m.model}
                className="flex items-center justify-between gap-2"
              >
                <span className="truncate font-mono" title={m.model}>
                  {m.model || "unknown"}
                </span>
                <span className="shrink-0 text-muted-foreground tabular-nums">
                  {t("usageInsights.quality.requests", {
                    count: m.requestCount,
                  })}
                </span>
              </li>
            ))}
          </ul>
        )}
      </Section>

      <Section
        icon={<Copy className="h-4 w-4 text-sky-500" />}
        title={t("usageInsights.quality.dedup")}
        hint={t("usageInsights.quality.dedupHint")}
      >
        {data.dedupBySource.length === 0 ? (
          <p className="text-xs text-muted-foreground">{t("usage.noData")}</p>
        ) : (
          <ul className="space-y-1 text-xs">
            {data.dedupBySource.map((s) => (
              <li
                key={s.dataSource}
                className="flex items-center justify-between gap-2"
              >
                <span className="font-mono">{s.dataSource}</span>
                <span className="text-muted-foreground tabular-nums">
                  {t("usageInsights.quality.dedupCounts", {
                    superseded: s.supersededRows,
                    total: s.totalRows,
                  })}
                </span>
              </li>
            ))}
          </ul>
        )}
      </Section>

      <Section
        icon={<Layers className="h-4 w-4 text-purple-500" />}
        title={t("usageInsights.quality.sync")}
        hint={t("usageInsights.quality.syncHint")}
        className="lg:col-span-2"
      >
        <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
          {data.syncSources.map((s) => (
            <div
              key={s.source}
              className="rounded-lg border border-border/40 p-2 text-xs"
              data-testid={`sync-${s.source}`}
            >
              <div className="mb-1 flex items-center justify-between">
                <span className="font-semibold">
                  {t(`usage.appFilter.${s.source}`, s.source)}
                </span>
                {s.errorCount > 0 ? (
                  <span className="flex items-center gap-1 text-rose-600">
                    <AlertTriangle className="h-3 w-3" />
                    {t("usageInsights.quality.errors", {
                      count: s.errorCount,
                    })}
                  </span>
                ) : s.lastRunAt ? (
                  <CheckCircle2 className="h-3.5 w-3.5 text-emerald-500" />
                ) : null}
              </div>
              <div className="text-muted-foreground">
                {t("usageInsights.quality.lastRun", {
                  time: fmtTime(s.lastRunAt),
                })}
              </div>
              <div className="text-muted-foreground">
                {t("usageInsights.quality.lastFile", {
                  time: fmtTime(s.lastFileSyncedAt),
                  count: s.trackedFiles,
                })}
              </div>
              {s.errors.length > 0 && (
                <ul className="mt-1 max-h-24 space-y-0.5 overflow-auto font-mono text-[10px] text-rose-600/90">
                  {s.errors.map((e, i) => (
                    <li key={i} className="break-all">
                      {e}
                    </li>
                  ))}
                </ul>
              )}
            </div>
          ))}
        </div>
        <p className="mt-2 text-[11px] text-muted-foreground">
          {t("usageInsights.quality.lastProxy", {
            time: fmtTime(data.lastProxyRequestAt),
          })}
        </p>
      </Section>
    </div>
  );
}

function Section({
  icon,
  title,
  hint,
  className,
  children,
}: {
  icon: React.ReactNode;
  title: string;
  hint: string;
  className?: string;
  children: React.ReactNode;
}) {
  return (
    <div
      className={cn(
        "rounded-xl border border-border/40 bg-background/40 p-3",
        className,
      )}
    >
      <div className="mb-2 flex items-center gap-2" title={hint}>
        {icon}
        <h4 className="text-sm font-semibold">{title}</h4>
      </div>
      {children}
    </div>
  );
}

function Ok({ text }: { text: string }) {
  return (
    <p className="flex items-center gap-1.5 text-xs text-emerald-600">
      <CheckCircle2 className="h-3.5 w-3.5" />
      {text}
    </p>
  );
}
