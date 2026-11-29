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

function buildPreset<P>(
  { baseUrl: _baseUrl, ...vendor }: VendorMeta,
  fields: AppPresetFields<P>,
): P {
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
 * A vendor's root base URL, or its OpenAI-compatible `/v1` endpoint, as the
 * default base URL of an app template.
 */
export function vendorBaseUrl(vendor: VendorMeta, openAi = false): string {
  if (vendor.baseUrl === undefined) {
    throw new Error(`Preset vendor ${vendor.name} has no base URL`);
  }
  return openAi ? `${vendor.baseUrl}/v1` : vendor.baseUrl;
}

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
 * `templateValues` with an editable base URL (prefilled with `baseUrl`,
 * stored under `key`) followed by the API key field. Returns a fresh object
 * on every call.
 */
export function baseUrlTemplateValues(
  baseUrl: string,
  apiKeyPlaceholder = "",
  key = "baseUrl",
): Record<string, TemplateValueConfig> {
  return {
    [key]: {
      label: "Base URL",
      placeholder: baseUrl,
      defaultValue: baseUrl,
      editorValue: "",
    },
    ...apiKeyTemplateValues(apiKeyPlaceholder),
  };
}
