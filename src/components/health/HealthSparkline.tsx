import { useTranslation } from "react-i18next";
import type { SparkBucket } from "@/lib/api/health";

const WIDTH = 96;
const HEIGHT = 24;
const GAP = 1;

/**
 * 24 h request volume per hour (CCS-728): one bar per hour, the failed part
 * of each bar in the critical status color. Every bar has a hover title, and
 * the SVG carries a text summary so it is never color-only.
 */
export function HealthSparkline({ buckets }: { buckets: SparkBucket[] }) {
  const { t } = useTranslation();
  const max = Math.max(1, ...buckets.map((b) => b.requests));
  const barWidth = buckets.length
    ? (WIDTH - GAP * (buckets.length - 1)) / buckets.length
    : 0;
  const total = buckets.reduce((sum, b) => sum + b.requests, 0);
  const errors = buckets.reduce((sum, b) => sum + b.errors, 0);

  return (
    <svg
      width={WIDTH}
      height={HEIGHT}
      viewBox={`0 0 ${WIDTH} ${HEIGHT}`}
      role="img"
      aria-label={t("healthDashboard.sparklineLabel", { total, errors })}
      className="overflow-visible"
    >
      <line
        x1={0}
        x2={WIDTH}
        y1={HEIGHT - 0.5}
        y2={HEIGHT - 0.5}
        className="stroke-border"
        strokeWidth={1}
      />
      {buckets.map((bucket, index) => {
        const x = index * (barWidth + GAP);
        const height = bucket.requests
          ? Math.max(2, (bucket.requests / max) * HEIGHT)
          : 0;
        const errorHeight = bucket.requests
          ? (bucket.errors / bucket.requests) * height
          : 0;
        const hoursAgo = buckets.length - index;
        return (
          <g key={index}>
            <title>
              {t("healthDashboard.sparklineBucket", {
                hours: hoursAgo,
                requests: bucket.requests,
                errors: bucket.errors,
              })}
            </title>
            {/* hit target taller than the mark */}
            <rect
              x={x}
              y={0}
              width={barWidth}
              height={HEIGHT}
              fill="transparent"
            />
            {height > 0 && (
              <rect
                x={x}
                y={HEIGHT - height}
                width={barWidth}
                height={height - errorHeight}
                rx={1}
                className="fill-sky-500/80 dark:fill-sky-400/80"
              />
            )}
            {errorHeight > 0 && (
              <rect
                x={x}
                y={HEIGHT - errorHeight}
                width={barWidth}
                height={errorHeight}
                className="fill-red-500 dark:fill-red-400"
              />
            )}
          </g>
        );
      })}
    </svg>
  );
}
