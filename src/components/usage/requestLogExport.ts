import { usageApi } from "@/lib/api/usage";
import type { LogFilters, RequestLog } from "@/types/usage";

/** UX-06: columns of a request-log export, in order. */
export const REQUEST_LOG_EXPORT_COLUMNS = [
  "requestId",
  "createdAt",
  "appType",
  "providerId",
  "providerName",
  "model",
  "requestModel",
  "pricingModel",
  "statusCode",
  "errorMessage",
  "inputTokens",
  "outputTokens",
  "cacheReadTokens",
  "cacheCreationTokens",
  "inputCostUsd",
  "outputCostUsd",
  "cacheReadCostUsd",
  "cacheCreationCostUsd",
  "totalCostUsd",
  "costMultiplier",
  "isStreaming",
  "latencyMs",
  "firstTokenMs",
  "durationMs",
  "dataSource",
] as const satisfies ReadonlyArray<keyof RequestLog>;

export type RequestLogExportFormat = "csv" | "json";

function csvCell(value: unknown): string {
  if (value === undefined || value === null) return "";
  const text = String(value);
  // RFC 4180 quoting; also neutralise spreadsheet formulas
  const safe =
    /^[=+\-@\t\r]/.test(text) && !/^-?\d/.test(text) ? `'${text}` : text;
  return /[",\r\n]/.test(safe) ? `"${safe.replace(/"/g, '""')}"` : safe;
}

/**
 * Serialise logs; `createdAt` becomes an ISO-8601 UTC timestamp and missing
 * optional fields are null (JSON) / empty (CSV), so every row has every column.
 */
export function buildRequestLogExport(
  logs: RequestLog[],
  format: RequestLogExportFormat,
): string {
  const rows = logs.map((log) => {
    const row: Record<string, unknown> = {};
    for (const col of REQUEST_LOG_EXPORT_COLUMNS) {
      row[col] =
        col === "createdAt"
          ? new Date(log.createdAt * 1000).toISOString()
          : (log[col] ?? null);
    }
    return row;
  });
  if (format === "json") return JSON.stringify(rows, null, 2) + "\n";
  const lines = [REQUEST_LOG_EXPORT_COLUMNS.join(",")];
  for (const row of rows) {
    lines.push(
      REQUEST_LOG_EXPORT_COLUMNS.map((c) => csvCell(row[c])).join(","),
    );
  }
  return lines.join("\r\n") + "\r\n";
}

const EXPORT_PAGE_SIZE = 500;
/** Hard cap so a runaway export cannot exhaust memory. */
export const MAX_EXPORT_ROWS = 100_000;

/**
 * Every log matching `filters` (the resolved date range included), newest
 * first. `endDate` is pinned by the caller, so rows arriving during the
 * export cannot shift pages.
 */
export async function fetchAllRequestLogs(
  filters: LogFilters,
): Promise<RequestLog[]> {
  const all: RequestLog[] = [];
  for (let page = 0; ; page++) {
    const result = await usageApi.getRequestLogs(
      filters,
      page,
      EXPORT_PAGE_SIZE,
    );
    all.push(...result.data);
    if (
      result.data.length < EXPORT_PAGE_SIZE ||
      all.length >= result.total ||
      all.length >= MAX_EXPORT_ROWS
    ) {
      break;
    }
  }
  return all.slice(0, MAX_EXPORT_ROWS);
}
