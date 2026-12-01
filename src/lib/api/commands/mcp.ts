/**
 * MCP servers and their health checks.
 *
 * Part of the typed command map (src/lib/api/commands/index.ts); keep the
 * entries in alphabetical order.
 */
import type { McpHealth } from "../mcp";
import type { AppId } from "../types";
import type {
  McpConfigResponse,
  McpServer,
  McpServerSpec,
  McpServersMap,
  McpStatus,
} from "@/types";

export interface McpCommands {
  approve_mcp_server: {
    args: { id: string };
    result: boolean;
  };
  check_all_mcp_health: {
    args: void;
    result: McpHealth[];
  };
  check_mcp_server_health: {
    args: { id: string };
    result: McpHealth;
  };
  delete_claude_mcp_server: {
    args: { id: string };
    result: boolean;
  };
  delete_mcp_server: {
    args: { id: string };
    result: boolean;
  };
  delete_mcp_server_in_config: {
    args: { app: AppId; id: string };
    result: boolean;
  };
  get_claude_mcp_status: {
    args: void;
    result: McpStatus;
  };
  get_mcp_config: {
    args: { app: AppId };
    result: McpConfigResponse;
  };
  get_mcp_health: {
    args: void;
    result: Record<string, McpHealth>;
  };
  get_mcp_servers: {
    args: void;
    result: McpServersMap;
  };
  import_mcp_from_apps: {
    args: void;
    result: number;
  };
  read_claude_mcp_config: {
    args: void;
    result: string | null;
  };
  set_mcp_enabled: {
    args: { app: AppId; id: string; enabled: boolean };
    result: boolean;
  };
  toggle_mcp_app: {
    args: { serverId: string; app: AppId; enabled: boolean };
    result: void;
  };
  upsert_claude_mcp_server: {
    args: { id: string; spec: McpServerSpec | Record<string, unknown> };
    result: boolean;
  };
  upsert_mcp_server: {
    args: { server: McpServer };
    result: void;
  };
  upsert_mcp_server_in_config: {
    args: {
      syncOtherSide?: boolean | undefined;
      app: AppId;
      id: string;
      spec: McpServer;
    };
    result: boolean;
  };
  validate_mcp_command: {
    args: { cmd: string };
    result: boolean;
  };
}
