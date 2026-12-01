/**
 * One inbound API key in the keys panel: usage, budgets, limits, scope,
 * expiry and last use, with enable / rotate / delete actions (CCS-711,
 * CCS-1308).
 */
import { useTranslation } from "react-i18next";
import { RotateCw, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import type { InboundKeyView } from "@/types/proxy";
import { appLocale } from "@/lib/intlFormat";

export const usd = (n: number) => `$${n.toFixed(n >= 1 ? 2 : 4)}`;

/** Local date of a unix timestamp (seconds). */
export const fmtDate = (seconds: number) =>
  new Date(seconds * 1000).toLocaleDateString(appLocale());

/** Local date and time of a unix timestamp (seconds). */
const fmtDateTime = (seconds: number) =>
  new Date(seconds * 1000).toLocaleString(appLocale());

export function InboundKeyRow({
  view,
  nowSeconds,
  onToggle,
  onRotate,
  onDelete,
}: {
  view: InboundKeyView;
  nowSeconds: number;
  onToggle: (enabled: boolean) => void;
  onRotate: () => void;
  onDelete: () => void;
}) {
  const { t } = useTranslation();
  const { key, usage } = view;
  const expired = key.expiresAt != null && key.expiresAt <= nowSeconds;
  const budgets = [
    key.dailyBudgetUsd != null &&
      t("proxy.inboundKeys.dailyBudgetValue", {
        value: usd(key.dailyBudgetUsd),
      }),
    key.monthlyBudgetUsd != null &&
      t("proxy.inboundKeys.monthlyBudgetValue", {
        value: usd(key.monthlyBudgetUsd),
      }),
  ].filter(Boolean);
  const limits = [
    key.rpm != null && t("proxy.inboundKeys.rpmValue", { value: key.rpm }),
    key.tpm != null && t("proxy.inboundKeys.tpmValue", { value: key.tpm }),
    key.maxConcurrency != null &&
      t("proxy.inboundKeys.concurrencyValue", { value: key.maxConcurrency }),
  ].filter(Boolean);
  const graceActive =
    key.previousValidUntil != null && key.previousValidUntil > nowSeconds;
  return (
    <li
      className="flex flex-wrap items-start justify-between gap-3 rounded-lg border border-border p-3"
      data-testid={`inbound-key-${key.id}`}
    >
      <div className="min-w-0 space-y-1 text-sm">
        <p className="font-medium">
          {key.name}{" "}
          <span className="font-mono text-xs text-muted-foreground">
            {key.keyPrefix}…
          </span>
          {expired && (
            <span className="ml-2 rounded bg-destructive/10 px-1.5 py-0.5 text-xs text-destructive">
              {t("proxy.inboundKeys.expired")}
            </span>
          )}
        </p>
        <p className="text-xs text-muted-foreground">
          {t("proxy.inboundKeys.usageLine", {
            today: usage.requestsToday,
            todayCost: usd(usage.costTodayUsd),
            month: usage.requestsMonth,
            monthCost: usd(usage.costMonthUsd),
          })}
        </p>
        <p className="text-xs text-muted-foreground">
          {usage.lastUsedAt != null
            ? t("proxy.inboundKeys.lastUsed", {
                value: fmtDateTime(usage.lastUsedAt),
              })
            : t("proxy.inboundKeys.neverUsed")}
          {key.expiresAt != null &&
            !expired &&
            ` · ${t("proxy.inboundKeys.expiresValue", {
              value: fmtDate(key.expiresAt),
            })}`}
        </p>
        {budgets.length > 0 && (
          <p className="text-xs text-muted-foreground">{budgets.join(" · ")}</p>
        )}
        {limits.length > 0 && (
          <p className="text-xs text-muted-foreground">{limits.join(" · ")}</p>
        )}
        {key.allowedModels.length > 0 && (
          <p className="text-xs text-muted-foreground">
            {t("proxy.inboundKeys.modelsValue", {
              models: key.allowedModels.join(", "),
            })}
          </p>
        )}
        {key.allowedApps.length > 0 && (
          <p className="text-xs text-muted-foreground">
            {t("proxy.inboundKeys.appsValue", {
              apps: key.allowedApps.join(", "),
            })}
          </p>
        )}
        {graceActive && key.previousValidUntil != null && (
          <p className="text-xs text-amber-600 dark:text-amber-400">
            {t("proxy.inboundKeys.graceValue", {
              value: fmtDateTime(key.previousValidUntil),
            })}
          </p>
        )}
      </div>
      <div className="flex items-center gap-2">
        <Switch
          aria-label={t("proxy.inboundKeys.enabled", { name: key.name })}
          checked={key.enabled}
          onCheckedChange={onToggle}
        />
        <Button
          variant="ghost"
          size="icon"
          aria-label={t("proxy.inboundKeys.rotate", { name: key.name })}
          onClick={onRotate}
        >
          <RotateCw className="h-4 w-4" />
        </Button>
        <Button
          variant="ghost"
          size="icon"
          aria-label={t("proxy.inboundKeys.delete", { name: key.name })}
          onClick={onDelete}
        >
          <Trash2 className="h-4 w-4" />
        </Button>
      </div>
    </li>
  );
}
