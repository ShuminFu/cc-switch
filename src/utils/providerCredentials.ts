import type { AppId } from "@/lib/api";
import type { Provider } from "@/types";
import { parseGrokBuildConfig } from "@/utils/grokBuildConfig";
import {
  extractCodexBaseUrl,
  extractCodexExperimentalBearerToken,
} from "@/utils/providerConfigUtils";
import { getObject, getString } from "@/utils/objectPath";

export interface ProviderCredentials {
  apiKey: string | undefined;
  baseUrl: string | undefined;
}

/**
 * Per-app API key / base URL extraction from a provider's settingsConfig
 * (moved out of UsageScriptModal, CCS-213/CCS-214). Key fallbacks mirror the
 * backend resolver (Provider::resolve_usage_credentials).
 */
export function extractProviderCredentials(
  provider: Pick<Provider, "settingsConfig" | "name">,
  appId: AppId,
): ProviderCredentials {
  const config = provider.settingsConfig;
  if (!config) return { apiKey: undefined, baseUrl: undefined };

  switch (appId) {
    case "claude":
    case "claude-desktop": {
      // { env: { ANTHROPIC_AUTH_TOKEN | ANTHROPIC_API_KEY, ANTHROPIC_BASE_URL } }
      const env = getObject(config, "env");
      return {
        apiKey:
          getString(env, "ANTHROPIC_AUTH_TOKEN") ||
          getString(env, "ANTHROPIC_API_KEY") ||
          getString(env, "OPENROUTER_API_KEY") ||
          getString(env, "GOOGLE_API_KEY"),
        baseUrl: getString(env, "ANTHROPIC_BASE_URL"),
      };
    }
    case "codex": {
      // { auth: { OPENAI_API_KEY }, config: TOML string with base_url }
      const authKey = getString(config, "auth", "OPENAI_API_KEY");
      const configToml = getString(config, "config") || "";
      return {
        apiKey: authKey?.trim()
          ? authKey
          : extractCodexExperimentalBearerToken(configToml),
        baseUrl: extractCodexBaseUrl(configToml),
      };
    }
    case "gemini": {
      // { env: { GEMINI_API_KEY, GOOGLE_GEMINI_BASE_URL } }
      const env = getObject(config, "env");
      return {
        apiKey:
          getString(env, "GEMINI_API_KEY") || getString(env, "GOOGLE_API_KEY"),
        baseUrl: getString(env, "GOOGLE_GEMINI_BASE_URL"),
      };
    }
    case "grokbuild": {
      const grokConfig = parseGrokBuildConfig(
        getString(config, "config"),
        provider.name,
      );
      return { apiKey: grokConfig.apiKey, baseUrl: grokConfig.baseUrl };
    }
    case "hermes":
      // flat snake_case (config.yaml)
      return {
        apiKey: getString(config, "api_key"),
        baseUrl: getString(config, "base_url"),
      };
    case "openclaw":
      // flat camelCase (openclaw.json)
      return {
        apiKey: getString(config, "apiKey"),
        baseUrl: getString(config, "baseUrl"),
      };
    case "opencode":
      // SDK options object
      return {
        apiKey: getString(config, "options", "apiKey"),
        baseUrl: getString(config, "options", "baseURL"),
      };
    default:
      return { apiKey: undefined, baseUrl: undefined };
  }
}

const isBlank = (value: string | undefined) => !value || value.trim() === "";

/**
 * Whether a provider talks to the vendor's official API with the CLI's own
 * login (no custom base URL / API key). Claude: no ANTHROPIC_BASE_URL;
 * Codex: no OPENAI_API_KEY and no bearer token (built-in OAuth); Gemini: no
 * GEMINI_API_KEY and no GOOGLE_GEMINI_BASE_URL (Google OAuth).
 */
export function isOfficialProvider(
  provider: Pick<Provider, "settingsConfig" | "category">,
  appId: AppId,
): boolean {
  if (provider.category === "official") return true;
  const config: unknown = provider.settingsConfig;
  if (appId === "claude") {
    return isBlank(getString(config, "env", "ANTHROPIC_BASE_URL"));
  }
  if (appId === "codex") {
    const configToml = getString(config, "config");
    const bearerToken =
      configToml !== undefined
        ? extractCodexExperimentalBearerToken(configToml)
        : undefined;
    return !bearerToken && isBlank(getString(config, "auth", "OPENAI_API_KEY"));
  }
  if (appId === "gemini") {
    return (
      isBlank(getString(config, "env", "GEMINI_API_KEY")) &&
      isBlank(getString(config, "env", "GOOGLE_GEMINI_BASE_URL"))
    );
  }
  return false;
}
