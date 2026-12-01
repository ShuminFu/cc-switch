import { z } from "zod";
import type { AppId } from "@/lib/api/types";
import type { Provider } from "@/types";
import type { ProviderSettingsByApp } from "@/types/providerSettings";
import type { JsonValue } from "@/lib/api/bindings/provider_settings";

/**
 * Runtime checks for provider `settingsConfig` as it comes back from the
 * backend (REF-24). The schemas mirror the generated per-app types in
 * `bindings/provider_settings.ts` and stay permissive on purpose:
 *
 * - every object is `looseObject`, so unknown keys are accepted;
 * - validation only reports. Callers always keep the raw value, so a mismatch
 *   logs a warning and never drops data or breaks the UI.
 */

const optionalNullable = <T extends z.ZodType>(schema: T) =>
  schema.nullable().optional();

const stringMap = z.record(z.string(), z.string());

const jsonValue: z.ZodType<JsonValue> = z.json();

export const claudeSettingsSchema = z.looseObject({
  env: optionalNullable(stringMap),
  model: optionalNullable(z.string()),
});

export const codexSettingsSchema = z.looseObject({
  auth: optionalNullable(jsonValue),
  config: optionalNullable(z.string()),
});

export const geminiSettingsSchema = z.looseObject({
  env: optionalNullable(stringMap),
  config: optionalNullable(jsonValue),
});

export const grokBuildSettingsSchema = z.looseObject({
  config: optionalNullable(z.string()),
});

const openCodeModelSchema = z.looseObject({
  name: z.string(),
  limit: optionalNullable(
    z.looseObject({
      context: optionalNullable(z.number()),
      output: optionalNullable(z.number()),
    }),
  ),
  options: optionalNullable(z.record(z.string(), z.unknown())),
});

export const openCodeSettingsSchema = z.looseObject({
  npm: z.string(),
  name: optionalNullable(z.string()),
  options: z
    .looseObject({
      baseURL: optionalNullable(z.string()),
      apiKey: optionalNullable(z.string()),
      headers: optionalNullable(stringMap),
    })
    .optional(),
  models: z.record(z.string(), openCodeModelSchema).optional(),
});

const openClawModelSchema = z.looseObject({
  id: z.string(),
  name: optionalNullable(z.string()),
  alias: optionalNullable(z.string()),
  reasoning: optionalNullable(z.boolean()),
  input: optionalNullable(z.array(z.string())),
  cost: optionalNullable(
    z.looseObject({
      input: z.number(),
      output: z.number(),
      cacheRead: optionalNullable(z.number()),
      cacheWrite: optionalNullable(z.number()),
    }),
  ),
  contextWindow: optionalNullable(z.number()),
  maxTokens: optionalNullable(z.number()),
  compat: optionalNullable(
    z.looseObject({ maxTokensField: optionalNullable(z.string()) }),
  ),
});

export const openClawSettingsSchema = z.looseObject({
  baseUrl: optionalNullable(z.string()),
  apiKey: optionalNullable(z.string()),
  api: optionalNullable(z.string()),
  models: z.array(openClawModelSchema).optional(),
  headers: stringMap.optional(),
  authHeader: optionalNullable(z.boolean()),
});

export const hermesSettingsSchema = z.looseObject({
  name: z.string(),
  base_url: optionalNullable(z.string()),
  api_key: optionalNullable(z.string()),
  api_mode: optionalNullable(
    z.enum([
      "chat_completions",
      "anthropic_messages",
      "codex_responses",
      "bedrock_converse",
    ]),
  ),
  models: optionalNullable(
    z.array(
      z.looseObject({
        id: z.string(),
        name: optionalNullable(z.string()),
        context_length: optionalNullable(z.number()),
      }),
    ),
  ),
  rate_limit_delay: optionalNullable(z.number()),
});

/** Shape check for apps without a generated settings type: any JSON object. */
export const genericSettingsSchema = z.record(z.string(), z.unknown());

export const providerSettingsSchemas = {
  claude: claudeSettingsSchema,
  codex: codexSettingsSchema,
  gemini: geminiSettingsSchema,
  grokbuild: grokBuildSettingsSchema,
  opencode: openCodeSettingsSchema,
  openclaw: openClawSettingsSchema,
  hermes: hermesSettingsSchema,
} satisfies { [A in keyof ProviderSettingsByApp]: z.ZodType };

// Compile-time drift guard: a value the schema accepts must also be a valid
// generated settings type. If a Rust shape gains a required field or changes a
// field's type, this stops compiling until the schema is updated.
type SchemaMatchesGenerated = {
  [A in keyof ProviderSettingsByApp]: z.infer<
    (typeof providerSettingsSchemas)[A]
  > extends ProviderSettingsByApp[A]
    ? true
    : never;
};
const schemaMatchesGenerated: SchemaMatchesGenerated = {
  claude: true,
  codex: true,
  gemini: true,
  grokbuild: true,
  opencode: true,
  openclaw: true,
  hermes: true,
};
void schemaMatchesGenerated;

const hasSettingsSchema = (app: AppId): app is keyof ProviderSettingsByApp =>
  Object.prototype.hasOwnProperty.call(providerSettingsSchemas, app);

const OMO_CATEGORIES = new Set(["omo", "omo-slim"]);

/** The schema for one provider: OMO entries in OpenCode store their own plugin config. */
export const settingsSchemaFor = (
  app: AppId,
  category?: string | null,
): z.ZodType => {
  if (app === "opencode" && category && OMO_CATEGORIES.has(category)) {
    return genericSettingsSchema;
  }
  return hasSettingsSchema(app)
    ? providerSettingsSchemas[app]
    : genericSettingsSchema;
};

const describeIssues = (error: z.ZodError) =>
  error.issues
    .slice(0, 5)
    .map((issue) => `${issue.path.join(".") || "(root)"}: ${issue.message}`)
    .join("; ");

/**
 * Checks one `settingsConfig` against its app's schema. Returns whether it
 * matched; on a mismatch it logs a warning. The value itself is never changed.
 */
export const checkProviderSettings = (
  app: AppId,
  settingsConfig: unknown,
  context: { providerId?: string; category?: string | null } = {},
): boolean => {
  const result = settingsSchemaFor(app, context.category).safeParse(
    settingsConfig,
  );
  if (result.success) return true;
  const message = `[providerSettings] ${app} provider${
    context.providerId ? ` "${context.providerId}"` : ""
  } has an unexpected settingsConfig shape; keeping the raw value. ${describeIssues(
    result.error,
  )}`;
  // Provider lists refetch often (window focus, after switches); report each
  // distinct problem once per session instead of on every refetch.
  if (!reportedIssues.has(message)) {
    reportedIssues.add(message);
    console.warn(message);
  }
  return false;
};

const reportedIssues = new Set<string>();

/** Test hook: forget which problems were already reported. */
export const resetReportedSettingsIssues = () => reportedIssues.clear();

/**
 * Validates every provider in a `get_providers` result. The map is returned
 * unchanged (same object, same values), so validation can never lose data.
 */
export const checkProvidersSettings = <M extends Record<string, Provider>>(
  app: AppId,
  providers: M,
): M => {
  for (const [id, provider] of Object.entries(providers)) {
    checkProviderSettings(app, provider?.settingsConfig, {
      providerId: provider?.id ?? id,
      category: provider?.category,
    });
  }
  return providers;
};
