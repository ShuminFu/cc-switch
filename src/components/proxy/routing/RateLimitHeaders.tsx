import type { AppId } from "@/lib/api/types";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { routingApi } from "@/lib/api/routing";
import { queryKeys } from "@/lib/query/keys";
import { useFormatters } from "@/hooks/useFormatters";

/**
 * The upstream rate-limit headers last seen per provider (CCS-714); a
 * window at `remaining: 0` demotes its provider until the reset.
 */
export function RateLimitHeaders({
  appType,
  providerNames,
  proxyRunning,
}: {
  appType: AppId;
  providerNames: Record<string, string>;
  proxyRunning: boolean;
}) {
  const { t } = useTranslation();
  const fmt = useFormatters();
  const { data = [] } = useQuery({
    queryKey: queryKeys.routing.rateLimits(appType),
    queryFn: () => routingApi.getRateLimitHeaders(appType),
    enabled: proxyRunning,
    refetchInterval: 15_000,
    refetchIntervalInBackground: false,
  });
  if (data.length === 0) {
    return (
      <p className="text-xs text-muted-foreground">
        {t("routing.rateLimits.empty")}
      </p>
    );
  }
  return (
    <div className="space-y-2">
      {data.map((snapshot) => (
        <details key={snapshot.providerId} className="rounded border text-xs">
          <summary className="cursor-pointer px-3 py-1.5">
            {providerNames[snapshot.providerId] ?? snapshot.providerId}{" "}
            <span className="text-muted-foreground">
              {new Date(snapshot.observedAt).toLocaleTimeString(fmt.locale)}
            </span>
          </summary>
          <ul className="space-y-0.5 px-3 pb-2 font-mono">
            {snapshot.headers.map(([name, value]) => (
              <li key={name}>
                {name}: {value}
              </li>
            ))}
          </ul>
        </details>
      ))}
    </div>
  );
}
