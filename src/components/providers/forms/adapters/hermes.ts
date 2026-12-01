import {
  hermesProviderPresets,
  type HermesProviderPreset,
} from "@/config/hermesProviderPresets";
import { indexedEntries, presetFormValues } from "./presetFormValues";
import type { ProviderFormAdapter } from "./types";

/** Hermes Agent provider form (REF-19). */
export const hermesAdapter: ProviderFormAdapter = {
  capabilities: {},

  presetEntries: () => indexedEntries("hermes", hermesProviderPresets),

  applyPreset: (entry, ctx) => {
    const preset = entry.preset as HermesProviderPreset;
    const config = preset.settingsConfig;

    ctx.hermes.resetState(config);

    return presetFormValues(preset, ctx.t, JSON.stringify(config, null, 2));
  },

  resetForCustom: (ctx) => ctx.hermes.resetState(),
};
