import { useCallback, useState } from "react";
import { useTranslation } from "react-i18next";
import { FormLabel } from "@/components/ui/form";
import { Input } from "@/components/ui/input";
import { Button } from "@/components/ui/button";
import { toast } from "@/lib/toast";
import { Download, Plus, Trash2, ChevronRight, Loader2 } from "lucide-react";
import { ModelDropdown } from "../shared";
import {
  fetchModelsForConfig,
  showFetchModelsError,
  type FetchedModel,
} from "@/lib/api/model-fetch";
import { cn } from "@/lib/utils";
import {
  getModelExtraFields,
  isKnownModelKey,
} from "../helpers/opencodeFormUtils";
import type { OpenCodeModel } from "@/types";
import { ModelIdInput, ModelOptionKeyInput } from "./OpenCodeKeyInputs";

interface OpenCodeModelsEditorProps {
  baseUrl: string;
  apiKey: string;
  models: Record<string, OpenCodeModel>;
  onModelsChange: (models: Record<string, OpenCodeModel>) => void;
}

/** Models table with per-model limits, options and extra fields. */
export function OpenCodeModelsEditor({
  baseUrl,
  apiKey,
  models,
  onModelsChange,
}: OpenCodeModelsEditorProps) {
  const { t } = useTranslation();

  const [fetchedModels, setFetchedModels] = useState<FetchedModel[]>([]);
  const [isFetchingModels, setIsFetchingModels] = useState(false);

  const handleFetchModels = useCallback(() => {
    if (!baseUrl || !apiKey) {
      showFetchModelsError(null, t, {
        hasApiKey: !!apiKey,
        hasBaseUrl: !!baseUrl,
      });
      return;
    }
    setIsFetchingModels(true);
    fetchModelsForConfig(baseUrl, apiKey)
      .then((models) => {
        setFetchedModels(models);
        if (models.length === 0) {
          toast.info(t("providerForm.fetchModelsEmpty"));
        } else {
          toast.success(
            t("providerForm.fetchModelsSuccess", { count: models.length }),
          );
        }
      })
      .catch((err) => {
        console.warn("[ModelFetch] Failed:", err);
        showFetchModelsError(err, t);
      })
      .finally(() => setIsFetchingModels(false));
  }, [baseUrl, apiKey, t]);

  // Track which models have expanded options panel
  const [expandedModels, setExpandedModels] = useState<Set<string>>(new Set());

  // Toggle model expand state
  const toggleModelExpand = (key: string) => {
    setExpandedModels((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  };

  // Add a new model entry
  const handleAddModel = () => {
    const newKey = `model-${Date.now()}`;
    onModelsChange({
      ...models,
      [newKey]: { name: "" },
    });
  };

  // Remove a model entry
  const handleRemoveModel = (key: string) => {
    const newModels = { ...models };
    delete newModels[key];
    onModelsChange(newModels);
    // Also remove from expanded set
    setExpandedModels((prev) => {
      const next = new Set(prev);
      next.delete(key);
      return next;
    });
  };

  // Update model ID (key)
  const handleModelIdChange = (oldKey: string, newKey: string) => {
    if (oldKey === newKey || !newKey.trim()) return;
    const newModels: Record<string, OpenCodeModel> = {};
    for (const [k, v] of Object.entries(models)) {
      if (k === oldKey) {
        newModels[newKey] = v;
      } else {
        newModels[k] = v;
      }
    }
    onModelsChange(newModels);
    // Update expanded set if this model was expanded
    if (expandedModels.has(oldKey)) {
      setExpandedModels((prev) => {
        const next = new Set(prev);
        next.delete(oldKey);
        next.add(newKey);
        return next;
      });
    }
  };

  // Update model name
  const handleModelNameChange = (key: string, name: string) => {
    onModelsChange({
      ...models,
      [key]: { ...models[key], name },
    });
  };

  const handleModelLimitChange = (
    modelKey: string,
    limitKey: "context" | "output",
    value: string,
  ) => {
    const model = models[modelKey];
    const nextLimit = { ...(model.limit || {}) };
    const trimmedValue = value.trim();

    if (trimmedValue === "") {
      delete nextLimit[limitKey];
    } else {
      const parsed = Number(trimmedValue);
      if (!Number.isFinite(parsed) || parsed < 0) return;
      nextLimit[limitKey] = Math.trunc(parsed);
    }

    const nextModel = { ...model };
    if (Object.keys(nextLimit).length > 0) {
      nextModel.limit = nextLimit;
    } else {
      delete nextModel.limit;
    }

    onModelsChange({
      ...models,
      [modelKey]: nextModel,
    });
  };

  // Model options handlers
  const handleAddModelOption = (modelKey: string) => {
    const model = models[modelKey];
    const newOptionKey = `option-${Date.now()}`;
    onModelsChange({
      ...models,
      [modelKey]: {
        ...model,
        options: { ...model.options, [newOptionKey]: "" },
      },
    });
  };

  const handleRemoveModelOption = (modelKey: string, optionKey: string) => {
    const model = models[modelKey];
    const newOptions = { ...model.options };
    delete newOptions[optionKey];
    onModelsChange({
      ...models,
      [modelKey]: {
        ...model,
        options: Object.keys(newOptions).length > 0 ? newOptions : undefined,
      },
    });
  };

  const handleModelOptionKeyChange = (
    modelKey: string,
    oldKey: string,
    newKey: string,
  ) => {
    if (!newKey.trim() || oldKey === newKey) return;
    const model = models[modelKey];
    const newOptions: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(model.options || {})) {
      if (k === oldKey) newOptions[newKey] = v;
      else newOptions[k] = v;
    }
    onModelsChange({
      ...models,
      [modelKey]: { ...model, options: newOptions },
    });
  };

  const handleModelOptionValueChange = (
    modelKey: string,
    optionKey: string,
    value: string,
  ) => {
    const model = models[modelKey];
    let parsedValue: unknown;
    try {
      parsedValue = JSON.parse(value);
    } catch {
      parsedValue = value;
    }
    onModelsChange({
      ...models,
      [modelKey]: {
        ...model,
        options: { ...model.options, [optionKey]: parsedValue },
      },
    });
  };

  // Model extra field handlers (top-level properties like variants, cost)
  const handleAddModelExtraField = (modelKey: string) => {
    const model = models[modelKey];
    const newFieldKey = `option-${Date.now()}`;
    onModelsChange({
      ...models,
      [modelKey]: { ...model, [newFieldKey]: "" },
    });
  };

  const handleRemoveModelExtraField = (modelKey: string, fieldKey: string) => {
    const model = models[modelKey];
    const newModel = { ...model };
    delete newModel[fieldKey];
    onModelsChange({
      ...models,
      [modelKey]: newModel,
    });
  };

  const handleModelExtraFieldKeyChange = (
    modelKey: string,
    oldKey: string,
    newKey: string,
  ) => {
    if (!newKey.trim() || oldKey === newKey) return;
    const model = models[modelKey];
    // Reject reserved keys and duplicate extra field names
    if (isKnownModelKey(newKey) || (newKey !== oldKey && newKey in model))
      return;
    const newModel: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(model)) {
      if (k === oldKey) newModel[newKey] = v;
      else newModel[k] = v;
    }
    onModelsChange({
      ...models,
      [modelKey]: newModel as OpenCodeModel,
    });
  };

  const handleModelExtraFieldValueChange = (
    modelKey: string,
    fieldKey: string,
    value: string,
  ) => {
    const model = models[modelKey];
    let parsedValue: unknown;
    try {
      parsedValue = JSON.parse(value);
    } catch {
      parsedValue = value;
    }
    onModelsChange({
      ...models,
      [modelKey]: { ...model, [fieldKey]: parsedValue },
    });
  };

  return (
    <div className="space-y-3">
      <div className="flex items-center justify-between">
        <FormLabel>
          {t("opencode.models", { defaultValue: "Models" })}
        </FormLabel>
        <div className="flex gap-1">
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={handleFetchModels}
            disabled={isFetchingModels}
            className="h-7 gap-1"
          >
            {isFetchingModels ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <Download className="h-3.5 w-3.5" />
            )}
            {t("providerForm.fetchModels")}
          </Button>
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={handleAddModel}
            className="h-7 gap-1"
          >
            <Plus className="h-3.5 w-3.5" />
            {t("opencode.addModel", { defaultValue: "Add" })}
          </Button>
        </div>
      </div>

      {Object.keys(models).length === 0 ? (
        <p className="text-sm text-muted-foreground py-2">
          {t("opencode.noModels", {
            defaultValue: "No models configured. Click Add to add a model.",
          })}
        </p>
      ) : (
        <div className="space-y-2">
          <div className="flex items-center gap-2 text-xs text-muted-foreground px-1 mb-1">
            <span className="w-9" />
            <span className="flex-1">{t("opencode.modelId")}</span>
            <span className="flex-1">{t("opencode.modelName")}</span>
            <span className="w-9" />
          </div>
          {Object.entries(models).map(([key, model]) => (
            <div key={key} className="space-y-2">
              {/* Model row */}
              <div className="flex items-center gap-2">
                <Button
                  type="button"
                  variant="ghost"
                  size="icon"
                  onClick={() => toggleModelExpand(key)}
                  aria-label={t("opencode.toggleModelDetails", {
                    defaultValue: "Toggle model details",
                  })}
                  className="h-9 w-9 shrink-0"
                >
                  <ChevronRight
                    className={cn(
                      "h-4 w-4 transition-transform",
                      expandedModels.has(key) && "rotate-90",
                    )}
                  />
                </Button>
                <div className="flex gap-1 flex-1">
                  <ModelIdInput
                    modelId={key}
                    onChange={(newId) => handleModelIdChange(key, newId)}
                    placeholder={t("opencode.modelId", {
                      defaultValue: "Model ID",
                    })}
                  />
                  {fetchedModels.length > 0 && (
                    <ModelDropdown
                      models={fetchedModels}
                      onSelect={(id) => handleModelIdChange(key, id)}
                    />
                  )}
                </div>
                <Input
                  value={model.name}
                  onChange={(e) => handleModelNameChange(key, e.target.value)}
                  placeholder={t("opencode.modelName", {
                    defaultValue: "Display Name",
                  })}
                  className="flex-1"
                />
                <Button
                  aria-label={t("common.delete")}
                  type="button"
                  variant="ghost"
                  size="icon"
                  onClick={() => handleRemoveModel(key)}
                  className="h-9 w-9 text-muted-foreground hover:text-destructive"
                >
                  <Trash2 className="h-4 w-4" />
                </Button>
              </div>

              {/* Expanded model details */}
              {expandedModels.has(key) && (
                <div className="ml-9 pl-4 border-l-2 border-muted space-y-3">
                  {/* Token limits (model.limit) */}
                  <div className="space-y-2">
                    <span className="text-xs font-medium text-muted-foreground">
                      {t("opencode.modelLimits", {
                        defaultValue: "Token Limits",
                      })}
                    </span>
                    <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                      <div className="space-y-1">
                        <FormLabel
                          htmlFor={`opencode-${key}-limit-context`}
                          className="text-xs text-muted-foreground"
                        >
                          {t("opencode.limitContext", {
                            defaultValue: "Context",
                          })}
                        </FormLabel>
                        <Input
                          id={`opencode-${key}-limit-context`}
                          type="number"
                          min={0}
                          step={1}
                          value={model.limit?.context ?? ""}
                          onChange={(e) =>
                            handleModelLimitChange(
                              key,
                              "context",
                              e.target.value,
                            )
                          }
                          placeholder="1048576"
                        />
                      </div>
                      <div className="space-y-1">
                        <FormLabel
                          htmlFor={`opencode-${key}-limit-output`}
                          className="text-xs text-muted-foreground"
                        >
                          {t("opencode.limitOutput", {
                            defaultValue: "Output",
                          })}
                        </FormLabel>
                        <Input
                          id={`opencode-${key}-limit-output`}
                          type="number"
                          min={0}
                          step={1}
                          value={model.limit?.output ?? ""}
                          onChange={(e) =>
                            handleModelLimitChange(
                              key,
                              "output",
                              e.target.value,
                            )
                          }
                          placeholder="131072"
                        />
                      </div>
                    </div>
                  </div>

                  {/* Model Properties (extra fields like variants, cost) */}
                  <div className="space-y-2">
                    <div className="flex items-center justify-between">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t("opencode.modelExtraFields")}
                      </span>
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        onClick={() => handleAddModelExtraField(key)}
                        className="h-6 px-2 gap-1"
                      >
                        <Plus className="h-3 w-3" />
                      </Button>
                    </div>
                    {Object.keys(getModelExtraFields(model)).length === 0 ? (
                      <p className="text-xs text-muted-foreground py-1">
                        {t("opencode.noModelExtraFields")}
                      </p>
                    ) : (
                      Object.entries(getModelExtraFields(model)).map(
                        ([fKey, fValue]) => (
                          <div key={fKey} className="flex items-center gap-2">
                            <ModelOptionKeyInput
                              optionKey={fKey}
                              onChange={(newKey) =>
                                handleModelExtraFieldKeyChange(
                                  key,
                                  fKey,
                                  newKey,
                                )
                              }
                              placeholder={t(
                                "opencode.modelExtraFieldKeyPlaceholder",
                                {
                                  defaultValue: "variants",
                                },
                              )}
                            />
                            <Input
                              value={fValue}
                              onChange={(e) =>
                                handleModelExtraFieldValueChange(
                                  key,
                                  fKey,
                                  e.target.value,
                                )
                              }
                              placeholder={t(
                                "opencode.modelOptionValuePlaceholder",
                                {
                                  defaultValue: '{"order": ["baseten"]}',
                                },
                              )}
                              className="flex-1"
                            />
                            <Button
                              aria-label={t("common.delete")}
                              type="button"
                              variant="ghost"
                              size="icon"
                              onClick={() =>
                                handleRemoveModelExtraField(key, fKey)
                              }
                              className="h-9 w-9 text-muted-foreground hover:text-destructive"
                            >
                              <Trash2 className="h-4 w-4" />
                            </Button>
                          </div>
                        ),
                      )
                    )}
                  </div>

                  {/* SDK Options (model.options) */}
                  <div className="space-y-2">
                    <div className="flex items-center justify-between">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t("opencode.sdkOptions")}
                      </span>
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        onClick={() => handleAddModelOption(key)}
                        className="h-6 px-2 gap-1"
                      >
                        <Plus className="h-3 w-3" />
                      </Button>
                    </div>
                    {Object.keys(model.options || {}).length === 0 ? (
                      <p className="text-xs text-muted-foreground py-1">
                        {t("opencode.noModelOptions")}
                      </p>
                    ) : (
                      Object.entries(model.options || {}).map(
                        ([optKey, optValue]) => (
                          <div key={optKey} className="flex items-center gap-2">
                            <ModelOptionKeyInput
                              optionKey={optKey}
                              onChange={(newKey) =>
                                handleModelOptionKeyChange(key, optKey, newKey)
                              }
                              placeholder={t(
                                "opencode.modelOptionKeyPlaceholder",
                                {
                                  defaultValue: "provider",
                                },
                              )}
                            />
                            <Input
                              value={
                                typeof optValue === "string"
                                  ? optValue
                                  : JSON.stringify(optValue)
                              }
                              onChange={(e) =>
                                handleModelOptionValueChange(
                                  key,
                                  optKey,
                                  e.target.value,
                                )
                              }
                              placeholder={t(
                                "opencode.modelOptionValuePlaceholder",
                                {
                                  defaultValue: '{"order": ["baseten"]}',
                                },
                              )}
                              className="flex-1"
                            />
                            <Button
                              aria-label={t("common.delete")}
                              type="button"
                              variant="ghost"
                              size="icon"
                              onClick={() =>
                                handleRemoveModelOption(key, optKey)
                              }
                              className="h-9 w-9 text-muted-foreground hover:text-destructive"
                            >
                              <Trash2 className="h-4 w-4" />
                            </Button>
                          </div>
                        ),
                      )
                    )}
                  </div>
                </div>
              )}
            </div>
          ))}
        </div>
      )}

      <p className="text-xs text-muted-foreground">
        {t("opencode.modelsHint", {
          defaultValue:
            "Configure available models. Model ID is the API identifier, Display Name is shown in the UI.",
        })}
      </p>
    </div>
  );
}
