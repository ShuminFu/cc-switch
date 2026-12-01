import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useVirtualizer } from "@tanstack/react-virtual";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { Radio, RotateCcw, X } from "lucide-react";
import { toast } from "@/lib/toast";
import { Button } from "@/components/ui/button";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { useProvidersQuery } from "@/lib/query/queries";
import {
  proxyToolsApi,
  type LiveRequestLog,
  type ReplayOutcome,
  type ReplayResult,
} from "@/lib/api/proxyTools";
import type { AppId } from "@/lib/api";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";
import { fmtInt, fmtUsd } from "./format";

// AX-04: the list is virtualized, so it can hold more rows.
const LIVE_LIMIT = 500;
const VIRTUALIZE_AFTER = 60;
const ROW_HEIGHT = 37;
export const liveRequestsKey = (appType?: string) =>
  ["proxyTools", "live", appType ?? "all"] as const;

const selectClass =
  "h-9 rounded-md border border-input bg-background px-2 text-sm";

function statusClass(status: number) {
  if (status >= 500 || status === 0) return "text-red-600";
  if (status >= 400) return "text-amber-600";
  return "text-emerald-600";
}

/** Refetch the live rows on every `usage-log-recorded` event (PX-03). */
function useLiveRefresh(appType?: string) {
  const queryClient = useQueryClient();
  useEffect(() => {
    let unlisten: UnlistenFn | undefined;
    let disposed = false;
    void (async () => {
      const off = await listen("usage-log-recorded", () => {
        void queryClient.invalidateQueries({
          queryKey: liveRequestsKey(appType),
        });
      });
      if (disposed) off();
      else unlisten = off;
    })();
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [appType, queryClient]);
}

function OutcomeColumn({
  title,
  outcome,
}: {
  title: string;
  outcome: ReplayOutcome;
}) {
  const { t } = useTranslation();
  return (
    <div className="min-w-0 flex-1 space-y-1 rounded-md border border-border/50 p-2">
      <div className="text-xs font-semibold">
        {title}: {outcome.providerName ?? outcome.providerId}
      </div>
      <div className="text-xs text-muted-foreground">
        {t("usage.live.status")} {outcome.statusCode} ·{" "}
        {t("usage.live.latency")} {fmtInt(outcome.latencyMs)} ms ·{" "}
        {t("usage.live.tokens")} {fmtInt(outcome.inputTokens)}/
        {fmtInt(outcome.outputTokens)} · {t("usage.live.cost")}{" "}
        {fmtUsd(outcome.totalCostUsd, 6)}
      </div>
      <pre className="max-h-72 overflow-auto whitespace-pre-wrap break-all rounded bg-muted p-2 text-[11px]">
        {outcome.body ?? t("usage.live.noBody")}
      </pre>
    </div>
  );
}

function RequestDetail({
  row,
  onClose,
}: {
  row: LiveRequestLog;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const [target, setTarget] = useState("");
  const [replay, setReplay] = useState<ReplayResult | null>(null);
  const { data: bodies } = useQuery({
    queryKey: ["proxyTools", "bodies", row.captureId],
    queryFn: () => proxyToolsApi.getCapturedBodies(row.captureId ?? ""),
    enabled: !!row.captureId,
  });
  const { data: providerData } = useProvidersQuery(row.appType as AppId);
  const providers = Object.values(providerData?.providers ?? {}).filter(
    (p) => p.id !== row.providerId,
  );
  const runReplay = useMutation({
    mutationFn: () => proxyToolsApi.replayRequest(row.captureId ?? "", target),
    onSuccess: setReplay,
    onError: (error) => toast.error(extractErrorMessage(error)),
  });

  return (
    <div
      className="space-y-3 rounded-lg border border-border/60 p-4"
      data-testid="live-request-detail"
    >
      <div className="flex items-center justify-between">
        <h4 className="text-sm font-semibold">
          {row.model} · {row.providerName ?? row.providerId}
        </h4>
        <Button
          variant="ghost"
          size="icon"
          aria-label={t("common.close")}
          onClick={onClose}
        >
          <X className="h-4 w-4" />
        </Button>
      </div>
      <dl className="grid grid-cols-2 gap-x-4 gap-y-1 text-xs md:grid-cols-4">
        <dt className="text-muted-foreground">{t("usage.live.queueWait")}</dt>
        <dd>
          {row.queueWaitMs != null ? `${fmtInt(row.queueWaitMs)} ms` : "—"}
        </dd>
        <dt className="text-muted-foreground">{t("usage.live.rule")}</dt>
        <dd>{row.routingRuleName ?? "—"}</dd>
        <dt className="text-muted-foreground">{t("usage.live.firstToken")}</dt>
        <dd>
          {row.firstTokenMs != null ? `${fmtInt(row.firstTokenMs)} ms` : "—"}
        </dd>
        <dt className="text-muted-foreground">{t("usage.live.tag")}</dt>
        <dd>{row.requestTag ?? "—"}</dd>
        <dt className="text-muted-foreground">
          {t("usage.live.routingReason")}
        </dt>
        <dd className="break-words" data-testid="routing-reason">
          {row.routingReason ?? "—"}
        </dd>
      </dl>
      {row.errorMessage && (
        <p className="text-xs text-red-600 break-all">{row.errorMessage}</p>
      )}
      {!row.captureId ? (
        <p className="text-xs text-muted-foreground">
          {t("usage.live.noCapture")}
        </p>
      ) : (
        <>
          <div className="grid gap-2 md:grid-cols-2">
            <div className="space-y-1">
              <div className="text-xs font-semibold">
                {t("usage.live.requestBody")}
                {bodies?.requestTruncated
                  ? ` (${t("usage.live.truncated")})`
                  : ""}
              </div>
              <pre className="max-h-72 overflow-auto whitespace-pre-wrap break-all rounded bg-muted p-2 text-[11px]">
                {bodies?.requestBody ?? "…"}
              </pre>
            </div>
            <div className="space-y-1">
              <div className="text-xs font-semibold">
                {t("usage.live.responseBody")}
                {bodies?.responseTruncated
                  ? ` (${t("usage.live.truncated")})`
                  : ""}
              </div>
              <pre className="max-h-72 overflow-auto whitespace-pre-wrap break-all rounded bg-muted p-2 text-[11px]">
                {bodies?.responseBody ?? "…"}
              </pre>
            </div>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <select
              className={selectClass}
              aria-label={t("usage.live.replayTarget")}
              value={target}
              onChange={(e) => setTarget(e.target.value)}
            >
              <option value="">{t("usage.live.replayOn")}</option>
              {providers.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name}
                </option>
              ))}
            </select>
            <Button
              size="sm"
              variant="outline"
              disabled={!target || runReplay.isPending}
              onClick={() => runReplay.mutate()}
            >
              <RotateCcw className="mr-1 h-4 w-4" />
              {t("usage.live.replay")}
            </Button>
            <span className="text-xs text-muted-foreground">
              {t("usage.live.replayHint")}
            </span>
          </div>
          {replay && (
            <div className="flex flex-col gap-2 md:flex-row">
              <OutcomeColumn
                title={t("usage.live.original")}
                outcome={replay.original}
              />
              <OutcomeColumn
                title={t("usage.live.replayed")}
                outcome={replay.replay}
              />
            </div>
          )}
        </>
      )}
    </div>
  );
}

/** PX-03: live list of proxied requests, newest first. */
export function LiveRequestInspector({ appType }: { appType?: string }) {
  const { t, i18n } = useTranslation();
  const [selected, setSelected] = useState<string | null>(null);
  useLiveRefresh(appType);
  const { data: rows = [] } = useQuery({
    queryKey: liveRequestsKey(appType),
    queryFn: () => proxyToolsApi.getLiveRequestLogs(appType, LIVE_LIMIT),
  });
  const selectedRow = rows.find((r) => r.requestId === selected) ?? null;
  const locale = i18n.resolvedLanguage || i18n.language || "en";

  // AX-04: past VIRTUALIZE_AFTER rows only the visible ones are mounted;
  // spacer rows keep the table's scroll height.
  const scrollRef = useRef<HTMLDivElement>(null);
  const virtual = rows.length > VIRTUALIZE_AFTER;
  const virtualizer = useVirtualizer({
    count: virtual ? rows.length : 0,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => ROW_HEIGHT,
    getItemKey: (index) => rows[index]?.requestId ?? index,
    overscan: 10,
    initialRect: { width: 800, height: 512 },
  });
  const items = virtualizer.getVirtualItems();
  const visibleRows = virtual
    ? items.map((item) => rows[item.index]).filter(Boolean)
    : rows;
  const padTop = virtual && items.length > 0 ? items[0].start : 0;
  const padBottom =
    virtual && items.length > 0
      ? virtualizer.getTotalSize() - items[items.length - 1].end
      : 0;

  const renderRow = (row: LiveRequestLog) => (
    <TableRow
      key={row.requestId}
      className={cn(
        "cursor-pointer",
        row.requestId === selected && "bg-muted/60",
      )}
      tabIndex={0}
      aria-label={t("usage.live.openRow", { model: row.model })}
      onClick={() => setSelected(row.requestId)}
      onKeyDown={(e) => {
        if (e.key === "Enter") setSelected(row.requestId);
      }}
    >
      <TableCell className="text-xs">
        {new Date(row.createdAt * 1000).toLocaleTimeString(locale)}
      </TableCell>
      <TableCell className="text-xs">{row.appType}</TableCell>
      <TableCell className="text-xs">
        {row.providerName ?? row.providerId}
      </TableCell>
      <TableCell className="text-xs font-mono">{row.model}</TableCell>
      <TableCell className={cn("text-xs", statusClass(row.statusCode))}>
        {row.statusCode}
        {row.requestTag ? ` · ${row.requestTag}` : ""}
      </TableCell>
      <TableCell className="text-xs">{fmtInt(row.latencyMs)} ms</TableCell>
      <TableCell className="text-xs">
        {row.queueWaitMs != null ? `${fmtInt(row.queueWaitMs)} ms` : "—"}
      </TableCell>
      <TableCell className="text-xs">
        {fmtInt(row.inputTokens)}/{fmtInt(row.outputTokens)}
      </TableCell>
      <TableCell className="text-xs">{fmtUsd(row.totalCostUsd, 4)}</TableCell>
      <TableCell className="text-xs">{row.routingRuleName ?? "—"}</TableCell>
    </TableRow>
  );

  return (
    <div className="space-y-3">
      <div className="flex items-center gap-2 text-xs text-muted-foreground">
        <Radio className="h-3.5 w-3.5 animate-pulse text-emerald-500" />
        {t("usage.live.hint")}
      </div>
      {selectedRow && (
        <RequestDetail row={selectedRow} onClose={() => setSelected(null)} />
      )}
      <div
        ref={scrollRef}
        className={cn(
          "rounded-lg border border-border/50 overflow-x-auto",
          virtual && "max-h-[32rem] overflow-y-auto",
        )}
        data-virtualized={virtual ? "true" : undefined}
      >
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>{t("usage.live.time")}</TableHead>
              <TableHead>{t("usage.live.app")}</TableHead>
              <TableHead>{t("usage.live.provider")}</TableHead>
              <TableHead>{t("usage.live.model")}</TableHead>
              <TableHead>{t("usage.live.status")}</TableHead>
              <TableHead>{t("usage.live.latency")}</TableHead>
              <TableHead>{t("usage.live.queueWait")}</TableHead>
              <TableHead>{t("usage.live.tokens")}</TableHead>
              <TableHead>{t("usage.live.cost")}</TableHead>
              <TableHead>{t("usage.live.rule")}</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {rows.length === 0 ? (
              <TableRow>
                <TableCell
                  colSpan={10}
                  className="text-center text-sm text-muted-foreground"
                >
                  {t("usage.live.empty")}
                </TableCell>
              </TableRow>
            ) : (
              <>
                {padTop > 0 && (
                  <tr aria-hidden="true" style={{ height: padTop }} />
                )}
                {visibleRows.map(renderRow)}
                {padBottom > 0 && (
                  <tr aria-hidden="true" style={{ height: padBottom }} />
                )}
              </>
            )}
          </TableBody>
        </Table>
      </div>
    </div>
  );
}
