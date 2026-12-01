import type { ReactNode } from "react";
import type { TFunction } from "i18next";
import type { UseFormReturn } from "react-hook-form";
import type { ProviderPreset } from "@/config/claudeProviderPresets";
import type { CodexProviderPreset } from "@/config/codexProviderPresets";
import type { GeminiProviderPreset } from "@/config/geminiProviderPresets";
import type { OpenCodeProviderPreset } from "@/config/opencodeProviderPresets";
import type {
  OpenClawProviderPreset,
  OpenClawSuggestedDefaults,
} from "@/config/openclawProviderPresets";
import type {
  HermesProviderPreset,
  HermesProviderSettingsConfig,
} from "@/config/hermesProviderPresets";
import type { ProviderFormData } from "@/lib/schemas/provider";
import type {
  ClaudeApiFormat,
  ClaudeApiKeyField,
  CodexApiFormat,
  CodexChatReasoning,
  OpenClawProviderConfig,
  OpenCodeProviderConfig,
  PromptCacheRoutingMode,
  ProviderCategory,
  ProviderMeta,
} from "@/types";
import type { AppMetaInput } from "../helpers/buildProviderMeta";
import type { AppSubmitChecks } from "../helpers/validateProviderSubmit";
import type { SettingsConfigSource } from "./submitPayload";

/** Apps edited by the full ProviderForm (Claude Desktop / Grok Build have their own forms). */
export type FullFormAppId =
  | "claude"
  | "codex"
  | "gemini"
  | "opencode"
  | "openclaw"
  | "hermes";

export type AnyProviderPreset =
  | ProviderPreset
  | CodexProviderPreset
  | GeminiProviderPreset
  | OpenCodeProviderPreset
  | OpenClawProviderPreset
  | HermesProviderPreset;

/** One selectable preset; `id` is `<app>-<index>` and is what the selector reports. */
export type PresetEntry = {
  id: string;
  preset: AnyProviderPreset;
};

export type ActivePreset = {
  id: string;
  category?: ProviderCategory;
  isPartner?: boolean;
  partnerPromotionKey?: string;
  suggestedDefaults?: OpenClawSuggestedDefaults;
};

/** The existing provider being edited (absent when adding one). */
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

/** API-key link shown next to the key input for the selected preset. */
export interface ApiKeyLinkInfo {
  shouldShowApiKeyLink: boolean;
  websiteUrl: string;
  isPartner: boolean;
  partnerPromotionKey?: string;
}

/**
 * Form state shared by several apps' field sections; owned by ProviderForm
 * because it is reset with the provider and saved into the shared meta.
 */
export interface SharedFieldState {
  endpointAutoSelect: boolean;
  setEndpointAutoSelect: (value: boolean) => void;
  /** Custom endpoints picked in the speed-test dialog before the provider exists. */
  setDraftCustomEndpoints: (urls: string[]) => void;
  isFullUrl: boolean;
  setIsFullUrl: (value: boolean) => void;
  customUserAgent: string;
  setCustomUserAgent: (value: string) => void;
  localProxyHeadersOverride: string;
  setLocalProxyHeadersOverride: (value: string) => void;
  localProxyBodyOverride: string;
  setLocalProxyBodyOverride: (value: string) => void;
  /** Managed-account choices (Copilot / ChatGPT) and their login state. */
  managedAuth: {
    isCopilotAuthenticated: boolean;
    isCodexOauthAuthenticated: boolean;
    githubAccountId: string | null;
    setGithubAccountId: (id: string | null) => void;
    codexAccountId: string | null;
    setCodexAccountId: (id: string | null) => void;
    codexFastMode: boolean;
    setCodexFastMode: (value: boolean) => void;
  };
}

/** What ProviderForm hands to the current app's `useAppState` hook. */
export interface AppStateContext {
  t: TFunction;
  form: UseFormReturn<ProviderFormData>;
  /** Writes the JSON editor text (stable across renders). */
  setSettingsConfig: (config: string) => void;
  providerId?: string;
  initialData?: ProviderFormInitialData;
  isEditMode: boolean;
  isProxyTakeover: boolean;
  isDarkMode: boolean;
  category: ProviderCategory | undefined;
  selectedPresetId: string | null;
  presetEntries: PresetEntry[];
  apiKeyLink: ApiKeyLinkInfo;
  /** The settingsConfig validation message, rendered under the config editor. */
  settingsConfigErrorField: ReactNode;
  setActivePreset: (preset: ActivePreset) => void;
  shared: SharedFieldState;
}

/** The current app's contribution to the submitted provider. */
export interface AppSubmit {
  checks: AppSubmitChecks;
  /** Inputs of the Copilot / Codex OAuth detection besides the existing meta. */
  managedAuth: { presetProviderType: string | undefined; baseUrl: string };
  settingsConfig: SettingsConfigSource;
  /** Provider key of additive apps; undefined leaves the form value. */
  providerKey?: () => string | undefined;
  /** presetCategory when no preset sets one (OpenCode OMO). */
  presetCategory?: ProviderCategory;
  meta: AppMetaInput;
  /** Aligns a preset's suggested model refs with the submitted provider key (OpenClaw). */
  rebaseSuggestedDefaults?: (
    defaults: OpenClawSuggestedDefaults,
    providerKey: string,
  ) => OpenClawSuggestedDefaults;
}

/** What the current app's `useAppState` hook returns to ProviderForm. */
export interface AppFormState {
  /** App-specific field section. */
  fields: ReactNode;
  /** Config editor (JSON / TOML / env). */
  configEditor: ReactNode;
  /** Provider-key input rendered before the name (additive apps). */
  keyField?: ReactNode;
  /** OpenCode OMO: no model routing, pricing or budget sections. */
  hidesSharedSections?: boolean;
  /**
   * Resets the app's own field state for the chosen preset and returns the
   * values the shared react-hook-form fields are reset to.
   */
  applyPreset: (entry: PresetEntry) => ProviderFormData;
  /** Resets the app's own field state when "custom" is chosen. */
  resetForCustom?: () => void;
  /** Read at submit time. */
  submit: () => AppSubmit;
}

/**
 * Per-app behaviour of ProviderForm (REF-19). ProviderForm looks the adapter up
 * by app id instead of branching on `appId === "…"`; it is remounted per app,
 * so each adapter's `useAppState` may call its own hooks.
 */
export interface ProviderFormAdapter {
  /** Static per-app capabilities of the form; absent means "no". */
  capabilities: {
    /** Base URL may be a full endpoint (meta.isFullUrl). */
    fullUrl?: boolean;
    /** Model routing rules (PRX-F1): requests are rewritten by the local proxy. */
    modelRouting?: boolean;
    /** Local proxy request header/body overrides (non-official providers only). */
    localProxyOverrides?: boolean;
    /** Pricing / budget section (ProviderAdvancedConfig). */
    advancedConfig?: boolean;
  };
  /** Preset entries offered by the selector, in display order. */
  presetEntries: () => PresetEntry[];
  /** The app's own form state, fields and submit contribution. */
  useAppState?: (ctx: AppStateContext) => AppFormState;
  /** LEGACY (REF-19 migration) */
  applyPreset?: (
    entry: PresetEntry,
    ctx: PresetApplyContext,
  ) => ProviderFormData;
  /** LEGACY (REF-19 migration) */
  resetForCustom?: (ctx: PresetApplyContext) => void;
}
/**
 * LEGACY (REF-19 migration): the form-owned state setters a preset (or the "custom" choice) may reset.
 * ProviderForm builds this once per render; each adapter touches only its own
 * app's setters.
 */
export interface PresetApplyContext {
  t: TFunction;
  claude: {
    setApiFormat: (format: ClaudeApiFormat) => void;
    setApiKeyField: (field: ClaudeApiKeyField) => void;
    setIsFullUrl: (value: boolean) => void;
  };
  codex: {
    resetConfig: (
      auth: Record<string, unknown>,
      config: string,
      catalog?: NonNullable<CodexProviderPreset["modelCatalog"]>,
    ) => void;
    setChatReasoning: (value: CodexChatReasoning) => void;
    setPromptCacheRouting: (value: PromptCacheRoutingMode) => void;
    setApiFormat: (format: CodexApiFormat) => void;
  };
  gemini: {
    resetConfig: (
      env: Record<string, unknown>,
      config: Record<string, unknown>,
    ) => void;
  };
  opencode: {
    resetState: (config?: OpenCodeProviderConfig) => void;
    resetOmoDraft: () => void;
  };
  openclaw: {
    resetState: (config?: OpenClawProviderConfig) => void;
    setActivePreset: (preset: ActivePreset) => void;
  };
  hermes: {
    resetState: (config?: Partial<HermesProviderSettingsConfig>) => void;
  };
}
