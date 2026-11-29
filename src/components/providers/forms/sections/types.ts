import { useImperativeHandle, type ReactNode, type Ref } from "react";
import type { UseFormReturn } from "react-hook-form";
import type { AppId } from "@/lib/api";
import type { ProviderFormData } from "@/lib/schemas/provider";
import type { ProviderCategory, ProviderMeta } from "@/types";
import type { AppSubmitValues } from "../adapters/types";
import type { useApiKeyLink } from "../hooks";
import type { ProviderPreset } from "@/config/claudeProviderPresets";
import type { CodexProviderPreset } from "@/config/codexProviderPresets";
import type { GeminiProviderPreset } from "@/config/geminiProviderPresets";
import type { HermesProviderPreset } from "@/config/hermesProviderPresets";
import type { OpenClawProviderPreset } from "@/config/openclawProviderPresets";
import type { OpenCodeProviderPreset } from "@/config/opencodeProviderPresets";

/** A preset of one of the apps ProviderForm edits. */
export interface PresetEntry {
  id: string;
  preset:
    | ProviderPreset
    | CodexProviderPreset
    | GeminiProviderPreset
    | OpenCodeProviderPreset
    | OpenClawProviderPreset
    | HermesProviderPreset;
}

/** `initialData` of ProviderForm (edit mode). */
export type ProviderFormInitialData =
  | {
      name?: string;
      websiteUrl?: string;
      notes?: string;
      settingsConfig?: Record<string, unknown>;
      category?: ProviderCategory;
      meta?: ProviderMeta;
      icon?: string;
      iconColor?: string;
    }
  | undefined;

/**
 * What an app section registers with ProviderForm (CCS-213): the form calls
 * it on submit and on preset changes without knowing which app it is.
 */
export interface SectionHandle {
  /** The app's contribution to a submission (`fallback`: editor text). */
  collectSubmitValues(fallback: string): AppSubmitValues;
  /** Reset the app state for a preset, or for the custom template (null). */
  applyPreset(entry: PresetEntry | null): void;
}

/** Custom-endpoint options shared by every app. */
export interface SectionEndpoints {
  autoSelect: boolean;
  onAutoSelectChange: (checked: boolean) => void;
  /** Endpoints added in the speed-test dialog (saved for new providers). */
  onCustomEndpointsChange: (endpoints: string[]) => void;
}

/** Props ProviderForm passes to every app section. */
export interface ProviderFormSectionProps {
  handleRef: Ref<SectionHandle>;
  form: UseFormReturn<ProviderFormData>;
  appId: AppId;
  providerId: string | undefined;
  initialData: ProviderFormInitialData;
  isEditMode: boolean;
  category: ProviderCategory | undefined;
  selectedPresetId: string | null;
  presetEntries: PresetEntry[];
  apiKeyLink: ReturnType<typeof useApiKeyLink>;
  endpoints: SectionEndpoints;
  /** FormMessage of the settingsConfig field, shown under the editor. */
  settingsConfigErrorField: ReactNode;
}

/** Register a section's handle with ProviderForm (refreshed every render). */
export function useSectionHandle(
  handleRef: Ref<SectionHandle>,
  handle: SectionHandle,
): void {
  useImperativeHandle(handleRef, () => handle);
}
