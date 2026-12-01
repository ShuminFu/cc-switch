import { commands as appCommands } from "./bindings/app";
import { commands as providerCommands } from "./bindings/provider";
import { commands as hermesCommands } from "./bindings/hermes";
import { commands as miscCommands } from "./bindings/misc";
import { commands as openclawCommands } from "./bindings/openclaw";
import { unwrap, unwrapAs, trustArg } from "@/lib/api/invoke";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  Provider,
  UniversalProvider,
  UniversalProvidersMap,
} from "@/types";
import type { AppId } from "./types";
import { checkProvidersSettings } from "@/lib/schemas/providerSettings";

export interface ProviderSortUpdate {
  id: string;
  sortIndex: number;
}

export interface ProviderSwitchEvent {
  appType: AppId;
  providerId: string;
}

export interface SwitchResult {
  warnings: string[];
}

export interface OpenTerminalOptions {
  cwd?: string;
}

export interface ClaudeDesktopStatus {
  supported: boolean;
  configured: boolean;
  appliedId?: string | null;
  profilePath?: string | null;
  configLibraryPath?: string | null;
  mode?: "direct" | "proxy" | null;
  expectedBaseUrl?: string | null;
  actualBaseUrl?: string | null;
  proxyRunning: boolean;
  staleRawModels: boolean;
  missingRouteMappings: boolean;
  gatewayTokenConfigured: boolean;
}

export interface ClaudeDesktopDefaultRoute {
  routeId: string;
  envKey: string;
  supports1m: boolean;
}

export const providersApi = {
  async getAll(appId: AppId): Promise<Record<string, Provider>> {
    const providers = await unwrapAs<Record<string, Provider>>(
      providerCommands.getProviders(appId),
    );
    // REF-24: warn (never reject or rewrite) when a settingsConfig drifts
    return checkProvidersSettings(appId, providers);
  },

  async getCurrent(appId: AppId): Promise<string> {
    return await unwrap(providerCommands.getCurrentProvider(appId));
  },

  async add(
    provider: Provider,
    appId: AppId,
    addToLive?: boolean,
  ): Promise<boolean> {
    return await unwrap(
      providerCommands.addProvider(
        appId,
        trustArg(provider),
        addToLive ?? null,
      ),
    );
  },

  async update(
    provider: Provider,
    appId: AppId,
    originalId?: string,
  ): Promise<boolean> {
    return await unwrap(
      providerCommands.updateProvider(
        appId,
        trustArg(provider),
        originalId ?? null,
      ),
    );
  },

  async delete(id: string, appId: AppId): Promise<boolean> {
    return await unwrap(providerCommands.deleteProvider(appId, id));
  },

  /**
   * Remove provider from live config only (for additive mode apps like OpenCode)
   * Does NOT delete from database - provider remains in the list
   */
  async removeFromLiveConfig(id: string, appId: AppId): Promise<boolean> {
    return await unwrap(
      providerCommands.removeProviderFromLiveConfig(appId, id),
    );
  },

  async switch(id: string, appId: AppId): Promise<SwitchResult> {
    return await unwrap(providerCommands.switchProvider(appId, id));
  },

  async importDefault(appId: AppId): Promise<boolean> {
    return await unwrap(providerCommands.importDefaultConfig(appId));
  },

  async importClaudeDesktopFromClaude(): Promise<number> {
    return await unwrap(
      providerCommands.importClaudeDesktopProvidersFromClaude(),
    );
  },

  async ensureClaudeDesktopOfficialProvider(): Promise<boolean> {
    return await unwrap(providerCommands.ensureClaudeDesktopOfficialProvider());
  },

  async ensureCodexOfficialProvider(): Promise<boolean> {
    return await unwrap(providerCommands.ensureCodexOfficialProvider());
  },

  async getClaudeDesktopStatus(): Promise<ClaudeDesktopStatus> {
    return await unwrap(providerCommands.getClaudeDesktopStatus());
  },

  async getClaudeDesktopDefaultRoutes(): Promise<ClaudeDesktopDefaultRoute[]> {
    return await providerCommands.getClaudeDesktopDefaultRoutes();
  },

  async updateTrayMenu(): Promise<boolean> {
    return await unwrap(appCommands.updateTrayMenu());
  },

  async updateSortOrder(
    updates: ProviderSortUpdate[],
    appId: AppId,
  ): Promise<boolean> {
    return await unwrap(
      providerCommands.updateProvidersSortOrder(appId, updates),
    );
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
    return await unwrap(
      miscCommands.openProviderTerminal(appId, providerId, cwd ?? null),
    );
  },

  /**
   * 从 OpenCode live 配置导入供应商到数据库
   * OpenCode 特有功能：由于累加模式，用户可能已在 opencode.json 中配置供应商
   */
  async importOpenCodeFromLive(): Promise<number> {
    return await unwrap(providerCommands.importOpencodeProvidersFromLive());
  },

  /**
   * 获取 OpenCode live 配置中的供应商 ID 列表
   * 用于前端判断供应商是否已添加到 opencode.json
   */
  async getOpenCodeLiveProviderIds(): Promise<string[]> {
    return await unwrap(providerCommands.getOpencodeLiveProviderIds());
  },

  /**
   * 获取 OpenClaw live 配置中的供应商 ID 列表
   * 用于前端判断供应商是否已添加到 openclaw.json
   */
  async getOpenClawLiveProviderIds(): Promise<string[]> {
    return await unwrap(openclawCommands.getOpenclawLiveProviderIds());
  },

  /**
   * 获取 Hermes live 配置中的供应商 ID 列表
   * 用于前端判断供应商是否已添加到 Hermes 配置
   */
  async getHermesLiveProviderIds(): Promise<string[]> {
    return await unwrap(hermesCommands.getHermesLiveProviderIds());
  },

  /**
   * 从 OpenClaw live 配置导入供应商到数据库
   * OpenClaw 特有功能：由于累加模式，用户可能已在 openclaw.json 中配置供应商
   */
  async importOpenClawFromLive(): Promise<number> {
    return await unwrap(openclawCommands.importOpenclawProvidersFromLive());
  },

  /**
   * 从 Hermes live 配置导入供应商到数据库
   * Hermes 特有功能：由于累加模式，用户可能已在 Hermes 配置中配置供应商
   */
  async importHermesFromLive(): Promise<number> {
    return await unwrap(hermesCommands.importHermesProvidersFromLive());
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
    return await unwrapAs(providerCommands.getUniversalProviders());
  },

  /**
   * 获取单个统一供应商
   */
  async get(id: string): Promise<UniversalProvider | null> {
    return await unwrapAs(providerCommands.getUniversalProvider(id));
  },

  /**
   * 添加或更新统一供应商
   */
  async upsert(provider: UniversalProvider): Promise<boolean> {
    return await unwrap(
      providerCommands.upsertUniversalProvider(trustArg(provider)),
    );
  },

  /**
   * 删除统一供应商
   */
  async delete(id: string): Promise<boolean> {
    return await unwrap(providerCommands.deleteUniversalProvider(id));
  },

  /**
   * 手动同步统一供应商到各应用
   */
  async sync(id: string): Promise<boolean> {
    return await unwrap(providerCommands.syncUniversalProvider(id));
  },
};
