import { providerPresets, type ProviderPreset } from "./claudeProviderPresets";
import {
  claudeDesktopProviderPresets,
  type ClaudeDesktopProviderPreset,
} from "./claudeDesktopProviderPresets";
import {
  codexProviderPresets,
  type CodexProviderPreset,
} from "./codexProviderPresets";
import {
  geminiProviderPresets,
  type GeminiProviderPreset,
} from "./geminiProviderPresets";
import {
  hermesProviderPresets,
  type HermesProviderPreset,
} from "./hermesProviderPresets";
import {
  openclawProviderPresets,
  type OpenClawProviderPreset,
} from "./openclawProviderPresets";
import {
  opencodeProviderPresets,
  type OpenCodeProviderPreset,
} from "./opencodeProviderPresets";

/** Preset type of each app that has a preset catalog. */
export interface PresetCatalogMap {
  claude: ProviderPreset;
  "claude-desktop": ClaudeDesktopProviderPreset;
  codex: CodexProviderPreset;
  gemini: GeminiProviderPreset;
  hermes: HermesProviderPreset;
  openclaw: OpenClawProviderPreset;
  opencode: OpenCodeProviderPreset;
}

export type PresetCatalogApp = keyof PresetCatalogMap;

/** The presets each app's picker offers (hidden presets excluded). */
export const PRESET_CATALOGS: {
  [K in PresetCatalogApp]: readonly PresetCatalogMap[K][];
} = {
  claude: providerPresets.filter((preset) => !preset.hidden),
  "claude-desktop": claudeDesktopProviderPresets,
  codex: codexProviderPresets,
  gemini: geminiProviderPresets,
  hermes: hermesProviderPresets,
  openclaw: openclawProviderPresets,
  opencode: opencodeProviderPresets,
};

export const isPresetCatalogApp = (appId: string): appId is PresetCatalogApp =>
  Object.prototype.hasOwnProperty.call(PRESET_CATALOGS, appId);

/**
 * Stable preset id: `${appId}:${slug of the preset name}`. Unlike an array
 * index it does not change when another preset is hidden, added or moved.
 */
export const presetEntryId = (scope: string, preset: { name: string }) =>
  `${scope}:${preset.name
    .normalize("NFKC")
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, "-")
    .replace(/^-+|-+$/g, "")}`;

export interface CatalogPresetEntry<P> {
  id: string;
  preset: P;
}

/** Wrap presets in picker entries with stable ids. */
export const toPresetEntries = <P extends { name: string }>(
  scope: string,
  presets: readonly P[],
): CatalogPresetEntry<P>[] =>
  presets.map((preset) => ({ id: presetEntryId(scope, preset), preset }));

const entryCache = new Map<string, CatalogPresetEntry<unknown>[]>();

/** Picker entries of an app's catalog (cached; same objects every call). */
export function getPresetEntries<K extends PresetCatalogApp>(
  appId: K,
): CatalogPresetEntry<PresetCatalogMap[K]>[] {
  let entries = entryCache.get(appId);
  if (!entries) {
    entries = toPresetEntries(appId, PRESET_CATALOGS[appId]);
    entryCache.set(appId, entries);
  }
  return entries as CatalogPresetEntry<PresetCatalogMap[K]>[];
}

/** Resolve a preset id produced by {@link getPresetEntries}. */
export function findPresetEntry<K extends PresetCatalogApp>(
  appId: K,
  presetId: string | null | undefined,
): CatalogPresetEntry<PresetCatalogMap[K]> | undefined {
  if (!presetId) return undefined;
  return getPresetEntries(appId).find((entry) => entry.id === presetId);
}
