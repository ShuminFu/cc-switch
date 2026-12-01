import { useState } from "react";
import { useTranslation } from "react-i18next";
import { AlertTriangle, Plus } from "lucide-react";
import { Button } from "@/components/ui/button";
import { useUnpricedUsage } from "@/lib/query/usageInsights";
import type { UsageRangeSelection } from "@/types/usage";
import { PricingEditModal } from "./PricingEditModal";
import { formatTokensShort, getResolvedLang } from "./format";

/** Models listed in the notice before "and N more". */
const SHOWN = 5;

/**
 * OB-06: requests stored at cost 0 because their model has no price, so the
 * totals and budgets under-count them. "Add price" opens the pricing editor
 * (with the models.dev picker); saving backfills the rows and the notice
 * disappears.
 */
export function UnpricedUsageNotice({
  range,
  appType,
  refreshIntervalMs,
}: {
  range: UsageRangeSelection;
  appType?: string;
  refreshIntervalMs: number;
}) {
  const { t, i18n } = useTranslation();
  const lang = getResolvedLang(i18n);
  const { data } = useUnpricedUsage(
    range,
    appType,
    refreshIntervalMs > 0 ? refreshIntervalMs : false,
  );
  const [editing, setEditing] = useState<string | null>(null);

  if (!data || data.requestCount === 0) return null;
  const extra = data.models.length - SHOWN;

  return (
    <div
      role="status"
      data-testid="unpriced-usage"
      className="rounded-xl border border-amber-500/40 bg-amber-500/5 p-3 text-sm"
    >
      <div className="flex items-start gap-2">
        <AlertTriangle className="h-4 w-4 mt-0.5 text-amber-500 shrink-0" />
        <div className="min-w-0 flex-1 space-y-2">
          <p>
            {t("usage.unpricedNotice.summary", {
              requests: data.requestCount.toLocaleString(),
              tokens: formatTokensShort(data.totalTokens, lang),
            })}
          </p>
          <ul className="flex flex-wrap gap-2">
            {data.models.slice(0, SHOWN).map((m) => (
              <li
                key={`${m.appType}:${m.model}`}
                className="flex items-center gap-1.5 rounded-md border border-border/60 bg-background/60 px-2 py-1"
              >
                <span className="font-mono text-xs">{m.model}</span>
                <span className="text-xs text-muted-foreground">
                  {t("usage.unpricedNotice.tokens", {
                    tokens: formatTokensShort(m.totalTokens, lang),
                  })}
                </span>
                <Button
                  size="sm"
                  variant="ghost"
                  className="h-6 gap-1 px-1.5 text-xs"
                  aria-label={t("usage.unpricedNotice.addPriceFor", {
                    model: m.model,
                  })}
                  onClick={() => setEditing(m.model)}
                >
                  <Plus className="h-3 w-3" />
                  {t("usage.unpricedNotice.addPrice")}
                </Button>
              </li>
            ))}
            {extra > 0 && (
              <li className="text-xs text-muted-foreground self-center">
                {t("usage.unpricedNotice.more", { n: extra })}
              </li>
            )}
          </ul>
        </div>
      </div>
      {editing && (
        <PricingEditModal
          open
          isNew
          model={{
            modelId: editing,
            displayName: editing,
            inputCostPerMillion: "0",
            outputCostPerMillion: "0",
            cacheReadCostPerMillion: "0",
            cacheCreationCostPerMillion: "0",
          }}
          onClose={() => setEditing(null)}
        />
      )}
    </div>
  );
}
