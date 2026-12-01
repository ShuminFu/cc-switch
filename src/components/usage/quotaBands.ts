import type { QuotaWindow } from "@/lib/api/usageInsights";

export interface ChartPoint {
  /** Bucket start, unix seconds */
  ts: number;
  label: string;
}

export interface QuotaBand {
  key: string;
  x1: string;
  x2: string;
  window: QuotaWindow;
}

/**
 * Map quota windows onto the chart's category axis (USE-F7): a band spans
 * the first bucket that overlaps the window to the last one. Windows outside
 * the chart are dropped; points must be sorted by `ts`.
 */
export function quotaBandsForChart(
  points: ChartPoint[],
  windows: QuotaWindow[],
  bucketSeconds: number,
): QuotaBand[] {
  if (points.length === 0) return [];
  const bands: QuotaBand[] = [];
  for (const w of windows) {
    const covered = points.filter(
      (p) => p.ts < w.endTs && p.ts + bucketSeconds > w.startTs,
    );
    if (covered.length === 0) continue;
    bands.push({
      key: `${w.appType}:${w.tier}:${w.startTs}`,
      x1: covered[0].label,
      x2: covered[covered.length - 1].label,
      window: w,
    });
  }
  return bands;
}
