import type { ReactNode } from "react";
import type { EndpointCandidate } from "@/types";

/**
 * REF-10: the per-app slice of `ProviderForm`. Each app adapter owns its
 * state hooks, validation, payload building, preset application and the
 * fields / editor it renders; `ProviderForm` keeps only the shared shell.
 *
 * Migrated so far: Gemini. Other apps still live inline in ProviderForm.
 */
export interface ProviderFormAppAdapter<TPreset> {
  /** Soft-validation issues for a non-official provider (empty = fine). */
  validate(): string[];
  /** The `settingsConfig` JSON to save; `fallback` is used if building fails. */
  buildSettingsConfig(fallback: string): string;
  /** Value stored in `meta.commonConfigEnabled`. */
  commonConfigEnabled: boolean;
  /** Reset app state for the "custom" preset. */
  resetToCustom(): void;
  /** Load app state from a preset (the shell resets the shared form fields). */
  applyPreset(preset: TPreset): void;
  /** App-specific basic fields (API key, endpoint, model, ...). */
  renderFields(shared: SharedFieldProps): ReactNode;
  /** App-specific raw config editor. */
  renderEditor(): ReactNode;
}

/** Shell-owned props every app's basic fields need. */
export interface SharedFieldProps {
  providerId?: string;
  shouldShowApiKey: boolean;
  shouldShowSpeedTest: boolean;
  isEndpointModalOpen: boolean;
  onEndpointModalToggle: (open: boolean) => void;
  onCustomEndpointsChange: (endpoints: string[]) => void;
  autoSelect: boolean;
  onAutoSelectChange: (checked: boolean) => void;
  speedTestEndpoints: EndpointCandidate[];
}
