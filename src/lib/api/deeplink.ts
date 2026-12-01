import { commands as deeplinkCommands } from "./bindings/deeplink";
import { unwrap } from "@/lib/api/invoke";

/** 由 Rust 生成（REF-02）：`resource` / `app` 是字符串字面量联合 */
export type ResourceType = import("./bindings/deeplink").DeepLinkResource;
export type DeepLinkImportRequest =
  import("./bindings/deeplink").DeepLinkImportRequest;

/** 由 Rust 生成（REF-02），按 `type` 区分 */
export type ImportResult = import("./bindings/deeplink").DeepLinkImportResult;

export const deeplinkApi = {
  /**
   * Parse a deep link URL
   * @param url The ccswitch:// URL to parse
   * @returns Parsed deep link request
   */
  parseDeeplink: async (url: string): Promise<DeepLinkImportRequest> => {
    return unwrap(deeplinkCommands.parseDeeplink(url));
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
    return unwrap(deeplinkCommands.mergeDeeplinkConfig(request));
  },

  /**
   * Import a resource from a deep link request (unified handler)
   * @param request The deep link import request
   * @returns Import result based on resource type
   */
  importFromDeeplink: async (
    request: DeepLinkImportRequest,
  ): Promise<ImportResult> => {
    return unwrap(deeplinkCommands.importFromDeeplinkUnified(request));
  },
};
