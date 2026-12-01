import type { TFunction } from "i18next";
import type { ProviderFormData } from "@/lib/schemas/provider";
import type { AnyProviderPreset } from "./types";

/** Shared react-hook-form values every preset resets to (REF-19). */
export function presetFormValues(
  preset: AnyProviderPreset,
  t: TFunction,
  settingsConfig: string,
): ProviderFormData {
  return {
    name: preset.nameKey ? t(preset.nameKey) : preset.name,
    websiteUrl: preset.websiteUrl ?? "",
    settingsConfig,
    icon: preset.icon ?? "",
    iconColor: preset.iconColor ?? "",
  };
}

/** `appId-<index>` entries in array order, as the selector reports them. */
export function indexedEntries<P extends AnyProviderPreset>(
  app: string,
  presets: P[],
) {
  return presets.map((preset, index) => ({ id: `${app}-${index}`, preset }));
}
