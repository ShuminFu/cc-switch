import type { AppId } from "@/lib/api";
import { openclawApi } from "@/lib/api";
import { hermesApi } from "@/lib/api/hermes";
import type { CustomEndpoint, ProviderCategory } from "@/types";
import { getAppCapabilities } from "@/config/appCapabilities";
import { getAppTraits } from "@/config/appTraits";
import { providerPresets } from "@/config/claudeProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import { claudeDesktopProviderPresets } from "@/config/claudeDesktopProviderPresets";
import type { OpenClawSuggestedDefaults } from "@/config/openclawProviderPresets";
import { inspectCodexToml } from "@/hooks/useCodexToml";
import { extractGrokBuildBaseUrl } from "@/utils/grokBuildConfig";
import { asRecord } from "@/utils/typeGuards";
import type { ProviderFormValues } from "./types";

/**
 * REF-10: the per-app parts of the add / edit provider dialogs (payload
 * extras, custom-endpoint seeding, live-settings loading, provider key
 * editability). The dialogs call the functions below and never compare
 * `appId`; each app's behaviour is a row of `PROVIDER_DIALOG_ADAPTERS`.
 */

interface EndpointPreset {
  category?: ProviderCategory;
  endpointCandidates?: readonly string[];
  baseUrl?: string;
}

/** Presets addressed by `<prefix><index>` ids, as the preset selector emits them. */
interface PresetSource {
  prefix: string;
  presets: readonly EndpointPreset[];
}

export type OfficialSeedFlag =
  | "ensureClaudeDesktopOfficialSeed"
  | "ensureCodexOfficialSeed";

export interface ProviderDialogAppAdapter {
  /**
   * The official preset of this app is added by seeding the backend's
   * official provider; `flag` is the payload field that requests it.
   */
  officialSeed?: PresetSource & { flag: OfficialSeedFlag };
  /**
   * Presets whose `endpointCandidates` (and `baseUrl` when
   * `includeBaseUrl`) seed a new provider's custom endpoints.
   */
  endpointPresets?: PresetSource & { includeBaseUrl?: boolean };
  /** The base URL in the saved `settingsConfig`, also seeded as a custom endpoint. */
  configBaseUrl?(config: Record<string, unknown>): unknown | Promise<unknown>;
  /** The preset's suggested default models travel with the payload (OpenClaw). */
  passSuggestedDefaults?: boolean;
  /**
   * Where the edit dialog reads live settings from:
   * - `none`: never (OpenCode keeps each provider's fragment in the DB; the
   *   live opencode.json is the whole file, not the fragment);
   * - `providerFragment`: this provider's own fragment of the live config,
   *   via `loadLiveFragment` (additive apps that support it);
   * - `currentProvider`: the app's live settings, when editing its current
   *   provider.
   */
  liveSettings: "none" | "providerFragment" | "currentProvider";
  loadLiveFragment?(
    providerId: string,
  ): Promise<Record<string, unknown> | null>;
  /**
   * `settingsConfig` keys owned by the database: the stored value wins over
   * the live settings (Codex's private `modelCatalog`, which the live
   * config.toml can lose — see `mergeLiveSettings`).
   */
  dbOwnedSettingsKeys?: readonly string[];
}

const envValue = (config: Record<string, unknown>, key: string) =>
  asRecord(config.env)[key];

const tomlText = (config: Record<string, unknown>) =>
  config.config as string | undefined;

export const PROVIDER_DIALOG_ADAPTERS: Record<AppId, ProviderDialogAppAdapter> =
  {
    claude: {
      endpointPresets: { prefix: "claude-", presets: providerPresets },
      configBaseUrl: (config) => envValue(config, "ANTHROPIC_BASE_URL"),
      liveSettings: "currentProvider",
    },
    "claude-desktop": {
      officialSeed: {
        prefix: "claude-desktop-",
        presets: claudeDesktopProviderPresets,
        flag: "ensureClaudeDesktopOfficialSeed",
      },
      endpointPresets: {
        prefix: "claude-desktop-",
        presets: claudeDesktopProviderPresets,
        includeBaseUrl: true,
      },
      configBaseUrl: (config) => envValue(config, "ANTHROPIC_BASE_URL"),
      liveSettings: "currentProvider",
    },
    codex: {
      officialSeed: {
        prefix: "codex-",
        presets: codexProviderPresets,
        flag: "ensureCodexOfficialSeed",
      },
      endpointPresets: { prefix: "codex-", presets: codexProviderPresets },
      // REF-17: read by the backend TOML parser.
      configBaseUrl: async (config) => {
        const text = tomlText(config);
        if (!text) return undefined;
        return (await inspectCodexToml(text).catch(() => undefined))?.baseUrl;
      },
      liveSettings: "currentProvider",
      dbOwnedSettingsKeys: ["modelCatalog"],
    },
    gemini: {
      endpointPresets: { prefix: "gemini-", presets: geminiProviderPresets },
      configBaseUrl: (config) => envValue(config, "GOOGLE_GEMINI_BASE_URL"),
      liveSettings: "currentProvider",
    },
    grokbuild: {
      configBaseUrl: (config) => {
        const text = tomlText(config);
        return text ? extractGrokBuildBaseUrl(text) : undefined;
      },
      liveSettings: "currentProvider",
    },
    opencode: {
      configBaseUrl: (config) => asRecord(config.options).baseURL,
      liveSettings: "none",
    },
    openclaw: {
      configBaseUrl: (config) => config.baseUrl,
      passSuggestedDefaults: true,
      liveSettings: "providerFragment",
      loadLiveFragment: (providerId) => openclawApi.getLiveProvider(providerId),
    },
    hermes: {
      configBaseUrl: (config) => config.base_url,
      // FEAT-06: external edits to the provider's entry show up in the editor
      liveSettings: "providerFragment",
      loadLiveFragment: (providerId) => hermesApi.getLiveProvider(providerId),
    },
  };

export function getProviderDialogAdapter(
  appId: AppId,
): ProviderDialogAppAdapter {
  return PROVIDER_DIALOG_ADAPTERS[appId];
}

/** The add dialog offers the universal-provider tab for this app. */
export function showsUniversalProviderTab(appId: AppId): boolean {
  return getAppTraits(appId).universalProviders;
}

/** The preset behind a `<prefix><index>` id, if the index is in range. */
function presetFor<T>(
  source: { prefix: string; presets: readonly T[] },
  presetId: string,
): T | undefined {
  const index = parseInt(presetId.replace(source.prefix, ""));
  if (isNaN(index) || index < 0 || index >= source.presets.length) {
    return undefined;
  }
  return source.presets[index];
}

export interface AddProviderExtras {
  providerKey?: string;
  suggestedDefaults?: OpenClawSuggestedDefaults;
  ensureClaudeDesktopOfficialSeed?: boolean;
  ensureCodexOfficialSeed?: boolean;
}

/**
 * App-specific fields of a new provider's payload: the official-seed flag
 * (only when a preset was chosen), the user-chosen provider key (additive
 * apps) and the preset's suggested defaults (OpenClaw). Fields that do not
 * apply are left out.
 */
export function buildAddProviderExtras(
  appId: AppId,
  values: ProviderFormValues,
): AddProviderExtras {
  const adapter = getProviderDialogAdapter(appId);
  const extras: AddProviderExtras = {};

  if (adapter.officialSeed && values.presetId) {
    const preset = presetFor(adapter.officialSeed, values.presetId);
    extras[adapter.officialSeed.flag] =
      values.presetCategory === "official" && preset?.category === "official";
  }

  // Additive-mode apps (OpenCode/OpenClaw/Hermes): providerKey becomes the id
  if (getAppCapabilities(appId).providerKeyEditable && values.providerKey) {
    extras.providerKey = values.providerKey;
  }

  if (adapter.passSuggestedDefaults && values.suggestedDefaults) {
    extras.suggestedDefaults = values.suggestedDefaults;
  }

  return extras;
}

/**
 * URLs that seed a new provider's custom endpoints: the chosen preset's
 * endpoint candidates (and base URL where the app uses it), then the base
 * URL in the saved settings. Trailing slashes are dropped, non-http values
 * skipped, duplicates removed (first occurrence wins).
 */
export async function collectCustomEndpointUrls(
  appId: AppId,
  values: Pick<ProviderFormValues, "presetId">,
  settingsConfig: Record<string, unknown>,
): Promise<string[]> {
  const adapter = getProviderDialogAdapter(appId);
  const urls = new Set<string>();
  const addUrl = (rawUrl?: unknown) => {
    const url = (typeof rawUrl === "string" ? rawUrl : "")
      .trim()
      .replace(/\/+$/, "");
    if (url && url.startsWith("http")) {
      urls.add(url);
    }
  };

  if (values.presetId && adapter.endpointPresets) {
    const preset = presetFor(adapter.endpointPresets, values.presetId);
    if (preset) {
      if (Array.isArray(preset.endpointCandidates)) {
        preset.endpointCandidates.forEach(addUrl);
      }
      if (adapter.endpointPresets.includeBaseUrl) {
        addUrl(preset.baseUrl);
      }
    }
  }

  if (adapter.configBaseUrl) {
    addUrl(await adapter.configBaseUrl(settingsConfig));
  }

  return Array.from(urls);
}

/** `custom_endpoints` meta for the given URLs, all added at `now`. */
export function toCustomEndpoints(
  urls: readonly string[],
  now: number,
): Record<string, CustomEndpoint> {
  const endpoints: Record<string, CustomEndpoint> = {};
  for (const url of urls) {
    endpoints[url] = { url, addedAt: now, lastUsed: undefined };
  }
  return endpoints;
}

/**
 * The id an edited provider is saved under: additive apps may rename the
 * provider key, every other app keeps the original id.
 */
export function editedProviderId(
  appId: AppId,
  values: Pick<ProviderFormValues, "providerKey">,
  originalId: string,
): string {
  const key = values.providerKey?.trim();
  return getAppCapabilities(appId).providerKeyEditable && key
    ? key
    : originalId;
}

/**
 * The settings the edit form starts from: the live settings when loaded,
 * else the stored ones. Keys the database owns keep their stored value
 * even when live settings replace the rest.
 *
 * Codex's `modelCatalog` is cc-switch's private field with its SSOT in the
 * database; the live config.toml only projects a `model_catalog_json`
 * pointer when written, and Codex.app rewrites, proxy takeover / restore or
 * switching providers can drop that projection. Letting the live settings
 * win would show an empty mapping table and wipe the stored one on save.
 */
export function mergeLiveSettings(
  appId: AppId,
  liveSettings: Record<string, unknown> | null,
  storedSettings: Record<string, unknown> | undefined,
): Record<string, unknown> {
  const base = (liveSettings ?? storedSettings ?? {}) as Record<
    string,
    unknown
  >;
  const dbOwned = getProviderDialogAdapter(appId).dbOwnedSettingsKeys;
  if (
    !dbOwned ||
    !liveSettings ||
    !storedSettings ||
    typeof storedSettings !== "object"
  ) {
    return base;
  }
  let merged = base;
  for (const key of dbOwned) {
    if (storedSettings[key] !== undefined) {
      merged = { ...merged, [key]: storedSettings[key] };
    }
  }
  return merged;
}
