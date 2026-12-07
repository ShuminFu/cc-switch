import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { save } from "@tauri-apps/plugin-dialog";
import { toast } from "sonner";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectSeparator,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { usageApi } from "@/lib/api/usage";
import { useRequestLogs } from "@/lib/query/usage";
import { resolveUsageRange } from "@/lib/usageRange";
import { extractErrorMessage } from "@/utils/errorUtils";
import {
  getFreshInputTokens,
  isUnpricedUsage,
  type LogFilters,
  type RequestLog,
  type RequestLogStatusClass,
  type UsageRangeSelection,
} from "@/types/usage";
import {
  AlertCircle,
  ChevronLeft,
  ChevronRight,
  Download,
  Info,
} from "lucide-react";
import { UsageDateRangePicker } from "./UsageDateRangePicker";
import { RequestDetailPanel } from "./RequestDetailPanel";
import { UsageQueryError, UsageStaleDataNote } from "./UsageQueryError";
import {
  isCsvPath,
  REQUEST_LOG_CSV_DIALOG_FILTERS,
  requestLogCsvFileName,
} from "./requestLogExport";
import {
  fmtInt,
  fmtUsd,
  getLocaleFromLanguage,
  parseFiniteNumber,
} from "./format";

const ERROR_PREVIEW_MAX_CHARS = 120;

/** Hover preview of an upstream error, kept short; the dialog shows it in full. */
function errorPreview(message: string): string {
  const chars = Array.from(message.trim());
  return chars.length > ERROR_PREVIEW_MAX_CHARS
    ? `${chars.slice(0, ERROR_PREVIEW_MAX_CHARS).join("")}…`
    : chars.join("");
}

const STATUS_CLASSES: readonly RequestLogStatusClass[] = [
  "success",
  "error",
  "4xx",
  "5xx",
];

/** Exact codes offered by the status filter, below the class options. */
const STATUS_CODE_OPTIONS = [
  200, 400, 401, 403, 404, 429, 500, 502, 503, 504, 529,
] as const;

/**
 * Map a status-filter select value (`all`, `class:<class>` or `code:<n>`) to
 * the log filter fields. A class and a code are never returned together, and
 * an unknown value means "no status filter".
 */
export function parseStatusFilter(
  value: string,
): Pick<LogFilters, "statusCode" | "statusClass"> {
  if (value.startsWith("class:")) {
    const statusClass = value.slice("class:".length);
    return (STATUS_CLASSES as readonly string[]).includes(statusClass)
      ? { statusClass: statusClass as RequestLogStatusClass }
      : {};
  }
  if (value.startsWith("code:")) {
    const raw = value.slice("code:".length);
    return /^[1-5]\d\d$/.test(raw) ? { statusCode: Number(raw) } : {};
  }
  return {};
}

interface RequestLogTableProps {
  range: UsageRangeSelection;
  rangeLabel: string;
  appType?: string;
  providerName?: string;
  model?: string;
  refreshIntervalMs: number;
  onRangeChange?: (range: UsageRangeSelection) => void;
}

export function RequestLogTable({
  range,
  rangeLabel,
  appType: dashboardAppType,
  providerName,
  model,
  refreshIntervalMs,
  onRangeChange,
}: RequestLogTableProps) {
  const { t, i18n } = useTranslation();

  // 应用/Provider/模型筛选已上移到 Dashboard 顶栏（全局生效）；
  // 这里只保留日志特有的状态筛选（状态类别或精确状态码，二选一）。
  const [statusFilter, setStatusFilter] = useState("all");
  const [page, setPage] = useState(0);
  const [pageInput, setPageInput] = useState("");
  const [detailLog, setDetailLog] = useState<RequestLog | null>(null);
  const [exporting, setExporting] = useState(false);
  const pageSize = 20;

  const effectiveFilters: LogFilters = {
    appType:
      dashboardAppType && dashboardAppType !== "all"
        ? dashboardAppType
        : undefined,
    providerName,
    model,
    ...parseStatusFilter(statusFilter),
  };

  const {
    data: result,
    isLoading,
    isPlaceholderData,
    isError,
    error,
    refetch,
  } = useRequestLogs({
    filters: effectiveFilters,
    range,
    page,
    pageSize,
    options: {
      refetchInterval: refreshIntervalMs > 0 ? refreshIntervalMs : false,
    },
  });

  const logs = result?.data ?? [];
  const total = result?.total ?? 0;
  const totalPages = Math.ceil(total / pageSize);

  useEffect(() => {
    setPage(0);
  }, [
    dashboardAppType,
    providerName,
    model,
    range.customEndDate,
    range.customStartDate,
    range.preset,
  ]);

  const handleGoToPage = () => {
    const trimmed = pageInput.trim();
    if (!/^\d+$/.test(trimmed)) return;
    const parsed = Number(trimmed);
    if (parsed < 1 || parsed > totalPages) return;
    setPage(parsed - 1);
    setPageInput("");
  };

  const language = i18n.resolvedLanguage || i18n.language || "en";
  const locale = getLocaleFromLanguage(language);

  const handleExportCsv = async () => {
    if (exporting) return;
    // Disable the button before the dialog opens, so a second click cannot
    // open a second dialog while the first one (or the export) is pending.
    setExporting(true);
    try {
      const path = await save({
        defaultPath: requestLogCsvFileName(new Date()),
        filters: REQUEST_LOG_CSV_DIALOG_FILTERS,
      });
      if (!path) return;
      if (!isCsvPath(path)) {
        toast.error(t("usage.export.invalidExtension"));
        return;
      }
      // Resolve the range now (after the dialog closed), exactly as
      // useRequestLogs does at fetch time, so a live end time is current.
      const result = await usageApi.exportRequestLogsCsv(
        { ...effectiveFilters, ...resolveUsageRange(range) },
        path,
      );
      const rows = fmtInt(result.rows, locale);
      if (result.truncated) {
        toast.warning(t("usage.export.truncated", { rows }));
      } else {
        toast.success(t("usage.export.success", { rows }));
      }
    } catch (e) {
      toast.error(
        t("usage.export.failed", { message: extractErrorMessage(e) }),
      );
    } finally {
      setExporting(false);
    }
  };

  return (
    <div className="space-y-4">
      <div className="rounded-lg border bg-card/50 p-2 backdrop-blur-sm">
        <div className="flex flex-wrap items-center gap-1.5">
          {/* Status class / exact status code */}
          <Select
            value={statusFilter}
            onValueChange={(v) => {
              setStatusFilter(v);
              setPage(0);
            }}
          >
            <SelectTrigger className="h-8 w-auto min-w-[120px] bg-background text-xs">
              <SelectValue placeholder={t("usage.statusCode")} />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="all">{t("common.all")}</SelectItem>
              <SelectItem value="class:success">
                {t("usage.statusFilter.success")}
              </SelectItem>
              <SelectItem value="class:error">
                {t("usage.statusFilter.errors")}
              </SelectItem>
              <SelectItem value="class:4xx">
                {t("usage.statusFilter.clientErrors")}
              </SelectItem>
              <SelectItem value="class:5xx">
                {t("usage.statusFilter.serverErrors")}
              </SelectItem>
              <SelectSeparator />
              {STATUS_CODE_OPTIONS.map((code) => (
                <SelectItem key={code} value={`code:${code}`}>
                  {code === 200 ? "200 OK" : String(code)}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>

          {onRangeChange && (
            <UsageDateRangePicker
              selection={range}
              triggerLabel={rangeLabel}
              onApply={onRangeChange}
            />
          )}

          <Button
            type="button"
            variant="outline"
            size="sm"
            className="ml-auto h-8 gap-1.5 text-xs"
            title={t("usage.export.hint")}
            disabled={exporting}
            onClick={() => void handleExportCsv()}
          >
            <Download className="h-3.5 w-3.5" aria-hidden="true" />
            {t("usage.export.button")}
          </Button>
        </div>
      </div>

      {isLoading && !result ? (
        <div
          className="h-[400px] animate-pulse rounded bg-muted"
          data-testid="request-log-skeleton"
        />
      ) : isError && !result ? (
        <UsageQueryError
          error={error}
          onRetry={() => void refetch()}
          className="min-h-[200px]"
        />
      ) : (
        <>
          {isError && <UsageStaleDataNote error={error} />}
          <div
            className={`rounded-lg border border-border/50 bg-card/40 backdrop-blur-sm overflow-x-auto transition-opacity ${
              isPlaceholderData ? "opacity-60" : ""
            }`}
            aria-busy={isPlaceholderData ? "true" : undefined}
            data-testid="request-log-table"
          >
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead className="text-center whitespace-nowrap">
                    {t("usage.time")}
                  </TableHead>
                  <TableHead className="text-center whitespace-nowrap">
                    {t("usage.provider")}
                  </TableHead>
                  <TableHead className="text-center whitespace-nowrap">
                    {t("usage.billingModel")}
                  </TableHead>
                  <TableHead className="text-center whitespace-nowrap">
                    {t("usage.inputTokens")}
                  </TableHead>
                  <TableHead className="text-center whitespace-nowrap">
                    {t("usage.outputTokens")}
                  </TableHead>
                  <TableHead className="text-center whitespace-nowrap">
                    {t("usage.totalCost")}
                  </TableHead>
                  <TableHead className="text-center whitespace-nowrap">
                    {t("usage.timingInfo")}
                  </TableHead>
                  <TableHead className="text-center whitespace-nowrap">
                    {t("usage.status")}
                  </TableHead>
                  <TableHead className="text-center whitespace-nowrap">
                    {t("usage.source", { defaultValue: "Source" })}
                  </TableHead>
                  <TableHead className="w-10 px-1">
                    <span className="sr-only">{t("common.actions")}</span>
                  </TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {logs.length === 0 ? (
                  <TableRow>
                    <TableCell
                      colSpan={10}
                      className="text-center text-muted-foreground"
                    >
                      {t("usage.noData")}
                    </TableCell>
                  </TableRow>
                ) : (
                  logs.map((log) => {
                    const unpriced = isUnpricedUsage(log);
                    return (
                      <TableRow key={log.requestId}>
                        <TableCell className="text-center whitespace-nowrap text-xs px-1.5">
                          {new Date(log.createdAt * 1000).toLocaleString(
                            locale,
                            {
                              month: "2-digit",
                              day: "2-digit",
                              hour: "2-digit",
                              minute: "2-digit",
                            },
                          )}
                        </TableCell>
                        <TableCell className="text-center">
                          {log.providerName || t("usage.unknownProvider")}
                        </TableCell>
                        <TableCell className="text-center font-mono text-xs max-w-[200px]">
                          <div
                            className="truncate"
                            title={
                              log.requestModel && log.requestModel !== log.model
                                ? `${log.requestModel} → ${log.model}`
                                : log.model
                            }
                          >
                            {log.requestModel &&
                            log.requestModel !== log.model ? (
                              <span>
                                {log.requestModel}
                                <span className="text-muted-foreground">
                                  {" → "}
                                  {log.model}
                                </span>
                              </span>
                            ) : (
                              log.model
                            )}
                          </div>
                        </TableCell>
                        <TableCell className="text-center px-1.5">
                          {(() => {
                            const freshInput = getFreshInputTokens(log);
                            const isCacheInclusive =
                              log.inputTokens !== freshInput;
                            return (
                              <div
                                className="tabular-nums"
                                title={
                                  isCacheInclusive
                                    ? `Raw: ${log.inputTokens.toLocaleString()}`
                                    : undefined
                                }
                              >
                                {fmtInt(freshInput, locale)}
                              </div>
                            );
                          })()}
                          {(log.cacheReadTokens > 0 ||
                            log.cacheCreationTokens > 0) && (
                            <div className="text-[10px] text-muted-foreground whitespace-nowrap">
                              {[
                                log.cacheReadTokens > 0 &&
                                  `R${fmtInt(log.cacheReadTokens, locale)}`,
                                log.cacheCreationTokens > 0 &&
                                  `W${fmtInt(log.cacheCreationTokens, locale)}`,
                              ]
                                .filter(Boolean)
                                .join("·")}
                            </div>
                          )}
                        </TableCell>
                        <TableCell className="text-center">
                          {fmtInt(log.outputTokens, locale)}
                        </TableCell>
                        <TableCell className="text-center px-1.5">
                          <div
                            className={`font-medium tabular-nums ${
                              unpriced ? "text-muted-foreground" : ""
                            }`}
                          >
                            {unpriced
                              ? t("usage.unpriced", "未定价")
                              : fmtUsd(log.totalCostUsd, 4)}
                          </div>
                          {parseFiniteNumber(log.costMultiplier) != null &&
                            parseFiniteNumber(log.costMultiplier) !== 1 && (
                              <div className="text-[11px] text-muted-foreground">
                                ×
                                {parseFiniteNumber(log.costMultiplier)?.toFixed(
                                  2,
                                )}
                              </div>
                            )}
                        </TableCell>
                        <TableCell className="text-center whitespace-nowrap text-xs tabular-nums">
                          {(log.latencyMs / 1000).toFixed(1)}s
                          {log.firstTokenMs != null && (
                            <span className="text-muted-foreground">
                              /{(log.firstTokenMs / 1000).toFixed(1)}s
                            </span>
                          )}
                        </TableCell>
                        <TableCell className="text-center">
                          <span
                            className={`inline-flex items-center gap-1 ${
                              log.statusCode >= 200 && log.statusCode < 300
                                ? "text-green-600 dark:text-green-400"
                                : "text-red-600 dark:text-red-400"
                            }`}
                          >
                            {log.statusCode}
                            {log.errorMessage && (
                              <AlertCircle
                                className="h-3.5 w-3.5 shrink-0"
                                aria-hidden="true"
                              />
                            )}
                          </span>
                        </TableCell>
                        <TableCell className="text-center text-xs text-muted-foreground">
                          {log.dataSource || "proxy"}
                        </TableCell>
                        <TableCell className="px-1 text-center">
                          <Button
                            type="button"
                            variant="ghost"
                            size="icon"
                            className="h-7 w-7"
                            aria-label={t("usage.viewDetails")}
                            title={
                              log.errorMessage
                                ? errorPreview(log.errorMessage)
                                : t("usage.viewDetails")
                            }
                            onClick={() => setDetailLog(log)}
                          >
                            <Info className="h-4 w-4" aria-hidden="true" />
                          </Button>
                        </TableCell>
                      </TableRow>
                    );
                  })
                )}
              </TableBody>
            </Table>
          </div>

          <div className="flex items-center justify-between text-sm text-muted-foreground">
            <span>{t("usage.totalRecords", { total })}</span>
            <div className="flex items-center gap-1">
              <Button
                size="sm"
                variant="outline"
                disabled={page === 0}
                aria-label={t("usage.previousPage")}
                onClick={() => setPage((p) => Math.max(0, p - 1))}
              >
                <ChevronLeft className="h-4 w-4" />
              </Button>
              {(() => {
                const pages: (number | string)[] = [];
                if (totalPages <= 9) {
                  for (let i = 0; i < totalPages; i++) pages.push(i);
                } else {
                  const pageSet = new Set<number>();
                  for (let i = 0; i < 3; i++) pageSet.add(i);
                  for (let i = totalPages - 3; i < totalPages; i++)
                    pageSet.add(i);
                  for (
                    let i = Math.max(0, page - 1);
                    i <= Math.min(totalPages - 1, page + 1);
                    i++
                  )
                    pageSet.add(i);
                  const sorted = Array.from(pageSet).sort((a, b) => a - b);
                  for (let i = 0; i < sorted.length; i++) {
                    if (i > 0 && sorted[i] - sorted[i - 1] > 1) {
                      pages.push(`ellipsis-${i}`);
                    }
                    pages.push(sorted[i]);
                  }
                }
                return pages.map((p) =>
                  typeof p === "string" ? (
                    <span key={p} className="px-2 text-muted-foreground">
                      ...
                    </span>
                  ) : (
                    <Button
                      key={p}
                      variant={p === page ? "default" : "outline"}
                      size="sm"
                      className="h-8 w-8 p-0"
                      onClick={() => setPage(p)}
                    >
                      {p + 1}
                    </Button>
                  ),
                );
              })()}
              <Button
                size="sm"
                variant="outline"
                disabled={page >= totalPages - 1}
                aria-label={t("usage.nextPage")}
                onClick={() => setPage((p) => Math.min(totalPages - 1, p + 1))}
              >
                <ChevronRight className="h-4 w-4" />
              </Button>
              <div className="flex items-center gap-1 ml-2">
                <Input
                  type="text"
                  value={pageInput}
                  onChange={(e) => setPageInput(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") handleGoToPage();
                  }}
                  placeholder={t("usage.pageInputPlaceholder")}
                  className="h-8 w-16 text-center text-xs"
                />
                <Button variant="outline" size="sm" onClick={handleGoToPage}>
                  {t("usage.goToPage")}
                </Button>
              </div>
            </div>
          </div>
        </>
      )}

      {detailLog && (
        <RequestDetailPanel
          log={detailLog}
          onClose={() => setDetailLog(null)}
        />
      )}
    </div>
  );
}
