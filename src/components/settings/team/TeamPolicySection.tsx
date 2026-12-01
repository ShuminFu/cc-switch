import { useQuery } from "@tanstack/react-query";
import { ShieldCheck, TriangleAlert } from "lucide-react";
import { useTranslation } from "react-i18next";

import { collabApi, POLICY_STATUS_KEY } from "@/lib/api/collab";

/**
 * CL-02: what the subscribed teams' policies lock, and where the local
 * configuration does not follow them. Violations are shown, never fixed
 * silently.
 */
export function TeamPolicySection() {
  const { t } = useTranslation();
  const { data } = useQuery({
    queryKey: POLICY_STATUS_KEY,
    queryFn: collabApi.policyStatus,
  });
  if (!data) return null;
  const { locks, violations } = data;
  const ruleCount = Object.values(locks.routingRuleIds ?? {}).reduce(
    (n, ids) => n + (ids?.length ?? 0),
    0,
  );
  const lockedCount =
    locks.budgetIds.length + ruleCount + locks.proxyFields.length;
  if (lockedCount === 0 && violations.length === 0) return null;

  return (
    <section
      className="space-y-2 rounded-lg border border-border/60 p-3"
      data-setting-id="teamPolicy"
      aria-labelledby="team-policy-title"
    >
      <h4
        id="team-policy-title"
        className="flex items-center gap-2 text-sm font-medium"
      >
        <ShieldCheck className="size-4 text-violet-500" />
        {t("teamSync.policy.title")}
      </h4>
      <p className="text-xs text-muted-foreground">
        {t("teamSync.policy.description")}
      </p>
      <p className="text-xs">
        {t("teamSync.policy.lockedCounts", {
          budgets: locks.budgetIds.length,
          rules: ruleCount,
          proxy: locks.proxyFields.length,
        })}
      </p>
      {violations.length === 0 ? (
        <p className="text-xs text-emerald-600 dark:text-emerald-400">
          {t("teamSync.policy.compliant")}
        </p>
      ) : (
        <ul
          className="space-y-1 text-xs"
          aria-label={t("teamSync.policy.violations")}
        >
          {violations.map((v) => (
            <li
              key={`${v.subscriptionId}-${v.kind}-${v.item}`}
              className="flex items-start gap-1 text-amber-700 dark:text-amber-400"
              data-testid="policy-violation"
            >
              <TriangleAlert className="mt-0.5 size-3.5 shrink-0" />
              <span>
                {t(`teamSync.policy.violation.${v.kind}`, {
                  team: v.team,
                  item: v.item,
                  detail: v.detail,
                })}
              </span>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
