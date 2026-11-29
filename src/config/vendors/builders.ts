/**
 * Per-app preset builders (CCS-212).
 *
 * Each builder merges a vendor's shared metadata from the registry with the
 * app-specific fields of that vendor's preset, producing exactly the preset
 * shape the app's forms already consume.
 */
import type {
  ProviderPreset,
  TemplateValueConfig,
} from "../claudeProviderPresets";
import type { ClaudeDesktopProviderPreset } from "../claudeDesktopProviderPresets";
import type { CodexProviderPreset } from "../codexProviderPresets";
import type { GeminiProviderPreset } from "../geminiProviderPresets";
import type { HermesProviderPreset } from "../hermesProviderPresets";
import type { OpenClawProviderPreset } from "../openclawProviderPresets";
import type { OpenCodeProviderPreset } from "../opencodeProviderPresets";
import type { VendorMeta } from "./types";

/** App-specific preset fields: everything the vendor does not provide. */
export type AppPresetFields<P> = Omit<P, keyof VendorMeta> &
  Partial<Pick<P, Extract<keyof VendorMeta, keyof P>>>;

function buildPreset<P>(vendor: VendorMeta, fields: AppPresetFields<P>): P {
  // The spread of the shared metadata and the app-specific fields is a
  // complete P by construction of AppPresetFields; TypeScript cannot prove
  // that for a generic P.
  return { ...vendor, ...fields } as P;
}

export const buildClaudePreset = (
  vendor: VendorMeta,
  fields: AppPresetFields<ProviderPreset>,
) => buildPreset<ProviderPreset>(vendor, fields);

export const buildClaudeDesktopPreset = (
  vendor: VendorMeta,
  fields: AppPresetFields<ClaudeDesktopProviderPreset>,
) => buildPreset<ClaudeDesktopProviderPreset>(vendor, fields);

export const buildCodexPreset = (
  vendor: VendorMeta,
  fields: AppPresetFields<CodexProviderPreset>,
) => buildPreset<CodexProviderPreset>(vendor, fields);

export const buildGeminiPreset = (
  vendor: VendorMeta,
  fields: AppPresetFields<GeminiProviderPreset>,
) => buildPreset<GeminiProviderPreset>(vendor, fields);

export const buildHermesPreset = (
  vendor: VendorMeta,
  fields: AppPresetFields<HermesProviderPreset>,
) => buildPreset<HermesProviderPreset>(vendor, fields);

export const buildOpenClawPreset = (
  vendor: VendorMeta,
  fields: AppPresetFields<OpenClawProviderPreset>,
) => buildPreset<OpenClawProviderPreset>(vendor, fields);

export const buildOpenCodePreset = (
  vendor: VendorMeta,
  fields: AppPresetFields<OpenCodeProviderPreset>,
) => buildPreset<OpenCodeProviderPreset>(vendor, fields);

/**
 * The common `templateValues` block: a single API key field. Returns a fresh
 * object on every call so presets never share mutable state.
 */
export function apiKeyTemplateValues(
  placeholder = "",
): Record<string, TemplateValueConfig> {
  return {
    apiKey: {
      label: "API Key",
      placeholder,
      editorValue: "",
    },
  };
}

/**
 * The most common Claude Code `settingsConfig`: a base URL plus an empty
 * auth token. Returns a fresh object on every call.
 */
export function anthropicEnv(baseUrl: string): {
  env: { ANTHROPIC_BASE_URL: string; ANTHROPIC_AUTH_TOKEN: string };
} {
  return {
    env: {
      ANTHROPIC_BASE_URL: baseUrl,
      ANTHROPIC_AUTH_TOKEN: "",
    },
  };
}
