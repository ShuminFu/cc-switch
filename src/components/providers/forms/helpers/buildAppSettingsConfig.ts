import type { CodexCatalogModel, ProviderCategory } from "@/types";
import {
  extractCodexModelName,
  setCodexModelName,
  setCodexWireApi,
} from "@/utils/providerConfigUtils";

/**
 * Pure builders for the settingsConfig string that ProviderForm saves for apps
 * whose editors live in hook state (Codex auth.json + config.toml, Gemini
 * .env + config JSON). The form value itself is never synced from those
 * editors, so the saved config must always be rebuilt from them; invalid input
 * is reported instead of silently falling back to a stale form value.
 */

export type BuildSettingsConfigResult<E extends string> =
  | { ok: true; value: string }
  | { ok: false; error: E };

export type CodexSettingsConfigError = "authInvalid" | "authNotObject";
export type GeminiSettingsConfigError = "configInvalid" | "configNotObject";
export type AppSettingsConfigError =
  | CodexSettingsConfigError
  | GeminiSettingsConfigError;

const isJsonObject = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === "object" && !Array.isArray(value);

export const normalizeCodexCatalogModelsForSave = (
  models: CodexCatalogModel[],
): CodexCatalogModel[] => {
  const seen = new Set<string>();
  const normalized: CodexCatalogModel[] = [];

  for (const item of models) {
    const model = item.model.trim();
    if (!model || seen.has(model)) continue;
    seen.add(model);

    const displayName = item.displayName?.trim();
    const rawContextWindow = String(item.contextWindow ?? "").replace(
      /[^\d]/g,
      "",
    );
    const contextWindow = rawContextWindow
      ? Number.parseInt(rawContextWindow, 10)
      : undefined;

    const inputModalities = item.inputModalities?.filter(
      (m) => typeof m === "string" && m.trim(),
    );

    const baseInstructions = item.baseInstructions?.trim();

    normalized.push({
      model,
      ...(displayName ? { displayName } : {}),
      ...(contextWindow && contextWindow > 0 ? { contextWindow } : {}),
      // Native Responses profile overrides (ignored by the chat/proxy profile).
      ...(typeof item.supportsParallelToolCalls === "boolean"
        ? { supportsParallelToolCalls: item.supportsParallelToolCalls }
        : {}),
      ...(inputModalities && inputModalities.length > 0
        ? { inputModalities }
        : {}),
      ...(baseInstructions ? { baseInstructions } : {}),
    });
  }

  return normalized;
};

export interface BuildCodexSettingsConfigInput {
  /** Raw auth.json editor text. Empty/whitespace means `{}`. */
  codexAuth: string;
  /** Raw config.toml editor text. */
  codexConfig?: string;
  category?: ProviderCategory;
  catalogModels: CodexCatalogModel[];
}

export function buildCodexSettingsConfig({
  codexAuth,
  codexConfig,
  category,
  catalogModels,
}: BuildCodexSettingsConfigInput): BuildSettingsConfigResult<CodexSettingsConfigError> {
  let authJson: Record<string, unknown> = {};
  if (codexAuth.trim()) {
    let parsed: unknown;
    try {
      parsed = JSON.parse(codexAuth);
    } catch {
      return { ok: false, error: "authInvalid" };
    }
    // The backend requires `auth` to be an object (arrays/null/primitives
    // would be rejected or written as a broken auth.json).
    if (!isJsonObject(parsed)) {
      return { ok: false, error: "authNotObject" };
    }
    authJson = parsed;
  }

  let normalizedCodexConfig =
    category !== "official" && (codexConfig ?? "").trim()
      ? setCodexWireApi(codexConfig ?? "", "responses")
      : (codexConfig ?? "");
  // 模型映射与「路由接管」解耦：对所有非官方供应商，填了就持久化
  //（Chat 生成兼容路由、原生 Responses 生成 model-catalogs.json），
  // 留空归一化为 [] 即不写。后端只看 modelCatalog.models 是否非空。
  const normalizedCatalogModels =
    category !== "official"
      ? normalizeCodexCatalogModelsForSave(catalogModels)
      : [];
  // The default-model field writes the top-level `model` into the TOML
  // as the user types; only when it was left empty fall back to the
  // first catalog row so "fill mapping only" keeps its old behavior.
  if (
    normalizedCatalogModels.length > 0 &&
    !extractCodexModelName(normalizedCodexConfig)
  ) {
    normalizedCodexConfig = setCodexModelName(
      normalizedCodexConfig,
      normalizedCatalogModels[0].model,
    );
  }
  const configObj = {
    auth: authJson,
    config: normalizedCodexConfig,
  } as {
    auth: unknown;
    config: string;
    modelCatalog?: { models: CodexCatalogModel[] };
  };
  if (normalizedCatalogModels.length > 0) {
    configObj.modelCatalog = { models: normalizedCatalogModels };
  }
  return { ok: true, value: JSON.stringify(configObj) };
}

export interface BuildGeminiSettingsConfigInput {
  /** Already-parsed .env object (the caller runs `envStringToObj`). */
  env: Record<string, string>;
  /** Raw config JSON editor text. Empty/whitespace means `{}`. */
  geminiConfig: string;
}

export function buildGeminiSettingsConfig({
  env,
  geminiConfig,
}: BuildGeminiSettingsConfigInput): BuildSettingsConfigResult<GeminiSettingsConfigError> {
  let configObj: Record<string, unknown> = {};
  if (geminiConfig.trim()) {
    let parsed: unknown;
    try {
      parsed = JSON.parse(geminiConfig);
    } catch {
      return { ok: false, error: "configInvalid" };
    }
    if (!isJsonObject(parsed)) {
      return { ok: false, error: "configNotObject" };
    }
    configObj = parsed;
  }

  return {
    ok: true,
    value: JSON.stringify({ env, config: configObj }),
  };
}
