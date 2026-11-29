import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { proxyApi } from "@/lib/api/proxy";
import { queryKeys } from "@/lib/query/keys";
import type { TtfbBucket } from "@/types/proxy";

const METRIC_KEYS = [
  "requests",
  "attempts",
  "failovers",
  "breakerOpened",
  "streamFailures",
  "upstreamErrors",
] as const;

/** Label for a time-to-first-byte bucket ("≤ 500 ms" / "> 10000 ms"). */
export function ttfbBucketLabel(
  bucket: TtfbBucket,
  previousBound: number | null,
): string {
  const [bound] = bucket;
  if (bound === null) return `> ${previousBound ?? 0} ms`;
  return `≤ ${bound} ms`;
}

/**
 * Live proxy counters and a time-to-first-byte histogram (CCS-308).
 * Polls only while the proxy is running.
 */
export function ProxyMetricsCard({ isRunning }: { isRunning: boolean }) {
  const { t } = useTranslation();
  const { data: metrics } = useQuery({
    queryKey: queryKeys.proxy.metrics,
    queryFn: () => proxyApi.getProxyMetrics(),
    enabled: isRunning,
    refetchInterval: isRunning ? 3000 : false,
  });

  if (!isRunning || !metrics) return null;

  const maxCount = Math.max(1, ...metrics.ttfbHistogram.map(([, c]) => c));

  return (
    <div
      className="rounded-lg border border-border bg-muted/40 p-4 space-y-4"
      data-testid="proxy-metrics"
    >
      <h4 className="text-sm font-semibold">{t("proxy.metrics.title")}</h4>
      <dl className="grid grid-cols-2 gap-3 text-sm md:grid-cols-3">
        {METRIC_KEYS.map((key) => (
          <div key={key}>
            <dt className="text-xs text-muted-foreground">
              {t(`proxy.metrics.${key}`)}
            </dt>
            <dd className="font-mono font-semibold">{metrics[key]}</dd>
          </div>
        ))}
      </dl>
      {metrics.ttfbHistogram.length > 0 && (
        <div className="space-y-1.5">
          <p className="text-xs font-medium text-muted-foreground">
            {t("proxy.metrics.ttfb")}
          </p>
          <ul className="space-y-1">
            {metrics.ttfbHistogram.map((bucket, index) => {
              const previous =
                index > 0 ? metrics.ttfbHistogram[index - 1][0] : null;
              const label = ttfbBucketLabel(bucket, previous);
              const count = bucket[1];
              return (
                <li
                  key={label}
                  className="flex items-center gap-2 text-xs"
                  aria-label={`${label}: ${count}`}
                >
                  <span className="w-24 shrink-0 font-mono text-muted-foreground">
                    {label}
                  </span>
                  <span className="relative h-2 flex-1 rounded bg-muted">
                    <span
                      className="absolute inset-y-0 left-0 rounded bg-primary/70"
                      style={{ width: `${(count / maxCount) * 100}%` }}
                    />
                  </span>
                  <span className="w-10 text-right font-mono">{count}</span>
                </li>
              );
            })}
          </ul>
        </div>
      )}
    </div>
  );
}
