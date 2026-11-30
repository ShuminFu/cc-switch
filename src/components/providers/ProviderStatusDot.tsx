import { useTranslation } from "react-i18next";
import { cn } from "@/lib/utils";
import type { ProviderRuntimeState, ProviderRuntimeStatus } from "@/lib/api";

const DOT_CLASS: Record<ProviderRuntimeState, string> = {
  unknown: "bg-muted-foreground/40",
  healthy: "bg-emerald-500",
  degraded: "bg-amber-500",
  open: "bg-red-500",
  halfOpen: "bg-orange-500",
  rateLimited: "bg-violet-500",
};

/** i18n key of each runtime state's label. */
export const STATE_LABEL_KEY: Record<ProviderRuntimeState, string> = {
  unknown: "ux.status.unknown",
  healthy: "ux.status.healthy",
  degraded: "ux.status.degraded",
  open: "ux.status.open",
  halfOpen: "ux.status.halfOpen",
  rateLimited: "ux.status.rateLimited",
};

function formatTime(iso: string | null): string | null {
  if (!iso) return null;
  const date = new Date(iso);
  return Number.isNaN(date.getTime()) ? null : date.toLocaleTimeString();
}

/** Text shown in the dot's tooltip and read by screen readers. */
export function describeStatus(
  status: ProviderRuntimeStatus,
  t: (key: string, options?: Record<string, unknown>) => string,
): string {
  const parts = [t(STATE_LABEL_KEY[status.state])];
  const until = formatTime(status.rateLimitedUntil);
  if (status.state === "rateLimited" && until) {
    parts.push(t("ux.status.until", { time: until }));
  }
  if (status.state === "open" && status.secondsUntilProbe != null) {
    parts.push(t("ux.status.probeIn", { seconds: status.secondsUntilProbe }));
  }
  if (status.consecutiveFailures > 0) {
    parts.push(
      t("health.consecutiveFailures", { count: status.consecutiveFailures }),
    );
  }
  if (status.lastError && status.state !== "healthy") {
    parts.push(status.lastError.slice(0, 160));
  }
  return parts.join(" · ");
}

interface ProviderStatusDotProps {
  status?: ProviderRuntimeStatus;
  className?: string;
}

/** Health / breaker / rate-limit state of a provider at a glance (UX-04). */
export function ProviderStatusDot({
  status,
  className,
}: ProviderStatusDotProps) {
  const { t } = useTranslation();
  if (!status || status.state === "unknown") return null;
  const description = describeStatus(status, t);
  return (
    <span
      role="img"
      aria-label={description}
      title={description}
      data-state={status.state}
      className={cn(
        "inline-flex h-2.5 w-2.5 shrink-0 rounded-full ring-2 ring-background",
        DOT_CLASS[status.state],
        className,
      )}
    />
  );
}
