import type { CodexCatalogModel, ProviderCategory } from "@/types";
import {
  extractCodexModelName,
  setCodexModelName,
  setCodexWireApi,
} from "@/utils/providerConfigUtils";

export type AppSettingsConfigErrorKey =
  | "providerForm.codexAuthInvalid"
  | "providerForm.geminiConfigInvalid";

export type BuildResult =
  | { ok: true; value: string }
  | { ok: false; errorKey: AppSettingsConfigErrorKey };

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

/**
 * Parses editor text that must hold a JSON object. Blank text counts as an
 * empty object; anything that fails to parse or is not a plain object
 * (null, array, primitive) yields `null`.
 */
const parseJsonObjectOrEmpty = (
  text: string,
): Record<string, unknown> | null => {
  if (!text.trim()) return {};
  try {
    const parsed: unknown = JSON.parse(text);
    return parsed !== null &&
      typeof parsed === "object" &&
      !Array.isArray(parsed)
      ? (parsed as Record<string, unknown>)
      : null;
  } catch {
    return null;
  }
};

interface BuildCodexSettingsConfigInput {
  auth: string;
  config: string;
  catalogModels: CodexCatalogModel[];
  category?: ProviderCategory;
}

/**
 * Builds the Codex `settingsConfig` payload (auth.json + config.toml +
 * optional model catalog) from the Codex editors' state.
 */
export function buildCodexSettingsConfig({
  auth,
  config,
  catalogModels,
  category,
}: BuildCodexSettingsConfigInput): BuildResult {
  const authJson = parseJsonObjectOrEmpty(auth);
  if (!authJson) {
    return { ok: false, errorKey: "providerForm.codexAuthInvalid" };
  }

  let normalizedCodexConfig =
    category !== "official" && config.trim()
      ? setCodexWireApi(config, "responses")
      : config;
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
  const configObj: {
    auth: Record<string, unknown>;
    config: string;
    modelCatalog?: { models: CodexCatalogModel[] };
  } = {
    auth: authJson,
    config: normalizedCodexConfig,
  };
  if (normalizedCatalogModels.length > 0) {
    configObj.modelCatalog = { models: normalizedCatalogModels };
  }
  return { ok: true, value: JSON.stringify(configObj) };
}

interface BuildGeminiSettingsConfigInput {
  env: string;
  config: string;
  envStringToObj: (env: string) => Record<string, string>;
}

/**
 * Builds the Gemini `settingsConfig` payload (.env lines + config.json) from
 * the Gemini editors' state.
 */
export function buildGeminiSettingsConfig({
  env,
  config,
  envStringToObj,
}: BuildGeminiSettingsConfigInput): BuildResult {
  const configObj = parseJsonObjectOrEmpty(config);
  if (!configObj) {
    return { ok: false, errorKey: "providerForm.geminiConfigInvalid" };
  }
  return {
    ok: true,
    value: JSON.stringify({ env: envStringToObj(env), config: configObj }),
  };
}
