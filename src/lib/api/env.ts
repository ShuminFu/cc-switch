import { invoke, call } from "./invoke";
import { commands } from "@/lib/bindings";
import type { EnvConflict, BackupInfo, EnvShell } from "@/types/env";

/**
 * 环境变量管理 API
 */

/**
 * 检查指定应用的环境变量冲突
 * @param appType 应用类型 ("claude" | "codex" | "gemini" | "grokbuild")
 * @returns 环境变量冲突列表
 */
export async function checkEnvConflicts(
  appType: string,
): Promise<EnvConflict[]> {
  return invoke<EnvConflict[]>("check_env_conflicts", { app: appType });
}

/**
 * 删除指定的环境变量 (会自动备份)
 * @param conflicts 要删除的环境变量冲突列表
 * @returns 备份信息
 */
export async function deleteEnvVars(
  conflicts: EnvConflict[],
): Promise<BackupInfo> {
  return invoke<BackupInfo>("delete_env_vars", { conflicts });
}

/**
 * 从备份文件恢复环境变量
 * @param backupPath 备份文件路径
 */
export async function restoreEnvBackup(backupPath: string): Promise<void> {
  return call(commands.restoreEnvBackup(backupPath));
}

/**
 * 检查所有应用的环境变量冲突
 * @returns 按应用类型分组的环境变量冲突
 */
/** Apps covered by {@link checkAllEnvConflicts}. */
export const ENV_SCAN_APPS: readonly string[] = [
  "claude",
  "codex",
  "gemini",
  "grokbuild",
];

export async function checkAllEnvConflicts(): Promise<
  Record<string, EnvConflict[]>
> {
  const results: Record<string, EnvConflict[]> = {};

  await Promise.all(
    ENV_SCAN_APPS.map(async (app) => {
      try {
        results[app] = await checkEnvConflicts(app);
      } catch (error) {
        console.error(`检查 ${app} 环境变量失败:`, error);
        results[app] = [];
      }
    }),
  );

  return results;
}

/**
 * Render a provider's settings as shell environment variables (SVC-35), e.g.
 * `export ANTHROPIC_BASE_URL='...'` for bash. The text contains the API key.
 */
export async function renderProviderEnvProfile(
  app: string,
  providerId: string,
  shell: EnvShell,
): Promise<string> {
  return invoke<string>("render_provider_env_profile", {
    app,
    providerId,
    shell,
  });
}
