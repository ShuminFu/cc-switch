/**
 * Applies the verified preset feed (FEAT-05) to the exported preset arrays in
 * place, so every existing consumer (selectors, forms, category lookups) sees
 * the merged list without being rewired. The bundled arrays are snapshotted on
 * first use, so applying a newer feed — or none, when updates are turned off —
 * always starts from the bundled data.
 *
 * Loaded with a dynamic import from `usePresetFeed`, keeping the preset modules
 * out of the startup chunk.
 */
import { providerPresets } from "./claudeProviderPresets";
import { claudeDesktopProviderPresets } from "./claudeDesktopProviderPresets";
import { codexProviderPresets } from "./codexProviderPresets";
import { geminiProviderPresets } from "./geminiProviderPresets";
import { opencodeProviderPresets } from "./opencodeProviderPresets";
import { openclawProviderPresets } from "./openclawProviderPresets";
import { hermesProviderPresets } from "./hermesProviderPresets";
import {
  mergePresetFeed,
  type PresetFeedApp,
  type PresetFeedPayload,
} from "./presetFeed";

const TARGETS: Record<PresetFeedApp, { name: string }[]> = {
  claude: providerPresets,
  claudeDesktop: claudeDesktopProviderPresets,
  codex: codexProviderPresets,
  gemini: geminiProviderPresets,
  opencode: opencodeProviderPresets,
  openclaw: openclawProviderPresets,
  hermes: hermesProviderPresets,
};

const BUNDLED = Object.fromEntries(
  Object.entries(TARGETS).map(([app, presets]) => [app, presets.slice()]),
) as Record<PresetFeedApp, { name: string }[]>;

export function applyPresetFeed(payload: PresetFeedPayload | null): void {
  for (const app of Object.keys(TARGETS) as PresetFeedApp[]) {
    const merged = mergePresetFeed(BUNDLED[app], app, payload);
    TARGETS[app].splice(0, TARGETS[app].length, ...merged);
  }
}
