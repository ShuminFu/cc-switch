import type { TFunction } from "i18next";
import type { ProviderPreset } from "@/config/claudeProviderPresets";
import type { CodexProviderPreset } from "@/config/codexProviderPresets";
import type { GeminiProviderPreset } from "@/config/geminiProviderPresets";
import type { HermesProviderPreset } from "@/config/hermesProviderPresets";
import type { OpenClawProviderPreset } from "@/config/openclawProviderPresets";
import type { OpenCodeProviderPreset } from "@/config/opencodeProviderPresets";
import { applyTemplateValues } from "@/utils/providerConfigUtils";

/** The react-hook-form values a preset fills in (CCS-213). */
export interface PresetFormValues {
  name: string;
  websiteUrl: string;
  settingsConfig: string;
  icon: string;
  iconColor: string;
}

interface PresetBasics {
  name: string;
  nameKey?: string;
  websiteUrl?: string;
  icon?: string;
  iconColor?: string;
}

function basics(
  preset: PresetBasics,
  settingsConfig: unknown,
  t: TFunction,
  name?: string,
): PresetFormValues {
  return {
    name: name ?? (preset.nameKey ? t(preset.nameKey) : preset.name),
    websiteUrl: preset.websiteUrl ?? "",
    settingsConfig: JSON.stringify(settingsConfig, null, 2),
    icon: preset.icon ?? "",
    iconColor: preset.iconColor ?? "",
  };
}

/** Claude: the preset config with its template placeholders filled in. */
export const claudePresetFormValues = (preset: ProviderPreset, t: TFunction) =>
  basics(
    preset,
    applyTemplateValues(preset.settingsConfig, preset.templateValues),
    t,
  );

/** Codex: `{ auth, config }` as shown in the JSON field. */
export const codexPresetFormValues = (
  preset: CodexProviderPreset,
  t: TFunction,
) =>
  basics(preset, { auth: preset.auth ?? {}, config: preset.config ?? "" }, t);

export const geminiPresetFormValues = (
  preset: GeminiProviderPreset,
  t: TFunction,
) => basics(preset, preset.settingsConfig, t);

/** OMO / OMO Slim presets start from an empty config with a fixed name. */
export const opencodePresetFormValues = (
  preset: OpenCodeProviderPreset,
  t: TFunction,
) =>
  preset.category === "omo" || preset.category === "omo-slim"
    ? basics(preset, {}, t, preset.category === "omo" ? "OMO" : "OMO Slim")
    : basics(preset, preset.settingsConfig, t);

export const openclawPresetFormValues = (
  preset: OpenClawProviderPreset,
  t: TFunction,
) => basics(preset, preset.settingsConfig, t);

export const hermesPresetFormValues = (
  preset: HermesProviderPreset,
  t: TFunction,
) => basics(preset, preset.settingsConfig, t);
