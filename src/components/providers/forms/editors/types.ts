import type { ReactNode } from "react";
import type { UseFormReturn } from "react-hook-form";
import type { ProviderFormData } from "@/lib/schemas/provider";
import type { AppId } from "@/lib/api";
import type { ProviderCategory, ProviderMeta } from "@/types";
import type { ProviderPreset } from "@/config/claudeProviderPresets";
import type { CodexProviderPreset } from "@/config/codexProviderPresets";
import type { GeminiProviderPreset } from "@/config/geminiProviderPresets";
import type { OpenCodeProviderPreset } from "@/config/opencodeProviderPresets";
import type { OpenClawProviderPreset } from "@/config/openclawProviderPresets";
import type { HermesProviderPreset } from "@/config/hermesProviderPresets";
import type { EditorMetaPatch } from "../helpers/buildProviderMeta";

export type AnyProviderPreset =
  | ProviderPreset
  | CodexProviderPreset
  | GeminiProviderPreset
  | OpenCodeProviderPreset
  | OpenClawProviderPreset
  | HermesProviderPreset;

export type PresetEntry = {
  id: string;
  preset: AnyProviderPreset;
};

export interface ProviderEditorInitialData {
  name?: string;
  websiteUrl?: string;
  notes?: string;
  settingsConfig?: Record<string, unknown>;
  category?: ProviderCategory;
  meta?: ProviderMeta;
  icon?: string;
  iconColor?: string;
}

/** Result of an editor's pre-submit checks. */
export interface EditorValidation {
  /** A hard error was found and already reported; the save must stop. */
  blocked: boolean;
  /** Soft issues listed before the shell's own (e.g. unfilled template values). */
  leadingIssues: string[];
  /** Soft issues listed after the shell's own (e.g. missing endpoint / key). */
  trailingIssues: string[];
}

export const EDITOR_OK: EditorValidation = {
  blocked: false,
  leadingIssues: [],
  trailingIssues: [],
};

/** What a preset contributes to the shared form fields. */
export interface PresetFormValues {
  settingsConfig: string;
  /** Overrides the preset's display name (OMO presets). */
  name?: string;
}

/**
 * Imperative surface a per-app editor exposes to the ProviderForm shell. The
 * shell owns the shared fields, preset selection, soft-issue dialog and the
 * app-independent meta; the editor owns its app's state and submit logic.
 */
export interface ProviderEditorHandle {
  validate(): EditorValidation;
  /** Editor-owned meta fields, or null when the save is blocked (reported). */
  buildMetaPatch(): EditorMetaPatch | null;
  /** settingsConfig to save, or null when the save is blocked (reported). */
  buildSettings(values: ProviderFormData): string | null;
  /** Provider key for additive apps; undefined when the app has none. */
  getProviderKey(): string | undefined;
  /** Inputs for detecting managed-account (OAuth) providers. */
  getManagedAuthHints(): { templateProviderType?: string; baseUrl: string };
  /** Reset state scoped to the selected preset (null = Custom / new). */
  resetPresetScopedState(preset: AnyProviderPreset | null): void;
  /** Load a preset into the editor; returns the shared form values. */
  applyPreset(preset: AnyProviderPreset): PresetFormValues;
  /** Reset the editor for the "Custom" preset. */
  applyCustomPreset(): void;
}

export interface ApiKeyLinkInfo {
  shouldShowApiKeyLink: boolean;
  websiteUrl: string;
  isPartner?: boolean;
  partnerPromotionKey?: string;
}

/** Props every per-app editor receives from the shell. */
export interface ProviderEditorProps {
  appId: AppId;
  form: UseFormReturn<ProviderFormData>;
  providerId?: string;
  initialData?: ProviderEditorInitialData;
  isEditMode: boolean;
  category?: ProviderCategory;
  selectedPresetId: string | null;
  presetEntries: PresetEntry[];
  watchedSettingsConfig: string;
  getSettingsConfig: () => string;
  onSettingsConfigChange: (config: string) => void;
  apiKeyLink: ApiKeyLinkInfo;
  shouldShowSpeedTest: boolean;
  endpointAutoSelect: boolean;
  onEndpointAutoSelectChange: (value: boolean) => void;
  onDraftCustomEndpointsChange: (urls: string[]) => void;
  isDarkMode: boolean;
  /** Renders the shared BasicFormFields with an optional slot before the name. */
  renderBasicFields: (beforeNameSlot?: ReactNode) => ReactNode;
}
