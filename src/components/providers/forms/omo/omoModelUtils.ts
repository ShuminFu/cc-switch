import { toast } from "@/lib/toast";
// Pure helpers for the OMO / OMO Slim agent & category model editor.

import type { TFunction } from "i18next";
import {
  OMO_BUILTIN_AGENTS,
  OMO_BUILTIN_CATEGORIES,
  OMO_SLIM_BUILTIN_AGENTS,
  type OmoAgentDef,
  type OmoCategoryDef,
} from "@/types/omo";

export type ModelStore = Record<string, Record<string, unknown>>;
export type ModelStoreSetter = (value: ModelStore) => void;
export type AdvancedScope = "agent" | "category";

export const ADVANCED_PLACEHOLDER = `{
  "temperature": 0.5,
  "top_p": 0.9,
  "budgetTokens": 20000,
  "prompt_append": "",
  "permission": { "edit": "allow", "bash": "ask" }
}`;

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

export const BUILTIN_AGENT_KEYS = new Set(OMO_BUILTIN_AGENTS.map((a) => a.key));
export const BUILTIN_AGENT_KEYS_SLIM = new Set(
  OMO_SLIM_BUILTIN_AGENTS.map((a) => a.key),
);
export const BUILTIN_CATEGORY_KEYS = new Set(
  OMO_BUILTIN_CATEGORIES.map((c) => c.key),
);
export const EMPTY_VARIANT_VALUE = "__cc_switch_omo_variant_empty__";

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
  store: Record<string, Record<string, unknown>>,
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

export function mergeCustomModelsIntoStore(
  store: Record<string, Record<string, unknown>>,
  builtinKeys: Set<string>,
  customs: CustomModelItem[],
  modelVariantsMap: Record<string, string[]>,
): Record<string, Record<string, unknown>> {
  const updated: Record<string, Record<string, unknown>> = {};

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
      const currentVariant =
        typeof nextEntry.variant === "string" ? nextEntry.variant : "";
      if (currentVariant) {
        const validVariants = modelVariantsMap[custom.model] || [];
        if (!validVariants.includes(currentVariant)) {
          delete nextEntry.variant;
        }
      }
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

export const applyModelChange = (
  key: string,
  model: string,
  store: Record<string, Record<string, unknown>>,
  setter: (v: Record<string, Record<string, unknown>>) => void,
  modelVariantsMap: Record<string, string[]>,
) => {
  if (model.trim()) {
    const nextEntry: Record<string, unknown> = {
      ...(store[key] || {}),
      model,
    };
    const currentVariant =
      typeof nextEntry.variant === "string" ? nextEntry.variant : "";
    if (currentVariant) {
      const validVariants = modelVariantsMap[model] || [];
      if (!validVariants.includes(currentVariant)) {
        delete nextEntry.variant;
      }
    }
    setter({ ...store, [key]: nextEntry });
  } else {
    const existing = store[key];
    if (existing) {
      const adv = { ...existing };
      delete adv.model;
      delete adv.variant;
      if (Object.keys(adv).length > 0) {
        setter({ ...store, [key]: adv });
      } else {
        const next = { ...store };
        delete next[key];
        setter(next);
      }
    }
  }
};

export const applyVariantChange = (
  key: string,
  variant: string,
  store: Record<string, Record<string, unknown>>,
  setter: (v: Record<string, Record<string, unknown>>) => void,
) => {
  const existing = store[key];
  if (variant.trim()) {
    setter({ ...store, [key]: { ...existing, variant } });
    return;
  }

  if (!existing) return;
  const nextEntry = { ...existing };
  delete nextEntry.variant;
  if (Object.keys(nextEntry).length > 0) {
    setter({ ...store, [key]: nextEntry });
    return;
  }

  const next = { ...store };
  delete next[key];
  setter(next);
};

export const applyAdvancedChange = (
  key: string,
  rawJson: string,
  store: Record<string, Record<string, unknown>>,
  setter: (v: Record<string, Record<string, unknown>>) => void,
): boolean => {
  const currentModel = (store[key]?.model as string) || "";
  const currentVariant = (store[key]?.variant as string) || "";
  if (!rawJson.trim()) {
    if (currentModel || currentVariant) {
      setter({
        ...store,
        [key]: {
          ...(currentModel ? { model: currentModel } : {}),
          ...(currentVariant ? { variant: currentVariant } : {}),
        },
      });
    } else {
      const next = { ...store };
      delete next[key];
      setter(next);
    }
    return true;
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
      setter({
        ...store,
        [key]: {
          ...(currentModel ? { model: currentModel } : {}),
          ...(currentVariant ? { variant: currentVariant } : {}),
          ...parsedAdvanced,
        },
      });
      return true;
    }
    return false;
  } catch {
    return false;
  }
};

/** Model options plus the current value when it is not among them. */
export const buildEffectiveModelOptions = (
  modelOptions: ModelOption[],
  currentModel: string,
  t: TFunction,
): ModelOption[] => {
  if (!currentModel) return modelOptions;
  if (modelOptions.some((item) => item.value === currentModel)) {
    return modelOptions;
  }
  return [
    {
      value: currentModel,
      label: t("omo.currentValueNotEnabled", {
        value: currentModel,
        defaultValue: "{{value}} (current value, not enabled)",
      }),
    },
    ...modelOptions,
  ];
};

/** Resolve a recommended model id to a configured option (exact or `/suffix`). */
export const resolveRecommendedModel = (
  modelOptions: ModelOption[],
  recommended?: string,
): string | undefined => {
  if (!recommended || modelOptions.length === 0) return undefined;

  const exact = modelOptions.find((item) => item.value === recommended);
  if (exact) return exact.value;

  const bySuffix = modelOptions.find((item) =>
    item.value.endsWith(`/${recommended}`),
  );
  return bySuffix?.value;
};

interface FillRecommendedOptions {
  t: TFunction;
  agents: ModelStore;
  categories: ModelStore;
  builtinAgentDefs: OmoAgentDef[];
  isSlim: boolean;
  resolve: (recommended?: string) => string | undefined;
  onAgentsChange: ModelStoreSetter;
  onCategoriesChange?: ModelStoreSetter;
}

/**
 * Fill every empty built-in slot with its recommended model (when one is
 * configured) and toast a summary of what was filled / unmatched.
 */
export const fillAllRecommendedModels = ({
  t,
  agents,
  categories,
  builtinAgentDefs,
  isSlim,
  resolve,
  onAgentsChange,
  onCategoriesChange,
}: FillRecommendedOptions) => {
  let filledCount = 0;
  let alreadySetCount = 0;
  let unmatchedCount = 0;
  const unmatchedExamples: string[] = [];

  const formatExample = (display: string, recommended?: string) =>
    recommended ? `${display}: ${recommended}` : display;

  const updatedAgents = { ...agents };
  for (const agentDef of builtinAgentDefs) {
    const recommendedValue = resolve(agentDef.recommended);
    if (!recommendedValue) {
      unmatchedCount++;
      unmatchedExamples.push(
        formatExample(agentDef.display, agentDef.recommended),
      );
    } else if (updatedAgents[agentDef.key]?.model) {
      alreadySetCount++;
    } else {
      updatedAgents[agentDef.key] = {
        ...updatedAgents[agentDef.key],
        model: recommendedValue,
      };
      filledCount++;
    }
  }
  onAgentsChange(updatedAgents);

  if (!isSlim && onCategoriesChange) {
    const updatedCategories = { ...categories };
    for (const catDef of OMO_BUILTIN_CATEGORIES) {
      const recommendedValue = resolve(catDef.recommended);
      if (!recommendedValue) {
        unmatchedCount++;
        unmatchedExamples.push(
          formatExample(catDef.display, catDef.recommended),
        );
      } else if (updatedCategories[catDef.key]?.model) {
        alreadySetCount++;
      } else {
        updatedCategories[catDef.key] = {
          ...updatedCategories[catDef.key],
          model: recommendedValue,
        };
        filledCount++;
      }
    }
    onCategoriesChange(updatedCategories);
  }

  const exampleNames = unmatchedExamples.slice(0, 3).join(", ");
  const examples =
    unmatchedExamples.length > 3 ? `${exampleNames}…` : exampleNames;

  if (filledCount > 0 && unmatchedCount === 0) {
    toast.success(
      t("omo.fillRecommendedSuccess", {
        defaultValue: "Filled {{count}} recommended models",
        count: filledCount,
      }),
    );
  } else if (filledCount > unmatchedCount) {
    toast.success(
      t("omo.fillRecommendedPartial", {
        defaultValue:
          "Filled {{filled}} recommended models, {{unmatched}} unmatched",
        filled: filledCount,
        unmatched: unmatchedCount,
      }),
    );
  } else if (filledCount > 0) {
    toast.warning(
      t("omo.fillRecommendedMostlyUnmatched", {
        defaultValue:
          "Filled only {{filled}}, {{unmatched}} unmatched (e.g. {{examples}}). Configure providers offering these models or pick a substitute.",
        filled: filledCount,
        unmatched: unmatchedCount,
        examples,
      }),
    );
  } else if (alreadySetCount > 0 && unmatchedCount === 0) {
    toast.info(
      t("omo.fillRecommendedAllSet", {
        defaultValue: "All slots already have models configured",
      }),
    );
  } else {
    toast.warning(
      t("omo.fillRecommendedNoMatch", {
        defaultValue:
          "Recommended models not found in configured providers (e.g. {{examples}})",
        examples,
      }),
    );
  }
};
