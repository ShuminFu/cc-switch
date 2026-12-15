import type { UniversalProvider, UniversalProviderModels } from "@/types";

/**
 * What to_claude_provider, to_codex_provider and to_gemini_provider
 * (src-tauri/src/provider.rs) write when a model is not set. The edit preview
 * mirrors those functions; tests/contract/universalProviderPreview.test.ts
 * checks this file against the Rust source.
 */
export const UNIVERSAL_PROVIDER_FALLBACKS = {
  claudeModel: "claude-sonnet-4-20250514",
  codexModel: "gpt-4o",
  codexReasoningEffort: "high",
  geminiModel: "gemini-2.5-pro",
} as const;

type PreviewSource = Pick<
  UniversalProvider,
  "apps" | "baseUrl" | "apiKey" | "models"
>;

function withoutBlankFields<T extends object>(config: T): T {
  return Object.fromEntries(
    Object.entries(config).filter(
      ([, value]) => !(typeof value === "string" && value.trim() === ""),
    ),
  ) as T;
}

/**
 * Drops blank model fields. The backend only falls back to its default for a
 * missing field, so a saved "" would be written to the app as an empty model.
 */
export function withoutEmptyModels(
  models: UniversalProviderModels,
): UniversalProviderModels {
  const out: UniversalProviderModels = { ...models };
  if (models.claude) out.claude = withoutBlankFields(models.claude);
  if (models.codex) out.codex = withoutBlankFields(models.codex);
  if (models.gemini) out.gemini = withoutBlankFields(models.gemini);
  return out;
}

/**
 * The base_url to_codex_provider writes: trailing slashes are dropped and /v1
 * is added only to a bare origin, never to a URL that already has a path.
 */
export function codexBaseUrl(baseUrl: string): string {
  const trimmed = baseUrl.replace(/\/+$/, "");
  if (trimmed.endsWith("/v1")) return trimmed;
  const schemeEnd = trimmed.indexOf("://");
  const rest = schemeEnd === -1 ? trimmed : trimmed.slice(schemeEnd + 3);
  return rest.includes("/") ? trimmed : `${trimmed}/v1`;
}

export function claudeConfigPreview(source: PreviewSource) {
  if (!source.apps.claude) return null;
  const models = source.models?.claude;
  const model = models?.model ?? UNIVERSAL_PROVIDER_FALLBACKS.claudeModel;
  return {
    env: {
      ANTHROPIC_BASE_URL: source.baseUrl,
      ANTHROPIC_AUTH_TOKEN: source.apiKey,
      ANTHROPIC_MODEL: model,
      ANTHROPIC_DEFAULT_HAIKU_MODEL: models?.haikuModel ?? model,
      ANTHROPIC_DEFAULT_SONNET_MODEL: models?.sonnetModel ?? model,
      ANTHROPIC_DEFAULT_OPUS_MODEL: models?.opusModel ?? model,
    },
  };
}

export function codexConfigPreview(source: PreviewSource) {
  if (!source.apps.codex) return null;
  const models = source.models?.codex;
  const model = models?.model ?? UNIVERSAL_PROVIDER_FALLBACKS.codexModel;
  const reasoningEffort =
    models?.reasoningEffort ??
    UNIVERSAL_PROVIDER_FALLBACKS.codexReasoningEffort;
  const config = [
    'model_provider = "custom"',
    `model = "${model}"`,
    `model_reasoning_effort = "${reasoningEffort}"`,
    "disable_response_storage = true",
    "",
    "[model_providers.custom]",
    'name = "NewAPI"',
    `base_url = "${codexBaseUrl(source.baseUrl)}"`,
    'wire_api = "responses"',
    "requires_openai_auth = true",
  ].join("\n");
  return {
    auth: {
      OPENAI_API_KEY: source.apiKey,
    },
    config,
  };
}

export function geminiConfigPreview(source: PreviewSource) {
  if (!source.apps.gemini) return null;
  return {
    env: {
      GOOGLE_GEMINI_BASE_URL: source.baseUrl,
      GEMINI_API_KEY: source.apiKey,
      GEMINI_MODEL:
        source.models?.gemini?.model ??
        UNIVERSAL_PROVIDER_FALLBACKS.geminiModel,
    },
  };
}
