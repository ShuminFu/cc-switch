import type { AppId } from "@/lib/api";
import type { ProviderMeta } from "@/types";
import type { PresetEntry } from "../ProviderPresetSelector";

/**
 * Per-app provider-form logic (CCS-213).
 *
 * ProviderForm used to branch on `appId === "..."` for every app-specific
 * step. An adapter collects those steps for one app as plain, testable
 * functions; ProviderForm looks the adapter up by app id. Apps are moved
 * behind the interface incrementally (Gemini and Grok Build first, then
 * Claude, Codex, OpenCode, OpenClaw and Hermes).
 *
 * Each step declares exactly the slice of form state it needs, so the
 * interface types those parameters as `never` (any parameter type is
 * accepted); adapters are declared with `satisfies AppFormAdapter`, which
 * keeps their precise signatures for callers.
 */
export interface AppFormAdapter {
  appId: AppId;
  /** settingsConfig JSON shown for a brand-new provider. */
  defaultConfig?: string;
  /** Presets offered by the preset picker. */
  presetEntries?: () => PresetEntry[];
  /**
   * Missing-but-recommended fields, as i18n keys. The form shows them as a
   * confirmable "save anyway" prompt.
   */
  validate(state: never): string[];
  /** Hard error (i18n key) that blocks saving outright, or null. */
  blockingIssue?(state: never): string | null;
  /** Serialise the app-specific form state into settingsConfig JSON. */
  toSettingsConfig?(state: never, fallback: string): string;
  /** App-specific provider meta (undefined fields are not persisted). */
  metaFields?(state: never): Partial<ProviderMeta>;
}
