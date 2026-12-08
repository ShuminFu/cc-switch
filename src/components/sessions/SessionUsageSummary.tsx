import { useTranslation } from "react-i18next";
import { Coins } from "lucide-react";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import {
  fmtInt,
  fmtUsd,
  formatTokensShort,
  getLocaleFromLanguage,
  getResolvedLang,
} from "@/components/usage/format";
import {
  isSessionUsageSupported,
  useSessionUsageQuery,
} from "@/lib/query/usage";

interface SessionUsageSummaryProps {
  providerId: string;
  sessionId: string;
}

/**
 * 会话详情头部的用量摘要（请求数 · token · 费用）。
 *
 * 仅 Claude Code / Codex 会话可归属用量；其他供应商、加载中、出错或无记录时
 * 不渲染任何内容（也不弹错误提示）。
 */
export function SessionUsageSummary({
  providerId,
  sessionId,
}: SessionUsageSummaryProps) {
  const { t, i18n } = useTranslation();
  const supported = isSessionUsageSupported(providerId);
  const { data } = useSessionUsageQuery(providerId, sessionId);

  if (!supported || !data) return null;

  const lang = getResolvedLang(i18n);
  const text = t("sessionManager.usage.summary", {
    count: data.totalRequests,
    requests: fmtInt(data.totalRequests, getLocaleFromLanguage(lang)),
    tokens: formatTokensShort(data.realTotalTokens, lang),
    cost: fmtUsd(data.totalCost, 4),
  });

  // 触发器与同排 projectDir / sourcePath 一样用 button：可被 Tab 聚焦，键盘 /
  // 读屏用户聚焦时即可看到 30 天 / fork 说明。仅作提示，无点击行为。
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button
          type="button"
          className="flex items-center gap-1 cursor-default rounded-sm focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring"
          data-testid="session-usage-summary"
        >
          <Coins className="size-3 shrink-0" />
          <span>{text}</span>
        </button>
      </TooltipTrigger>
      <TooltipContent side="bottom" className="max-w-xs">
        <p className="text-xs">{t("sessionManager.usage.hint")}</p>
      </TooltipContent>
    </Tooltip>
  );
}
