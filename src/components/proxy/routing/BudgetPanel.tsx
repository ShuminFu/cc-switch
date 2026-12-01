import type { AppId } from "@/lib/api/types";
import { useEffect, useId, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Meter } from "@/components/ui/meter";
import { routingApi } from "@/lib/api/routing";
import { queryKeys } from "@/lib/query/keys";
import { cn } from "@/lib/utils";
import type {
  BudgetAction,
  BudgetLimits,
  BudgetUsage,
  RoutingPolicy,
} from "@/types/routing";
import { appPolicy, parseUsd, useRoutingPolicy } from "./usePolicy";

/**
 * Progress bar of one budget usage (daily or monthly). The bar is a
 * progressbar named by the visible scope label (`scopeLabelId`) and period
 * (CCS-1323).
 */
export function BudgetBar({
  usage,
  scopeLabelId,
}: {
  usage: BudgetUsage;
  scopeLabelId?: string;
}) {
  const { t } = useTranslation();
  const periodId = useId();
  return (
    <div className="space-y-0.5" data-testid="budget-bar">
      <div className="flex justify-between text-[10px] text-muted-foreground">
        <span id={periodId}>{t(`routing.budget.period.${usage.period}`)}</span>
        <span className="tabular-nums">
          ${usage.spentUsd.toFixed(2)} / ${usage.limitUsd.toFixed(2)} (
          {usage.percent.toFixed(0)}%)
        </span>
      </div>
      <Meter
        value={usage.percent}
        labelledBy={[scopeLabelId, periodId].filter(Boolean).join(" ")}
        className="h-1.5 rounded-full bg-muted/60"
        indicatorClassName={cn(
          "rounded-full",
          usage.percent >= 100
            ? "bg-red-500"
            : usage.percent >= 80
              ? "bg-amber-500"
              : "bg-emerald-500",
        )}
      />
    </div>
  );
}

interface Draft {
  daily: string;
  monthly: string;
  action: BudgetAction;
}

const toDraft = (limits: BudgetLimits, action: BudgetAction): Draft => ({
  daily: limits.dailyUsd != null ? String(limits.dailyUsd) : "",
  monthly: limits.monthlyUsd != null ? String(limits.monthlyUsd) : "",
  action,
});

const fromDraft = (draft: Draft): BudgetLimits => ({
  dailyUsd: parseUsd(draft.daily),
  monthlyUsd: parseUsd(draft.monthly),
});

function LimitRow({
  label,
  draft,
  actions,
  usage,
  onChange,
}: {
  label: string;
  draft: Draft;
  actions: BudgetAction[];
  usage: BudgetUsage[];
  onChange: (draft: Draft) => void;
}) {
  const { t } = useTranslation();
  const labelId = useId();
  return (
    <div className="grid grid-cols-12 items-start gap-2 text-xs">
      <span
        id={labelId}
        className="col-span-3 truncate pt-1.5 font-medium"
        title={label}
      >
        {label}
      </span>
      <Input
        className="col-span-2 h-7 text-xs"
        inputMode="decimal"
        placeholder={t("routing.budget.daily")}
        aria-label={t("routing.budget.daily")}
        value={draft.daily}
        onChange={(e) => onChange({ ...draft, daily: e.target.value })}
      />
      <Input
        className="col-span-2 h-7 text-xs"
        inputMode="decimal"
        placeholder={t("routing.budget.monthly")}
        aria-label={t("routing.budget.monthly")}
        value={draft.monthly}
        onChange={(e) => onChange({ ...draft, monthly: e.target.value })}
      />
      <select
        className="col-span-2 h-7 rounded-md border bg-background px-1 text-xs"
        aria-label={t("routing.budget.actionLabel")}
        value={draft.action}
        onChange={(e) =>
          onChange({ ...draft, action: e.target.value as BudgetAction })
        }
      >
        {actions.map((action) => (
          <option key={action} value={action}>
            {t(`routing.budget.action.${action}`)}
          </option>
        ))}
      </select>
      <div className="col-span-3 space-y-1">
        {usage.map((u) => (
          <BudgetBar key={u.period} usage={u} scopeLabelId={labelId} />
        ))}
      </div>
    </div>
  );
}

/**
 * Spend budgets (CCS-701): global, per-app and per-provider daily/monthly
 * limits with what the router does at 100 % (block / fail over / warn),
 * and live progress against each.
 */
export function BudgetPanel({ appType }: { appType: AppId }) {
  const { t } = useTranslation();
  const { policy, savePolicy, isSaving } = useRoutingPolicy();
  const { data: status } = useQuery({
    queryKey: queryKeys.routing.budget(appType),
    queryFn: () => routingApi.getBudgetStatus(appType),
    refetchInterval: 15_000,
    refetchIntervalInBackground: false,
  });

  const app = appPolicy(policy, appType);
  const [globalDraft, setGlobalDraft] = useState<Draft>(() =>
    toDraft(policy.globalBudget, policy.globalBudgetAction),
  );
  const [appDraft, setAppDraft] = useState<Draft>(() =>
    toDraft(app.budget, app.budgetAction),
  );
  const [providerDrafts, setProviderDrafts] = useState<Record<string, Draft>>(
    {},
  );

  // Re-seed the drafts when the stored policy or provider list changes.
  useEffect(() => {
    setGlobalDraft(toDraft(policy.globalBudget, policy.globalBudgetAction));
    const a = appPolicy(policy, appType);
    setAppDraft(toDraft(a.budget, a.budgetAction));
    const drafts: Record<string, Draft> = {};
    for (const p of status?.providers ?? []) {
      const stored = a.providerBudgets[p.providerId];
      drafts[p.providerId] = stored
        ? toDraft(stored, stored.action)
        : toDraft({}, p.action);
    }
    setProviderDrafts(drafts);
  }, [policy, appType, status?.providers]);

  const onSave = () => {
    const providerBudgets: RoutingPolicy["apps"][string]["providerBudgets"] =
      {};
    for (const [id, draft] of Object.entries(providerDrafts)) {
      const limits = fromDraft(draft);
      if (
        limits.dailyUsd != null ||
        limits.monthlyUsd != null ||
        draft.action !== "failover"
      ) {
        providerBudgets[id] = { ...limits, action: draft.action };
      }
    }
    // Only the budget fields change; the rest is taken from the stored
    // policy at write time (CCS-1026).
    void savePolicy((stored) => ({
      ...stored,
      globalBudget: fromDraft(globalDraft),
      globalBudgetAction: globalDraft.action,
      apps: {
        ...stored.apps,
        [appType]: {
          ...appPolicy(stored, appType),
          budget: fromDraft(appDraft),
          budgetAction: appDraft.action,
          providerBudgets,
        },
      },
    }));
  };

  return (
    <div className="space-y-3">
      <div className="grid grid-cols-12 gap-2 text-[10px] uppercase tracking-wide text-muted-foreground">
        <span className="col-span-3">{t("routing.budget.scope")}</span>
        <span className="col-span-2">{t("routing.budget.daily")}</span>
        <span className="col-span-2">{t("routing.budget.monthly")}</span>
        <span className="col-span-2">{t("routing.budget.actionLabel")}</span>
        <span className="col-span-3">{t("routing.budget.spent")}</span>
      </div>
      <LimitRow
        label={t("routing.budget.global")}
        draft={globalDraft}
        actions={["warn", "block"]}
        usage={status?.global ?? []}
        onChange={setGlobalDraft}
      />
      <LimitRow
        label={t("routing.budget.app")}
        draft={appDraft}
        actions={["warn", "block"]}
        usage={status?.app ?? []}
        onChange={setAppDraft}
      />
      {(status?.providers ?? []).map((p) => (
        <LimitRow
          key={p.providerId}
          label={p.providerName || p.providerId}
          draft={providerDrafts[p.providerId] ?? toDraft(p.limits, p.action)}
          actions={["failover", "block", "warn"]}
          usage={p.usage}
          onChange={(draft) =>
            setProviderDrafts((d) => ({ ...d, [p.providerId]: draft }))
          }
        />
      ))}
      <p className="text-xs text-muted-foreground">
        {t("routing.budget.providerHint")}
      </p>
      <Button size="sm" onClick={onSave} disabled={isSaving}>
        {t("routing.save")}
      </Button>
    </div>
  );
}
