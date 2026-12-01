import { commands } from "@/types/generated/commands";

export type ResourceType =
  | "provider"
  | "prompt"
  | "mcp"
  | "skill"
  | "profile"
  | "team";

/** SR-03: result of verifying the link's optional `sig` parameter. */
export type DeepLinkSignatureStatus = "verified" | "unsigned" | "unknown_key";

export interface DeepLinkImportRequest {
  version: string;
  resource: ResourceType;
  signatureStatus?: DeepLinkSignatureStatus;
  signerKeyId?: string;

  // Common fields
  app?: "claude" | "codex" | "gemini";
  name?: string;
  enabled?: boolean;

  // Provider fields
  homepage?: string;
  endpoint?: string;
  apiKey?: string;
  icon?: string;
  model?: string;
  notes?: string;
  haikuModel?: string;
  sonnetModel?: string;
  opusModel?: string;

  // Prompt fields
  content?: string;
  description?: string;

  // MCP fields
  apps?: string; // "claude,codex,gemini"

  // Skill fields
  repo?: string;
  directory?: string;
  branch?: string;

  // Profile fields (FEAT-09)
  action?: "activate" | "import";
  scope?: "claude" | "claude-desktop" | "codex";

  // Team join link fields (CL-04)
  teamUrl?: string;
  publicKey?: string;

  // Config file fields
  config?: string;
  configFormat?: string;
  configUrl?: string;

  // Usage script fields (v3.9+)
  usageEnabled?: boolean;
  usageScript?: string;
  usageApiKey?: string;
  usageBaseUrl?: string;
  usageAccessToken?: string;
  usageUserId?: string;
  usageAutoInterval?: number;
}

export interface McpImportResult {
  importedCount: number;
  importedIds: string[];
  failed: Array<{
    id: string;
    error: string;
  }>;
}

export type ImportResult =
  | { type: "provider"; id: string }
  | { type: "prompt"; id: string }
  | {
      type: "mcp";
      importedCount: number;
      importedIds: string[];
      failed: Array<{ id: string; error: string }>;
    }
  | { type: "skill"; key: string }
  | {
      type: "profile";
      action: "activate" | "import";
      id: string;
      name?: string;
      warnings?: string[];
    };

export const deeplinkApi = {
  /**
   * Parse a deep link URL
   * @param url The ccswitch:// URL to parse
   * @returns Parsed deep link request
   */
  parseDeeplink: async (url: string): Promise<DeepLinkImportRequest> => {
    return commands.parseDeeplink({ url });
  },

  /**
   * Merge configuration from Base64/URL into a deep link request
   * This is used to show the complete configuration in the confirmation dialog
   * @param request The deep link import request
   * @returns Merged deep link request with config fields populated
   */
  mergeDeeplinkConfig: async (
    request: DeepLinkImportRequest,
  ): Promise<DeepLinkImportRequest> => {
    return commands.mergeDeeplinkConfig({ request });
  },

  /**
   * Import a resource from a deep link request (unified handler)
   * @param request The deep link import request
   * @returns Import result based on resource type
   */
  importFromDeeplink: async (
    request: DeepLinkImportRequest,
  ): Promise<ImportResult> => {
    return commands.importFromDeeplinkUnified({ request });
  },
};
