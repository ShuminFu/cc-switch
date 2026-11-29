import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import { GEMINI_DEFAULT_CONFIG } from "../helpers/opencodeFormUtils";
import type { AppFormAdapter } from "./types";

export interface GeminiFormState {
  /** `.env`-style text (KEY=value per line). */
  env: string;
  /** settings.json text (may be empty). */
  config: string;
  baseUrl: string;
  apiKey: string;
}

/** Parse `.env`-style text; blank lines and `#` comments are ignored. */
export function parseEnvString(envString: string): Record<string, string> {
  const env: Record<string, string> = {};
  for (const line of envString.split("\n")) {
    const trimmed = line.trim();
    if (!trimmed || trimmed.startsWith("#")) continue;
    const equalIndex = trimmed.indexOf("=");
    if (equalIndex > 0) {
      const key = trimmed.substring(0, equalIndex).trim();
      const value = trimmed.substring(equalIndex + 1).trim();
      env[key] = value;
    }
  }
  return env;
}

export const geminiFormAdapter = {
  appId: "gemini" as const,
  defaultConfig: GEMINI_DEFAULT_CONFIG,
  presetEntries: () =>
    geminiProviderPresets.map((preset, index) => ({
      id: `gemini-${index}`,
      preset,
    })),
  validate: (state: GeminiFormState) => {
    const issues: string[] = [];
    if (!state.baseUrl.trim()) issues.push("providerForm.endpointRequired");
    if (!state.apiKey.trim()) issues.push("providerForm.apiKeyRequired");
    return issues;
  },
  toSettingsConfig: (state: GeminiFormState, fallback: string) => {
    try {
      const env = parseEnvString(state.env);
      const config = state.config.trim() ? JSON.parse(state.config) : {};
      return JSON.stringify({ env, config });
    } catch {
      return fallback;
    }
  },
} satisfies AppFormAdapter<GeminiFormState>;
