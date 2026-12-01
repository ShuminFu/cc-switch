/**
 * Sorting, state filters and CSV export of the provider health dashboard
 * (CCS-1319). Pure functions over the rows the dashboard already has.
 */
import type { ProviderHealthRow } from "@/lib/api/health";

export type HealthSortKey = "latency" | "ttft" | "errorRate";
export type HealthSortDir = "ascending" | "descending";
export interface HealthSort {
  key: HealthSortKey;
  dir: HealthSortDir;
}

export type HealthStateFilter = "open" | "half_open" | "cooldown";
export const HEALTH_STATE_FILTERS: readonly HealthStateFilter[] = [
  "open",
  "half_open",
  "cooldown",
];

const SORT_VALUE: Record<
  HealthSortKey,
  (row: ProviderHealthRow) => number | null
> = {
  latency: (row) => row.stats.p50LatencyMs ?? null,
  ttft: (row) => row.stats.ttftP50Ms ?? null,
  errorRate: (row) => row.stats.errorRate ?? null,
};

/** Rows sorted by `sort`; rows without a value always come last. */
export function sortHealthRows(
  rows: ProviderHealthRow[],
  sort: HealthSort | null,
): ProviderHealthRow[] {
  if (!sort) return rows;
  const value = SORT_VALUE[sort.key];
  const sign = sort.dir === "ascending" ? 1 : -1;
  return [...rows].sort((a, b) => {
    const va = value(a);
    const vb = value(b);
    if (va === null && vb === null) return 0;
    if (va === null) return 1;
    if (vb === null) return -1;
    return (va - vb) * sign;
  });
}

/** Header click: ascending, then descending, then unsorted. */
export function nextSort(
  current: HealthSort | null,
  key: HealthSortKey,
): HealthSort | null {
  if (!current || current.key !== key) return { key, dir: "ascending" };
  return current.dir === "ascending" ? { key, dir: "descending" } : null;
}

export function matchesStateFilter(
  row: ProviderHealthRow,
  filter: HealthStateFilter,
  now: number,
): boolean {
  if (filter === "cooldown") {
    return !!row.cooldown && row.cooldown.untilEpochMs > now;
  }
  return row.state === filter;
}

/** No chip selected: every row; otherwise rows matching any chip. */
export function filterByState(
  rows: ProviderHealthRow[],
  filters: ReadonlySet<HealthStateFilter>,
  now: number,
): ProviderHealthRow[] {
  if (filters.size === 0) return rows;
  return rows.filter((row) =>
    [...filters].some((filter) => matchesStateFilter(row, filter, now)),
  );
}

const CSV_COLUMNS = [
  "provider",
  "provider_id",
  "app",
  "state",
  "current",
  "latency_p50_ms",
  "latency_p95_ms",
  "ttft_p50_ms",
  "error_rate",
  "requests",
  "errors",
  "base_url",
] as const;

function csvCell(value: string | number | boolean | null | undefined): string {
  if (value === null || value === undefined) return "";
  const text = String(value);
  return /[",\n\r]/.test(text) ? `"${text.replace(/"/g, '""')}"` : text;
}

/** The rows as CSV (RFC 4180), with machine-readable column names. */
export function healthRowsToCsv(rows: ProviderHealthRow[]): string {
  const lines = rows.map((row) =>
    [
      row.providerName,
      row.providerId,
      row.appType,
      row.state,
      row.isCurrent,
      row.stats.p50LatencyMs,
      row.stats.p95LatencyMs,
      row.stats.ttftP50Ms,
      row.stats.errorRate,
      row.stats.requests,
      row.stats.errors,
      row.baseUrl,
    ]
      .map(csvCell)
      .join(","),
  );
  return [CSV_COLUMNS.join(","), ...lines].join("\n") + "\n";
}

const SORT_STORAGE_KEY = "cc-switch:health-dashboard-sort";

export function loadHealthSort(): HealthSort | null {
  try {
    const raw = localStorage.getItem(SORT_STORAGE_KEY);
    const parsed = raw ? (JSON.parse(raw) as Partial<HealthSort>) : null;
    if (
      parsed &&
      parsed.key &&
      parsed.key in SORT_VALUE &&
      (parsed.dir === "ascending" || parsed.dir === "descending")
    ) {
      return { key: parsed.key, dir: parsed.dir };
    }
  } catch {
    // Per-device convenience only.
  }
  return null;
}

export function saveHealthSort(sort: HealthSort | null): void {
  try {
    if (sort) localStorage.setItem(SORT_STORAGE_KEY, JSON.stringify(sort));
    else localStorage.removeItem(SORT_STORAGE_KEY);
  } catch {
    // Per-device convenience only.
  }
}
