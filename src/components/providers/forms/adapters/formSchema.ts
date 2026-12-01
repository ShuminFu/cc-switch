import { z } from "zod";
import { providerSchema } from "@/lib/schemas/provider";
import { formatRequestOverrideObject } from "@/lib/requestOverrides";
import type { CodexChatReasoning } from "@/types";
import { isNonNegativeDecimalString } from "@/types/usage";
import { normalizePricingSource } from "../helpers/opencodeFormUtils";
import type { ProviderFormInitialData } from "./types";

/**
 * REF-11: the provider form's single source of truth. Besides the shared
 * provider fields, react-hook-form holds `formMeta`: every editable value
 * that ends up in `meta` (or the request overrides). The shell owns the
 * shared sections (endpoints, pricing); app adapters extend it with their
 * own optional section (`proxy`, `claude`, `codex`).
 *
 * `formMeta` never reaches the payload directly: adapters translate it into
 * `meta` fields in `buildMeta`, and `mapFormValuesToPayload` only copies
 * named fields.
 */

/** i18n key of the zod error shown for an invalid cost multiplier. */
export const COST_MULTIPLIER_INVALID_KEY =
  "settings.globalProxy.defaultCostMultiplierInvalid";

/** i18n key of the zod error shown for an invalid spend limit (FEAT-11). */
export const SPEND_LIMIT_INVALID_KEY = "providerAdvanced.spendLimitInvalid";

export const pricingFormSchema = z
  .object({
    enabled: z.boolean(),
    costMultiplier: z.string().optional(),
    /** FEAT-11: daily / monthly spend limits in USD (empty = none). */
    limitDailyUsd: z.string().optional(),
    limitMonthlyUsd: z.string().optional(),
    pricingModelSource: z.enum(["inherit", "request", "response"]),
  })
  .superRefine((pricing, ctx) => {
    const costMultiplier = pricing.costMultiplier?.trim();
    if (
      pricing.enabled &&
      costMultiplier &&
      !isNonNegativeDecimalString(costMultiplier)
    ) {
      ctx.addIssue({
        code: "custom",
        path: ["costMultiplier"],
        message: COST_MULTIPLIER_INVALID_KEY,
      });
    }
    for (const field of ["limitDailyUsd", "limitMonthlyUsd"] as const) {
      const value = pricing[field]?.trim();
      if (pricing.enabled && value && !isNonNegativeDecimalString(value)) {
        ctx.addIssue({
          code: "custom",
          path: [field],
          message: SPEND_LIMIT_INVALID_KEY,
        });
      }
    }
  });

/** Local proxy request settings (Claude and Codex). */
export const proxyRequestFormSchema = z.object({
  isFullUrl: z.boolean(),
  customUserAgent: z.string(),
  /** Raw JSON text; parsed (and its errors reported) on submit. */
  headersOverride: z.string(),
  bodyOverride: z.string(),
});

const claudeApiKeyFieldSchema = z.enum([
  "ANTHROPIC_AUTH_TOKEN",
  "ANTHROPIC_API_KEY",
]);

export const claudeFormMetaSchema = z.object({
  apiFormat: z.enum([
    "anthropic",
    "openai_chat",
    "openai_responses",
    "gemini_native",
  ]),
  apiKeyField: claudeApiKeyFieldSchema,
  githubAccountId: z.string().nullable(),
  codexAccountId: z.string().nullable(),
  codexFastMode: z.boolean(),
});

export const codexFormMetaSchema = z.object({
  apiFormat: z.enum(["openai_responses", "openai_chat", "anthropic"]),
  anthropicAuthField: claudeApiKeyFieldSchema,
  impersonateClaudeCode: z.boolean(),
  /**
   * Codex -> Anthropic output ceiling (empty = the 8192 default). Kept as a
   * string so the numeric input can be cleared; only a positive number is
   * saved.
   */
  maxOutputTokens: z.string(),
  chatReasoning: z.custom<CodexChatReasoning>(
    (value) => typeof value === "object" && value !== null,
  ),
  promptCacheRouting: z.enum(["auto", "enabled", "disabled"]),
});

export const providerFormMetaSchema = z.object({
  endpointAutoSelect: z.boolean(),
  pricing: pricingFormSchema,
  proxy: proxyRequestFormSchema.optional(),
  claude: claudeFormMetaSchema.optional(),
  codex: codexFormMetaSchema.optional(),
});

export const providerFormSchema = providerSchema.extend({
  formMeta: providerFormMetaSchema,
});

export type PricingFormValues = z.infer<typeof pricingFormSchema>;
export type ProxyRequestFormValues = z.infer<typeof proxyRequestFormSchema>;
export type ClaudeFormMeta = z.infer<typeof claudeFormMetaSchema>;
export type CodexFormMeta = z.infer<typeof codexFormMetaSchema>;
export type ProviderFormMeta = z.infer<typeof providerFormMetaSchema>;
/** Everything react-hook-form holds for ProviderFormShell. */
export type ProviderFormState = z.infer<typeof providerFormSchema>;

/** The shell-owned part of `formMeta`, initialised from the stored meta. */
export function initialShellFormMeta(
  initialData: ProviderFormInitialData | undefined,
): Pick<ProviderFormMeta, "endpointAutoSelect" | "pricing"> {
  const meta = initialData?.meta;
  return {
    endpointAutoSelect: meta?.endpointAutoSelect ?? true,
    pricing: {
      enabled:
        meta?.costMultiplier !== undefined ||
        meta?.pricingModelSource !== undefined ||
        meta?.limitDailyUsd !== undefined ||
        meta?.limitMonthlyUsd !== undefined,
      costMultiplier: meta?.costMultiplier,
      limitDailyUsd: meta?.limitDailyUsd,
      limitMonthlyUsd: meta?.limitMonthlyUsd,
      pricingModelSource: normalizePricingSource(meta?.pricingModelSource),
    },
  };
}

/** The `proxy` section, initialised from the stored meta. */
export function initialProxyRequestFormMeta(
  initialData: ProviderFormInitialData | undefined,
): ProxyRequestFormValues {
  const meta = initialData?.meta;
  return {
    isFullUrl: meta?.isFullUrl ?? false,
    customUserAgent: meta?.customUserAgent ?? "",
    headersOverride: formatRequestOverrideObject(
      meta?.localProxyRequestOverrides?.headers,
    ),
    bodyOverride: formatRequestOverrideObject(
      meta?.localProxyRequestOverrides?.body,
    ),
  };
}
