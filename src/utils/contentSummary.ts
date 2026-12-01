import type { ContentSummary } from "@/lib/api/bindings/import_export";

export type { ContentSummary };

export const CONTENT_SUMMARY_KEYS = [
  "providers",
  "mcpServers",
  "prompts",
  "skills",
  "profiles",
] as const;

export type ContentSummaryKey = (typeof CONTENT_SUMMARY_KEYS)[number];

export interface ContentSummaryDiffRow {
  key: ContentSummaryKey;
  /** What is here now */
  current: number;
  /** What the backup / remote snapshot has */
  incoming: number;
  /** incoming - current: negative means restoring would remove items */
  delta: number;
}

/**
 * Row-by-row comparison of two content summaries (DB-F1 / SYNC-F1). A missing
 * side counts as all zeros so an unreadable backup still renders.
 */
export function diffContentSummary(
  current: ContentSummary | null | undefined,
  incoming: ContentSummary | null | undefined,
): ContentSummaryDiffRow[] {
  return CONTENT_SUMMARY_KEYS.map((key) => {
    const c = current?.[key] ?? 0;
    const i = incoming?.[key] ?? 0;
    return { key, current: c, incoming: i, delta: i - c };
  });
}

/** True when applying `incoming` would drop items from any category. */
export function summaryLosesItems(rows: ContentSummaryDiffRow[]): boolean {
  return rows.some((row) => row.delta < 0);
}

export function formatDelta(delta: number): string {
  if (delta > 0) return `+${delta}`;
  if (delta < 0) return `${delta}`;
  return "±0";
}
