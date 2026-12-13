import TOML from "smol-toml";
import type { TFunction } from "i18next";
import type { CodexCatalogModel, ProviderCategory } from "@/types";
import {
  extractCodexModelName,
  setCodexModelName,
  setCodexWireApi,
} from "@/utils/providerConfigUtils";

/**
 * Why an editor's content cannot be saved. Codes are translated at the call
 * site; `detail` carries the raw parser message (line/column) when available.
 */
export type EditorErrorCode = "invalidJson" | "notObject" | "invalidToml";

export interface EditorError {
  code: EditorErrorCode;
  detail?: string;
}

export type BuildSettingsResult =
  | { ok: true; settingsConfig: string }
  | { ok: false; field: "auth" | "config"; error: EditorError };

const errorDetail = (err: unknown): string | undefined =>
  err instanceof Error && err.message ? err.message : undefined;

const EDITOR_ERROR_DEFAULTS: Record<EditorErrorCode, string> = {
  invalidJson: "Invalid JSON",
  notObject: "Must be a JSON object",
  invalidToml: "Invalid TOML",
};

/** Localized one-line description of an editor error (parser detail kept). */
export function describeEditorError(t: TFunction, error: EditorError): string {
  const base = t(`providerForm.editorError.${error.code}`, {
    defaultValue: EDITOR_ERROR_DEFAULTS[error.code],
  });
  return error.detail ? `${base}: ${error.detail}` : base;
}

/**
 * Parse a JSON editor that must hold an object. Empty (whitespace-only) text
 * is treated as `{}` so the live validator and the submit path agree.
 */
export function parseJsonObjectEditor(
  text: string,
):
  | { ok: true; value: Record<string, unknown> }
  | { ok: false; error: EditorError } {
  if (!text.trim()) return { ok: true, value: {} };
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch (err) {
    return {
      ok: false,
      error: { code: "invalidJson", detail: errorDetail(err) },
    };
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    return { ok: false, error: { code: "notObject" } };
  }
  return { ok: true, value: parsed as Record<string, unknown> };
}

/** Validate config.toml text. Empty text is allowed. */
export function validateTomlEditor(text: string): EditorError | null {
  if (!text.trim()) return null;
  try {
    TOML.parse(text);
    return null;
  } catch (err) {
    return { code: "invalidToml", detail: errorDetail(err) };
  }
}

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
 * Build the Codex settingsConfig ({ auth, config, modelCatalog? }) from the
 * auth.json / config.toml editors. Never falls back to a stale value: if an
 * editor cannot be parsed the caller must block the save.
 */
export function buildCodexSettings({
  auth,
  config,
  catalogModels,
  category,
}: {
  auth: string;
  config: string;
  catalogModels: CodexCatalogModel[];
  category?: ProviderCategory;
}): BuildSettingsResult {
  const authResult = parseJsonObjectEditor(auth);
  if (!authResult.ok) {
    return { ok: false, field: "auth", error: authResult.error };
  }
  const tomlError = validateTomlEditor(config);
  if (tomlError) {
    return { ok: false, field: "config", error: tomlError };
  }

  let normalizedConfig =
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
    !extractCodexModelName(normalizedConfig)
  ) {
    normalizedConfig = setCodexModelName(
      normalizedConfig,
      normalizedCatalogModels[0].model,
    );
  }

  const configObj: {
    auth: Record<string, unknown>;
    config: string;
    modelCatalog?: { models: CodexCatalogModel[] };
  } = { auth: authResult.value, config: normalizedConfig };
  if (normalizedCatalogModels.length > 0) {
    configObj.modelCatalog = { models: normalizedCatalogModels };
  }
  return { ok: true, settingsConfig: JSON.stringify(configObj) };
}

/**
 * Build the Gemini settingsConfig ({ env, config }) from the parsed .env
 * object and the config.json editor text.
 */
export function buildGeminiSettings(
  env: Record<string, string>,
  config: string,
): BuildSettingsResult {
  const configResult = parseJsonObjectEditor(config);
  if (!configResult.ok) {
    return { ok: false, field: "config", error: configResult.error };
  }
  return {
    ok: true,
    settingsConfig: JSON.stringify({ env, config: configResult.value }),
  };
}
