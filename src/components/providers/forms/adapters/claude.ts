import {
  providerPresets,
  type ProviderPreset,
} from "@/config/claudeProviderPresets";
import { applyTemplateValues } from "@/utils/providerConfigUtils";
import { indexedEntries, presetFormValues } from "./presetFormValues";
import type { ProviderFormAdapter } from "./types";

/** Claude Code provider form (REF-19). */
export const claudeAdapter: ProviderFormAdapter = {
  capabilities: {
    fullUrl: true,
    modelRouting: true,
    localProxyOverrides: true,
    advancedConfig: true,
  },

  presetEntries: () =>
    indexedEntries(
      "claude",
      providerPresets.filter((p) => !p.hidden),
    ),

  applyPreset: (entry, ctx) => {
    const preset = entry.preset as ProviderPreset;
    const config = applyTemplateValues(
      preset.settingsConfig,
      preset.templateValues,
    );

    if (preset.apiFormat) {
      ctx.claude.setApiFormat(preset.apiFormat);
    } else {
      ctx.claude.setApiFormat("anthropic");
    }

    ctx.claude.setApiKeyField(preset.apiKeyField ?? "ANTHROPIC_AUTH_TOKEN");
    ctx.claude.setIsFullUrl(false);

    return presetFormValues(preset, ctx.t, JSON.stringify(config, null, 2));
  },
};
