import type { AppId } from "@/lib/api";
import type { ProviderCategory } from "@/types";
import { providerPresets } from "@/config/claudeProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import { opencodeProviderPresets } from "@/config/opencodeProviderPresets";
import { openclawProviderPresets } from "@/config/openclawProviderPresets";
import { hermesProviderPresets } from "@/config/hermesProviderPresets";

interface CategorizedPreset {
  category?: ProviderCategory;
  isOfficial?: boolean;
}

/**
 * REF-10: per-app behaviour of the shared provider-form hooks
 * (useApiKeyLink, useProviderCategory, useSpeedTestEndpoints,
 * useCustomEndpoints), so those hooks hold no `appId === "…"` branches.
 * The adapter hooks themselves live in `registry.ts`.
 */
export interface ProviderFormAppTraits {
  /** The "get an API key" link is offered for third-party categories. */
  apiKeyLink: boolean;
  /**
   * Where the endpoint speed test collects candidates: from the env-style
   * base URL (Claude / Gemini) or from Codex's TOML `base_url`.
   */
  speedTestEndpoints?: "env" | "codexToml";
  /** Which config field useBaseUrlState mirrors into the Base URL input. */
  baseUrlSource?: "anthropicEnv" | "codexToml" | "geminiEnv";
  /** Base URL seeding a new provider's custom endpoints. */
  customEndpointBaseUrl: "baseUrl" | "codexBaseUrl";
  /**
   * Presets addressed by `<appId>-<index>` ids; the selected one sets the
   * category. `officialFallback`: a preset without a category but flagged
   * `isOfficial` counts as "official".
   */
  categoryPresets?: {
    presets: readonly CategorizedPreset[];
    officialFallback: boolean;
  };
}

export const PROVIDER_FORM_APP_TRAITS: Record<AppId, ProviderFormAppTraits> = {
  claude: {
    apiKeyLink: true,
    baseUrlSource: "anthropicEnv",
    speedTestEndpoints: "env",
    customEndpointBaseUrl: "baseUrl",
    categoryPresets: { presets: providerPresets, officialFallback: true },
  },
  "claude-desktop": {
    apiKeyLink: true,
    baseUrlSource: "anthropicEnv",
    customEndpointBaseUrl: "baseUrl",
  },
  codex: {
    apiKeyLink: true,
    baseUrlSource: "codexToml",
    speedTestEndpoints: "codexToml",
    customEndpointBaseUrl: "codexBaseUrl",
    categoryPresets: { presets: codexProviderPresets, officialFallback: true },
  },
  gemini: {
    apiKeyLink: true,
    baseUrlSource: "geminiEnv",
    speedTestEndpoints: "env",
    customEndpointBaseUrl: "baseUrl",
    categoryPresets: {
      presets: geminiProviderPresets,
      officialFallback: false,
    },
  },
  grokbuild: {
    apiKeyLink: false,
    customEndpointBaseUrl: "baseUrl",
  },
  opencode: {
    apiKeyLink: true,
    customEndpointBaseUrl: "baseUrl",
    categoryPresets: {
      presets: opencodeProviderPresets,
      officialFallback: false,
    },
  },
  openclaw: {
    apiKeyLink: true,
    customEndpointBaseUrl: "baseUrl",
    categoryPresets: {
      presets: openclawProviderPresets,
      officialFallback: false,
    },
  },
  hermes: {
    apiKeyLink: true,
    customEndpointBaseUrl: "baseUrl",
    categoryPresets: {
      presets: hermesProviderPresets,
      officialFallback: false,
    },
  },
};

export function getProviderFormAppTraits(appId: AppId): ProviderFormAppTraits {
  return PROVIDER_FORM_APP_TRAITS[appId];
}

/** Category of the preset behind a `<appId>-<index>` id, if it names one of this app's presets. */
export function categoryForPresetId(
  appId: AppId,
  presetId: string,
): { matched: boolean; category?: ProviderCategory } {
  const source = PROVIDER_FORM_APP_TRAITS[appId]?.categoryPresets;
  if (!source || !presetId.startsWith(`${appId}-`)) return { matched: false };
  const indexStr = presetId.slice(appId.length + 1);
  if (!/^\d+$/.test(indexStr)) return { matched: false };
  const preset = source.presets[parseInt(indexStr, 10)];
  if (!preset) return { matched: false };
  return {
    matched: true,
    category:
      preset.category ||
      (source.officialFallback && preset.isOfficial ? "official" : undefined),
  };
}
