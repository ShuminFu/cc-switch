/**
 * 供应商实时健康（UX-F3）
 *
 * 合并两路已有数据，不新增后端轮询：
 * - 最近一次连通性检查结果（UX-25 写入的 react-query 缓存）
 * - 代理运行时的熔断器 / 429 冷却快照（PRX-F4 面板同一查询，每个应用一次 IPC）
 */
import { useQueries, useQuery } from "@tanstack/react-query";
import type { AppId } from "@/lib/api";
import type { ReachabilityResult } from "@/lib/api/connectivity-check";
import {
  proxyFeaturesApi,
  type BreakerDashboardEntry,
} from "@/lib/api/proxyFeatures";
import { breakerDashboardKey } from "@/components/proxy/BreakerDashboard";
import { lastReachabilityKey } from "@/components/providers/LastCheckBadge";

export type LiveHealthLevel = "ok" | "slow" | "down" | "unknown";

export interface LiveHealth {
  level: LiveHealthLevel;
  latencyMs?: number;
  /** 来自真实流量（而非连通性检查）的延迟 */
  latencyFromTraffic?: boolean;
  /** i18n key suffix under `providerHealth.reason.*` */
  reason:
    | "circuitOpen"
    | "halfOpen"
    | "rateLimited"
    | "operational"
    | "degraded"
    | "unreachable"
    | "untested";
  checkedAt?: number;
}

/** 有熔断器 / 故障转移队列的应用 */
const BREAKER_APPS = new Set<string>([
  "claude",
  "claude-desktop",
  "codex",
  "gemini",
  "grokbuild",
]);

export function computeLiveHealth(
  reachability: ReachabilityResult | null | undefined,
  breaker: BreakerDashboardEntry | undefined,
): LiveHealth {
  const health = computeLevel(reachability, breaker);
  return breaker?.latencyMs != null && health.latencyMs != null
    ? { ...health, latencyFromTraffic: true }
    : health;
}

function computeLevel(
  reachability: ReachabilityResult | null | undefined,
  breaker: BreakerDashboardEntry | undefined,
): LiveHealth {
  // 真实流量的首包延迟 EWMA 优先，其次是最近一次连通性检查
  const latencyMs =
    breaker?.latencyMs ?? reachability?.responseTimeMs ?? undefined;
  const checkedAt = reachability
    ? reachability.testedAt > 1e12
      ? reachability.testedAt
      : reachability.testedAt * 1000
    : undefined;
  // 真实流量信号优先于连通性检查
  if (breaker?.breaker?.state === "open") {
    return { level: "down", reason: "circuitOpen", latencyMs, checkedAt };
  }
  if (breaker?.breaker?.state === "half_open") {
    return { level: "slow", reason: "halfOpen", latencyMs, checkedAt };
  }
  if (breaker?.cooldownSecs != null) {
    return { level: "slow", reason: "rateLimited", latencyMs, checkedAt };
  }
  if (!reachability) {
    // 没有检测结果，但代理已成功转发过流量：视为正常
    if (breaker?.latencyMs != null || breaker?.breaker?.state === "closed") {
      return { level: "ok", reason: "operational", latencyMs };
    }
    return { level: "unknown", reason: "untested" };
  }
  if (reachability.status === "operational") {
    return { level: "ok", reason: "operational", latencyMs, checkedAt };
  }
  if (reachability.status === "degraded") {
    return { level: "slow", reason: "degraded", latencyMs, checkedAt };
  }
  return { level: "down", reason: "unreachable", latencyMs, checkedAt };
}

const RANK: Record<LiveHealthLevel, number> = {
  ok: 0,
  slow: 1,
  unknown: 2,
  down: 3,
};

/**
 * 按健康度排序（稳定）：正常 < 较慢 < 未检测 < 故障，同级按延迟升序，
 * 再保持原有顺序。
 */
export function sortByHealth<T extends { id: string }>(
  items: T[],
  healthOf: (id: string) => LiveHealth,
): T[] {
  return items
    .map((item, index) => ({ item, index, h: healthOf(item.id) }))
    .sort((a, b) => {
      const r = RANK[a.h.level] - RANK[b.h.level];
      if (r !== 0) return r;
      const la = a.h.latencyMs ?? Number.POSITIVE_INFINITY;
      const lb = b.h.latencyMs ?? Number.POSITIVE_INFINITY;
      if (la !== lb) return la - lb;
      return a.index - b.index;
    })
    .map((x) => x.item);
}

/** 熔断器快照（与 PRX-F4 面板共享缓存） */
export function useBreakerEntries(appId: AppId, isProxyRunning: boolean) {
  const enabled = isProxyRunning && BREAKER_APPS.has(appId);
  return useQuery({
    queryKey: breakerDashboardKey(appId),
    queryFn: () => proxyFeaturesApi.getBreakerDashboard(appId),
    enabled,
    refetchInterval: enabled ? 5000 : false,
    select: (data) =>
      Object.fromEntries(data.entries.map((e) => [e.providerId, e])) as Record<
        string,
        BreakerDashboardEntry
      >,
  });
}

/** 单张卡片的实时健康 */
export function useProviderLiveHealth(
  appId: AppId,
  providerId: string,
  isProxyRunning: boolean,
): LiveHealth {
  const { data: reach } = useQuery<ReachabilityResult | null>({
    queryKey: lastReachabilityKey(appId, providerId),
    queryFn: () => null,
    enabled: false,
    staleTime: Infinity,
    gcTime: Infinity,
  });
  const { data: breakers } = useBreakerEntries(appId, isProxyRunning);
  return computeLiveHealth(reach, breakers?.[providerId]);
}

/** 整个列表的实时健康（用于排序） */
export function useProvidersLiveHealth(
  appId: AppId,
  providerIds: string[],
  isProxyRunning: boolean,
): (id: string) => LiveHealth {
  const results = useQueries({
    queries: providerIds.map((id) => ({
      queryKey: lastReachabilityKey(appId, id),
      queryFn: () => null,
      enabled: false,
      staleTime: Infinity,
      gcTime: Infinity,
    })),
  });
  const { data: breakers } = useBreakerEntries(appId, isProxyRunning);
  const byId = new Map<string, ReachabilityResult | null | undefined>();
  providerIds.forEach((id, i) =>
    byId.set(id, results[i]?.data as ReachabilityResult | null | undefined),
  );
  return (id: string) => computeLiveHealth(byId.get(id), breakers?.[id]);
}
