import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { Lock, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { useBudgets, useSaveBudgets } from "@/lib/query/usageControls";
import { useProfilesQuery } from "@/lib/query/profiles";
import type { Budget, BudgetStatus } from "@/lib/api/usageControls";
import { cn } from "@/lib/utils";
import { collabApi, POLICY_STATUS_KEY } from "@/lib/api/collab";
import { fmtUsd } from "./format";
import { BudgetForm } from "./BudgetForm";

export { parseThresholds, selectClass } from "./BudgetForm";

function barColor(percent: number) {
  if (percent >= 100) return "bg-red-500";
  if (percent >= 80) return "bg-amber-500";
  return "bg-emerald-500";
}

export function BudgetProgress({ status }: { status: BudgetStatus }) {
  const { t } = useTranslation();
  const pct = Math.min(status.percent, 100);
  return (
    <div className="space-y-1">
      <div
        className="h-2 w-full overflow-hidden rounded-full bg-muted"
        role="progressbar"
        aria-label={status.budget.name}
        aria-valuenow={Math.round(status.percent)}
        aria-valuemin={0}
        aria-valuemax={100}
      >
        <div
          className={cn("h-full", barColor(status.percent))}
          style={{ width: `${pct}%` }}
        />
      </div>
      <div className="text-xs text-muted-foreground">
        {t("usage.budgets.spentOf", {
          spent: fmtUsd(status.spentUsd, 2),
          amount: fmtUsd(status.budget.amountUsd, 2),
          percent: status.percent.toFixed(0),
        })}
        {status.budget.scope === "session" && (
          <>
            {" · "}
            {status.sessionId
              ? t("usage.budgets.latestSession", {
                  id: status.sessionId.slice(0, 8),
                })
              : t("usage.budgets.noSession")}
          </>
        )}
      </div>
    </div>
  );
}

/** CO-01 / OB-01 / OB-02: budgets with thresholds and notify/throttle/block. */
export function BudgetsPanel() {
  const { t } = useTranslation();
  const { data: statuses = [] } = useBudgets();
  const { data: profileData } = useProfilesQuery();
  const save = useSaveBudgets();
  // CL-02: budgets required by a team policy cannot be edited or deleted.
  const { data: policy } = useQuery({
    queryKey: POLICY_STATUS_KEY,
    queryFn: collabApi.policyStatus,
  });
  const lockedIds = new Set(policy?.locks.budgetIds ?? []);

  const budgets = statuses.map((s) => s.budget);
  const update = (id: string, patch: Partial<Budget>) =>
    save.mutate(budgets.map((b) => (b.id === id ? { ...b, ...patch } : b)));
  const remove = (id: string) =>
    save.mutate(budgets.filter((b) => b.id !== id));

  const appLabel = (b: Budget) =>
    b.app ? t(`usage.appFilter.${b.app}`) : t("usage.budgets.allApps");
  const scopeLabel = (b: Budget) => {
    switch (b.scope) {
      case "global":
        return t("usage.budgets.scope.global");
      case "app":
        return appLabel(b);
      case "provider":
        return `${appLabel(b)} / ${b.providerId}`;
      case "session":
        return `${t("usage.budgets.scope.session")} (${appLabel(b)})`;
      case "project": {
        const name =
          profileData?.profiles.find((p) => p.id === b.projectId)?.name ??
          b.projectId;
        return `${t("usage.budgets.project")}: ${name} (${appLabel(b)})`;
      }
    }
  };
  const periodLabel = (b: Budget) => {
    if (b.period === "rolling")
      return t("usage.budgets.rollingPeriod", { hours: b.rollingHours ?? 5 });
    if (b.period === "weekly")
      return t("usage.budgets.weeklyPeriod", {
        day: t(`usage.quotas.weekday.${b.weekStart ?? 0}`),
      });
    return t(`usage.budgets.period.${b.period}`);
  };

  return (
    <div className="space-y-4" data-testid="budgets-panel">
      <p className="text-sm text-muted-foreground">
        {t("usage.budgets.description")}
      </p>
      {statuses.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          {t("usage.budgets.empty")}
        </p>
      ) : (
        <ul className="space-y-3">
          {statuses.map((status) => {
            const b = status.budget;
            const locked = lockedIds.has(b.id);
            return (
              <li
                key={b.id}
                className="rounded-lg border border-border/60 p-3 space-y-2"
              >
                <div className="flex items-center justify-between gap-2">
                  <div className="min-w-0">
                    <div className="font-medium truncate">{b.name}</div>
                    {locked && (
                      <div
                        className="flex items-center gap-1 text-xs text-violet-600 dark:text-violet-400"
                        data-testid="budget-locked"
                      >
                        <Lock className="h-3 w-3" />
                        {t("usage.budgets.lockedByTeam", {
                          team: policy?.locks.budgetTeams[b.id] ?? "",
                        })}
                      </div>
                    )}
                    <div className="text-xs text-muted-foreground">
                      {scopeLabel(b)} · {periodLabel(b)} ·{" "}
                      {t(`usage.budgets.action.${b.action}`)} ·{" "}
                      {b.thresholds.map((v) => `${v}%`).join(" / ")}
                      {b.unpricedUsdPerMtok != null && (
                        <>
                          {" · "}
                          {t("usage.budgets.unpricedNote", {
                            rate: fmtUsd(b.unpricedUsdPerMtok, 2),
                          })}
                        </>
                      )}
                    </div>
                  </div>
                  <div className="flex items-center gap-2">
                    <Switch
                      checked={b.enabled}
                      aria-label={t("usage.budgets.enabled")}
                      onCheckedChange={(enabled) => update(b.id, { enabled })}
                      disabled={save.isPending || locked}
                    />
                    <Button
                      variant="ghost"
                      size="icon"
                      aria-label={t("usage.budgets.delete")}
                      onClick={() => remove(b.id)}
                      disabled={save.isPending || locked}
                    >
                      <Trash2 className="h-4 w-4" />
                    </Button>
                  </div>
                </div>
                <BudgetProgress status={status} />
              </li>
            );
          })}
        </ul>
      )}

      <BudgetForm
        pending={save.isPending}
        onAdd={(budget, reset) =>
          save.mutate([...budgets, budget], { onSuccess: reset })
        }
      />
      <p className="text-xs text-muted-foreground">
        {t("usage.budgets.actionsHelp")}
      </p>
    </div>
  );
}
