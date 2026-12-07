import { useTranslation } from "react-i18next";
import { Coins } from "lucide-react";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import { useSessionUsage } from "@/lib/query/usage";
import {
  fmtInt,
  fmtUsd,
  formatTokensShort,
  getLocaleFromLanguage,
  getResolvedLang,
  parseFiniteNumber,
} from "@/components/usage/format";

interface SessionUsageSummaryProps {
  providerId: string;
  sessionId: string;
}

/**
 * Requests, tokens and estimated cost recorded for one session. Renders
 * nothing for providers without session-tagged usage, while loading, on error
 * and when the session has no recorded usage.
 */
export function SessionUsageSummary({
  providerId,
  sessionId,
}: SessionUsageSummaryProps) {
  const { t, i18n } = useTranslation();
  const { data: usage } = useSessionUsage(providerId, sessionId);

  if (!usage) return null;

  const language = getResolvedLang(i18n);
  const locale = getLocaleFromLanguage(language);
  const cost = parseFiniteNumber(usage.totalCostUsd) ?? 0;

  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <span
          tabIndex={0}
          data-testid="session-usage-summary"
          className="flex items-center gap-1"
        >
          <Coins className="size-3 shrink-0" />
          <span>
            {t("sessionManager.usage.summary", {
              requests: fmtInt(usage.requestCount, locale),
              input: formatTokensShort(usage.inputTokens, language),
              output: formatTokensShort(usage.outputTokens, language),
              cache: formatTokensShort(
                usage.cacheReadTokens + usage.cacheCreationTokens,
                language,
              ),
              cost: fmtUsd(cost, cost >= 1 ? 2 : 4),
            })}
          </span>
          {usage.hasUnpriced && (
            <span className="text-amber-600 dark:text-amber-400">
              · {t("sessionManager.usage.unpricedNote")}
            </span>
          )}
        </span>
      </TooltipTrigger>
      <TooltipContent side="bottom" className="max-w-xs">
        {usage.models.length > 0 && (
          <p className="font-mono text-xs break-all">
            {t("sessionManager.usage.models", {
              models: usage.models.join(", "),
            })}
          </p>
        )}
        <p className="text-muted-foreground mt-1">
          {t("sessionManager.usage.retentionNote")}
        </p>
      </TooltipContent>
    </Tooltip>
  );
}
