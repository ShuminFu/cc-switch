import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { useRequestDetail } from "@/lib/query/usage";
import {
  getFreshInputTokens,
  isUnpricedUsage,
  type RequestLog,
} from "@/types/usage";
import {
  fmtInt,
  fmtUsd,
  getLocaleFromLanguage,
  getResolvedLang,
  parseFiniteNumber,
} from "./format";

interface RequestDetailPanelProps {
  requestId: string;
  /** List rows already carry the full record; shown while the detail query loads. */
  initialData?: RequestLog;
  onClose: () => void;
  /** Forwarded to the dialog content; Radix only restores focus to a DialogTrigger. */
  onCloseAutoFocus?: (event: Event) => void;
}

export function RequestDetailPanel({
  requestId,
  initialData,
  onClose,
  onCloseAutoFocus,
}: RequestDetailPanelProps) {
  const { t, i18n } = useTranslation();
  const { data, isLoading } = useRequestDetail(requestId, initialData);
  // Placeholder data is dropped once the query errors; keep showing the
  // list row instead of claiming the request does not exist.
  const request = data ?? initialData;
  const locale = getLocaleFromLanguage(getResolvedLang(i18n));

  let body: ReactNode;
  if (isLoading) {
    body = <div className="h-[400px] animate-pulse rounded bg-muted" />;
  } else if (!request) {
    body = (
      <div className="text-center text-muted-foreground">
        {t("usage.requestNotFound", "请求未找到")}
      </div>
    );
  } else {
    body = <RequestDetailBody request={request} locale={locale} />;
  }

  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <DialogContent
        className="max-w-2xl max-h-[80vh]"
        aria-describedby={undefined}
        onCloseAutoFocus={onCloseAutoFocus}
      >
        <DialogHeader>
          <DialogTitle>{t("usage.requestDetail", "请求详情")}</DialogTitle>
        </DialogHeader>
        <div className="flex-1 overflow-y-auto px-6 py-4">{body}</div>
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            {t("common.close")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function RequestDetailBody({
  request,
  locale,
}: {
  request: RequestLog;
  locale: string;
}) {
  const { t } = useTranslation();
  const freshInput = getFreshInputTokens(request);
  const isCacheInclusive = request.inputTokens !== freshInput;
  const unpriced = isUnpricedUsage(request);
  const multiplier = parseFiniteNumber(request.costMultiplier);
  const hasMultiplier = multiplier != null && multiplier !== 1;
  const isSuccess = request.statusCode >= 200 && request.statusCode < 300;
  const dataSource = request.dataSource || "proxy";
  const fmtMs = (ms: number) => `${fmtInt(ms, locale)} ms`;

  return (
    <div className="space-y-4">
      {/* 基本信息 */}
      <div className="rounded-lg border p-4">
        <h3 className="mb-3 font-semibold">
          {t("usage.basicInfo", "基本信息")}
        </h3>
        <dl className="grid grid-cols-2 gap-3 text-sm">
          <div>
            <dt className="text-muted-foreground">
              {t("usage.requestId", "请求ID")}
            </dt>
            <dd className="font-mono break-all">{request.requestId}</dd>
          </div>
          <div>
            <dt className="text-muted-foreground">{t("usage.time", "时间")}</dt>
            <dd>{new Date(request.createdAt * 1000).toLocaleString(locale)}</dd>
          </div>
          <div>
            <dt className="text-muted-foreground">
              {t("usage.provider", "供应商")}
            </dt>
            <dd className="text-sm">
              <span className="font-medium">
                {request.providerName || t("usage.unknownProvider", "未知")}
              </span>
              <span className="ml-2 font-mono text-xs text-muted-foreground">
                {request.providerId}
              </span>
            </dd>
          </div>
          <div>
            <dt className="text-muted-foreground">
              {t("usage.appType", "应用类型")}
            </dt>
            <dd>{request.appType}</dd>
          </div>
          <div>
            <dt className="text-muted-foreground">
              {t("usage.model", "模型")}
            </dt>
            <dd className="font-mono">{request.model}</dd>
            {request.requestModel && request.requestModel !== request.model && (
              <>
                <dt className="mt-1 text-muted-foreground">
                  {t("usage.requestModel", "请求模型")}
                </dt>
                <dd className="font-mono text-xs">{request.requestModel}</dd>
              </>
            )}
            {request.pricingModel && request.pricingModel !== request.model && (
              <>
                <dt className="mt-1 text-muted-foreground">
                  {t("usage.pricingModel", "计价模型")}
                </dt>
                <dd className="font-mono text-xs">{request.pricingModel}</dd>
              </>
            )}
          </div>
          <div>
            <dt className="text-muted-foreground">
              {t("usage.status", "状态")}
            </dt>
            <dd>
              <span
                className={`inline-flex rounded-full px-2 py-1 text-xs ${
                  isSuccess
                    ? "bg-green-100 text-green-800 dark:bg-green-950/40 dark:text-green-300"
                    : "bg-red-100 text-red-800 dark:bg-red-950/40 dark:text-red-300"
                }`}
              >
                {request.statusCode}
              </span>
            </dd>
          </div>
          <div>
            <dt className="text-muted-foreground">
              {t("usage.source", { defaultValue: "Source" })}
            </dt>
            <dd>
              {t(`usage.dataSource.${dataSource}`, {
                defaultValue: dataSource,
              })}
            </dd>
          </div>
        </dl>
      </div>

      {/* Token 使用量 */}
      <div className="rounded-lg border p-4">
        <h3 className="mb-3 font-semibold">
          {t("usage.tokenUsage", "Token 使用量")}
        </h3>
        <dl className="grid grid-cols-2 gap-3 text-sm">
          <div>
            <dt className="text-muted-foreground">
              {t("usage.inputTokens", "输入 Tokens")}
            </dt>
            <dd className="font-mono">
              {fmtInt(freshInput, locale)}
              {isCacheInclusive && (
                <span className="ml-2 text-xs text-muted-foreground/70 font-normal">
                  ({t("usage.rawInputLabel", "原始")}:{" "}
                  {fmtInt(request.inputTokens, locale)})
                </span>
              )}
            </dd>
          </div>
          <div>
            <dt className="text-muted-foreground">
              {t("usage.outputTokens", "输出 Tokens")}
            </dt>
            <dd className="font-mono">
              {fmtInt(request.outputTokens, locale)}
            </dd>
          </div>
          <div>
            <dt className="text-muted-foreground">
              {t("usage.cacheReadTokens", "缓存读取")}
            </dt>
            <dd className="font-mono">
              {fmtInt(request.cacheReadTokens, locale)}
            </dd>
          </div>
          <div>
            <dt className="text-muted-foreground">
              {t("usage.cacheCreationTokens", "缓存写入")}
            </dt>
            <dd className="font-mono">
              {fmtInt(request.cacheCreationTokens, locale)}
            </dd>
          </div>
          <div className="col-span-2">
            <dt className="text-muted-foreground">
              {t("usage.totalTokens", "总计")}
            </dt>
            <dd className="text-lg font-semibold">
              {fmtInt(freshInput + request.outputTokens, locale)}
            </dd>
          </div>
        </dl>
      </div>

      {/* 成本明细 */}
      <div className="rounded-lg border p-4">
        <h3 className="mb-3 font-semibold">
          {t("usage.costBreakdown", "成本明细")}
        </h3>
        <dl className="grid grid-cols-2 gap-3 text-sm">
          {(
            [
              ["usage.inputCost", "输入成本", request.inputCostUsd],
              ["usage.outputCost", "输出成本", request.outputCostUsd],
              ["usage.cacheReadCost", "缓存读取成本", request.cacheReadCostUsd],
              [
                "usage.cacheCreationCost",
                "缓存写入成本",
                request.cacheCreationCostUsd,
              ],
            ] as const
          ).map(([key, fallback, value]) => (
            <div key={key}>
              <dt className="text-muted-foreground">
                {t(key, fallback)}
                <span className="ml-1 text-xs">
                  ({t("usage.baseCost", "基础")})
                </span>
              </dt>
              <dd className="font-mono">{fmtUsd(value, 6)}</dd>
            </div>
          ))}
          {hasMultiplier && (
            <div className="col-span-2 border-t pt-3">
              <dt className="text-muted-foreground">
                {t("usage.costMultiplier", "成本倍率")}
              </dt>
              <dd className="font-mono">×{request.costMultiplier}</dd>
            </div>
          )}
          <div className={`col-span-2 ${hasMultiplier ? "" : "border-t"} pt-3`}>
            <dt className="text-muted-foreground">
              {t("usage.totalCost", "总成本")}
              {hasMultiplier && (
                <span className="ml-1 text-xs">
                  ({t("usage.withMultiplier", "含倍率")})
                </span>
              )}
            </dt>
            <dd
              className={`text-lg font-semibold ${
                unpriced ? "text-muted-foreground" : "text-primary"
              }`}
            >
              {unpriced
                ? t("usage.unpriced", "未定价")
                : fmtUsd(request.totalCostUsd, 6)}
            </dd>
          </div>
        </dl>
      </div>

      {/* 性能信息 */}
      <div className="rounded-lg border p-4">
        <h3 className="mb-3 font-semibold">
          {t("usage.performance", "性能信息")}
        </h3>
        <dl className="grid grid-cols-2 gap-3 text-sm">
          <div>
            <dt className="text-muted-foreground">
              {t("usage.latency", "延迟")}
            </dt>
            <dd className="font-mono">{fmtMs(request.latencyMs)}</dd>
          </div>
          {request.firstTokenMs != null && (
            <div>
              <dt className="text-muted-foreground">
                {t("usage.firstTokenLatency")}
              </dt>
              <dd className="font-mono">{fmtMs(request.firstTokenMs)}</dd>
            </div>
          )}
          {request.durationMs != null && (
            <div>
              <dt className="text-muted-foreground">{t("usage.duration")}</dt>
              <dd className="font-mono">{fmtMs(request.durationMs)}</dd>
            </div>
          )}
          <div>
            <dt className="text-muted-foreground">{t("usage.responseMode")}</dt>
            <dd>
              {request.isStreaming ? t("usage.stream") : t("usage.nonStream")}
            </dd>
          </div>
        </dl>
      </div>

      {/* 错误信息 */}
      {request.errorMessage && (
        <div className="rounded-lg border border-red-200 bg-red-50 p-4 dark:border-red-900 dark:bg-red-950/40">
          <h3 className="mb-2 font-semibold text-red-800 dark:text-red-300">
            {t("usage.errorMessage", "错误信息")}
          </h3>
          <p className="whitespace-pre-wrap break-words text-sm text-red-700 dark:text-red-300">
            {request.errorMessage}
          </p>
        </div>
      )}
    </div>
  );
}
