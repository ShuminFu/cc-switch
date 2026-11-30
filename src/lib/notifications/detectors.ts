import type { ProviderHealth } from "@/types/proxy";
import {
  isSyncConflictError,
  SYNC_CONFLICT_ERROR_SOURCE,
} from "../syncConflict";

/** Usage at or above this share counts as "near the limit" (red in the footers). */
export const QUOTA_NEAR_LIMIT_PERCENT = 90;

interface TierLike {
  name?: string;
  utilization?: number;
}

interface UsageLike {
  planName?: string;
  used?: number;
  total?: number;
  remaining?: number;
}

export interface NearLimitTier {
  name: string;
  percent: number;
}

const usedPercent = (usage: UsageLike): number | null => {
  const { used, total, remaining } = usage;
  if (typeof total !== "number" || total <= 0) return null;
  if (typeof used === "number") return (used / total) * 100;
  if (typeof remaining === "number") return ((total - remaining) / total) * 100;
  return null;
};

/**
 * The fullest tier of a quota / usage query result that is at or above the
 * near-limit threshold. Understands subscription, Copilot and Codex OAuth
 * quotas (`tiers[].utilization`, 0-100) and script usage results
 * (`data[]` with used / remaining / total).
 */
export function nearLimitTier(result: unknown): NearLimitTier | null {
  if (!result || typeof result !== "object") return null;
  const value = result as {
    success?: boolean;
    tiers?: TierLike[];
    data?: UsageLike[];
  };
  if (value.success === false) return null;

  const candidates: NearLimitTier[] = [];
  for (const tier of value.tiers ?? []) {
    if (typeof tier?.utilization === "number") {
      candidates.push({ name: tier.name ?? "", percent: tier.utilization });
    }
  }
  for (const usage of value.data ?? []) {
    const percent = usage ? usedPercent(usage) : null;
    if (percent !== null) {
      candidates.push({ name: usage.planName ?? "", percent });
    }
  }
  const fullest = candidates.reduce<NearLimitTier | null>(
    (max, tier) => (!max || tier.percent > max.percent ? tier : max),
    null,
  );
  return fullest && fullest.percent >= QUOTA_NEAR_LIMIT_PERCENT
    ? { ...fullest, percent: Math.round(fullest.percent) }
    : null;
}

/**
 * Providers whose breaker opened since the previous snapshot: healthy (or
 * unknown, when `previous` has a baseline) before, unhealthy now. With no
 * baseline nothing is reported, so already-open breakers at startup do not
 * notify.
 */
export function newlyOpenedBreakers(
  previous: ReadonlyMap<string, boolean> | undefined,
  current: readonly ProviderHealth[],
): ProviderHealth[] {
  if (!previous) return [];
  return current.filter(
    (health) =>
      !health.is_healthy && previous.get(health.provider_id) !== false,
  );
}

export const healthSnapshot = (
  current: readonly ProviderHealth[],
): Map<string, boolean> =>
  new Map(current.map((health) => [health.provider_id, health.is_healthy]));

/** An auto-sync status event reporting a remote conflict. */
export function isSyncConflictStatus(payload: unknown): boolean {
  if (!payload || typeof payload !== "object") return false;
  const status = payload as {
    status?: string;
    error?: string;
    errorSource?: string;
  };
  if (status.status !== "error") return false;
  return (
    status.errorSource === SYNC_CONFLICT_ERROR_SOURCE ||
    isSyncConflictError(status.error ?? "")
  );
}
