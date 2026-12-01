import type { AppId } from "@/lib/api/types";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { routingApi } from "@/lib/api/routing";
import { queryKeys } from "@/lib/query/keys";
import { useFormatters } from "@/hooks/useFormatters";

/**
 * The latest routing decisions of an app, each explained in one line
 * ("routed to B because rule 3 …; skipped A: cooldown 25s") — roadmap
 * risk #4.
 */
export function RoutingJournal({
  appType,
  proxyRunning,
}: {
  appType: AppId;
  proxyRunning: boolean;
}) {
  const { t } = useTranslation();
  const fmt = useFormatters();
  const { data: entries = [] } = useQuery({
    queryKey: queryKeys.routing.journal(appType),
    queryFn: () => routingApi.getJournal(appType, 20),
    enabled: proxyRunning,
    refetchInterval: 5_000,
    refetchIntervalInBackground: false,
  });
  if (entries.length === 0) {
    return (
      <p className="text-xs text-muted-foreground">
        {t("routing.journal.empty")}
      </p>
    );
  }
  return (
    <ul className="max-h-56 divide-y overflow-auto rounded border text-xs">
      {entries.map((entry, i) => (
        <li
          key={`${entry.traceId ?? ""}-${entry.at}-${i}`}
          className="flex gap-2 px-3 py-1.5"
        >
          <span className="w-16 shrink-0 text-muted-foreground">
            {new Date(entry.at).toLocaleTimeString(fmt.locale)}
          </span>
          <span className="flex-1 break-words">{entry.explanation}</span>
        </li>
      ))}
    </ul>
  );
}
