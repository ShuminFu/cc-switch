import type { AppId } from "@/lib/api";
import type { PresetEntry } from "../ProviderPresetSelector";

/**
 * Per-app provider-form logic (CCS-213).
 *
 * ProviderForm used to branch on `appId === "..."` for every app-specific
 * step. An adapter collects those steps for one app as plain, testable
 * functions; ProviderForm looks the adapter up by app id. Apps are moved
 * behind the interface incrementally (Gemini and Grok Build first).
 */
export interface AppFormAdapter<State> {
  appId: AppId;
  /** settingsConfig JSON shown for a brand-new provider. */
  defaultConfig?: string;
  /** Presets offered by the preset picker. */
  presetEntries?: () => PresetEntry[];
  /**
   * Missing-but-recommended fields, as i18n keys. The form shows them as a
   * confirmable "save anyway" prompt.
   */
  validate: (state: State) => string[];
  /** Serialise the app-specific form state into settingsConfig JSON. */
  toSettingsConfig?: (state: State, fallback: string) => string;
}
