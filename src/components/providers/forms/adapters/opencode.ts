import {
  opencodeProviderPresets,
  type OpenCodeProviderPreset,
} from "@/config/opencodeProviderPresets";
import { indexedEntries, presetFormValues } from "./presetFormValues";
import type { ProviderFormAdapter } from "./types";

/** OpenCode provider form, including the OMO / OMO Slim categories (REF-19). */
export const opencodeAdapter: ProviderFormAdapter = {
  capabilities: {},

  presetEntries: () => indexedEntries("opencode", opencodeProviderPresets),

  applyPreset: (entry, ctx) => {
    const preset = entry.preset as OpenCodeProviderPreset;
    const config = preset.settingsConfig;

    if (preset.category === "omo" || preset.category === "omo-slim") {
      ctx.opencode.resetOmoDraft();
      return {
        name: preset.category === "omo" ? "OMO" : "OMO Slim",
        websiteUrl: preset.websiteUrl ?? "",
        settingsConfig: JSON.stringify({}, null, 2),
        icon: preset.icon ?? "",
        iconColor: preset.iconColor ?? "",
      };
    }

    ctx.opencode.resetState(config);

    return presetFormValues(preset, ctx.t, JSON.stringify(config, null, 2));
  },

  resetForCustom: (ctx) => {
    ctx.opencode.resetState();
    ctx.opencode.resetOmoDraft();
  },
};
