import type { AppId } from "@/lib/api/types";
import table from "./appCapabilities.json";

/**
 * Per-app capability table (REF-01 / REF-12).
 *
 * `appCapabilities.json` is the same table the backend app registry serves
 * through `get_app_capabilities`; a backend unit test fails if the two ever
 * differ, so this file never drifts from `src-tauri/src/services/app_registry.rs`.
 */
export interface AppCapabilities {
  /** The local proxy can take over this app's live config. */
  proxyTakeover: boolean;
  /** Several providers coexist in the live config (additive mode). */
  additiveMode: boolean;
  /**
   * Additive-mode apps keep multiple providers in their live config keyed by a
   * user-visible provider key, which can be chosen on create and renamed on
   * edit (until the provider is written to the live config).
   */
  providerKeyEditable: boolean;
  /** MCP servers are projected into this app. */
  mcp: boolean;
  /** Skills are installed for this app. */
  skills: boolean;
  /** A prompt file is managed for this app. */
  prompts: boolean;
}

const NONE: AppCapabilities = {
  proxyTakeover: false,
  additiveMode: false,
  providerKeyEditable: false,
  mcp: false,
  skills: false,
  prompts: false,
};

const CAPABILITIES = table as Record<string, AppCapabilities>;

export function getAppCapabilities(appId: AppId): AppCapabilities {
  return CAPABILITIES[appId] ?? NONE;
}
