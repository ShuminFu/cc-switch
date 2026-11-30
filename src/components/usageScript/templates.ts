import type { Provider } from "@/types";
import type { AppId } from "@/lib/api";
import { asRecord } from "@/types/json";
import { TEMPLATE_TYPES } from "@/config/constants";
import {
  extractCodexBaseUrl,
  extractCodexExperimentalBearerToken,
} from "@/utils/providerConfigUtils";
import { parseGrokBuildConfig } from "@/utils/grokBuildConfig";

/**
 * 火山引擎账号级 AccessKey 的密钥管理页（IAM）。
 * 用量查询走控制面 OpenAPI，需要 AK/SK 签名，与推理 API Key 是两套凭据，
 * 直接给用户一个可点击的直达地址，省得在控制台里翻菜单。
 */
export const VOLCENGINE_KEY_CONSOLE_URL =
  "https://console.volcengine.com/iam/keymanage";
// 智谱团队套餐用量页（组织 ID / 项目 ID 在此页 URL 或管理后台可见）
export const ZHIPU_TEAM_USAGE_URL =
  "https://bigmodel.cn/coding-plan/team/usage-stats";

// 生成预设模板的函数（支持国际化）
export const generatePresetTemplates = (
  t: (key: string) => string,
): Record<string, string> => ({
  [TEMPLATE_TYPES.CUSTOM]: `({
  request: {
    url: "",
    method: "GET",
    headers: {}
  },
  extractor: function(response) {
    return {
      remaining: 0,
      unit: "USD"
    };
  }
})`,

  [TEMPLATE_TYPES.GENERAL]: `({
  request: {
    url: "{{baseUrl}}/user/balance",
    method: "GET",
    headers: {
      "Authorization": "Bearer {{apiKey}}",
      "User-Agent": "cc-switch/1.0"
    }
  },
  extractor: function(response) {
    return {
      isValid: response.is_active || true,
      remaining: response.balance,
      unit: "USD"
    };
  }
})`,

  [TEMPLATE_TYPES.NEW_API]: `({
  request: {
    url: "{{baseUrl}}/api/user/self",
    method: "GET",
    headers: {
      "Content-Type": "application/json",
      "Authorization": "Bearer {{accessToken}}",
      "User-Agent": "cc-switch/1.0",
      "New-Api-User": "{{userId}}"
    },
  },
  extractor: function (response) {
    if (response.success && response.data) {
      return {
        planName: response.data.group || "${t("usageScript.defaultPlan")}",
        remaining: response.data.quota / 500000,
        used: response.data.used_quota / 500000,
        total: (response.data.quota + response.data.used_quota) / 500000,
        unit: "USD",
      };
    }
    return {
      isValid: false,
      invalidMessage: response.message || "${t("usageScript.queryFailedMessage")}"
    };
  },
})`,

  // GitHub Copilot 模板不需要脚本，使用专用 API
  [TEMPLATE_TYPES.GITHUB_COPILOT]: "",

  // Coding Plan 模板不需要脚本，使用专用 Rust 查询
  [TEMPLATE_TYPES.TOKEN_PLAN]: "",

  // 官方余额查询模板不需要脚本，使用专用 Rust 查询
  [TEMPLATE_TYPES.BALANCE]: "",

  // 官方订阅额度查询不需要脚本，使用 CLI/OAuth 凭据调用官方 API
  [TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION]: "",
});

// 模板名称国际化键映射
export const TEMPLATE_NAME_KEYS: Record<string, string> = {
  [TEMPLATE_TYPES.CUSTOM]: "usageScript.templateCustom",
  [TEMPLATE_TYPES.GENERAL]: "usageScript.templateGeneral",
  [TEMPLATE_TYPES.NEW_API]: "usageScript.templateNewAPI",
  [TEMPLATE_TYPES.GITHUB_COPILOT]: "usageScript.templateCopilot",
  [TEMPLATE_TYPES.TOKEN_PLAN]: "usageScript.templateTokenPlan",
  [TEMPLATE_TYPES.BALANCE]: "usageScript.templateBalance",
  [TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION]:
    "usageScript.templateOfficialSubscription",
};

/** 官方余额查询供应商检测 */
export const BALANCE_PROVIDERS = [
  { id: "deepseek", label: "DeepSeek", pattern: /api\.deepseek\.com/i },
  { id: "stepfun", label: "StepFun", pattern: /api\.stepfun\.(ai|com)/i },
  {
    id: "siliconflow",
    label: "SiliconFlow",
    pattern: /api\.siliconflow\.(cn|com)/i,
  },
  { id: "openrouter", label: "OpenRouter", pattern: /openrouter\.ai/i },
  { id: "novita", label: "Novita AI", pattern: /api\.novita\.ai/i },
] as const;

/** 根据 Base URL 自动检测余额查询供应商 */
export function detectBalanceProvider(baseUrl: string | undefined): boolean {
  if (!baseUrl) return false;
  return BALANCE_PROVIDERS.some((bp) => bp.pattern.test(baseUrl));
}

export function isOfficialSubscriptionProvider(
  provider: Provider,
  appId: AppId,
) {
  if (!["claude", "codex", "gemini"].includes(appId)) return false;
  if (provider.category === "official") return true;

  const config = provider.settingsConfig;
  const env = asRecord(config?.env);
  if (appId === "claude") {
    const baseUrl = env?.ANTHROPIC_BASE_URL;
    return !baseUrl || (typeof baseUrl === "string" && baseUrl.trim() === "");
  }
  if (appId === "codex") {
    const apiKey = asRecord(config?.auth)?.OPENAI_API_KEY;
    const bearerToken =
      typeof config?.config === "string"
        ? extractCodexExperimentalBearerToken(config.config)
        : undefined;
    return (
      !bearerToken &&
      (!apiKey || (typeof apiKey === "string" && apiKey.trim() === ""))
    );
  }
  if (appId === "gemini") {
    const apiKey = env?.GEMINI_API_KEY;
    const baseUrl = env?.GOOGLE_GEMINI_BASE_URL;
    return (
      (!apiKey || (typeof apiKey === "string" && apiKey.trim() === "")) &&
      (!baseUrl || (typeof baseUrl === "string" && baseUrl.trim() === ""))
    );
  }
  return false;
}

export const NATIVE_USAGE_TEMPLATES = new Set<string>([
  TEMPLATE_TYPES.GITHUB_COPILOT,
  TEMPLATE_TYPES.TOKEN_PLAN,
  TEMPLATE_TYPES.BALANCE,
  TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION,
]);

export interface ProviderCredentials {
  apiKey: string | undefined;
  baseUrl: string | undefined;
}

/** Values read from settings JSON are only trusted to be strings by convention. */
type LooseStringMap = Record<string, string | undefined>;

const looseMap = (value: unknown): LooseStringMap =>
  (asRecord(value) ?? {}) as LooseStringMap;

const readRawProviderCredentials = (
  provider: Provider,
  appId: AppId,
): ProviderCredentials => {
  try {
    const config = provider.settingsConfig;
    if (!config) return { apiKey: undefined, baseUrl: undefined };
    const flat = config as LooseStringMap;

    // 处理不同应用的配置格式
    if (appId === "claude" || appId === "claude-desktop") {
      // Claude / Claude Desktop: { env: { ANTHROPIC_AUTH_TOKEN | ANTHROPIC_API_KEY, ANTHROPIC_BASE_URL } }
      // Key fallbacks mirror the backend resolver (Provider::resolve_usage_credentials).
      const env = looseMap(config.env);
      return {
        apiKey:
          env.ANTHROPIC_AUTH_TOKEN ||
          env.ANTHROPIC_API_KEY ||
          env.OPENROUTER_API_KEY ||
          env.GOOGLE_API_KEY,
        baseUrl: env.ANTHROPIC_BASE_URL,
      };
    } else if (appId === "codex") {
      // Codex: { auth: { OPENAI_API_KEY }, config: TOML string with base_url }
      const auth = looseMap(config.auth);
      const configToml = flat.config || "";
      const apiKey =
        typeof auth.OPENAI_API_KEY === "string" && auth.OPENAI_API_KEY.trim()
          ? auth.OPENAI_API_KEY
          : extractCodexExperimentalBearerToken(configToml);
      return {
        apiKey,
        baseUrl: extractCodexBaseUrl(configToml),
      };
    } else if (appId === "gemini") {
      // Gemini: { env: { GEMINI_API_KEY, GOOGLE_GEMINI_BASE_URL } }
      // Key fallback mirrors the backend resolver (Provider::resolve_usage_credentials).
      const env = looseMap(config.env);
      return {
        apiKey: env.GEMINI_API_KEY || env.GOOGLE_API_KEY,
        baseUrl: env.GOOGLE_GEMINI_BASE_URL,
      };
    } else if (appId === "grokbuild") {
      const grokConfig = parseGrokBuildConfig(flat.config, provider.name);
      return {
        apiKey: grokConfig.apiKey,
        baseUrl: grokConfig.baseUrl,
      };
    } else if (appId === "hermes") {
      // Hermes: settingsConfig 顶层扁平（snake_case，对应 config.yaml）
      return {
        apiKey: flat.api_key,
        baseUrl: flat.base_url,
      };
    } else if (appId === "openclaw") {
      // OpenClaw: settingsConfig 顶层扁平（camelCase，对应 openclaw.json）
      return {
        apiKey: flat.apiKey,
        baseUrl: flat.baseUrl,
      };
    } else if (appId === "opencode") {
      // OpenCode (OMO): 凭据嵌在 options.{baseURL, apiKey}（SDK options 对象）
      const options = looseMap(config.options);
      return {
        apiKey: options.apiKey,
        baseUrl: options.baseURL,
      };
    }
    return { apiKey: undefined, baseUrl: undefined };
  } catch (error) {
    console.error("Failed to extract provider credentials:", error);
    return { apiKey: undefined, baseUrl: undefined };
  }
};

/** 从 provider 的 settingsConfig 中提取 API Key 和 Base URL */
export const getProviderCredentials = (
  provider: Provider,
  appId: AppId,
): ProviderCredentials => {
  const raw = readRawProviderCredentials(provider, appId);
  // Trim the trailing slash to mirror the backend resolver
  // (Provider::resolve_usage_credentials), so `{{baseUrl}}/path` never
  // produces a double slash regardless of which path runs the query.
  const baseUrl =
    typeof raw.baseUrl === "string"
      ? raw.baseUrl.replace(/\/+$/, "")
      : raw.baseUrl;
  return { apiKey: raw.apiKey, baseUrl };
};
