import type { PaginatedLogs, RequestLog } from "@/types/usage";

type CsvCellValue = string | number | null | undefined;

export interface CsvColumn<T> {
  header: string;
  /**
   * Numeric cells are written verbatim when they hold a finite number, so
   * spreadsheets keep them as numbers (e.g. negative values stay negative).
   */
  numeric?: boolean;
  value: (row: T) => CsvCellValue;
}

export const REQUEST_LOG_CSV_COLUMNS: CsvColumn<RequestLog>[] = [
  {
    header: "time",
    value: (log) => new Date(log.createdAt * 1000).toISOString(),
  },
  { header: "app", value: (log) => log.appType },
  { header: "provider", value: (log) => log.providerName || log.providerId },
  { header: "requestModel", value: (log) => log.requestModel },
  { header: "model", value: (log) => log.model },
  { header: "inputTokens", numeric: true, value: (log) => log.inputTokens },
  { header: "outputTokens", numeric: true, value: (log) => log.outputTokens },
  {
    header: "cacheReadTokens",
    numeric: true,
    value: (log) => log.cacheReadTokens,
  },
  {
    header: "cacheCreationTokens",
    numeric: true,
    value: (log) => log.cacheCreationTokens,
  },
  { header: "totalCostUsd", numeric: true, value: (log) => log.totalCostUsd },
  { header: "latencyMs", numeric: true, value: (log) => log.latencyMs },
  { header: "firstTokenMs", numeric: true, value: (log) => log.firstTokenMs },
  { header: "statusCode", numeric: true, value: (log) => log.statusCode },
  { header: "errorMessage", value: (log) => log.errorMessage },
  { header: "dataSource", value: (log) => log.dataSource || "proxy" },
];

const UTF8_BOM = "\uFEFF";
const CRLF = "\r\n";
const NUMERIC_LITERAL = /^-?\d+(\.\d+)?([eE][+-]?\d+)?$/;
const FORMULA_TRIGGER = /^[=+\-@\t\r]/;
const NEEDS_QUOTING = /[",\r\n]/;

function isNumericLiteral(value: string | number): boolean {
  return typeof value === "number"
    ? Number.isFinite(value)
    : NUMERIC_LITERAL.test(value);
}

function quote(text: string): string {
  return NEEDS_QUOTING.test(text) ? `"${text.replace(/"/g, '""')}"` : text;
}

function formatCell(value: CsvCellValue, numeric: boolean): string {
  if (value == null) return "";
  if (numeric && isNumericLiteral(value)) return String(value);
  const text = String(value);
  // Neutralize spreadsheet formula injection (OWASP CSV injection guidance).
  return quote(FORMULA_TRIGGER.test(text) ? `'${text}` : text);
}

/**
 * Serialize request logs as RFC 4180 CSV: CRLF line endings, a UTF-8 BOM so
 * Excel detects the encoding, and text cells guarded against formula
 * injection.
 */
export function buildRequestLogsCsv(
  rows: RequestLog[],
  columns: CsvColumn<RequestLog>[] = REQUEST_LOG_CSV_COLUMNS,
): string {
  const lines = [columns.map((column) => quote(column.header)).join(",")];
  for (const row of rows) {
    lines.push(
      columns
        .map((column) => formatCell(column.value(row), !!column.numeric))
        .join(","),
    );
  }
  return UTF8_BOM + lines.map((line) => line + CRLF).join("");
}

export const REQUEST_LOG_EXPORT_PAGE_SIZE = 1000;
export const REQUEST_LOG_EXPORT_MAX_ROWS = 50_000;

export interface CollectedRequestLogs {
  rows: RequestLog[];
  /** True when more logs matched than `maxRows` allowed to collect. */
  truncated: boolean;
}

/**
 * Page through `fetchPage` (0-based pages) until a short page, the reported
 * total, or `maxRows` is reached.
 */
export async function collectRequestLogs(
  fetchPage: (page: number, pageSize: number) => Promise<PaginatedLogs>,
  {
    pageSize = REQUEST_LOG_EXPORT_PAGE_SIZE,
    maxRows = REQUEST_LOG_EXPORT_MAX_ROWS,
  }: { pageSize?: number; maxRows?: number } = {},
): Promise<CollectedRequestLogs> {
  const rows: RequestLog[] = [];
  let total = 0;
  for (let page = 0; ; page++) {
    const result = await fetchPage(page, pageSize);
    total = result.total;
    rows.push(...result.data);
    if (
      result.data.length < pageSize ||
      rows.length >= total ||
      rows.length >= maxRows
    ) {
      break;
    }
  }
  return {
    rows: rows.slice(0, maxRows),
    truncated: rows.length > maxRows || total > maxRows,
  };
}
