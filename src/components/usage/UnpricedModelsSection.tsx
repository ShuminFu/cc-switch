import { useTranslation } from "react-i18next";
import { AlertTriangle, Plus } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { useUnpricedModels } from "@/lib/query/usage";
import {
  fmtInt,
  formatTokensShort,
  getLocaleFromLanguage,
  getResolvedLang,
} from "./format";

export interface PricingPrefill {
  modelId: string;
  displayName: string;
}

interface UnpricedModelsSectionProps {
  onAddPrice: (prefill: PricingPrefill) => void;
}

/**
 * Models seen in usage logs that no pricing row matches: their requests are
 * recorded at $0, so totals under-report until a price is added. Renders
 * nothing while there are none.
 */
export function UnpricedModelsSection({
  onAddPrice,
}: UnpricedModelsSectionProps) {
  const { t, i18n } = useTranslation();
  const { data: models } = useUnpricedModels();

  if (!models || models.length === 0) return null;

  const language = getResolvedLang(i18n);
  const locale = getLocaleFromLanguage(language);

  return (
    <section
      aria-labelledby="unpriced-models-title"
      className="space-y-3 rounded-md border border-amber-500/40 bg-amber-500/5 p-3"
    >
      <div className="flex items-start gap-2">
        <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-amber-500" />
        <div>
          <h4
            id="unpriced-models-title"
            className="text-sm font-medium text-amber-700 dark:text-amber-400"
          >
            {t("usage.unpricedModels.title", { count: models.length })}
          </h4>
          <p className="text-xs text-muted-foreground">
            {t("usage.unpricedModels.hint")}
          </p>
        </div>
      </div>

      <Table>
        <TableHeader>
          <TableRow>
            <TableHead>{t("usage.unpricedModels.columns.model")}</TableHead>
            <TableHead>{t("usage.unpricedModels.columns.apps")}</TableHead>
            <TableHead className="text-right">
              {t("usage.unpricedModels.columns.requests")}
            </TableHead>
            <TableHead className="text-right">
              {t("usage.unpricedModels.columns.tokens")}
            </TableHead>
            <TableHead>{t("usage.unpricedModels.columns.lastSeen")}</TableHead>
            <TableHead className="text-right">{t("common.actions")}</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {models.map((model) => (
            <TableRow key={model.pricingId}>
              <TableCell>
                <div className="font-mono text-sm">{model.model}</div>
                {model.pricingId !== model.model && (
                  <div className="font-mono text-xs text-muted-foreground">
                    {model.pricingId}
                  </div>
                )}
              </TableCell>
              <TableCell className="text-sm">
                {model.appTypes
                  .map((app) => t(`apps.${app}`, { defaultValue: app }))
                  .join(", ")}
              </TableCell>
              <TableCell className="text-right font-mono text-sm">
                {fmtInt(model.requestCount, locale)}
              </TableCell>
              <TableCell className="text-right font-mono text-sm">
                {formatTokensShort(model.totalTokens, language)}
              </TableCell>
              <TableCell className="text-sm text-muted-foreground">
                {new Date(model.lastSeen * 1000).toLocaleString(locale, {
                  year: "numeric",
                  month: "2-digit",
                  day: "2-digit",
                  hour: "2-digit",
                  minute: "2-digit",
                })}
              </TableCell>
              <TableCell className="text-right">
                <Button
                  size="sm"
                  variant="outline"
                  onClick={() =>
                    onAddPrice({
                      modelId: model.pricingId,
                      displayName: model.model,
                    })
                  }
                >
                  <Plus className="mr-1 h-3.5 w-3.5" />
                  {t("usage.unpricedModels.addPrice")}
                </Button>
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </section>
  );
}
