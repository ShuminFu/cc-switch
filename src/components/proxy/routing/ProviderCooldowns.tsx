import type { AppId } from "@/lib/api/types";
import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAppMutation } from "@/lib/query/useAppMutation";
import { useTranslation } from "react-i18next";
import { Timer, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { routingApi } from "@/lib/api/routing";
import { queryKeys } from "@/lib/query/keys";
import type { CooldownView } from "@/types/routing";

/** Seconds left of a cooldown, counting down from its absolute end. */
export function cooldownSecondsLeft(view: CooldownView, now: number): number {
  return Math.max(0, Math.ceil((view.untilEpochMs - now) / 1000));
}

/**
 * Providers cooling down after a 429 (CCS-704) or with an exhausted quota
 * (CCS-714), with a live countdown and an "end now" action.
 */
export function ProviderCooldowns({
  appType,
  providerNames,
  proxyRunning,
}: {
  appType: AppId;
  providerNames: Record<string, string>;
  proxyRunning: boolean;
}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: cooldowns = [] } = useQuery({
    queryKey: queryKeys.routing.cooldowns(appType),
    queryFn: () => routingApi.getCooldowns(appType),
    enabled: proxyRunning,
    refetchInterval: 5_000,
    refetchIntervalInBackground: false,
  });
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (cooldowns.length === 0) return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [cooldowns.length]);

  const clear = useAppMutation({
    mutationFn: (providerId: string) =>
      routingApi.clearCooldown(appType, providerId),
    onSuccess: () =>
      queryClient.invalidateQueries({
        queryKey: queryKeys.routing.cooldowns(appType),
      }),
  });

  const active = cooldowns.filter((c) => cooldownSecondsLeft(c, now) > 0);
  if (!proxyRunning || active.length === 0) {
    return (
      <p className="text-xs text-muted-foreground">
        {t("routing.cooldowns.none")}
      </p>
    );
  }
  return (
    <ul className="space-y-1.5">
      {active.map((c) => (
        <li
          key={c.providerId}
          className="flex items-center gap-2 rounded-md border border-amber-300/60 bg-amber-50/60 px-3 py-1.5 text-xs dark:border-amber-500/30 dark:bg-amber-950/30"
        >
          <Timer className="h-3.5 w-3.5 shrink-0 text-amber-600" />
          <span className="font-medium">
            {providerNames[c.providerId] ?? c.providerId}
          </span>
          <span className="text-muted-foreground">
            {c.kind === "rate_limited"
              ? t("routing.cooldowns.rateLimited", {
                  seconds: cooldownSecondsLeft(c, now),
                })
              : t("routing.cooldowns.quotaExhausted", {
                  seconds: cooldownSecondsLeft(c, now),
                })}
          </span>
          <span className="flex-1 truncate font-mono text-muted-foreground">
            {c.source}
          </span>
          <Button
            variant="ghost"
            size="sm"
            className="h-6 px-2"
            onClick={() => clear.mutate(c.providerId)}
            aria-label={t("routing.cooldowns.clear")}
          >
            <X className="h-3.5 w-3.5" />
          </Button>
        </li>
      ))}
    </ul>
  );
}
