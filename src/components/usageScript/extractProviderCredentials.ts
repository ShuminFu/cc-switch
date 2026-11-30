import type { AppId } from "@/lib/api";
import type { Provider } from "@/types";
import type { CodexTomlFields } from "@/lib/api/codexToml";
import { parseGrokBuildConfig } from "@/utils/grokBuildConfig";
import { asRecord, asString } from "@/utils/typeGuards";
import { logger } from "@/lib/log";

export interface ProviderCredentials {
  apiKey: string | undefined;
  baseUrl: string | undefined;
}

type SettingsConfig = Record<string, unknown>;
type Extractor = (
  config: SettingsConfig,
  provider: Provider,
  codexFields: CodexTomlFields | undefined,
) => ProviderCredentials;

// Claude / Claude Desktop: { env: { ANTHROPIC_AUTH_TOKEN | ANTHROPIC_API_KEY, ANTHROPIC_BASE_URL } }
// Key fallbacks mirror the backend resolver (Provider::resolve_usage_credentials).
const fromAnthropicEnv: Extractor = (config) => {
  const env = asRecord(config.env);
  return {
    apiKey:
      asString(env.ANTHROPIC_AUTH_TOKEN) ||
      asString(env.ANTHROPIC_API_KEY) ||
      asString(env.OPENROUTER_API_KEY) ||
      asString(env.GOOGLE_API_KEY),
    baseUrl: asString(env.ANTHROPIC_BASE_URL),
  };
};

/** REF-16: one typed credential extractor per app (was an if-chain over `any`). */
const EXTRACTORS: Partial<Record<AppId, Extractor>> = {
  claude: fromAnthropicEnv,
  "claude-desktop": fromAnthropicEnv,
  // Codex: { auth: { OPENAI_API_KEY }, config: TOML string with base_url }
  // (the TOML fields are read by the backend and passed in, REF-17)
  codex: (config, _provider, codexFields) => {
    const auth = asRecord(config.auth);
    const apiKey =
      typeof auth.OPENAI_API_KEY === "string" && auth.OPENAI_API_KEY.trim()
        ? auth.OPENAI_API_KEY
        : (codexFields?.experimentalBearerToken ?? undefined);
    return { apiKey, baseUrl: codexFields?.baseUrl ?? undefined };
  },
  // Gemini: { env: { GEMINI_API_KEY, GOOGLE_GEMINI_BASE_URL } }
  gemini: (config) => {
    const env = asRecord(config.env);
    return {
      apiKey: asString(env.GEMINI_API_KEY) || asString(env.GOOGLE_API_KEY),
      baseUrl: asString(env.GOOGLE_GEMINI_BASE_URL),
    };
  },
  grokbuild: (config, provider) => {
    const grok = parseGrokBuildConfig(asString(config.config), provider.name);
    return { apiKey: grok.apiKey, baseUrl: grok.baseUrl };
  },
  // Hermes: settingsConfig 顶层扁平（snake_case，对应 config.yaml）
  hermes: (config) => ({
    apiKey: asString(config.api_key),
    baseUrl: asString(config.base_url),
  }),
  // OpenClaw: settingsConfig 顶层扁平（camelCase，对应 openclaw.json）
  openclaw: (config) => ({
    apiKey: asString(config.apiKey),
    baseUrl: asString(config.baseUrl),
  }),
  // OpenCode (OMO): 凭据嵌在 options.{baseURL, apiKey}（SDK options 对象）
  opencode: (config) => {
    const options = asRecord(config.options);
    return {
      apiKey: asString(options.apiKey),
      baseUrl: asString(options.baseURL),
    };
  },
};

/**
 * The API key and base URL a provider's usage query runs with. The trailing
 * slash is trimmed to mirror the backend resolver
 * (Provider::resolve_usage_credentials), so `{{baseUrl}}/path` never produces
 * a double slash regardless of which path runs the query.
 */
export function extractProviderCredentials(
  appId: AppId,
  provider: Provider,
  /** Codex: the provider's config.toml fields (`useCodexTomlFields`). */
  codexFields?: CodexTomlFields,
): ProviderCredentials {
  const config = provider.settingsConfig as SettingsConfig | undefined;
  const extractor = EXTRACTORS[appId];
  if (!config || !extractor) return { apiKey: undefined, baseUrl: undefined };
  try {
    const raw = extractor(config, provider, codexFields);
    return {
      apiKey: raw.apiKey,
      baseUrl:
        typeof raw.baseUrl === "string"
          ? raw.baseUrl.replace(/\/+$/, "")
          : raw.baseUrl,
    };
  } catch (error) {
    logger.error("Failed to extract provider credentials:", error);
    return { apiKey: undefined, baseUrl: undefined };
  }
}
