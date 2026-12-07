import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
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
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { toast } from "sonner";
import { useRequestLogs } from "@/lib/query/usage";
import { usageApi } from "@/lib/api/usage";
import { resolveUsageRange } from "@/lib/usageRange";
import { buildRequestLogsCsv, collectRequestLogs } from "@/lib/usageCsv";
import {
  getFreshInputTokens,
  isUnpricedUsage,
  type LogFilters,
  type LogStatusClass,
  type RequestLog,
  type UsageRangeSelection,
} from "@/types/usage";
import { extractErrorMessage } from "@/utils/errorUtils";
import {
  ChevronLeft,
  ChevronRight,
  Download,
  Loader2,
  Search,
} from "lucide-react";
import { UsageDateRangePicker } from "./UsageDateRangePicker";
import { RequestDetailPanel } from "./RequestDetailPanel";
import {
  fmtInt,
  fmtUsd,
  getLocaleFromLanguage,
  parseFiniteNumber,
} from "./format";

const SEARCH_DEBOUNCE_MS = 300;
/** 与后端 LOG_SEARCH_MAX_CHARS 一致 */
const SEARCH_MAX_LENGTH = 200;

const STATUS_CLASS_PREFIX = "class:";
const STATUS_CLASS_OPTIONS: ReadonlyArray<{
  value: LogStatusClass;
  labelKey: string;
}> = [
  { value: "success", labelKey: "usage.statusFilter.success" },
  { value: "error", labelKey: "usage.statusFilter.error" },
  { value: "client_error", labelKey: "usage.statusFilter.clientError" },
  { value: "server_error", labelKey: "usage.statusFilter.serverError" },
];
const STATUS_CODE_OPTIONS: ReadonlyArray<{ value: string; label: string }> = [
  { value: "200", label: "200 OK" },
  { value: "400", label: "400" },
  { value: "401", label: "401" },
  { value: "429", label: "429" },
  { value: "500", label: "500" },
];

/**
 * 状态下拉框的取值（"all" / "class:<类别>" / 精确状态码）映射为过滤条件；
 * 类别与精确状态码互斥，永远不会同时出现。
 */
function statusFilterToLogFilters(
  value: string,
): Pick<LogFilters, "statusClass" | "statusCode"> {
  if (value.startsWith(STATUS_CLASS_PREFIX)) {
    const option = STATUS_CLASS_OPTIONS.find(
      (o) => STATUS_CLASS_PREFIX + o.value === value,
    );
    return option ? { statusClass: option.value } : {};
  }
  const code = Number.parseInt(value, 10);
  return Number.isFinite(code) ? { statusCode: code } : {};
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
  // 这里只保留日志特有的状态筛选与文本搜索。
  const [statusFilter, setStatusFilter] = useState("all");
  const [searchInput, setSearchInput] = useState("");
  const [search, setSearch] = useState("");
  const [page, setPage] = useState(0);
  const [pageInput, setPageInput] = useState("");
  const pageSize = 20;
  const [selectedLog, setSelectedLog] = useState<RequestLog | null>(null);
  const activeRowRef = useRef<HTMLTableRowElement | null>(null);
  const [exporting, setExporting] = useState(false);

  // 输入停顿后才把搜索词交给查询，并回到第一页。
  useEffect(() => {
    const next = searchInput.trim();
    if (next === search) return;
    const timer = setTimeout(() => {
      setSearch(next);
      setPage(0);
    }, SEARCH_DEBOUNCE_MS);
    return () => clearTimeout(timer);
  }, [searchInput, search]);

  const effectiveFilters: LogFilters = {
    appType:
      dashboardAppType && dashboardAppType !== "all"
        ? dashboardAppType
        : undefined,
    providerName,
    model,
    ...statusFilterToLogFilters(statusFilter),
    search: search || undefined,
  };

  const {
    data: result,
    isLoading,
    isError,
    error,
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

  const loadErrorDetail = isError ? extractErrorMessage(error) : "";

  const openDetail = (log: RequestLog, row: HTMLTableRowElement) => {
    activeRowRef.current = row;
    setSelectedLog(log);
  };

  const restoreRowFocus = (event: Event) => {
    const row = activeRowRef.current;
    if (row?.isConnected) {
      event.preventDefault();
      row.focus();
    }
  };

  const handleExportCsv = async () => {
    setExporting(true);
    try {
      // Resolve the range once so every page shares the same time window.
      const filters: LogFilters = {
        ...effectiveFilters,
        ...resolveUsageRange(range),
      };
      const { rows, truncated } = await collectRequestLogs((p, size) =>
        usageApi.getRequestLogs(filters, p, size),
      );
      const savedPath = await usageApi.saveTextExport(
        `cc-switch-request-logs-${formatFileStamp(new Date())}.csv`,
        buildRequestLogsCsv(rows),
      );
      if (!savedPath) return;
      if (truncated) {
        toast.warning(t("usage.exportTruncated", { count: rows.length }), {
          description: savedPath,
          closeButton: true,
        });
      } else {
        toast.success(t("usage.exportSuccess", { count: rows.length }), {
          description: savedPath,
          closeButton: true,
        });
      }
    } catch (err) {
      console.error("[RequestLogTable] CSV export failed", err);
      toast.error(
        t("usage.exportFailed", {
          error: extractErrorMessage(err) || String(err),
        }),
      );
    } finally {
      setExporting(false);
    }
  };

  return (
    <div className="space-y-4">
      <div className="rounded-lg border bg-card/50 p-2 backdrop-blur-sm">
        <div className="flex flex-wrap items-center gap-1.5">
          {/* Status class or exact status code */}
          <Select
            value={statusFilter}
            onValueChange={(v) => {
              setStatusFilter(v);
              setPage(0);
            }}
          >
            {/* Grows with the label: "クライアントエラー (4xx)" is wider than 150px. */}
            <SelectTrigger className="h-8 w-auto min-w-[150px] gap-2 bg-background text-xs">
              <SelectValue placeholder={t("usage.statusCode")} />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="all">{t("common.all")}</SelectItem>
              {STATUS_CLASS_OPTIONS.map((option) => (
                <SelectItem
                  key={option.value}
                  value={STATUS_CLASS_PREFIX + option.value}
                >
                  {t(option.labelKey)}
                </SelectItem>
              ))}
              {STATUS_CODE_OPTIONS.map((option) => (
                <SelectItem key={option.value} value={option.value}>
                  {option.label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>

          <div className="relative">
            <Search className="pointer-events-none absolute left-2 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
            <Input
              value={searchInput}
              onChange={(e) => setSearchInput(e.target.value)}
              placeholder={t("usage.searchLogsPlaceholder")}
              aria-label={t("usage.searchLogsPlaceholder")}
              maxLength={SEARCH_MAX_LENGTH}
              className="h-8 w-[180px] bg-background pl-7 text-xs"
            />
          </div>

          {onRangeChange && (
            <UsageDateRangePicker
              selection={range}
              triggerLabel={rangeLabel}
              onApply={onRangeChange}
            />
          )}

          <Button
            variant="outline"
            size="sm"
            className="ml-auto h-8 text-xs"
            disabled={exporting || total === 0}
            onClick={handleExportCsv}
          >
            {exporting ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <Download className="h-3.5 w-3.5" />
            )}
            {t("usage.exportCsv")}
          </Button>
        </div>
      </div>

      {isLoading ? (
        <div className="h-[400px] animate-pulse rounded bg-muted" />
      ) : (
        <>
          <div className="rounded-lg border border-border/50 bg-card/40 backdrop-blur-sm overflow-x-auto">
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
                </TableRow>
              </TableHeader>
              <TableBody>
                {logs.length === 0 ? (
                  <TableRow>
                    {isError ? (
                      <TableCell
                        colSpan={9}
                        className="text-center text-red-600 dark:text-red-400"
                        role="alert"
                      >
                        {t("usage.logsLoadFailed")}
                        {loadErrorDetail && `: ${loadErrorDetail}`}
                      </TableCell>
                    ) : (
                      <TableCell
                        colSpan={9}
                        className="text-center text-muted-foreground"
                      >
                        {t("usage.noData")}
                      </TableCell>
                    )}
                  </TableRow>
                ) : (
                  logs.map((log) => {
                    const unpriced = isUnpricedUsage(log);
                    const timeLabel = new Date(
                      log.createdAt * 1000,
                    ).toLocaleString(locale, {
                      month: "2-digit",
                      day: "2-digit",
                      hour: "2-digit",
                      minute: "2-digit",
                    });
                    return (
                      <TableRow
                        key={log.requestId}
                        tabIndex={0}
                        role="button"
                        aria-label={`${t("usage.requestDetail")}: ${timeLabel}, ${log.model}`}
                        className="cursor-pointer focus-visible:bg-muted/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
                        onClick={(e) => openDetail(log, e.currentTarget)}
                        onKeyDown={(e) => {
                          if (e.target !== e.currentTarget) return;
                          if (e.key === "Enter" || e.key === " ") {
                            e.preventDefault();
                            openDetail(log, e.currentTarget);
                          }
                        }}
                      >
                        <TableCell className="text-center whitespace-nowrap text-xs px-1.5">
                          {timeLabel}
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
                            className={
                              log.statusCode >= 200 && log.statusCode < 300
                                ? "text-green-600"
                                : "text-red-600"
                            }
                          >
                            {log.statusCode}
                          </span>
                        </TableCell>
                        <TableCell className="text-center text-xs text-muted-foreground">
                          {log.dataSource || "proxy"}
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

      {selectedLog && (
        <RequestDetailPanel
          requestId={selectedLog.requestId}
          initialData={selectedLog}
          onClose={() => setSelectedLog(null)}
          onCloseAutoFocus={restoreRowFocus}
        />
      )}
    </div>
  );
}

function formatFileStamp(date: Date): string {
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${date.getFullYear()}${pad(date.getMonth() + 1)}${pad(date.getDate())}_${pad(date.getHours())}${pad(date.getMinutes())}${pad(date.getSeconds())}`;
}
