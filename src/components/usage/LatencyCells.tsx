import { useTranslation } from "react-i18next";
import { TableCell, TableHead } from "@/components/ui/table";
import type { LatencyStats } from "@/lib/api/usageControls";

/** "1.2s" / "850ms". */
export function fmtMs(ms: number | null | undefined): string {
  if (ms == null) return "—";
  return ms >= 1000 ? `${(ms / 1000).toFixed(1)}s` : `${ms}ms`;
}

/** Median latency over the range as a tiny line (OB-04). */
export function LatencySparkline({
  points,
  label,
}: {
  points: Array<number | null>;
  label: string;
}) {
  const values = points.filter((p): p is number => p != null);
  if (values.length < 2) {
    return <span className="text-muted-foreground">—</span>;
  }
  const max = Math.max(...values);
  const min = Math.min(...values);
  const w = 64;
  const h = 18;
  const step = w / Math.max(points.length - 1, 1);
  const y = (v: number) =>
    max === min ? h / 2 : h - 1 - ((v - min) / (max - min)) * (h - 2);
  const path = points
    .map((v, i) => (v == null ? null : `${(i * step).toFixed(1)},${y(v)}`))
    .filter(Boolean)
    .join(" ");
  return (
    <svg
      width={w}
      height={h}
      viewBox={`0 0 ${w} ${h}`}
      role="img"
      aria-label={label}
      className="inline-block text-primary"
    >
      <polyline
        points={path}
        fill="none"
        stroke="currentColor"
        strokeWidth={1.5}
      />
    </svg>
  );
}

/** Header cells for the latency columns. */
export function LatencyHeads() {
  const { t } = useTranslation();
  return (
    <>
      <TableHead className="text-right">{t("usage.latencyP50P95")}</TableHead>
      <TableHead className="text-right">{t("usage.ttftP50P95")}</TableHead>
      <TableHead className="text-right">{t("usage.latencyTrend")}</TableHead>
    </>
  );
}

/** Body cells for one row; `stats` missing = no successful proxied requests. */
export function LatencyRowCells({ stats }: { stats?: LatencyStats }) {
  const { t } = useTranslation();
  if (!stats) {
    return (
      <>
        <TableCell className="text-right text-muted-foreground">—</TableCell>
        <TableCell className="text-right text-muted-foreground">—</TableCell>
        <TableCell className="text-right text-muted-foreground">—</TableCell>
      </>
    );
  }
  return (
    <>
      <TableCell className="text-right whitespace-nowrap">
        {fmtMs(stats.p50LatencyMs)} / {fmtMs(stats.p95LatencyMs)}
      </TableCell>
      <TableCell className="text-right whitespace-nowrap">
        {stats.firstTokenCount > 0
          ? `${fmtMs(stats.p50FirstTokenMs)} / ${fmtMs(stats.p95FirstTokenMs)}`
          : "—"}
      </TableCell>
      <TableCell className="text-right">
        <LatencySparkline
          points={stats.sparkline}
          label={t("usage.latencyTrendLabel", { name: stats.label })}
        />
      </TableCell>
    </>
  );
}
