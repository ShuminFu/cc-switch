import type { AppId } from "@/lib/api/types";

/**
 * Per-app capability table (REF-12).
 *
 * Centralises "which app supports what" checks that used to be scattered as
 * `appId === "opencode" || appId === "openclaw"` conditions. Keep in sync with
 * the backend (`AppType::is_additive_mode` in `src-tauri/src/app_config.rs`).
 */
export interface AppCapabilities {
  /**
   * Additive-mode apps keep multiple providers in their live config keyed by a
   * user-visible provider key, which can be chosen on create and renamed on
   * edit (until the provider is written to the live config).
   */
  providerKeyEditable: boolean;
}

const DEFAULT_CAPABILITIES: AppCapabilities = {
  providerKeyEditable: false,
};

const CAPABILITIES: Partial<Record<AppId, Partial<AppCapabilities>>> = {
  opencode: { providerKeyEditable: true },
  openclaw: { providerKeyEditable: true },
  hermes: { providerKeyEditable: true },
};

export function getAppCapabilities(appId: AppId): AppCapabilities {
  return { ...DEFAULT_CAPABILITIES, ...(CAPABILITIES[appId] ?? {}) };
}
