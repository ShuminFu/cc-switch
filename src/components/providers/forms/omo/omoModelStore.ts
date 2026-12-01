/**
 * Pure helpers over the OMO agent / category store (CCS-1211): a store maps
 * a key to `{ model?, variant?, ...advanced }`. Every helper returns a new
 * store and never mutates its input.
 */
import {
  OMO_BUILTIN_AGENTS,
  OMO_BUILTIN_CATEGORIES,
  OMO_SLIM_BUILTIN_AGENTS,
  type OmoAgentDef,
  type OmoCategoryDef,
} from "@/types/omo";

export type OmoStore = Record<string, Record<string, unknown>>;

export type CustomModelItem = {
  key: string;
  model: string;
  sourceKey?: string;
};

export type BuiltinModelDef = Pick<
  OmoAgentDef | OmoCategoryDef,
  "key" | "display" | "descKey" | "recommended" | "tooltipKey"
>;

export type ModelOption = { value: string; label: string };

export type AdvancedScope = "agent" | "category";

export const ADVANCED_PLACEHOLDER = `{
  "temperature": 0.5,
  "top_p": 0.9,
  "budgetTokens": 20000,
  "prompt_append": "",
  "permission": { "edit": "allow", "bash": "ask" }
}`;

export const BUILTIN_AGENT_KEYS = new Set(OMO_BUILTIN_AGENTS.map((a) => a.key));
export const BUILTIN_AGENT_KEYS_SLIM = new Set(
  OMO_SLIM_BUILTIN_AGENTS.map((a) => a.key),
);
export const BUILTIN_CATEGORY_KEYS = new Set(
  OMO_BUILTIN_CATEGORIES.map((c) => c.key),
);

/** The entry's fields other than model and variant, as pretty JSON. */
export function getAdvancedStr(
  config: Record<string, unknown> | undefined,
): string {
  if (!config) return "";
  const adv: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(config)) {
    if (k !== "model" && k !== "variant") adv[k] = v;
  }
  return Object.keys(adv).length > 0 ? JSON.stringify(adv, null, 2) : "";
}

export function collectCustomModels(
  store: OmoStore,
  builtinKeys: Set<string>,
): CustomModelItem[] {
  const customs: CustomModelItem[] = [];
  for (const [k, v] of Object.entries(store)) {
    if (!builtinKeys.has(k) && typeof v === "object" && v !== null) {
      customs.push({
        key: k,
        model: ((v as Record<string, unknown>).model as string) || "",
        sourceKey: k,
      });
    }
  }
  return customs;
}

/** Drops a variant the newly chosen model does not offer. */
function dropInvalidVariant(
  entry: Record<string, unknown>,
  model: string,
  modelVariantsMap: Record<string, string[]>,
) {
  const currentVariant = typeof entry.variant === "string" ? entry.variant : "";
  if (currentVariant) {
    const validVariants = modelVariantsMap[model] || [];
    if (!validVariants.includes(currentVariant)) {
      delete entry.variant;
    }
  }
}

export function mergeCustomModelsIntoStore(
  store: OmoStore,
  builtinKeys: Set<string>,
  customs: CustomModelItem[],
  modelVariantsMap: Record<string, string[]>,
): OmoStore {
  const updated: OmoStore = {};

  for (const [key, value] of Object.entries(store)) {
    if (builtinKeys.has(key)) {
      updated[key] = { ...value };
    }
  }

  for (const custom of customs) {
    const targetKey = custom.key.trim();
    if (!targetKey) continue;

    const sourceKey = (custom.sourceKey || targetKey).trim();
    const sourceEntry = store[sourceKey] ?? store[targetKey];
    const nextEntry = {
      ...(updated[targetKey] || {}),
      ...(sourceEntry || {}),
    };

    if (custom.model.trim()) {
      nextEntry.model = custom.model;
      dropInvalidVariant(nextEntry, custom.model, modelVariantsMap);
      updated[targetKey] = nextEntry;
      continue;
    }

    delete nextEntry.model;
    delete nextEntry.variant;
    if (Object.keys(nextEntry).length > 0) {
      updated[targetKey] = nextEntry;
    } else {
      delete updated[targetKey];
    }
  }
  return updated;
}

/** Sets or clears the model of `key`; returns null when nothing changes. */
export function withModel(
  store: OmoStore,
  key: string,
  model: string,
  modelVariantsMap: Record<string, string[]>,
): OmoStore | null {
  if (model.trim()) {
    const nextEntry: Record<string, unknown> = { ...(store[key] || {}), model };
    dropInvalidVariant(nextEntry, model, modelVariantsMap);
    return { ...store, [key]: nextEntry };
  }
  const existing = store[key];
  if (!existing) return null;
  const adv = { ...existing };
  delete adv.model;
  delete adv.variant;
  if (Object.keys(adv).length > 0) {
    return { ...store, [key]: adv };
  }
  const next = { ...store };
  delete next[key];
  return next;
}

/** Sets or clears the variant of `key`; returns null when nothing changes. */
export function withVariant(
  store: OmoStore,
  key: string,
  variant: string,
): OmoStore | null {
  const existing = store[key];
  if (variant.trim()) {
    return { ...store, [key]: { ...existing, variant } };
  }
  if (!existing) return null;
  const nextEntry = { ...existing };
  delete nextEntry.variant;
  if (Object.keys(nextEntry).length > 0) {
    return { ...store, [key]: nextEntry };
  }
  const next = { ...store };
  delete next[key];
  return next;
}

/**
 * Replaces the advanced fields of `key` with the parsed JSON object, keeping
 * model and variant. Returns null when the text is not a JSON object.
 */
export function withAdvanced(
  store: OmoStore,
  key: string,
  rawJson: string,
): OmoStore | null {
  const currentModel = (store[key]?.model as string) || "";
  const currentVariant = (store[key]?.variant as string) || "";
  const kept = {
    ...(currentModel ? { model: currentModel } : {}),
    ...(currentVariant ? { variant: currentVariant } : {}),
  };
  if (!rawJson.trim()) {
    if (currentModel || currentVariant) {
      return { ...store, [key]: kept };
    }
    const next = { ...store };
    delete next[key];
    return next;
  }
  try {
    const parsed = JSON.parse(rawJson);
    if (
      typeof parsed === "object" &&
      parsed !== null &&
      !Array.isArray(parsed)
    ) {
      const parsedAdvanced = { ...(parsed as Record<string, unknown>) };
      delete parsedAdvanced.model;
      delete parsedAdvanced.variant;
      return { ...store, [key]: { ...kept, ...parsedAdvanced } };
    }
    return null;
  } catch {
    return null;
  }
}

/** The enabled option matching a recommended model, exactly or by suffix. */
export function resolveRecommendedModel(
  modelOptions: ModelOption[],
  recommended?: string,
): string | undefined {
  if (!recommended || modelOptions.length === 0) return undefined;
  const exact = modelOptions.find((item) => item.value === recommended);
  if (exact) return exact.value;
  return modelOptions.find((item) => item.value.endsWith(`/${recommended}`))
    ?.value;
}

export interface FillRecommendedResult {
  store: OmoStore;
  filled: number;
  alreadySet: number;
  unmatched: string[];
}

/** Fills the recommended model into every built-in entry without a model. */
export function fillRecommended(
  store: OmoStore,
  defs: BuiltinModelDef[],
  modelOptions: ModelOption[],
): FillRecommendedResult {
  const next = { ...store };
  let filled = 0;
  let alreadySet = 0;
  const unmatched: string[] = [];
  for (const def of defs) {
    const value = resolveRecommendedModel(modelOptions, def.recommended);
    if (!value) {
      unmatched.push(
        def.recommended ? `${def.display}: ${def.recommended}` : def.display,
      );
    } else if (next[def.key]?.model) {
      alreadySet++;
    } else {
      next[def.key] = { ...next[def.key], model: value };
      filled++;
    }
  }
  return { store: next, filled, alreadySet, unmatched };
}
