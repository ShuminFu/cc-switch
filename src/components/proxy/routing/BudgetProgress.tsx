import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { routingApi } from "@/lib/api/routing";
import { queryKeys } from "@/lib/query/keys";
import { BudgetBar } from "./BudgetPanel";

/**
 * Budget progress shown in the usage hero (CCS-701): the global budget and,
 * when an app is selected, that app's budget. Renders nothing when no
 * budget is configured.
 */
export default function BudgetProgress({ appType }: { appType?: string }) {
  const { t } = useTranslation();
  const app = appType && appType !== "all" ? appType : "claude";
  const { data } = useQuery({
    queryKey: queryKeys.routing.budget(app),
    queryFn: () => routingApi.getBudgetStatus(app),
    refetchInterval: 30_000,
    refetchIntervalInBackground: false,
  });
  const rows = [
    ...(data?.global ?? []).map((usage) => ({
      label: t("routing.budget.global"),
      usage,
    })),
    ...(appType && appType !== "all" ? (data?.app ?? []) : []).map((usage) => ({
      label: t("routing.budget.app"),
      usage,
    })),
  ];
  if (rows.length === 0) return null;
  return (
    <div
      className="grid gap-2 sm:grid-cols-2"
      aria-label={t("routing.budget.title")}
    >
      {rows.map(({ label, usage }) => (
        <div key={`${label}-${usage.period}`} className="space-y-0.5">
          <span className="text-[10px] font-medium text-muted-foreground">
            {label}
          </span>
          <BudgetBar usage={usage} />
        </div>
      ))}
    </div>
  );
}
