import {
  codexProviderPresets,
  type CodexProviderPreset,
} from "@/config/codexProviderPresets";
import { getCodexCustomTemplate } from "@/config/codexTemplates";
import {
  codexApiFormatFromWireApi,
  extractCodexWireApi,
} from "@/utils/providerConfigUtils";
import { indexedEntries, presetFormValues } from "./presetFormValues";
import type { ProviderFormAdapter } from "./types";

/** Codex provider form (REF-19). */
export const codexAdapter: ProviderFormAdapter = {
  capabilities: {
    fullUrl: true,
    modelRouting: true,
    localProxyOverrides: true,
    advancedConfig: true,
  },

  presetEntries: () => indexedEntries("codex", codexProviderPresets),

  applyPreset: (entry, ctx) => {
    const preset = entry.preset as CodexProviderPreset;
    const auth = preset.auth ?? {};
    const config = preset.config ?? "";

    ctx.codex.resetConfig(auth, config, preset.modelCatalog ?? []);
    ctx.codex.setChatReasoning(preset.codexChatReasoning ?? {});
    ctx.codex.setPromptCacheRouting(preset.promptCacheRouting ?? "auto");
    ctx.codex.setApiFormat(
      preset.apiFormat ??
        codexApiFormatFromWireApi(extractCodexWireApi(config)) ??
        "openai_responses",
    );

    return presetFormValues(
      preset,
      ctx.t,
      JSON.stringify({ auth, config }, null, 2),
    );
  },

  resetForCustom: (ctx) => {
    const template = getCodexCustomTemplate();
    ctx.codex.resetConfig(template.auth, template.config);
    ctx.codex.setChatReasoning({});
    ctx.codex.setPromptCacheRouting("auto");
    ctx.codex.setApiFormat(
      codexApiFormatFromWireApi(extractCodexWireApi(template.config)) ??
        "openai_responses",
    );
  },
};
