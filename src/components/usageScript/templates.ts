import { createUsageScript, type Provider, type UsageScript } from "@/types";
import type { AppId } from "@/lib/api";
import { PROVIDER_TYPES, TEMPLATE_TYPES } from "@/config/constants";
import { detectCodingPlanProvider } from "@/config/codingPlanProviders";
import { isOfficialProvider } from "@/utils/providerCredentials";

/**
 * Volcengine account-level AccessKey console (IAM). Usage goes through the
 * control-plane OpenAPI signed with AK/SK, a different credential from the
 * inference API key.
 */
export const VOLCENGINE_KEY_CONSOLE_URL =
  "https://console.volcengine.com/iam/keymanage";
/** Zhipu team plan usage page (organization / project IDs are shown there). */
export const ZHIPU_TEAM_USAGE_URL =
  "https://bigmodel.cn/coding-plan/team/usage-stats";

export type UsageTemplateType = NonNullable<UsageScript["templateType"]>;

/** Preset scripts by template (localized). Native templates have no script. */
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

  // GitHub Copilot: dedicated API, no script.
  [TEMPLATE_TYPES.GITHUB_COPILOT]: "",
  // Coding plans: native Rust query, no script.
  [TEMPLATE_TYPES.TOKEN_PLAN]: "",
  // Official balance: native Rust query, no script.
  [TEMPLATE_TYPES.BALANCE]: "",
  // Official subscription quota: CLI/OAuth credentials, no script.
  [TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION]: "",
});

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

/** Providers with an official balance endpoint, detected by base URL. */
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

export function detectBalanceProvider(baseUrl: string | undefined): boolean {
  if (!baseUrl) return false;
  return BALANCE_PROVIDERS.some((bp) => bp.pattern.test(baseUrl));
}

export function isOfficialSubscriptionProvider(
  provider: Provider,
  appId: AppId,
) {
  if (!["claude", "codex", "gemini"].includes(appId)) return false;
  return isOfficialProvider(provider, appId);
}

/** Templates answered by a dedicated backend query instead of a script. */
export const NATIVE_USAGE_TEMPLATES = new Set<string>([
  TEMPLATE_TYPES.GITHUB_COPILOT,
  TEMPLATE_TYPES.TOKEN_PLAN,
  TEMPLATE_TYPES.BALANCE,
  TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION,
]);

export const isNativeTemplate = (template: string | null) =>
  NATIVE_USAGE_TEMPLATES.has(template || "");

/** Script the editor starts with for this provider. */
export function initialUsageScript(
  provider: Provider,
  baseUrl: string | undefined,
  isOfficialSubscription: boolean,
  presets: Record<string, string>,
): UsageScript {
  const savedScript = provider.meta?.usage_script;
  if (savedScript) {
    const normalizedScript = createUsageScript(savedScript);
    if (
      isOfficialSubscription &&
      normalizedScript.templateType !== TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION
    ) {
      return createUsageScript();
    }
    // Saved coding-plan script without a plan provider: detect one.
    if (
      normalizedScript.templateType === TEMPLATE_TYPES.TOKEN_PLAN &&
      !normalizedScript.codingPlanProvider
    ) {
      return {
        ...normalizedScript,
        codingPlanProvider: detectCodingPlanProvider(baseUrl) || "kimi",
      };
    }
    return normalizedScript;
  }

  const autoDetected = detectCodingPlanProvider(baseUrl);
  if (autoDetected) {
    return createUsageScript({ codingPlanProvider: autoDetected });
  }
  if (detectBalanceProvider(baseUrl) || isOfficialSubscription) {
    return createUsageScript();
  }
  return createUsageScript({ code: presets[TEMPLATE_TYPES.GENERAL] });
}

/** Template selected when the editor opens. */
export function initialTemplate(
  provider: Provider,
  baseUrl: string | undefined,
  isOfficialSubscription: boolean,
): string {
  const existingScript = provider.meta?.usage_script;
  // Copilot providers default to the Copilot template.
  if (provider.meta?.providerType === PROVIDER_TYPES.GITHUB_COPILOT) {
    return TEMPLATE_TYPES.GITHUB_COPILOT;
  }
  // The saved template type wins.
  if (
    existingScript?.templateType &&
    (!isOfficialSubscription ||
      existingScript.templateType === TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION)
  ) {
    return existingScript.templateType as string;
  }
  // Official CLI/OAuth providers default to the subscription quota template.
  if (isOfficialSubscription) {
    return TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION;
  }
  // Backwards compatibility: infer the template from the saved fields.
  if (existingScript?.accessToken || existingScript?.userId) {
    return TEMPLATE_TYPES.NEW_API;
  }
  if (existingScript?.apiKey || existingScript?.baseUrl) {
    return TEMPLATE_TYPES.GENERAL;
  }
  if (detectCodingPlanProvider(baseUrl)) {
    return TEMPLATE_TYPES.TOKEN_PLAN;
  }
  if (detectBalanceProvider(baseUrl)) {
    return TEMPLATE_TYPES.BALANCE;
  }
  return TEMPLATE_TYPES.GENERAL;
}

const NO_CREDENTIAL_OVERRIDES = {
  apiKey: undefined,
  baseUrl: undefined,
  accessToken: undefined,
  userId: undefined,
};

/**
 * Script after switching to a preset: the preset code plus only the
 * credential overrides that template has inputs for. Without an override
 * the backend falls back to the provider's own credentials
 * (Provider::resolve_usage_credentials), matching the variables shown in
 * the custom template.
 */
export function applyPreset(
  script: UsageScript,
  presetName: string,
  preset: string,
  baseUrl: string | undefined,
): UsageScript {
  switch (presetName) {
    case TEMPLATE_TYPES.CUSTOM:
      return { ...script, code: preset, ...NO_CREDENTIAL_OVERRIDES };
    case TEMPLATE_TYPES.GENERAL:
      return {
        ...script,
        code: preset,
        accessToken: undefined,
        userId: undefined,
      };
    case TEMPLATE_TYPES.NEW_API:
      return { ...script, code: preset, apiKey: undefined };
    case TEMPLATE_TYPES.TOKEN_PLAN: {
      const provider =
        script.codingPlanProvider ||
        detectCodingPlanProvider(baseUrl) ||
        "kimi";
      // ZenMux keeps its base URL / key, Volcengine its AK/SK, Zhipu team its
      // organization / project; everything else is cleared.
      const isZenMux = provider === "zenmux";
      const isVolcengine = provider === "volcengine";
      const isZhipuTeam = provider === "zhipu_team";
      return {
        ...script,
        code: "",
        apiKey: isZenMux ? script.apiKey : undefined,
        baseUrl: isZenMux ? script.baseUrl : undefined,
        accessToken: undefined,
        userId: undefined,
        accessKeyId: isVolcengine ? script.accessKeyId : undefined,
        secretAccessKey: isVolcengine ? script.secretAccessKey : undefined,
        teamOrganizationId: isZhipuTeam ? script.teamOrganizationId : undefined,
        teamProjectId: isZhipuTeam ? script.teamProjectId : undefined,
        codingPlanProvider: provider,
      };
    }
    case TEMPLATE_TYPES.GITHUB_COPILOT:
    case TEMPLATE_TYPES.BALANCE:
    case TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION:
      return { ...script, code: "", ...NO_CREDENTIAL_OVERRIDES };
    default:
      return script;
  }
}

/** Result of validating a numeric field on blur. */
export interface FieldValidation {
  value: number;
  notices: { level: "warning" | "error" | "info"; key: string }[];
}

/** Timeout in seconds: a non-negative integer, 10 when empty or invalid. */
export function validateTimeout(raw: string): FieldValidation {
  const num = Number(raw);
  const notices: FieldValidation["notices"] = [];
  if (isNaN(num) || raw.trim() === "") return { value: 10, notices };
  if (!Number.isInteger(num)) {
    notices.push({ level: "warning", key: "usageScript.timeoutMustBeInteger" });
  }
  if (num < 0) {
    notices.push({
      level: "error",
      key: "usageScript.timeoutCannotBeNegative",
    });
    return { value: 10, notices };
  }
  return { value: Math.floor(num), notices };
}

/** Auto query interval in minutes, clamped to 0..1440. */
export function validateInterval(raw: string): FieldValidation {
  const num = Number(raw);
  const notices: FieldValidation["notices"] = [];
  if (isNaN(num) || raw.trim() === "") return { value: 0, notices };
  if (!Number.isInteger(num)) {
    notices.push({
      level: "warning",
      key: "usageScript.intervalMustBeInteger",
    });
  }
  if (num < 0) {
    notices.push({
      level: "error",
      key: "usageScript.intervalCannotBeNegative",
    });
    return { value: 0, notices };
  }
  const clamped = Math.max(0, Math.min(1440, Math.floor(num)));
  if (clamped !== num && num > 0) {
    notices.push({ level: "info", key: "usageScript.intervalAdjusted" });
  }
  return { value: clamped, notices };
}
