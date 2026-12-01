import type { TFunction } from "i18next";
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
} from "@/types";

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

/**
 * The form-owned state setters a preset (or the "custom" choice) may reset.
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

/**
 * Per-app behaviour of ProviderForm (REF-19). ProviderForm looks the adapter up
 * by app id instead of branching on `appId === "…"`.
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
  /**
   * Resets the app's own field state for the chosen preset and returns the
   * values the shared react-hook-form fields are reset to.
   */
  applyPreset: (
    entry: PresetEntry,
    ctx: PresetApplyContext,
  ) => ProviderFormData;
  /** Resets the app's own field state when "custom" is chosen. */
  resetForCustom?: (ctx: PresetApplyContext) => void;
}
