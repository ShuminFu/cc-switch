/**
 * Pure edits over the OpenCode form's records (CCS-1211). Every helper
 * returns a new object; renames keep the entry's position.
 */
import type { OpenCodeModel } from "@/types";
import { isKnownModelKey } from "../helpers/opencodeFormUtils";

export type OpenCodeModels = Record<string, OpenCodeModel>;

/** Renames `oldKey` to `newKey`, keeping key order. */
export function renameKey<V>(
  record: Record<string, V>,
  oldKey: string,
  newKey: string,
): Record<string, V> {
  const next: Record<string, V> = {};
  for (const [k, v] of Object.entries(record)) {
    next[k === oldKey ? newKey : k] = v;
  }
  return next;
}

export function withoutKey<V>(
  record: Record<string, V>,
  key: string,
): Record<string, V> {
  const next = { ...record };
  delete next[key];
  return next;
}

/** JSON when the text parses, else the raw text. */
export function parseLooseJson(value: string): unknown {
  try {
    return JSON.parse(value);
  } catch {
    return value;
  }
}

/**
 * Renames a header unless the new name is empty, unchanged, or already
 * used by another header (case-insensitive). Returns null when rejected.
 */
export function renameHeader(
  headers: Record<string, string>,
  oldKey: string,
  newKey: string,
): Record<string, string> | null {
  const trimmedKey = newKey.trim();
  if (!trimmedKey || oldKey === trimmedKey) return null;
  const normalizedKey = trimmedKey.toLowerCase();
  const hasDuplicate = Object.keys(headers).some(
    (key) => key !== oldKey && key.toLowerCase() === normalizedKey,
  );
  if (hasDuplicate) return null;
  return renameKey(headers, oldKey, trimmedKey);
}

/**
 * Sets or clears one token limit of a model. Returns null for a value that
 * is not a non-negative number.
 */
export function withModelLimit(
  models: OpenCodeModels,
  modelKey: string,
  limitKey: "context" | "output",
  value: string,
): OpenCodeModels | null {
  const model = models[modelKey];
  const nextLimit = { ...(model.limit || {}) };
  const trimmedValue = value.trim();

  if (trimmedValue === "") {
    delete nextLimit[limitKey];
  } else {
    const parsed = Number(trimmedValue);
    if (!Number.isFinite(parsed) || parsed < 0) return null;
    nextLimit[limitKey] = Math.trunc(parsed);
  }

  const nextModel = { ...model };
  if (Object.keys(nextLimit).length > 0) {
    nextModel.limit = nextLimit;
  } else {
    delete nextModel.limit;
  }
  return { ...models, [modelKey]: nextModel };
}

/** Replaces one model with `update(model)`. */
export function updateModel(
  models: OpenCodeModels,
  modelKey: string,
  update: (model: OpenCodeModel) => OpenCodeModel,
): OpenCodeModels {
  return { ...models, [modelKey]: update(models[modelKey]) };
}

export function withoutModelOption(
  model: OpenCodeModel,
  optionKey: string,
): OpenCodeModel {
  const newOptions = withoutKey(model.options || {}, optionKey);
  return {
    ...model,
    options: Object.keys(newOptions).length > 0 ? newOptions : undefined,
  };
}

/**
 * Renames a top-level model property; reserved keys and names already on
 * the model are rejected (null).
 */
export function renameModelExtraField(
  model: OpenCodeModel,
  oldKey: string,
  newKey: string,
): OpenCodeModel | null {
  if (!newKey.trim() || oldKey === newKey) return null;
  if (isKnownModelKey(newKey) || newKey in model) return null;
  return renameKey(
    model as unknown as Record<string, unknown>,
    oldKey,
    newKey,
  ) as unknown as OpenCodeModel;
}
