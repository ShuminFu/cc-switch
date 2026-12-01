import {
  geminiProviderPresets,
  type GeminiProviderPreset,
} from "@/config/geminiProviderPresets";
import { settingsOf } from "@/types/providerSettings";
import { indexedEntries, presetFormValues } from "./presetFormValues";
import type { ProviderFormAdapter } from "./types";

/** Gemini CLI provider form (REF-19). */
export const geminiAdapter: ProviderFormAdapter = {
  capabilities: { advancedConfig: true },

  presetEntries: () => indexedEntries("gemini", geminiProviderPresets),

  applyPreset: (entry, ctx) => {
    const preset = entry.preset as GeminiProviderPreset;
    const geminiSettings = settingsOf(preset.settingsConfig, "gemini");
    const env = geminiSettings.env ?? {};
    const rawConfig = geminiSettings.config;
    const config =
      rawConfig && typeof rawConfig === "object" && !Array.isArray(rawConfig)
        ? (rawConfig as Record<string, unknown>)
        : {};

    ctx.gemini.resetConfig(env, config);

    return presetFormValues(
      preset,
      ctx.t,
      JSON.stringify(preset.settingsConfig, null, 2),
    );
  },

  resetForCustom: (ctx) => ctx.gemini.resetConfig({}, {}),
};
