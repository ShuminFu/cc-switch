import { typedInvoke } from "./commands";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  Provider,
  UniversalProvider,
  UniversalProvidersMap,
} from "@/types";
import type { AppId } from "./types";
import type {
  ClaudeDesktopDefaultRoute,
  ClaudeDesktopStatus,
  OperationPreview,
  PreviewOp,
  ProjectBinding,
  ProjectBindingMode,
  ProviderSortUpdate,
  RevertResult as SwitchRevertResult,
  SwitchHistoryEntry,
  SwitchHistoryFileDiff,
  SwitchPreview,
  SwitchResult,
} from "@/types/generated/ipc";
export type {
  OperationPreview,
  PreviewOp,
  ClaudeDesktopDefaultRoute,
  ClaudeDesktopStatus,
  ProjectBinding,
  ProjectBindingMode,
  ProviderSortUpdate,
  RevertResult as SwitchRevertResult,
  SwitchHistoryEntry,
  SwitchHistoryFileDiff,
  SwitchSource,
  SwitchPreview,
  SwitchPreviewFile,
  SwitchResult,
} from "@/types/generated/ipc";

export interface ProviderSwitchEvent {
  appType: AppId;
  providerId: string;
}

export type SwitchRevertTarget = "before" | "after";

export interface OpenTerminalOptions {
  cwd?: string;
}

export const providersApi = {
  async getAll(appId: AppId): Promise<Record<string, Provider>> {
    return await typedInvoke("get_providers", { app: appId });
  },

  async getCurrent(appId: AppId): Promise<string> {
    return await typedInvoke("get_current_provider", { app: appId });
  },

  async add(
    provider: Provider,
    appId: AppId,
    addToLive?: boolean,
  ): Promise<boolean> {
    return await typedInvoke("add_provider", {
      provider,
      app: appId,
      addToLive,
    });
  },

  async update(
    provider: Provider,
    appId: AppId,
    originalId?: string,
  ): Promise<boolean> {
    return await typedInvoke("update_provider", {
      provider,
      app: appId,
      originalId,
    });
  },

  async delete(id: string, appId: AppId): Promise<boolean> {
    return await typedInvoke("delete_provider", { id, app: appId });
  },

  /**
   * Remove provider from live config only (for additive mode apps like OpenCode)
   * Does NOT delete from database - provider remains in the list
   */
  async removeFromLiveConfig(id: string, appId: AppId): Promise<boolean> {
    return await typedInvoke("remove_provider_from_live_config", {
      id,
      app: appId,
    });
  },

  async switch(id: string, appId: AppId): Promise<SwitchResult> {
    return await typedInvoke("switch_provider", { id, app: appId });
  },

  /** Secrets are masked unless `reveal` (CCS-907). */
  async previewSwitch(
    id: string,
    appId: AppId,
    reveal = false,
  ): Promise<SwitchPreview> {
    return await typedInvoke("preview_switch", { id, app: appId, reveal });
  },

  /**
   * What an operation (switch, profile apply, project binding, backup
   * restore, team-bundle import) would write, without writing (CCS-1303).
   * Secrets are masked unless `reveal`.
   */
  async previewOperation(
    op: PreviewOp,
    reveal = false,
  ): Promise<OperationPreview> {
    return await typedInvoke("preview_operation", { op, reveal });
  },

  async listSwitchHistory(appId?: AppId): Promise<SwitchHistoryEntry[]> {
    return await typedInvoke("list_switch_history", { app: appId });
  },

  /** Secrets are masked unless `reveal` (CCS-907). */
  async getSwitchHistoryDiff(
    id: string,
    reveal = false,
  ): Promise<SwitchHistoryFileDiff[]> {
    return await typedInvoke("get_switch_history_diff", { id, reveal });
  },

  async revertSwitchHistory(
    id: string,
    target: SwitchRevertTarget,
  ): Promise<SwitchRevertResult> {
    return await typedInvoke("revert_switch_history", { id, target });
  },

  /** Reverts every entry of one operation (CCS-1304). */
  async revertSwitchHistoryGroup(
    groupId: string,
    target: SwitchRevertTarget,
  ): Promise<SwitchRevertResult> {
    return await typedInvoke("revert_switch_history_group", {
      groupId,
      target,
    });
  },

  async listProjectBindings(): Promise<ProjectBinding[]> {
    return await typedInvoke("list_project_bindings");
  },

  async bindProjectProvider(
    path: string,
    appId: AppId,
    providerId: string,
    mode: ProjectBindingMode,
    excludeFromGit = false,
  ): Promise<ProjectBinding> {
    return await typedInvoke("bind_project_provider", {
      path,
      app: appId,
      providerId,
      mode,
      excludeFromGit,
    });
  },

  async unbindProjectProvider(path: string, appId: AppId): Promise<boolean> {
    return await typedInvoke("unbind_project_provider", { path, app: appId });
  },

  async importDefault(appId: AppId): Promise<boolean> {
    return await typedInvoke("import_default_config", { app: appId });
  },

  async importClaudeDesktopFromClaude(): Promise<number> {
    return await typedInvoke("import_claude_desktop_providers_from_claude");
  },

  async ensureClaudeDesktopOfficialProvider(): Promise<boolean> {
    return await typedInvoke("ensure_claude_desktop_official_provider");
  },

  async ensureCodexOfficialProvider(): Promise<boolean> {
    return await typedInvoke("ensure_codex_official_provider");
  },

  async getClaudeDesktopStatus(): Promise<ClaudeDesktopStatus> {
    return await typedInvoke("get_claude_desktop_status");
  },

  async getClaudeDesktopDefaultRoutes(): Promise<ClaudeDesktopDefaultRoute[]> {
    return await typedInvoke("get_claude_desktop_default_routes");
  },

  async updateTrayMenu(): Promise<boolean> {
    return await typedInvoke("update_tray_menu");
  },

  async updateSortOrder(
    updates: ProviderSortUpdate[],
    appId: AppId,
  ): Promise<boolean> {
    return await typedInvoke("update_providers_sort_order", {
      updates,
      app: appId,
    });
  },

  async onSwitched(
    handler: (event: ProviderSwitchEvent) => void,
  ): Promise<UnlistenFn> {
    return await listen("provider-switched", (event) => {
      const payload = event.payload as ProviderSwitchEvent;
      handler(payload);
    });
  },

  /**
   * 打开指定提供商的终端
   * 任何提供商都可以打开终端，不受是否为当前激活提供商的限制
   * 终端会使用该提供商特定的 API 配置，不影响全局设置
   */
  async openTerminal(
    providerId: string,
    appId: AppId,
    options?: OpenTerminalOptions,
  ): Promise<boolean> {
    const { cwd } = options ?? {};
    return await typedInvoke("open_provider_terminal", {
      providerId,
      app: appId,
      cwd,
    });
  },

  /**
   * 从 OpenCode live 配置导入供应商到数据库
   * OpenCode 特有功能：由于累加模式，用户可能已在 opencode.json 中配置供应商
   */
  async importOpenCodeFromLive(): Promise<number> {
    return await typedInvoke("import_opencode_providers_from_live");
  },

  /**
   * 获取 OpenCode live 配置中的供应商 ID 列表
   * 用于前端判断供应商是否已添加到 opencode.json
   */
  async getOpenCodeLiveProviderIds(): Promise<string[]> {
    return await typedInvoke("get_opencode_live_provider_ids");
  },

  /**
   * 获取 OpenClaw live 配置中的供应商 ID 列表
   * 用于前端判断供应商是否已添加到 openclaw.json
   */
  async getOpenClawLiveProviderIds(): Promise<string[]> {
    return await typedInvoke("get_openclaw_live_provider_ids");
  },

  /**
   * 获取 Hermes live 配置中的供应商 ID 列表
   * 用于前端判断供应商是否已添加到 Hermes 配置
   */
  async getHermesLiveProviderIds(): Promise<string[]> {
    return await typedInvoke("get_hermes_live_provider_ids");
  },

  /**
   * 从 OpenClaw live 配置导入供应商到数据库
   * OpenClaw 特有功能：由于累加模式，用户可能已在 openclaw.json 中配置供应商
   */
  async importOpenClawFromLive(): Promise<number> {
    return await typedInvoke("import_openclaw_providers_from_live");
  },

  /**
   * 从 Hermes live 配置导入供应商到数据库
   * Hermes 特有功能：由于累加模式，用户可能已在 Hermes 配置中配置供应商
   */
  async importHermesFromLive(): Promise<number> {
    return await typedInvoke("import_hermes_providers_from_live");
  },
};

// ============================================================================
// 统一供应商（Universal Provider）API
// ============================================================================

export const universalProvidersApi = {
  /**
   * 获取所有统一供应商
   */
  async getAll(): Promise<UniversalProvidersMap> {
    return await typedInvoke("get_universal_providers");
  },

  /**
   * 获取单个统一供应商
   */
  async get(id: string): Promise<UniversalProvider | null> {
    return await typedInvoke("get_universal_provider", { id });
  },

  /**
   * 添加或更新统一供应商
   */
  async upsert(provider: UniversalProvider): Promise<boolean> {
    return await typedInvoke("upsert_universal_provider", { provider });
  },

  /**
   * 删除统一供应商
   */
  async delete(id: string): Promise<boolean> {
    return await typedInvoke("delete_universal_provider", { id });
  },

  /**
   * 手动同步统一供应商到各应用
   */
  async sync(id: string): Promise<boolean> {
    return await typedInvoke("sync_universal_provider", { id });
  },
};
