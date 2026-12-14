import { ProviderHealthBadge } from "@/components/providers/ProviderHealthBadge";
import { useCircuitBreakerStats } from "@/lib/query/failover";
import type { ProviderHealth } from "@/types/proxy";

interface ProviderCircuitBadgeProps {
  providerId: string;
  appType: string;
  health?: ProviderHealth | null;
  className?: string;
}

/**
 * Health badge backed by the running proxy's live circuit-breaker state
 * (Open / HalfOpen with the time to the next probe), falling back to the
 * stored health row when the breaker has not been created yet.
 */
export function ProviderCircuitBadge({
  providerId,
  appType,
  health,
  className,
}: ProviderCircuitBadgeProps) {
  const { data: stats } = useCircuitBreakerStats(providerId, appType);
  return (
    <ProviderHealthBadge
      consecutiveFailures={
        stats?.consecutiveFailures ?? health?.consecutive_failures ?? 0
      }
      isHealthy={health?.is_healthy}
      circuitState={stats?.state}
      secondsUntilHalfOpen={stats?.secondsUntilHalfOpen}
      probeOnNextRequest={stats?.probeOnNextRequest}
      className={className}
    />
  );
}
