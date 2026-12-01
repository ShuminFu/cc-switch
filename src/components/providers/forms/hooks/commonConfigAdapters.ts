/**
 * Format adapters of the common-config snippet hook (CCS-1208): JSON
 * deep-merge (Claude settings), TOML via the backend's comment-preserving
 * `toml_edit` merge (Codex), and env-style key/value pairs (Gemini `.env`).
 */
import { parse as parseToml } from "smol-toml";
import { configApi } from "@/lib/api";
import {
  hasCommonConfigSnippet,
  hasTomlCommonConfigSnippet,
  updateCommonConfigSnippet,
  validateJsonConfig,
} from "@/utils/providerConfigUtils";
import { normalizeTomlText } from "@/utils/textNormalization";
import type { CommonConfigAdapter } from "./useCommonConfig";

const jsonHasContent = (snippet: string): boolean => {
  try {
    const parsed: unknown = JSON.parse(snippet);
    return (
      !!parsed && typeof parsed === "object" && Object.keys(parsed).length > 0
    );
  } catch {
    return false;
  }
};

/** Claude: a JSON object deep-merged into `settings.json`. */
export const claudeCommonConfigAdapter: CommonConfigAdapter<undefined> = {
  storageKey: "claude",
  legacyStorageKey: "cc-switch:common-config-snippet",
  label: "Claude",
  defaultSnippet: `{
  "includeCoAuthoredBy": false
}`,
  messages: {
    saveFailed: "claudeConfig.saveFailed",
    extractFailed: "claudeConfig.extractFailed",
    extractNoCommonConfig: "claudeConfig.extractNoCommonConfig",
  },
  liveEdit: true,
  parse(snippet, t) {
    const error = validateJsonConfig(
      snippet,
      t("providerForm.validation.commonSnippetLabel"),
    );
    return error
      ? { hasContent: false, error }
      : { hasContent: jsonHasContent(snippet) };
  },
  apply: (config, snippet, _parsed, enabled) =>
    updateCommonConfigSnippet(config, snippet, enabled),
  has: (config, snippet) => hasCommonConfigSnippet(config, snippet),
  hasInitial: (settingsConfig, snippet) =>
    hasCommonConfigSnippet(JSON.stringify(settingsConfig, null, 2), snippet),
  extractPayload: (config) => config,
  isEmptyExtract: (extracted) => extracted === "{}",
  validateExtracted: (extracted, t) =>
    validateJsonConfig(
      extracted,
      t("providerForm.validation.extractedConfigLabel"),
    ) || undefined,
};

/** Codex: a TOML fragment merged into `config.toml` by the backend. */
export const codexCommonConfigAdapter: CommonConfigAdapter<undefined> = {
  storageKey: "codex",
  legacyStorageKey: "cc-switch:codex-common-config-snippet",
  label: "Codex",
  defaultSnippet: `# Common Codex config
# Add your common TOML configuration here`,
  messages: {
    saveFailed: "codexConfig.saveFailed",
    extractFailed: "codexConfig.extractFailed",
    extractNoCommonConfig: "codexConfig.extractNoCommonConfig",
    noCommonConfigToApply: "codexConfig.noCommonConfigToApply",
  },
  parse(snippet) {
    if (!snippet.trim()) return { hasContent: false };
    try {
      const parsed = parseToml(normalizeTomlText(snippet));
      return { hasContent: Object.keys(parsed).length > 0 };
    } catch (error) {
      return {
        hasContent: false,
        error: error instanceof Error ? error.message : String(error),
      };
    }
  },
  async apply(config, snippet, _parsed, enabled) {
    try {
      return {
        updatedConfig: await configApi.updateTomlCommonConfigSnippet(
          config,
          snippet,
          enabled,
        ),
      };
    } catch (e) {
      return { updatedConfig: config, error: String(e) };
    }
  },
  has: (config, snippet) => hasTomlCommonConfigSnippet(config, snippet),
  hasInitial: (settingsConfig, snippet) =>
    hasTomlCommonConfigSnippet(
      typeof settingsConfig.config === "string" ? settingsConfig.config : "",
      snippet,
    ),
  extractPayload: (config) => JSON.stringify({ config: config ?? "" }),
  isEmptyExtract: (extracted) => !extracted.trim(),
};

type Env = Record<string, string>;

const GEMINI_FORBIDDEN_KEYS = ["GOOGLE_GEMINI_BASE_URL", "GEMINI_API_KEY"];

const isPlainObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" &&
  value !== null &&
  !Array.isArray(value) &&
  Object.prototype.toString.call(value) === "[object Object]";

const envContains = (env: Env, snippet: Env): boolean => {
  const entries = Object.entries(snippet);
  return entries.length > 0 && entries.every(([k, v]) => env[k] === v);
};

/**
 * Gemini: a JSON object of env pairs written to `.env`, excluding the
 * provider's own endpoint and key.
 */
export function geminiCommonConfigAdapter(
  envStringToObj: (envString: string) => Env,
  envObjToString: (envObj: Record<string, unknown>) => string,
): CommonConfigAdapter<Env> {
  const parse: CommonConfigAdapter<Env>["parse"] = (snippet, t) => {
    const trimmed = snippet.trim();
    if (!trimmed) return { value: {}, hasContent: false };
    let parsed: unknown;
    try {
      parsed = JSON.parse(trimmed);
    } catch {
      parsed = undefined;
    }
    if (!isPlainObject(parsed)) {
      return { hasContent: false, error: t("geminiConfig.invalidJsonFormat") };
    }
    const forbidden = Object.keys(parsed).filter((key) =>
      GEMINI_FORBIDDEN_KEYS.includes(key),
    );
    if (forbidden.length > 0) {
      return {
        hasContent: false,
        error: t("geminiConfig.commonConfigInvalidKeys", {
          keys: forbidden.join(", "),
        }),
      };
    }
    const env: Env = {};
    for (const [key, value] of Object.entries(parsed)) {
      if (typeof value !== "string") {
        return {
          hasContent: false,
          error: t("geminiConfig.commonConfigInvalidValues"),
        };
      }
      if (value.trim()) env[key] = value.trim();
    }
    return { value: env, hasContent: Object.keys(env).length > 0 };
  };

  return {
    storageKey: "gemini",
    legacyStorageKey: "cc-switch:gemini-common-config-snippet",
    label: "Gemini",
    defaultSnippet: "{}",
    messages: {
      saveFailed: "geminiConfig.saveFailed",
      extractFailed: "geminiConfig.extractFailed",
      extractNoCommonConfig: "geminiConfig.extractNoCommonConfig",
      noCommonConfigToApply: "geminiConfig.noCommonConfigToApply",
    },
    parse,
    apply(config, _snippet, snippetEnv = {}, enabled) {
      const env = { ...envStringToObj(config) };
      for (const [key, value] of Object.entries(snippetEnv)) {
        if (enabled) env[key] = value;
        else if (env[key] === value) delete env[key];
      }
      return { updatedConfig: envObjToString(env) };
    },
    has: (config, _snippet, snippetEnv = {}) =>
      envContains(envStringToObj(config), snippetEnv),
    hasInitial: (settingsConfig, _snippet, snippetEnv = {}) =>
      envContains(
        isPlainObject(settingsConfig.env) ? (settingsConfig.env as Env) : {},
        snippetEnv,
      ),
    extractPayload: (config) => JSON.stringify({ env: envStringToObj(config) }),
    isEmptyExtract: (extracted) => extracted === "{}",
    validateExtracted: (extracted, t) =>
      parse(extracted, t).error
        ? t("geminiConfig.extractedConfigInvalid")
        : undefined,
  };
}
