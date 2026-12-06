import type { UniversalProviderApps, UniversalProviderModels } from "@/types";

/**
 * Preview of the per-app configs a universal provider syncs to.
 *
 * Mirrors `UniversalProvider::to_{claude,codex,gemini}_provider` in
 * `src-tauri/src/provider.rs` (defaults, model fallbacks, Codex base URL rule
 * and TOML layout), so the form shows exactly what will be written.
 */
export interface UniversalPreviewInput {
  baseUrl: string;
  apiKey: string;
  models: UniversalProviderModels;
  apps: UniversalProviderApps;
}

export interface UniversalPreview {
  claude: { env: Record<string, string> } | null;
  codex: { auth: { OPENAI_API_KEY: string }; config: string } | null;
  gemini: { env: Record<string, string> } | null;
}

export const UNIVERSAL_DEFAULT_CLAUDE_MODEL = "claude-sonnet-4-20250514";
export const UNIVERSAL_DEFAULT_CODEX_MODEL = "gpt-4o";
export const UNIVERSAL_DEFAULT_CODEX_REASONING_EFFORT = "high";
export const UNIVERSAL_DEFAULT_GEMINI_MODEL = "gemini-2.5-pro";

/** Trimmed value, or undefined for missing/blank values (backend `non_empty`). */
const nonEmpty = (value: string | undefined): string | undefined => {
  const trimmed = value?.trim();
  return trimmed ? trimmed : undefined;
};

/**
 * Codex/OpenAI base URLs may be a bare origin (needs `/v1`) or carry a custom
 * path prefix (kept as is); a trailing `/v1` is always kept.
 */
export function resolveCodexBaseUrl(baseUrl: string): string {
  const trimmed = baseUrl.replace(/\/+$/, "");
  const schemeIndex = trimmed.indexOf("://");
  const rest = schemeIndex >= 0 ? trimmed.slice(schemeIndex + 3) : trimmed;
  const originOnly = !rest.includes("/");

  if (trimmed.endsWith("/v1")) {
    return trimmed;
  }
  return originOnly ? `${trimmed}/v1` : trimmed;
}

export function buildUniversalPreview({
  baseUrl,
  apiKey,
  models,
  apps,
}: UniversalPreviewInput): UniversalPreview {
  let claude: UniversalPreview["claude"] = null;
  if (apps.claude) {
    const model =
      nonEmpty(models.claude?.model) ?? UNIVERSAL_DEFAULT_CLAUDE_MODEL;
    claude = {
      env: {
        ANTHROPIC_BASE_URL: baseUrl,
        ANTHROPIC_AUTH_TOKEN: apiKey,
        ANTHROPIC_MODEL: model,
        ANTHROPIC_DEFAULT_HAIKU_MODEL:
          nonEmpty(models.claude?.haikuModel) ?? model,
        ANTHROPIC_DEFAULT_SONNET_MODEL:
          nonEmpty(models.claude?.sonnetModel) ?? model,
        ANTHROPIC_DEFAULT_OPUS_MODEL:
          nonEmpty(models.claude?.opusModel) ?? model,
      },
    };
  }

  let codex: UniversalPreview["codex"] = null;
  if (apps.codex) {
    const model =
      nonEmpty(models.codex?.model) ?? UNIVERSAL_DEFAULT_CODEX_MODEL;
    const reasoningEffort =
      nonEmpty(models.codex?.reasoningEffort) ??
      UNIVERSAL_DEFAULT_CODEX_REASONING_EFFORT;
    const config = `model_provider = "custom"
model = "${model}"
model_reasoning_effort = "${reasoningEffort}"
disable_response_storage = true

[model_providers.custom]
name = "NewAPI"
base_url = "${resolveCodexBaseUrl(baseUrl)}"
wire_api = "responses"
requires_openai_auth = true`;
    codex = { auth: { OPENAI_API_KEY: apiKey }, config };
  }

  let gemini: UniversalPreview["gemini"] = null;
  if (apps.gemini) {
    gemini = {
      env: {
        GOOGLE_GEMINI_BASE_URL: baseUrl,
        GEMINI_API_KEY: apiKey,
        GEMINI_MODEL:
          nonEmpty(models.gemini?.model) ?? UNIVERSAL_DEFAULT_GEMINI_MODEL,
      },
    };
  }

  return { claude, codex, gemini };
}
