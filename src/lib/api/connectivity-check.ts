import { commands as reachabilityCommands } from "./bindings/reachability";
import { unwrap, unwrapAs } from "@/lib/api/invoke";
import type { AppId } from "./types";

// ===== 连通性检查类型 =====
// 注意：本检查只探测 base_url 是否可达，不发真实大模型请求，也不触碰故障转移熔断器。

export type HealthStatus = "operational" | "degraded" | "failed";

export interface ReachabilityConfig {
  /** 单次探测超时（秒） */
  timeoutSecs: number;
  /** 超时类失败的最大重试次数 */
  maxRetries: number;
  /** 降级阈值（毫秒）：可达但 TTFB 超过该值判定为"较慢" */
  degradedThresholdMs: number;
}

export interface ReachabilityResult {
  status: HealthStatus;
  success: boolean;
  message: string;
  responseTimeMs?: number;
  httpStatus?: number;
  testedAt: number;
  retryCount: number;
}

// ===== 连通性检查 API =====

/**
 * 连通性检查（单个供应商）
 */
export async function checkProviderReachability(
  appType: AppId,
  providerId: string,
): Promise<ReachabilityResult> {
  return unwrapAs(
    reachabilityCommands.checkProviderReachability(appType, providerId),
  );
}

/**
 * 批量连通性检查
 */
export async function checkAllProvidersReachability(
  appType: AppId,
  proxyTargetsOnly: boolean = false,
): Promise<Array<[string, ReachabilityResult]>> {
  return unwrapAs(
    reachabilityCommands.checkAllProvidersReachability(
      appType,
      proxyTargetsOnly,
    ),
  );
}

/**
 * 获取连通性检查配置
 */
export async function getReachabilityConfig(): Promise<ReachabilityConfig> {
  return unwrap(reachabilityCommands.getReachabilityConfig());
}

/**
 * 保存连通性检查配置
 */
export async function saveReachabilityConfig(
  config: ReachabilityConfig,
): Promise<void> {
  return unwrap(reachabilityCommands.saveReachabilityConfig(config));
}
