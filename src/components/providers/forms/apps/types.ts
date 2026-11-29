import type { ComponentType } from "react";
import type { UseFormReturn } from "react-hook-form";
import type { TFunction } from "i18next";
import type { AppId } from "@/lib/api";
import type { ProviderFormData } from "@/lib/schemas/provider";
import type { buildLocalProxyRequestOverrides } from "@/lib/requestOverrides";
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
import type { UniversalProviderPreset } from "@/config/universalProviderPresets";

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
  providerKey?: string; // OpenCode/OpenClaw: user-defined provider key
  suggestedDefaults?: OpenClawSuggestedDefaults; // OpenClaw: suggested default model configuration
};

export interface ProviderFormProps {
  appId: AppId;
  providerId?: string;
  submitLabel: string;
  onSubmit: (values: ProviderFormValues) => Promise<void> | void;
  onCancel: () => void;
  onUniversalPresetSelect?: (preset: UniversalProviderPreset) => void;
  onManageUniversalProviders?: () => void;
  onSubmittingChange?: (isSubmitting: boolean) => void;
  initialData?: ProviderFormInitialData;
  showButtons?: boolean;
  isProxyTakeover?: boolean;
}

export type LocalProxyRequestOverridesBuildResult = ReturnType<
  typeof buildLocalProxyRequestOverrides
>;

/** Managed-account (GitHub Copilot / ChatGPT OAuth) state owned by the shell. */
export interface ManagedAuthState {
  isCopilotAuthenticated: boolean;
  isCodexOauthAuthenticated: boolean;
  selectedGitHubAccountId: string | null;
  setSelectedGitHubAccountId: (id: string | null) => void;
  selectedCodexAccountId: string | null;
  setSelectedCodexAccountId: (id: string | null) => void;
  codexFastMode: boolean;
  setCodexFastMode: (enabled: boolean) => void;
}

/** What a strategy knows about the managed-auth provider type. */
export interface ManagedAuthHints {
  presetProviderType?: string;
  presetRequiresOAuth?: boolean;
  baseUrl?: string;
}

/** Managed-auth identification resolved from hints + initial data. */
export interface ResolvedManagedAuth {
  providerType?: string;
  isCopilotProvider: boolean;
  isCodexOauthProvider: boolean;
  usesOAuth: boolean;
}

/** Everything a strategy's state hook can read from the shell. */
export interface StrategyContext {
  appId: AppId;
  providerId?: string;
  initialData?: ProviderFormInitialData;
  isEditMode: boolean;
  isProxyTakeover: boolean;
  category?: ProviderCategory;
  selectedPresetId: string | null;
  presetEntries: PresetEntry[];
  form: UseFormReturn<ProviderFormData>;
  isDarkMode: boolean;
  setDraftCustomEndpoints: (urls: string[]) => void;
  endpointAutoSelect: boolean;
  setEndpointAutoSelect: (value: boolean) => void;
  managedAuth: ManagedAuthState;
}

/** Context available after the strategy state exists (render / submit). */
export interface StrategyRuntime extends StrategyContext {
  auth: ResolvedManagedAuth;
  t: TFunction;
}

export interface StrategyViewProps<S> {
  state: S;
  ctx: StrategyRuntime;
}

/**
 * Validation result. `error` is a hard error (toast + abort); issues are
 * soft issues the user can override. `leadingIssues` are listed before the
 * shared "name is empty" issue, `issues` after it.
 */
export interface StrategyValidation {
  error?: string;
  leadingIssues?: string[];
  issues?: string[];
}

export interface PresetApplication {
  values: ProviderFormData;
  suggestedDefaults?: OpenClawSuggestedDefaults;
}

export interface PayloadExtras {
  providerKey?: string;
  presetCategory?: ProviderCategory;
}

/** Endpoint helpers shared with `AddProviderDialog`. */
export interface EndpointHelpers {
  /** Endpoint candidates declared by the bundled preset with this id. */
  endpointCandidates?(presetId: string): string[];
  /** Base URLs found in a submitted settings config. */
  configEndpoints?(settingsConfig: Record<string, unknown>): string[];
}

/**
 * Per-app behavior of the provider form (FE-01). The shell owns the shared
 * fields, the preset selector, pricing, soft validation and the payload
 * skeleton; everything app-specific lives behind this interface.
 */
export interface ProviderFormStrategy<S> extends EndpointHelpers {
  kind: "form";
  appId: AppId;
  /** Bundled presets; ids come from `buildPresetIds(appId, presets)`. */
  presets: readonly AnyProviderPreset[];
  /** Presets kept for id stability but not offered in the selector. */
  isPresetHidden?(preset: AnyProviderPreset): boolean;
  /** Category a preset puts the form into. */
  presetCategory(preset: AnyProviderPreset): ProviderCategory | undefined;
  /** `settingsConfig` JSON for a new provider. */
  defaultSettings: string;
  /** Whether the pricing / advanced section is shown. */
  showPricingConfig: boolean;
  useAppState(ctx: StrategyContext): S;
  authHints?(state: S): ManagedAuthHints;
  /** Reset app state when the "custom" preset is chosen. */
  resetToCustom?(state: S, ctx: StrategyContext): void;
  /** Apply a preset to app state; returns the values for `form.reset`. */
  applyPreset(
    preset: AnyProviderPreset,
    state: S,
    ctx: StrategyContext,
    t: TFunction,
  ): PresetApplication;
  /** Local-proxy request overrides (Claude / Codex only). */
  buildRequestOverrides?(
    state: S,
    ctx: StrategyRuntime,
  ): LocalProxyRequestOverridesBuildResult;
  validate?(
    state: S,
    ctx: StrategyRuntime,
    values: ProviderFormData,
  ): StrategyValidation;
  /** Final `settingsConfig`; defaults to the trimmed form value. */
  buildSettingsConfig?(
    state: S,
    ctx: StrategyRuntime,
    values: ProviderFormData,
  ): string;
  /** App-specific meta fields, merged over the shared meta. */
  buildMeta?(
    state: S,
    ctx: StrategyRuntime,
    overrides: LocalProxyRequestOverridesBuildResult,
  ): Partial<ProviderMeta>;
  payloadExtras?(state: S, ctx: StrategyRuntime): PayloadExtras;
  rebaseSuggestedDefaults?(
    defaults: OpenClawSuggestedDefaults,
    providerKey: string,
  ): OpenClawSuggestedDefaults;
  /** Rendered before the name field (provider key inputs). */
  KeyField?: ComponentType<StrategyViewProps<S>>;
  /** App fields and the config editor. */
  Fields: ComponentType<StrategyViewProps<S>>;
}

/** Apps whose provider form is a completely separate component. */
export interface StandaloneProviderFormStrategy extends EndpointHelpers {
  kind: "standalone";
  appId: AppId;
  Form: ComponentType<ProviderFormProps>;
}

export type RegisteredProviderFormStrategy =
  | ProviderFormStrategy<unknown>
  | StandaloneProviderFormStrategy;

/** Erase the state type so strategies can share one registry. */
export function defineStrategy<S>(
  strategy: ProviderFormStrategy<S>,
): ProviderFormStrategy<unknown> {
  return strategy as unknown as ProviderFormStrategy<unknown>;
}
