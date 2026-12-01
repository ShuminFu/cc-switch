import type { AppId } from "@/lib/api";
import {
  CLAUDE_DEFAULT_CONFIG,
  CODEX_DEFAULT_CONFIG,
  GEMINI_DEFAULT_CONFIG,
  OPENCODE_DEFAULT_CONFIG,
  OPENCLAW_DEFAULT_CONFIG,
} from "../helpers/opencodeFormUtils";
import { HERMES_DEFAULT_CONFIG } from "../hooks/useHermesFormState";

/**
 * Per-app lookup with a fallback (REF-19): replaces `appId === "a" ? x :
 * appId === "b" ? y : z` chains. Only apps listed in `table` get their own
 * value, even when that value is an empty string.
 */
export function forApp<T>(
  appId: AppId,
  table: Partial<Record<AppId, T>>,
  fallback: T,
): T {
  return Object.prototype.hasOwnProperty.call(table, appId)
    ? (table[appId] as T)
    : fallback;
}

/** JSON editor content for a new provider without a preset. */
const DEFAULT_SETTINGS_CONFIG: Partial<Record<AppId, string>> = {
  codex: CODEX_DEFAULT_CONFIG,
  gemini: GEMINI_DEFAULT_CONFIG,
  opencode: OPENCODE_DEFAULT_CONFIG,
  openclaw: OPENCLAW_DEFAULT_CONFIG,
  hermes: HERMES_DEFAULT_CONFIG,
};

export function defaultSettingsConfigFor(appId: AppId): string {
  return forApp(appId, DEFAULT_SETTINGS_CONFIG, CLAUDE_DEFAULT_CONFIG);
}
