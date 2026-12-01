import type { AppId } from "@/lib/api/types";
import { KNOWN_APP_TYPES } from "@/types/usage";
import { useId } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { routingApi } from "@/lib/api/routing";
import { queryKeys } from "@/lib/query/keys";
import { BudgetBar } from "./BudgetPanel";
import type { BudgetUsage } from "@/types/routing";

function BudgetProgressRow({
  label,
  usage,
}: {
  label: string;
  usage: BudgetUsage;
}) {
  const labelId = useId();
  return (
    <div className="space-y-0.5">
      <span
        id={labelId}
        className="text-[10px] font-medium text-muted-foreground"
      >
        {label}
      </span>
      <BudgetBar usage={usage} scopeLabelId={labelId} />
    </div>
  );
}

/**
 * Budget progress shown in the usage hero (CCS-701): the global budget and,
 * when an app is selected, that app's budget. Renders nothing when no
 * budget is configured.
 */
export default function BudgetProgress({ appType }: { appType?: string }) {
  const { t } = useTranslation();
  // The usage filter's app ("all" or one of the usage apps).
  const selected = KNOWN_APP_TYPES.find((known) => known === appType);
  const app: AppId = selected ?? "claude";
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
    ...(selected ? (data?.app ?? []) : []).map((usage) => ({
      label: t("routing.budget.app"),
      usage,
    })),
  ];
  if (rows.length === 0) return null;
  return (
    // A labelled group (CCS-1323): aria-label on a role-less div is ignored.
    <div
      role="group"
      className="grid gap-2 sm:grid-cols-2"
      aria-label={t("routing.budget.title")}
    >
      {rows.map(({ label, usage }) => (
        <BudgetProgressRow
          key={`${label}-${usage.period}`}
          label={label}
          usage={usage}
        />
      ))}
    </div>
  );
}
