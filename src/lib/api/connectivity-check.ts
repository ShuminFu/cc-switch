import { typedInvoke } from "./commands";
import type { AppId } from "./types";
import type {
  StreamCheckConfig,
  StreamCheckResult,
} from "@/types/generated/ipc";
export type {
  HealthStatus,
  StreamCheckConfig,
  StreamCheckResult,
} from "@/types/generated/ipc";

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
  return typedInvoke("stream_check_provider", { appType, providerId });
}

/**
 * 批量连通性检查
 */
export async function streamCheckAllProviders(
  appType: AppId,
  proxyTargetsOnly: boolean = false,
): Promise<Array<[string, StreamCheckResult]>> {
  return typedInvoke("stream_check_all_providers", {
    appType,
    proxyTargetsOnly,
  });
}

/**
 * 获取连通性检查配置
 */
export async function getStreamCheckConfig(): Promise<StreamCheckConfig> {
  return typedInvoke("get_stream_check_config");
}

/**
 * 保存连通性检查配置
 */
export async function saveStreamCheckConfig(
  config: StreamCheckConfig,
): Promise<void> {
  return typedInvoke("save_stream_check_config", { config });
}
