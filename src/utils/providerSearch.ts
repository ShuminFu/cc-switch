import type { Provider } from "@/types";
import type { AppId } from "@/lib/api";
import {
  extractCodexBaseUrl,
  extractCodexModelName,
} from "@/utils/providerConfigUtils";

const asRecord = (value: unknown): Record<string, unknown> | undefined =>
  value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : undefined;

const nonEmptyStrings = (values: unknown[]): string[] =>
  values.filter(
    (value): value is string =>
      typeof value === "string" && value.trim() !== "",
  );

// Endpoint URLs stored in a provider's config (the card shows one of them when
// there are no notes/website), so searching for a visible host finds the card.
export function getSearchableEndpoints(provider: Provider): string[] {
  const config = asRecord(provider.settingsConfig);
  if (!config) return [];

  const env = asRecord(config.env);
  const options = asRecord(config.options);
  const codexToml = typeof config.config === "string" ? config.config : "";

  return nonEmptyStrings([
    env?.ANTHROPIC_BASE_URL,
    env?.GOOGLE_GEMINI_BASE_URL,
    config.baseUrl,
    config.base_url,
    options?.baseURL,
    codexToml.includes("base_url") ? extractCodexBaseUrl(codexToml) : undefined,
  ]);
}

const CLAUDE_MODEL_ENV_KEYS = [
  "ANTHROPIC_MODEL",
  "ANTHROPIC_SMALL_FAST_MODEL",
  "ANTHROPIC_DEFAULT_HAIKU_MODEL",
  "ANTHROPIC_DEFAULT_SONNET_MODEL",
  "ANTHROPIC_DEFAULT_OPUS_MODEL",
  "ANTHROPIC_DEFAULT_FABLE_MODEL",
] as const;

function getClaudeEnvModels(config: Record<string, unknown>): unknown[] {
  const env = asRecord(config.env);
  return env ? CLAUDE_MODEL_ENV_KEYS.map((key) => env[key]) : [];
}

// Model catalogs are either an id-keyed map (OpenCode, Hermes' YAML dict form)
// or a list of `{ id, name }` entries (OpenClaw, Hermes as read by the UI).
function getCatalogModels(models: unknown): unknown[] {
  if (Array.isArray(models)) {
    return models.flatMap((entry) => {
      const model = asRecord(entry);
      return model ? [model.id, model.name] : [];
    });
  }
  const catalog = asRecord(models);
  if (!catalog) return [];
  return Object.entries(catalog).flatMap(([id, entry]) => [
    id,
    asRecord(entry)?.name,
  ]);
}

/**
 * Model IDs (and catalog display names) configured on a provider, so users can
 * search for "which provider serves model X". Tolerates any malformed config.
 */
export function getSearchableModels(
  appId: AppId,
  provider: Provider,
): string[] {
  const config = asRecord(provider.settingsConfig);
  if (!config) return [];

  switch (appId) {
    case "claude":
      return nonEmptyStrings(getClaudeEnvModels(config));
    case "claude-desktop": {
      const routes = asRecord(provider.meta?.claudeDesktopModelRoutes);
      const routeModels = routes
        ? Object.values(routes).map((route) => asRecord(route)?.model)
        : [];
      return nonEmptyStrings([...getClaudeEnvModels(config), ...routeModels]);
    }
    case "codex":
      return nonEmptyStrings([
        typeof config.config === "string"
          ? extractCodexModelName(config.config)
          : undefined,
      ]);
    case "gemini":
      return nonEmptyStrings([asRecord(config.env)?.GEMINI_MODEL]);
    case "opencode":
    case "openclaw":
    case "hermes":
      return nonEmptyStrings(getCatalogModels(config.models));
    default:
      // Grok Build's config parser substitutes a default model when none is
      // set, which would make every provider match that model's name.
      return [];
  }
}

/**
 * Lower-cased text a provider search keyword is matched against. Fields are
 * newline-separated so a single-line keyword never matches across two fields.
 */
export function buildProviderSearchText(
  appId: AppId,
  provider: Provider,
): string {
  return nonEmptyStrings([
    provider.name,
    provider.notes,
    provider.websiteUrl,
    ...getSearchableEndpoints(provider),
    ...getSearchableModels(appId, provider),
  ])
    .join("\n")
    .toLowerCase();
}
