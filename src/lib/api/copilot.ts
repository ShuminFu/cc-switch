/**
 * GitHub Copilot OAuth API
 *
 * 提供 GitHub Copilot OAuth 设备码流程相关的 API 函数。
 * 支持多账号管理。
 */

import { typedInvoke } from "./commands";
import type {
  CopilotAuthStatus,
  CopilotDeviceCodeResponse,
  CopilotModel,
  CopilotUsageResponse,
  GitHubAccount,
} from "@/types/generated/ipc";
export type {
  CopilotAuthStatus,
  CopilotDeviceCodeResponse,
  CopilotModel,
  CopilotUsageResponse,
  GitHubAccount,
  QuotaDetail,
  QuotaSnapshots,
} from "@/types/generated/ipc";

/**
 * 启动 GitHub OAuth 设备码流程
 *
 * @returns 设备码响应，包含用户码和验证 URL
 */
export async function copilotStartDeviceFlow(): Promise<CopilotDeviceCodeResponse> {
  return typedInvoke("copilot_start_device_flow", {});
}

/**
 * 轮询 OAuth Token
 *
 * 使用设备码轮询 GitHub，等待用户完成授权。
 *
 * @param deviceCode - 设备码
 * @returns true 表示认证成功，false 表示仍在等待用户授权
 */
export async function copilotPollForAuth(deviceCode: string): Promise<boolean> {
  return typedInvoke("copilot_poll_for_auth", {
    deviceCode,
  });
}

/**
 * 获取 Copilot 认证状态
 *
 * @returns 认证状态，包含是否已认证、用户名和过期时间
 */
export async function copilotGetAuthStatus(): Promise<CopilotAuthStatus> {
  return typedInvoke("copilot_get_auth_status");
}

/**
 * 注销 Copilot 认证
 */
export async function copilotLogout(): Promise<void> {
  return typedInvoke("copilot_logout");
}

/**
 * 检查是否已认证
 *
 * @returns true 表示已认证
 */
export async function copilotIsAuthenticated(): Promise<boolean> {
  return typedInvoke("copilot_is_authenticated");
}

/**
 * 获取 Copilot 可用模型列表
 *
 * @returns 可用模型列表
 */
export async function copilotGetModels(): Promise<CopilotModel[]> {
  return typedInvoke("copilot_get_models");
}

/**
 * 获取 Copilot 使用量信息
 *
 * @returns 使用量信息，包含计划类型、重置日期和配额快照
 */
export async function copilotGetUsage(): Promise<CopilotUsageResponse> {
  return typedInvoke("copilot_get_usage");
}

// ==================== 多账号管理 API ====================

/**
 * 列出所有已认证的 GitHub 账号
 *
 * @returns 账号列表
 */
export async function copilotListAccounts(): Promise<GitHubAccount[]> {
  return typedInvoke("copilot_list_accounts");
}

/**
 * 轮询 OAuth Token（多账号版本）
 *
 * 使用设备码轮询 GitHub，等待用户完成授权。
 * 授权成功后返回新添加的账号信息。
 *
 * @param deviceCode - 设备码
 * @returns 新添加的账号信息，如果仍在等待则返回 null
 */
export async function copilotPollForAccount(
  deviceCode: string,
): Promise<GitHubAccount | null> {
  return typedInvoke("copilot_poll_for_account", {
    deviceCode,
  });
}

/**
 * 移除指定的 GitHub 账号
 *
 * @param accountId - GitHub 用户 ID
 */
export async function copilotRemoveAccount(accountId: string): Promise<void> {
  return typedInvoke("copilot_remove_account", { accountId });
}

/**
 * 设置默认 GitHub 账号
 *
 * @param accountId - GitHub 用户 ID
 */
export async function copilotSetDefaultAccount(
  accountId: string,
): Promise<void> {
  return typedInvoke("copilot_set_default_account", { accountId });
}

/**
 * 获取指定账号的 Copilot 可用模型列表
 *
 * @param accountId - GitHub 用户 ID
 * @returns 可用模型列表
 */
export async function copilotGetModelsForAccount(
  accountId: string,
): Promise<CopilotModel[]> {
  return typedInvoke("copilot_get_models_for_account", {
    accountId,
  });
}

/**
 * 获取指定账号的 Copilot 使用量信息
 *
 * @param accountId - GitHub 用户 ID
 * @returns 使用量信息
 */
export async function copilotGetUsageForAccount(
  accountId: string,
): Promise<CopilotUsageResponse> {
  return typedInvoke("copilot_get_usage_for_account", {
    accountId,
  });
}
