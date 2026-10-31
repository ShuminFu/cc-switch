/** Upper bound on rendered points; longer series are aggregated (PERF-21). */
export const MAX_TREND_POINTS = 180;

/** The fields of a chart row that downsampling sums or keeps. */
export interface TrendPoint {
  rawDate: string;
  label: string;
  inputTokens: number;
  outputTokens: number;
  cacheCreationTokens: number;
  cacheReadTokens: number;
  cost: number | null;
}

const SUMMED_KEYS = [
  "inputTokens",
  "outputTokens",
  "cacheCreationTokens",
  "cacheReadTokens",
] as const;

/**
 * Aggregate consecutive buckets so at most `maxPoints` remain. Token counts
 * and cost are summed (totals are preserved); each group keeps the keys and
 * labels of its first bucket, so x-axis categories stay unique.
 */
export function downsampleTrendPoints<T extends TrendPoint>(
  points: T[],
  maxPoints: number = MAX_TREND_POINTS,
): T[] {
  if (points.length <= maxPoints || maxPoints < 1) return points;
  const groupSize = Math.ceil(points.length / maxPoints);
  const result: T[] = [];
  for (let i = 0; i < points.length; i += groupSize) {
    const group = points.slice(i, i + groupSize);
    const merged: T = { ...group[0] };
    for (const key of SUMMED_KEYS) {
      merged[key] = group.reduce((sum, p) => sum + (p[key] || 0), 0);
    }
    const costs = group
      .map((p) => p.cost)
      .filter((c): c is number => c != null);
    merged.cost = costs.length ? costs.reduce((a, b) => a + b, 0) : null;
    result.push(merged);
  }
  return result;
}

function trimFixed(value: number, digits: number): string {
  return value.toFixed(digits).replace(/\.?0+$/, "");
}

/** Cost axis tick without long float tails: `$0`, `$0.0012`, `$1.5`, `$120`. */
export function formatCostTick(value: number): string {
  if (!Number.isFinite(value) || value === 0) return "$0";
  const abs = Math.abs(value);
  const digits = abs >= 100 ? 0 : abs >= 1 ? 2 : 4;
  return `${value < 0 ? "-" : ""}$${trimFixed(abs, digits)}`;
}
