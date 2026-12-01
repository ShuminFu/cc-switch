import { useTranslation } from "react-i18next";
import { cn } from "@/lib/utils";
import type { AppId } from "@/lib/api";
import {
  useProviderLiveHealth,
  type LiveHealthLevel,
} from "@/hooks/useProviderLiveHealth";

const DOT: Record<LiveHealthLevel, string> = {
  ok: "bg-emerald-500",
  slow: "bg-amber-500",
  down: "bg-red-500",
  unknown: "bg-muted-foreground/40",
};

/** 卡片上的实时健康圆点 + 延迟（UX-F3） */
export function LiveHealthDot({
  appId,
  providerId,
  isProxyRunning,
}: {
  appId: AppId;
  providerId: string;
  isProxyRunning: boolean;
}) {
  const { t } = useTranslation();
  const health = useProviderLiveHealth(appId, providerId, isProxyRunning);
  const label = t(`providerHealth.reason.${health.reason}`);
  const title =
    health.checkedAt != null
      ? `${label} · ${new Date(health.checkedAt).toLocaleTimeString()}`
      : label;
  return (
    <span
      className="inline-flex items-center gap-1 text-[10px] text-muted-foreground"
      title={title}
      aria-label={title}
      data-testid="live-health-dot"
      data-level={health.level}
    >
      <span
        className={cn(
          "h-2 w-2 shrink-0 rounded-full",
          DOT[health.level],
          health.level === "down" && "animate-pulse",
        )}
      />
      {health.latencyFromTraffic && health.latencyMs != null && (
        <span className="tabular-nums">{health.latencyMs} ms</span>
      )}
    </span>
  );
}
