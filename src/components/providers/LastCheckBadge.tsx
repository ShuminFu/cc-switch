import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { cn } from "@/lib/utils";
import type { AppId } from "@/lib/api";
import type { ReachabilityResult } from "@/lib/api/connectivity-check";

export const lastReachabilityKey = (appId: AppId, providerId: string) =>
  ["streamCheckResult", appId, providerId] as const;

/** 最近一次连通性检查（UX-25）：只读缓存，由 useReachabilityCheck 写入。 */
export function useLastReachability(appId: AppId, providerId: string) {
  return useQuery<ReachabilityResult | null>({
    queryKey: lastReachabilityKey(appId, providerId),
    queryFn: () => null,
    enabled: false,
    staleTime: Infinity,
    gcTime: Infinity,
  });
}

function formatAge(ms: number, locale: string): string {
  const rtf = new Intl.RelativeTimeFormat(locale, { numeric: "auto" });
  const s = Math.round(ms / 1000);
  if (s < 60) return rtf.format(-s, "second");
  const m = Math.round(s / 60);
  if (m < 60) return rtf.format(-m, "minute");
  return rtf.format(-Math.round(m / 60), "hour");
}

export function LastCheckBadge({
  appId,
  providerId,
}: {
  appId: AppId;
  providerId: string;
}) {
  const { i18n, t } = useTranslation();
  const { data } = useLastReachability(appId, providerId);
  const [now, setNow] = useState(() => Date.now());

  useEffect(() => {
    if (!data) return;
    const id = window.setInterval(() => setNow(Date.now()), 30_000);
    return () => window.clearInterval(id);
  }, [data]);

  if (!data) return null;

  const ok = data.status === "operational";
  const slow = data.status === "degraded";
  const checkedAt = data.testedAt > 1e12 ? data.testedAt : data.testedAt * 1000;
  const age = formatAge(Math.max(0, now - checkedAt), i18n.language || "en");
  const latency =
    data.responseTimeMs !== undefined ? `${data.responseTimeMs} ms` : "";

  return (
    <span
      className={cn(
        "inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-[10px] font-medium",
        ok &&
          "bg-emerald-100 text-emerald-700 dark:bg-emerald-900/40 dark:text-emerald-300",
        slow &&
          "bg-amber-100 text-amber-700 dark:bg-amber-900/40 dark:text-amber-300",
        !ok &&
          !slow &&
          "bg-red-100 text-red-700 dark:bg-red-900/40 dark:text-red-300",
      )}
      title={data.message || t("streamCheck.lastResult")}
      data-testid="last-check-badge"
    >
      <span aria-hidden>{ok ? "✓" : slow ? "!" : "✗"}</span>
      {[latency, age].filter(Boolean).join(" · ")}
    </span>
  );
}
