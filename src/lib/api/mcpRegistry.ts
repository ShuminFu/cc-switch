import { commands } from "@/types/generated/commands";
import type { McpHealthResult } from "@/types/generated/McpHealthResult";
import type { McpHealthStatus } from "@/types/generated/McpHealthStatus";
import type { McpRegistryEntry } from "@/types/generated/McpRegistryEntry";
import type { McpRegistryInfo } from "@/types/generated/McpRegistryInfo";
import type { ProjectMcpApp } from "@/types/generated/ProjectMcpApp";
import type { ProjectMcpState } from "@/types/generated/ProjectMcpState";
import type { McpServer, McpServerSpec } from "@/types";

export type {
  McpHealthResult,
  McpHealthStatus,
  McpRegistryEntry,
  McpRegistryInfo,
  ProjectMcpApp,
  ProjectMcpState,
};

/** EX-02: servers written into a project's `.mcp.json` / Gemini settings. */
export const mcpProjectApi = {
  get: (projectDir: string) => commands.getProjectMcp({ projectDir }),
  set: (projectDir: string, app: ProjectMcpApp, serverIds: string[]) =>
    commands.setProjectMcp({ projectDir, app, serverIds }),
};

/** PL-12: MCP registry browsing and server health checks. */
export const mcpRegistryApi = {
  /** Registry list; `refresh` downloads the configured URL first. */
  get: (refresh: boolean) => commands.getMcpRegistry(refresh),
  getUrl: () => commands.getMcpRegistryUrl(),
  setUrl: (url: string | null) => commands.setMcpRegistryUrl(url),
  /** Start / ping a configured server (10 s limit) and list its tools. */
  test: (id: string) => commands.testMcpServer(id),
  /** Cached results by server id. */
  health: () => commands.getMcpHealth(),
  /** EX-04: browser sign-in for an OAuth-protected server, then re-test. */
  signIn: (id: string) => commands.mcpOauthSignIn({ id }),
  signOut: (id: string) => commands.mcpOauthSignOut({ id }),
};

/**
 * A registry entry as a new, not yet enabled MCP server for the form.
 * Nothing is installed: the user reviews it and picks the apps.
 */
export function registryEntryToServer(entry: McpRegistryEntry): McpServer {
  return {
    id: entry.id,
    name: entry.name,
    server: entry.server as McpServerSpec,
    apps: {
      claude: false,
      codex: false,
      gemini: false,
      grokbuild: false,
      opencode: false,
      openclaw: false,
      hermes: false,
    },
    description: entry.description || undefined,
    homepage: entry.homepage ?? undefined,
    tags: entry.tags,
  };
}
