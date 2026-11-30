import type { AppId } from "@/lib/api";
import type { Provider } from "@/types";
import {
  extractCodexBaseUrl,
  extractCodexExperimentalBearerToken,
} from "@/utils/providerConfigUtils";
import { parseGrokBuildConfig } from "@/utils/grokBuildConfig";

export interface UsageCredentials {
  apiKey: string | undefined;
  baseUrl: string | undefined;
}

type JsonObject = Record<string, unknown>;

const asObject = (value: unknown): JsonObject =>
  value && typeof value === "object" && !Array.isArray(value)
    ? (value as JsonObject)
    : {};

const asString = (value: unknown): string | undefined =>
  typeof value === "string" && value.trim() ? value : undefined;

/** 依次取第一个非空字符串 */
const firstString = (...values: unknown[]): string | undefined => {
  for (const value of values) {
    const s = asString(value);
    if (s) return s;
  }
  return undefined;
};

/**
 * 从供应商的 settingsConfig 中取出用量查询用的 API Key 与 Base URL（REF-23）。
 *
 * 各应用的配置形状不同；回退顺序与后端 `Provider::resolve_usage_credentials`
 * 保持一致，Base URL 去掉末尾斜杠，使 `{{baseUrl}}/path` 不会出现双斜杠。
 */
export function extractCredentials(
  provider: Provider,
  appId: AppId,
): UsageCredentials {
  const config = asObject(provider.settingsConfig);
  const raw = ((): UsageCredentials => {
    switch (appId) {
      case "claude":
      case "claude-desktop": {
        const env = asObject(config.env);
        return {
          apiKey: firstString(
            env.ANTHROPIC_AUTH_TOKEN,
            env.ANTHROPIC_API_KEY,
            env.OPENROUTER_API_KEY,
            env.GOOGLE_API_KEY,
          ),
          baseUrl: asString(env.ANTHROPIC_BASE_URL),
        };
      }
      case "codex": {
        const auth = asObject(config.auth);
        const toml = typeof config.config === "string" ? config.config : "";
        return {
          apiKey:
            asString(auth.OPENAI_API_KEY) ??
            extractCodexExperimentalBearerToken(toml),
          baseUrl: extractCodexBaseUrl(toml),
        };
      }
      case "gemini": {
        const env = asObject(config.env);
        return {
          apiKey: firstString(env.GEMINI_API_KEY, env.GOOGLE_API_KEY),
          baseUrl: asString(env.GOOGLE_GEMINI_BASE_URL),
        };
      }
      case "grokbuild": {
        const grok = parseGrokBuildConfig(
          typeof config.config === "string" ? config.config : undefined,
          provider.name,
        );
        return { apiKey: grok.apiKey, baseUrl: grok.baseUrl };
      }
      case "hermes":
        // settingsConfig 顶层扁平（snake_case，对应 config.yaml）
        return {
          apiKey: asString(config.api_key),
          baseUrl: asString(config.base_url),
        };
      case "openclaw":
        // settingsConfig 顶层扁平（camelCase，对应 openclaw.json）
        return {
          apiKey: asString(config.apiKey),
          baseUrl: asString(config.baseUrl),
        };
      case "opencode": {
        // 凭据嵌在 SDK options.{baseURL, apiKey}
        const options = asObject(config.options);
        return {
          apiKey: asString(options.apiKey),
          baseUrl: asString(options.baseURL),
        };
      }
      default:
        return { apiKey: undefined, baseUrl: undefined };
    }
  })();
  return {
    apiKey: raw.apiKey,
    baseUrl: raw.baseUrl?.replace(/\/+$/, ""),
  };
}
