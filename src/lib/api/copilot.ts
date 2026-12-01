/**
 * GitHub Copilot OAuth API
 *
 * 提供 GitHub Copilot OAuth 设备码流程相关的 API 函数。
 * 支持多账号管理。
 */

import { commands } from "@/types/generated/commands";
import type { GitHubDeviceCodeResponse } from "@/types/generated/GitHubDeviceCodeResponse";
import type { GitHubAccount } from "@/types/generated/GitHubAccount";
import type { CopilotAuthStatus } from "@/types/generated/CopilotAuthStatus";
import type { CopilotModel } from "@/types/generated/CopilotModel";
import type { QuotaDetail } from "@/types/generated/QuotaDetail";
import type { QuotaSnapshots } from "@/types/generated/QuotaSnapshots";
import type { CopilotUsageResponse } from "@/types/generated/CopilotUsageResponse";
export type {
  GitHubDeviceCodeResponse as CopilotDeviceCodeResponse,
  GitHubAccount,
  CopilotAuthStatus,
  CopilotModel,
  QuotaDetail,
  QuotaSnapshots,
  CopilotUsageResponse,
};

/**
 * 启动 GitHub OAuth 设备码流程
 *
 * @returns 设备码响应，包含用户码和验证 URL
 */
export async function copilotStartDeviceFlow(): Promise<GitHubDeviceCodeResponse> {
  return commands.copilotStartDeviceFlow();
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
  return commands.copilotPollForAuth({
    deviceCode,
  });
}

/**
 * 获取 Copilot 认证状态
 *
 * @returns 认证状态，包含是否已认证、用户名和过期时间
 */
export async function copilotGetAuthStatus(): Promise<CopilotAuthStatus> {
  return commands.copilotGetAuthStatus();
}

/**
 * 注销 Copilot 认证
 */
export async function copilotLogout(): Promise<void> {
  return commands.copilotLogout();
}

/**
 * 检查是否已认证
 *
 * @returns true 表示已认证
 */
export async function copilotIsAuthenticated(): Promise<boolean> {
  return commands.copilotIsAuthenticated();
}

/**
 * 获取有效的 Copilot Token
 *
 * 内部使用，用于代理请求。
 *
 * @returns Copilot Token
 */
export async function copilotGetToken(): Promise<string> {
  return commands.copilotGetToken();
}

/**
 * 获取 Copilot 可用模型列表
 *
 * @returns 可用模型列表
 */
export async function copilotGetModels(): Promise<CopilotModel[]> {
  return commands.copilotGetModels();
}

/**
 * 获取 Copilot 使用量信息
 *
 * @returns 使用量信息，包含计划类型、重置日期和配额快照
 */
export async function copilotGetUsage(): Promise<CopilotUsageResponse> {
  return commands.copilotGetUsage();
}

// ==================== 多账号管理 API ====================

/**
 * 列出所有已认证的 GitHub 账号
 *
 * @returns 账号列表
 */
export async function copilotListAccounts(): Promise<GitHubAccount[]> {
  return commands.copilotListAccounts();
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
  return commands.copilotPollForAccount({
    deviceCode,
  });
}

/**
 * 移除指定的 GitHub 账号
 *
 * @param accountId - GitHub 用户 ID
 */
export async function copilotRemoveAccount(accountId: string): Promise<void> {
  return commands.copilotRemoveAccount({ accountId });
}

/**
 * 设置默认 GitHub 账号
 *
 * @param accountId - GitHub 用户 ID
 */
export async function copilotSetDefaultAccount(
  accountId: string,
): Promise<void> {
  return commands.copilotSetDefaultAccount({ accountId });
}

/**
 * 获取指定账号的有效 Copilot Token
 *
 * 内部使用，用于代理请求。
 *
 * @param accountId - GitHub 用户 ID
 * @returns Copilot Token
 */
export async function copilotGetTokenForAccount(
  accountId: string,
): Promise<string> {
  return commands.copilotGetTokenForAccount({ accountId });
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
  return commands.copilotGetModelsForAccount({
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
  return commands.copilotGetUsageForAccount({
    accountId,
  });
}
