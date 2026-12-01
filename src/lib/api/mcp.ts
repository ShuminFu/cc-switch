import {
  commands as mcpCommands,
  type McpHealthReport,
  type McpRegistryPage,
  type McpSharedSecretInfo,
} from "./bindings/mcp";
import { unwrap, unwrapAs, trustArg } from "@/lib/api/invoke";
import type {
  McpConfigResponse,
  McpServer,
  McpServerSpec,
  McpServersMap,
  McpStatus,
} from "@/types";
import type { AppId } from "./types";

/** 导入时发现的规格冲突：同 id 在应用 live 与 CC Switch 中定义不同（MCP-11） */
export type McpImportConflict = import("./bindings/mcp").McpImportConflict;

export const mcpApi = {
  async getStatus(): Promise<McpStatus> {
    return await unwrap(mcpCommands.getClaudeMcpStatus());
  },

  async readConfig(): Promise<string | null> {
    return await unwrap(mcpCommands.readClaudeMcpConfig());
  },

  async upsertServer(
    id: string,
    spec: McpServerSpec | Record<string, unknown>,
  ): Promise<boolean> {
    return await unwrap(mcpCommands.upsertClaudeMcpServer(id, trustArg(spec)));
  },

  async deleteServer(id: string): Promise<boolean> {
    return await unwrap(mcpCommands.deleteClaudeMcpServer(id));
  },

  async validateCommand(cmd: string): Promise<boolean> {
    return await unwrap(mcpCommands.validateMcpCommand(cmd));
  },

  /**
   * @deprecated 使用 getAllServers() 代替（v3.7.0+）
   */
  async getConfig(app: AppId = "claude"): Promise<McpConfigResponse> {
    return await unwrapAs(mcpCommands.getMcpConfig(app));
  },

  /**
   * @deprecated 使用 upsertUnifiedServer() 代替（v3.7.0+）
   */
  async upsertServerInConfig(
    app: AppId,
    id: string,
    spec: McpServer,
    options?: { syncOtherSide?: boolean },
  ): Promise<boolean> {
    const payload = {
      app,
      id,
      spec,
      ...(options?.syncOtherSide !== undefined
        ? { syncOtherSide: options.syncOtherSide }
        : {}),
    };
    return await unwrap(
      mcpCommands.upsertMcpServerInConfig(
        payload.app,
        payload.id,
        payload.spec,
        payload.syncOtherSide ?? null,
      ),
    );
  },

  /**
   * @deprecated 使用 deleteUnifiedServer() 代替（v3.7.0+）
   */
  async deleteServerInConfig(
    app: AppId,
    id: string,
    options?: { syncOtherSide?: boolean },
  ): Promise<boolean> {
    const payload = {
      app,
      id,
      ...(options?.syncOtherSide !== undefined
        ? { syncOtherSide: options.syncOtherSide }
        : {}),
    };
    return await unwrap(
      mcpCommands.deleteMcpServerInConfig(payload.app, payload.id),
    );
  },

  /**
   * @deprecated 使用 toggleApp() 代替（v3.7.0+）
   */
  async setEnabled(app: AppId, id: string, enabled: boolean): Promise<boolean> {
    return await unwrap(mcpCommands.setMcpEnabled(app, id, enabled));
  },

  // ========================================================================
  // v3.7.0 新增：统一 MCP 管理 API
  // ========================================================================

  /**
   * 获取所有 MCP 服务器（统一结构）
   */
  async getAllServers(): Promise<McpServersMap> {
    return await unwrapAs(mcpCommands.getMcpServers());
  },

  /**
   * 添加或更新 MCP 服务器（统一结构）
   */
  async upsertUnifiedServer(server: McpServer): Promise<void> {
    return await unwrap(mcpCommands.upsertMcpServer(trustArg(server)));
  },

  /**
   * 删除 MCP 服务器
   */
  async deleteUnifiedServer(id: string): Promise<boolean> {
    return await unwrap(mcpCommands.deleteMcpServer(id));
  },

  /**
   * 切换 MCP 服务器在指定应用的启用状态
   */
  async toggleApp(
    serverId: string,
    app: AppId,
    enabled: boolean,
  ): Promise<void> {
    return await unwrap(mcpCommands.toggleMcpApp(serverId, app, enabled));
  },

  /**
   * 从所有应用导入 MCP 服务器
   */
  async importFromApps(): Promise<number> {
    return await unwrap(mcpCommands.importMcpFromApps());
  },

  /** 健康检查：initialize + tools/list，返回状态、延迟与工具列表（MCP-F1） */
  async checkHealth(
    id: string,
    timeoutSecs?: number,
  ): Promise<McpHealthReport> {
    return await unwrap(
      mcpCommands.checkMcpServerHealth(id, timeoutSecs ?? null),
    );
  },

  /** 搜索官方 MCP Registry（MCP-F3） */
  async searchRegistry(
    query: string,
    cursor?: string,
    limit?: number,
  ): Promise<McpRegistryPage> {
    return await unwrap(
      mcpCommands.searchMcpRegistry(query, cursor ?? null, limit ?? null),
    );
  },

  /** 共享密钥列表（MCP-F2）：名称、本机是否已设置值、引用它的服务器 */
  async listSharedSecrets(): Promise<McpSharedSecretInfo[]> {
    return await unwrap(mcpCommands.listMcpSharedSecrets());
  },

  /** 设置共享密钥的值（系统钥匙串） */
  async setSharedSecret(name: string, value: string): Promise<void> {
    await unwrap(mcpCommands.setMcpSharedSecret(name, value));
  },

  /** 删除共享密钥（仍被引用时后端拒绝） */
  async deleteSharedSecret(name: string): Promise<void> {
    await unwrap(mcpCommands.deleteMcpSharedSecret(name));
  },

  /** 最近一次导入发现的规格冲突（MCP-11） */
  async importConflicts(): Promise<McpImportConflict[]> {
    return await unwrap(mcpCommands.getMcpImportConflicts());
  },
};
