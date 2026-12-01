import { commands } from "@/types/generated/commands";
import type { AppId } from "./types";
import type { StreamCheckConfig } from "@/types/generated/StreamCheckConfig";
import type { StreamCheckResult } from "@/types/generated/StreamCheckResult";
import type { HealthStatus } from "@/types/generated/HealthStatus";
export type { HealthStatus };
export type { StreamCheckConfig, StreamCheckResult };

// ===== 连通性检查类型 =====
// 注意：本检查只探测 base_url 是否可达，不发真实大模型请求，也不触碰故障转移熔断器。

// ===== 连通性检查 API =====

/**
 * 连通性检查（单个供应商）
 */
export async function streamCheckProvider(
  appType: AppId,
  providerId: string,
): Promise<StreamCheckResult> {
  return commands.streamCheckProvider({ appType, providerId });
}

/**
 * 批量连通性检查
 */
export async function streamCheckAllProviders(
  appType: AppId,
  proxyTargetsOnly: boolean = false,
): Promise<Array<[string, StreamCheckResult]>> {
  return commands.streamCheckAllProviders({ appType, proxyTargetsOnly });
}

/**
 * 获取连通性检查配置
 */
export async function getStreamCheckConfig(): Promise<StreamCheckConfig> {
  return commands.getStreamCheckConfig();
}

/**
 * 保存连通性检查配置
 */
export async function saveStreamCheckConfig(
  config: StreamCheckConfig,
): Promise<void> {
  return commands.saveStreamCheckConfig({ config });
}
