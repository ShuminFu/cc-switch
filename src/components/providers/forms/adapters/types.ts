import type { ReactNode } from "react";
import type { UseFormReturn } from "react-hook-form";
import type { AppId } from "@/lib/api";
import type { ProviderFormData } from "@/lib/schemas/provider";
import type { ProviderFormState } from "./formSchema";
import type { ProviderCategory, ProviderMeta } from "@/types";
import type { ProviderPreset } from "@/config/claudeProviderPresets";
import type { CodexProviderPreset } from "@/config/codexProviderPresets";
import type { GeminiProviderPreset } from "@/config/geminiProviderPresets";
import type { OpenCodeProviderPreset } from "@/config/opencodeProviderPresets";
import type {
  OpenClawProviderPreset,
  OpenClawSuggestedDefaults,
} from "@/config/openclawProviderPresets";
import type { HermesProviderPreset } from "@/config/hermesProviderPresets";

/**
 * REF-10: the per-app slice of `ProviderForm`. Each app adapter owns its
 * state hooks, validation, payload building, preset application and the
 * fields / editor it renders; the shell keeps only what every app shares
 * (name / icon / notes, preset selector, endpoints, pricing, soft-validation
 * dialog).
 */

export type ProviderFormAppId = Exclude<AppId, "claude-desktop" | "grokbuild">;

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

export interface ProviderFormInitialData {
  name?: string;
  websiteUrl?: string;
  notes?: string;
  settingsConfig?: Record<string, unknown>;
  category?: ProviderCategory;
  meta?: ProviderMeta;
  icon?: string;
  iconColor?: string;
}

export type ProviderFormValues = ProviderFormData & {
  presetId?: string;
  presetCategory?: ProviderCategory;
  isPartner?: boolean;
  meta?: ProviderMeta;
  providerKey?: string; // OpenCode/OpenClaw/Hermes: user-defined provider key
  suggestedDefaults?: OpenClawSuggestedDefaults; // OpenClaw: suggested default model configuration
};

/** What the shell hands every adapter hook. */
export interface ProviderFormAdapterContext {
  form: UseFormReturn<ProviderFormState>;
  providerId?: string;
  isEditMode: boolean;
  initialData?: ProviderFormInitialData;
  category?: ProviderCategory;
  selectedPresetId: string | null;
  presetEntries: PresetEntry[];
  isProxyTakeover: boolean;
}

export interface AdapterValidationResult {
  /** Hard error: shown as a toast, the submit is aborted. */
  error?: string;
  /** Soft issues listed before the shared "name is empty" issue. */
  leadingIssues?: string[];
  /** Soft issues the user may choose to save anyway. */
  issues: string[];
}

export interface ProviderFormAppAdapter<TPreset = AnyProviderPreset> {
  /** Validate the app's state (only called for a non-official provider's issues where relevant). */
  validate(): AdapterValidationResult;
  /**
   * Raw local-proxy request override JSON (headers / body), when this app
   * applies them for the current category; `undefined` = not applicable.
   */
  requestOverrides?: { headers: string; body: string };
  /**
   * The `settingsConfig` JSON to save; `fallback` is the trimmed form value.
   * May be async (Codex waits for its backend TOML edits to land).
   */
  buildSettingsConfig(fallback: string): string | Promise<string>;
  /** App-owned `meta` fields, merged over the shell's defaults. */
  buildMeta(): Partial<ProviderMeta>;
  /** Final app-specific touches to the payload (provider key, ...). */
  decoratePayload?(payload: ProviderFormValues): void;
  /** Reset app state for the "custom" preset. */
  resetToCustom(): void;
  /** Load app state from a preset and return the form values to reset to. */
  applyPreset(preset: TPreset): ProviderFormData;
  /** Suggested default models a preset carries into the payload (OpenClaw). */
  presetSuggestedDefaults?(
    preset: TPreset,
  ): OpenClawSuggestedDefaults | undefined;
  /** Rendered between the icon and the name field. */
  renderBeforeName?(): ReactNode;
  /** App-specific basic fields (API key, endpoint, model, ...). */
  renderFields(shared: SharedFieldProps): ReactNode;
  /** App-specific raw config editor. */
  renderEditor(): ReactNode;
  /** Whether the shared pricing / advanced section is shown. */
  showAdvancedConfig: boolean;
}

export type ProviderFormAdapterHook = (
  ctx: ProviderFormAdapterContext,
) => ProviderFormAppAdapter;

/** Shell-owned props every app's basic fields need. */
export interface SharedFieldProps {
  providerId?: string;
  isEditMode: boolean;
  shouldShowSpeedTest: boolean;
  isEndpointModalOpen: boolean;
  onEndpointModalToggle: (open: boolean) => void;
  setDraftCustomEndpoints: (endpoints: string[]) => void;
  autoSelect: boolean;
  onAutoSelectChange: (checked: boolean) => void;
}
