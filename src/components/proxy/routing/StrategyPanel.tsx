import type { AppId } from "@/lib/api/types";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import type { Strategy } from "@/types/routing";
import { appPolicy, useRoutingPolicy } from "./usePolicy";

export const STRATEGIES: Strategy[] = [
  "priority",
  "weighted_round_robin",
  "least_latency",
  "least_cost",
  "sticky_session",
];

/**
 * Load-balancing strategy of an app (CCS-703) and, for weighted round
 * robin, the weight of each provider. Failover still applies within the
 * chosen order.
 */
export function StrategyPanel({
  appType,
  providers,
}: {
  appType: AppId;
  providers: { id: string; name: string }[];
}) {
  const { t } = useTranslation();
  const { policy, saveApp, isSaving } = useRoutingPolicy();
  const stored = appPolicy(policy, appType);
  const [strategy, setStrategy] = useState<Strategy>(
    stored.strategy ?? "priority",
  );
  const [weights, setWeights] = useState<Record<string, string>>({});

  useEffect(() => {
    const current = appPolicy(policy, appType);
    setStrategy(current.strategy ?? "priority");
    setWeights(
      Object.fromEntries(
        Object.entries(current.weights ?? {}).map(([k, v]) => [k, String(v)]),
      ),
    );
  }, [policy, appType]);

  const onSave = () =>
    void saveApp(appType, (current) => ({
      ...current,
      strategy,
      weights: Object.fromEntries(
        Object.entries(weights)
          .map(([id, w]) => [id, Math.max(0, Math.round(Number(w)))] as const)
          .filter(([, w]) => Number.isFinite(w) && w > 0),
      ),
    }));

  return (
    <div className="space-y-3">
      <select
        className="h-8 w-full rounded-md border bg-background px-2 text-sm"
        aria-label={t("routing.strategy.title")}
        value={strategy}
        onChange={(e) => setStrategy(e.target.value as Strategy)}
      >
        {STRATEGIES.map((s) => (
          <option key={s} value={s}>
            {t(`routing.strategy.option.${s}`)}
          </option>
        ))}
      </select>
      <p className="text-xs text-muted-foreground">
        {t(`routing.strategy.help.${strategy}`)}
      </p>
      {strategy === "weighted_round_robin" && (
        <div className="space-y-1.5">
          {providers.map((p) => (
            <label key={p.id} className="flex items-center gap-2 text-xs">
              <span className="flex-1 truncate">{p.name}</span>
              <Input
                className="h-7 w-20 text-xs"
                inputMode="numeric"
                aria-label={t("routing.strategy.weight")}
                placeholder="1"
                value={weights[p.id] ?? ""}
                onChange={(e) =>
                  setWeights((w) => ({ ...w, [p.id]: e.target.value }))
                }
              />
            </label>
          ))}
        </div>
      )}
      <Button size="sm" onClick={onSave} disabled={isSaving}>
        {t("routing.save")}
      </Button>
    </div>
  );
}
