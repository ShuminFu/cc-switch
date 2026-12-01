import { useEffect, useState } from "react";
import { toast } from "sonner";
import { IconButton } from "@/components/ui/icon-button";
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
import { useRequestLogs } from "@/lib/query/usage";
import {
  getFreshInputTokens,
  isUnpricedUsage,
  type LogFilters,
  type StatusClassFilter,
  type UsageRangeSelection,
} from "@/types/usage";
import { ChevronLeft, ChevronRight, Download, Loader2 } from "lucide-react";
import { QueryError, hasBlockingError } from "@/components/common/QueryState";
import { useSessionStoredState } from "@/hooks/useSessionStoredState";
import { resolveUsageRange } from "@/lib/usageRange";
import { usageApi } from "@/lib/api/usage";
import { extractErrorMessage } from "@/utils/errorUtils";
import { RequestDetailPanel } from "./RequestDetailPanel";
import {
  buildRequestLogExport,
  fetchAllRequestLogs,
  type RequestLogExportFormat,
} from "./requestLogExport";
import { UsageDateRangePicker } from "./UsageDateRangePicker";
import {
  fmtInt,
  fmtUsd,
  getLocaleFromLanguage,
  parseFiniteNumber,
} from "./format";
import {} from "@/lib/locale";

/** UX-06: status filter of the log table (class and/or exact code). */
export interface LogStatusFilter {
  statusClass?: StatusClassFilter;
  statusCode?: number;
}

const STATUS_CLASSES: StatusClassFilter[] = ["2xx", "4xx", "5xx", "error"];

function isLogStatusFilter(v: unknown): v is LogStatusFilter {
  if (!v || typeof v !== "object") return false;
  const f = v as Record<string, unknown>;
  return (
    (f.statusClass === undefined ||
      STATUS_CLASSES.includes(f.statusClass as StatusClassFilter)) &&
    (f.statusCode === undefined || typeof f.statusCode === "number")
  );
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
  // 这里只保留日志特有的状态码筛选。
  const [statusFilter, setStatusFilter] =
    useSessionStoredState<LogStatusFilter>(
      "usage.filters.logStatus",
      {},
      isLogStatusFilter,
    );
  const [codeInput, setCodeInput] = useState(
    statusFilter.statusCode?.toString() ?? "",
  );
  const [page, setPage] = useState(0);
  const [detailId, setDetailId] = useState<string | null>(null);
  const [exporting, setExporting] = useState<RequestLogExportFormat | null>(
    null,
  );
  const [pageInput, setPageInput] = useState("");
  const pageSize = 20;

  const effectiveFilters: LogFilters = {
    appType:
      dashboardAppType && dashboardAppType !== "all"
        ? dashboardAppType
        : undefined,
    providerName,
    model,
    statusCode: statusFilter.statusCode,
    statusClass: statusFilter.statusClass,
  };

  const logsQuery = useRequestLogs({
    filters: effectiveFilters,
    range,
    page,
    pageSize,
    options: {
      refetchInterval: refreshIntervalMs > 0 ? refreshIntervalMs : false,
    },
  });
  const { data: result, isLoading, isPlaceholderData } = logsQuery;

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

  const applyCodeInput = (raw: string) => {
    setCodeInput(raw);
    const trimmed = raw.trim();
    if (trimmed === "") {
      setStatusFilter((f) => ({ ...f, statusCode: undefined }));
      setPage(0);
    } else if (/^[1-5]\d\d$/.test(trimmed)) {
      setStatusFilter((f) => ({ ...f, statusCode: Number(trimmed) }));
      setPage(0);
    }
  };

  const handleExport = async (format: RequestLogExportFormat) => {
    setExporting(format);
    try {
      // the whole filtered range, not just this page; endDate pinned to now
      const resolved = resolveUsageRange(range);
      const rows = await fetchAllRequestLogs({
        ...effectiveFilters,
        ...resolved,
      });
      const content = buildRequestLogExport(rows, format);
      const stamp = new Date().toISOString().slice(0, 10);
      const saved = await usageApi.saveRequestLogExport(
        `request-logs-${stamp}.${format}`,
        content,
      );
      // cancelling the save dialog is not an error (UX-05)
      if (saved) {
        toast.success(t("usage.exportDone", { count: rows.length }));
      }
    } catch (error) {
      toast.error(t("usage.exportFailed"), {
        description: extractErrorMessage(error) || undefined,
      });
    } finally {
      setExporting(null);
    }
  };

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

  return (
    <div className="space-y-4">
      <div className="rounded-lg border bg-card/50 p-2 backdrop-blur-xs">
        <div className="flex flex-wrap items-center gap-1.5">
          {/* Status class + exact code (UX-06) */}
          <Select
            value={statusFilter.statusClass ?? "all"}
            onValueChange={(v) => {
              setStatusFilter((f) => ({
                ...f,
                statusClass: v === "all" ? undefined : (v as StatusClassFilter),
              }));
              setPage(0);
            }}
          >
            <SelectTrigger
              className="h-8 w-[130px] bg-background text-xs"
              aria-label={t("usage.statusClassFilter")}
            >
              <SelectValue placeholder={t("usage.statusCode")} />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="all">{t("common.all")}</SelectItem>
              <SelectItem value="2xx">{t("usage.statusClass2xx")}</SelectItem>
              <SelectItem value="4xx">{t("usage.statusClass4xx")}</SelectItem>
              <SelectItem value="5xx">{t("usage.statusClass5xx")}</SelectItem>
              <SelectItem value="error">
                {t("usage.statusClassError")}
              </SelectItem>
            </SelectContent>
          </Select>
          <Input
            type="text"
            inputMode="numeric"
            maxLength={3}
            value={codeInput}
            onChange={(e) => applyCodeInput(e.target.value)}
            placeholder={t("usage.statusCodePlaceholder")}
            aria-label={t("usage.statusCode")}
            className="h-8 w-20 text-center text-xs"
          />

          {onRangeChange && (
            <UsageDateRangePicker
              selection={range}
              triggerLabel={rangeLabel}
              onApply={onRangeChange}
            />
          )}

          <div className="ml-auto flex items-center gap-1">
            {(["csv", "json"] as const).map((format) => (
              <Button
                key={format}
                type="button"
                variant="outline"
                size="sm"
                className="h-8 gap-1.5 text-xs"
                disabled={exporting !== null}
                onClick={() => void handleExport(format)}
                aria-label={t("usage.exportAs", {
                  format: format.toUpperCase(),
                })}
              >
                {exporting === format ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <Download className="h-3.5 w-3.5" />
                )}
                {format.toUpperCase()}
              </Button>
            ))}
          </div>
        </div>
      </div>

      {hasBlockingError(logsQuery) ? (
        <div className="rounded-lg border border-border/50 bg-card/40">
          <QueryError error={logsQuery.error} onRetry={logsQuery.refetch} />
        </div>
      ) : isLoading ? (
        <div className="h-[400px] animate-pulse rounded-sm bg-gray-100" />
      ) : (
        <>
          <div
            className="rounded-lg border border-border/50 bg-card/40 backdrop-blur-xs overflow-x-auto"
            aria-busy={isPlaceholderData}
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
                    {t("usage.source")}
                  </TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {logs.length === 0 ? (
                  <TableRow>
                    <TableCell
                      colSpan={9}
                      className="text-center text-muted-foreground"
                    >
                      {t("usage.noData")}
                    </TableCell>
                  </TableRow>
                ) : (
                  logs.map((log) => {
                    const unpriced = isUnpricedUsage(log);
                    return (
                      <TableRow
                        key={log.requestId}
                        data-testid="request-log-row"
                        tabIndex={0}
                        aria-label={t("usage.openRequestDetail", {
                          model: log.model,
                        })}
                        className="cursor-pointer focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                        onClick={() => setDetailId(log.requestId)}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" || e.key === " ") {
                            e.preventDefault();
                            setDetailId(log.requestId);
                          }
                        }}
                      >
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
                                    ? `Raw: ${fmtInt(log.inputTokens, locale)}`
                                    : undefined
                                }
                              >
                                {fmtInt(freshInput, locale)}
                              </div>
                            );
                          })()}
                          {(log.cacheReadTokens > 0 ||
                            log.cacheCreationTokens > 0) && (
                            <div className="text-[11px] text-muted-foreground whitespace-nowrap">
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
                              ? t("usage.unpriced")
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
              <IconButton
                label={t("a11y.previous")}
                size="sm"
                variant="outline"
                disabled={page === 0}
                onClick={() => setPage((p) => Math.max(0, p - 1))}
              >
                <ChevronLeft className="h-4 w-4" />
              </IconButton>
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
              <IconButton
                label={t("a11y.next")}
                size="sm"
                variant="outline"
                disabled={page >= totalPages - 1}
                onClick={() => setPage((p) => Math.min(totalPages - 1, p + 1))}
              >
                <ChevronRight className="h-4 w-4" />
              </IconButton>
              <div className="flex items-center gap-1 ml-2">
                <Input
                  aria-label={t("a11y.pageNumber")}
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

      {detailId && (
        <RequestDetailPanel
          requestId={detailId}
          onClose={() => setDetailId(null)}
        />
      )}
    </div>
  );
}
