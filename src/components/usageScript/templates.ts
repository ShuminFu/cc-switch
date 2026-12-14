import type { Provider, UsageScript } from "@/types";
import { createUsageScript } from "@/types";
import type { AppId } from "@/lib/api";
import {
  PROVIDER_TYPES,
  TEMPLATE_TYPES,
  type TemplateType,
} from "@/config/constants";
import { detectCodingPlanProvider } from "@/config/codingPlanProviders";
import { extractCodexExperimentalBearerToken } from "@/utils/providerConfigUtils";

/**
 * Usage-query template registry (CCS-198). Each template declares which
 * template-specific script fields it owns; switching templates and saving
 * keep only those, so credentials of another template (e.g. Volcengine AK/SK)
 * never survive a switch.
 */

/** Provider credentials as resolved by the backend (resolve_usage_credentials). */
export interface UsageCredentials {
  apiKey?: string;
  baseUrl?: string;
}

/** Script fields that belong to a specific template. */
export type TemplateField =
  | "apiKey"
  | "baseUrl"
  | "accessToken"
  | "userId"
  | "accessKeyId"
  | "secretAccessKey"
  | "teamOrganizationId"
  | "teamProjectId"
  | "codingPlanProvider";

const TEMPLATE_FIELDS: readonly TemplateField[] = [
  "apiKey",
  "baseUrl",
  "accessToken",
  "userId",
  "accessKeyId",
  "secretAccessKey",
  "teamOrganizationId",
  "teamProjectId",
  "codingPlanProvider",
];

type Translate = (key: string) => string;

export interface TemplateDescriptor {
  nameKey: string;
  /** False for templates queried natively by the backend (no JS script). */
  needsScript: boolean;
  /** The template-specific fields this template keeps. */
  fields: (script: UsageScript) => readonly TemplateField[];
  /** Initial script code when the template is picked. */
  code: (t: Translate) => string;
}

const CUSTOM_CODE = `({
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
})`;

const GENERAL_CODE = `({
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
})`;

const newApiCode = (t: Translate) => `({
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
})`;

const tokenPlanFields = (script: UsageScript): readonly TemplateField[] => {
  switch (script.codingPlanProvider) {
    // ZenMux needs a hand-entered endpoint and key.
    case "zenmux":
      return ["codingPlanProvider", "apiKey", "baseUrl"];
    // Volcengine signs control-plane usage queries with account AK/SK.
    case "volcengine":
      return ["codingPlanProvider", "accessKeyId", "secretAccessKey"];
    // Zhipu team plans need organization and project ids.
    case "zhipu_team":
      return ["codingPlanProvider", "teamOrganizationId", "teamProjectId"];
    default:
      return ["codingPlanProvider"];
  }
};

const none = () => [] as const;
const noCode = () => "";

export const TEMPLATES: Record<TemplateType, TemplateDescriptor> = {
  [TEMPLATE_TYPES.CUSTOM]: {
    nameKey: "usageScript.templateCustom",
    needsScript: true,
    // No credential inputs: {{apiKey}}/{{baseUrl}} fall back to the provider.
    fields: none,
    code: () => CUSTOM_CODE,
  },
  [TEMPLATE_TYPES.GENERAL]: {
    nameKey: "usageScript.templateGeneral",
    needsScript: true,
    fields: () => ["apiKey", "baseUrl"],
    code: () => GENERAL_CODE,
  },
  [TEMPLATE_TYPES.NEW_API]: {
    nameKey: "usageScript.templateNewAPI",
    needsScript: true,
    fields: () => ["baseUrl", "accessToken", "userId"],
    code: newApiCode,
  },
  [TEMPLATE_TYPES.GITHUB_COPILOT]: {
    nameKey: "usageScript.templateCopilot",
    needsScript: false,
    fields: none,
    code: noCode,
  },
  [TEMPLATE_TYPES.TOKEN_PLAN]: {
    nameKey: "usageScript.templateTokenPlan",
    needsScript: false,
    fields: tokenPlanFields,
    code: noCode,
  },
  [TEMPLATE_TYPES.BALANCE]: {
    nameKey: "usageScript.templateBalance",
    needsScript: false,
    fields: none,
    code: noCode,
  },
  [TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION]: {
    nameKey: "usageScript.templateOfficialSubscription",
    needsScript: false,
    fields: none,
    code: noCode,
  },
};

export const TEMPLATE_ORDER = Object.keys(TEMPLATES) as TemplateType[];

export const isTemplateType = (value: unknown): value is TemplateType =>
  typeof value === "string" && value in TEMPLATES;

export const needsScript = (template: TemplateType) =>
  TEMPLATES[template].needsScript;

/** Drop every template-specific field the template does not own. */
export function sanitizeScriptForTemplate(
  script: UsageScript,
  template: TemplateType,
): UsageScript {
  const keep = new Set(TEMPLATES[template].fields(script));
  const next: UsageScript = { ...script };
  for (const field of TEMPLATE_FIELDS) {
    if (!keep.has(field)) delete next[field];
  }
  return next;
}

/** Script state after the user picks `template`. */
export function scriptForTemplate(
  prev: UsageScript,
  template: TemplateType,
  credentials: UsageCredentials,
  t: Translate,
): UsageScript {
  const next: UsageScript = { ...prev, code: TEMPLATES[template].code(t) };
  if (template === TEMPLATE_TYPES.TOKEN_PLAN) {
    next.codingPlanProvider =
      prev.codingPlanProvider ||
      detectCodingPlanProvider(credentials.baseUrl) ||
      "kimi";
  }
  return sanitizeScriptForTemplate(next, template);
}

/** What gets persisted: only the selected template's fields. */
export function buildSavePayload(
  script: UsageScript,
  template: TemplateType,
): UsageScript {
  return {
    ...sanitizeScriptForTemplate(script, template),
    templateType: template,
  };
}

/** Official balance-query providers, detected by base URL. */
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

const asRecord = (value: unknown): Record<string, unknown> =>
  value && typeof value === "object" ? (value as Record<string, unknown>) : {};

const isBlank = (value: unknown) =>
  value === undefined ||
  value === null ||
  (typeof value === "string" && value.trim() === "");

/** Claude/Codex/Gemini providers that use the CLI's own OAuth login. */
export function isOfficialSubscriptionProvider(
  provider: Provider,
  appId: AppId,
): boolean {
  if (appId !== "claude" && appId !== "codex" && appId !== "gemini") {
    return false;
  }
  if (provider.category === "official") return true;

  const config = asRecord(provider.settingsConfig);
  const env = asRecord(config.env);
  if (appId === "claude") return isBlank(env.ANTHROPIC_BASE_URL);
  if (appId === "codex") {
    const bearerToken =
      typeof config.config === "string"
        ? extractCodexExperimentalBearerToken(config.config)
        : undefined;
    return !bearerToken && isBlank(asRecord(config.auth).OPENAI_API_KEY);
  }
  return isBlank(env.GEMINI_API_KEY) && isBlank(env.GOOGLE_GEMINI_BASE_URL);
}

/** Templates offered for this provider. */
export function visibleTemplates(
  provider: Provider,
  isOfficial: boolean,
): TemplateType[] {
  if (provider.meta?.providerType === PROVIDER_TYPES.GITHUB_COPILOT) {
    return [TEMPLATE_TYPES.GITHUB_COPILOT];
  }
  if (isOfficial) return [TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION];
  return TEMPLATE_ORDER.filter(
    (name) =>
      name !== TEMPLATE_TYPES.GITHUB_COPILOT &&
      name !== TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION,
  );
}

/** Template to preselect: saved type first, then inferred from fields/URL. */
export function inferInitialTemplate(
  provider: Provider,
  credentials: UsageCredentials,
  isOfficial: boolean,
): TemplateType {
  const existing = provider.meta?.usage_script;
  if (provider.meta?.providerType === PROVIDER_TYPES.GITHUB_COPILOT) {
    return TEMPLATE_TYPES.GITHUB_COPILOT;
  }
  if (
    isTemplateType(existing?.templateType) &&
    (!isOfficial ||
      existing.templateType === TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION)
  ) {
    return existing.templateType;
  }
  if (isOfficial) return TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION;
  // Older configs carry no templateType: infer it from their fields.
  if (existing?.accessToken || existing?.userId) return TEMPLATE_TYPES.NEW_API;
  if (existing?.apiKey || existing?.baseUrl) return TEMPLATE_TYPES.GENERAL;
  if (detectCodingPlanProvider(credentials.baseUrl)) {
    return TEMPLATE_TYPES.TOKEN_PLAN;
  }
  if (detectBalanceProvider(credentials.baseUrl)) return TEMPLATE_TYPES.BALANCE;
  return TEMPLATE_TYPES.GENERAL;
}

/** Initial script state for the modal. */
export function initialScript(
  provider: Provider,
  credentials: UsageCredentials,
  isOfficial: boolean,
  t: Translate,
): UsageScript {
  const saved = provider.meta?.usage_script;
  if (saved) {
    const normalized = createUsageScript(saved);
    if (
      isOfficial &&
      normalized.templateType !== TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION
    ) {
      return createUsageScript();
    }
    // Token plan saved without a provider: detect it from the base URL.
    if (
      normalized.templateType === TEMPLATE_TYPES.TOKEN_PLAN &&
      !normalized.codingPlanProvider
    ) {
      return {
        ...normalized,
        codingPlanProvider:
          detectCodingPlanProvider(credentials.baseUrl) || "kimi",
      };
    }
    return normalized;
  }

  const autoDetected = detectCodingPlanProvider(credentials.baseUrl);
  if (autoDetected) {
    return createUsageScript({ codingPlanProvider: autoDetected });
  }
  if (detectBalanceProvider(credentials.baseUrl) || isOfficial) {
    return createUsageScript();
  }
  return createUsageScript({ code: TEMPLATES.general.code(t) });
}
