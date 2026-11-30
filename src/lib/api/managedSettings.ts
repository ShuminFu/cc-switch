/**
 * Managed / enterprise settings detection (CCS-719): system-wide policy
 * files of Claude Code, Codex and Gemini CLI that override what CC Switch
 * writes. Only key names are reported, never values.
 */
import { typedInvoke } from "./commands";

export interface ManagedSource {
  app: string;
  path: string;
  format: "json" | "toml";
  keys: string[];
  error?: string;
}

export interface ManagedOverview {
  sources: ManagedSource[];
  /** Provider id -> managed keys overriding that provider's keys. */
  providerOverrides: Record<string, string[]>;
}

/** Prefix of the switch warning emitted by the backend. */
export const MANAGED_OVERRIDE_WARNING_PREFIX = "managed_settings_override:";

/** `managed_settings_override:<path>|<k1>,<k2>` -> path and keys. */
export function parseManagedOverrideWarning(
  warning: string,
): { path: string; keys: string[] } | null {
  if (!warning.startsWith(MANAGED_OVERRIDE_WARNING_PREFIX)) return null;
  const body = warning.slice(MANAGED_OVERRIDE_WARNING_PREFIX.length);
  const sep = body.lastIndexOf("|");
  if (sep < 0) return { path: body, keys: [] };
  return {
    path: body.slice(0, sep),
    keys: body
      .slice(sep + 1)
      .split(",")
      .filter(Boolean),
  };
}

export const managedSettingsApi = {
  async overview(app: string): Promise<ManagedOverview> {
    return await typedInvoke("get_managed_settings_overview", { app });
  },
};
