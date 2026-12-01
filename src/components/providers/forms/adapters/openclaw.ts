import {
  openclawProviderPresets,
  type OpenClawProviderPreset,
} from "@/config/openclawProviderPresets";
import { indexedEntries, presetFormValues } from "./presetFormValues";
import type { ProviderFormAdapter } from "./types";

/** OpenClaw provider form (REF-19). */
export const openclawAdapter: ProviderFormAdapter = {
  capabilities: {},

  presetEntries: () => indexedEntries("openclaw", openclawProviderPresets),

  applyPreset: (entry, ctx) => {
    const preset = entry.preset as OpenClawProviderPreset;
    const config = preset.settingsConfig;

    // The active preset also carries suggestedDefaults for OpenClaw
    ctx.openclaw.setActivePreset({
      id: entry.id,
      category: preset.category,
      isPartner: preset.isPartner,
      partnerPromotionKey: preset.partnerPromotionKey,
      suggestedDefaults: preset.suggestedDefaults,
    });

    ctx.openclaw.resetState(config);

    return presetFormValues(preset, ctx.t, JSON.stringify(config, null, 2));
  },

  resetForCustom: (ctx) => ctx.openclaw.resetState(),
};
