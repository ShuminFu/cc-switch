import { useTranslation } from "react-i18next";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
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
  /** The row from the request log list; it already carries every detail field. */
  log: RequestLog;
  onClose: () => void;
}

export function RequestDetailPanel({
  log: request,
  onClose,
}: RequestDetailPanelProps) {
  const { t, i18n } = useTranslation();
  const locale = getLocaleFromLanguage(getResolvedLang(i18n));

  const fmtMs = (value: number | null | undefined) =>
    value == null ? "--" : `${fmtInt(value, locale)} ms`;

  const formattedTime = new Date(request.createdAt * 1000).toLocaleString(
    locale,
  );
  const freshInput = getFreshInputTokens(request);
  const isCacheInclusive = request.inputTokens !== freshInput;
  const unpriced = isUnpricedUsage(request);
  const multiplier = parseFiniteNumber(request.costMultiplier);
  const hasMultiplier = multiplier != null && multiplier !== 1;
  const isSuccess = request.statusCode >= 200 && request.statusCode < 300;
  const dataSource = request.dataSource || "proxy";

  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <DialogContent zIndex="alert" className="max-w-2xl">
        <DialogHeader>
          <DialogTitle>{t("usage.requestDetail", "请求详情")}</DialogTitle>
          <DialogDescription className="break-all">
            <span className="font-mono">{request.model}</span>
            {" · "}
            {formattedTime}
          </DialogDescription>
        </DialogHeader>

        <div className="flex-1 min-h-0 overflow-y-auto px-6 py-4 space-y-4">
          {/* 错误信息：失败请求最关心的就是原因，放在最前面 */}
          {request.errorMessage && (
            <div className="rounded-lg border border-red-500/30 bg-red-600/10 p-4 text-red-700 dark:text-red-300">
              <h3 className="mb-2 font-semibold">
                {t("usage.errorMessage", "错误信息")}
              </h3>
              <pre className="whitespace-pre-wrap break-all font-mono text-xs">
                {request.errorMessage}
              </pre>
            </div>
          )}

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
                <dt className="text-muted-foreground">
                  {t("usage.time", "时间")}
                </dt>
                <dd>{formattedTime}</dd>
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
                <dd className="font-mono break-all">{request.model}</dd>
                {request.requestModel &&
                  request.requestModel !== request.model && (
                    <>
                      <dt className="mt-1 text-muted-foreground">
                        {t("usage.requestModel", "请求模型")}
                      </dt>
                      <dd className="font-mono text-xs break-all">
                        {request.requestModel}
                      </dd>
                    </>
                  )}
                {request.pricingModel &&
                  request.pricingModel !== request.model && (
                    <>
                      <dt className="mt-1 text-muted-foreground">
                        {t("usage.pricingModel", "计价模型")}
                      </dt>
                      <dd className="font-mono text-xs break-all">
                        {request.pricingModel}
                      </dd>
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
                        ? "bg-emerald-500/10 text-emerald-700 dark:text-emerald-300"
                        : "bg-red-600/10 text-red-700 dark:text-red-300"
                    }`}
                  >
                    {request.statusCode}
                  </span>
                </dd>
              </div>
              <div>
                <dt className="text-muted-foreground">
                  {t("usage.source", "来源")}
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
              <div>
                <dt className="text-muted-foreground">
                  {t("usage.inputCost", "输入成本")}
                  <span className="ml-1 text-xs">
                    ({t("usage.baseCost", "基础")})
                  </span>
                </dt>
                <dd className="font-mono">{fmtUsd(request.inputCostUsd, 6)}</dd>
              </div>
              <div>
                <dt className="text-muted-foreground">
                  {t("usage.outputCost", "输出成本")}
                  <span className="ml-1 text-xs">
                    ({t("usage.baseCost", "基础")})
                  </span>
                </dt>
                <dd className="font-mono">
                  {fmtUsd(request.outputCostUsd, 6)}
                </dd>
              </div>
              <div>
                <dt className="text-muted-foreground">
                  {t("usage.cacheReadCost", "缓存读取成本")}
                  <span className="ml-1 text-xs">
                    ({t("usage.baseCost", "基础")})
                  </span>
                </dt>
                <dd className="font-mono">
                  {fmtUsd(request.cacheReadCostUsd, 6)}
                </dd>
              </div>
              <div>
                <dt className="text-muted-foreground">
                  {t("usage.cacheCreationCost", "缓存写入成本")}
                  <span className="ml-1 text-xs">
                    ({t("usage.baseCost", "基础")})
                  </span>
                </dt>
                <dd className="font-mono">
                  {fmtUsd(request.cacheCreationCostUsd, 6)}
                </dd>
              </div>
              {/* 显示成本倍率（如果不等于1） */}
              {hasMultiplier && (
                <div className="col-span-2 border-t pt-3">
                  <dt className="text-muted-foreground">
                    {t("usage.costMultiplier", "成本倍率")}
                  </dt>
                  <dd className="font-mono">×{request.costMultiplier}</dd>
                </div>
              )}
              <div
                className={`col-span-2 ${hasMultiplier ? "" : "border-t"} pt-3`}
              >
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
              <div>
                <dt className="text-muted-foreground">
                  {t("usage.firstTokenLatency")}
                </dt>
                <dd className="font-mono">{fmtMs(request.firstTokenMs)}</dd>
              </div>
              {request.durationMs != null && (
                <div>
                  <dt className="text-muted-foreground">
                    {t("usage.duration")}
                  </dt>
                  <dd className="font-mono">{fmtMs(request.durationMs)}</dd>
                </div>
              )}
              <div>
                <dt className="text-muted-foreground">
                  {t("usage.requestType")}
                </dt>
                <dd>
                  {request.isStreaming
                    ? t("usage.stream", "流")
                    : t("usage.nonStream", "非流")}
                </dd>
              </div>
            </dl>
          </div>
        </div>

        <DialogFooter>
          <Button type="button" variant="outline" onClick={onClose}>
            {t("common.close", "关闭")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
