import { commands } from "@/types/generated/commands";
import type {
  McpConfigResponse,
  McpServer,
  McpServerSpec,
  McpServersMap,
  McpStatus,
} from "@/types";
import type { AppId } from "./types";

export const mcpApi = {
  async getStatus(): Promise<McpStatus> {
    return await commands.getClaudeMcpStatus();
  },

  async readConfig(): Promise<string | null> {
    return await commands.readClaudeMcpConfig();
  },

  async upsertServer(
    id: string,
    spec: McpServerSpec | Record<string, unknown>,
  ): Promise<boolean> {
    return await commands.upsertClaudeMcpServer({ id, spec });
  },

  async deleteServer(id: string): Promise<boolean> {
    return await commands.deleteClaudeMcpServer({ id });
  },

  async validateCommand(cmd: string): Promise<boolean> {
    return await commands.validateMcpCommand({ cmd });
  },

  /**
   * @deprecated 使用 getAllServers() 代替（v3.7.0+）
   */
  async getConfig(app: AppId = "claude"): Promise<McpConfigResponse> {
    return await commands.getMcpConfig({ app });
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
    return await commands.upsertMcpServerInConfig(payload);
  },

  /**
   * @deprecated 使用 deleteUnifiedServer() 代替（v3.7.0+）
   */
  async deleteServerInConfig(
    app: AppId,
    id: string,
    // The backend command takes no sync option (it deletes from the unified
    // store); kept in the signature for existing callers.
    _options?: { syncOtherSide?: boolean },
  ): Promise<boolean> {
    return await commands.deleteMcpServerInConfig({ app, id });
  },

  /**
   * @deprecated 使用 toggleApp() 代替（v3.7.0+）
   */
  async setEnabled(app: AppId, id: string, enabled: boolean): Promise<boolean> {
    return await commands.setMcpEnabled({ app, id, enabled });
  },

  // ========================================================================
  // v3.7.0 新增：统一 MCP 管理 API
  // ========================================================================

  /**
   * 获取所有 MCP 服务器（统一结构）
   */
  async getAllServers(): Promise<McpServersMap> {
    return await commands.getMcpServers();
  },

  /**
   * 添加或更新 MCP 服务器（统一结构）
   */
  async upsertUnifiedServer(server: McpServer): Promise<void> {
    return await commands.upsertMcpServer({ server });
  },

  /**
   * 删除 MCP 服务器
   */
  async deleteUnifiedServer(id: string): Promise<boolean> {
    return await commands.deleteMcpServer({ id });
  },

  /**
   * 切换 MCP 服务器在指定应用的启用状态
   */
  async toggleApp(
    serverId: string,
    app: AppId,
    enabled: boolean,
  ): Promise<void> {
    return await commands.toggleMcpApp({ serverId, app, enabled });
  },

  /**
   * 从所有应用导入 MCP 服务器
   */
  async importFromApps(): Promise<number> {
    return await commands.importMcpFromApps();
  },
};
