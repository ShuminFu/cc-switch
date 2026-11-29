import type { TFunction } from "i18next";
import type { AppId } from "@/lib/api";
import type { OpenClawSuggestedDefaults } from "@/config/openclawProviderPresets";
import type { ProviderCategory, ProviderMeta } from "@/types";
import type { PresetEntry } from "../ProviderPresetSelector";
import type { PresetFormValues } from "./presetValues";

/**
 * What an app contributes to a provider-form submission (CCS-213). The
 * app's section collects it from its own state through its adapter's
 * `collectSubmitValues`; ProviderForm merges it into the payload without
 * knowing which app it is.
 */
export interface AppSubmitValues {
  /** Translated hard error that blocks saving outright. */
  blockingIssue?: string | null;
  /** Translated missing-but-recommended fields: the user may save anyway. */
  issues?: string[];
  /** settingsConfig JSON to save; the editor text is saved when absent. */
  settingsConfig?: string;
  /**
   * App-specific provider meta. Applied over the app-specific keys that
   * ProviderForm clears on every save (see `APP_META_DEFAULTS`).
   */
  meta?: Partial<ProviderMeta>;
  /** Primary key of additive-app providers. */
  providerKey?: string;
  /** Preset category recorded when no preset supplies one. */
  presetCategory?: ProviderCategory;
  /** OpenClaw: default model refs of the chosen preset. */
  suggestedDefaults?: OpenClawSuggestedDefaults;
}

/**
 * Per-app provider-form logic (CCS-213).
 *
 * ProviderForm used to branch on `appId === "..."` for every app-specific
 * step. An adapter collects those steps for one app as plain, testable
 * functions; each app's section component owns the app's form state and
 * hands it to its adapter (`collectSubmitValues`, `presetState`).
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
  /** Everything the app contributes to a submission. */
  collectSubmitValues?(state: never, ...context: never[]): AppSubmitValues;
  /** react-hook-form values (name, URL, settingsConfig, icon) of a preset. */
  presetFormValues?(preset: never, t: TFunction): PresetFormValues;
  /**
   * The app state a preset (or `null`: the custom template) resets the
   * form to; the section applies it to its hooks.
   */
  presetState?(preset: never): unknown;
}
