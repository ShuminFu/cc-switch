import type { CodexCatalogModel, ProviderCategory } from "@/types";
import { parseOmoOtherFieldsObject } from "@/types/omo";
import {
  extractCodexModelName,
  setCodexModelName as setCodexModelNameInConfig,
  setCodexWireApi,
} from "@/utils/providerConfigUtils";

// REF-19：ProviderForm 提交时各应用 settingsConfig 的构造，抽成纯函数以便表驱动测试。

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
 * Codex：`{ auth, config, modelCatalog? }`。非官方供应商强制 `wire_api = "responses"`，
 * 模型映射非空时持久化 `modelCatalog`，且在未填默认模型时用首个映射补上 `model`。
 * auth 不是合法 JSON 时回退为原始 `fallback`。
 */
export function buildCodexSettingsConfig(input: {
  auth: string;
  config: string | undefined;
  catalogModels: CodexCatalogModel[];
  category: ProviderCategory | undefined;
  fallback: string;
}): string {
  try {
    const authJson = JSON.parse(input.auth);
    let normalizedCodexConfig =
      input.category !== "official" && (input.config ?? "").trim()
        ? setCodexWireApi(input.config ?? "", "responses")
        : (input.config ?? "");
    // 模型映射与「路由接管」解耦：对所有非官方供应商，填了就持久化
    //（Chat 生成兼容路由、原生 Responses 生成 model-catalogs.json），
    // 留空归一化为 [] 即不写。后端只看 modelCatalog.models 是否非空。
    const normalizedCatalogModels =
      input.category !== "official"
        ? normalizeCodexCatalogModelsForSave(input.catalogModels)
        : [];
    // The default-model field writes the top-level `model` into the TOML
    // as the user types; only when it was left empty fall back to the
    // first catalog row so "fill mapping only" keeps its old behavior.
    if (
      normalizedCatalogModels.length > 0 &&
      !extractCodexModelName(normalizedCodexConfig)
    ) {
      normalizedCodexConfig = setCodexModelNameInConfig(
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
    return JSON.stringify(configObj);
  } catch {
    return input.fallback;
  }
}

/** Gemini：`{ env, config }`；env/config 解析失败时回退为原始 `fallback` */
export function buildGeminiSettingsConfig(input: {
  env: string;
  config: string;
  parseEnv: (env: string) => Record<string, string>;
  fallback: string;
}): string {
  try {
    const envObj = input.parseEnv(input.env);
    const configObj = input.config.trim() ? JSON.parse(input.config) : {};
    return JSON.stringify({ env: envObj, config: configObj });
  } catch {
    return input.fallback;
  }
}

/** OpenCode 的 OMO / OMO Slim 分类：`{ agents?, categories?, otherFields? }` */
export function buildOmoSettingsConfig(input: {
  category: "omo" | "omo-slim";
  agents: Record<string, Record<string, unknown>>;
  categories: Record<string, Record<string, unknown>>;
  otherFieldsStr: string;
}): string {
  const omoConfig: Record<string, unknown> = {};
  if (Object.keys(input.agents).length > 0) {
    omoConfig.agents = input.agents;
  }
  if (input.category === "omo" && Object.keys(input.categories).length > 0) {
    omoConfig.categories = input.categories;
  }
  if (input.otherFieldsStr.trim()) {
    // 格式已在 handleSubmit 前置校验中验证过，此处可以安全解析
    const otherFields = parseOmoOtherFieldsObject(input.otherFieldsStr);
    if (otherFields) {
      omoConfig.otherFields = otherFields;
    }
  }
  return JSON.stringify(omoConfig);
}
