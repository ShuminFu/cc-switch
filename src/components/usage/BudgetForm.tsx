import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Plus } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { useProvidersQuery } from "@/lib/query/queries";
import { useProfilesQuery } from "@/lib/query/profiles";
import type {
  Budget,
  BudgetAction,
  BudgetPeriod,
  BudgetScope,
} from "@/lib/api/usageControls";
import { KNOWN_APP_TYPES, type AppType } from "@/types/usage";
import { cn } from "@/lib/utils";

const SCOPES: BudgetScope[] = [
  "global",
  "app",
  "provider",
  "session",
  "project",
];
const PERIODS: BudgetPeriod[] = ["daily", "weekly", "monthly", "rolling"];
const ACTIONS: BudgetAction[] = ["notify", "throttle", "block"];
const WEEKDAYS = [0, 1, 2, 3, 4, 5, 6];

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

/** Scopes whose app is optional ("" = all apps). */
const optionalApp = (scope: BudgetScope) =>
  scope === "session" || scope === "project";

const emptyDraft = () => ({
  name: "",
  scope: "global" as BudgetScope,
  app: "claude",
  providerId: "",
  projectId: "",
  period: "monthly" as BudgetPeriod,
  weekStart: "0",
  rollingHours: "5",
  amount: "",
  action: "notify" as BudgetAction,
  thresholds: "50, 80, 100",
  unpricedRate: "",
});

type Draft = ReturnType<typeof emptyDraft>;

/** Build a budget from the form, or `null` when it is incomplete. */
export function draftToBudget(draft: Draft, id: string): Budget | null {
  const amount = Number(draft.amount);
  const thresholds = parseThresholds(draft.thresholds);
  const hours = Number(draft.rollingHours);
  const rate = Number(draft.unpricedRate);
  const hasRate = draft.unpricedRate.trim() !== "";
  if (
    draft.name.trim() === "" ||
    !Number.isFinite(amount) ||
    amount <= 0 ||
    thresholds.length === 0 ||
    (draft.scope === "provider" && draft.providerId === "") ||
    (draft.scope === "project" && draft.projectId === "") ||
    (draft.period === "rolling" &&
      !(Number.isInteger(hours) && hours >= 1 && hours <= 744)) ||
    (hasRate && !(Number.isFinite(rate) && rate >= 0))
  ) {
    return null;
  }
  const app =
    draft.scope === "global" || (optionalApp(draft.scope) && draft.app === "")
      ? null
      : draft.app;
  const budget: Budget = {
    id,
    name: draft.name.trim(),
    scope: draft.scope,
    app,
    providerId: draft.scope === "provider" ? draft.providerId : null,
    period: draft.period,
    amountUsd: amount,
    thresholds,
    action: draft.action,
    enabled: true,
  };
  if (draft.scope === "project") budget.projectId = draft.projectId;
  if (draft.period === "weekly") budget.weekStart = Number(draft.weekStart);
  if (draft.period === "rolling") budget.rollingHours = hours;
  if (hasRate && rate > 0) budget.unpricedUsdPerMtok = rate;
  return budget;
}

function Field({
  label,
  className,
  children,
}: {
  label: string;
  className?: string;
  children: React.ReactNode;
}) {
  return (
    <label className={cn("space-y-1 text-xs", className)}>
      <span>{label}</span>
      {children}
    </label>
  );
}

/** CO-01 / OB-01 / OB-02 / OB-06: the "add budget" form. */
export function BudgetForm({
  onAdd,
  pending,
}: {
  onAdd: (budget: Budget, reset: () => void) => void;
  pending: boolean;
}) {
  const { t } = useTranslation();
  const [draft, setDraft] = useState(emptyDraft);
  const { data: providerData } = useProvidersQuery(
    (draft.app || "claude") as AppType,
  );
  const { data: profileData } = useProfilesQuery();
  const providers = Object.values(providerData?.providers ?? {});
  const profiles = profileData?.profiles ?? [];
  const budget = draftToBudget(draft, `budget-${Date.now().toString(36)}`);
  const set = (patch: Partial<Draft>) => setDraft({ ...draft, ...patch });
  const select = cn(selectClass, "w-full");

  return (
    <div className="grid gap-2 sm:grid-cols-4 items-end rounded-lg border border-dashed border-border/60 p-3">
      <Field label={t("usage.budgets.name")} className="sm:col-span-2">
        <Input
          value={draft.name}
          onChange={(e) => set({ name: e.target.value })}
          placeholder={t("usage.budgets.namePlaceholder")}
        />
      </Field>
      <Field label={t("usage.budgets.amount")}>
        <Input
          type="number"
          min="0"
          step="0.01"
          value={draft.amount}
          onChange={(e) => set({ amount: e.target.value })}
        />
      </Field>
      <Field label={t("usage.budgets.thresholds")}>
        <Input
          value={draft.thresholds}
          onChange={(e) => set({ thresholds: e.target.value })}
        />
      </Field>
      <Field label={t("usage.budgets.scopeLabel")}>
        <select
          className={select}
          value={draft.scope}
          onChange={(e) => {
            const scope = e.target.value as BudgetScope;
            set({
              scope,
              app: optionalApp(scope) ? "" : draft.app || "claude",
              providerId: "",
            });
          }}
        >
          {SCOPES.map((s) => (
            <option key={s} value={s}>
              {t(`usage.budgets.scope.${s}`)}
            </option>
          ))}
        </select>
      </Field>
      {draft.scope === "project" && (
        <Field label={t("usage.budgets.project")}>
          <select
            className={select}
            value={draft.projectId}
            onChange={(e) => set({ projectId: e.target.value })}
          >
            <option value="">{t("usage.budgets.chooseProject")}</option>
            {profiles.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </select>
        </Field>
      )}
      {draft.scope !== "global" && (
        <Field label={t("usage.budgets.app")}>
          <select
            className={select}
            value={draft.app}
            onChange={(e) => set({ app: e.target.value, providerId: "" })}
          >
            {optionalApp(draft.scope) && (
              <option value="">{t("usage.budgets.allApps")}</option>
            )}
            {KNOWN_APP_TYPES.map((a) => (
              <option key={a} value={a}>
                {t(`usage.appFilter.${a}`)}
              </option>
            ))}
          </select>
        </Field>
      )}
      {draft.scope === "provider" && (
        <Field label={t("usage.budgets.provider")}>
          <select
            className={select}
            value={draft.providerId}
            onChange={(e) => set({ providerId: e.target.value })}
          >
            <option value="">{t("usage.budgets.chooseProvider")}</option>
            {providers.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </select>
        </Field>
      )}
      <Field label={t("usage.budgets.periodLabel")}>
        <select
          className={select}
          value={draft.period}
          onChange={(e) => set({ period: e.target.value as BudgetPeriod })}
        >
          {PERIODS.map((p) => (
            <option key={p} value={p}>
              {t(`usage.budgets.period.${p}`)}
            </option>
          ))}
        </select>
      </Field>
      {draft.period === "weekly" && (
        <Field label={t("usage.budgets.weekStart")}>
          <select
            className={select}
            value={draft.weekStart}
            onChange={(e) => set({ weekStart: e.target.value })}
          >
            {WEEKDAYS.map((d) => (
              <option key={d} value={String(d)}>
                {t(`usage.quotas.weekday.${d}`)}
              </option>
            ))}
          </select>
        </Field>
      )}
      {draft.period === "rolling" && (
        <Field label={t("usage.budgets.rollingHours")}>
          <Input
            type="number"
            min="1"
            max="744"
            step="1"
            value={draft.rollingHours}
            onChange={(e) => set({ rollingHours: e.target.value })}
          />
        </Field>
      )}
      <Field label={t("usage.budgets.actionLabel")}>
        <select
          className={select}
          value={draft.action}
          onChange={(e) => set({ action: e.target.value as BudgetAction })}
        >
          {ACTIONS.map((a) => (
            <option key={a} value={a}>
              {t(`usage.budgets.action.${a}`)}
            </option>
          ))}
        </select>
      </Field>
      <Field label={t("usage.budgets.unpricedRate")}>
        <Input
          type="number"
          min="0"
          step="0.01"
          value={draft.unpricedRate}
          placeholder={t("usage.budgets.unpricedRatePlaceholder")}
          onChange={(e) => set({ unpricedRate: e.target.value })}
        />
      </Field>
      <Button
        onClick={() => budget && onAdd(budget, () => setDraft(emptyDraft()))}
        disabled={!budget || pending}
        className="gap-1"
      >
        <Plus className="h-4 w-4" />
        {t("usage.budgets.add")}
      </Button>
    </div>
  );
}
