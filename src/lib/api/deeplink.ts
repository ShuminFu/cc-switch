import { commands } from "@/types/generated/commands";
import type { DeepLinkImportRequest } from "@/types/generated/DeepLinkImportRequest";
import type { DeepLinkImportResult } from "@/types/generated/DeepLinkImportResult";
import type { SignatureStatus } from "@/types/generated/SignatureStatus";
export type { SignatureStatus as DeepLinkSignatureStatus };
export type { DeepLinkImportRequest, DeepLinkImportResult as ImportResult };

export type ResourceType =
  | "provider"
  | "prompt"
  | "mcp"
  | "skill"
  | "profile"
  | "team";

/** The `mcp` variant of {@link DeepLinkImportResult}. */
export type McpImportResult = Extract<DeepLinkImportResult, { type: "mcp" }>;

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
  ): Promise<DeepLinkImportResult> => {
    return commands.importFromDeeplinkUnified({ request });
  },
};
