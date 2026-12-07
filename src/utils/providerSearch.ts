import type { AppId } from "@/lib/api";
import type { Provider } from "@/types";
import {
  extractCodexBaseUrl,
  extractCodexModelName,
} from "@/utils/providerConfigUtils";
import { parseGrokBuildConfig } from "@/utils/grokBuildConfig";

// settingsConfig / meta can hold any shape (hand-edited, imported, legacy), so
// every read below is defensive and never throws.

const asRecord = (value: unknown): Record<string, unknown> | undefined =>
  value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : undefined;

const asNonEmptyString = (value: unknown): string | undefined =>
  typeof value === "string" && value.trim() ? value : undefined;

/**
 * The endpoint URL configured in a provider's settings: `env.ANTHROPIC_BASE_URL`,
 * `env.GOOGLE_GEMINI_BASE_URL`, or the Codex TOML `base_url`.
 *
 * Shared by the provider card (which shows it when there are no notes and no
 * website) and the provider search, so the two cannot drift apart.
 */
export function getProviderEndpoint(provider: Provider): string | undefined {
  const config = asRecord(provider.settingsConfig);
  if (!config) return undefined;

  const env = asRecord(config.env);
  const envBase = env?.ANTHROPIC_BASE_URL || env?.GOOGLE_GEMINI_BASE_URL;
  if (typeof envBase === "string" && envBase.trim()) {
    return envBase;
  }

  const configText = config.config;
  if (typeof configText === "string" && configText.includes("base_url")) {
    const extracted = extractCodexBaseUrl(configText);
    if (extracted) return extracted;
  }

  return undefined;
}

const CLAUDE_MODEL_ENV_KEYS = [
  "ANTHROPIC_MODEL",
  "ANTHROPIC_DEFAULT_HAIKU_MODEL",
  "ANTHROPIC_DEFAULT_SONNET_MODEL",
  "ANTHROPIC_DEFAULT_OPUS_MODEL",
  "ANTHROPIC_DEFAULT_FABLE_MODEL",
  "ANTHROPIC_SMALL_FAST_MODEL",
] as const;

/** Model ids from an array of `{ id }` entries (or, defensively, a dict keyed by id). */
function modelIdsFromList(models: unknown): unknown[] {
  if (Array.isArray(models)) {
    return models.map((model) => asRecord(model)?.id);
  }
  const dict = asRecord(models);
  return dict ? Object.keys(dict) : [];
}

function appSpecificFields(provider: Provider, appId: AppId): unknown[] {
  const config = asRecord(provider.settingsConfig);
  if (!config) return [];

  switch (appId) {
    case "claude":
    case "claude-desktop": {
      const env = asRecord(config.env);
      const fields: unknown[] = [
        env?.ANTHROPIC_BASE_URL,
        ...CLAUDE_MODEL_ENV_KEYS.map((key) => env?.[key]),
      ];
      if (appId === "claude-desktop") {
        const routes = asRecord(provider.meta?.claudeDesktopModelRoutes);
        if (routes) {
          for (const [routeId, route] of Object.entries(routes)) {
            fields.push(routeId, asRecord(route)?.model);
          }
        }
      }
      return fields;
    }
    case "gemini": {
      const env = asRecord(config.env);
      return [env?.GOOGLE_GEMINI_BASE_URL, env?.GEMINI_MODEL];
    }
    case "codex": {
      const configText =
        typeof config.config === "string" ? config.config : undefined;
      return [
        extractCodexBaseUrl(configText),
        extractCodexModelName(configText),
      ];
    }
    case "grokbuild": {
      if (typeof config.config !== "string") return [];
      const parsed = parseGrokBuildConfig(config.config);
      return [parsed.baseUrl, parsed.model, parsed.upstreamModel];
    }
    case "opencode": {
      const options = asRecord(config.options);
      const models = asRecord(config.models);
      return [options?.baseURL, ...(models ? Object.keys(models) : [])];
    }
    case "openclaw":
      return [config.baseUrl, ...modelIdsFromList(config.models)];
    case "hermes":
      return [config.base_url, ...modelIdsFromList(config.models)];
    default:
      return [];
  }
}

/**
 * Text fields the provider search matches against: name, notes, website, the
 * endpoint shown on the card, custom endpoint URLs, and the endpoint URL and
 * model ids configured for the given app.
 *
 * Never returns API keys, tokens, auth headers, or env values other than the
 * base URL / model variables listed above.
 */
export function getProviderSearchFields(
  provider: Provider,
  appId: AppId,
): string[] {
  const candidates: unknown[] = [
    provider.name,
    provider.notes,
    provider.websiteUrl,
    getProviderEndpoint(provider),
  ];

  const customEndpoints = asRecord(provider.meta?.custom_endpoints);
  if (customEndpoints) {
    candidates.push(...Object.keys(customEndpoints));
  }

  try {
    candidates.push(...appSpecificFields(provider, appId));
  } catch {
    // Malformed config: fall back to the generic fields.
  }

  const fields: string[] = [];
  const seen = new Set<string>();
  for (const candidate of candidates) {
    const value = asNonEmptyString(candidate);
    if (value && !seen.has(value)) {
      seen.add(value);
      fields.push(value);
    }
  }
  return fields;
}

/** Lowercased, newline-joined search text for one provider. */
export function buildProviderSearchText(
  provider: Provider,
  appId: AppId,
): string {
  return getProviderSearchFields(provider, appId).join("\n").toLowerCase();
}
