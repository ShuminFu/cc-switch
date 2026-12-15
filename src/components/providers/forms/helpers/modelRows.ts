/**
 * Model-list rules shared by the Hermes and OpenClaw forms. Hermes keys its
 * models by id (a blank id is dropped and a duplicate overwrites the earlier
 * row when written), and OpenClaw reads a cost only when it has both an
 * input and an output price.
 */
import type { OpenClawModel } from "@/types";

export type ModelIdIssue = "required" | "duplicate";

export const MODEL_ID_ISSUE_I18N_KEY: Record<ModelIdIssue, string> = {
  required: "providerForm.modelIdRequired",
  duplicate: "providerForm.modelIdDuplicate",
};

/**
 * Submit-time check of a model list, one entry per row: "required" when the
 * trimmed id is empty, "duplicate" when another row has the same trimmed id,
 * otherwise null.
 */
export function validateModelRows(
  models: ReadonlyArray<{ id?: string | null }>,
): (ModelIdIssue | null)[] {
  const ids = models.map((model) => (model.id ?? "").trim());
  const counts = new Map<string, number>();
  for (const id of ids) {
    if (id) counts.set(id, (counts.get(id) ?? 0) + 1);
  }
  return ids.map((id) => {
    if (!id) return "required";
    return (counts.get(id) ?? 0) > 1 ? "duplicate" : null;
  });
}

type OpenClawCost = NonNullable<OpenClawModel["cost"]>;

export type OpenClawCostField = keyof OpenClawCost;

/**
 * Applies one price edit. A cleared price is removed instead of being made up
 * as 0, and a cost with no price left is removed. While only one of the input
 * and output prices is set, the cost is incomplete and the form blocks submit
 * (see isOpenClawCostIncomplete).
 */
export function updateOpenClawCost(
  cost: OpenClawModel["cost"],
  field: OpenClawCostField,
  value: string,
): OpenClawModel["cost"] {
  const next: Partial<OpenClawCost> = { ...cost };
  const price = parseFloat(value);
  if (Number.isNaN(price)) {
    delete next[field];
  } else {
    next[field] = price;
  }
  // May be partial while the user is editing; submit checks it.
  return Object.keys(next).length > 0 ? (next as OpenClawCost) : undefined;
}

/** True for a cost OpenClaw cannot read: it lacks the input or output price. */
export const isOpenClawCostIncomplete = (
  cost: Partial<OpenClawCost> | undefined,
): boolean =>
  cost !== undefined &&
  (typeof cost.input !== "number" || typeof cost.output !== "number");

export type ModelListIssue = ModelIdIssue | "cost";

export const MODEL_LIST_ISSUE_I18N_KEY: Record<ModelListIssue, string> = {
  ...MODEL_ID_ISSUE_I18N_KEY,
  cost: "openclaw.costIncomplete",
};

/**
 * The first problem in a model list that blocks a save: a blank or duplicated
 * id, or, with `checkCost` (OpenClaw), a cost without both prices.
 */
export function firstModelListIssue(
  models: ReadonlyArray<{ id?: string | null; cost?: Partial<OpenClawCost> }>,
  checkCost: boolean,
): ModelListIssue | null {
  const idIssue = validateModelRows(models).find((issue) => issue !== null);
  if (idIssue) return idIssue;
  return checkCost &&
    models.some((model) => isOpenClawCostIncomplete(model.cost))
    ? "cost"
    : null;
}

/**
 * The `models` list of a settingsConfig JSON string, which is what a save
 * writes (the raw JSON editor can change it without the rows). Empty when
 * there is none or the JSON does not parse; the JSON check reports that.
 */
export function parseConfigModels(
  settingsConfig: string,
): { id: string; cost?: Partial<OpenClawCost> }[] {
  let models: unknown;
  try {
    models = (JSON.parse(settingsConfig) as { models?: unknown } | null)
      ?.models;
  } catch {
    return [];
  }
  if (!Array.isArray(models)) return [];
  return models.map((model: unknown) => {
    const entry = (model && typeof model === "object" ? model : {}) as Record<
      string,
      unknown
    >;
    const cost = entry.cost;
    return {
      id: typeof entry.id === "string" ? entry.id : "",
      cost:
        cost && typeof cost === "object"
          ? (cost as Partial<OpenClawCost>)
          : undefined,
    };
  });
}
