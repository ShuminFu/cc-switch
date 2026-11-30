import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Plus, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { useBudgets, useSaveBudgets } from "@/lib/query/usageControls";
import { useProvidersQuery } from "@/lib/query/queries";
import type {
  Budget,
  BudgetAction,
  BudgetPeriod,
  BudgetScope,
  BudgetStatus,
} from "@/lib/api/usageControls";
import { KNOWN_APP_TYPES, type AppType } from "@/types/usage";
import { cn } from "@/lib/utils";
import { fmtUsd } from "./format";

const SCOPES: BudgetScope[] = ["global", "app", "provider"];
const PERIODS: BudgetPeriod[] = ["daily", "monthly"];
const ACTIONS: BudgetAction[] = ["notify", "throttle", "block"];

export const selectClass =
  "h-9 rounded-md border border-input bg-background px-2 text-sm";

/** Parse "50, 80,100" into sorted unique percentages (1..1000). */
export function parseThresholds(text: string): number[] {
  const values = text
    .split(/[,\s]+/)
    .map((v) => Number(v))
    .filter((v) => Number.isInteger(v) && v >= 1 && v <= 1000);
  return Array.from(new Set(values)).sort((a, b) => a - b);
}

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
      </div>
    </div>
  );
}

const emptyDraft = () => ({
  name: "",
  scope: "global" as BudgetScope,
  app: "claude" as AppType,
  providerId: "",
  period: "monthly" as BudgetPeriod,
  amount: "",
  action: "notify" as BudgetAction,
  thresholds: "50, 80, 100",
});

/** CO-01: budgets with thresholds and notify/throttle/block actions. */
export function BudgetsPanel() {
  const { t } = useTranslation();
  const { data: statuses = [] } = useBudgets();
  const save = useSaveBudgets();
  const [draft, setDraft] = useState(emptyDraft);
  const { data: providerData } = useProvidersQuery(draft.app);
  const providers = Object.values(providerData?.providers ?? {});

  const budgets = statuses.map((s) => s.budget);
  const amount = Number(draft.amount);
  const thresholds = parseThresholds(draft.thresholds);
  const canAdd =
    draft.name.trim() !== "" &&
    Number.isFinite(amount) &&
    amount > 0 &&
    thresholds.length > 0 &&
    (draft.scope !== "provider" || draft.providerId !== "");

  const add = () => {
    const budget: Budget = {
      id: `budget-${Date.now().toString(36)}`,
      name: draft.name.trim(),
      scope: draft.scope,
      app: draft.scope === "global" ? null : draft.app,
      providerId: draft.scope === "provider" ? draft.providerId : null,
      period: draft.period,
      amountUsd: amount,
      thresholds,
      action: draft.action,
      enabled: true,
    };
    save.mutate([...budgets, budget], {
      onSuccess: () => setDraft(emptyDraft()),
    });
  };

  const update = (id: string, patch: Partial<Budget>) =>
    save.mutate(budgets.map((b) => (b.id === id ? { ...b, ...patch } : b)));
  const remove = (id: string) =>
    save.mutate(budgets.filter((b) => b.id !== id));

  const scopeLabel = (b: Budget) => {
    if (b.scope === "global") return t("usage.budgets.scope.global");
    if (b.scope === "app") return t(`usage.appFilter.${b.app}`);
    return `${t(`usage.appFilter.${b.app}`)} / ${b.providerId}`;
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
            return (
              <li
                key={b.id}
                className="rounded-lg border border-border/60 p-3 space-y-2"
              >
                <div className="flex items-center justify-between gap-2">
                  <div className="min-w-0">
                    <div className="font-medium truncate">{b.name}</div>
                    <div className="text-xs text-muted-foreground">
                      {scopeLabel(b)} · {t(`usage.budgets.period.${b.period}`)}{" "}
                      · {t(`usage.budgets.action.${b.action}`)} ·{" "}
                      {b.thresholds.map((v) => `${v}%`).join(" / ")}
                    </div>
                  </div>
                  <div className="flex items-center gap-2">
                    <Switch
                      checked={b.enabled}
                      aria-label={t("usage.budgets.enabled")}
                      onCheckedChange={(enabled) => update(b.id, { enabled })}
                      disabled={save.isPending}
                    />
                    <Button
                      variant="ghost"
                      size="icon"
                      aria-label={t("usage.budgets.delete")}
                      onClick={() => remove(b.id)}
                      disabled={save.isPending}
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

      <div className="grid gap-2 sm:grid-cols-4 items-end rounded-lg border border-dashed border-border/60 p-3">
        <label className="space-y-1 text-xs sm:col-span-2">
          <span>{t("usage.budgets.name")}</span>
          <Input
            value={draft.name}
            onChange={(e) => setDraft({ ...draft, name: e.target.value })}
            placeholder={t("usage.budgets.namePlaceholder")}
          />
        </label>
        <label className="space-y-1 text-xs">
          <span>{t("usage.budgets.amount")}</span>
          <Input
            type="number"
            min="0"
            step="0.01"
            value={draft.amount}
            onChange={(e) => setDraft({ ...draft, amount: e.target.value })}
          />
        </label>
        <label className="space-y-1 text-xs">
          <span>{t("usage.budgets.thresholds")}</span>
          <Input
            value={draft.thresholds}
            onChange={(e) => setDraft({ ...draft, thresholds: e.target.value })}
          />
        </label>
        <label className="space-y-1 text-xs">
          <span>{t("usage.budgets.scopeLabel")}</span>
          <select
            className={cn(selectClass, "w-full")}
            value={draft.scope}
            onChange={(e) =>
              setDraft({ ...draft, scope: e.target.value as BudgetScope })
            }
          >
            {SCOPES.map((s) => (
              <option key={s} value={s}>
                {t(`usage.budgets.scope.${s}`)}
              </option>
            ))}
          </select>
        </label>
        {draft.scope !== "global" && (
          <label className="space-y-1 text-xs">
            <span>{t("usage.budgets.app")}</span>
            <select
              className={cn(selectClass, "w-full")}
              value={draft.app}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  app: e.target.value as AppType,
                  providerId: "",
                })
              }
            >
              {KNOWN_APP_TYPES.map((a) => (
                <option key={a} value={a}>
                  {t(`usage.appFilter.${a}`)}
                </option>
              ))}
            </select>
          </label>
        )}
        {draft.scope === "provider" && (
          <label className="space-y-1 text-xs">
            <span>{t("usage.budgets.provider")}</span>
            <select
              className={cn(selectClass, "w-full")}
              value={draft.providerId}
              onChange={(e) =>
                setDraft({ ...draft, providerId: e.target.value })
              }
            >
              <option value="">{t("usage.budgets.chooseProvider")}</option>
              {providers.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name}
                </option>
              ))}
            </select>
          </label>
        )}
        <label className="space-y-1 text-xs">
          <span>{t("usage.budgets.periodLabel")}</span>
          <select
            className={cn(selectClass, "w-full")}
            value={draft.period}
            onChange={(e) =>
              setDraft({ ...draft, period: e.target.value as BudgetPeriod })
            }
          >
            {PERIODS.map((p) => (
              <option key={p} value={p}>
                {t(`usage.budgets.period.${p}`)}
              </option>
            ))}
          </select>
        </label>
        <label className="space-y-1 text-xs">
          <span>{t("usage.budgets.actionLabel")}</span>
          <select
            className={cn(selectClass, "w-full")}
            value={draft.action}
            onChange={(e) =>
              setDraft({ ...draft, action: e.target.value as BudgetAction })
            }
          >
            {ACTIONS.map((a) => (
              <option key={a} value={a}>
                {t(`usage.budgets.action.${a}`)}
              </option>
            ))}
          </select>
        </label>
        <Button
          onClick={add}
          disabled={!canAdd || save.isPending}
          className="gap-1"
        >
          <Plus className="h-4 w-4" />
          {t("usage.budgets.add")}
        </Button>
      </div>
      <p className="text-xs text-muted-foreground">
        {t("usage.budgets.actionsHelp")}
      </p>
    </div>
  );
}
